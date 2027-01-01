//! Music rules of steps M.1 (player values) and M.3 (cover address).

use std::path::PathBuf;

/// Cover limit of M.3.
pub const COVER_MAX: usize = 8 * 1024 * 1024;

/// Display name of a player (M.1): `Identity`, else the bus name part after the prefix up to the next `.`, first letter
/// upper case.
pub fn player_name(identity: Option<&str>, bus_name: &str) -> String {
    if let Some(i) = identity.filter(|i| !i.trim().is_empty()) {
        return i.to_string();
    }
    let rest = bus_name
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(bus_name);
    let part = rest.split('.').next().unwrap_or("");
    let mut c = part.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Artists (M.1): a list joined with ", ", empty ones left out.
pub fn artists(list: &[&str]) -> String {
    list.iter()
        .filter(|a| !a.trim().is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

/// A rate of 0 or less counts as 1 (M.1).
pub fn rate(r: f64) -> f64 {
    if r > 0.0 { r } else { 1.0 }
}

/// `CanControl` missing means yes; every other `Can…` missing means no (M.1).
pub fn can(name: &str, value: Option<bool>) -> bool {
    value.unwrap_or(name == "CanControl")
}

/// `can_seek` = `CanSeek` and a track id starting with `/` (M.1).
pub fn can_seek(can_seek: Option<bool>, track_id: Option<&str>) -> bool {
    can("CanSeek", can_seek) && track_id.is_some_and(|t| t.starts_with('/'))
}

#[derive(Debug, PartialEq, Eq)]
pub enum CoverAddress {
    /// A local file, read on a job with `O_NOFOLLOW | O_NONBLOCK`, regular, at most 8 MiB.
    File(PathBuf),
    /// Decoded `data:` bytes.
    Data(Vec<u8>),
    /// Reported with the player; the core fetches it.
    Https(String),
    /// No cover.
    None,
}

/// Reads `mpris:artUrl` by M.3.
pub fn cover_address(url: &str) -> CoverAddress {
    if let Some(rest) = url.strip_prefix("file://") {
        // "without host": the path must start right after the two slashes.
        if !rest.starts_with('/') {
            return CoverAddress::None;
        }
        return match percent_decode(rest) {
            Some(p) if !p.contains(&0) => match String::from_utf8(p) {
                Ok(s) => CoverAddress::File(PathBuf::from(s)),
                Err(_) => CoverAddress::None,
            },
            _ => CoverAddress::None,
        };
    }
    if let Some(rest) = url.strip_prefix("data:") {
        let Some((head, body)) = rest.split_once(',') else {
            return CoverAddress::None;
        };
        if !head.ends_with(";base64") {
            return CoverAddress::None;
        }
        // Checked from the length before decoding.
        if body.len() / 4 * 3 > COVER_MAX + 2 {
            return CoverAddress::None;
        }
        return match holm_base::base64::decode(body) {
            Some(b) if b.len() <= COVER_MAX => CoverAddress::Data(b),
            _ => CoverAddress::None,
        };
    }
    if url.starts_with("https://") {
        return CoverAddress::Https(url.to_string());
    }
    CoverAddress::None
}

/// `%XX` decoding of a `file://` path; a broken escape is none.
pub fn percent_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_choice_values() {
        assert_eq!(
            player_name(None, "org.mpris.MediaPlayer2.firefox.instance_1_23"),
            "Firefox"
        );
        assert_eq!(
            player_name(Some("Spotify"), "org.mpris.MediaPlayer2.spotify"),
            "Spotify"
        );
        assert_eq!(artists(&["A", "", "B"]), "A, B");
        assert_eq!(rate(0.0), 1.0);
        assert_eq!(rate(-2.0), 1.0);
        assert!(can("CanControl", None) && !can("CanRaise", None));
        assert!(can_seek(Some(true), Some("/track/1")) && !can_seek(Some(true), Some("x")));
    }

    #[test]
    fn unsafe_addresses_and_percent() {
        assert_eq!(
            cover_address("file:///home/u/My%20Cover.png"),
            CoverAddress::File("/home/u/My Cover.png".into())
        );
        assert_eq!(cover_address("file://host/etc/passwd"), CoverAddress::None);
        assert_eq!(cover_address("file:///a%00b"), CoverAddress::None);
        assert_eq!(cover_address("file:///a%zz"), CoverAddress::None);
        assert_eq!(cover_address("http://x/a.png"), CoverAddress::None);
        assert_eq!(cover_address("ftp://x/a.png"), CoverAddress::None);
        assert_eq!(
            cover_address("https://x/a.png"),
            CoverAddress::Https("https://x/a.png".into())
        );
        assert_eq!(
            cover_address("data:image/png;base64,AAEC"),
            CoverAddress::Data(vec![0, 1, 2])
        );
        assert_eq!(cover_address("data:image/png,AAEC"), CoverAddress::None);
    }

    #[test]
    fn twelve_mib_data_refused() {
        let body = "A".repeat(12 * 1024 * 1024 / 3 * 4);
        assert_eq!(
            cover_address(&format!("data:image/png;base64,{body}")),
            CoverAddress::None
        );
    }
}
