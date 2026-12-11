use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use aws_lc_rs::hmac;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;
use zeroize::Zeroizing;

use crate::diag::Diag;
use crate::security::SecurityGuards;
use crate::sharing::{IdentitySeal, SharingError};

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn new_guid_n() -> String {
    let bytes: [u8; 16] = rand::random();
    let mut out = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn default_digits() -> i32 {
    6
}

fn default_period() -> i32 {
    30
}

fn default_algorithm() -> String {
    "SHA1".to_string()
}

/// One authenticator entry (TOTP, RFC 6238): a service, its secret, and how its codes are made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct TotpEntry {
    #[serde(default = "new_guid_n")]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub account: Option<String>,
    /// Base32-encoded secret (uppercase, no spaces or padding).
    #[serde(default)]
    pub secret: String,
    #[serde(default = "default_digits")]
    pub digits: i32,
    #[serde(default = "default_period")]
    pub period: i32,
    #[serde(default = "default_algorithm")]
    pub algorithm: String,
}

impl Default for TotpEntry {
    fn default() -> Self {
        Self {
            id: new_guid_n(),
            title: String::new(),
            account: None,
            secret: String::new(),
            digits: 6,
            period: 30,
            algorithm: "SHA1".to_string(),
        }
    }
}

impl TotpEntry {
    pub fn display_title(&self) -> String {
        if !self.title.trim().is_empty() {
            self.title.trim().to_string()
        } else if let Some(acc) = &self.account
            && !acc.trim().is_empty()
        {
            acc.trim().to_string()
        } else {
            "Authenticator".to_string()
        }
    }

    /// True for the digit counts, periods, and hashes `TotpCode` can generate codes with.
    pub fn valid_parameters(digits: i32, period: i32, algorithm: &str) -> bool {
        (6..=8).contains(&digits)
            && (5..=300).contains(&period)
            && matches!(algorithm, "SHA1" | "SHA256" | "SHA512")
    }
}

/// Generated TOTP pair: current code, next-period code, seconds remaining, and period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotpGenerated {
    pub code: String,
    pub next_code: String,
    pub remaining: i32,
    pub period: i32,
}

/// RFC 6238 / RFC 4226 TOTP generator and RFC 4648 Base32 codec.
pub struct TotpCode;

impl TotpCode {
    /// Returns the secret in capitals without spaces, hyphens, or padding, or `""` when it holds
    /// anything outside the RFC 4648 Base32 alphabet.
    pub fn normalize_secret(secret: Option<&str>) -> String {
        let Some(secret) = secret else {
            return String::new();
        };
        if secret.trim().is_empty() {
            return String::new();
        }
        let mut out = String::with_capacity(secret.len());
        for c in secret.chars() {
            if c.is_whitespace() || c == '-' || c == '=' {
                continue;
            }
            if !c.is_ascii() {
                return String::new();
            }
            let u = c.to_ascii_uppercase() as u8;
            if base32_value(u).is_none() {
                return String::new();
            }
            out.push(u as char);
        }
        out
    }

    pub fn decode_base32(secret: Option<&str>) -> Option<Vec<u8>> {
        let clean = Self::normalize_secret(secret);
        if clean.len() < 8 {
            return None;
        }
        let out_len = clean.len() * 5 / 8;
        if out_len == 0 {
            return None;
        }
        let mut output = vec![0u8; out_len];
        let mut buffer: u32 = 0;
        let mut bits: u32 = 0;
        let mut idx = 0usize;
        for b in clean.bytes() {
            let val = base32_value(b)? as u32;
            buffer = (buffer << 5) | val;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                if idx < output.len() {
                    output[idx] = ((buffer >> bits) & 0xFF) as u8;
                    idx += 1;
                }
                buffer &= (1 << bits) - 1;
            }
        }
        Some(output)
    }

    pub fn encode_base32(data: &[u8]) -> String {
        if data.is_empty() {
            return String::new();
        }
        let mut out = String::with_capacity((data.len() * 8).div_ceil(5));
        let mut buffer: u32 = 0;
        let mut bits: u32 = 0;
        for &b in data {
            buffer = (buffer << 8) | (b as u32);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                let idx = ((buffer >> bits) & 31) as usize;
                out.push(BASE32_ALPHABET[idx] as char);
            }
            buffer &= (1 << bits) - 1;
        }
        if bits > 0 {
            let idx = ((buffer << (5 - bits)) & 31) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
        out
    }

    /// Generates the code now, the code for the next period, seconds remaining, and period.
    pub fn generate(entry: &TotpEntry, unix_seconds: Option<i64>) -> TotpGenerated {
        let period = if (5..=300).contains(&entry.period) {
            entry.period
        } else {
            30
        };
        let digits = if (6..=8).contains(&entry.digits) {
            entry.digits
        } else {
            6
        };
        let now = unix_seconds.unwrap_or_else(|| Timestamp::now().as_second());
        let counter = now.div_euclid(period as i64);
        let remaining = period - (now.rem_euclid(period as i64) as i32);

        let Some(key_vec) = Self::decode_base32(Some(&entry.secret)) else {
            let dash = "-".repeat(digits as usize);
            return TotpGenerated {
                code: dash.clone(),
                next_code: dash,
                remaining,
                period,
            };
        };
        let key = Zeroizing::new(key_vec);
        if key.is_empty() {
            let dash = "-".repeat(digits as usize);
            return TotpGenerated {
                code: dash.clone(),
                next_code: dash,
                remaining,
                period,
            };
        }

        let algo = entry.algorithm.to_ascii_uppercase();
        let code = compute_at(&key, counter, digits, &algo);
        let next_code = compute_at(&key, counter + 1, digits, &algo);
        TotpGenerated {
            code,
            next_code,
            remaining,
            period,
        }
    }

    /// `"123 456"` for six digits, `"1234 5678"` for eight.
    pub fn format(code: &str) -> String {
        if code.len() == 6 && code.is_ascii() {
            format!("{} {}", &code[..3], &code[3..])
        } else if code.len() == 8 && code.is_ascii() {
            format!("{} {}", &code[..4], &code[4..])
        } else {
            code.to_string()
        }
    }
}

fn base32_value(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'2'..=b'7' => Some(b - b'2' + 26),
        _ => None,
    }
}

fn compute_at(key: &[u8], counter: i64, digits: i32, algo: &str) -> String {
    let msg = counter.to_be_bytes();
    let alg = match algo {
        "SHA256" => hmac::HMAC_SHA256,
        "SHA512" => hmac::HMAC_SHA512,
        _ => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
    };
    let signing_key = hmac::Key::new(alg, key);
    let tag = hmac::sign(&signing_key, &msg);
    let hash = tag.as_ref();

    let offset = (hash[hash.len() - 1] & 0x0F) as usize;
    let binary = (((hash[offset] & 0x7F) as u32) << 24)
        | ((hash[offset + 1] as u32) << 16)
        | ((hash[offset + 2] as u32) << 8)
        | (hash[offset + 3] as u32);

    let modulo: u32 = match digits {
        7 => 10_000_000,
        8 => 100_000_000,
        _ => 1_000_000,
    };
    format!("{:0width$}", binary % modulo, width = digits as usize)
}

/// Reads authenticator entries from `otpauth://` links, Google Authenticator's
/// `otpauth-migration://` export, Aegis and 2FAS JSON backups, lists of links one per line,
/// and raw Base32 setup keys.
pub struct TotpParser;

impl TotpParser {
    pub const MAX_INPUT: usize = 4_000_000;

    pub fn parse_any(input: Option<&str>, fallback_title: Option<&str>) -> Vec<TotpEntry> {
        let mut results = Vec::new();
        let Some(input) = input else {
            return results;
        };
        if input.trim().is_empty() || input.encode_utf16().count() > Self::MAX_INPUT {
            return results;
        }
        let trimmed = input.trim();

        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            results.extend(parse_json_export(trimmed));
            if !results.is_empty() {
                return results;
            }
        }

        for raw_line in trimmed.split(['\r', '\n']) {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            if starts_with_ignore_ascii_case(line, "otpauth-migration://") {
                results.extend(Self::parse_google_migration(line));
            } else if starts_with_ignore_ascii_case(line, "otpauth://")
                && let Some(entry) = Self::parse_otpauth_uri(line)
            {
                results.push(entry);
            }
        }
        if !results.is_empty() {
            return results;
        }

        let clean = TotpCode::normalize_secret(Some(trimmed));
        if (16..=128).contains(&clean.len()) && TotpCode::decode_base32(Some(&clean)).is_some() {
            let title = fallback_title
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Authenticator")
                .to_string();
            results.push(TotpEntry {
                title,
                secret: clean,
                ..Default::default()
            });
        }
        results
    }

    /// Finds a TOTP link or setup key in copied text without taking normal words, hashes, or
    /// UUIDs for one.
    pub fn detect_in_clipboard(text: Option<&str>) -> Option<Vec<TotpEntry>> {
        let text = text?;
        if text.trim().is_empty() {
            return None;
        }
        let trimmed = text.trim();
        if trimmed.encode_utf16().count() > 8192 {
            return None;
        }

        if starts_with_ignore_ascii_case(trimmed, "otpauth-migration://") {
            let list = Self::parse_google_migration(trimmed);
            return if list.is_empty() { None } else { Some(list) };
        }
        if starts_with_ignore_ascii_case(trimmed, "otpauth://totp/") {
            return Self::parse_otpauth_uri(trimmed).map(|e| vec![e]);
        }
        Self::looks_like_setup_key(trimmed).map(|key| {
            vec![TotpEntry {
                title: "New 2FA Code".to_string(),
                secret: key,
                ..Default::default()
            }]
        })
    }

    pub fn looks_like_setup_key(trimmed: &str) -> Option<String> {
        if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.encode_utf16().count() > 96 {
            return None;
        }
        let clean = TotpCode::normalize_secret(Some(trimmed));
        if !(16..=64).contains(&clean.len()) {
            return None;
        }
        if !clean.bytes().any(|b| b.is_ascii_digit())
            || !clean.bytes().any(|b| b.is_ascii_alphabetic())
        {
            return None;
        }
        let distinct: HashSet<u8> = clean.bytes().collect();
        if distinct.len() < 8 {
            return None;
        }
        if is_guid_like(trimmed) {
            return None;
        }

        let grouped = trimmed.contains(' ')
            && trimmed
                .split(' ')
                .filter(|p| !p.is_empty())
                .all(|p| p.chars().count() == 4);
        if !grouped && trimmed.chars().any(char::is_lowercase) {
            return None;
        }
        Some(clean)
    }

    pub fn parse_otpauth_uri(uri_text: &str) -> Option<TotpEntry> {
        let uri = Url::parse(uri_text.trim()).ok()?;
        if !uri.scheme().eq_ignore_ascii_case("otpauth") {
            return None;
        }
        if !uri
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("totp"))
        {
            return None;
        }

        let query = parse_query(uri.query().unwrap_or(""));
        let raw_secret = query.get("secret")?;
        let secret = TotpCode::normalize_secret(Some(raw_secret));
        if secret.len() < 8 || TotpCode::decode_base32(Some(&secret)).is_none() {
            return None;
        }

        let label = percent_decode_uri(uri.path().trim_start_matches('/'));
        let mut issuer = query
            .get("issuer")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let mut account: Option<String> = None;
        if let Some(colon) = label.find(':') {
            if issuer.is_none() {
                let left = label[..colon].trim();
                if !left.is_empty() {
                    issuer = Some(left.to_string());
                }
            }
            let right = label[colon + 1..].trim();
            if !right.is_empty() {
                account = Some(right.to_string());
            }
        } else if !label.trim().is_empty() {
            let trimmed_label = label.trim().to_string();
            if issuer.is_none() {
                issuer = Some(trimmed_label);
            } else {
                account = Some(trimmed_label);
            }
        }

        let digits = query
            .get("digits")
            .and_then(|d| d.parse::<i32>().ok())
            .unwrap_or(6);
        let period = query
            .get("period")
            .and_then(|p| p.parse::<i32>().ok())
            .unwrap_or(30);
        let algo = query
            .get("algorithm")
            .map(|a| a.to_ascii_uppercase())
            .unwrap_or_else(|| "SHA1".to_string());
        if !TotpEntry::valid_parameters(digits, period, &algo) {
            return None;
        }

        let title = issuer
            .clone()
            .or_else(|| account.clone())
            .unwrap_or_else(|| "Authenticator".to_string());
        let final_account = match (account, issuer) {
            (Some(acc), Some(iss)) if acc.eq_ignore_ascii_case(&iss) => None,
            (Some(acc), _) if !acc.trim().is_empty() => Some(acc),
            _ => None,
        };

        Some(TotpEntry {
            title,
            account: final_account,
            secret,
            digits,
            period,
            algorithm: algo,
            ..Default::default()
        })
    }

    /// Decodes Google Authenticator's `otpauth-migration://offline?data=...` protobuf payload.
    pub fn parse_google_migration(uri_text: &str) -> Vec<TotpEntry> {
        let mut results = Vec::new();
        let Ok(uri) = Url::parse(uri_text.trim()) else {
            return results;
        };
        let query = parse_query(uri.query().unwrap_or(""));
        let Some(b64) = query.get("data").filter(|s| !s.trim().is_empty()) else {
            return results;
        };

        let mut normalized = b64.replace([' ', '-'], "+").replace('_', "/");
        let pad = normalized.len() % 4;
        if pad > 0 {
            normalized.extend(std::iter::repeat_n('=', 4 - pad));
        }
        let Ok(bytes) = STANDARD.decode(&normalized) else {
            return results;
        };

        let mut pos = 0usize;
        while pos < bytes.len() {
            let Some(tag) = read_varint(&bytes, &mut pos) else {
                break;
            };
            let field = (tag >> 3) as u32;
            let wire = (tag & 7) as u8;
            if field == 1 && wire == 2 {
                let Some(param_bytes) = read_length_delimited(&bytes, &mut pos) else {
                    break;
                };
                if let Some(entry) = decode_google_otp_param(param_bytes) {
                    results.push(entry);
                }
            } else if !skip_field(&bytes, &mut pos, wire) {
                break;
            }
        }
        results
    }
}

fn decode_google_otp_param(buf: &[u8]) -> Option<TotpEntry> {
    let mut secret_bytes: Option<Vec<u8>> = None;
    let mut name: Option<String> = None;
    let mut issuer: Option<String> = None;
    let mut algo = 1i32;
    let mut digits = 1i32;
    let mut kind = 2i32;

    let mut pos = 0usize;
    while pos < buf.len() {
        let tag = read_varint(buf, &mut pos)?;
        let field = (tag >> 3) as u32;
        let wire = (tag & 7) as u8;
        match (field, wire) {
            (1, 2) => secret_bytes = Some(read_length_delimited(buf, &mut pos)?.to_vec()),
            (2, 2) => {
                let n = read_length_delimited(buf, &mut pos)?;
                name = Some(String::from_utf8_lossy(n).into_owned());
            }
            (3, 2) => {
                let iss = read_length_delimited(buf, &mut pos)?;
                issuer = Some(String::from_utf8_lossy(iss).into_owned());
            }
            (4, 0) => algo = read_varint(buf, &mut pos)? as i32,
            (5, 0) => digits = read_varint(buf, &mut pos)? as i32,
            (6, 0) => kind = read_varint(buf, &mut pos)? as i32,
            _ => {
                if !skip_field(buf, &mut pos, wire) {
                    return None;
                }
            }
        }
    }

    if !matches!(kind, 0 | 2) || !matches!(algo, 0..=3) || !matches!(digits, 0..=2) {
        return None;
    }
    let secret_raw = secret_bytes.filter(|b| !b.is_empty())?;
    let secret = TotpCode::encode_base32(&secret_raw);
    if secret.len() < 8 {
        return None;
    }

    let mut title = issuer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let mut account = name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    if let Some(ref acc) = account.clone()
        && let Some(c) = acc.find(':')
    {
        if title.is_none() {
            let left = acc[..c].trim();
            if !left.is_empty() {
                title = Some(left.to_string());
            }
        }
        let right = acc[c + 1..].trim();
        account = if right.is_empty() {
            None
        } else {
            Some(right.to_string())
        };
    }

    let final_title = title
        .clone()
        .or_else(|| account.clone())
        .unwrap_or_else(|| "Authenticator".to_string());
    let final_account = match (account, title) {
        (Some(acc), Some(t)) if acc.eq_ignore_ascii_case(&t) => None,
        (other, _) => other,
    };

    Some(TotpEntry {
        title: final_title,
        account: final_account,
        secret,
        digits: if digits == 2 { 8 } else { 6 },
        period: 30,
        algorithm: match algo {
            2 => "SHA256".to_string(),
            3 => "SHA512".to_string(),
            _ => "SHA1".to_string(),
        },
        ..Default::default()
    })
}

fn parse_json_export(json: &str) -> Vec<TotpEntry> {
    let mut results = Vec::new();
    let Ok(root) = serde_json::from_str::<Value>(json) else {
        return results;
    };

    if let Some(entries) = root
        .get("db")
        .and_then(|v| v.as_object())
        .and_then(|db| db.get("entries"))
        .and_then(|v| v.as_array())
    {
        for e in entries {
            let Some(obj) = e.as_object() else {
                continue;
            };
            if let Some(kind) = obj.get("type").and_then(|v| v.as_str())
                && !kind.eq_ignore_ascii_case("totp")
            {
                continue;
            }
            let Some(info) = obj.get("info").and_then(|v| v.as_object()) else {
                continue;
            };
            let secret =
                TotpCode::normalize_secret(info.get("secret").and_then(|v| v.as_str()));
            if secret.len() < 8 {
                continue;
            }
            let iss = obj.get("issuer").and_then(|v| v.as_str());
            let name = obj.get("name").and_then(|v| v.as_str());
            let digits = info
                .get("digits")
                .and_then(|v| v.as_i64())
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(6);
            let period = info
                .get("period")
                .and_then(|v| v.as_i64())
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(30);
            let algo = algo_name(info.get("algo").and_then(|v| v.as_str()));
            if !TotpEntry::valid_parameters(digits, period, &algo) {
                continue;
            }
            let title = iss
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| name.map(str::trim).filter(|s| !s.is_empty()))
                .unwrap_or("Authenticator")
                .to_string();
            let account = name
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .filter(|n| !iss.is_some_and(|i| n.eq_ignore_ascii_case(i)))
                .map(ToString::to_string);
            results.push(TotpEntry {
                title,
                account,
                secret,
                digits,
                period,
                algorithm: algo,
                ..Default::default()
            });
        }
        return results;
    }

    if let Some(services) = root.get("services").and_then(|v| v.as_array()) {
        for s in services {
            let Some(obj) = s.as_object() else {
                continue;
            };
            let secret = TotpCode::normalize_secret(obj.get("secret").and_then(|v| v.as_str()));
            if secret.len() < 8 {
                continue;
            }
            let mut digits = 6;
            let mut period = 30;
            let mut algo = "SHA1".to_string();
            let mut account: Option<String> = None;
            if let Some(otp) = obj.get("otp").and_then(|v| v.as_object()) {
                if let Some(token_type) = otp.get("tokenType").and_then(|v| v.as_str())
                    && !token_type.is_empty()
                    && !token_type.eq_ignore_ascii_case("TOTP")
                {
                    continue;
                }
                digits = otp
                    .get("digits")
                    .and_then(|v| v.as_i64())
                    .and_then(|n| i32::try_from(n).ok())
                    .unwrap_or(6);
                period = otp
                    .get("period")
                    .and_then(|v| v.as_i64())
                    .and_then(|n| i32::try_from(n).ok())
                    .unwrap_or(30);
                algo = algo_name(otp.get("algorithm").and_then(|v| v.as_str()));
                account = otp
                    .get("account")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string);
            }
            if !TotpEntry::valid_parameters(digits, period, &algo) {
                continue;
            }
            let title = obj
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or(account.as_deref())
                .unwrap_or("Authenticator")
                .to_string();
            let final_account = account
                .filter(|a| !a.trim().is_empty() && !a.eq_ignore_ascii_case(&title));
            results.push(TotpEntry {
                title,
                account: final_account,
                secret,
                digits,
                period,
                algorithm: algo,
                ..Default::default()
            });
        }
    }
    results
}

fn algo_name(raw: Option<&str>) -> String {
    match raw {
        Some(s) if !s.trim().is_empty() => s.trim().to_ascii_uppercase(),
        _ => "SHA1".to_string(),
    }
}

fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let q = query.trim_start_matches('?');
    for part in q.split('&').filter(|p| !p.is_empty()) {
        if let Some(eq) = part.find('=')
            && eq > 0
        {
            let k = percent_decode_uri(&part[..eq]).to_ascii_lowercase();
            let v = percent_decode_uri(&part[eq + 1..]);
            map.insert(k, v);
        }
    }
    map
}

fn percent_decode_uri(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        value |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some(value);
        }
        shift += 7;
    }
    None
}

fn read_length_delimited<'a>(buf: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let len = read_varint(buf, pos)?;
    let rem = buf.len().saturating_sub(*pos) as u64;
    if len > rem {
        return None;
    }
    let len_usize = len as usize;
    let slice = &buf[*pos..*pos + len_usize];
    *pos += len_usize;
    Some(slice)
}

fn skip_field(buf: &[u8], pos: &mut usize, wire: u8) -> bool {
    match wire {
        0 => read_varint(buf, pos).is_some(),
        1 => {
            if *pos + 8 > buf.len() {
                return false;
            }
            *pos += 8;
            true
        }
        2 => read_length_delimited(buf, pos).is_some(),
        5 => {
            if *pos + 4 > buf.len() {
                return false;
            }
            *pos += 4;
            true
        }
        _ => false,
    }
}

fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    let sb = s.as_bytes();
    let pb = prefix.as_bytes();
    sb.len() >= pb.len() && sb[..pb.len()].eq_ignore_ascii_case(pb)
}

fn is_guid_like(s: &str) -> bool {
    let inner = s
        .strip_prefix('{')
        .and_then(|x| x.strip_suffix('}'))
        .or_else(|| s.strip_prefix('(').and_then(|x| x.strip_suffix(')')))
        .unwrap_or(s);
    if inner.len() == 32 && inner.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    if inner.len() == 36 {
        let b = inner.as_bytes();
        return b[8] == b'-'
            && b[13] == b'-'
            && b[18] == b'-'
            && b[23] == b'-'
            && b.iter()
                .enumerate()
                .all(|(idx, ch)| matches!(idx, 8 | 13 | 18 | 23) || ch.is_ascii_hexdigit());
    }
    false
}

type SealFn = Box<dyn Fn(&[u8], &[u8]) -> Result<Vec<u8>, SharingError> + Send + Sync>;

struct ClosureSeal {
    protect_fn: SealFn,
    unprotect_fn: SealFn,
}

impl IdentitySeal for ClosureSeal {
    fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
        (self.protect_fn)(data, entropy)
    }

    fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
        (self.unprotect_fn)(data, entropy)
    }

    fn account_name(&self) -> String {
        String::new()
    }

    fn device_name(&self) -> String {
        String::new()
    }
}

struct StoreInner {
    entries: HashMap<String, TotpEntry>,
    unreadable: bool,
    last_error: Option<String>,
}

type ChangedCallback = Box<dyn FnMut() + Send>;

/// Sealed on-disk storage for TOTP entries. Entries are always encrypted via [`IdentitySeal`]
/// (`HOLMTOTP1.` + base64); plain-text fallback is never written.
pub struct TotpStore {
    file: PathBuf,
    seal: Arc<dyn IdentitySeal>,
    inner: Mutex<StoreInner>,
    on_changed: Mutex<Vec<ChangedCallback>>,
}

impl TotpStore {
    pub const MAX_ENTRIES: usize = 500;
    const SEALED_PREFIX: &'static str = "HOLMTOTP1.";
    const PURPOSE: &'static [u8] = b"Holm TotpStore v1";

    pub fn open(file: impl Into<PathBuf>, seal: Arc<dyn IdentitySeal>) -> Self {
        let store = Self {
            file: file.into(),
            seal,
            inner: Mutex::new(StoreInner {
                entries: HashMap::new(),
                unreadable: false,
                last_error: None,
            }),
            on_changed: Mutex::new(Vec::new()),
        };
        store.load();
        store
    }

    pub fn with_closures<P, U>(file: impl Into<PathBuf>, protect: P, unprotect: U) -> Self
    where
        P: Fn(&[u8], &[u8]) -> Result<Vec<u8>, SharingError> + Send + Sync + 'static,
        U: Fn(&[u8], &[u8]) -> Result<Vec<u8>, SharingError> + Send + Sync + 'static,
    {
        let seal = Arc::new(ClosureSeal {
            protect_fn: Box::new(protect),
            unprotect_fn: Box::new(unprotect),
        });
        Self::open(file, seal)
    }

    pub fn on_changed(&self, cb: impl FnMut() + Send + 'static) {
        self.on_changed
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(Box::new(cb));
    }

    pub fn unreadable(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .unreadable
    }

    pub fn last_error(&self) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .last_error
            .clone()
    }

    pub fn active(&self) -> Vec<TotpEntry> {
        let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let mut list: Vec<TotpEntry> = guard.entries.values().cloned().collect();
        list.sort_by(|a, b| {
            let da = a.display_title();
            let db = b.display_title();
            da.to_lowercase()
                .cmp(&db.to_lowercase())
                .then_with(|| da.cmp(&db))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn has_secret(&self, secret: &str) -> bool {
        let norm = TotpCode::normalize_secret(Some(secret));
        if norm.is_empty() {
            return false;
        }
        let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .entries
            .values()
            .any(|e| e.secret.eq_ignore_ascii_case(&norm))
    }

    /// Adds one entry (or renames the existing entry with the same secret).
    pub fn add(&self, entry: &TotpEntry) -> Option<TotpEntry> {
        let result = {
            let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            guard.last_error = None;
            let clean = clean_entry(entry)?;
            let mut next = guard.entries.clone();
            let existing = next
                .values()
                .find(|e| e.secret.eq_ignore_ascii_case(&clean.secret))
                .cloned();
            let out = if let Some(existing) = existing {
                let mut renamed = existing.clone();
                renamed.title = clean.title;
                renamed.account = clean.account.or(existing.account);
                next.insert(renamed.id.clone(), renamed.clone());
                renamed
            } else {
                if next.len() >= Self::MAX_ENTRIES {
                    guard.last_error = Some("full".to_string());
                    return None;
                }
                next.insert(clean.id.clone(), clean.clone());
                clean
            };
            if !self.commit(&mut guard, next) {
                return None;
            }
            out
        };
        self.notify_changed();
        Some(result)
    }

    /// Adds entries not already present; returns the newly added ones.
    pub fn add_many(&self, incoming: &[TotpEntry]) -> Vec<TotpEntry> {
        let added = {
            let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            guard.last_error = None;
            let mut next = guard.entries.clone();
            let mut added = Vec::new();
            for raw in incoming {
                let Some(clean) = clean_entry(raw) else {
                    continue;
                };
                if next
                    .values()
                    .any(|e| e.secret.eq_ignore_ascii_case(&clean.secret))
                {
                    continue;
                }
                if next.len() >= Self::MAX_ENTRIES {
                    guard.last_error = Some("full".to_string());
                    break;
                }
                next.insert(clean.id.clone(), clean.clone());
                added.push(clean);
            }
            if added.is_empty() {
                return added;
            }
            if !self.commit(&mut guard, next) {
                return Vec::new();
            }
            added
        };
        self.notify_changed();
        added
    }

    pub fn delete(&self, id: &str) -> bool {
        let deleted = {
            let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            guard.last_error = None;
            if !guard.entries.contains_key(id) {
                return false;
            }
            let mut next = guard.entries.clone();
            next.remove(id);
            if !self.commit(&mut guard, next) {
                return false;
            }
            true
        };
        if deleted {
            self.notify_changed();
        }
        deleted
    }

    fn notify_changed(&self) {
        let mut cbs = self.on_changed.lock().unwrap_or_else(|p| p.into_inner());
        for cb in cbs.iter_mut() {
            cb();
        }
    }

    fn load(&self) {
        if !self.file.exists() {
            return;
        }
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let attempt = (|| -> Result<(), String> {
            let raw = fs::read_to_string(&self.file).map_err(|e| e.to_string())?;
            let trimmed = raw.trim();
            let Some(b64) = trimmed.strip_prefix(Self::SEALED_PREFIX) else {
                return Err("Not sealed.".to_string());
            };
            let sealed = STANDARD.decode(b64).map_err(|e| e.to_string())?;
            let plain = Zeroizing::new(
                self.seal
                    .unprotect(&sealed, Self::PURPOSE)
                    .map_err(|e| e.to_string())?,
            );
            let list: Vec<TotpEntry> =
                serde_json::from_slice(&plain).map_err(|e| e.to_string())?;
            for e in &list {
                if let Some(clean) = clean_entry(e) {
                    guard.entries.insert(clean.id.clone(), clean);
                }
            }
            Ok(())
        })();

        if let Err(err) = attempt {
            guard.unreadable = true;
            guard.entries.clear();
            Diag::log(&format!(
                "Authenticator: the saved entries couldn't be opened ({err})"
            ));
        }
    }

    fn commit(&self, guard: &mut StoreInner, next: HashMap<String, TotpEntry>) -> bool {
        let values: Vec<&TotpEntry> = next.values().collect();
        let Ok(plain_vec) = serde_json::to_vec(&values) else {
            guard.last_error = Some("unsealed".to_string());
            return false;
        };
        let plain = Zeroizing::new(plain_vec);
        let Ok(sealed) = self.seal.protect(&plain, Self::PURPOSE) else {
            guard.last_error = Some("unsealed".to_string());
            Diag::log("Authenticator: couldn't save the entries (protect failed)");
            return false;
        };
        let mut content = String::with_capacity(Self::SEALED_PREFIX.len() + sealed.len() * 2);
        content.push_str(Self::SEALED_PREFIX);
        STANDARD.encode_string(&sealed, &mut content);

        if let Some(dir) = self.file.parent()
            && !dir.as_os_str().is_empty()
            && SecurityGuards::ensure_private_directory(dir).is_err()
        {
            guard.last_error = Some("unsealed".to_string());
            return false;
        }
        if guard.unreadable && self.file.exists() {
            let mut aside_os = self.file.as_os_str().to_os_string();
            aside_os.push(".unreadable");
            let aside = PathBuf::from(aside_os);
            if !aside.exists() {
                let _ = fs::rename(&self.file, &aside);
            }
        }
        if let Err(e) = SecurityGuards::write_private_text(&self.file, &content) {
            guard.last_error = Some("unsealed".to_string());
            Diag::log(&format!(
                "Authenticator: couldn't save the entries ({})",
                e.kind()
            ));
            return false;
        }
        guard.unreadable = false;
        guard.entries = next;
        true
    }
}

fn clean_entry(raw: &TotpEntry) -> Option<TotpEntry> {
    let secret = TotpCode::normalize_secret(Some(&raw.secret));
    if !(8..=256).contains(&secret.len()) || TotpCode::decode_base32(Some(&secret)).is_none() {
        return None;
    }
    let algo = raw.algorithm.trim().to_ascii_uppercase();
    let algo = if algo.is_empty() {
        "SHA1".to_string()
    } else {
        algo
    };
    if !TotpEntry::valid_parameters(raw.digits, raw.period, &algo) {
        return None;
    }
    let id = if raw.id.trim().is_empty() {
        new_guid_n()
    } else {
        raw.id.trim().to_string()
    };
    let title: String = raw.display_title().chars().take(80).collect();
    let account = raw
        .account
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(120).collect());
    Some(TotpEntry {
        id,
        title,
        account,
        secret,
        digits: raw.digits,
        period: raw.period,
        algorithm: algo,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct MemAesSeal {
        key: [u8; 32],
    }

    impl MemAesSeal {
        fn new() -> Self {
            Self { key: rand::random() }
        }
    }

    impl IdentitySeal for MemAesSeal {
        fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
            let unbound =
                UnboundKey::new(&AES_256_GCM, &self.key).map_err(|_| SharingError::Identity("key".into()))?;
            let key = LessSafeKey::new(unbound);
            let nonce_bytes: [u8; 12] = rand::random();
            let nonce = Nonce::assume_unique_for_key(nonce_bytes);
            let mut in_out = data.to_vec();
            key.seal_in_place_append_tag(nonce, Aad::from(entropy), &mut in_out)
                .map_err(|_| SharingError::Identity("seal".into()))?;
            let mut out = Vec::with_capacity(1 + 12 + in_out.len());
            out.push(1);
            out.extend_from_slice(&nonce_bytes);
            out.extend_from_slice(&in_out);
            Ok(out)
        }

        fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError> {
            if data.len() < 1 + 12 + 16 || data[0] != 1 {
                return Err(SharingError::Identity("bad blob".into()));
            }
            let unbound =
                UnboundKey::new(&AES_256_GCM, &self.key).map_err(|_| SharingError::Identity("key".into()))?;
            let key = LessSafeKey::new(unbound);
            let nonce_bytes: [u8; 12] = data[1..13].try_into().unwrap();
            let nonce = Nonce::assume_unique_for_key(nonce_bytes);
            let mut in_out = data[13..].to_vec();
            let plain = key
                .open_in_place(nonce, Aad::from(entropy), &mut in_out)
                .map_err(|_| SharingError::Identity("open".into()))?;
            Ok(plain.to_vec())
        }

        fn account_name(&self) -> String {
            "test".into()
        }

        fn device_name(&self) -> String {
            "test".into()
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "holm-totp-test-{tag}-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn rfc_entry(ascii_key: &str, algo: &str, digits: i32) -> TotpEntry {
        TotpEntry {
            title: "RFC".into(),
            secret: TotpCode::encode_base32(ascii_key.as_bytes()),
            digits,
            period: 30,
            algorithm: algo.into(),
            ..Default::default()
        }
    }

    const KEY20: &str = "12345678901234567890";
    const KEY32: &str = "12345678901234567890123456789012";
    const KEY64: &str = "1234567890123456789012345678901234567890123456789012345678901234";

    #[test]
    fn rfc6238_vectors_match() {
        let vectors = [
            (59i64, "94287082", "46119246", "90693936"),
            (1_111_111_109, "07081804", "68084774", "25091201"),
            (1_111_111_111, "14050471", "67062674", "99943326"),
            (1_234_567_890, "89005924", "91819424", "93441116"),
            (2_000_000_000, "69279037", "90698825", "38618901"),
            (20_000_000_000, "65353130", "77737706", "47863826"),
        ];
        for (time, sha1, sha256, sha512) in vectors {
            assert_eq!(
                TotpCode::generate(&rfc_entry(KEY20, "SHA1", 8), Some(time)).code,
                sha1
            );
            assert_eq!(
                TotpCode::generate(&rfc_entry(KEY32, "SHA256", 8), Some(time)).code,
                sha256
            );
            assert_eq!(
                TotpCode::generate(&rfc_entry(KEY64, "SHA512", 8), Some(time)).code,
                sha512
            );
        }
    }

    #[test]
    fn next_code_is_following_period_and_remaining_counts_down() {
        let entry = rfc_entry(KEY20, "SHA1", 8);
        let res = TotpCode::generate(&entry, Some(59));
        assert_eq!(res.remaining, 1);
        assert_eq!(res.period, 30);
        let at_60 = TotpCode::generate(&entry, Some(60));
        assert_eq!(at_60.code, res.next_code);
        assert_eq!(at_60.remaining, 30);
        assert_ne!(res.code, res.next_code);
    }

    #[test]
    fn base32_round_trips_and_ignores_spaces_hyphens_and_case() {
        let bytes: Vec<u8> = (1..=23).map(|i| (i * 11) as u8).collect();
        let encoded = TotpCode::encode_base32(&bytes);
        assert_eq!(TotpCode::decode_base32(Some(&encoded)).as_deref(), Some(bytes.as_slice()));
        let spaced = encoded
            .as_bytes()
            .chunks(4)
            .map(|c| std::str::from_utf8(c).unwrap().to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(TotpCode::decode_base32(Some(&spaced)).as_deref(), Some(bytes.as_slice()));
        assert_eq!(TotpCode::normalize_secret(Some("not base32: 0189")), "");
    }

    #[test]
    fn parses_otpauth_link_and_formats_digits() {
        let parsed = TotpParser::parse_otpauth_uri(
            "otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&digits=6&period=30",
        )
        .unwrap();
        assert_eq!(parsed.title, "GitHub");
        assert_eq!(parsed.account.as_deref(), Some("alice"));
        assert_eq!(parsed.secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(TotpCode::format("123456"), "123 456");
        assert_eq!(TotpCode::format("12345678"), "1234 5678");
    }

    #[test]
    fn refuses_links_it_could_not_make_matching_codes_for() {
        for link in [
            "otpauth://hotp/Test?secret=JBSWY3DPEHPK3PXP&counter=1",
            "otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&digits=9",
            "otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&algorithm=MD5",
            "otpauth://totp/Test?secret=!!!",
            "otpauth://totp/Test",
        ] {
            assert!(TotpParser::parse_otpauth_uri(link).is_none(), "link={link}");
        }
    }

    fn build_migration(secret: &[u8], name: &str, issuer: &str, algo: u8, digits: u8, kind: u8) -> String {
        let mut inner = Vec::new();
        inner.push((1 << 3) | 2);
        inner.push(secret.len() as u8);
        inner.extend_from_slice(secret);
        inner.push((2 << 3) | 2);
        inner.push(name.len() as u8);
        inner.extend_from_slice(name.as_bytes());
        inner.push((3 << 3) | 2);
        inner.push(issuer.len() as u8);
        inner.extend_from_slice(issuer.as_bytes());
        inner.push(4 << 3);
        inner.push(algo);
        inner.push(5 << 3);
        inner.push(digits);
        inner.push(6 << 3);
        inner.push(kind);

        let mut outer = Vec::new();
        outer.push((1 << 3) | 2);
        outer.push(inner.len() as u8);
        outer.extend_from_slice(&inner);
        let b64 = STANDARD.encode(&outer);
        format!(
            "otpauth-migration://offline?data={}",
            crate::web_search::uri_escape_data_string(&b64)
        )
    }

    #[test]
    fn parses_google_authenticator_migration_and_skips_invalid() {
        let secret = b"1234567890";
        let uri = build_migration(secret, "alice@test", "Google", 2, 2, 2);
        let list = TotpParser::parse_google_migration(&uri);
        assert_eq!(list.len(), 1);
        let entry = &list[0];
        assert_eq!(entry.title, "Google");
        assert_eq!(entry.account.as_deref(), Some("alice@test"));
        assert_eq!(entry.secret, TotpCode::encode_base32(secret));
        assert_eq!(entry.algorithm, "SHA256");
        assert_eq!(entry.digits, 8);

        assert!(TotpParser::parse_google_migration(&build_migration(secret, "a", "B", 1, 1, 1)).is_empty());
        assert!(TotpParser::parse_google_migration(&build_migration(secret, "a", "B", 4, 1, 2)).is_empty());
        assert!(TotpParser::parse_google_migration(&build_migration(secret, "a", "B", 1, 3, 2)).is_empty());
        assert!(TotpParser::parse_google_migration(&build_migration(secret, "a", "B", 1, 1, 3)).is_empty());
        assert!(TotpParser::parse_google_migration("otpauth-migration://offline?data=%%%not-base64").is_empty());
    }

    #[test]
    fn parses_aegis_and_2fas_exports() {
        let aegis = r#"{"version":1,"db":{"entries":[
            {"type":"totp","name":"alice","issuer":"GitHub","info":{"secret":"JBSWY3DPEHPK3PXP","algo":"SHA1","digits":6,"period":30}},
            {"type":"hotp","name":"x","issuer":"Y","info":{"secret":"JBSWY3DPEHPK3PXP","counter":1}},
            {"type":"totp","name":"bad","issuer":"Z","info":{"secret":"JBSWY3DPEHPK3PXP","digits":12}}]}}"#;
        let a = TotpParser::parse_any(Some(aegis), None);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].title, "GitHub");
        assert_eq!(a[0].account.as_deref(), Some("alice"));

        let twofas = r#"{"services":[
            {"name":"Dropbox","secret":"JBSWY3DPEHPK3PXP","otp":{"account":"bob","digits":8,"period":60,"algorithm":"SHA256","tokenType":"TOTP"}},
            {"name":"Counter","secret":"JBSWY3DPEHPK3PXP","otp":{"tokenType":"HOTP"}},
            {"name":"Steam","secret":"JBSWY3DPEHPK3PXP","otp":{"tokenType":"STEAM"}}]}"#;
        let f = TotpParser::parse_any(Some(twofas), None);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].title, "Dropbox");
        assert_eq!(f[0].account.as_deref(), Some("bob"));
        assert_eq!((f[0].digits, f[0].period, f[0].algorithm.as_str()), (8, 60, "SHA256"));
    }

    #[test]
    fn parses_a_list_of_links_and_a_bare_key() {
        let list = TotpParser::parse_any(
            Some("otpauth://totp/A?secret=JBSWY3DPEHPK3PXP\r\nnot a link\r\notpauth://totp/B?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"),
            None,
        );
        let titles: Vec<&str> = list.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, vec!["A", "B"]);

        let bare = TotpParser::parse_any(Some("jbsw y3dp ehpk 3pxp"), Some("Mail"));
        assert_eq!(bare.len(), 1);
        assert_eq!(bare[0].title, "Mail");
        assert_eq!(bare[0].secret, "JBSWY3DPEHPK3PXP");
        assert!(TotpParser::parse_any(Some("just some text"), None).is_empty());
        assert!(TotpParser::parse_any(Some(&"A".repeat(5_000_000)), None).is_empty());
    }

    #[test]
    fn clipboard_detection_catches_keys_without_false_positives() {
        let cases = [
            ("otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP", true),
            ("JBSW Y3DP EHPK 3PXP", true),
            ("jbsw y3dp ehpk 3pxp", true),
            ("JBSWY3DPEHPK3PXP", true),
            ("hello world this is normal text", false),
            ("550e8400-e29b-41d4-a716-446655440000", false),
            ("deadbeef0123456789abcdef01234567", false),
            ("password2345abcdefg", false),
            ("AAAAAAAAAAAAAAAA", false),
            ("ABABABAB23232323", false),
            ("ABCDEFGHIJKLMNOP", false),
            ("2345672345672345", false),
            ("JBSWY3DP", false),
        ];
        for (text, detected) in cases {
            assert_eq!(
                TotpParser::detect_in_clipboard(Some(text)).is_some(),
                detected,
                "text={text}"
            );
        }
    }

    #[test]
    fn store_seals_reloads_protects_and_deduplicates() {
        let dir = temp_dir("store");
        let path = dir.join("totp.json");
        let seal: Arc<dyn IdentitySeal> = Arc::new(MemAesSeal::new());

        let store = TotpStore::open(&path, Arc::clone(&seal));
        let added = store
            .add(&TotpEntry {
                title: "GitHub".into(),
                account: Some("alice".into()),
                secret: "jbsw y3dp ehpk 3pxp".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(added.secret, "JBSWY3DPEHPK3PXP");

        let on_disk = fs::read_to_string(&path).unwrap();
        assert!(on_disk.starts_with("HOLMTOTP1."));
        assert!(!on_disk.contains("JBSWY3DPEHPK3PXP"));
        assert!(!on_disk.contains("GitHub"));
        assert!(!on_disk.contains("alice"));

        let reloaded = TotpStore::open(&path, Arc::clone(&seal));
        let active = reloaded.active();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].title, "GitHub");
        assert_eq!(active[0].secret, "JBSWY3DPEHPK3PXP");
        assert!(reloaded.has_secret("JBSW Y3DP EHPK 3PXP"));

        // Different seal cannot open
        let other_seal: Arc<dyn IdentitySeal> = Arc::new(MemAesSeal::new());
        let other_store = TotpStore::open(&path, other_seal);
        assert!(other_store.unreadable());
        assert!(other_store.active().is_empty());

        assert!(reloaded.delete(&active[0].id));
        assert!(reloaded.active().is_empty());
        assert!(TotpStore::open(&path, Arc::clone(&seal)).active().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_never_writes_plaintext_and_preserves_unreadable_file() {
        let dir = temp_dir("unsealed");
        let fail_path = dir.join("fail.json");
        let failing = TotpStore::with_closures(
            &fail_path,
            |_, _| Err(SharingError::Identity("no key".into())),
            |data, _| Ok(data.to_vec()),
        );
        assert!(
            failing
                .add(&TotpEntry {
                    title: "GitHub".into(),
                    secret: "JBSWY3DPEHPK3PXP".into(),
                    ..Default::default()
                })
                .is_none()
        );
        assert_eq!(failing.last_error().as_deref(), Some("unsealed"));
        assert!(failing.active().is_empty());
        assert!(!fail_path.exists());

        let plain_path = dir.join("plain.json");
        fs::write(&plain_path, r#"[{"Id":"1","Title":"Old","Secret":"JBSWY3DPEHPK3PXP"}]"#)
            .unwrap();
        let seal: Arc<dyn IdentitySeal> = Arc::new(MemAesSeal::new());
        let store = TotpStore::open(&plain_path, seal);
        assert!(store.unreadable());
        assert!(store.active().is_empty());

        assert!(
            store
                .add(&TotpEntry {
                    title: "New".into(),
                    secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".into(),
                    ..Default::default()
                })
                .is_some()
        );
        assert!(!store.unreadable());
        assert!(fs::read_to_string(&plain_path).unwrap().starts_with("HOLMTOTP1."));
        let mut unreadable_path = plain_path.as_os_str().to_os_string();
        unreadable_path.push(".unreadable");
        assert!(
            fs::read_to_string(PathBuf::from(unreadable_path))
                .unwrap()
                .contains("JBSWY3DPEHPK3PXP")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_deduplicates_caps_and_fires_changed_only_on_changes() {
        let dir = temp_dir("cap");
        let path = dir.join("totp.json");
        let seal: Arc<dyn IdentitySeal> = Arc::new(MemAesSeal::new());
        let store = TotpStore::open(&path, seal);

        let changes = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&changes);
        store.on_changed(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });

        assert!(
            store
                .add(&TotpEntry {
                    title: "Bad".into(),
                    secret: "not a secret! 0189".into(),
                    ..Default::default()
                })
                .is_none()
        );
        assert!(
            store
                .add(&TotpEntry {
                    title: "Short".into(),
                    secret: "ABCDEFG".into(),
                    ..Default::default()
                })
                .is_none()
        );
        assert!(
            store
                .add(&TotpEntry {
                    title: "Odd".into(),
                    secret: "JBSWY3DPEHPK3PXP".into(),
                    digits: 9,
                    ..Default::default()
                })
                .is_none()
        );
        assert_eq!(changes.load(Ordering::SeqCst), 0);

        let first = store
            .add(&TotpEntry {
                title: "A".into(),
                secret: "JBSWY3DPEHPK3PXP".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(changes.load(Ordering::SeqCst), 1);

        let renamed = store
            .add(&TotpEntry {
                title: "B".into(),
                secret: "jbswy3dpehpk3pxp".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(first.id, renamed.id);
        assert_eq!(store.active().len(), 1);
        assert_eq!(store.active()[0].title, "B");
        assert_eq!(changes.load(Ordering::SeqCst), 2);

        assert!(
            store
                .add_many(&[TotpEntry {
                    title: "again".into(),
                    secret: "JBSWY3DPEHPK3PXP".into(),
                    ..Default::default()
                }])
                .is_empty()
        );
        assert_eq!(changes.load(Ordering::SeqCst), 2);

        let many: Vec<TotpEntry> = (0..TotpStore::MAX_ENTRIES + 20)
            .map(|i| {
                let mut raw = ((i as u64) + 1000).to_le_bytes().to_vec();
                raw.extend_from_slice(&[1, 2, 3, 4]);
                TotpEntry {
                    title: format!("S{i}"),
                    secret: TotpCode::encode_base32(&raw),
                    ..Default::default()
                }
            })
            .collect();
        let added = store.add_many(&many);
        assert_eq!(added.len(), TotpStore::MAX_ENTRIES - 1);
        assert_eq!(store.active().len(), TotpStore::MAX_ENTRIES);
        assert_eq!(store.last_error().as_deref(), Some("full"));

        assert!(!store.delete("missing"));
        assert!(store.delete(&first.id));

        let _ = fs::remove_dir_all(&dir);
    }
}
