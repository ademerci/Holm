//! Download names and sizes (`notifications.md` D2, D3, NTF-012).

const ENDINGS: [&str; 5] = [
    ".crdownload",
    ".part",
    ".partial",
    ".opdownload",
    ".download",
];

/// The last part of a path, `/` or `\` separated.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The path without its temporary ending, if it has one (any case).
pub fn temp_stem(path: &str) -> Option<&str> {
    let name = file_name(path);
    let lower = name.to_lowercase();
    ENDINGS
        .iter()
        .find(|e| lower.ends_with(*e) && lower.len() > e.len())
        .map(|e| &path[..path.len() - e.len()])
}

/// D2: the shown name of a download whose temporary name is `path`.
pub fn shown_name(path: &str) -> String {
    let stem = file_name(temp_stem(path).unwrap_or(path));
    let placeholder = !stem.contains('.')
        && stem
            .rsplit(' ')
            .next()
            .is_some_and(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()));
    if placeholder {
        "Downloading…".into()
    } else {
        stem.into()
    }
}

/// `v` rounded to at most `places` decimals, trailing zeros dropped, with `dec` as the decimal sign.
pub fn number(v: f64, places: usize, dec: char) -> String {
    let s = format!("{v:.places$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    s.replace('.', &dec.to_string())
}

/// D3 sizes: base 1024, B without decimals, KB and MB with up to one, GB with up to two.
pub fn size_text(bytes: u64, dec: char) -> String {
    let b = bytes as f64;
    const K: f64 = 1024.0;
    // Round first, so 1023.96 KB becomes "1 MB" and not "1024 KB".
    if bytes < 1024 {
        format!("{bytes} B")
    } else if (b / K * 10.0).round() / 10.0 < K {
        format!("{} KB", number(b / K, 1, dec))
    } else if (b / K / K * 10.0).round() / 10.0 < K {
        format!("{} MB", number(b / K / K, 1, dec))
    } else {
        format!("{} GB", number(b / K / K / K, 2, dec))
    }
}

/// D3: "<size> · <speed>/s", the speed left out below 1024 B/s, empty without a size.
pub fn info(size: Option<u64>, speed: f64, dec: char) -> String {
    match size {
        None => String::new(),
        Some(s) if speed >= 1024.0 => {
            format!(
                "{} · {}/s",
                size_text(s, dec),
                size_text(speed.round() as u64, dec)
            )
        }
        Some(s) => size_text(s, dec),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(
            temp_stem("C:\\D\\video.mp4.crdownload"),
            Some("C:\\D\\video.mp4")
        );
        assert_eq!(temp_stem("/d/a.PART"), Some("/d/a"));
        assert_eq!(temp_stem("/d/a.pdf"), None);
        assert_eq!(shown_name("/d/video.mp4.crdownload"), "video.mp4");
        assert_eq!(
            shown_name("/d/Unconfirmed 123456.crdownload"),
            "Downloading…"
        );
        assert_eq!(
            shown_name("/d/Nicht bestätigt 987.crdownload"),
            "Downloading…"
        );
        assert_eq!(shown_name("/d/report 2024.pdf.part"), "report 2024.pdf");
    }

    #[test]
    fn sizes() {
        assert_eq!(size_text(512, '.'), "512 B");
        assert_eq!(size_text(2048, '.'), "2 KB");
        assert_eq!(size_text(13_002_342, '.'), "12.4 MB");
        assert_eq!(size_text(13_002_342, ','), "12,4 MB");
        assert_eq!(
            size_text(3 * 1024 * 1024 * 1024 + 300 * 1024 * 1024, '.'),
            "3.29 GB"
        );
        assert_eq!(size_text(1024 * 1024 - 10, '.'), "1 MB");
        assert_eq!(
            info(Some(13_002_342), 3.0 * 1048576.0, '.'),
            "12.4 MB · 3 MB/s"
        );
        assert_eq!(info(Some(13_002_342), 1000.0, '.'), "12.4 MB");
        assert_eq!(info(None, 5000.0, '.'), "");
    }
}
