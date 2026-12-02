use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::digest;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jiff::{SignedDuration, Timestamp};
use tokio::sync::oneshot;
use url::{Host, Url};
use zeroize::Zeroizing;

use crate::diag::Diag;
use crate::security::SecurityGuards;
use crate::settings::{AppSettings, Friend, OwnInvite, PendingFriendRequest};

use super::crypto::{hex_upper, import_p256_private_pkcs8, new_guid_n};
use super::friend_invite::FriendInvite;
use super::friends::{
    FriendActivity, FriendExt, FriendIdentity, FriendNote, FriendNoteKind, FriendNotes,
    FriendProfile, InboxEndpoints, OwnDevice, OwnDevices,
};
use super::inbox::{ConnectedFn, FriendInbox, LogFn, NoteReceivedFn, TimeHandledFn};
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
pub type ReactionCallback = Arc<dyn Fn(Friend, String, Option<String>) + Send + Sync>;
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
    pub on_activity_changed: Option<Arc<dyn Fn(Friend) + Send + Sync>>,
    pub my_activity: Option<Arc<dyn Fn() -> Option<FriendActivity> + Send + Sync>>,
    pub my_trophies: Option<Arc<dyn Fn() -> Option<i32> + Send + Sync>>,
    pub on_list_changed: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_own_devices_changed: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_chat_received: Option<ChatCallback>,
    pub on_gif_received: Option<ChatCallback>,
    pub on_reaction_received: Option<ReactionCallback>,
    pub on_invite_accepted: Option<Arc<dyn Fn(Friend) + Send + Sync>>,
    pub on_late_answer: Option<Arc<dyn Fn(Friend, bool) + Send + Sync>>,
    pub on_invites_changed: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_log: Option<FriendsLogCallback>,
}

struct RuntimeState {
    me: Option<FriendIdentity>,
    loaded: bool,
    follow: Option<CancelToken>,
    follow_gen: u64,
    friend_requests: HashMap<String, oneshot::Sender<FriendRequestResult>>,
    cancelled_friend_requests: HashSet<String>,
    presence: FriendPresence,
    waves_out: WaveLimit,
    waves_in: WaveLimit,
    activities: HashMap<String, Option<FriendActivity>>,
    trophies: HashMap<String, i32>,
    profiles_out: HashMap<String, String>,
    devices: OwnDevices,
}

impl RuntimeState {
    fn new() -> Self {
        Self {
            me: None,
            loaded: false,
            follow: None,
            follow_gen: 0,
            friend_requests: HashMap::new(),
            cancelled_friend_requests: HashSet::new(),
            presence: FriendPresence::default(),
            waves_out: WaveLimit::new(),
            waves_in: WaveLimit::new(),
            activities: HashMap::new(),
            trophies: HashMap::new(),
            profiles_out: HashMap::new(),
            devices: OwnDevices::new(),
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
    rt: Mutex<RuntimeState>,
}

/// Manages our friend identity, friends list, invites/requests, presence, chat dispatch, and own devices.
#[derive(Clone)]
pub struct FriendsService {
    inner: Arc<FriendsInner>,
}

impl FriendsService {
    pub const KEY_ENTROPY: &'static [u8] = b"WinNotch friends key";
    pub const PATIENCE: Duration = Duration::from_secs(15);
    pub const SEND_PATIENCE: Duration = Duration::from_secs(40);
    pub const STREAM_PATIENCE: Duration = Duration::from_secs(60);
    pub const FRESH_SECONDS: i64 = 30;
    pub const WAITING_SECONDS: i64 = 24 * 60 * 60;
    pub const MAX_CLOCK_SKEW_SECONDS: i64 = 300;
    pub const MAX_SEEN_ENTRIES: usize = 500;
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
                    || !SecurityGuards::is_safe_public_https_uri_with_loopback(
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

            let removed = Self::remove_duplicate_friend_cards(&mut s.friends);
            if removed > 0 {
                dirty = true;
                logs.push(format!(
                    "Friends: removed {removed} duplicate or invalid saved entries"
                ));
            }

            let now = Self::now_secs();
            if Self::prune_locked(&mut s, now) {
                dirty = true;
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

    fn prune_locked(s: &mut AppSettings, now: i64) -> bool {
        let mut changed = false;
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

    /// Deduplicates old saved friend cards, keeping the latest card for each public key.
    pub fn remove_duplicate_friend_cards(friends: &mut Vec<Friend>) -> usize {
        let mut seen = HashSet::new();
        let mut removed = 0usize;
        let mut i = friends.len();
        while i > 0 {
            i -= 1;
            let keep = !friends[i].key.trim().is_empty() && seen.insert(friends[i].key.clone());
            if !keep {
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
            s.incoming_friend_requests.clear();
            s.clone()
        };
        {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.me = Some(me.clone());
            rt.loaded = true;
        }
        self.save_snapshot(&snap);
        self.restart();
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
            if friend.profile_sent.as_deref() == Some(version.as_str()) {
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
                let sent = FriendInbox::post_async(
                    &friend,
                    &text,
                    true,
                    &svc.inner.endpoints,
                    svc.inner.allow_loopback,
                    &cancel,
                )
                .await
                .is_ok();
                {
                    let mut rt = svc.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    if rt.profiles_out.get(&friend.key) == Some(&ver) {
                        rt.profiles_out.remove(&friend.key);
                    }
                }
                if sent {
                    let snap = {
                        let mut s = svc.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                        if let Some(cur) = s.friends.iter_mut().find(|f| f.key == friend.key) {
                            cur.profile_sent = Some(ver);
                            Some(s.clone())
                        } else {
                            None
                        }
                    };
                    if let Some(snap) = snap {
                        svc.save_snapshot(&snap);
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
                    || !SecurityGuards::is_safe_public_https_uri_with_loopback(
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
            s.friends_seen.clear();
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
            let friend = friend.clone();
            let mut note = FriendNote::new(FriendNoteKind::AddedYou, me.name.clone(), now);
            note.code = Some(code.clone());
            let Ok(text) = FriendNotes::seal(&me, &friend, &note) else {
                continue;
            };
            let svc = self.clone();
            tokio::spawn(async move {
                let cancel = CancelToken::new();
                if let Err(e) = FriendInbox::post_async(
                    &friend,
                    &text,
                    true,
                    &svc.inner.endpoints,
                    svc.inner.allow_loopback,
                    &cancel,
                )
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
        self.inner
            .settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .friends
            .iter()
            .find(|f| f.key == public_key)
            .cloned()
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
            Self::prune_locked(&mut s, now);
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
        if self.find(&friend.key).is_some() {
            return true;
        }
        let Ok(me) = self.ensure_me() else {
            return false;
        };
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if s.friends.iter().any(|f| f.key == friend.key) {
                return true;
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
            return true;
        }
        let mut note = FriendNote::new(
            FriendNoteKind::AddedYou,
            me.name.clone(),
            Self::now_secs(),
        );
        note.code = Some(me.friend_code());
        let Ok(sealed) = FriendNotes::seal(&me, &friend, &note) else {
            return false;
        };
        let cancel = CancelToken::new();
        match FriendInbox::post_async(
            &friend,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            &cancel,
        )
        .await
        {
            Ok(()) => true,
            Err(e) => {
                self.log(&format!("Couldn't tell the new friend: {e}"));
                false
            }
        }
    }

    pub async fn request_add_async(
        &self,
        friend: Friend,
        timeout: Duration,
        cancel: &CancelToken,
        invite: Option<&str>,
    ) -> Result<FriendRequestResult, SharingError> {
        if self.find(&friend.key).is_some() {
            let snap = {
                let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                let mut updated = None;
                if let Some(pos) = s.friends.iter().position(|f| f.key == friend.key)
                    && self.has_safe_server(&friend)
                {
                    let mut card = friend.clone();
                    if card.added_by_request_id.is_none() {
                        card.added_by_request_id = s.friends[pos].added_by_request_id.clone();
                    }
                    card.keep_profile_of(&s.friends[pos]);
                    s.friends[pos] = card;
                    updated = Some(s.clone());
                }
                updated
            };
            if let Some(snap) = snap {
                self.save_snapshot(&snap);
            }
            return Ok(FriendRequestResult::Accepted);
        }

        let me = self.ensure_me()?;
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

        let post_res = FriendInbox::post_async(
            &friend,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            cancel,
        )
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
        self.remove_friend_added_by_request(&pending.request_id);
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
        if let Err(e) = FriendInbox::post_async(
            &pending.card,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            &cancel,
        )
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
        let me = self.ensure_me()?;
        let mut note = FriendNote::new(
            FriendNoteKind::FriendResponse,
            me.name.clone(),
            Self::now_secs(),
        );
        note.request_id = Some(request_id.to_string());
        note.accepted = Some(accepted);
        let sealed = FriendNotes::seal(&me, &friend, &note)?;
        FriendInbox::post_async(
            &friend,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            cancel,
        )
        .await?;

        let not_cancelled = {
            let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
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

    fn add_or_update_friend(&self, mut card: Friend, request_id: Option<String>) {
        let (added, snap) = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(pos) = s.friends.iter().position(|f| f.key == card.key) {
                if !self.has_safe_server(&card) {
                    return;
                }
                if card.added_by_request_id.is_none() {
                    card.added_by_request_id = s.friends[pos].added_by_request_id.clone();
                }
                card.keep_profile_of(&s.friends[pos]);
                s.friends[pos] = card;
                (false, s.clone())
            } else {
                card.added_by_request_id = request_id;
                s.friends.push(card);
                (true, s.clone())
            }
        };
        self.save_snapshot(&snap);
        if added {
            if let Some(ref cb) = self.inner.callbacks.on_list_changed {
                cb();
            }
            self.sync_profiles();
        }
    }

    fn has_safe_server(&self, card: &Friend) -> bool {
        match card.server.as_deref() {
            None => true,
            Some(srv) => {
                let norm = self.inner.endpoints.normalize_server(Some(srv));
                SecurityGuards::is_safe_public_https_uri_with_loopback(
                    Some(&norm),
                    self.inner.allow_loopback,
                )
            }
        }
    }

    fn update_friend_card(&self, mut card: Friend) {
        if !self.has_safe_server(&card) {
            return;
        }
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let Some(pos) = s.friends.iter().position(|f| f.key == card.key) else {
                return;
            };
            if card.added_by_request_id.is_none() {
                card.added_by_request_id = s.friends[pos].added_by_request_id.clone();
            }
            card.keep_profile_of(&s.friends[pos]);
            s.friends[pos] = card;
            s.clone()
        };
        self.save_snapshot(&snap);
    }

    fn remove_friend_added_by_request(&self, request_id: &str) {
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            let before = s.friends.len();
            s.friends
                .retain(|f| f.added_by_request_id.as_deref() != Some(request_id));
            if s.friends.len() == before {
                return;
            }
            s.clone()
        };
        self.save_snapshot(&snap);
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
        match FriendInbox::post_async(
            friend,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            &cancel,
        )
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
        FriendInbox::post_async(
            to,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            cancel,
        )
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
        FriendInbox::post_async(
            to,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            cancel,
        )
        .await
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
        let mut note = FriendNote::new(FriendNoteKind::Chat, me.name.clone(), sent);
        note.text = Some(gif.unwrap_or(text).to_string());
        note.message_id = Some(id.to_string());
        note.gif = gif.map(str::to_string);
        let sealed = FriendNotes::seal(&me, to, &note)?;
        FriendInbox::post_async(
            to,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            cancel,
        )
        .await
    }

    pub async fn send_reaction_async(
        &self,
        to: &Friend,
        message_id: &str,
        emoji: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<(), SharingError> {
        let me = self.ensure_me()?;
        let mut note = FriendNote::new(
            FriendNoteKind::Reaction,
            me.name.clone(),
            Self::now_secs(),
        );
        note.text = emoji.map(str::to_string);
        note.message_id = Some(message_id.to_string());
        let sealed = FriendNotes::seal(&me, to, &note)?;
        FriendInbox::post_async(
            to,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            cancel,
        )
        .await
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
        FriendInbox::post_async(
            &card,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            cancel,
        )
        .await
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
            if let Err(e) = FriendInbox::post_async(
                &card,
                &sealed,
                false,
                &svc.inner.endpoints,
                svc.inner.allow_loopback,
                &cancel,
            )
            .await
            {
                svc.log(&format!("Friends: couldn't reach our own inbox: {e}"));
            }
        });
    }

    // ───────────── Lifecycle & Note Dispatch ─────────────

    pub fn restart(&self) {
        self.stop();
        let (beam, friends_server, friends_since, friends_relay_since) = {
            let s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            (
                s.beam,
                s.friends_server.clone(),
                s.friends_since,
                s.friends_relay_since,
            )
        };
        if !beam {
            return;
        }
        let Some(me) = self.me() else {
            return;
        };

        let cts = CancelToken::new();
        let my_gen = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.follow_gen += 1;
            rt.follow = Some(cts.clone());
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
            let snap = {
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
                s.clone()
            };
            svc_ntfy.save_snapshot(&snap);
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
        let cts_ntfy = cts.clone();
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

        if friends_server.is_none() {
            let svc_rel = self.clone();
            let handled_relay: TimeHandledFn = Arc::new(move |time| {
                let snap = {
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
                    s.clone()
                };
                svc_rel.save_snapshot(&snap);
            });
            let svc_conn = self.clone();
            let connected: ConnectedFn = Arc::new(move || {
                let active = {
                    let rt = svc_conn.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.follow_gen == my_gen && rt.follow.is_some()
                };
                if active {
                    svc_conn.move_to_relay();
                }
            });

            let ep_rel = self.inner.endpoints.clone();
            let topic_rel = me.topic;
            let read_token = Some(me.relay_read_token);
            let relay_since = Some(friends_relay_since.unwrap_or_else(Self::now_secs));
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
                    cts,
                )
                .await;
            });
        }

        self.sync_profiles();
        self.announce_device(true);
    }

    pub fn move_to_relay(&self) {
        let Some(me) = self.me() else {
            return;
        };
        let (snap, friends) = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if s.friends_relay || s.friends_server.is_some() {
                return;
            }
            s.friends_relay = true;
            (s.clone(), s.friends.clone())
        };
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
        self.save_snapshot(&snap);
        self.log("Friends: our inbox moved to the relay");
        self.reintroduce(&friends);
    }

    pub fn stop(&self) {
        let old = {
            let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
            rt.follow_gen += 1;
            rt.follow.take()
        };
        if let Some(c) = old {
            c.cancel();
        }
    }

    fn tell(&self, me: &FriendIdentity, to: &Friend, kind: FriendNoteKind) {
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
            if let Err(e) = FriendInbox::post_async(
                &to,
                &sealed,
                !presence,
                &svc.inner.endpoints,
                svc.inner.allow_loopback,
                &cancel,
            )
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

    fn is_timestamp_fresh(sent: i64, max_age_seconds: i64) -> bool {
        let now = Self::now_secs();
        sent >= now
            .saturating_sub(max_age_seconds)
            .saturating_sub(Self::MAX_CLOCK_SKEW_SECONDS)
            && sent <= now.saturating_add(Self::MAX_CLOCK_SKEW_SECONDS)
    }

    fn replay_key_for(note: &FriendNote, raw_text: &str) -> String {
        if let Some(ref nonce) = note.nonce {
            format!("n:{nonce}")
        } else {
            let hash = digest::digest(&digest::SHA256, raw_text.as_bytes());
            let hex = hex_upper(hash.as_ref());
            format!("h:{}", &hex[..24])
        }
    }

    fn remember_seen_locked(s: &mut AppSettings, key: &str) -> bool {
        if s.friends_seen.iter().any(|k| k == key) {
            return false;
        }
        s.friends_seen.push(key.to_string());
        if s.friends_seen.len() > Self::MAX_SEEN_ENTRIES {
            let excess = s.friends_seen.len() - Self::MAX_SEEN_ENTRIES;
            s.friends_seen.drain(0..excess);
        }
        true
    }

    pub fn handle_note_for_test(&self, id: &str, age: i64, text: &str) {
        self.handle(id, age, text);
    }

    fn handle(&self, id: &str, age: i64, text: &str) {
        let Some(me) = self.me() else {
            return;
        };
        let age = age.max(0);
        {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if !Self::remember_seen_locked(&mut s, id) {
                return;
            }
        }

        let Some((note, sender)) =
            FriendNotes::open_in(&me, text, &self.inner.endpoints, self.inner.allow_loopback)
        else {
            self.log("Friends: a note that isn't for us");
            return;
        };

        let replay_key = Self::replay_key_for(&note, text);
        let snap = {
            let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
            if !Self::remember_seen_locked(&mut s, &replay_key) {
                drop(s);
                self.log("Friends: ignored replayed note");
                return;
            }
            s.clone()
        };
        self.save_snapshot(&snap);

        if sender == me.public_key {
            self.handle_own(&me, &note, age);
            return;
        }

        let friend = self.find(&sender);
        match note.kind {
            FriendNoteKind::Files => {
                let Some(f) = friend else {
                    self.log("Friends: someone who isn't a friend wanted to send files");
                    return;
                };
                if age > Self::PATIENCE.as_secs() as i64
                    || !Self::is_timestamp_fresh(note.sent, Self::PATIENCE.as_secs() as i64)
                {
                    self.log(&format!(
                        "Friends: {} wanted to send files while Holm wasn't running",
                        f.name
                    ));
                    return;
                }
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
                if !self.has_safe_server(&card) {
                    return;
                }
                if friend.is_some() {
                    self.update_friend_card(card);
                } else if let Some(ref cb) = self.inner.callbacks.on_added_us {
                    cb(card);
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
                if !self.has_safe_server(&card) {
                    return;
                }
                let Some(request_id) = note.request_id else {
                    return;
                };
                if friend.is_some() {
                    self.update_friend_card(card.clone());
                    let svc = self.clone();
                    tokio::spawn(async move {
                        svc.reply_to_request_async(&me, &card, &request_id, true)
                            .await;
                    });
                } else {
                    let is_cancelled = {
                        let rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                        rt.cancelled_friend_requests.contains(&request_id)
                    };
                    if age > Self::PENDING_FOR || is_cancelled {
                        return;
                    }
                    let now = Self::now_secs();
                    let arrival = now.saturating_sub(age);
                    enum ReqAction {
                        AlreadyKnown,
                        AutoAccept(AppSettings),
                        Manual(AppSettings),
                    }
                    let action = {
                        let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                        let is_new = !s
                            .incoming_friend_requests
                            .iter()
                            .any(|p| p.request_id == request_id && p.card.key == sender);
                        if !is_new {
                            ReqAction::AlreadyKnown
                        } else {
                            s.incoming_friend_requests.push(PendingFriendRequest {
                                request_id: request_id.clone(),
                                card: card.clone(),
                                sent: arrival,
                                by_invite: false,
                            });
                            let matched_idx = note.invite.as_deref().and_then(|proof| {
                                s.friend_invites.iter().position(|i| {
                                    i.proof == proof
                                        && arrival <= i.expires.saturating_add(300)
                                        && note.sent <= i.expires.saturating_add(300)
                                        && note.sent.abs_diff(arrival) <= 600
                                })
                            });
                            if let Some(idx) = matched_idx {
                                s.friend_invites.remove(idx);
                                ReqAction::AutoAccept(s.clone())
                            } else {
                                ReqAction::Manual(s.clone())
                            }
                        }
                    };
                    match action {
                        ReqAction::AlreadyKnown => {}
                        ReqAction::AutoAccept(snap) => {
                            self.save_snapshot(&snap);
                            if let Some(ref cb) = self.inner.callbacks.on_invites_changed {
                                cb();
                            }
                            let svc = self.clone();
                            tokio::spawn(async move {
                                svc.accept_invite_async(card, request_id).await;
                            });
                        }
                        ReqAction::Manual(snap) => {
                            self.save_snapshot(&snap);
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
                {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.cancelled_friend_requests.insert(cancelled_id.clone());
                }
                self.forget_incoming(&sender, &cancelled_id);
                self.remove_friend_added_by_request(&cancelled_id);
                if let Some(ref cb) = self.inner.callbacks.on_friend_request_cancelled {
                    cb(card, cancelled_id);
                }
            }
            FriendNoteKind::RemovedYou => {
                if let Some(f) = friend {
                    let snap = {
                        let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                        s.friends.retain(|x| x.key != f.key);
                        s.clone()
                    };
                    self.save_snapshot(&snap);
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
                if age > Self::FRESH_SECONDS || !Self::is_timestamp_fresh(note.sent, Self::FRESH_SECONDS) {
                    return;
                }
                self.took(&f, note.activity, note.trophies);
                self.saw_online(&f);
                let should_answer = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.presence.should_answer(&f.key, Timestamp::now())
                };
                if should_answer {
                    self.tell(&me, &f, FriendNoteKind::Here);
                }
            }
            FriendNoteKind::Here => {
                let Some(f) = friend else { return };
                if age > Self::FRESH_SECONDS || !Self::is_timestamp_fresh(note.sent, Self::FRESH_SECONDS) {
                    return;
                }
                self.took(&f, note.activity, note.trophies);
                self.saw_online(&f);
            }
            FriendNoteKind::Waiting => {
                let Some(f) = friend else { return };
                if age > Self::WAITING_SECONDS
                    || !Self::is_timestamp_fresh(note.sent, Self::WAITING_SECONDS)
                {
                    return;
                }
                if age <= Self::FRESH_SECONDS {
                    self.saw_online(&f);
                }
                let should_answer = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.presence.should_answer(&f.key, Timestamp::now())
                };
                if should_answer {
                    self.tell(&me, &f, FriendNoteKind::Here);
                }
            }
            FriendNoteKind::Wave => {
                let Some(f) = friend else { return };
                if age > WaveLimit::FRESH_SECONDS
                    || !Self::is_timestamp_fresh(note.sent, WaveLimit::FRESH_SECONDS)
                {
                    return;
                }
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
                if age > Self::STREAM_PATIENCE.as_secs() as i64
                    || !Self::is_timestamp_fresh(note.sent, Self::STREAM_PATIENCE.as_secs() as i64)
                {
                    return;
                }
                self.saw_online(&f);
                if let (Some(cb), Some(sec)) =
                    (&self.inner.callbacks.on_stream_offered, note.secret)
                {
                    cb(f, sec);
                }
            }
            FriendNoteKind::Chat => {
                let Some(f) = friend else {
                    self.log("Friends: a chat message from someone who isn't a friend");
                    return;
                };
                if age <= Self::FRESH_SECONDS {
                    self.saw_online(&f);
                }
                let Some(msg_id) = note.message_id else {
                    return;
                };
                if let Some(gif) = note.gif {
                    if let Some(ref cb) = self.inner.callbacks.on_gif_received {
                        cb(f, msg_id, gif, note.sent);
                    }
                } else if let Some(text) = note.text
                    && let Some(ref cb) = self.inner.callbacks.on_chat_received
                {
                    cb(f, msg_id, text, note.sent);
                }
            }
            FriendNoteKind::Reaction => {
                let Some(f) = friend else { return };
                if age <= Self::FRESH_SECONDS {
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
                let (updated, snap) = {
                    let mut s = self.inner.settings.lock().unwrap_or_else(|p| p.into_inner());
                    if let Some(cur) = s.friends.iter_mut().find(|x| x.key == f.key) {
                        cur.take_profile(&profile);
                        (cur.clone(), s.clone())
                    } else {
                        return;
                    }
                };
                self.save_snapshot(&snap);
                if let Some(ref cb) = self.inner.callbacks.on_profile_received {
                    cb(updated);
                }
                self.sync_profiles();
            }
            FriendNoteKind::Device => {}
        }
    }

    fn handle_own(&self, me: &FriendIdentity, note: &FriendNote, age: i64) {
        let Some(ref id) = note.device else {
            return;
        };
        if id == &self.device_id() {
            return;
        }
        match note.kind {
            FriendNoteKind::Device => {
                if age > Self::FRESH_SECONDS
                    || !Self::is_timestamp_fresh(note.sent, Self::FRESH_SECONDS)
                {
                    return;
                }
                let changed = {
                    let mut rt = self.inner.rt.lock().unwrap_or_else(|p| p.into_inner());
                    rt.devices.saw(id, &note.from, Timestamp::now())
                };
                if changed && let Some(ref cb) = self.inner.callbacks.on_own_devices_changed {
                    cb();
                }
                if note.query == Some(true) {
                    self.announce_device(false);
                }
            }
            FriendNoteKind::Files => {
                if note.for_device.as_deref() != Some(self.device_id().as_str()) {
                    return;
                }
                if age > Self::PATIENCE.as_secs() as i64
                    || !Self::is_timestamp_fresh(note.sent, Self::PATIENCE.as_secs() as i64)
                {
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
        if let Err(e) = FriendInbox::post_async(
            card,
            &sealed,
            true,
            &self.inner.endpoints,
            self.inner.allow_loopback,
            &cancel,
        )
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
        FriendInbox::post_async(&alice_card, &sealed_chat, true, &ep, true, &cancel)
            .await
            .unwrap();
        until(|| chats.lock().unwrap().len() == 1).await;

        FriendInbox::post_async(&alice_card, &sealed_chat, true, &ep, true, &cancel)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(chats.lock().unwrap().len(), 1);

        // Verify friends_seen caps at 500 FIFO
        for i in 0..600 {
            alice.handle_note_for_test(&format!("ev-{i}"), 0, "not-wnf1");
        }
        {
            let s = alice_settings.lock().unwrap();
            assert_eq!(s.friends_seen.len(), FriendsService::MAX_SEEN_ENTRIES);
            assert_eq!(s.friends_seen.last().map(String::as_str), Some("ev-599"));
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

        let noah = FriendIdentity::create_in("Noah", None, ep.clone()).unwrap();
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
        assert_eq!(manual_req.lock().unwrap().len(), 2);
        assert_eq!(manual_req.lock().unwrap()[0].key, bob.public_key);
        assert_eq!(manual_req.lock().unwrap()[1].key, carol.public_key);
        assert!(!alice.invites().is_empty());
    }
}
