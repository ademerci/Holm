//! Web search (`tools-outside.md` E1, TLB-027, OVL-049): the address opened for a typed text.

use holm_base::url::escape;

/// The engines in the order of their pills; an unknown name is Google.
pub const ENGINES: [&str; 5] = ["Google", "DuckDuckGo", "Bing", "Ecosia", "Brave"];

/// Characters (UTF-16 units) of the text that are used.
pub const MAX_UNITS: usize = 500;

fn prefix(engine: &str) -> &'static str {
    match engine {
        "DuckDuckGo" => "https://duckduckgo.com/?q=",
        "Bing" => "https://www.bing.com/search?q=",
        "Ecosia" => "https://www.ecosia.org/search?q=",
        "Brave" => "https://search.brave.com/search?q=",
        _ => "https://www.google.com/search?q=",
    }
}

/// The address for `Search(text)`; `None` for a blank text. The text is trimmed and cut to 500 units, never
/// splitting a pair.
pub fn address(engine: &str, text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let mut units = 0;
    let cut: String = t
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_UNITS
        })
        .collect();
    Some(format!("{}{}", prefix(engine), escape(&cut)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_engine() {
        let want = [
            "https://www.google.com/search?q=a%20b%26c",
            "https://duckduckgo.com/?q=a%20b%26c",
            "https://www.bing.com/search?q=a%20b%26c",
            "https://www.ecosia.org/search?q=a%20b%26c",
            "https://search.brave.com/search?q=a%20b%26c",
        ];
        for (e, w) in ENGINES.iter().zip(want) {
            assert_eq!(address(e, " a b&c ").as_deref(), Some(w));
        }
        assert_eq!(
            address("Yahoo", "x").as_deref(),
            Some("https://www.google.com/search?q=x")
        );
        assert_eq!(address("Google", "  \t"), None);
    }

    #[test]
    fn japanese_cut_at_500() {
        let a = address("Google", &"日".repeat(600)).unwrap();
        assert_eq!(a.matches("%E6%97%A5").count(), 500);
        assert!(a.len() < 8192);
        // A pair is never split: 250 pairs fill 500 units, the 251st is left out.
        let b = address("Google", &format!("x{}", "😀".repeat(300))).unwrap();
        assert_eq!(b.matches("%F0%9F%98%80").count(), 249);
    }
}
