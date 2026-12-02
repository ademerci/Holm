use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Deserializer, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use url::{Host, Url};

use crate::diag::Diag;
use crate::security::SecurityGuards;
use crate::settings::AppSettings;

pub type ChatChangedCallback = Arc<dyn Fn(&str) + Send + Sync>;

/// Message text as it may travel: one note's worth, without control characters other than line breaks.
pub struct ChatText;

impl ChatText {
    pub const MAX_BYTES: usize = 1500;

    /// Decodes the base64 UTF-8 text a note carries; `None` if missing, >2000 base64 chars, or invalid base64.
    pub fn from_note(base64_str: Option<&str>) -> Option<String> {
        let b64 = base64_str?;
        if b64.encode_utf16().count() > Self::MAX_BYTES.div_ceil(3) * 4 {
            return None;
        }
        let bytes = STANDARD.decode(b64).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Keeps `\n` (normalizing `\r\n` -> `\n`), drops other control chars, trims, enforces `<= MAX_BYTES`.
    pub fn clean(text: Option<&str>) -> Option<String> {
        let text = text?;
        let replaced = text.replace("\r\n", "\n");
        let cleaned: String = replaced
            .chars()
            .filter(|&c| c == '\n' || !c.is_control())
            .collect();
        let trimmed = cleaned.trim();
        if trimmed.is_empty() || trimmed.len() > Self::MAX_BYTES {
            return None;
        }
        Some(trimmed.to_string())
    }

    /// Splits a long text into chunks of at most `MAX_BYTES`, along grapheme boundaries, preferring whitespace.
    pub fn split(text: &str) -> Vec<String> {
        let replaced = text.replace("\r\n", "\n");
        let cleaned: String = replaced
            .chars()
            .filter(|&c| c == '\n' || !c.is_control())
            .collect();
        let mut rest = cleaned.trim().to_string();
        let mut parts = Vec::new();

        while !rest.is_empty() {
            if rest.len() <= Self::MAX_BYTES {
                parts.push(rest);
                break;
            }
            let mut bytes = 0usize;
            let mut cut = 0usize;
            let mut last_space: Option<usize> = None;
            for (idx, g) in rest.grapheme_indices(true) {
                if bytes + g.len() > Self::MAX_BYTES {
                    break;
                }
                bytes += g.len();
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
        if text.chars().any(|c| c.is_control() || c.is_whitespace()) {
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

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct ChatData {
    #[serde(deserialize_with = "null_as_default")]
    chats: HashMap<String, Vec<FriendMessage>>,
    #[serde(deserialize_with = "null_as_default")]
    unread: HashMap<String, i32>,
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Persistent per-friend conversation store (`chats.json`, max 300 messages per friend, mode `0600`).
pub struct ChatStore {
    path: Option<PathBuf>,
    data: ChatData,
    on_changed: RwLock<Option<ChatChangedCallback>>,
}

impl ChatStore {
    pub const KEEP: usize = 300;

    pub fn open(path: Option<&Path>) -> Self {
        let path_buf = path.map(Path::to_path_buf);
        let data = match &path_buf {
            Some(p) if p.exists() => {
                SecurityGuards::set_private_permissions(p);
                match fs::read_to_string(p) {
                    Ok(raw) => serde_json::from_str::<ChatData>(&raw).unwrap_or_else(|e| {
                        Diag::log(&format!("Chats unreadable, starting empty: {e}"));
                        ChatData::default()
                    }),
                    Err(e) => {
                        Diag::log(&format!("Chats unreadable, starting empty: {e}"));
                        ChatData::default()
                    }
                }
            }
            _ => ChatData::default(),
        };
        Self {
            path: path_buf,
            data,
            on_changed: RwLock::new(None),
        }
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
        let list = self.data.chats.entry(key.to_string()).or_default();
        if list.iter().any(|m| m.id == message.id) {
            return false;
        }
        list.push(message);
        if list.len() > 1 && list[list.len() - 2].sent > list[list.len() - 1].sent {
            list.sort_by_key(|m| m.sent);
        }
        if list.len() > Self::KEEP {
            let excess = list.len() - Self::KEEP;
            list.drain(0..excess);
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
        if !had {
            return;
        }
        self.save();
        self.emit_changed(key);
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if AppSettings::is_read_only() {
            return;
        }
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
            && same_path_lexical(dir, &Diag::folder())
        {
            let _ = SecurityGuards::ensure_private_directory(dir);
        }
        match serde_json::to_vec(&self.data) {
            Ok(bytes) => {
                if let Err(e) = SecurityGuards::write_private_file(path, &bytes) {
                    Diag::log(&format!("Couldn't save chats: {e}"));
                }
            }
            Err(e) => Diag::log(&format!("Couldn't save chats: {e}")),
        }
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

        // Corrupt file recovers empty
        fs::write(&path, b"{not valid json").unwrap();
        let recovered = ChatStore::open(Some(&path));
        assert!(recovered.with("k").is_empty());

        let _ = fs::remove_dir_all(&dir);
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

        fs::write(
            &path,
            r#"{"Chats":null,"Unread":null}"#,
        )
        .unwrap();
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
        unsafe { std::env::set_var("HOLM_DATA", &fresh_diag); }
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
            unsafe { std::env::set_var("HOLM_DATA", v); }
        } else {
            unsafe { std::env::remove_var("HOLM_DATA"); }
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
