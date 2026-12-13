use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::PrivateKey;
use aws_lc_rs::digest;
use aws_lc_rs::hmac;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rand::Rng;
use serde::{Deserialize, Deserializer, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use url::Url;
use zeroize::Zeroizing;

use crate::security::SecurityGuards;
use crate::settings::Friend;

use super::SharingError;
use super::chat::{ChatReaction, ChatText, clean_gif_url};
use super::crypto::{
    base64url_decode, base64url_encode, derive_key_from_hash, export_p256_private_pkcs8,
    export_p256_private_scalar_d, export_p256_spki_der, generate_p256_keypair, is_guid_n,
};
use super::friend_invite::FriendInvite;
use super::group_chat::{ChatGroup, GroupInvite};
pub use super::own_devices::{OwnDevice, OwnDevices};
use super::peer_guard::SharingGuards;
use super::share_code::ShareCode;

/// Configurable inbox base URLs (`DefaultServer` = ntfy.sh, `RelayServer` = Holm's relay).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxEndpoints {
    pub default_server: String,
    pub relay_server: String,
}

impl Default for InboxEndpoints {
    fn default() -> Self {
        Self {
            default_server: FriendIdentity::DEFAULT_SERVER.to_string(),
            relay_server: FriendIdentity::RELAY_SERVER.to_string(),
        }
    }
}

impl InboxEndpoints {
    pub fn normalize_server(&self, server: Option<&str>) -> String {
        match server {
            Some(s) if !s.trim().is_empty() => s.trim().trim_end_matches('/').to_string(),
            _ => self.default_server.trim().trim_end_matches('/').to_string(),
        }
    }

    pub fn is_relay(&self, server: Option<&str>) -> bool {
        self.normalize_server(server) == self.relay_server.trim().trim_end_matches('/')
    }
}

/// Extension helpers on [`Friend`] for profile preservation and application.
pub trait FriendExt {
    fn keep_profile_of(&mut self, older: &Friend);
    fn take_profile(&mut self, profile: &FriendProfile);
}

impl FriendExt for Friend {
    fn keep_profile_of(&mut self, older: &Friend) {
        if self.picture.is_none() {
            self.picture = older.picture.clone();
        }
        if self.status.is_none() {
            self.status = older.status.clone();
        }
        if self.color.is_none() {
            self.color = older.color.clone();
        }
        if self.profile_sent.is_none() {
            self.profile_sent = older.profile_sent.clone();
        }
        if self.verified_safety_number.is_none() {
            self.verified_safety_number = older.verified_safety_number.clone();
        }
        if self.key_pinned_at.is_none() {
            self.key_pinned_at = older.key_pinned_at;
        }
    }

    fn take_profile(&mut self, profile: &FriendProfile) {
        if !profile.name.is_empty() {
            self.name = profile.name.clone();
        }
        self.status = profile.status.clone();
        self.color = profile.color.clone();
        self.picture = profile.picture.as_ref().map(|p| STANDARD.encode(p));
    }
}

/// How we show ourselves to friends: a name, a status line, a color, and a small picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendProfile {
    pub name: String,
    pub status: Option<String>,
    pub color: Option<String>,
    pub picture: Option<Vec<u8>>,
}

impl FriendProfile {
    pub const MAX_NAME: usize = 40;
    pub const MAX_STATUS: usize = 60;
    pub const MAX_PICTURE_BYTES: usize = 1500;

    /// Changes whenever anything in the profile does; friends with an older version get it again.
    pub fn version(&self) -> String {
        let mut ctx = digest::Context::new(&digest::SHA256);
        let text = format!(
            "{}\n{}\n{}\n",
            self.name,
            self.status.as_deref().unwrap_or(""),
            self.color.as_deref().unwrap_or("")
        );
        ctx.update(text.as_bytes());
        if let Some(pic) = &self.picture {
            ctx.update(pic);
        }
        let hash = ctx.finish();
        let encoded = base64url_encode(hash.as_ref());
        encoded[..22].to_string()
    }

    /// One line of plain text: no control or bidi/format spoof characters, cut to `max` whole grapheme clusters.
    pub fn clean_text(text: Option<&str>, max: usize) -> Option<String> {
        let text = text?;
        let clean = SharingGuards::strip_unsafe_text(Some(text), false, true);
        let trimmed = clean.trim();
        let cut: String = trimmed.graphemes(true).take(max).collect();
        let final_trimmed = cut.trim();
        if final_trimmed.is_empty() {
            None
        } else {
            Some(final_trimmed.to_string())
        }
    }

    pub fn clean_color(color: Option<&str>) -> Option<String> {
        let c = color?;
        SharingGuards::is_valid_color(Some(c)).then(|| c.to_ascii_uppercase())
    }

    /// A JPEG or PNG no larger than [`Self::MAX_PICTURE_BYTES`].
    pub fn is_picture(bytes: Option<&[u8]>) -> bool {
        let Some(b) = bytes else {
            return false;
        };
        if b.len() <= 8 || b.len() > Self::MAX_PICTURE_BYTES {
            return false;
        }
        (b[0] == 0xFF && b[1] == 0xD8 && b[2] == 0xFF)
            || (b[0] == 0x89 && b[1] == 0x50 && b[2] == 0x4E && b[3] == 0x47)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodeCard {
    n: Option<String>,
    t: Option<String>,
    k: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    s: Option<String>,
}

/// Who we are to our friends: a name, an inbox topic, and a NIST P-256 key pair.
#[derive(Clone)]
pub struct FriendIdentity {
    pub name: String,
    pub topic: String,
    pub server: String,
    pub public_key: String,
    pub relay_read_token: String,
    key: Arc<PrivateKey>,
    endpoints: InboxEndpoints,
}

impl FriendIdentity {
    pub const DEFAULT_SERVER: &'static str = "https://ntfy.sh";
    pub const RELAY_SERVER: &'static str = "https://relay.holmnotch.ch";
    pub const CLIENT_HEADER_NAME: &'static str = "X-Holm-Client";
    pub const CLIENT_HEADER_VALUE: &'static str = concat!("holm/", env!("CARGO_PKG_VERSION"));
    const CODE_PREFIX: &'static str = "WNF1.";
    const INBOX_ALPHABET: &'static [u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

    pub fn new(
        name: &str,
        topic: &str,
        server: Option<&str>,
        key: PrivateKey,
    ) -> Result<Self, SharingError> {
        Self::new_in(name, topic, server, key, InboxEndpoints::default())
    }

    pub fn new_in(
        name: &str,
        topic: &str,
        server: Option<&str>,
        key: PrivateKey,
        endpoints: InboxEndpoints,
    ) -> Result<Self, SharingError> {
        let spki = export_p256_spki_der(&key)?;
        let public_key = base64url_encode(&spki);
        let relay_read_token = Self::compute_relay_read_token(&key, topic)?;
        let norm_server = endpoints.normalize_server(server);
        Ok(Self {
            name: name.to_string(),
            topic: topic.to_string(),
            server: norm_server,
            public_key,
            relay_read_token,
            key: Arc::new(key),
            endpoints,
        })
    }

    pub fn create(name: &str, server: Option<&str>) -> Result<Self, SharingError> {
        Self::create_in(name, server, InboxEndpoints::default())
    }

    pub fn create_in(
        name: &str,
        server: Option<&str>,
        endpoints: InboxEndpoints,
    ) -> Result<Self, SharingError> {
        let key = generate_p256_keypair()?;
        let v2 = Self::mac(&key, b"Holm relay read v2")?;
        let topic = Self::inbox_for(&v2);
        Self::new_in(name, &topic, server, key, endpoints)
    }

    pub fn with_name(&self, name: &str) -> Self {
        Self {
            name: name.to_string(),
            topic: self.topic.clone(),
            server: self.server.clone(),
            public_key: self.public_key.clone(),
            relay_read_token: self.relay_read_token.clone(),
            key: Arc::clone(&self.key),
            endpoints: self.endpoints.clone(),
        }
    }

    pub fn private_key(&self) -> &PrivateKey {
        &self.key
    }

    pub fn export_pkcs8(&self) -> Result<Zeroizing<Vec<u8>>, SharingError> {
        Ok(export_p256_private_pkcs8(&self.key)?)
    }

    pub fn normalize_server(server: Option<&str>) -> String {
        InboxEndpoints::default().normalize_server(server)
    }

    /// True if `server` belongs to a blocked third-party fork (HolyNotch / elifox).
    pub fn is_blocked_server(server: Option<&str>) -> bool {
        let Some(raw) = server.map(str::trim).filter(|s| !s.is_empty()) else {
            return false;
        };
        let Ok(uri) = Url::parse(raw) else {
            return false;
        };
        let Some(host_raw) = uri.host_str() else {
            return false;
        };
        let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() {
            return false;
        }
        host.contains("holynotch")
            || host == "elifox.ch"
            || host.ends_with(".elifox.ch")
            || host == "62-83-85-236.sslip.io"
            || host.ends_with(".62-83-85-236.sslip.io")
    }

    /// Checks that a saved or offered friend card has a valid P-256 key, topic, and safe non-blocked server.
    pub fn is_valid_friend(friend: Option<&Friend>) -> bool {
        Self::is_valid_friend_in(
            friend,
            &InboxEndpoints::default(),
            SecurityGuards::allow_loopback_for_tests(),
        )
    }

    pub fn is_valid_friend_in(
        friend: Option<&Friend>,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
    ) -> bool {
        let Some(friend) = friend else {
            return false;
        };
        if !SharingGuards::is_valid_topic(Some(&friend.topic))
            || SharingGuards::try_canonicalize_p256_key(Some(&friend.key)).is_none()
        {
            return false;
        }
        let normalized = endpoints.normalize_server(friend.server.as_deref());
        SharingGuards::is_safe_inbox_server_uri(Some(&normalized), allow_loopback)
    }

    /// The inbox a read token owns: `"wnf-"` and 26 base32 chars from its SHA-256 (`relay/src/notes.js`).
    pub fn inbox_for(read_token: &str) -> String {
        let hash = digest::digest(&digest::SHA256, read_token.as_bytes());
        let mut out = String::with_capacity(4 + 26);
        out.push_str("wnf-");
        for &b in &hash.as_ref()[..26] {
            out.push(Self::INBOX_ALPHABET[(b & 31) as usize] as char);
        }
        out
    }

    fn compute_relay_read_token(key: &PrivateKey, topic: &str) -> Result<String, SharingError> {
        let v2 = Self::mac(key, b"Holm relay read v2")?;
        if Self::inbox_for(&v2) == topic {
            Ok(v2)
        } else {
            let mut msg = Vec::with_capacity(19 + topic.len());
            msg.extend_from_slice(b"Holm relay read v1\0");
            msg.extend_from_slice(topic.as_bytes());
            Self::mac(key, &msg)
        }
    }

    fn mac(key: &PrivateKey, label: &[u8]) -> Result<String, SharingError> {
        let scalar = export_p256_private_scalar_d(key)?;
        let hmac_key = hmac::Key::new(hmac::HMAC_SHA256, scalar.as_ref());
        let tag = hmac::sign(&hmac_key, label);
        Ok(base64url_encode(tag.as_ref()))
    }

    /// `"WNF1."` and base64url(JSON) friend code.
    pub fn friend_code(&self) -> String {
        let default_srv = self.endpoints.normalize_server(None);
        let card = CodeCard {
            n: Some(self.name.clone()),
            t: Some(self.topic.clone()),
            k: Some(self.public_key.clone()),
            s: if self.server == default_srv {
                None
            } else {
                Some(self.server.clone())
            },
        };
        let bytes = serde_json::to_vec(&card).expect("CodeCard serializes");
        format!("{}{}", Self::CODE_PREFIX, base64url_encode(&bytes))
    }

    pub fn as_friend(&self) -> Friend {
        let default_srv = self.endpoints.normalize_server(None);
        Friend {
            name: self.name.clone(),
            topic: self.topic.clone(),
            key: self.public_key.clone(),
            server: if self.server == default_srv {
                None
            } else {
                Some(self.server.clone())
            },
            ..Default::default()
        }
    }

    pub fn find_friend_code(text: Option<&str>) -> Option<String> {
        let text = text?;
        if text.encode_utf16().count() > 10_000 {
            return None;
        }
        let bytes = text.as_bytes();
        let prefix = Self::CODE_PREFIX.as_bytes();
        let mut i = 0;
        while i + prefix.len() <= bytes.len() {
            if let Some(rel) = text[i..].find(Self::CODE_PREFIX) {
                let start = i + rel;
                let payload_start = start + prefix.len();
                let mut count = 0usize;
                for &b in &bytes[payload_start..] {
                    if count >= 2000 {
                        break;
                    }
                    if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                        count += 1;
                    } else {
                        break;
                    }
                }
                if count >= 40 {
                    return Some(text[start..payload_start + count].to_string());
                }
                i = payload_start;
            } else {
                break;
            }
        }
        None
    }

    pub fn parse_friend_code(text: Option<&str>) -> Option<Friend> {
        Self::parse_friend_code_in(
            text,
            &InboxEndpoints::default(),
            SecurityGuards::allow_loopback_for_tests(),
        )
    }

    pub fn parse_friend_code_in(
        text: Option<&str>,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
    ) -> Option<Friend> {
        let code = Self::find_friend_code(text)?;
        let raw_payload = base64url_decode(&code[Self::CODE_PREFIX.len()..]).ok()?;
        let card: CodeCard = serde_json::from_slice(&raw_payload).ok()?;
        Self::from_card(card, endpoints, allow_loopback)
    }

    fn from_card(
        card: CodeCard,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
    ) -> Option<Friend> {
        let topic = card.t?;
        if !SharingGuards::is_valid_topic(Some(&topic)) {
            return None;
        }
        let key_b64 = SharingGuards::try_canonicalize_p256_key(card.k.as_deref())?;
        let server = card
            .s
            .as_deref()
            .map(|s| endpoints.normalize_server(Some(s)));
        if let Some(ref srv) = server
            && !SharingGuards::is_safe_inbox_server_uri(Some(srv), allow_loopback)
        {
            return None;
        }
        let cleaned_name = SharingGuards::strip_unsafe_text(card.n.as_deref(), false, true);
        let trimmed = cleaned_name.trim();
        let name = if trimmed.is_empty() {
            "Friend".to_string()
        } else {
            trimmed.chars().take(40).collect()
        };
        Some(Friend {
            name,
            topic,
            key: key_b64,
            server,
            ..Default::default()
        })
    }
}

/// What a friend is doing (`music`, `call`, `game`, `timer`, `stream`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendActivity {
    pub kind: String,
    pub title: String,
    pub detail: Option<String>,
    pub since: i64,
}

impl FriendActivity {
    pub const MUSIC: &'static str = "music";
    pub const CALL: &'static str = "call";
    pub const GAME: &'static str = "game";
    pub const TIMER: &'static str = "timer";
    pub const STREAM: &'static str = "stream";
    const KINDS: &'static [&'static str] =
        &[Self::MUSIC, Self::CALL, Self::GAME, Self::TIMER, Self::STREAM];
    const MAX_TEXT: usize = 80;

    pub fn from(
        kind: Option<&str>,
        title: Option<&str>,
        detail: Option<&str>,
        since: i64,
    ) -> Option<Self> {
        let kind = kind?;
        if !Self::KINDS.contains(&kind) {
            return None;
        }
        let clean_title = FriendProfile::clean_text(title, Self::MAX_TEXT)?;
        let clean_detail = FriendProfile::clean_text(detail, Self::MAX_TEXT);
        Some(Self {
            kind: kind.to_string(),
            title: clean_title,
            detail: clean_detail,
            since: since.max(0),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendNoteKind {
    Files,
    AddedYou,
    FriendRequest,
    FriendResponse,
    FriendRequestCancelled,
    RemovedYou,
    Ping,
    Here,
    Wave,
    Waiting,
    Profile,
    Chat,
    Stream,
    Reaction,
    Device,
    GroupInvite,
    GroupChat,
    GroupReaction,
    GroupLeave,
    ChatEdit,
    GroupChatEdit,
    VideoCall,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendNote {
    pub kind: FriendNoteKind,
    pub from: String,
    pub sent: i64,
    pub secret: Option<Vec<u8>>,
    pub code: Option<String>,
    pub request_id: Option<String>,
    pub accepted: Option<bool>,
    pub profile: Option<FriendProfile>,
    pub text: Option<String>,
    pub message_id: Option<String>,
    pub activity: Option<FriendActivity>,
    pub trophies: Option<i32>,
    pub gif: Option<String>,
    pub invite: Option<String>,
    pub device: Option<String>,
    pub for_device: Option<String>,
    pub query: Option<bool>,
    pub nonce: Option<String>,
    pub group_id: Option<String>,
}

impl FriendNote {
    pub fn new(kind: FriendNoteKind, from: impl Into<String>, sent: i64) -> Self {
        Self {
            kind,
            from: from.into(),
            sent,
            secret: None,
            code: None,
            request_id: None,
            accepted: None,
            profile: None,
            text: None,
            message_id: None,
            activity: None,
            trophies: None,
            gif: None,
            invite: None,
            device: None,
            for_device: None,
            query: None,
            nonce: None,
            group_id: None,
        }
    }
}

fn null_as_i64<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<i64>::deserialize(deserializer)?.unwrap_or(0))
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct NoteDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    k: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    f: Option<String>,
    #[serde(deserialize_with = "null_as_i64")]
    t: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    s: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    c: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    r: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    a: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    u: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    o: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    p: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    m: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    i: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    v: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    w: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    z: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    q: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    g: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    x: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    d: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    n: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    h: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    j: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    b: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    e: Option<String>,
}

static REQUIRE_CLIENT_MARKER: AtomicBool = AtomicBool::new(false);
pub static TEST_CLIENT_MARKER_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

/// Seals and opens `"wnf1 "` friend notes using P-256 ECDH + AES-256-GCM with recipient topic AAD.
pub struct FriendNotes;

impl FriendNotes {
    pub const PREFIX: &'static str = "wnf1 ";
    pub const CLIENT_MARKER: &'static str = "holm";
    pub const MAX_CLOCK_SKEW_SECONDS: i64 = 300;
    pub const MAX_PAST_SECONDS: i64 = 7 * 24 * 60 * 60;
    pub const OLDEST_SENT_SECONDS: i64 = Self::MAX_PAST_SECONDS + Self::MAX_CLOCK_SKEW_SECONDS;
    const KEY_LABEL: &'static [u8] = b"WinNotch friends v1";
    const NONCE_SIZE: usize = 12;
    const TAG_SIZE: usize = 16;

    pub fn require_client_marker() -> bool {
        REQUIRE_CLIENT_MARKER.load(Ordering::Relaxed)
    }

    pub fn set_require_client_marker(require: bool) {
        REQUIRE_CLIENT_MARKER.store(require, Ordering::Relaxed);
    }

    pub fn is_sent_time_plausible(sent: i64, now: i64) -> bool {
        sent >= now.saturating_sub(Self::OLDEST_SENT_SECONDS)
            && sent <= now.saturating_add(Self::MAX_CLOCK_SKEW_SECONDS)
    }

    pub fn replay_id(text: &str, note: &FriendNote) -> String {
        if let Some(ref nonce) = note.nonce {
            return format!("n:{nonce}");
        }
        if let Some(rest) = text.strip_prefix(Self::PREFIX) {
            let mut parts = rest.split(' ');
            if let (Some(p0), Some(p1)) = (parts.next(), parts.next())
                && let (Some(b0), Some(b1)) =
                    (SharingGuards::from_base64_url(p0), SharingGuards::from_base64_url(p1))
            {
                let canonical = format!(
                    "{}{} {}",
                    Self::PREFIX,
                    base64url_encode(&b0),
                    base64url_encode(&b1)
                );
                let hash = digest::digest(&digest::SHA256, canonical.as_bytes());
                return format!("h:{}", base64url_encode(hash.as_ref()));
            }
        }
        let hash = digest::digest(&digest::SHA256, text.as_bytes());
        format!("h:{}", base64url_encode(hash.as_ref()))
    }

    /// The key two friends share, and their public key in its canonical form.
    fn shared_key(
        mine: &PrivateKey,
        their_public_key_b64: &str,
    ) -> Result<(Zeroizing<[u8; 32]>, String), SharingError> {
        let (spki, canonical) =
            SharingGuards::import_canonical_p256_public_key(their_public_key_b64)?;
        Ok((derive_key_from_hash(mine, &spki, Self::KEY_LABEL, b"")?, canonical))
    }

    fn new_note_nonce() -> String {
        let mut bytes = [0u8; 12];
        rand::rng().fill_bytes(&mut bytes);
        base64url_encode(&bytes)
    }

    fn clean_nonce(nonce: Option<&str>) -> Option<String> {
        let n = nonce?;
        if (8..=64).contains(&n.len()) && n.bytes().all(|b| (b'!'..=b'~').contains(&b)) {
            Some(n.to_string())
        } else {
            None
        }
    }

    pub fn seal(
        me: &FriendIdentity,
        to: &Friend,
        note: &FriendNote,
    ) -> Result<String, SharingError> {
        Self::seal_with_nonce_opt(me, to, note, true)
    }

    /// Legacy/compatibility helper: seals the same `wnf1` payload without the authenticated nonce.
    pub fn seal_without_nonce(
        me: &FriendIdentity,
        to: &Friend,
        note: &FriendNote,
    ) -> Result<String, SharingError> {
        Self::seal_with_nonce_opt(me, to, note, false)
    }

    fn seal_with_nonce_opt(
        me: &FriendIdentity,
        to: &Friend,
        note: &FriendNote,
        with_nonce: bool,
    ) -> Result<String, SharingError> {
        let kind_str = match note.kind {
            FriendNoteKind::Files => "files",
            FriendNoteKind::AddedYou => "added",
            FriendNoteKind::FriendRequest => "request",
            FriendNoteKind::FriendResponse => "response",
            FriendNoteKind::FriendRequestCancelled => "cancel-request",
            FriendNoteKind::RemovedYou => "removed",
            FriendNoteKind::Ping => "ping",
            FriendNoteKind::Here => "here",
            FriendNoteKind::Wave => "wave",
            FriendNoteKind::Waiting => "waiting",
            FriendNoteKind::Profile => "profile",
            FriendNoteKind::Chat => "chat",
            FriendNoteKind::Stream => "stream",
            FriendNoteKind::Reaction => "react",
            FriendNoteKind::Device => "device",
            FriendNoteKind::GroupInvite => "group-invite",
            FriendNoteKind::GroupChat => "group-chat",
            FriendNoteKind::GroupReaction => "group-react",
            FriendNoteKind::GroupLeave => "group-leave",
            FriendNoteKind::ChatEdit => "chat-edit",
            FriendNoteKind::GroupChatEdit => "group-chat-edit",
            FriendNoteKind::VideoCall => "video-call",
        };
        let dto = NoteDto {
            k: Some(kind_str.to_string()),
            f: Some(note.from.clone()),
            t: note.sent,
            s: note.secret.as_ref().map(|s| STANDARD.encode(s)),
            c: note.code.clone(),
            r: note.request_id.clone(),
            a: note.accepted,
            u: note.profile.as_ref().and_then(|p| p.status.clone()),
            o: note.profile.as_ref().and_then(|p| p.color.clone()),
            p: note
                .profile
                .as_ref()
                .and_then(|p| p.picture.as_ref())
                .map(|pic| STANDARD.encode(pic)),
            m: note.text.as_ref().map(|w| STANDARD.encode(w.as_bytes())),
            i: note.message_id.clone(),
            y: note.activity.as_ref().map(|a| a.kind.clone()),
            v: note.activity.as_ref().map(|a| a.title.clone()),
            w: note.activity.as_ref().and_then(|a| a.detail.clone()),
            z: note.activity.as_ref().map(|a| a.since),
            q: note.trophies,
            g: if note.gif.is_some() { Some(true) } else { None },
            x: note.invite.clone(),
            d: note.device.clone(),
            n: note.for_device.clone(),
            h: if note.query == Some(true) {
                Some(true)
            } else {
                None
            },
            j: if with_nonce {
                Some(Self::clean_nonce(note.nonce.as_deref()).unwrap_or_else(Self::new_note_nonce))
            } else {
                None
            },
            b: Some(Self::CLIENT_MARKER.to_string()),
            e: note.group_id.clone(),
        };
        Self::seal_dto(me, to, &dto)
    }

    /// Seals a note with an arbitrary kind string (for testing unknown/legacy kinds).
    pub fn seal_kind(
        me: &FriendIdentity,
        to: &Friend,
        kind: &str,
        from: &str,
        sent: i64,
    ) -> Result<String, SharingError> {
        let dto = NoteDto {
            k: Some(kind.to_string()),
            f: Some(from.to_string()),
            t: sent,
            j: Some(Self::new_note_nonce()),
            b: Some(Self::CLIENT_MARKER.to_string()),
            ..Default::default()
        };
        Self::seal_dto(me, to, &dto)
    }

    /// Test helper: seals an arbitrary raw JSON payload as a `wnf1` note.
    pub fn seal_raw_for_tests(
        me: &FriendIdentity,
        to: &Friend,
        json_payload: &str,
    ) -> Result<String, SharingError> {
        let mut plain = Zeroizing::new(json_payload.as_bytes().to_vec());
        Self::seal_plain(me, to, &mut plain)
    }

    fn seal_dto(
        me: &FriendIdentity,
        to: &Friend,
        dto: &NoteDto,
    ) -> Result<String, SharingError> {
        let mut plain = Zeroizing::new(serde_json::to_vec(dto)?);
        Self::seal_plain(me, to, &mut plain)
    }

    fn seal_plain(
        me: &FriendIdentity,
        to: &Friend,
        plain: &mut Zeroizing<Vec<u8>>,
    ) -> Result<String, SharingError> {
        let (shared, _) = Self::shared_key(me.private_key(), &to.key)?;
        let unbound = UnboundKey::new(&AES_256_GCM, shared.as_ref())
            .map_err(|_| SharingError::InvalidInput("invalid shared key".into()))?;
        let aes = LessSafeKey::new(unbound);

        let mut nonce = [0u8; Self::NONCE_SIZE];
        rand::rng().fill_bytes(&mut nonce);
        let tag = aes
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(to.topic.as_bytes()),
                plain.as_mut_slice(),
            )
            .map_err(|_| SharingError::InvalidInput("seal failed".into()))?;

        let mut sealed = Vec::with_capacity(Self::NONCE_SIZE + Self::TAG_SIZE + plain.len());
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(tag.as_ref());
        sealed.extend_from_slice(plain.as_slice());

        Ok(format!(
            "{}{} {}",
            Self::PREFIX,
            me.public_key,
            base64url_encode(&sealed)
        ))
    }

    pub fn open(me: &FriendIdentity, text: &str) -> Option<(FriendNote, String)> {
        Self::open_in(
            me,
            text,
            &InboxEndpoints::default(),
            SecurityGuards::allow_loopback_for_tests(),
        )
    }

    pub fn open_in(
        me: &FriendIdentity,
        text: &str,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
    ) -> Option<(FriendNote, String)> {
        if !text.starts_with(Self::PREFIX) || text.encode_utf16().count() > 4096 {
            return None;
        }
        let rest = &text[Self::PREFIX.len()..];
        let mut split = rest.split(' ');
        let sender_b64 = split.next()?;
        let sealed_b64 = split.next()?;
        if split.next().is_some() {
            return None;
        }

        let sealed = SharingGuards::from_base64_url(sealed_b64)?;
        if sealed.len() < Self::NONCE_SIZE + Self::TAG_SIZE + 2 {
            return None;
        }
        let nonce_arr: [u8; Self::NONCE_SIZE] = sealed[..Self::NONCE_SIZE].try_into().ok()?;
        let tag_slice = &sealed[Self::NONCE_SIZE..Self::NONCE_SIZE + Self::TAG_SIZE];
        let mut ct = Zeroizing::new(sealed[Self::NONCE_SIZE + Self::TAG_SIZE..].to_vec());

        let (shared, canonical_sender) = Self::shared_key(me.private_key(), sender_b64).ok()?;
        let unbound = UnboundKey::new(&AES_256_GCM, shared.as_ref()).ok()?;
        let aes = LessSafeKey::new(unbound);

        let plain = aes
            .open_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce_arr),
                Aad::from(me.topic.as_bytes()),
                tag_slice,
                &mut ct,
            )
            .ok()?;

        let dto: NoteDto = serde_json::from_slice(plain).ok()?;
        // Positive client check: reject explicit non-Holm markers; optionally require Holm marker strictly.
        if let Some(ref marker) = dto.b
            && marker != Self::CLIENT_MARKER
        {
            return None;
        }
        if Self::require_client_marker() && dto.b.as_deref() != Some(Self::CLIENT_MARKER) {
            return None;
        }
        // Reject HolyNotch / HolmBridge signatures that genuine Holm never sends.
        if dto.k.as_deref() == Some("response")
            && dto.c.as_deref().is_some_and(|c| !c.is_empty())
        {
            return None;
        }
        if dto.k.as_deref() == Some("device")
            && dto
                .y
                .as_deref()
                .is_some_and(|y| y.eq_ignore_ascii_case("phone"))
        {
            return None;
        }
        let from = SharingGuards::strip_unsafe_text(dto.f.as_deref(), false, true);
        let mut from = from.trim().to_string();
        if from.encode_utf16().count() > 40 {
            // The C# build cuts at 40 UTF-16 units.
            let mut units = 0;
            from = from
                .chars()
                .take_while(|c| {
                    units += c.len_utf16();
                    units <= 40
                })
                .collect::<String>()
                .trim()
                .to_string();
        }

        let mut note = match dto.k.as_deref()? {
            "files" => {
                let s = dto.s.as_deref()?;
                let secret = STANDARD.decode(s).ok()?;
                if secret.len() != ShareCode::SECRET_LENGTH {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::Files, from, dto.t);
                n.secret = Some(secret);
                n
            }
            "added" => {
                let card = FriendIdentity::parse_friend_code_in(
                    dto.c.as_deref(),
                    endpoints,
                    allow_loopback,
                )?;
                if card.key != canonical_sender {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::AddedYou, from, dto.t);
                n.code = dto.c;
                n
            }
            "request" => {
                let card = FriendIdentity::parse_friend_code_in(
                    dto.c.as_deref(),
                    endpoints,
                    allow_loopback,
                )?;
                if card.key != canonical_sender {
                    return None;
                }
                let req_id = dto.r.as_deref()?;
                if !is_guid_n(req_id) {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::FriendRequest, from, dto.t);
                n.code = dto.c;
                n.request_id = dto.r;
                n.invite = if FriendInvite::is_proof(dto.x.as_deref()) {
                    dto.x
                } else {
                    None
                };
                n
            }
            "response" => {
                let req_id = dto.r.as_deref()?;
                if !is_guid_n(req_id) {
                    return None;
                }
                let accepted = dto.a?;
                let mut n = FriendNote::new(FriendNoteKind::FriendResponse, from, dto.t);
                n.request_id = dto.r;
                n.accepted = Some(accepted);
                n
            }
            "cancel-request" => {
                let card = FriendIdentity::parse_friend_code_in(
                    dto.c.as_deref(),
                    endpoints,
                    allow_loopback,
                )?;
                if card.key != canonical_sender {
                    return None;
                }
                let req_id = dto.r.as_deref()?;
                if !is_guid_n(req_id) {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::FriendRequestCancelled, from, dto.t);
                n.code = dto.c;
                n.request_id = dto.r;
                n
            }
            "removed" => FriendNote::new(FriendNoteKind::RemovedYou, from, dto.t),
            "ping" => {
                let mut n = FriendNote::new(FriendNoteKind::Ping, from, dto.t);
                n.activity = FriendActivity::from(
                    dto.y.as_deref(),
                    dto.v.as_deref(),
                    dto.w.as_deref(),
                    dto.z.unwrap_or(0),
                );
                n.trophies = valid_trophies(dto.q);
                n
            }
            "here" => {
                let mut n = FriendNote::new(FriendNoteKind::Here, from, dto.t);
                n.activity = FriendActivity::from(
                    dto.y.as_deref(),
                    dto.v.as_deref(),
                    dto.w.as_deref(),
                    dto.z.unwrap_or(0),
                );
                n.trophies = valid_trophies(dto.q);
                n
            }
            "wave" => FriendNote::new(FriendNoteKind::Wave, from, dto.t),
            "waiting" => FriendNote::new(FriendNoteKind::Waiting, from, dto.t),
            "profile" => {
                let prof = profile_of(&from, &dto);
                let mut n = FriendNote::new(FriendNoteKind::Profile, from, dto.t);
                n.profile = Some(prof);
                n
            }
            "stream" => {
                let s = dto.s.as_deref()?;
                let secret = STANDARD.decode(s).ok()?;
                if secret.len() != ShareCode::SECRET_LENGTH {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::Stream, from, dto.t);
                n.secret = Some(secret);
                n
            }
            "video-call" => {
                let s = dto.s.as_deref()?;
                let secret = STANDARD.decode(s).ok()?;
                if secret.len() != ShareCode::SECRET_LENGTH {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::VideoCall, from, dto.t);
                n.secret = Some(secret);
                n
            }
            "chat" => {
                let decoded = ChatText::from_note(dto.m.as_deref())?;
                let message = ChatText::clean(Some(&decoded))?;
                let msg_id = dto.i.as_deref()?;
                if !is_guid_n(msg_id) {
                    return None;
                }
                let gif = if dto.g == Some(true) {
                    clean_gif_url(Some(&message))
                } else {
                    None
                };
                let mut n = FriendNote::new(FriendNoteKind::Chat, from, dto.t);
                n.code = dto.c.filter(|c| c.encode_utf16().count() <= 200);
                n.text = Some(message);
                n.message_id = dto.i;
                n.gif = gif;
                n
            }
            "react" => {
                let msg_id = dto.i.as_deref()?;
                if !is_guid_n(msg_id) {
                    return None;
                }
                let reaction = match dto.m.as_deref() {
                    None => None,
                    Some(m_b64) => {
                        let decoded = ChatText::from_note(Some(m_b64))?;
                        let clean = ChatReaction::clean(Some(&decoded))?;
                        Some(clean)
                    }
                };
                let mut n = FriendNote::new(FriendNoteKind::Reaction, from, dto.t);
                n.code = dto.c.filter(|c| c.encode_utf16().count() <= 200);
                n.text = reaction;
                n.message_id = dto.i;
                n
            }
            "device" => {
                if !OwnDevice::is_id(dto.d.as_deref()) {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::Device, from, dto.t);
                n.query = if dto.h == Some(true) {
                    Some(true)
                } else {
                    None
                };
                n
            }
            "group-invite" => {
                let grp_id = dto.e.as_deref()?;
                if !ChatGroup::is_id(Some(grp_id)) {
                    return None;
                }
                let invite_json =
                    decode_bounded_utf8(dto.m.as_deref(), GroupInvite::MAX_PART_BYTES)?;
                if invite_json.is_empty() {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::GroupInvite, from, dto.t);
                n.text = Some(invite_json);
                n.group_id = dto.e;
                n
            }
            "group-chat" => {
                let grp_id = dto.e.as_deref()?;
                if !ChatGroup::is_id(Some(grp_id)) {
                    return None;
                }
                let msg_id = dto.i.as_deref()?;
                if !is_guid_n(msg_id) {
                    return None;
                }
                let decoded = ChatText::from_note(dto.m.as_deref())?;
                let message = ChatText::clean(Some(&decoded))?;
                let gif = if dto.g == Some(true) {
                    clean_gif_url(Some(&message))
                } else {
                    None
                };
                let mut n = FriendNote::new(FriendNoteKind::GroupChat, from, dto.t);
                n.text = Some(message);
                n.message_id = dto.i;
                n.gif = gif;
                n.group_id = dto.e;
                n
            }
            "group-react" => {
                let grp_id = dto.e.as_deref()?;
                if !ChatGroup::is_id(Some(grp_id)) {
                    return None;
                }
                let msg_id = dto.i.as_deref()?;
                if !is_guid_n(msg_id) {
                    return None;
                }
                let reaction = match dto.m.as_deref() {
                    None => None,
                    Some(m_b64) => {
                        let decoded = ChatText::from_note(Some(m_b64))?;
                        let clean = ChatReaction::clean(Some(&decoded))?;
                        Some(clean)
                    }
                };
                let mut n = FriendNote::new(FriendNoteKind::GroupReaction, from, dto.t);
                n.text = reaction;
                n.message_id = dto.i;
                n.group_id = dto.e;
                n
            }
            "group-leave" => {
                let grp_id = dto.e.as_deref()?;
                if !ChatGroup::is_id(Some(grp_id)) {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::GroupLeave, from, dto.t);
                n.group_id = dto.e;
                n
            }
            "chat-edit" => {
                let decoded = ChatText::from_note(dto.m.as_deref())?;
                let edited_text = ChatText::clean(Some(&decoded))?;
                let msg_id = dto.i.as_deref()?;
                if !is_guid_n(msg_id) {
                    return None;
                }
                let mut n = FriendNote::new(FriendNoteKind::ChatEdit, from, dto.t);
                n.code = dto.c.filter(|c| c.encode_utf16().count() <= 200);
                n.text = Some(edited_text);
                n.message_id = dto.i;
                n
            }
            "group-chat-edit" => {
                let grp_id = dto.e.as_deref()?;
                if !ChatGroup::is_id(Some(grp_id)) {
                    return None;
                }
                let msg_id = dto.i.as_deref()?;
                if !is_guid_n(msg_id) {
                    return None;
                }
                let decoded = ChatText::from_note(dto.m.as_deref())?;
                let edited_text = ChatText::clean(Some(&decoded))?;
                let mut n = FriendNote::new(FriendNoteKind::GroupChatEdit, from, dto.t);
                n.text = Some(edited_text);
                n.message_id = dto.i;
                n.group_id = dto.e;
                n
            }
            _ => return None,
        };

        note.device = dto.d.filter(|d| OwnDevice::is_id(Some(d)));
        note.for_device = dto.n.filter(|n_id| OwnDevice::is_id(Some(n_id)));
        note.nonce = Self::clean_nonce(dto.j.as_deref());
        Some((note, canonical_sender))
    }
}

fn decode_bounded_utf8(base64_str: Option<&str>, max_bytes: usize) -> Option<String> {
    let b64 = base64_str?;
    if b64.encode_utf16().count() > max_bytes.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(b64).ok()?;
    if bytes.len() <= max_bytes {
        Some(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        None
    }
}

fn valid_trophies(count: Option<i32>) -> Option<i32> {
    count.filter(|c| (0..=10_000).contains(c))
}

fn profile_of(from: &str, dto: &NoteDto) -> FriendProfile {
    let max_b64 = FriendProfile::MAX_PICTURE_BYTES.div_ceil(3) * 4;
    let picture = dto
        .p
        .as_deref()
        .filter(|p| p.encode_utf16().count() <= max_b64)
        .and_then(|p| STANDARD.decode(p).ok())
        .filter(|b| FriendProfile::is_picture(Some(b)));
    FriendProfile {
        name: FriendProfile::clean_text(Some(from), FriendProfile::MAX_NAME).unwrap_or_default(),
        status: FriendProfile::clean_text(dto.u.as_deref(), FriendProfile::MAX_STATUS),
        color: FriendProfile::clean_color(dto.o.as_deref()),
        picture,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::crypto::new_guid_n;
    use aws_lc_rs::agreement::EphemeralPrivateKey;
    use aws_lc_rs::rand::SystemRandom;
    use der::{Decode, Encode};
    use spki::{AlgorithmIdentifierRef, ObjectIdentifier, SubjectPublicKeyInfoRef};

    #[test]
    fn canonical_p256_keys_normalize_padding_and_base64_variants() {
        use base64::Engine;
        let alice = FriendIdentity::create("Alice", None).unwrap();
        let bob = FriendIdentity::create("Bob", None).unwrap();
        let spki = super::super::crypto::base64url_decode(&alice.public_key).unwrap();
        let canonical = alice.public_key.clone();
        let standard_b64 = base64::engine::general_purpose::STANDARD.encode(&spki);
        let padded_url = format!("{canonical}==");

        for variant in [&canonical, &standard_b64, &padded_url] {
            assert_eq!(
                SharingGuards::try_canonicalize_p256_key(Some(variant)).as_deref(),
                Some(canonical.as_str()),
                "{variant}"
            );
        }

        // Safety numbers match regardless of padding/variant.
        assert_eq!(
            super::super::chat_crypto::ChatCrypto::safety_number(&canonical, &bob.public_key),
            super::super::chat_crypto::ChatCrypto::safety_number(&padded_url, &bob.public_key)
        );

        // A padded sender key from a legacy sender still opens, and comes out canonical.
        let now = jiff::Timestamp::now().as_second();
        let sealed = FriendNotes::seal(
            &alice,
            &bob.as_friend(),
            &FriendNote::new(FriendNoteKind::Wave, "Alice", now),
        )
        .unwrap();
        let parts: Vec<&str> = sealed.split(' ').collect();
        let padded_note = format!("{} {}== {}", parts[0], parts[1], parts[2]);
        let (_, sender) = FriendNotes::open(&bob, &padded_note).unwrap();
        assert_eq!(sender, canonical);
    }

    #[test]
    fn inbox_for_matches_csharp_vector() {
        assert_eq!(
            FriendIdentity::inbox_for(&"o".repeat(43)),
            "wnf-zhz2d6o4y72a2pia7ohfmpfsrb"
        );
    }

    #[test]
    fn relay_read_token_v2_and_legacy_v1_vectors() {
        use super::super::crypto::import_p256_private_pkcs8;
        let fresh = FriendIdentity::create("Lena", None).unwrap();
        assert_eq!(fresh.topic, FriendIdentity::inbox_for(&fresh.relay_read_token));
        assert_eq!(fresh.relay_read_token.len(), 43);

        let key = generate_p256_keypair().unwrap();
        let legacy_topic = format!("wnf-{}", "a".repeat(26));
        let old = FriendIdentity::new("Max", &legacy_topic, None, key).unwrap();
        assert_ne!(old.topic, FriendIdentity::inbox_for(&old.relay_read_token));
        assert_eq!(old.relay_read_token.len(), 43);
        // Verify deterministic v1 HMAC
        let key2 = import_p256_private_pkcs8(&old.export_pkcs8().unwrap()).unwrap();
        let old2 = FriendIdentity::new("Max", &legacy_topic, None, key2).unwrap();
        assert_eq!(old.relay_read_token, old2.relay_read_token);
    }

    fn build_card(name: &str, topic: &str, key_b64: &str, server: Option<&str>) -> String {
        let card = CodeCard {
            n: Some(name.to_string()),
            t: Some(topic.to_string()),
            k: Some(key_b64.to_string()),
            s: server.map(str::to_string),
        };
        format!(
            "WNF1.{}",
            base64url_encode(&serde_json::to_vec(&card).unwrap())
        )
    }

    #[test]
    fn friend_code_round_trip_and_security_rejections() {
        let ep = InboxEndpoints::default();
        let id = FriendIdentity::create("Lena", Some(&ep.relay_server)).unwrap();
        let code = id.friend_code();
        let wrapped = format!("Add me on Holm: {code} (valid)");
        let parsed = FriendIdentity::parse_friend_code_in(Some(&wrapped), &ep, false).unwrap();
        assert_eq!(parsed.name, "Lena");
        assert_eq!(parsed.topic, id.topic);
        assert_eq!(parsed.key, id.public_key);
        assert_eq!(parsed.server.as_deref(), Some(ep.relay_server.as_str()));

        // > 10,000 UTF-16 code unit DoS guard
        let big = format!("{}{code}", "a".repeat(10_000));
        assert!(FriendIdentity::find_friend_code(Some(&big)).is_none());

        // Bad topics
        assert!(
            FriendIdentity::parse_friend_code_in(
                Some(&build_card("Lena", "bad/topic", &id.public_key, None)),
                &ep,
                false
            )
            .is_none()
        );
        assert!(
            FriendIdentity::parse_friend_code_in(
                Some(&build_card("Lena", &"a".repeat(65), &id.public_key, None)),
                &ep,
                false
            )
            .is_none()
        );

        // Non-P-256 key (secp256k1 SPKI)
        let secp256k1 = [
            0x30, 0x56, 0x30, 0x10, 0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01, 0x06,
            0x05, 0x2B, 0x81, 0x04, 0x00, 0x0A, 0x03, 0x42, 0x00, 0x04, 0x79, 0xBE, 0x66, 0x7E,
            0xF9, 0xDC, 0xBB, 0xAC, 0x55, 0xA0, 0x62, 0x95, 0xCE, 0x87, 0x0B, 0x07, 0x02, 0x9B,
            0xFC, 0xDB, 0x2D, 0xCE, 0x28, 0xD9, 0x59, 0xF2, 0x81, 0x5B, 0x16, 0xF8, 0x17, 0x98,
            0x48, 0x3A, 0xDA, 0x77, 0x26, 0xA3, 0xC4, 0x65, 0x5D, 0xA4, 0xFB, 0xFC, 0x0E, 0x11,
            0x08, 0xA8, 0xFD, 0x17, 0xB4, 0x48, 0xA6, 0x85, 0x54, 0x19, 0x9C, 0x47, 0xD0, 0x8F,
            0xFB, 0x10, 0xD4, 0xB8,
        ];
        assert!(
            FriendIdentity::parse_friend_code_in(
                Some(&build_card(
                    "Evil",
                    "wnf-abcdef123456",
                    &base64url_encode(&secp256k1),
                    None
                )),
                &ep,
                false
            )
            .is_none()
        );

        // P-384 SPKI rejected
        let p384_ephem =
            EphemeralPrivateKey::generate(&aws_lc_rs::agreement::ECDH_P384, &SystemRandom::new())
                .unwrap();
        let p384_pub = p384_ephem.compute_public_key().unwrap();
        let alg = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
        let curve = ObjectIdentifier::new_unwrap("1.3.132.0.34");
        let mut curve_buf = [0u8; 32];
        let curve_der = curve.encode_to_slice(&mut curve_buf).unwrap();
        let info = SubjectPublicKeyInfoRef {
            algorithm: AlgorithmIdentifierRef {
                oid: alg,
                parameters: Some(der::AnyRef::from_der(curve_der).unwrap()),
            },
            subject_public_key: der::asn1::BitStringRef::from_bytes(p384_pub.as_ref()).unwrap(),
        };
        let mut p384_buf = [0u8; 256];
        let p384_spki = info.encode_to_slice(&mut p384_buf).unwrap();
        assert!(
            FriendIdentity::parse_friend_code_in(
                Some(&build_card(
                    "P384",
                    "wnf-abcdef123456",
                    &base64url_encode(p384_spki),
                    None
                )),
                &ep,
                false
            )
            .is_none()
        );

        // Unsafe / loopback servers rejected when allow_loopback == false
        for bad in [
            "http://relay.holmnotch.ch",
            "http://127.0.0.1:8080",
            "https://localhost",
            "https://192.168.1.5",
            "https://10.0.0.1",
            "https://169.254.169.254",
            "https://mybox.local",
            "https://user:pass@relay.holmnotch.ch",
            "https://relay.holmnotch.ch?q=1",
        ] {
            assert!(
                FriendIdentity::parse_friend_code_in(
                    Some(&build_card("Bad", "wnf-abcdef123456", &id.public_key, Some(bad))),
                    &ep,
                    false
                )
                .is_none(),
                "expected rejection for {bad}"
            );
        }
    }

    #[test]
    fn friend_profile_clean_text_graphemes_color_picture_and_version() {
        let family = "👨‍👩‍👧";
        let input = format!(" {}a\x07 ", family.repeat(5));
        // max = 5 graphemes: 5 family emojis, 'a' dropped
        assert_eq!(
            FriendProfile::clean_text(Some(&input), 5).as_deref(),
            Some(family.repeat(5).as_str())
        );
        assert!(FriendProfile::clean_text(Some(" \x00\x01 "), 10).is_none());

        assert_eq!(
            FriendProfile::clean_color(Some("#ab12ef")).as_deref(),
            Some("#AB12EF")
        );
        assert!(FriendProfile::clean_color(Some("#12345")).is_none());
        assert!(FriendProfile::clean_color(Some("123456")).is_none());

        let jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 1, 2, 3, 4];
        let png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0];
        let too_small = vec![0xFF, 0xD8, 0xFF, 0xE0];
        let too_big = vec![0xFFu8; FriendProfile::MAX_PICTURE_BYTES + 1];
        assert!(FriendProfile::is_picture(Some(&jpg)));
        assert!(FriendProfile::is_picture(Some(&png)));
        assert!(!FriendProfile::is_picture(Some(&too_small)));
        assert!(!FriendProfile::is_picture(Some(&too_big)));

        let p1 = FriendProfile {
            name: "Lena".into(),
            status: Some("focus".into()),
            color: Some("#112233".into()),
            picture: Some(jpg.clone()),
        };
        let p2 = p1.clone();
        assert_eq!(p1.version().len(), 22);
        assert_eq!(p1.version(), p2.version());
        let mut p3 = p1.clone();
        p3.status = Some("away".into());
        assert_ne!(p1.version(), p3.version());
    }

    #[test]
    fn friend_notes_all_15_kinds_round_trip_and_edge_cases() {
        let ep = InboxEndpoints::default();
        let alice = FriendIdentity::create_in("Alice", Some(&ep.relay_server), ep.clone()).unwrap();
        let bob = FriendIdentity::create_in("Bob", Some(&ep.relay_server), ep.clone()).unwrap();
        let eve = FriendIdentity::create_in("Eve", Some(&ep.relay_server), ep.clone()).unwrap();

        let to_bob = bob.as_friend();
        let to_alice = alice.as_friend();
        let req_id = new_guid_n();
        let msg_id = new_guid_n();
        let dev_id = OwnDevice::new_id();
        let target_dev = OwnDevice::new_id();
        let secret = ShareCode::new_secret().to_vec();
        let proof = FriendInvite::proof("HOLM-7KQ2-X9XF-4M8P-2RTV");
        let pic = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2];

        let mut notes = Vec::new();
        let mut n = FriendNote::new(FriendNoteKind::Files, "Alice", 100);
        n.secret = Some(secret.clone());
        notes.push(n);

        let mut n = FriendNote::new(FriendNoteKind::AddedYou, "Alice", 101);
        n.code = Some(alice.friend_code());
        notes.push(n);

        let mut n = FriendNote::new(FriendNoteKind::FriendRequest, "Alice", 102);
        n.code = Some(alice.friend_code());
        n.request_id = Some(req_id.clone());
        n.invite = Some(proof.clone());
        notes.push(n);

        let mut n = FriendNote::new(FriendNoteKind::FriendResponse, "Alice", 103);
        n.request_id = Some(req_id.clone());
        n.accepted = Some(true);
        notes.push(n);

        let mut n = FriendNote::new(FriendNoteKind::FriendRequestCancelled, "Alice", 104);
        n.code = Some(alice.friend_code());
        n.request_id = Some(req_id.clone());
        notes.push(n);

        notes.push(FriendNote::new(FriendNoteKind::RemovedYou, "Alice", 105));

        let mut n = FriendNote::new(FriendNoteKind::Ping, "Alice", 106);
        n.activity = FriendActivity::from(Some("music"), Some("Song"), Some("Artist"), 99);
        n.trophies = Some(42);
        notes.push(n);

        let mut n = FriendNote::new(FriendNoteKind::Here, "Alice", 107);
        n.activity = FriendActivity::from(Some("game"), Some("Hades"), None, 50);
        n.trophies = Some(7);
        notes.push(n);

        notes.push(FriendNote::new(FriendNoteKind::Wave, "Alice", 108));
        notes.push(FriendNote::new(FriendNoteKind::Waiting, "Alice", 109));

        let mut n = FriendNote::new(FriendNoteKind::Profile, "Alice", 110);
        n.profile = Some(FriendProfile {
            name: "Alice".into(),
            status: Some("coding".into()),
            color: Some("#FF00AA".into()),
            picture: Some(pic),
        });
        notes.push(n);

        let mut n = FriendNote::new(FriendNoteKind::Stream, "Alice", 111);
        n.secret = Some(secret);
        notes.push(n);

        let mut n = FriendNote::new(FriendNoteKind::Chat, "Alice", 112);
        n.text = Some("https://media.giphy.com/media/abc/giphy.gif".into());
        n.message_id = Some(msg_id.clone());
        n.gif = Some("https://media.giphy.com/media/abc/giphy.gif".into());
        notes.push(n);

        let mut n = FriendNote::new(FriendNoteKind::Reaction, "Alice", 113);
        n.text = Some("🔥".into());
        n.message_id = Some(msg_id);
        notes.push(n);

        let mut n = FriendNote::new(FriendNoteKind::Device, "Alice", 114);
        n.device = Some(dev_id.clone());
        n.for_device = Some(target_dev.clone());
        n.query = Some(true);
        n.nonce = Some("customNonce123".into());
        notes.push(n);

        for note in &notes {
            let target = if note.kind == FriendNoteKind::Device {
                &to_alice
            } else {
                &to_bob
            };
            let recipient = if note.kind == FriendNoteKind::Device {
                &alice
            } else {
                &bob
            };
            let sealed = FriendNotes::seal(&alice, target, note).unwrap();
            let (opened, sender) = FriendNotes::open_in(recipient, &sealed, &ep, false).unwrap();
            assert_eq!(sender, alice.public_key);
            assert_eq!(opened.kind, note.kind);
            assert_eq!(opened.sent, note.sent);
            assert!(opened.nonce.is_some());
            if note.kind == FriendNoteKind::Device {
                assert_eq!(opened.device.as_deref(), Some(dev_id.as_str()));
                assert_eq!(opened.for_device.as_deref(), Some(target_dev.as_str()));
                assert_eq!(opened.query, Some(true));
                assert_eq!(opened.nonce.as_deref(), Some("customNonce123"));
            }
        }

        // Topic AAD swap fails (sealed for Bob's topic, opened by Bob with a modified topic)
        let sealed_for_bob = FriendNotes::seal(&alice, &to_bob, &notes[0]).unwrap();
        let mut bob_wrong_topic = bob.clone();
        bob_wrong_topic.topic = "wnf-wrongtopic12345678901234".to_string();
        assert!(FriendNotes::open_in(&bob_wrong_topic, &sealed_for_bob, &ep, false).is_none());

        // Bit-flip fails
        let mut flipped = sealed_for_bob.clone();
        let tail = if flipped.ends_with('A') { 'B' } else { 'A' };
        flipped.pop();
        flipped.push(tail);
        assert!(FriendNotes::open_in(&bob, &flipped, &ep, false).is_none());

        // Spoofed Code (card.key != sender) rejected for added/request/cancel-request
        let mut spoof = FriendNote::new(FriendNoteKind::AddedYou, "Alice", 200);
        spoof.code = Some(eve.friend_code());
        let sealed_spoof = FriendNotes::seal(&alice, &to_bob, &spoof).unwrap();
        assert!(FriendNotes::open_in(&bob, &sealed_spoof, &ep, false).is_none());

        // Legacy "phone" kind returns None silently
        let legacy = FriendNotes::seal_kind(&alice, &to_alice, "phone", "Old Phone", 300).unwrap();
        assert!(FriendNotes::open_in(&alice, &legacy, &ep, false).is_none());

        // Bad Device id rejected
        let mut bad_dev = FriendNote::new(FriendNoteKind::Device, "Laptop", 301);
        bad_dev.device = Some("not-an-id".into());
        let sealed_bad_dev = FriendNotes::seal(&alice, &to_alice, &bad_dev).unwrap();
        assert!(FriendNotes::open_in(&alice, &sealed_bad_dev, &ep, false).is_none());
    }

    #[test]
    fn blocked_fork_servers_cards_bridge_notes_and_client_markers() {
        for (srv, blocked) in [
            (Some("https://holynotch.62-83-85-236.sslip.io"), true),
            (Some("https://holynotch.elifox.ch"), true),
            (Some("https://sites.elifox.ch/holynotch"), true),
            (Some("https://elifox.ch"), true),
            (Some("https://62-83-85-236.sslip.io"), true),
            (Some("https://relay.holmnotch.ch"), false),
            (Some("https://ntfy.sh"), false),
            (None, false),
        ] {
            assert_eq!(FriendIdentity::is_blocked_server(srv), blocked, "srv={srv:?}");
        }

        let ep = InboxEndpoints::default();
        let fork = FriendIdentity::create_in("Fork", Some("https://holynotch.62-83-85-236.sslip.io"), ep.clone()).unwrap();
        assert!(FriendIdentity::parse_friend_code_in(Some(&fork.friend_code()), &ep, false).is_none());
        let elifox = FriendIdentity::create_in("Fork", Some("https://api.elifox.ch"), ep.clone()).unwrap();
        assert!(FriendIdentity::parse_friend_code_in(Some(&elifox.friend_code()), &ep, false).is_none());

        let genuine = FriendIdentity::create_in("Holm", Some(FriendIdentity::RELAY_SERVER), ep.clone()).unwrap();
        let parsed = FriendIdentity::parse_friend_code_in(Some(&genuine.friend_code()), &ep, false).unwrap();
        assert_eq!(parsed.server.as_deref(), Some(FriendIdentity::RELAY_SERVER));

        // HolmBridge FriendResponse carrying Code (C) is rejected; genuine FriendResponse opens.
        let req_id = new_guid_n();
        let bridge_json = serde_json::json!({
            "K": "response",
            "F": "Bridge",
            "T": 1_764_280_000i64,
            "C": fork.friend_code(),
            "R": req_id,
            "A": true,
            "J": "nonce12345678",
        })
        .to_string();
        let sealed_bridge = FriendNotes::seal_raw_for_tests(&fork, &genuine.as_friend(), &bridge_json).unwrap();
        assert!(FriendNotes::open_in(&genuine, &sealed_bridge, &ep, false).is_none());

        let mut genuine_resp = FriendNote::new(FriendNoteKind::FriendResponse, "Noah", 1_764_280_000);
        genuine_resp.request_id = Some(req_id);
        genuine_resp.accepted = Some(true);
        let sealed_genuine = FriendNotes::seal(&fork, &genuine.as_friend(), &genuine_resp).unwrap();
        let (opened_resp, _) = FriendNotes::open_in(&genuine, &sealed_genuine, &ep, false).unwrap();
        assert_eq!(opened_resp.kind, FriendNoteKind::FriendResponse);
        assert_eq!(opened_resp.accepted, Some(true));

        // Explicit non-Holm client marker B and fork phone device marker Y="phone" are rejected.
        let now = 1_764_280_000i64;
        let msg_id = new_guid_n();
        let non_holm = FriendNotes::seal_raw_for_tests(
            &fork,
            &genuine.as_friend(),
            &serde_json::json!({"K":"wave","F":"Fork","T":now,"B":"holynotch","J":"nonce12345678"}).to_string(),
        )
        .unwrap();
        assert!(FriendNotes::open_in(&genuine, &non_holm, &ep, false).is_none());

        let phone_dev = FriendNotes::seal_raw_for_tests(
            &fork,
            &genuine.as_friend(),
            &serde_json::json!({"K":"device","F":"Phone","T":now,"D":"0123456789abcdef0123456789abcdef","Y":"phone","J":"nonce12345678"}).to_string(),
        )
        .unwrap();
        assert!(FriendNotes::open_in(&genuine, &phone_dev, &ep, false).is_none());

        // Holm's own reaction echo (C carries friend's key) still opens.
        let own_echo = FriendNotes::seal_raw_for_tests(
            &fork,
            &genuine.as_friend(),
            &serde_json::json!({"K":"react","F":"Fork","T":now,"I":msg_id,"C":"extra","J":"nonce12345678"}).to_string(),
        )
        .unwrap();
        assert!(FriendNotes::open_in(&genuine, &own_echo, &ep, false).is_some());

        // Strict marker mode rejects unmarked legacy notes, accepts marked Holm notes.
        let _lock = TEST_CLIENT_MARKER_LOCK.lock().unwrap();
        let wave_sealed = FriendNotes::seal(&fork, &genuine.as_friend(), &FriendNote::new(FriendNoteKind::Wave, "Noah", now)).unwrap();
        let legacy_unmarked = FriendNotes::seal_raw_for_tests(
            &fork,
            &genuine.as_friend(),
            &serde_json::json!({"K":"wave","F":"OldHolm","T":now,"J":"nonce12345678"}).to_string(),
        )
        .unwrap();
        assert!(FriendNotes::open_in(&genuine, &wave_sealed, &ep, false).is_some());
        assert!(FriendNotes::open_in(&genuine, &legacy_unmarked, &ep, false).is_some());

        FriendNotes::set_require_client_marker(true);
        let marked_ok = FriendNotes::open_in(&genuine, &wave_sealed, &ep, false).is_some();
        let unmarked_ok = FriendNotes::open_in(&genuine, &legacy_unmarked, &ep, false).is_some();
        FriendNotes::set_require_client_marker(false);
        assert!(marked_ok);
        assert!(!unmarked_ok);
    }

    #[test]
    fn replay_id_canonical_padding_and_plausible_sent_times_and_own_chat_sync_round_trip() {
        let ep = InboxEndpoints::default();
        let noah = FriendIdentity::create_in("Noah", None, ep.clone()).unwrap();
        let lena = FriendIdentity::create_in("Lena", None, ep.clone()).unwrap();
        let friend_id = FriendIdentity::create_in("Friend", None, ep.clone()).unwrap();
        let now = 1_764_280_000i64;

        let mut note = FriendNote::new(FriendNoteKind::Chat, "Noah", now);
        note.text = Some("hi".into());
        note.message_id = Some(new_guid_n());
        note.nonce = Some("note-nonce-123456".into());

        let first = FriendNotes::seal(&noah, &lena.as_friend(), &note).unwrap();
        let again = FriendNotes::seal(&noah, &lena.as_friend(), &note).unwrap();
        let (opened, _) = FriendNotes::open_in(&lena, &first, &ep, false).unwrap();
        let (repeated, _) = FriendNotes::open_in(&lena, &again, &ep, false).unwrap();
        assert_eq!(opened.nonce.as_deref(), Some("note-nonce-123456"));
        assert_eq!(
            FriendNotes::replay_id(&first, &opened),
            FriendNotes::replay_id(&again, &repeated)
        );

        let legacy = FriendNotes::seal_without_nonce(&noah, &lena.as_friend(), &note).unwrap();
        let (old, _) = FriendNotes::open_in(&lena, &legacy, &ep, false).unwrap();
        assert!(old.nonce.is_none());
        let old_id = FriendNotes::replay_id(&legacy, &old);
        assert!(old_id.starts_with("h:"));

        let parts: Vec<&str> = legacy.split(' ').collect();
        let pad_len = (4 - parts[1].len() % 4) % 4;
        let padded_key = format!("{}{}", parts[1], "=".repeat(pad_len));
        let padded = format!("{} {padded_key} {}", parts[0], parts[2]);
        assert_ne!(legacy, padded);
        let (padded_note, _) = FriendNotes::open_in(&lena, &padded, &ep, false).unwrap();
        assert_eq!(old_id, FriendNotes::replay_id(&padded, &padded_note));
        assert_ne!(FriendNotes::replay_id(&first, &opened), old_id);

        // Sent time plausibility bounds
        assert!(FriendNotes::is_sent_time_plausible(now, now));
        assert!(FriendNotes::is_sent_time_plausible(now + 300, now));
        assert!(FriendNotes::is_sent_time_plausible(now - 7 * 24 * 60 * 60 - 300, now));
        assert!(!FriendNotes::is_sent_time_plausible(now + 301, now));
        assert!(!FriendNotes::is_sent_time_plausible(now - 7 * 24 * 60 * 60 - 301, now));

        // Own chat/reaction sync notes preserve Code (C)
        let dev = OwnDevice::new_id();
        let mut own_chat = FriendNote::new(FriendNoteKind::Chat, "Work Laptop", 20);
        own_chat.code = Some(friend_id.public_key.clone());
        own_chat.text = Some("synced hello".into());
        own_chat.message_id = Some(new_guid_n());
        own_chat.device = Some(dev.clone());
        let sealed_own_chat = FriendNotes::seal(&noah, &noah.as_friend(), &own_chat).unwrap();
        let (opened_own_chat, _) = FriendNotes::open_in(&noah, &sealed_own_chat, &ep, false).unwrap();
        assert_eq!(opened_own_chat.code.as_deref(), Some(friend_id.public_key.as_str()));
        assert_eq!(opened_own_chat.device.as_deref(), Some(dev.as_str()));

        let mut own_react = FriendNote::new(FriendNoteKind::Reaction, "Work Laptop", 30);
        own_react.code = Some(friend_id.public_key.clone());
        own_react.text = Some("❤️".into());
        own_react.message_id = own_chat.message_id.clone();
        own_react.device = Some(dev);
        let sealed_own_react = FriendNotes::seal(&noah, &noah.as_friend(), &own_react).unwrap();
        let (opened_own_react, _) = FriendNotes::open_in(&noah, &sealed_own_react, &ep, false).unwrap();
        assert_eq!(opened_own_react.code.as_deref(), Some(friend_id.public_key.as_str()));
        assert_eq!(opened_own_react.text.as_deref(), Some("❤️"));
    }
}
