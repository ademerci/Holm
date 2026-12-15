use std::sync::Arc;
use std::time::Duration;

use holm_core::security::SafeDnsResolver;
use holm_core::settings::AppSettings;
use reqwest::redirect;
use serde_json::Value;
use thiserror::Error;
use url::Url;

use crate::url::ChatGif;

/// A single GIF search/trending result validated for chat display and sending.
#[derive(Debug, Clone, PartialEq)]
pub struct GifResult {
    pub preview: String,
    pub url: String,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Error)]
pub enum GifSearchError {
    #[error("GIPHY didn't accept the key")]
    InvalidKey,
    #[error("GIPHY answered {0}")]
    HttpStatus(u16),
    #[error("GIPHY took too long")]
    Timeout,
    /// Fixed text: reqwest errors carry the request URL, which holds the `api_key`.
    #[error("GIPHY can't be reached")]
    Network,
}

/// Hardened GIPHY search client (`trending` / `search`).
pub struct GifSearch {
    http: reqwest::Client,
}

impl Default for GifSearch {
    fn default() -> Self {
        Self::new()
    }
}

impl GifSearch {
    pub const TIMEOUT: Duration = Duration::from_secs(12);
    pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

    pub fn new() -> Self {
        holm_core::ensure_rustls_provider();
        let http = reqwest::Client::builder()
            .dns_resolver(Arc::new(SafeDnsResolver::new(false)))
            .redirect(redirect::Policy::none())
            .https_only(true)
            .connect_timeout(Self::CONNECT_TIMEOUT)
            .timeout(Self::TIMEOUT)
            .user_agent("Holm-Chat/1")
            .build()
            .expect("GifSearch reqwest client");
        Self { http }
    }

    #[cfg(test)]
    pub(crate) fn with_test_client(http: reqwest::Client) -> Self {
        Self { http }
    }

    /// Optional compile-time GIPHY key from `HOLM_GIPHY_KEY`, `GIPHY_API_KEY`, or `giphy.key`.
    pub fn built_in_key() -> Option<&'static str> {
        option_env!("HOLM_GIPHY_KEY")
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// Resolves the effective GIPHY API key: `settings.gif_search_key` if non-empty, else `built_in_key()`.
    pub fn key(settings: &AppSettings) -> Option<String> {
        if let Some(ref user_key) = settings.gif_search_key {
            let trimmed = user_key.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        Self::built_in_key().map(str::to_string)
    }

    /// Searches GIPHY (`trending` when `words` is empty/blank, otherwise `search`).
    pub async fn search(
        &self,
        key: &str,
        words: Option<&str>,
    ) -> Result<Vec<GifResult>, GifSearchError> {
        self.search_internal("https://api.giphy.com", key, words)
            .await
    }

    /// Searches GIPHY against a custom base URL (used for local mock-server tests).
    #[cfg(test)]
    pub(crate) async fn search_with_base_url(
        &self,
        base_url: &str,
        key: &str,
        words: Option<&str>,
    ) -> Result<Vec<GifResult>, GifSearchError> {
        self.search_internal(base_url, key, words).await
    }

    async fn search_internal(
        &self,
        base_url: &str,
        key: &str,
        words: Option<&str>,
    ) -> Result<Vec<GifResult>, GifSearchError> {
        let q = words.unwrap_or("").trim();
        let base = base_url.trim_end_matches('/');
        let mut endpoint = if q.is_empty() {
            Url::parse(&format!("{base}/v1/gifs/trending"))
        } else {
            Url::parse(&format!("{base}/v1/gifs/search"))
        }
        .map_err(|_| GifSearchError::Network)?;

        {
            let mut pairs = endpoint.query_pairs_mut();
            pairs.append_pair("api_key", key);
            if !q.is_empty() {
                pairs.append_pair("q", q);
            }
            pairs.append_pair("limit", "24");
            pairs.append_pair("rating", "pg-13");
        }

        let resp = self.http.get(endpoint).send().await.map_err(|err| {
            if err.is_timeout() {
                GifSearchError::Timeout
            } else {
                GifSearchError::Network
            }
        })?;

        let status = resp.status().as_u16();
        if status == 401 || status == 403 {
            return Err(GifSearchError::InvalidKey);
        }
        if !resp.status().is_success() {
            return Err(GifSearchError::HttpStatus(status));
        }

        let body = resp
            .text()
            .await
            .map_err(|_| GifSearchError::Network)?;
        Ok(Self::parse(&body))
    }

    /// Parses a GIPHY JSON payload, keeping only results whose `send` and `preview`
    /// URLs pass [`ChatGif::clean`].
    pub fn parse(json: &str) -> Vec<GifResult> {
        let mut results = Vec::new();
        let Ok(doc) = serde_json::from_str::<Value>(json) else {
            return results;
        };
        let Some(data) = doc.get("data").and_then(|v| v.as_array()) else {
            return results;
        };

        for item in data {
            let Some(images) = item.get("images") else {
                continue;
            };
            let send = image_url(images, "fixed_height").or_else(|| image_url(images, "downsized"));
            let preview = image_url(images, "fixed_height_small").or(send);
            let (Some(clean), Some(small)) = (ChatGif::clean(send), ChatGif::clean(preview)) else {
                continue;
            };
            let w = image_number(images, "fixed_height_small", "width");
            let h = image_number(images, "fixed_height_small", "height");
            results.push(GifResult {
                preview: small,
                url: clean,
                width: if w.is_finite() && w > 0.0 { w } else { 100.0 },
                height: if h.is_finite() && h > 0.0 { h } else { 100.0 },
            });
        }

        results
    }
}

fn image_url<'a>(images: &'a Value, name: &str) -> Option<&'a str> {
    images.get(name)?.get("url")?.as_str()
}

fn image_number(images: &Value, name: &str, field: &str) -> f64 {
    let Some(value) = images.get(name).and_then(|img| img.get(field)) else {
        return 0.0;
    };
    if let Some(n) = value.as_f64() {
        return n;
    }
    if let Some(s) = value.as_str() {
        return s.parse::<f64>().unwrap_or(0.0);
    }
    0.0
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use holm_core::settings::AppSettings;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::{GifSearch, GifSearchError};

    async fn spawn_search_server(
        status_line: &'static str,
        body: &'static str,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let paths = Arc::new(Mutex::new(Vec::new()));
        let paths_bg = Arc::clone(&paths);

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let paths = Arc::clone(&paths_bg);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if let Some(target) = req.lines().next().and_then(|l| l.split_whitespace().nth(1))
                    {
                        paths.lock().unwrap().push(target.to_string());
                    }
                    let resp = format!(
                        "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });

        (format!("http://127.0.0.1:{}", addr.port()), paths)
    }

    #[test]
    fn key_prefers_trimmed_user_setting() {
        let mut settings = AppSettings {
            gif_search_key: Some("  user-secret-key  ".to_string()),
            ..Default::default()
        };
        assert_eq!(GifSearch::key(&settings).as_deref(), Some("user-secret-key"));

        settings.gif_search_key = Some("   ".to_string());
        assert_eq!(
            GifSearch::key(&settings).as_deref(),
            GifSearch::built_in_key()
        );
    }

    #[test]
    fn parse_filters_untrusted_hosts_and_applies_dimension_fallbacks() {
        let payload = r#"{
            "data": [
                {
                    "images": {
                        "fixed_height": { "url": "https://media.giphy.com/media/abc/200.gif" },
                        "fixed_height_small": { "url": "https://media1.giphy.com/media/abc/100.gif", "width": "180", "height": 90 }
                    }
                },
                {
                    "images": {
                        "downsized": { "url": "https://media2.giphy.com/media/def/down.gif" }
                    }
                },
                {
                    "images": {
                        "fixed_height": { "url": "https://evil.example.com/bad.gif" },
                        "fixed_height_small": { "url": "https://media.giphy.com/media/bad/100.gif" }
                    }
                }
            ]
        }"#;

        let parsed = GifSearch::parse(payload);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].url, "https://media.giphy.com/media/abc/200.gif");
        assert_eq!(
            parsed[0].preview,
            "https://media1.giphy.com/media/abc/100.gif"
        );
        assert_eq!(parsed[0].width, 180.0);
        assert_eq!(parsed[0].height, 90.0);

        // Fallback preview == send, fallback dimensions == 100x100
        assert_eq!(parsed[1].url, "https://media2.giphy.com/media/def/down.gif");
        assert_eq!(
            parsed[1].preview,
            "https://media2.giphy.com/media/def/down.gif"
        );
        assert_eq!(parsed[1].width, 100.0);
        assert_eq!(parsed[1].height, 100.0);

        assert!(GifSearch::parse("not json").is_empty());
    }

    #[test]
    fn parse_falls_back_to_100_on_non_finite_or_non_positive_dimensions() {
        let payload = r#"{
            "data": [
                {
                    "images": {
                        "fixed_height": { "url": "https://media.giphy.com/media/naninf/200.gif" },
                        "fixed_height_small": {
                            "url": "https://media1.giphy.com/media/naninf/100.gif",
                            "width": "Infinity",
                            "height": "NaN"
                        }
                    }
                },
                {
                    "images": {
                        "fixed_height": { "url": "https://media.giphy.com/media/neg/200.gif" },
                        "fixed_height_small": {
                            "url": "https://media1.giphy.com/media/neg/100.gif",
                            "width": "-Infinity",
                            "height": -12.0
                        }
                    }
                }
            ]
        }"#;

        let parsed = GifSearch::parse(payload);
        assert_eq!(parsed.len(), 2);
        for item in parsed {
            assert!(item.width.is_finite());
            assert!(item.height.is_finite());
            assert_eq!(item.width, 100.0);
            assert_eq!(item.height, 100.0);
        }
    }

    #[tokio::test]
    async fn search_hits_trending_and_search_endpoints_and_maps_401_403() {
        let ok_json = r#"{"data":[{"images":{"fixed_height":{"url":"https://media.giphy.com/media/ok/giphy.gif"}}}]}"#;
        let (base, paths) = spawn_search_server("HTTP/1.1 200 OK", ok_json).await;
        holm_core::ensure_rustls_provider();
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let searcher = GifSearch::with_test_client(client.clone());

        let trending = searcher
            .search_with_base_url(&base, "k+1", Some("   "))
            .await
            .unwrap();
        assert_eq!(trending.len(), 1);

        let query = searcher
            .search_with_base_url(&base, "k+1", Some("happy cat"))
            .await
            .unwrap();
        assert_eq!(query.len(), 1);

        let recorded = paths.lock().unwrap().clone();
        assert_eq!(recorded.len(), 2);
        assert!(recorded[0].starts_with("/v1/gifs/trending?"));
        assert!(recorded[0].contains("api_key=k%2B1"));
        assert!(recorded[0].contains("limit=24&rating=pg-13"));
        assert!(recorded[1].starts_with("/v1/gifs/search?"));
        assert!(recorded[1].contains("q=happy+cat") || recorded[1].contains("q=happy%20cat"));

        let (unauth_base, _) = spawn_search_server("HTTP/1.1 401 Unauthorized", "{}").await;
        assert!(matches!(
            searcher
                .search_with_base_url(&unauth_base, "bad", None)
                .await,
            Err(GifSearchError::InvalidKey)
        ));

        let (forbid_base, _) = spawn_search_server("HTTP/1.1 403 Forbidden", "{}").await;
        assert!(matches!(
            searcher
                .search_with_base_url(&forbid_base, "bad", Some("cats"))
                .await,
            Err(GifSearchError::InvalidKey)
        ));

        let (err_base, _) = spawn_search_server("HTTP/1.1 502 Bad Gateway", "{}").await;
        assert!(matches!(
            searcher.search_with_base_url(&err_base, "ok", None).await,
            Err(GifSearchError::HttpStatus(502))
        ));
    }
}
