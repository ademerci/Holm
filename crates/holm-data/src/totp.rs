//! Two-factor setup keys that come in from outside (`formats-neighbours.md` 5.1 and 5.3 to 5.8): typed or scanned
//! text, `otpauth://` links, Google Authenticator exports, Aegis and 2FAS files, and keys on the clipboard. The
//! codes themselves are `holm_crypto::totp`.

use holm_base::json::{self, Node, Value};
use holm_base::text::{decode_file, is_small_letter_unit};
use holm_base::url::{Url, decode_lenient};

/// The hash of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alg {
    Sha1,
    Sha256,
    Sha512,
}

impl Alg {
    fn read(s: &str) -> Option<Alg> {
        match s.trim().to_ascii_uppercase().as_str() {
            "SHA1" => Some(Alg::Sha1),
            "SHA256" => Some(Alg::Sha256),
            "SHA512" => Some(Alg::Sha512),
            _ => None,
        }
    }
}

/// An entry that passed 5.3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    pub account: Option<String>,
    /// Normalised Base32 (5.1).
    pub secret: String,
    pub digits: u8,
    pub period: u32,
    pub alg: Alg,
}

/// What a text or file gave (5.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Import {
    /// Entries found; with a split Google export, the part (index + 1) and the count (5.5 step 3).
    Entries(Vec<Entry>, Option<(u32, u32)>),
    /// An encrypted or packed export (5.6).
    Encrypted,
    TooLarge,
    Nothing,
}

/// The largest text or file (5.7, TLB-018).
pub const MAX_INPUT: usize = 4_000_000;

const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// 5.1: the normalised secret, or the empty text.
pub fn normalise(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_whitespace() || c == '-' || c == '=' {
            continue;
        }
        let u = match c {
            'a'..='z' => c.to_ascii_uppercase(),
            '\u{17F}' => 'S',
            _ => c,
        };
        if !ALPHABET.contains(u) {
            return String::new();
        }
        out.push(u);
    }
    out
}

/// 5.1: decodes a normalised secret of at least 8 units; leftover bits are ignored.
pub fn decode(norm: &str) -> Option<Vec<u8>> {
    if norm.len() < 8 {
        return None;
    }
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
    for c in norm.chars() {
        acc = (acc << 5 | ALPHABET.find(c)? as u32) & 0xFFFF;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// At most `n` units, never a lone half of a pair.
fn cut(s: &str, n: usize) -> String {
    let mut u = 0;
    s.chars()
        .take_while(|c| {
            u += c.len_utf16();
            u <= n
        })
        .collect()
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

/// 5.3: the checks before an entry is kept.
fn check(
    title: &str,
    account: Option<&str>,
    secret: &str,
    digits: i64,
    period: i64,
    alg: Option<Alg>,
) -> Option<Entry> {
    let alg = alg?;
    if !(6..=8).contains(&digits) || !(5..=300).contains(&period) {
        return None;
    }
    if !(8..=256).contains(&units(secret)) || decode(secret).is_none() {
        return None;
    }
    let acc = account.map(str::trim).filter(|a| !a.is_empty());
    let t = title.trim();
    let title = if !t.is_empty() {
        t
    } else {
        acc.unwrap_or("Authenticator")
    };
    Some(Entry {
        title: cut(title, 80).trim_end().to_owned(),
        account: acc.map(|a| cut(a, 120).trim_end().to_owned()),
        secret: secret.to_owned(),
        digits: digits as u8,
        period: period as u32,
        alg,
    })
}

/// .NET's integer rule: white space around, one leading sign.
fn net_int(s: &str) -> Option<i64> {
    let t = s.trim();
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse::<i32>().ok().map(i64::from)
}

/// The query of 5.4 step 2, read from the raw text: names in small letters, the last one wins.
fn query(text: &str) -> Vec<(String, String)> {
    let Some(q) = text.split_once('?').map(|(_, q)| q) else {
        return Vec::new();
    };
    let q = q.split('#').next().unwrap_or("");
    let mut out: Vec<(String, String)> = Vec::new();
    for part in q.split('&') {
        let Some(eq) = part.find('=').filter(|&e| e > 0) else {
            continue;
        };
        let name = decode_lenient(&part[..eq]).to_lowercase();
        let value = decode_lenient(&part[eq + 1..]);
        out.retain(|(n, _)| *n != name);
        out.push((name, value));
    }
    out
}

fn get<'a>(q: &'a [(String, String)], name: &str) -> Option<&'a str> {
    q.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
}

/// 5.4: an `otpauth://totp/` link.
pub fn otpauth(text: &str) -> Option<Entry> {
    let t = text.trim();
    let u = Url::parse(t)?;
    if u.scheme != "otpauth"
        || u.host != "totp"
        || !t[..10.min(t.len())].eq_ignore_ascii_case("otpauth://")
    {
        return None;
    }
    let q = query(t);
    let secret = normalise(get(&q, "secret")?);
    decode(&secret)?;
    let label = decode_lenient(u.path.strip_prefix('/').unwrap_or(&u.path));
    let mut issuer = get(&q, "issuer")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut account = None;
    if let Some((a, b)) = label.split_once(':') {
        issuer.get_or_insert_with(|| a.trim().to_owned());
        account = Some(b.trim().to_owned());
    } else if !blank(&label) {
        if issuer.is_none() {
            issuer = Some(label.clone());
        } else {
            account = Some(label.clone());
        }
    }
    let digits = get(&q, "digits").and_then(net_int).unwrap_or(6);
    let period = get(&q, "period").and_then(net_int).unwrap_or(30);
    let alg = match get(&q, "algorithm") {
        None => Some(Alg::Sha1),
        Some(a) => Alg::read(a),
    };
    let issuer = issuer.unwrap_or_default();
    let acc = account.unwrap_or_default();
    let title = if !blank(&issuer) {
        issuer.clone()
    } else if !blank(&acc) {
        acc.clone()
    } else {
        "Authenticator".into()
    };
    let account = (!blank(&acc) && !same(&acc, &issuer) && !same(&acc, &title)).then_some(acc);
    check(&title, account.as_deref(), &secret, digits, period, alg)
}

// ------------------------------------------------------------------ 5.5 Google export

struct Pb<'a> {
    b: &'a [u8],
    i: usize,
}

enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed,
}

impl<'a> Pb<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for k in 0..10 {
            let b = *self.b.get(self.i)?;
            self.i += 1;
            v |= ((b & 0x7F) as u64) << (7 * k);
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    /// The next field, or `None` when the reading stops.
    fn field(&mut self) -> Option<(u64, Field<'a>)> {
        let key = self.varint()?;
        let f = match key & 7 {
            0 => Field::Varint(self.varint()?),
            1 | 5 => {
                let n = if key & 7 == 1 { 8 } else { 4 };
                if self.i + n > self.b.len() {
                    return None;
                }
                self.i += n;
                Field::Fixed
            }
            2 => {
                let n = usize::try_from(self.varint()?).ok()?;
                let end = self.i.checked_add(n).filter(|&e| e <= self.b.len())?;
                let s = &self.b[self.i..end];
                self.i = end;
                Field::Bytes(s)
            }
            _ => return None,
        };
        Some((key >> 3, f))
    }
}

fn low32(v: u64) -> i32 {
    v as u32 as i32
}

fn migration_entry(b: &[u8]) -> Option<Entry> {
    let mut p = Pb { b, i: 0 };
    let (mut secret, mut name, mut issuer) = (Vec::new(), String::new(), String::new());
    let (mut alg, mut digits, mut kind) = (1, 1, 2);
    while p.i < b.len() {
        match p.field()? {
            (1, Field::Bytes(s)) => secret = s.to_vec(),
            (2, Field::Bytes(s)) => name = String::from_utf8_lossy(s).into_owned(),
            (3, Field::Bytes(s)) => issuer = String::from_utf8_lossy(s).into_owned(),
            (4, Field::Varint(v)) => alg = low32(v),
            (5, Field::Varint(v)) => digits = low32(v),
            (6, Field::Varint(v)) => kind = low32(v),
            _ => {}
        }
    }
    let enc = holm_base::base64::encode_base32(&secret);
    if !matches!(kind, 0 | 2)
        || !(0..=3).contains(&alg)
        || !(0..=2).contains(&digits)
        || secret.is_empty()
        || enc.len() < 8
    {
        return None;
    }
    let alg = match alg {
        2 => Alg::Sha256,
        3 => Alg::Sha512,
        _ => Alg::Sha1,
    };
    let mut title = Some(issuer.trim().to_owned()).filter(|s| !s.is_empty());
    let mut account = Some(name.trim().to_owned()).filter(|s| !s.is_empty());
    if let Some((a, b)) = account.clone().as_deref().and_then(|a| a.split_once(':')) {
        title.get_or_insert_with(|| a.trim().to_owned());
        account = Some(b.trim().to_owned());
    }
    let title = title
        .filter(|t| !t.is_empty())
        .or_else(|| account.clone().filter(|a| !a.is_empty()))
        .unwrap_or_else(|| "Authenticator".into());
    let account = account.filter(|a| !a.is_empty() && !same(a, &title));
    check(
        &title,
        account.as_deref(),
        &enc,
        if digits == 2 { 8 } else { 6 },
        30,
        Some(alg),
    )
}

/// 5.5: the entries of an `otpauth-migration://` link and the part it names.
pub fn migration(text: &str) -> (Vec<Entry>, Option<(u32, u32)>) {
    let t = text.trim();
    if Url::parse(t).is_none() {
        return (Vec::new(), None);
    }
    let q = query(t);
    let Some(data) = get(&q, "data").filter(|d| !blank(d)) else {
        return (Vec::new(), None);
    };
    let mut d: String = data
        .chars()
        .map(|c| match c {
            ' ' | '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    while !units(&d).is_multiple_of(4) {
        d.push('=');
    }
    let Some(bytes) = holm_base::base64::decode(&d) else {
        return (Vec::new(), None);
    };
    let mut p = Pb { b: &bytes, i: 0 };
    let (mut out, mut count, mut index) = (Vec::new(), 0u64, 0u64);
    while p.i < bytes.len() {
        match p.field() {
            None => break,
            Some((1, Field::Bytes(e))) => out.extend(migration_entry(e)),
            Some((3, Field::Varint(v))) => count = v,
            Some((4, Field::Varint(v))) => index = v,
            _ => {}
        }
    }
    let part =
        ((2..=1000).contains(&count) && index < count).then_some((index as u32 + 1, count as u32));
    (out, part)
}

// ------------------------------------------------------------------ 5.6 JSON exports

fn member<'a>(n: &'a Node, name: &str) -> Option<&'a Node> {
    match &n.value {
        Value::Object(m) => m
            .iter()
            .rev()
            .find(|(k, _)| k.as_deref() == Ok(name))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn text<'a>(n: Option<&'a Node>) -> Option<&'a str> {
    match n.map(|n| &n.value) {
        Some(Value::Text(Ok(s))) => Some(s),
        _ => None,
    }
}

fn whole(n: Option<&Node>) -> Option<i64> {
    let n = n?;
    (matches!(n.value, Value::Number) && !n.raw.contains(['.', 'e', 'E']))
        .then(|| n.raw.parse::<i32>().ok().map(i64::from))
        .flatten()
}

fn is_object(n: Option<&Node>) -> bool {
    matches!(n.map(|n| &n.value), Some(Value::Object(_)))
}

fn algo(n: Option<&Node>) -> Option<Alg> {
    match text(n).map(str::trim) {
        None | Some("") => Some(Alg::Sha1),
        Some(a) => Alg::read(a),
    }
}

enum Json {
    Entries(Vec<Entry>),
    Encrypted,
}

fn json_export(root: &Node) -> Json {
    let db = member(root, "db");
    if let Some(Value::Text(_)) = db.map(|d| &d.value) {
        return Json::Encrypted;
    }
    if let (true, Some(Value::List(items))) = (
        is_object(db),
        db.and_then(|d| member(d, "entries")).map(|e| &e.value),
    ) {
        let mut out = Vec::new();
        for it in items {
            if !is_object(Some(it))
                || text(member(it, "type")).is_some_and(|t| !t.eq_ignore_ascii_case("totp"))
            {
                continue;
            }
            let Some(info) = member(it, "info").filter(|i| is_object(Some(i))) else {
                continue;
            };
            let secret = normalise(text(member(info, "secret")).unwrap_or(""));
            if secret.len() < 8 {
                continue;
            }
            let issuer = text(member(it, "issuer")).unwrap_or("").trim().to_owned();
            let name = text(member(it, "name")).unwrap_or("").trim().to_owned();
            let title = if !issuer.is_empty() {
                issuer.clone()
            } else if !name.is_empty() {
                name.clone()
            } else {
                "Authenticator".into()
            };
            let account =
                (!name.is_empty() && !same(&name, &title) && !same(&name, &issuer)).then_some(name);
            out.extend(check(
                &title,
                account.as_deref(),
                &secret,
                whole(member(info, "digits")).unwrap_or(6),
                whole(member(info, "period")).unwrap_or(30),
                algo(member(info, "algo")),
            ));
        }
        return Json::Entries(out);
    }
    if text(member(root, "servicesEncrypted")).is_some_and(|s| !s.is_empty()) {
        return Json::Encrypted;
    }
    let mut out = Vec::new();
    if let Some(Value::List(items)) = member(root, "services").map(|s| &s.value) {
        for it in items {
            if !is_object(Some(it)) {
                continue;
            }
            let secret = normalise(text(member(it, "secret")).unwrap_or(""));
            if secret.len() < 8 {
                continue;
            }
            let otp = member(it, "otp").filter(|o| is_object(Some(o)));
            let o = |n: &str| otp.and_then(|o| member(o, n));
            if text(o("tokenType"))
                .is_some_and(|t| !t.is_empty() && !t.eq_ignore_ascii_case("TOTP"))
            {
                continue;
            }
            let acc = text(o("account")).unwrap_or("");
            let name = text(member(it, "name")).unwrap_or("").trim();
            let title = if !name.is_empty() {
                name
            } else if !acc.is_empty() {
                acc
            } else {
                "Authenticator"
            };
            let account = (!blank(acc) && !same(acc, title)).then_some(acc);
            out.extend(check(
                title,
                account,
                &secret,
                whole(o("digits")).unwrap_or(6),
                whole(o("period")).unwrap_or(30),
                algo(o("algorithm")),
            ));
        }
    }
    Json::Entries(out)
}

// ------------------------------------------------------------------ 5.7 and 5.8

/// 5.7: a typed or scanned text, or the decoded text of a file.
pub fn read_text(text: &str) -> Import {
    if blank(text) || units(text) > MAX_INPUT {
        return Import::Nothing;
    }
    let t = text.trim();
    if (t.starts_with('{') || t.starts_with('['))
        && let Ok(root) = json::parse(t.as_bytes(), json::Source::Network)
        && is_object(Some(&root))
    {
        match json_export(&root) {
            Json::Encrypted => return Import::Encrypted,
            Json::Entries(e) if !e.is_empty() => return Import::Entries(e, None),
            Json::Entries(_) => {}
        }
    }
    let (mut out, mut part) = (Vec::new(), None);
    for line in t
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        let head = line.get(..20).unwrap_or(line).to_ascii_lowercase();
        if head.starts_with("otpauth-migration://") {
            let (e, p) = migration(line);
            out.extend(e);
            part = part.or(p);
        } else if head.starts_with("otpauth://") {
            out.extend(otpauth(line));
        }
    }
    if !out.is_empty() {
        return Import::Entries(out, part);
    }
    let n = normalise(t);
    if (16..=128).contains(&n.len())
        && let Some(e) = check("Authenticator", None, &n, 6, 30, Some(Alg::Sha1))
    {
        return Import::Entries(vec![e], None);
    }
    Import::Nothing
}

/// 5.7 for a chosen file: at most 4,000,000 bytes, a ZIP is *encrypted*, then decoded by 2.2 item 6.
pub fn read_file(bytes: &[u8]) -> Import {
    if bytes.len() > MAX_INPUT {
        return Import::TooLarge;
    }
    if bytes.starts_with(&[0x50, 0x4B, 0x03, 0x04]) {
        return Import::Encrypted;
    }
    read_text(&decode_file(bytes))
}

fn is_guid(s: &str) -> bool {
    let hex = |p: &str, n: usize| p.len() == n && p.bytes().all(|b| b.is_ascii_hexdigit());
    let dashed = |p: &str| {
        let g: Vec<&str> = p.split('-').collect();
        g.len() == 5 && [8, 4, 4, 4, 12].iter().zip(&g).all(|(&n, p)| hex(p, n))
    };
    if hex(s, 32) || dashed(s) {
        return true;
    }
    let wrapped = s.strip_prefix('{').and_then(|x| x.strip_suffix('}'));
    if wrapped
        .or_else(|| s.strip_prefix('(').and_then(|x| x.strip_suffix(')')))
        .is_some_and(dashed)
    {
        return true;
    }
    // {0x........,0x....,0x....,{0x..,0x..,0x..,0x..,0x..,0x..,0x..,0x..}}
    let Some(inner) = s.strip_prefix('{').and_then(|x| x.strip_suffix("}}")) else {
        return false;
    };
    let Some((head, tail)) = inner.split_once(",{") else {
        return false;
    };
    let h: Vec<&str> = head.split(',').collect();
    let t: Vec<&str> = tail.split(',').collect();
    let ox = |p: &str, n: usize| {
        p.strip_prefix("0x")
            .or_else(|| p.strip_prefix("0X"))
            .is_some_and(|x| hex(x, n))
    };
    h.len() == 3
        && ox(h[0], 8)
        && ox(h[1], 4)
        && ox(h[2], 4)
        && t.len() == 8
        && t.iter().all(|p| ox(p, 2))
}

/// 5.8: the entries a clipboard text offers.
pub fn clipboard(text: &str) -> Vec<Entry> {
    let t = text.trim();
    if t.is_empty() || units(t) > 8192 {
        return Vec::new();
    }
    let lower = t.get(..20).unwrap_or(t).to_ascii_lowercase();
    let is_link = lower.starts_with("otpauth-migration://") || lower.starts_with("otpauth://totp/");
    if is_link && t.contains(['\r', '\n']) {
        return Vec::new();
    }
    if lower.starts_with("otpauth-migration://") {
        return migration(t).0;
    }
    if lower.starts_with("otpauth://totp/") {
        return otpauth(t).into_iter().collect();
    }
    let n = normalise(t);
    let mut distinct: Vec<char> = n.chars().collect();
    distinct.sort_unstable();
    distinct.dedup();
    let grouped = t.contains(' ')
        && t.split(' ')
            .filter(|p| !p.is_empty())
            .all(|p| units(p) == 4);
    let no_small = !t.encode_utf16().any(is_small_letter_unit);
    let ok = !t.contains(['\r', '\n'])
        && units(t) <= 96
        && (16..=64).contains(&n.len())
        && n.chars().any(|c| c.is_ascii_digit())
        && n.chars().any(|c| c.is_ascii_alphabetic())
        && distinct.len() >= 8
        && !is_guid(t)
        && (grouped || no_small);
    if !ok {
        return Vec::new();
    }
    check("New 2FA Code", None, &n, 6, 30, Some(Alg::Sha1))
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(
        title: &str,
        account: Option<&str>,
        secret: &str,
        digits: u8,
        period: u32,
        alg: Alg,
    ) -> Entry {
        Entry {
            title: title.into(),
            account: account.map(Into::into),
            secret: secret.into(),
            digits,
            period,
            alg,
        }
    }
    const K: &str = "JBSWY3DPEHPK3PXP";

    #[test]
    fn base32_and_codes() {
        assert_eq!(
            decode("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap(),
            b"12345678901234567890"
        );
        assert_eq!(holm_base::base64::encode_base32(b"f"), "MY");
        assert_eq!(holm_base::base64::encode_base32(b"fo"), "MZXQ");
        assert_eq!(normalise("jbsw\u{a0}y3dp=\u{131}\u{17f}"), "");
        assert_eq!(normalise("jbsw-y3dp \u{17f}"), "JBSWY3DPS");
        assert!(decode("ABCDEFG").is_none());
        let key = decode("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap();
        let c = holm_crypto::totp(&key, 59, 30, holm_crypto::TotpAlg::Sha1, 6).unwrap();
        assert_eq!(c.0, "287082");
    }

    #[test]
    fn otpauth_vectors() {
        assert_eq!(
            otpauth("otpauth://totp/Mail:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub"),
            Some(e("GitHub", Some("alice"), K, 6, 30, Alg::Sha1))
        );
        assert_eq!(
            otpauth(
                "otpauth://totp/ACME%20Co:john@example.com?secret=jbsw-y3dp-ehpk-3pxp&digits=8&period=60&algorithm=sha256"
            ),
            Some(e(
                "ACME Co",
                Some("john@example.com"),
                K,
                8,
                60,
                Alg::Sha256
            ))
        );
        assert_eq!(
            otpauth("otpauth://totp/:bob?secret=JBSWY3DPEHPK3PXP"),
            Some(e("bob", None, K, 6, 30, Alg::Sha1))
        );
        assert_eq!(
            otpauth("otpauth://totp/Solo?secret=JBSWY3DPEHPK3PXP&digits=abc"),
            Some(e("Solo", None, K, 6, 30, Alg::Sha1))
        );
        for bad in [
            "otpauth://hotp/x?secret=JBSWY3DPEHPK3PXP",
            "otpauth://totp/x?secret=JBSWY3D",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=9",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&period=301",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&algorithm=MD5",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&algorithm=",
            "otpauth:totp/x?secret=JBSWY3DPEHPK3PXP",
            "otpauth:\\\\totp/x?secret=JBSWY3DPEHPK3PXP",
            "otpauth://totp./x?secret=JBSWY3DPEHPK3PXP",
        ] {
            assert_eq!(otpauth(bad), None, "{bad}");
        }
        assert_eq!(
            otpauth("otpauth://totp/x?SECRET=JBSWY3DPEHPK3PXP&issuer=a+b%2Bc"),
            Some(e("a+b+c", Some("x"), K, 6, 30, Alg::Sha1))
        );
        assert_eq!(
            otpauth("otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=%2B7")
                .unwrap()
                .digits,
            7
        );
        assert_eq!(
            otpauth(" OTPAUTH://u@TOTP:99/x?secret=JBSWY3DPEHPK3PXP&digits=")
                .unwrap()
                .digits,
            6
        );
    }

    const TO17: &str = "otpauth-migration://offline?data=CjYKCkhlbGxvId6tvu8SGUV4YW1wbGU6YWxpY2VAZXhhbXBsZS5jb20aB0V4YW1wbGUgASgBMAIQAQ%3D%3D";

    #[test]
    fn migration_vector() {
        let (entries, part) = migration(TO17);
        assert_eq!(
            entries,
            vec![e("Example", Some("alice@example.com"), K, 6, 30, Alg::Sha1)]
        );
        assert_eq!(part, None);
        // The same entry with part numbers 2 of 3 (fields 3 = 3, 4 = 1) appended.
        let mut bytes = holm_base::base64::decode(
            "CjYKCkhlbGxvId6tvu8SGUV4YW1wbGU6YWxpY2VAZXhhbXBsZS5jb20aB0V4YW1wbGUgASgBMAIQAQ==",
        )
        .unwrap();
        bytes.extend([0x18, 3, 0x20, 1]);
        let link = format!(
            "otpauth-migration://offline?data={}",
            holm_base::url::escape(&holm_base::base64::encode(&bytes))
        );
        assert_eq!(migration(&link).1, Some((2, 3)));
        // A broken length keeps what was read before.
        bytes.extend([0x0A, 0x7F]);
        let link = format!(
            "otpauth-migration://offline?data={}",
            holm_base::url::escape(&holm_base::base64::encode(&bytes))
        );
        assert_eq!(migration(&link).0.len(), 1);
        assert_eq!(migration("otpauth-migration://offline?data=").0, vec![]);
    }

    #[test]
    fn aegis_and_2fas() {
        let aegis = r#"{"db":{"entries":[{"type":"totp","name":"alice","issuer":"Example","info":{"secret":"JBSWY3DPEHPK3PXP","algo":"SHA256","digits":8,"period":30}},{"type":"hotp","name":"h","info":{"secret":"JBSWY3DPEHPK3PXP"}},{"name":"n","info":{"secret":"GEZDGNBVGY3TQOJQ","digits":6.0}}]}}"#;
        assert_eq!(
            read_text(aegis),
            Import::Entries(
                vec![
                    e("Example", Some("alice"), K, 8, 30, Alg::Sha256),
                    e("n", None, "GEZDGNBVGY3TQOJQ", 6, 30, Alg::Sha1)
                ],
                None
            )
        );
        let twofas = r#"{"services":[{"name":"GitHub","secret":"JBSWY3DPEHPK3PXP","otp":{"account":"alice","digits":6,"period":30,"algorithm":"SHA1","tokenType":"TOTP"}},{"name":"S","secret":"JBSWY3DPEHPK3PXP","otp":{"tokenType":"STEAM"}},{"name":"","secret":"GEZDGNBVGY3TQOJQ","otp":{"account":" bob "}}]}"#;
        assert_eq!(
            read_text(twofas),
            Import::Entries(
                vec![
                    e("GitHub", Some("alice"), K, 6, 30, Alg::Sha1),
                    e("bob", None, "GEZDGNBVGY3TQOJQ", 6, 30, Alg::Sha1)
                ],
                None
            )
        );
        assert_eq!(read_text(r#"{"db":"c2VjcmV0"}"#), Import::Encrypted);
        assert_eq!(
            read_text(r#"{"servicesEncrypted":"abc","services":[]}"#),
            Import::Encrypted
        );
        assert_eq!(read_file(b"PK\x03\x04rest"), Import::Encrypted);
        assert_eq!(read_file(&vec![b' '; MAX_INPUT + 1]), Import::TooLarge);
    }

    #[test]
    fn order_of_5_7() {
        let two = format!(
            "otpauth://totp/A?secret={K}\r\n\r\n  otpauth://totp/B?secret=GEZDGNBVGY3TQOJQ  \n"
        );
        let Import::Entries(v, None) = read_text(&two) else {
            panic!()
        };
        assert_eq!(v.len(), 2);
        assert_eq!(
            read_text(" jbsw y3dp ehpk 3pxp "),
            Import::Entries(vec![e("Authenticator", None, K, 6, 30, Alg::Sha1)], None)
        );
        assert_eq!(read_text("JBSWY3DP"), Import::Nothing);
        assert_eq!(read_text("hello"), Import::Nothing);
        assert_eq!(read_text("   "), Import::Nothing);
        // BOM-marked UTF-16 file.
        let mut f = vec![0xFF, 0xFE];
        for u in format!("otpauth://totp/A?secret={K}").encode_utf16() {
            f.extend(u.to_le_bytes());
        }
        assert!(matches!(read_file(&f), Import::Entries(v, None) if v.len() == 1));
    }

    #[test]
    fn clipboard_vectors() {
        for t in [
            "JBSW Y3DP EHPK 3PXP",
            "jbsw y3dp ehpk 3pxp",
            "ABCDEFGH23456777",
        ] {
            let v = clipboard(t);
            assert_eq!(v.len(), 1, "{t}");
            assert_eq!(v[0].title, "New 2FA Code");
            assert_eq!(v[0].secret, normalise(t));
        }
        for t in [
            "jbswy3dpehpk3pxp",
            "password2345abcdefg",
            "AAAAAAAAAAAAAAAA2",
            "3F2504E0-4F89-11D3-9A0C-0305E82C3301",
            "{3F2504E0-4F89-11D3-9A0C-0305E82C3301}",
            "Call me at 5 and bring the keys please",
        ] {
            assert!(clipboard(t).is_empty(), "{t}");
        }
        assert!(
            clipboard(&format!(
                "otpauth://totp/A?secret={K}\notpauth://totp/B?secret={K}"
            ))
            .is_empty()
        );
        assert_eq!(clipboard(TO17).len(), 1);
        assert!(is_guid(
            "{0x3F2504E0,0x4F89,0x11D3,{0x9A,0x0C,0x03,0x05,0xE8,0x2C,0x33,0x01}}"
        ));
        assert!(is_guid("3f2504e04f8911d39a0c0305e82c3301"));
    }
}
