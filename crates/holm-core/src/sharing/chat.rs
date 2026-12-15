use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use unicode_segmentation::UnicodeSegmentation;
use url::{Host, Url};
use zeroize::{Zeroize, Zeroizing};

use crate::diag::Diag;
use crate::security::SecurityGuards;
use crate::settings::AppSettings;

use super::chat_crypto::ChatCrypto;
use super::group_chat::ChatGroup;
use super::peer_guard::SharingGuards;

pub type ChatChangedCallback = Arc<dyn Fn(&str) + Send + Sync>;
pub type ChatStorageKeyFn = Arc<dyn Fn() -> Option<Vec<u8>> + Send + Sync>;
/// Called when a debounced save starts waiting; see [`ChatStore::open_debounced`].
pub type ChatSaveScheduler = Arc<dyn Fn() + Send + Sync>;

/// Clamps a sender's message timestamp against server arrival time (`min(note_sent, now - max(0, server_age))`),
/// matching C# `FriendsService.Handle` / `FriendsService.Chat`.
pub fn clamp_server_timestamp(note_sent: i64, now: i64, raw_server_age: i64) -> i64 {
    let server_age = raw_server_age.max(0);
    note_sent.min(now.saturating_sub(server_age))
}

/// Message text as it may travel: one note's worth, without control characters other than line breaks.
pub struct ChatText;

impl ChatText {
    pub const MAX_BYTES: usize = 1500;
    /// Maximum line breaks in one message to prevent tall-bubble rendering DoS.
    pub const MAX_NEWLINES: usize = 40;

    /// Decodes the base64 UTF-8 text a note carries; `None` if missing, >2000 base64 chars, or invalid base64.
    pub fn from_note(base64_str: Option<&str>) -> Option<String> {
        let b64 = base64_str?;
        if b64.encode_utf16().count() > Self::MAX_BYTES.div_ceil(3) * 4 {
            return None;
        }
        let bytes = STANDARD.decode(b64).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Keeps `\n` (normalizing `\r\n` -> `\n`), drops control/bidi/format spoof chars, trims; `None` if empty,
    /// over `MAX_BYTES`, or over `MAX_NEWLINES` line breaks.
    pub fn clean(text: Option<&str>) -> Option<String> {
        let cleaned = SharingGuards::strip_unsafe_text(Some(text?), true, true);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() || trimmed.len() > Self::MAX_BYTES {
            return None;
        }
        if trimmed.matches('\n').count() > Self::MAX_NEWLINES {
            return None;
        }
        Some(trimmed.to_string())
    }

    /// Splits a long text into chunks of at most `MAX_BYTES` and `MAX_NEWLINES` line breaks, along grapheme
    /// boundaries, preferring whitespace.
    pub fn split(text: &str) -> Vec<String> {
        let cleaned = SharingGuards::strip_unsafe_text(Some(text), true, true);
        let mut rest = cleaned.trim().to_string();
        let mut parts = Vec::new();

        while !rest.is_empty() {
            if rest.len() <= Self::MAX_BYTES && rest.matches('\n').count() <= Self::MAX_NEWLINES {
                parts.push(rest);
                break;
            }
            let mut bytes = 0usize;
            let mut newlines = 0usize;
            let mut cut = 0usize;
            let mut last_space: Option<usize> = None;
            for (idx, g) in rest.grapheme_indices(true) {
                let nl = usize::from(g == "\n");
                if bytes + g.len() > Self::MAX_BYTES || newlines + nl > Self::MAX_NEWLINES {
                    break;
                }
                bytes += g.len();
                newlines += nl;
                cut = idx + g.len();
                if g.chars().next().is_some_and(char::is_whitespace) {
                    last_space = Some(cut);
                }
            }
            if cut == 0 {
                // Single grapheme larger than MAX_BYTES: take first char boundary <= MAX_BYTES
                cut = rest
                    .char_indices()
                    .take_while(|&(i, c)| i + c.len_utf8() <= Self::MAX_BYTES)
                    .map(|(i, c)| i + c.len_utf8())
                    .last()
                    .unwrap_or(1);
            } else if let Some(sp) = last_space
                && sp > cut / 2
                && newlines < Self::MAX_NEWLINES
            {
                cut = sp;
            }
            let head = rest[..cut].trim().to_string();
            if !head.is_empty() {
                parts.push(head);
            }
            rest = rest[cut..].trim().to_string();
        }
        parts
    }
}

/// `char.IsPunctuation` for an ASCII character: the general categories P*, which leave out `$+<=>^`|~` (symbols).
fn is_dotnet_ascii_punctuation(c: char) -> bool {
    c.is_ascii_punctuation() && !matches!(c, '$' | '+' | '<' | '=' | '>' | '^' | '`' | '|' | '~')
}

/// Reactions to a message: single grapheme emoji, up to 16 UTF-16 code units.
pub struct ChatReaction;

impl ChatReaction {
    pub const DEFAULTS: &'static [&'static str] = &["❤️", "😂", "😮", "😢", "😡", "👍"];
    pub const QUICK_COUNT: usize = 6;
    pub const DOUBLE_CLICK: &'static str = "❤️";
    pub const PICKER: &'static [&'static str] = &[
        "❤️", "😂", "😮", "😢", "😡", "👍", "🔥", "😍", "🥰", "😘", "😊", "😁", "🤣", "😅", "😭", "🥺",
        "😎", "🤔", "🙄", "😴", "🤯", "😱", "🥳", "😇", "😈", "💀", "🤡", "👀", "👏", "🙌", "🙏", "💪",
        "👎", "👌", "✌️", "🤝", "💯", "✨", "🎉", "💔", "💕", "💙", "💚", "💜", "🖤", "🤍", "⭐", "⚡",
        "✅", "❌", "❓", "‼️", "😬", "🫠", "🫡", "🤗", "🤩", "😤", "🤤", "🤪", "😜", "🐐", "🍕", "⚽",
    ];

    pub fn clean(emoji: Option<&str>) -> Option<String> {
        let text = emoji?.trim();
        let utf16_len = text.encode_utf16().count();
        if utf16_len == 0 || utf16_len > 16 {
            return None;
        }
        if text.chars().any(|c| {
            c.is_control() || c.is_whitespace() || SharingGuards::is_unsafe_format_char(c, true)
        }) {
            return None;
        }
        if text.graphemes(true).count() != 1 {
            return None;
        }
        let first = text.chars().next()?;
        if utf16_len == 1 && (first.is_alphabetic() || first.is_numeric()) {
            return None;
        }
        if first.is_alphabetic() {
            return None;
        }
        // Block ASCII punctuation + excessive combining marks (Zalgo spoof reactions).
        if is_dotnet_ascii_punctuation(first) && utf16_len > 3 {
            return None;
        }
        Some(text.to_string())
    }

    pub fn quick(saved: Option<&[String]>) -> Vec<String> {
        let mut quick = Vec::with_capacity(Self::QUICK_COUNT);
        if let Some(list) = saved {
            for emoji in list {
                if let Some(clean) = Self::clean(Some(emoji))
                    && !quick.contains(&clean)
                    && quick.len() < Self::QUICK_COUNT
                {
                    quick.push(clean);
                }
            }
        }
        for &emoji in Self::DEFAULTS {
            if quick.len() >= Self::QUICK_COUNT {
                break;
            }
            let s = emoji.to_string();
            if !quick.contains(&s) {
                quick.push(s);
            }
        }
        quick
    }
}

const MAX_GIF_URL: usize = 600;
const TRUSTED_GIF_HOSTS: &[&str] = &[
    "media.giphy.com",
    "media0.giphy.com",
    "media1.giphy.com",
    "media2.giphy.com",
    "media3.giphy.com",
    "media4.giphy.com",
    "i.giphy.com",
    "media.tenor.com",
    "c.tenor.com",
    "media1.tenor.com",
    "media2.tenor.com",
];

fn has_authority_at_sign(raw: &str) -> bool {
    let Some(colon) = raw.find(':') else {
        return false;
    };
    let rest = raw[colon + 1..].trim_start_matches(['/', '\\']);
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or("");
    authority.contains('@')
}

pub fn is_trusted_gif_host(host: &str) -> bool {
    let normalized = host.trim_end_matches('.');
    !normalized.is_empty()
        && TRUSTED_GIF_HOSTS
            .iter()
            .any(|trusted| trusted.eq_ignore_ascii_case(normalized))
}

/// Validates and normalizes a GIF URL (HTTPS default port, trusted CDN host, no userinfo/IP/control).
pub fn clean_gif_url(url: Option<&str>) -> Option<String> {
    let text = url?.trim();
    if text.is_empty()
        || text.encode_utf16().count() > MAX_GIF_URL
        || text.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let uri = Url::parse(text).ok()?;
    if uri.scheme() != "https" || uri.port().is_some() {
        return None;
    }
    if !uri.username().is_empty() || uri.password().is_some() || has_authority_at_sign(text) {
        return None;
    }
    let Host::Domain(domain) = uri.host()? else {
        return None;
    };
    if !is_trusted_gif_host(domain) {
        return None;
    }
    Some(uri.into())
}

pub fn from_typed_gif_url(text: Option<&str>) -> Option<String> {
    let trimmed = text?.trim();
    if trimmed.is_empty()
        || trimmed.encode_utf16().count() > MAX_GIF_URL
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let uri = Url::parse(trimmed).ok()?;
    if uri.scheme() != "https" || uri.port().is_some() {
        return None;
    }
    if !uri.username().is_empty() || uri.password().is_some() || has_authority_at_sign(trimmed) {
        return None;
    }
    let Host::Domain(domain) = uri.host()? else {
        return None;
    };
    let host = domain.to_ascii_lowercase();
    let path = uri.path();
    if (host == "giphy.com" || host == "www.giphy.com") && path.starts_with("/gifs/") {
        let trimmed_path = path.trim_end_matches('/');
        let last = trimmed_path.rsplit('/').next()?;
        let id = match last.rfind('-') {
            Some(idx) => &last[idx + 1..],
            None => last,
        };
        if id.len() > 4 && id.len() < 40 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            let rewritten = format!("https://media.giphy.com/media/{id}/giphy.gif");
            return clean_gif_url(Some(&rewritten));
        }
        return None;
    }
    clean_gif_url(Some(trimmed))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatState {
    #[default]
    Sending,
    Sent,
    Failed,
    Received,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FriendMessage {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub mine: bool,
    #[serde(deserialize_with = "null_as_default")]
    pub text: String,
    #[serde(deserialize_with = "null_as_default")]
    pub sent: i64,
    #[serde(deserialize_with = "null_as_default")]
    pub state: ChatState,
    pub my_reaction: Option<String>,
    pub their_reaction: Option<String>,
    pub gif: Option<String>,
}

impl Default for FriendMessage {
    fn default() -> Self {
        Self {
            id: String::new(),
            mine: false,
            text: String::new(),
            sent: 0,
            state: ChatState::Sending,
            my_reaction: None,
            their_reaction: None,
            gif: None,
        }
    }
}

/// Group-chat and edit metadata stored beside each [`FriendMessage`] in `ChatStore` and
/// serialized inline into each message JSON object for C# `chats.json` wire compatibility.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatMessageMeta {
    pub sender_key: Option<String>,
    pub sender_name: Option<String>,
    pub group_reactions: Option<BTreeMap<String, String>>,
    pub edited: bool,
}

impl ChatMessageMeta {
    fn is_empty(&self) -> bool {
        self.sender_key.is_none()
            && self.sender_name.is_none()
            && self.group_reactions.is_none()
            && !self.edited
    }
}

/// Stored group member record matching C# `WinNotch.Sharing.GroupMember` JSON shape.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct StoredGroupMember {
    #[serde(deserialize_with = "null_as_default")]
    pub key: String,
    #[serde(deserialize_with = "null_as_default")]
    pub name: String,
    #[serde(deserialize_with = "null_as_default")]
    pub topic: String,
    pub server: Option<String>,
}

/// Stored group record matching C# `WinNotch.Sharing.ChatGroup` JSON shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct StoredChatGroup {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub name: String,
    pub color: Option<String>,
    #[serde(deserialize_with = "null_as_one")]
    pub version: i32,
    #[serde(deserialize_with = "null_as_default")]
    pub members: Vec<StoredGroupMember>,
    #[serde(deserialize_with = "null_as_default")]
    pub gone: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub created: i64,
}

impl Default for StoredChatGroup {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            color: None,
            version: 1,
            members: Vec::new(),
            gone: Vec::new(),
            created: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireFriendMessage {
    #[serde(deserialize_with = "null_as_default")]
    id: String,
    #[serde(deserialize_with = "null_as_default")]
    mine: bool,
    #[serde(deserialize_with = "null_as_default")]
    text: String,
    #[serde(deserialize_with = "null_as_default")]
    sent: i64,
    #[serde(deserialize_with = "null_as_default")]
    state: ChatState,
    my_reaction: Option<String>,
    their_reaction: Option<String>,
    gif: Option<String>,
    sender_key: Option<String>,
    sender_name: Option<String>,
    group_reactions: Option<BTreeMap<String, String>>,
    #[serde(deserialize_with = "null_as_default")]
    edited: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct WireChatData {
    #[serde(deserialize_with = "null_as_default")]
    chats: HashMap<String, Vec<WireFriendMessage>>,
    #[serde(deserialize_with = "null_as_default")]
    unread: HashMap<String, i32>,
    #[serde(deserialize_with = "null_as_default")]
    groups: Vec<StoredChatGroup>,
    #[serde(deserialize_with = "null_as_default")]
    left_groups: Vec<String>,
}

#[derive(Debug, Default)]
struct ChatData {
    chats: HashMap<String, Vec<FriendMessage>>,
    unread: HashMap<String, i32>,
    groups: Vec<StoredChatGroup>,
    left_groups: Vec<String>,
    meta: HashMap<(String, String), ChatMessageMeta>,
}

impl ChatData {
    fn from_wire(wire: WireChatData) -> Self {
        let mut chats = HashMap::with_capacity(wire.chats.len());
        let mut meta = HashMap::new();
        for (key, list) in wire.chats {
            let mut msgs = Vec::with_capacity(list.len());
            for item in list {
                let m = ChatMessageMeta {
                    sender_key: item.sender_key,
                    sender_name: item.sender_name,
                    group_reactions: item.group_reactions.filter(|r| !r.is_empty()),
                    edited: item.edited,
                };
                if !m.is_empty() {
                    meta.insert((key.clone(), item.id.clone()), m);
                }
                msgs.push(FriendMessage {
                    id: item.id,
                    mine: item.mine,
                    text: item.text,
                    sent: item.sent,
                    state: item.state,
                    my_reaction: item.my_reaction,
                    their_reaction: item.their_reaction,
                    gif: item.gif,
                });
            }
            chats.insert(key, msgs);
        }
        Self {
            chats,
            unread: wire.unread,
            groups: wire.groups,
            left_groups: wire.left_groups,
            meta,
        }
    }

    fn to_wire(&self) -> WireChatData {
        let mut chats = HashMap::with_capacity(self.chats.len());
        for (key, list) in &self.chats {
            let wire_list = list
                .iter()
                .map(|msg| {
                    let m = self.meta.get(&(key.clone(), msg.id.clone()));
                    WireFriendMessage {
                        id: msg.id.clone(),
                        mine: msg.mine,
                        text: msg.text.clone(),
                        sent: msg.sent,
                        state: msg.state,
                        my_reaction: msg.my_reaction.clone(),
                        their_reaction: msg.their_reaction.clone(),
                        gif: msg.gif.clone(),
                        sender_key: m.and_then(|x| x.sender_key.clone()),
                        sender_name: m.and_then(|x| x.sender_name.clone()),
                        group_reactions: m.and_then(|x| x.group_reactions.clone()),
                        edited: m.is_some_and(|x| x.edited),
                    }
                })
                .collect();
            chats.insert(key.clone(), wire_list);
        }
        WireChatData {
            chats,
            unread: self.unread.clone(),
            groups: self.groups.clone(),
            left_groups: self.left_groups.clone(),
        }
    }
}

impl Serialize for ChatData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_wire().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ChatData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_wire(WireChatData::deserialize(deserializer)?))
    }
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn null_as_one<'de, D>(deserializer: D) -> Result<i32, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<i32>::deserialize(deserializer)?.unwrap_or(1))
}

/// Persistent per-friend and group conversation store (`chats.json`, max 300 messages per conversation,
/// encrypted at rest with `ChatCrypto` `HMC1\n` once an identity key is available, mode `0600`).
pub struct ChatStore {
    path: Option<PathBuf>,
    storage_key: Option<ChatStorageKeyFn>,
    /// The debounce for high-frequency saves and what arms the timer that ends in [`Self::flush_due`]; `None`
    /// saves immediately (in tests, say).
    save_debounce: Option<(Duration, ChatSaveScheduler)>,
    dirty: AtomicBool,
    flush_at: Mutex<Option<Instant>>,
    locked: bool,
    unreadable: bool,
    data: ChatData,
    on_changed: RwLock<Option<ChatChangedCallback>>,
}

impl ChatStore {
    pub const KEEP: usize = 300;
    /// Hard upper bound on total saved groups so a malicious friend cannot bloat chats.json.
    pub const MAX_GROUPS: usize = 64;
    pub const KEEP_LEFT: usize = 500;
    pub const GROUP_KEY_PREFIX: &'static str = "group:";

    pub fn group_key(group_id: &str) -> String {
        format!("{}{}", Self::GROUP_KEY_PREFIX, group_id)
    }

    pub fn is_group_key(key: &str) -> bool {
        key.starts_with(Self::GROUP_KEY_PREFIX)
    }

    pub fn open(path: Option<&Path>) -> Self {
        Self::open_with_key(path, None)
    }

    pub fn open_with_key(path: Option<&Path>, storage_key: Option<ChatStorageKeyFn>) -> Self {
        Self::open_debounced(path, storage_key, None)
    }

    /// [`Self::open_with_key`], with high-frequency saves held back by `save_debounce`'s interval. Its scheduler is
    /// called when a save starts waiting: it must call [`Self::flush_due`] after the wait that returns, until that
    /// returns `None`. [`Self::flush`] and dropping the store write immediately.
    pub fn open_debounced(
        path: Option<&Path>,
        storage_key: Option<ChatStorageKeyFn>,
        save_debounce: Option<(Duration, ChatSaveScheduler)>,
    ) -> Self {
        let path_buf = path.map(Path::to_path_buf);
        let mut store = Self {
            path: path_buf,
            storage_key,
            save_debounce: save_debounce.filter(|(delay, _)| !delay.is_zero()),
            dirty: AtomicBool::new(false),
            flush_at: Mutex::new(None),
            locked: false,
            unreadable: false,
            data: ChatData::default(),
            on_changed: RwLock::new(None),
        };
        store.load_initial();
        store
    }

    fn load_initial(&mut self) {
        let Some(p) = self.path.clone() else {
            return;
        };
        if !p.exists() && !SecurityGuards::is_link(&p) {
            return;
        }
        if SecurityGuards::is_link(&p) {
            Diag::log("Chats path is a symlink, starting empty without overwriting");
            self.unreadable = true;
            return;
        }
        SecurityGuards::set_private_permissions(&p);
        let raw = match fs::read_to_string(&p) {
            Ok(s) => s,
            Err(e) => {
                Diag::log(&format!("Chats unreadable, starting empty: {e}"));
                self.unreadable = true;
                return;
            }
        };
        let encrypted = raw.starts_with(ChatCrypto::STORAGE_HEADER);
        let json = if encrypted {
            let Some(key) = self.storage_key() else {
                self.locked = true;
                Diag::log(
                    "Chats are encrypted and no friend identity is ready yet; keeping file untouched",
                );
                return;
            };
            let Some(plain) = ChatCrypto::decrypt_storage(&*key, &raw) else {
                self.unreadable = !Self::backup_corrupt(
                    &p,
                    "Chats encrypted for another friend identity or damaged, kept as chats.json.corrupt; starting empty",
                );
                return;
            };
            plain
        } else {
            raw
        };

        match serde_json::from_str::<ChatData>(&json) {
            Ok(mut parsed) => {
                Self::normalize_loaded_data(&mut parsed);
                self.data = parsed;
                if !encrypted && self.storage_key().is_some() {
                    self.save_now();
                }
            }
            Err(e) => {
                self.unreadable = !Self::backup_corrupt(
                    &p,
                    &format!("Chats unreadable, kept as chats.json.corrupt; starting empty: {e}"),
                );
                self.data = ChatData::default();
            }
        }
    }

    fn normalize_loaded_data(data: &mut ChatData) {
        data.groups.truncate(Self::MAX_GROUPS);
        if data.left_groups.len() > Self::KEEP_LEFT {
            let excess = data.left_groups.len() - Self::KEEP_LEFT;
            data.left_groups.drain(0..excess);
        }
        for group in &mut data.groups {
            for member in &mut group.members {
                if let Some(canon) = SharingGuards::try_canonicalize_p256_key(Some(&member.key)) {
                    member.key = canon;
                }
            }
            for gone in &mut group.gone {
                if let Some(canon) = SharingGuards::try_canonicalize_p256_key(Some(gone)) {
                    *gone = canon;
                }
            }
        }
    }

    fn storage_key(&self) -> Option<Zeroizing<[u8; ChatCrypto::KEY_SIZE]>> {
        let cb = self.storage_key.as_ref()?;
        let mut raw = cb()?;
        if raw.len() != ChatCrypto::KEY_SIZE {
            raw.zeroize();
            return None;
        }
        let mut key = Zeroizing::new([0u8; ChatCrypto::KEY_SIZE]);
        key.copy_from_slice(&raw);
        raw.zeroize();
        Some(key)
    }

    pub fn is_encrypted_at_rest(&self) -> bool {
        !self.locked && !self.unreadable && self.storage_key().is_some()
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn is_unreadable(&self) -> bool {
        self.unreadable
    }

    /// Unlocks a locked encrypted `chats.json`, migrates a legacy plaintext file, or
    /// re-encrypts history under a newly adopted identity key.
    pub fn refresh_encryption(&mut self) {
        let Some(p) = self.path.clone() else {
            return;
        };
        let Some(key) = self.storage_key() else {
            return;
        };
        if self.locked {
            if !p.exists() && !SecurityGuards::is_link(&p) {
                self.locked = false;
                if !self.data.chats.is_empty() || !self.data.groups.is_empty() {
                    self.save_now();
                }
                return;
            }
            if SecurityGuards::is_link(&p) {
                self.locked = false;
                self.unreadable = true;
                return;
            }
            let Ok(raw) = fs::read_to_string(&p) else {
                return;
            };
            let encrypted = raw.starts_with(ChatCrypto::STORAGE_HEADER);
            let json = if encrypted {
                ChatCrypto::decrypt_storage(&*key, &raw)
            } else {
                Some(raw)
            };
            let loaded = json.and_then(|s| serde_json::from_str::<ChatData>(&s).ok());
            let Some(mut loaded) = loaded else {
                self.locked = false;
                self.unreadable = !Self::backup_corrupt(
                    &p,
                    "Chats encrypted for another friend identity or damaged, kept as chats.json.corrupt; starting empty",
                );
                if !self.unreadable {
                    self.save_now();
                }
                return;
            };
            Self::normalize_loaded_data(&mut loaded);
            let had_memory = self.merge_memory_into(&mut loaded);
            self.data = loaded;
            self.locked = false;
            self.unreadable = false;
            if had_memory || !encrypted {
                self.save_now();
            }
            let conversations = self.all_conversation_keys();
            for conv in conversations {
                self.emit_changed(&conv);
            }
            return;
        }
        if !self.unreadable
            && (p.exists() || !self.data.chats.is_empty() || !self.data.groups.is_empty())
        {
            self.save_now();
        }
    }

    fn all_conversation_keys(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for key in self.data.chats.keys() {
            if seen.insert(key.clone()) {
                out.push(key.clone());
            }
        }
        for group in &self.data.groups {
            let gk = Self::group_key(&group.id);
            if seen.insert(gk.clone()) {
                out.push(gk);
            }
        }
        out
    }

    fn merge_memory_into(&mut self, target: &mut ChatData) -> bool {
        let mut changed = false;
        let old_chats = std::mem::take(&mut self.data.chats);
        let old_meta = std::mem::take(&mut self.data.meta);
        for (key, messages) in old_chats {
            let list = target.chats.entry(key.clone()).or_default();
            for message in messages {
                if list.iter().any(|m| m.id == message.id) {
                    continue;
                }
                if list.len() >= Self::KEEP {
                    let excess = list.len() - Self::KEEP + 1;
                    for evicted in list.drain(0..excess) {
                        target.meta.remove(&(key.clone(), evicted.id));
                    }
                }
                let mut at = list.len();
                while at > 0 && list[at - 1].sent > message.sent {
                    at -= 1;
                }
                let msg_id = message.id.clone();
                list.insert(at, message);
                if let Some(m) = old_meta.get(&(key.clone(), msg_id.clone()))
                    && !m.is_empty()
                {
                    target.meta.insert((key.clone(), msg_id), m.clone());
                }
                changed = true;
            }
        }
        for (key, count) in std::mem::take(&mut self.data.unread) {
            if count > 0 {
                *target.unread.entry(key).or_insert(0) += count;
                changed = true;
            }
        }
        for group in std::mem::take(&mut self.data.groups) {
            if target.groups.iter().all(|g| g.id != group.id)
                && !target.left_groups.contains(&group.id)
            {
                target.groups.push(group);
                changed = true;
            }
        }
        for left in std::mem::take(&mut self.data.left_groups) {
            if !target.left_groups.contains(&left) {
                target.left_groups.push(left.clone());
                changed = true;
            }
            let before = target.groups.len();
            target.groups.retain(|g| g.id != left);
            if target.groups.len() != before {
                changed = true;
            }
            let gk = Self::group_key(&left);
            if target.chats.remove(&gk).is_some() {
                changed = true;
            }
            target.unread.remove(&gk);
            target.meta.retain(|(k, _), _| k != &gk);
        }
        if target.left_groups.len() > Self::KEEP_LEFT {
            let excess = target.left_groups.len() - Self::KEEP_LEFT;
            target.left_groups.drain(0..excess);
        }
        changed
    }

    pub fn set_on_changed(&self, cb: Option<ChatChangedCallback>) {
        *self.on_changed.write().unwrap_or_else(|p| p.into_inner()) = cb;
    }

    fn emit_changed(&self, key: &str) {
        let cb = self
            .on_changed
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(cb) = cb {
            cb(key);
        }
    }

    // ── group chats ──

    pub fn groups(&self) -> &[StoredChatGroup] {
        &self.data.groups
    }

    pub fn get_group(&self, group_id: &str) -> Option<&StoredChatGroup> {
        self.data.groups.iter().find(|g| g.id == group_id)
    }

    pub fn has_left(&self, group_id: &str) -> bool {
        self.data.left_groups.iter().any(|id| id == group_id)
    }

    /// Adds the group, or puts this one in place of the one with its id. Returns false when
    /// [`Self::MAX_GROUPS`] is reached.
    pub fn try_save_group(&mut self, group: StoredChatGroup) -> bool {
        let key = Self::group_key(&group.id);
        if let Some(existing) = self.data.groups.iter_mut().find(|g| g.id == group.id) {
            *existing = group;
        } else {
            if self.data.groups.len() >= Self::MAX_GROUPS {
                return false;
            }
            self.data.groups.push(group);
        }
        self.save();
        self.emit_changed(&key);
        true
    }

    /// Adds the group, or puts this one in place of the one with its id.
    pub fn save_group(&mut self, group: StoredChatGroup) {
        self.try_save_group(group);
    }

    pub fn leave_group(&mut self, group_id: &str) {
        let key = Self::group_key(group_id);
        self.data.groups.retain(|g| g.id != group_id);
        self.data.chats.remove(&key);
        self.data.unread.remove(&key);
        self.data.meta.retain(|(k, _), _| k != &key);
        if !self.data.left_groups.iter().any(|id| id == group_id) {
            self.data.left_groups.push(group_id.to_string());
        }
        if self.data.left_groups.len() > Self::KEEP_LEFT {
            let excess = self.data.left_groups.len() - Self::KEEP_LEFT;
            self.data.left_groups.drain(0..excess);
        }
        self.save_now();
        self.emit_changed(&key);
    }

    pub fn set_group_reaction(
        &mut self,
        group_id: &str,
        message_id: &str,
        reactor_key: &str,
        mine: bool,
        emoji: Option<&str>,
    ) -> bool {
        let key = Self::group_key(group_id);
        let Some(list) = self.data.chats.get_mut(&key) else {
            return false;
        };
        let Some(msg) = list.iter_mut().find(|m| m.id == message_id) else {
            return false;
        };
        let clean = ChatReaction::clean(emoji);
        let meta_key = (key.clone(), message_id.to_string());
        if clean.is_some()
            && self
                .data
                .meta
                .get(&meta_key)
                .and_then(|m| m.group_reactions.as_ref())
                .is_some_and(|map| {
                    !map.contains_key(reactor_key) && map.len() >= ChatGroup::MAX_MEMBERS
                })
        {
            return false;
        }
        let meta = self.data.meta.entry(meta_key).or_default();
        let mut changed = match &clean {
            None => meta
                .group_reactions
                .as_mut()
                .is_some_and(|map| map.remove(reactor_key).is_some()),
            Some(c) => {
                let map = meta.group_reactions.get_or_insert_with(BTreeMap::new);
                let diff = map.get(reactor_key) != Some(c);
                map.insert(reactor_key.to_string(), c.clone());
                diff
            }
        };
        if meta.group_reactions.as_ref().is_some_and(|m| m.is_empty()) {
            meta.group_reactions = None;
        }
        if meta.is_empty() {
            self.data.meta.remove(&(key.clone(), message_id.to_string()));
        }
        if mine && msg.my_reaction != clean {
            msg.my_reaction = clean;
            changed = true;
        }
        if !changed {
            return false;
        }
        self.save();
        self.emit_changed(&key);
        true
    }

    /// Replaces the text of an existing non-GIF message if authorized (`by_me` for our messages,
    /// or `author_key == sender_key` for group messages from others) and marks it edited.
    pub fn edit(
        &mut self,
        key: &str,
        id: &str,
        new_text: &str,
        by_me: bool,
        author_key: Option<&str>,
    ) -> bool {
        let Some(clean) = ChatText::clean(Some(new_text)) else {
            return false;
        };
        let sender_key = self
            .data
            .meta
            .get(&(key.to_string(), id.to_string()))
            .and_then(|m| m.sender_key.as_deref());
        let Some(list) = self.data.chats.get_mut(key) else {
            return false;
        };
        let Some(msg) = list.iter_mut().find(|m| m.id == id) else {
            return false;
        };
        if msg.gif.is_some() || msg.mine != by_me {
            return false;
        }
        if !by_me && Self::is_group_key(key) {
            let Some(ak) = author_key.filter(|s| !s.is_empty()) else {
                return false;
            };
            if sender_key != Some(ak) {
                return false;
            }
        }
        if msg.text == clean {
            return false;
        }
        msg.text = clean;
        self.data
            .meta
            .entry((key.to_string(), id.to_string()))
            .or_default()
            .edited = true;
        self.save();
        self.emit_changed(key);
        true
    }

    pub fn edit_message(
        &mut self,
        key: &str,
        id: &str,
        new_text: &str,
        by_me: bool,
        author_key: Option<&str>,
    ) -> bool {
        self.edit(key, id, new_text, by_me, author_key)
    }

    pub fn is_edited(&self, key: &str, id: &str) -> bool {
        self.data
            .meta
            .get(&(key.to_string(), id.to_string()))
            .is_some_and(|m| m.edited)
    }

    pub fn message_meta(&self, key: &str, id: &str) -> Option<&ChatMessageMeta> {
        self.data.meta.get(&(key.to_string(), id.to_string()))
    }

    // ── messages ──

    pub fn with(&self, key: &str) -> &[FriendMessage] {
        self.data.chats.get(key).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn last(&self, key: &str) -> Option<&FriendMessage> {
        self.data.chats.get(key).and_then(|list| list.last())
    }

    pub fn unread(&self, key: &str) -> i32 {
        self.data.unread.get(key).copied().unwrap_or(0)
    }

    pub fn unread_total(&self) -> i32 {
        self.data.unread.values().sum()
    }

    pub fn add(&mut self, key: &str, message: FriendMessage, unread: bool) -> bool {
        self.add_with_meta(key, message, ChatMessageMeta::default(), unread)
    }

    pub fn add_with_meta(
        &mut self,
        key: &str,
        message: FriendMessage,
        meta: ChatMessageMeta,
        unread: bool,
    ) -> bool {
        let list = self.data.chats.entry(key.to_string()).or_default();
        if list.iter().any(|m| m.id == message.id) {
            return false;
        }
        // Drop oldest first before placing the new message so a slow-clock sender isn't immediately evicted.
        if list.len() >= Self::KEEP {
            let excess = list.len() - Self::KEEP + 1;
            for evicted in list.drain(0..excess) {
                self.data.meta.remove(&(key.to_string(), evicted.id));
            }
        }
        // Insert chronologically while preserving arrival order among messages in the same second.
        let mut at = list.len();
        while at > 0 && list[at - 1].sent > message.sent {
            at -= 1;
        }
        let id = message.id.clone();
        list.insert(at, message);
        if !meta.is_empty() {
            self.data.meta.insert((key.to_string(), id), meta);
        }
        if unread {
            let cur = self.data.unread.get(key).copied().unwrap_or(0);
            self.data.unread.insert(key.to_string(), cur + 1);
        }
        self.save();
        self.emit_changed(key);
        true
    }

    pub fn set_state(&mut self, key: &str, id: &str, state: ChatState) {
        let Some(list) = self.data.chats.get_mut(key) else {
            return;
        };
        let Some(msg) = list.iter_mut().find(|m| m.id == id) else {
            return;
        };
        if msg.state == state {
            return;
        }
        msg.state = state;
        self.save();
        self.emit_changed(key);
    }

    pub fn set_reaction(
        &mut self,
        key: &str,
        id: &str,
        mine: bool,
        emoji: Option<&str>,
    ) -> bool {
        let Some(list) = self.data.chats.get_mut(key) else {
            return false;
        };
        let Some(msg) = list.iter_mut().find(|m| m.id == id) else {
            return false;
        };
        let clean = ChatReaction::clean(emoji);
        let target = if mine {
            &mut msg.my_reaction
        } else {
            &mut msg.their_reaction
        };
        if *target == clean {
            return false;
        }
        *target = clean;
        self.save();
        self.emit_changed(key);
        true
    }

    pub fn find(&self, key: &str, id: &str) -> Option<&FriendMessage> {
        self.with(key).iter().find(|m| m.id == id)
    }

    pub fn mark_read(&mut self, key: &str) {
        if self.data.unread.remove(key).is_none() {
            return;
        }
        self.save();
        self.emit_changed(key);
    }

    pub fn forget(&mut self, key: &str) {
        let had = self.data.chats.remove(key).is_some() | self.data.unread.remove(key).is_some();
        self.data.meta.retain(|(k, _), _| k != key);
        if !had {
            return;
        }
        self.save_now();
        self.emit_changed(key);
    }

    /// Copies the unreadable file to `chats.json.corrupt`; true once that copy is on disk, so
    /// saving may overwrite `chats.json` (C# `BackupCorrupt`). An older backup is never
    /// replaced: it may hold the only copy of an earlier history, so a new one gets a timestamp.
    fn backup_corrupt(path: &Path, log_message: &str) -> bool {
        Diag::log(log_message);
        if SecurityGuards::is_link(path) {
            return false;
        }
        let Ok(bytes) = fs::read(path) else {
            return false;
        };
        let mut backup_os = OsString::from(path.as_os_str());
        backup_os.push(".corrupt");
        let mut backup_path = PathBuf::from(&backup_os);
        if backup_path.exists() || SecurityGuards::is_link(&backup_path) {
            if !SecurityGuards::is_link(&backup_path)
                && fs::read(&backup_path).is_ok_and(|old| old == bytes)
            {
                return true;
            }
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis());
            backup_os.push(format!("-{stamp}"));
            backup_path = PathBuf::from(backup_os);
            if backup_path.exists() || SecurityGuards::is_link(&backup_path) {
                return false;
            }
        }
        SecurityGuards::write_private_file(&backup_path, &bytes).is_ok()
    }

    fn save(&self) {
        if self.path.is_none() || AppSettings::is_read_only() || self.locked || self.unreadable {
            return;
        }
        let Some((delay, schedule)) = &self.save_debounce else {
            self.save_now();
            return;
        };
        self.dirty.store(true, Ordering::Release);
        let was_waiting = self
            .flush_at
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .replace(Instant::now() + *delay)
            .is_some();
        if !was_waiting {
            schedule();
        }
    }

    /// Writes the debounced changes if their wait is over; otherwise how much longer to wait before asking again.
    pub fn flush_due(&self) -> Option<Duration> {
        let at = (*self.flush_at.lock().unwrap_or_else(|p| p.into_inner()))?;
        let left = at.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            return Some(left);
        }
        self.flush();
        None
    }

    /// Writes any debounced changes immediately.
    pub fn flush(&self) {
        *self.flush_at.lock().unwrap_or_else(|p| p.into_inner()) = None;
        if self.dirty.load(Ordering::Acquire) {
            self.save_now();
        }
    }

    fn save_now(&self) {
        self.dirty.store(false, Ordering::Release);
        let Some(path) = &self.path else {
            return;
        };
        if AppSettings::is_read_only() || self.locked || self.unreadable {
            return;
        }
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
            && same_path_lexical(dir, &Diag::folder())
        {
            let _ = SecurityGuards::ensure_private_directory(dir);
        }
        match serde_json::to_string(&self.data) {
            Ok(json) => {
                let payload = if let Some(key) = self.storage_key() {
                    match ChatCrypto::encrypt_storage(&*key, &json) {
                        Ok(enc) => enc.into_bytes(),
                        Err(e) => {
                            Diag::log(&format!("Couldn't encrypt chats: {e}"));
                            return;
                        }
                    }
                } else {
                    json.into_bytes()
                };
                if let Err(e) = SecurityGuards::write_private_file(path, &payload) {
                    Diag::log(&format!("Couldn't save chats: {e}"));
                }
            }
            Err(e) => Diag::log(&format!("Couldn't save chats: {e}")),
        }
    }
}

impl Drop for ChatStore {
    fn drop(&mut self) {
        self.flush();
    }
}

fn lexical_abs(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(p)
    };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn same_path_lexical(a: &Path, b: &Path) -> bool {
    let na = lexical_abs(a);
    let nb = lexical_abs(b);
    #[cfg(windows)]
    {
        na.to_string_lossy()
            .eq_ignore_ascii_case(&nb.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        na == nb
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::crypto::new_guid_n;
    use crate::sharing::friends::FriendIdentity;

    fn msg(id: &str, sent: i64, text: &str) -> FriendMessage {
        FriendMessage {
            id: id.to_string(),
            mine: true,
            text: text.to_string(),
            sent,
            state: ChatState::Sent,
            my_reaction: None,
            their_reaction: None,
            gif: None,
        }
    }

    #[test]
    fn chat_text_clean_from_note_and_grapheme_split() {
        assert!(ChatText::clean(Some("   \x00\x07 ")).is_none());
        assert_eq!(
            ChatText::clean(Some(" a\r\nb\x00 ")).as_deref(),
            Some("a\nb")
        );

        let b64 = STANDARD.encode("hi 👋");
        assert_eq!(ChatText::from_note(Some(&b64)).as_deref(), Some("hi 👋"));
        let too_long_b64 = "A".repeat(2001);
        assert!(ChatText::from_note(Some(&too_long_b64)).is_none());

        // Split multi-codepoint emoji clusters without cutting inside a cluster
        let family = "👨‍👩‍👧";
        let big = format!("{} {}", family.repeat(100), family.repeat(100));
        let chunks = ChatText::split(&big);
        assert!(chunks.len() >= 2);
        for chunk in &chunks {
            assert!(chunk.len() <= ChatText::MAX_BYTES);
            // Every chunk must consist of intact grapheme clusters
            assert_eq!(chunk.graphemes(true).collect::<String>(), *chunk);
        }
    }

    #[test]
    fn chat_reaction_clean_and_quick() {
        assert_eq!(ChatReaction::clean(Some(" ❤️ ")).as_deref(), Some("❤️"));
        assert_eq!(ChatReaction::clean(Some("1️⃣")).as_deref(), Some("1️⃣"));
        assert!(ChatReaction::clean(Some("A")).is_none());
        assert!(ChatReaction::clean(Some("1")).is_none());
        assert!(ChatReaction::clean(Some("ab")).is_none());
        assert!(ChatReaction::clean(Some("😀😁")).is_none());
        assert!(ChatReaction::clean(Some("❤️\n❤️")).is_none());
        assert!(ChatReaction::clean(Some("❤️\u{0007}")).is_none());
        assert!(ChatReaction::clean(Some(&"😀".repeat(5))).is_none()); // >16 UTF-16

        let q = ChatReaction::quick(Some(&["🔥".into(), "bad".into(), "🔥".into()]));
        assert_eq!(q.len(), ChatReaction::QUICK_COUNT);
        assert_eq!(q[0], "🔥");
    }

    #[test]
    fn chat_store_dedup_sort_300_cap_and_corrupt_recovery() {
        let dir = std::env::temp_dir().join(format!(
            "holm-chat-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chats.json");

        let mut store = ChatStore::open(Some(&path));
        for i in 0..305 {
            assert!(store.add("k", msg(&format!("m{i}"), i as i64, "hi"), true));
        }
        assert!(!store.add("k", msg("m304", 304, "dup"), false));
        assert_eq!(store.with("k").len(), 300);
        assert_eq!(store.with("k")[0].id, "m5");
        assert_eq!(store.unread("k"), 305);

        // Out-of-order insert sorts chronologically
        assert!(store.add("k2", msg("b", 200, "second"), false));
        assert!(store.add("k2", msg("a", 100, "first"), false));
        assert_eq!(store.with("k2")[0].id, "a");
        assert_eq!(store.with("k2")[1].id, "b");

        store.mark_read("k");
        assert_eq!(store.unread("k"), 0);

        // Reopen from disk
        let reopened = ChatStore::open(Some(&path));
        assert_eq!(reopened.with("k").len(), 300);
        assert_eq!(reopened.with("k2")[0].id, "a");

        // Corrupt file recovers empty, backs up to .corrupt, then new history is saved again
        fs::write(&path, b"{not valid json").unwrap();
        let mut recovered = ChatStore::open(Some(&path));
        assert!(recovered.with("k").is_empty());
        assert!(!recovered.is_unreadable());
        let corrupt = dir.join("chats.json.corrupt");
        assert_eq!(fs::read_to_string(&corrupt).unwrap(), "{not valid json");
        recovered.add("k", msg("new", 10, "kept after the backup"), false);
        assert!(fs::read_to_string(&path).unwrap().contains("kept after the backup"));
        assert_eq!(ChatStore::open(Some(&path)).with("k").len(), 1);

        // A second damaged file never replaces the first backup.
        fs::write(&path, b"{also broken").unwrap();
        let again = ChatStore::open(Some(&path));
        assert!(!again.is_unreadable());
        assert_eq!(fs::read_to_string(&corrupt).unwrap(), "{not valid json");
        let stamped = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("chats.json.corrupt-"))
            .count();
        assert_eq!(stamped, 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn slow_clock_message_kept_when_full_and_same_second_preserves_order() {
        let mut store = ChatStore::open(None);
        for i in 0..ChatStore::KEEP {
            assert!(store.add("k", msg(&i.to_string(), 1000 + i as i64, &i.to_string()), false));
        }
        assert!(store.add("k", msg("old", 5, "old clock"), true));
        assert_eq!(store.with("k").len(), ChatStore::KEEP);
        assert_eq!(store.with("k")[0].id, "old");

        let mut same = ChatStore::open(None);
        for i in 0..40 {
            same.add("k", msg(&format!("p{i}"), 50, &i.to_string()), false);
        }
        same.add("k", msg("late", 10, "late"), false);
        let texts: Vec<&str> = same.with("k").iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts[0], "late");
        for i in 0..40 {
            assert_eq!(texts[i + 1], i.to_string());
        }
    }

    #[test]
    fn clean_gif_url_enforces_allowlist() {
        assert_eq!(
            clean_gif_url(Some("https://media.giphy.com/media/abc/giphy.gif")).as_deref(),
            Some("https://media.giphy.com/media/abc/giphy.gif")
        );
        assert!(clean_gif_url(Some("http://media.giphy.com/media/abc/giphy.gif")).is_none());
        assert!(clean_gif_url(Some("https://evil.example.com/a.gif")).is_none());
        assert!(clean_gif_url(Some("https://127.0.0.1/a.gif")).is_none());
    }

    #[test]
    fn chat_store_handles_null_fields_and_creates_private_diag_folder() {
        let dir = std::env::temp_dir().join(format!(
            "holm-chat-null-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chats.json");

        fs::write(&path, r#"{"Chats":null,"Unread":null}"#).unwrap();
        let store = ChatStore::open(Some(&path));
        assert!(store.with("any").is_empty());
        assert_eq!(store.unread_total(), 0);

        fs::write(
            &path,
            r#"{"Chats":{"k":[{"Id":null,"Mine":null,"Text":null,"Sent":null,"State":null}]},"Unread":{"k":1}}"#,
        )
        .unwrap();
        let store2 = ChatStore::open(Some(&path));
        assert_eq!(store2.with("k").len(), 1);
        assert_eq!(store2.unread("k"), 1);

        let _diag_lock = Diag::test_env_lock().lock().unwrap_or_else(|p| p.into_inner());
        let prev = std::env::var_os("HOLM_DATA");
        let fresh_diag = dir.join("fresh_diag");
        // SAFETY: serialized via Diag::test_env_lock().
        unsafe {
            std::env::set_var("HOLM_DATA", &fresh_diag);
        }
        assert!(!fresh_diag.exists());
        let mut diag_store = ChatStore::open(Some(&fresh_diag.join("chats.json")));
        assert!(diag_store.add("k", msg("m1", 10, "hi"), false));
        assert!(fresh_diag.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&fresh_diag).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
        if let Some(v) = prev {
            unsafe {
                std::env::set_var("HOLM_DATA", v);
            }
        } else {
            unsafe {
                std::env::remove_var("HOLM_DATA");
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn chat_store_encrypts_at_rest_migrates_plaintext_and_protects_locked_and_corrupt_files() {
        let dir = std::env::temp_dir().join(format!(
            "holm-chat-enc-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chats.json");

        let id_a = FriendIdentity::create("Alice", None).unwrap();
        let id_b = FriendIdentity::create("Bob", None).unwrap();
        let key_a = ChatCrypto::derive_storage_key(&id_a).unwrap().to_vec();
        let key_b = ChatCrypto::derive_storage_key(&id_b).unwrap().to_vec();

        // Legacy plaintext migrates to HMC1\n when opened with a key.
        let mut legacy = ChatStore::open(Some(&path));
        legacy.add("k", msg("1", 10, "secret message"), false);
        assert!(fs::read_to_string(&path).unwrap().contains("secret message"));

        let ka = key_a.clone();
        let migrated = ChatStore::open_with_key(Some(&path), Some(Arc::new(move || Some(ka.clone()))));
        assert!(migrated.is_encrypted_at_rest());
        assert!(!migrated.is_locked());
        assert!(!migrated.is_unreadable());
        let disk = fs::read_to_string(&path).unwrap();
        assert!(disk.starts_with(ChatCrypto::STORAGE_HEADER));
        assert!(!disk.contains("secret message"));
        assert_eq!(migrated.with("k")[0].text, "secret message");

        // Opened without key -> locked, never overwrites disk, merges when key arrives.
        let active: Arc<std::sync::Mutex<Option<Vec<u8>>>> =
            Arc::new(std::sync::Mutex::new(None));
        let active_cb = Arc::clone(&active);
        let mut locked = ChatStore::open_with_key(
            Some(&path),
            Some(Arc::new(move || active_cb.lock().unwrap().clone())),
        );
        assert!(locked.is_locked());
        assert!(!locked.is_encrypted_at_rest());
        assert!(locked.with("k").is_empty());
        locked.add(
            "k",
            FriendMessage {
                mine: false,
                state: ChatState::Received,
                ..msg("2", 20, "while locked")
            },
            true,
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), disk);

        *active.lock().unwrap() = Some(key_a.clone());
        locked.refresh_encryption();
        assert!(!locked.is_locked());
        assert!(locked.is_encrypted_at_rest());
        assert_eq!(locked.with("k").len(), 2);
        assert_eq!(locked.with("k")[0].text, "secret message");
        assert_eq!(locked.with("k")[1].text, "while locked");
        assert_eq!(locked.unread("k"), 1);

        // Identity change -> re-encrypts immediately under key_b.
        *active.lock().unwrap() = Some(key_b.clone());
        locked.refresh_encryption();
        let kb = key_b.clone();
        let with_b = ChatStore::open_with_key(Some(&path), Some(Arc::new(move || Some(kb.clone()))));
        assert_eq!(with_b.with("k").len(), 2);

        // Wrong key -> backs up to .corrupt first; only then may chats.json be written again.
        let disk_b = fs::read_to_string(&path).unwrap();
        let ka2 = key_a.clone();
        let mut wrong =
            ChatStore::open_with_key(Some(&path), Some(Arc::new(move || Some(ka2.clone()))));
        assert!(!wrong.is_locked());
        assert!(!wrong.is_unreadable());
        assert!(wrong.with("k").is_empty());
        let corrupt_path = dir.join("chats.json.corrupt");
        assert!(corrupt_path.exists());
        assert!(
            ChatCrypto::decrypt_storage(&key_b, &fs::read_to_string(&corrupt_path).unwrap())
                .is_some()
        );
        wrong.add("k", msg("3", 30, "new history"), false);
        assert_ne!(fs::read_to_string(&path).unwrap(), disk_b);
        assert_eq!(fs::read_to_string(&corrupt_path).unwrap(), disk_b);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn chat_text_bounds_newlines_and_reactions_reject_spoof_characters() {
        // ChatText rejects >40 newlines in clean and bounds each chunk to <=40 newlines in split.
        let flood = vec!["a"; 100].join("\n");
        assert!(ChatText::clean(Some(&flood)).is_none());
        let parts = ChatText::split(&flood);
        assert!(parts.len() >= 3);
        assert!(parts.iter().all(|p| p.matches('\n').count() <= ChatText::MAX_NEWLINES));
        assert_eq!(parts.join("\n"), flood);
        let forty = vec!["a"; 41].join("\n");
        assert_eq!(ChatText::clean(Some(&forty)).as_deref(), Some(forty.as_str()));

        // Bidi and invisible format characters go; line breaks and ZWJ emoji stay.
        assert_eq!(
            ChatText::clean(Some("\u{202E}hi\u{200B}\r\nthere 👨\u{200D}👩\u{200D}👧")).as_deref(),
            Some("hi\nthere 👨\u{200D}👩\u{200D}👧")
        );

        assert_eq!(ChatReaction::clean(Some("👨\u{200D}👩\u{200D}👧")).as_deref(), Some("👨\u{200D}👩\u{200D}👧"));
        assert!(ChatReaction::clean(Some("👍\u{202E}")).is_none());
        assert!(ChatReaction::clean(Some("!\u{0301}\u{0302}\u{0303}")).is_none());
        assert!(ChatReaction::clean(Some("!\u{0301}\u{0302}")).is_some());
        assert!(ChatReaction::clean(Some("#\u{FE0F}\u{20E3}")).is_some());
    }

    #[test]
    fn chat_store_caps_groups_and_flushes_debounced_saves() {
        let dir = std::env::temp_dir().join(format!(
            "holm-chat-cap-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chats.json");
        let group = |name: String| StoredChatGroup {
            id: new_guid_n(),
            name,
            ..Default::default()
        };

        let scheduled = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&scheduled);
        let mut store = ChatStore::open_debounced(
            Some(&path),
            None,
            Some((
                Duration::from_secs(5),
                Arc::new(move || {
                    count.fetch_add(1, Ordering::SeqCst);
                }),
            )),
        );
        for i in 0..ChatStore::MAX_GROUPS {
            assert!(store.try_save_group(group(format!("G{i}"))));
        }
        assert!(!store.try_save_group(group("Overflow".into())));
        // Nothing is written while the saves wait, and the wait was started once.
        assert!(!path.exists());
        assert_eq!(scheduled.load(Ordering::SeqCst), 1);
        assert!(store.flush_due().is_some_and(|left| left <= Duration::from_secs(5)));
        store.flush();
        assert!(store.flush_due().is_none());
        assert_eq!(ChatStore::open(Some(&path)).groups().len(), ChatStore::MAX_GROUPS);

        // Leaving is written at once; a later change waits again and is written when the store goes.
        let first = store.groups()[0].id.clone();
        store.leave_group(&first);
        assert_eq!(ChatStore::open(Some(&path)).groups().len(), ChatStore::MAX_GROUPS - 1);
        assert!(store.try_save_group(group("Again".into())));
        assert_eq!(scheduled.load(Ordering::SeqCst), 2);
        drop(store);
        assert_eq!(ChatStore::open(Some(&path)).groups().len(), ChatStore::MAX_GROUPS);

        // A file with more groups than the cap is cut down when it is read.
        let many: Vec<serde_json::Value> = (0..ChatStore::MAX_GROUPS + 5)
            .map(|i| serde_json::json!({ "Id": new_guid_n(), "Name": format!("G{i}"), "Version": 1 }))
            .collect();
        fs::write(&path, serde_json::json!({ "Groups": many }).to_string()).unwrap();
        assert_eq!(ChatStore::open(Some(&path)).groups().len(), ChatStore::MAX_GROUPS);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn chat_edit_group_reactions_and_server_timestamp_clamping() {
        let dir = std::env::temp_dir().join(format!(
            "holm-chat-edit-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chats.json");

        let mut store = ChatStore::open(Some(&path));
        let group_id = new_guid_n();
        let group_key = ChatStore::group_key(&group_id);
        assert!(ChatStore::is_group_key(&group_key));

        store.save_group(StoredChatGroup {
            id: group_id.clone(),
            name: "Crew".to_string(),
            color: Some("#34C759".to_string()),
            version: 1,
            members: vec![StoredGroupMember {
                key: "aliceKey".to_string(),
                name: "Alice".to_string(),
                topic: "t1".to_string(),
                server: None,
            }],
            gone: Vec::new(),
            created: 100,
        });
        assert_eq!(store.get_group(&group_id).unwrap().name, "Crew");

        store.add("friendA", msg("m1", 10, "helo"), false);
        store.add(
            "friendA",
            FriendMessage {
                mine: false,
                state: ChatState::Received,
                ..msg("m2", 11, "hi there")
            },
            true,
        );
        store.add(
            "friendA",
            FriendMessage {
                gif: Some("https://media.giphy.com/media/abc/giphy.gif".to_string()),
                ..msg("g1", 12, "https://media.giphy.com/media/abc/giphy.gif")
            },
            false,
        );

        assert!(!store.edit("friendA", "m1", "spoofed", false, None));
        assert!(!store.edit("friendA", "m2", "spoofed", true, None));
        assert!(!store.edit("friendA", "g1", "not a gif", true, None));
        assert!(!store.edit("friendA", "m1", "helo", true, None));
        assert!(!store.is_edited("friendA", "m1"));

        assert!(store.edit("friendA", "m1", "hello", true, None));
        assert!(store.edit_message("friendA", "m2", "hi everyone", false, None));
        assert_eq!(store.find("friendA", "m1").unwrap().text, "hello");
        assert!(store.is_edited("friendA", "m1"));
        assert_eq!(store.find("friendA", "m2").unwrap().text, "hi everyone");
        assert!(store.is_edited("friendA", "m2"));

        store.add_with_meta(
            &group_key,
            FriendMessage {
                mine: false,
                state: ChatState::Received,
                ..msg("gm1", 20, "orig")
            },
            ChatMessageMeta {
                sender_key: Some("aliceKey".to_string()),
                sender_name: Some("Alice".to_string()),
                group_reactions: None,
                edited: false,
            },
            true,
        );
        assert!(!store.edit(&group_key, "gm1", "tampered", false, Some("bobKey")));
        assert!(!store.edit(&group_key, "gm1", "tampered", false, None));
        assert!(store.edit(&group_key, "gm1", "fixed", false, Some("aliceKey")));
        assert!(store.set_group_reaction(&group_id, "gm1", "aliceKey", false, Some("🔥")));
        assert!(store.set_group_reaction(&group_id, "gm1", "meKey", true, Some("❤️")));
        assert_eq!(store.find(&group_key, "gm1").unwrap().my_reaction.as_deref(), Some("❤️"));
        assert_eq!(
            store
                .message_meta(&group_key, "gm1")
                .unwrap()
                .group_reactions
                .as_ref()
                .unwrap()
                .len(),
            2
        );

        let mut reloaded = ChatStore::open(Some(&path));
        assert_eq!(reloaded.find("friendA", "m1").unwrap().text, "hello");
        assert!(reloaded.is_edited("friendA", "m1"));
        assert_eq!(reloaded.find(&group_key, "gm1").unwrap().text, "fixed");
        assert!(reloaded.is_edited(&group_key, "gm1"));
        assert_eq!(
            reloaded
                .message_meta(&group_key, "gm1")
                .unwrap()
                .sender_key
                .as_deref(),
            Some("aliceKey")
        );

        reloaded.leave_group(&group_id);
        assert!(reloaded.has_left(&group_id));
        assert!(reloaded.get_group(&group_id).is_none());
        assert!(reloaded.with(&group_key).is_empty());

        // Server timestamp clamping matches C#: Math.Min(note.Sent, now - Math.Max(0, age))
        assert_eq!(clamp_server_timestamp(1000, 1010, 60), 950);
        assert_eq!(clamp_server_timestamp(1050, 1010, -60), 1010);
        assert_eq!(clamp_server_timestamp(900, 1010, 60), 900);

        let _ = fs::remove_dir_all(&dir);
    }
}
