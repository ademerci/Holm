use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::digest;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep_until};
use url::{Host, Url};
use zeroize::{Zeroize, Zeroizing};

use super::firebase::{
    AccountError, FirebaseClient, FirebaseDocument, FirebaseProject, FirebaseSession, uri_escape,
};
use super::keys::AccountKeys;
use super::sync::{
    AccountJson, AchievementsPayload, AchievementsSync, FriendsPayload, FriendsSync,
    IdentityPayload, IdentityStep, IdentitySync, ProfilePayload, ProfileSync, SettingsPayload,
    SettingsSync, SyncSections, SyncState, raw_text,
};
use super::vault::AccountVault;
use crate::diag::Diag;
use crate::security::SecurityGuards;
use crate::settings::AppSettings;
use crate::sharing::crypto::hex_upper;
use crate::sharing::{CancelToken, ExportedIdentity, FriendsService, IdentitySeal};
use crate::tools::achievements::AchievementBook;

/// Persistent local account state kept in `<folder>/account.json` (`0600`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AccountFile {
    pub email: Option<String>,
    pub uid: Option<String>,
    /// Standard base64 of `IdentitySeal::protect(refresh_token, b"Holm account")`.
    pub refresh_token: Option<String>,
    /// Standard base64 of `IdentitySeal::protect(data_key, b"Holm account")`.
    pub data_key: Option<String>,
    /// Unix seconds of the last successful sync.
    pub last_sync: Option<i64>,
    pub state: SyncState,
}

impl AccountFile {
    pub fn load(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        SecurityGuards::set_private_permissions(path);
        match fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|txt| {
                serde_json::from_str::<Option<Self>>(&txt).map_err(|e| e.to_string())
            }) {
            Ok(Some(file)) => file,
            Ok(None) => Self::default(),
            Err(msg) => {
                Diag::log(&format!("Account file unreadable, signed out: {msg}"));
                Self::default()
            }
        }
    }

    pub fn save(&self, folder: &Path, path: &Path) {
        if AppSettings::is_read_only() || self.uid.is_none() {
            return;
        }
        let json = match serde_json::to_string(self) {
            Ok(j) => j,
            Err(e) => {
                Diag::log(&format!("Couldn't serialize the account: {e}"));
                return;
            }
        };
        if let Err(e) = SecurityGuards::ensure_private_directory(folder) {
            Diag::log(&format!("Couldn't save the account: {e}"));
            return;
        }
        if let Err(e) = SecurityGuards::write_private_text(path, &json) {
            Diag::log(&format!("Couldn't save the account: {e}"));
        }
    }
}

pub type AccountCallback = Arc<dyn Fn() + Send + Sync>;
pub type ApplyingSettingsCallback = Arc<dyn Fn(&mut dyn FnMut()) + Send + Sync>;

#[derive(Default, Clone)]
pub struct AccountCallbacks {
    pub on_changed: Option<AccountCallback>,
    pub on_identity_question: Option<AccountCallback>,
    pub on_profile_applied: Option<AccountCallback>,
    pub applying_settings: Option<ApplyingSettingsCallback>,
}

struct AccountState {
    file: AccountFile,
    session: Option<FirebaseSession>,
    data_key: Option<Zeroizing<[u8; 32]>>,
    syncing: bool,
    problem: Option<String>,
    identity_choice: Option<bool>,
    identity_asked: bool,
    synced_fingerprint: Option<String>,
    rounds: usize,
    started: bool,
    beginning: bool,
    loop_cancel: Option<CancelToken>,
    debounce_notify: Arc<Notify>,
}

#[derive(Clone, Copy)]
struct Timings {
    debounce: Duration,
    pull_every: Duration,
    initial_pull: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            debounce: AccountService::DEBOUNCE,
            pull_every: AccountService::PULL_EVERY,
            initial_pull: AccountService::INITIAL_PULL_DELAY,
        }
    }
}

struct AccountInner {
    settings: Arc<Mutex<AppSettings>>,
    achievements: Arc<Mutex<AchievementBook>>,
    friends: FriendsService,
    seal: Arc<dyn IdentitySeal>,
    firebase: FirebaseClient,
    folder: PathBuf,
    path: PathBuf,
    callbacks: AccountCallbacks,
    timings: Timings,
    sync_gate: tokio::sync::Mutex<()>,
    state_mu: Mutex<AccountState>,
    applying: AtomicBool,
    disposed: AtomicBool,
}

impl Drop for AccountInner {
    fn drop(&mut self) {
        self.disposed.store(true, Ordering::Release);
        let mut st = self.state_mu.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(cancel) = st.loop_cancel.take() {
            cancel.cancel();
        }
        st.data_key.take();
    }
}

struct ApplyingGuard<'a>(&'a AtomicBool);
impl Drop for ApplyingGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct SyncingGuard<'a> {
    service: &'a AccountService,
    active: bool,
}

impl<'a> SyncingGuard<'a> {
    fn new(service: &'a AccountService) -> Self {
        Self {
            service,
            active: true,
        }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for SyncingGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            {
                let mut st = self
                    .service
                    .inner
                    .state_mu
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                st.syncing = false;
            }
            self.service.emit_changed();
        }
    }
}

enum SyncFail {
    AuthFatal(String),
    Account(String),
    Crypto,
}

struct RemoteSections {
    identity: Option<IdentityPayload>,
    friends: Option<FriendsPayload>,
    profile: Option<ProfilePayload>,
    settings: Option<SettingsPayload>,
    achievements: Option<AchievementsPayload>,
}

/// The Holm account on this PC: signing up, in and out, deleting it, and syncing
/// settings, profile, achievements, friends, and the friends identity across PCs.
#[derive(Clone)]
pub struct AccountService {
    inner: Arc<AccountInner>,
}

impl AccountService {
    pub const ENTROPY: &'static [u8] = b"Holm account";
    pub const DEBOUNCE: Duration = Duration::from_secs(8);
    pub const PULL_EVERY: Duration = Duration::from_secs(3600);
    pub const INITIAL_PULL_DELAY: Duration = Duration::from_secs(5);

    pub fn new(
        settings: Arc<Mutex<AppSettings>>,
        achievements: Arc<Mutex<AchievementBook>>,
        friends: FriendsService,
        seal: Arc<dyn IdentitySeal>,
        folder: PathBuf,
        callbacks: AccountCallbacks,
        firebase: Option<FirebaseClient>,
    ) -> Result<Self, AccountError> {
        Self::new_with_timings(
            settings,
            achievements,
            friends,
            seal,
            folder,
            callbacks,
            firebase,
            Timings::default(),
        )
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_with_timings_for_test(
        settings: Arc<Mutex<AppSettings>>,
        achievements: Arc<Mutex<AchievementBook>>,
        friends: FriendsService,
        seal: Arc<dyn IdentitySeal>,
        folder: PathBuf,
        callbacks: AccountCallbacks,
        firebase: Option<FirebaseClient>,
        debounce: Duration,
        initial_pull: Duration,
        pull_every: Duration,
    ) -> Result<Self, AccountError> {
        Self::new_with_timings(
            settings,
            achievements,
            friends,
            seal,
            folder,
            callbacks,
            firebase,
            Timings {
                debounce,
                pull_every,
                initial_pull,
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new_with_timings(
        settings: Arc<Mutex<AppSettings>>,
        achievements: Arc<Mutex<AchievementBook>>,
        friends: FriendsService,
        seal: Arc<dyn IdentitySeal>,
        folder: PathBuf,
        callbacks: AccountCallbacks,
        firebase: Option<FirebaseClient>,
        timings: Timings,
    ) -> Result<Self, AccountError> {
        let firebase = match firebase {
            Some(client) => client,
            None => FirebaseClient::new(FirebaseProject::API_KEY, FirebaseProject::PROJECT_ID)?,
        };
        let path = folder.join("account.json");
        let file = AccountFile::load(&path);

        let inner = Arc::new(AccountInner {
            settings,
            achievements,
            friends,
            seal,
            firebase,
            folder,
            path,
            callbacks,
            timings,
            sync_gate: tokio::sync::Mutex::new(()),
            state_mu: Mutex::new(AccountState {
                file,
                session: None,
                data_key: None,
                syncing: false,
                problem: None,
                identity_choice: None,
                identity_asked: false,
                synced_fingerprint: None,
                rounds: 0,
                started: false,
                beginning: false,
                loop_cancel: None,
                debounce_notify: Arc::new(Notify::new()),
            }),
            applying: AtomicBool::new(false),
            disposed: AtomicBool::new(false),
        });

        let svc = Self { inner };

        let weak_settings = Arc::downgrade(&svc.inner);
        AppSettings::on_saved_in(svc.inner.folder.clone(), move || {
            if let Some(inner) = weak_settings.upgrade() {
                (AccountService { inner }).on_local_change();
            }
        });

        let weak_ach = Arc::downgrade(&svc.inner);
        {
            let mut book = svc.inner.achievements.lock().unwrap_or_else(|p| p.into_inner());
            book.on_changed(move || {
                if let Some(inner) = weak_ach.upgrade() {
                    (AccountService { inner }).on_local_change();
                }
            });
        }

        Ok(svc)
    }

    pub fn available() -> bool {
        FirebaseProject::is_configured()
    }

    pub fn signed_in(&self) -> bool {
        self.inner
            .state_mu
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .file
            .uid
            .is_some()
    }

    pub fn email(&self) -> Option<String> {
        self.inner
            .state_mu
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .file
            .email
            .clone()
    }

    pub fn syncing(&self) -> bool {
        self.inner
            .state_mu
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .syncing
    }

    pub fn last_sync(&self) -> Option<i64> {
        self.inner
            .state_mu
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .file
            .last_sync
            .filter(|&t| t > 0)
    }

    pub fn problem(&self) -> Option<String> {
        self.inner
            .state_mu
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .problem
            .clone()
    }

    pub fn rounds(&self) -> usize {
        self.inner
            .state_mu
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .rounds
    }

    /// Starts periodic and debounced background syncing if signed in.
    pub fn start(&self) {
        self.start_loop(true);
    }

    fn start_loop(&self, with_periodic_pull: bool) {
        if !self.signed_in()
            || !Self::available()
            || self.inner.disposed.load(Ordering::Acquire)
        {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };

        let cancel = CancelToken::new();
        let notify = {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if with_periodic_pull {
                st.beginning = false;
                st.started = true;
            }
            if let Some(old) = st.loop_cancel.take() {
                old.cancel();
            }
            let notify = Arc::new(Notify::new());
            st.debounce_notify = Arc::clone(&notify);
            st.loop_cancel = Some(cancel.clone());
            notify
        };

        let svc = self.clone();
        let timings = self.inner.timings;
        handle.spawn(async move {
            let mut next_pull = with_periodic_pull.then(|| Instant::now() + timings.initial_pull);
            let mut debounce_deadline: Option<Instant> = None;

            loop {
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = notify.notified() => {
                        debounce_deadline = Some(Instant::now() + timings.debounce);
                    }
                    _ = async {
                        match next_pull {
                            Some(dl) => sleep_until(dl).await,
                            None => std::future::pending::<()>().await,
                        }
                    } => {
                        next_pull = Some(Instant::now() + timings.pull_every);
                        svc.sync_quietly_async().await;
                    }
                    _ = async {
                        match debounce_deadline {
                            Some(dl) => sleep_until(dl).await,
                            None => std::future::pending::<()>().await,
                        }
                    } => {
                        debounce_deadline = None;
                        svc.sync_quietly_async().await;
                    }
                }
            }
        });
    }

    pub fn stop(&self) {
        let old = {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.started = false;
            st.debounce_notify = Arc::new(Notify::new());
            st.loop_cancel.take()
        };
        if let Some(cancel) = old {
            cancel.cancel();
        }
    }

    pub fn dispose(&self) {
        self.inner.disposed.store(true, Ordering::Release);
        self.stop();
        let mut st = self
            .inner
            .state_mu
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        st.data_key.take();
        st.session = None;
    }

    pub fn on_local_change(&self) {
        if self.inner.applying.load(Ordering::Acquire)
            || !self.signed_in()
            || AppSettings::is_read_only()
            || self.inner.disposed.load(Ordering::Acquire)
        {
            return;
        }
        {
            let st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if st.beginning || (!st.started && st.synced_fingerprint.is_none()) {
                return;
            }
        }
        if let Some(fp) = self.local_fingerprint_try() {
            let synced = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .synced_fingerprint
                .clone();
            if synced.as_deref() == Some(fp.as_str()) {
                return;
            }
        }
        // Ensure a debounce listener exists even if Start() has not been called yet.
        let needs_loop = self
            .inner
            .state_mu
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .loop_cancel
            .is_none();
        if needs_loop {
            self.start_loop(false);
        }
        let notify = {
            let st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if st.loop_cancel.is_some() {
                Some(Arc::clone(&st.debounce_notify))
            } else {
                None
            }
        };
        if let Some(notify) = notify {
            notify.notify_one();
        }
    }

    fn local_fingerprint_try(&self) -> Option<String> {
        let s = self.inner.settings.try_lock().ok()?.clone();
        let ach = self.inner.achievements.try_lock().ok()?.export_data();
        Some(Self::compute_fingerprint(&s, &ach))
    }

    fn local_fingerprint_blocking(&self) -> String {
        let s = self
            .inner
            .settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let ach = self
            .inner
            .achievements
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .export_data();
        Self::compute_fingerprint(&s, &ach)
    }

    fn compute_fingerprint(s: &AppSettings, ach: &AchievementsPayload) -> String {
        let mut text = String::new();
        for (name, value) in SettingsSync::capture(s) {
            text.push_str(&name);
            text.push('=');
            text.push_str(&raw_text(&value));
            text.push('\n');
        }
        let profile = ProfileSync::capture(s);
        text.push_str(profile.name.as_deref().unwrap_or(""));
        text.push('\n');
        text.push_str(profile.status.as_deref().unwrap_or(""));
        text.push('\n');
        text.push_str(profile.color.as_deref().unwrap_or(""));
        text.push('\n');
        text.push_str(profile.picture.as_deref().unwrap_or(""));
        text.push('\n');
        for f in &s.friends {
            text.push_str(&f.key);
            text.push('|');
            text.push_str(&f.name);
            text.push('|');
            text.push_str(f.status.as_deref().unwrap_or(""));
            text.push('|');
            text.push_str(f.color.as_deref().unwrap_or(""));
            text.push('|');
            text.push_str(f.picture.as_deref().unwrap_or(""));
            text.push('\n');
        }
        text.push_str(s.friends_topic.as_deref().unwrap_or(""));
        text.push('|');
        text.push_str(s.friends_key.as_deref().unwrap_or(""));
        text.push('\n');
        if let Ok(bytes) = AccountJson::to_bytes(ach)
            && let Ok(ach_str) = std::str::from_utf8(&bytes)
        {
            text.push_str(ach_str);
        }
        let hash = digest::digest(&digest::SHA256, text.as_bytes());
        hex_upper(hash.as_ref())
    }

    // ───────────── Signing up, in, out ─────────────

    pub async fn sign_up_async(&self, email: &str, password: &str) -> Result<(), AccountError> {
        let norm_email = AccountKeys::normalize_email(email);
        let email_bg = norm_email.clone();
        let mut pw_bg = Zeroizing::new(password.to_string());
        let keys = tokio::task::spawn_blocking(move || {
            let k = AccountKeys::derive(&email_bg, &pw_bg);
            pw_bg.zeroize();
            k
        })
        .await
        .map_err(|e| AccountError::new(format!("Key derivation failed: {e}"), None))?;

        let session = self
            .inner
            .firebase
            .sign_up(&norm_email, keys.sign_in_secret())
            .await?;
        let data_key = AccountVault::new_data_key();
        let wrapped = AccountVault::wrap_data_key(&keys, &session.uid, &*data_key)
            .map_err(|_| AccountError::new("Couldn't wrap the account's data key.", None))?;
        let mut fields = BTreeMap::new();
        fields.insert("vault".to_string(), wrapped);
        self.inner
            .firebase
            .put_doc(&user_path(&session.uid), &fields, None, &session.id_token)
            .await?;

        self.begin_async(session, data_key).await
    }

    pub async fn sign_in_async(&self, email: &str, password: &str) -> Result<(), AccountError> {
        let norm_email = AccountKeys::normalize_email(email);
        let email_bg = norm_email.clone();
        let mut pw_bg = Zeroizing::new(password.to_string());
        let keys = tokio::task::spawn_blocking(move || {
            let k = AccountKeys::derive(&email_bg, &pw_bg);
            pw_bg.zeroize();
            k
        })
        .await
        .map_err(|e| AccountError::new(format!("Key derivation failed: {e}"), None))?;

        let session = self
            .inner
            .firebase
            .sign_in(&norm_email, keys.sign_in_secret())
            .await?;
        let user = self
            .inner
            .firebase
            .get_doc(&user_path(&session.uid), &session.id_token)
            .await?;

        let data_key = if let Some(wrapped) = user.as_ref().and_then(|u| u.fields.get("vault")) {
            AccountVault::unwrap_data_key(&keys, &session.uid, wrapped).map_err(|_| {
                AccountError::new(
                    "The account's data can't be opened with this password.",
                    Some("VAULT".to_string()),
                )
            })?
        } else {
            // Signed up, but the key never reached the account (missing-vault recovery).
            let key = AccountVault::new_data_key();
            let wrapped = AccountVault::wrap_data_key(&keys, &session.uid, &*key)
                .map_err(|_| AccountError::new("Couldn't wrap the account's data key.", None))?;
            let mut fields = BTreeMap::new();
            fields.insert("vault".to_string(), wrapped);
            let update_time = user.as_ref().map(|u| u.update_time.as_str());
            self.inner
                .firebase
                .put_doc(
                    &user_path(&session.uid),
                    &fields,
                    update_time,
                    &session.id_token,
                )
                .await?;
            key
        };

        self.begin_async(session, data_key).await
    }

    async fn begin_async(
        &self,
        session: FirebaseSession,
        data_key: Zeroizing<[u8; 32]>,
    ) -> Result<(), AccountError> {
        struct BeginningGuard<'a>(&'a AccountService);
        impl Drop for BeginningGuard<'_> {
            fn drop(&mut self) {
                let mut st = self
                    .0
                    .inner
                    .state_mu
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                st.beginning = false;
            }
        }

        let protected_rt = self.protect_to_b64(session.refresh_token.as_bytes())?;
        let protected_dk = self.protect_to_b64(&*data_key)?;

        {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.started = false;
            st.beginning = true;
            st.debounce_notify = Arc::new(Notify::new());
            if let Some(old) = st.loop_cancel.take() {
                old.cancel();
            }
            st.session = Some(session.clone());
            st.data_key = Some(data_key);
            st.identity_choice = None;
            st.identity_asked = false;
            st.synced_fingerprint = None;
            st.file = AccountFile {
                email: Some(session.email),
                uid: Some(session.uid),
                refresh_token: Some(protected_rt),
                data_key: Some(protected_dk),
                last_sync: None,
                state: SyncState::default(),
            };
            st.file.save(&self.inner.folder, &self.inner.path);
            st.problem = None;
        }
        let _beginning_guard = BeginningGuard(self);
        self.emit_changed();
        Diag::log("Account: signed in");
        self.sync_async().await;
        self.start();
        Ok(())
    }

    /// Signs this PC out. Its data stays here; the account's stays in the account.
    pub fn sign_out(&self) {
        self.stop();
        {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.session = None;
            st.data_key.take();
            st.file = AccountFile::default();
            st.identity_choice = None;
            st.identity_asked = false;
            st.synced_fingerprint = None;
            st.problem = None;
        }
        if let Err(e) = fs::remove_file(&self.inner.path)
            && e.kind() != ErrorKind::NotFound
        {
            Diag::error(&format!("Couldn't remove account.json: {e}"));
        }
        self.emit_changed();
        Diag::log("Account: signed out");
    }

    /// Deletes the account and everything in it. This PC keeps its own data and is signed out.
    pub async fn delete_async(&self) -> Result<(), AccountError> {
        {
            let _gate = self.inner.sync_gate.lock().await;
            let session = self
                .session_async()
                .await
                .map_err(|fail| match fail {
                    SyncFail::AuthFatal(m) | SyncFail::Account(m) => {
                        AccountError::new(m, Some("INVALID_REFRESH_TOKEN".to_string()))
                    }
                    SyncFail::Crypto => AccountError::new(
                        "The account's data couldn't be opened. Sign out and in again.",
                        None,
                    ),
                })?;
            for section in SyncSections::ALL {
                self.inner
                    .firebase
                    .delete_doc(&section_path(&session.uid, section), &session.id_token)
                    .await?;
            }
            self.inner
                .firebase
                .delete_doc(&user_path(&session.uid), &session.id_token)
                .await?;
            self.inner
                .firebase
                .delete_account(&session.id_token)
                .await?;
        }
        self.sign_out();
        Diag::log("Account: deleted");
        Ok(())
    }

    pub async fn choose_identity_async(&self, use_accounts: bool) {
        {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.identity_choice = Some(use_accounts);
            st.identity_asked = false;
        }
        self.sync_async().await;
    }

    // ───────────── Sync ─────────────

    async fn sync_quietly_async(&self) {
        self.sync_async().await;
    }

    pub async fn sync_async(&self) {
        if !self.signed_in()
            || !Self::available()
            || self.inner.disposed.load(Ordering::Acquire)
        {
            return;
        }
        let _gate = self.inner.sync_gate.lock().await;
        if !self.signed_in() || self.inner.disposed.load(Ordering::Acquire) {
            return;
        }

        {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.syncing = true;
        }
        let mut syncing_guard = SyncingGuard::new(self);
        self.emit_changed();

        let mut problem: Option<String> = None;
        for _attempt in 0..4 {
            match self.sync_once_async().await {
                Ok(true) => {
                    problem = None;
                    break;
                }
                Ok(false) => continue,
                Err(SyncFail::AuthFatal(msg)) => {
                    problem = Some(msg);
                    self.sign_out();
                    break;
                }
                Err(SyncFail::Account(msg)) => {
                    problem = Some(msg);
                    break;
                }
                Err(SyncFail::Crypto) => {
                    problem = Some(
                        "The account's data couldn't be opened. Sign out and in again.".to_string(),
                    );
                    break;
                }
            }
        }

        syncing_guard.disarm();
        {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.syncing = false;
            st.problem = problem.clone();
            if problem.is_none() && st.file.uid.is_some() {
                st.file.last_sync = Some(Timestamp::now().as_second());
                st.file.save(&self.inner.folder, &self.inner.path);
            }
        }
        self.emit_changed();
        if let Some(ref p) = problem {
            Diag::log(&format!("Account sync: {p}"));
        }
    }

    async fn sync_once_async(&self) -> Result<bool, SyncFail> {
        let session = self.session_async().await?;
        let data_key = self.data_key()?;
        let uid = session.uid.clone();

        let p_id = section_path(&uid, SyncSections::IDENTITY);
        let p_fr = section_path(&uid, SyncSections::FRIENDS);
        let p_pr = section_path(&uid, SyncSections::PROFILE);
        let p_se = section_path(&uid, SyncSections::SETTINGS);
        let p_ac = section_path(&uid, SyncSections::ACHIEVEMENTS);

        let (r_id, r_fr, r_pr, r_se, r_ac) = tokio::join!(
            self.inner.firebase.get_doc(&p_id, &session.id_token),
            self.inner.firebase.get_doc(&p_fr, &session.id_token),
            self.inner.firebase.get_doc(&p_pr, &session.id_token),
            self.inner.firebase.get_doc(&p_se, &session.id_token),
            self.inner.firebase.get_doc(&p_ac, &session.id_token),
        );

        let d_id = r_id.map_err(map_account_err)?;
        let d_fr = r_fr.map_err(map_account_err)?;
        let d_pr = r_pr.map_err(map_account_err)?;
        let d_se = r_se.map_err(map_account_err)?;
        let d_ac = r_ac.map_err(map_account_err)?;

        let remote = RemoteSections {
            identity: open_doc::<IdentityPayload>(&data_key, &uid, SyncSections::IDENTITY, d_id.as_ref())?,
            friends: open_doc::<FriendsPayload>(&data_key, &uid, SyncSections::FRIENDS, d_fr.as_ref())?,
            profile: open_doc::<ProfilePayload>(&data_key, &uid, SyncSections::PROFILE, d_pr.as_ref())?,
            settings: open_doc::<SettingsPayload>(&data_key, &uid, SyncSections::SETTINGS, d_se.as_ref())?,
            achievements: open_doc::<AchievementsPayload>(&data_key, &uid, SyncSections::ACHIEVEMENTS, d_ac.as_ref())?,
        };

        let now_ms = Timestamp::now().as_millisecond();
        let (writes, ask) = self.merge(&remote, now_ms)?;

        if ask {
            let should_ask = {
                let mut st = self
                    .inner
                    .state_mu
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                if !st.identity_asked {
                    st.identity_asked = true;
                    true
                } else {
                    false
                }
            };
            if should_ask && let Some(ref cb) = self.inner.callbacks.on_identity_question {
                cb();
            }
        }

        let docs_by_section = [
            (SyncSections::IDENTITY, d_id.as_ref()),
            (SyncSections::FRIENDS, d_fr.as_ref()),
            (SyncSections::PROFILE, d_pr.as_ref()),
            (SyncSections::SETTINGS, d_se.as_ref()),
            (SyncSections::ACHIEVEMENTS, d_ac.as_ref()),
        ];

        for (section, plain) in &writes {
            let same_uid = {
                let st = self
                    .inner
                    .state_mu
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                st.session.as_ref().is_some_and(|s| s.uid == uid)
            };
            if !same_uid {
                return Ok(true); // signed out meanwhile: write nothing more
            }
            let sealed = AccountVault::seal_section(&data_key, &uid, section, plain)
                .map_err(|_| SyncFail::Crypto)?;
            let mut fields = BTreeMap::new();
            fields.insert("data".to_string(), sealed);
            let update_time = docs_by_section
                .iter()
                .find(|(s, _)| s == section)
                .and_then(|(_, d)| d.map(|doc| doc.update_time.as_str()));
            let ok = self
                .inner
                .firebase
                .put_doc(
                    &section_path(&uid, section),
                    &fields,
                    update_time,
                    &session.id_token,
                )
                .await
                .map_err(map_account_err)?;
            if !ok {
                return Ok(false);
            }
        }

        let fp = self.local_fingerprint_blocking();
        {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.file.save(&self.inner.folder, &self.inner.path);
            st.synced_fingerprint = Some(fp);
            st.rounds += 1;
        }
        Diag::log(&format!("Account: synced ({} sections sent)", writes.len()));
        Ok(true)
    }

    fn merge(
        &self,
        remote: &RemoteSections,
        now_ms: i64,
    ) -> Result<(BTreeMap<&'static str, Vec<u8>>, bool), SyncFail> {
        let mut writes: BTreeMap<&'static str, Vec<u8>> = BTreeMap::new();
        let _applying_guard = ApplyingGuard(&self.inner.applying);
        self.inner.applying.store(true, Ordering::Release);

        let (mut state, mut identity_choice) = {
            let st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            (st.file.state.clone(), st.identity_choice)
        };

        // 1. Identity first (before friends).
        let mut ask_identity = false;
        let mine_exported = self.inner.friends.export_identity();
        let mut mine_payload = mine_exported.as_ref().map(|m| IdentityPayload {
            topic: m.topic.clone(),
            server: m.server.clone(),
            key: m.key.clone(),
            stamp: 0,
        });
        let my_print = mine_payload
            .as_ref()
            .map(IdentityPayload::fingerprint)
            .transpose()
            .map_err(|_| SyncFail::Crypto)?;
        let their_print = remote
            .identity
            .as_ref()
            .map(IdentityPayload::fingerprint)
            .transpose()
            .map_err(|_| SyncFail::Crypto)?;

        let current_friends_for_id = self.inner.friends.friends();
        let mut step = IdentitySync::decide(
            my_print.as_deref(),
            current_friends_for_id.len(),
            their_print.as_deref(),
            &state,
            identity_choice,
        );
        if step == IdentityStep::Nothing
            && my_print.is_some()
            && my_print == their_print
            && is_loopback_server(remote.identity.as_ref().and_then(|r| r.server.as_deref()))
            && !is_loopback_server(mine_exported.as_ref().and_then(|m| m.server.as_deref()))
        {
            step = IdentityStep::Upload;
        }

        match step {
            IdentityStep::Ask => {
                ask_identity = true;
            }
            IdentityStep::Upload => {
                if let Some(ref mut mp) = mine_payload {
                    mp.stamp = now_ms;
                    if let Ok(bytes) = AccountJson::to_bytes(mp) {
                        writes.insert(SyncSections::IDENTITY, bytes);
                    }
                    state.identity_fingerprint = my_print.clone();
                    state.identity_stamp = now_ms;
                    identity_choice = None;
                }
            }
            IdentityStep::Adopt => {
                if let Some(ref rem_id) = remote.identity {
                    let remote_keys: HashSet<&str> = remote
                        .friends
                        .as_ref()
                        .map(|f| f.friends.iter().map(|rf| rf.key.as_str()).collect())
                        .unwrap_or_default();
                    let only_here: Vec<_> =
                        if state.identity_fingerprint.is_none() && my_print.is_some() {
                            current_friends_for_id
                                .iter()
                                .filter(|f| !remote_keys.contains(f.key.as_str()))
                                .cloned()
                                .collect()
                        } else {
                            Vec::new()
                        };
                    let exported = ExportedIdentity {
                        topic: rem_id.topic.clone(),
                        server: rem_id.server.clone(),
                        key: rem_id.key.clone(),
                    };
                    self.inner
                        .friends
                        .adopt_identity(&exported)
                        .map_err(|_| SyncFail::Crypto)?;
                    if !only_here.is_empty() {
                        self.inner.friends.reintroduce(&only_here);
                    }
                    state.identity_fingerprint = their_print;
                    state.identity_stamp = rem_id.stamp;
                    identity_choice = None;
                }
            }
            IdentityStep::Nothing => {
                if let Some(tp) = their_print {
                    state.identity_fingerprint = Some(tp);
                }
            }
        }

        // 2. Friends
        if !ask_identity {
            let local_friends = self.inner.friends.friends();
            let (new_friends, merged_friends, friends_changed) = FriendsSync::merge(
                &local_friends,
                &mut state,
                remote.friends.as_ref(),
                now_ms,
            );
            if friends_changed {
                self.inner.friends.replace_friends(new_friends);
            }
            if should_send(&merged_friends, remote.friends.as_ref())
                && let Ok(bytes) = AccountJson::to_bytes(&merged_friends)
            {
                writes.insert(SyncSections::FRIENDS, bytes);
            }
        }

        // 3. Profile
        let (profile, profile_changed, profile_snap) = {
            let mut s = self
                .inner
                .settings
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let (prof, changed) =
                ProfileSync::merge(&mut s, &mut state, remote.profile.as_ref(), now_ms);
            let snap = if changed { Some(s.clone()) } else { None };
            (prof, changed, snap)
        };
        if let Some(snap) = profile_snap {
            snap.save_in(&self.inner.folder);
        }
        if profile_changed && let Some(ref cb) = self.inner.callbacks.on_profile_applied {
            cb();
        }
        if should_send(&profile, remote.profile.as_ref())
            && let Ok(bytes) = AccountJson::to_bytes(&profile)
        {
            writes.insert(SyncSections::PROFILE, bytes);
        }

        // 4. Settings
        let mut merged_settings = SettingsPayload::default();
        let mut changed_settings = Vec::new();
        let mut settings_snap: Option<AppSettings> = None;
        {
            let mut apply = || {
                let mut s = self
                    .inner
                    .settings
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                let captured = SettingsSync::capture(&s);
                SettingsSync::note_local_changes(&mut state, captured, now_ms);
                let (m, c) = SettingsSync::merge(&mut s, &mut state, remote.settings.as_ref());
                if !c.is_empty() {
                    settings_snap = Some(s.clone());
                }
                merged_settings = m;
                changed_settings = c;
            };
            if let Some(ref wrap) = self.inner.callbacks.applying_settings {
                wrap(&mut apply);
            } else {
                apply();
            }
        }
        if let Some(snap) = settings_snap {
            snap.save_in(&self.inner.folder);
            Diag::log(&format!(
                "Account: settings from the account: {}",
                changed_settings.join(", ")
            ));
        }
        if should_send(&merged_settings, remote.settings.as_ref())
            && let Ok(bytes) = AccountJson::to_bytes(&merged_settings)
        {
            writes.insert(SyncSections::SETTINGS, bytes);
        }

        // 5. Achievements
        let local_ach = {
            let book = self
                .inner
                .achievements
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            book.export_data()
        };
        let merged_ach = AchievementsSync::merge(&local_ach, remote.achievements.as_ref());
        {
            let mut book = self
                .inner
                .achievements
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            book.import_data(&merged_ach);
        }
        if should_send(&merged_ach, remote.achievements.as_ref())
            && let Ok(bytes) = AccountJson::to_bytes(&merged_ach)
        {
            writes.insert(SyncSections::ACHIEVEMENTS, bytes);
        }

        // Persist mutated SyncState & identity_choice back into AccountInner
        {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.file.state = state;
            st.identity_choice = identity_choice;
        }

        Ok((writes, ask_identity))
    }

    // ───────────── Session and keys ─────────────

    async fn session_async(&self) -> Result<FirebaseSession, SyncFail> {
        let (cached, sealed_rt, email, expected_uid) = {
            let st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            (
                st.session.clone(),
                st.file.refresh_token.clone(),
                st.file.email.clone(),
                st.file.uid.clone(),
            )
        };

        let now_plus_2m = Timestamp::now()
            .checked_add(jiff::SignedDuration::from_secs(120))
            .unwrap_or(Timestamp::MAX);
        if let Some(s) = cached.as_ref()
            && s.expires_at > now_plus_2m
        {
            return Ok(s.clone());
        }

        let refresh_token = if let Some(s) = cached {
            s.refresh_token
        } else if let Some(sealed) = sealed_rt {
            let raw = self.unprotect_from_b64(&sealed)?;
            String::from_utf8(raw.to_vec()).map_err(|_| SyncFail::Crypto)?
        } else {
            return Err(SyncFail::AuthFatal(
                "You were signed out. Sign in again.".to_string(),
            ));
        };

        let fresh = self
            .inner
            .firebase
            .refresh(email.as_deref().unwrap_or(""), &refresh_token)
            .await
            .map_err(map_account_err)?;

        if expected_uid.as_deref() != Some(fresh.uid.as_str()) {
            return Err(SyncFail::AuthFatal(
                "You were signed out. Sign in again.".to_string(),
            ));
        }

        let rotated = fresh.refresh_token != refresh_token;
        let new_protected_rt = if rotated {
            Some(
                self.protect_to_b64(fresh.refresh_token.as_bytes())
                    .map_err(|_| SyncFail::Crypto)?,
            )
        } else {
            None
        };

        {
            let mut st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.session = Some(fresh.clone());
            if let Some(prt) = new_protected_rt
                && st.file.uid.is_some()
            {
                st.file.refresh_token = Some(prt);
                st.file.save(&self.inner.folder, &self.inner.path);
            }
        }

        Ok(fresh)
    }

    fn data_key(&self) -> Result<Zeroizing<[u8; 32]>, SyncFail> {
        {
            let st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if let Some(ref dk) = st.data_key {
                return Ok(dk.clone());
            }
        }
        let sealed = {
            let st = self
                .inner
                .state_mu
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            st.file.data_key.clone()
        }
        .ok_or_else(|| SyncFail::AuthFatal("You were signed out. Sign in again.".to_string()))?;

        let raw = self.unprotect_from_b64(&sealed)?;
        if raw.len() != 32 {
            return Err(SyncFail::Crypto);
        }
        let mut key = Zeroizing::new([0u8; 32]);
        key.copy_from_slice(&raw);

        let mut st = self
            .inner
            .state_mu
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        st.data_key = Some(key.clone());
        Ok(key)
    }

    fn protect_to_b64(&self, data: &[u8]) -> Result<String, AccountError> {
        let sealed = self
            .inner
            .seal
            .protect(data, Self::ENTROPY)
            .map_err(|e| AccountError::new(format!("Couldn't protect account key: {e}"), None))?;
        Ok(STANDARD.encode(sealed))
    }

    fn unprotect_from_b64(&self, b64: &str) -> Result<Zeroizing<Vec<u8>>, SyncFail> {
        let raw = STANDARD.decode(b64).map_err(|_| SyncFail::Crypto)?;
        let plain = self
            .inner
            .seal
            .unprotect(&raw, Self::ENTROPY)
            .map_err(|_| SyncFail::Crypto)?;
        Ok(Zeroizing::new(plain))
    }

    fn emit_changed(&self) {
        if let Some(ref cb) = self.inner.callbacks.on_changed {
            cb();
        }
    }
}

fn open_doc<T: serde::de::DeserializeOwned>(
    data_key: &[u8; 32],
    uid: &str,
    section: &str,
    doc: Option<&FirebaseDocument>,
) -> Result<Option<T>, SyncFail> {
    let Some(sealed_text) = doc.and_then(|d| d.fields.get("data")) else {
        return Ok(None);
    };
    let plain = AccountVault::open_section(data_key, uid, section, sealed_text)
        .map_err(|_| SyncFail::Crypto)?;
    AccountJson::from_bytes::<T>(&plain).map_err(|_| SyncFail::Crypto)
}

fn should_send<T: Serialize>(merged: &T, theirs: Option<&T>) -> bool {
    match theirs {
        None => true,
        Some(t) => !AccountJson::same(merged, t),
    }
}

fn map_account_err(err: AccountError) -> SyncFail {
    if err.is_auth_fatal() {
        SyncFail::AuthFatal(err.message)
    } else {
        SyncFail::Account(err.message)
    }
}

fn user_path(uid: &str) -> String {
    format!("users/{}", uri_escape(uid))
}

fn section_path(uid: &str, section: &str) -> String {
    format!("users/{}/sync/{}", uri_escape(uid), uri_escape(section))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::firebase::FirebaseEndpoints;
    use crate::account::firebase::mock::MockFirebaseServer;
    use crate::sharing::SharingError;
    use crate::sharing::crypto::hex_decode;
    use crate::sharing::friends::{FriendIdentity, InboxEndpoints};
    use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
    use std::sync::atomic::AtomicUsize;

    struct PassthroughAccountSeal;

    impl IdentitySeal for PassthroughAccountSeal {
        fn protect(&self, data: &[u8], _entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
            Ok(data.to_vec())
        }

        fn unprotect(&self, data: &[u8], _entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
            Ok(data.to_vec())
        }

        fn account_name(&self) -> String {
            "TestAccount".into()
        }

        fn device_name(&self) -> String {
            "TestDevice".into()
        }
    }

    /// Test seal matching `UnixIdentityPlatform` (`0x01 || nonce[12] || tag[16] || ct`)
    /// so we can verify `golden_crypto_vectors.json` `account_json_sample` end-to-end.
    struct TestUnixSeal {
        key: [u8; 32],
    }

    impl IdentitySeal for TestUnixSeal {
        fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
            let unbound = UnboundKey::new(&AES_256_GCM, &self.key).unwrap();
            let aes = LessSafeKey::new(unbound);
            let nonce = [0x11u8; 12];
            let mut buf = vec![0u8; 1 + 12 + 16 + data.len()];
            buf[0] = 0x01;
            buf[1..13].copy_from_slice(&nonce);
            buf[29..].copy_from_slice(data);
            let tag = aes
                .seal_in_place_separate_tag(
                    Nonce::assume_unique_for_key(nonce),
                    Aad::from(entropy),
                    &mut buf[29..],
                )
                .unwrap();
            buf[13..29].copy_from_slice(tag.as_ref());
            Ok(buf)
        }

        fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
            if data.len() < 29 || data[0] != 0x01 {
                return Err(SharingError::Identity("bad envelope".into()));
            }
            let unbound = UnboundKey::new(&AES_256_GCM, &self.key).unwrap();
            let aes = LessSafeKey::new(unbound);
            let mut nonce = [0u8; 12];
            nonce.copy_from_slice(&data[1..13]);
            let tag = &data[13..29];
            let mut ct = data[29..].to_vec();
            aes.open_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(entropy),
                tag,
                &mut ct,
            )
            .map_err(|_| SharingError::Identity("unprotect failed".into()))?;
            Ok(ct)
        }

        fn account_name(&self) -> String {
            "Léna".into()
        }

        fn device_name(&self) -> String {
            "LinuxTest".into()
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "holm-account-svc-{tag}-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_pc(
        dir: PathBuf,
        settings: AppSettings,
        book: AchievementBook,
        client: FirebaseClient,
        callbacks: AccountCallbacks,
    ) -> (
        Arc<Mutex<AppSettings>>,
        Arc<Mutex<AchievementBook>>,
        FriendsService,
        AccountService,
    ) {
        let s = Arc::new(Mutex::new(settings));
        let b = Arc::new(Mutex::new(book));
        let seal: Arc<dyn IdentitySeal> = Arc::new(PassthroughAccountSeal);
        let friends = FriendsService::new_with_endpoints(
            Arc::clone(&s),
            Arc::clone(&seal),
            Some(dir.clone()),
            InboxEndpoints::default(),
            true,
            Default::default(),
        );
        let account = AccountService::new(
            Arc::clone(&s),
            Arc::clone(&b),
            friends.clone(),
            seal,
            dir,
            callbacks,
            Some(client),
        )
        .unwrap();
        (s, b, friends, account)
    }

    #[tokio::test]
    async fn two_pcs_share_settings_profile_achievements_friends_and_identity() {
        let server = MockFirebaseServer::start().await;
        let root = temp_dir("two-pcs");
        let email = "test-one@example.com";
        let password = "correct horse battery";

        let friend = FriendIdentity::create("Lena", None).unwrap().as_friend();
        let mut s1_init = AppSettings {
            beam: false,
            animations: false,
            clock_style: "mono".into(),
            profile_name: Some("Test One".into()),
            profile_status: Some("testing".into()),
            ..Default::default()
        };
        s1_init.friends.push(friend.clone());
        let mut b1_init = AchievementBook::new(None);
        b1_init.add_at(AchievementBook::SONGS, 5, 1_700_000_000);

        let (s1, b1, f1, pc1) = make_pc(
            root.join("pc1"),
            s1_init,
            b1_init,
            server.client(),
            AccountCallbacks::default(),
        );
        f1.ensure_me().unwrap();

        let (s2, b2, f2, pc2) = make_pc(
            root.join("pc2"),
            AppSettings {
                beam: false,
                ..Default::default()
            },
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );

        pc1.sign_up_async(email, password).await.unwrap();
        assert!(pc1.signed_in());
        assert!(pc1.problem().is_none());

        // Wrong password fails cleanly
        let (_, _, _, pc3) = make_pc(
            root.join("pc3"),
            AppSettings::default(),
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );
        let wrong = pc3.sign_in_async(email, "wrong password!!").await.unwrap_err();
        assert!(wrong.is_wrong_login());

        // PC 2 signs in and converges
        pc2.sign_in_async(email, password).await.unwrap();
        assert!(pc2.problem().is_none());
        {
            let g2 = s2.lock().unwrap();
            assert!(!g2.animations);
            assert_eq!(g2.clock_style, "mono");
            assert_eq!(g2.profile_name.as_deref(), Some("Test One"));
            assert_eq!(g2.profile_status.as_deref(), Some("testing"));
            assert!(g2.friends.iter().any(|f| f.key == friend.key));
            assert_eq!(g2.friends_topic, s1.lock().unwrap().friends_topic);
        }
        assert_eq!(b2.lock().unwrap().value(AchievementBook::SONGS), 5);
        assert_eq!(f1.me().unwrap().public_key, f2.me().unwrap().public_key);

        // Changes propagate both ways
        s2.lock().unwrap().clock_style = "bold".into();
        b1.lock().unwrap().add_at(AchievementBook::SONGS, 10, 1_700_000_100);
        pc2.sync_async().await;
        pc1.sync_async().await;
        pc2.sync_async().await;
        assert!(pc1.problem().is_none());
        assert!(pc2.problem().is_none());
        assert_eq!(s1.lock().unwrap().clock_style, "bold");
        assert_eq!(b2.lock().unwrap().value(AchievementBook::SONGS), 15);

        // Friend removal propagates
        s1.lock().unwrap().friends.clear();
        pc1.sync_async().await;
        pc2.sync_async().await;
        assert!(!s2.lock().unwrap().friends.iter().any(|f| f.key == friend.key));

        // Delete removes all docs + account + signs out
        pc1.delete_async().await.unwrap();
        assert!(!pc1.signed_in());
        assert!(!root.join("pc1").join("account.json").exists());
        assert!(server.state.lock().unwrap().docs.is_empty());

        let gone = pc3.sign_in_async(email, password).await.unwrap_err();
        assert!(gone.is_wrong_login());

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn restart_stays_signed_in_rotates_refresh_and_handles_offline_and_auth_fatal() {
        let server = MockFirebaseServer::start().await;
        let root = temp_dir("restart");
        let pc1_dir = root.join("pc1");
        let email = "Bär@Example.COM";
        let password = "Bär-test-password";

        {
            let (_, _, _, before) = make_pc(
                pc1_dir.clone(),
                AppSettings {
                    beam: false,
                    clock_style: "mono".into(),
                    ..Default::default()
                },
                AchievementBook::new(None),
                server.client(),
                AccountCallbacks::default(),
            );
            before.sign_up_async(email, password).await.unwrap();
        }

        // Verify 0600 permissions on account.json
        let account_json_path = pc1_dir.join("account.json");
        assert!(account_json_path.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&account_json_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Restart: signed in from account.json, refreshes token (with rotation), syncs
        server.state.lock().unwrap().rotate_refresh_on_refresh = true;
        let (_, _, _, after) = make_pc(
            pc1_dir.clone(),
            AppSettings {
                beam: false,
                clock_style: "mono".into(),
                ..Default::default()
            },
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );
        assert!(after.signed_in());
        assert_eq!(after.email().as_deref(), Some("bär@example.com"));
        after.sync_async().await;
        assert!(after.problem().is_none());
        assert_eq!(after.rounds(), 1);
        assert!(after.last_sync().is_some());

        // Offline client: reports internet error, stays signed in
        let closed_port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let offline_client = FirebaseClient::with_endpoints_for_tests(
            "k",
            "p",
            FirebaseEndpoints {
                auth_base_url: format!("http://127.0.0.1:{closed_port}/v1"),
                token_url: format!("http://127.0.0.1:{closed_port}/v1/token"),
                firestore_base_url: format!("http://127.0.0.1:{closed_port}/v1"),
            },
            true,
        )
        .unwrap();
        let (_, _, _, offline) = make_pc(
            pc1_dir.clone(),
            AppSettings {
                beam: false,
                ..Default::default()
            },
            AchievementBook::new(None),
            offline_client,
            AccountCallbacks::default(),
        );
        offline.sync_async().await;
        assert!(offline.signed_in());
        assert!(offline.problem().unwrap().contains("internet"));

        // NFD umlaut password sign-in on another PC works
        let (_, _, _, other) = make_pc(
            root.join("pc2"),
            AppSettings {
                beam: false,
                ..Default::default()
            },
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );
        other
            .sign_in_async("  BÄR@EXAMPLE.COM ", "Ba\u{0308}r-test-password")
            .await
            .unwrap();
        assert!(other.signed_in());

        // Auth-fatal error on refresh (on a fresh restart without cached id_token) signs out while preserving problem
        let (_, _, _, after_fatal) = make_pc(
            pc1_dir.clone(),
            AppSettings {
                beam: false,
                clock_style: "mono".into(),
                ..Default::default()
            },
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );
        server.state.lock().unwrap().force_refresh_error =
            Some((400, "INVALID_REFRESH_TOKEN".into()));
        after_fatal.sync_async().await;
        assert!(!after_fatal.signed_in());
        assert!(!account_json_path.exists());
        assert!(after_fatal.problem().is_some());

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn missing_vault_recovery_corrupt_account_json_and_409_retry() {
        let server = MockFirebaseServer::start().await;
        let root = temp_dir("recovery");

        // 1. Missing vault recovery during sign_in (e.g. signUp created auth user, vault PUT dropped)
        server.state.lock().unwrap().fail_next_vault_put = true;
        let (_, _, _, pc1) = make_pc(
            root.join("pc1"),
            AppSettings {
                beam: false,
                clock_style: "mono".into(),
                ..Default::default()
            },
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );
        assert!(pc1.sign_up_async("lena@example.com", "pw123456").await.is_err());
        let uid = {
            let st = server.state.lock().unwrap();
            st.users_by_email["lena@example.com"].uid.clone()
        };
        assert!(!server.state.lock().unwrap().docs.contains_key(&format!("users/{uid}")));

        // PC2 signs in -> creates & puts missing vault
        let (_, _, _, pc2) = make_pc(
            root.join("pc2"),
            AppSettings {
                beam: false,
                ..Default::default()
            },
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );
        pc2.sign_in_async("lena@example.com", "pw123456").await.unwrap();
        assert_eq!(pc2.problem(), None);
        assert!(server.state.lock().unwrap().docs[&format!("users/{uid}")].fields.contains_key("vault"));
        pc1.sign_in_async("lena@example.com", "pw123456").await.unwrap();
        assert_eq!(pc1.problem(), None);

        // 2. Write race retry (FAILED_PRECONDITION once -> retries & succeeds)
        server.state.lock().unwrap().fail_next_patch_precondition = true;
        pc2.inner.settings.lock().unwrap().clock_style = "bold".into();
        pc2.sync_async().await;
        assert_eq!(pc2.problem(), None);
        pc1.sync_async().await;
        assert_eq!(pc1.inner.settings.lock().unwrap().clock_style, "bold");

        // 3. Corrupt account.json recovers cleanly as signed out
        let corrupt_dir = root.join("corrupt");
        fs::create_dir_all(&corrupt_dir).unwrap();
        fs::write(corrupt_dir.join("account.json"), "{not valid json").unwrap();
        let (_, _, _, corrupt_pc) = make_pc(
            corrupt_dir,
            AppSettings::default(),
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );
        assert!(!corrupt_pc.signed_in());

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn concurrent_syncs_and_identity_question_and_debounce_fingerprint() {
        let server = MockFirebaseServer::start().await;
        let root = temp_dir("concurrent");
        let email = "race@example.com";
        let pw = "password1234";

        let s1 = Arc::new(Mutex::new(AppSettings {
            beam: false,
            ..Default::default()
        }));
        let b1 = Arc::new(Mutex::new(AchievementBook::new(None)));
        let seal: Arc<dyn IdentitySeal> = Arc::new(PassthroughAccountSeal);
        let f1 = FriendsService::new_with_endpoints(
            Arc::clone(&s1),
            Arc::clone(&seal),
            Some(root.join("pc1")),
            InboxEndpoints::default(),
            true,
            Default::default(),
        );
        f1.ensure_me().unwrap();
        let pc1 = AccountService::new_with_timings_for_test(
            Arc::clone(&s1),
            Arc::clone(&b1),
            f1.clone(),
            Arc::clone(&seal),
            root.join("pc1"),
            AccountCallbacks::default(),
            Some(server.client()),
            Duration::from_millis(80),
            Duration::from_millis(50),
            Duration::from_secs(3600),
        )
        .unwrap();

        let asked = Arc::new(AtomicUsize::new(0));
        let asked_cb = Arc::clone(&asked);
        let s2 = Arc::new(Mutex::new(AppSettings {
            beam: false,
            ..Default::default()
        }));
        let b2 = Arc::new(Mutex::new(AchievementBook::new(None)));
        let f2 = FriendsService::new_with_endpoints(
            Arc::clone(&s2),
            Arc::clone(&seal),
            Some(root.join("pc2")),
            InboxEndpoints::default(),
            true,
            Default::default(),
        );
        f2.ensure_me().unwrap();
        let own = FriendIdentity::create("Max", None).unwrap().as_friend();
        s2.lock().unwrap().friends.push(own.clone());
        let pc2 = AccountService::new_with_timings_for_test(
            Arc::clone(&s2),
            Arc::clone(&b2),
            f2.clone(),
            Arc::clone(&seal),
            root.join("pc2"),
            AccountCallbacks {
                on_identity_question: Some(Arc::new(move || {
                    asked_cb.fetch_add(1, Ordering::SeqCst);
                })),
                ..Default::default()
            },
            Some(server.client()),
            Duration::from_millis(80),
            Duration::from_millis(50),
            Duration::from_secs(3600),
        )
        .unwrap();

        pc1.sign_up_async(email, pw).await.unwrap();
        let mut rounds_before = pc1.rounds();
        for _ in 0..80 {
            if rounds_before >= 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
            rounds_before = pc1.rounds();
        }
        assert!(rounds_before >= 2);

        // Changing non-synced setting (friends_since) does NOT trigger debounce sync
        {
            let snap = {
                let mut g = s1.lock().unwrap();
                g.friends_since = Some(12345);
                g.clone()
            };
            snap.save_in(&root.join("pc1"));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(pc1.rounds(), rounds_before);

        // Changing synced setting (clock_style) triggers debounce sync
        {
            let snap = {
                let mut g = s1.lock().unwrap();
                g.clock_style = "mono".into();
                g.clone()
            };
            snap.save_in(&root.join("pc1"));
        }
        for _ in 0..80 {
            if pc1.rounds() > rounds_before {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(pc1.rounds() > rounds_before);

        // PC2 joins with own identity & own friend -> IdentityQuestion asked ONCE
        pc2.sign_in_async(email, pw).await.unwrap();
        pc2.sync_async().await;
        pc2.sync_async().await;
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert_ne!(
            s1.lock().unwrap().friends_topic,
            s2.lock().unwrap().friends_topic
        );
        assert_eq!(s2.lock().unwrap().clock_style, "mono");

        // Choose account identity -> adopts PC1's identity and keeps Max
        pc2.choose_identity_async(true).await;
        assert_eq!(
            s1.lock().unwrap().friends_topic,
            s2.lock().unwrap().friends_topic
        );
        assert_eq!(f1.me().unwrap().public_key, f2.me().unwrap().public_key);
        assert!(s2.lock().unwrap().friends.iter().any(|f| f.key == own.key));
        pc1.sync_async().await;
        assert!(s1.lock().unwrap().friends.iter().any(|f| f.key == own.key));

        // 10 rounds of concurrent syncs converge cleanly
        for r in 0..10 {
            s1.lock().unwrap().quick_reactions = vec![format!("pc1-{r}")];
            b1.lock().unwrap().add_at(AchievementBook::SONGS, 1, 1_700_000_000 + r);
            s2.lock().unwrap().quiet_from = format!("{:02}:00", r % 24);
            b2.lock().unwrap().add_at(AchievementBook::TIMERS, 1, 1_700_000_000 + r);
            tokio::join!(pc1.sync_async(), pc2.sync_async());
            assert!(pc1.problem().is_none());
            assert!(pc2.problem().is_none());
        }
        pc1.sync_async().await;
        pc2.sync_async().await;
        assert_eq!(s2.lock().unwrap().quick_reactions, vec!["pc1-9"]);
        assert_eq!(s1.lock().unwrap().quiet_from, "09:00");
        assert_eq!(b1.lock().unwrap().value(AchievementBook::TIMERS), 10);
        assert_eq!(b2.lock().unwrap().value(AchievementBook::SONGS), 10);

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn golden_account_json_sample_and_unix_seal_interoperate() {
        let json_text = include_str!("../../../../docs/rust-rewrite/e2e/golden_crypto_vectors.json");
        let root_vec: serde_json::Value = serde_json::from_str(json_text).unwrap();
        let sample = root_vec["account"]["account_json_sample"].as_str().unwrap();
        let unix = &root_vec["unix_identity_platform"];
        let secret_key: [u8; 32] = hex_decode(unix["secret_key_hex"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let seal = Arc::new(TestUnixSeal { key: secret_key });

        let parsed: AccountFile = serde_json::from_str(sample).unwrap();
        assert_eq!(parsed.email.as_deref(), Some("léna@example.com"));
        assert_eq!(parsed.uid.as_deref(), Some("firebase-uid-001"));
        assert_eq!(parsed.last_sync, Some(1764280000));

        // Round-trip serialization matches golden JSON verbatim
        let reserialized = serde_json::to_string(&parsed).unwrap();
        assert_eq!(reserialized, sample);

        // Unprotect RefreshToken & DataKey with b"Holm account" entropy
        let rt_bytes = seal
            .unprotect(
                &STANDARD.decode(parsed.refresh_token.as_ref().unwrap()).unwrap(),
                AccountService::ENTROPY,
            )
            .unwrap();
        assert_eq!(
            std::str::from_utf8(&rt_bytes).unwrap(),
            unix["refresh_token_wrap"]["plaintext_utf8"].as_str().unwrap()
        );

        let dk_bytes = seal
            .unprotect(
                &STANDARD.decode(parsed.data_key.as_ref().unwrap()).unwrap(),
                AccountService::ENTROPY,
            )
            .unwrap();
        assert_eq!(
            dk_bytes,
            hex_decode(unix["data_key_wrap"]["plaintext_hex"].as_str().unwrap()).unwrap()
        );
    }

    #[tokio::test]
    async fn callbacks_choose_identity_false_and_sign_out_and_failed_delete() {
        let server = MockFirebaseServer::start().await;
        let root = temp_dir("callbacks");
        let email = "cb@example.com";
        let pw = "password1234";

        let changed_hits = Arc::new(AtomicUsize::new(0));
        let profile_hits = Arc::new(AtomicUsize::new(0));
        let apply_wrap_hits = Arc::new(AtomicUsize::new(0));
        let asked_hits = Arc::new(AtomicUsize::new(0));

        let (_, _, f1, pc1) = make_pc(
            root.join("pc1"),
            AppSettings {
                beam: false,
                clock_style: "mono".into(),
                profile_name: Some("Noel".into()),
                ..Default::default()
            },
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );
        f1.ensure_me().unwrap();
        pc1.sign_up_async(email, pw).await.unwrap();

        let ch_cb = Arc::clone(&changed_hits);
        let pr_cb = Arc::clone(&profile_hits);
        let ap_cb = Arc::clone(&apply_wrap_hits);
        let ask_cb = Arc::clone(&asked_hits);

        let (s2, _, f2, pc2) = make_pc(
            root.join("pc2"),
            AppSettings {
                beam: false,
                ..Default::default()
            },
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks {
                on_changed: Some(Arc::new(move || {
                    ch_cb.fetch_add(1, Ordering::SeqCst);
                })),
                on_identity_question: Some(Arc::new(move || {
                    ask_cb.fetch_add(1, Ordering::SeqCst);
                })),
                on_profile_applied: Some(Arc::new(move || {
                    pr_cb.fetch_add(1, Ordering::SeqCst);
                })),
                applying_settings: Some(Arc::new(move |apply| {
                    ap_cb.fetch_add(1, Ordering::SeqCst);
                    apply();
                })),
            },
        );
        f2.ensure_me().unwrap();
        let own = FriendIdentity::create("Sam", None).unwrap().as_friend();
        s2.lock().unwrap().friends.push(own);

        pc2.sign_in_async(email, pw).await.unwrap();
        assert!(changed_hits.load(Ordering::SeqCst) >= 3);
        assert_eq!(profile_hits.load(Ordering::SeqCst), 1);
        assert!(apply_wrap_hits.load(Ordering::SeqCst) >= 1);
        assert_eq!(asked_hits.load(Ordering::SeqCst), 1);

        // choose_identity_async(false) keeps PC2's identity & uploads it
        let pc2_pub = f2.me().unwrap().public_key;
        pc2.choose_identity_async(false).await;
        assert_eq!(f2.me().unwrap().public_key, pc2_pub);
        pc1.sync_async().await;
        assert_eq!(f1.me().unwrap().public_key, pc2_pub);

        // Failed delete_async (unreachable) keeps local session signed in
        let closed_port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let offline_client = FirebaseClient::with_endpoints_for_tests(
            "k",
            "p",
            FirebaseEndpoints {
                auth_base_url: format!("http://127.0.0.1:{closed_port}/v1"),
                token_url: format!("http://127.0.0.1:{closed_port}/v1/token"),
                firestore_base_url: format!("http://127.0.0.1:{closed_port}/v1"),
            },
            true,
        )
        .unwrap();
        let (_, _, _, offline_pc) = make_pc(
            root.join("pc2"),
            AppSettings {
                beam: false,
                ..Default::default()
            },
            AchievementBook::new(None),
            offline_client,
            AccountCallbacks::default(),
        );
        assert!(offline_pc.signed_in());
        assert!(offline_pc.delete_async().await.is_err());
        assert!(offline_pc.signed_in());

        // Manual sign_out removes account.json and clears signed_in
        pc2.sign_out();
        assert!(!pc2.signed_in());
        assert!(!root.join("pc2").join("account.json").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn sync_async_resets_syncing_when_cancelled_mid_flight() {
        use tokio::net::TcpListener;

        let server = MockFirebaseServer::start().await;
        let root = temp_dir("sync_cancel");
        let pc_dir = root.join("pc");

        let (_, _, _, pc) = make_pc(
            pc_dir.clone(),
            AppSettings {
                beam: false,
                ..Default::default()
            },
            AchievementBook::new(None),
            server.client(),
            AccountCallbacks::default(),
        );
        pc.sign_up_async("cancel@example.com", "password1234")
            .await
            .unwrap();
        pc.stop();

        // Point firestore at a listener that accepts and holds the connection open without responding.
        let hang_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hang_port = hang_listener.local_addr().unwrap().port();
        let connected = Arc::new(Notify::new());
        let connected_task = Arc::clone(&connected);
        let hang_task = tokio::spawn(async move {
            let (_stream, _) = hang_listener.accept().await.unwrap();
            connected_task.notify_one();
            std::future::pending::<()>().await;
        });

        let mut endpoints = server.endpoints();
        endpoints.firestore_base_url = format!("http://127.0.0.1:{hang_port}/v1");
        let hang_client = FirebaseClient::with_endpoints_for_tests("k", "p", endpoints, true).unwrap();

        let changed_hits = Arc::new(AtomicUsize::new(0));
        let changed_cb = Arc::clone(&changed_hits);
        let (_, _, _, pc_hang) = make_pc(
            pc_dir,
            AppSettings {
                beam: false,
                ..Default::default()
            },
            AchievementBook::new(None),
            hang_client,
            AccountCallbacks {
                on_changed: Some(Arc::new(move || {
                    changed_cb.fetch_add(1, Ordering::SeqCst);
                })),
                ..Default::default()
            },
        );
        assert!(pc_hang.signed_in());
        assert!(!pc_hang.syncing());

        let before_hits = changed_hits.load(Ordering::SeqCst);
        {
            let mut sync_fut = Box::pin(pc_hang.sync_async());
            tokio::select! {
                _ = &mut sync_fut => {
                    panic!("sync_async should remain pending while firestore hangs");
                }
                _ = connected.notified() => {}
            }
            // Future is still alive and suspended mid-flight: syncing must be true.
            assert!(pc_hang.syncing());
            drop(sync_fut);
        }
        // Once sync_async future is dropped, SyncingGuard resets syncing to false and emits on_changed.
        assert!(!pc_hang.syncing());
        assert!(changed_hits.load(Ordering::SeqCst) >= before_hits + 2);

        hang_task.abort();
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn save_in_other_folder_does_not_trigger_debounce_and_pre_start_notify_does_not_leak() {
        let server = MockFirebaseServer::start().await;
        let root = temp_dir("folder-scope");
        let pc1_dir = root.join("pc1");
        let other_dir = root.join("other");
        let seal: Arc<dyn IdentitySeal> = Arc::new(PassthroughAccountSeal);

        // 1. Folder scoping: saving in other_dir never triggers pc1 debounce; saving in pc1_dir does.
        let s1 = Arc::new(Mutex::new(AppSettings {
            beam: false,
            ..Default::default()
        }));
        let b1 = Arc::new(Mutex::new(AchievementBook::new(None)));
        let f1 = FriendsService::new_with_endpoints(
            Arc::clone(&s1),
            Arc::clone(&seal),
            Some(pc1_dir.clone()),
            InboxEndpoints::default(),
            true,
            Default::default(),
        );
        f1.ensure_me().unwrap();
        let pc1 = AccountService::new_with_timings_for_test(
            Arc::clone(&s1),
            Arc::clone(&b1),
            f1,
            Arc::clone(&seal),
            pc1_dir.clone(),
            AccountCallbacks::default(),
            Some(server.client()),
            Duration::from_millis(40),
            Duration::from_secs(3600),
            Duration::from_secs(3600),
        )
        .unwrap();

        pc1.sign_up_async("scope@example.com", "password1234")
            .await
            .unwrap();
        let rounds_before = pc1.rounds();
        assert_eq!(rounds_before, 1);

        // Even while s1 is locked (where local_fingerprint_try() would return None),
        // saving settings in another folder must NOT trigger pc1's debounce sync.
        {
            let _held = s1.lock().unwrap();
            let other_settings = AppSettings {
                beam: false,
                clock_style: "other".into(),
                ..Default::default()
            };
            other_settings.save_in(&other_dir);
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(pc1.rounds(), rounds_before);

        // Saving a synced setting change in pc1_dir DOES trigger pc1's debounce sync.
        {
            let snap = {
                let mut g = s1.lock().unwrap();
                g.clock_style = "mono".into();
                g.clone()
            };
            snap.save_in(&pc1_dir);
        }
        for _ in 0..80 {
            if pc1.rounds() > rounds_before {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(pc1.rounds() > rounds_before);
        pc1.stop();

        // 2. Pre-start on_local_change / save_in must NOT leak a stored permit into start().
        let s_restart = Arc::new(Mutex::new(AppSettings {
            beam: false,
            clock_style: "mono".into(),
            ..Default::default()
        }));
        let b_restart = Arc::new(Mutex::new(AchievementBook::new(None)));
        let f_restart = FriendsService::new_with_endpoints(
            Arc::clone(&s_restart),
            Arc::clone(&seal),
            Some(pc1_dir.clone()),
            InboxEndpoints::default(),
            true,
            Default::default(),
        );
        let pc_restarted = AccountService::new_with_timings_for_test(
            Arc::clone(&s_restart),
            Arc::clone(&b_restart),
            f_restart,
            Arc::clone(&seal),
            pc1_dir.clone(),
            AccountCallbacks::default(),
            Some(server.client()),
            Duration::from_millis(40),
            Duration::from_secs(3600),
            Duration::from_secs(3600),
        )
        .unwrap();
        assert!(pc_restarted.signed_in());

        // Trigger on_local_change and save_in(&pc1_dir) before start() is called.
        {
            let snap = {
                let mut g = s_restart.lock().unwrap();
                g.clock_style = "bold".into();
                g.clone()
            };
            snap.save_in(&pc1_dir);
        }
        pc_restarted.on_local_change();

        // Now start() with long initial_pull: no leaked permit should fire a debounce sync.
        pc_restarted.start();
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(pc_restarted.rounds(), 0);

        pc_restarted.stop();
        let _ = fs::remove_dir_all(&root);
    }
}
