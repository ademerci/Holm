use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jiff::{SignedDuration, Timestamp};
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use url::{Host, Url};
use zeroize::Zeroizing;

use crate::diag::Diag;
use crate::security::SecurityGuards;
use crate::settings::{AppSettings, Friend, OwnInvite, PendingFriendRequest};

use super::chat_crypto::ChatCrypto;
use super::crypto::{import_p256_private_pkcs8, new_guid_n};
use super::friend_invite::FriendInvite;
use super::friends::{
    FriendActivity, FriendExt, FriendIdentity, FriendNote, FriendNoteKind, FriendNotes,
    FriendProfile, InboxEndpoints,
};
use super::group_chat::{ChatGroup, GroupInvite, GroupInviteAssembler};
use super::inbox::{ConnectedFn, FriendInbox, LogFn, NoteReceivedFn, TimeHandledFn};
use super::own_devices::{OwnDevice, OwnDevices};
use super::peer_guard::{BoundedLruSet, PeerEventKind, PeerGuard, SharingGuards};
use super::waves::WaveLimit;
use super::{CancelToken, IdentitySeal, SharingError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendRequestResult {
    Accepted,
    Declined,
    NoResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InviteResult {
    Added,
    Sent,
    AlreadyFriends,
    OwnCode,
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedIdentity {
    pub topic: String,
    pub server: Option<String>,
    pub key: String,
}

pub type OfferCallback = Arc<dyn Fn(Friend, Vec<u8>) + Send + Sync>;
pub type ChatCallback = Arc<dyn Fn(Friend, String, String, i64) + Send + Sync>;
pub type OwnChatSyncCallback =
    Arc<dyn Fn(Friend, String, String, i64, Option<String>) + Send + Sync>;
pub type ReactionCallback = Arc<dyn Fn(Friend, String, Option<String>) + Send + Sync>;
pub type ChatEditCallback = Arc<dyn Fn(Friend, String, String) + Send + Sync>;
pub type GroupInviteCallback = Arc<dyn Fn(ChatGroup, String, bool) + Send + Sync>;
/// Whether a key (second argument) is a member of the group with an id (first argument).
pub type GroupMemberCheck = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;
pub type GroupChatCallback =
    Arc<dyn Fn(String, String, String, String, String, i64, Option<String>) + Send + Sync>;
pub type GroupReactionCallback =
    Arc<dyn Fn(String, String, String, Option<String>) + Send + Sync>;
pub type GroupLeaveCallback = Arc<dyn Fn(String, String, String) + Send + Sync>;
pub type OwnGroupChatCallback =
    Arc<dyn Fn(String, String, String, i64, Option<String>) + Send + Sync>;
pub type OwnGroupReactionCallback = Arc<dyn Fn(String, String, Option<String>) + Send + Sync>;
pub type GroupChatEditCallback = Arc<dyn Fn(String, String, String, String) + Send + Sync>;
pub type OwnGroupChatEditCallback = Arc<dyn Fn(String, String, String) + Send + Sync>;
pub type FriendsLogCallback = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Default, Clone)]
pub struct FriendsCallbacks {
    pub on_files_offered: Option<OfferCallback>,
    pub on_added_us: Option<Arc<dyn Fn(Friend) + Send + Sync>>,
    pub on_friend_requested: Option<Arc<dyn Fn(Friend, String) + Send + Sync>>,
    pub on_friend_request_cancelled: Option<Arc<dyn Fn(Friend, String) + Send + Sync>>,
    pub on_removed_us: Option<Arc<dyn Fn(Friend) + Send + Sync>>,
    pub on_friend_online: Option<Arc<dyn Fn(Friend) + Send + Sync>>,
    pub on_waved: Option<Arc<dyn Fn(Friend) + Send + Sync>>,
    pub on_profile_received: Option<Arc<dyn Fn(Friend) + Send + Sync>>,
    pub on_stream_offered: Option<OfferCallback>,
    pub on_call_offered: Option<OfferCallback>,
    pub on_activity_changed: Option<Arc<dyn Fn(Friend) + Send + Sync>>,
    pub my_activity: Option<Arc<dyn Fn() -> Option<FriendActivity> + Send + Sync>>,
    pub my_trophies: Option<Arc<dyn Fn() -> Option<i32> + Send + Sync>>,
    pub on_list_changed: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_own_devices_changed: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_identity_changed: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_chat_received: Option<ChatCallback>,
    pub on_gif_received: Option<ChatCallback>,
    pub on_reaction_received: Option<ReactionCallback>,
    pub on_own_chat_synced: Option<OwnChatSyncCallback>,
    pub on_own_reaction_synced: Option<ReactionCallback>,
    pub on_group_invite_received: Option<GroupInviteCallback>,
    pub on_group_chat_received: Option<GroupChatCallback>,
    pub on_group_reaction_received: Option<GroupReactionCallback>,
    pub on_group_leave_received: Option<GroupLeaveCallback>,
    pub on_own_group_chat_synced: Option<OwnGroupChatCallback>,
    pub on_own_group_reaction_synced: Option<OwnGroupReactionCallback>,
    pub on_own_group_leave_synced: Option<Arc<dyn Fn(String) + Send + Sync>>,
    pub on_chat_edit_received: Option<ChatEditCallback>,
    pub on_own_chat_edit_synced: Option<ChatEditCallback>,
    pub on_group_chat_edit_received: Option<GroupChatEditCallback>,
    pub on_own_group_chat_edit_synced: Option<OwnGroupChatEditCallback>,
    pub on_invite_accepted: Option<Arc<dyn Fn(Friend) + Send + Sync>>,
    pub on_late_answer: Option<Arc<dyn Fn(Friend, bool) + Send + Sync>>,
    pub on_invites_changed: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Optional check whether a key (second argument) is already a member of an existing group (first argument).
    pub is_group_member: Option<GroupMemberCheck>,
    pub on_log: Option<FriendsLogCallback>,
}

struct RuntimeState {
    me: Option<FriendIdentity>,
    loaded: bool,
    follow: Option<CancelToken>,
    ntfy_follow: Option<CancelToken>,
    follow_gen: u64,
    save_dirty: bool,
    /// When the debounced save is due; `None` while none waits.
    save_at: Option<Instant>,
    friend_requests: HashMap<String, oneshot::Sender<FriendRequestResult>>,
    cancelled_friend_requests: BoundedLruSet,
    blocked_keys: HashSet<String>,
    seen_transport_ids: BoundedLruSet,
    /// Per sender, the replay ids we keep for them, oldest first; senders in the order they came.
    seen_by_sender: Vec<(String, VecDeque<String>)>,
    last_device_reply_at: i64,
    presence: FriendPresence,
    waves_out: WaveLimit,
    waves_in: WaveLimit,
    activities: HashMap<String, Option<FriendActivity>>,
    trophies: HashMap<String, i32>,
    profiles_out: HashMap<String, String>,
    devices: OwnDevices,
    seen_ids: HashSet<String>,
    last_seen_prune: i64,
    group_invites: GroupInviteAssembler,
    storage_key_owner_ptr: usize,
    storage_key: Option<Zeroizing<[u8; 32]>>,
}

impl RuntimeState {
    fn new() -> Self {
        Self {
            me: None,
            loaded: false,
            follow: None,
            ntfy_follow: None,
            follow_gen: 0,
            save_dirty: false,
            save_at: None,
            friend_requests: HashMap::new(),
            cancelled_friend_requests: BoundedLruSet::new(256),
            blocked_keys: HashSet::new(),
            seen_transport_ids: BoundedLruSet::new(8192),
            seen_by_sender: Vec::new(),
            last_device_reply_at: 0,
            presence: FriendPresence::default(),
            waves_out: WaveLimit::new(),
            waves_in: WaveLimit::new(),
            activities: HashMap::new(),
            trophies: HashMap::new(),
            profiles_out: HashMap::new(),
            devices: OwnDevices::new(),
            seen_ids: HashSet::new(),
            last_seen_prune: 0,
            group_invites: GroupInviteAssembler::new(),
            storage_key_owner_ptr: 0,
            storage_key: None,
        }
    }
}

struct FriendsInner {
    settings: Arc<Mutex<AppSettings>>,
    seal: Arc<dyn IdentitySeal>,
    save_dir: Option<PathBuf>,
    endpoints: InboxEndpoints,
    allow_loopback: bool,
    callbacks: FriendsCallbacks,
    proof_attempts: FriendProofAttempts,
    guard: PeerGuard,
    rt: Mutex<RuntimeState>,
}

/// Manages our friend identity, friends list, invites/requests, presence, chat dispatch, and own devices.
#[derive(Clone)]
pub struct FriendsService {
    inner: Arc<FriendsInner>,
}

impl FriendsService {
    pub const KEY_ENTROPY: &'static [u8] = b"WinNotch friends key";
    pub const PATIENCE: Duration = Duration::from_secs(45);
    pub const SEND_PATIENCE: Duration = Duration::from_secs(40);
    pub const STREAM_PATIENCE: Duration = Duration::from_secs(60);
    pub const CALL_PATIENCE: Duration = Duration::from_secs(60);
    pub const CALL_FRESH_SECONDS: i64 = 30;
    pub const FRESH_SECONDS: i64 = 30;
    pub const WAITING_SECONDS: i64 = 24 * 60 * 60;
    /// Maximum authenticated sender age tolerated when the server age is fresh (blocks stale re-POST bypasses).
    pub const MAX_LIVE_SENDER_AGE_SECONDS: i64 = 600 + 45;
    /// Maximum backdate below server arrival allowed for chat timestamps (blocks past-timeline injection).
    pub const MAX_CHAT_BACKDATE_SECONDS: i64 = 600;
    pub const MAX_INCOMING_REQUESTS: usize = 32;
    pub const MAX_SEEN_PER_SENDER: usize = 1_500;
    pub const MAX_TRACKED_SEEN_SENDERS: usize = 256;
    const DEVICE_QUERY_REPLY_COOLDOWN_SECONDS: i64 = 10;
    const SAVE_DEBOUNCE: Duration = Duration::from_millis(1500);
    pub const MAX_CLOCK_SKEW_SECONDS: i64 = FriendNotes::MAX_CLOCK_SKEW_SECONDS;
    /// Legacy 2.8.x FIFO cap constant; retained for downstream test compilation while 2.9.1 enforces [`Self::SEEN_LIMIT`].
    pub const MAX_SEEN_ENTRIES: usize = 500;
    pub const SEEN_LIMIT: usize = 20_000;
    pub const SEEN_RETENTION_SECONDS: i64 = FriendNotes::OLDEST_SENT_SECONDS + FriendNotes::MAX_CLOCK_SKEW_SECONDS;
    const SEEN_PRUNE_INTERVAL_SECONDS: i64 = 60;
    pub const INVITE_GRACE: i64 = 24 * 60 * 60;
    pub const PENDING_FOR: i64 = 2 * 24 * 60 * 60;

    pub fn new(
        settings: Arc<Mutex<AppSettings>>,
        seal: Arc<dyn IdentitySeal>,
        save_dir: Option<PathBuf>,
        callbacks: FriendsCallbacks,
    ) -> Self {
        Self::new_with_endpoints(
            settings,
            seal,
            save_dir,
            InboxEndpoints::default(),
            SecurityGuards::allow_loopback_for_tests(),
            callbacks,
        )
    }

    pub fn new_with_endpoints(
        settings: Arc<Mutex<AppSettings>>,
        seal: Arc<dyn IdentitySeal>,
        save_dir: Option<PathBuf>,
        endpoints: InboxEndpoints,
        allow_loopback: bool,
        callbacks: FriendsCallbacks,
    ) -> Self {
        let svc = Self {
            inner: Arc::new(FriendsInner {
                settings,
                seal,
                save_dir,
                endpoints,
                allow_loopback,
                callbacks,
                proof_attempts: FriendProofAttempts::new(),
                guard: PeerGuard::new(Some(Arc::new(Diag::log))),
                rt: Mutex::new(RuntimeState::new()),
            }),
        };

        // Startup sanitization
        let mut to_save: Option<AppSettings> = None;
        let mut logs = Vec::new();
        {
            let mut s = svc.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let mut dirty = false;

            if let Some(ref srv) = s.friends_server {
                let norm = svc.inner.endpoints.normalize_server(Some(srv));
                if (!svc.inner.allow_loopback && is_loopback_server(Some(srv)))
                    || !SharingGuards::is_safe_inbox_server_uri(
                        Some(&norm),
                        svc.inner.allow_loopback,
                    )
                {
                    s.friends_server = None;
                    s.friends_relay = true;
                    dirty = true;
                    logs.push(
                        "Friends: the inbox server was unsafe or local; back to Holm's relay"
                            .to_string(),
                    );
                }
            }
            {
                let mut rt = svc.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                if Self::load_blocked_keys_locked(&mut s, &mut rt) {
                    dirty = true;
                }
            }

            let removed = Self::remove_duplicate_friend_cards(&mut s.friends);
            if removed > 0 {
                dirty = true;
                logs.push(format!(
                    "Friends: removed {removed} duplicate or invalid saved entries"
                ));
            }

            if s.incoming_friend_requests.len() > Self::MAX_INCOMING_REQUESTS {
                let excess = s.incoming_friend_requests.len() - Self::MAX_INCOMING_REQUESTS;
                s.incoming_friend_requests.drain(0..excess);
                dirty = true;
            }

            let now = Self::now_secs();
            {
                let mut rt = svc.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                if Self::prune_locked(&mut s, &mut rt, now) {
                    dirty = true;
                }
            }

            if s.friends_key.is_some() {
                drop(s);
                if let Some(me) = svc.me() {
                    let mut s2 = svc.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                    let before = s2.friends.len();
                    s2.friends.retain(|f| f.key != me.public_key);
                    if s2.friends.len() != before {
                        dirty = true;
                        logs.push(
                            "Friends: our own card was among the friends; removed".to_string(),
                        );
                    }
                    if dirty {
                        to_save = Some(s2.clone());
                    }
                } else if dirty {
                    let s2 = svc.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                    to_save = Some(s2.clone());
                }
            } else if dirty {
                to_save = Some(s.clone());
            }
        }

        if let Some(snap) = to_save {
            svc.save_snapshot(&snap);
        }
        for msg in logs {
            svc.log(&msg);
        }
        svc
    }

    fn now_secs() -> i64 {
        Timestamp::now().as_second()
    }

    fn log(&self, msg: &str) {
        Diag::log(msg);
        if let Some(ref cb) = self.inner.callbacks.on_log {
            cb(msg);
        }
    }

    fn save_snapshot(&self, snap: &AppSettings) {
        if let Some(ref dir) = self.inner.save_dir {
            snap.save_in(dir);
        }
    }

    /// Writes the settings as they are now; a debounced save that waits is done with it.
    fn save_settings_now(&self) {
        let snap = {
            let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.save_dirty = false;
            rt.save_at = None;
            s.clone()
        };
        self.save_snapshot(&snap);
    }

    /// Saves the settings 1.5 seconds after the last change that asked for it: notes that come in a burst
    /// (or a flood) are one write, not one each.
    fn schedule_save(&self) {
        if AppSettings::is_read_only() {
            return;
        }
        let was_waiting = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.save_dirty = true;
            rt.save_at.replace(Instant::now() + Self::SAVE_DEBOUNCE).is_some()
        };
        if was_waiting {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            // Nothing to wait on (a plain thread): write at once.
            self.flush_pending_save();
            return;
        };
        let svc = self.clone();
        runtime.spawn(async move {
            loop {
                let left = {
                    let rt = svc.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    match rt.save_at {
                        None => return,
                        Some(at) => at.saturating_duration_since(Instant::now()),
                    }
                };
                if left.is_zero() {
                    svc.flush_pending_save();
                    return;
                }
                tokio::time::sleep(left).await;
            }
        });
    }

    /// Writes a debounced save that still waits.
    pub fn flush_pending_save(&self) {
        let dirty = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.save_at = None;
            rt.save_dirty
        };
        if dirty {
            self.save_settings_now();
        }
    }

    /// Per-peer rate limiter, offer cooldown tracker, and escalating auto-quarantine circuit breaker.
    pub fn guard(&self) -> &PeerGuard {
        &self.inner.guard
    }

    /// How many senders have replay ids kept for them.
    pub fn tracked_seen_sender_count(&self) -> usize {
        self.inner.rt.lock().unwrap_or_else(|p| p.into_inner()).seen_by_sender.len()
    }

    /// Brings the saved blocked keys to their canonical form, without doubles; true if the list changed.
    fn load_blocked_keys_locked(s: &mut AppSettings, rt: &mut RuntimeState) -> bool {
        rt.blocked_keys.clear();
        let mut canonical = Vec::new();
        let mut changed = false;
        for raw in &s.blocked_keys {
            match SharingGuards::try_canonicalize_p256_key(Some(raw)) {
                Some(key) => {
                    if &key != raw {
                        changed = true;
                    }
                    if rt.blocked_keys.insert(key.clone()) {
                        canonical.push(key);
                    } else {
                        changed = true;
                    }
                }
                None => changed = true,
            }
        }
        if changed {
            s.blocked_keys = canonical;
        }
        changed
    }

    pub fn blocked_keys(&self) -> Vec<String> {
        self.inner.settings.lock().unwrap_or_else(|p| p.into_inner()).blocked_keys.clone()
    }

    pub fn is_blocked(&self, public_key: Option<&str>) -> bool {
        let Some(public_key) = public_key.filter(|k| !k.trim().is_empty()) else {
            return false;
        };
        let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        if rt.blocked_keys.contains(public_key) {
            return true;
        }
        SharingGuards::try_canonicalize_p256_key(Some(public_key))
            .is_some_and(|canon| rt.blocked_keys.contains(&canon))
    }

    /// Blocks a peer locally by key, removes them from friends/requests, and silently drops all future notes.
    pub fn block_key(&self, public_key: &str) -> bool {
        let key = SharingGuards::try_canonicalize_p256_key(Some(public_key))
            .unwrap_or_else(|| public_key.to_string());
        if key.trim().is_empty() || self.me().is_some_and(|me| me.public_key == key) {
            return false;
        }
        let (added, removed_friend, removed_req) = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            let added = rt.blocked_keys.insert(key.clone());
            if added {
                s.blocked_keys.push(key.clone());
            }
            let friends = s.friends.len();
            s.friends.retain(|f| f.key != key);
            let requests = s.incoming_friend_requests.len() + s.pending_friend_requests.len();
            s.incoming_friend_requests.retain(|p| p.card.key != key);
            s.pending_friend_requests.retain(|p| p.card.key != key);
            rt.presence.forget(&key);
            rt.activities.remove(&key);
            rt.trophies.remove(&key);
            (
                added,
                s.friends.len() != friends,
                s.incoming_friend_requests.len() + s.pending_friend_requests.len() != requests,
            )
        };
        if added || removed_friend || removed_req {
            self.save_settings_now();
            if removed_friend && let Some(ref cb) = self.inner.callbacks.on_list_changed {
                cb();
            }
            if removed_req && let Some(ref cb) = self.inner.callbacks.on_invites_changed {
                cb();
            }
        }
        added || removed_friend
    }

    pub fn block_friend(&self, friend: &Friend) -> bool {
        self.block_key(&friend.key)
    }

    pub fn unblock_key(&self, public_key: &str) -> bool {
        let key = SharingGuards::try_canonicalize_p256_key(Some(public_key))
            .unwrap_or_else(|| public_key.to_string());
        let removed = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            let mut removed = rt.blocked_keys.remove(&key);
            let before = s.blocked_keys.len();
            s.blocked_keys.retain(|k| k != &key);
            if s.blocked_keys.len() != before {
                removed = true;
            }
            removed
        };
        self.inner.guard.clear_peer(&key);
        if removed {
            self.save_settings_now();
        }
        removed
    }

    /// Pins and marks a friend's current safety number as verified.
    pub fn verify_safety_number(&self, friend: &Friend) -> bool {
        let Some(me) = self.me() else {
            return false;
        };
        let Some(stored) = self.find(&friend.key) else {
            return false;
        };
        {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let Some(cur) = s.friends.iter_mut().find(|f| f.key == stored.key) else {
                return false;
            };
            cur.verified_safety_number = Some(ChatCrypto::safety_number(&me.public_key, &cur.key));
            cur.key_pinned_at = Some(Self::now_secs());
        }
        self.save_settings_now();
        if let Some(ref cb) = self.inner.callbacks.on_list_changed {
            cb();
        }
        true
    }

    pub fn is_safety_number_verified(&self, friend: &Friend) -> bool {
        let Some(me) = self.me() else {
            return false;
        };
        match friend.verified_safety_number.as_deref() {
            Some(pinned) if !pinned.is_empty() => {
                pinned == ChatCrypto::safety_number(&me.public_key, &friend.key)
            }
            _ => false,
        }
    }

    /// True when another existing friend already uses this display name under a different public key.
    pub fn has_name_collision(&self, name: Option<&str>, public_key: Option<&str>) -> bool {
        let clean = name.unwrap_or("").trim();
        if clean.is_empty() {
            return false;
        }
        let public_key = public_key.unwrap_or("");
        let canonical = SharingGuards::try_canonicalize_p256_key(Some(public_key))
            .unwrap_or_else(|| public_key.to_string());
        let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
        s.friends
            .iter()
            .any(|f| f.key != canonical && f.name.trim().to_lowercase() == clean.to_lowercase())
    }

    fn is_trusted_target_server_in(&self, s: &AppSettings, server: Option<&str>) -> bool {
        SharingGuards::is_trusted_inbox_server_in(
            server,
            s.friends_server.as_deref(),
            s.allow_legacy_ntfy || !s.friends_relay,
            &self.inner.endpoints,
            self.inner.allow_loopback,
        )
    }

    /// Whether we write to an inbox on this server: Holm's relay, our own custom server, or ntfy while
    /// legacy ntfy is allowed (or we haven't moved to the relay yet).
    pub fn is_trusted_target_server(&self, server: Option<&str>) -> bool {
        let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
        self.is_trusted_target_server_in(&s, server)
    }

    /// Leaves a sealed note in a friend's inbox, on a trusted server only. A `sensitive` note (a request, its
    /// answer, an offer with a secret) never falls back to ntfy.
    async fn post_to_friend_async(
        &self,
        to: &Friend,
        sealed_note: &str,
        keep: bool,
        sensitive: bool,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let fallback = {
            let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if !self.is_trusted_target_server_in(&s, to.server.as_deref()) {
                return Err(SharingError::Io(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "Refused untrusted inbox server URL.",
                )));
            }
            s.allow_legacy_ntfy && !sensitive
        };
        FriendInbox::post_async(
            to,
            sealed_note,
            keep,
            fallback,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            cancel,
        )
        .await
    }

    fn prune_locked(s: &mut AppSettings, rt: &mut RuntimeState, now: i64) -> bool {
        let mut changed = Self::prune_seen_lists(
            &mut s.friends_seen,
            &mut s.friends_seen_times,
            &mut rt.seen_ids,
            now,
        );
        Self::compact_seen_by_sender(rt);
        rt.last_seen_prune = now;
        let n1 = s.friend_invites.len();
        s.friend_invites
            .retain(|i| i.expires.saturating_add(Self::INVITE_GRACE) >= now);
        if s.friend_invites.len() != n1 {
            changed = true;
        }
        let n2 = s.pending_friend_requests.len();
        s.pending_friend_requests
            .retain(|p| p.sent.saturating_add(Self::PENDING_FOR) >= now);
        if s.pending_friend_requests.len() != n2 {
            changed = true;
        }
        let n3 = s.incoming_friend_requests.len();
        s.incoming_friend_requests
            .retain(|p| p.sent.saturating_add(Self::PENDING_FOR) >= now);
        if s.incoming_friend_requests.len() != n3 {
            changed = true;
        }
        changed
    }

    pub fn is_seen_id(id: &str) -> bool {
        !id.trim().is_empty() && id.encode_utf16().count() <= 256
    }

    /// Deduplicates, timestamps, expires, and bounds seen transport/replay ids.
    pub fn prune_seen_lists(
        seen_list: &mut Vec<String>,
        seen_times: &mut Vec<i64>,
        seen_ids: &mut HashSet<String>,
        now: i64,
    ) -> bool {
        let mut changed = false;
        if seen_times.len() < seen_list.len() {
            while seen_times.len() < seen_list.len() {
                seen_times.push(now);
            }
            changed = true;
        } else if seen_times.len() > seen_list.len() {
            seen_times.truncate(seen_list.len());
            changed = true;
        }

        let mut seen = HashSet::new();
        let mut kept_ids = Vec::with_capacity(seen_list.len());
        let mut kept_times = Vec::with_capacity(seen_times.len());
        let cutoff = now.saturating_sub(Self::SEEN_RETENTION_SECONDS);
        let max_future = now.saturating_add(FriendNotes::MAX_CLOCK_SKEW_SECONDS);
        for i in (0..seen_list.len()).rev() {
            let id = &seen_list[i];
            let mut at = seen_times[i];
            if !Self::is_seen_id(id) {
                changed = true;
                continue;
            }
            if at <= 0 || at > max_future {
                at = now;
                changed = true;
            }
            if at < cutoff || !seen.insert(id.clone()) {
                changed = true;
                continue;
            }
            kept_ids.push(id.clone());
            kept_times.push(at);
        }
        if kept_ids.len() > Self::SEEN_LIMIT {
            kept_ids.truncate(Self::SEEN_LIMIT);
            kept_times.truncate(Self::SEEN_LIMIT);
            changed = true;
        }
        kept_ids.reverse();
        kept_times.reverse();
        if changed {
            *seen_list = kept_ids;
            *seen_times = kept_times;
        }
        seen_ids.clear();
        for id in seen_list.iter() {
            seen_ids.insert(id.clone());
        }
        changed
    }

    fn maintain_seen_locked(s: &mut AppSettings, rt: &mut RuntimeState, now: i64) -> bool {
        if rt.last_seen_prune == 0
            || now < rt.last_seen_prune
            || now.saturating_sub(rt.last_seen_prune) >= Self::SEEN_PRUNE_INTERVAL_SECONDS
        {
            let changed = Self::prune_seen_lists(
                &mut s.friends_seen,
                &mut s.friends_seen_times,
                &mut rt.seen_ids,
                now,
            );
            Self::compact_seen_by_sender(rt);
            rt.last_seen_prune = now;
            changed
        } else {
            Self::prune_seen_from_front_locked(s, rt, now)
        }
    }

    fn prune_seen_from_front_locked(s: &mut AppSettings, rt: &mut RuntimeState, now: i64) -> bool {
        let mut changed = false;
        let cutoff = now.saturating_sub(Self::SEEN_RETENTION_SECONDS);
        while !s.friends_seen_times.is_empty()
            && !s.friends_seen.is_empty()
            && s.friends_seen_times[0] < cutoff
        {
            let id = s.friends_seen.remove(0);
            s.friends_seen_times.remove(0);
            rt.seen_ids.remove(&id);
            changed = true;
        }
        if changed {
            Self::compact_seen_by_sender(rt);
        }
        changed
    }

    /// Drops, per sender, the replay ids that are no longer kept, and the senders left with none.
    fn compact_seen_by_sender(rt: &mut RuntimeState) {
        let RuntimeState { seen_ids, seen_by_sender, .. } = rt;
        seen_by_sender.retain_mut(|(_, queue)| {
            queue.retain(|id| seen_ids.contains(id));
            !queue.is_empty()
        });
    }

    fn is_known_trusted_sender(
        friends: &[Friend],
        me: Option<&FriendIdentity>,
        sender_key: &str,
    ) -> bool {
        me.is_some_and(|me| me.public_key == sender_key)
            || friends.iter().any(|f| f.key == sender_key)
    }

    fn remove_seen_by_id(s: &mut AppSettings, seen_ids: &mut HashSet<String>, id: &str) {
        if !seen_ids.remove(id) {
            return;
        }
        if let Some(at) = s.friends_seen.iter().position(|x| x == id) {
            s.friends_seen.remove(at);
            if at < s.friends_seen_times.len() {
                s.friends_seen_times.remove(at);
            }
        }
    }

    fn remember_seen_locked(
        s: &mut AppSettings,
        rt: &mut RuntimeState,
        id: &str,
        now: i64,
        sender_key: Option<&str>,
    ) -> bool {
        Self::maintain_seen_locked(s, rt, now);
        if !Self::is_seen_id(id) || rt.seen_ids.contains(id) {
            return false;
        }

        // Per-sender fairness: one noisy peer can only evict their own oldest entries, never another peer's.
        if let Some(sender) = sender_key.filter(|k| !k.is_empty()) {
            let known = rt.seen_by_sender.iter().position(|(k, _)| k == sender);
            let at = match known {
                Some(at) => at,
                None => {
                    if rt.seen_by_sender.len() >= Self::MAX_TRACKED_SEEN_SENDERS {
                        Self::compact_seen_by_sender(rt);
                        if rt.seen_by_sender.len() >= Self::MAX_TRACKED_SEEN_SENDERS {
                            let me = rt.me.as_ref();
                            let evict = rt
                                .seen_by_sender
                                .iter()
                                .position(|(k, _)| !Self::is_known_trusted_sender(&s.friends, me, k))
                                .or_else(|| {
                                    rt.seen_by_sender
                                        .iter()
                                        .enumerate()
                                        .min_by_key(|(_, (_, queue))| queue.len())
                                        .map(|(i, _)| i)
                                });
                            if let Some(evict) = evict {
                                rt.seen_by_sender.remove(evict);
                            }
                        }
                    }
                    rt.seen_by_sender.push((sender.to_string(), VecDeque::new()));
                    rt.seen_by_sender.len() - 1
                }
            };
            let RuntimeState { seen_ids, seen_by_sender, .. } = rt;
            let queue = &mut seen_by_sender[at].1;
            while queue.front().is_some_and(|front| !seen_ids.contains(front)) {
                queue.pop_front();
            }
            while queue.len() >= Self::MAX_SEEN_PER_SENDER {
                if let Some(own_oldest) = queue.pop_front() {
                    Self::remove_seen_by_id(s, seen_ids, &own_oldest);
                }
            }
            queue.push_back(id.to_string());
        }

        while s.friends_seen.len() >= Self::SEEN_LIMIT {
            if let Some(victim) = Self::pick_fair_eviction_victim(s, rt) {
                Self::remove_seen_by_id(s, &mut rt.seen_ids, &victim);
            } else {
                let oldest = s.friends_seen.remove(0);
                if !s.friends_seen_times.is_empty() {
                    s.friends_seen_times.remove(0);
                }
                rt.seen_ids.remove(&oldest);
            }
        }
        s.friends_seen.push(id.to_string());
        s.friends_seen_times.push(now);
        rt.seen_ids.insert(id.to_string());
        true
    }

    /// The replay id to drop when the list is full: a stranger's oldest before any friend's, else the oldest of
    /// the sender who holds the most.
    fn pick_fair_eviction_victim(s: &AppSettings, rt: &mut RuntimeState) -> Option<String> {
        let RuntimeState { seen_ids, seen_by_sender, me, .. } = rt;
        let mut non_friend_sender: Option<usize> = None;
        let mut heavy_sender: Option<usize> = None;
        let mut heavy_count = Self::MAX_SEEN_PER_SENDER / 2;
        seen_by_sender.retain_mut(|(_, queue)| {
            while queue.front().is_some_and(|front| !seen_ids.contains(front)) {
                queue.pop_front();
            }
            !queue.is_empty()
        });
        for (i, (sender, queue)) in seen_by_sender.iter().enumerate() {
            // Always prefer evicting non-friend/stranger entries before evicting real friends' replay history.
            if non_friend_sender.is_none()
                && !Self::is_known_trusted_sender(&s.friends, me.as_ref(), sender)
            {
                non_friend_sender = Some(i);
            }
            if queue.len() > heavy_count {
                heavy_count = queue.len();
                heavy_sender = Some(i);
            }
        }
        let chosen = non_friend_sender.or(heavy_sender)?;
        let id = seen_by_sender[chosen].1.pop_front()?;
        if seen_by_sender[chosen].1.is_empty() {
            seen_by_sender.remove(chosen);
        }
        Some(id)
    }

    /// Deduplicates and canonicalizes saved friend cards, keeping the latest valid card for each public key.
    pub fn remove_duplicate_friend_cards(friends: &mut Vec<Friend>) -> usize {
        let mut seen = HashSet::new();
        let mut removed = 0usize;
        let mut i = friends.len();
        while i > 0 {
            i -= 1;
            if friends[i].key.trim().is_empty() {
                friends.remove(i);
                removed += 1;
                continue;
            }
            if let Some(canonical) = SharingGuards::try_canonicalize_p256_key(Some(&friends[i].key)) {
                friends[i].key = canonical;
            }
            if !seen.insert(friends[i].key.clone()) {
                friends.remove(i);
                removed += 1;
            }
        }
        removed
    }

    fn own_server_from(s: &AppSettings, endpoints: &InboxEndpoints) -> Option<String> {
        s.friends_server.clone().or_else(|| {
            if s.friends_relay {
                Some(endpoints.relay_server.clone())
            } else {
                None
            }
        })
    }

    fn my_name_from(s: &AppSettings, seal: &dyn IdentitySeal) -> String {
        FriendProfile::clean_text(s.profile_name.as_deref(), FriendProfile::MAX_NAME)
            .unwrap_or_else(|| seal.account_name())
    }

    pub fn my_name(&self) -> String {
        let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
        Self::my_name_from(&s, self.inner.seal.as_ref())
    }

    pub fn me(&self) -> Option<FriendIdentity> {
        {
            let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            if rt.loaded {
                return rt.me.clone();
            }
        }
        let (topic_opt, key_opt, name, own_srv) = {
            let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            (
                s.friends_topic.clone(),
                s.friends_key.clone(),
                Self::my_name_from(&s, self.inner.seal.as_ref()),
                Self::own_server_from(&s, &self.inner.endpoints),
            )
        };

        let loaded_id = if let (Some(topic), Some(key_b64)) = (topic_opt, key_opt) {
            match STANDARD
                .decode(&key_b64)
                .map_err(|e| SharingError::Identity(e.to_string()))
                .and_then(|sealed| self.inner.seal.unprotect(&sealed, Self::KEY_ENTROPY))
                .and_then(|raw| {
                    let pkcs8 = Zeroizing::new(raw);
                    let priv_key = import_p256_private_pkcs8(&pkcs8)?;
                    FriendIdentity::new_in(
                        &name,
                        &topic,
                        own_srv.as_deref(),
                        priv_key,
                        self.inner.endpoints.clone(),
                    )
                }) {
                Ok(id) => Some(id),
                Err(e) => {
                    self.log(&format!(
                        "Friend identity unreadable, a new one will be made: {e}"
                    ));
                    None
                }
            }
        } else {
            None
        };

        let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        if !rt.loaded {
            rt.loaded = true;
            rt.me = loaded_id;
        }
        rt.me.clone()
    }

    pub fn ensure_me(&self) -> Result<FriendIdentity, SharingError> {
        if let Some(me) = self.me() {
            return Ok(me);
        }
        let (name, own_srv) = {
            let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            (
                Self::my_name_from(&s, self.inner.seal.as_ref()),
                Self::own_server_from(&s, &self.inner.endpoints),
            )
        };
        let me = FriendIdentity::create_in(
            &name,
            own_srv.as_deref(),
            self.inner.endpoints.clone(),
        )?;
        let pkcs8 = me.export_pkcs8()?;
        let sealed = self.inner.seal.protect(&pkcs8, Self::KEY_ENTROPY)?;
        let sealed_b64 = STANDARD.encode(&sealed);
        let now = Self::now_secs();

        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            s.friends_key = Some(sealed_b64);
            s.friends_topic = Some(me.topic.clone());
            s.friends_since = Some(now);
            s.friends_relay_since = Some(now);
            s.friends_seen.clear();
            s.friends_seen_times.clear();
            s.incoming_friend_requests.clear();
            s.clone()
        };
        {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.me = Some(me.clone());
            rt.loaded = true;
            rt.seen_ids.clear();
            rt.last_seen_prune = 0;
        }
        self.save_snapshot(&snap);
        self.restart();
        if let Some(ref cb) = self.inner.callbacks.on_identity_changed {
            cb();
        }
        Ok(me)
    }

    pub fn is_me(&self, card: &Friend) -> bool {
        self.me().is_some_and(|me| me.public_key == card.key)
    }

    pub fn my_profile(&self) -> FriendProfile {
        let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
        let name = Self::my_name_from(&s, self.inner.seal.as_ref());
        let status = FriendProfile::clean_text(s.profile_status.as_deref(), FriendProfile::MAX_STATUS);
        let color = FriendProfile::clean_color(s.profile_color.as_deref());
        let picture = s
            .profile_picture
            .as_deref()
            .and_then(|p| STANDARD.decode(p).ok())
            .filter(|b| FriendProfile::is_picture(Some(b)));
        FriendProfile {
            name,
            status,
            color,
            picture,
        }
    }

    pub fn profile_changed(&self) {
        let new_name = self.my_name();
        let should_restart = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(ref me) = rt.me
                && me.name != new_name
            {
                rt.me = Some(me.with_name(&new_name));
                rt.follow.is_some()
            } else {
                false
            }
        };
        if should_restart {
            self.restart();
        }
        self.sync_profiles();
    }

    pub fn sync_profiles(&self) {
        let (beam, friends) = {
            let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            (s.beam, s.friends.clone())
        };
        let Some(me) = self.me() else {
            return;
        };
        if !beam {
            return;
        }
        let profile = self.my_profile();
        let version = profile.version();
        for friend in friends {
            if friend.profile_sent.as_deref() == Some(version.as_str())
                || !self.is_trusted_target_server(friend.server.as_deref())
            {
                continue;
            }
            {
                let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                if rt
                    .profiles_out
                    .get(&friend.key)
                    .is_some_and(|v| v == &version)
                {
                    continue;
                }
                rt.profiles_out.insert(friend.key.clone(), version.clone());
            }

            let mut note = FriendNote::new(
                FriendNoteKind::Profile,
                profile.name.clone(),
                Self::now_secs(),
            );
            note.profile = Some(profile.clone());
            let Ok(text) = FriendNotes::seal(&me, &friend, &note) else {
                let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                if rt.profiles_out.get(&friend.key) == Some(&version) {
                    rt.profiles_out.remove(&friend.key);
                }
                continue;
            };

            let svc = self.clone();
            let ver = version.clone();
            tokio::spawn(async move {
                let cancel = CancelToken::new();
                let sent = svc.post_to_friend_async(&friend, &text, true, false, &cancel)
                .await
                .is_ok();
                {
                    let mut rt = svc.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    if rt.profiles_out.get(&friend.key) == Some(&ver) {
                        rt.profiles_out.remove(&friend.key);
                    }
                }
                if sent {
                    let found = {
                        let mut s = svc.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                        if let Some(cur) = s.friends.iter_mut().find(|f| f.key == friend.key) {
                            cur.profile_sent = Some(ver);
                            true
                        } else {
                            false
                        }
                    };
                    if found {
                        svc.schedule_save();
                    }
                } else {
                    svc.log(&format!(
                        "Friends: couldn't send the profile to {}",
                        friend.name
                    ));
                }
            });
        }
    }

    // ───────────── Account Sync Hooks (M2c) ─────────────

    pub fn export_identity(&self) -> Option<ExportedIdentity> {
        let me = self.me()?;
        let pkcs8 = me.export_pkcs8().ok()?;
        let key = STANDARD.encode(pkcs8.as_slice());
        let server = self
            .inner
            .settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .friends_server
            .clone();
        Some(ExportedIdentity {
            topic: me.topic,
            server,
            key,
        })
    }

    pub fn adopt_identity(&self, identity: &ExportedIdentity) -> Result<(), SharingError> {
        if !SharingGuards::is_valid_topic(Some(&identity.topic)) {
            return Err(SharingError::InvalidInput(
                "Adopted identity has an invalid inbox topic.".to_string(),
            ));
        }
        let pkcs8 = Zeroizing::new(
            STANDARD
                .decode(&identity.key)
                .map_err(|e| SharingError::Identity(e.to_string()))?,
        );
        let priv_key = import_p256_private_pkcs8(&pkcs8)?;
        let sealed = self.inner.seal.protect(&pkcs8, Self::KEY_ENTROPY)?;
        let sealed_b64 = STANDARD.encode(&sealed);
        let now = Self::now_secs();

        let (name, own_srv, snap) = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            s.friends_key = Some(sealed_b64);
            s.friends_topic = Some(identity.topic.clone());
            if let Some(ref srv) = identity.server {
                let norm = self.inner.endpoints.normalize_server(Some(srv));
                if (!self.inner.allow_loopback && is_loopback_server(Some(srv)))
                    || !SharingGuards::is_safe_inbox_server_uri(
                        Some(&norm),
                        self.inner.allow_loopback,
                    )
                {
                    s.friends_server = None;
                    s.friends_relay = true;
                } else {
                    s.friends_server = Some(srv.clone());
                }
            } else {
                s.friends_server = None;
            }
            s.friends_since = Some(now.saturating_sub(12 * 60 * 60));
            s.friends_relay_since = Some(now.saturating_sub(7 * 24 * 60 * 60));
            // Keep replay ids: account adoption can restore the same identity and replay its retained notes.
            {
                let mut rt_guard = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                let rt = &mut *rt_guard;
                let s_mut: &mut AppSettings = &mut s;
                Self::prune_seen_lists(
                    &mut s_mut.friends_seen,
                    &mut s_mut.friends_seen_times,
                    &mut rt.seen_ids,
                    now,
                );
                Self::compact_seen_by_sender(rt);
                rt.last_seen_prune = now;
            }
            s.incoming_friend_requests.clear();
            let name = Self::my_name_from(&s, self.inner.seal.as_ref());
            let own_srv = Self::own_server_from(&s, &self.inner.endpoints);
            (name, own_srv, s.clone())
        };

        let new_me = FriendIdentity::new_in(
            &name,
            &identity.topic,
            own_srv.as_deref(),
            priv_key,
            self.inner.endpoints.clone(),
        )?;
        {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.me = Some(new_me);
            rt.loaded = true;
        }
        self.save_snapshot(&snap);
        self.restart();
        if let Some(ref cb) = self.inner.callbacks.on_identity_changed {
            cb();
        }
        self.log("Friends: took the account's identity");
        Ok(())
    }

    pub fn replace_friends(&self, friends: Vec<Friend>) {
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            s.friends = friends;
            s.clone()
        };
        self.save_snapshot(&snap);
        if let Some(ref cb) = self.inner.callbacks.on_list_changed {
            cb();
        }
        self.sync_profiles();
    }

    pub fn reintroduce(&self, friends: &[Friend]) {
        let Some(me) = self.me() else {
            return;
        };
        let code = me.friend_code();
        let now = Self::now_secs();
        for friend in friends {
            if !self.is_trusted_target_server(friend.server.as_deref()) {
                continue;
            }
            let friend = friend.clone();
            let mut note = FriendNote::new(FriendNoteKind::AddedYou, me.name.clone(), now);
            note.code = Some(code.clone());
            let Ok(text) = FriendNotes::seal(&me, &friend, &note) else {
                continue;
            };
            let svc = self.clone();
            tokio::spawn(async move {
                let cancel = CancelToken::new();
                if let Err(e) = svc.post_to_friend_async(&friend, &text, true, false, &cancel)
                .await
                {
                    svc.log(&format!(
                        "Friends: couldn't tell {} our new code: {e}",
                        friend.name
                    ));
                }
            });
        }
    }

    // ───────────── Invites & Requests ─────────────

    pub fn invites(&self) -> Vec<OwnInvite> {
        let now = Self::now_secs();
        let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
        s.friend_invites
            .iter()
            .filter(|i| i.expires > now)
            .cloned()
            .collect()
    }

    pub fn pending(&self) -> Vec<PendingFriendRequest> {
        self.inner
            .settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pending_friend_requests
            .clone()
    }

    pub fn incoming(&self) -> Vec<PendingFriendRequest> {
        let now = Self::now_secs();
        let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
        s.incoming_friend_requests
            .iter()
            .filter(|p| {
                p.sent.saturating_add(Self::PENDING_FOR) >= now
                    && !s.friends.iter().any(|f| f.key == p.card.key)
            })
            .cloned()
            .collect()
    }

    pub fn friends(&self) -> Vec<Friend> {
        self.inner
            .settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .friends
            .clone()
    }

    pub fn find(&self, public_key: &str) -> Option<Friend> {
        if public_key.is_empty() {
            return None;
        }
        let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(direct) = s.friends.iter().find(|f| f.key == public_key) {
            return Some(direct.clone());
        }
        let canon = SharingGuards::try_canonicalize_p256_key(Some(public_key))?;
        s.friends.iter().find(|f| f.key == canon).cloned()
    }

    /// Returns the unique friend whose trimmed name matches `name`, or `None` if none or ambiguous.
    pub fn find_unique_by_name(friends: &[Friend], name: Option<&str>) -> Option<Friend> {
        let target = name.unwrap_or("").trim();
        if target.is_empty() {
            return None;
        }
        let mut found: Option<Friend> = None;
        for friend in friends {
            if !friend.name.trim().eq_ignore_ascii_case(target) {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(friend.clone());
        }
        found
    }

    pub async fn invite_async(
        &self,
        fresh: bool,
        cancel: &CancelToken,
    ) -> Result<OwnInvite, SharingError> {
        let me = self.ensure_me()?;
        let now = Self::now_secs();
        let existing = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            Self::prune_locked(&mut s, &mut rt, now);
            if !fresh {
                s.friend_invites
                    .iter()
                    .rev()
                    .find(|i| i.expires.saturating_sub(now) > 3600)
                    .cloned()
            } else {
                None
            }
        };
        if let Some(cur) = existing {
            return Ok(cur);
        }

        let code = FriendInvite::new_code();
        let expires = now
            .saturating_add(FriendInvite::LIFETIME.as_secs() as i64)
            .saturating_sub(120);
        let topic = FriendInvite::topic(&code);
        let sealed_card = FriendInvite::seal(&code, &me.friend_code(), expires)?;
        FriendInbox::publish_invite_async(
            &topic,
            &sealed_card,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            cancel,
        )
        .await?;

        let invite = OwnInvite {
            code: code.clone(),
            proof: FriendInvite::proof(&code),
            expires,
        };
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if fresh {
                s.friend_invites.clear();
            }
            s.friend_invites.push(invite.clone());
            s.clone()
        };
        self.save_snapshot(&snap);
        if let Some(ref cb) = self.inner.callbacks.on_invites_changed {
            cb();
        }
        Ok(invite)
    }

    pub fn revoke_invite(&self, code: &str) -> bool {
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let before = s.friend_invites.len();
            s.friend_invites
                .retain(|i| !i.code.eq_ignore_ascii_case(code));
            if s.friend_invites.len() == before {
                return false;
            }
            s.clone()
        };
        self.save_snapshot(&snap);
        if let Some(ref cb) = self.inner.callbacks.on_invites_changed {
            cb();
        }
        true
    }

    pub fn revoke_all_invites(&self) {
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if s.friend_invites.is_empty() {
                return;
            }
            s.friend_invites.clear();
            s.clone()
        };
        self.save_snapshot(&snap);
        if let Some(ref cb) = self.inner.callbacks.on_invites_changed {
            cb();
        }
    }

    pub async fn use_invite_async(
        &self,
        code: &str,
        wait: Duration,
        cancel: &CancelToken,
    ) -> Result<(InviteResult, Option<Friend>), SharingError> {
        {
            let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if s
                .friend_invites
                .iter()
                .any(|i| i.code.eq_ignore_ascii_case(code))
            {
                return Ok((InviteResult::OwnCode, None));
            }
        }
        let topic = FriendInvite::topic(code);
        let mut found: Option<Friend> = None;
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::select! {
                    _ = cancel.cancelled() => return Err(SharingError::Cancelled),
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                }
            }
            let cards = FriendInbox::fetch_invite_async(
                &topic,
                false,
                &self.inner.endpoints,
                self.inner.allow_loopback,
                cancel,
            )
            .await?;
            let now = Self::now_secs();
            found = cards.iter().find_map(|c| {
                FriendInvite::open(
                    code,
                    Some(c),
                    now,
                    &self.inner.endpoints,
                    self.inner.allow_loopback,
                )
            });
            if found.is_some() {
                break;
            }
        }

        let Some(card) = found else {
            return Ok((InviteResult::NotFound, None));
        };
        if self.is_me(&card) {
            return Ok((InviteResult::OwnCode, Some(card)));
        }
        if self.find(&card.key).is_some() {
            return Ok((InviteResult::AlreadyFriends, Some(card)));
        }
        let proof = FriendInvite::proof(code);
        let res = self
            .request_add_async(card.clone(), wait, cancel, Some(&proof))
            .await?;
        let out = if res == FriendRequestResult::Accepted {
            InviteResult::Added
        } else {
            InviteResult::Sent
        };
        Ok((out, Some(card)))
    }

    pub async fn add_async(&self, friend: Friend, tell_them: bool) -> bool {
        self.try_add_async(friend, tell_them).await.unwrap_or(false)
    }

    /// Checked variant of [`Self::add_async`] that validates the friend card before saving or networking.
    pub async fn try_add_async(
        &self,
        mut friend: Friend,
        tell_them: bool,
    ) -> Result<bool, SharingError> {
        if !FriendIdentity::is_valid_friend_in(
            Some(&friend),
            &self.inner.endpoints,
            self.inner.allow_loopback,
        ) || !self.is_trusted_target_server(friend.server.as_deref())
        {
            return Err(SharingError::InvalidInput(
                "That friend card is not valid.".to_string(),
            ));
        }
        if let Some(canon) = SharingGuards::try_canonicalize_p256_key(Some(&friend.key)) {
            friend.key = canon;
        }
        if self.find(&friend.key).is_some() {
            return Ok(true);
        }
        let me = self.ensure_me()?;
        if friend.topic == me.topic {
            return Err(SharingError::InvalidInput(
                "That friend card points to our own inbox.".to_string(),
            ));
        }
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if s.friends.iter().any(|f| f.key == friend.key) {
                return Ok(true);
            }
            s.friends.push(friend.clone());
            s.clone()
        };
        self.save_snapshot(&snap);
        if let Some(ref cb) = self.inner.callbacks.on_list_changed {
            cb();
        }
        self.sync_profiles();
        if !tell_them {
            return Ok(true);
        }
        let mut note = FriendNote::new(
            FriendNoteKind::AddedYou,
            me.name.clone(),
            Self::now_secs(),
        );
        note.code = Some(me.friend_code());
        let sealed = FriendNotes::seal(&me, &friend, &note)?;
        let cancel = CancelToken::new();
        match self.post_to_friend_async(&friend, &sealed, true, false, &cancel)
        .await
        {
            Ok(()) => Ok(true),
            Err(e) => {
                self.log(&format!("Couldn't tell the new friend: {e}"));
                Ok(false)
            }
        }
    }

    pub async fn request_add_async(
        &self,
        mut friend: Friend,
        timeout: Duration,
        cancel: &CancelToken,
        invite: Option<&str>,
    ) -> Result<FriendRequestResult, SharingError> {
        if !FriendIdentity::is_valid_friend_in(
            Some(&friend),
            &self.inner.endpoints,
            self.inner.allow_loopback,
        ) || !self.is_trusted_target_server(friend.server.as_deref())
        {
            return Err(SharingError::InvalidInput(
                "That friend card is not valid.".to_string(),
            ));
        }
        if let Some(canon) = SharingGuards::try_canonicalize_p256_key(Some(&friend.key)) {
            friend.key = canon;
        }
        if self.find(&friend.key).is_some() {
            self.update_friend_card(friend);
            return Ok(FriendRequestResult::Accepted);
        }

        let me = self.ensure_me()?; // starts our inbox before the request is posted
        if friend.topic == me.topic {
            return Err(SharingError::InvalidInput(
                "That friend card points to our own inbox.".to_string(),
            ));
        }
        let (tx, rx) = oneshot::channel();
        let (request_id, had_previous, pending, snap) = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let prev_id = s
                .pending_friend_requests
                .iter()
                .find(|p| p.card.key == friend.key)
                .map(|p| p.request_id.clone());
            let had_prev = prev_id.is_some();
            let req_id = prev_id.unwrap_or_else(new_guid_n);

            {
                let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                if rt.friend_requests.contains_key(&req_id) {
                    return Ok(FriendRequestResult::NoResponse);
                }
                rt.friend_requests.insert(req_id.clone(), tx);
            }

            let pending = PendingFriendRequest {
                request_id: req_id.clone(),
                card: friend.clone(),
                sent: Self::now_secs(),
                by_invite: invite.is_some(),
            };
            s.pending_friend_requests
                .retain(|p| p.card.key != friend.key);
            s.pending_friend_requests.push(pending.clone());
            (req_id, had_prev, pending, s.clone())
        };
        self.save_snapshot(&snap);
        if let Some(ref cb) = self.inner.callbacks.on_invites_changed {
            cb();
        }

        let mut note = FriendNote::new(
            FriendNoteKind::FriendRequest,
            me.name.clone(),
            Self::now_secs(),
        );
        note.code = Some(me.friend_code());
        note.request_id = Some(request_id.clone());
        note.invite = invite.map(str::to_string);
        let sealed = match FriendNotes::seal(&me, &friend, &note) {
            Ok(s) => s,
            Err(e) => {
                self.inner
                    .rt
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .friend_requests
                    .remove(&request_id);
                if !had_previous {
                    self.forget_pending(&request_id);
                }
                return Err(e);
            }
        };

        let post_res = self
            .post_to_friend_async(&friend, &sealed, true, true, cancel)
            .await;

        if let Err(err) = post_res {
            self.inner
                .rt
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .friend_requests
                .remove(&request_id);
            if matches!(err, SharingError::Cancelled) {
                self.cancel_request_async(&pending).await;
                return Err(SharingError::Cancelled);
            }
            if !had_previous {
                self.forget_pending(&request_id);
            }
            return Err(err);
        }

        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err(SharingError::Cancelled),
            _ = tokio::time::sleep(timeout) => Ok(FriendRequestResult::NoResponse),
            res = rx => Ok(res.unwrap_or(FriendRequestResult::NoResponse)),
        };

        self.inner
            .rt
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .friend_requests
            .remove(&request_id);

        if matches!(outcome, Err(SharingError::Cancelled)) {
            self.cancel_request_async(&pending).await;
        }
        outcome
    }

    fn forget_pending(&self, request_id: &str) {
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let before = s.pending_friend_requests.len();
            s.pending_friend_requests
                .retain(|p| p.request_id != request_id);
            if s.pending_friend_requests.len() == before {
                return;
            }
            s.clone()
        };
        self.save_snapshot(&snap);
        if let Some(ref cb) = self.inner.callbacks.on_invites_changed {
            cb();
        }
    }

    pub async fn cancel_request_async(&self, pending: &PendingFriendRequest) {
        self.forget_pending(&pending.request_id);
        let Some(me) = self.me() else {
            return;
        };
        self.remove_friend_added_by_request(&pending.card.key, &pending.request_id);
        let mut cancel_note = FriendNote::new(
            FriendNoteKind::FriendRequestCancelled,
            me.name.clone(),
            Self::now_secs(),
        );
        cancel_note.code = Some(me.friend_code());
        cancel_note.request_id = Some(pending.request_id.clone());
        let Ok(sealed) = FriendNotes::seal(&me, &pending.card, &cancel_note) else {
            return;
        };
        let cancel = CancelToken::new();
        if let Err(e) = self
            .post_to_friend_async(&pending.card, &sealed, true, true, &cancel)
            .await
        {
            self.log(&format!(
                "Couldn't withdraw the request to {}: {e}",
                pending.card.name
            ));
        }
    }

    pub async fn respond_to_friend_request_async(
        &self,
        friend: Friend,
        request_id: &str,
        accepted: bool,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        if !self.is_trusted_target_server(friend.server.as_deref()) {
            return Err(SharingError::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "Refused untrusted inbox server URL.",
            )));
        }
        let me = self.ensure_me()?;
        let mut note = FriendNote::new(
            FriendNoteKind::FriendResponse,
            me.name.clone(),
            Self::now_secs(),
        );
        note.request_id = Some(request_id.to_string());
        note.accepted = Some(accepted);
        let sealed = FriendNotes::seal(&me, &friend, &note)?;
        self.post_to_friend_async(&friend, &sealed, true, true, cancel)
            .await?;

        let not_cancelled = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            !rt.cancelled_friend_requests.contains(request_id)
        };
        if accepted && not_cancelled {
            self.add_or_update_friend(friend.clone(), Some(request_id.to_string()));
        }
        self.forget_incoming(&friend.key, request_id);
        Ok(())
    }

    fn forget_incoming(&self, sender: &str, request_id: &str) {
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let before = s.incoming_friend_requests.len();
            s.incoming_friend_requests
                .retain(|p| !(p.request_id == request_id && p.card.key == sender));
            if s.incoming_friend_requests.len() == before {
                return;
            }
            s.clone()
        };
        self.save_snapshot(&snap);
        if let Some(ref cb) = self.inner.callbacks.on_invites_changed {
            cb();
        }
    }

    /// The inbox topic of the identity we hold now, without loading one.
    fn loaded_topic(&self) -> Option<String> {
        let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        rt.me.as_ref().map(|me| me.topic.clone())
    }

    fn add_or_update_friend(&self, mut card: Friend, request_id: Option<String>) {
        if let Some(canon) = SharingGuards::try_canonicalize_p256_key(Some(&card.key)) {
            card.key = canon;
        }
        if self.find(&card.key).is_some() {
            self.update_friend_card(card);
            return;
        }
        let my_topic = self.loaded_topic();
        {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if !self.is_trusted_target_server_in(&s, card.server.as_deref()) {
                return;
            }
            if my_topic.as_deref() == Some(card.topic.as_str()) {
                return;
            }
            if s.friends.iter().any(|f| f.key == card.key) {
                return;
            }
            card.added_by_request_id = request_id;
            s.friends.push(card);
        }
        self.save_settings_now();
        if let Some(ref cb) = self.inner.callbacks.on_list_changed {
            cb();
        }
        self.sync_profiles();
    }

    fn has_trusted_server(&self, card: &Friend) -> bool {
        self.is_trusted_target_server(card.server.as_deref())
    }

    fn update_friend_card(&self, mut card: Friend) {
        let my_topic = self.loaded_topic();
        {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if !self.is_trusted_target_server_in(&s, card.server.as_deref()) {
                return;
            }
            if my_topic.as_deref() == Some(card.topic.as_str()) {
                return;
            }
            let Some(pos) = s.friends.iter().position(|f| f.key == card.key) else {
                return;
            };
            // Prevent silent migration of an existing friend card from Holm's relay to an unrelated custom host.
            if s.friends[pos].server != card.server
                && !SharingGuards::is_trusted_inbox_server_in(
                    card.server.as_deref(),
                    s.friends_server.as_deref(),
                    s.allow_legacy_ntfy,
                    &self.inner.endpoints,
                    self.inner.allow_loopback,
                )
            {
                return;
            }
            if card.added_by_request_id.is_none() {
                card.added_by_request_id = s.friends[pos].added_by_request_id.clone();
            }
            card.keep_profile_of(&s.friends[pos]);
            s.friends[pos] = card;
        }
        self.save_settings_now();
    }

    fn remove_friend_added_by_request(&self, sender_key: &str, request_id: &str) -> bool {
        if sender_key.is_empty() || request_id.is_empty() {
            return false;
        }
        {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let before = s.friends.len();
            s.friends.retain(|f| {
                !(f.key == sender_key && f.added_by_request_id.as_deref() == Some(request_id))
            });
            if s.friends.len() == before {
                return false;
            }
        }
        self.save_settings_now();
        if let Some(ref cb) = self.inner.callbacks.on_list_changed {
            cb();
        }
        true
    }

    pub async fn remove_async(&self, friend: &Friend) -> bool {
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let before = s.friends.len();
            s.friends.retain(|f| f.key != friend.key);
            if s.friends.len() == before {
                return true;
            }
            s.clone()
        };
        self.save_snapshot(&snap);
        if let Some(ref cb) = self.inner.callbacks.on_list_changed {
            cb();
        }

        let Some(me) = self.me() else {
            self.log(&format!(
                "Couldn't tell {} that they were removed: our friend identity is unavailable",
                friend.name
            ));
            return false;
        };

        let note = FriendNote::new(
            FriendNoteKind::RemovedYou,
            me.name.clone(),
            Self::now_secs(),
        );
        let Ok(sealed) = FriendNotes::seal(&me, friend, &note) else {
            return false;
        };
        let cancel = CancelToken::new();
        match self.post_to_friend_async(friend, &sealed, true, false, &cancel)
        .await
        {
            Ok(()) => true,
            Err(e) => {
                self.log(&format!(
                    "Couldn't tell {} that they were removed: {e}",
                    friend.name
                ));
                false
            }
        }
    }

    // ───────────── Messaging, Beam & Presence ─────────────

    pub fn my_public_key(&self) -> Option<String> {
        self.me().map(|m| m.public_key)
    }

    /// The 32-byte key for encrypting `chats.json` on disk, derived from our identity; `None` before we have one.
    pub fn chat_storage_key(&self) -> Option<Zeroizing<[u8; 32]>> {
        let me = self.me()?;
        let ptr = std::ptr::from_ref(me.private_key()) as usize;
        let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        if rt.storage_key_owner_ptr != ptr || rt.storage_key.is_none() {
            let derived = Self::derive_chat_storage_key(&me).ok()?;
            rt.storage_key = Some(derived);
            rt.storage_key_owner_ptr = ptr;
        }
        rt.storage_key.clone()
    }

    fn derive_chat_storage_key(me: &FriendIdentity) -> Result<Zeroizing<[u8; 32]>, SharingError> {
        ChatCrypto::derive_storage_key(me).map_err(SharingError::from)
    }

    async fn post_logged_async(
        &self,
        what: &str,
        to: &Friend,
        sealed: &str,
        sensitive: bool,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        if Diag::is_enabled() {
            let srv = to.server.as_deref().unwrap_or("the default server");
            self.log(&format!(
                "Friends: sending a {what} to {} ({} on {srv})",
                to.name, to.topic
            ));
        }
        match self
            .post_to_friend_async(to, sealed, true, sensitive, cancel)
            .await
        {
            Ok(()) => {
                if Diag::is_enabled() {
                    self.log(&format!("Friends: {}'s inbox took the {what}", to.name));
                }
                Ok(())
            }
            Err(e) => {
                self.log(&format!("Friends: the {what} to {} failed: {e}", to.name));
                Err(e)
            }
        }
    }

    pub async fn invite_to_files_async(
        &self,
        to: &Friend,
        secret: &[u8],
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let mut note = FriendNote::new(FriendNoteKind::Files, me.name.clone(), Self::now_secs());
        note.secret = Some(secret.to_vec());
        let sealed = FriendNotes::seal(&me, to, &note)?;
        self.post_logged_async("file offer", to, &sealed, true, cancel)
            .await
    }

    pub async fn invite_to_stream_async(
        &self,
        to: &Friend,
        secret: &[u8],
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let mut note = FriendNote::new(FriendNoteKind::Stream, me.name.clone(), Self::now_secs());
        note.secret = Some(secret.to_vec());
        let sealed = FriendNotes::seal(&me, to, &note)?;
        self.post_logged_async("stream invitation", to, &sealed, true, cancel)
            .await
    }

    /// Leaves a note asking the friend's notch to ring for our video call, meeting on the relay with `secret`.
    pub async fn invite_to_call_async(
        &self,
        to: &Friend,
        secret: &[u8],
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let mut note =
            FriendNote::new(FriendNoteKind::VideoCall, me.name.clone(), Self::now_secs());
        note.secret = Some(secret.to_vec());
        let sealed = FriendNotes::seal(&me, to, &note)?;
        self.post_logged_async("call", to, &sealed, true, cancel).await
    }

    pub fn wave(&self, to: &Friend) -> bool {
        let allowed = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.waves_out.allow(&to.key, Timestamp::now())
        };
        if !allowed {
            return false;
        }
        if let Ok(me) = self.ensure_me() {
            self.tell(&me, to, FriendNoteKind::Wave);
        }
        true
    }

    pub fn wave_wait(&self, to: &Friend) -> Duration {
        let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        rt.waves_out.wait(&to.key, Timestamp::now())
    }

    pub async fn send_chat_async(
        &self,
        to: &Friend,
        id: &str,
        text: &str,
        sent: i64,
        gif: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let device_id = self.device_id();
        let mut note = FriendNote::new(FriendNoteKind::Chat, me.name.clone(), sent);
        note.text = Some(gif.unwrap_or(text).to_string());
        note.message_id = Some(id.to_string());
        note.gif = gif.map(str::to_string);
        let sealed = FriendNotes::seal(&me, to, &note)?;
        self.post_to_friend_async(to, &sealed, true, false, cancel)
        .await?;
        if to.key != me.public_key {
            let mut echo = FriendNote::new(FriendNoteKind::Chat, self.inner.seal.device_name(), sent);
            echo.code = Some(to.key.clone());
            echo.text = Some(gif.unwrap_or(text).to_string());
            echo.message_id = Some(id.to_string());
            echo.gif = gif.map(str::to_string);
            echo.device = Some(device_id);
            self.spawn_echo_own(me, echo);
        }
        Ok(())
    }

    pub async fn send_reaction_async(
        &self,
        to: &Friend,
        message_id: &str,
        emoji: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let device_id = self.device_id();
        let sent = Self::now_secs();
        let mut note = FriendNote::new(FriendNoteKind::Reaction, me.name.clone(), sent);
        note.text = emoji.map(str::to_string);
        note.message_id = Some(message_id.to_string());
        let sealed = FriendNotes::seal(&me, to, &note)?;
        self.post_to_friend_async(to, &sealed, true, false, cancel)
        .await?;
        if to.key != me.public_key {
            let mut echo =
                FriendNote::new(FriendNoteKind::Reaction, self.inner.seal.device_name(), sent);
            echo.code = Some(to.key.clone());
            echo.text = emoji.map(str::to_string);
            echo.message_id = Some(message_id.to_string());
            echo.device = Some(device_id);
            self.spawn_echo_own(me, echo);
        }
        Ok(())
    }

    /// Sends an edit for a previously sent 1:1 chat message and echoes it to own PCs.
    pub async fn send_chat_edit_async(
        &self,
        to: &Friend,
        message_id: &str,
        new_text: &str,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let device_id = self.device_id();
        let sent = Self::now_secs();
        let mut note = FriendNote::new(FriendNoteKind::ChatEdit, me.name.clone(), sent);
        note.text = Some(new_text.to_string());
        note.message_id = Some(message_id.to_string());
        let sealed = FriendNotes::seal(&me, to, &note)?;
        self.post_to_friend_async(to, &sealed, true, false, cancel)
        .await?;
        if to.key != me.public_key {
            let mut echo =
                FriendNote::new(FriendNoteKind::ChatEdit, self.inner.seal.device_name(), sent);
            echo.code = Some(to.key.clone());
            echo.text = Some(new_text.to_string());
            echo.message_id = Some(message_id.to_string());
            echo.device = Some(device_id);
            self.spawn_echo_own(me, echo);
        }
        Ok(())
    }

    /// Sends a group's member list (split into <= 4 KB notes if needed) to every other member and own PCs.
    pub async fn send_group_invite_async(
        &self,
        group: &ChatGroup,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let device_id = self.device_id();
        let sent = Self::now_secs();
        let targets = self.group_targets(group, &me);
        let dev_name = self.inner.seal.device_name();
        for part in GroupInvite::parts(group) {
            let mut note = FriendNote::new(FriendNoteKind::GroupInvite, me.name.clone(), sent);
            note.text = Some(part.clone());
            note.group_id = Some(group.id.clone());
            self.post_to_group_members_async(&me, &targets, &note, cancel)
                .await?;
            let mut echo = FriendNote::new(FriendNoteKind::GroupInvite, dev_name.clone(), sent);
            echo.text = Some(part);
            echo.group_id = Some(group.id.clone());
            echo.device = Some(device_id.clone());
            self.spawn_echo_own(me.clone(), echo);
        }
        Ok(())
    }

    /// Sends a pairwise-sealed group chat message or GIF to every other member and own PCs.
    pub async fn send_group_chat_async(
        &self,
        group: &ChatGroup,
        message_id: &str,
        text: &str,
        sent: i64,
        gif: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let device_id = self.device_id();
        let targets = self.group_targets(group, &me);
        let body = gif.unwrap_or(text).to_string();
        let mut note = FriendNote::new(FriendNoteKind::GroupChat, me.name.clone(), sent);
        note.text = Some(body.clone());
        note.message_id = Some(message_id.to_string());
        note.gif = gif.map(str::to_string);
        note.group_id = Some(group.id.clone());
        self.post_to_group_members_async(&me, &targets, &note, cancel)
            .await?;
        let mut echo =
            FriendNote::new(FriendNoteKind::GroupChat, self.inner.seal.device_name(), sent);
        echo.text = Some(body);
        echo.message_id = Some(message_id.to_string());
        echo.gif = gif.map(str::to_string);
        echo.group_id = Some(group.id.clone());
        echo.device = Some(device_id);
        self.spawn_echo_own(me, echo);
        Ok(())
    }

    /// Sends a reaction to a group chat message to every other member and own PCs.
    pub async fn send_group_reaction_async(
        &self,
        group: &ChatGroup,
        message_id: &str,
        emoji: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let device_id = self.device_id();
        let sent = Self::now_secs();
        let targets = self.group_targets(group, &me);
        let mut note = FriendNote::new(FriendNoteKind::GroupReaction, me.name.clone(), sent);
        note.text = emoji.map(str::to_string);
        note.message_id = Some(message_id.to_string());
        note.group_id = Some(group.id.clone());
        self.post_to_group_members_async(&me, &targets, &note, cancel)
            .await?;
        let mut echo = FriendNote::new(
            FriendNoteKind::GroupReaction,
            self.inner.seal.device_name(),
            sent,
        );
        echo.text = emoji.map(str::to_string);
        echo.message_id = Some(message_id.to_string());
        echo.group_id = Some(group.id.clone());
        echo.device = Some(device_id);
        self.spawn_echo_own(me, echo);
        Ok(())
    }

    /// Tells every other member (and our own other PCs) that we left the group.
    pub async fn send_group_leave_async(
        &self,
        group: &ChatGroup,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let device_id = self.device_id();
        let sent = Self::now_secs();
        let targets = self.group_targets(group, &me);
        if !targets.is_empty() {
            let mut note = FriendNote::new(FriendNoteKind::GroupLeave, me.name.clone(), sent);
            note.group_id = Some(group.id.clone());
            if let Err(e) = self
                .post_to_group_members_async(&me, &targets, &note, cancel)
                .await
            {
                self.log(&format!("Group leave delivery failed: {e}"));
            }
        }
        let mut echo = FriendNote::new(
            FriendNoteKind::GroupLeave,
            self.inner.seal.device_name(),
            sent,
        );
        echo.group_id = Some(group.id.clone());
        echo.device = Some(device_id);
        self.spawn_echo_own(me, echo);
        Ok(())
    }

    /// Sends an edit for a previously sent group chat message to every member and echoes it to own PCs.
    pub async fn send_group_chat_edit_async(
        &self,
        group: &ChatGroup,
        message_id: &str,
        new_text: &str,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let device_id = self.device_id();
        let sent = Self::now_secs();
        let targets = self.group_targets(group, &me);
        let mut note = FriendNote::new(FriendNoteKind::GroupChatEdit, me.name.clone(), sent);
        note.text = Some(new_text.to_string());
        note.message_id = Some(message_id.to_string());
        note.group_id = Some(group.id.clone());
        self.post_to_group_members_async(&me, &targets, &note, cancel)
            .await?;
        let mut echo = FriendNote::new(
            FriendNoteKind::GroupChatEdit,
            self.inner.seal.device_name(),
            sent,
        );
        echo.text = Some(new_text.to_string());
        echo.message_id = Some(message_id.to_string());
        echo.group_id = Some(group.id.clone());
        echo.device = Some(device_id);
        self.spawn_echo_own(me, echo);
        Ok(())
    }

    /// Who a group note goes to: every other valid member, by our own card of them when they are a friend, and
    /// only on a server we write to.
    fn group_targets(&self, group: &ChatGroup, me: &FriendIdentity) -> Vec<Friend> {
        group
            .members
            .iter()
            .filter(|m| m.key != me.public_key && m.is_valid())
            .map(|m| self.find(&m.key).unwrap_or_else(|| m.to_friend()))
            .filter(|f| self.is_trusted_target_server(f.server.as_deref()))
            .collect()
    }

    async fn post_to_group_members_async(
        &self,
        me: &FriendIdentity,
        targets: &[Friend],
        note: &FriendNote,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        if targets.is_empty() {
            return Ok(());
        }
        let mut join_set = JoinSet::new();
        let mut last_err: Option<SharingError> = None;
        let mut succeeded = 0usize;
        for member in targets {
            let member = member.clone();
            let sealed = match FriendNotes::seal(me, &member, note) {
                Ok(s) => s,
                Err(e) => {
                    self.log(&format!("Group note to {} failed: {e}", member.name));
                    last_err = Some(e);
                    continue;
                }
            };
            let svc = self.clone();
            let cancel = cancel.clone();
            let name = member.name.clone();
            join_set.spawn(async move {
                let res = svc
                    .post_to_friend_async(&member, &sealed, true, false, &cancel)
                    .await;
                (name, res)
            });
        }
        while let Some(joined) = join_set.join_next().await {
            match joined {
                Ok((_, Ok(()))) => succeeded += 1,
                Ok((name, Err(e))) => {
                    self.log(&format!("Group note to {name} failed: {e}"));
                    last_err = Some(e);
                }
                Err(e) => {
                    self.log(&format!("Group note task failed: {e}"));
                }
            }
        }
        if succeeded == 0
            && let Some(err) = last_err
        {
            return Err(err);
        }
        Ok(())
    }

    fn spawn_echo_own(&self, me: FriendIdentity, note: FriendNote) {
        let svc = self.clone();
        tokio::spawn(async move {
            let dev_name = svc.inner.seal.device_name();
            let own = Self::own_card(&me, &dev_name);
            let Ok(sealed) = FriendNotes::seal(&me, &own, &note) else {
                return;
            };
            let cancel = CancelToken::new();
            let res = tokio::time::timeout(
                Duration::from_secs(20),
                svc.post_to_friend_async(&own, &sealed, true, false, &cancel),
            )
            .await;
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => svc.log(&format!("Own chat sync echo failed: {e}")),
                Err(_) => svc.log("Own chat sync echo failed: timed out"),
            }
        });
    }

    pub fn ask_if_here(&self, friend: &Friend) {
        let (following, me) = {
            let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            (rt.follow.is_some(), rt.me.clone())
        };
        let (true, Some(me)) = (following, me) else {
            return;
        };
        let should = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.presence.should_ask(&friend.key, Timestamp::now())
        };
        if should {
            self.tell(&me, friend, FriendNoteKind::Ping);
        }
    }

    pub fn tell_waiting(&self, friend: &Friend) {
        let (following, me) = {
            let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            (rt.follow.is_some(), rt.me.clone())
        };
        if let (true, Some(me)) = (following, me) {
            self.tell(&me, friend, FriendNoteKind::Waiting);
        }
    }

    pub fn mark_offline(&self, friend: &Friend) {
        let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        rt.presence.forget(&friend.key);
    }

    pub fn ping_all(&self, max: usize) {
        let (following, me) = {
            let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            (rt.follow.is_some(), rt.me.clone())
        };
        let (true, Some(me)) = (following, me) else {
            return;
        };
        let friends: Vec<Friend> = self
            .inner
            .settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .friends
            .iter()
            .take(max)
            .cloned()
            .collect();
        let now = Timestamp::now();
        for friend in friends {
            let should = {
                let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                rt.presence.should_ask(&friend.key, now)
            };
            if should {
                self.tell(&me, &friend, FriendNoteKind::Ping);
            }
        }
        let ask_own = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.presence.should_ask(&me.public_key, now)
        };
        if ask_own {
            self.announce_device(true);
        }
    }

    pub fn activity_of(&self, friend: &Friend) -> Option<FriendActivity> {
        let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        if rt.presence.is_online(&friend.key, Timestamp::now()) {
            rt.activities.get(&friend.key).cloned().flatten()
        } else {
            None
        }
    }

    pub fn trophies_of(&self, friend: &Friend) -> Option<i32> {
        let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        rt.trophies.get(&friend.key).copied()
    }

    pub fn is_online(&self, friend: &Friend) -> bool {
        let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        rt.presence.is_online(&friend.key, Timestamp::now())
    }

    // ───────────── Own Devices ─────────────

    pub fn device_id(&self) -> String {
        let (id, snap) = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(ref existing) = s.device_id
                && OwnDevice::is_id(Some(existing))
            {
                return existing.clone();
            }
            let fresh = OwnDevice::new_id();
            s.device_id = Some(fresh.clone());
            (fresh, s.clone())
        };
        self.save_snapshot(&snap);
        id
    }

    pub fn own_devices_now(&self) -> Vec<OwnDevice> {
        let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        if rt.follow.is_none() {
            Vec::new()
        } else {
            rt.devices.recent(Timestamp::now())
        }
    }

    fn own_card(me: &FriendIdentity, name: &str) -> Friend {
        Friend {
            name: name.to_string(),
            topic: me.topic.clone(),
            key: me.public_key.clone(),
            server: Some(me.server.clone()),
            ..Default::default()
        }
    }

    pub fn card_of(&self, device: &OwnDevice) -> Result<Friend, SharingError> {
        let me = self.ensure_me()?;
        Ok(Self::own_card(&me, &device.name))
    }

    pub async fn invite_device_async(
        &self,
        device: &OwnDevice,
        secret: &[u8],
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let mut note = FriendNote::new(
            FriendNoteKind::Files,
            self.inner.seal.device_name(),
            Self::now_secs(),
        );
        note.secret = Some(secret.to_vec());
        note.device = Some(self.device_id());
        note.for_device = Some(device.id.clone());
        let card = Self::own_card(&me, &device.name);
        let sealed = FriendNotes::seal(&me, &card, &note)?;
        self.post_logged_async("device file offer", &card, &sealed, false, cancel)
            .await
    }

    /// Asks our account's other devices to announce themselves again.
    pub fn ask_for_devices(&self) {
        self.announce_device(true);
    }

    pub fn forget_device(&self, device: &OwnDevice) {
        {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.devices.forget(&device.id);
        }
        if let Some(ref cb) = self.inner.callbacks.on_own_devices_changed {
            cb();
        }
    }

    fn announce_device(&self, query: bool) {
        let (following, me) = {
            let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            (rt.follow.is_some(), rt.me.clone())
        };
        let (true, Some(me)) = (following, me) else {
            return;
        };
        let mut note = FriendNote::new(
            FriendNoteKind::Device,
            self.inner.seal.device_name(),
            Self::now_secs(),
        );
        note.device = Some(self.device_id());
        note.query = if query { Some(true) } else { None };
        let card = Self::own_card(&me, "");
        let Ok(sealed) = FriendNotes::seal(&me, &card, &note) else {
            return;
        };
        let svc = self.clone();
        tokio::spawn(async move {
            let cancel = CancelToken::new();
            if let Err(e) = svc.post_to_friend_async(&card, &sealed, false, false, &cancel)
            .await
            {
                svc.log(&format!("Friends: couldn't reach our own inbox: {e}"));
            }
        });
    }

    // ───────────── Lifecycle & Note Dispatch ─────────────

    pub fn restart(&self) {
        self.stop();
        let (beam, friends_server, friends_since, friends_relay_since, follow_http_inbox) = {
            let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            (
                s.beam,
                s.friends_server.clone(),
                s.friends_since,
                s.friends_relay_since,
                // Follow custom server always; follow unauthenticated ntfy.sh ONLY when opted in or pre-relay
                // initial migration.
                s.friends_server.is_some() || s.allow_legacy_ntfy || !s.friends_relay,
            )
        };
        if !beam {
            return;
        }
        let Some(me) = self.me() else {
            return;
        };

        let cts = CancelToken::new();
        let ntfy_cts = follow_http_inbox.then(|| cts.child_token());
        let my_gen = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.follow_gen += 1;
            rt.follow = Some(cts.clone());
            rt.ntfy_follow = ntfy_cts.clone();
            rt.follow_gen
        };

        let svc_recv = self.clone();
        let received: NoteReceivedFn = Arc::new(move |id, age, text| {
            let svc = svc_recv.clone();
            Box::pin(async move {
                let active = {
                    let rt = svc.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.follow_gen == my_gen && rt.follow.is_some()
                };
                if active {
                    svc.handle(&id, age, &text);
                }
            })
        });

        let svc_ntfy = self.clone();
        let handled_ntfy: TimeHandledFn = Arc::new(move |time| {
            {
                let rt = svc_ntfy.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                if rt.follow_gen != my_gen || rt.follow.is_none() {
                    return;
                }
                drop(rt);
                let mut s = svc_ntfy
                    .inner
                    .settings
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                s.friends_since = Some(time);
            }
            svc_ntfy.schedule_save();
        });

        let log_fn: LogFn = {
            let svc = self.clone();
            Arc::new(move |msg| svc.log(msg))
        };

        let ep = self.inner.endpoints.clone();
        let allow_loop = self.inner.allow_loopback;
        let topic_ntfy = me.topic.clone();
        let server_ntfy = friends_server.clone();
        let recv_ntfy = Arc::clone(&received);
        let log_ntfy = Arc::clone(&log_fn);
        if let Some(cts_ntfy) = ntfy_cts {
            tokio::spawn(async move {
                FriendInbox::follow_async(
                    server_ntfy,
                    topic_ntfy,
                    friends_since,
                    ep,
                    allow_loop,
                    recv_ntfy,
                    handled_ntfy,
                    Some(log_ntfy),
                    cts_ntfy,
                )
                .await;
            });
        }

        if friends_server.is_none() {
            let svc_rel = self.clone();
            let handled_relay: TimeHandledFn = Arc::new(move |time| {
                {
                    let rt = svc_rel.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    if rt.follow_gen != my_gen || rt.follow.is_none() {
                        return;
                    }
                    drop(rt);
                    let mut s = svc_rel
                        .inner
                        .settings
                        .lock()
                        .unwrap_or_else(|p| p.into_inner());
                    s.friends_relay_since = Some(time);
                }
                svc_rel.schedule_save();
            });
            let svc_conn = self.clone();
            let connected: ConnectedFn = Arc::new(move || {
                let active = {
                    let rt = svc_conn.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.follow_gen == my_gen && rt.follow.is_some()
                };
                if active {
                    svc_conn.move_to_relay();
                    svc_conn.announce_device(true);
                }
            });

            let ep_rel = self.inner.endpoints.clone();
            let topic_rel = me.topic;
            let read_token = Some(me.relay_read_token);
            let relay_since = Some(friends_relay_since.unwrap_or_else(Self::now_secs));
            let cts_rel = cts.clone();
            tokio::spawn(async move {
                FriendInbox::follow_relay_async(
                    topic_rel,
                    relay_since,
                    read_token,
                    ep_rel,
                    allow_loop,
                    received,
                    handled_relay,
                    Some(connected),
                    Some(log_fn),
                    cts_rel,
                )
                .await;
            });
        }

        self.sync_profiles();
        if friends_server.is_some() {
            self.announce_device(true);
        }
        // Keep own account devices fresh while connected so idle PCs don't silently disappear from Beam.
        let svc_hb = self.clone();
        let cts_hb = cts;
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cts_hb.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_secs(4 * 60)) => {
                        if cts_hb.is_cancelled() {
                            break;
                        }
                        let active = {
                            let rt = svc_hb.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                            rt.follow_gen == my_gen && rt.follow.is_some()
                        };
                        if active {
                            svc_hb.announce_device(false);
                        } else {
                            break;
                        }
                    }
                }
            }
        });
    }

    /// The relay let us in for the first time: from now on our friend code names it, and every friend gets the
    /// new code. Unless legacy ntfy compatibility is opted in, the unauthenticated ntfy listener stops
    /// immediately so relay security controls cannot be bypassed.
    pub fn move_to_relay(&self) {
        let Some(me) = self.me() else {
            return;
        };
        {
            let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if s.friends_relay || s.friends_server.is_some() {
                return;
            }
        }
        // Our identity names the relay before the setting says so and is saved.
        if let Ok(pkcs8) = me.export_pkcs8()
            && let Ok(priv_key) = import_p256_private_pkcs8(&pkcs8)
            && let Ok(updated_me) = FriendIdentity::new_in(
                &me.name,
                &me.topic,
                Some(&self.inner.endpoints.relay_server),
                priv_key,
                self.inner.endpoints.clone(),
            )
        {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.me = Some(updated_me);
        }
        let (friends, legacy_ntfy) = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if s.friends_relay || s.friends_server.is_some() {
                return;
            }
            s.friends_relay = true;
            (s.friends.clone(), s.allow_legacy_ntfy)
        };
        self.save_settings_now();
        if !legacy_ntfy {
            let ntfy = {
                let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                rt.ntfy_follow.take()
            };
            if let Some(ntfy) = ntfy {
                ntfy.cancel();
            }
        }
        self.log("Friends: our inbox moved to the relay");
        self.reintroduce(&friends);
    }

    pub fn stop(&self) {
        let (ntfy, old) = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.follow_gen += 1;
            (rt.ntfy_follow.take(), rt.follow.take())
        };
        if let Some(c) = ntfy {
            c.cancel();
        }
        if let Some(c) = old {
            c.cancel();
        }
        self.flush_pending_save();
    }

    /// Stops following, writes what still waits and forgets the keys held in memory.
    pub fn dispose(&self) {
        self.stop();
        {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.storage_key = None; // zeroed as it goes
            rt.storage_key_owner_ptr = 0;
            rt.me = None;
        }
        FriendInvite::clear_cache();
    }

    fn tell(&self, me: &FriendIdentity, to: &Friend, kind: FriendNoteKind) {
        if !self.is_trusted_target_server(to.server.as_deref()) {
            return;
        }
        let presence = matches!(kind, FriendNoteKind::Ping | FriendNoteKind::Here);
        let activity = if presence {
            self.inner
                .callbacks
                .my_activity
                .as_ref()
                .and_then(|f| f())
        } else {
            None
        };
        let trophies = if presence {
            self.inner
                .callbacks
                .my_trophies
                .as_ref()
                .and_then(|f| f())
        } else {
            None
        };
        let mut note = FriendNote::new(kind, me.name.clone(), Self::now_secs());
        note.activity = activity;
        note.trophies = trophies;
        let Ok(sealed) = FriendNotes::seal(me, to, &note) else {
            return;
        };
        let to = to.clone();
        let svc = self.clone();
        tokio::spawn(async move {
            let cancel = CancelToken::new();
            if let Err(e) = svc.post_to_friend_async(&to, &sealed, !presence, false, &cancel)
            .await
            {
                svc.log(&format!("Friends: couldn't reach {}'s inbox: {e}", to.name));
            }
        });
    }

    fn saw_online(&self, friend: &Friend) {
        let first = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.presence.saw(&friend.key, Timestamp::now())
        };
        if first && let Some(ref cb) = self.inner.callbacks.on_friend_online {
            cb(friend.clone());
        }
    }

    pub fn handle_note_for_test(&self, id: &str, age: i64, text: &str) {
        self.handle(id, age, text);
    }

    fn handle(&self, id: &str, age: i64, text: &str) {
        let Some(me) = self.me() else {
            return;
        };
        let now = Self::now_secs();
        let server_age = age.max(0);
        let transport_id = Self::is_seen_id(id);
        // In-memory transport dedup first: never persist unauthenticated transport ids or thrash disk on garbage notes.
        let (pruned, duplicate) = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            let pruned = Self::maintain_seen_locked(&mut s, &mut rt, now);
            let duplicate =
                transport_id && (rt.seen_transport_ids.contains(id) || rt.seen_ids.contains(id));
            (pruned, duplicate)
        };
        if duplicate {
            if pruned {
                self.schedule_save();
            }
            return;
        }

        let opened =
            FriendNotes::open_in(&me, text, &self.inner.endpoints, self.inner.allow_loopback);
        if transport_id {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.seen_transport_ids.add(id);
        }
        let Some((note, sender)) = opened else {
            self.log("Friends: a note that isn't for us");
            return;
        };

        self.handle_opened(&me, text, note, &sender, now, server_age);
        // Whatever became of the note, what the pruning dropped gets written.
        if pruned {
            self.schedule_save();
        }
    }

    /// Keeps a note's replay id (for its sender); true if it wasn't kept yet.
    fn remember_replay(&self, replay_id: &str, now: i64, sender: &str) -> bool {
        let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
        let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
        Self::remember_seen_locked(&mut s, &mut rt, replay_id, now, Some(sender))
    }

    /// A note we act on: its replay id is kept across restarts, saved with the next debounced write.
    fn persist_replay(&self, replay_id: &str, now: i64, sender: &str) {
        if self.remember_replay(replay_id, now, sender) {
            self.schedule_save();
        }
    }

    fn is_group_member(&self, group_id: &str, key: &str) -> bool {
        self.inner
            .callbacks
            .is_group_member
            .as_ref()
            .is_some_and(|check| check(group_id, key))
    }

    /// A note that opened: who it is from is certain. The order of the checks is the C# build's.
    fn handle_opened(
        &self,
        me: &FriendIdentity,
        text: &str,
        note: FriendNote,
        sender: &str,
        now: i64,
        server_age: i64,
    ) {
        let guard = &self.inner.guard;
        // Hard drop blocked peers immediately after cryptographic sender identification (zero UI/disk impact).
        let is_own = sender == me.public_key;
        if !is_own && self.is_blocked(Some(sender)) {
            return;
        }

        if !FriendNotes::is_sent_time_plausible(note.sent, now) {
            self.log("Friends: ignored a note with an implausible sender timestamp");
            return;
        }

        let sender_age = now.saturating_sub(note.sent).max(0);
        // Live notes tolerate bounded sender clock skew, but never allow hours/days-old notes to look fresh via
        // a server age of 0.
        let live_age = if sender_age <= Self::MAX_LIVE_SENDER_AGE_SECONDS {
            sender_age.min(server_age)
        } else {
            sender_age
        };
        let friend = if is_own { None } else { self.find(sender) };
        if Diag::is_enabled() {
            let from_desc = if is_own {
                format!("own device {}", note.device.as_deref().unwrap_or(""))
            } else {
                friend
                    .as_ref()
                    .map(|f| f.name.clone())
                    .unwrap_or_else(|| "someone not a friend".to_string())
            };
            self.log(&format!(
                "Friends: {:?} from {from_desc}, sent {sender_age}s ago, at the server {server_age}s ago",
                note.kind
            ));
        }

        if let Some(ref f) = friend
            && FriendIdentity::is_blocked_server(f.server.as_deref())
        {
            self.log("Friends: ignored note from blocked server");
            return;
        }
        if !is_own && guard.is_quarantined(sender, now) {
            return;
        }

        // Read-only replay check first so replayed notes never consume PeerGuard quota or re-dispatch.
        let replay_id = FriendNotes::replay_id(text, &note);
        let replayed = {
            let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.seen_ids.contains(&replay_id)
        };
        if replayed {
            self.log("Friends: ignored replayed note");
            return;
        }
        let persist_replay = || self.persist_replay(&replay_id, now, sender);

        if is_own {
            persist_replay();
            self.handle_own(me, &note, live_age, server_age);
            return;
        }

        // Reject friend-only note kinds from non-friends BEFORE touching persistent FriendsSeen or disk.
        if friend.is_none() {
            match note.kind {
                FriendNoteKind::AddedYou
                | FriendNoteKind::FriendRequest
                | FriendNoteKind::FriendResponse
                | FriendNoteKind::FriendRequestCancelled => {}
                FriendNoteKind::GroupInvite => {
                    if !note
                        .group_id
                        .as_deref()
                        .is_some_and(|gid| self.is_group_member(gid, sender))
                    {
                        guard.record_violation(sender, now, "stranger group-invite part");
                        return;
                    }
                }
                FriendNoteKind::GroupChat
                | FriendNoteKind::GroupReaction
                | FriendNoteKind::GroupLeave
                | FriendNoteKind::GroupChatEdit => {
                    if !note
                        .group_id
                        .as_deref()
                        .is_some_and(|gid| self.is_group_member(gid, sender))
                    {
                        return;
                    }
                }
                _ => return,
            }
        }

        match note.kind {
            FriendNoteKind::Files => {
                let Some(f) = friend else {
                    self.log("Friends: someone who isn't a friend wanted to send files");
                    return;
                };
                if live_age > Self::PATIENCE.as_secs() as i64 {
                    self.log(&format!(
                        "Friends: {} wanted to send files while Holm wasn't running",
                        f.name
                    ));
                    return;
                }
                if !guard.allow(sender, PeerEventKind::Offer, now, true) {
                    return;
                }
                persist_replay();
                if let (Some(cb), Some(sec)) = (&self.inner.callbacks.on_files_offered, note.secret)
                {
                    cb(f, sec);
                }
            }
            FriendNoteKind::AddedYou => {
                let Some(card) = FriendIdentity::parse_friend_code_in(
                    note.code.as_deref(),
                    &self.inner.endpoints,
                    self.inner.allow_loopback,
                ) else {
                    return;
                };
                if !self.has_trusted_server(&card) {
                    return;
                }
                if friend.is_some() {
                    if !guard.allow(sender, PeerEventKind::Profile, now, true) {
                        return;
                    }
                    persist_replay();
                    // Already friends: keep their name and inbox current (trusted servers only).
                    self.update_friend_card(card);
                } else if guard.allow(sender, PeerEventKind::StrangerRequest, now, false) {
                    persist_replay();
                    if let Some(ref cb) = self.inner.callbacks.on_added_us {
                        cb(card);
                    }
                }
            }
            FriendNoteKind::FriendRequest => {
                let Some(card) = FriendIdentity::parse_friend_code_in(
                    note.code.as_deref(),
                    &self.inner.endpoints,
                    self.inner.allow_loopback,
                ) else {
                    return;
                };
                if !self.has_trusted_server(&card) {
                    return;
                }
                let Some(request_id) = note.request_id else {
                    return;
                };
                if sender_age > Self::PENDING_FOR || server_age > Self::PENDING_FOR {
                    return;
                }
                if let Some(f) = friend {
                    if !guard.allow(sender, PeerEventKind::Profile, now, true) {
                        return;
                    }
                    persist_replay();
                    // Repair an older one-sided relationship automatically when the other person requests us.
                    self.update_friend_card(card);
                    let reply_to = self.find(sender).unwrap_or(f);
                    let svc = self.clone();
                    let me = me.clone();
                    tokio::spawn(async move {
                        svc.reply_to_request_async(&me, &reply_to, &request_id, true)
                            .await;
                    });
                } else {
                    let is_cancelled = {
                        let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                        rt.cancelled_friend_requests.contains(&request_id)
                    };
                    if is_cancelled {
                        return;
                    }
                    let arrival = now.saturating_sub(server_age);
                    enum ReqAction {
                        Ignored,
                        Throttled,
                        AutoAccept,
                        Manual,
                    }
                    let action = {
                        let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                        let is_new = !s
                            .incoming_friend_requests
                            .iter()
                            .any(|p| p.request_id == request_id && p.card.key == sender);
                        if !is_new {
                            ReqAction::Ignored
                        } else {
                            // Enforce arrival time AND authenticated note.sent against invite expiry so a
                            // backdated time cannot bypass expiry (HOLM-SEC-006). Constant-time comparison for
                            // invite proofs; the invite is consumed on redemption (single-use, HOLM-SEC-028).
                            let matched_idx = note.invite.as_deref().and_then(|proof| {
                                s.friend_invites.iter().position(|i| {
                                    SharingGuards::fixed_time_equals(Some(&i.proof), Some(proof))
                                        && arrival <= i.expires.saturating_add(300)
                                        && note.sent <= i.expires.saturating_add(300)
                                        && note.sent.abs_diff(arrival) <= 600
                                })
                            });
                            if note.invite.is_some()
                                && matched_idx.is_none()
                                && !self.inner.proof_attempts.allow(sender, now)
                            {
                                guard.record_violation(sender, now, "invalid invite proof flood");
                                ReqAction::Throttled
                            } else if matched_idx.is_none()
                                && (!guard.allow(sender, PeerEventKind::StrangerRequest, now, false)
                                    || s.incoming_friend_requests.len() >= Self::MAX_INCOMING_REQUESTS)
                            {
                                // Too many from strangers, or the list is full and no invite vouches for this one.
                                ReqAction::Ignored
                            } else {
                                if s.incoming_friend_requests.len() >= Self::MAX_INCOMING_REQUESTS {
                                    s.incoming_friend_requests.remove(0);
                                }
                                {
                                    let mut rt =
                                        self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                                    Self::remember_seen_locked(
                                        &mut s,
                                        &mut rt,
                                        &replay_id,
                                        now,
                                        Some(sender),
                                    );
                                }
                                s.incoming_friend_requests.push(PendingFriendRequest {
                                    request_id: request_id.clone(),
                                    card: card.clone(),
                                    sent: arrival,
                                    by_invite: false,
                                });
                                if let Some(idx) = matched_idx {
                                    s.friend_invites.remove(idx);
                                    ReqAction::AutoAccept
                                } else {
                                    ReqAction::Manual
                                }
                            }
                        }
                    };
                    match action {
                        ReqAction::Ignored => {}
                        ReqAction::Throttled => {
                            self.log(
                                "Friends: throttled requests carrying an unknown, expired or revoked invite proof",
                            );
                        }
                        ReqAction::AutoAccept => {
                            self.save_settings_now();
                            if let Some(ref cb) = self.inner.callbacks.on_invites_changed {
                                cb();
                            }
                            let svc = self.clone();
                            tokio::spawn(async move {
                                svc.accept_invite_async(card, request_id).await;
                            });
                        }
                        ReqAction::Manual => {
                            self.save_settings_now();
                            if let Some(ref cb) = self.inner.callbacks.on_invites_changed {
                                cb();
                            }
                            if let Some(ref cb) = self.inner.callbacks.on_friend_requested {
                                cb(card, request_id);
                            }
                        }
                    }
                }
            }
            FriendNoteKind::FriendResponse => {
                let (Some(response_id), Some(accepted)) = (note.request_id, note.accepted) else {
                    return;
                };
                let pending_card = {
                    let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                    s.pending_friend_requests
                        .iter()
                        .find(|p| p.request_id == response_id && p.card.key == sender)
                        .map(|p| p.card.clone())
                };
                let waiter = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.friend_requests.remove(&response_id)
                };
                if let Some(card) = pending_card {
                    persist_replay();
                    self.forget_pending(&response_id);
                    if accepted {
                        self.add_or_update_friend(card.clone(), Some(response_id));
                    }
                    if let Some(tx) = waiter {
                        let _ = tx.send(if accepted {
                            FriendRequestResult::Accepted
                        } else {
                            FriendRequestResult::Declined
                        });
                    } else if let Some(ref cb) = self.inner.callbacks.on_late_answer {
                        cb(card, accepted);
                    }
                }
            }
            FriendNoteKind::FriendRequestCancelled => {
                let Some(card) = FriendIdentity::parse_friend_code_in(
                    note.code.as_deref(),
                    &self.inner.endpoints,
                    self.inner.allow_loopback,
                ) else {
                    return;
                };
                let Some(cancelled_id) = note.request_id else {
                    return;
                };
                let (had_incoming, had_added_friend) = {
                    let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                    (
                        s.incoming_friend_requests
                            .iter()
                            .any(|p| p.request_id == cancelled_id && p.card.key == sender),
                        s.friends.iter().any(|f| {
                            f.key == sender
                                && f.added_by_request_id.as_deref() == Some(cancelled_id.as_str())
                        }),
                    )
                };
                if !had_incoming && !had_added_friend {
                    // Never allow unauthenticated strangers to spam cancellation toasts or grow state without a
                    // real request.
                    if friend.is_none() {
                        guard.allow(sender, PeerEventKind::StrangerRequest, now, false);
                    }
                    return;
                }
                persist_replay();
                {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.cancelled_friend_requests.add(&cancelled_id);
                }
                self.forget_incoming(sender, &cancelled_id);
                self.remove_friend_added_by_request(sender, &cancelled_id);
                if let Some(ref cb) = self.inner.callbacks.on_friend_request_cancelled {
                    cb(card, cancelled_id);
                }
            }
            FriendNoteKind::RemovedYou => {
                if let Some(f) = friend {
                    self.remember_replay(&replay_id, now, sender);
                    {
                        let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                        s.friends.retain(|x| x.key != f.key);
                    }
                    self.save_settings_now();
                    self.log(&format!("Friends: {} removed us", f.name));
                    if let Some(ref cb) = self.inner.callbacks.on_removed_us {
                        cb(f);
                    }
                    if let Some(ref cb) = self.inner.callbacks.on_list_changed {
                        cb();
                    }
                } else {
                    self.log("Friends: ignored a removal note from someone who isn't a friend");
                }
            }
            FriendNoteKind::Ping => {
                let Some(f) = friend else { return };
                if live_age > Self::FRESH_SECONDS {
                    return;
                }
                if !guard.allow(sender, PeerEventKind::Presence, now, true) {
                    return;
                }
                persist_replay();
                self.took(&f, note.activity, note.trophies);
                self.saw_online(&f);
                let should_answer = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.presence.should_answer(&f.key, Timestamp::now())
                };
                if should_answer {
                    self.tell(me, &f, FriendNoteKind::Here);
                }
            }
            FriendNoteKind::Here => {
                let Some(f) = friend else { return };
                if live_age > Self::FRESH_SECONDS {
                    return;
                }
                if !guard.allow(sender, PeerEventKind::Presence, now, true) {
                    return;
                }
                persist_replay();
                self.took(&f, note.activity, note.trophies);
                self.saw_online(&f);
            }
            FriendNoteKind::Waiting => {
                let Some(f) = friend else { return };
                if live_age > Self::WAITING_SECONDS {
                    return;
                }
                if !guard.allow(sender, PeerEventKind::Presence, now, true) {
                    return;
                }
                persist_replay();
                if live_age <= Self::FRESH_SECONDS {
                    self.saw_online(&f);
                }
                let should_answer = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.presence.should_answer(&f.key, Timestamp::now())
                };
                if should_answer {
                    self.tell(me, &f, FriendNoteKind::Here);
                }
            }
            FriendNoteKind::Wave => {
                let Some(f) = friend else { return };
                if live_age > WaveLimit::FRESH_SECONDS {
                    return;
                }
                persist_replay();
                self.saw_online(&f);
                let (waves_on, allowed) = {
                    let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                    let on = s.waves;
                    drop(s);
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    (on, on && rt.waves_in.allow(&f.key, Timestamp::now()))
                };
                if waves_on
                    && allowed
                    && let Some(ref cb) = self.inner.callbacks.on_waved
                {
                    cb(f);
                }
            }
            FriendNoteKind::Stream => {
                let Some(f) = friend else { return };
                if live_age > Self::STREAM_PATIENCE.as_secs() as i64 {
                    return;
                }
                if !guard.allow(sender, PeerEventKind::Offer, now, true) {
                    return;
                }
                persist_replay();
                self.saw_online(&f);
                if let (Some(cb), Some(sec)) =
                    (&self.inner.callbacks.on_stream_offered, note.secret)
                {
                    cb(f, sec);
                }
            }
            FriendNoteKind::VideoCall => {
                let Some(f) = friend else { return };
                if live_age > Self::CALL_FRESH_SECONDS {
                    return;
                }
                if !guard.allow(sender, PeerEventKind::Offer, now, true) {
                    return;
                }
                persist_replay();
                self.saw_online(&f);
                if let (Some(cb), Some(sec)) =
                    (&self.inner.callbacks.on_call_offered, note.secret)
                {
                    cb(f, sec);
                }
            }
            FriendNoteKind::Chat => {
                let Some(f) = friend else {
                    self.log("Friends: a chat message from someone who isn't a friend");
                    return;
                };
                if !guard.allow(sender, PeerEventKind::Chat, now, true) {
                    return;
                }
                persist_replay();
                if live_age <= Self::FRESH_SECONDS {
                    self.saw_online(&f);
                }
                let Some(msg_id) = note.message_id else {
                    return;
                };
                // Clamp both ahead-of-arrival and excessive backdating so a peer cannot inject messages into
                // past dates.
                let arrival = now.saturating_sub(server_age);
                let sent = note
                    .sent
                    .clamp(arrival.saturating_sub(Self::MAX_CHAT_BACKDATE_SECONDS), arrival);
                if let Some(gif) = note.gif {
                    if let Some(ref cb) = self.inner.callbacks.on_gif_received {
                        cb(f, msg_id, gif, sent);
                    }
                } else if let Some(text) = note.text
                    && let Some(ref cb) = self.inner.callbacks.on_chat_received
                {
                    cb(f, msg_id, text, sent);
                }
            }
            FriendNoteKind::Reaction => {
                let Some(f) = friend else { return };
                if !guard.allow(sender, PeerEventKind::ReactionOrEdit, now, true) {
                    return;
                }
                persist_replay();
                if live_age <= Self::FRESH_SECONDS {
                    self.saw_online(&f);
                }
                if let (Some(cb), Some(msg_id)) =
                    (&self.inner.callbacks.on_reaction_received, note.message_id)
                {
                    cb(f, msg_id, note.text);
                }
            }
            FriendNoteKind::Profile => {
                let Some(f) = friend else { return };
                let Some(profile) = note.profile else { return };
                if !guard.allow(sender, PeerEventKind::Profile, now, true) {
                    return;
                }
                persist_replay();
                let updated = {
                    let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                    if let Some(cur) = s.friends.iter_mut().find(|x| x.key == f.key) {
                        cur.take_profile(&profile);
                        cur.clone()
                    } else {
                        return;
                    }
                };
                self.schedule_save();
                if let Some(ref cb) = self.inner.callbacks.on_profile_received {
                    cb(updated);
                }
                self.sync_profiles(); // they may not have ours yet, e.g. added before profiles existed
            }
            FriendNoteKind::Device => {}
            FriendNoteKind::GroupInvite
            | FriendNoteKind::GroupChat
            | FriendNoteKind::GroupReaction
            | FriendNoteKind::GroupLeave
            | FriendNoteKind::ChatEdit
            | FriendNoteKind::GroupChatEdit => {
                if self.handle_chat_note(sender, friend.as_ref(), note, now, live_age, server_age) {
                    persist_replay();
                }
            }
        }
    }

    /// The chat notes of groups and edits; true if the note was taken (its replay id is then kept).
    fn handle_chat_note(
        &self,
        sender: &str,
        friend: Option<&Friend>,
        note: FriendNote,
        now: i64,
        live_age: i64,
        server_age: i64,
    ) -> bool {
        let guard = &self.inner.guard;
        let is_friend = friend.is_some();
        match note.kind {
            FriendNoteKind::GroupInvite => {
                let Some(inv_grp_id) = note.group_id.as_deref() else {
                    return false;
                };
                let Some(part) = GroupInvite::parse_part_in(
                    note.text.as_deref(),
                    &self.inner.endpoints,
                    self.inner.allow_loopback,
                ) else {
                    return false;
                };
                if part.id != inv_grp_id {
                    return false;
                }
                // Reject group invite parts from strangers who are neither a friend nor already a member of
                // this group.
                if !is_friend && !self.is_group_member(inv_grp_id, sender) {
                    guard.record_violation(sender, now, "stranger group-invite part");
                    return false;
                }
                if !guard.allow(sender, PeerEventKind::GroupInvite, now, is_friend) {
                    return false;
                }
                let assembled = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.group_invites.add(sender, part, Timestamp::now())
                };
                if let Some(invited_group) = assembled {
                    if let Some(f) = friend
                        && live_age <= Self::FRESH_SECONDS
                    {
                        self.saw_online(f);
                    }
                    if let Some(ref cb) = self.inner.callbacks.on_group_invite_received {
                        cb(invited_group, sender.to_string(), is_friend);
                    }
                }
                true
            }
            FriendNoteKind::GroupChat => {
                let (Some(grp_id), Some(msg_id), Some(text)) =
                    (note.group_id, note.message_id, note.text)
                else {
                    return false;
                };
                if !is_friend && !self.is_group_member(&grp_id, sender) {
                    return false;
                }
                if !guard.allow(sender, PeerEventKind::GroupChat, now, is_friend) {
                    return false;
                }
                if let Some(f) = friend
                    && live_age <= Self::FRESH_SECONDS
                {
                    self.saw_online(f);
                }
                let arrival = now.saturating_sub(server_age);
                let sent = note
                    .sent
                    .clamp(arrival.saturating_sub(Self::MAX_CHAT_BACKDATE_SECONDS), arrival);
                let sender_name = friend.map(|f| f.name.clone()).unwrap_or(note.from);
                if let Some(ref cb) = self.inner.callbacks.on_group_chat_received {
                    cb(
                        grp_id,
                        sender.to_string(),
                        sender_name,
                        msg_id,
                        text,
                        sent,
                        note.gif,
                    );
                }
                true
            }
            FriendNoteKind::GroupReaction => {
                let (Some(grp_id), Some(msg_id)) = (note.group_id, note.message_id) else {
                    return false;
                };
                if !is_friend && !self.is_group_member(&grp_id, sender) {
                    return false;
                }
                if !guard.allow(sender, PeerEventKind::ReactionOrEdit, now, is_friend) {
                    return false;
                }
                if let Some(f) = friend
                    && live_age <= Self::FRESH_SECONDS
                {
                    self.saw_online(f);
                }
                if let Some(ref cb) = self.inner.callbacks.on_group_reaction_received {
                    cb(grp_id, sender.to_string(), msg_id, note.text);
                }
                true
            }
            FriendNoteKind::GroupLeave => {
                let Some(grp_id) = note.group_id else {
                    return false;
                };
                if !is_friend && !self.is_group_member(&grp_id, sender) {
                    return false;
                }
                if !guard.allow(sender, PeerEventKind::ReactionOrEdit, now, is_friend) {
                    return false;
                }
                if let Some(f) = friend
                    && live_age <= Self::FRESH_SECONDS
                {
                    self.saw_online(f);
                }
                let member_name = friend.map(|f| f.name.clone()).unwrap_or(note.from);
                if let Some(ref cb) = self.inner.callbacks.on_group_leave_received {
                    cb(grp_id, sender.to_string(), member_name);
                }
                true
            }
            FriendNoteKind::ChatEdit => {
                let (Some(f), Some(edit_id), Some(edited_body)) =
                    (friend, note.message_id, note.text)
                else {
                    return false;
                };
                if !guard.allow(sender, PeerEventKind::ReactionOrEdit, now, true) {
                    return false;
                }
                if live_age <= Self::FRESH_SECONDS {
                    self.saw_online(f);
                }
                if let Some(ref cb) = self.inner.callbacks.on_chat_edit_received {
                    cb(f.clone(), edit_id, edited_body);
                }
                true
            }
            FriendNoteKind::GroupChatEdit => {
                let (Some(eg_id), Some(eg_msg_id), Some(eg_text)) =
                    (note.group_id, note.message_id, note.text)
                else {
                    return false;
                };
                if !is_friend && !self.is_group_member(&eg_id, sender) {
                    return false;
                }
                if !guard.allow(sender, PeerEventKind::ReactionOrEdit, now, is_friend) {
                    return false;
                }
                if let Some(f) = friend
                    && live_age <= Self::FRESH_SECONDS
                {
                    self.saw_online(f);
                }
                if let Some(ref cb) = self.inner.callbacks.on_group_chat_edit_received {
                    cb(eg_id, sender.to_string(), eg_msg_id, eg_text);
                }
                true
            }
            _ => false,
        }
    }

    fn handle_own(
        &self,
        me: &FriendIdentity,
        note: &FriendNote,
        live_age: i64,
        server_age: i64,
    ) {
        let Some(ref id) = note.device else {
            return;
        };
        if id == &self.device_id() {
            return;
        }
        match note.kind {
            FriendNoteKind::Device => {
                if live_age > Self::FRESH_SECONDS {
                    return;
                }
                let changed = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.devices.saw(id, &note.from, Timestamp::now())
                };
                if changed && let Some(ref cb) = self.inner.callbacks.on_own_devices_changed {
                    cb();
                }
                let now = Self::now_secs();
                let reply = note.query == Some(true) && {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    let due = now.saturating_sub(rt.last_device_reply_at)
                        >= Self::DEVICE_QUERY_REPLY_COOLDOWN_SECONDS;
                    if due {
                        rt.last_device_reply_at = now;
                    }
                    due
                };
                if reply {
                    self.announce_device(false);
                }
            }
            FriendNoteKind::Files => {
                if note.for_device.as_deref() != Some(self.device_id().as_str()) {
                    return;
                }
                if live_age > Self::PATIENCE.as_secs() as i64 {
                    self.log(
                        "Friends: another device of ours wanted to send files while Holm wasn't running",
                    );
                    return;
                }
                let (changed, display_name) = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    let c = rt.devices.saw(id, &note.from, Timestamp::now());
                    let n = rt
                        .devices
                        .find(id)
                        .map(|d| d.name.clone())
                        .unwrap_or_else(|| note.from.clone());
                    (c, n)
                };
                if changed && let Some(ref cb) = self.inner.callbacks.on_own_devices_changed {
                    cb();
                }
                if let (Some(cb), Some(sec)) =
                    (&self.inner.callbacks.on_files_offered, note.secret.clone())
                {
                    cb(Self::own_card(me, &display_name), sec);
                }
            }
            _ => {
                self.handle_own_chat_note(me, note, server_age);
            }
        }
    }

    fn handle_own_chat_note(&self, me: &FriendIdentity, note: &FriendNote, server_age: i64) {
        let now = Self::now_secs();
        match note.kind {
            FriendNoteKind::Chat => {
                let (Some(peer_key), Some(msg_id), Some(msg_text)) = (
                    note.code.as_deref(),
                    note.message_id.as_ref(),
                    note.text.as_ref(),
                ) else {
                    return;
                };
                if let Some(chat_friend) = self.find(peer_key)
                    && let Some(ref cb) = self.inner.callbacks.on_own_chat_synced
                {
                    let sent = note.sent.min(now.saturating_sub(server_age));
                    cb(
                        chat_friend,
                        msg_id.clone(),
                        msg_text.clone(),
                        sent,
                        note.gif.clone(),
                    );
                }
            }
            FriendNoteKind::Reaction => {
                let (Some(react_key), Some(react_id)) =
                    (note.code.as_deref(), note.message_id.as_ref())
                else {
                    return;
                };
                if let Some(react_friend) = self.find(react_key)
                    && let Some(ref cb) = self.inner.callbacks.on_own_reaction_synced
                {
                    cb(react_friend, react_id.clone(), note.text.clone());
                }
            }
            FriendNoteKind::ChatEdit => {
                let (Some(edit_peer_key), Some(edit_msg_id), Some(edit_text)) = (
                    note.code.as_deref(),
                    note.message_id.as_ref(),
                    note.text.as_ref(),
                ) else {
                    return;
                };
                if let Some(edit_friend) = self.find(edit_peer_key)
                    && let Some(ref cb) = self.inner.callbacks.on_own_chat_edit_synced
                {
                    cb(edit_friend, edit_msg_id.clone(), edit_text.clone());
                }
            }
            FriendNoteKind::GroupInvite => {
                let Some(inv_grp_id) = note.group_id.as_deref() else {
                    return;
                };
                let Some(own_part) = GroupInvite::parse_part_in(
                    note.text.as_deref(),
                    &self.inner.endpoints,
                    self.inner.allow_loopback,
                ) else {
                    return;
                };
                if own_part.id != inv_grp_id {
                    return;
                }
                let assembled = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.group_invites
                        .add(&me.public_key, own_part, Timestamp::now())
                };
                if let Some(synced_group) = assembled
                    && let Some(ref cb) = self.inner.callbacks.on_group_invite_received
                {
                    cb(synced_group, me.public_key.clone(), true);
                }
            }
            FriendNoteKind::GroupChat => {
                let (Some(grp_id), Some(grp_msg_id), Some(grp_text)) = (
                    note.group_id.as_ref(),
                    note.message_id.as_ref(),
                    note.text.as_ref(),
                ) else {
                    return;
                };
                if let Some(ref cb) = self.inner.callbacks.on_own_group_chat_synced {
                    let sent = note.sent.min(now.saturating_sub(server_age));
                    cb(
                        grp_id.clone(),
                        grp_msg_id.clone(),
                        grp_text.clone(),
                        sent,
                        note.gif.clone(),
                    );
                }
            }
            FriendNoteKind::GroupReaction => {
                let (Some(rg_id), Some(rg_msg_id)) =
                    (note.group_id.as_ref(), note.message_id.as_ref())
                else {
                    return;
                };
                if let Some(ref cb) = self.inner.callbacks.on_own_group_reaction_synced {
                    cb(rg_id.clone(), rg_msg_id.clone(), note.text.clone());
                }
            }
            FriendNoteKind::GroupChatEdit => {
                let (Some(eg_id), Some(eg_msg_id), Some(eg_text)) = (
                    note.group_id.as_ref(),
                    note.message_id.as_ref(),
                    note.text.as_ref(),
                ) else {
                    return;
                };
                if let Some(ref cb) = self.inner.callbacks.on_own_group_chat_edit_synced {
                    cb(eg_id.clone(), eg_msg_id.clone(), eg_text.clone());
                }
            }
            FriendNoteKind::GroupLeave => {
                let Some(lg_id) = note.group_id.as_ref() else {
                    return;
                };
                if let Some(ref cb) = self.inner.callbacks.on_own_group_leave_synced {
                    cb(lg_id.clone());
                }
            }
            _ => {}
        }
    }

    fn took(&self, friend: &Friend, activity: Option<FriendActivity>, trophies: Option<i32>) {
        let changed = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            let prev = rt.activities.get(&friend.key).cloned();
            rt.activities.insert(friend.key.clone(), activity.clone());
            let more = trophies
                .is_some_and(|n| rt.trophies.get(&friend.key).copied() != Some(n));
            if let Some(count) = trophies {
                rt.trophies.insert(friend.key.clone(), count);
            }
            prev.is_none() || prev.unwrap() != activity || more
        };
        if changed && let Some(ref cb) = self.inner.callbacks.on_activity_changed {
            cb(friend.clone());
        }
    }

    async fn accept_invite_async(&self, card: Friend, request_id: String) {
        let cancel = CancelToken::new();
        match self
            .respond_to_friend_request_async(card.clone(), &request_id, true, &cancel)
            .await
        {
            Ok(()) => {
                self.log("Friends: someone joined with our invite code");
                if let Some(ref cb) = self.inner.callbacks.on_invite_accepted {
                    cb(card);
                }
            }
            Err(e) => {
                self.log(&format!("Friends: couldn't answer an invite request: {e}"));
                if let Some(ref cb) = self.inner.callbacks.on_friend_requested {
                    cb(card, request_id);
                }
            }
        }
    }

    async fn reply_to_request_async(
        &self,
        me: &FriendIdentity,
        card: &Friend,
        request_id: &str,
        accepted: bool,
    ) {
        let mut note = FriendNote::new(
            FriendNoteKind::FriendResponse,
            me.name.clone(),
            Self::now_secs(),
        );
        note.request_id = Some(request_id.to_string());
        note.accepted = Some(accepted);
        let Ok(sealed) = FriendNotes::seal(me, card, &note) else {
            return;
        };
        let cancel = CancelToken::new();
        if let Err(e) = self
            .post_to_friend_async(card, &sealed, true, true, &cancel)
            .await
        {
            self.log(&format!(
                "Couldn't confirm {}'s friend request: {e}",
                card.name
            ));
        }
    }
}

fn is_loopback_server(url: Option<&str>) -> bool {
    let Some(u) = url else {
        return false;
    };
    let Ok(parsed) = Url::parse(u) else {
        return false;
    };
    match parsed.host() {
        Some(Host::Ipv4(v4)) => v4.is_loopback(),
        Some(Host::Ipv6(v6)) => v6.is_loopback(),
        Some(Host::Domain(d)) => d.trim_end_matches('.').eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

/// Extra brake on spamming invalid invite proofs. Valid proofs bypass this limiter.
#[derive(Default)]
pub struct FriendProofAttempts {
    gate: Mutex<ProofAttemptsState>,
}

#[derive(Default)]
struct ProofAttemptsState {
    senders: HashMap<String, Vec<i64>>,
    global: Vec<i64>,
}

impl FriendProofAttempts {
    pub const PER_SENDER: usize = 5;
    pub const PER_GLOBAL: usize = 60;
    const SENDER_WINDOW_SECS: i64 = 10 * 60;
    const GLOBAL_WINDOW_SECS: i64 = 60;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn allow(&self, sender: &str, now: i64) -> bool {
        let mut st = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let sender_cutoff = now.saturating_sub(Self::SENDER_WINDOW_SECS);
        let global_cutoff = now.saturating_sub(Self::GLOBAL_WINDOW_SECS);
        st.global.retain(|&t| t >= global_cutoff);
        if st.global.len() >= Self::PER_GLOBAL {
            return false;
        }
        st.senders.retain(|_, list| {
            list.retain(|&t| t >= sender_cutoff);
            !list.is_empty()
        });
        let attempts = st.senders.entry(sender.to_string()).or_default();
        if attempts.len() >= Self::PER_SENDER {
            return false;
        }
        attempts.push(now);
        st.global.push(now);
        true
    }
}

#[derive(Default)]
struct FriendPresence {
    seen: HashMap<String, Timestamp>,
    asked: HashMap<String, Timestamp>,
    answered: HashMap<String, Timestamp>,
}

impl FriendPresence {
    const ONLINE_FOR: SignedDuration = SignedDuration::from_secs(120);
    const ASK_EVERY: SignedDuration = SignedDuration::from_secs(60);
    const ANSWER_EVERY: SignedDuration = SignedDuration::from_secs(10);

    fn is_online(&self, key: &str, now: Timestamp) -> bool {
        self.seen
            .get(key)
            .is_some_and(|&at| now >= at && now.duration_since(at) < Self::ONLINE_FOR)
    }

    fn saw(&mut self, key: &str, now: Timestamp) -> bool {
        let was = self.is_online(key, now);
        self.seen.insert(key.to_string(), now);
        !was
    }

    fn should_ask(&mut self, key: &str, now: Timestamp) -> bool {
        if self.is_online(key, now)
            || self
                .asked
                .get(key)
                .is_some_and(|&at| now >= at && now.duration_since(at) < Self::ASK_EVERY)
        {
            return false;
        }
        self.asked.insert(key.to_string(), now);
        true
    }

    fn forget(&mut self, key: &str) {
        self.seen.remove(key);
    }

    fn should_answer(&mut self, key: &str, now: Timestamp) -> bool {
        if self
            .answered
            .get(key)
            .is_some_and(|&at| now >= at && now.duration_since(at) < Self::ANSWER_EVERY)
        {
            return false;
        }
        self.answered.insert(key.to_string(), now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::crypto::base64url_encode;
    use super::super::group_chat::GroupMember;
    use super::super::share_code::ShareCode;
    use super::*;
    use aws_lc_rs::digest as lc_digest;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::broadcast;

    struct PassthroughSeal {
        expected_entropy: Vec<u8>,
        corrupt_on_unprotect: bool,
    }

    impl PassthroughSeal {
        fn new() -> Self {
            Self {
                expected_entropy: FriendsService::KEY_ENTROPY.to_vec(),
                corrupt_on_unprotect: false,
            }
        }
    }

    impl IdentitySeal for PassthroughSeal {
        fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
            assert_eq!(entropy, self.expected_entropy.as_slice());
            Ok(data.to_vec())
        }

        fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
            assert_eq!(entropy, self.expected_entropy.as_slice());
            if self.corrupt_on_unprotect {
                return Err(SharingError::Identity("corrupt sealed key".into()));
            }
            Ok(data.to_vec())
        }

        fn account_name(&self) -> String {
            "TestAccount".into()
        }

        fn device_name(&self) -> String {
            "TestDevice".into()
        }
    }

    type KeptList = Arc<Mutex<Vec<(String, i64, String, String)>>>;

    struct FakeInbox {
        url: String,
        posts: Arc<Mutex<Vec<(String, String, bool)>>>,
        _kept: KeptList,
        followers: Arc<Mutex<usize>>,
        stop: CancelToken,
    }

    impl Drop for FakeInbox {
        fn drop(&mut self) {
            self.stop.cancel();
        }
    }

    impl FakeInbox {
        async fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
            let posts = Arc::new(Mutex::new(Vec::new()));
            let kept = Arc::new(Mutex::new(Vec::new()));
            let followers = Arc::new(Mutex::new(0usize));
            let stop = CancelToken::new();
            let (tx, _) = broadcast::channel::<(String, String)>(256);

            let posts_cl = Arc::clone(&posts);
            let kept_cl = Arc::clone(&kept);
            let fol_cl = Arc::clone(&followers);
            let stop_cl = stop.clone();

            tokio::spawn(async move {
                loop {
                    let (sock, _) = tokio::select! {
                        _ = stop_cl.cancelled() => return,
                        res = listener.accept() => match res {
                            Ok(v) => v,
                            Err(_) => return,
                        }
                    };
                    let posts_c = Arc::clone(&posts_cl);
                    let kept_c = Arc::clone(&kept_cl);
                    let fol_c = Arc::clone(&fol_cl);
                    let tx_c = tx.clone();
                    let sc = stop_cl.clone();
                    tokio::spawn(async move {
                        Self::handle_conn(sock, posts_c, kept_c, fol_c, tx_c, sc).await;
                    });
                }
            });

            Self {
                url,
                posts,
                _kept: kept,
                followers,
                stop,
            }
        }

        async fn handle_conn(
            mut sock: TcpStream,
            posts: Arc<Mutex<Vec<(String, String, bool)>>>,
            kept: KeptList,
            followers: Arc<Mutex<usize>>,
            tx: broadcast::Sender<(String, String)>,
            stop: CancelToken,
        ) {
            let mut buf = vec![0u8; 16384];
            let mut filled = 0usize;
            let head_end = loop {
                let n = tokio::select! {
                    _ = stop.cancelled() => return,
                    r = sock.read(&mut buf[filled..]) => match r {
                        Ok(0) | Err(_) => return,
                        Ok(n) => n,
                    }
                };
                filled += n;
                if let Some(pos) = buf[..filled].windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let head_str = String::from_utf8_lossy(&buf[..head_end]).into_owned();
            let mut lines = head_str.lines();
            let req_line = lines.next().unwrap_or("");
            let mut req_parts = req_line.split_whitespace();
            let method = req_parts.next().unwrap_or("");
            let target = req_parts.next().unwrap_or("/");

            let mut content_len = 0usize;
            let mut keep = true;
            let mut ws_key = None::<String>;
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    let kl = k.trim().to_ascii_lowercase();
                    let val = v.trim();
                    if kl == "content-length" {
                        content_len = val.parse().unwrap_or(0);
                    } else if kl == "cache" && val.eq_ignore_ascii_case("no") {
                        keep = false;
                    } else if kl == "sec-websocket-key" {
                        ws_key = Some(val.to_string());
                    }
                }
            }

            while filled < head_end + content_len {
                let Ok(n) = sock.read(&mut buf[filled..]).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                filled += n;
            }
            let body = String::from_utf8_lossy(&buf[head_end..head_end + content_len]).into_owned();

            let (path_only, query) = target.split_once('?').unwrap_or((target, ""));
            let segs: Vec<&str> = path_only.trim_matches('/').split('/').collect();
            let topic = segs.first().copied().unwrap_or("").to_string();
            let now = Timestamp::now().as_second();

            let since: Option<i64> = query.split('&').find_map(|kv| {
                let (k, v) = kv.split_once('=')?;
                if k == "since" {
                    if v == "12h" {
                        Some(now - 43200)
                    } else {
                        v.parse().ok()
                    }
                } else {
                    None
                }
            });
            let is_poll = query.split('&').any(|kv| kv == "poll=1");

            let mk_line = |ev: &str, id: &str, t: i64, top: &str, msg: Option<&str>| {
                serde_json::json!({
                    "id": id, "time": t, "event": ev, "topic": top, "message": msg
                })
                .to_string()
            };

            if method == "POST" {
                posts.lock().unwrap().push((topic.clone(), body.clone(), keep));
                let id = new_guid_n()[..12].to_string();
                if keep {
                    kept.lock()
                        .unwrap()
                        .push((id.clone(), now, topic.clone(), body.clone()));
                }
                let line = mk_line("message", &id, now, &topic, Some(&body));
                let _ = tx.send((topic, line.clone()));
                let resp_body = format!("{line}\n");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                return;
            }

            if segs.get(1) == Some(&"json") && is_poll {
                let lines: Vec<String> = kept
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(_, t, top, _)| top == &topic && since.is_some_and(|s| *t >= s))
                    .map(|(id, t, top, txt)| mk_line("message", id, *t, top, Some(txt)) + "\n")
                    .collect();
                let resp_body = lines.concat();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                return;
            }

            if segs.get(1) == Some(&"ws")
                && let Some(key) = ws_key
            {
                let mut sha = lc_digest::Context::new(&lc_digest::SHA1_FOR_LEGACY_USE_ONLY);
                sha.update(key.as_bytes());
                sha.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
                let accept = STANDARD.encode(sha.finish().as_ref());
                let hdr = format!(
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                );
                if sock.write_all(hdr.as_bytes()).await.is_err() {
                    return;
                }
                let mut rx = tx.subscribe();
                *followers.lock().unwrap() += 1;

                let send_ws = |txt: &str| {
                    let pl = txt.as_bytes();
                    let mut f = Vec::new();
                    f.push(0x81);
                    if pl.len() <= 125 {
                        f.push(pl.len() as u8);
                    } else {
                        f.push(126);
                        f.extend_from_slice(&(pl.len() as u16).to_be_bytes());
                    }
                    f.extend_from_slice(pl);
                    f
                };

                let open_frame = send_ws(&mk_line("open", "o", now, &topic, None));
                if sock.write_all(&open_frame).await.is_err() {
                    *followers.lock().unwrap() -= 1;
                    return;
                }
                let old_lines: Vec<String> = kept
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(_, t, top, _)| top == &topic && since.is_some_and(|s| *t >= s))
                    .map(|(id, t, top, txt)| mk_line("message", id, *t, top, Some(txt)))
                    .collect();
                for l in old_lines {
                    let f = send_ws(&l);
                    if sock.write_all(&f).await.is_err() {
                        *followers.lock().unwrap() -= 1;
                        return;
                    }
                }
                loop {
                    tokio::select! {
                        _ = stop.cancelled() => break,
                        res = rx.recv() => match res {
                            Ok((t, l)) if t == topic => {
                                let f = send_ws(&l);
                                if sock.write_all(&f).await.is_err() {
                                    break;
                                }
                            }
                            Ok(_) => {}
                            Err(_) => break,
                        }
                    }
                }
                *followers.lock().unwrap() -= 1;
                return;
            }

            if segs.get(1) == Some(&"json") {
                let mut rx = tx.subscribe();
                *followers.lock().unwrap() += 1;
                let hdr = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
                if sock.write_all(hdr.as_bytes()).await.is_err() {
                    *followers.lock().unwrap() -= 1;
                    return;
                }
                let mk_chunk = |line: &str| {
                    let s = format!("{line}\n");
                    format!("{:x}\r\n{s}\r\n", s.len()).into_bytes()
                };
                if sock
                    .write_all(&mk_chunk(&mk_line("open", "o", now, &topic, None)))
                    .await
                    .is_err()
                {
                    *followers.lock().unwrap() -= 1;
                    return;
                }
                let old_lines: Vec<String> = kept
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(_, t, top, _)| top == &topic && since.is_some_and(|s| *t >= s))
                    .map(|(id, t, top, txt)| mk_line("message", id, *t, top, Some(txt)))
                    .collect();
                for l in old_lines {
                    if sock.write_all(&mk_chunk(&l)).await.is_err() {
                        *followers.lock().unwrap() -= 1;
                        return;
                    }
                }
                loop {
                    tokio::select! {
                        _ = stop.cancelled() => break,
                        res = rx.recv() => match res {
                            Ok((t, l)) if t == topic => {
                                if sock.write_all(&mk_chunk(&l)).await.is_err() {
                                    break;
                                }
                            }
                            Ok(_) => {}
                            Err(_) => break,
                        }
                    }
                }
                *followers.lock().unwrap() -= 1;
            }
        }
    }

    async fn until(mut cond: impl FnMut() -> bool) {
        for _ in 0..100 {
            if cond() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(cond(), "condition timed out");
    }

    #[tokio::test]
    async fn invite_single_use_and_revocation() {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };

        let alice_settings = Arc::new(Mutex::new(AppSettings {
            beam: true,
            profile_name: Some("Alice".into()),
            friends_server: Some(relay.url.clone()),
            ..Default::default()
        }));
        let auto_acc = Arc::new(Mutex::new(Vec::<Friend>::new()));
        let manual_req = Arc::new(Mutex::new(Vec::<Friend>::new()));
        let aa_cl = Arc::clone(&auto_acc);
        let mr_cl = Arc::clone(&manual_req);

        let alice = FriendsService::new_with_endpoints(
            Arc::clone(&alice_settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks {
                on_invite_accepted: Some(Arc::new(move |f| aa_cl.lock().unwrap().push(f))),
                on_friend_requested: Some(Arc::new(move |f, _| mr_cl.lock().unwrap().push(f))),
                ..Default::default()
            },
        );

        let alice_card = alice.ensure_me().unwrap().as_friend();
        until(|| *relay.followers.lock().unwrap() >= 1).await;

        let cancel = CancelToken::new();
        let inv = alice.invite_async(true, &cancel).await.unwrap();
        let now = Timestamp::now().as_second();

        let bob = FriendIdentity::create_in("Bob", Some(&relay.url), ep.clone()).unwrap();
        let carol = FriendIdentity::create_in("Carol", Some(&relay.url), ep.clone()).unwrap();
        let dave = FriendIdentity::create_in("Dave", Some(&relay.url), ep.clone()).unwrap();

        let mut req_bob = FriendNote::new(FriendNoteKind::FriendRequest, "Bob", now);
        req_bob.code = Some(bob.friend_code());
        req_bob.request_id = Some(new_guid_n());
        req_bob.invite = Some(inv.proof.clone());
        FriendInbox::post_async(
            &alice_card,
            &FriendNotes::seal(&bob, &alice_card, &req_bob).unwrap(),
            true,
            false,
            &ep,
            true,
            &cancel,
        )
        .await
        .unwrap();

        until(|| auto_acc.lock().unwrap().len() == 1).await;
        assert!(
            alice_settings
                .lock()
                .unwrap()
                .friend_invites
                .is_empty()
        );

        // Carol reusing proof hits manual on_friend_requested
        let mut req_carol = FriendNote::new(FriendNoteKind::FriendRequest, "Carol", now);
        req_carol.code = Some(carol.friend_code());
        req_carol.request_id = Some(new_guid_n());
        req_carol.invite = Some(inv.proof.clone());
        FriendInbox::post_async(
            &alice_card,
            &FriendNotes::seal(&carol, &alice_card, &req_carol).unwrap(),
            true,
            false,
            &ep,
            true,
            &cancel,
        )
        .await
        .unwrap();
        until(|| manual_req.lock().unwrap().len() == 1).await;
        assert_eq!(manual_req.lock().unwrap()[0].key, carol.public_key);

        // Revoked invite hits manual on_friend_requested
        let inv2 = alice.invite_async(true, &cancel).await.unwrap();
        assert!(alice.revoke_invite(&inv2.code));
        assert!(alice.invites().is_empty());
        let mut req_dave = FriendNote::new(FriendNoteKind::FriendRequest, "Dave", now);
        req_dave.code = Some(dave.friend_code());
        req_dave.request_id = Some(new_guid_n());
        req_dave.invite = Some(inv2.proof);
        FriendInbox::post_async(
            &alice_card,
            &FriendNotes::seal(&dave, &alice_card, &req_dave).unwrap(),
            true,
            false,
            &ep,
            true,
            &cancel,
        )
        .await
        .unwrap();
        until(|| manual_req.lock().unwrap().len() == 2).await;
        assert_eq!(auto_acc.lock().unwrap().len(), 1);
        alice.stop();
    }

    #[tokio::test]
    async fn backdated_dto_t_cannot_bypass_expired_invite_and_replay_guard() {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };

        let now = Timestamp::now().as_second();
        let expired_code = FriendInvite::new_code();
        let expired_at = now - 3600;
        let friend = FriendIdentity::create_in("Noah", Some(&relay.url), ep.clone()).unwrap();
        let mallory = FriendIdentity::create_in("Mallory", Some(&relay.url), ep.clone()).unwrap();

        let alice_settings = Arc::new(Mutex::new(AppSettings {
            beam: true,
            profile_name: Some("Alice".into()),
            friends_server: Some(relay.url.clone()),
            friend_invites: vec![OwnInvite {
                code: expired_code.clone(),
                proof: FriendInvite::proof(&expired_code),
                expires: expired_at,
            }],
            friends: vec![friend.as_friend()],
            ..Default::default()
        }));

        let auto_acc = Arc::new(Mutex::new(Vec::<Friend>::new()));
        let manual_req = Arc::new(Mutex::new(Vec::<Friend>::new()));
        let chats = Arc::new(Mutex::new(Vec::<String>::new()));
        let aa_cl = Arc::clone(&auto_acc);
        let mr_cl = Arc::clone(&manual_req);
        let ch_cl = Arc::clone(&chats);

        let alice = FriendsService::new_with_endpoints(
            Arc::clone(&alice_settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks {
                on_invite_accepted: Some(Arc::new(move |f| aa_cl.lock().unwrap().push(f))),
                on_friend_requested: Some(Arc::new(move |f, _| mr_cl.lock().unwrap().push(f))),
                on_chat_received: Some(Arc::new(move |_, _, t, _| ch_cl.lock().unwrap().push(t))),
                ..Default::default()
            },
        );
        let alice_card = alice.ensure_me().unwrap().as_friend();
        until(|| *relay.followers.lock().unwrap() >= 1).await;

        let cancel = CancelToken::new();
        let mut forged = FriendNote::new(FriendNoteKind::FriendRequest, "Mallory", expired_at - 60);
        forged.code = Some(mallory.friend_code());
        forged.request_id = Some(new_guid_n());
        forged.invite = Some(FriendInvite::proof(&expired_code));
        FriendInbox::post_async(
            &alice_card,
            &FriendNotes::seal(&mallory, &alice_card, &forged).unwrap(),
            true,
            false,
            &ep,
            true,
            &cancel,
        )
        .await
        .unwrap();

        until(|| manual_req.lock().unwrap().len() == 1).await;
        assert!(auto_acc.lock().unwrap().is_empty());

        // Replay guard (HOLM-SEC-006): same sealed note posted twice is delivered once
        let mut chat = FriendNote::new(FriendNoteKind::Chat, "Noah", now);
        chat.text = Some("hello once".into());
        chat.message_id = Some(new_guid_n());
        let sealed_chat = FriendNotes::seal(&friend, &alice_card, &chat).unwrap();
        FriendInbox::post_async(&alice_card, &sealed_chat, true, false, &ep, true, &cancel)
            .await
            .unwrap();
        until(|| chats.lock().unwrap().len() == 1).await;

        FriendInbox::post_async(&alice_card, &sealed_chat, true, false, &ep, true, &cancel)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(chats.lock().unwrap().len(), 1);

        // Notes that don't open never reach friends_seen: only their transport ids are kept, in memory.
        for i in 0..600 {
            alice.handle_note_for_test(&format!("ev-{i}"), 0, "not-wnf1");
        }
        {
            let s = alice_settings.lock().unwrap();
            assert!(s.friends_seen.len() <= FriendsService::SEEN_LIMIT);
            assert!(!s.friends_seen.iter().any(|id| id.starts_with("ev-")));
        }
        alice.stop();
    }

    #[tokio::test]
    async fn move_to_relay_runs_once_and_reintroduces_friends() {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };

        // Opting in to allow_legacy_ntfy keeps the legacy ntfy channel open alongside the relay.
        let noah = FriendIdentity::create_in("Noah", None, ep.clone()).unwrap();
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: true,
            profile_name: Some("Lena".into()),
            allow_legacy_ntfy: true,
            friends: vec![noah.as_friend()],
            ..Default::default()
        }));
        let chats = Arc::new(Mutex::new(Vec::<String>::new()));
        let ch_cl = Arc::clone(&chats);

        let lena = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks {
                on_chat_received: Some(Arc::new(move |_, _, t, _| ch_cl.lock().unwrap().push(t))),
                ..Default::default()
            },
        );
        let me = lena.ensure_me().unwrap();
        assert!(me.as_friend().server.is_none());

        until(|| settings.lock().unwrap().friends_relay).await;
        let new_me_code = lena.me().unwrap().friend_code();
        assert_eq!(
            FriendIdentity::parse_friend_code_in(Some(&new_me_code), &ep, true)
                .unwrap()
                .server
                .as_deref(),
            Some(relay.url.as_str())
        );

        let told = || {
            ntfy.posts
                .lock()
                .unwrap()
                .iter()
                .filter(|(t, _, _)| t == &noah.topic)
                .filter_map(|(_, txt, _)| FriendNotes::open_in(&noah, txt, &ep, true))
                .filter(|(n, _)| n.kind == FriendNoteKind::AddedYou)
                .count()
        };
        until(|| told() >= 1).await;
        assert_eq!(told(), 1);

        // Moving happens once across restart()
        lena.restart();
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(told(), 1);
        lena.stop();
    }

    #[tokio::test]
    async fn custom_friends_server_stays_on_custom_and_unsafe_server_resets_to_relay() {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let custom = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };

        let s_custom = Arc::new(Mutex::new(AppSettings {
            beam: true,
            friends_server: Some(custom.url.clone()),
            ..Default::default()
        }));
        let lena = FriendsService::new_with_endpoints(
            Arc::clone(&s_custom),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        lena.ensure_me().unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!s_custom.lock().unwrap().friends_relay);
        assert_eq!(
            FriendIdentity::parse_friend_code_in(
                Some(&lena.me().unwrap().friend_code()),
                &ep,
                true
            )
            .unwrap()
            .server
            .as_deref(),
            Some(custom.url.as_str())
        );
        assert_eq!(*relay.followers.lock().unwrap(), 0);
        lena.stop();

        // Unsafe / disallowed loopback server resets to relay
        let s_unsafe = Arc::new(Mutex::new(AppSettings {
            friends_server: Some("http://127.0.0.1:8080".into()),
            ..Default::default()
        }));
        let _svc_unsafe = FriendsService::new_with_endpoints(
            Arc::clone(&s_unsafe),
            Arc::new(PassthroughSeal::new()),
            None,
            ep,
            false,
            FriendsCallbacks::default(),
        );
        assert!(s_unsafe.lock().unwrap().friends_server.is_none());
        assert!(s_unsafe.lock().unwrap().friends_relay);
    }

    #[tokio::test]
    async fn request_resend_keeps_request_id_and_cancellation_survives_settings_reload() {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };

        let sender = FriendsService::new_with_endpoints(
            Arc::new(Mutex::new(AppSettings {
                beam: true,
                friends_server: Some(ntfy.url.clone()),
                ..Default::default()
            })),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        let recv_settings = Arc::new(Mutex::new(AppSettings {
            beam: true,
            friends_server: Some(ntfy.url.clone()),
            ..Default::default()
        }));
        let receiver = FriendsService::new_with_endpoints(
            Arc::clone(&recv_settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );

        let target = receiver.ensure_me().unwrap().as_friend();
        sender.ensure_me().unwrap();
        until(|| *ntfy.followers.lock().unwrap() >= 2).await;

        let cancel = CancelToken::new();
        assert_eq!(
            sender
                .request_add_async(target.clone(), Duration::from_millis(80), &cancel, None)
                .await
                .unwrap(),
            FriendRequestResult::NoResponse
        );
        until(|| receiver.incoming().len() == 1).await;
        let orig_id = receiver.incoming()[0].request_id.clone();

        // Resend keeps same RequestId
        assert_eq!(
            sender
                .request_add_async(target.clone(), Duration::from_millis(80), &cancel, None)
                .await
                .unwrap(),
            FriendRequestResult::NoResponse
        );
        assert_eq!(sender.pending()[0].request_id, orig_id);
        assert_eq!(receiver.incoming()[0].request_id, orig_id);

        // Reload settings into fresh FriendsService and cancel
        receiver.stop();
        let reloaded_json = serde_json::to_string(&*recv_settings.lock().unwrap()).unwrap();
        let reloaded: AppSettings = serde_json::from_str(&reloaded_json).unwrap();
        let restarted = FriendsService::new_with_endpoints(
            Arc::new(Mutex::new(reloaded)),
            Arc::new(PassthroughSeal::new()),
            None,
            ep,
            true,
            FriendsCallbacks::default(),
        );
        assert_eq!(restarted.incoming()[0].request_id, orig_id);
        restarted.restart();
        until(|| *ntfy.followers.lock().unwrap() >= 2).await;

        let pending_item = sender.pending()[0].clone();
        sender.cancel_request_async(&pending_item).await;
        until(|| restarted.incoming().is_empty()).await;

        sender.stop();
        restarted.stop();
    }

    #[tokio::test]
    async fn key_sealing_uses_winnotch_friends_key_entropy_and_corrupt_key_recovers_cleanly() {
        let ep = InboxEndpoints::default();
        let corrupt_settings = Arc::new(Mutex::new(AppSettings {
            friends_topic: Some("wnf-existing1234567890123456".into()),
            friends_key: Some(STANDARD.encode(b"corrupt-bytes")),
            ..Default::default()
        }));
        let svc = FriendsService::new_with_endpoints(
            Arc::clone(&corrupt_settings),
            Arc::new(PassthroughSeal {
                expected_entropy: b"WinNotch friends key".to_vec(),
                corrupt_on_unprotect: true,
            }),
            None,
            ep,
            false,
            FriendsCallbacks::default(),
        );
        assert!(svc.me().is_none());
        let fresh = svc.ensure_me().unwrap();
        assert_ne!(fresh.topic, "wnf-existing1234567890123456");
    }

    #[tokio::test]
    async fn extreme_dto_t_and_corrupt_settings_timestamps_do_not_overflow() {
        let ep = InboxEndpoints::default();
        let now = Timestamp::now().as_second();
        let active_code = FriendInvite::new_code();
        let active_proof = FriendInvite::proof(&active_code);
        let bob = FriendIdentity::create_in("Bob", None, ep.clone()).unwrap();
        let carol = FriendIdentity::create_in("Carol", None, ep.clone()).unwrap();
        let dave = FriendIdentity::create_in("Dave", None, ep.clone()).unwrap();

        let alice_settings = Arc::new(Mutex::new(AppSettings {
            beam: false,
            profile_name: Some("Alice".into()),
            friend_invites: vec![
                OwnInvite {
                    code: active_code,
                    proof: active_proof.clone(),
                    expires: now + 3600,
                },
                OwnInvite {
                    code: "HOLM-0000-0000-0000-0000".into(),
                    proof: "unused-max-expiry".into(),
                    expires: i64::MAX,
                },
                OwnInvite {
                    code: "HOLM-1111-1111-1111-1111".into(),
                    proof: "unused-min-expiry".into(),
                    expires: i64::MIN,
                },
            ],
            pending_friend_requests: vec![PendingFriendRequest {
                request_id: "pending-max".into(),
                card: dave.as_friend(),
                sent: i64::MAX,
                by_invite: false,
            }],
            incoming_friend_requests: vec![
                PendingFriendRequest {
                    request_id: "inc-max".into(),
                    card: dave.as_friend(),
                    sent: i64::MAX,
                    by_invite: false,
                },
                PendingFriendRequest {
                    request_id: "inc-min".into(),
                    card: dave.as_friend(),
                    sent: i64::MIN,
                    by_invite: false,
                },
            ],
            ..Default::default()
        }));

        let auto_acc = Arc::new(Mutex::new(Vec::<Friend>::new()));
        let manual_req = Arc::new(Mutex::new(Vec::<Friend>::new()));
        let aa_cl = Arc::clone(&auto_acc);
        let mr_cl = Arc::clone(&manual_req);

        let alice = FriendsService::new_with_endpoints(
            Arc::clone(&alice_settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep,
            false,
            FriendsCallbacks {
                on_invite_accepted: Some(Arc::new(move |f| aa_cl.lock().unwrap().push(f))),
                on_friend_requested: Some(Arc::new(move |f, _| mr_cl.lock().unwrap().push(f))),
                ..Default::default()
            },
        );
        let alice_card = alice.ensure_me().unwrap().as_friend();

        // Corrupt settings timestamps survive prune_locked & incoming() without overflow
        let _ = alice.incoming();
        let _ = alice.invites();

        // Untrusted FriendRequest with active invite proof and dto.T = i64::MIN
        let mut req_min = FriendNote::new(FriendNoteKind::FriendRequest, "Bob", i64::MIN);
        req_min.code = Some(bob.friend_code());
        req_min.request_id = Some(new_guid_n());
        req_min.invite = Some(active_proof.clone());
        let sealed_min = FriendNotes::seal(&bob, &alice_card, &req_min).unwrap();
        alice.handle_note_for_test("ext-min", 0, &sealed_min);

        // Untrusted FriendRequest with active invite proof and dto.T = i64::MAX
        let mut req_max = FriendNote::new(FriendNoteKind::FriendRequest, "Carol", i64::MAX);
        req_max.code = Some(carol.friend_code());
        req_max.request_id = Some(new_guid_n());
        req_max.invite = Some(active_proof);
        let sealed_max = FriendNotes::seal(&carol, &alice_card, &req_max).unwrap();
        alice.handle_note_for_test("ext-max", 0, &sealed_max);

        assert!(auto_acc.lock().unwrap().is_empty());
        assert!(manual_req.lock().unwrap().is_empty());
        assert!(!alice.invites().is_empty());
    }

    // ---- Holm.Tests/SharingSecurityHardeningTests.cs: FriendsServiceSecurityHardeningTests ----

    async fn post_to(card: &Friend, text: &str, ep: &InboxEndpoints) {
        FriendInbox::post_async(card, text, true, false, ep, true, &CancelToken::new())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn unauthenticated_garbage_notes_never_enter_friends_seen_and_stale_reposted_offers_are_dropped()
     {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };
        let bob = FriendIdentity::create_in("Bob", Some(&relay.url), ep.clone()).unwrap();
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: true,
            profile_name: Some("Alice".into()),
            friends_server: Some(relay.url.clone()),
            friends: vec![bob.as_friend()],
            ..Default::default()
        }));
        let files_offered = Arc::new(Mutex::new(0usize));
        let fo_cl = Arc::clone(&files_offered);
        let alice = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks {
                on_files_offered: Some(Arc::new(move |_, _| *fo_cl.lock().unwrap() += 1)),
                ..Default::default()
            },
        );
        let alice_card = alice.ensure_me().unwrap().as_friend();
        until(|| *relay.followers.lock().unwrap() >= 1).await;
        // allow Alice's own startup device announcement to settle
        tokio::time::sleep(Duration::from_millis(250)).await;
        let seen_before = settings.lock().unwrap().friends_seen.len();

        // Flood 25 unauthenticated garbage notes into Alice's inbox.
        for i in 0..25 {
            post_to(&alice_card, &format!("wnf1 garbage-note-{i}"), &ep).await;
        }
        tokio::time::sleep(Duration::from_millis(350)).await;
        // unauthenticated notes never pollute persistent replay cache
        assert_eq!(settings.lock().unwrap().friends_seen.len(), seen_before);

        // Re-POSTed hours-old Files offer (dto.T is 2 hours old even though relay serverAge is 0) must be dropped.
        let stale_time = Timestamp::now().as_second() - 7200;
        let mut offer = FriendNote::new(FriendNoteKind::Files, "Bob", stale_time);
        offer.secret = Some(ShareCode::new_secret().to_vec());
        let stale_offer = FriendNotes::seal(&bob, &alice_card, &offer).unwrap();
        post_to(&alice_card, &stale_offer, &ep).await;
        tokio::time::sleep(Duration::from_millis(350)).await;
        assert_eq!(*files_offered.lock().unwrap(), 0);
        alice.stop();
    }

    #[tokio::test]
    async fn move_to_relay_stops_following_ntfy_by_default() {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };
        let noah = FriendIdentity::create_in("Noah", None, ep.clone()).unwrap();
        // allow_legacy_ntfy defaults to false
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: true,
            profile_name: Some("Lena".into()),
            friends: vec![noah.as_friend()],
            ..Default::default()
        }));
        let chats = Arc::new(Mutex::new(Vec::<String>::new()));
        let ch_cl = Arc::clone(&chats);
        let lena = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks {
                on_chat_received: Some(Arc::new(move |_, _, t, _| ch_cl.lock().unwrap().push(t))),
                ..Default::default()
            },
        );
        let old_card = lena.ensure_me().unwrap().as_friend();
        until(|| settings.lock().unwrap().friends_relay).await;
        // Wait briefly for legacy ntfy subscription to cancel.
        tokio::time::sleep(Duration::from_millis(250)).await;

        let lena_as_friend = lena.me().unwrap().as_friend();
        let chat = |text: &str| {
            let mut note = FriendNote::new(FriendNoteKind::Chat, "Noah", Timestamp::now().as_second());
            note.text = Some(text.into());
            note.message_id = Some(new_guid_n());
            FriendNotes::seal(&noah, &lena_as_friend, &note).unwrap()
        };
        // Post via unauthenticated ntfy should NOT be delivered when allow_legacy_ntfy == false.
        post_to(&old_card, &chat("via-ntfy"), &ep).await;
        // Post via authenticated relay IS delivered.
        post_to(&lena_as_friend, &chat("via-relay"), &ep).await;

        until(|| chats.lock().unwrap().iter().any(|t| t == "via-relay")).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!chats.lock().unwrap().iter().any(|t| t == "via-ntfy"));
        lena.stop();
    }

    #[tokio::test]
    async fn blocked_keys_safety_verification_name_collision_and_request_cancel_scoping() {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };
        let bob = FriendIdentity::create_in("Bob", Some(&relay.url), ep.clone()).unwrap();
        // same display name as Bob!
        let mallory = FriendIdentity::create_in("Bob", Some(&relay.url), ep.clone()).unwrap();
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: true,
            profile_name: Some("Alice".into()),
            friends_server: Some(relay.url.clone()),
            friends: vec![bob.as_friend()],
            ..Default::default()
        }));
        let chats = Arc::new(Mutex::new(Vec::<String>::new()));
        let cancelled = Arc::new(Mutex::new(Vec::<String>::new()));
        let recorded_sent = Arc::new(Mutex::new(0i64));
        let (ch_cl, ca_cl, rs_cl) = (
            Arc::clone(&chats),
            Arc::clone(&cancelled),
            Arc::clone(&recorded_sent),
        );
        let alice = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks {
                on_chat_received: Some(Arc::new(move |_, _, t, sent| {
                    ch_cl.lock().unwrap().push(t);
                    *rs_cl.lock().unwrap() = sent;
                })),
                on_friend_request_cancelled: Some(Arc::new(move |_, id| {
                    ca_cl.lock().unwrap().push(id)
                })),
                ..Default::default()
            },
        );
        let alice_card = alice.ensure_me().unwrap().as_friend();
        until(|| *relay.followers.lock().unwrap() >= 1).await;
        let bob_friend = || alice.find(&bob.public_key).unwrap();

        // Name collision detection.
        assert!(alice.has_name_collision(Some("Bob"), Some(&mallory.public_key)));
        assert!(!alice.has_name_collision(Some("Bob"), Some(&bob.public_key)));

        // Safety number verification pins key.
        assert!(!alice.is_safety_number_verified(&bob_friend()));
        assert!(alice.verify_safety_number(&bob_friend()));
        assert!(alice.is_safety_number_verified(&bob_friend()));
        assert!(bob_friend().key_pinned_at.is_some());

        // Mallory cannot cancel a friend request or remove Bob by forging FriendRequestCancelled with Bob's
        // RequestId.
        settings.lock().unwrap().friends[0].added_by_request_id = Some("req-123456".into());
        let now = Timestamp::now().as_second();
        let mut forged = FriendNote::new(FriendNoteKind::FriendRequestCancelled, "Bob", now);
        forged.request_id = Some("req-123456".into());
        post_to(
            &alice_card,
            &FriendNotes::seal(&mallory, &alice_card, &forged).unwrap(),
            &ep,
        )
        .await;
        // The same forgery carrying Mallory's own card is scoped to her key as well.
        let mut forged_card = FriendNote::new(FriendNoteKind::FriendRequestCancelled, "Bob", now + 1);
        forged_card.request_id = Some("req-123456".into());
        forged_card.code = Some(mallory.friend_code());
        post_to(
            &alice_card,
            &FriendNotes::seal(&mallory, &alice_card, &forged_card).unwrap(),
            &ep,
        )
        .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(alice.find(&bob.public_key).is_some());
        assert!(cancelled.lock().unwrap().is_empty());

        // Implausibly old (1970) chat is dropped; moderately backdated chat (3 days ago) is clamped near arrival
        // time.
        let arrival_before = Timestamp::now().as_second();
        let chat = |text: &str, sent: i64| {
            let mut note = FriendNote::new(FriendNoteKind::Chat, "Bob", sent);
            note.text = Some(text.into());
            note.message_id = Some(new_guid_n());
            FriendNotes::seal(&bob, &alice_card, &note).unwrap()
        };
        post_to(&alice_card, &chat("ancient", 1000), &ep).await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(*recorded_sent.lock().unwrap(), 0);
        post_to(&alice_card, &chat("backdated", arrival_before - 3 * 86400), &ep).await;
        until(|| *recorded_sent.lock().unwrap() != 0).await;
        assert!(*recorded_sent.lock().unwrap() >= arrival_before - 610);

        // block_friend removes Bob, persists key, and drops all subsequent notes from Bob.
        assert!(alice.block_friend(&bob_friend()));
        assert!(alice.find(&bob.public_key).is_none());
        assert!(alice.is_blocked(Some(&bob.public_key)));
        assert_eq!(settings.lock().unwrap().blocked_keys, vec![bob.public_key.clone()]);
        post_to(&alice_card, &chat("after-block", now), &ep).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!chats.lock().unwrap().iter().any(|t| t == "after-block"));

        // adopt_identity rejects non-P-256 key and invalid topic.
        use aws_lc_rs::agreement::{ECDH_P256, ECDH_P384, PrivateKey as LcPrivateKey};
        use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der};
        let pkcs8_of = |key: &LcPrivateKey| {
            STANDARD.encode(AsDer::<Pkcs8V1Der<'_>>::as_der(key).unwrap().as_ref())
        };
        let p384 = LcPrivateKey::generate(&ECDH_P384).unwrap();
        assert!(
            alice
                .adopt_identity(&ExportedIdentity {
                    topic: "wnf-validtopic123".into(),
                    server: None,
                    key: pkcs8_of(&p384),
                })
                .is_err()
        );
        let p256 = LcPrivateKey::generate(&ECDH_P256).unwrap();
        assert!(matches!(
            alice.adopt_identity(&ExportedIdentity {
                topic: "bad/topic\n".into(),
                server: None,
                key: pkcs8_of(&p256),
            }),
            Err(SharingError::InvalidInput(_))
        ));
        alice.stop();
    }

    #[tokio::test]
    async fn stranger_group_invite_and_untrusted_server_switch_are_rejected() {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };
        let bob = FriendIdentity::create_in("Bob", Some(&relay.url), ep.clone()).unwrap();
        let stranger = FriendIdentity::create_in("Mallory", Some(&relay.url), ep.clone()).unwrap();
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: true,
            profile_name: Some("Alice".into()),
            friends_server: Some(relay.url.clone()),
            friends: vec![bob.as_friend()],
            ..Default::default()
        }));
        let group_invites = Arc::new(Mutex::new(0usize));
        let gi_cl = Arc::clone(&group_invites);
        let alice = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks {
                on_group_invite_received: Some(Arc::new(move |_, _, _| {
                    *gi_cl.lock().unwrap() += 1
                })),
                ..Default::default()
            },
        );
        let alice_card = alice.ensure_me().unwrap().as_friend();
        until(|| *relay.followers.lock().unwrap() >= 1).await;

        // Bob tries to silently redirect Alice's stored card for Bob to https://evil.example.
        let now = Timestamp::now().as_second();
        let evil_card = format!(
            "WNF1.{}",
            base64url_encode(
                serde_json::json!({
                    "n": "Bob",
                    "t": bob.topic,
                    "k": bob.public_key,
                    "s": "https://evil.example",
                })
                .to_string()
                .as_bytes()
            )
        );
        let mut added = FriendNote::new(FriendNoteKind::AddedYou, "Bob", now);
        added.code = Some(evil_card);
        post_to(
            &alice_card,
            &FriendNotes::seal(&bob, &alice_card, &added).unwrap(),
            &ep,
        )
        .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            alice.find(&bob.public_key).unwrap().server.as_deref(),
            Some(relay.url.as_str())
        );

        // Stranger sending a GroupInvite must be dropped before reassembly.
        let group = ChatGroup {
            id: ChatGroup::new_id(),
            name: "SpamGroup".into(),
            version: 1,
            members: vec![
                GroupMember::from_friend(&alice_card),
                GroupMember::from_friend(&stranger.as_friend()),
            ],
            ..Default::default()
        };
        let payload = GroupInvite::parts(&group).remove(0);
        let mut invite = FriendNote::new(FriendNoteKind::GroupInvite, "Mallory", now);
        invite.text = Some(payload);
        invite.group_id = Some(group.id.clone());
        post_to(
            &alice_card,
            &FriendNotes::seal(&stranger, &alice_card, &invite).unwrap(),
            &ep,
        )
        .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(*group_invites.lock().unwrap(), 0);
        alice.stop();
    }

    #[tokio::test]
    async fn rotating_strangers_cannot_pollute_friends_seen_or_leak_seen_by_sender_and_pruning_compacts()
     {
        let relay_url = "https://relay.example".to_string();
        let ep = InboxEndpoints {
            default_server: "https://ntfy.example".into(),
            relay_server: relay_url.clone(),
        };
        let bob = FriendIdentity::create_in("Bob", Some(&relay_url), ep.clone()).unwrap();
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: false,
            profile_name: Some("Alice".into()),
            friends_server: Some(relay_url.clone()),
            friends: vec![bob.as_friend()],
            ..Default::default()
        }));
        let alice = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        let alice_card = alice.ensure_me().unwrap().as_friend();
        let now = Timestamp::now().as_second();
        let seal = |from: &FriendIdentity, kind: FriendNoteKind, fill: &dyn Fn(&mut FriendNote)| {
            let mut note = FriendNote::new(kind, from.name.clone(), now);
            fill(&mut note);
            FriendNotes::seal(from, &alice_card, &note).unwrap()
        };
        let chat = |note: &mut FriendNote| {
            note.text = Some("spam".into());
            note.message_id = Some(new_guid_n());
        };

        // Legitimate friend note enters friends_seen and seen_by_sender.
        alice.handle_note_for_test("bob-chat-1", 0, &seal(&bob, FriendNoteKind::Chat, &chat));
        let seen_after_bob = settings.lock().unwrap().friends_seen.len();
        assert_eq!(seen_after_bob, 1);
        assert_eq!(alice.tracked_seen_sender_count(), 1);

        // 25 rotating strangers sending friend-only notes (Chat, Ping, Files, GroupChat) must NOT pollute
        // friends_seen or seen_by_sender.
        for i in 0..25 {
            let stranger =
                FriendIdentity::create_in(&format!("S{i}"), Some(&relay_url), ep.clone()).unwrap();
            alice.handle_note_for_test(
                &format!("s-chat-{i}"),
                0,
                &seal(&stranger, FriendNoteKind::Chat, &chat),
            );
            alice.handle_note_for_test(
                &format!("s-ping-{i}"),
                0,
                &seal(&stranger, FriendNoteKind::Ping, &|_| {}),
            );
            alice.handle_note_for_test(
                &format!("s-files-{i}"),
                0,
                &seal(&stranger, FriendNoteKind::Files, &|n| {
                    n.secret = Some(ShareCode::new_secret().to_vec())
                }),
            );
            alice.handle_note_for_test(
                &format!("s-group-{i}"),
                0,
                &seal(&stranger, FriendNoteKind::GroupChat, &|n| {
                    chat(n);
                    n.group_id = Some(ChatGroup::new_id());
                }),
            );
        }
        assert_eq!(settings.lock().unwrap().friends_seen.len(), seen_after_bob);
        assert_eq!(alice.tracked_seen_sender_count(), 1);

        // Quarantined friend cannot pollute friends_seen either.
        alice.guard().record_violation(&bob.public_key, now, "abuse 1");
        alice.guard().record_violation(&bob.public_key, now, "abuse 2");
        alice.guard().record_violation(&bob.public_key, now, "abuse 3");
        assert!(alice.guard().is_quarantined(&bob.public_key, now));
        alice.handle_note_for_test("bob-q-1", 0, &seal(&bob, FriendNoteKind::Chat, &chat));
        assert_eq!(settings.lock().unwrap().friends_seen.len(), seen_after_bob);

        // Expiring friends_seen_times compacts seen_by_sender back to 0.
        settings.lock().unwrap().friends_seen_times[0] = now - (8 * 24 * 60 * 60);
        alice.handle_note_for_test("bob-q-2", 0, &seal(&bob, FriendNoteKind::Ping, &|_| {}));
        assert!(settings.lock().unwrap().friends_seen.is_empty());
        assert_eq!(alice.tracked_seen_sender_count(), 0);
    }

    #[tokio::test]
    async fn repair_friend_request_replies_to_updated_relay_card_when_legacy_ntfy_disabled() {
        let relay = FakeInbox::start().await;
        let ntfy = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: ntfy.url.clone(),
            relay_server: relay.url.clone(),
        };
        // legacy ntfy card stored locally
        let bob_legacy = FriendIdentity::create_in("Bob", None, ep.clone()).unwrap();
        let mut legacy_card = bob_legacy.as_friend();
        legacy_card.server = None;
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: false,
            profile_name: Some("Alice".into()),
            friends_relay: true,
            allow_legacy_ntfy: false,
            friends: vec![legacy_card],
            ..Default::default()
        }));
        let alice = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep.clone(),
            true,
            FriendsCallbacks::default(),
        );
        let alice_card = alice.ensure_me().unwrap().as_friend();

        // Bob upgraded to Holm's relay and sends a repair FriendRequest carrying his new relay friend code.
        let bob_relay = FriendIdentity::new_in(
            "Bob",
            &bob_legacy.topic,
            Some(&relay.url),
            import_p256_private_pkcs8(&bob_legacy.export_pkcs8().unwrap()).unwrap(),
            ep.clone(),
        )
        .unwrap();
        let req_id = new_guid_n();
        let mut request =
            FriendNote::new(FriendNoteKind::FriendRequest, "Bob", Timestamp::now().as_second());
        request.code = Some(bob_relay.friend_code());
        request.request_id = Some(req_id.clone());
        alice.handle_note_for_test(
            "repair-1",
            0,
            &FriendNotes::seal(&bob_relay, &alice_card, &request).unwrap(),
        );

        // Alice updates Bob's card to relay AND delivers FriendResponse to the relay (never failing on stale
        // ntfy card).
        assert_eq!(
            alice.find(&bob_legacy.public_key).unwrap().server.as_deref(),
            Some(relay.url.as_str())
        );
        let replies = || {
            relay
                .posts
                .lock()
                .unwrap()
                .iter()
                .filter(|(t, _, _)| t == &bob_legacy.topic)
                .filter_map(|(_, txt, _)| FriendNotes::open_in(&bob_relay, txt, &ep, true))
                .filter(|(n, _)| n.kind == FriendNoteKind::FriendResponse)
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        until(|| !replies().is_empty()).await;
        assert!(ntfy.posts.lock().unwrap().is_empty());
        let reply = replies().remove(0);
        assert_eq!(reply.request_id.as_deref(), Some(req_id.as_str()));
        assert_eq!(reply.accepted, Some(true));
    }

    #[test]
    fn unique_friend_fallback_matches_only_unambiguous_names() {
        let lena = Friend {
            name: "Lena".into(),
            key: "k1".into(),
            ..Default::default()
        };
        let noah1 = Friend {
            name: "Noah".into(),
            key: "k2".into(),
            ..Default::default()
        };
        let noah2 = Friend {
            name: "noah ".into(),
            key: "k3".into(),
            ..Default::default()
        };
        let friends = [lena.clone(), noah1, noah2];

        assert_eq!(
            FriendsService::find_unique_by_name(&friends, Some(" lena ")),
            Some(lena)
        );
        assert_eq!(FriendsService::find_unique_by_name(&friends, Some("Noah")), None);
        assert_eq!(
            FriendsService::find_unique_by_name(&friends, Some("Unknown")),
            None
        );
        assert_eq!(FriendsService::find_unique_by_name(&friends, Some("   ")), None);
    }

    #[test]
    fn wrong_invite_proofs_are_throttled_per_sender_and_globally() {
        let limit = FriendProofAttempts::new();
        let now = Timestamp::now().as_second();
        for _ in 0..FriendProofAttempts::PER_SENDER {
            assert!(limit.allow("sender", now));
        }
        assert!(!limit.allow("sender", now));
        assert!(limit.allow("other", now));
        assert!(limit.allow("sender", now + 601));

        let global = FriendProofAttempts::new();
        for sender in 0..(FriendProofAttempts::PER_GLOBAL / FriendProofAttempts::PER_SENDER) {
            for _ in 0..FriendProofAttempts::PER_SENDER {
                assert!(global.allow(&format!("sender-{sender}"), now));
            }
        }
        assert!(!global.allow("one-too-many", now));
        assert!(global.allow("after-a-minute", now + 61));
    }

    #[tokio::test]
    async fn add_friend_boundaries_reject_non_p256_unsafe_and_blocked_cards() {
        use super::super::crypto::{base64url_encode, export_p256_spki_der, generate_p256_keypair};
        // Craft a bogus SPKI (e.g. non-P-256 length) + reserved TLD + blocked server.
        let mut bogus_spki = export_p256_spki_der(&generate_p256_keypair().unwrap()).unwrap();
        bogus_spki[0] ^= 0xFF;
        let bad_curve = Friend {
            name: "Bad curve".into(),
            topic: "wnf-1234567890abcdefghijklmnopqrst".into(),
            key: base64url_encode(&bogus_spki),
            server: Some("https://example.org".into()),
            ..Default::default()
        };
        let valid = FriendIdentity::create("Valid", None).unwrap();
        let bad_server = Friend {
            name: "Bad server".into(),
            topic: "wnf-1234567890abcdefghijklmnopqrst".into(),
            key: valid.public_key.clone(),
            server: Some("https://foo.internal".into()),
            ..Default::default()
        };
        let fork = FriendIdentity::create("Fork User", Some("https://holynotch.elifox.ch")).unwrap();
        let fork_card = fork.as_friend();
        assert!(!FriendIdentity::is_valid_friend(Some(&fork_card)));

        let settings = Arc::new(Mutex::new(AppSettings {
            beam: false,
            ..Default::default()
        }));
        let svc = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            InboxEndpoints::default(),
            false,
            FriendsCallbacks::default(),
        );
        svc.ensure_me().unwrap();

        let c = CancelToken::new();
        assert!(svc.request_add_async(bad_curve.clone(), Duration::ZERO, &c, None).await.is_err());
        assert!(svc.try_add_async(bad_curve, false).await.is_err());
        assert!(svc.request_add_async(bad_server.clone(), Duration::ZERO, &c, None).await.is_err());
        assert!(svc.try_add_async(bad_server, false).await.is_err());
        assert!(svc.request_add_async(fork_card.clone(), Duration::ZERO, &c, None).await.is_err());
        assert!(svc.try_add_async(fork_card, false).await.is_err());
        assert!(svc.friends().is_empty());
        assert!(svc.pending().is_empty());
    }

    #[tokio::test]
    async fn renewing_an_invite_revokes_earlier_codes() {
        let relay = FakeInbox::start().await;
        let ep = InboxEndpoints {
            default_server: relay.url.clone(),
            relay_server: relay.url.clone(),
        };
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: false,
            ..Default::default()
        }));
        let svc = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep,
            true,
            FriendsCallbacks::default(),
        );
        let c = CancelToken::new();
        let first = svc.invite_async(false, &c).await.unwrap();
        let second = svc.invite_async(true, &c).await.unwrap();

        assert_ne!(first.code, second.code);
        let invites = svc.invites();
        assert_eq!(invites.len(), 1);
        assert_eq!(invites[0].code, second.code);
        assert!(!settings.lock().unwrap().friend_invites.iter().any(|i| i.code == first.code));
    }

    #[test]
    fn saved_and_adopted_blocked_fork_inbox_servers_reset_to_holm_relay() {
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: false,
            friends_server: Some("https://holynotch.62-83-85-236.sslip.io".into()),
            friends_relay: false,
            ..Default::default()
        }));
        let svc = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            InboxEndpoints::default(),
            false,
            FriendsCallbacks::default(),
        );
        {
            let s = settings.lock().unwrap();
            assert!(s.friends_server.is_none());
            assert!(s.friends_relay);
        }

        let me = svc.ensure_me().unwrap();
        let mut exported = svc.export_identity().unwrap();
        exported.server = Some("https://api.elifox.ch".into());
        settings.lock().unwrap().friends_relay = false;

        svc.adopt_identity(&exported).unwrap();
        {
            let s = settings.lock().unwrap();
            assert!(s.friends_server.is_none());
            assert!(s.friends_relay);
        }
        let me2 = svc.me().unwrap();
        assert_eq!(me2.server, FriendIdentity::RELAY_SERVER);
        assert_eq!(me2.public_key, me.public_key);
    }

    #[test]
    fn mirrored_note_and_time_bounds_and_seen_retention() {
        let ep = InboxEndpoints::default();
        for legacy in [false, true] {
            let noah = FriendIdentity::create_in("Noah", None, ep.clone()).unwrap();
            let settings = Arc::new(Mutex::new(AppSettings {
                beam: false,
                friends: vec![noah.as_friend()],
                ..Default::default()
            }));
            let chats = Arc::new(Mutex::new(0usize));
            let c1 = Arc::clone(&chats);
            let lena = FriendsService::new_with_endpoints(
                Arc::clone(&settings),
                Arc::new(PassthroughSeal::new()),
                None,
                ep.clone(),
                false,
                FriendsCallbacks {
                    on_chat_received: Some(Arc::new(move |_, _, _, _| {
                        *c1.lock().unwrap() += 1;
                    })),
                    ..Default::default()
                },
            );
            let target = lena.ensure_me().unwrap().as_friend();
            let mut note = FriendNote::new(FriendNoteKind::Chat, "Noah", Timestamp::now().as_second());
            note.text = Some("only once".into());
            note.message_id = Some(new_guid_n());
            let text = if legacy {
                FriendNotes::seal_without_nonce(&noah, &target, &note).unwrap()
            } else {
                FriendNotes::seal(&noah, &target, &note).unwrap()
            };
            lena.handle_note_for_test("relay-copy", 0, &text);
            lena.handle_note_for_test("ntfy-copy", 0, &text);
            assert_eq!(*chats.lock().unwrap(), 1);
            let expected_prefix = if legacy { "h:" } else { "n:" };
            assert!(settings.lock().unwrap().friends_seen.iter().any(|id| id.starts_with(expected_prefix)));

            let reloaded: AppSettings =
                serde_json::from_str(&serde_json::to_string(&*settings.lock().unwrap()).unwrap()).unwrap();
            let c2 = Arc::clone(&chats);
            let again = FriendsService::new_with_endpoints(
                Arc::new(Mutex::new(reloaded)),
                Arc::new(PassthroughSeal::new()),
                None,
                ep.clone(),
                false,
                FriendsCallbacks {
                    on_chat_received: Some(Arc::new(move |_, _, _, _| {
                        *c2.lock().unwrap() += 1;
                    })),
                    ..Default::default()
                },
            );
            again.handle_note_for_test("another-copy", 0, &text);
            assert_eq!(*chats.lock().unwrap(), 1);
        }

        // Outside sender time bounds (+301 and -605200) is ignored.
        for delta in [301i64, -605200i64] {
            let noah = FriendIdentity::create_in("Noah", None, ep.clone()).unwrap();
            let settings = Arc::new(Mutex::new(AppSettings {
                beam: false,
                friends: vec![noah.as_friend()],
                ..Default::default()
            }));
            let chats = Arc::new(Mutex::new(0usize));
            let c = Arc::clone(&chats);
            let lena = FriendsService::new_with_endpoints(
                settings,
                Arc::new(PassthroughSeal::new()),
                None,
                ep.clone(),
                false,
                FriendsCallbacks {
                    on_chat_received: Some(Arc::new(move |_, _, _, _| {
                        *c.lock().unwrap() += 1;
                    })),
                    ..Default::default()
                },
            );
            let target = lena.ensure_me().unwrap().as_friend();
            let mut note = FriendNote::new(
                FriendNoteKind::Chat,
                "Noah",
                Timestamp::now().as_second() + delta,
            );
            note.text = Some("bad clock".into());
            note.message_id = Some(new_guid_n());
            let text = FriendNotes::seal(&noah, &target, &note).unwrap();
            lena.handle_note_for_test("bad-clock", 0, &text);
            assert_eq!(*chats.lock().unwrap(), 0);
        }

        // Seen retention deduplication, time expiry, and legacy without-times migration.
        let now = Timestamp::now().as_second();
        let mut seen: Vec<String> = (0..(FriendsService::SEEN_LIMIT + 20))
            .map(|i| format!("id-{i}"))
            .collect();
        seen.push(seen.last().unwrap().clone());
        let mut times = Vec::new();
        let mut set = HashSet::new();
        FriendsService::prune_seen_lists(&mut seen, &mut times, &mut set, now);
        assert_eq!(seen.len(), FriendsService::SEEN_LIMIT);
        assert_eq!(times.len(), seen.len());
        assert_eq!(set.len(), seen.len());
        assert!(times.iter().all(|&at| at > 0));
        assert!(!seen.contains(&"id-0".to_string()));
        assert!(!seen.contains(&"id-19".to_string()));
        assert!(seen.contains(&"id-20".to_string()));
        assert!(seen.contains(&format!("id-{}", FriendsService::SEEN_LIMIT + 19)));

        // Time-based expiry removes old entry while keeping recent replay id.
        let mut t_seen = vec!["recent-replay".to_string(), "old-transport-id".to_string()];
        let mut t_times = vec![
            now - 60,
            now - FriendsService::SEEN_RETENTION_SECONDS - 1,
        ];
        let mut t_set = HashSet::new();
        FriendsService::prune_seen_lists(&mut t_seen, &mut t_times, &mut t_set, now);
        assert_eq!(t_seen, vec!["recent-replay".to_string()]);
        assert_eq!(t_times.len(), 1);
    }

    #[test]
    fn adopting_identity_keeps_seen_replay_ids_and_live_offers_use_45s_patience() {
        let ep = InboxEndpoints::default();
        let noah = FriendIdentity::create_in("Noah", None, ep.clone()).unwrap();
        let stranger = FriendIdentity::create_in("Stranger", None, ep.clone()).unwrap();
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: false,
            friends: vec![noah.as_friend()],
            ..Default::default()
        }));
        let chats = Arc::new(Mutex::new(0usize));
        let offers = Arc::new(Mutex::new(0usize));
        let requests = Arc::new(Mutex::new(0usize));
        let c1 = Arc::clone(&chats);
        let o1 = Arc::clone(&offers);
        let r1 = Arc::clone(&requests);
        let lena = FriendsService::new_with_endpoints(
            Arc::clone(&settings),
            Arc::new(PassthroughSeal::new()),
            None,
            ep,
            false,
            FriendsCallbacks {
                on_chat_received: Some(Arc::new(move |_, _, _, _| *c1.lock().unwrap() += 1)),
                on_files_offered: Some(Arc::new(move |_, _| *o1.lock().unwrap() += 1)),
                on_friend_requested: Some(Arc::new(move |_, _| *r1.lock().unwrap() += 1)),
                ..Default::default()
            },
        );
        let target = lena.ensure_me().unwrap().as_friend();
        let exported = lena.export_identity().unwrap();
        let now = Timestamp::now().as_second();

        let mut note = FriendNote::new(FriendNoteKind::Chat, "Noah", now);
        note.text = Some("once before adopt".into());
        note.message_id = Some(new_guid_n());
        let text = FriendNotes::seal(&noah, &target, &note).unwrap();
        lena.handle_note_for_test("t1", 0, &text);
        assert_eq!(*chats.lock().unwrap(), 1);
        lena.adopt_identity(&exported).unwrap();
        lena.handle_note_for_test("t2", 0, &text);
        assert_eq!(*chats.lock().unwrap(), 1);

        // Sender clock 10 minutes behind, arrived at server 0s ago: accepted.
        let mut skewed = FriendNote::new(FriendNoteKind::Files, "Noah", now - 600);
        skewed.secret = Some(super::super::share_code::ShareCode::new_secret().to_vec());
        lena.handle_note_for_test(
            "offer-skewed",
            0,
            &FriendNotes::seal(&noah, &target, &skewed).unwrap(),
        );
        assert_eq!(*offers.lock().unwrap(), 1);

        // Offer 40s old accepted under 45s Patience (clear 15s per-friend offer cooldown between independent
        // cases).
        lena.guard().clear_peer(&noah.public_key);
        let mut patient = FriendNote::new(FriendNoteKind::Files, "Noah", now - 40);
        patient.secret = Some(super::super::share_code::ShareCode::new_secret().to_vec());
        lena.handle_note_for_test(
            "offer-40s",
            40,
            &FriendNotes::seal(&noah, &target, &patient).unwrap(),
        );
        assert_eq!(*offers.lock().unwrap(), 2);

        // Stale offer 120s old on both clocks rejected.
        let mut stale = FriendNote::new(FriendNoteKind::Files, "Noah", now - 120);
        stale.secret = Some(super::super::share_code::ShareCode::new_secret().to_vec());
        lena.handle_note_for_test(
            "offer-stale",
            120,
            &FriendNotes::seal(&noah, &target, &stale).unwrap(),
        );
        assert_eq!(*offers.lock().unwrap(), 2);

        // FriendRequest older than PendingFor (2 days) rejected even when serverAge = 0.
        let mut old_req = FriendNote::new(
            FriendNoteKind::FriendRequest,
            "Stranger",
            now - 2 * 24 * 60 * 60 - 10,
        );
        old_req.code = Some(stranger.friend_code());
        old_req.request_id = Some(new_guid_n());
        lena.handle_note_for_test(
            "old-request",
            0,
            &FriendNotes::seal(&stranger, &target, &old_req).unwrap(),
        );
        assert_eq!(*requests.lock().unwrap(), 0);
        assert!(lena.incoming().is_empty());
    }

    #[test]
    fn own_chat_reaction_group_chat_and_edits_sync_and_clamp_timestamps() {
        use super::super::group_chat::GroupMember;
        let ep = InboxEndpoints::default();
        let alice = FriendIdentity::create_in("Alice", None, ep.clone()).unwrap();
        let bob = FriendIdentity::create_in("Bob", None, ep.clone()).unwrap();
        let stranger = FriendIdentity::create_in("Stranger", None, ep.clone()).unwrap();
        let alice_friend = alice.as_friend();
        let bob_friend = bob.as_friend();
        let settings = Arc::new(Mutex::new(AppSettings {
            beam: false,
            friends: vec![alice_friend.clone(), bob_friend.clone()],
            ..Default::default()
        }));

        let own_chat = Arc::new(Mutex::new(None::<(String, String, String, i64)>));
        let own_react = Arc::new(Mutex::new(None::<(String, String, Option<String>)>));
        let group_inv = Arc::new(Mutex::new(None::<(ChatGroup, bool)>));
        let group_msg = Arc::new(Mutex::new(None::<(String, String, String, i64)>));
        let group_react = Arc::new(Mutex::new(None::<(String, String, String, Option<String>)>));
        let group_leave = Arc::new(Mutex::new(None::<(String, String)>));
        let own_gmsg = Arc::new(Mutex::new(None::<(String, String, String, i64)>));
        let own_greact = Arc::new(Mutex::new(None::<(String, String, Option<String>)>));
        let own_gleave = Arc::new(Mutex::new(None::<String>));
        let friend_edit = Arc::new(Mutex::new(None::<(String, String, String)>));
        let own_edit = Arc::new(Mutex::new(None::<(String, String, String)>));
        let grp_edit = Arc::new(Mutex::new(None::<(String, String, String, String)>));
        let own_gedit = Arc::new(Mutex::new(None::<(String, String, String)>));

        let svc = FriendsService::new_with_endpoints(
            settings,
            Arc::new(PassthroughSeal::new()),
            None,
            ep,
            false,
            FriendsCallbacks {
                on_own_chat_synced: {
                    let oc = Arc::clone(&own_chat);
                    Some(Arc::new(move |f, id, text, sent, _| {
                        *oc.lock().unwrap() = Some((f.key, id, text, sent));
                    }))
                },
                on_own_reaction_synced: {
                    let or = Arc::clone(&own_react);
                    Some(Arc::new(move |f, id, emoji| {
                        *or.lock().unwrap() = Some((f.key, id, emoji));
                    }))
                },
                on_group_invite_received: {
                    let gi = Arc::clone(&group_inv);
                    Some(Arc::new(move |g, _, is_f| {
                        *gi.lock().unwrap() = Some((g, is_f));
                    }))
                },
                on_group_chat_received: {
                    let gm = Arc::clone(&group_msg);
                    Some(Arc::new(move |gid, sk, _, _, txt, sent, _| {
                        *gm.lock().unwrap() = Some((gid, sk, txt, sent));
                    }))
                },
                on_group_reaction_received: {
                    let gr = Arc::clone(&group_react);
                    Some(Arc::new(move |gid, sk, mid, em| {
                        *gr.lock().unwrap() = Some((gid, sk, mid, em));
                    }))
                },
                on_group_leave_received: {
                    let gl = Arc::clone(&group_leave);
                    Some(Arc::new(move |gid, mk, _| {
                        *gl.lock().unwrap() = Some((gid, mk));
                    }))
                },
                on_own_group_chat_synced: {
                    let ogm = Arc::clone(&own_gmsg);
                    Some(Arc::new(move |gid, mid, txt, sent, _| {
                        *ogm.lock().unwrap() = Some((gid, mid, txt, sent));
                    }))
                },
                on_own_group_reaction_synced: {
                    let ogr = Arc::clone(&own_greact);
                    Some(Arc::new(move |gid, mid, em| {
                        *ogr.lock().unwrap() = Some((gid, mid, em));
                    }))
                },
                on_own_group_leave_synced: {
                    let ogl = Arc::clone(&own_gleave);
                    Some(Arc::new(move |gid| {
                        *ogl.lock().unwrap() = Some(gid);
                    }))
                },
                on_chat_edit_received: {
                    let fe = Arc::clone(&friend_edit);
                    Some(Arc::new(move |f, id, txt| {
                        *fe.lock().unwrap() = Some((f.key, id, txt));
                    }))
                },
                on_own_chat_edit_synced: {
                    let oe = Arc::clone(&own_edit);
                    Some(Arc::new(move |f, id, txt| {
                        *oe.lock().unwrap() = Some((f.key, id, txt));
                    }))
                },
                on_group_chat_edit_received: {
                    let ge = Arc::clone(&grp_edit);
                    Some(Arc::new(move |g, s, id, txt| {
                        *ge.lock().unwrap() = Some((g, s, id, txt));
                    }))
                },
                on_own_group_chat_edit_synced: {
                    let oge = Arc::clone(&own_gedit);
                    Some(Arc::new(move |g, id, txt| {
                        *oge.lock().unwrap() = Some((g, id, txt));
                    }))
                },
                ..Default::default()
            },
        );
        let me = svc.ensure_me().unwrap();
        assert_eq!(svc.my_public_key().as_deref(), Some(me.public_key.as_str()));
        assert!(svc.chat_storage_key().is_some());

        let now = Timestamp::now().as_second();
        let other_device = OwnDevice::new_id();
        let msg_id = new_guid_n();

        // Self-echo and non-friend echo are ignored.
        let mut self_echo = FriendNote::new(FriendNoteKind::Chat, "This PC", now);
        self_echo.code = Some(alice.public_key.clone());
        self_echo.text = Some("self".into());
        self_echo.message_id = Some(msg_id.clone());
        self_echo.device = Some(svc.device_id());
        svc.handle_note_for_test("self-echo", 0, &FriendNotes::seal(&me, &me.as_friend(), &self_echo).unwrap());
        assert!(own_chat.lock().unwrap().is_none());

        let mut unknown_echo = FriendNote::new(FriendNoteKind::Chat, "Laptop", now);
        unknown_echo.code = Some(stranger.public_key.clone());
        unknown_echo.text = Some("unknown".into());
        unknown_echo.message_id = Some(msg_id.clone());
        unknown_echo.device = Some(other_device.clone());
        svc.handle_note_for_test("unk-echo", 0, &FriendNotes::seal(&me, &me.as_friend(), &unknown_echo).unwrap());
        assert!(own_chat.lock().unwrap().is_none());

        // Fast-clock own 1:1 echo (server_age=60, note.sent=now-10) clamps sent to ~now-60.
        let before = Timestamp::now().as_second();
        let mut own_1to1 = FriendNote::new(FriendNoteKind::Chat, "Laptop", before - 10);
        own_1to1.code = Some(alice.public_key.clone());
        own_1to1.text = Some("from laptop".into());
        own_1to1.message_id = Some(msg_id.clone());
        own_1to1.device = Some(other_device.clone());
        svc.handle_note_for_test("own-1to1", 60, &FriendNotes::seal(&me, &me.as_friend(), &own_1to1).unwrap());
        let after = Timestamp::now().as_second();
        let oc = own_chat.lock().unwrap().clone().unwrap();
        assert_eq!((oc.0, oc.1, oc.2), (alice.public_key.clone(), msg_id.clone(), "from laptop".to_string()));
        assert!((before - 60..=after - 60).contains(&oc.3));

        let mut react_echo = FriendNote::new(FriendNoteKind::Reaction, "Laptop", now);
        react_echo.code = Some(alice.public_key.clone());
        react_echo.text = Some("🔥".into());
        react_echo.message_id = Some(msg_id.clone());
        react_echo.device = Some(other_device.clone());
        svc.handle_note_for_test("own-react", 0, &FriendNotes::seal(&me, &me.as_friend(), &react_echo).unwrap());
        assert_eq!(own_react.lock().unwrap().clone(), Some((alice.public_key.clone(), msg_id.clone(), Some("🔥".to_string()))));

        // Group notes, negative serverAge clamping, edits & leaves.
        let group = ChatGroup {
            id: ChatGroup::new_id(),
            name: "Design".into(),
            color: None,
            version: 1,
            members: vec![GroupMember::from_friend(&alice_friend), GroupMember::from_friend(&me.as_friend())],
            gone: Vec::new(),
            created: 0,
        };
        let part = GroupInvite::parts(&group).into_iter().next().unwrap();
        let mut inv_note = FriendNote::new(FriendNoteKind::GroupInvite, "Alice", now);
        inv_note.text = Some(part);
        inv_note.group_id = Some(group.id.clone());
        svc.handle_note_for_test("inv-1", 0, &FriendNotes::seal(&alice, &me.as_friend(), &inv_note).unwrap());
        let gi = group_inv.lock().unwrap().clone().unwrap();
        assert_eq!(gi.0.id, group.id);
        assert!(gi.1);

        let before2 = Timestamp::now().as_second();
        let g_msg_id = new_guid_n();
        let mut g_note = FriendNote::new(FriendNoteKind::GroupChat, "Alice", before2 + 30);
        g_note.text = Some("hi team".into());
        g_note.message_id = Some(g_msg_id.clone());
        g_note.group_id = Some(group.id.clone());
        svc.handle_note_for_test("g-neg", -60, &FriendNotes::seal(&alice, &me.as_friend(), &g_note).unwrap());
        let after2 = Timestamp::now().as_second();
        let gm = group_msg.lock().unwrap().clone().unwrap();
        assert_eq!((gm.0, gm.1, gm.2), (group.id.clone(), alice.public_key.clone(), "hi team".to_string()));
        assert!((before2..=after2).contains(&gm.3));
        assert!(svc.is_online(&alice_friend));

        let mut gr_note = FriendNote::new(FriendNoteKind::GroupReaction, "Alice", now);
        gr_note.text = Some("👍".into());
        gr_note.message_id = Some(g_msg_id.clone());
        gr_note.group_id = Some(group.id.clone());
        svc.handle_note_for_test("g-react", 0, &FriendNotes::seal(&alice, &me.as_friend(), &gr_note).unwrap());
        assert_eq!(group_react.lock().unwrap().clone(), Some((group.id.clone(), alice.public_key.clone(), g_msg_id.clone(), Some("👍".to_string()))));

        let mut gl_note = FriendNote::new(FriendNoteKind::GroupLeave, "Alice", now);
        gl_note.group_id = Some(group.id.clone());
        svc.handle_note_for_test("g-leave", 0, &FriendNotes::seal(&alice, &me.as_friend(), &gl_note).unwrap());
        assert_eq!(group_leave.lock().unwrap().clone(), Some((group.id.clone(), alice.public_key.clone())));

        let mut own_g_note = FriendNote::new(FriendNoteKind::GroupChat, "Laptop", before2 - 10);
        own_g_note.text = Some("from laptop".into());
        own_g_note.message_id = Some(g_msg_id.clone());
        own_g_note.group_id = Some(group.id.clone());
        own_g_note.device = Some(other_device.clone());
        svc.handle_note_for_test("own-gmsg", 60, &FriendNotes::seal(&me, &me.as_friend(), &own_g_note).unwrap());
        let ogm = own_gmsg.lock().unwrap().clone().unwrap();
        assert_eq!((ogm.0, ogm.1, ogm.2), (group.id.clone(), g_msg_id.clone(), "from laptop".to_string()));
        assert!((before2 - 60..=after2 - 60).contains(&ogm.3));

        let mut own_gr_note = FriendNote::new(FriendNoteKind::GroupReaction, "Laptop", now);
        own_gr_note.text = Some("❤️".into());
        own_gr_note.message_id = Some(g_msg_id.clone());
        own_gr_note.group_id = Some(group.id.clone());
        own_gr_note.device = Some(other_device.clone());
        svc.handle_note_for_test("own-greact", 0, &FriendNotes::seal(&me, &me.as_friend(), &own_gr_note).unwrap());
        assert_eq!(own_greact.lock().unwrap().clone(), Some((group.id.clone(), g_msg_id.clone(), Some("❤️".to_string()))));

        let mut own_gl_note = FriendNote::new(FriendNoteKind::GroupLeave, "Laptop", now);
        own_gl_note.group_id = Some(group.id.clone());
        own_gl_note.device = Some(other_device.clone());
        svc.handle_note_for_test("own-gleave", 0, &FriendNotes::seal(&me, &me.as_friend(), &own_gl_note).unwrap());
        assert_eq!(own_gleave.lock().unwrap().clone(), Some(group.id.clone()));

        // Edits and live_age presence gating.
        let mut fe_note = FriendNote::new(FriendNoteKind::ChatEdit, "Alice", now);
        fe_note.text = Some("corrected".into());
        fe_note.message_id = Some(msg_id.clone());
        svc.handle_note_for_test("e1", 0, &FriendNotes::seal(&alice, &me.as_friend(), &fe_note).unwrap());
        assert_eq!(friend_edit.lock().unwrap().clone(), Some((alice.public_key.clone(), msg_id.clone(), "corrected".to_string())));

        let mut oe_note = FriendNote::new(FriendNoteKind::ChatEdit, "Laptop", now);
        oe_note.code = Some(alice.public_key.clone());
        oe_note.text = Some("my correction".into());
        oe_note.message_id = Some(msg_id.clone());
        oe_note.device = Some(other_device.clone());
        svc.handle_note_for_test("e2", 0, &FriendNotes::seal(&me, &me.as_friend(), &oe_note).unwrap());
        assert_eq!(own_edit.lock().unwrap().clone(), Some((alice.public_key.clone(), msg_id, "my correction".to_string())));

        let mut ge_note = FriendNote::new(FriendNoteKind::GroupChatEdit, "Alice", now);
        ge_note.text = Some("group fix".into());
        ge_note.message_id = Some(g_msg_id.clone());
        ge_note.group_id = Some(group.id.clone());
        svc.handle_note_for_test("e3", 0, &FriendNotes::seal(&alice, &me.as_friend(), &ge_note).unwrap());
        assert_eq!(grp_edit.lock().unwrap().clone(), Some((group.id.clone(), alice.public_key.clone(), g_msg_id.clone(), "group fix".to_string())));

        let mut oge_note = FriendNote::new(FriendNoteKind::GroupChatEdit, "Laptop", now);
        oge_note.text = Some("my group fix".into());
        oge_note.message_id = Some(g_msg_id.clone());
        oge_note.group_id = Some(group.id.clone());
        oge_note.device = Some(other_device);
        svc.handle_note_for_test("e4", 0, &FriendNotes::seal(&me, &me.as_friend(), &oge_note).unwrap());
        assert_eq!(own_gedit.lock().unwrap().clone(), Some((group.id, g_msg_id, "my group fix".to_string())));

        let mut bob_stale = FriendNote::new(FriendNoteKind::ChatEdit, "Bob", before2 - 120);
        bob_stale.text = Some("old edit".into());
        bob_stale.message_id = Some(new_guid_n());
        svc.handle_note_for_test("bob-stale", 120, &FriendNotes::seal(&bob, &me.as_friend(), &bob_stale).unwrap());
        assert!(!svc.is_online(&bob_friend));

        let mut bob_live = FriendNote::new(FriendNoteKind::ChatEdit, "Bob", after2 - 5);
        bob_live.text = Some("live edit".into());
        bob_live.message_id = Some(new_guid_n());
        svc.handle_note_for_test("bob-live", 120, &FriendNotes::seal(&bob, &me.as_friend(), &bob_live).unwrap());
        assert!(svc.is_online(&bob_friend));
    }
}
