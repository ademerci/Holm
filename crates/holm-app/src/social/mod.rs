//! Shared social, account, chat, Beam, and ScreenStream coordinator (`SocialContext`)
//! and `SharingHooks` / `AccountHooks` / `StreamHooks` adapters.

pub mod beam_stream;
pub mod chat_ui;
pub mod hub_pages;
pub mod system;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use holm_core::account::{AccountCallbacks, AccountService};
use holm_core::diag::Diag;
use holm_core::settings::{AppSettings, Friend};
use holm_core::sharing::{
    CancelToken, ChatReaction, ChatState, ChatStore, FriendActivity, FriendMessage,
    FriendsCallbacks, FriendsService, IdentitySeal, NearbyService, clean_gif_url,
};
use holm_core::tools::achievements::AchievementBook;
use holm_gif::{GifCache, GifSearch};
use holm_platform::{NativeWindow, PlatformServices, UiDispatcher};
use holm_ui::{GifPlayer, HubTheme, Look, NodeId, Scene, TextureStore};

use crate::state::{
    AccountHooks, AppContext, HubDialogRequest, PhoneUiSnapshot, ShareUiSnapshot, SharingHooks,
    SocialCommand, StreamHooks,
};
use self::beam_stream::{BeamController, BeamStreamContext, BeamStreamState, StreamController};
use self::chat_ui::{ChatUiState, remember_gif_in_settings};
use self::hub_pages::HubPagesState;
use self::system::{PlatformIdentitySeal, PlatformSharingSystem};

/// Central runtime owner for `FriendsService`, `ChatStore`, `NearbyService`, `AccountService`,
/// `AchievementBook`, `GifCache`, `GifSearch`, and UI command queues.
pub struct SocialContext {
    pub platform: PlatformServices,
    pub dispatcher: Arc<dyn UiDispatcher>,
    pub runtime_handle: Option<tokio::runtime::Handle>,
    pub data_folder: Option<PathBuf>,
    pub selftest_mode: bool,
    pub settings: Arc<Mutex<AppSettings>>,
    pub achievements: Arc<Mutex<AchievementBook>>,
    pub seal: Arc<PlatformIdentitySeal>,
    pub sharing_system: Arc<PlatformSharingSystem>,
    pub friends: FriendsService,
    pub chats: Arc<Mutex<ChatStore>>,
    pub nearby: Arc<NearbyService>,
    pub account: Option<AccountService>,
    pub gif_cache: Arc<GifCache>,
    pub gif_search: Arc<GifSearch>,
    pub hub_pages: Mutex<HubPagesState>,
    pub chat_ui: Mutex<ChatUiState>,
    pub beam_stream: Mutex<BeamStreamState>,
    ui_commands: Arc<Mutex<VecDeque<SocialCommand>>>,
    self_weak: OnceLock<Weak<SocialContext>>,
    weak_self_arc: Arc<OnceLock<Weak<SocialContext>>>,
    current_hub_page: Mutex<String>,
    chat_selected_friend: Mutex<Option<String>>,
    active_add_back_offers: Mutex<Vec<Friend>>,
    my_activity: Mutex<Option<FriendActivity>>,
    shown_friend_request_id: Mutex<Option<String>>,
    ui_attached: AtomicBool,
    hub_active: AtomicBool,
    last_now_ms: AtomicU64,
    started: AtomicBool,
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let count = input.chars().count();
    if count <= max_chars {
        input.to_string()
    } else {
        let prefix: String = input.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

fn show_next_friend_request(ctx: &Arc<SocialContext>) {
    let incoming = ctx.friends.incoming();
    let Some(next) = incoming.first() else {
        *ctx.shown_friend_request_id
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        return;
    };
    *ctx.shown_friend_request_id
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(next.request_id.clone());
    ctx.push_command(SocialCommand::ShowTask {
        tag: format!("friend-req:{}:{}", next.card.key, next.request_id),
        title: format!("{} wants to be your friend", next.card.name),
        detail: "Accept to add each other to your lists".to_string(),
        extra_label: Some("Accept".to_string()),
        primary_label: Some("Accept".to_string()),
        secondary_label: Some("Decline".to_string()),
        auto_hide_s: Some(30.0),
    });
}

fn enqueue_command(
    queue: &Arc<Mutex<VecDeque<SocialCommand>>>,
    dispatcher: &Arc<dyn UiDispatcher>,
    cmd: SocialCommand,
) {
    {
        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
        q.push_back(cmd);
    }
    dispatcher.post(Box::new(|| {}));
}

impl SocialContext {
    /// Builds `SocialContext` using `Diag::folder()` (or offline in-memory when `selftest_mode`
    /// or `AppSettings::is_read_only()` is active).
    pub fn new(ctx: &AppContext) -> Arc<Self> {
        let folder = if ctx.selftest_mode || AppSettings::is_read_only() {
            None
        } else {
            Some(Diag::folder())
        };
        Self::new_in_folder(ctx, folder)
    }

    /// Builds `SocialContext` scoped to an explicit optional data directory (handy for tests).
    ///
    /// Does NOT start background network tasks; call [`SocialContext::start_all`] explicitly.
    pub fn new_in_folder(ctx: &AppContext, data_folder: Option<PathBuf>) -> Arc<Self> {
        let offline = ctx.selftest_mode || AppSettings::is_read_only() || data_folder.is_none();
        if ctx.selftest_mode {
            ctx.gif_cache.set_offline(true);
        }

        let settings = Arc::new(Mutex::new(ctx.settings.clone()));
        let achievements = Arc::clone(&ctx.achievements);
        let seal = Arc::new(PlatformIdentitySeal::new(Arc::clone(&ctx.platform.identity)));
        let sharing_system = Arc::new(PlatformSharingSystem::new());
        let ui_commands = Arc::new(Mutex::new(VecDeque::new()));
        let dispatcher = Arc::clone(&ctx.dispatcher);
        let weak_self: Arc<OnceLock<Weak<SocialContext>>> = Arc::new(OnceLock::new());

        let friends_cbs = Self::build_friends_callbacks(
            &weak_self,
            &ui_commands,
            &dispatcher,
            &achievements,
            &settings,
        );
        let save_dir = if offline { None } else { data_folder.clone() };
        let friends = FriendsService::new(
            Arc::clone(&settings),
            seal.clone(),
            save_dir.clone(),
            friends_cbs,
        );

        let chats_path = save_dir.as_ref().map(|d| d.join("chats.json"));
        let chats = Arc::new(Mutex::new(ChatStore::open(chats_path.as_deref())));
        {
            let q = Arc::clone(&ui_commands);
            let d = Arc::clone(&dispatcher);
            let store = chats.lock().unwrap_or_else(|e| e.into_inner());
            store.set_on_changed(Some(Arc::new(move |_friend_key| {
                enqueue_command(&q, &d, SocialCommand::RefreshHubBadges);
                enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                enqueue_command(&q, &d, SocialCommand::RequestNotchApply);
            })));
        }

        let device_name = seal.device_name();
        let nearby = Arc::new(NearbyService::new(
            device_name,
            NearbyService::DEFAULT_DISCOVERY_PORT,
            Vec::new(),
            sharing_system.clone(),
        ));
        {
            let q = Arc::clone(&ui_commands);
            let d = Arc::clone(&dispatcher);
            nearby.set_on_peers_changed(Some(Arc::new(move || {
                enqueue_command(&q, &d, SocialCommand::ShareUiUpdated);
                enqueue_command(&q, &d, SocialCommand::RefreshHubView);
            })));
        }

        let account = if offline {
            None
        } else if let Some(ref dir) = data_folder {
            let acc_cbs = Self::build_account_callbacks(&ui_commands, &dispatcher, &settings);
            AccountService::new(
                Arc::clone(&settings),
                Arc::clone(&achievements),
                friends.clone(),
                seal.clone(),
                dir.clone(),
                acc_cbs,
                None,
            )
            .ok()
        } else {
            None
        };

        // Note: `AccountService::new` registers `AchievementBook::on_changed`; only register
        // `on_unlocked` here so account sync change tracking is never overwritten.
        {
            let weak = Arc::clone(&weak_self);
            let q = Arc::clone(&ui_commands);
            let d = Arc::clone(&dispatcher);
            let s_ref = Arc::clone(&settings);
            let mut book = achievements.lock().unwrap_or_else(|e| e.into_inner());
            book.on_unlocked(move |unlocked| {
                let show_popups = s_ref.try_lock().is_ok_and(|s| s.achievement_popups);
                let live_ui = weak
                    .get()
                    .and_then(Weak::upgrade)
                    .is_some_and(|c| c.ui_attached.load(Ordering::Acquire));
                if show_popups && !unlocked.is_empty() {
                    if live_ui {
                        let first = unlocked[0];
                        let title = if unlocked.len() == 1 {
                            "Achievement unlocked".to_string()
                        } else {
                            format!("{} achievements unlocked", unlocked.len())
                        };
                        let detail = format!("{} · {}", first.title, first.description);
                        enqueue_command(
                            &q,
                            &d,
                            SocialCommand::ShowTask {
                                tag: format!("ach:{}|{}|{}", first.glyph, title, first.title),
                                title,
                                detail,
                                extra_label: Some("Show".to_string()),
                                primary_label: Some("Show".to_string()),
                                secondary_label: Some("OK".to_string()),
                                auto_hide_s: Some(8.0),
                            },
                        );
                    } else {
                        for ach in unlocked {
                            enqueue_command(
                                &q,
                                &d,
                                SocialCommand::ShowPeek {
                                    glyph: Some(ach.glyph.to_string()),
                                    title: ach.title.to_string(),
                                    subtitle: ach.description.to_string(),
                                    duration_s: 4.5,
                                },
                            );
                        }
                    }
                    enqueue_command(&q, &d, SocialCommand::VerityCheer);
                }
                enqueue_command(&q, &d, SocialCommand::RefreshHubView);
            });
        }

        let arc = Arc::new(Self {
            platform: ctx.platform.clone(),
            dispatcher,
            runtime_handle: ctx.runtime_handle.clone(),
            data_folder,
            selftest_mode: ctx.selftest_mode,
            settings,
            achievements,
            seal,
            sharing_system,
            friends,
            chats,
            nearby,
            account,
            gif_cache: Arc::clone(&ctx.gif_cache),
            gif_search: Arc::new(GifSearch::new()),
            hub_pages: Mutex::new(HubPagesState),
            chat_ui: Mutex::new(ChatUiState::default()),
            beam_stream: Mutex::new(BeamStreamState),
            ui_commands,
            self_weak: OnceLock::new(),
            weak_self_arc: Arc::clone(&weak_self),
            current_hub_page: Mutex::new(String::new()),
            chat_selected_friend: Mutex::new(None),
            active_add_back_offers: Mutex::new(Vec::new()),
            my_activity: Mutex::new(None),
            shown_friend_request_id: Mutex::new(None),
            ui_attached: AtomicBool::new(false),
            hub_active: AtomicBool::new(false),
            last_now_ms: AtomicU64::new(0),
            started: AtomicBool::new(false),
        });
        let _ = arc.self_weak.set(Arc::downgrade(&arc));
        let _ = weak_self.set(Arc::downgrade(&arc));

        let bs_ctx = BeamStreamContext {
            platform: arc.platform.clone(),
            dispatcher: Arc::clone(&arc.dispatcher),
            runtime_handle: arc.runtime_handle.clone(),
            data_folder: arc.data_folder.clone(),
            selftest_mode: arc.selftest_mode,
            settings: Arc::clone(&arc.settings),
            achievements: Arc::clone(&arc.achievements),
            sharing_system: Arc::clone(&arc.sharing_system),
            friends: arc.friends.clone(),
            nearby: Arc::clone(&arc.nearby),
            ui_commands: Arc::clone(&arc.ui_commands),
        };
        {
            let bs = arc.beam_stream.lock().unwrap_or_else(|e| e.into_inner());
            bs.attach_context(bs_ctx);
            bs.bind_nearby(&arc.nearby);
        }

        arc
    }

    pub fn test_friends_callbacks(&self) -> FriendsCallbacks {
        Self::build_friends_callbacks(
            &self.weak_self_arc,
            &self.ui_commands,
            &self.dispatcher,
            &self.achievements,
            &self.settings,
        )
    }

    fn beam_ctrl(&self) -> Option<BeamController> {
        self.beam_stream
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .beam()
            .cloned()
    }

    fn stream_ctrl(&self) -> Option<StreamController> {
        self.beam_stream
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stream()
            .cloned()
    }

    fn save_settings_locked(&self, s: &AppSettings) {
        if self.selftest_mode || AppSettings::is_read_only() {
            return;
        }
        if let Some(ref dir) = self.data_folder {
            s.save_in(dir);
        } else {
            s.save();
        }
    }

    fn build_friends_callbacks(
        weak_self: &Arc<OnceLock<Weak<SocialContext>>>,
        ui_commands: &Arc<Mutex<VecDeque<SocialCommand>>>,
        dispatcher: &Arc<dyn UiDispatcher>,
        achievements: &Arc<Mutex<AchievementBook>>,
        settings: &Arc<Mutex<AppSettings>>,
    ) -> FriendsCallbacks {
        let mut cbs = FriendsCallbacks::default();

        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_added_us = Some(Arc::new(move |friend| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    if ctx.friends.find(&friend.key).is_some() {
                        return;
                    }
                    {
                        let mut offers = ctx
                            .active_add_back_offers
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        if !offers.iter().any(|f| f.key == friend.key) {
                            offers.push(friend.clone());
                        }
                    }
                    hub_pages::record_add_back_offer(&ctx, friend.clone());
                    ctx.push_command(SocialCommand::ShowTask {
                        tag: format!("add-back:{}", friend.key),
                        title: format!("{} added you as a friend", friend.name),
                        detail: "Add them back to send each other files".to_string(),
                        extra_label: Some("Add back".to_string()),
                        primary_label: Some("Add back".to_string()),
                        secondary_label: Some("Not now".to_string()),
                        auto_hide_s: Some(30.0),
                    });
                    ctx.push_command(SocialCommand::ShareUiUpdated);
                    ctx.push_command(SocialCommand::RefreshHubBadges);
                    ctx.push_command(SocialCommand::RefreshHubView);
                } else {
                    enqueue_command(
                        &q,
                        &d,
                        SocialCommand::ShowPeek {
                            glyph: Some("\u{E8FA}".to_string()),
                            title: format!("{} added you", friend.name),
                            subtitle: "Friends".to_string(),
                            duration_s: 4.0,
                        },
                    );
                    enqueue_command(&q, &d, SocialCommand::RefreshHubBadges);
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_friend_requested = Some(Arc::new(move |friend, req_id| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    if ctx.friends.find(&friend.key).is_some() {
                        return;
                    }
                    *ctx.shown_friend_request_id
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some(req_id.clone());
                    ctx.push_command(SocialCommand::ShowTask {
                        tag: format!("friend-req:{}:{}", friend.key, req_id),
                        title: format!("{} wants to be your friend", friend.name),
                        detail: "Accept to add each other to your lists".to_string(),
                        extra_label: Some("Accept".to_string()),
                        primary_label: Some("Accept".to_string()),
                        secondary_label: Some("Decline".to_string()),
                        auto_hide_s: Some(30.0),
                    });
                    ctx.push_command(SocialCommand::RefreshHubBadges);
                    ctx.push_command(SocialCommand::RefreshHubView);
                } else {
                    enqueue_command(
                        &q,
                        &d,
                        SocialCommand::ShowPeek {
                            glyph: Some("\u{E8FA}".to_string()),
                            title: format!("Friend request from {}", friend.name),
                            subtitle: "Open Add friend to reply".to_string(),
                            duration_s: 4.5,
                        },
                    );
                    enqueue_command(&q, &d, SocialCommand::RefreshHubBadges);
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_friend_request_cancelled = Some(Arc::new(move |friend, req_id| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    let was_shown = {
                        let mut g = ctx
                            .shown_friend_request_id
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        if g.as_deref() == Some(req_id.as_str()) {
                            *g = None;
                            true
                        } else {
                            false
                        }
                    };
                    if was_shown {
                        ctx.push_command(SocialCommand::HideTaskIfTag(format!(
                            "friend-req:{}:{}",
                            friend.key, req_id
                        )));
                    }
                    ctx.push_command(SocialCommand::ShowPeek {
                        glyph: Some("\u{E8FA}".to_string()),
                        title: format!("{} cancelled the friend request", friend.name),
                        subtitle: String::new(),
                        duration_s: 4.0,
                    });
                    ctx.push_command(SocialCommand::ShareUiUpdated);
                    ctx.push_command(SocialCommand::RefreshHubBadges);
                    ctx.push_command(SocialCommand::RefreshHubView);
                    show_next_friend_request(&ctx);
                } else {
                    enqueue_command(&q, &d, SocialCommand::RefreshHubBadges);
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_removed_us = Some(Arc::new(move |friend| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    {
                        let mut chats = ctx.chats.lock().unwrap_or_else(|e| e.into_inner());
                        chats.forget(&friend.key);
                    }
                    {
                        ctx.active_add_back_offers
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .retain(|f| f.key != friend.key);
                    }
                    hub_pages::remove_add_back_offer(&ctx, &friend.key);
                    ctx.push_command(SocialCommand::ShowPeek {
                        glyph: Some("\u{E8FA}".to_string()),
                        title: format!("{} removed you", friend.name),
                        subtitle: String::new(),
                        duration_s: 4.0,
                    });
                    ctx.push_command(SocialCommand::ShareUiUpdated);
                    ctx.push_command(SocialCommand::RefreshHubBadges);
                    ctx.push_command(SocialCommand::RefreshHubView);
                } else {
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_friend_online = Some(Arc::new(move |_friend| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    ctx.push_command(SocialCommand::ShareUiUpdated);
                    ctx.push_command(SocialCommand::RefreshHubView);
                    if let Some(beam) = ctx.beam_ctrl()
                        && !beam.has_active_share()
                    {
                        beam.process_send_later_tick(ctx.current_now_ms());
                    }
                } else {
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            let s_ref = Arc::clone(settings);
            cbs.on_waved = Some(Arc::new(move |friend| {
                let waves_on = s_ref.try_lock().is_ok_and(|s| s.waves);
                if !waves_on {
                    return;
                }
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    ctx.push_command(SocialCommand::ShowTask {
                        tag: format!("wave:{}", friend.key),
                        title: format!("{} waves at you", friend.name),
                        detail: "Just saying hi".to_string(),
                        extra_label: Some("Wave back".to_string()),
                        primary_label: Some("Wave back".to_string()),
                        secondary_label: Some("OK".to_string()),
                        auto_hide_s: Some(12.0),
                    });
                    ctx.push_command(SocialCommand::RefreshHubView);
                } else {
                    enqueue_command(
                        &q,
                        &d,
                        SocialCommand::ShowPeek {
                            glyph: Some("\u{E76E}".to_string()),
                            title: format!("{} waved!", friend.name),
                            subtitle: "Activity".to_string(),
                            duration_s: 4.0,
                        },
                    );
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                }
            }));
        }
        {
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_profile_received = Some(Arc::new(move |_friend| {
                enqueue_command(&q, &d, SocialCommand::RefreshHubView);
            }));
        }
        {
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_activity_changed = Some(Arc::new(move |_friend| {
                enqueue_command(&q, &d, SocialCommand::RefreshHubView);
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            let ach = Arc::clone(achievements);
            cbs.on_list_changed = Some(Arc::new(move || {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    let count = ctx.friends.friends().len();
                    {
                        let mut book = ach.lock().unwrap_or_else(|e| e.into_inner());
                        let _ = book.set(AchievementBook::FRIENDS, count as i64);
                    }
                    ctx.push_command(SocialCommand::ShareUiUpdated);
                    ctx.push_command(SocialCommand::RefreshHubBadges);
                    ctx.push_command(SocialCommand::RefreshHubView);
                } else {
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                }
            }));
        }
        {
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_own_devices_changed = Some(Arc::new(move || {
                enqueue_command(&q, &d, SocialCommand::ShareUiUpdated);
                enqueue_command(&q, &d, SocialCommand::RefreshHubView);
            }));
        }
        {
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_invites_changed = Some(Arc::new(move || {
                enqueue_command(&q, &d, SocialCommand::RefreshHubBadges);
                enqueue_command(&q, &d, SocialCommand::RefreshHubView);
            }));
        }
        {
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_invite_accepted = Some(Arc::new(move |friend| {
                enqueue_command(
                    &q,
                    &d,
                    SocialCommand::ShowPeek {
                        glyph: Some("\u{E8FA}".to_string()),
                        title: format!("{} accepted", friend.name),
                        subtitle: "You're friends now".to_string(),
                        duration_s: 4.0,
                    },
                );
                enqueue_command(&q, &d, SocialCommand::RefreshHubBadges);
                enqueue_command(&q, &d, SocialCommand::RefreshHubView);
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_chat_received = Some(Arc::new(move |friend, id, text, sent| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    let reading = ctx.is_reading_chat_for(&friend.key);
                    let msg = FriendMessage {
                        id: id.clone(),
                        mine: false,
                        text: text.clone(),
                        gif: None,
                        sent,
                        state: ChatState::Received,
                        my_reaction: None,
                        their_reaction: None,
                    };
                    let added = {
                        let mut chats = ctx.chats.lock().unwrap_or_else(|e| e.into_inner());
                        chats.add(&friend.key, msg, !reading)
                    };
                    if !added {
                        return;
                    }
                    ctx.push_command(SocialCommand::RefreshHubBadges);
                    ctx.push_command(SocialCommand::RefreshHubView);
                    ctx.push_command(SocialCommand::RequestNotchApply);

                    let (chat_popups, quick_raw) = {
                        let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
                        (s.chat_popups, s.quick_reactions.clone())
                    };
                    if !reading && chat_popups {
                        let flat = text.replace(['\r', '\n'], " ");
                        let preview = truncate_chars(flat.trim(), 80);
                        let quick = ChatReaction::quick(Some(&quick_raw));
                        ctx.push_command(SocialCommand::ShowTask {
                            tag: format!("chat-msg:{}:{}", friend.key, id),
                            title: friend.name,
                            detail: preview,
                            extra_label: quick.first().cloned(),
                            primary_label: Some("Reply".to_string()),
                            secondary_label: quick.get(1).cloned(),
                            auto_hide_s: Some(10.0),
                        });
                    }
                } else {
                    enqueue_command(&q, &d, SocialCommand::RefreshHubBadges);
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                    enqueue_command(&q, &d, SocialCommand::RequestNotchApply);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_gif_received = Some(Arc::new(move |friend, id, url, sent| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    let clean = clean_gif_url(Some(&url));
                    if let Some(ref clean_url) = clean {
                        let remembered = {
                            let mut s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
                            let changed = remember_gif_in_settings(&mut s, clean_url);
                            if changed {
                                ctx.save_settings_locked(&s);
                            }
                            changed
                        };
                        if remembered {
                            ctx.push_command(SocialCommand::SettingsMutated);
                        }
                    }
                    let reading = ctx.is_reading_chat_for(&friend.key);
                    let msg = FriendMessage {
                        id: id.clone(),
                        mine: false,
                        text: if clean.is_none() {
                            url.clone()
                        } else {
                            String::new()
                        },
                        gif: clean.clone(),
                        sent,
                        state: ChatState::Received,
                        my_reaction: None,
                        their_reaction: None,
                    };
                    let added = {
                        let mut chats = ctx.chats.lock().unwrap_or_else(|e| e.into_inner());
                        chats.add(&friend.key, msg, !reading)
                    };
                    if !added {
                        return;
                    }
                    ctx.push_command(SocialCommand::RefreshHubBadges);
                    ctx.push_command(SocialCommand::RefreshHubView);
                    ctx.push_command(SocialCommand::RequestNotchApply);

                    let (chat_popups, quick_raw) = {
                        let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
                        (s.chat_popups, s.quick_reactions.clone())
                    };
                    if !reading && chat_popups {
                        let quick = ChatReaction::quick(Some(&quick_raw));
                        let tag = if let Some(ref c) = clean {
                            format!("chat-gif:{}:{}:{}", friend.key, id, c)
                        } else {
                            format!("chat-msg:{}:{}", friend.key, id)
                        };
                        ctx.push_command(SocialCommand::ShowTask {
                            tag,
                            title: friend.name,
                            detail: "Sent a GIF".to_string(),
                            extra_label: quick.first().cloned(),
                            primary_label: Some("Reply".to_string()),
                            secondary_label: quick.get(1).cloned(),
                            auto_hide_s: Some(10.0),
                        });
                    }
                } else {
                    enqueue_command(&q, &d, SocialCommand::RefreshHubBadges);
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                    enqueue_command(&q, &d, SocialCommand::RequestNotchApply);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let q = Arc::clone(ui_commands);
            let d = Arc::clone(dispatcher);
            cbs.on_reaction_received = Some(Arc::new(move |friend, id, emoji| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    let (changed, is_mine) = {
                        let mut chats = ctx.chats.lock().unwrap_or_else(|e| e.into_inner());
                        let changed = chats.set_reaction(&friend.key, &id, false, emoji.as_deref());
                        let is_mine = chats.find(&friend.key, &id).is_some_and(|m| m.mine);
                        (changed, is_mine)
                    };
                    ctx.push_command(SocialCommand::RefreshHubView);
                    let reading = ctx.is_reading_chat_for(&friend.key);
                    let chat_popups = ctx.settings.try_lock().is_ok_and(|s| s.chat_popups);
                    if changed
                        && is_mine
                        && !reading
                        && chat_popups
                        && let Some(em) = emoji.filter(|s| !s.is_empty())
                    {
                        ctx.push_command(SocialCommand::ShowPeek {
                            glyph: None,
                            title: format!("{} reacted {}", friend.name, em),
                            subtitle: String::new(),
                            duration_s: 3.0,
                        });
                    }
                } else {
                    enqueue_command(&q, &d, SocialCommand::RefreshHubView);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            cbs.on_files_offered = Some(Arc::new(move |friend, secret| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade)
                    && let Some(beam) = ctx.beam_ctrl()
                {
                    beam.on_files_offered(friend, secret);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            cbs.on_stream_offered = Some(Arc::new(move |friend, secret| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade)
                    && let Some(stream) = ctx.stream_ctrl()
                {
                    stream.on_stream_offered(friend, secret);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            cbs.on_late_answer = Some(Arc::new(move |friend, accepted| {
                if let Some(ctx) = weak.get().and_then(Weak::upgrade) {
                    ctx.push_command(SocialCommand::ShowPeek {
                        glyph: Some(if accepted { "\u{E8FA}" } else { "\u{E711}" }.to_string()),
                        title: if accepted {
                            format!("{} accepted your friend request", friend.name)
                        } else {
                            format!("{} declined your friend request", friend.name)
                        },
                        subtitle: "Friends".to_string(),
                        duration_s: 4.0,
                    });
                    ctx.push_command(SocialCommand::RefreshHubBadges);
                    ctx.push_command(SocialCommand::RefreshHubView);
                }
            }));
        }
        {
            let weak = Arc::clone(weak_self);
            let s_ref = Arc::clone(settings);
            cbs.my_activity = Some(Arc::new(move || {
                if !s_ref.try_lock().is_ok_and(|s| s.share_activity) {
                    return None;
                }
                weak.get()
                    .and_then(Weak::upgrade)
                    .and_then(|ctx| ctx.my_activity.lock().unwrap_or_else(|e| e.into_inner()).clone())
            }));
        }
        {
            let ach = Arc::clone(achievements);
            let s_ref = Arc::clone(settings);
            cbs.my_trophies = Some(Arc::new(move || {
                if !s_ref.try_lock().is_ok_and(|s| s.share_activity) {
                    return None;
                }
                ach.try_lock().ok().map(|b| b.unlocked_count() as i32)
            }));
        }

        cbs
    }

    fn is_reading_chat_for(&self, friend_key: &str) -> bool {
        if !self.is_hub_active() {
            return false;
        }
        let page_is_chat = *self
            .current_hub_page
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            == "chat";
        if !page_is_chat {
            return false;
        }
        self.chat_selected_friend
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
            == Some(friend_key)
    }

    fn build_account_callbacks(
        ui_commands: &Arc<Mutex<VecDeque<SocialCommand>>>,
        dispatcher: &Arc<dyn UiDispatcher>,
        settings: &Arc<Mutex<AppSettings>>,
    ) -> AccountCallbacks {
        let q_changed = Arc::clone(ui_commands);
        let d_changed = Arc::clone(dispatcher);

        let q_id = Arc::clone(ui_commands);
        let d_id = Arc::clone(dispatcher);

        let q_prof = Arc::clone(ui_commands);
        let d_prof = Arc::clone(dispatcher);
        let s_prof = Arc::clone(settings);

        let q_apply = Arc::clone(ui_commands);
        let d_apply = Arc::clone(dispatcher);
        let s_apply = Arc::clone(settings);

        AccountCallbacks {
            on_changed: Some(Arc::new(move || {
                enqueue_command(&q_changed, &d_changed, SocialCommand::RefreshHubView);
            })),
            on_identity_question: Some(Arc::new(move || {
                enqueue_command(&q_id, &d_id, SocialCommand::OpenHubPage("profile".into()));
                enqueue_command(
                    &q_id,
                    &d_id,
                    SocialCommand::ShowHubDialog(HubDialogRequest {
                        kind_tag: "WhichFriendCode".to_string(),
                        title: "Which friend code?".to_string(),
                        message: String::new(),
                        buttons: Vec::new(),
                    }),
                );
            })),
            on_profile_applied: Some(Arc::new(move || {
                let snap = s_prof.lock().unwrap_or_else(|e| e.into_inner()).clone();
                enqueue_command(
                    &q_prof,
                    &d_prof,
                    SocialCommand::SyncSettingsToUi(Box::new(snap)),
                );
                enqueue_command(&q_prof, &d_prof, SocialCommand::RefreshHubView);
            })),
            applying_settings: Some(Arc::new(move |apply| {
                apply();
                let snap = s_apply.lock().unwrap_or_else(|e| e.into_inner()).clone();
                enqueue_command(
                    &q_apply,
                    &d_apply,
                    SocialCommand::SyncSettingsToUi(Box::new(snap)),
                );
            })),
        }
    }

    pub fn push_command(&self, cmd: SocialCommand) {
        enqueue_command(&self.ui_commands, &self.dispatcher, cmd);
    }

    pub fn drain_commands(&self) -> Vec<SocialCommand> {
        let mut q = self.ui_commands.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    }

    pub fn current_now_ms(&self) -> u64 {
        self.last_now_ms.load(Ordering::Acquire)
    }

    pub fn update_now_ms(&self, now_ms: u64) {
        self.last_now_ms.store(now_ms, Ordering::Release);
    }

    pub fn is_hub_active(&self) -> bool {
        self.hub_active.load(Ordering::Acquire)
    }

    pub fn is_started(&self) -> bool {
        self.started.load(Ordering::Acquire)
    }

    fn with_tokio<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        if let Some(ref handle) = self.runtime_handle {
            let _guard = handle.enter();
            Some(f())
        } else if tokio::runtime::Handle::try_current().is_ok() {
            Some(f())
        } else {
            None
        }
    }

    /// Starts live background social/account/nearby loops unless `selftest_mode` is set.
    pub fn start_all(&self) {
        if self.selftest_mode {
            return;
        }
        if self.runtime_handle.is_none() && tokio::runtime::Handle::try_current().is_err() {
            tracing::warn!("SocialContext::start_all called without an active Tokio runtime");
            return;
        }
        if self.started.swap(true, Ordering::AcqRel) {
            return;
        }
        self.with_tokio(|| {
            {
                let mut book = self.achievements.lock().unwrap_or_else(|e| e.into_inner());
                let now_local = jiff::Timestamp::now()
                    .to_zoned(jiff::tz::TimeZone::system())
                    .datetime();
                book.used(now_local);
            }
            {
                let count = self.friends.friends().len();
                let has_pic = self
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .profile_picture
                    .is_some();
                let mut book = self.achievements.lock().unwrap_or_else(|e| e.into_inner());
                let _ = book.set(AchievementBook::FRIENDS, count as i64);
                if has_pic {
                    let _ = book.set(AchievementBook::PROFILE_PICTURE, 1);
                }
            }
            self.friends.restart();
            if let Err(err) = self.nearby.start() {
                tracing::warn!("NearbyService start failed: {err}");
            }
            if let Some(ref acc) = self.account {
                acc.start();
            }

            let should_offer = !self.selftest_mode
                && self.account.as_ref().is_some_and(|a| !a.signed_in())
                && !self
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .account_offered;
            if should_offer
                && let Some(ctx_arc) = self.self_weak.get().and_then(Weak::upgrade)
            {
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                    if !ctx_arc.is_started() {
                        return;
                    }
                    if ctx_arc.account.as_ref().is_some_and(|a| a.signed_in()) {
                        return;
                    }
                    let already = {
                        let mut s = ctx_arc.settings.lock().unwrap_or_else(|e| e.into_inner());
                        if s.account_offered {
                            true
                        } else {
                            s.account_offered = true;
                            ctx_arc.save_settings_locked(&s);
                            false
                        }
                    };
                    if !already {
                        ctx_arc.push_command(SocialCommand::SettingsMutated);
                        hub_pages::open_offer_account(&ctx_arc);
                    }
                });
            }
        });
    }

    /// Stops all live social/account/nearby loops cleanly. Idempotent.
    pub fn stop_all(&self) {
        self.started.store(false, Ordering::Release);
        self.friends.stop();
        self.nearby.stop();
        if let Some(ref acc) = self.account {
            acc.dispose();
        }
    }

    /// Copies all `FriendsService`-owned fields from [`SocialContext::settings`] into `target`
    /// so UI-side `AppSettings::save()` calls never clobber persisted friend/identity state.
    pub fn copy_owned_settings(&self, target: &mut AppSettings) {
        let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        target.friends = s.friends.clone();
        target.friends_topic = s.friends_topic.clone();
        target.friends_key = s.friends_key.clone();
        target.friends_server = s.friends_server.clone();
        target.friends_since = s.friends_since;
        target.friends_relay = s.friends_relay;
        target.friends_relay_since = s.friends_relay_since;
        target.friends_seen = s.friends_seen.clone();
        target.device_id = s.device_id.clone();
        target.friend_invites = s.friend_invites.clone();
        target.pending_friend_requests = s.pending_friend_requests.clone();
        target.incoming_friend_requests = s.incoming_friend_requests.clone();
        target.send_queue = s.send_queue.clone();
        target.recent_gifs = s.recent_gifs.clone();
        target.gif_search_key = s.gif_search_key.clone();
        if s.account_offered {
            target.account_offered = true;
        }
    }

    /// Propagates UI settings updates into shared social/account state without clobbering
    /// `FriendsService`-managed identity/friends fields.
    pub fn sync_settings_from_ui(&self, ui_settings: &AppSettings) {
        self.sync_settings_from_ui_inner(ui_settings, true);
    }

    fn sync_settings_from_ui_inner(&self, ui_settings: &AppSettings, notify_account: bool) {
        let (beam_changed, beam_on, profile_changed) = {
            let mut s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
            let old_beam = s.beam;
            let old_profile = (
                s.profile_name.clone(),
                s.profile_status.clone(),
                s.profile_color.clone(),
                s.profile_picture.clone(),
            );

            // Unconditionally preserve all FriendsService-managed identity/friend/invite/queue state.
            let friends = std::mem::take(&mut s.friends);
            let friends_topic = s.friends_topic.take();
            let friends_key = s.friends_key.take();
            let friends_server = s.friends_server.take();
            let friends_since = s.friends_since;
            let friends_relay = s.friends_relay;
            let friends_relay_since = s.friends_relay_since;
            let friends_seen = std::mem::take(&mut s.friends_seen);
            let device_id = s.device_id.take();
            let friend_invites = std::mem::take(&mut s.friend_invites);
            let pending_friend_requests = std::mem::take(&mut s.pending_friend_requests);
            let incoming_friend_requests = std::mem::take(&mut s.incoming_friend_requests);
            let send_queue = std::mem::take(&mut s.send_queue);
            let recent_gifs = std::mem::take(&mut s.recent_gifs);
            let gif_search_key = s.gif_search_key.take();
            let account_offered = s.account_offered;

            *s = ui_settings.clone();

            s.friends = friends;
            s.friends_topic = friends_topic;
            s.friends_key = friends_key;
            s.friends_server = friends_server;
            s.friends_since = friends_since;
            s.friends_relay = friends_relay;
            s.friends_relay_since = friends_relay_since;
            s.friends_seen = friends_seen;
            s.device_id = device_id;
            s.friend_invites = friend_invites;
            s.pending_friend_requests = pending_friend_requests;
            s.incoming_friend_requests = incoming_friend_requests;
            s.send_queue = send_queue;
            s.recent_gifs = recent_gifs;
            s.gif_search_key = gif_search_key;
            s.account_offered |= account_offered;

            let new_profile = (
                s.profile_name.clone(),
                s.profile_status.clone(),
                s.profile_color.clone(),
                s.profile_picture.clone(),
            );
            (s.beam != old_beam, s.beam, new_profile != old_profile)
        };
        {
            let mut q = self.ui_commands.lock().unwrap_or_else(|e| e.into_inner());
            q.retain(|cmd| !matches!(cmd, SocialCommand::SyncSettingsToUi(_)));
        }

        if !self.selftest_mode && self.started.load(Ordering::Acquire) {
            if beam_changed {
                if beam_on {
                    self.with_tokio(|| {
                        self.friends.restart();
                    });
                } else {
                    self.friends.stop();
                }
            }
            if profile_changed {
                self.with_tokio(|| {
                    self.friends.profile_changed();
                });
            }
        }
        if notify_account && let Some(ref acc) = self.account {
            acc.on_local_change();
        }
    }
}

/// [`SharingHooks`] adapter backed by [`SocialContext`].
pub struct SocialSharingHooks(pub Arc<SocialContext>);

impl SharingHooks for SocialSharingHooks {
    fn start(&mut self, _ctx: &AppContext) {
        self.0.ui_attached.store(true, Ordering::Release);
        self.0.start_all();
    }

    fn stop(&mut self) {
        self.0.stop_all();
    }

    fn has_pending_phone(&self) -> bool {
        self.0
            .beam_ctrl()
            .is_some_and(|b| b.has_pending_phone())
    }

    fn has_active_share(&self) -> bool {
        self.0
            .beam_ctrl()
            .is_some_and(|b| b.has_active_share())
    }

    fn unread_chat_count(&self) -> usize {
        let store = self.0.chats.lock().unwrap_or_else(|e| e.into_inner());
        store.unread_total().max(0) as usize
    }

    fn incoming_friend_requests(&self) -> usize {
        self.0.friends.incoming().len()
    }

    fn build_beam_page(&mut self, scene: &mut Scene, parent: NodeId) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.build_beam_page_default(scene, parent);
        }
    }

    fn build_phone_view(&mut self, _scene: &mut Scene, _parent: NodeId) {}

    fn build_share_view(&mut self, _scene: &mut Scene, _parent: NodeId) {}

    fn build_hub_social_page(&mut self, key: &str, scene: &mut Scene, parent: NodeId) -> bool {
        self.0.ui_attached.store(true, Ordering::Release);
        let norm = key.trim().to_ascii_lowercase();
        if norm == "chat" {
            let theme = {
                let s = self.0.settings.lock().unwrap_or_else(|e| e.into_inner());
                HubTheme::from_look(Look::from_settings(&s))
            };
            let stream_opt = self.0.stream_ctrl();
            let on_stream: Option<self::chat_ui::StreamRequestCallback> = stream_opt.map(|st| {
                let cb: self::chat_ui::StreamRequestCallback = Arc::new(move |friend| {
                    st.start_stream_to_friend(&friend.key);
                });
                cb
            });
            let mut chat = self.0.chat_ui.lock().unwrap_or_else(|e| e.into_inner());
            chat.build_with_social(Arc::clone(&self.0), scene, parent, &theme, on_stream);
            let sel = chat
                .controller()
                .and_then(|c| c.selected_friend().map(|f| f.key.clone()));
            drop(chat);
            *self
                .0
                .chat_selected_friend
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = sel;
            return true;
        }
        if matches!(norm.as_str(), "activity" | "achievements" | "add") {
            let beam_on = self
                .0
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .beam;
            let my_activity = self
                .0
                .my_activity
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let add_back_offers = self
                .0
                .active_add_back_offers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();

            hub_pages::set_stream_available(&self.0, beam_on);
            hub_pages::set_my_activity(&self.0, my_activity);
            for offer in add_back_offers {
                hub_pages::record_add_back_offer(&self.0, offer);
            }
        }
        hub_pages::build_social_page(&self.0, &norm, scene, parent)
    }

    fn start_phone_receive(&mut self) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.start_phone_receive();
        }
    }

    fn stop_phone(&mut self) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.stop_phone();
        }
    }

    fn open_chat(&mut self, friend_key: Option<&str>) {
        if let Some(k) = friend_key {
            *self
                .0
                .chat_selected_friend
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(k.to_string());
        }
        self.0
            .chat_ui
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .open_chat(friend_key);
        self.0
            .push_command(SocialCommand::OpenHubPage("chat".to_string()));
    }

    fn receive_copied_code(&mut self) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.receive_copied_code();
        }
    }

    fn handle_dropped_paths(&mut self, paths: &[PathBuf]) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.handle_dropped_paths(paths);
        }
    }

    fn active_gif_players(&self) -> Vec<GifPlayer> {
        self.0
            .chat_ui
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active_gif_players()
    }

    fn set_hub_active(&mut self, active: bool, now_ms: u64) {
        self.0.ui_attached.store(true, Ordering::Release);
        self.0.hub_active.store(active, Ordering::Release);
        self.0.update_now_ms(now_ms);
        self.0
            .chat_ui
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_hub_active(active, now_ms);
    }

    fn on_hub_page_shown(&mut self, key: &str) {
        self.0.ui_attached.store(true, Ordering::Release);
        let norm = key.trim().to_ascii_lowercase();
        *self
            .0
            .current_hub_page
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = norm.clone();
        hub_pages::on_page_shown(&self.0, &norm);
        self.0
            .chat_ui
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_hub_page_shown(&norm);
    }

    fn on_hub_closed(&mut self) {
        self.0.hub_active.store(false, Ordering::Release);
        self.0
            .current_hub_page
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        hub_pages::on_hub_closed(&self.0);
        self.0
            .chat_ui
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_hub_closed();
    }

    fn poll_ui_commands(&mut self) -> Vec<SocialCommand> {
        self.0.ui_attached.store(true, Ordering::Release);
        let cmds = self.0.drain_commands();
        let mut has_settings_mutated = false;
        let mut has_refresh_view = false;
        for c in &cmds {
            match c {
                SocialCommand::SettingsMutated => has_settings_mutated = true,
                SocialCommand::RefreshHubView => has_refresh_view = true,
                _ => {}
            }
        }
        if has_refresh_view {
            self.0
                .chat_ui
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .refresh_from_social();
        }
        if has_settings_mutated {
            let snap = {
                let s = self.0.settings.lock().unwrap_or_else(|e| e.into_inner());
                self.0.save_settings_locked(&s);
                s.clone()
            };
            if let Some(ref acc) = self.0.account {
                acc.on_local_change();
            }
            let mut out = Vec::with_capacity(cmds.len() + 1);
            out.push(SocialCommand::SyncSettingsToUi(Box::new(snap)));
            for c in cmds {
                if !matches!(c, SocialCommand::SyncSettingsToUi(_)) {
                    out.push(c);
                }
            }
            return out;
        }
        cmds
    }

    fn merge_owned_settings(&self, ui_settings: &mut AppSettings) {
        self.0.copy_owned_settings(ui_settings);
    }

    fn tick_gifs(&mut self, now_ms: u64, textures: &mut TextureStore) -> bool {
        self.0.update_now_ms(now_ms);
        self.0
            .chat_ui
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tick_gifs(now_ms, textures)
    }

    fn on_settings_saved(&mut self, settings: &AppSettings) {
        self.0.sync_settings_from_ui_inner(settings, false);
        if let Some(beam) = self.0.beam_ctrl() {
            beam.on_settings_saved(settings);
        }
        hub_pages::set_stream_available(&self.0, settings.beam);
    }

    fn on_task_action(&mut self, tag: &str, action_index: usize) {
        if let Some(rest) = tag
            .strip_prefix("chat-msg:")
            .or_else(|| tag.strip_prefix("chat-gif:"))
        {
            self.0.push_command(SocialCommand::HideTaskIfTag(tag.to_string()));
            if let Some((friend_key, rest2)) = rest.split_once(':') {
                let msg_id = rest2.split(':').next().unwrap_or(rest2);
                if action_index == 0 {
                    self.open_chat(Some(friend_key));
                } else {
                    let quick_raw = self
                        .0
                        .settings
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .quick_reactions
                        .clone();
                    let quick = ChatReaction::quick(Some(&quick_raw));
                    let emoji = if action_index == 2 {
                        quick.first().cloned()
                    } else {
                        quick.get(1).cloned()
                    };
                    if let Some(em) = emoji
                        && let Some(friend) = self.0.friends.find(friend_key)
                    {
                        {
                            let mut chats =
                                self.0.chats.lock().unwrap_or_else(|e| e.into_inner());
                            chats.set_reaction(friend_key, msg_id, true, Some(&em));
                        }
                        let ctx_c = Arc::clone(&self.0);
                        let msg_id_s = msg_id.to_string();
                        let em_s = em.clone();
                        self.0.with_tokio(|| {
                            tokio::spawn(async move {
                                let cancel = CancelToken::new();
                                let _ = ctx_c
                                    .friends
                                    .send_reaction_async(&friend, &msg_id_s, Some(&em_s), &cancel)
                                    .await;
                            });
                        });
                        self.0.push_command(SocialCommand::ShowPeek {
                            glyph: None,
                            title: format!("Reacted {em}"),
                            subtitle: String::new(),
                            duration_s: 2.0,
                        });
                    }
                }
            }
            return;
        }
        if let Some(friend_key) = tag.strip_prefix("wave:") {
            self.0.push_command(SocialCommand::HideTaskIfTag(tag.to_string()));
            if action_index == 0
                && let Some(friend) = self.0.friends.find(friend_key)
            {
                hub_pages::ActivityPageController::wave_friend(&self.0, &friend);
            }
            return;
        }
        if tag.starts_with("ach:") {
            self.0.push_command(SocialCommand::HideTaskIfTag(tag.to_string()));
            if action_index == 0 {
                self.0
                    .push_command(SocialCommand::OpenHubPage("achievements".to_string()));
            }
            return;
        }
        if let Some(friend_key) = tag.strip_prefix("add-back:") {
            self.0.push_command(SocialCommand::HideTaskIfTag(tag.to_string()));
            let card_opt = {
                let mut offers = self
                    .0
                    .active_add_back_offers
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let idx = offers.iter().position(|f| f.key == friend_key);
                idx.map(|i| offers.remove(i))
            };
            hub_pages::remove_add_back_offer(&self.0, friend_key);
            if action_index == 0
                && let Some(card) = card_opt
            {
                let ctx_c = Arc::clone(&self.0);
                self.0.with_tokio(|| {
                    tokio::spawn(async move {
                        let _ = ctx_c.friends.add_async(card, false).await;
                        ctx_c.push_command(SocialCommand::RefreshHubBadges);
                        ctx_c.push_command(SocialCommand::RefreshHubView);
                    });
                });
            }
            return;
        }
        if let Some(rest) = tag.strip_prefix("friend-req:") {
            self.0.push_command(SocialCommand::HideTaskIfTag(tag.to_string()));
            if let Some((friend_key, req_id)) = rest.split_once(':') {
                {
                    let mut g = self
                        .0
                        .shown_friend_request_id
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if g.as_deref() == Some(req_id) {
                        *g = None;
                    }
                }
                if let Some(pending) = self
                    .0
                    .friends
                    .incoming()
                    .into_iter()
                    .find(|p| p.card.key == friend_key && p.request_id == req_id)
                {
                    let accept = action_index == 0;
                    let ctx_c = Arc::clone(&self.0);
                    self.0.with_tokio(|| {
                        tokio::spawn(async move {
                            let cancel = CancelToken::new();
                            let _ = ctx_c
                                .friends
                                .respond_to_friend_request_async(
                                    pending.card,
                                    &pending.request_id,
                                    accept,
                                    &cancel,
                                )
                                .await;
                            ctx_c.push_command(SocialCommand::RefreshHubBadges);
                            ctx_c.push_command(SocialCommand::RefreshHubView);
                            show_next_friend_request(&ctx_c);
                        });
                    });
                }
            }
            return;
        }
        if let Some(target_id) = tag.strip_prefix("share-target:") {
            self.send_to_share_target(target_id);
            return;
        }
        if let Some(friend_key) = tag.strip_prefix("stream-offer:") {
            if let Some(stream) = self.0.stream_ctrl() {
                stream.respond_stream_offer(friend_key, action_index == 0);
            }
            return;
        }
        if let Some(beam) = self.0.beam_ctrl() {
            beam.on_task_action(tag, action_index);
        }
    }

    fn on_files_picked(&mut self, tag: &str, paths: Vec<PathBuf>) {
        if tag == "profile-picture" {
            hub_pages::on_files_picked(&self.0, tag, paths);
            return;
        }
        if let Some(friend_key) = tag.strip_prefix("chat:") {
            if paths.is_empty() {
                return;
            }
            let beam_on = self
                .0
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .beam;
            if !beam_on {
                self.0.push_command(SocialCommand::ShowPeek {
                    glyph: None,
                    title: "Turn on Beam in Settings to send files".to_string(),
                    subtitle: String::new(),
                    duration_s: 3.5,
                });
                return;
            }
            self.0
                .chat_ui
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .on_files_picked(tag, paths.clone());
            if let Some(beam) = self.0.beam_ctrl() {
                beam.handle_dropped_paths(&paths);
                beam.send_to_target(&format!("friend:{friend_key}"));
            }
            return;
        }
        if let Some(beam) = self.0.beam_ctrl() {
            beam.on_files_picked(tag, paths);
        }
    }

    fn on_clipboard_changed(&mut self, text: &str) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.on_clipboard_changed(text);
        }
    }

    fn phone_state(&self) -> Option<PhoneUiSnapshot> {
        self.0.beam_ctrl().and_then(|b| b.phone_state())
    }

    fn share_state(&self) -> Option<ShareUiSnapshot> {
        self.0.beam_ctrl().and_then(|b| b.share_state())
    }

    fn answer_phone(&mut self, accept: bool) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.answer_phone(accept);
        }
    }

    fn stop_phone_share(&mut self) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.cancel_share();
            beam.stop_phone();
        }
    }

    fn beam_text(&mut self, text: &str) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.beam_text(text);
        }
    }

    fn on_tick(&mut self, now_ms: u64) {
        self.0.ui_attached.store(true, Ordering::Release);
        self.0.update_now_ms(now_ms);
        hub_pages::on_tick(&self.0, now_ms);
        self.0
            .chat_ui
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_tick(now_ms);
        if let Some(beam) = self.0.beam_ctrl() {
            beam.on_tick(now_ms);
        }
    }

    fn step_hub_scene(
        &mut self,
        scene: &mut Scene,
        textures: &mut TextureStore,
        now_ms: u64,
    ) -> bool {
        self.0.ui_attached.store(true, Ordering::Release);
        self.0.update_now_ms(now_ms);
        let mut dirty = hub_pages::drain_and_step(&self.0, scene, now_ms);
        if let Some(fk) = hub_pages::take_selected_chat_friend(&self.0) {
            self.open_chat(Some(&fk));
            dirty = true;
        }
        let stream_targets = hub_pages::take_pending_stream_targets(&self.0);
        if !stream_targets.is_empty()
            && let Some(stream) = self.0.stream_ctrl()
        {
            for fk in stream_targets {
                stream.start_stream_to_friend(&fk);
            }
        }
        let mut chat = self.0.chat_ui.lock().unwrap_or_else(|e| e.into_inner());
        if chat.sync_scene(scene, Some(textures), now_ms) {
            dirty = true;
        }
        let sel = chat
            .controller()
            .and_then(|c| c.selected_friend().map(|f| f.key.clone()));
        drop(chat);
        *self
            .0
            .chat_selected_friend
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = sel;
        dirty
    }

    fn send_to_share_target(&mut self, target_id: &str) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.send_to_target(target_id);
        }
    }

    fn cancel_share(&mut self) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.cancel_share();
        }
    }

    fn report_clipboard_result(&mut self, ok: bool) {
        if let Some(beam) = self.0.beam_ctrl() {
            beam.report_clipboard_result(ok);
        }
    }

    fn set_my_activity(&mut self, activity: Option<FriendActivity>) {
        *self
            .0
            .my_activity
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = activity.clone();
        hub_pages::set_my_activity(&self.0, activity);
    }
}

/// [`AccountHooks`] adapter backed by [`SocialContext`].
pub struct SocialAccountHooks(pub Arc<SocialContext>);

impl AccountHooks for SocialAccountHooks {
    fn start(&mut self, _ctx: &AppContext) {
        if self.0.selftest_mode {
            return;
        }
        self.0.start_all();
    }

    fn stop(&mut self) {
        if let Some(ref acc) = self.0.account {
            acc.stop();
        }
    }

    fn build_account_page(&mut self, scene: &mut Scene, parent: NodeId) {
        hub_pages::build_account_page(&self.0, scene, parent);
    }

    fn sync_now(&mut self) {
        hub_pages::sync_now(&self.0);
    }

    fn account_email(&self) -> Option<String> {
        self.0.account.as_ref().and_then(AccountService::email)
    }

    fn sign_out(&mut self) {
        hub_pages::sign_out(&self.0);
    }

    fn delete_account(&mut self) {
        hub_pages::delete_account(&self.0);
    }

    fn choose_identity(&mut self, use_account: bool) {
        hub_pages::choose_identity(&self.0, use_account);
    }

    fn on_local_settings_change(&mut self) {
        if let Some(ref acc) = self.0.account {
            acc.on_local_change();
        }
    }

    fn on_settings_saved(&mut self, _settings: &AppSettings) {
        // `SocialSharingHooks::on_settings_saved` already synced `SocialContext::settings`,
        // and `on_local_settings_change` already notified `AccountService`.
    }
}

/// [`StreamHooks`] adapter backed by [`SocialContext`].
pub struct SocialStreamHooks(pub Arc<SocialContext>);

impl StreamHooks for SocialStreamHooks {
    fn is_streaming(&self) -> bool {
        self.0
            .stream_ctrl()
            .is_some_and(|s| s.is_streaming())
    }

    fn stop_stream(&mut self) {
        if let Some(stream) = self.0.stream_ctrl() {
            stream.stop_stream();
        }
    }

    fn viewer_names(&self) -> Vec<String> {
        self.0
            .stream_ctrl()
            .map(|s| s.viewer_names())
            .unwrap_or_default()
    }

    fn poll_badge_dirty(&mut self) -> bool {
        self.0
            .stream_ctrl()
            .is_some_and(|s| s.poll_badge_dirty())
    }

    fn drain_viewer_frames(&mut self) -> Vec<Vec<u8>> {
        self.0
            .stream_ctrl()
            .map(|s| s.drain_viewer_frames())
            .unwrap_or_default()
    }

    fn take_viewer_ended(&mut self) -> Option<String> {
        self.0
            .stream_ctrl()
            .and_then(|s| s.take_viewer_ended())
    }

    fn on_viewer_closed(&mut self) {
        if let Some(stream) = self.0.stream_ctrl() {
            stream.on_viewer_closed();
        }
    }

    fn set_capture_mask_rects(&mut self, rects: Vec<(i32, i32, i32, i32)>) {
        if let Some(stream) = self.0.stream_ctrl() {
            stream.set_capture_mask_rects(rects);
        }
    }

    fn start_stream_to_friend(&mut self, friend_key: &str) {
        if let Some(stream) = self.0.stream_ctrl() {
            stream.start_stream_to_friend(friend_key);
        }
    }

    fn respond_stream_offer(&mut self, friend_key: &str, accept: bool) {
        if let Some(stream) = self.0.stream_ctrl() {
            stream.respond_stream_offer(friend_key, accept);
        }
    }

    fn on_tick(&mut self, now_s: f64) {
        if let Some(stream) = self.0.stream_ctrl() {
            stream.on_tick(now_s);
        }
    }

    fn set_capture_area(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if let Some(stream) = self.0.stream_ctrl() {
            stream.set_capture_area(x, y, w, h);
        }
    }

    fn configure_capture_exclusion(&mut self, windows: &[NativeWindow]) -> bool {
        self.0
            .stream_ctrl()
            .is_some_and(|s| s.configure_capture_exclusion(windows))
    }
}
