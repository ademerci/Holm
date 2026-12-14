use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::Read;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

use aws_lc_rs::constant_time;
use base64::Engine as _;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use url::{Host, Url};

use crate::security::SecurityGuards;

use super::crypto::{CryptoError, base64url_encode};
use super::file_transfer::FileTransfer;
use super::friends::{FriendIdentity, InboxEndpoints};

/// Standard-alphabet decoder as lenient as .NET `Convert.FromBase64String`: stray trailing bits are ignored.
const LENIENT_BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::RequireCanonical),
);

/// The only DER encoding of a NIST P-256 `SubjectPublicKeyInfo` header .NET exports: 26 bytes, then `04 || X || Y`.
const P256_SPKI_PREFIX: [u8; 27] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01, 0x06, 0x08, 0x2A,
    0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04,
];
const P256_SPKI_LEN: usize = 91;

/// Sharing-layer security helpers: canonical NIST P-256 key validation, strict topic/color/URI checks,
/// Unicode bidi/format character stripping, constant-time comparisons, and local-LAN address checks.
pub struct SharingGuards;

impl SharingGuards {
    pub const MAX_TOPIC_LENGTH: usize = 64;

    /// `FriendIdentity.FromBase64Url` of the C# build: Base64Url or standard Base64, padded or not.
    pub(crate) fn from_base64_url(text: &str) -> Option<Vec<u8>> {
        let mut s: String = text
            .chars()
            .map(|c| match c {
                '-' => '+',
                '_' => '/',
                other => other,
            })
            .collect();
        let units = s.encode_utf16().count();
        for _ in 0..(4 - units % 4) % 4 {
            s.push('=');
        }
        // .NET skips these four white-space characters anywhere in Base64 text.
        s.retain(|c| !matches!(c, ' ' | '\t' | '\r' | '\n'));
        LENIENT_BASE64.decode(s).ok()
    }

    /// Decodes a Base64Url P-256 SubjectPublicKeyInfo string, validates it uses NIST P-256 with no trailing bytes,
    /// and returns the canonical unpadded 122-char Base64Url encoding so non-canonical variants map to one identity.
    pub fn try_canonicalize_p256_key(raw_base64_url: Option<&str>) -> Option<String> {
        Self::import_canonical_p256_public_key(raw_base64_url?)
            .ok()
            .map(|(_, canonical)| canonical)
    }

    /// Validates a NIST P-256 public key and returns its DER SPKI and its canonical unpadded Base64Url SPKI string.
    pub fn import_canonical_p256_public_key(
        raw_base64_url: &str,
    ) -> Result<(Vec<u8>, String), CryptoError> {
        if raw_base64_url.trim().is_empty() || raw_base64_url.encode_utf16().count() > 200 {
            return Err(CryptoError::InvalidPublicKey("Invalid public key length."));
        }
        let spki = Self::from_base64_url(raw_base64_url).ok_or(CryptoError::InvalidBase64Url)?;
        SecurityGuards::import_p256_public_key(&spki).map_err(CryptoError::InvalidPublicKey)?;
        // .NET only imports (and re-exports) the uncompressed named-curve form, which has one DER encoding.
        if spki.len() != P256_SPKI_LEN || spki[..P256_SPKI_PREFIX.len()] != P256_SPKI_PREFIX {
            return Err(CryptoError::InvalidPublicKey("Key is not canonical NIST P-256 SPKI."));
        }
        let canonical = base64url_encode(&spki);
        Ok((spki, canonical))
    }

    /// Strict ASCII topic check (`[A-Za-z0-9_-]{1,64}`); never matches trailing newlines.
    pub fn is_valid_topic(topic: Option<&str>) -> bool {
        let Some(topic) = topic else {
            return false;
        };
        !topic.is_empty()
            && topic.len() <= Self::MAX_TOPIC_LENGTH
            && topic
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }

    /// Strict `#RRGGBB` color check.
    pub fn is_valid_color(color: Option<&str>) -> bool {
        let Some(color) = color else {
            return false;
        };
        let bytes = color.as_bytes();
        bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit)
    }

    /// Constant-time UTF-8 comparison for secret tokens/proofs.
    pub fn fixed_time_equals(a: Option<&str>, b: Option<&str>) -> bool {
        let (Some(a), Some(b)) = (a, b) else {
            return false;
        };
        a.len() == b.len() && constant_time::verify_slices_are_equal(a.as_bytes(), b.as_bytes()).is_ok()
    }

    /// Unicode category Cf (Format) inside the Basic Multilingual Plane, which is all a .NET `char` can be.
    fn is_bmp_format_char(c: char) -> bool {
        matches!(
            c,
            '\u{00AD}'
                | '\u{0600}'..='\u{0605}'
                | '\u{061C}'
                | '\u{06DD}'
                | '\u{070F}'
                | '\u{0890}'..='\u{0891}'
                | '\u{08E2}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
        )
    }

    /// True for Unicode bidirectional overrides/isolates, line/paragraph separators, and invisible/zero-width
    /// spoofing characters (preserving ZWJ U+200D when `allow_zwj` is true for multi-codepoint emoji).
    pub fn is_unsafe_format_char(c: char, allow_zwj: bool) -> bool {
        if allow_zwj && c == '\u{200D}' {
            return false;
        }
        if FileTransfer::is_direction_mark(c) {
            return true;
        }
        if matches!(
            c,
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{00AD}' | '\u{034F}' | '\u{180E}'
                | '\u{2028}' | '\u{2029}' | '\u{FEFF}'
                | '\u{2060}'..='\u{2064}'
                | '\u{FFF9}'..='\u{FFFB}'
        ) {
            return true;
        }
        Self::is_bmp_format_char(c)
    }

    /// Removes control characters (optionally keeping `'\n'`), bidi overrides, invisible format spoof chars,
    /// and Unicode Tag characters.
    pub fn strip_unsafe_text(text: Option<&str>, keep_newlines: bool, allow_zwj: bool) -> String {
        let Some(text) = text else {
            return String::new();
        };
        let normalized;
        let text = if keep_newlines {
            normalized = text.replace("\r\n", "\n");
            normalized.as_str()
        } else {
            text
        };
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            // The C# build drops every pair that starts with the high surrogate U+DB40: U+E0000..U+E03FF.
            if ('\u{E0000}'..='\u{E03FF}').contains(&c) {
                continue;
            }
            if keep_newlines && c == '\n' {
                out.push('\n');
                continue;
            }
            if c.is_control() || Self::is_unsafe_format_char(c, allow_zwj) {
                continue;
            }
            out.push(c);
        }
        out
    }

    /// Strict inbox server URL check: public HTTPS (or test loopback), not blocked, root path only (`"/"` or `""`),
    /// and default port 443 in production.
    pub fn is_safe_inbox_server_uri(url: Option<&str>, loopback_allowed: bool) -> bool {
        let Some(url) = url else {
            return false;
        };
        if url.trim().is_empty() {
            return false;
        }
        let normalized = url.trim().trim_end_matches('/');
        if FriendIdentity::is_blocked_server(Some(normalized)) {
            return false;
        }
        if !SecurityGuards::is_safe_public_https_uri_with_loopback(Some(normalized), loopback_allowed)
        {
            return false;
        }
        let Ok(uri) = Url::parse(normalized) else {
            return false;
        };
        if !matches!(uri.path(), "" | "/") {
            return false;
        }
        let is_loopback_host = match uri.host() {
            Some(Host::Ipv4(v4)) => v4.is_loopback(),
            Some(Host::Ipv6(v6)) => {
                v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
            }
            Some(Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
            None => false,
        };
        let is_test_loopback = loopback_allowed && is_loopback_host;
        // `Url::port` is `None` exactly when the port is the scheme's default.
        is_test_loopback || uri.port().is_none()
    }

    /// True only when `server` targets a trusted inbox host: Holm's relay, legacy ntfy.sh (only when
    /// `allow_legacy_ntfy` is enabled), or the user's explicitly configured custom server.
    pub fn is_trusted_inbox_server(
        server: Option<&str>,
        configured_custom_server: Option<&str>,
        allow_legacy_ntfy: bool,
    ) -> bool {
        Self::is_trusted_inbox_server_in(
            server,
            configured_custom_server,
            allow_legacy_ntfy,
            &InboxEndpoints::default(),
            SecurityGuards::allow_loopback_for_tests(),
        )
    }

    pub fn is_trusted_inbox_server_in(
        server: Option<&str>,
        configured_custom_server: Option<&str>,
        allow_legacy_ntfy: bool,
        endpoints: &InboxEndpoints,
        loopback_allowed: bool,
    ) -> bool {
        let normalized = endpoints.normalize_server(server);
        if !Self::is_safe_inbox_server_uri(Some(&normalized), loopback_allowed) {
            return false;
        }
        let relay = endpoints.normalize_server(Some(&endpoints.relay_server));
        if normalized.eq_ignore_ascii_case(&relay) {
            return true;
        }
        if allow_legacy_ntfy {
            let legacy = endpoints.normalize_server(Some(&endpoints.default_server));
            if normalized.eq_ignore_ascii_case(&legacy) {
                return true;
            }
        }
        if let Some(custom) = configured_custom_server.filter(|c| !c.trim().is_empty()) {
            let custom = endpoints.normalize_server(Some(custom));
            if Self::is_safe_inbox_server_uri(Some(&custom), loopback_allowed)
                && normalized.eq_ignore_ascii_case(&custom)
            {
                return true;
            }
        }
        false
    }

    /// True only for local unicast LAN/loopback addresses (RFC1918, IPv4/IPv6 link-local, IPv6 ULA, loopback).
    /// Rejects public Internet IPs, unspecified 0.0.0.0/::, broadcast, and multicast addresses.
    pub fn is_local_lan_address(ip: Option<IpAddr>) -> bool {
        let Some(ip) = ip else {
            return false;
        };
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
            v4 => v4,
        };
        match ip {
            IpAddr::V4(v4) => {
                if v4.is_loopback() {
                    return true;
                }
                let b = v4.octets();
                if b[0] == 0 || b[0] >= 224 {
                    return false; // unspecified, multicast, broadcast/reserved
                }
                b[0] == 10 // 10.0.0.0/8
                    || (b[0] == 172 && (16..=31).contains(&b[1])) // 172.16.0.0/12
                    || (b[0] == 192 && b[1] == 168) // 192.168.0.0/16
                    || (b[0] == 169 && b[1] == 254) // 169.254.0.0/16 link-local
                    || (b[0] == 100 && (b[1] & 0xC0) == 64) // 100.64.0.0/10 shared/CGNAT LAN
            }
            IpAddr::V6(v6) => {
                if v6.is_loopback() {
                    return true;
                }
                if v6.is_unspecified() || v6.is_multicast() {
                    return false;
                }
                let b = v6.octets();
                (b[0] == 0xFE && (b[1] & 0xC0) == 0x80) // fe80::/10 link-local
                    || (b[0] & 0xFE) == 0xFC // fc00::/7 ULA
            }
        }
    }

    /// True if a filename has a dangerous OS execution extension or is extensionless (when untrusted).
    pub fn is_dangerous_or_extensionless_file(name_or_path: Option<&str>) -> bool {
        if SecurityGuards::is_dangerous_open_extension(name_or_path) {
            return true;
        }
        let trimmed = name_or_path
            .unwrap_or("")
            .trim()
            .trim_end_matches(['.', ' ']);
        // `Path.GetExtension`: what follows the last dot of the last path segment, if anything does.
        // On Windows a colon ends the name too (drive, alternate data stream): "doc.pdf:x" has no
        // extension the shell would go by.
        let separators: &[char] = if cfg!(windows) { &['/', '\\', ':'] } else { &['/', '\\'] };
        let name = trimmed.rsplit(separators).next().unwrap_or("");
        match name.rfind('.') {
            Some(dot) => dot + 1 == name.len(),
            None => true,
        }
    }

    /// True if a received file on disk should never be offered a one-click OS "Open" button: dangerous or
    /// missing extension, symbolic link/reparse point, unreadable, or executable/script/launcher magic bytes.
    pub fn is_dangerous_received_file(path: Option<&str>) -> bool {
        let Some(path) = path.filter(|p| !p.trim().is_empty()) else {
            return true;
        };
        if Self::is_dangerous_or_extensionless_file(Some(path)) {
            return true;
        }
        if SecurityGuards::is_link(Path::new(path)) {
            return true;
        }
        Self::has_dangerous_file_header(Path::new(path))
    }

    /// Inspects the first bytes of a file for executable, script, or launcher magic headers (fail-closed on I/O error).
    pub fn has_dangerous_file_header(path: &Path) -> bool {
        let mut buf = [0u8; 64];
        match std::fs::File::open(path).and_then(|mut file| file.read(&mut buf)) {
            Ok(read) => Self::has_dangerous_magic_bytes(&buf[..read]),
            Err(_) => true, // fail closed when file header cannot be inspected
        }
    }

    pub fn has_dangerous_magic_bytes(mut header: &[u8]) -> bool {
        if header.starts_with(b"MZ") {
            return true; // PE / DOS executable
        }
        if header.starts_with(b"\x7FELF") {
            return true;
        }
        if header.len() >= 4
            && ((header[0] == 0xFE
                && header[1] == 0xED
                && header[2] == 0xFA
                && (header[3] == 0xCE || header[3] == 0xCF))
                || ((header[0] == 0xCE || header[0] == 0xCF)
                    && header[1] == 0xFA
                    && header[2] == 0xED
                    && header[3] == 0xFE)
                || header[..4] == [0xCA, 0xFE, 0xBA, 0xBE])
        {
            return true; // Mach-O / Java class
        }
        // Strip optional UTF-8 BOM before checking script/launcher text headers.
        if header.starts_with(&[0xEF, 0xBB, 0xBF]) {
            header = &header[3..];
        }
        if header.starts_with(b"#!") {
            return true; // Unix shebang
        }
        // Trim leading ASCII whitespace / newlines before checking [Desktop Entry].
        let offset = header
            .iter()
            .position(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
            .unwrap_or(header.len());
        let rest = &header[offset..];
        let desktop = b"[Desktop Entry]";
        rest.len() >= desktop.len() && rest[..desktop.len()].eq_ignore_ascii_case(desktop)
    }
}

/// Bounded LRU string set.
pub(crate) struct BoundedLruSet {
    capacity: usize,
    tick: u64,
    map: HashMap<String, u64>,
    order: BTreeMap<u64, String>,
}

impl BoundedLruSet {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity >= 1, "capacity");
        Self {
            capacity,
            tick: 0,
            map: HashMap::new(),
            order: BTreeMap::new(),
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    fn touch(&mut self, value: &str) -> bool {
        let Some(at) = self.map.get_mut(value) else {
            return false;
        };
        self.order.remove(at);
        self.tick += 1;
        *at = self.tick;
        self.order.insert(self.tick, value.to_string());
        true
    }

    pub fn contains(&mut self, value: &str) -> bool {
        self.touch(value)
    }

    /// Adds `value`; returns true if it was not already present.
    pub fn add(&mut self, value: &str) -> bool {
        if self.touch(value) {
            return false;
        }
        while self.map.len() >= self.capacity {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            self.map.remove(&oldest);
        }
        self.tick += 1;
        self.map.insert(value.to_string(), self.tick);
        self.order.insert(self.tick, value.to_string());
        true
    }

    #[cfg(test)]
    pub fn remove(&mut self, value: &str) -> bool {
        let Some(at) = self.map.remove(value) else {
            return false;
        };
        self.order.remove(&at);
        true
    }

    #[cfg(test)]
    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

/// Categories of incoming peer events governed by [`PeerGuard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PeerEventKind {
    Chat,
    ReactionOrEdit,
    Profile,
    Offer,
    GroupInvite,
    GroupChat,
    Presence,
    DeviceQuery,
    StrangerRequest,
}

struct Bucket {
    tokens: f64,
    last_refill: i64,
}

#[derive(Default)]
struct PeerState {
    buckets: HashMap<PeerEventKind, Bucket>,
    violations: VecDeque<i64>,
    quarantine_strikes: usize,
    quarantined_until: i64,
    last_strike_at: i64,
    last_seen_at: i64,
    last_offer_at: i64,
    offer_cooldown_until: i64,
    consecutive_declines: i64,
    last_decline_at: i64,
    last_audit_log_at: i64,
}

#[derive(Default)]
struct PeerGuardState {
    peers: HashMap<String, PeerState>,
    global_stranger_hits: VecDeque<i64>,
}

pub type PeerAuditLog = Arc<dyn Fn(&str) + Send + Sync>;

/// Per-canonical-peer token-bucket rate limiter, offer cooldown tracker, and escalating auto-quarantine
/// circuit breaker (5m -> 30m -> 24h) defending Holm against hostile friends and strangers.
pub struct PeerGuard {
    gate: Mutex<PeerGuardState>,
    audit_log: Option<PeerAuditLog>,
}

impl Default for PeerGuard {
    fn default() -> Self {
        Self::new(None)
    }
}

impl PeerGuard {
    pub const MAX_TRACKED_PEERS: usize = 512;
    pub const VIOLATION_THRESHOLD: usize = 3;
    pub const VIOLATION_WINDOW_SECONDS: i64 = 600;
    pub const STRIKE_DECAY_SECONDS: i64 = 24 * 60 * 60;
    pub const GLOBAL_STRANGER_LIMIT_PER_MINUTE: usize = 15;
    pub const OFFER_MIN_INTERVAL_SECONDS: i64 = 15;
    pub const BASE_DECLINE_COOLDOWN_SECONDS: i64 = 30;
    pub const MAX_DECLINE_COOLDOWN_SECONDS: i64 = 300;

    const QUARANTINE_DURATIONS_SECONDS: [i64; 3] = [5 * 60, 30 * 60, 24 * 60 * 60];

    pub fn new(audit_log: Option<PeerAuditLog>) -> Self {
        Self {
            gate: Mutex::new(PeerGuardState::default()),
            audit_log,
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, PeerGuardState> {
        self.gate.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn tracked_peer_count(&self) -> usize {
        self.state().peers.len()
    }

    /// Burst capacity and refill per second.
    fn quota_for(kind: PeerEventKind) -> (f64, f64) {
        match kind {
            PeerEventKind::Chat => (10.0, 20.0 / 60.0), // 20/min, burst 10
            PeerEventKind::ReactionOrEdit => (15.0, 30.0 / 60.0), // 30/min, burst 15
            PeerEventKind::Profile => (2.0, 3.0 / 600.0), // 3/10min, burst 2
            PeerEventKind::Offer => (2.0, 2.0 / 60.0),  // 2/min, burst 2
            PeerEventKind::GroupInvite => (2.0, 3.0 / 3600.0), // 3/hour, burst 2
            PeerEventKind::GroupChat => (12.0, 30.0 / 60.0), // 30/min, burst 12
            PeerEventKind::Presence => (4.0, 12.0 / 60.0), // 12/min, burst 4
            PeerEventKind::DeviceQuery => (2.0, 6.0 / 60.0), // 6/min, burst 2
            PeerEventKind::StrangerRequest => (3.0, 3.0 / 600.0), // 3/10min, burst 3
        }
    }

    pub fn is_quarantined(&self, peer_key: &str, now_seconds: i64) -> bool {
        self.quarantined_until(peer_key, now_seconds) != 0
    }

    pub fn quarantined_until(&self, peer_key: &str, now_seconds: i64) -> i64 {
        if peer_key.is_empty() {
            return 0;
        }
        self.state()
            .peers
            .get(peer_key)
            .map(|state| state.quarantined_until)
            .filter(|until| *until > now_seconds)
            .unwrap_or(0)
    }

    /// Checks quarantine, global stranger caps, and per-peer token bucket. Exceeding a quota records a
    /// violation and escalates repeat offenders into automatic quarantine (5m -> 30m -> 24h).
    pub fn allow(&self, peer_key: &str, kind: PeerEventKind, now_seconds: i64, is_friend: bool) -> bool {
        if peer_key.is_empty() {
            return false;
        }
        let mut guard = self.state();
        let PeerGuardState {
            peers,
            global_stranger_hits,
        } = &mut *guard;
        let state = Self::get_or_create(peers, peer_key, now_seconds);
        if state.quarantined_until > now_seconds {
            return false;
        }

        let stranger_request = !is_friend && kind == PeerEventKind::StrangerRequest;
        if stranger_request {
            while global_stranger_hits
                .front()
                .is_some_and(|hit| now_seconds - hit >= 60)
            {
                global_stranger_hits.pop_front();
            }
            if global_stranger_hits.len() >= Self::GLOBAL_STRANGER_LIMIT_PER_MINUTE {
                self.record_violation_locked(peer_key, state, now_seconds, "global stranger flood", 1);
                return false;
            }
        }

        if kind == PeerEventKind::Offer {
            if state.offer_cooldown_until > now_seconds {
                self.record_violation_locked(
                    peer_key,
                    state,
                    now_seconds,
                    "offer during decline cooldown",
                    1,
                );
                return false;
            }
            if state.last_offer_at > 0
                && now_seconds - state.last_offer_at < Self::OFFER_MIN_INTERVAL_SECONDS
                && now_seconds >= state.last_offer_at
            {
                self.record_violation_locked(peer_key, state, now_seconds, "rapid offer flood", 1);
                return false;
            }
        }

        if !Self::consume_token(state, kind, now_seconds) {
            self.record_violation_locked(
                peer_key,
                state,
                now_seconds,
                &format!("rate limit exceeded ({kind:?})"),
                1,
            );
            return false;
        }

        if stranger_request {
            global_stranger_hits.push_back(now_seconds);
        }
        if kind == PeerEventKind::Offer {
            state.last_offer_at = now_seconds;
        }
        true
    }

    /// Records an explicit protocol/frame violation; returns true if the peer is now quarantined.
    pub fn record_violation(&self, peer_key: &str, now_seconds: i64, reason: &str) -> bool {
        self.record_weighted_violation(peer_key, now_seconds, reason, 1)
    }

    pub fn record_weighted_violation(
        &self,
        peer_key: &str,
        now_seconds: i64,
        reason: &str,
        weight: usize,
    ) -> bool {
        if peer_key.is_empty() {
            return false;
        }
        let mut guard = self.state();
        let state = Self::get_or_create(&mut guard.peers, peer_key, now_seconds);
        self.record_violation_locked(peer_key, state, now_seconds, reason, weight.max(1))
    }

    /// Applies an escalating post-decline offer cooldown (30s -> 60s -> 120s -> 300s) for this peer.
    pub fn record_offer_declined(&self, peer_key: &str, now_seconds: i64) {
        if peer_key.is_empty() {
            return;
        }
        let mut guard = self.state();
        let state = Self::get_or_create(&mut guard.peers, peer_key, now_seconds);
        if state.last_decline_at > 0
            && now_seconds - state.last_decline_at <= Self::VIOLATION_WINDOW_SECONDS
        {
            state.consecutive_declines = (state.consecutive_declines + 1).min(6);
        } else {
            state.consecutive_declines = 1;
        }
        state.last_decline_at = now_seconds;
        let cooldown = Self::MAX_DECLINE_COOLDOWN_SECONDS.min(
            Self::BASE_DECLINE_COOLDOWN_SECONDS << (state.consecutive_declines - 1).min(4),
        );
        state.offer_cooldown_until = state.offer_cooldown_until.max(now_seconds + cooldown);
    }

    pub fn is_offer_in_cooldown(&self, peer_key: &str, now_seconds: i64) -> bool {
        if peer_key.is_empty() {
            return false;
        }
        self.state().peers.get(peer_key).is_some_and(|state| {
            state.quarantined_until > now_seconds || state.offer_cooldown_until > now_seconds
        })
    }

    pub fn clear_peer(&self, peer_key: &str) {
        if peer_key.is_empty() {
            return;
        }
        self.state().peers.remove(peer_key);
    }

    fn record_violation_locked(
        &self,
        peer_key: &str,
        state: &mut PeerState,
        now_seconds: i64,
        reason: &str,
        weight: usize,
    ) -> bool {
        while state
            .violations
            .front()
            .is_some_and(|at| now_seconds - at > Self::VIOLATION_WINDOW_SECONDS)
        {
            state.violations.pop_front();
        }
        for _ in 0..weight {
            state.violations.push_back(now_seconds);
        }

        if state.violations.len() >= Self::VIOLATION_THRESHOLD {
            if state.last_strike_at > 0
                && now_seconds - state.last_strike_at > Self::STRIKE_DECAY_SECONDS
            {
                state.quarantine_strikes = 0;
            }
            let tiers = Self::QUARANTINE_DURATIONS_SECONDS.len();
            let duration = Self::QUARANTINE_DURATIONS_SECONDS[state.quarantine_strikes.min(tiers - 1)];
            state.quarantine_strikes = (state.quarantine_strikes + 1).min(tiers);
            state.last_strike_at = now_seconds;
            state.quarantined_until = state.quarantined_until.max(now_seconds + duration);
            state.violations.clear();
            if now_seconds - state.last_audit_log_at >= 60 {
                state.last_audit_log_at = now_seconds;
                if let Some(ref log) = self.audit_log {
                    let tag = if peer_key.encode_utf16().count() > 12 {
                        let mut units = 0;
                        let head: String = peer_key
                            .chars()
                            .take_while(|c| {
                                units += c.len_utf16();
                                units <= 12
                            })
                            .collect();
                        format!("{head}…")
                    } else {
                        peer_key.to_string()
                    };
                    log(&format!(
                        "PeerGuard: quarantined {tag} for {}m ({reason}, strike {})",
                        duration / 60,
                        state.quarantine_strikes
                    ));
                }
            }
            return true;
        }
        state.quarantined_until > now_seconds
    }

    fn consume_token(state: &mut PeerState, kind: PeerEventKind, now_seconds: i64) -> bool {
        let (capacity, rate) = Self::quota_for(kind);
        let bucket = state.buckets.entry(kind).or_insert(Bucket {
            tokens: capacity,
            last_refill: now_seconds,
        });
        if now_seconds > bucket.last_refill {
            let elapsed = (now_seconds - bucket.last_refill) as f64;
            bucket.tokens = capacity.min(bucket.tokens + elapsed * rate);
            bucket.last_refill = now_seconds;
        } else if now_seconds < bucket.last_refill {
            bucket.last_refill = now_seconds;
        }

        if bucket.tokens < 1.0 {
            return false;
        }
        bucket.tokens -= 1.0;
        true
    }

    fn get_or_create<'a>(
        peers: &'a mut HashMap<String, PeerState>,
        peer_key: &str,
        now_seconds: i64,
    ) -> &'a mut PeerState {
        if !peers.contains_key(peer_key) && peers.len() >= Self::MAX_TRACKED_PEERS {
            // Evict least-recently-seen non-quarantined peer first; else oldest overall.
            let victim = peers
                .iter()
                .min_by_key(|(_, v)| {
                    if v.quarantined_until > now_seconds {
                        v.last_seen_at + 86_400
                    } else {
                        v.last_seen_at
                    }
                })
                .map(|(k, _)| k.clone());
            if let Some(victim) = victim {
                peers.remove(&victim);
            }
        }
        let state = peers.entry(peer_key.to_string()).or_default();
        state.last_seen_at = now_seconds;
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_700_000_000;

    #[test]
    fn peer_guard_enforces_per_peer_rate_limits_and_escalates_quarantine() {
        let guard = PeerGuard::default();
        let peer = "peer-key-1";

        // Chat burst capacity is 10: first 10 pass, 11th..13th trigger 3 violations -> 5m quarantine.
        for _ in 0..10 {
            assert!(guard.allow(peer, PeerEventKind::Chat, T, true));
        }
        for _ in 0..3 {
            assert!(!guard.allow(peer, PeerEventKind::Chat, T, true));
        }
        assert!(guard.is_quarantined(peer, T));

        // Still quarantined at +4m, released at +6m.
        assert!(guard.is_quarantined(peer, T + 4 * 60));
        assert!(!guard.is_quarantined(peer, T + 6 * 60));

        // Trigger second quarantine -> 30m.
        let t2 = T + 6 * 60;
        guard.record_violation(peer, t2, "malformed 1");
        guard.record_violation(peer, t2, "malformed 2");
        guard.record_violation(peer, t2, "malformed 3");
        assert!(guard.is_quarantined(peer, t2 + 25 * 60));
        assert!(!guard.is_quarantined(peer, t2 + 31 * 60));

        // Trigger third quarantine -> 24h.
        let t3 = t2 + 31 * 60;
        guard.record_violation(peer, t3, "malformed 4");
        guard.record_violation(peer, t3, "malformed 5");
        guard.record_violation(peer, t3, "malformed 6");
        assert!(guard.is_quarantined(peer, t3 + 20 * 3600));
        assert!(!guard.is_quarantined(peer, t3 + 25 * 3600));
    }

    #[test]
    fn peer_guard_caps_global_stranger_requests_across_distinct_keys() {
        let guard = PeerGuard::default();
        for i in 0..PeerGuard::GLOBAL_STRANGER_LIMIT_PER_MINUTE {
            assert!(guard.allow(&format!("stranger-{i}"), PeerEventKind::StrangerRequest, T, false));
        }
        assert!(!guard.allow("stranger-over", PeerEventKind::StrangerRequest, T, false));

        // Recovers after 1 minute.
        assert!(guard.allow("stranger-after", PeerEventKind::StrangerRequest, T + 61, false));
    }

    #[test]
    fn peer_guard_applies_offer_spacing_and_escalating_post_decline_cooldown() {
        let guard = PeerGuard::default();
        let peer = "friend-key-offer";

        assert!(guard.allow(peer, PeerEventKind::Offer, T, true));
        assert!(!guard.allow(peer, PeerEventKind::Offer, T + 5, true)); // < 15s min interval
        assert!(guard.allow(peer, PeerEventKind::Offer, T + 16, true));

        // First decline -> 30s cooldown.
        guard.record_offer_declined(peer, T + 20);
        assert!(guard.is_offer_in_cooldown(peer, T + 45));
        assert!(!guard.is_offer_in_cooldown(peer, T + 51));

        // Second decline -> 60s cooldown.
        guard.record_offer_declined(peer, T + 52);
        assert!(guard.is_offer_in_cooldown(peer, T + 105));
        assert!(!guard.is_offer_in_cooldown(peer, T + 113));
    }

    #[test]
    fn peer_guard_bounds_tracked_peers_under_churn() {
        let guard = PeerGuard::default();
        for i in 0..PeerGuard::MAX_TRACKED_PEERS + 200 {
            guard.allow(&format!("peer-{i}"), PeerEventKind::Presence, T + i as i64, true);
        }
        assert!((1..=PeerGuard::MAX_TRACKED_PEERS).contains(&guard.tracked_peer_count()));
    }

    #[test]
    fn peer_guard_audit_log_names_the_peer_duration_reason_and_strike() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = lines.clone();
        let guard = PeerGuard::new(Some(Arc::new(move |line: &str| {
            sink.lock().unwrap().push(line.to_string());
        })));
        for _ in 0..3 {
            guard.record_violation("abcdefghijklmnop", T, "bad frame");
        }
        assert_eq!(
            *lines.lock().unwrap(),
            vec!["PeerGuard: quarantined abcdefghijkl… for 5m (bad frame, strike 1)".to_string()]
        );
        guard.clear_peer("abcdefghijklmnop");
        assert!(!guard.is_quarantined("abcdefghijklmnop", T));
    }

    #[test]
    fn bounded_lru_set_evicts_the_least_recently_used() {
        let mut set = BoundedLruSet::new(2);
        assert!(set.add("a"));
        assert!(set.add("b"));
        assert!(!set.add("a")); // refreshes "a"
        assert!(set.add("c")); // evicts "b"
        assert!(set.contains("a"));
        assert!(!set.contains("b"));
        assert_eq!(set.len(), 2);
        assert!(set.remove("c"));
        assert!(!set.remove("c"));
        set.clear();
        assert_eq!(set.len(), 0);
    }

    #[test]
    fn safe_inbox_server_uri_and_trusted_inbox_server_enforce_port_443_root_path_and_allowlist() {
        let safe = |url: &str| SharingGuards::is_safe_inbox_server_uri(Some(url), false);
        assert!(safe("https://relay.holmnotch.ch"));
        assert!(safe("https://relay.holmnotch.ch/"));
        assert!(!safe("https://relay.holmnotch.ch:8443"));
        assert!(!safe("https://relay.holmnotch.ch/admin"));
        assert!(!safe("https://relay.holmnotch.ch/foo/bar"));
        assert!(!SharingGuards::is_safe_inbox_server_uri(None, false));
        // Test loopback may use any port; nothing else may.
        assert!(SharingGuards::is_safe_inbox_server_uri(Some("http://127.0.0.1:8123"), true));
        assert!(!SharingGuards::is_safe_inbox_server_uri(Some("http://127.0.0.1:8123"), false));

        // Allowlist: relay always trusted, ntfy only when opted in, arbitrary third-party blocked unless configured.
        let endpoints = InboxEndpoints::default();
        let trusted = |server: Option<&str>, custom: Option<&str>, legacy: bool| {
            SharingGuards::is_trusted_inbox_server_in(server, custom, legacy, &endpoints, false)
        };
        assert!(trusted(Some("https://relay.holmnotch.ch"), None, false));
        assert!(!trusted(Some("https://ntfy.sh"), None, false));
        assert!(!trusted(None, None, false)); // no server on a card means ntfy
        assert!(trusted(Some("https://ntfy.sh"), None, true));
        assert!(!trusted(Some("https://evil.example"), None, false));
        assert!(trusted(
            Some("https://my-relay.example"),
            Some("https://my-relay.example"),
            false
        ));
    }

    #[test]
    fn strict_topic_color_and_text_sanitizers_block_newlines_bidi_and_unicode_tags() {
        assert!(SharingGuards::is_valid_topic(Some("wnf-abc123_XYZ")));
        assert!(!SharingGuards::is_valid_topic(Some("wnf-abc\n"))); // trailing newline bypass blocked
        assert!(!SharingGuards::is_valid_topic(Some("wnf/abc")));
        assert!(!SharingGuards::is_valid_topic(Some("")));
        assert!(!SharingGuards::is_valid_topic(None));
        assert!(!SharingGuards::is_valid_topic(Some(&"a".repeat(65))));

        assert!(SharingGuards::is_valid_color(Some("#1A2b3C")));
        assert!(!SharingGuards::is_valid_color(Some("#1A2b3C\n")));
        assert!(!SharingGuards::is_valid_color(Some("#12345")));

        // Bidi + invisible format + Unicode Tag characters stripped while preserving ZWJ emoji when allowed.
        assert_eq!(
            SharingGuards::strip_unsafe_text(Some("\u{202E}Alice\u{200B}\u{2066}\u{E0041}"), false, false),
            "Alice"
        );
        assert_eq!(
            SharingGuards::strip_unsafe_text(Some("👨\u{200D}👩\u{200D}👧"), false, true),
            "👨\u{200D}👩\u{200D}👧"
        );
        assert_eq!(SharingGuards::strip_unsafe_text(Some("a\r\nb\rc\td"), true, true), "a\nbcd");
        assert_eq!(SharingGuards::strip_unsafe_text(Some("a\r\nb"), false, true), "ab");
        assert_eq!(SharingGuards::strip_unsafe_text(None, true, true), "");

        assert!(SharingGuards::fixed_time_equals(Some("abc"), Some("abc")));
        assert!(!SharingGuards::fixed_time_equals(Some("abc"), Some("abd")));
        assert!(!SharingGuards::fixed_time_equals(Some("abc"), Some("abcd")));
        assert!(!SharingGuards::fixed_time_equals(None, Some("abc")));
    }

    #[test]
    fn local_lan_addresses_exclude_public_unspecified_and_multicast() {
        let lan = |ip: &str| SharingGuards::is_local_lan_address(ip.parse().ok());
        for ip in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "172.31.255.254", "192.168.1.5", "169.254.10.10",
            "100.64.0.1", "::1", "fe80::1", "fd00::1", "::ffff:192.168.1.5",
        ] {
            assert!(lan(ip), "{ip}");
        }
        for ip in [
            "8.8.8.8", "0.0.0.0", "224.0.0.1", "255.255.255.255", "172.32.0.1", "100.128.0.1", "::",
            "ff02::1", "2001:4860:4860::8888", "::ffff:8.8.8.8",
        ] {
            assert!(!lan(ip), "{ip}");
        }
        assert!(!SharingGuards::is_local_lan_address(None));
    }

    #[test]
    fn sharing_guards_is_dangerous_received_file_blocks_extensionless_and_magic_byte_payloads() {
        let dir = std::env::temp_dir().join(format!("holm-guard-{}", super::super::crypto::new_guid_n()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path.to_string_lossy().into_owned()
        };

        let extensionless = write("README", b"hello");
        let pe = write("photo.jpg", b"MZ\x90\x00rest");
        let elf = write("notes.txt", b"\x7FELF\x02\x01");
        let shebang = write("list.txt", b"\xEF\xBB\xBF#!/bin/sh\n");
        let desktop = write("song.mp3", b"\n  [desktop entry]\nExec=evil");
        let script = write("run.ps1", b"plain");
        let safe = write("holiday.png", b"\x89PNG\r\n\x1a\n....");

        for bad in [&extensionless, &pe, &elf, &shebang, &desktop, &script] {
            assert!(SharingGuards::is_dangerous_received_file(Some(bad)), "{bad}");
        }
        assert!(!SharingGuards::is_dangerous_received_file(Some(&safe)));
        assert!(SharingGuards::is_dangerous_received_file(None));
        assert!(SharingGuards::is_dangerous_received_file(Some("  ")));
        // Missing file: fail closed.
        let missing = dir.join("gone.png").to_string_lossy().into_owned();
        assert!(SharingGuards::is_dangerous_received_file(Some(&missing)));

        assert!(SharingGuards::has_dangerous_magic_bytes(&[0xCA, 0xFE, 0xBA, 0xBE]));
        assert!(SharingGuards::has_dangerous_magic_bytes(&[0xCF, 0xFA, 0xED, 0xFE]));
        assert!(!SharingGuards::has_dangerous_magic_bytes(b""));
        assert!(SharingGuards::is_dangerous_or_extensionless_file(Some("archive.")));
        assert!(!SharingGuards::is_dangerous_or_extensionless_file(Some("dir.d/photo.png")));
        assert!(SharingGuards::is_dangerous_or_extensionless_file(Some("dir.d/photo")));
        // A colon ends the name on Windows only: what follows it there has no extension.
        assert_eq!(
            SharingGuards::is_dangerous_or_extensionless_file(Some("doc.pdf:x")),
            cfg!(windows)
        );
        assert!(!SharingGuards::is_dangerous_or_extensionless_file(Some(r"C:\Users\me\doc.pdf")));

        std::fs::remove_dir_all(&dir).ok();
    }
}
