use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;
use serde_json::{Map, Value};
use thiserror::Error;

use crate::security::{SafeDnsResolver, SecurityGuards};

/// The Holm account's Firebase project.
pub struct FirebaseProject;

impl FirebaseProject {
    pub const API_KEY: &'static str = "AIzaSyBlVxpL7NiLGM-vDQ_VJqnHj8tWrP8qtmM";
    pub const PROJECT_ID: &'static str = "holm-accounts";

    pub fn is_configured() -> bool {
        !Self::API_KEY.starts_with("FIREBASE_") && !Self::PROJECT_ID.starts_with("FIREBASE_")
    }
}

/// Why Firebase said no, in words for the user.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("{message}")]
pub struct AccountError {
    pub message: String,
    pub code: Option<String>,
}

impl AccountError {
    pub fn new(message: impl Into<String>, code: Option<String>) -> Self {
        Self {
            message: message.into(),
            code,
        }
    }

    /// The email and password don't open an account (wrong password, no such account).
    pub fn is_wrong_login(&self) -> bool {
        matches!(
            self.code.as_deref(),
            Some("INVALID_LOGIN_CREDENTIALS" | "EMAIL_NOT_FOUND" | "INVALID_PASSWORD")
        )
    }

    /// Auth-fatal error codes that require signing the PC out.
    pub fn is_auth_fatal(&self) -> bool {
        matches!(
            self.code.as_deref(),
            Some("TOKEN_EXPIRED" | "INVALID_REFRESH_TOKEN" | "USER_NOT_FOUND" | "USER_DISABLED")
        )
    }
}

/// A signed-in session: who, and the tokens to act for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirebaseSession {
    pub uid: String,
    pub email: String,
    pub id_token: String,
    pub refresh_token: String,
    pub expires_at: Timestamp,
}

/// A Firestore document as Holm keeps it: string fields only, and the server's time of its last change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FirebaseDocument {
    pub fields: BTreeMap<String, String>,
    pub update_time: String,
}

/// Configurable endpoints for [`FirebaseClient`] (defaults to production Google APIs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirebaseEndpoints {
    pub auth_base_url: String,
    pub token_url: String,
    pub firestore_base_url: String,
}

impl Default for FirebaseEndpoints {
    fn default() -> Self {
        Self {
            auth_base_url: "https://identitytoolkit.googleapis.com/v1".to_string(),
            token_url: "https://securetoken.googleapis.com/v1/token".to_string(),
            firestore_base_url: "https://firestore.googleapis.com/v1".to_string(),
        }
    }
}

/// Firebase Authentication (email and password) and Cloud Firestore over their REST APIs.
#[derive(Clone)]
pub struct FirebaseClient {
    http: reqwest::Client,
    api_key: String,
    project_id: String,
    endpoints: FirebaseEndpoints,
}

impl FirebaseClient {
    pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
    pub const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
    pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
    pub const USER_AGENT: &'static str = "Holm-Account/1";
    pub const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

    pub fn new(
        api_key: impl Into<String>,
        project_id: impl Into<String>,
    ) -> Result<Self, AccountError> {
        Self::build(api_key, project_id, FirebaseEndpoints::default(), false)
    }

    pub fn with_endpoints_for_tests(
        api_key: impl Into<String>,
        project_id: impl Into<String>,
        endpoints: FirebaseEndpoints,
        allow_loopback: bool,
    ) -> Result<Self, AccountError> {
        Self::build(api_key, project_id, endpoints, allow_loopback)
    }

    fn build(
        api_key: impl Into<String>,
        project_id: impl Into<String>,
        endpoints: FirebaseEndpoints,
        allow_loopback: bool,
    ) -> Result<Self, AccountError> {
        for (name, url) in [
            ("auth", endpoints.auth_base_url.as_str()),
            ("token", endpoints.token_url.as_str()),
            ("firestore", endpoints.firestore_base_url.as_str()),
        ] {
            if !SecurityGuards::is_safe_public_https_uri_with_loopback(Some(url), allow_loopback) {
                return Err(AccountError::new(
                    format!("Invalid or unsafe Firebase {name} endpoint URL."),
                    None,
                ));
            }
        }

        crate::ensure_rustls_provider();
        let http = reqwest::Client::builder()
            .connect_timeout(Self::CONNECT_TIMEOUT)
            .pool_idle_timeout(Self::POOL_IDLE_TIMEOUT)
            .timeout(Self::REQUEST_TIMEOUT)
            .user_agent(Self::USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(SafeDnsResolver::with_loopback_allowed(
                allow_loopback,
            )))
            .https_only(!allow_loopback)
            .build()
            .map_err(|e| AccountError::new(format!("Couldn't build HTTP client: {e}"), None))?;

        Ok(Self {
            http,
            api_key: api_key.into(),
            project_id: project_id.into(),
            endpoints,
        })
    }

    fn auth_url(&self, method: &str) -> String {
        format!(
            "{}/accounts:{method}?key={}",
            self.endpoints.auth_base_url.trim_end_matches('/'),
            uri_escape(&self.api_key)
        )
    }

    fn token_url(&self) -> String {
        format!(
            "{}?key={}",
            self.endpoints.token_url.trim_end_matches('/'),
            uri_escape(&self.api_key)
        )
    }

    fn documents_url(&self) -> String {
        format!(
            "{}/projects/{}/databases/(default)/documents",
            self.endpoints.firestore_base_url.trim_end_matches('/'),
            uri_escape(&self.project_id)
        )
    }

    // ───────────── Authentication ─────────────

    pub async fn sign_up(
        &self,
        email: &str,
        secret: &str,
    ) -> Result<FirebaseSession, AccountError> {
        self.password_auth("signUp", email, secret).await
    }

    pub async fn sign_in(
        &self,
        email: &str,
        secret: &str,
    ) -> Result<FirebaseSession, AccountError> {
        self.password_auth("signInWithPassword", email, secret).await
    }

    async fn password_auth(
        &self,
        method: &str,
        email: &str,
        secret: &str,
    ) -> Result<FirebaseSession, AccountError> {
        let body = serde_json::json!({
            "email": email,
            "password": secret,
            "returnSecureToken": true,
        });
        let json = self
            .send_json(reqwest::Method::POST, &self.auth_url(method), Some(&body), None)
            .await?;
        let json = json.as_ref();
        Ok(FirebaseSession {
            uid: required_text(json, "localId")?,
            email: required_text(json, "email")?,
            id_token: required_text(json, "idToken")?,
            refresh_token: required_text(json, "refreshToken")?,
            expires_at: expires_from(json, "expiresIn"),
        })
    }

    /// A fresh ID token from the refresh token.
    pub async fn refresh(
        &self,
        email: &str,
        refresh_token: &str,
    ) -> Result<FirebaseSession, AccountError> {
        let form_body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "refresh_token")
            .append_pair("refresh_token", refresh_token)
            .finish();
        let req = self
            .http
            .post(self.token_url())
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(form_body);
        let json = self
            .send_request(req)
            .await?
            .ok_or_else(|| AccountError::new("Firebase gave no answer.", None))?;
        Ok(FirebaseSession {
            uid: required_text(Some(&json), "user_id")?,
            email: email.to_string(),
            id_token: required_text(Some(&json), "id_token")?,
            refresh_token: required_text(Some(&json), "refresh_token")?,
            expires_at: expires_from(Some(&json), "expires_in"),
        })
    }

    /// Deletes the sign-in itself; its documents must go first.
    pub async fn delete_account(&self, id_token: &str) -> Result<(), AccountError> {
        let body = serde_json::json!({ "idToken": id_token });
        self.send_json(
            reqwest::Method::POST,
            &self.auth_url("delete"),
            Some(&body),
            None,
        )
        .await?;
        Ok(())
    }

    // ───────────── Firestore ─────────────

    /// The document at `path` (`"users/uid/sync/settings"`), or `None` if there is none.
    pub async fn get_doc(
        &self,
        path: &str,
        id_token: &str,
    ) -> Result<Option<FirebaseDocument>, AccountError> {
        let safe_path = Self::safe_document_path(path)?;
        let url = format!("{}/{}", self.documents_url(), safe_path);
        match self
            .send_json(reqwest::Method::GET, &url, None, Some(id_token))
            .await
        {
            Ok(Some(json)) => Ok(Some(to_document(&json))),
            Ok(None) => Ok(None),
            Err(err) if err.code.as_deref() == Some("NOT_FOUND") => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Writes the document only if it is still as last read: `update_time` from that read,
    /// or `None` when there was none. Returns `Ok(false)` on precondition race.
    pub async fn put_doc(
        &self,
        path: &str,
        fields: &BTreeMap<String, String>,
        update_time: Option<&str>,
        id_token: &str,
    ) -> Result<bool, AccountError> {
        let safe_path = Self::safe_document_path(path)?;
        let mut map = Map::new();
        for (name, value) in fields {
            map.insert(
                name.clone(),
                serde_json::json!({ "stringValue": value }),
            );
        }
        let precondition = match update_time {
            None => "currentDocument.exists=false".to_string(),
            Some(t) => format!("currentDocument.updateTime={}", uri_escape(t)),
        };
        let url = format!(
            "{}/{}?{}",
            self.documents_url(),
            safe_path,
            precondition
        );
        let body = Value::Object(Map::from_iter([("fields".to_string(), Value::Object(map))]));
        match self
            .send_json(reqwest::Method::PATCH, &url, Some(&body), Some(id_token))
            .await
        {
            Ok(_) => Ok(true),
            Err(err)
                if matches!(
                    err.code.as_deref(),
                    Some("FAILED_PRECONDITION" | "ALREADY_EXISTS" | "NOT_FOUND")
                ) =>
            {
                Ok(false)
            }
            Err(err) => Err(err),
        }
    }

    pub async fn delete_doc(&self, path: &str, id_token: &str) -> Result<(), AccountError> {
        let safe_path = Self::safe_document_path(path)?;
        let url = format!("{}/{}", self.documents_url(), safe_path);
        match self
            .send_json(reqwest::Method::DELETE, &url, None, Some(id_token))
            .await
        {
            Ok(_) => Ok(()),
            Err(err) if err.code.as_deref() == Some("NOT_FOUND") => Ok(()),
            Err(err) => Err(err),
        }
    }

    /// A document path whose segments are each decoded once, checked and encoded again, so no
    /// segment can climb out (`..`, also as `%2e%2e`) or smuggle a delimiter into the request URL.
    pub(crate) fn safe_document_path(path: &str) -> Result<String, AccountError> {
        let invalid = || AccountError::new("Invalid account document path.", None);
        if path.trim().is_empty() || path.encode_utf16().count() > 1024 {
            return Err(invalid());
        }
        if path
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '\\'))
        {
            return Err(invalid());
        }

        let mut segments = Vec::new();
        for seg in path.split('/') {
            if seg.is_empty() {
                return Err(invalid());
            }
            // Verify every '%' begins a valid two-hex-digit escape before unescaping once.
            let raw = seg.as_bytes();
            let mut decoded = Vec::with_capacity(raw.len());
            let mut j = 0;
            while j < raw.len() {
                if raw[j] != b'%' {
                    decoded.push(raw[j]);
                    j += 1;
                    continue;
                }
                let hex = raw.get(j + 1..j + 3).and_then(|h| std::str::from_utf8(h).ok());
                let Some(byte) = hex
                    .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                else {
                    return Err(invalid());
                };
                decoded.push(byte);
                j += 3;
            }
            // .NET leaves escapes that are not UTF-8 as they are; their '%' is then refused below.
            let decoded = String::from_utf8(decoded).map_err(|_| invalid())?;
            if decoded.is_empty() || decoded == "." || decoded.contains("..") {
                return Err(invalid());
            }
            if decoded.chars().any(|c| {
                c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\' | '?' | '#' | '%')
            }) {
                return Err(invalid());
            }
            segments.push(uri_escape(&decoded));
        }
        Ok(segments.join("/"))
    }

    // ───────────── HTTP ─────────────

    async fn send_json(
        &self,
        method: reqwest::Method,
        url: &str,
        body: Option<&Value>,
        id_token: Option<&str>,
    ) -> Result<Option<Value>, AccountError> {
        let mut req = self.http.request(method, url);
        if let Some(b) = body {
            req = req.json(b);
        }
        if let Some(token) = id_token {
            req = req.bearer_auth(token);
        }
        self.send_request(req).await
    }

    async fn send_request(&self, req: reqwest::RequestBuilder) -> Result<Option<Value>, AccountError> {
        let mut resp = req.send().await.map_err(|_| {
            AccountError::new(
                "Couldn't reach the Holm account service. Check the internet connection.",
                None,
            )
        })?;
        let status = resp.status();
        let too_much =
            || AccountError::new("The Holm account service answered with too much data.", None);
        if resp
            .content_length()
            .is_some_and(|len| len > Self::MAX_RESPONSE_BYTES as u64)
        {
            return Err(too_much());
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|_| {
            AccountError::new(
                "Couldn't reach the Holm account service. Check the internet connection.",
                None,
            )
        })? {
            if body.len() + chunk.len() > Self::MAX_RESPONSE_BYTES {
                return Err(too_much());
            }
            body.extend_from_slice(&chunk);
        }
        let text = String::from_utf8_lossy(&body);
        let json = if text.is_empty() {
            None
        } else {
            serde_json::from_str::<Value>(&text).ok()
        };
        if status.is_success() {
            return Ok(json);
        }
        let code = extract_error_code(json.as_ref(), status);
        let msg = describe_error(Some(&code));
        Err(AccountError::new(msg, Some(code)))
    }
}

fn to_document(json: &Value) -> FirebaseDocument {
    let mut fields = BTreeMap::new();
    if let Some(map) = json.get("fields").and_then(|v| v.as_object()) {
        for (name, val) in map {
            if let Some(s) = val.get("stringValue").and_then(|sv| sv.as_str()) {
                fields.insert(name.clone(), s.to_string());
            }
        }
    }
    let update_time = json
        .get("updateTime")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    FirebaseDocument {
        fields,
        update_time,
    }
}

pub(crate) fn extract_error_code(json: Option<&Value>, status: StatusCode) -> String {
    let error = json.and_then(|v| v.get("error"));
    let message = error.and_then(|e| e.get("message")).and_then(|m| m.as_str());
    let state = error.and_then(|e| e.get("status")).and_then(|s| s.as_str());
    if let Some(msg) = message {
        let first = match msg.find(" : ") {
            Some(cut) => msg[..cut].trim(),
            None => msg.trim(),
        };
        if !first.is_empty()
            && first
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b == b'_')
        {
            return first.to_string();
        }
    }
    if let Some(st) = state {
        return st.to_string();
    }
    if status == StatusCode::NOT_FOUND {
        "NOT_FOUND".to_string()
    } else {
        status.as_u16().to_string()
    }
}

pub(crate) fn describe_error(code: Option<&str>) -> String {
    match code {
        Some("EMAIL_EXISTS") => {
            "There is already a Holm account with this email. Sign in instead.".to_string()
        }
        Some("INVALID_LOGIN_CREDENTIALS" | "EMAIL_NOT_FOUND" | "INVALID_PASSWORD") => {
            "The email or the password is wrong.".to_string()
        }
        Some("INVALID_EMAIL") => "That isn't an email address.".to_string(),
        Some("USER_DISABLED") => "This Holm account has been switched off.".to_string(),
        Some("TOO_MANY_ATTEMPTS_TRY_LATER") => {
            "Too many tries. Wait a few minutes and try again.".to_string()
        }
        Some("TOKEN_EXPIRED" | "INVALID_REFRESH_TOKEN" | "INVALID_ID_TOKEN" | "USER_NOT_FOUND") => {
            "You were signed out. Sign in again.".to_string()
        }
        Some("OPERATION_NOT_ALLOWED") => {
            "Signing in with email isn't switched on for the Holm account service yet.".to_string()
        }
        Some("PERMISSION_DENIED" | "UNAUTHENTICATED") => {
            "The Holm account service refused this. Sign in again.".to_string()
        }
        Some(c) => format!("The Holm account service answered with an error ({c})."),
        None => "The Holm account service answered with an error.".to_string(),
    }
}

fn required_text(json: Option<&Value>, name: &str) -> Result<String, AccountError> {
    json.and_then(|v| v.get(name))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| AccountError::new(format!("Firebase's answer is missing {name}."), None))
}

fn expires_from(json: Option<&Value>, name: &str) -> Timestamp {
    let secs = json
        .and_then(|v| v.get(name))
        .and_then(|v| v.as_str())
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(3600)
        .clamp(-86_400, 315_360_000);
    let now = Timestamp::now();
    now.checked_add(SignedDuration::from_secs(secs))
        .unwrap_or(now)
}

/// RFC 3986 percent-encoding matching .NET `Uri.EscapeDataString`.
pub(crate) fn uri_escape(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod mock {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use crate::sharing::CancelToken;

    #[derive(Debug, Clone)]
    pub struct MockUser {
        pub uid: String,
        pub email: String,
        pub password: String,
        pub id_tokens: Vec<String>,
        pub refresh_tokens: Vec<String>,
    }

    #[derive(Debug, Clone)]
    pub struct MockDoc {
        pub fields: BTreeMap<String, String>,
        pub update_time: String,
    }

    #[derive(Debug, Clone)]
    #[allow(dead_code)]
    pub struct RecordedRequest {
        pub method: String,
        pub target: String,
        pub content_type: Option<String>,
        pub authorization: Option<String>,
        pub body: String,
    }

    #[derive(Default)]
    pub struct MockState {
        pub users_by_email: HashMap<String, MockUser>,
        pub docs: HashMap<String, MockDoc>,
        pub requests: Vec<RecordedRequest>,
        pub next_uid: u64,
        pub next_seq: u64,
        pub next_token_seq: u64,
        pub force_redirect: Option<String>,
        pub fail_next_patch_precondition: bool,
        pub rotate_refresh_on_refresh: bool,
        pub force_refresh_error: Option<(u16, String)>,
        pub force_non_numeric_expires: bool,
        pub fail_next_vault_put: bool,
    }

    pub struct MockFirebaseServer {
        pub base_url: String,
        pub state: Arc<Mutex<MockState>>,
        stop: CancelToken,
    }

    impl Drop for MockFirebaseServer {
        fn drop(&mut self) {
            self.stop.cancel();
        }
    }

    impl MockFirebaseServer {
        pub async fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let base_url = format!("http://127.0.0.1:{port}");
            let state = Arc::new(Mutex::new(MockState::default()));
            let stop = CancelToken::new();

            let state_cl = Arc::clone(&state);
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
                    let st = Arc::clone(&state_cl);
                    let sc = stop_cl.clone();
                    tokio::spawn(async move {
                        handle_conn(sock, st, sc).await;
                    });
                }
            });

            Self {
                base_url,
                state,
                stop,
            }
        }

        pub fn endpoints(&self) -> FirebaseEndpoints {
            FirebaseEndpoints {
                auth_base_url: format!("{}/v1", self.base_url),
                token_url: format!("{}/v1/token", self.base_url),
                firestore_base_url: format!("{}/v1", self.base_url),
            }
        }

        pub fn client(&self) -> FirebaseClient {
            FirebaseClient::with_endpoints_for_tests(
                "test-api-key",
                "test-project",
                self.endpoints(),
                true,
            )
            .unwrap()
        }
    }

    async fn read_http_request(
        sock: &mut TcpStream,
        stop: &CancelToken,
    ) -> Option<(String, String, HashMap<String, String>, Vec<u8>)> {
        let mut buf = Vec::with_capacity(4096);
        let mut tmp = [0u8; 4096];
        let head_end = loop {
            let n = tokio::select! {
                _ = stop.cancelled() => return None,
                res = sock.read(&mut tmp) => match res {
                    Ok(0) | Err(_) => return None,
                    Ok(n) => n,
                }
            };
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
            if buf.len() > 2 * 1024 * 1024 {
                return None;
            }
        };

        let mut headers_buf = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers_buf);
        let parsed = req.parse(&buf[..head_end]).ok()?;
        if !parsed.is_complete() {
            return None;
        }
        let method = req.method?.to_string();
        let target = req.path?.to_string();
        let mut headers = HashMap::new();
        let mut content_length = 0usize;
        for h in req.headers.iter() {
            let k = h.name.to_ascii_lowercase();
            let v = String::from_utf8_lossy(h.value).trim().to_string();
            if k == "content-length" {
                content_length = v.parse::<usize>().unwrap_or(0);
            }
            headers.insert(k, v);
        }
        while buf.len() < head_end + content_length {
            let n = tokio::select! {
                _ = stop.cancelled() => return None,
                res = sock.read(&mut tmp) => match res {
                    Ok(0) | Err(_) => return None,
                    Ok(n) => n,
                }
            };
            buf.extend_from_slice(&tmp[..n]);
        }
        let body = buf[head_end..head_end + content_length].to_vec();
        Some((method, target, headers, body))
    }

    async fn handle_conn(
        mut sock: TcpStream,
        state: Arc<Mutex<MockState>>,
        stop: CancelToken,
    ) {
        while let Some((method, target, headers, body_bytes)) =
            read_http_request(&mut sock, &stop).await
        {
            let body_str = String::from_utf8_lossy(&body_bytes).into_owned();
            let (status, extra_headers, resp_body) =
                dispatch_request(&state, &method, &target, &headers, &body_str);

            let reason = match status {
                200 => "OK",
                302 => "Found",
                400 => "Bad Request",
                401 => "Unauthorized",
                403 => "Forbidden",
                404 => "Not Found",
                409 => "Conflict",
                _ => "Error",
            };
            let mut resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n",
                resp_body.len()
            );
            for (k, v) in extra_headers {
                resp.push_str(&format!("{k}: {v}\r\n"));
            }
            resp.push_str("\r\n");
            if sock.write_all(resp.as_bytes()).await.is_err() {
                return;
            }
            if sock.write_all(resp_body.as_bytes()).await.is_err() {
                return;
            }
        }
    }

    fn url_decode(s: &str) -> String {
        url::form_urlencoded::parse(s.as_bytes())
            .map(|(k, v)| if v.is_empty() && !s.contains('=') { k.into_owned() } else { format!("{k}={v}") })
            .collect::<Vec<_>>()
            .join("&")
    }

    fn dispatch_request(
        state: &Arc<Mutex<MockState>>,
        method: &str,
        target: &str,
        headers: &HashMap<String, String>,
        body_str: &str,
    ) -> (u16, Vec<(String, String)>, String) {
        let mut st = state.lock().unwrap();
        st.requests.push(RecordedRequest {
            method: method.to_string(),
            target: target.to_string(),
            content_type: headers.get("content-type").cloned(),
            authorization: headers.get("authorization").cloned(),
            body: body_str.to_string(),
        });

        if let Some(loc) = st.force_redirect.take() {
            return (302, vec![("Location".to_string(), loc)], String::new());
        }

        let (path, query) = match target.split_once('?') {
            Some((p, q)) => (p, q),
            None => (target, ""),
        };

        if path == "/v1/accounts:signUp" && method == "POST" {
            let Ok(v) = serde_json::from_str::<Value>(body_str) else {
                return (400, vec![], r#"{"error":{"message":"INVALID_JSON"}}"#.to_string());
            };
            let email = v["email"].as_str().unwrap_or("").to_string();
            let password = v["password"].as_str().unwrap_or("").to_string();
            if st.users_by_email.contains_key(&email) {
                return (400, vec![], r#"{"error":{"message":"EMAIL_EXISTS"}}"#.to_string());
            }
            st.next_uid += 1;
            st.next_token_seq += 1;
            let uid = format!("uid-{}", st.next_uid);
            let id_token = format!("id-{uid}-{}", st.next_token_seq);
            let refresh_token = format!("rt-{uid}-{}", st.next_token_seq);
            let user = MockUser {
                uid: uid.clone(),
                email: email.clone(),
                password,
                id_tokens: vec![id_token.clone()],
                refresh_tokens: vec![refresh_token.clone()],
            };
            st.users_by_email.insert(email.clone(), user);
            let expires = if st.force_non_numeric_expires {
                st.force_non_numeric_expires = false;
                "not-a-number"
            } else {
                "3600"
            };
            let out = serde_json::json!({
                "localId": uid,
                "email": email,
                "idToken": id_token,
                "refreshToken": refresh_token,
                "expiresIn": expires,
            });
            return (200, vec![], out.to_string());
        }

        if path == "/v1/accounts:signInWithPassword" && method == "POST" {
            let Ok(v) = serde_json::from_str::<Value>(body_str) else {
                return (400, vec![], r#"{"error":{"message":"INVALID_JSON"}}"#.to_string());
            };
            let email = v["email"].as_str().unwrap_or("");
            let password = v["password"].as_str().unwrap_or("");
            let Some(user) = st.users_by_email.get(email).cloned() else {
                return (
                    400,
                    vec![],
                    r#"{"error":{"message":"INVALID_LOGIN_CREDENTIALS"}}"#.to_string(),
                );
            };
            if user.password != password {
                return (400, vec![], r#"{"error":{"message":"INVALID_PASSWORD"}}"#.to_string());
            }
            st.next_token_seq += 1;
            let new_id = format!("id-{}-{}", user.uid, st.next_token_seq);
            let new_rt = format!("rt-{}-{}", user.uid, st.next_token_seq);
            if let Some(u) = st.users_by_email.get_mut(email) {
                u.id_tokens.push(new_id.clone());
                u.refresh_tokens.push(new_rt.clone());
            }
            let out = serde_json::json!({
                "localId": user.uid,
                "email": user.email,
                "idToken": new_id,
                "refreshToken": new_rt,
                "expiresIn": "3600",
            });
            return (200, vec![], out.to_string());
        }

        if path == "/v1/token" && method == "POST" {
            if let Some((code_http, err_code)) = st.force_refresh_error.take() {
                let body = serde_json::json!({"error": {"message": err_code}});
                return (code_http, vec![], body.to_string());
            }
            let pairs: HashMap<String, String> = url::form_urlencoded::parse(body_str.as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            if pairs.get("grant_type").map(String::as_str) != Some("refresh_token") {
                return (400, vec![], r#"{"error":{"message":"INVALID_GRANT_TYPE"}}"#.to_string());
            }
            let rt = pairs.get("refresh_token").cloned().unwrap_or_default();
            let found = st
                .users_by_email
                .values()
                .find(|u| u.refresh_tokens.contains(&rt))
                .cloned();
            let Some(user) = found else {
                return (
                    400,
                    vec![],
                    r#"{"error":{"message":"INVALID_REFRESH_TOKEN"}}"#.to_string(),
                );
            };
            st.next_token_seq += 1;
            let new_id = format!("id-{}-{}", user.uid, st.next_token_seq);
            let rotate = st.rotate_refresh_on_refresh;
            let new_rt = if rotate {
                format!("rt-{}-{}", user.uid, st.next_token_seq)
            } else {
                rt.clone()
            };
            if let Some(u) = st.users_by_email.get_mut(&user.email) {
                u.id_tokens.push(new_id.clone());
                if rotate && !u.refresh_tokens.contains(&new_rt) {
                    u.refresh_tokens.push(new_rt.clone());
                }
            }
            let out = serde_json::json!({
                "user_id": user.uid,
                "id_token": new_id,
                "refresh_token": new_rt,
                "expires_in": "3600",
            });
            return (200, vec![], out.to_string());
        }

        if path == "/v1/accounts:delete" && method == "POST" {
            let Ok(v) = serde_json::from_str::<Value>(body_str) else {
                return (400, vec![], r#"{"error":{"message":"INVALID_JSON"}}"#.to_string());
            };
            let id_token = v["idToken"].as_str().unwrap_or("");
            let email = st
                .users_by_email
                .values()
                .find(|u| u.id_tokens.iter().any(|t| t == id_token))
                .map(|u| u.email.clone());
            let Some(email) = email else {
                return (400, vec![], r#"{"error":{"message":"INVALID_ID_TOKEN"}}"#.to_string());
            };
            st.users_by_email.remove(&email);
            return (200, vec![], "{}".to_string());
        }

        if let Some(doc_path) = path.strip_prefix("/v1/projects/test-project/databases/(default)/documents/") {
            let bearer = headers
                .get("authorization")
                .and_then(|a| a.strip_prefix("Bearer "))
                .unwrap_or("");
            let caller_uid = st
                .users_by_email
                .values()
                .find(|u| u.id_tokens.iter().any(|t| t == bearer))
                .map(|u| u.uid.clone());
            let Some(uid) = caller_uid else {
                return (401, vec![], r#"{"error":{"status":"UNAUTHENTICATED"}}"#.to_string());
            };
            // Enforce Firestore rules path prefix
            if doc_path != format!("users/{uid}")
                && !doc_path.starts_with(&format!("users/{uid}/sync/"))
            {
                return (403, vec![], r#"{"error":{"status":"PERMISSION_DENIED"}}"#.to_string());
            }

            if method == "GET" {
                let Some(doc) = st.docs.get(doc_path) else {
                    return (404, vec![], r#"{"error":{"status":"NOT_FOUND"}}"#.to_string());
                };
                let mut fields_json = Map::new();
                for (k, v) in &doc.fields {
                    fields_json.insert(k.clone(), serde_json::json!({"stringValue": v}));
                }
                let out = serde_json::json!({
                    "name": format!("projects/test-project/databases/(default)/documents/{doc_path}"),
                    "fields": fields_json,
                    "updateTime": doc.update_time,
                });
                return (200, vec![], out.to_string());
            }

            if method == "PATCH" {
                if st.fail_next_patch_precondition {
                    st.fail_next_patch_precondition = false;
                    return (
                        400,
                        vec![],
                        r#"{"error":{"status":"FAILED_PRECONDITION","message":"stored version mismatch"}}"#.to_string(),
                    );
                }
                let q_pairs: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes())
                    .map(|(k, v)| (k.into_owned(), v.into_owned()))
                    .collect();
                if q_pairs.get("currentDocument.exists").map(String::as_str) == Some("false") {
                    if st.docs.contains_key(doc_path) {
                        return (
                            409,
                            vec![],
                            r#"{"error":{"status":"ALREADY_EXISTS"}}"#.to_string(),
                        );
                    }
                } else if let Some(expected_time) = q_pairs.get("currentDocument.updateTime") {
                    let Some(existing) = st.docs.get(doc_path) else {
                        return (404, vec![], r#"{"error":{"status":"NOT_FOUND"}}"#.to_string());
                    };
                    if &existing.update_time != expected_time {
                        return (
                            400,
                            vec![],
                            r#"{"error":{"status":"FAILED_PRECONDITION"}}"#.to_string(),
                        );
                    }
                } else {
                    return (
                        400,
                        vec![],
                        r#"{"error":{"status":"INVALID_ARGUMENT"}}"#.to_string(),
                    );
                }

                let Ok(v) = serde_json::from_str::<Value>(body_str) else {
                    return (400, vec![], r#"{"error":{"status":"INVALID_ARGUMENT"}}"#.to_string());
                };
                let mut fields = BTreeMap::new();
                if let Some(map) = v.get("fields").and_then(|f| f.as_object()) {
                    for (k, val) in map {
                        if let Some(sv) = val.get("stringValue").and_then(|x| x.as_str()) {
                            fields.insert(k.clone(), sv.to_string());
                        }
                    }
                }
                if doc_path == format!("users/{uid}") && st.fail_next_vault_put {
                    st.fail_next_vault_put = false;
                    return (
                        500,
                        vec![],
                        r#"{"error":{"status":"INTERNAL"}}"#.to_string(),
                    );
                }
                st.next_seq += 1;
                let update_time = format!("2026-11-30T15:00:{:02}.{:06}Z", st.next_seq % 60, st.next_seq);
                st.docs.insert(
                    doc_path.to_string(),
                    MockDoc {
                        fields,
                        update_time: update_time.clone(),
                    },
                );
                let out = serde_json::json!({
                    "name": format!("projects/test-project/databases/(default)/documents/{doc_path}"),
                    "updateTime": update_time,
                });
                return (200, vec![], out.to_string());
            }

            if method == "DELETE" {
                if st.docs.remove(doc_path).is_none() {
                    return (404, vec![], r#"{"error":{"status":"NOT_FOUND"}}"#.to_string());
                }
                return (200, vec![], "{}".to_string());
            }
        }

        let _ = url_decode("");
        (404, vec![], r#"{"error":{"status":"NOT_FOUND"}}"#.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mock::MockFirebaseServer;

    #[test]
    fn firebase_client_validates_document_paths() {
        let ok = |path: &str| FirebaseClient::safe_document_path(path).unwrap();
        let refused = |path: &str| {
            let err = FirebaseClient::safe_document_path(path).unwrap_err();
            assert_eq!(err.message, "Invalid account document path.", "{path:?}");
        };
        assert_eq!(ok("users/uid123/sync/profile"), "users/uid123/sync/profile");
        assert_eq!(ok("users/a%2Bb/sync/profile"), "users/a%2Bb/sync/profile");
        assert_eq!(ok("users/a%2bb"), "users/a%2Bb");
        assert_eq!(ok("users/%C3%A9"), "users/%C3%A9");
        refused("users/../other/sync/profile");
        refused("users/uid?key=evil");
        refused("users/uid#frag");
        // Percent-encoded traversal, delimiter injection, whitespace/CRLF, double-encoding, and malformed %XX must be rejected
        refused("users/%2e%2e/other/doc");
        refused("users/%2E%2E/other/doc");
        refused("users/a%2fb");
        refused("users/a%5cb");
        refused("users/a%3fb");
        refused("users/a%23b");
        refused("users/a%20b");
        refused("users/a%0d%0ab");
        refused("users/a\r\nb");
        refused("users/%252e%252e/doc");
        refused("users/%ZZ/doc");
        refused("users/%2");
        refused("users/%FF");
        refused("users/./doc");
        refused("users/%2e/doc");
        refused("users//doc");
        refused("/users/doc");
        refused("users/doc/");
        refused("users\\doc");
        refused("");
        refused("   ");
        refused(&format!("users/{}", "a".repeat(1024)));
    }

    #[test]
    fn firebase_project_is_configured() {
        assert!(FirebaseProject::is_configured());
        assert_eq!(FirebaseProject::PROJECT_ID, "holm-accounts");
    }

    #[test]
    fn error_code_extraction_and_messages_match_csharp() {
        assert_eq!(
            extract_error_code(
                Some(&serde_json::json!({"error": {"message": "WEAK_PASSWORD : Password should be at least 6 characters"}})),
                StatusCode::BAD_REQUEST
            ),
            "WEAK_PASSWORD"
        );
        assert_eq!(
            extract_error_code(
                Some(&serde_json::json!({"error": {"status": "FAILED_PRECONDITION", "message": "stored version mismatch"}})),
                StatusCode::BAD_REQUEST
            ),
            "FAILED_PRECONDITION"
        );
        assert_eq!(
            extract_error_code(None, StatusCode::NOT_FOUND),
            "NOT_FOUND"
        );
        assert_eq!(
            extract_error_code(None, StatusCode::INTERNAL_SERVER_ERROR),
            "500"
        );

        assert_eq!(
            describe_error(Some("EMAIL_EXISTS")),
            "There is already a Holm account with this email. Sign in instead."
        );
        assert!(AccountError::new("", Some("INVALID_LOGIN_CREDENTIALS".into())).is_wrong_login());
        assert!(AccountError::new("", Some("EMAIL_NOT_FOUND".into())).is_wrong_login());
        assert!(AccountError::new("", Some("INVALID_PASSWORD".into())).is_wrong_login());
        assert!(!AccountError::new("", Some("EMAIL_EXISTS".into())).is_wrong_login());

        assert!(AccountError::new("", Some("TOKEN_EXPIRED".into())).is_auth_fatal());
        assert!(AccountError::new("", Some("INVALID_REFRESH_TOKEN".into())).is_auth_fatal());
        assert!(AccountError::new("", Some("USER_NOT_FOUND".into())).is_auth_fatal());
        assert!(AccountError::new("", Some("USER_DISABLED".into())).is_auth_fatal());
    }

    #[tokio::test]
    async fn production_client_blocks_loopback_and_redirects_are_not_followed() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::net::TcpListener;

        let server = MockFirebaseServer::start().await;

        // Production client builds cleanly with default Google endpoints
        let prod = FirebaseClient::new(FirebaseProject::API_KEY, FirebaseProject::PROJECT_ID).unwrap();
        drop(prod);

        // Production client rejects loopback HTTP endpoints up front
        let http_err = FirebaseClient::with_endpoints_for_tests(
            "k",
            "p",
            server.endpoints(),
            false,
        )
        .err()
        .expect("http loopback must be rejected when allow_loopback=false");
        assert!(http_err.code.is_none());
        assert!(server.state.lock().unwrap().requests.is_empty());

        // Production client rejects HTTPS IP-literal loopback without touching a real TcpListener
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicUsize::new(0));
        let accepted_task = Arc::clone(&accepted);
        let accept_handle = tokio::spawn(async move {
            while let Ok((_stream, _)) = listener.accept().await {
                accepted_task.fetch_add(1, Ordering::SeqCst);
            }
        });

        let https_loopback = FirebaseEndpoints {
            auth_base_url: format!("https://127.0.0.1:{port}/v1"),
            token_url: format!("https://127.0.0.1:{port}/v1/token"),
            firestore_base_url: format!("https://127.0.0.1:{port}/v1"),
        };
        assert!(
            FirebaseClient::with_endpoints_for_tests("k", "p", https_loopback.clone(), false)
                .is_err()
        );
        tokio::task::yield_now().await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(accepted.load(Ordering::SeqCst), 0);
        accept_handle.abort();

        // Loopback test mocks remain allowed when allow_loopback = true
        assert!(FirebaseClient::with_endpoints_for_tests("k", "p", https_loopback, true).is_ok());
        assert!(
            FirebaseClient::with_endpoints_for_tests("k", "p", server.endpoints(), true).is_ok()
        );

        // Every endpoint field (auth, token, firestore) rejects SSRF IP literals when allow_loopback = false
        let defaults = FirebaseEndpoints::default();
        for unsafe_base in [
            "https://127.0.0.1:443/v1",
            "https://[::1]:443/v1",
            "https://169.254.169.254/v1",
            "https://10.0.0.1/v1",
            "https://[::ffff:127.0.0.1]/v1",
            "https://localhost/v1",
        ] {
            let mut ep_auth = defaults.clone();
            ep_auth.auth_base_url = unsafe_base.to_string();
            assert!(
                FirebaseClient::with_endpoints_for_tests("k", "p", ep_auth, false).is_err(),
                "expected auth_base_url {unsafe_base} to be rejected"
            );

            let mut ep_token = defaults.clone();
            ep_token.token_url = format!("{unsafe_base}/token");
            assert!(
                FirebaseClient::with_endpoints_for_tests("k", "p", ep_token, false).is_err(),
                "expected token_url {unsafe_base}/token to be rejected"
            );

            let mut ep_fs = defaults.clone();
            ep_fs.firestore_base_url = unsafe_base.to_string();
            assert!(
                FirebaseClient::with_endpoints_for_tests("k", "p", ep_fs, false).is_err(),
                "expected firestore_base_url {unsafe_base} to be rejected"
            );
        }

        // Metadata / RFC1918 remain rejected even when allow_loopback = true
        for non_loopback_private in ["https://169.254.169.254/v1", "https://10.0.0.1/v1"] {
            let mut ep = defaults.clone();
            ep.firestore_base_url = non_loopback_private.to_string();
            assert!(FirebaseClient::with_endpoints_for_tests("k", "p", ep, true).is_err());
        }

        // Redirects are not followed (Policy::none)
        server.state.lock().unwrap().force_redirect = Some(format!("{}/evil", server.base_url));
        let client = server.client();
        let redir_err = client.sign_in("a@b.com", "secret").await.unwrap_err();
        assert_eq!(redir_err.code.as_deref(), Some("302"));
        assert_eq!(server.state.lock().unwrap().requests.len(), 1);
    }

    #[tokio::test]
    async fn auth_signup_signin_refresh_and_delete_roundtrip() {
        let server = MockFirebaseServer::start().await;
        let client = server.client();

        server.state.lock().unwrap().force_non_numeric_expires = true;
        let s1 = client.sign_up("lena@example.com", "secret123").await.unwrap();
        assert_eq!(s1.email, "lena@example.com");
        assert!(s1.expires_at > Timestamp::now());

        // Duplicate signup -> EMAIL_EXISTS
        let dup = client.sign_up("lena@example.com", "secret123").await.unwrap_err();
        assert_eq!(dup.code.as_deref(), Some("EMAIL_EXISTS"));

        // Wrong password
        let bad = client.sign_in("lena@example.com", "wrong").await.unwrap_err();
        assert!(bad.is_wrong_login());

        // Sign in
        let s2 = client.sign_in("lena@example.com", "secret123").await.unwrap();
        assert_eq!(s2.uid, s1.uid);

        // Refresh (verifies application/x-www-form-urlencoded body)
        server.state.lock().unwrap().rotate_refresh_on_refresh = true;
        let s3 = client.refresh("lena@example.com", &s2.refresh_token).await.unwrap();
        assert_eq!(s3.uid, s1.uid);
        assert_ne!(s3.refresh_token, s2.refresh_token);

        let refresh_req = server
            .state
            .lock()
            .unwrap()
            .requests
            .iter()
            .rfind(|r| r.target.starts_with("/v1/token"))
            .cloned()
            .unwrap();
        assert_eq!(
            refresh_req.content_type.as_deref(),
            Some("application/x-www-form-urlencoded")
        );
        assert!(refresh_req.body.contains("grant_type=refresh_token"));
        assert!(refresh_req.body.contains(&format!("refresh_token={}", s2.refresh_token)));

        // Delete account
        client.delete_account(&s3.id_token).await.unwrap();
        let gone = client.sign_in("lena@example.com", "secret123").await.unwrap_err();
        assert!(gone.is_wrong_login());
    }

    #[tokio::test]
    async fn firestore_get_patch_optimistic_concurrency_and_delete() {
        let server = MockFirebaseServer::start().await;
        let client = server.client();
        let sess = client.sign_up("lena@example.com", "secret123").await.unwrap();
        let path = format!("users/{}/sync/settings", sess.uid);

        // Missing -> None
        assert!(client.get_doc(&path, &sess.id_token).await.unwrap().is_none());

        // Create with update_time = None -> ?currentDocument.exists=false
        let mut fields = BTreeMap::new();
        fields.insert("data".to_string(), "v1.abc".to_string());
        assert!(client.put_doc(&path, &fields, None, &sess.id_token).await.unwrap());

        let create_req = server
            .state
            .lock()
            .unwrap()
            .requests
            .last()
            .cloned()
            .unwrap();
        assert!(create_req.target.ends_with("?currentDocument.exists=false"));
        assert!(!create_req.target.contains("updateMask"));
        assert!(!create_req.target.contains(":commit"));

        // Second create with None -> ALREADY_EXISTS -> Ok(false)
        assert!(!client.put_doc(&path, &fields, None, &sess.id_token).await.unwrap());

        // Read & update with matching updateTime
        let doc = client.get_doc(&path, &sess.id_token).await.unwrap().unwrap();
        assert_eq!(doc.fields.get("data").map(String::as_str), Some("v1.abc"));
        fields.insert("data".to_string(), "v1.def".to_string());
        assert!(
            client
                .put_doc(&path, &fields, Some(&doc.update_time), &sess.id_token)
                .await
                .unwrap()
        );

        // Stale updateTime -> FAILED_PRECONDITION -> Ok(false)
        assert!(
            !client
                .put_doc(&path, &fields, Some(&doc.update_time), &sess.id_token)
                .await
                .unwrap()
        );

        // Delete existing & missing -> Ok(())
        client.delete_doc(&path, &sess.id_token).await.unwrap();
        client.delete_doc(&path, &sess.id_token).await.unwrap();

        // Update deleted doc with old updateTime -> NOT_FOUND -> Ok(false)
        assert!(
            !client
                .put_doc(&path, &fields, Some(&doc.update_time), &sess.id_token)
                .await
                .unwrap()
        );
    }
}
