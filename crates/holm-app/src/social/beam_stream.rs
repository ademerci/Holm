//! Beam, PhoneShare, NearbyService, FolderPack, SendLater, BeamText, and ScreenStream
//! (`StreamHost` + `StreamProtocol` + X11 `_streamMask` blackout / Windows capture exclusion)
//! controllers for M5b-4.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use holm_core::diag::Diag;
use holm_core::error_codes::ErrorCodes;
use holm_core::settings::{AppSettings, Friend, QueuedSend};
use holm_core::sharing::{
    CancelToken, ChannelError, FileTransfer, FriendIdentity, FriendInvite, FriendsCallbacks, FriendsService,
    LanAddress, NearbyPeer, NearbyService, OwnDevice, PhoneRequest, PhoneShare,
    PhoneShareCallbacks, RelayError, RelayLink, SecureChannel, SendLater, ShareCode, ShareOffer,
    SharingError, SharingGuards, SharingSystem, StreamError, StreamHost, StreamProtocol, TransferError,
    TransferTimeouts,
};
use holm_core::security::SecurityGuards;
use holm_core::system::folder_pack::FolderPack;
use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::shelf::Shelf;
use holm_platform::{ClipPrivacy, NativeWindow, PlatformServices, ScreenImage, UiDispatcher};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{Color32, Look, NodeId, NodeKind, NotchButton, Scene};
use image::ExtendedColorType;
use image::codecs::jpeg::JpegEncoder;
use jiff::Timestamp;
use taffy::prelude::*;
use tokio::sync::oneshot;

use crate::l10n::L10n;
use crate::social::system::PlatformSharingSystem;
use crate::state::{
    AppContext, PhoneUiSnapshot, ShareTargetEntry, ShareUiSnapshot, SocialCommand,
};
use crate::windows::notch::ai_wings::wire_notch_button;

// ─── Constants (matching C# Holm.App timings & limits) ──────────────────────

const ASK_TIMEOUT: Duration = Duration::from_secs(60);
const ASK_CANCEL_GUARD: Duration = Duration::from_millis(600);
const PROGRESS_THROTTLE: Duration = Duration::from_millis(150);
const PHONE_PROGRESS_THROTTLE: Duration = Duration::from_millis(200);
const SHARE_CODE_SEND_PATIENCE: Duration = Duration::from_secs(15 * 60);
/// A clock, for "send later" (C# `LaterGlyph`).
const LATER_GLYPH: &str = "\u{E823}";
const SHARE_CODE_RECEIVE_PATIENCE: Duration = Duration::from_secs(3 * 60);
const PHONE_LINK_LIFE: Duration = Duration::from_secs(10 * 60);
const PHONE_FINISHED_LIFE: Duration = Duration::from_secs(15);
const CLIPBOARD_DEBOUNCE: Duration = Duration::from_millis(150);
const STREAM_OFFER_TIMEOUT: Duration = Duration::from_secs(45);
/// Bounded pre-offer relay wait so silent senders can't stall resources.
const STREAM_OFFER_PRECONNECT_TIMEOUT: Duration = Duration::from_secs(25);
/// Cap on the pre-offer relay wait for a friend's files so a silent peer cannot keep the notch busy for minutes.
const FRIEND_RECEIVE_PATIENCE: Duration = Duration::from_secs(25);
/// Caps concurrent outbound relay decline tasks across files, streams and video calls.
pub(crate) static DECLINE_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
const DECLINE_TIMEOUT: Duration = Duration::from_secs(5);
const STREAM_FRAME_INTERVAL: Duration = Duration::from_millis(42); // <= 24 fps
pub const MAX_STREAM_RECONNECTS: i32 = 5;
const STREAM_QUIET_PERIOD: Duration = Duration::from_secs(5);
const STREAM_MASK_INTERVAL_S: f64 = 0.1; // 100 ms
const STREAM_MAX_QUEUED_FRAMES: usize = 4;
const CLIPBOARD_RETRY_INTERVAL_MS: u64 = 30;
const CLIPBOARD_RETRY_MAX: u8 = 3;

fn filter_nearby_excluding_own(
    peers: Vec<NearbyPeer>,
    own_devices: &[OwnDevice],
) -> Vec<NearbyPeer> {
    let own_names: HashSet<String> = own_devices
        .iter()
        .map(|d| d.name.trim().to_ascii_lowercase())
        .filter(|n| !n.is_empty())
        .collect();
    peers
        .into_iter()
        .filter(|p| !own_names.contains(&p.name.trim().to_ascii_lowercase()))
        .collect()
}

fn describe_sharing_error(err: &SharingError) -> String {
    ErrorCodes::format(&ErrorCodes::of_sharing(err))
}

fn describe_relay_error(err: &RelayError) -> String {
    ErrorCodes::format(&ErrorCodes::of_relay(err))
}

fn describe_transfer_error(err: &TransferError) -> String {
    ErrorCodes::format(&ErrorCodes::of_transfer(err))
}

fn describe_channel_error(err: &ChannelError) -> String {
    ErrorCodes::format(&ErrorCodes::of_channel(err))
}

fn describe_stream_error(err: &StreamError) -> String {
    ErrorCodes::format(&ErrorCodes::of_stream(err))
}

const STREAM_MAX_SIDE: i32 = 1280;
const PHONE_INDIGO: &str = "#5E5CE6";
const SHELF_GRAY: &str = "#8E8E93";
const SHARE_BLUE: &str = "#0A84FF";
const TIMER_ORANGE: Color32 = Color32(0xFFFF_9F0A);

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

/// `name · size` or `N files · size` (C# `Summary(IReadOnlyList<string>)`).
fn paths_summary(paths: &[PathBuf]) -> String {
    let bytes: u64 = paths.iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum();
    let size = PhoneShare::size_string(bytes);
    match paths {
        [one] => format!(
            "{} · {size}",
            one.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
        ),
        _ => format!("{} files · {size}", paths.len()),
    }
}

/// Title and detail of the receive question (C# `AskAsync` / `Summary(ShareOffer)`).
fn ask_texts(offer: &ShareOffer, unverified_lan: bool, copy_text: bool) -> (String, String) {
    let who = if unverified_lan {
        L10n::format_str("{0} (LAN)", &[&offer.sender])
    } else {
        offer.sender.clone()
    };
    if copy_text {
        return (
            L10n::format_str("Text from {0}", &[&who]),
            L10n::t("Copy it to your clipboard?"),
        );
    }
    let size = PhoneShare::size_string(offer.total_bytes().max(0) as u64);
    let first = offer.files.first().map_or("", |f| f.name.as_str());
    let detail = if offer.files.len() <= 1 {
        format!("{first} · {size}")
    } else {
        let more = (offer.files.len() - 1).to_string();
        L10n::format_str("{0} +{1} more · {2}", &[first, &more, &size])
    };
    (L10n::format_str("{0} wants to send you", &[&who]), detail)
}

/// C# splits "You and Ana are now friends. More…" into a title and a detail line.
fn split_add_friend_message(message: &str) -> (String, String) {
    match message.split_once(". ") {
        Some((head, rest)) => (head.trim_end_matches('.').to_string(), rest.to_string()),
        None => (message.trim_end_matches('.').to_string(), String::new()),
    }
}

fn next_tag(prefix: &str) -> String {
    let id = NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{id}")
}

fn enqueue_cmd(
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

// ─── Shared Context ─────────────────────────────────────────────────────────

/// Shared runtime dependencies passed into `BeamController` & `StreamController`.
#[derive(Clone)]
pub struct BeamStreamContext {
    pub platform: PlatformServices,
    pub dispatcher: Arc<dyn UiDispatcher>,
    pub runtime_handle: Option<tokio::runtime::Handle>,
    pub data_folder: Option<PathBuf>,
    pub selftest_mode: bool,
    pub settings: Arc<Mutex<AppSettings>>,
    pub achievements: Arc<Mutex<AchievementBook>>,
    pub sharing_system: Arc<PlatformSharingSystem>,
    pub friends: FriendsService,
    pub nearby: Arc<NearbyService>,
    pub ui_commands: Arc<Mutex<VecDeque<SocialCommand>>>,
}

impl BeamStreamContext {
    pub fn from_app_context(
        ctx: &AppContext,
        friends: FriendsService,
        nearby: Arc<NearbyService>,
        sharing_system: Arc<PlatformSharingSystem>,
        ui_commands: Arc<Mutex<VecDeque<SocialCommand>>>,
        data_folder: Option<PathBuf>,
    ) -> Self {
        Self {
            platform: ctx.platform.clone(),
            dispatcher: Arc::clone(&ctx.dispatcher),
            runtime_handle: ctx.runtime_handle.clone(),
            data_folder,
            selftest_mode: ctx.selftest_mode,
            settings: Arc::new(Mutex::new(ctx.settings.clone())),
            achievements: Arc::clone(&ctx.achievements),
            sharing_system,
            friends,
            nearby,
            ui_commands,
        }
    }

    fn push_cmd(&self, cmd: SocialCommand) {
        enqueue_cmd(&self.ui_commands, &self.dispatcher, cmd);
    }

    fn spawn_async<F>(&self, fut: F) -> bool
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        if let Some(ref handle) = self.runtime_handle {
            handle.spawn(fut);
            true
        } else if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(fut);
            true
        } else {
            false
        }
    }

    fn beam_temp_dir(&self) -> PathBuf {
        if let Some(ref dir) = self.data_folder
            && let Ok(p) = SecurityGuards::get_private_temp_directory_in("Beam", dir)
        {
            return p;
        }
        FolderPack::temp_folder().unwrap_or_else(|_| std::env::temp_dir().join("Holm-Beam"))
    }

    fn send_later_dir(&self) -> PathBuf {
        if let Some(ref dir) = self.data_folder
            && let Ok(p) = SendLater::folder_in(dir)
        {
            return p;
        }
        SendLater::folder().unwrap_or_else(|_| std::env::temp_dir().join("Holm-Later"))
    }
}

// ─── BeamController ─────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
struct ActiveShare {
    paths: Vec<PathBuf>,
    is_text: bool,
    picking: bool,
}

#[allow(clippy::large_enum_variant)] // a friend card with its pinned safety number
enum TaskActionEntry {
    Decision {
        shown_at: Instant,
        tx: oneshot::Sender<bool>,
    },
    CancelTransfer {
        shown_at: Instant,
        cancel: CancelToken,
    },
    CompletedFiles {
        paths: Vec<PathBuf>,
    },
    CancelSendLater {
        id: String,
    },
    ClipboardFriend {
        shown_at: Instant,
        friend: Friend,
    },
    ClipboardCode {
        shown_at: Instant,
        code: String,
    },
    ClipboardInvite {
        shown_at: Instant,
        code: String,
    },
}

struct PendingPhoneAsk {
    shown_at: Instant,
    tx: oneshot::Sender<bool>,
}

struct ActivePhoneSession {
    share: Arc<PhoneShare>,
    started_at: Instant,
    visited: bool,
    receiving: bool,
    finished_at: Option<Instant>,
    asking: Option<PendingPhoneAsk>,
}

struct ClipboardRetry {
    text: String,
    fallback_path: PathBuf,
    sender: String,
    attempts_left: u8,
    next_attempt_ms: u64,
}

type ClipboardWriterFn = Arc<dyn Fn(&str) -> bool + Send + Sync>;

struct BeamInner {
    ctx: BeamStreamContext,
    /// Notch hidden or a call ringing: incoming offers are declined (C# `OnFriendFiles`).
    unavailable: bool,
    active_share: Option<ActiveShare>,
    share_snapshot: ShareUiSnapshot,
    phone_snapshot: PhoneUiSnapshot,
    phone_session: Option<ActivePhoneSession>,
    tasks: HashMap<String, TaskActionEntry>,
    active_task_tag: Option<String>,
    task_auto_hide_ms: Option<u64>,
    last_now_ms: u64,
    busy_transfer: bool,
    active_transfer_cancel: Option<CancelToken>,
    active_temp_zips: Vec<PathBuf>,
    /// Temp files only the phone share serves; removed when it stops (C# `_phoneZips`).
    phone_temp_zips: Vec<PathBuf>,
    last_outgoing_code: Option<String>,
    last_clipboard_code: Option<String>,
    /// The copied friend invite code offered last (C# `_lastOfferedInvite`): asked once only.
    last_offered_invite: Option<String>,
    /// What the clipboard holds now, for "Receive copied code"; `None` for private or non-text.
    clipboard_text: Option<String>,
    last_clipboard_check: Option<Instant>,
    next_send_later_check_ms: u64,
    pending_clipboard_retries: Vec<ClipboardRetry>,
    pending_clipboard_ack: Option<ClipboardRetry>,
    clipboard_writer: Option<ClipboardWriterFn>,
}

/// Manages Beam transfers (`ShareCode`, `RelayLink`, `NearbyService`, `FriendsService`,
/// `SendLater`, `FolderPack`, `BeamText`, `PhoneShare`) and their notch UI snapshots.
#[derive(Clone)]
pub struct BeamController {
    inner: Arc<Mutex<BeamInner>>,
}

impl BeamController {
    pub fn new(ctx: BeamStreamContext) -> Self {
        let ctrl = Self {
            inner: Arc::new(Mutex::new(BeamInner {
                ctx,
                active_share: None,
                share_snapshot: ShareUiSnapshot::default(),
                phone_snapshot: PhoneUiSnapshot::default(),
                phone_session: None,
                tasks: HashMap::new(),
                active_task_tag: None,
                task_auto_hide_ms: None,
                last_now_ms: 0,
                busy_transfer: false,
                active_transfer_cancel: None,
                active_temp_zips: Vec::new(),
                phone_temp_zips: Vec::new(),
                unavailable: false,
                last_outgoing_code: None,
                last_clipboard_code: None,
                last_offered_invite: None,
                clipboard_text: None,
                last_clipboard_check: None,
                next_send_later_check_ms: 0,
                pending_clipboard_retries: Vec::new(),
                pending_clipboard_ack: None,
                clipboard_writer: None,
            })),
        };
        ctrl.forget_leftover_zips();
        ctrl
    }

    pub fn ctx(&self) -> BeamStreamContext {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).ctx.clone()
    }

    /// Cleans leftover `*.zip` files from `FolderPack::temp_folder()` and `Beam` private temp dir.
    pub fn forget_leftover_zips(&self) {
        let data_folder = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.ctx.selftest_mode {
                return;
            }
            g.ctx.data_folder.clone()
        };

        if let Ok(dir) = FolderPack::temp_folder() {
            Self::remove_zips_in_dir(&dir);
        }
        if let Ok(dir) = SecurityGuards::get_private_temp_directory("Beam") {
            Self::remove_zips_in_dir(&dir);
        }
        if let Some(df) = data_folder
            && let Ok(dir) = SecurityGuards::get_private_temp_directory_in("Beam", &df)
        {
            Self::remove_zips_in_dir(&dir);
        }
    }

    fn remove_zips_in_dir(dir: &Path) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
            {
                let _ = fs::remove_file(&path);
            }
        }
    }

    pub fn beam_custom_host(&self) -> String {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let s = g.ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
        s.relay.as_deref().unwrap_or("").trim().to_string()
    }

    pub fn set_clipboard_writer(&self, writer: Option<ClipboardWriterFn>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.clipboard_writer = writer;
    }

    pub fn report_clipboard_result(&self, ok: bool) {
        let fallback_ready = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(mut entry) = g.pending_clipboard_ack.take() else {
                return;
            };
            if ok {
                None
            } else if entry.attempts_left > 0 {
                entry.next_attempt_ms = g.last_now_ms.saturating_add(CLIPBOARD_RETRY_INTERVAL_MS);
                g.pending_clipboard_retries.push(entry);
                None
            } else {
                Some(entry)
            }
        };

        if let Some(r) = fallback_ready {
            self.write_beamed_text_fallback(r);
        } else if ok {
            // Confirm copied banner only if not already displayed
        }
    }

    fn write_beamed_text_fallback(&self, r: ClipboardRetry) {
        if let Some(parent) = r.fallback_path.parent() {
            let _ = fs::create_dir_all(parent);
            if fs::write(&r.fallback_path, r.text.as_bytes()).is_ok() {
                self.finish_received(&[r.fallback_path], &r.sender);
            }
        }
    }

    fn set_active_task_locked(g: &mut BeamInner, tag: String, auto_hide_s: Option<f64>) {
        if let Some(prev) = g.active_task_tag.replace(tag.clone())
            && prev != tag
        {
            g.tasks.remove(&prev);
        }
        g.task_auto_hide_ms = auto_hide_s
            .map(|secs| g.last_now_ms.saturating_add((secs * 1000.0).max(0.0) as u64));
    }

    fn clear_active_task_locked(g: &mut BeamInner) {
        if let Some(prev) = g.active_task_tag.take() {
            g.tasks.remove(&prev);
        }
        g.task_auto_hide_ms = None;
    }

    fn clear_task_tag(&self, tag: &str, emit_hide: bool) {
        let ctx = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.tasks.remove(tag);
            if g.active_task_tag.as_deref() == Some(tag) {
                g.active_task_tag = None;
                g.task_auto_hide_ms = None;
            }
            g.ctx.clone()
        };
        if emit_hide {
            ctx.push_cmd(SocialCommand::HideTask);
        }
    }

    /// Parses custom `settings.relay` (`host` or `host:port` or `[ipv6]:port`) into `(host, port)`.
    pub fn relay_endpoint(settings: &AppSettings) -> (String, u16) {
        let custom = settings.relay.as_deref().unwrap_or("").trim();
        if custom.is_empty() {
            return (RelayLink::DEFAULT_HOST.to_string(), RelayLink::DEFAULT_PORT);
        }
        if let Some(rest) = custom.strip_prefix('[')
            && let Some(end) = rest.find(']')
        {
            let host = rest[..end].trim();
            let after = &rest[end + 1..];
            if let Some(port_str) = after.strip_prefix(':')
                && let Ok(port) = port_str.parse::<u16>()
                && port >= 1
                && !host.is_empty()
            {
                return (host.to_string(), port);
            }
            if after.is_empty() && !host.is_empty() {
                return (host.to_string(), RelayLink::DEFAULT_PORT);
            }
        }
        if custom.parse::<IpAddr>().is_ok() {
            return (custom.to_string(), RelayLink::DEFAULT_PORT);
        }
        if let Some(colon) = custom.rfind(':')
            && colon > 0
            && let Ok(port) = custom[colon + 1..].parse::<u16>()
            && port >= 1
        {
            let host = custom[..colon].trim();
            if !host.is_empty() {
                return (host.to_string(), port);
            }
        }
        (custom.to_string(), RelayLink::DEFAULT_PORT)
    }

    pub fn has_pending_phone(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.phone_session.is_some() || g.phone_snapshot.visible
    }

    pub fn has_active_share(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.active_share.is_some() || g.share_snapshot.visible
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).unavailable = unavailable;
    }

    /// Cancels the running transfer, if any (C# `_taskCts?.Cancel()`).
    pub fn cancel_active_transfer(&self) {
        let cancel = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active_transfer_cancel
            .clone();
        if let Some(c) = cancel {
            c.cancel();
        }
    }

    pub fn is_busy_transfer(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .busy_transfer
    }

    pub fn phone_state(&self) -> Option<PhoneUiSnapshot> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Some(g.phone_snapshot.clone())
    }

    pub fn share_state(&self) -> Option<ShareUiSnapshot> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Some(g.share_snapshot.clone())
    }

    pub fn on_settings_saved(&self, settings: &AppSettings) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut s = g.ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            s.beam = settings.beam;
            s.relay = settings.relay.clone();
            s.send_folders = settings.send_folders;
            s.beam_text = settings.beam_text;
            s.send_later = settings.send_later;
            s.shelf = settings.shelf.clone();
        }
        if g.active_share.is_some() {
            drop(g);
            self.refresh_share_targets();
        }
    }

    // ─── ShareView Targets & Drop/Pick Handling ──────────────────────────────

    pub fn handle_dropped_paths(&self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.active_share = Some(ActiveShare {
                paths: paths.to_vec(),
                is_text: false,
                picking: false,
            });
        }
        self.refresh_share_targets();
    }

    pub fn start_pick_share(&self, paths: Vec<PathBuf>, is_text: bool) {
        if paths.is_empty() {
            return;
        }
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.active_share = Some(ActiveShare {
                paths,
                is_text,
                picking: true,
            });
        }
        self.refresh_share_targets();
    }

    pub fn cancel_share(&self) {
        let (ctx, cleanup_text) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let txt_path = g
                .active_share
                .take()
                .filter(|s| s.is_text)
                .and_then(|s| s.paths.into_iter().next());
            g.share_snapshot = ShareUiSnapshot::default();
            (g.ctx.clone(), txt_path)
        };
        if let Some(p) = cleanup_text {
            let _ = fs::remove_file(p);
        }
        ctx.push_cmd(SocialCommand::ShareUiUpdated);
    }

    pub fn refresh_share_targets(&self) -> ShareUiSnapshot {
        let (ctx, snap) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(ref share) = g.active_share else {
                g.share_snapshot = ShareUiSnapshot::default();
                let snap = g.share_snapshot.clone();
                let ctx = g.ctx.clone();
                drop(g);
                ctx.push_cmd(SocialCommand::ShareUiUpdated);
                return snap;
            };

            let beam_on = g
                .ctx
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .beam;
            let friends_list = g.ctx.friends.friends();
            let own_devices = g.ctx.friends.own_devices_now();
            // Never let an unauthenticated LAN peer hide an authenticated OwnDevice;
            // instead, hide nearby LAN duplicates of our own authenticated account devices.
            let peers = filter_nearby_excluding_own(g.ctx.nearby.peers(), &own_devices);

            let what = if share.is_text {
                "the copied text".to_string()
            } else if share.paths.len() == 1 {
                let name = share.paths[0]
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "file".to_string());
                format!("“{name}”")
            } else {
                format!("{} files", share.paths.len())
            };

            let title = if beam_on {
                format!("Send {what}")
            } else {
                what
            };

            let online_count = friends_list
                .iter()
                .filter(|f| g.ctx.friends.is_online(f))
                .count();

            let hint = if share.picking {
                if beam_on {
                    "Click where it should go.".to_string()
                } else {
                    "Click Shelf to keep it here.".to_string()
                }
            } else if !beam_on {
                "Drop it on Shelf to keep it here and drag it out later.".to_string()
            } else if !friends_list.is_empty() {
                let suffix = match online_count {
                    0 => String::new(),
                    1 => " One friend is online.".to_string(),
                    n => format!(" {n} friends are online."),
                };
                format!("Drop it on a friend, on someone nearby, or on Code.{suffix}")
            } else if peers.is_empty() {
                "No one with Holm on this network – drop it on Code to send it anywhere."
                    .to_string()
            } else {
                "Drop it on a person, or on Code to send it anywhere.".to_string()
            };

            let mut targets = Vec::new();
            for f in &friends_list {
                targets.push(ShareTargetEntry {
                    id: format!("friend:{}", f.key),
                    label: f.name.clone(),
                    kind: "friend".to_string(),
                    glyph: None,
                    color_hex: f.color.clone(),
                    online: g.ctx.friends.is_online(f),
                    is_friend: true,
                });
            }
            for dev in &own_devices {
                targets.push(ShareTargetEntry {
                    id: format!("device:{}", dev.id),
                    label: dev.name.clone(),
                    kind: "device".to_string(),
                    glyph: None,
                    color_hex: None,
                    online: true,
                    is_friend: false,
                });
            }
            for peer in peers.into_iter().take(6) {
                let label = if peer.authenticated {
                    peer.name.clone()
                } else {
                    format!("{} (LAN)", peer.name)
                };
                targets.push(ShareTargetEntry {
                    id: format!("nearby:{}", peer.id),
                    label,
                    kind: "nearby".to_string(),
                    glyph: None,
                    color_hex: None,
                    online: true,
                    is_friend: false,
                });
            }
            if beam_on {
                targets.push(ShareTargetEntry {
                    id: "phone".to_string(),
                    label: "Phone".to_string(),
                    kind: "phone".to_string(),
                    glyph: Some("\u{E8EA}".to_string()),
                    color_hex: Some(PHONE_INDIGO.to_string()),
                    online: true,
                    is_friend: false,
                });
            }
            targets.push(ShareTargetEntry {
                id: "shelf".to_string(),
                label: "Shelf".to_string(),
                kind: "shelf".to_string(),
                glyph: Some("\u{E7B8}".to_string()),
                color_hex: Some(SHELF_GRAY.to_string()),
                online: true,
                is_friend: false,
            });
            if beam_on {
                targets.push(ShareTargetEntry {
                    id: "code".to_string(),
                    label: "Code".to_string(),
                    kind: "code".to_string(),
                    glyph: Some("\u{E72D}".to_string()),
                    color_hex: Some(SHARE_BLUE.to_string()),
                    online: true,
                    is_friend: false,
                });
            }

            g.share_snapshot = ShareUiSnapshot {
                visible: true,
                title,
                hint,
                targets,
            };
            (g.ctx.clone(), g.share_snapshot.clone())
        };
        ctx.push_cmd(SocialCommand::ShareUiUpdated);
        snap
    }

    pub fn on_files_picked(&self, tag: &str, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if tag == "beam-send" || tag.starts_with("beam") {
            self.start_pick_share(paths, false);
        }
    }

    /// Dispatches a user pick/drop onto a Share target (`"shelf"`, `"phone"`, `"code"`,
    /// `"friend:<key>"`, `"device:<id>"`, `"nearby:<id>"`).
    pub fn send_to_target(&self, target_id: &str) {
        let (ctx, share) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            // One task at a time: a second would share the running one's card and cancel (C# SendTo).
            if g.busy_transfer {
                return;
            }
            let Some(s) = g.active_share.take() else {
                return;
            };
            g.share_snapshot = ShareUiSnapshot::default();
            (g.ctx.clone(), s)
        };
        ctx.push_cmd(SocialCommand::ShareUiUpdated);

        if target_id == "shelf" {
            if share.is_text {
                if let Some(p) = share.paths.first() {
                    let _ = fs::remove_file(p);
                }
                ctx.push_cmd(SocialCommand::ShowPeek {
                    glyph: Some("\u{E7B8}".to_string()),
                    title: "A text can't go on the shelf".to_string(),
                    subtitle: String::new(),
                    duration_s: 3.0,
                });
                return;
            }
            let added = {
                let mut s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
                let str_paths: Vec<String> = share
                    .paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                Shelf::add(&mut s.shelf, str_paths)
            };
            ctx.push_cmd(SocialCommand::SettingsMutated);
            let count = ctx.settings.lock().unwrap_or_else(|e| e.into_inner()).shelf.len();
            let (title, subtitle) = shelf_peek(added, count);
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E7B8}".to_string()),
                title,
                subtitle,
                duration_s: 2.5,
            });
            return;
        }

        let (beam_on, send_folders) = {
            let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            (s.beam, s.send_folders)
        };
        if !beam_on {
            if share.is_text {
                for p in &share.paths {
                    let _ = fs::remove_file(p);
                }
            }
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E7B8}".to_string()),
                title: "Drop it on “Shelf” to keep it here".to_string(),
                subtitle: String::new(),
                duration_s: 3.0,
            });
            return;
        }

        let has_dir = share.paths.iter().any(|p| p.is_dir());
        if has_dir && !send_folders {
            if share.is_text {
                for p in &share.paths {
                    let _ = fs::remove_file(p);
                }
            }
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E8B7}".to_string()),
                title: "Folders can't be sent – zip them first".to_string(),
                subtitle: "Enable Send folders in Settings › Beam".to_string(),
                duration_s: 3.5,
            });
            return;
        }

        let target = target_id.to_string();
        let ctrl = self.clone();
        let paths = share.paths;
        let is_text = share.is_text;

        if has_dir {
            ctrl.pack_and_send(paths, is_text, target);
        } else {
            ctrl.dispatch_prepared_send(paths, Vec::new(), is_text, target);
        }
    }

    fn pack_and_send(&self, paths: Vec<PathBuf>, is_text: bool, target: String) {
        let ctx = self.ctx();
        let temp_dir = ctx.beam_temp_dir();
        let cancel = CancelToken::new();
        let abort_flag = Arc::new(AtomicBool::new(false));
        let tag = next_tag("pack");

        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = true;
            g.active_transfer_cancel = Some(cancel.clone());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::CancelTransfer {
                    shown_at: Instant::now(),
                    cancel: cancel.clone(),
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), None);
        }

        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: "Zipping folder…".to_string(),
            detail: "Preparing files".to_string(),
            extra_label: Some("Cancel".to_string()),
            primary_label: None,
            secondary_label: Some("Cancel".to_string()),
            auto_hide_s: None,
        });

        let ctrl = self.clone();
        let abort_c = Arc::clone(&abort_flag);
        ctx.clone().spawn_async(async move {
            let cancel_watch = cancel.clone();
            let abort_watch = Arc::clone(&abort_c);
            tokio::spawn(async move {
                cancel_watch.cancelled().await;
                abort_watch.store(true, Ordering::Release);
            });

            let ctx_pack = ctrl.ctx();
            let tag_blocking = tag.clone();
            let res = tokio::task::spawn_blocking(move || -> std::io::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
                let mut out_paths = Vec::with_capacity(paths.len());
                let mut created_zips = Vec::new();
                for p in paths {
                    if p.is_dir() {
                        let last_prog = Arc::new(Mutex::new(Instant::now() - PROGRESS_THROTTLE));
                        let tag_p = tag_blocking.clone();
                        let ctx_p = ctx_pack.clone();
                        let mut cb = |frac: f64| {
                            let mut lp = last_prog.lock().unwrap_or_else(|e| e.into_inner());
                            if lp.elapsed() >= PROGRESS_THROTTLE || frac >= 1.0 {
                                *lp = Instant::now();
                                let pct = (frac * 100.0).round() as i32;
                                ctx_p.push_cmd(SocialCommand::ShowTask {
                                    tag: tag_p.clone(),
                                    title: "Zipping folder…".to_string(),
                                    detail: format!("{pct}%"),
                                    extra_label: Some("Cancel".to_string()),
                                    primary_label: None,
                                    secondary_label: Some("Cancel".to_string()),
                                    auto_hide_s: None,
                                });
                            }
                        };
                        match FolderPack::pack(&p, &temp_dir, Some(&mut cb), Some(&abort_c)) {
                            Ok((zip_path, _skipped)) => {
                                created_zips.push(zip_path.clone());
                                out_paths.push(zip_path);
                            }
                            Err(e) => {
                                FolderPack::forget(&created_zips, &temp_dir);
                                return Err(e);
                            }
                        }
                    } else {
                        out_paths.push(p);
                    }
                }
                Ok((out_paths, created_zips))
            })
            .await;

            {
                let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.busy_transfer = false;
                g.active_transfer_cancel = None;
                g.tasks.remove(&tag);
                if g.active_task_tag.as_deref() == Some(tag.as_str()) {
                    Self::clear_active_task_locked(&mut g);
                }
            }
            ctx.push_cmd(SocialCommand::HideTask);

            match res {
                Ok(Ok((prepared, zips))) => {
                    ctrl.dispatch_prepared_send(prepared, zips, is_text, target);
                }
                Ok(Err(e)) if e.kind() == std::io::ErrorKind::Interrupted => {
                    // User cancelled
                }
                Ok(Err(e)) => {
                    ctx.push_cmd(SocialCommand::ShowPeek {
                        glyph: Some("\u{E783}".to_string()),
                        title: "Couldn't zip folder".to_string(),
                        subtitle: e.to_string(),
                        duration_s: 4.0,
                    });
                }
                Err(_) => {}
            }
        });
    }

    fn dispatch_prepared_send(
        &self,
        paths: Vec<PathBuf>,
        temp_zips: Vec<PathBuf>,
        is_text: bool,
        target: String,
    ) {
        if target == "phone" {
            let mut temp_zips = temp_zips;
            if is_text {
                // The beamed text's temp file goes when the phone share stops (C# BeamText.cs).
                temp_zips.extend(paths.iter().cloned());
            }
            self.beam_to_phone(paths, temp_zips);
        } else if target == "code" {
            self.send_with_code(paths, temp_zips, is_text);
        } else if let Some(key) = target.strip_prefix("friend:") {
            self.send_to_friend(key, paths, temp_zips, is_text, None);
        } else if let Some(dev_id) = target.strip_prefix("device:") {
            self.send_to_device(dev_id, paths, temp_zips, is_text);
        } else if let Some(peer_id) = target.strip_prefix("nearby:") {
            self.send_to_nearby(peer_id, paths, temp_zips, is_text);
        } else {
            let temp_dir = self.ctx().beam_temp_dir();
            FolderPack::forget(&temp_zips, &temp_dir);
            if is_text {
                for p in paths {
                    let _ = fs::remove_file(p);
                }
            }
        }
    }

    // ─── Send with ShareCode ─────────────────────────────────────────────────

    pub fn send_with_code(&self, paths: Vec<PathBuf>, temp_zips: Vec<PathBuf>, is_text: bool) {
        let ctx = self.ctx();
        let secret = ShareCode::new_secret();
        let Ok(code) = ShareCode::format(&secret) else {
            return;
        };
        let Ok(token) = ShareCode::relay_token(&secret) else {
            return;
        };
        let Ok(key) = ShareCode::key(&secret) else {
            return;
        };

        let (relay_host, relay_port) = {
            let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            Self::relay_endpoint(&s)
        };
        let sender_name = ctx.friends.my_name();

        let cancel = CancelToken::new();
        let tag = next_tag("send-code");
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = true;
            g.active_transfer_cancel = Some(cancel.clone());
            g.active_temp_zips.extend(temp_zips.iter().cloned());
            g.last_outgoing_code = Some(code.clone());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::CancelTransfer {
                    shown_at: Instant::now(),
                    cancel: cancel.clone(),
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), None);
        }

        ctx.push_cmd(SocialCommand::CopyToClipboard(format!("Holm Beam code: {code}")));
        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: "Code copied – waiting for receiver".to_string(),
            detail: code.clone(),
            extra_label: Some("Cancel".to_string()),
            primary_label: None,
            secondary_label: Some("Cancel".to_string()),
            auto_hide_s: None,
        });

        let ctrl = self.clone();
        ctx.clone().spawn_async(async move {
            let stream_res = RelayLink::connect_with_retry(
                &relay_host,
                relay_port,
                &token,
                SHARE_CODE_SEND_PATIENCE,
                RelayLink::DEFAULT_RETRY_DELAY,
                &cancel,
            )
            .await;

            match stream_res {
                Ok(stream) => match SecureChannel::new(stream, &*key, true, None, true) {
                    Ok(ch) => match ctrl
                        .run_send_on_channel(&ch, None, &sender_name, &paths, is_text, &tag, &cancel)
                        .await
                    {
                        Ok(true) => {}
                        Ok(false) => {}
                        Err(e) if !cancel.is_cancelled() => {
                            ctrl.show_finished_task(
                                &next_tag("send-err"),
                                "\u{E783} Couldn't send",
                                describe_transfer_error(&e),
                                None,
                                10.0,
                            );
                        }
                        Err(_) => ctrl.clear_task_tag(&tag, true),
                    },
                    Err(e) => {
                        ctrl.clear_task_tag(&tag, true);
                        if !cancel.is_cancelled() {
                            ctrl.show_finished_task(
                                &next_tag("send-err"),
                                "\u{E783} Couldn't send",
                                describe_channel_error(&e),
                                None,
                                10.0,
                            );
                        }
                    }
                },
                Err(_) if !cancel.is_cancelled() => {
                    ctrl.show_finished_task(
                        &next_tag("expired"),
                        "\u{E916} The code expired",
                        "No one entered it within 15 minutes",
                        None,
                        8.0,
                    );
                }
                Err(_) => {
                    ctrl.clear_task_tag(&tag, true);
                }
            }

            ctrl.finish_outgoing_cleanup(&temp_zips, is_text, &paths);
        });
    }

    // ─── Send to Friend / OwnDevice / SendLater ──────────────────────────────

    pub fn send_to_friend(
        &self,
        friend_key: &str,
        paths: Vec<PathBuf>,
        temp_zips: Vec<PathBuf>,
        is_text: bool,
        queued_id: Option<String>,
    ) {
        let ctx = self.ctx();
        let Some(friend) = ctx.friends.find(friend_key) else {
            FolderPack::forget(&temp_zips, &ctx.beam_temp_dir());
            return;
        };

        let secret = ShareCode::new_secret();
        let Ok(token) = ShareCode::relay_token(&secret) else {
            return;
        };
        let Ok(key) = ShareCode::key(&secret) else {
            return;
        };

        let ((relay_host, relay_port), send_later_on) = {
            let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            (Self::relay_endpoint(&s), s.send_later)
        };
        let sender_name = ctx.friends.my_name();

        let cancel = CancelToken::new();
        let tag = next_tag("send-friend");
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = true;
            g.active_transfer_cancel = Some(cancel.clone());
            g.active_temp_zips.extend(temp_zips.iter().cloned());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::CancelTransfer {
                    shown_at: Instant::now(),
                    cancel: cancel.clone(),
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), None);
        }

        if queued_id.is_none() {
            ctx.push_cmd(SocialCommand::ShowTask {
                tag: tag.clone(),
                title: format!("Sending to {}…", friend.name),
                detail: "Waiting for them to accept".to_string(),
                extra_label: Some("Cancel".to_string()),
                primary_label: None,
                secondary_label: Some("Cancel".to_string()),
                auto_hide_s: None,
            });
        }

        let ctrl = self.clone();
        ctx.clone().spawn_async(async move {
            let invite_fut = ctx.friends.invite_to_files_async(&friend, &secret, &cancel);
            let relay_fut = RelayLink::connect_with_retry(
                &relay_host,
                relay_port,
                &token,
                FriendsService::SEND_PATIENCE,
                RelayLink::DEFAULT_RETRY_DELAY,
                &cancel,
            );

            let (inv_res, rel_res) = tokio::join!(invite_fut, relay_fut);
            let mut sent_ok = false;
            let mut declined = false;
            let mut no_show = false;
            let mut transfer_err: Option<String> = None;

            match (inv_res, rel_res) {
                (Ok(()), Ok(stream)) => match SecureChannel::new(stream, &*key, true, None, true) {
                    Ok(ch) => match ctrl
                        .run_send_on_channel(
                            &ch,
                            Some(&friend.name),
                            &sender_name,
                            &paths,
                            is_text,
                            &tag,
                            &cancel,
                        )
                        .await
                    {
                        Ok(done) => {
                            sent_ok = done;
                            declined = !done;
                        }
                        Err(e) => transfer_err = Some(describe_transfer_error(&e)),
                    },
                    Err(e) => transfer_err = Some(describe_channel_error(&e)),
                },
                (Err(e), _) => transfer_err = Some(describe_sharing_error(&e)),
                (Ok(()), Err(RelayError::Unreachable)) | (Ok(()), Err(RelayError::Closed)) => {
                    no_show = true;
                }
                (Ok(()), Err(e)) => transfer_err = Some(describe_relay_error(&e)),
            }

            // Delivered, or they said no: either way it leaves the queue (C# Beam.cs).
            if sent_ok || declined {
                if let Some(qid) = queued_id {
                    ctrl.remove_queued_send(&qid);
                }
                ctrl.finish_outgoing_cleanup(&temp_zips, is_text, &paths);
                return;
            }

            if cancel.is_cancelled() {
                ctrl.clear_task_tag(&tag, true);
                ctrl.finish_outgoing_cleanup(&temp_zips, is_text, &paths);
                return;
            }

            // Only a no-show waits for later; any other failure says why (C# Beam.cs).
            if let Some(err_detail) = transfer_err.filter(|_| !no_show) {
                Diag::log(&format!("Couldn't send to {}: {err_detail}", friend.name));
                ctrl.clear_task_tag(&tag, false);
                ctrl.show_finished_task(
                    &next_tag("send-err"),
                    format!("\u{E783} {}", L10n::t("Couldn't send")),
                    err_detail,
                    None,
                    10.0,
                );
                ctrl.finish_outgoing_cleanup(&temp_zips, is_text, &paths);
                return;
            }

            // Their notch never came to the relay
            if queued_id.is_some() {
                ctx.friends.mark_offline(&friend);
                {
                    let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
                    g.busy_transfer = false;
                    g.active_transfer_cancel = None;
                    g.tasks.remove(&tag);
                    if g.active_task_tag.as_deref() == Some(tag.as_str()) {
                        Self::clear_active_task_locked(&mut g);
                    }
                }
                ctx.push_cmd(SocialCommand::HideTask);
                return;
            }

            if send_later_on {
                let queued = ctrl.enqueue_send_later(&friend, &paths, is_text);
                ctx.friends.tell_waiting(&friend);
                let cancel_tag = next_tag("later");
                {
                    let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
                    g.busy_transfer = false;
                    g.active_transfer_cancel = None;
                    g.tasks.remove(&tag);
                    g.tasks.insert(
                        cancel_tag.clone(),
                        TaskActionEntry::CancelSendLater { id: queued.id },
                    );
                    Self::set_active_task_locked(&mut g, cancel_tag.clone(), Some(8.0));
                }
                ctx.push_cmd(SocialCommand::ShowTask {
                    tag: cancel_tag,
                    title: format!("Couldn't reach {} right now", friend.name),
                    detail: "It goes once you're both online".to_string(),
                    extra_label: Some("Don't send".to_string()),
                    primary_label: Some("Don't send".to_string()),
                    secondary_label: None,
                    auto_hide_s: Some(8.0),
                });
                ctx.push_cmd(SocialCommand::SettingsMutated);
                return;
            }

            ctrl.show_finished_task(
                &next_tag("unreach"),
                format!("\u{E916} {}", L10n::format_str("{0} isn't available", &[&friend.name])),
                L10n::t("They're offline or Holm is closed"),
                None,
                6.0,
            );
            ctrl.finish_outgoing_cleanup(&temp_zips, is_text, &paths);
        });
    }

    pub fn send_to_device(
        &self,
        device_id: &str,
        paths: Vec<PathBuf>,
        temp_zips: Vec<PathBuf>,
        is_text: bool,
    ) {
        let ctx = self.ctx();
        let Some(device) = ctx
            .friends
            .own_devices_now()
            .into_iter()
            .find(|d| d.id == device_id)
        else {
            FolderPack::forget(&temp_zips, &ctx.beam_temp_dir());
            return;
        };

        let secret = ShareCode::new_secret();
        let Ok(token) = ShareCode::relay_token(&secret) else {
            return;
        };
        let Ok(key) = ShareCode::key(&secret) else {
            return;
        };

        let (relay_host, relay_port) = {
            let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            Self::relay_endpoint(&s)
        };
        let sender_name = ctx.friends.my_name();

        let cancel = CancelToken::new();
        let tag = next_tag("send-device");
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = true;
            g.active_transfer_cancel = Some(cancel.clone());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::CancelTransfer {
                    shown_at: Instant::now(),
                    cancel: cancel.clone(),
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), None);
        }

        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: format!("Sending to {}…", device.name),
            detail: "Waiting for device".to_string(),
            extra_label: Some("Cancel".to_string()),
            primary_label: None,
            secondary_label: Some("Cancel".to_string()),
            auto_hide_s: None,
        });

        let ctrl = self.clone();
        ctx.clone().spawn_async(async move {
            let re_invite_cancel = cancel.child_token();
            let re_friends = ctx.friends.clone();
            let re_device = device.clone();
            let re_tok = re_invite_cancel.clone();
            // Re-send the device invitation after 10 s if the other PC hasn't reached the relay yet.
            let _re_task = tokio::spawn(async move {
                tokio::select! {
                    _ = re_tok.cancelled() => {}
                    _ = tokio::time::sleep(Duration::from_secs(10)) => {
                        let _ = re_friends.invite_device_async(&re_device, &secret, &re_tok).await;
                    }
                }
            });

            let inv = ctx.friends.invite_device_async(&device, &secret, &cancel);
            let rel = RelayLink::connect_with_retry(
                &relay_host,
                relay_port,
                &token,
                FriendsService::SEND_PATIENCE,
                RelayLink::DEFAULT_RETRY_DELAY,
                &cancel,
            );
            let (inv_res, rel_res) = tokio::join!(inv, rel);
            re_invite_cancel.cancel();

            let mut ok = false;
            let mut declined = false;
            let mut detail_err: Option<String> = None;
            if inv_res.is_ok()
                && let Ok(stream) = rel_res
            {
                match SecureChannel::new(stream, &*key, true, None, true) {
                    Ok(ch) => match ctrl
                        .run_send_on_channel(
                            &ch,
                            Some(&device.name),
                            &sender_name,
                            &paths,
                            is_text,
                            &tag,
                            &cancel,
                        )
                        .await
                    {
                        Ok(done) => {
                            ok = done;
                            declined = !done;
                        }
                        Err(e) => detail_err = Some(describe_transfer_error(&e)),
                    },
                    Err(e) => detail_err = Some(describe_channel_error(&e)),
                }
            }
            if !ok && !declined && !cancel.is_cancelled() {
                ctx.friends.ask_for_devices();
                let reason = detail_err.unwrap_or_else(|| {
                    format!(
                        "Holm isn't open there right now · Error {}",
                        ErrorCodes::PARTNER_NO_SHOW
                    )
                });
                ctrl.show_finished_task(
                    &next_tag("dev-fail"),
                    format!("\u{E916} Couldn't reach {}", device.name),
                    reason,
                    None,
                    10.0,
                );
            } else if !ok && !declined {
                ctrl.clear_task_tag(&tag, true);
            }
            ctrl.finish_outgoing_cleanup(&temp_zips, is_text, &paths);
        });
    }

    // ─── Send to Nearby Peer (Port 47811 + 6-digit SAS) ──────────────────────

    pub fn send_to_nearby(
        &self,
        peer_id: &str,
        paths: Vec<PathBuf>,
        temp_zips: Vec<PathBuf>,
        is_text: bool,
    ) {
        let ctx = self.ctx();
        let Some(peer) = ctx.nearby.peers().into_iter().find(|p| p.id == peer_id) else {
            FolderPack::forget(&temp_zips, &ctx.beam_temp_dir());
            return;
        };
        self.send_to_nearby_peer(peer, paths, temp_zips, is_text);
    }

    pub fn send_to_nearby_peer(
        &self,
        peer: NearbyPeer,
        paths: Vec<PathBuf>,
        temp_zips: Vec<PathBuf>,
        is_text: bool,
    ) {
        let ctx = self.ctx();
        let sender_name = ctx.friends.my_name();

        let cancel = CancelToken::new();
        let tag = next_tag("send-nearby");
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = true;
            g.active_transfer_cancel = Some(cancel.clone());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::CancelTransfer {
                    shown_at: Instant::now(),
                    cancel: cancel.clone(),
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), None);
        }

        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: format!("Connecting to {}…", peer.name),
            detail: "Local network".to_string(),
            extra_label: Some("Cancel".to_string()),
            primary_label: None,
            secondary_label: Some("Cancel".to_string()),
            auto_hide_s: None,
        });

        let ctrl = self.clone();
        ctx.clone().spawn_async(async move {
            match NearbyService::connect(&peer, &cancel).await {
                Ok(ch) => {
                    let detail = if !ch.is_authenticated()
                        && let Some(sas) = ch.verification_code()
                    {
                        format!("Check code {sas} · waiting for them to accept…")
                    } else {
                        "Waiting for them to accept…".to_string()
                    };
                    ctx.push_cmd(SocialCommand::ShowTask {
                        tag: tag.clone(),
                        title: format!("Sending to {}…", peer.name),
                        detail,
                        extra_label: Some("Cancel".to_string()),
                        primary_label: None,
                        secondary_label: Some("Cancel".to_string()),
                        auto_hide_s: None,
                    });
                    let send_res = ctrl
                        .run_send_on_channel(
                            &ch,
                            Some(&peer.name),
                            &sender_name,
                            &paths,
                            is_text,
                            &tag,
                            &cancel,
                        )
                        .await;
                    match send_res {
                        Ok(true) | Ok(false) => {}
                        Err(e) if !cancel.is_cancelled() => {
                            ctrl.show_finished_task(
                                &next_tag("nearby-err"),
                                "\u{E783} Couldn't send",
                                describe_transfer_error(&e),
                                None,
                                10.0,
                            );
                        }
                        Err(_) => ctrl.clear_task_tag(&tag, true),
                    }
                }
                Err(_) if !cancel.is_cancelled() => {
                    // AP/client isolation can block direct LAN TCP even when discovery succeeded:
                    // fall back to a uniquely matched authenticated friend via relay.
                    let friends = ctx.friends.friends();
                    if let Some(friend_fallback) =
                        FriendsService::find_unique_by_name(&friends, Some(&peer.name))
                    {
                        Diag::log(&format!(
                            "Nearby connect to {} failed; falling back to authenticated friend relay",
                            peer.name
                        ));
                        {
                            let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
                            g.busy_transfer = false;
                            g.active_transfer_cancel = None;
                            g.tasks.remove(&tag);
                            if g.active_task_tag.as_deref() == Some(tag.as_str()) {
                                Self::clear_active_task_locked(&mut g);
                            }
                        }
                        ctrl.send_to_friend(&friend_fallback.key, paths, temp_zips, is_text, None);
                        return;
                    }
                    ctrl.show_finished_task(
                        &next_tag("nearby-err"),
                        format!("\u{E916} {} isn't available", peer.name),
                        format!(
                            "Offline, Holm closed, or the offer didn't reach them · Error {}",
                            ErrorCodes::PARTNER_NO_SHOW
                        ),
                        None,
                        10.0,
                    );
                }
                Err(_) => {
                    ctrl.clear_task_tag(&tag, true);
                }
            }
            ctrl.finish_outgoing_cleanup(&temp_zips, is_text, &paths);
        });
    }

    /// `peer`: the receiver's name for the "declined" card, `None` for a code send.
    #[allow(clippy::too_many_arguments)]
    async fn run_send_on_channel(
        &self,
        channel: &SecureChannel,
        peer: Option<&str>,
        sender_name: &str,
        paths: &[PathBuf],
        is_text: bool,
        tag: &str,
        cancel: &CancelToken,
    ) -> Result<bool, TransferError> {
        let ctx = self.ctx();
        let last_prog = Arc::new(Mutex::new(Instant::now() - PROGRESS_THROTTLE));
        let tag_c = tag.to_string();
        let ctx_c = ctx.clone();
        let progress_cb: holm_core::sharing::file_transfer::ProgressCallback =
            Arc::new(move |frac: f64| {
                let mut lp = last_prog.lock().unwrap_or_else(|e| e.into_inner());
                if lp.elapsed() >= PROGRESS_THROTTLE || frac >= 1.0 {
                    *lp = Instant::now();
                    let pct = (frac * 100.0).round() as i32;
                    ctx_c.push_cmd(SocialCommand::ShowTask {
                        tag: tag_c.clone(),
                        title: "Sending…".to_string(),
                        detail: format!("{pct}%"),
                        extra_label: Some("Cancel".to_string()),
                        primary_label: None,
                        secondary_label: Some("Cancel".to_string()),
                        auto_hide_s: None,
                    });
                }
            });

        match FileTransfer::send_async(channel, sender_name, paths, Some(&progress_cb), cancel, is_text)
            .await
        {
            Ok(true) => {
                if !is_text {
                    let total_bytes: u64 = paths
                        .iter()
                        .filter_map(|p| fs::metadata(p).ok().map(|m| m.len()))
                        .sum();
                    let mb = (total_bytes / (1024 * 1024)) as i64;
                    let mut book = ctx.achievements.lock().unwrap_or_else(|e| e.into_inner());
                    book.add(AchievementBook::FILES_SENT, paths.len() as i64);
                    if mb > 0 {
                        book.add(AchievementBook::MEGABYTES_SENT, mb);
                    }
                }
                self.clear_task_tag(tag, true);
                ctx.push_cmd(SocialCommand::VerityCheer);
                ctx.push_cmd(SocialCommand::ShowPeek {
                    glyph: Some("\u{E73E}".to_string()),
                    title: "Sent!".to_string(),
                    subtitle: if is_text {
                        "Text beamed".to_string()
                    } else if paths.len() == 1 {
                        paths[0]
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    } else {
                        format!("{} files", paths.len())
                    },
                    duration_s: 3.5,
                });
                Ok(true)
            }
            Ok(false) => {
                self.clear_task_tag(tag, false);
                let title = match peer {
                    Some(name) => L10n::format_str("{0} declined", &[name]),
                    None => L10n::t("Your friend declined"),
                };
                self.show_finished_task(&next_tag("declined"), title, paths_summary(paths), None, 5.0);
                Ok(false)
            }
            Err(e) => {
                self.clear_task_tag(tag, false);
                Err(e)
            }
        }
    }

    fn finish_outgoing_cleanup(&self, temp_zips: &[PathBuf], is_text: bool, paths: &[PathBuf]) {
        let ctx = self.ctx();
        if !temp_zips.is_empty() {
            FolderPack::forget(temp_zips, &ctx.beam_temp_dir());
        }
        if is_text {
            for p in paths {
                let _ = fs::remove_file(p);
            }
        }
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.busy_transfer = false;
        g.active_transfer_cancel = None;
        g.active_temp_zips.retain(|z| !temp_zips.contains(z));
    }

    // ─── Receive (ShareCode, Friend Offer, Nearby Incoming) ──────────────────

    /// Receives with the code on the clipboard now, never one remembered from earlier (C# Beam.cs).
    pub fn receive_copied_code(&self) {
        let (ctx, busy, text, own) = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (
                g.ctx.clone(),
                g.busy_transfer,
                g.clipboard_text.clone(),
                g.last_outgoing_code.clone(),
            )
        };
        if busy {
            return;
        }
        let Some((_, code)) = ShareCode::try_find(text.as_deref()) else {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E8D7}".to_string()),
                title: "Copy your friend's Holm code first".to_string(),
                subtitle: String::new(),
                duration_s: 3.0,
            });
            return;
        };
        if own.as_deref() == Some(code.as_str()) {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E8D7}".to_string()),
                title: "That's your own code – send it to a friend".to_string(),
                subtitle: String::new(),
                duration_s: 3.0,
            });
            return;
        }
        self.receive_with_code(&code);
    }

    pub fn receive_with_code(&self, raw_text: &str) {
        let Some((secret, code)) = ShareCode::try_find(Some(raw_text)) else {
            self.ctx().push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E8D7}".to_string()),
                title: "No Beam code found".to_string(),
                subtitle: String::new(),
                duration_s: 3.0,
            });
            return;
        };
        let Ok(token) = ShareCode::relay_token(&secret) else {
            return;
        };
        let Ok(key) = ShareCode::key(&secret) else {
            return;
        };
        let ctx = self.ctx();
        let (relay_host, relay_port) = {
            let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            Self::relay_endpoint(&s)
        };

        let cancel = CancelToken::new();
        let tag = next_tag("recv-code");
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = true;
            g.active_transfer_cancel = Some(cancel.clone());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::CancelTransfer {
                    shown_at: Instant::now(),
                    cancel: cancel.clone(),
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), None);
        }

        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: "Connecting…".to_string(),
            detail: code,
            extra_label: Some("Cancel".to_string()),
            primary_label: None,
            secondary_label: Some("Cancel".to_string()),
            auto_hide_s: None,
        });

        let ctrl = self.clone();
        ctx.clone().spawn_async(async move {
            match RelayLink::connect_with_retry(
                &relay_host,
                relay_port,
                &token,
                SHARE_CODE_RECEIVE_PATIENCE,
                RelayLink::DEFAULT_RETRY_DELAY,
                &cancel,
            )
            .await
            {
                Ok(stream) => {
                    ctrl.clear_task_tag(&tag, false);
                    if let Ok(ch) = SecureChannel::new(stream, &*key, false, None, true) {
                        ctrl.receive_on_channel(&ch, "Someone", &cancel).await;
                    } else {
                        ctx.push_cmd(SocialCommand::HideTask);
                    }
                }
                Err(_) if !cancel.is_cancelled() => {
                    ctrl.show_finished_task(
                        &next_tag("recv-timeout"),
                        "\u{E916} Couldn't connect",
                        "Check the code and try again",
                        None,
                        5.0,
                    );
                }
                Err(_) => {
                    ctrl.clear_task_tag(&tag, true);
                }
            }
            let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = false;
            g.active_transfer_cancel = None;
        });
    }

    async fn decline_on_relay(
        relay_host: String,
        relay_port: u16,
        token: Vec<u8>,
        key: impl AsRef<[u8]>,
        downloads: PathBuf,
        sharing_system: Arc<PlatformSharingSystem>,
    ) {
        let Ok(_slot) = DECLINE_SLOTS.try_acquire() else {
            return;
        };
        let cancel = CancelToken::new();
        let declining = async {
            if let Ok(stream) = RelayLink::connect(&relay_host, relay_port, &token, &cancel).await
                && let Ok(ch) = SecureChannel::new(stream, key.as_ref(), false, None, true)
            {
                let decide: holm_core::sharing::file_transfer::DecideCallback =
                    Box::new(|_, _| Box::pin(async { false }));
                let folder_for: holm_core::sharing::file_transfer::FolderForCallback =
                    Box::new(move |_| downloads.clone());
                let _ = FileTransfer::receive_with_options(
                    &ch,
                    decide,
                    folder_for,
                    None,
                    sharing_system,
                    TransferTimeouts::default(),
                    &cancel,
                )
                .await;
            }
        };
        if tokio::time::timeout(DECLINE_TIMEOUT, declining).await.is_err() {
            cancel.cancel();
            Diag::log("Couldn't decline: timed out");
        }
    }

    /// Invoked from `FriendsCallbacks::on_files_offered`. Must never block caller.
    pub fn on_files_offered(&self, friend: Friend, secret: Vec<u8>) {
        if secret.len() != ShareCode::SECRET_LENGTH {
            return;
        }
        let Ok(token) = ShareCode::relay_token(&secret) else {
            return;
        };
        let Ok(key) = ShareCode::key(&secret) else {
            return;
        };

        let ctx = self.ctx();
        if !ctx.friends.is_me(&friend)
            && ctx
                .friends
                .guard()
                .is_offer_in_cooldown(&friend.key, Timestamp::now().as_second())
        {
            Diag::log(&format!(
                "Ignoring file offer from {}: in offer cooldown",
                friend.name
            ));
            return;
        }
        let (beam_on, (relay_host, relay_port)) = {
            let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            (s.beam, Self::relay_endpoint(&s))
        };

        let should_decline = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.ctx.selftest_mode
                || !beam_on
                || g.unavailable
                || g.busy_transfer
                || g.phone_session.is_some()
            {
                true
            } else {
                g.busy_transfer = true;
                false
            }
        };

        if should_decline {
            if !ctx.selftest_mode {
                let dl = ctx.platform.shell.downloads_folder();
                let sys = ctx.sharing_system.clone();
                ctx.clone().spawn_async(async move {
                    Self::decline_on_relay(
                        relay_host,
                        relay_port,
                        token.to_vec(),
                        key,
                        dl,
                        sys,
                    )
                    .await;
                });
            }
            return;
        }

        let auto_accept = ctx.friends.is_me(&friend);
        let cancel = CancelToken::new();
        let tag = next_tag("recv-connect");
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.active_transfer_cancel = Some(cancel.clone());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::CancelTransfer {
                    shown_at: Instant::now(),
                    cancel: cancel.clone(),
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), None);
        }
        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: L10n::format_str("{0} is sending you something", &[&friend.name]),
            detail: L10n::t("Connecting…"),
            extra_label: Some("Cancel".to_string()),
            primary_label: None,
            secondary_label: Some("Cancel".to_string()),
            auto_hide_s: None,
        });
        let ctrl = self.clone();
        let spawned = ctx.clone().spawn_async(async move {
            let link = RelayLink::connect_with_retry(
                &relay_host,
                relay_port,
                &token,
                FRIEND_RECEIVE_PATIENCE,
                RelayLink::DEFAULT_RETRY_DELAY,
                &cancel,
            )
            .await;
            ctrl.clear_task_tag(&tag, false);
            if link.is_err() {
                if cancel.is_cancelled() {
                    ctrl.ctx().push_cmd(SocialCommand::HideTaskIfTag(tag.clone()));
                } else {
                    ctrl.show_finished_task(
                        &next_tag("recv-gone"),
                        L10n::format_str("{0} is gone", &[&friend.name]),
                        L10n::t("They cancelled or went offline"),
                        None,
                        5.0,
                    );
                }
            }
            if let Ok(stream) = link
                && let Ok(ch) = SecureChannel::new(stream, &*key, false, None, true)
            {
                // Same-account PCs accept non-dangerous files automatically.
                if ctrl
                    .receive_on_channel_with_options(&ch, &friend.name, true, auto_accept, &cancel)
                    .await
                {
                    ctrl.ctx()
                        .friends
                        .guard()
                        .record_offer_declined(&friend.key, Timestamp::now().as_second());
                }
            }
            let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = false;
            g.active_transfer_cancel = None;
        });
        if !spawned {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = false;
        }
    }

    /// Invoked from `NearbyService::set_incoming`. Must never block caller.
    pub fn on_nearby_incoming(&self, channel: SecureChannel, peer_name: String) {
        let ctrl = self.clone();
        let ctx = self.ctx();
        let beam_on = {
            let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            s.beam
        };
        // Only a valid offer takes the notch (C# OnNearbyIncoming): busy is claimed then.
        if ctx.selftest_mode || !beam_on {
            if !ctx.selftest_mode {
                let dl = ctx.platform.shell.downloads_folder();
                let sys = ctx.sharing_system.clone();
                ctx.clone().spawn_async(async move {
                    let cancel = CancelToken::new();
                    let decide: holm_core::sharing::file_transfer::DecideCallback =
                        Box::new(|_, _| Box::pin(async { false }));
                    let folder_for: holm_core::sharing::file_transfer::FolderForCallback =
                        Box::new(move |_| dl.clone());
                    let _ = FileTransfer::receive_with_options(
                        &channel,
                        decide,
                        folder_for,
                        None,
                        sys,
                        TransferTimeouts::default(),
                        &cancel,
                    )
                    .await;
                });
            }
            return;
        }

        ctx.clone().spawn_async(async move {
            let cancel = CancelToken::new();
            let declined = ctrl.receive_lan_offer(&channel, &peer_name, &cancel).await;
            if declined {
                // `peer_name` is the address the connection came from.
                ctrl.ctx().nearby.record_declined_text(&peer_name);
            }
        });
    }

    /// A LAN connection: claims the busy slot once its offer arrives, and says no when busy.
    async fn receive_lan_offer(&self, channel: &SecureChannel, peer_label: &str, cancel: &CancelToken) -> bool {
        self.receive_inner(channel, peer_label, false, false, true, cancel).await
    }

    pub async fn receive_on_channel(
        &self,
        channel: &SecureChannel,
        peer_label: &str,
        cancel: &CancelToken,
    ) {
        self.receive_on_channel_with_options(channel, peer_label, false, false, cancel)
            .await;
    }

    /// Returns true when the offer was turned down here (asked and not accepted).
    /// `known_sender`: `peer_label` is our stored name for the peer (friend or own PC), shown
    /// instead of the name the sender put in the offer.
    pub async fn receive_on_channel_with_options(
        &self,
        channel: &SecureChannel,
        peer_label: &str,
        known_sender: bool,
        auto_accept: bool,
        cancel: &CancelToken,
    ) -> bool {
        self.receive_inner(channel, peer_label, known_sender, auto_accept, false, cancel)
            .await
    }

    async fn receive_inner(
        &self,
        channel: &SecureChannel,
        peer_label: &str,
        known_sender: bool,
        auto_accept: bool,
        claim_on_offer: bool,
        cancel: &CancelToken,
    ) -> bool {
        let ctx = self.ctx();
        // Set once an offer was read; failures before that (a stray connection) stay quiet.
        let offer_seen = Arc::new(AtomicBool::new(false));
        let offer_seen_set = Arc::clone(&offer_seen);
        let sas = if !channel.is_authenticated() {
            channel.verification_code().map(str::to_string)
        } else {
            None
        };
        let downloads = ctx.platform.shell.downloads_folder();
        let beam_temp = ctx.beam_temp_dir();
        let beam_text_enabled = ctx
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .beam_text;

        let ctrl_ask = self.clone();
        let peer_owned = peer_label.to_string();
        let sas_clone = sas.clone();
        // The name shown after the transfer: ours for a known peer, else the offer's.
        let sender_name = Arc::new(Mutex::new(peer_label.to_string()));
        let sender_name_set = Arc::clone(&sender_name);
        let decide: holm_core::sharing::file_transfer::DecideCallback =
            Box::new(move |mut offer, decision_cancel| {
                Box::pin(async move {
                    if claim_on_offer {
                        let mut g = ctrl_ask.inner.lock().unwrap_or_else(|e| e.into_inner());
                        let beam_on = g.ctx.settings.lock().unwrap_or_else(|e| e.into_inner()).beam;
                        if !beam_on || g.unavailable || g.busy_transfer || g.phone_session.is_some() {
                            return false;
                        }
                        g.busy_transfer = true;
                    }
                    offer_seen_set.store(true, Ordering::Release);
                    if known_sender || offer.sender.trim().is_empty() {
                        offer.sender = peer_owned.clone();
                    }
                    *sender_name_set.lock().unwrap_or_else(|e| e.into_inner()) =
                        offer.sender.clone();
                    let require_prompt = !auto_accept
                        || (!offer.is_text
                            && offer.files.iter().any(|f| {
                                SharingGuards::is_dangerous_or_extensionless_file(Some(&f.name))
                            }));
                    if !require_prompt {
                        return true;
                    }
                    ctrl_ask
                        .ask_async(
                            &offer,
                            sas_clone.as_deref(),
                            beam_text_enabled,
                            decision_cancel,
                        )
                        .await
                })
            });

        let folder_for: holm_core::sharing::file_transfer::FolderForCallback =
            Box::new(move |offer| {
                if offer.is_text && beam_text_enabled {
                    beam_temp
                } else {
                    downloads
                }
            });

        let prog_tag = next_tag("recv-prog");
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.tasks.insert(
                prog_tag.clone(),
                TaskActionEntry::CancelTransfer {
                    shown_at: Instant::now(),
                    cancel: cancel.clone(),
                },
            );
        }
        let last_prog = Arc::new(Mutex::new(Instant::now() - PROGRESS_THROTTLE));
        let ctx_p = ctx.clone();
        let prog_tag_cb = prog_tag.clone();
        let prog_cb: holm_core::sharing::file_transfer::ProgressCallback = Arc::new(move |frac| {
            let mut lp = last_prog.lock().unwrap_or_else(|e| e.into_inner());
            if lp.elapsed() >= PROGRESS_THROTTLE || frac >= 1.0 {
                *lp = Instant::now();
                let pct = (frac * 100.0).round() as i32;
                ctx_p.push_cmd(SocialCommand::ShowTask {
                    tag: prog_tag_cb.clone(),
                    title: "Receiving…".to_string(),
                    detail: format!("{pct}%"),
                    extra_label: Some("Cancel".to_string()),
                    primary_label: None,
                    secondary_label: Some("Cancel".to_string()),
                    auto_hide_s: None,
                });
            }
        });

        let res = FileTransfer::receive_with_options(
            channel,
            decide,
            folder_for,
            Some(&prog_cb),
            ctx.sharing_system.clone(),
            TransferTimeouts::default(),
            cancel,
        )
        .await;

        self.clear_task_tag(&prog_tag, false);
        let offer_seen = offer_seen.load(Ordering::Acquire);
        if claim_on_offer && offer_seen {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.busy_transfer = false;
            g.active_transfer_cancel = None;
        }
        let peer_label = sender_name.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let peer_label = peer_label.as_str();

        let declined = offer_seen && matches!(res, Ok(None));
        match res {
            Ok(Some(saved)) if !saved.is_empty() => {
                if saved.len() == 1
                    && beam_text_enabled
                    && SendLater::is_holms_own(&saved[0], &ctx.beam_temp_dir())
                {
                    self.take_beamed_text(&saved[0], peer_label);
                    return false;
                }
                self.finish_received(&saved, peer_label);
            }
            // Turned down unasked (busy): the running task keeps its card.
            Ok(Some(_)) | Ok(None) if offer_seen => {
                ctx.push_cmd(SocialCommand::HideTask);
            }
            Ok(_) => {}
            Err(TransferError::SenderCancelled) => {
                self.show_finished_task(
                    &next_tag("sender-cancel"),
                    "Sender cancelled",
                    "They cancelled before you responded",
                    None,
                    5.0,
                );
            }
            Err(TransferError::Cancelled) => {
                ctx.push_cmd(SocialCommand::HideTask);
            }
            Err(e) if !offer_seen => {
                Diag::log(&format!("Incoming dropped before offer: {e}"));
                ctx.push_cmd(SocialCommand::HideTaskIfTag(prog_tag.clone()));
            }
            Err(e) => {
                let msg = describe_transfer_error(&e);
                Diag::log(&format!("Couldn't receive: {msg}: {e}"));
                // Long enough to read (or photograph) the code (C# Beam.cs Fail).
                self.show_finished_task(
                    &next_tag("recv-err"),
                    L10n::t("Couldn't receive"),
                    msg,
                    None,
                    10.0,
                );
            }
        }
        declined
    }

    /// Prompts user via `ShowTask` + `PlayIncomingFileWav` with 60s timeout and 600ms cancel guard.
    pub async fn ask_async(
        &self,
        offer: &ShareOffer,
        sas: Option<&str>,
        beam_text_enabled: bool,
        cancel: CancelToken,
    ) -> bool {
        let ctx = self.ctx();
        let is_copy_text = offer.is_text && beam_text_enabled;
        let accept_label = if is_copy_text { "Copy" } else { "Accept" };
        let (title, mut detail) = ask_texts(offer, sas.is_some(), is_copy_text);
        if let Some(code) = sas
            && !code.is_empty()
        {
            detail = L10n::format_str("Code {0} · {1}", &[code, &detail]);
        }

        let tag = next_tag("ask");
        let (tx, rx) = oneshot::channel();
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::Decision {
                    shown_at: Instant::now(),
                    tx,
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), None);
        }

        ctx.push_cmd(SocialCommand::PlayIncomingFileWav);
        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title,
            detail,
            extra_label: Some(accept_label.to_string()),
            primary_label: Some(accept_label.to_string()),
            secondary_label: Some("Decline".to_string()),
            auto_hide_s: None,
        });
        ctx.push_cmd(SocialCommand::RequestNotchApply);

        let accepted = tokio::select! {
            _ = cancel.cancelled() => false,
            _ = tokio::time::sleep(ASK_TIMEOUT) => false,
            res = rx => res.unwrap_or(false),
        };

        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.tasks.remove(&tag);
            if g.active_task_tag.as_deref() == Some(tag.as_str()) {
                g.active_task_tag = None;
            }
        }
        if !accepted {
            ctx.push_cmd(SocialCommand::HideTask);
        }
        accepted
    }

    fn finish_received(&self, saved: &[PathBuf], sender: &str) {
        let first_name = saved
            .first()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str());
        let dangerous = saved
            .first()
            .is_none_or(|first| SharingGuards::is_dangerous_received_file(first.to_str()));
        // Safe files offer Open and Show, risky ones only Show (C# `FinishReceivedAsync`).
        let primary = if dangerous { "Show" } else { "Open" };
        let secondary = (!dangerous).then_some("Show");

        let tag = next_tag("done-recv");
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::CompletedFiles {
                    paths: saved.to_vec(),
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), Some(8.0));
        }
        let name = first_name.unwrap_or("file");
        let title = if saved.len() == 1 {
            L10n::format_str("Saved {0}", &[name])
        } else {
            L10n::format_str("Saved {0} +{1} more", &[name, &(saved.len() - 1).to_string()])
        };
        self.ctx().push_cmd(SocialCommand::ShowTask {
            tag,
            title: format!("\u{E73E} {title}"),
            detail: L10n::format_str("From {0} · in Downloads", &[sender]),
            extra_label: Some(primary.to_string()),
            primary_label: Some(primary.to_string()),
            secondary_label: secondary.map(str::to_string),
            auto_hide_s: Some(8.0),
        });
    }

    fn show_finished_task(
        &self,
        tag: &str,
        title: impl Into<String>,
        detail: impl Into<String>,
        btn: Option<&str>,
        auto_hide_s: f64,
    ) {
        let ctx = self.ctx();
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            Self::set_active_task_locked(&mut g, tag.to_string(), Some(auto_hide_s));
        }
        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.to_string(),
            title: title.into(),
            detail: detail.into(),
            extra_label: btn.map(str::to_string),
            primary_label: btn.map(str::to_string),
            secondary_label: None,
            auto_hide_s: Some(auto_hide_s),
        });
    }

    // ─── Task Actions (with 600ms Cancel Guard & Dangerous Ext Guard) ────────

    pub fn on_task_action(&self, tag: &str, action_index: usize) {
        #[allow(clippy::large_enum_variant)] // a friend card with its pinned safety number
        enum ActionWork {
            None,
            OpenOrReveal(Vec<PathBuf>),
            Reveal(Vec<PathBuf>),
            CancelSendLater(String),
            AddClipboardFriend(Friend),
            ReceiveClipboardCode(String),
            AddClipboardInvite(String),
        }

        let work = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = g.tasks.remove(tag) else {
                return;
            };
            match entry {
                TaskActionEntry::Decision { shown_at, tx } => {
                    if action_index == 1 && shown_at.elapsed() < ASK_CANCEL_GUARD {
                        // Put back so user must click intentionally after 600ms
                        g.tasks
                            .insert(tag.to_string(), TaskActionEntry::Decision { shown_at, tx });
                        return;
                    }
                    let _ = tx.send(action_index == 0);
                    if g.active_task_tag.as_deref() == Some(tag) {
                        g.active_task_tag = None;
                        g.task_auto_hide_ms = None;
                    }
                    ActionWork::None
                }
                TaskActionEntry::CancelTransfer { shown_at, cancel } => {
                    if shown_at.elapsed() < ASK_CANCEL_GUARD {
                        g.tasks.insert(
                            tag.to_string(),
                            TaskActionEntry::CancelTransfer { shown_at, cancel },
                        );
                        return;
                    }
                    if g.active_task_tag.as_deref() == Some(tag) {
                        g.active_task_tag = None;
                        g.task_auto_hide_ms = None;
                    }
                    cancel.cancel();
                    g.ctx.push_cmd(SocialCommand::HideTask);
                    ActionWork::None
                }
                TaskActionEntry::CompletedFiles { paths } => {
                    if g.active_task_tag.as_deref() == Some(tag) {
                        g.active_task_tag = None;
                        g.task_auto_hide_ms = None;
                    }
                    if action_index == 1 {
                        ActionWork::Reveal(paths)
                    } else {
                        ActionWork::OpenOrReveal(paths)
                    }
                }
                TaskActionEntry::CancelSendLater { id } => {
                    if g.active_task_tag.as_deref() == Some(tag) {
                        g.active_task_tag = None;
                        g.task_auto_hide_ms = None;
                    }
                    ActionWork::CancelSendLater(id)
                }
                TaskActionEntry::ClipboardFriend { shown_at, friend } => {
                    if action_index == 1 {
                        if shown_at.elapsed() < ASK_CANCEL_GUARD {
                            g.tasks.insert(
                                tag.to_string(),
                                TaskActionEntry::ClipboardFriend { shown_at, friend },
                            );
                            return;
                        }
                        if g.active_task_tag.as_deref() == Some(tag) {
                            g.active_task_tag = None;
                            g.task_auto_hide_ms = None;
                        }
                        g.ctx.push_cmd(SocialCommand::HideTask);
                        ActionWork::None
                    } else {
                        if g.active_task_tag.as_deref() == Some(tag) {
                            g.active_task_tag = None;
                            g.task_auto_hide_ms = None;
                        }
                        g.ctx.push_cmd(SocialCommand::HideTask);
                        ActionWork::AddClipboardFriend(friend)
                    }
                }
                TaskActionEntry::ClipboardCode { shown_at, code } => {
                    if action_index == 1 {
                        if shown_at.elapsed() < ASK_CANCEL_GUARD {
                            g.tasks.insert(
                                tag.to_string(),
                                TaskActionEntry::ClipboardCode { shown_at, code },
                            );
                            return;
                        }
                        if g.active_task_tag.as_deref() == Some(tag) {
                            g.active_task_tag = None;
                            g.task_auto_hide_ms = None;
                        }
                        g.ctx.push_cmd(SocialCommand::HideTask);
                        ActionWork::None
                    } else {
                        if g.active_task_tag.as_deref() == Some(tag) {
                            g.active_task_tag = None;
                            g.task_auto_hide_ms = None;
                        }
                        g.ctx.push_cmd(SocialCommand::HideTask);
                        ActionWork::ReceiveClipboardCode(code)
                    }
                }
                TaskActionEntry::ClipboardInvite { shown_at, code } => {
                    if action_index == 1 && shown_at.elapsed() < ASK_CANCEL_GUARD {
                        g.tasks.insert(
                            tag.to_string(),
                            TaskActionEntry::ClipboardInvite { shown_at, code },
                        );
                        return;
                    }
                    if g.active_task_tag.as_deref() == Some(tag) {
                        g.active_task_tag = None;
                        g.task_auto_hide_ms = None;
                    }
                    g.ctx.push_cmd(SocialCommand::HideTask);
                    if action_index == 1 {
                        ActionWork::None
                    } else {
                        ActionWork::AddClipboardInvite(code)
                    }
                }
            }
        };

        let ctx = self.ctx();
        match work {
            ActionWork::None => {}
            ActionWork::OpenOrReveal(paths) => {
                ctx.push_cmd(SocialCommand::HideTask);
                if let Some(first) = paths.first() {
                    if SharingGuards::is_dangerous_received_file(first.to_str()) {
                        ctx.platform.shell.reveal(first);
                    } else {
                        ctx.platform.shell.open(first);
                    }
                }
            }
            ActionWork::Reveal(paths) => {
                ctx.push_cmd(SocialCommand::HideTask);
                if let Some(first) = paths.first() {
                    ctx.platform.shell.reveal(first);
                }
            }
            ActionWork::CancelSendLater(id) => {
                ctx.push_cmd(SocialCommand::HideTask);
                self.cancel_send_later(&id);
            }
            ActionWork::AddClipboardFriend(friend) => {
                ctx.clone().spawn_async(async move {
                    let _ = ctx.friends.add_async(friend, true).await;
                    ctx.push_cmd(SocialCommand::RefreshHubView);
                });
            }
            ActionWork::ReceiveClipboardCode(code) => {
                self.receive_with_code(&code);
            }
            ActionWork::AddClipboardInvite(code) => self.add_copied_invite(code),
        }
    }

    /// C# `AddCopiedInviteAsync`: "Adding your friend…" with Cancel, then the outcome.
    fn add_copied_invite(&self, code: String) {
        let ctx = self.ctx();
        let tag = next_tag("clip-invite");
        let cancel = CancelToken::new();
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::CancelTransfer {
                    shown_at: Instant::now(),
                    cancel: cancel.clone(),
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), None);
        }
        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: "Adding your friend…".to_string(),
            detail: "Looking up the invite".to_string(),
            extra_label: Some("Cancel".to_string()),
            primary_label: None,
            secondary_label: Some("Cancel".to_string()),
            auto_hide_s: None,
        });
        let ctrl = self.clone();
        ctx.clone().spawn_async(async move {
            let (ok, message) = crate::social::hub_pages::AddFriendPageController::add_friend_by_invite_async(
                &ctx.friends,
                &code,
                &cancel,
            )
            .await;
            ctx.push_cmd(SocialCommand::RefreshHubView);
            if cancel.is_cancelled() {
                return;
            }
            let (title, detail) = if ok {
                split_add_friend_message(&message)
            } else {
                ("Couldn't add the friend".to_string(), message)
            };
            ctrl.show_finished_task(&tag, title, detail, None, 6.0);
        });
    }

    // ─── BeamText ────────────────────────────────────────────────────────────

    pub fn beam_text(&self, text: &str) {
        self.beam_text_with_privacy(text, ClipPrivacy::Keep);
    }

    pub fn beam_text_with_privacy(&self, text: &str, privacy: ClipPrivacy) {
        let ctx = self.ctx();
        if privacy != ClipPrivacy::Keep {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E72E}".to_string()),
                title: "That's private (a password?) – not beamed".to_string(),
                subtitle: String::new(),
                duration_s: 3.5,
            });
            return;
        }
        if text.trim().is_empty() {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E8C8}".to_string()),
                title: "Copy some text first".to_string(),
                subtitle: String::new(),
                duration_s: 3.0,
            });
            return;
        }
        if text.len() > FileTransfer::MAX_TEXT_BYTES as usize {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E783}".to_string()),
                title: "That text is too long to beam".to_string(),
                subtitle: "Send it as a file".to_string(),
                duration_s: 3.5,
            });
            return;
        }

        let beam_dir = ctx.beam_temp_dir();
        let Ok((path, mut file)) =
            SecurityGuards::create_private_temp_file(&beam_dir, ".txt", Some("beam-text-"))
        else {
            return;
        };
        use std::io::Write;
        if file.write_all(text.as_bytes()).is_err() {
            let _ = fs::remove_file(&path);
            return;
        }
        drop(file);
        self.start_pick_share(vec![path], true);
    }

    fn take_beamed_text(&self, path: &Path, sender: &str) {
        let ctx = self.ctx();
        let Ok(bytes) = fs::read(path) else {
            return;
        };
        if bytes.len() > FileTransfer::MAX_TEXT_BYTES as usize {
            let _ = fs::remove_file(path);
            return;
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let _ = fs::remove_file(path);

        let downloads = ctx.platform.shell.downloads_folder();
        // No free name: an empty path has no parent, so nothing is written if the clipboard fails too.
        let fallback_path =
            FileTransfer::unique_path(&downloads, "Beamed text.txt").unwrap_or_default();
        let writer = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.clipboard_writer.clone()
        };

        ctx.push_cmd(SocialCommand::CopyToClipboard(text.clone()));
        if let Some(w) = writer {
            if w(&text) {
                self.show_finished_task(
                    &next_tag("beam-txt"),
                    format!("\u{E8C8} Text from {sender} copied"),
                    "Paste it with Ctrl+V",
                    None,
                    6.0,
                );
            } else {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.pending_clipboard_retries.push(ClipboardRetry {
                    text,
                    fallback_path,
                    sender: sender.to_string(),
                    attempts_left: CLIPBOARD_RETRY_MAX - 1,
                    next_attempt_ms: 0,
                });
            }
        } else {
            {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.pending_clipboard_ack = Some(ClipboardRetry {
                    text,
                    fallback_path,
                    sender: sender.to_string(),
                    attempts_left: CLIPBOARD_RETRY_MAX - 1,
                    next_attempt_ms: 0,
                });
            }
            self.show_finished_task(
                &next_tag("beam-txt"),
                format!("\u{E8C8} Text from {sender} copied"),
                "Paste it with Ctrl+V",
                None,
                6.0,
            );
        }
    }

    // ─── SendLater Queue & Periodic Retry ────────────────────────────────────

    fn enqueue_send_later(&self, friend: &Friend, paths: &[PathBuf], is_text: bool) -> QueuedSend {
        let ctx = self.ctx();
        let later_dir = ctx.send_later_dir();
        let _ = SecurityGuards::ensure_private_directory(&later_dir);
        let mut stored_paths = Vec::with_capacity(paths.len());
        let beam_dir = ctx.beam_temp_dir();
        for p in paths {
            if SendLater::is_holms_own(p, &beam_dir) {
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file.zip");
                if let Ok(dst) = FileTransfer::unique_path(&later_dir, name)
                    && (fs::rename(p, &dst).is_ok() || fs::copy(p, &dst).is_ok())
                {
                    let _ = fs::remove_file(p);
                    stored_paths.push(dst.to_string_lossy().into_owned());
                    continue;
                }
            }
            stored_paths.push(p.to_string_lossy().into_owned());
        }

        let now = Timestamp::now().to_string();
        let queued = QueuedSend {
            id: holm_core::sharing::new_guid_n(),
            friend_key: friend.key.clone(),
            friend_name: friend.name.clone(),
            paths: stored_paths,
            text: is_text,
            queued_utc: now.clone(),
            asked_utc: Some(now.clone()),
            noted_utc: Some(now),
        };
        {
            let mut s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            s.send_queue.push(queued.clone());
        }
        queued
    }

    pub fn cancel_send_later(&self, id: &str) {
        let ctx = self.ctx();
        let later_dir = ctx.send_later_dir();
        let removed_paths: Vec<String> = {
            let mut s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            let mut paths = Vec::new();
            s.send_queue.retain(|q| {
                if q.id == id {
                    paths.extend(q.paths.clone());
                    false
                } else {
                    true
                }
            });
            paths
        };
        for raw in removed_paths {
            let p = Path::new(&raw);
            if SendLater::is_holms_own(p, &later_dir) {
                let _ = fs::remove_file(p);
            }
        }
        ctx.push_cmd(SocialCommand::SettingsMutated);
        ctx.push_cmd(SocialCommand::RefreshHubView);
    }

    fn remove_queued_send(&self, id: &str) {
        self.cancel_send_later(id);
    }

    pub fn build_beam_page_default(&self, scene: &mut Scene, parent: NodeId) {
        let look = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let s = g.ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            Look::from_settings(&s)
        };
        self.build_beam_page(scene, parent, &look);
    }

    pub fn build_beam_page(&self, scene: &mut Scene, parent: NodeId, look: &Look) {
        let (send_later, queue, custom_host) = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let s = g.ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            (
                s.send_later,
                s.send_queue.clone(),
                s.relay.as_deref().unwrap_or("").trim().to_string(),
            )
        };

        for send in queue {
            let row = scene.add_node(
                parent,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    margin: taffy::Rect {
                        left: length(2.0),
                        top: length(10.0),
                        right: length(2.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            scene.add_node(
                row,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(8.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Icon {
                    codepoint: '\u{E823}',
                    size: 14.0,
                    color: TIMER_ORANGE,
                },
            );
            let words = scene.add_node(
                row,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(8.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            scene.add_node(
                words,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    format!("For {}: {}", send.friend_name, SendLater::describe(&send)),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        weight: 600,
                        color: look.ink,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            scene.add_node(
                words,
                Style::default(),
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    if send_later {
                        "Goes when their Holm is back"
                    } else {
                        "Paused (Send later is off)"
                    },
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        color: look.dim_notch,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );

            let cancel_btn = NotchButton::pill(look, "Don't send", None);
            let ctrl_c = self.clone();
            let qid = send.id.clone();
            cancel_btn.set_on_click(Some(Arc::new(move || {
                ctrl_c.cancel_send_later(&qid);
            })));
            let btn_id = scene.add_node(
                row,
                Style::default(),
                NodeKind::Custom(Box::new(cancel_btn.clone())),
            );
            wire_notch_button(scene, btn_id, &cancel_btn);
        }

        if !custom_host.is_empty() {
            scene.add_node(
                parent,
                Style {
                    margin: taffy::Rect {
                        left: length(2.0),
                        top: length(6.0),
                        right: length(2.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    format!("Relay: {custom_host}"),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        color: look.dim_notch,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
        }
    }

    // ─── PhoneShare ──────────────────────────────────────────────────────────

    fn find_lan_ip(sharing_system: &dyn SharingSystem) -> Option<IpAddr> {
        if let Ok(raw) = std::env::var("HOLM_DEV_LAN")
            && let Ok(ip) = raw.trim().parse::<IpAddr>()
        {
            return Some(ip);
        }
        LanAddress::find(sharing_system)
    }

    pub fn start_phone_receive(&self) {
        let ctx = self.ctx();
        let Some(ip) = Self::find_lan_ip(&*ctx.sharing_system) else {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E8EA}".to_string()),
                title: "No Wi-Fi or local network".to_string(),
                subtitle: "Connect to the same Wi-Fi as your phone".to_string(),
                duration_s: 4.0,
            });
            return;
        };

        self.stop_phone();
        let downloads = ctx.platform.shell.downloads_folder();
        let ctrl = self.clone();
        ctx.clone().spawn_async(async move {
            let cbs = ctrl.build_phone_callbacks(true);
            match PhoneShare::start_receiving(ip, downloads, ctx.sharing_system.clone(), cbs).await {
                Ok(share) => ctrl.install_phone_session(Arc::new(share), true),
                Err(e) => {
                    ctx.push_cmd(SocialCommand::ShowPeek {
                        glyph: Some("\u{E783}".to_string()),
                        title: "Couldn't start phone share".to_string(),
                        subtitle: e.to_string(),
                        duration_s: 4.0,
                    });
                }
            }
        });
    }

    pub fn beam_to_phone(&self, paths: Vec<PathBuf>, temp_zips: Vec<PathBuf>) {
        let ctx = self.ctx();
        let Some(ip) = Self::find_lan_ip(&*ctx.sharing_system) else {
            FolderPack::forget(&temp_zips, &ctx.beam_temp_dir());
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E8EA}".to_string()),
                title: "No Wi-Fi or local network".to_string(),
                subtitle: "Connect to the same Wi-Fi as your phone".to_string(),
                duration_s: 4.0,
            });
            return;
        };

        self.stop_phone();
        let ctrl = self.clone();
        ctx.clone().spawn_async(async move {
            let cbs = ctrl.build_phone_callbacks(false);
            match PhoneShare::start(&paths, ip, cbs).await {
                Ok(share) => {
                    {
                        let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
                        g.phone_temp_zips.extend(temp_zips.iter().cloned());
                    }
                    ctrl.install_phone_session(Arc::new(share), false);
                }
                Err(e) => {
                    FolderPack::forget(&temp_zips, &ctx.beam_temp_dir());
                    ctx.push_cmd(SocialCommand::ShowPeek {
                        glyph: Some("\u{E783}".to_string()),
                        title: "Couldn't share to phone".to_string(),
                        subtitle: e.to_string(),
                        duration_s: 4.0,
                    });
                }
            }
        });
    }

    fn build_phone_callbacks(&self, receiving: bool) -> PhoneShareCallbacks {
        let last_prog = Arc::new(Mutex::new(Instant::now() - PHONE_PROGRESS_THROTTLE));

        let ctrl_visit = self.clone();
        let on_visited = Arc::new(move || {
            let mut g = ctrl_visit.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref mut ps) = g.phone_session {
                ps.visited = true;
            }
            g.phone_snapshot.status = if receiving {
                "Phone connected – choose files to send".to_string()
            } else {
                "Phone connected – ready to download".to_string()
            };
            let ctx = g.ctx.clone();
            drop(g);
            ctx.push_cmd(SocialCommand::PhoneUiUpdated);
        });

        let ctrl_send = self.clone();
        let lp_send = Arc::clone(&last_prog);
        let on_sending = Arc::new(move |_idx: usize, sent_bytes: u64| {
            let mut lp = lp_send.lock().unwrap_or_else(|e| e.into_inner());
            if lp.elapsed() < PHONE_PROGRESS_THROTTLE {
                return;
            }
            *lp = Instant::now();
            drop(lp);

            let mut g = ctrl_send.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.phone_snapshot.status =
                format!("Sending {}…", PhoneShare::size_string(sent_bytes));
            let ctx = g.ctx.clone();
            drop(g);
            ctx.push_cmd(SocialCommand::PhoneUiUpdated);
        });

        let ctrl_deliv = self.clone();
        let on_delivered = Arc::new(move |_idx: usize| {
            let mut g = ctrl_deliv.inner.lock().unwrap_or_else(|e| e.into_inner());
            let all_done = g
                .phone_session
                .as_ref()
                .is_some_and(|ps| ps.share.all_delivered());
            if all_done {
                if let Some(ref mut ps) = g.phone_session {
                    ps.finished_at = Some(Instant::now());
                }
                g.phone_snapshot.status = "Sent to phone!".to_string();
            }
            let ctx = g.ctx.clone();
            drop(g);
            ctx.push_cmd(SocialCommand::PhoneUiUpdated);
        });

        let ctrl_recv = self.clone();
        let lp_recv = Arc::clone(&last_prog);
        let on_receiving = Arc::new(move |name: &str, got: u64, total: u64| {
            {
                let mut g = ctrl_recv.inner.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(ref mut ps) = g.phone_session {
                    ps.receiving = true;
                }
            }
            let mut lp = lp_recv.lock().unwrap_or_else(|e| e.into_inner());
            if lp.elapsed() < PHONE_PROGRESS_THROTTLE && got < total {
                return;
            }
            *lp = Instant::now();
            drop(lp);

            let pct = if total > 0 {
                ((got as f64 / total as f64) * 100.0).round() as i32
            } else {
                0
            };
            let mut g = ctrl_recv.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.phone_snapshot.status = format!("Receiving {name} · {pct}%");
            let ctx = g.ctx.clone();
            drop(g);
            ctx.push_cmd(SocialCommand::PhoneUiUpdated);
        });

        let ctrl_recvd = self.clone();
        let on_received = Arc::new(move |path: &Path| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_string());
            let mut g = ctrl_recvd.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref mut ps) = g.phone_session {
                ps.receiving = false;
            }
            g.phone_snapshot.status = format!("Saved {name} to Downloads");
            let ctx = g.ctx.clone();
            drop(g);
            ctx.push_cmd(SocialCommand::PhoneUiUpdated);
        });

        let ctrl_ask = self.clone();
        let ask = Arc::new(move |req: PhoneRequest| {
            let ctrl = ctrl_ask.clone();
            Box::pin(async move { ctrl.ask_phone_async(req).await })
                as std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>>
        });

        PhoneShareCallbacks {
            ask: Some(ask),
            on_visited: Some(on_visited),
            on_sending: Some(on_sending),
            on_delivered: Some(on_delivered),
            on_receiving: Some(on_receiving),
            on_received: Some(on_received),
        }
    }

    fn install_phone_session(&self, share: Arc<PhoneShare>, receiving: bool) {
        let url = share.url().to_string();
        let subtitle = if receiving {
            "Same Wi-Fi required · receive to Downloads".to_string()
        } else if share.files().len() == 1 {
            format!("{} · same Wi-Fi required", share.files()[0].name)
        } else {
            format!("{} files · same Wi-Fi required", share.files().len())
        };
        let status = if receiving {
            "Choose a file or folder on your phone.".to_string()
        } else {
            "Open the link on your phone to download.".to_string()
        };

        let ctx = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let now_inst = Instant::now();
            g.phone_session = Some(ActivePhoneSession {
                share,
                started_at: now_inst,
                visited: false,
                receiving: false,
                finished_at: None,
                asking: None,
            });
            g.phone_snapshot = PhoneUiSnapshot {
                visible: true,
                title: "Scan with your phone's camera".to_string(),
                subtitle,
                status: status.clone(),
                hint: status,
                url: Some(url),
                asking: false,
                ask_title: String::new(),
                ask_subtitle: String::new(),
            };
            g.ctx.clone()
        };
        ctx.push_cmd(SocialCommand::PhoneUiUpdated);
        ctx.push_cmd(SocialCommand::RequestNotchApply);
    }

    pub async fn ask_phone_async(&self, req: PhoneRequest) -> bool {
        let (tx, rx) = oneshot::channel();
        let size_str = if req.bytes > 0 {
            format!(" ({})", PhoneShare::size_string(req.bytes as u64))
        } else {
            String::new()
        };
        let detail = if req.count <= 1 {
            format!("{} wants to send {}{}", req.device, req.first_name, size_str)
        } else {
            format!(
                "{} wants to send {} files{}",
                req.device, req.count, size_str
            )
        };

        let ctx = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(ref mut ps) = g.phone_session else {
                return false;
            };
            ps.asking = Some(PendingPhoneAsk {
                shown_at: Instant::now(),
                tx,
            });
            g.phone_snapshot.asking = true;
            g.phone_snapshot.ask_title = "Receive from phone?".to_string();
            g.phone_snapshot.ask_subtitle = detail.clone();
            g.phone_snapshot.status = detail;
            g.ctx.clone()
        };
        ctx.push_cmd(SocialCommand::PlayIncomingFileWav);
        ctx.push_cmd(SocialCommand::PhoneUiUpdated);

        let accepted = tokio::select! {
            _ = tokio::time::sleep(ASK_TIMEOUT) => false,
            res = rx => res.unwrap_or(false),
        };

        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut ps) = g.phone_session {
            ps.asking = None;
        }
        g.phone_snapshot.asking = false;
        if !accepted {
            g.phone_snapshot.status = "Declined".to_string();
        }
        let ctx = g.ctx.clone();
        drop(g);
        ctx.push_cmd(SocialCommand::PhoneUiUpdated);
        accepted
    }

    pub fn answer_phone(&self, accept: bool) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut ps) = g.phone_session
            && let Some(ask) = ps.asking.take()
        {
            if !accept && ask.shown_at.elapsed() < ASK_CANCEL_GUARD {
                ps.asking = Some(ask);
                return;
            }
            let _ = ask.tx.send(accept);
        }
        g.phone_snapshot.asking = false;
        let ctx = g.ctx.clone();
        drop(g);
        ctx.push_cmd(SocialCommand::PhoneUiUpdated);
    }

    pub fn stop_phone(&self) {
        self.stop_phone_with_expired(false);
    }

    pub fn stop_phone_with_expired(&self, expired: bool) {
        let (ctx, session, temp_zips) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let session = g.phone_session.take();
            g.phone_snapshot = PhoneUiSnapshot::default();
            let zips = std::mem::take(&mut g.phone_temp_zips);
            (g.ctx.clone(), session, zips)
        };
        if !temp_zips.is_empty() {
            FolderPack::forget(&temp_zips, &ctx.beam_temp_dir());
        }
        ctx.push_cmd(SocialCommand::PhoneUiUpdated);
        ctx.push_cmd(SocialCommand::RequestNotchApply);

        let Some(mut ps) = session else {
            return;
        };
        if let Some(ask) = ps.asking.take() {
            let _ = ask.tx.send(false);
        }
        let delivered = ps.share.all_delivered();
        let is_receiving = ps.share.is_receiving();
        let received = ps.share.received_files();
        ps.share.stop();

        let nothing_transferred = if is_receiving {
            received.is_empty()
        } else {
            !delivered
        };
        if is_receiving && !received.is_empty() {
            self.finish_received(&received, "your phone");
        } else if expired && nothing_transferred {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some("\u{E8EA}".to_string()),
                title: "The link for your phone expired".to_string(),
                subtitle: String::new(),
                duration_s: 4.0,
            });
        }
    }

    // ─── Clipboard Offer Detection (150ms debounce, ClipPrivacy::Keep) ────────

    pub fn on_clipboard_changed(&self, text: &str) {
        self.on_clipboard_changed_with_privacy(text, ClipPrivacy::Keep);
    }

    pub fn on_clipboard_changed_with_privacy(&self, text: &str, privacy: ClipPrivacy) {
        let trimmed = text.trim();
        {
            // A Beam code is short; a huge or private clipboard is never kept.
            let keep = privacy == ClipPrivacy::Keep && !trimmed.is_empty() && trimmed.len() <= 4096;
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.clipboard_text = keep.then(|| trimmed.to_string());
        }
        if privacy != ClipPrivacy::Keep || trimmed.is_empty() {
            return;
        }

        let (ctx, should_check) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let beam_on = g
                .ctx
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .beam;
            if !beam_on || g.busy_transfer || !g.tasks.is_empty() {
                return;
            }
            if let Some(last) = g.last_clipboard_check
                && last.elapsed() < CLIPBOARD_DEBOUNCE
            {
                return;
            }
            g.last_clipboard_check = Some(Instant::now());
            if g.last_outgoing_code.as_deref() == Some(trimmed)
                || g.last_clipboard_code.as_deref() == Some(trimmed)
            {
                return;
            }
            (g.ctx.clone(), true)
        };
        if !should_check {
            return;
        }

        // 0. A friend invite code, say copied from a chat (C# `OfferCopiedInvite`)
        if let Some(code) = FriendInvite::find_in_message(Some(trimmed)) {
            let ours = ctx.friends.invites().iter().any(|i| i.code == code);
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if ours || g.last_offered_invite.as_deref() == Some(code.as_str()) {
                return; // ours, or asked already
            }
            g.last_offered_invite = Some(code.clone());
            let tag = next_tag("clip-invite");
            g.tasks.insert(
                tag.clone(),
                TaskActionEntry::ClipboardInvite {
                    shown_at: Instant::now(),
                    code,
                },
            );
            Self::set_active_task_locked(&mut g, tag.clone(), Some(20.0));
            drop(g);
            ctx.push_cmd(SocialCommand::ShowTask {
                tag,
                title: "Holm invite code copied".to_string(),
                detail: "Add the friend who sent it?".to_string(),
                extra_label: Some("Add".to_string()),
                primary_label: Some("Add".to_string()),
                secondary_label: Some("Not now".to_string()),
                auto_hide_s: Some(20.0),
            });
            return;
        }

        // 1. Check Friend Code
        if let Some(friend) = FriendIdentity::parse_friend_code(Some(trimmed)) {
            let already = ctx.friends.find(&friend.key).is_some()
                || ctx.friends.me().is_some_and(|m| m.public_key == friend.key);
            if !already {
                let tag = next_tag("clip-friend");
                let name = friend.name.clone();
                {
                    let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    g.last_clipboard_code = Some(trimmed.to_string());
                    g.tasks.insert(
                        tag.clone(),
                        TaskActionEntry::ClipboardFriend {
                            shown_at: Instant::now(),
                            friend,
                        },
                    );
                    Self::set_active_task_locked(&mut g, tag.clone(), Some(20.0));
                }
                ctx.push_cmd(SocialCommand::ShowTask {
                    tag,
                    title: format!("Add {name}?"),
                    detail: "Friend code on clipboard".to_string(),
                    extra_label: Some("Add".to_string()),
                    primary_label: Some("Add".to_string()),
                    secondary_label: Some("Not now".to_string()),
                    auto_hide_s: Some(20.0),
                });
                return;
            }
        }

        // 2. Check Beam ShareCode
        if let Some((_, canonical)) = ShareCode::try_find(Some(trimmed)) {
            {
                let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if g.last_outgoing_code.as_deref() == Some(canonical.as_str()) {
                    return;
                }
            }
            let tag = next_tag("clip-code");
            {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.last_clipboard_code = Some(canonical.clone());
                g.tasks.insert(
                    tag.clone(),
                    TaskActionEntry::ClipboardCode {
                        shown_at: Instant::now(),
                        code: canonical.clone(),
                    },
                );
                Self::set_active_task_locked(&mut g, tag.clone(), Some(20.0));
            }
            ctx.push_cmd(SocialCommand::ShowTask {
                tag,
                title: "Receive files?".to_string(),
                detail: canonical,
                extra_label: Some("Receive".to_string()),
                primary_label: Some("Receive".to_string()),
                secondary_label: Some("Not now".to_string()),
                auto_hide_s: Some(20.0),
            });
        }
    }

    // ─── Periodic 1s Tick (Phone timers, SendLater retries, Task auto-hide) ──

    /// A deadline `on_tick` checks is pending: phone-share expiry, task auto-hide, clipboard retry.
    pub fn needs_tick(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.phone_session.is_some()
            || g.task_auto_hide_ms.is_some()
            || !g.pending_clipboard_retries.is_empty()
    }

    pub fn on_tick(&self, now_ms: u64) {
        // 1. PhoneShare expiry checks + auto-hide task + clipboard retries
        let (stop_phone_expired, stop_phone_finished, hide_task, retries_due) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.last_now_ms = now_ms;

            let (stop_expired, stop_finished) = if let Some(ref ps) = g.phone_session {
                let expired = ps.started_at.elapsed() >= PHONE_LINK_LIFE;
                let finished = !expired
                    && ps
                        .finished_at
                        .is_some_and(|fin| fin.elapsed() >= PHONE_FINISHED_LIFE);
                (expired, finished)
            } else {
                (false, false)
            };

            let hide_task = if let Some(deadline) = g.task_auto_hide_ms
                && now_ms >= deadline
            {
                Self::clear_active_task_locked(&mut g);
                true
            } else {
                false
            };

            let mut due = Vec::new();
            let mut remaining = Vec::new();
            for mut r in std::mem::take(&mut g.pending_clipboard_retries) {
                if r.next_attempt_ms == 0 {
                    r.next_attempt_ms = now_ms + CLIPBOARD_RETRY_INTERVAL_MS;
                    remaining.push(r);
                } else if now_ms >= r.next_attempt_ms {
                    due.push(r);
                } else {
                    remaining.push(r);
                }
            }
            g.pending_clipboard_retries = remaining;

            (stop_expired, stop_finished, hide_task, due)
        };

        if stop_phone_expired {
            self.stop_phone_with_expired(true);
        } else if stop_phone_finished {
            self.stop_phone_with_expired(false);
        }
        if hide_task {
            self.ctx().push_cmd(SocialCommand::HideTask);
        }
        for mut r in retries_due {
            let ctx = self.ctx();
            let writer = {
                let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.clipboard_writer.clone()
            };
            if r.attempts_left > 0 {
                r.attempts_left -= 1;
                ctx.push_cmd(SocialCommand::CopyToClipboard(r.text.clone()));
                if let Some(w) = writer {
                    if w(&r.text) {
                        self.show_finished_task(
                            &next_tag("beam-txt"),
                            format!("\u{E8C8} Text from {} copied", r.sender),
                            "Paste it with Ctrl+V",
                            None,
                            6.0,
                        );
                    } else if r.attempts_left > 0 {
                        r.next_attempt_ms = now_ms + CLIPBOARD_RETRY_INTERVAL_MS;
                        self.inner
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .pending_clipboard_retries
                            .push(r);
                    } else {
                        self.write_beamed_text_fallback(r);
                    }
                } else {
                    self.inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .pending_clipboard_ack = Some(r);
                }
            } else {
                self.write_beamed_text_fallback(r);
            }
        }

        // 2. SendLater periodic check
        let should_check_later = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            !g.busy_transfer && now_ms >= g.next_send_later_check_ms
        };
        if should_check_later {
            self.process_send_later_tick(now_ms);
        }
    }

    pub fn process_send_later_tick(&self, now_ms: u64) {
        let ctx = self.ctx();
        let now = Timestamp::now();
        let later_dir = ctx.send_later_dir();

        // 1. Snapshot send_later & send_queue under ctx.settings.lock(), then DROP the lock
        //    before calling ctx.friends.* (which locks the same settings mutex).
        let (send_later_on, queue_snapshot) = {
            let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            (s.send_later, s.send_queue.clone())
        };

        // 2. Resolve friends & online/due states outside ctx.settings.lock().
        let mut expired_ids = Vec::new();
        let mut expired_peeks = Vec::new();
        let mut asked_ids = Vec::new();
        let mut noted_ids = Vec::new();
        let mut pending_tells: Vec<(Friend, bool)> = Vec::new();
        let mut to_deliver: Option<QueuedSend> = None;

        for item in &queue_snapshot {
            let maybe_friend = ctx.friends.find(&item.friend_key);
            if maybe_friend.is_none() || SendLater::expired(item, now) {
                expired_ids.push(item.id.clone());
                expired_peeks.push(if maybe_friend.is_none() {
                    L10n::format_str("Not sent: {0} is no longer a friend", &[&item.friend_name])
                } else {
                    L10n::format_str("Couldn't reach {0} within a week", &[&item.friend_name])
                });
                continue;
            }
            if !send_later_on {
                continue;
            }
            let friend = maybe_friend.unwrap();
            if ctx.friends.is_online(&friend) && to_deliver.is_none() {
                to_deliver = Some(item.clone());
            } else if SendLater::ask_due(item, now) {
                asked_ids.push(item.id.clone());
                pending_tells.push((friend, true));
            } else if SendLater::note_due(item, now) {
                noted_ids.push(item.id.clone());
                pending_tells.push((friend, false));
            }
        }

        // Dispatch ask_if_here / tell_waiting onto Tokio runtime so FriendsService::tell's
        // internal tokio::spawn never panics when on_tick runs on a non-Tokio UI thread.
        if !pending_tells.is_empty() {
            let friends = ctx.friends.clone();
            ctx.spawn_async(async move {
                for (friend, ask) in pending_tells {
                    if ask {
                        friends.ask_if_here(&friend);
                    } else {
                        friends.tell_waiting(&friend);
                    }
                }
            });
        }

        // 3. Re-lock ctx.settings briefly only to commit updated timestamps / expired removals.
        let (removed_paths, dirty, next_delay_ms) = {
            let mut s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            let mut dirty = false;
            let now_str = now.to_string();
            for item in &mut s.send_queue {
                if asked_ids.contains(&item.id) {
                    item.asked_utc = Some(now_str.clone());
                    dirty = true;
                }
                if noted_ids.contains(&item.id) {
                    item.noted_utc = Some(now_str.clone());
                    dirty = true;
                }
            }

            let mut removed = Vec::new();
            if !expired_ids.is_empty() {
                s.send_queue.retain(|q| {
                    if expired_ids.contains(&q.id) {
                        removed.extend(q.paths.clone());
                        false
                    } else {
                        true
                    }
                });
                dirty = true;
            }

            let delay = SendLater::next_look(&s.send_queue, now)
                .map(|d| d.clamp(Duration::from_secs(5), Duration::from_secs(3600)).as_millis() as u64)
                .unwrap_or(30_000);

            (removed, dirty, delay)
        };

        for raw in removed_paths {
            let p = Path::new(&raw);
            if SendLater::is_holms_own(p, &later_dir) {
                let _ = fs::remove_file(p);
            }
        }
        if dirty {
            ctx.push_cmd(SocialCommand::SettingsMutated);
        }
        for title in expired_peeks {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some(LATER_GLYPH.to_string()),
                title,
                subtitle: String::new(),
                duration_s: 5.0,
            });
        }

        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.next_send_later_check_ms = now_ms.saturating_add(next_delay_ms);
        }

        if let Some(item) = to_deliver.take() {
            {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if g.busy_transfer || g.phone_session.is_some() {
                    // Busy: try again soon (C# TrySendQueued restarts _laterSoon).
                    g.next_send_later_check_ms = now_ms.saturating_add(5_000);
                    return;
                }
            }
            // The files still there go; none left drops the item (C# TrySendQueued).
            let paths: Vec<PathBuf> = item
                .paths
                .iter()
                .map(PathBuf::from)
                .filter(|p| p.is_file())
                .collect();
            if paths.is_empty() {
                self.remove_queued_send(&item.id);
                ctx.push_cmd(SocialCommand::ShowPeek {
                    glyph: Some(LATER_GLYPH.to_string()),
                    title: L10n::format_str("Not sent to {0}: the files are gone", &[&item.friend_name]),
                    subtitle: String::new(),
                    duration_s: 5.0,
                });
            } else {
                self.send_to_friend(&item.friend_key, paths, Vec::new(), item.text, Some(item.id));
            }
        }
    }
}

// ─── ScreenStream Capture & Blackout Helpers ─────────────────────────────────

/// Blacks out every mask rectangle `(rx, ry, rw, rh)` (in global physical screen pixels)
/// intersecting `capture_area = (ax, ay, aw, ah)` inside `img.bgra` (scaled to `img.width × img.height`).
pub fn apply_capture_mask_blackout(
    img: &mut ScreenImage,
    capture_area: (i32, i32, i32, i32),
    mask_rects: &[(i32, i32, i32, i32)],
) {
    let (ax, ay, aw, ah) = capture_area;
    if aw <= 0 || ah <= 0 || img.width <= 0 || img.height <= 0 {
        return;
    }
    let expected_len = (img.width as usize)
        .saturating_mul(img.height as usize)
        .saturating_mul(4);
    if img.bgra.len() < expected_len {
        return;
    }

    let fw = img.width as i64;
    let fh = img.height as i64;
    let aw64 = aw as i64;
    let ah64 = ah as i64;

    for &(rx, ry, rw, rh) in mask_rects {
        if rw <= 0 || rh <= 0 {
            continue;
        }
        let ix0 = rx.max(ax);
        let iy0 = ry.max(ay);
        let ix1 = (rx.saturating_add(rw)).min(ax.saturating_add(aw));
        let iy1 = (ry.saturating_add(rh)).min(ay.saturating_add(ah));
        if ix1 <= ix0 || iy1 <= iy0 {
            continue;
        }

        let fx0 = (((ix0 - ax) as i64 * fw) / aw64).clamp(0, fw) as i32;
        let fx1 = (((ix1 - ax) as i64 * fw + aw64 - 1) / aw64).clamp(0, fw) as i32;
        let fy0 = (((iy0 - ay) as i64 * fh) / ah64).clamp(0, fh) as i32;
        let fy1 = (((iy1 - ay) as i64 * fh + ah64 - 1) / ah64).clamp(0, fh) as i32;

        for y in fy0..fy1 {
            let row_start = (y as usize) * (img.width as usize) * 4;
            for x in fx0..fx1 {
                let idx = row_start + (x as usize) * 4;
                img.bgra[idx] = 0;
                img.bgra[idx + 1] = 0;
                img.bgra[idx + 2] = 0;
                img.bgra[idx + 3] = 255;
            }
        }
    }
}

/// Swizzles BGRA pixels to tightly packed RGB and encodes a JPEG with `ExtendedColorType::Rgb8`.
pub fn encode_bgra_to_jpeg(img: &ScreenImage, quality: u8) -> Result<Vec<u8>, String> {
    if img.width <= 0 || img.height <= 0 {
        return Err("empty frame".to_string());
    }
    let pixel_count = (img.width as usize).saturating_mul(img.height as usize);
    if img.bgra.len() < pixel_count.saturating_mul(4) {
        return Err("truncated BGRA buffer".to_string());
    }

    let mut rgb = Vec::with_capacity(pixel_count * 3);
    for px in img.bgra[..pixel_count * 4].as_chunks::<4>().0 {
        rgb.push(px[2]); // R
        rgb.push(px[1]); // G
        rgb.push(px[0]); // B
    }

    let mut out = Vec::with_capacity(32 * 1024);
    let mut enc = JpegEncoder::new_with_quality(&mut out, quality);
    enc.encode(
        &rgb,
        img.width as u32,
        img.height as u32,
        ExtendedColorType::Rgb8,
    )
    .map_err(|e| e.to_string())?;
    Ok(out)
}

fn generate_dev_loopback_frame(w: i32, h: i32, tick: u32) -> ScreenImage {
    let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
    let shift = ((tick * 13) % 255) as u8;
    for y in 0..h {
        for x in 0..w {
            let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
            bgra[idx] = ((x * 255 / w.max(1)) as u8).wrapping_add(shift); // B
            bgra[idx + 1] = (y * 255 / h.max(1)) as u8; // G
            bgra[idx + 2] = 48u8.wrapping_add(shift / 2); // R
            bgra[idx + 3] = 255; // A
        }
    }
    ScreenImage {
        width: w,
        height: h,
        bgra,
    }
}

// ─── StreamController ───────────────────────────────────────────────────────

type CaptureMaskRects = Arc<Mutex<Vec<(i32, i32, i32, i32)>>>;

enum OfferDecision {
    Watch,
    Decline,
    SilentCancel,
}

struct StreamOfferEntry {
    /// Tells this offer from a newer one by the same friend.
    id: String,
    tx: oneshot::Sender<OfferDecision>,
}

#[derive(Clone)]
struct StreamSession {
    friend: Friend,
    original_secret: Vec<u8>,
    attempt: i32,
}

struct StreamInner {
    ctx: BeamStreamContext,
    /// Notch hidden or a call ringing: stream invitations are declined (C# `OnStreamOffered`).
    unavailable: bool,
    host: Arc<StreamHost>,
    streaming: Arc<AtomicBool>,
    capture_cancel: Option<CancelToken>,
    capture_thread: Option<JoinHandle<()>>,
    pending_grabber: Option<Box<dyn holm_platform::ScreenGrabber>>,
    capture_area: (i32, i32, i32, i32),
    hidden_from_capture: Arc<AtomicBool>,
    mask_rects: CaptureMaskRects,
    badge_dirty: Arc<AtomicBool>,
    last_mask_emit_s: f64,
    stream_started_s: Option<f64>,
    last_minute_tick_s: f64,
    viewer_cancel: Option<CancelToken>,
    viewer_frames: Arc<Mutex<VecDeque<Vec<u8>>>>,
    viewer_ended: Arc<Mutex<Option<String>>>,
    viewer_reconnecting: Arc<Mutex<Option<String>>>,
    pending_offers: HashMap<String, StreamOfferEntry>,
    active_invites: HashSet<String>,
    stream_sessions: HashMap<String, StreamSession>,
    reconnecting_viewers: HashSet<String>,
    stream_quiet_until: HashMap<String, Instant>,
}

/// Manages screen-stream hosting (`StreamHost`, capture thread, pixel blackout / `hide_from_capture`,
/// `HOLM_DEV_STREAM=1`, `StreamBadgeWindow`) and viewing (`StreamProtocol::watch_async`, `StreamViewerWindow`).
#[derive(Clone)]
pub struct StreamController {
    inner: Arc<Mutex<StreamInner>>,
}

impl StreamController {
    pub fn new(ctx: BeamStreamContext) -> Self {
        let host = Arc::new(StreamHost::new());
        let badge_dirty = Arc::new(AtomicBool::new(false));
        let ctrl = Self {
            inner: Arc::new(Mutex::new(StreamInner {
                ctx,
                host: Arc::clone(&host),
                streaming: Arc::new(AtomicBool::new(false)),
                capture_cancel: None,
                capture_thread: None,
                pending_grabber: None,
                capture_area: (0, 0, 1920, 1080),
                hidden_from_capture: Arc::new(AtomicBool::new(false)),
                mask_rects: Arc::new(Mutex::new(Vec::new())),
                badge_dirty,
                last_mask_emit_s: -10.0,
                stream_started_s: None,
                last_minute_tick_s: 0.0,
                viewer_cancel: None,
                viewer_frames: Arc::new(Mutex::new(VecDeque::new())),
                viewer_ended: Arc::new(Mutex::new(None)),
                viewer_reconnecting: Arc::new(Mutex::new(None)),
                pending_offers: HashMap::new(),
                unavailable: false,
                active_invites: HashSet::new(),
                stream_sessions: HashMap::new(),
                reconnecting_viewers: HashSet::new(),
                stream_quiet_until: HashMap::new(),
            })),
        };
        ctrl.bind_host_callbacks(&host);
        ctrl
    }

    fn bind_host_callbacks(&self, host: &Arc<StreamHost>) {
        let ctrl = self.clone();
        host.set_on_viewers_changed(Some(Arc::new(move || {
            ctrl.on_viewers_changed();
        })));
        let ctrl_drop = self.clone();
        host.set_on_viewer_dropped(Some(Arc::new(move |key, name, clean_end| {
            ctrl_drop.on_viewer_dropped(&key, &name, clean_end);
        })));
    }

    fn on_viewer_dropped(&self, key: &str, _name: &str, clean_end: bool) {
        let session = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if clean_end || !g.streaming.load(Ordering::Acquire) {
                g.stream_sessions.remove(key);
                None
            } else if let Some(sess) = g.stream_sessions.get(key).cloned() {
                if !g.reconnecting_viewers.insert(key.to_string()) {
                    None
                } else {
                    Some((
                        sess.friend,
                        sess.original_secret,
                        sess.attempt,
                        g.ctx.clone(),
                        g.capture_cancel.clone(),
                    ))
                }
            } else {
                None
            }
        };

        let Some((friend, original_secret, start_attempt, ctx, stop_opt)) = session else {
            self.on_viewers_changed();
            return;
        };

        self.on_viewers_changed();
        let ctrl = self.clone();
        let key_owned = key.to_string();
        let spawned = ctx.clone().spawn_async(async move {
            ctrl.reconnect_viewer_async(
                key_owned,
                friend,
                original_secret,
                start_attempt,
                stop_opt.unwrap_or_default(),
            )
            .await;
        });
        if !spawned {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.reconnecting_viewers.remove(key);
            g.stream_sessions.remove(key);
            drop(g);
            self.on_viewers_changed();
        }
    }

    async fn reconnect_viewer_async(
        &self,
        key: String,
        friend: Friend,
        original_secret: Vec<u8>,
        start_attempt: i32,
        stop: CancelToken,
    ) {
        let mut reconnected = false;
        for attempt in (start_attempt + 1)..=MAX_STREAM_RECONNECTS {
            let (still_live, relay_host, relay_port) = {
                let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                let s = g.ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
                (
                    g.streaming.load(Ordering::Acquire),
                    BeamController::relay_endpoint(&s).0,
                    BeamController::relay_endpoint(&s).1,
                )
            };
            if !still_live || stop.is_cancelled() {
                break;
            }
            Diag::log(&format!(
                "Stream: reconnecting {} (attempt {attempt}/{MAX_STREAM_RECONNECTS})",
                friend.name
            ));
            let next_secret = StreamProtocol::reconnect_secret(&original_secret, attempt);
            if let Ok(token) = ShareCode::relay_token(&next_secret)
                && let Ok(aes_key) = ShareCode::key(&next_secret)
            {
                let wait_cancel = stop.child_token();
                let res = tokio::time::timeout(Duration::from_secs(15), async {
                    let stream = RelayLink::connect_with_retry(
                        &relay_host,
                        relay_port,
                        &token,
                        Duration::from_secs(12),
                        RelayLink::DEFAULT_RETRY_DELAY,
                        &wait_cancel,
                    )
                    .await?;
                    let ch = SecureChannel::new(stream, &*aes_key, true, None, true)
                        .map_err(|_| RelayError::Closed)?;
                    match StreamProtocol::answer_async(&ch, &wait_cancel).await {
                        Ok((watching, paced)) => Ok((ch, watching, paced)),
                        Err(_) => {
                            ch.close().await;
                            Err(RelayError::Closed)
                        }
                    }
                })
                .await;

                match res {
                    Ok(Ok((ch, true, paced))) => {
                        let host_opt = {
                            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                            if g.streaming.load(Ordering::Acquire) {
                                g.stream_sessions.insert(
                                    key.clone(),
                                    StreamSession {
                                        friend: friend.clone(),
                                        original_secret: original_secret.clone(),
                                        attempt,
                                    },
                                );
                                g.reconnecting_viewers.remove(&key);
                                Some(Arc::clone(&g.host))
                            } else {
                                None
                            }
                        };
                        if let Some(host) = host_opt {
                            host.add(key.clone(), friend.name.clone(), ch, paced);
                            Diag::log(&format!("Stream: reconnected {}", friend.name));
                            reconnected = true;
                            break;
                        }
                        ch.close().await;
                        break;
                    }
                    Ok(Ok((ch, false, _))) => {
                        ch.close().await;
                        break;
                    }
                    Ok(Err(e)) => {
                        Diag::log(&format!(
                            "Stream reconnect attempt {attempt} failed: {}",
                            describe_relay_error(&e)
                        ));
                    }
                    Err(_) => {
                        wait_cancel.cancel();
                        Diag::log(&format!("Stream reconnect attempt {attempt} timed out"));
                    }
                }
            }
            tokio::select! {
                _ = stop.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }

        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.reconnecting_viewers.remove(&key);
            if !reconnected {
                g.stream_sessions.remove(&key);
            }
        }
        self.on_viewers_changed();
    }

    fn on_viewers_changed(&self) {
        let (ctx, should_stop) = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.badge_dirty.store(true, Ordering::Release);
            let should_stop = g.streaming.load(Ordering::Acquire)
                && g.host.names().is_empty()
                && g.active_invites.is_empty()
                && g.reconnecting_viewers.is_empty();
            (g.ctx.clone(), should_stop)
        };
        ctx.push_cmd(SocialCommand::UpdateStreamMask);
        if should_stop {
            self.stop_stream();
        }
    }

    fn stop_if_idle(&self) {
        let should_stop = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.streaming.load(Ordering::Acquire)
                && g.host.names().is_empty()
                && g.active_invites.is_empty()
                && g.reconnecting_viewers.is_empty()
        };
        if should_stop {
            self.stop_stream();
        }
    }

    pub fn is_reconnecting_viewers(&self) -> bool {
        !self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reconnecting_viewers
            .is_empty()
    }

    pub fn take_viewer_reconnecting(&self) -> Option<String> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.viewer_reconnecting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn is_quiet_for(&self, friend_key: &str) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.stream_quiet_until
            .get(friend_key)
            .is_some_and(|&until| Instant::now() < until)
    }

    pub fn is_streaming(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .streaming
            .load(Ordering::Acquire)
    }

    pub fn has_pending_offer(&self) -> bool {
        !self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending_offers
            .is_empty()
    }

    pub fn set_capture_area(&self, x: i32, y: i32, w: i32, h: i32) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.capture_area = (x, y, w.max(1), h.max(1));
    }

    pub fn set_capture_mask_rects(&self, rects: Vec<(i32, i32, i32, i32)>) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        *g.mask_rects.lock().unwrap_or_else(|e| e.into_inner()) = rects;
    }

    pub fn configure_capture_exclusion(&self, windows: &[NativeWindow]) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let all_hidden = !windows.is_empty()
            && windows
                .iter()
                .all(|w| g.ctx.platform.screen.hide_from_capture(*w, true));
        g.hidden_from_capture.store(all_hidden, Ordering::Release);
        all_hidden
    }

    pub fn viewer_names(&self) -> Vec<String> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .host
            .names()
    }

    pub fn poll_badge_dirty(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .badge_dirty
            .swap(false, Ordering::AcqRel)
    }

    pub fn drain_viewer_frames(&self) -> Vec<Vec<u8>> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut q = g.viewer_frames.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    }

    pub fn take_viewer_ended(&self) -> Option<String> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.viewer_ended
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn on_viewer_closed(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = g.viewer_cancel.take() {
            c.cancel();
        }
        g.viewer_frames
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *g.viewer_ended.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *g.viewer_reconnecting
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Transitions into live broadcast (`GoLive`), rotating to a fresh `StreamHost`, opening
    /// `StreamBadgeWindow`, incrementing `AchievementBook::STREAMS`, and starting the capture thread.
    /// Returns `None` if `open_grabber` fails when `!allow_dev_loopback`.
    pub fn go_live(&self, allow_dev_loopback: bool) -> Option<Arc<StreamHost>> {
        let (ctx, capture_area, mask_rects, hidden_from_capture, existing_grabber) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.streaming.load(Ordering::Acquire) {
                return Some(Arc::clone(&g.host));
            }
            (
                g.ctx.clone(),
                g.capture_area,
                Arc::clone(&g.mask_rects),
                Arc::clone(&g.hidden_from_capture),
                g.pending_grabber.take(),
            )
        };

        let (ax, ay, aw, ah) = capture_area;
        let (gw, gh) = StreamProtocol::fit_within(aw, ah, STREAM_MAX_SIDE);
        let mut grabber = existing_grabber
            .or_else(|| ctx.platform.screen.open_grabber(ax, ay, aw, ah, gw, gh));
        if grabber.is_none() && !allow_dev_loopback {
            return None;
        }

        let (host, cancel, streaming_flag) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.streaming.load(Ordering::Acquire) {
                return Some(Arc::clone(&g.host));
            }
            let fresh_host = Arc::new(StreamHost::new());
            self.bind_host_callbacks(&fresh_host);
            g.host = Arc::clone(&fresh_host);
            let cancel = g.capture_cancel.get_or_insert_with(CancelToken::new).clone();
            g.streaming.store(true, Ordering::Release);
            g.stream_started_s = None;
            g.last_minute_tick_s = 0.0;
            g.last_mask_emit_s = -10.0;
            (fresh_host, cancel, Arc::clone(&g.streaming))
        };

        {
            let mut book = ctx.achievements.lock().unwrap_or_else(|e| e.into_inner());
            book.add(AchievementBook::STREAMS, 1);
        }

        ctx.push_cmd(SocialCommand::OpenStreamBadge);
        ctx.push_cmd(SocialCommand::UpdateStreamMask);

        let cancel_cap = cancel.clone();
        let host_cap = Arc::clone(&host);
        let rt_handle = ctx
            .runtime_handle
            .clone()
            .or_else(|| tokio::runtime::Handle::try_current().ok());

        let handle = std::thread::spawn(move || {
            let _rt_guard = rt_handle.as_ref().map(|h| h.enter());
            let mut quality = StreamProtocol::START_QUALITY;
            let mut last_receipts: i64 = 0;
            let mut tick_idx: u32 = 0;

            while !cancel_cap.is_cancelled() && streaming_flag.load(Ordering::Acquire) {
                let frame_start = Instant::now();
                host_cap.drop_silent();
                let cur_receipts = host_cap.receipts();
                if cur_receipts != last_receipts {
                    last_receipts = cur_receipts;
                    let rtt = host_cap.slowest_round_trip_ms();
                    quality = StreamProtocol::next_quality(quality, rtt);
                }

                if !host_cap.any_ready() {
                    std::thread::sleep(Duration::from_millis(16));
                    continue;
                }

                let mut img = if let Some(ref mut gr) = grabber {
                    match gr.grab() {
                        Some(frame) => frame,
                        None => {
                            std::thread::sleep(Duration::from_millis(25));
                            continue;
                        }
                    }
                } else {
                    tick_idx = tick_idx.wrapping_add(1);
                    generate_dev_loopback_frame(gw.min(320), gh.min(180), tick_idx)
                };

                if !hidden_from_capture.load(Ordering::Acquire) {
                    let rects = mask_rects.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if !rects.is_empty() {
                        apply_capture_mask_blackout(&mut img, capture_area, &rects);
                    }
                }

                if let Ok(jpeg) = encode_bgra_to_jpeg(&img, quality as u8) {
                    if jpeg.len() + 1 >= SecureChannel::MAX_PLAINTEXT {
                        quality = StreamProtocol::MIN_QUALITY;
                    } else {
                        host_cap.publish(&jpeg);
                    }
                }

                let elapsed = frame_start.elapsed();
                if elapsed < STREAM_FRAME_INTERVAL {
                    std::thread::sleep(STREAM_FRAME_INTERVAL - elapsed);
                }
            }
        });

        let stopped_early = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.streaming.load(Ordering::Acquire) {
                g.capture_thread = Some(handle);
                None
            } else {
                Some(handle)
            }
        };
        if let Some(h) = stopped_early {
            let _ = h.join();
            return None;
        }
        Some(host)
    }

    /// Invites `friend_key` to watch our screen (or opens loopback self-stream when
    /// `HOLM_DEV_STREAM=1`). `go_live()` is deferred until a viewer accepts (`answer_async`).
    /// Multiple friends can be invited sequentially while already live.
    pub fn start_stream_to_friend(&self, friend_key: &str) {
        let ctx = self.inner.lock().unwrap_or_else(|e| e.into_inner()).ctx.clone();
        let (beam_on, (relay_host, relay_port)) = {
            let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            (s.beam, BeamController::relay_endpoint(&s))
        };
        if !beam_on {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: None,
                title: "Turn on Beam to stream".to_string(),
                subtitle: String::new(),
                duration_s: 3.0,
            });
            return;
        }

        // A debug aid only: release builds never stream to themselves.
        let dev_loopback = cfg!(debug_assertions)
            && std::env::var("HOLM_DEV_STREAM")
                .ok()
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

        if dev_loopback {
            let cancel = {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if g.streaming.load(Ordering::Acquire) && g.host.has("self") {
                    return;
                }
                if !g.active_invites.insert("self".to_string()) {
                    return;
                }
                g.capture_cancel.get_or_insert_with(CancelToken::new).clone()
            };
            self.spawn_dev_loopback_viewer(cancel);
            return;
        }

        let Some(friend) = ctx.friends.find(friend_key) else {
            return;
        };

        let (already_watching, already_invited, need_grabber_probe, capture_area, cancel) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let live = g.streaming.load(Ordering::Acquire);
            if live && g.host.has(&friend.key) {
                (true, false, false, g.capture_area, CancelToken::new())
            } else if !g.active_invites.insert(friend.key.clone()) {
                (false, true, false, g.capture_area, CancelToken::new())
            } else {
                let need_probe = !live && g.pending_grabber.is_none();
                let cancel = g.capture_cancel.get_or_insert_with(CancelToken::new).clone();
                (false, false, need_probe, g.capture_area, cancel)
            }
        };

        if already_watching {
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: None,
                title: format!("{} is watching already", friend.name),
                subtitle: String::new(),
                duration_s: 3.0,
            });
            return;
        }
        if already_invited {
            return;
        }

        // Verify screen capture is available before inviting friends so failed grabber never
        // leaves OpenStreamBadge open or dispatches an unservable friend invite.
        if need_grabber_probe {
            let (ax, ay, aw, ah) = capture_area;
            let (gw, gh) = StreamProtocol::fit_within(aw, ah, STREAM_MAX_SIDE);
            if let Some(grabber) = ctx.platform.screen.open_grabber(ax, ay, aw, ah, gw, gh) {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.pending_grabber = Some(grabber);
            } else {
                {
                    let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    g.active_invites.remove(&friend.key);
                    if !g.streaming.load(Ordering::Acquire) && g.active_invites.is_empty() {
                        g.capture_cancel = None;
                    }
                }
                ctx.push_cmd(SocialCommand::ShowPeek {
                    glyph: Some("\u{E783}".to_string()),
                    title: "Couldn't read the screen".to_string(),
                    subtitle: String::new(),
                    duration_s: 4.0,
                });
                return;
            }
        }

        let secret = ShareCode::new_secret();
        let Ok(token) = ShareCode::relay_token(&secret) else {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.active_invites.remove(&friend.key);
            if !g.streaming.load(Ordering::Acquire) && g.active_invites.is_empty() {
                g.pending_grabber = None;
                g.capture_cancel = None;
            }
            return;
        };
        let Ok(key) = ShareCode::key(&secret) else {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.active_invites.remove(&friend.key);
            if !g.streaming.load(Ordering::Acquire) && g.active_invites.is_empty() {
                g.pending_grabber = None;
                g.capture_cancel = None;
            }
            return;
        };

        ctx.push_cmd(SocialCommand::ShowPeek {
            glyph: None,
            title: format!("Asking {} to watch…", friend.name),
            subtitle: String::new(),
            duration_s: 4.0,
        });

        let ctrl = self.clone();
        let ctx_inv = ctx.clone();
        let friend_key_fail = friend.key.clone();
        let spawned = ctx.clone().spawn_async(async move {
            let inv = ctx_inv.friends.invite_to_stream_async(&friend, &secret, &cancel);
            let rel = RelayLink::connect_with_retry(
                &relay_host,
                relay_port,
                &token,
                FriendsService::STREAM_PATIENCE,
                RelayLink::DEFAULT_RETRY_DELAY,
                &cancel,
            );
            let (inv_res, rel_res) = tokio::join!(inv, rel);
            match (inv_res, rel_res) {
                (Ok(()), Ok(stream)) => match SecureChannel::new(stream, &*key, true, None, true) {
                    Ok(ch) => match StreamProtocol::answer_async(&ch, &cancel).await {
                        Ok((true, paced)) => {
                            let session_entry = StreamSession {
                                friend: friend.clone(),
                                original_secret: secret.to_vec(),
                                attempt: 0,
                            };
                            if let Some(host) = ctrl.go_live(false) {
                                {
                                    let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
                                    g.stream_quiet_until.remove(&friend.key);
                                    g.stream_sessions.insert(friend.key.clone(), session_entry);
                                }
                                host.add(friend.key.clone(), friend.name.clone(), ch, paced);
                                ctx_inv.push_cmd(SocialCommand::ShowPeek {
                                    glyph: None,
                                    title: format!("{} is watching", friend.name),
                                    subtitle: "LIVE".to_string(),
                                    duration_s: 3.0,
                                });
                            } else {
                                ch.close().await;
                                let sc = ErrorCodes::format(&ErrorCodes::screen_capture(None));
                                ctx_inv.push_cmd(SocialCommand::ShowPeek {
                                    glyph: Some("\u{E783}".to_string()),
                                    title: "Couldn't read the screen".to_string(),
                                    subtitle: sc,
                                    duration_s: 4.0,
                                });
                            }
                        }
                        Ok((false, _)) => {
                            ch.close().await;
                            ctx_inv.push_cmd(SocialCommand::ShowPeek {
                                glyph: None,
                                title: format!("{} can't watch now", friend.name),
                                subtitle: "They clicked Not now, or are busy".to_string(),
                                duration_s: 3.0,
                            });
                        }
                        Err(e) => {
                            ch.close().await;
                            if !cancel.is_cancelled() {
                                ctx_inv.push_cmd(SocialCommand::ShowPeek {
                                    glyph: Some("\u{E783}".to_string()),
                                    title: format!("Couldn't stream to {}", friend.name),
                                    subtitle: describe_stream_error(&e),
                                    duration_s: 6.0,
                                });
                            }
                        }
                    },
                    Err(e) => {
                        ctx_inv.push_cmd(SocialCommand::ShowPeek {
                            glyph: Some("\u{E783}".to_string()),
                            title: format!("Couldn't stream to {}", friend.name),
                            subtitle: describe_channel_error(&e),
                            duration_s: 6.0,
                        });
                    }
                },
                (Err(e), _) if !cancel.is_cancelled() => {
                    ctx_inv.push_cmd(SocialCommand::ShowPeek {
                        glyph: Some("\u{E783}".to_string()),
                        title: format!("Couldn't stream to {}", friend.name),
                        subtitle: describe_sharing_error(&e),
                        duration_s: 6.0,
                    });
                }
                (Ok(()), Err(e)) if !cancel.is_cancelled() => {
                    let sub = match e {
                        RelayError::Unreachable | RelayError::Closed | RelayError::Cancelled => {
                            format!(
                                "Error {} · offline, Holm closed, or the invitation didn't reach them",
                                ErrorCodes::PARTNER_NO_SHOW
                            )
                        }
                        other => describe_relay_error(&other),
                    };
                    ctx_inv.push_cmd(SocialCommand::ShowPeek {
                        glyph: Some("\u{E916}".to_string()),
                        title: format!("{} didn't answer", friend.name),
                        subtitle: sub,
                        duration_s: 6.0,
                    });
                }
                _ => {}
            }

            {
                let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.active_invites.remove(&friend.key);
                if !g.streaming.load(Ordering::Acquire)
                    && g.active_invites.is_empty()
                    && g.reconnecting_viewers.is_empty()
                {
                    g.pending_grabber = None;
                    g.capture_cancel = None;
                }
            }
            ctrl.stop_if_idle();
        });
        if !spawned {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.active_invites.remove(&friend_key_fail);
            if !g.streaming.load(Ordering::Acquire) && g.active_invites.is_empty() {
                g.pending_grabber = None;
                g.capture_cancel = None;
            }
        }
    }

    fn spawn_dev_loopback_viewer(&self, cancel: CancelToken) {
        let ctrl = self.clone();
        let ctx = self.inner.lock().unwrap_or_else(|e| e.into_inner()).ctx.clone();
        let spawned = ctx.clone().spawn_async(async move {
            let cleanup_invite = || {
                let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.active_invites.remove("self");
                if !g.streaming.load(Ordering::Acquire) && g.active_invites.is_empty() {
                    g.pending_grabber = None;
                    g.capture_cancel = None;
                }
            };

            let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
                cleanup_invite();
                return;
            };
            let Ok(addr) = listener.local_addr() else {
                cleanup_invite();
                return;
            };
            let key = [0x42u8; 32];
            let (s_res, c_res) =
                tokio::join!(listener.accept(), tokio::net::TcpStream::connect(addr));
            let (Ok((srv, _)), Ok(cli)) = (s_res, c_res) else {
                cleanup_invite();
                return;
            };
            let (Ok(host_ch), Ok(view_ch)) = (
                SecureChannel::new(srv, &key, true, None, true),
                SecureChannel::new(cli, &key, false, None, true),
            ) else {
                cleanup_invite();
                return;
            };

            let watch_ctrl = ctrl.clone();
            let watch_cancel = cancel.clone();
            let watch_handle = tokio::spawn(async move {
                watch_ctrl
                    .watch_channel("self", "Self (Dev)", None, view_ch, watch_cancel)
                    .await;
            });

            let accepted = StreamProtocol::answer_async(&host_ch, &cancel).await;
            if let Ok((true, paced)) = accepted {
                if let Some(host) = ctrl.go_live(true) {
                    host.add("self", "Self (Dev)", host_ch, paced);
                } else {
                    host_ch.close().await;
                }
            } else {
                host_ch.close().await;
            }
            cleanup_invite();
            ctrl.stop_if_idle();
            let _ = watch_handle.await;
        });
        if !spawned {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.active_invites.remove("self");
            if !g.streaming.load(Ordering::Acquire) && g.active_invites.is_empty() {
                g.pending_grabber = None;
                g.capture_cancel = None;
            }
        }
    }

    pub fn stop_stream(&self) {
        let (ctx, host, cancel, thread, was_streaming) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let was = g.streaming.swap(false, Ordering::AcqRel);
            g.stream_started_s = None;
            g.pending_grabber = None;
            g.active_invites.clear();
            g.stream_sessions.clear();
            g.reconnecting_viewers.clear();
            (
                g.ctx.clone(),
                Arc::clone(&g.host),
                g.capture_cancel.take(),
                g.capture_thread.take(),
                was,
            )
        };
        if let Some(c) = cancel {
            c.cancel();
        }
        if let Some(t) = thread
            && t.thread().id() != std::thread::current().id()
        {
            let _ = t.join();
        }
        ctx.clone().spawn_async(async move {
            host.shutdown().await;
        });
        if was_streaming {
            ctx.push_cmd(SocialCommand::CloseStreamBadge);
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: None,
                title: "Stream ended".to_string(),
                subtitle: String::new(),
                duration_s: 3.0,
            });
        }
    }

    /// Invoked by `FriendsCallbacks::on_stream_offered`.
    pub fn on_stream_offered(&self, friend: Friend, secret: Vec<u8>) {
        if secret.len() != ShareCode::SECRET_LENGTH {
            return;
        }
        let key = friend.key.clone();
        let name = friend.name.clone();
        let color = friend.color.clone();

        let (ctx, selftest, away, quiet_now, relay_host, relay_port) = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let s = g.ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            let (rh, rp) = BeamController::relay_endpoint(&s);
            let quiet = g
                .stream_quiet_until
                .get(&key)
                .is_some_and(|&u| Instant::now() < u);
            (g.ctx.clone(), g.ctx.selftest_mode, g.unavailable || !s.beam, quiet, rh, rp)
        };

        if selftest {
            return;
        }
        if away {
            // Nobody would see it, or Beam is off: say no straight away (C# OnStreamOffered).
            Diag::log("Declining a stream: busy");
            ctx.spawn_async(async move {
                Self::decline_stream_with_prelink(
                    &secret,
                    &relay_host,
                    relay_port,
                    None,
                    CancelToken::new(),
                )
                .await;
            });
            return;
        }
        if ctx
            .friends
            .guard()
            .is_offer_in_cooldown(&key, Timestamp::now().as_second())
        {
            Diag::log(&format!(
                "Stream: {name} is in offer cooldown, ignoring silently"
            ));
            return;
        }
        if quiet_now {
            Diag::log(&format!("Stream: {name} invites again, ignored quietly"));
            return;
        }

        let (tx, rx) = oneshot::channel();
        let offer_id = next_tag("stream-offer");
        let replaced = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let old = std::mem::take(&mut g.pending_offers);
            g.pending_offers.insert(
                key.clone(),
                StreamOfferEntry {
                    id: offer_id.clone(),
                    tx,
                },
            );
            old
        };
        for (old_k, entry) in replaced {
            if old_k == key {
                Diag::log(&format!(
                    "Stream: {name} invites again while asked; the newest one counts"
                ));
            }
            let _ = entry.tx.send(OfferDecision::SilentCancel);
        }

        let tag = format!("stream-offer:{key}");
        ctx.push_cmd(SocialCommand::PlayIncomingFileWav);
        ctx.push_cmd(SocialCommand::ShowTask {
            tag: tag.clone(),
            title: format!("{name} is sharing their screen"),
            detail: "Tap Watch to view".to_string(),
            extra_label: Some("Watch".to_string()),
            primary_label: Some("Watch".to_string()),
            secondary_label: Some("Not now".to_string()),
            auto_hide_s: None,
        });

        let ctrl = self.clone();
        let _spawned = ctx.clone().spawn_async(async move {
            // Connect to the relay right away so the streamer sees the invite arrived while deciding.
            let pre_cancel = CancelToken::new();
            let pre_link = ShareCode::relay_token(&secret).ok().map(|token| {
                let rh = relay_host.clone();
                let pc = pre_cancel.clone();
                tokio::spawn(async move {
                    RelayLink::connect_with_retry(
                        &rh,
                        relay_port,
                        &token,
                        STREAM_OFFER_PRECONNECT_TIMEOUT,
                        RelayLink::DEFAULT_RETRY_DELAY,
                        &pc,
                    )
                    .await
                })
            });
            Diag::log(&format!(
                "Stream: {name} invites us to watch; meeting them on the relay"
            ));

            let decision = tokio::select! {
                _ = tokio::time::sleep(STREAM_OFFER_TIMEOUT) => OfferDecision::SilentCancel,
                res = rx => res.unwrap_or(OfferDecision::SilentCancel),
            };
            let superseded = {
                let mut g = ctrl.inner.lock().unwrap_or_else(|e| e.into_inner());
                // A newer offer by the same friend owns the entry and the card now.
                let superseded = g.pending_offers.get(&key).is_some_and(|e| e.id != offer_id);
                if !superseded {
                    g.pending_offers.remove(&key);
                }
                if matches!(decision, OfferDecision::Watch) {
                    g.stream_quiet_until.remove(&key);
                } else if matches!(decision, OfferDecision::Decline) {
                    g.stream_quiet_until
                        .insert(key.clone(), Instant::now() + STREAM_QUIET_PERIOD);
                }
                superseded
            };
            if !superseded {
                ctx.push_cmd(SocialCommand::HideTaskIfTag(tag.clone()));
            }

            match decision {
                OfferDecision::Watch => {
                    Diag::log(&format!("Stream: watching {name}"));
                    ctrl.watch_stream_secret_with_prelink(
                        &key,
                        &name,
                        color,
                        &secret,
                        pre_link,
                        pre_cancel,
                    )
                    .await;
                }
                OfferDecision::Decline | OfferDecision::SilentCancel => {
                    Diag::log(&format!("Stream: not watching {name}"));
                    Self::decline_stream_with_prelink(
                        &secret,
                        &relay_host,
                        relay_port,
                        pre_link,
                        pre_cancel,
                    )
                    .await;
                }
            }
        });
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).unavailable = unavailable;
    }

    /// Drops a ringing stream offer without an answer (C# `DiscardStreamOffer`).
    pub fn discard_pending_offer(&self) {
        let old = std::mem::take(&mut self.inner.lock().unwrap_or_else(|e| e.into_inner()).pending_offers);
        for (_, e) in old {
            let _ = e.tx.send(OfferDecision::SilentCancel);
        }
    }

    pub fn respond_stream_offer(&self, friend_key: &str, accept: bool) {
        let entry = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !accept {
                g.stream_quiet_until
                    .insert(friend_key.to_string(), Instant::now() + STREAM_QUIET_PERIOD);
                g.ctx
                    .friends
                    .guard()
                    .record_offer_declined(friend_key, Timestamp::now().as_second());
            } else {
                g.stream_quiet_until.remove(friend_key);
            }
            g.pending_offers.remove(friend_key)
        };
        if let Some(e) = entry {
            let _ = e.tx.send(if accept {
                OfferDecision::Watch
            } else {
                OfferDecision::Decline
            });
        }
    }

    async fn decline_stream_with_prelink(
        secret: &[u8],
        relay_host: &str,
        relay_port: u16,
        pre_link: Option<tokio::task::JoinHandle<Result<tokio::net::TcpStream, RelayError>>>,
        pre_cancel: CancelToken,
    ) {
        let Ok(token) = ShareCode::relay_token(secret) else {
            pre_cancel.cancel();
            return;
        };
        let Ok(key) = ShareCode::key(secret) else {
            pre_cancel.cancel();
            return;
        };
        let Ok(_slot) = DECLINE_SLOTS.try_acquire() else {
            pre_cancel.cancel();
            return;
        };
        let direct_cancel = CancelToken::new();
        let declining = async {
            let stream_res = match pre_link {
                Some(handle) => match handle.await {
                    Ok(res) => res,
                    Err(_) => Err(RelayError::Closed),
                },
                None => {
                    RelayLink::connect_with_retry(
                        relay_host,
                        relay_port,
                        &token,
                        Duration::from_secs(10),
                        RelayLink::DEFAULT_RETRY_DELAY,
                        &direct_cancel,
                    )
                    .await
                }
            };
            if let Ok(stream) = stream_res
                && let Ok(ch) = SecureChannel::new(stream, &*key, false, None, true)
            {
                let _ = StreamProtocol::decline_async(&ch).await;
                ch.close().await;
            }
        };
        if tokio::time::timeout(DECLINE_TIMEOUT, declining).await.is_err() {
            Diag::log("Couldn't decline a stream: timed out");
        }
        // Ends a relay wait that is still running; a finished one is unaffected.
        pre_cancel.cancel();
        direct_cancel.cancel();
    }

    async fn watch_stream_secret_with_prelink(
        &self,
        friend_key: &str,
        friend_name: &str,
        color_hex: Option<String>,
        secret: &[u8],
        pre_link: Option<tokio::task::JoinHandle<Result<tokio::net::TcpStream, RelayError>>>,
        pre_cancel: CancelToken,
    ) {
        let (ctx, cancel, frames_q, ended_slot, reconn_slot) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = g.viewer_cancel.take() {
                old.cancel();
            }
            let c = CancelToken::new();
            g.viewer_cancel = Some(c.clone());
            g.viewer_frames
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            *g.viewer_ended.lock().unwrap_or_else(|e| e.into_inner()) = None;
            *g.viewer_reconnecting
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = None;
            (
                g.ctx.clone(),
                c,
                Arc::clone(&g.viewer_frames),
                Arc::clone(&g.viewer_ended),
                Arc::clone(&g.viewer_reconnecting),
            )
        };

        let link_stopper = cancel.clone();
        let pre_abort = pre_cancel.clone();
        let _link_abort_guard = tokio::spawn(async move {
            link_stopper.cancelled().await;
            pre_abort.cancel();
        });

        let mut next_pre_link = pre_link;
        let mut current_secret = secret.to_vec();
        let mut attempt: i32 = 0;
        let mut ever_connected = false;
        let got_first = AtomicBool::new(false);
        let mut last_error: Option<String>;

        while !cancel.is_cancelled() {
            let (relay_host, relay_port) = {
                let s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
                BeamController::relay_endpoint(&s)
            };

            let stream_res = if let Some(handle) = next_pre_link.take() {
                tokio::select! {
                    _ = cancel.cancelled() => Err(RelayError::Cancelled),
                    joined = handle => match joined {
                        Ok(res) => res,
                        Err(_) => Err(RelayError::Closed),
                    },
                }
            } else {
                match ShareCode::relay_token(&current_secret) {
                    Ok(token) => {
                        let wait_tok = cancel.child_token();
                        RelayLink::connect_with_retry(
                            &relay_host,
                            relay_port,
                            &token,
                            Duration::from_secs(12),
                            RelayLink::DEFAULT_RETRY_DELAY,
                            &wait_tok,
                        )
                        .await
                    }
                    Err(_) => Err(RelayError::InvalidTokenLength),
                }
            };

            match stream_res {
                Ok(stream) => match ShareCode::key(&current_secret) {
                    Ok(aes_key) => {
                        match SecureChannel::new(stream, &*aes_key, false, None, true) {
                            Ok(ch) => {
                                if !ever_connected {
                                    ever_connected = true;
                                    ctx.push_cmd(SocialCommand::OpenStreamViewer {
                                        friend_key: friend_key.to_string(),
                                        friend_name: friend_name.to_string(),
                                        initials: None,
                                        color_hex: color_hex.clone(),
                                    });
                                }
                                let res = StreamProtocol::watch_async(
                                    &ch,
                                    |jpeg| {
                                        if !got_first.swap(true, Ordering::AcqRel) {
                                            let mut book = ctx
                                                .achievements
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner());
                                            book.add(AchievementBook::WATCHED, 1);
                                        }
                                        {
                                            let mut q = frames_q
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner());
                                            while q.len() >= STREAM_MAX_QUEUED_FRAMES {
                                                q.pop_front();
                                            }
                                            q.push_back(jpeg.to_vec());
                                        }
                                        ctx.dispatcher.post(Box::new(|| {}));
                                    },
                                    StreamProtocol::SILENCE,
                                    &cancel,
                                )
                                .await;
                                ch.close().await;
                                match res {
                                    Ok(true) => {
                                        let why = format!("{friend_name} stopped streaming");
                                        *ended_slot.lock().unwrap_or_else(|e| e.into_inner()) =
                                            Some(why.clone());
                                        ctx.push_cmd(SocialCommand::StreamViewerEnded(why));
                                        break;
                                    }
                                    Ok(false) => {
                                        last_error = None;
                                    }
                                    Err(StreamError::Cancelled) => break,
                                    Err(
                                        e @ (StreamError::InvalidData(_)
                                        | StreamError::FrameTooLarge),
                                    ) => {
                                        Diag::log(&format!(
                                            "Stream aborted due to protocol violation from {friend_name}: {e}"
                                        ));
                                        let why =
                                            format!("Stopped watching {friend_name}'s stream");
                                        *ended_slot.lock().unwrap_or_else(|e| e.into_inner()) =
                                            Some(why.clone());
                                        ctx.push_cmd(SocialCommand::StreamViewerEnded(why));
                                        break;
                                    }
                                    Err(e) => {
                                        let desc = describe_stream_error(&e);
                                        Diag::log(&format!(
                                            "Stream connection lost ({attempt}): {desc}"
                                        ));
                                        last_error = Some(desc);
                                    }
                                }
                            }
                            Err(e) => {
                                if !ever_connected {
                                    ctx.push_cmd(SocialCommand::ShowPeek {
                                        glyph: Some("\u{E783}".to_string()),
                                        title: format!("Couldn't connect to {friend_name}'s stream"),
                                        subtitle: describe_channel_error(&e),
                                        duration_s: 4.0,
                                    });
                                    break;
                                }
                                let desc = describe_channel_error(&e);
                                Diag::log(&format!("Stream connection lost ({attempt}): {desc}"));
                                last_error = Some(desc);
                            }
                        }
                    }
                    Err(_) => break,
                },
                Err(RelayError::Cancelled) => break,
                Err(e) => {
                    if !ever_connected {
                        ctx.push_cmd(SocialCommand::ShowPeek {
                            glyph: Some("\u{E783}".to_string()),
                            title: format!("Couldn't reach {friend_name}'s stream"),
                            subtitle: describe_relay_error(&e),
                            duration_s: 4.0,
                        });
                        break;
                    }
                    let desc = describe_relay_error(&e);
                    Diag::log(&format!("Stream connection lost ({attempt}): {desc}"));
                    last_error = Some(desc);
                }
            }

            attempt += 1;
            if attempt > MAX_STREAM_RECONNECTS || cancel.is_cancelled() {
                if !cancel.is_cancelled() {
                    let msg = match last_error {
                        Some(ref err_txt) => {
                            format!("Lost connection to {friend_name}'s stream · {err_txt}")
                        }
                        None => format!("Lost connection to {friend_name}'s stream"),
                    };
                    *ended_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg.clone());
                    ctx.push_cmd(SocialCommand::StreamViewerEnded(msg));
                }
                break;
            }
            let status = format!(
                "Connection lost · Reconnecting to {friend_name} ({attempt}/{MAX_STREAM_RECONNECTS})…"
            );
            *reconn_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(status);
            ctx.dispatcher.post(Box::new(|| {}));
            current_secret = StreamProtocol::reconnect_secret(secret, attempt).to_vec();
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }

        // Never lock out the friend after closing a stream.
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.stream_quiet_until.remove(friend_key);
    }

    pub async fn watch_channel(
        &self,
        friend_key: &str,
        friend_name: &str,
        color_hex: Option<String>,
        channel: SecureChannel,
        cancel: CancelToken,
    ) {
        let (ctx, frames_q, ended_slot) = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (
                g.ctx.clone(),
                Arc::clone(&g.viewer_frames),
                Arc::clone(&g.viewer_ended),
            )
        };

        ctx.push_cmd(SocialCommand::OpenStreamViewer {
            friend_key: friend_key.to_string(),
            friend_name: friend_name.to_string(),
            initials: None,
            color_hex,
        });

        let got_first = AtomicBool::new(false);
        let res = StreamProtocol::watch_async(
            &channel,
            |jpeg| {
                if !got_first.swap(true, Ordering::AcqRel) {
                    let mut book = ctx.achievements.lock().unwrap_or_else(|e| e.into_inner());
                    book.add(AchievementBook::WATCHED, 1);
                }
                {
                    let mut q = frames_q.lock().unwrap_or_else(|e| e.into_inner());
                    while q.len() >= STREAM_MAX_QUEUED_FRAMES {
                        q.pop_front();
                    }
                    q.push_back(jpeg.to_vec());
                }
                ctx.dispatcher.post(Box::new(|| {}));
            },
            StreamProtocol::SILENCE,
            &cancel,
        )
        .await;

        let why = match res {
            Ok(true) => format!("{friend_name} stopped sharing"),
            Ok(false) => "Stream timed out".to_string(),
            Err(holm_core::sharing::StreamError::Cancelled) => return,
            Err(_) => "Stream disconnected".to_string(),
        };
        *ended_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(why.clone());
        ctx.push_cmd(SocialCommand::StreamViewerEnded(why));
    }

    pub fn on_tick(&self, now_s: f64) {
        let (emit_mask, add_minute, ctx) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.streaming.load(Ordering::Acquire) {
                return;
            }
            if g.stream_started_s.is_none() {
                g.stream_started_s = Some(now_s);
                g.last_minute_tick_s = now_s;
            }
            let emit_mask = if !g.hidden_from_capture.load(Ordering::Acquire)
                && (now_s - g.last_mask_emit_s) >= STREAM_MASK_INTERVAL_S
            {
                g.last_mask_emit_s = now_s;
                true
            } else {
                false
            };

            let add_minute = if !g.host.names().is_empty() && (now_s - g.last_minute_tick_s) >= 60.0 {
                g.last_minute_tick_s = now_s;
                true
            } else {
                false
            };
            (emit_mask, add_minute, g.ctx.clone())
        };

        if emit_mask {
            ctx.push_cmd(SocialCommand::UpdateStreamMask);
        }
        if add_minute {
            let mut book = ctx.achievements.lock().unwrap_or_else(|e| e.into_inner());
            book.add(AchievementBook::STREAM_MINUTES, 1);
        }
    }
}

// ─── BeamStreamState Aggregate (Compatible with `social/mod.rs:205`) ─────────

/// Paired controllers held inside [`BeamStreamState`].
#[derive(Clone)]
pub struct BeamStreamControllers {
    pub beam: BeamController,
    pub stream: StreamController,
}

/// Top-level M5b-4 state stored inside `SocialContext::beam_stream`.
///
/// Constructible via `BeamStreamState` value constant (`social/mod.rs:205`),
/// `BeamStreamState::default()`, or `BeamStreamState::new_standalone(ctx)`.
#[derive(Clone, Default)]
pub struct BeamStreamState {
    inner: OnceLock<BeamStreamControllers>,
}

/// Value-namespace constructor matching `social/mod.rs:205` (`Mutex::new(BeamStreamState)`).
#[allow(non_upper_case_globals, clippy::declare_interior_mutable_const)]
pub const BeamStreamState: BeamStreamState = BeamStreamState::const_new();

impl BeamStreamState {
    pub const fn const_new() -> Self {
        Self {
            inner: OnceLock::new(),
        }
    }

    pub fn new_standalone(ctx: BeamStreamContext) -> Self {
        let state = Self::const_new();
        state.attach_context(ctx);
        state
    }

    pub fn attach_context(&self, ctx: BeamStreamContext) -> &BeamStreamControllers {
        self.inner.get_or_init(|| BeamStreamControllers {
            beam: BeamController::new(ctx.clone()),
            stream: StreamController::new(ctx),
        })
    }

    pub fn is_attached(&self) -> bool {
        self.inner.get().is_some()
    }

    pub fn controllers(&self) -> Option<&BeamStreamControllers> {
        self.inner.get()
    }

    pub fn beam(&self) -> Option<&BeamController> {
        self.inner.get().map(|c| &c.beam)
    }

    pub fn stream(&self) -> Option<&StreamController> {
        self.inner.get().map(|c| &c.stream)
    }

    pub fn handle_task_action(&self, tag: &str, action_index: usize) {
        let Some(ctrls) = self.inner.get() else {
            return;
        };
        if let Some(friend_key) = tag.strip_prefix("stream-offer:") {
            ctrls.stream.respond_stream_offer(friend_key, action_index == 0);
        } else {
            ctrls.beam.on_task_action(tag, action_index);
        }
    }

    /// Binds `FriendsCallbacks` (`on_files_offered`, `on_stream_offered`, `on_late_answer`)
    /// to this `BeamStreamState`'s attached controllers.
    pub fn bind_friends_callbacks(&self, cbs: &mut FriendsCallbacks) {
        let Some(ctrls) = self.inner.get().cloned() else {
            return;
        };
        let beam_files = ctrls.beam.clone();
        cbs.on_files_offered = Some(Arc::new(move |friend, secret| {
            beam_files.on_files_offered(friend, secret);
        }));

        let stream_offer = ctrls.stream.clone();
        cbs.on_stream_offered = Some(Arc::new(move |friend, secret| {
            stream_offer.on_stream_offered(friend, secret);
        }));

        let beam_late = ctrls.beam.clone();
        cbs.on_late_answer = Some(Arc::new(move |friend, accepted| {
            let ctx = beam_late.ctx();
            ctx.push_cmd(SocialCommand::ShowPeek {
                glyph: Some(if accepted { "\u{E8FA}" } else { "\u{E711}" }.to_string()),
                title: if accepted {
                    format!("{} accepted your friend request", friend.name)
                } else {
                    format!("{} declined your friend request", friend.name)
                },
                subtitle: "Friends".to_string(),
                duration_s: 4.0,
            });
            ctx.push_cmd(SocialCommand::RefreshHubBadges);
            ctx.push_cmd(SocialCommand::RefreshHubView);
        }));
    }

    /// Binds `NearbyService::set_incoming` to `BeamController::on_nearby_incoming`.
    pub fn bind_nearby(&self, nearby: &NearbyService) {
        let Some(ctrls) = self.inner.get().cloned() else {
            return;
        };
        let beam = ctrls.beam.clone();
        nearby.set_incoming(Some(Arc::new(move |channel, peer_name| {
            let b = beam.clone();
            Box::pin(async move {
                b.on_nearby_incoming(channel, peer_name);
            })
        })));
    }
}


/// The peek after something went on the shelf (`AddToShelf`): what was added, and how full it is.
pub(crate) fn shelf_peek(added: usize, count: usize) -> (String, String) {
    let title = match added {
        0 => crate::l10n::L10n::t("Already on the shelf"),
        1 => crate::l10n::L10n::t("On the shelf"),
        n => crate::l10n::L10n::format_str("{0} items on the shelf", &[n.to_string().as_str()]),
    };
    let subtitle = if count == 1 {
        crate::l10n::L10n::t("1 item")
    } else {
        crate::l10n::L10n::format_str("{0} items", &[count.to_string().as_str()])
    };
    (title, subtitle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::sharing::ShareFile;
    use holm_platform::{PlatformServices, UnixIdentityPlatform};
    use holm_ui::QueueUiDispatcher;
    use tempfile::TempDir;

    use crate::social::system::PlatformIdentitySeal;

    fn test_bs_ctx(
        dir: &Path,
        rt: Option<tokio::runtime::Handle>,
    ) -> (BeamStreamContext, Arc<QueueUiDispatcher>) {
        let disp = Arc::new(QueueUiDispatcher::new());
        let disp_dyn: Arc<dyn UiDispatcher> = disp.clone();
        let s = AppSettings {
            beam: true,
            ..Default::default()
        };
        let settings = Arc::new(Mutex::new(s));
        let achievements = Arc::new(Mutex::new(AchievementBook::new(None)));
        let seal = Arc::new(PlatformIdentitySeal::new(Arc::new(UnixIdentityPlatform::new(
            dir,
        ))));
        let sharing_system = Arc::new(PlatformSharingSystem::new());
        let friends = FriendsService::new(
            Arc::clone(&settings),
            seal,
            Some(dir.to_path_buf()),
            FriendsCallbacks::default(),
        );
        let nearby = Arc::new(NearbyService::new(
            "TestNode",
            0,
            Vec::new(),
            sharing_system.clone(),
        ));
        let mut platform = PlatformServices::none_in(dir);
        platform.identity = Arc::new(UnixIdentityPlatform::new(dir));
        let ctx = BeamStreamContext {
            platform,
            dispatcher: disp_dyn,
            runtime_handle: rt,
            data_folder: Some(dir.to_path_buf()),
            selftest_mode: false,
            settings,
            achievements,
            sharing_system,
            friends,
            nearby,
            ui_commands: Arc::new(Mutex::new(VecDeque::new())),
        };
        (ctx, disp)
    }

    #[test]
    fn add_friend_message_splits_into_title_and_detail_as_in_csharp() {
        assert_eq!(
            split_add_friend_message("Sent to Ana. You'll be friends as soon as their Holm is on."),
            ("Sent to Ana".to_string(), "You'll be friends as soon as their Holm is on.".to_string())
        );
        assert_eq!(
            split_add_friend_message("You and Ana are now friends."),
            ("You and Ana are now friends".to_string(), String::new())
        );
    }

    #[test]
    fn stream_constants_own_device_dedup_and_error_codes() {
        assert_eq!(STREAM_FRAME_INTERVAL, Duration::from_millis(42));
        assert_eq!(MAX_STREAM_RECONNECTS, 5);
        assert_eq!(PHONE_LINK_LIFE, Duration::from_secs(600));
        assert!(ErrorCodes::format(&ErrorCodes::partner_no_show()).contains("HM-R02"));
        assert!(ErrorCodes::format(&ErrorCodes::screen_capture(None)).contains("HM-S01"));

        let own = vec![OwnDevice {
            id: "dev1".to_string(),
            name: " Workstation ".to_string(),
            seen: Timestamp::now(),
        }];
        let peers = vec![
            NearbyPeer {
                id: "p1".to_string(),
                name: "workstation".to_string(),
                endpoint: "192.168.1.5:47811".parse().unwrap(),
                last_seen: Instant::now(),
                authenticated: false,
            },
            NearbyPeer {
                id: "p2".to_string(),
                name: "Dave".to_string(),
                endpoint: "192.168.1.6:47811".parse().unwrap(),
                last_seen: Instant::now(),
                authenticated: false,
            },
        ];
        let filtered = filter_nearby_excluding_own(peers, &own);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "Dave");
    }

    #[tokio::test]
    async fn stream_quiet_debounce_and_viewer_reconnect_over_local_relay() {
        // The relay of this test is on this computer.
        holm_core::security::SecurityGuards::set_allow_loopback_for_tests(true);
        let dir = TempDir::new().unwrap();
        let (ctx, _) = test_bs_ctx(dir.path(), Some(tokio::runtime::Handle::current()));
        let stream_ctrl = StreamController::new(ctx.clone());

        let bob = Friend {
            key: "k-bob".to_string(),
            name: "Bob".to_string(),
            topic: "t-bob".to_string(),
            ..Default::default()
        };
        let sec = ShareCode::new_secret().to_vec();
        stream_ctrl.on_stream_offered(bob.clone(), sec.clone());
        assert!(stream_ctrl.has_pending_offer());
        stream_ctrl.respond_stream_offer("k-bob", false);
        assert!(stream_ctrl.is_quiet_for("k-bob"));

        ctx.ui_commands.lock().unwrap().clear();
        stream_ctrl.on_stream_offered(bob.clone(), sec.clone());
        assert!(!stream_ctrl.has_pending_offer());
        assert!(
            !ctx.ui_commands
                .lock()
                .unwrap()
                .iter()
                .any(|c| matches!(c, SocialCommand::ShowTask { .. }))
        );

        // Now bind a simulated wormhole relay for reconnect_secret(attempt=1)
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        {
            let mut s = ctx.settings.lock().unwrap();
            s.relay = Some(format!("127.0.0.1:{port}"));
        }
        let orig_sec = ShareCode::new_secret();
        let reconn_sec = StreamProtocol::reconnect_secret(&orig_sec, 1);
        let expected_tok = holm_core::sharing::hex_lower(&ShareCode::relay_token(&reconn_sec).unwrap());
        let reconn_key = ShareCode::key(&reconn_sec).unwrap();

        let srv = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 256];
            let mut n = 0;
            while !buf[..n].contains(&b'\n') {
                n += s1.read(&mut buf[n..]).await.unwrap();
            }
            assert!(std::str::from_utf8(&buf[..n]).unwrap().contains(&expected_tok));
            s1.write_all(b"ok\n").await.unwrap();
            s1.flush().await.unwrap();
            let viewer_ch = SecureChannel::new(s1, &*reconn_key, false, None, true).unwrap();
            viewer_ch.send(&[StreamProtocol::WATCH, StreamProtocol::PACED]).await.unwrap();
            viewer_ch
        });

        let (a_stream, b_stream) = tokio::io::duplex(64 * 1024);
        let k0 = [0x22u8; 32];
        let host_ch = SecureChannel::new(a_stream, &k0, true, None, true).unwrap();
        let host = stream_ctrl.go_live(true).expect("dev loopback host goes live");
        {
            let mut g = stream_ctrl.inner.lock().unwrap();
            g.stream_sessions.insert(
                "k-bob".to_string(),
                StreamSession {
                    friend: bob.clone(),
                    original_secret: orig_sec.to_vec(),
                    attempt: 0,
                },
            );
        }
        host.add("k-bob", "Bob", host_ch, false);
        drop(b_stream); // ungraceful drop triggers on_viewer_dropped(..., clean_end = false)

        for _ in 0..80 {
            if stream_ctrl.viewer_names().iter().any(|n| n == "Bob")
                && !stream_ctrl.is_reconnecting_viewers()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(stream_ctrl.viewer_names().iter().any(|n| n == "Bob"));
        assert!(!stream_ctrl.is_reconnecting_viewers());
        let viewer_ch = srv.await.unwrap();
        viewer_ch.send(&[StreamProtocol::END]).await.unwrap();
        viewer_ch.close().await;
        stream_ctrl.stop_stream();
    }

    #[tokio::test]
    async fn beam_auto_accepts_same_identity_without_asking() {
        struct TestShell(PathBuf);
        impl holm_platform::ShellPlatform for TestShell {
            fn downloads_folder(&self) -> PathBuf {
                self.0.clone()
            }
            fn open(&self, _path: &Path) {}
            fn open_app(&self, _app_id: &str) -> bool {
                false
            }
            fn reveal(&self, _path: &Path) {}
            fn system_drive(&self) -> String {
                "/".to_string()
            }
            fn open_storage(&self) {}
            fn screenshots_folder(&self) -> Option<PathBuf> {
                None
            }
            fn is_screenshot(&self, _path: &Path) -> bool {
                false
            }
        }

        let dir = TempDir::new().unwrap();
        let (mut ctx, _) = test_bs_ctx(dir.path(), Some(tokio::runtime::Handle::current()));
        let dl_dir = dir.path().join("dl");
        fs::create_dir_all(&dl_dir).unwrap();
        ctx.platform.shell = Arc::new(TestShell(dl_dir.clone()));
        let src_dir = dir.path().join("src");
        fs::create_dir_all(&src_dir).unwrap();
        let src_file = src_dir.join("hello.txt");
        fs::write(&src_file, b"same-identity-content").unwrap();

        let beam = BeamController::new(ctx.clone());
        let (a_stream, b_stream) = tokio::io::duplex(64 * 1024);
        let ch_key = [0x33u8; 32];
        let sender_ch = Arc::new(SecureChannel::new(a_stream, &ch_key, true, None, true).unwrap());
        let recv_ch = Arc::new(SecureChannel::new(b_stream, &ch_key, false, None, true).unwrap());
        let cancel = CancelToken::new();

        let recv_beam = beam.clone();
        let recv_ch_task = Arc::clone(&recv_ch);
        let recv_cancel = cancel.clone();
        let recv_task = tokio::spawn(async move {
            recv_beam
                .receive_on_channel_with_options(&recv_ch_task, "MyOtherPC", true, true, &recv_cancel)
                .await;
        });

        let ok = FileTransfer::send_async(
            &sender_ch,
            "MyOtherPC",
            &[src_file],
            None,
            &cancel,
            false,
        )
        .await
        .unwrap();
        assert!(ok);
        recv_task.await.unwrap();

        let cmds: Vec<SocialCommand> = ctx.ui_commands.lock().unwrap().drain(..).collect();
        assert!(!cmds.iter().any(|c| matches!(
            c,
            SocialCommand::ShowTask { primary_label: Some(l), .. } if l == "Accept"
        )));
        let _ = ShareFile {
            name: "hello.txt".to_string(),
            size: 21,
        };

        // A risky file still asks, even from our own other PC.
        let risky = src_dir.join("tool.exe");
        fs::write(&risky, b"MZ").unwrap();
        let (a_stream, b_stream) = tokio::io::duplex(64 * 1024);
        let sender_ch = SecureChannel::new(a_stream, &ch_key, true, None, true).unwrap();
        let recv_ch = SecureChannel::new(b_stream, &ch_key, false, None, true).unwrap();
        let recv_beam = beam.clone();
        let ask_cancel = CancelToken::new();
        let recv_cancel = ask_cancel.clone();
        let recv_task = tokio::spawn(async move {
            recv_beam
                .receive_on_channel_with_options(&recv_ch, "MyOtherPC", true, true, &recv_cancel)
                .await
        });
        let send_task = tokio::spawn(async move {
            FileTransfer::send_async(
                &sender_ch,
                "MyOtherPC",
                &[risky],
                None,
                &CancelToken::new(),
                false,
            )
            .await
        });
        let mut asked = false;
        for _ in 0..300 {
            asked = ctx.ui_commands.lock().unwrap().iter().any(|c| {
                matches!(
                    c,
                    SocialCommand::ShowTask { primary_label: Some(l), .. } if l == "Accept"
                )
            });
            if asked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(asked);
        ask_cancel.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(5), recv_task).await;
        let _ = tokio::time::timeout(Duration::from_secs(5), send_task).await;
        assert!(!dl_dir.join("tool.exe").exists());
    }
}
