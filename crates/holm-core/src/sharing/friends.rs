use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::PrivateKey;
use aws_lc_rs::digest;
use aws_lc_rs::hmac;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jiff::{SignedDuration, Timestamp};
use rand::Rng;
use serde::{Deserialize, Deserializer, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use zeroize::Zeroizing;

use crate::security::SecurityGuards;
use crate::settings::Friend;

use super::SharingError;
use super::chat::{ChatReaction, ChatText, clean_gif_url};
use super::crypto::{
    base64url_decode, base64url_encode, derive_key_from_hash, export_p256_private_pkcs8,
    export_p256_private_scalar_d, export_p256_spki_der, generate_p256_keypair, is_guid_n,
    new_guid_n,
};
use super::friend_invite::FriendInvite;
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

    /// One line of plain text: no control characters, cut to `max` whole grapheme clusters.
    pub fn clean_text(text: Option<&str>, max: usize) -> Option<String> {
        let text = text?;
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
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
        if c.len() == 7
            && c.starts_with('#')
            && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            Some(c.to_ascii_uppercase())
        } else {
            None
        }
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
        if topic.is_empty()
            || topic.len() > 64
            || !topic
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return None;
        }
        let key_b64 = card.k?;
        if key_b64.trim().is_empty() {
            return None;
        }
        let spki = base64url_decode(&key_b64).ok()?;
        if !SecurityGuards::is_p256_spki(&spki) {
            return None;
        }
        let server = card
            .s
            .as_deref()
            .map(|s| endpoints.normalize_server(Some(s)));
        if let Some(ref srv) = server
            && !SecurityGuards::is_safe_public_https_uri_with_loopback(Some(srv), allow_loopback)
        {
            return None;
        }
        let cleaned_name: String = card
            .n
            .as_deref()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .collect();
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
}

/// Seals and opens `"wnf1 "` friend notes using P-256 ECDH + AES-256-GCM with recipient topic AAD.
pub struct FriendNotes;

impl FriendNotes {
    pub const PREFIX: &'static str = "wnf1 ";
    const KEY_LABEL: &'static [u8] = b"WinNotch friends v1";
    const NONCE_SIZE: usize = 12;
    const TAG_SIZE: usize = 16;

    fn shared_key(
        mine: &PrivateKey,
        their_public_key_b64: &str,
    ) -> Result<Zeroizing<[u8; 32]>, SharingError> {
        let spki = base64url_decode(their_public_key_b64)?;
        Ok(derive_key_from_hash(mine, &spki, Self::KEY_LABEL, b"")?)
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
            j: Some(
                Self::clean_nonce(note.nonce.as_deref()).unwrap_or_else(Self::new_note_nonce),
            ),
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
            ..Default::default()
        };
        Self::seal_dto(me, to, &dto)
    }

    fn seal_dto(
        me: &FriendIdentity,
        to: &Friend,
        dto: &NoteDto,
    ) -> Result<String, SharingError> {
        let mut plain = Zeroizing::new(serde_json::to_vec(dto)?);
        let shared = Self::shared_key(me.private_key(), &to.key)?;
        let unbound = UnboundKey::new(&AES_256_GCM, shared.as_ref())
            .map_err(|_| SharingError::InvalidInput("invalid shared key".into()))?;
        let aes = LessSafeKey::new(unbound);

        let mut nonce = [0u8; Self::NONCE_SIZE];
        rand::rng().fill_bytes(&mut nonce);
        let tag = aes
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(to.topic.as_bytes()),
                &mut plain,
            )
            .map_err(|_| SharingError::InvalidInput("seal failed".into()))?;

        let mut sealed = Vec::with_capacity(Self::NONCE_SIZE + Self::TAG_SIZE + plain.len());
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(tag.as_ref());
        sealed.extend_from_slice(&plain);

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

        let sealed = base64url_decode(sealed_b64).ok()?;
        if sealed.len() < Self::NONCE_SIZE + Self::TAG_SIZE + 2 {
            return None;
        }
        let nonce_arr: [u8; Self::NONCE_SIZE] = sealed[..Self::NONCE_SIZE].try_into().ok()?;
        let tag_slice = &sealed[Self::NONCE_SIZE..Self::NONCE_SIZE + Self::TAG_SIZE];
        let mut ct = Zeroizing::new(sealed[Self::NONCE_SIZE + Self::TAG_SIZE..].to_vec());

        let shared = Self::shared_key(me.private_key(), sender_b64).ok()?;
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
        let from: String = dto
            .f
            .as_deref()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect::<String>()
            .trim()
            .to_string();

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
                if card.key != sender_b64 {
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
                if card.key != sender_b64 {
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
                if card.key != sender_b64 {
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
            _ => return None,
        };

        note.device = dto.d.filter(|d| OwnDevice::is_id(Some(d)));
        note.for_device = dto.n.filter(|n_id| OwnDevice::is_id(Some(n_id)));
        note.nonce = Self::clean_nonce(dto.j.as_deref());
        Some((note, sender_b64.to_string()))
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

/// Another device of ours that said it is running, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnDevice {
    pub id: String,
    pub name: String,
    pub seen: Timestamp,
}

impl OwnDevice {
    pub const MAX_NAME: usize = 40;

    pub fn is_id(id: Option<&str>) -> bool {
        id.is_some_and(is_guid_n)
    }

    pub fn new_id() -> String {
        new_guid_n()
    }
}

/// The devices of ours heard from lately.
#[derive(Debug, Default)]
pub struct OwnDevices {
    seen: HashMap<String, OwnDevice>,
}

impl OwnDevices {
    pub const FRESH: Duration = Duration::from_secs(10 * 60);

    pub fn new() -> Self {
        Self::default()
    }

    pub fn saw(&mut self, id: &str, name: &str, now: Timestamp) -> bool {
        if !OwnDevice::is_id(Some(id)) {
            return false;
        }
        let cleaned: String = name
            .chars()
            .filter(|c| !c.is_control())
            .take(OwnDevice::MAX_NAME)
            .collect();
        let trimmed = cleaned.trim();
        let clean = if trimmed.is_empty() {
            "Holm".to_string()
        } else {
            trimmed.to_string()
        };

        let fresh_sd = SignedDuration::from_secs(Self::FRESH.as_secs() as i64);
        let shown = self
            .seen
            .get(id)
            .is_some_and(|before| before.name == clean && now.duration_since(before.seen) < fresh_sd);

        let stale: Vec<String> = self
            .seen
            .values()
            .filter(|d| d.id != id && d.name.eq_ignore_ascii_case(&clean))
            .map(|d| d.id.clone())
            .collect();
        let had_stale = !stale.is_empty();
        for old in stale {
            self.seen.remove(&old);
        }

        self.seen.insert(
            id.to_string(),
            OwnDevice {
                id: id.to_string(),
                name: clean,
                seen: now,
            },
        );
        !shown || had_stale
    }

    pub fn recent(&self, now: Timestamp) -> Vec<OwnDevice> {
        let fresh_sd = SignedDuration::from_secs(Self::FRESH.as_secs() as i64);
        let future_skew = SignedDuration::from_secs(60);
        let mut list: Vec<OwnDevice> = self
            .seen
            .values()
            .filter(|d| now.duration_since(d.seen) < fresh_sd && d.seen <= now + future_skew)
            .cloned()
            .collect();
        list.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn find(&self, id: &str) -> Option<&OwnDevice> {
        self.seen.get(id)
    }

    pub fn forget(&mut self, id: &str) {
        self.seen.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::agreement::EphemeralPrivateKey;
    use aws_lc_rs::rand::SystemRandom;
    use der::{Decode, Encode};
    use spki::{AlgorithmIdentifierRef, ObjectIdentifier, SubjectPublicKeyInfoRef};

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
    fn own_devices_saw_fresh_stale_name_replacement_and_forget() {
        let t0: Timestamp = "2026-11-24T12:00:00Z".parse().unwrap();
        let pc = OwnDevice::new_id();
        let laptop = OwnDevice::new_id();

        let mut devices = OwnDevices::new();
        assert!(devices.saw(&laptop, "Work Laptop", t0));
        assert!(!devices.saw(
            &laptop,
            "Work Laptop",
            t0 + SignedDuration::from_mins(1)
        ));
        assert!(devices.saw(
            &laptop,
            "Studio Laptop",
            t0 + SignedDuration::from_mins(2)
        ));
        assert_eq!(devices.recent(t0 + SignedDuration::from_mins(5)).len(), 1);
        assert!(
            devices
                .recent(t0 + SignedDuration::from_mins(12))
                .is_empty()
        );
        assert!(!devices.saw("nope", "Work Laptop", t0));

        // Reinstall: same name (case-insensitive) under new id replaces old id
        let mut devices2 = OwnDevices::new();
        devices2.saw(&laptop, "Work Laptop", t0);
        devices2.saw(&pc, "Office PC", t0);
        let updated = OwnDevice::new_id();
        assert!(devices2.saw(&updated, "work laptop", t0 + SignedDuration::from_mins(1)));
        let now = devices2.recent(t0 + SignedDuration::from_mins(2));
        assert_eq!(now.len(), 2);
        assert!(now.iter().any(|d| d.id == updated));
        assert!(!now.iter().any(|d| d.id == laptop));

        // Name cleaning and forget
        let mut devices3 = OwnDevices::new();
        devices3.saw(&pc, "  Office\u{0007}PC  ", t0);
        assert_eq!(devices3.find(&pc).unwrap().name, "OfficePC");
        devices3.saw(&laptop, "\u{0001}", t0);
        assert_eq!(devices3.find(&laptop).unwrap().name, "Holm");
        devices3.forget(&pc);
        assert!(devices3.find(&pc).is_none());
    }
}
