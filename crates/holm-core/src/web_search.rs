use serde::{Deserialize, Serialize};

/// One web search engine available in the open notch search tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchEngine {
    pub id: &'static str,
    pub name: &'static str,
    pub address: &'static str,
}

/// The search tool in the open notch: what you type goes to the search engine you picked,
/// in your browser. Only the words you search for leave this PC, and only when you press Enter.
pub struct WebSearch;

impl WebSearch {
    pub const ENGINES: &'static [SearchEngine] = &[
        SearchEngine {
            id: "google",
            name: "Google",
            address: "https://www.google.com/search?q=",
        },
        SearchEngine {
            id: "duckduckgo",
            name: "DuckDuckGo",
            address: "https://duckduckgo.com/?q=",
        },
        SearchEngine {
            id: "bing",
            name: "Bing",
            address: "https://www.bing.com/search?q=",
        },
        SearchEngine {
            id: "ecosia",
            name: "Ecosia",
            address: "https://www.ecosia.org/search?q=",
        },
        SearchEngine {
            id: "brave",
            name: "Brave",
            address: "https://search.brave.com/search?q=",
        },
    ];

    /// Returns the engine with `id`, or Google for an unknown or missing id.
    pub fn find(id: Option<&str>) -> &'static SearchEngine {
        if let Some(id) = id
            && let Some(engine) = Self::ENGINES.iter().find(|e| e.id == id)
        {
            return engine;
        }
        &Self::ENGINES[0]
    }

    /// Returns the results page URL, or `None` when nothing was typed.
    pub fn url(engine_id: Option<&str>, query: Option<&str>) -> Option<String> {
        let words = query.unwrap_or("").trim();
        if words.is_empty() {
            return None;
        }
        let engine = Self::find(engine_id);
        let mut out = String::with_capacity(engine.address.len() + words.len() * 3);
        out.push_str(engine.address);
        push_uri_escaped(&mut out, words);
        Some(out)
    }
}

/// Percent-encodes UTF-8 bytes matching .NET `Uri.EscapeDataString` (RFC 3986 unreserved
/// characters `A-Z a-z 0-9 - . _ ~` stay literal; spaces become `%20`).
pub(crate) fn uri_escape_data_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    push_uri_escaped(&mut out, input);
    out
}

pub(crate) fn push_uri_escaped(out: &mut String, input: &str) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_the_words_for_the_engine() {
        assert_eq!(
            WebSearch::url(Some("duckduckgo"), Some("  Konjunktur & Zinsen? ")).as_deref(),
            Some("https://duckduckgo.com/?q=Konjunktur%20%26%20Zinsen%3F")
        );
        assert_eq!(
            WebSearch::url(Some("google"), Some("Köln+#")).as_deref(),
            Some("https://www.google.com/search?q=K%C3%B6ln%2B%23")
        );
    }

    #[test]
    fn unknown_engine_falls_back_to_google() {
        let url = WebSearch::url(Some("altavista"), Some("x")).unwrap();
        assert!(url.starts_with("https://www.google.com/search?q="));
        assert_eq!(WebSearch::find(None).id, "google");
    }

    #[test]
    fn nothing_typed_searches_nothing() {
        for query in [None, Some(""), Some("   ")] {
            assert_eq!(WebSearch::url(Some("bing"), query), None);
        }
    }

    #[test]
    fn all_five_engines_resolve_by_id() {
        assert_eq!(WebSearch::ENGINES.len(), 5);
        for id in ["google", "duckduckgo", "bing", "ecosia", "brave"] {
            assert_eq!(WebSearch::find(Some(id)).id, id);
        }
    }
}
