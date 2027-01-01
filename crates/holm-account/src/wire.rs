//! Requests and answers of the account service (`formats-account.md` 4). Only built and read here; the account job
//! of the program crate sends them.

use crate::{member, members, relaxed};
use holm_base::json::{Node, Source, Value, parse};

pub const USER_AGENT: &str = "Holm-Account/1";
pub const AUTH: &str = "https://identitytoolkit.googleapis.com/v1/accounts:";
pub const TOKEN: &str = "https://securetoken.googleapis.com/v1/token";
pub const BASE: &str =
    "https://firestore.googleapis.com/v1/projects/holm-accounts/databases/(default)/documents";
/// Answer size limit (4.1).
pub const MAX_ANSWER: usize = 2_097_152;
/// Request time limit in ms (4.1).
pub const TIME_LIMIT_MS: u64 = 30_000;

/// The errors of a request (4.6); texts of ACC-018.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A refused status with its code.
    Code(String),
    /// "Firebase's answer is missing <name>."
    Missing(&'static str),
    /// "Firebase gave no answer."
    NoAnswer,
    TooLarge,
    BadPath,
    Offline,
}

impl Error {
    /// The English text the user reads (`account-sync.md` *When something goes wrong*).
    pub fn text(&self) -> String {
        match self {
            Error::Code(c) => code_text(c),
            Error::Missing(n) => format!("Firebase's answer is missing {n}."),
            Error::NoAnswer => "Firebase gave no answer.".into(),
            Error::TooLarge => "The Holm account service answered with too much data.".into(),
            Error::BadPath => "Invalid account document path.".into(),
            Error::Offline => {
                "Couldn't reach the Holm account service. Check the internet connection.".into()
            }
        }
    }
}

pub fn code_text(code: &str) -> String {
    match code {
        "EMAIL_EXISTS" => {
            "There is already a Holm account with this email. Sign in instead.".into()
        }
        "INVALID_LOGIN_CREDENTIALS" | "EMAIL_NOT_FOUND" | "INVALID_PASSWORD" => {
            "The email or the password is wrong.".into()
        }
        "INVALID_EMAIL" => "That isn't an email address.".into(),
        "USER_DISABLED" => "This Holm account has been switched off.".into(),
        "TOO_MANY_ATTEMPTS_TRY_LATER" => "Too many tries. Wait a few minutes and try again.".into(),
        "TOKEN_EXPIRED" | "INVALID_REFRESH_TOKEN" | "INVALID_ID_TOKEN" | "USER_NOT_FOUND" => {
            "You were signed out. Sign in again.".into()
        }
        "OPERATION_NOT_ALLOWED" => {
            "Signing in with email isn't switched on for the Holm account service yet.".into()
        }
        "PERMISSION_DENIED" | "UNAUTHENTICATED" => {
            "The Holm account service refused this. Sign in again.".into()
        }
        c => format!("The Holm account service answered with an error ({c})."),
    }
}

/// A request to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub content_type: Option<&'static str>,
    pub bearer: Option<String>,
    pub body: Option<String>,
}

const JSON: &str = "application/json; charset=utf-8";

/// RFC 3986 unreserved kept, everything else `%XX` (capital hex, UTF-8), as `Uri.EscapeDataString`.
pub fn escape(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// `application/x-www-form-urlencoded` (4.3).
pub fn form_escape(s: &str) -> String {
    escape(s).replace("%20", "+")
}

/// 4.2: sign-up or sign-in with the normalized email and the sign-in secret.
pub fn sign_in(up: bool, api_key: &str, email: &str, secret: &str) -> Request {
    Request {
        method: "POST",
        url: format!(
            "{AUTH}{}?key={}",
            if up { "signUp" } else { "signInWithPassword" },
            escape(api_key)
        ),
        content_type: Some(JSON),
        bearer: None,
        body: Some(format!(
            "{{\"email\":{},\"password\":{},\"returnSecureToken\":true}}",
            default_text(email),
            default_text(secret)
        )),
    }
}

/// A text by the default encoder (4.1 body).
fn default_text(s: &str) -> String {
    let mut o = String::new();
    holm_base::json::write_str(&mut o, s, holm_base::json::Encoder::Default);
    o
}

/// 4.3.
pub fn renew(api_key: &str, refresh: &str) -> Request {
    Request {
        method: "POST",
        url: format!("{TOKEN}?key={}", escape(api_key)),
        content_type: Some("application/x-www-form-urlencoded"),
        bearer: None,
        body: Some(format!(
            "grant_type=refresh_token&refresh_token={}",
            form_escape(refresh)
        )),
    }
}

/// 4.4.
pub fn delete_user(api_key: &str, id_token: &str) -> Request {
    Request {
        method: "POST",
        url: format!("{AUTH}delete?key={}", escape(api_key)),
        content_type: Some(JSON),
        bearer: None,
        body: Some(format!("{{\"idToken\":{}}}", default_text(id_token))),
    }
}

/// The path check of 4.5.
pub fn path_ok(path: &str) -> bool {
    if path.is_empty() || path.encode_utf16().count() > 1024 {
        return false;
    }
    if path
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || "?#\\".contains(c))
    {
        return false;
    }
    path.split('/').all(|seg| {
        let b = seg.as_bytes();
        let mut raw = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                let Some(h) = seg
                    .get(i + 1..i + 3)
                    .filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit()))
                else {
                    return false;
                };
                raw.push(u8::from_str_radix(h, 16).unwrap());
                i += 3;
            } else {
                raw.push(b[i]);
                i += 1;
            }
        }
        let Ok(u) = String::from_utf8(raw) else {
            return false;
        };
        !u.is_empty()
            && u != "."
            && !u.contains("..")
            && !u
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || "/\\?#%".contains(c))
    })
}

pub fn vault_path(uid: &str) -> String {
    format!("users/{}", escape(uid))
}

pub fn section_path(uid: &str, section: &str) -> String {
    format!("users/{}/sync/{}", escape(uid), escape(section))
}

/// The precondition of a write (4.5): `None` = the last read found no document.
pub fn precondition(update_time: Option<&str>) -> String {
    match update_time {
        None => "currentDocument.exists=false".into(),
        Some(t) => format!("currentDocument.updateTime={}", escape(t)),
    }
}

fn doc(
    method: &'static str,
    path: &str,
    id_token: &str,
    query: Option<String>,
    body: Option<String>,
) -> Result<Request, Error> {
    if !path_ok(path) {
        return Err(Error::BadPath);
    }
    Ok(Request {
        method,
        url: format!(
            "{BASE}/{path}{}",
            query.map_or(String::new(), |q| format!("?{q}"))
        ),
        content_type: body.as_ref().map(|_| JSON),
        bearer: Some(id_token.to_owned()),
        body,
    })
}

pub fn read_doc(path: &str, id_token: &str) -> Result<Request, Error> {
    doc("GET", path, id_token, None, None)
}

pub fn delete_doc(path: &str, id_token: &str) -> Result<Request, Error> {
    doc("DELETE", path, id_token, None, None)
}

/// A write of the one field `field` (`vault` or `data`).
pub fn write_doc(
    path: &str,
    id_token: &str,
    field: &str,
    sealed: &str,
    update_time: Option<&str>,
) -> Result<Request, Error> {
    let body = format!(
        "{{\"fields\":{{{}:{{\"stringValue\":{}}}}}}}",
        relaxed(field),
        default_text(sealed)
    );
    doc(
        "PATCH",
        path,
        id_token,
        Some(precondition(update_time)),
        Some(body),
    )
}

/// An answer as the job received it.
pub struct Answer<'a> {
    pub status: u16,
    pub body: &'a [u8],
}

fn json(body: &[u8]) -> Option<Node> {
    parse(String::from_utf8_lossy(body).as_bytes(), Source::Network).ok()
}

/// 4.6: the code of a refused answer.
pub fn error_code(status: u16, body: &[u8]) -> String {
    let err = json(body).and_then(|n| members(&n).and_then(|m| member(&m, "error").cloned()));
    let em = err.as_ref().and_then(members);
    let text = |name| match em.as_ref().and_then(|m| member(m, name)).map(|n| &n.value) {
        Some(Value::Text(Ok(s))) => Some(s.clone()),
        _ => None,
    };
    if let Some(m) = text("message") {
        let c = m.split(" : ").next().unwrap_or("").trim();
        if !c.is_empty() && c.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') {
            return c.to_owned();
        }
    }
    if let Some(s) = text("status") {
        return s;
    }
    if status == 404 {
        "NOT_FOUND".into()
    } else {
        status.to_string()
    }
}

/// 4.1: size, then status.
fn check(a: &Answer) -> Result<(), Error> {
    if a.body.len() > MAX_ANSWER {
        return Err(Error::TooLarge);
    }
    if !(200..300).contains(&a.status) {
        return Err(Error::Code(error_code(a.status, a.body)));
    }
    Ok(())
}

/// A session of 4.2 / 4.3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub uid: String,
    pub id_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
}

fn texts(body: &[u8], names: [&'static str; 3], expires: &str) -> Result<Session, Error> {
    let n = json(body);
    let m = n.as_ref().and_then(members).unwrap_or_default();
    let mut got = Vec::new();
    for name in names {
        match member(&m, name).map(|n| &n.value) {
            Some(Value::Text(Ok(s))) if !s.is_empty() => got.push(s.clone()),
            _ => return Err(Error::Missing(name)),
        }
    }
    let expires_in = match member(&m, expires).map(|n| &n.value) {
        Some(Value::Text(Ok(s)))
            if (1..=9).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) =>
        {
            s.parse().unwrap()
        }
        _ => 3600,
    };
    let [uid, id_token, refresh_token] = got.try_into().unwrap();
    Ok(Session {
        uid,
        id_token,
        refresh_token,
        expires_in,
    })
}

/// 4.2 answer.
pub fn read_session(a: &Answer) -> Result<Session, Error> {
    check(a)?;
    texts(a.body, ["localId", "idToken", "refreshToken"], "expiresIn")
}

/// 4.3 answer.
pub fn read_renewal(a: &Answer) -> Result<Session, Error> {
    check(a)?;
    if json(a.body).is_none() {
        return Err(Error::NoAnswer);
    }
    texts(
        a.body,
        ["user_id", "id_token", "refresh_token"],
        "expires_in",
    )
}

/// A read document (4.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doc {
    /// `NOT_FOUND`.
    None,
    /// The field's text if it is a `stringValue`, and `updateTime` as received.
    Found {
        text: Option<String>,
        update_time: String,
    },
}

pub fn read_document(a: &Answer, field: &str) -> Result<Doc, Error> {
    if let Err(e) = check(a) {
        return match e {
            Error::Code(c) if c == "NOT_FOUND" => Ok(Doc::None),
            e => Err(e),
        };
    }
    let n = json(a.body).ok_or(Error::NoAnswer)?;
    let m = members(&n).ok_or(Error::NoAnswer)?;
    let Some(Value::Text(Ok(update_time))) = member(&m, "updateTime").map(|n| n.value.clone())
    else {
        return Err(Error::NoAnswer);
    };
    let text = member(&m, "fields")
        .and_then(members)
        .and_then(|f| member(&f, field).and_then(members))
        .and_then(|v| match member(&v, "stringValue").map(|n| &n.value) {
            Some(Value::Text(Ok(s))) => Some(s.clone()),
            _ => None,
        });
    Ok(Doc::Found { text, update_time })
}

/// A write or delete is confirmed by a 2xx status (4.5 *Confirmed*); `NOT_FOUND` of a delete counts as done.
pub fn read_confirmed(a: &Answer, delete: bool) -> Result<(), Error> {
    match check(a) {
        Err(Error::Code(c)) if delete && c == "NOT_FOUND" => Ok(()),
        r => r,
    }
}

/// A write refused because someone else wrote first (4.5).
pub fn is_collision(e: &Error) -> bool {
    matches!(e, Error::Code(c) if ["FAILED_PRECONDITION", "ALREADY_EXISTS", "NOT_FOUND"].contains(&c.as_str()))
}

/// Sealed text limits of section 6 (min, max), by field or section name.
pub fn limits(section: Option<&str>) -> (usize, usize) {
    match section {
        None => (83, 200),
        Some("identity") => (42, 4096),
        Some("achievements") => (42, 65_536),
        Some("friends") => (42, 524_288),
        Some(_) => (42, 131_072),
    }
}

/// W6: does a sealed text pass the rules of section 6?
pub fn sealed_ok(section: Option<&str>, sealed: &str) -> bool {
    let (lo, hi) = limits(section);
    let n = sealed.chars().count();
    (lo..=hi).contains(&n)
        && sealed.strip_prefix("v1.").is_some_and(|r| {
            !r.is_empty()
                && r.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}
