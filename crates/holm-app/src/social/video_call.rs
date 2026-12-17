//! Incoming and outgoing video call state machine (`NotchWindow.VideoCall.cs`).
//!
//! Coordinates friend call invites (`FriendsService::invite_to_call_async`), relay rendezvous,
//! notch ringing (`45 s` timeout, chime every `3 s` outside quiet hours), accept/decline
//! task-card actions, `HOLM_DEV_CALL=1` loopback echo mode, and launching [`LiveCall`].

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_core::diag::Diag;
use holm_core::error_codes::ErrorCodes;
use holm_core::settings::{AppSettings, Friend};
use holm_core::sharing::video_call::{CallAnswer, CallProtocol, CallSession};
use holm_core::sharing::{
    CancelToken, ChannelError, FriendsService, RelayError, RelayLink, SecureChannel, ShareCode,
};
use holm_core::system::QuietHours;
use holm_platform::{CallMediaPlatform, UiDispatcher};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use tokio::sync::Notify;

use crate::social::beam_stream::BeamController;
use crate::social::call_window::CallWindowController;
use crate::social::live_call::LiveCall;
use crate::state::SocialCommand;

pub const CALL_PHONE_GLYPH: &str = "\u{E717}";
pub const CALL_TASK_OUTGOING_PREFIX: &str = "call-outgoing:";
pub const CALL_TASK_OFFER_PREFIX: &str = "call-offer:";
pub const CALL_RING_INTERVAL: Duration = Duration::from_secs(3);
/// How long we wait on the relay for a caller before their offer rang: bounded, so a silent caller can't keep the
/// notch busy.
const PRE_OFFER_WAIT: Duration = Duration::from_secs(20);
/// Saying no takes at most this long, and at most two of them run at once.
const DECLINE_TIMEOUT: Duration = Duration::from_secs(5);
use super::beam_stream::DECLINE_SLOTS;

/// Shared busy / UI emission adapter passed by `SocialContext` into [`VideoCallController`].
#[derive(Clone)]
pub struct VideoCallContext {
    pub friends: FriendsService,
    pub settings: Arc<Mutex<AppSettings>>,
    pub media: Arc<dyn CallMediaPlatform>,
    pub dispatcher: Arc<dyn UiDispatcher>,
    pub runtime_handle: Option<tokio::runtime::Handle>,
    pub selftest_mode: bool,
    pub ui_commands: Arc<Mutex<VecDeque<SocialCommand>>>,
    pub is_other_busy: Arc<dyn Fn() -> bool + Send + Sync>,
    pub quiet_now_override: Arc<Mutex<Option<bool>>>,
}

impl VideoCallContext {
    fn push_cmd(&self, cmd: SocialCommand) {
        {
            let mut q = self.ui_commands.lock().unwrap_or_else(|e| e.into_inner());
            q.push_back(cmd);
        }
        self.dispatcher.post(Box::new(|| {}));
    }

    fn relay_endpoint(&self) -> (String, u16) {
        let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        BeamController::relay_endpoint(&s)
    }

    fn is_quiet_now(&self) -> bool {
        if let Some(forced) = *self
            .quiet_now_override
            .lock()
            .unwrap_or_else(|e| e.into_inner())
        {
            return forced;
        }
        let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        if s.mute_pop_outs {
            return true;
        }
        if !s.quiet_hours {
            return false;
        }
        let dt = Timestamp::now().to_zoned(TimeZone::system());
        let now_hhmm = (dt.hour() as u8, dt.minute() as u8);
        match (
            QuietHours::parse(Some(&s.quiet_from)),
            QuietHours::parse(Some(&s.quiet_until)),
        ) {
            (Some(from), Some(until)) => QuietHours::is_quiet(from, until, now_hhmm),
            _ => false,
        }
    }
}

type FirstReceiveResult = Result<Vec<u8>, ChannelError>;

struct PendingFirstReceive {
    done: Arc<AtomicBool>,
    notify: Arc<Notify>,
    result: Arc<Mutex<Option<FirstReceiveResult>>>,
}

impl PendingFirstReceive {
    fn start(channel: &Arc<SecureChannel>) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let notify = Arc::new(Notify::new());
        let result = Arc::new(Mutex::new(None));
        let recv_half = channel.recv_half();
        let d = Arc::clone(&done);
        let n = Arc::clone(&notify);
        let r = Arc::clone(&result);
        tokio::spawn(async move {
            let out = recv_half.receive().await;
            *r.lock().unwrap_or_else(|e| e.into_inner()) = Some(out);
            d.store(true, Ordering::Release);
            n.notify_waiters();
        });
        Self { done, notify, result }
    }

    fn is_completed(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    fn is_completed_ok(&self) -> bool {
        self.is_completed()
            && self
                .result
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(Result::is_ok)
    }

    fn into_join_handle(self) -> tokio::task::JoinHandle<Result<Vec<u8>, ChannelError>> {
        tokio::spawn(async move {
            loop {
                {
                    let mut g = self.result.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(res) = g.take() {
                        return res;
                    }
                }
                self.notify.notified().await;
            }
        })
    }
}

struct ReadyChannel {
    channel: Option<Arc<SecureChannel>>,
    first_receive: Option<PendingFirstReceive>,
}

struct CallOffer {
    id: u64,
    friend: Friend,
    secret: Vec<u8>,
    since: Instant,
    last_ring: Instant,
    link_cancel: CancelToken,
    answered_notify: Arc<Notify>,
    ready_notify: Arc<Notify>,
    ready_slot: Arc<Mutex<Option<ReadyChannel>>>,
}

struct VideoCallInner {
    ctx: VideoCallContext,
    live_call: Option<Arc<LiveCall>>,
    calling_key: Option<String>,
    outgoing_cancel: Option<CancelToken>,
    outgoing_tag: Option<String>,
    call_offer: Option<Arc<CallOffer>>,
    next_offer_id: AtomicU64,
    notch_hidden: bool,
    dev_echo_started: bool,
}

/// Manages outgoing calls, incoming call offers, notch ringing, and [`LiveCall`] lifetime.
#[derive(Clone)]
pub struct VideoCallController {
    inner: Arc<Mutex<VideoCallInner>>,
}

impl VideoCallController {
    pub fn new(ctx: VideoCallContext) -> Self {
        Self {
            inner: Arc::new(Mutex::new(VideoCallInner {
                ctx,
                live_call: None,
                calling_key: None,
                outgoing_cancel: None,
                outgoing_tag: None,
                call_offer: None,
                next_offer_id: AtomicU64::new(1),
                notch_hidden: false,
                dev_echo_started: false,
            })),
        }
    }

    pub fn is_supported(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ctx
            .media
            .is_supported()
    }

    /// True while a live call is running, an outgoing dial is in flight, or an offer is ringing.
    pub fn in_a_call(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.live_call.is_some() || g.calling_key.is_some() || g.call_offer.is_some()
    }

    /// True while our notch task card is occupied by an active call dial or ringing offer.
    pub fn has_pending_offer_or_dial(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.calling_key.is_some() || g.call_offer.is_some()
    }

    /// Returns the active [`CallWindowController`] if a call is currently live.
    pub fn active_call_window(&self) -> Option<Arc<CallWindowController>> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .live_call
            .as_ref()
            .map(|c| Arc::clone(c.window()))
    }

    pub fn set_notch_hidden(&self, hidden: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .notch_hidden = hidden;
    }

    /// Starts the `HOLM_DEV_CALL=1` loopback echo call if enabled and supported. A debug aid: debug builds only.
    pub fn start_dev_call_echo_if_enabled(&self) {
        if !cfg!(debug_assertions) || std::env::var("HOLM_DEV_CALL").ok().as_deref() != Some("1") {
            return;
        }
        let ctx = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.dev_echo_started || !g.ctx.media.is_supported() || g.ctx.selftest_mode {
                return;
            }
            g.dev_echo_started = true;
            g.ctx.clone()
        };
        if let Some(ref rt) = ctx.runtime_handle {
            let ctrl = self.clone();
            rt.spawn(async move {
                ctrl.call_echo_async().await;
            });
        }
    }

    /// Calls `friend`: sends sealed call note, meets on relay, waits up to `CallProtocol::RING`,
    /// and starts [`LiveCall`] if accepted (`NotchWindow.VideoCall.CallFriend`).
    pub fn call_friend(&self, friend: Friend) {
        let (ctx, tag, cts, busy_reason) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.ctx.media.is_supported() {
                return;
            }
            let beam_on = g
                .ctx
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .beam;
            if !beam_on {
                let ctx = g.ctx.clone();
                drop(g);
                ctx.push_cmd(SocialCommand::ShowPeek {
                    glyph: Some(CALL_PHONE_GLYPH.to_string()),
                    title: "Turn on Beam to call".to_string(),
                    subtitle: String::new(),
                    duration_s: 3.0,
                });
                return;
            }
            if g.live_call.is_some() || g.calling_key.is_some() || g.call_offer.is_some() {
                let ctx = g.ctx.clone();
                drop(g);
                ctx.push_cmd(SocialCommand::ShowPeek {
                    glyph: Some(CALL_PHONE_GLYPH.to_string()),
                    title: "You're in a call already".to_string(),
                    subtitle: String::new(),
                    duration_s: 3.0,
                });
                return;
            }
            if (g.ctx.is_other_busy)() {
                let ctx = g.ctx.clone();
                drop(g);
                ctx.push_cmd(SocialCommand::ShowPeek {
                    glyph: None,
                    title: "Busy with another transfer".to_string(),
                    subtitle: "Try again in a moment".to_string(),
                    duration_s: 3.0,
                });
                return;
            }
            let tag = format!("{CALL_TASK_OUTGOING_PREFIX}{}", friend.key);
            let cts = CancelToken::new();
            g.calling_key = Some(friend.key.clone());
            g.outgoing_cancel = Some(cts.clone());
            g.outgoing_tag = Some(tag.clone());
            (g.ctx.clone(), tag, cts, false)
        };
        let _ = busy_reason;

        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: format!("Calling {}…", friend.name),
            detail: "Sending the call".to_string(),
            extra_label: None,
            primary_label: None,
            secondary_label: Some("Cancel".to_string()),
            auto_hide_s: None,
        });

        let Some(ref rt) = ctx.runtime_handle else {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.calling_key.as_deref() == Some(&friend.key) {
                g.calling_key = None;
                g.outgoing_cancel = None;
                g.outgoing_tag = None;
            }
            ctx.push_cmd(SocialCommand::HideTaskIfTag(tag));
            return;
        };

        let ctrl = self.clone();
        rt.spawn(async move {
            ctrl.call_friend_async(friend, tag, cts).await;
        });
    }

    async fn call_friend_async(&self, friend: Friend, tag: String, cts: CancelToken) {
        let ctx = {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .ctx
                .clone()
        };
        let secret = ShareCode::new_secret();
        let wait_cancel = cts.child_token();
        let invite_patience = FriendsService::CALL_PATIENCE + Duration::from_secs(10);

        let invite_res = tokio::time::timeout(
            invite_patience,
            ctx.friends.invite_to_call_async(&friend, &secret, &wait_cancel),
        )
        .await;

        let finish_outgoing = |started: bool, peek_or_task: Option<SocialCommand>| {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.outgoing_cancel = None;
            g.outgoing_tag = None;
            if !started && g.calling_key.as_deref() == Some(&friend.key) {
                g.calling_key = None;
            }
            drop(g);
            if let Some(cmd) = peek_or_task {
                ctx.push_cmd(cmd);
            }
        };

        match invite_res {
            Err(_) => {
                wait_cancel.cancel();
                let cmd = SocialCommand::ShowTask {
                    tag: tag.clone(),
                    title: format!("{} didn't answer", friend.name),
                    detail: format!(
                        "Error {} · offline, Holm closed, or the call didn't reach them",
                        ErrorCodes::PARTNER_NO_SHOW
                    ),
                    extra_label: None,
                    primary_label: None,
                    secondary_label: None,
                    auto_hide_s: Some(10.0),
                };
                finish_outgoing(false, Some(cmd));
                return;
            }
            Ok(Err(e)) => {
                if cts.is_cancelled() {
                    finish_outgoing(
                        false,
                        Some(SocialCommand::ShowTask {
                            tag: tag.clone(),
                            title: "Call cancelled".to_string(),
                            detail: String::new(),
                            extra_label: None,
                            primary_label: None,
                            secondary_label: None,
                            auto_hide_s: Some(3.0),
                        }),
                    );
                } else {
                    let info = ErrorCodes::of(&e);
                    Diag::log(&format!("Call: {}: {e}", info.code));
                    finish_outgoing(
                        false,
                        Some(SocialCommand::ShowTask {
                            tag: tag.clone(),
                            title: format!("Couldn't call {}", friend.name),
                            detail: ErrorCodes::format(&info),
                            extra_label: None,
                            primary_label: None,
                            secondary_label: None,
                            auto_hide_s: Some(10.0),
                        }),
                    );
                }
                return;
            }
            Ok(Ok(())) => {}
        }

        if cts.is_cancelled() {
            finish_outgoing(
                false,
                Some(SocialCommand::ShowTask {
                    tag: tag.clone(),
                    title: "Call cancelled".to_string(),
                    detail: String::new(),
                    extra_label: None,
                    primary_label: None,
                    secondary_label: None,
                    auto_hide_s: Some(3.0),
                }),
            );
            return;
        }

        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: format!("Calling {}…", friend.name),
            detail: "Their notch rings once the call reaches it".to_string(),
            extra_label: None,
            primary_label: None,
            secondary_label: Some("Cancel".to_string()),
            auto_hide_s: None,
        });

        let Ok(token) = ShareCode::relay_token(&secret) else {
            finish_outgoing(false, Some(SocialCommand::HideTaskIfTag(tag)));
            return;
        };
        let Ok(key) = ShareCode::key(&secret) else {
            finish_outgoing(false, Some(SocialCommand::HideTaskIfTag(tag)));
            return;
        };

        let (host, port) = ctx.relay_endpoint();
        let stream = match RelayLink::connect_with_retry(
            &host,
            port,
            &token,
            FriendsService::CALL_PATIENCE,
            RelayLink::DEFAULT_RETRY_DELAY,
            &cts,
        )
        .await
        {
            Ok(s) => s,
            Err(e) => {
                if cts.is_cancelled() {
                    finish_outgoing(
                        false,
                        Some(SocialCommand::ShowTask {
                            tag: tag.clone(),
                            title: "Call cancelled".to_string(),
                            detail: String::new(),
                            extra_label: None,
                            primary_label: None,
                            secondary_label: None,
                            auto_hide_s: Some(3.0),
                        }),
                    );
                } else if matches!(e, RelayError::Unreachable | RelayError::Closed) {
                    // Their notch never came to the relay within the patience (C# VideoCall.cs).
                    finish_outgoing(
                        false,
                        Some(SocialCommand::ShowTask {
                            tag: tag.clone(),
                            title: format!("{} didn't answer", friend.name),
                            detail: format!(
                                "Error {} · offline, Holm closed, or the call didn't reach them",
                                ErrorCodes::PARTNER_NO_SHOW
                            ),
                            extra_label: None,
                            primary_label: None,
                            secondary_label: None,
                            auto_hide_s: Some(10.0),
                        }),
                    );
                } else {
                    let info = ErrorCodes::of_relay(&e);
                    Diag::log(&format!("Call: {}: {e}", info.code));
                    finish_outgoing(
                        false,
                        Some(SocialCommand::ShowTask {
                            tag: tag.clone(),
                            title: format!("Couldn't call {}", friend.name),
                            detail: ErrorCodes::format(&info),
                            extra_label: None,
                            primary_label: None,
                            secondary_label: None,
                            auto_hide_s: Some(10.0),
                        }),
                    );
                }
                return;
            }
        };

        let Ok(channel) = SecureChannel::new(stream, &*key, true, None, true) else {
            finish_outgoing(false, Some(SocialCommand::HideTaskIfTag(tag)));
            return;
        };

        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: format!("Ringing {}…", friend.name),
            detail: "Waiting for them to answer".to_string(),
            extra_label: None,
            primary_label: None,
            secondary_label: Some("Hang up".to_string()),
            auto_hide_s: None,
        });

        let answer_cancel = cts.child_token();
        let answer_patience = CallProtocol::RING + Duration::from_secs(15);
        let answer_res = tokio::time::timeout(
            answer_patience,
            CallProtocol::wait_for_answer_async(&channel, &answer_cancel),
        )
        .await;

        let answer = match answer_res {
            Ok(Ok(ans)) => ans,
            Ok(Err(_)) | Err(_) => {
                answer_cancel.cancel();
                CallProtocol::say_end_async(&channel).await;
                channel.close().await;
                if cts.is_cancelled() {
                    finish_outgoing(
                        false,
                        Some(SocialCommand::ShowTask {
                            tag: tag.clone(),
                            title: "Call cancelled".to_string(),
                            detail: String::new(),
                            extra_label: None,
                            primary_label: None,
                            secondary_label: None,
                            auto_hide_s: Some(3.0),
                        }),
                    );
                } else {
                    finish_outgoing(
                        false,
                        Some(SocialCommand::ShowTask {
                            tag: tag.clone(),
                            title: format!("{} didn't answer", friend.name),
                            detail: format!(
                                "Error {} · offline, Holm closed, or the call didn't reach them",
                                ErrorCodes::PARTNER_NO_SHOW
                            ),
                            extra_label: None,
                            primary_label: None,
                            secondary_label: None,
                            auto_hide_s: Some(10.0),
                        }),
                    );
                }
                return;
            }
        };

        match answer {
            CallAnswer::Accepted => {
                finish_outgoing(true, Some(SocialCommand::HideTaskIfTag(tag)));
                self.run_call_async(friend, secret.to_vec(), channel, true, None)
                    .await;
            }
            CallAnswer::Busy => {
                channel.close().await;
                finish_outgoing(
                    false,
                    Some(SocialCommand::ShowTask {
                        tag: tag.clone(),
                        title: format!("{} is busy", friend.name),
                        detail: "They're in another call or can't take calls now".to_string(),
                        extra_label: None,
                        primary_label: None,
                        secondary_label: None,
                        auto_hide_s: Some(4.0),
                    }),
                );
            }
            CallAnswer::Declined => {
                channel.close().await;
                finish_outgoing(
                    false,
                    Some(SocialCommand::ShowTask {
                        tag: tag.clone(),
                        title: format!("{} declined the call", friend.name),
                        detail: String::new(),
                        extra_label: None,
                        primary_label: None,
                        secondary_label: None,
                        auto_hide_s: Some(4.0),
                    }),
                );
            }
            CallAnswer::NoAnswer | CallAnswer::HungUp => {
                channel.close().await;
                finish_outgoing(
                    false,
                    Some(SocialCommand::ShowTask {
                        tag: tag.clone(),
                        title: format!("{} didn't answer", friend.name),
                        detail: String::new(),
                        extra_label: None,
                        primary_label: None,
                        secondary_label: None,
                        auto_hide_s: Some(4.0),
                    }),
                );
            }
        }
    }

    async fn run_call_async(
        &self,
        friend: Friend,
        secret: Vec<u8>,
        channel: SecureChannel,
        initiator: bool,
        first_receive: Option<tokio::task::JoinHandle<Result<Vec<u8>, ChannelError>>>,
    ) {
        let ctx = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.calling_key = None;
            g.ctx.clone()
        };
        let settings_ref = Arc::clone(&ctx.settings);
        let call = LiveCall::new(
            friend.clone(),
            secret,
            initiator,
            Arc::clone(&ctx.media),
            Arc::new(move || {
                let s = settings_ref.lock().unwrap_or_else(|e| e.into_inner());
                BeamController::relay_endpoint(&s)
            }),
            Arc::clone(&ctx.dispatcher),
            ctx.runtime_handle.clone(),
        );
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.live_call = Some(Arc::clone(&call));
        }
        Diag::log(&format!("Call with {} started", friend.name));
        let why = call.run_async(channel, first_receive).await;
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.live_call
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, &call))
            {
                g.live_call = None;
            }
        }
        let elapsed = call.started().elapsed();
        let secs = elapsed.as_secs();
        Diag::log(&format!(
            "Call with {} ended after {secs} s: {why}",
            friend.name
        ));
        let duration_text = if secs >= 3600 {
            format!("{}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
        } else {
            format!("{}:{:02}", secs / 60, secs % 60)
        };
        ctx.push_cmd(SocialCommand::ShowPeek {
            glyph: Some(CALL_PHONE_GLYPH.to_string()),
            title: why,
            subtitle: duration_text,
            duration_s: 4.0,
        });
    }

    /// Handles an incoming video-call note (`FriendsCallbacks::on_call_offered`).
    pub fn on_call_offered(&self, friend: Friend, secret: Vec<u8>) {
        let ctx = {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .ctx
                .clone()
        };
        if ctx
            .friends
            .guard()
            .is_offer_in_cooldown(&friend.key, Timestamp::now().as_second())
        {
            Diag::log(&format!(
                "Call from {}: in offer cooldown, ignoring silently",
                friend.name
            ));
            return;
        }
        let beam_on = ctx
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .beam;
        if !ctx.media.is_supported() || !beam_on {
            self.spawn_decline_call(secret, CallProtocol::DECLINED_NO_ANSWER);
            return;
        }
        {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.live_call.is_some()
                || g.calling_key.is_some()
                || g.call_offer.is_some()
                || (g.ctx.is_other_busy)()
            {
                Diag::log(&format!("Call from {}: busy", friend.name));
                drop(g);
                self.spawn_decline_call(secret, CallProtocol::DECLINED_BUSY);
                return;
            }
            if g.notch_hidden {
                Diag::log(&format!("Call from {}: the notch is hidden", friend.name));
                drop(g);
                self.spawn_decline_call(secret, CallProtocol::DECLINED_NO_ANSWER);
                return;
            }
        }

        let offer_id = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.next_offer_id.fetch_add(1, Ordering::AcqRel)
        };
        let offer = Arc::new(CallOffer {
            id: offer_id,
            friend: friend.clone(),
            secret,
            since: Instant::now(),
            last_ring: Instant::now(),
            link_cancel: CancelToken::new(),
            answered_notify: Arc::new(Notify::new()),
            ready_notify: Arc::new(Notify::new()),
            ready_slot: Arc::new(Mutex::new(None)),
        });

        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.call_offer = Some(Arc::clone(&offer));
        }
        Diag::log(&format!("Call from {}: ringing", friend.name));

        let tag = format!("{CALL_TASK_OFFER_PREFIX}{}", friend.key);
        ctx.push_cmd(SocialCommand::ShowTask {
            tag,
            title: format!("{} is calling", friend.name),
            detail: "Video call".to_string(),
            extra_label: None,
            primary_label: Some("Accept".to_string()),
            secondary_label: Some("Decline".to_string()),
            auto_hide_s: None,
        });

        if !ctx.is_quiet_now() {
            ctx.push_cmd(SocialCommand::PlayIncomingFileWav);
        }

        if let Some(ref rt) = ctx.runtime_handle {
            let ctrl = self.clone();
            let offer_c = Arc::clone(&offer);
            rt.spawn(async move {
                ctrl.meet_caller_async(offer_c).await;
            });
        }
    }

    async fn meet_caller_async(&self, offer: Arc<CallOffer>) {
        let ctx = {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .ctx
                .clone()
        };
        let token = match ShareCode::relay_token(&offer.secret) {
            Ok(t) => t,
            Err(_) => {
                offer.ready_notify.notify_waiters();
                return;
            }
        };
        let key = match ShareCode::key(&offer.secret) {
            Ok(k) => k,
            Err(_) => {
                offer.ready_notify.notify_waiters();
                return;
            }
        };
        let (host, port) = ctx.relay_endpoint();
        let timeout_tok = offer.link_cancel.child_token();
        // Meet the caller on the relay with a bounded connect timeout so silent callers cannot lock the notch.
        let res = tokio::time::timeout(
            PRE_OFFER_WAIT,
            RelayLink::connect_with_retry(
                &host,
                port,
                &token,
                PRE_OFFER_WAIT,
                RelayLink::DEFAULT_RETRY_DELAY,
                &timeout_tok,
            ),
        )
        .await;

        let mut first_notify_pair: Option<(Arc<AtomicBool>, Arc<Notify>)> = None;
        match res {
            Ok(Ok(stream)) => {
                if let Ok(ch) = SecureChannel::new(stream, &*key, false, None, true) {
                    let ch = Arc::new(ch);
                    let first = PendingFirstReceive::start(&ch);
                    first_notify_pair =
                        Some((Arc::clone(&first.done), Arc::clone(&first.notify)));
                    *offer.ready_slot.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(ReadyChannel {
                            channel: Some(ch),
                            first_receive: Some(first),
                        });
                }
            }
            Ok(Err(e)) => {
                let info = ErrorCodes::of_relay(&e);
                Diag::log(&format!(
                    "Call from {}: couldn't meet them ({})",
                    offer.friend.name, info.code
                ));
            }
            Err(_) => {
                timeout_tok.cancel();
                Diag::log(&format!(
                    "Call from {}: couldn't meet them ({})",
                    offer.friend.name,
                    ErrorCodes::PARTNER_NO_SHOW
                ));
            }
        }
        offer.ready_notify.notify_waiters();

        if let Some((done, notify)) = first_notify_pair {
            loop {
                if done.load(Ordering::Acquire) {
                    break;
                }
                tokio::select! {
                    _ = offer.answered_notify.notified() => return,
                    _ = notify.notified() => {}
                }
            }
            let still_ringing = {
                let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.call_offer.as_ref().is_some_and(|o| o.id == offer.id)
            };
            if still_ringing {
                self.caller_hung_up(offer);
            }
        }
    }

    /// Accepts or declines the currently ringing incoming call offer (`AnswerCall`).
    pub fn answer_call(&self, accept: bool) {
        let (offer, ctx) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(offer) = g.call_offer.take() else {
                return;
            };
            (offer, g.ctx.clone())
        };
        offer.answered_notify.notify_waiters();
        let tag = format!("{CALL_TASK_OFFER_PREFIX}{}", offer.friend.key);
        ctx.push_cmd(SocialCommand::HideTaskIfTag(tag));
        Diag::log(&format!(
            "Call from {}: {}",
            offer.friend.name,
            if accept { "accepted" } else { "declined" }
        ));
        if !accept {
            ctx.friends
                .guard()
                .record_offer_declined(&offer.friend.key, Timestamp::now().as_second());
        }

        if let Some(ref rt) = ctx.runtime_handle {
            let ctrl = self.clone();
            rt.spawn(async move {
                if accept {
                    ctrl.accept_call_async(offer).await;
                } else {
                    Self::decline_offer_async(offer, CallProtocol::DECLINED_BY_USER).await;
                }
            });
        }
    }

    async fn accept_call_async(&self, offer: Arc<CallOffer>) {
        let friend = offer.friend.clone();
        let ctx = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.calling_key = Some(friend.key.clone());
            g.ctx.clone()
        };

        let ready = {
            let deadline = tokio::time::Instant::now() + FriendsService::CALL_PATIENCE;
            loop {
                {
                    let mut slot = offer.ready_slot.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(rc) = slot.take() {
                        break Some(rc);
                    }
                }
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    break None;
                }
                let _ = tokio::time::timeout(remaining, offer.ready_notify.notified()).await;
            }
        };

        let clear_calling = || {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.calling_key.as_deref() == Some(&friend.key) {
                g.calling_key = None;
            }
        };

        let Some(mut rc) = ready else {
            clear_calling();
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some(CALL_PHONE_GLYPH.to_string()),
                title: format!("Couldn't reach {}", friend.name),
                subtitle: String::new(),
                duration_s: 4.0,
            });
            return;
        };

        let Some(channel_arc) = rc.channel.take() else {
            clear_calling();
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some(CALL_PHONE_GLYPH.to_string()),
                title: format!("Couldn't reach {}", friend.name),
                subtitle: String::new(),
                duration_s: 4.0,
            });
            return;
        };

        if let Some(ref first) = rc.first_receive
            && first.is_completed()
            && !first.is_completed_ok()
        {
            channel_arc.close().await;
            clear_calling();
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some(CALL_PHONE_GLYPH.to_string()),
                title: format!("Couldn't reach {}", friend.name),
                subtitle: String::new(),
                duration_s: 4.0,
            });
            return;
        }

        let send_res = tokio::time::timeout(
            Duration::from_secs(10),
            channel_arc.send(&CallProtocol::accept_message()),
        )
        .await;
        if !matches!(send_res, Ok(Ok(()))) {
            channel_arc.close().await;
            clear_calling();
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some(CALL_PHONE_GLYPH.to_string()),
                title: format!("Couldn't reach {}", friend.name),
                subtitle: String::new(),
                duration_s: 4.0,
            });
            return;
        }

        let first_handle = rc.first_receive.take().map(PendingFirstReceive::into_join_handle);
        match Arc::try_unwrap(channel_arc) {
            Ok(owned) => {
                self.run_call_async(friend, offer.secret.clone(), owned, false, first_handle)
                    .await;
            }
            Err(_) => {
                clear_calling();
            }
        }
    }

    async fn decline_offer_async(offer: Arc<CallOffer>, reason: u8) {
        let Ok(_slot) = DECLINE_SLOTS.try_acquire() else {
            offer.link_cancel.cancel();
            return;
        };
        let ready = {
            let deadline = tokio::time::Instant::now() + DECLINE_TIMEOUT;
            loop {
                {
                    let mut slot = offer.ready_slot.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(rc) = slot.take() {
                        break Some(rc);
                    }
                }
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    break None;
                }
                let _ = tokio::time::timeout(remaining, offer.ready_notify.notified()).await;
            }
        };
        if let Some(mut rc) = ready
            && let Some(ch) = rc.channel.take()
        {
            let _ = tokio::time::timeout(
                DECLINE_TIMEOUT,
                ch.send(&CallProtocol::decline_message(reason)),
            )
            .await;
            ch.close().await;
        }
    }

    fn spawn_decline_call(&self, secret: Vec<u8>, reason: u8) {
        let ctx = {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .ctx
                .clone()
        };
        let Some(rt) = ctx.runtime_handle.clone() else {
            return;
        };
        rt.spawn(async move {
            let Ok(_slot) = DECLINE_SLOTS.try_acquire() else {
                return;
            };
            let Ok(token) = ShareCode::relay_token(&secret) else {
                return;
            };
            let Ok(key) = ShareCode::key(&secret) else {
                return;
            };
            let (host, port) = ctx.relay_endpoint();
            let cancel = CancelToken::new();
            let cancel_fut = cancel.clone();
            let res = tokio::time::timeout(DECLINE_TIMEOUT, async move {
                let stream = RelayLink::connect(&host, port, &token, &cancel_fut).await?;
                let ch = SecureChannel::new(stream, &*key, false, None, true)
                    .map_err(|_| holm_core::sharing::RelayError::Closed)?;
                let _ = ch.send(&CallProtocol::decline_message(reason)).await;
                ch.close().await;
                Ok::<(), holm_core::sharing::RelayError>(())
            })
            .await;
            if res.is_err() {
                cancel.cancel();
            }
        });
    }

    fn caller_hung_up(&self, offer: Arc<CallOffer>) {
        let (matched, ctx) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let matched = g
                .call_offer
                .as_ref()
                .is_some_and(|o| o.id == offer.id)
                .then(|| g.call_offer.take())
                .flatten();
            (matched, g.ctx.clone())
        };
        let Some(offer) = matched else {
            return;
        };
        offer.answered_notify.notify_waiters();
        if let Some(ref rt) = ctx.runtime_handle {
            let o = Arc::clone(&offer);
            rt.spawn(async move {
                Self::decline_offer_async(o, CallProtocol::DECLINED_NO_ANSWER).await;
            });
        }
        let tag = format!("{CALL_TASK_OFFER_PREFIX}{}", offer.friend.key);
        ctx.push_cmd(SocialCommand::ShowTask {
            tag,
            title: format!("Missed call from {}", offer.friend.name),
            detail: String::new(),
            extra_label: None,
            primary_label: None,
            secondary_label: None,
            auto_hide_s: Some(10.0),
        });
    }

    fn ring_timed_out(&self, offer: Arc<CallOffer>) {
        let (matched, ctx) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let matched = g
                .call_offer
                .as_ref()
                .is_some_and(|o| o.id == offer.id)
                .then(|| g.call_offer.take())
                .flatten();
            (matched, g.ctx.clone())
        };
        let Some(offer) = matched else {
            return;
        };
        offer.answered_notify.notify_waiters();
        ctx.friends
            .guard()
            .record_offer_declined(&offer.friend.key, Timestamp::now().as_second());
        if let Some(ref rt) = ctx.runtime_handle {
            let o = Arc::clone(&offer);
            rt.spawn(async move {
                Self::decline_offer_async(o, CallProtocol::DECLINED_NO_ANSWER).await;
            });
        }
        let tag = format!("{CALL_TASK_OFFER_PREFIX}{}", offer.friend.key);
        ctx.push_cmd(SocialCommand::ShowTask {
            tag,
            title: format!("Missed call from {}", offer.friend.name),
            detail: String::new(),
            extra_label: None,
            primary_label: None,
            secondary_label: None,
            auto_hide_s: Some(10.0),
        });
    }

    /// Beam was switched off (`DiscardCallOffer`): declines any ringing call offer immediately.
    pub fn discard_call_offer(&self) {
        let (offer, ctx) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(offer) = g.call_offer.take() else {
                return;
            };
            (offer, g.ctx.clone())
        };
        offer.answered_notify.notify_waiters();
        offer.link_cancel.cancel();
        let tag = format!("{CALL_TASK_OFFER_PREFIX}{}", offer.friend.key);
        ctx.push_cmd(SocialCommand::HideTaskIfTag(tag));
        if let Some(ref rt) = ctx.runtime_handle {
            rt.spawn(async move {
                Self::decline_offer_async(offer, CallProtocol::DECLINED_NO_ANSWER).await;
            });
        }
    }

    /// Cancels an active outgoing call dial or hangs up an active [`LiveCall`].
    pub fn cancel_outgoing_or_hang_up(&self) {
        let (cancel, live) = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (g.outgoing_cancel.clone(), g.live_call.clone())
        };
        if let Some(c) = cancel {
            c.cancel();
        }
        if let Some(l) = live {
            l.hang_up();
        }
    }

    /// A call rings or runs: `on_tick` has chimes, time-outs or a window to step.
    pub fn needs_tick(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.call_offer.is_some() || g.live_call.is_some()
    }

    /// Periodic UI tick: advances ringing chimes/timeouts (`3 s` / `45 s`) and ticks active [`CallWindowController`].
    pub fn on_tick(&self, _now_ms: u64) {
        self.step_ring_and_window();
    }

    /// Updates ring cadence and chimes cleanly if `CALL_RING_INTERVAL` elapsed outside quiet hours.
    pub fn step_ring_and_window(&self) {
        let (timed_out, chime_ctx, live_win) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let live_win = g.live_call.as_ref().map(|c| Arc::clone(c.window()));
            if let Some(ref offer) = g.call_offer {
                if offer.since.elapsed() >= CallProtocol::RING {
                    (Some(Arc::clone(offer)), None, live_win)
                } else if offer.last_ring.elapsed() >= CALL_RING_INTERVAL {
                    let quiet = g.ctx.is_quiet_now();
                    let next_offer = Arc::new(CallOffer {
                        id: offer.id,
                        friend: offer.friend.clone(),
                        secret: offer.secret.clone(),
                        since: offer.since,
                        last_ring: Instant::now(),
                        link_cancel: offer.link_cancel.clone(),
                        answered_notify: Arc::clone(&offer.answered_notify),
                        ready_notify: Arc::clone(&offer.ready_notify),
                        ready_slot: Arc::clone(&offer.ready_slot),
                    });
                    g.call_offer = Some(next_offer);
                    let chime = (!quiet).then(|| g.ctx.clone());
                    (None, chime, live_win)
                } else {
                    (None, None, live_win)
                }
            } else {
                (None, None, live_win)
            }
        };
        if let Some(win) = live_win {
            win.tick();
        }
        if let Some(ctx) = chime_ctx {
            ctx.push_cmd(SocialCommand::PlayIncomingFileWav);
        }
        if let Some(offer) = timed_out {
            self.ring_timed_out(offer);
        }
    }

    /// Handles task-card button presses for outgoing calls and incoming offers.
    pub fn on_task_action(&self, tag: &str, action_index: usize) -> bool {
        if tag.starts_with(CALL_TASK_OUTGOING_PREFIX) {
            let (expected_tag, cancel) = {
                let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                (g.outgoing_tag.clone(), g.outgoing_cancel.clone())
            };
            if expected_tag.as_deref() == Some(tag)
                && let Some(c) = cancel
            {
                c.cancel();
            }
            return true;
        }
        if let Some(friend_key) = tag.strip_prefix(CALL_TASK_OFFER_PREFIX) {
            let matches = {
                let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.call_offer
                    .as_ref()
                    .is_some_and(|o| o.friend.key == friend_key)
            };
            if matches {
                self.answer_call(action_index == 0);
            } else {
                let ctx = self
                    .inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .ctx
                    .clone();
                ctx.push_cmd(SocialCommand::HideTaskIfTag(tag.to_string()));
            }
            return true;
        }
        false
    }

    pub fn stop_all(&self) {
        self.discard_call_offer();
        self.cancel_outgoing_or_hang_up();
    }

    /// `HOLM_DEV_CALL=1`: loopback call echoing remote video back and dropping returned audio.
    pub async fn call_echo_async(&self) {
        Diag::set_enabled(true);
        tokio::time::sleep(Duration::from_secs(2)).await;
        let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
            return;
        };
        let Ok(addr) = listener.local_addr() else {
            return;
        };
        let (srv_res, cli_res) =
            tokio::join!(listener.accept(), tokio::net::TcpStream::connect(addr));
        let (Ok((srv, _)), Ok(cli)) = (srv_res, cli_res) else {
            return;
        };
        let secret = ShareCode::new_secret();
        let Ok(key) = ShareCode::key(&secret) else {
            return;
        };
        let (Ok(mine), Ok(echo_ch)) = (
            SecureChannel::new(cli, &*key, true, None, true),
            SecureChannel::new(srv, &*key, false, None, true),
        ) else {
            return;
        };
        let echo_ch = Arc::new(echo_ch);
        let echo = CallSession::new(Arc::clone(&echo_ch));
        let pictures = Arc::new(AtomicU64::new(0));
        let sounds = Arc::new(AtomicU64::new(0));
        let echo_tx = echo.clone();
        let pics = Arc::clone(&pictures);
        echo.set_on_video_received(Some(Arc::new(move |jpeg| {
            pics.fetch_add(1, Ordering::Relaxed);
            echo_tx.send_video(jpeg);
        })));
        let snds = Arc::clone(&sounds);
        echo.set_on_audio_received(Some(Arc::new(move |_| {
            snds.fetch_add(1, Ordering::Relaxed);
        })));
        let stop = CancelToken::new();
        let stop_loop = stop.clone();
        let echo_run = tokio::spawn(async move { echo.run_async(&stop_loop).await });
        let me = Friend {
            name: "Echo".to_string(),
            key: "echo".to_string(),
            topic: "echo".to_string(),
            ..Default::default()
        };
        self.run_call_async(me, secret.to_vec(), mine, true, None)
            .await;
        stop.cancel();
        let _ = echo_run.await;
        echo_ch.close().await;
        Diag::log(&format!(
            "Call echo: {} pictures and {} pieces of sound came through",
            pictures.load(Ordering::Relaxed),
            sounds.load(Ordering::Relaxed)
        ));
    }

    /// Force-sets incoming offer age cleanly for deterministic timeout unit tests.
    #[cfg(test)]
    pub(crate) fn expire_offer_for_test(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref offer) = g.call_offer {
            let aged = Arc::new(CallOffer {
                id: offer.id,
                friend: offer.friend.clone(),
                secret: offer.secret.clone(),
                since: Instant::now() - CallProtocol::RING - Duration::from_secs(1),
                last_ring: offer.last_ring,
                link_cancel: offer.link_cancel.clone(),
                answered_notify: Arc::clone(&offer.answered_notify),
                ready_notify: Arc::clone(&offer.ready_notify),
                ready_slot: Arc::clone(&offer.ready_slot),
            });
            g.call_offer = Some(aged);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::sharing::FriendsCallbacks;
    use holm_platform::{
        CallDevice, CallDeviceProblem, CallSamples, CameraCapture, IdentityError,
        IdentityPlatform, MicrophoneCapture, NoCallMediaPlatform, SpeakerOutput,
    };
    use holm_ui::QueueUiDispatcher;
    use std::sync::Arc as StdArc;

    use crate::social::system::PlatformIdentitySeal;

    struct DummyIdentity;
    impl IdentityPlatform for DummyIdentity {
        fn protect(&self, data: &[u8], _entropy: &[u8]) -> Result<Vec<u8>, IdentityError> {
            Ok(data.to_vec())
        }
        fn unprotect(&self, data: &[u8], _entropy: &[u8]) -> Result<Vec<u8>, IdentityError> {
            Ok(data.to_vec())
        }
        fn account_name(&self) -> String {
            "Tester".to_string()
        }
    }

    struct DummyCallMedia;
    impl CallMediaPlatform for DummyCallMedia {
        fn is_supported(&self) -> bool {
            true
        }
        fn open_camera_async(
            &self,
            _w: i32,
            _h: i32,
        ) -> holm_platform::BoxFuture<'_, CallDevice<Box<dyn CameraCapture>>> {
            Box::pin(async { CallDevice::fail(CallDeviceProblem::Missing) })
        }
        fn open_microphone_async(
            &self,
            _sr: i32,
            _s: CallSamples,
        ) -> holm_platform::BoxFuture<'_, CallDevice<Box<dyn MicrophoneCapture>>> {
            Box::pin(async { CallDevice::fail(CallDeviceProblem::Missing) })
        }
        fn open_speaker_async(
            &self,
            _sr: i32,
        ) -> holm_platform::BoxFuture<'_, CallDevice<Box<dyn SpeakerOutput>>> {
            Box::pin(async { CallDevice::fail(CallDeviceProblem::Missing) })
        }
    }

    fn test_ctx(
        supported: bool,
        beam: bool,
        rt: Option<tokio::runtime::Handle>,
    ) -> (VideoCallContext, Arc<Mutex<VecDeque<SocialCommand>>>) {
        let app_settings = AppSettings {
            beam,
            ..Default::default()
        };
        let settings = Arc::new(Mutex::new(app_settings));
        let seal = Arc::new(PlatformIdentitySeal::new(StdArc::new(DummyIdentity)));
        let friends = FriendsService::new(
            Arc::clone(&settings),
            seal,
            None,
            FriendsCallbacks::default(),
        );
        let ui_commands = Arc::new(Mutex::new(VecDeque::new()));
        let media: Arc<dyn CallMediaPlatform> = if supported {
            Arc::new(DummyCallMedia)
        } else {
            Arc::new(NoCallMediaPlatform)
        };
        let vctx = VideoCallContext {
            friends,
            settings,
            media,
            dispatcher: Arc::new(QueueUiDispatcher::new()),
            runtime_handle: rt,
            selftest_mode: false,
            ui_commands: Arc::clone(&ui_commands),
            is_other_busy: Arc::new(|| false),
            quiet_now_override: Arc::new(Mutex::new(Some(false))),
        };
        (vctx, ui_commands)
    }

    #[test]
    fn call_friend_guards_beam_off_and_unsupported() {
        let ada = Friend {
            key: "k_ada".into(),
            name: "Ada".into(),
            topic: "t_ada".into(),
            ..Default::default()
        };

        let (vctx_unsup, cmds_unsup) = test_ctx(false, true, None);
        let ctrl_unsup = VideoCallController::new(vctx_unsup);
        assert!(!ctrl_unsup.is_supported());
        ctrl_unsup.call_friend(ada.clone());
        assert!(cmds_unsup.lock().unwrap().is_empty());

        let (vctx_off, cmds_off) = test_ctx(true, false, None);
        let ctrl_off = VideoCallController::new(vctx_off);
        ctrl_off.call_friend(ada);
        let drained: Vec<_> = cmds_off.lock().unwrap().iter().cloned().collect();
        assert!(matches!(
            drained.as_slice(),
            [SocialCommand::ShowPeek { title, .. }] if title == "Turn on Beam to call"
        ));
    }

    #[test]
    fn incoming_offer_rings_outside_quiet_hours_times_out_and_handles_task_actions() {
        let (vctx, cmds) = test_ctx(true, true, None);
        let ctrl = VideoCallController::new(vctx.clone());
        let bob = Friend {
            key: "k_bob".into(),
            name: "Bob".into(),
            topic: "t_bob".into(),
            ..Default::default()
        };

        ctrl.on_call_offered(bob.clone(), ShareCode::new_secret().to_vec());
        assert!(ctrl.in_a_call());
        {
            let q = cmds.lock().unwrap();
            assert!(q.iter().any(|c| matches!(
                c,
                SocialCommand::ShowTask { tag, primary_label: Some(p), secondary_label: Some(s), .. }
                    if tag == "call-offer:k_bob" && p == "Accept" && s == "Decline"
            )));
            assert!(q.iter().any(|c| *c == SocialCommand::PlayIncomingFileWav));
        }

        // Expire ringing after 45 s
        ctrl.expire_offer_for_test();
        ctrl.step_ring_and_window();
        assert!(!ctrl.in_a_call());
        {
            let q = cmds.lock().unwrap();
            assert!(q.iter().any(|c| matches!(
                c,
                SocialCommand::ShowTask { tag, title, .. }
                    if tag == "call-offer:k_bob" && title == "Missed call from Bob"
            )));
        }

        // A call that wasn't answered puts the caller's next offers on hold: they are ignored silently.
        cmds.lock().unwrap().clear();
        ctrl.on_call_offered(bob.clone(), ShareCode::new_secret().to_vec());
        assert!(!ctrl.in_a_call());
        assert!(cmds.lock().unwrap().is_empty());
        vctx.friends.guard().clear_peer(&bob.key);

        // Task action decline path + discard path
        ctrl.on_call_offered(bob, ShareCode::new_secret().to_vec());
        assert!(ctrl.in_a_call());
        assert!(ctrl.on_task_action("call-offer:k_bob", 1));
        assert!(!ctrl.in_a_call());
        let hide_tag = SocialCommand::HideTaskIfTag("call-offer:k_bob".to_string());
        assert!(cmds.lock().unwrap().iter().any(|c| *c == hide_tag));
    }
}
