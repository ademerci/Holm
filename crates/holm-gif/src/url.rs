use url::{Host, Url};

fn has_authority_at_sign(raw: &str) -> bool {
    let Some(colon) = raw.find(':') else {
        return false;
    };
    let rest = raw[colon + 1..].trim_start_matches(['/', '\\']);
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or("");
    authority.contains('@')
}

/// GIF URL validation and GIPHY page-to-CDN rewriting for chat messages.
pub struct ChatGif;

impl ChatGif {
    /// Maximum allowed GIF URL length in characters (UTF-16 code units / chars).
    pub const MAX_URL: usize = 600;

    const TRUSTED_HOSTS: &'static [&'static str] = &[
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

    /// True if `host` (ignoring trailing dots and ASCII case) is an allowlisted GIPHY or Tenor CDN host.
    pub fn is_trusted_host(host: &str) -> bool {
        let normalized = host.trim_end_matches('.');
        !normalized.is_empty()
            && Self::TRUSTED_HOSTS
                .iter()
                .any(|trusted| trusted.eq_ignore_ascii_case(normalized))
    }

    /// Validates and normalizes a GIF URL for wire transmission and caching:
    /// HTTPS only, trusted CDN host, default port (443/omitted), no userinfo,
    /// no IP literal, no control/whitespace characters, at most 600 chars.
    pub fn clean(url: Option<&str>) -> Option<String> {
        let text = url?.trim();
        if text.is_empty()
            || text.encode_utf16().count() > Self::MAX_URL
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
        let Some(Host::Domain(domain)) = uri.host() else {
            return None;
        };
        if !Self::is_trusted_host(domain) {
            return None;
        }

        Some(uri.into())
    }

    /// Validates user-entered or pasted GIF text, rewriting `giphy.com/gifs/...-<id>`
    /// links to `https://media.giphy.com/media/<id>/giphy.gif`.
    pub fn from_typed(text: Option<&str>) -> Option<String> {
        let trimmed = text?.trim();
        if trimmed.is_empty()
            || trimmed.encode_utf16().count() > Self::MAX_URL
            || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return None;
        }

        let uri = Url::parse(trimmed).ok()?;
        if uri.scheme() != "https" || uri.port().is_some() {
            return None;
        }
        if !uri.username().is_empty() || uri.password().is_some() || has_authority_at_sign(trimmed)
        {
            return None;
        }
        let Some(Host::Domain(domain)) = uri.host() else {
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
                return Self::clean(Some(&rewritten));
            }
            return None;
        }

        Self::clean(Some(trimmed))
    }
}

#[cfg(test)]
mod tests {
    use super::ChatGif;

    #[test]
    fn clean_accepts_all_eleven_trusted_hosts_and_normalizes() {
        let hosts = [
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
        for host in hosts {
            let raw = format!("  https://{host}/media/abc/giphy.gif  ");
            assert_eq!(
                ChatGif::clean(Some(&raw)).as_deref(),
                Some(format!("https://{host}/media/abc/giphy.gif").as_str()),
                "host={host}"
            );
        }

        // Case-insensitive host, trailing dot, explicit default port :443
        assert_eq!(
            ChatGif::clean(Some("https://MEDIA.GIPHY.COM.:443/media/123/giphy.gif")).as_deref(),
            Some("https://media.giphy.com./media/123/giphy.gif")
        );
        assert!(ChatGif::is_trusted_host("MEDIA1.TENOR.COM.."));
        assert!(!ChatGif::is_trusted_host(""));
        assert!(!ChatGif::is_trusted_host("evil.giphy.com"));
    }

    #[test]
    fn clean_rejects_unsafe_or_malformed_urls() {
        let long_url = format!("https://media.giphy.com/media/{}/giphy.gif", "a".repeat(600));
        let max_600 = format!(
            "https://media.giphy.com/{}",
            "a".repeat(600 - "https://media.giphy.com/".len())
        );
        assert_eq!(max_600.len(), 600);
        assert!(ChatGif::clean(Some(&max_600)).is_some());

        let over_600 = format!("{max_600}b");
        assert_eq!(over_600.len(), 601);
        assert!(ChatGif::clean(Some(&over_600)).is_none());

        for bad in [
            "",
            "   ",
            "http://media.giphy.com/media/1/giphy.gif",
            "ftp://media.giphy.com/media/1/giphy.gif",
            "https://127.0.0.1/giphy.gif",
            "https://[::1]/giphy.gif",
            "https://169.254.169.254/latest",
            "https://localhost/giphy.gif",
            "https://evil.example.com/giphy.gif",
            "https://media.giphy.com.evil.com/giphy.gif",
            "https://media.giphy.com:8443/media/1/giphy.gif",
            "https://user:pass@media.giphy.com/media/1/giphy.gif",
            "https://user@media.giphy.com/media/1/giphy.gif",
            "https://@media.giphy.com/media/1/giphy.gif",
            "https://:@media.giphy.com/media/1/giphy.gif",
            "https://media.giphy.com/media/1 2/giphy.gif",
            "https://media.giphy.com/media/1\t2/giphy.gif",
            "https://media.giphy.com/media/1\n2/giphy.gif",
            "https://media.giphy.com/media/1\x002/giphy.gif",
            &long_url,
        ] {
            assert!(ChatGif::clean(Some(bad)).is_none(), "should reject {bad:?}");
        }
        assert!(ChatGif::clean(None).is_none());
    }

    #[test]
    fn from_typed_rewrites_giphy_pages_and_enforces_id_bounds() {
        assert_eq!(
            ChatGif::from_typed(Some("https://giphy.com/gifs/happy-dance-abc123XYZ")).as_deref(),
            Some("https://media.giphy.com/media/abc123XYZ/giphy.gif")
        );
        assert_eq!(
            ChatGif::from_typed(Some("https://www.giphy.com/gifs/abcde/")).as_deref(),
            Some("https://media.giphy.com/media/abcde/giphy.gif")
        );
        // 39 chars is valid (< 40)
        let id39 = "a".repeat(39);
        assert_eq!(
            ChatGif::from_typed(Some(&format!("https://giphy.com/gifs/cat-{id39}"))).as_deref(),
            Some(format!("https://media.giphy.com/media/{id39}/giphy.gif").as_str())
        );

        // Bounds: len 4 rejected, len 40 rejected, trailing '-' rejected, non-alnum rejected
        assert!(ChatGif::from_typed(Some("https://giphy.com/gifs/cat-abcd")).is_none());
        let id40 = "a".repeat(40);
        assert!(ChatGif::from_typed(Some(&format!("https://giphy.com/gifs/cat-{id40}"))).is_none());
        assert!(ChatGif::from_typed(Some("https://giphy.com/gifs/cat-")).is_none());
        assert!(ChatGif::from_typed(Some("https://giphy.com/gifs/cat-ab_cd")).is_none());
        assert!(ChatGif::from_typed(Some("https://giphy.com/stickers/cat-abc123")).is_none());

        // Direct CDN link passes through
        assert_eq!(
            ChatGif::from_typed(Some("https://media.tenor.com/x/y.gif")).as_deref(),
            Some("https://media.tenor.com/x/y.gif")
        );
        // Untrusted third party rejected
        assert!(ChatGif::from_typed(Some("https://example.com/a.gif")).is_none());

        // Raw '@' in authority (including empty userinfo) rejected in both clean and from_typed
        for bad_auth in [
            "https://@media.giphy.com/media/1/giphy.gif",
            "https://:@media.giphy.com/media/1/giphy.gif",
            "https://@giphy.com/gifs/slug-abc12",
            "https://:@giphy.com/gifs/slug-abc12",
        ] {
            assert!(ChatGif::clean(Some(bad_auth)).is_none(), "clean {bad_auth}");
            assert!(
                ChatGif::from_typed(Some(bad_auth)).is_none(),
                "from_typed {bad_auth}"
            );
        }

        // '@' in path/query is still permitted on trusted hosts
        assert_eq!(
            ChatGif::clean(Some("https://media.giphy.com/media/@user/giphy.gif")).as_deref(),
            Some("https://media.giphy.com/media/@user/giphy.gif")
        );
    }
}
