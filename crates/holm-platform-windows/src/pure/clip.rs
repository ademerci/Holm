//! Clipboard (C.12, WIN-025): names of the standard formats, the marks that keep content out, drive letters (C.16).

/// The `CF_` name of a standard format; registered formats are named by `GetClipboardFormatNameW`.
pub fn standard_name(id: u32) -> String {
    let n = match id {
        1 => "CF_TEXT",
        2 => "CF_BITMAP",
        3 => "CF_METAFILEPICT",
        4 => "CF_SYLK",
        5 => "CF_DIF",
        6 => "CF_TIFF",
        7 => "CF_OEMTEXT",
        8 => "CF_DIB",
        9 => "CF_PALETTE",
        10 => "CF_PENDATA",
        11 => "CF_RIFF",
        12 => "CF_WAVE",
        13 => "CF_UNICODETEXT",
        14 => "CF_ENHMETAFILE",
        15 => "CF_HDROP",
        16 => "CF_LOCALE",
        17 => "CF_DIBV5",
        0x80 => "CF_OWNERDISPLAY",
        0x81 => "CF_DSPTEXT",
        0x82 => "CF_DSPBITMAP",
        0x83 => "CF_DSPMETAFILEPICT",
        0x8E => "CF_DSPENHMETAFILE",
        _ => return format!("CF_{id}"),
    };
    n.to_string()
}

pub const HISTORY: &str = "CanIncludeInClipboardHistory";
pub const EXCLUDE: &str = "ExcludeClipboardContentFromMonitorProcessing";
const MARKS: [&str; 3] = [
    EXCLUDE,
    "x-kde-passwordManagerHint",
    "Clipboard Viewer Ignore",
];

/// `can_include` of `ClipboardFormats`: false when `CanIncludeInClipboardHistory` is there and is 0, short or unreadable.
/// `history` is `None` when the format is absent, `Some(None)` when present but unreadable.
pub fn can_include(history: Option<Option<&[u8]>>) -> bool {
    match history {
        None => true,
        Some(Some(b)) if b.len() >= 4 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) != 0,
        Some(_) => false,
    }
}

/// True when the content carries a mark, so `TextOrPicture` and `Picture` answer `Nothing` (`PasteText` ignores marks).
pub fn marked(names: &[String], history: Option<Option<&[u8]>>) -> bool {
    names.iter().any(|n| MARKS.contains(&n.as_str())) || !can_include(history)
}

/// Drive roots (`E:\`) of a unit mask, without A and B (C.16).
pub fn roots(mask: u32) -> Vec<String> {
    (2..26)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i as u8) as char))
        .collect()
}

/// The label of a drive: empty is "USB drive"; no drive letter (the core adds it).
pub fn label(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        "USB drive".into()
    } else {
        t.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(standard_name(13), "CF_UNICODETEXT");
        assert_eq!(standard_name(17), "CF_DIBV5");
        assert_eq!(standard_name(99), "CF_99");
    }

    #[test]
    fn marks() {
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(!marked(&n(&["CF_UNICODETEXT"]), None));
        assert!(marked(&n(&["CF_UNICODETEXT", EXCLUDE]), None));
        assert!(marked(&n(&["x-kde-passwordManagerHint"]), None));
        assert!(marked(&n(&["Clipboard Viewer Ignore"]), None));
        assert!(marked(&[], Some(Some(&[0, 0, 0, 0]))));
        assert!(marked(&[], Some(Some(&[1]))));
        assert!(marked(&[], Some(None)));
        assert!(!marked(&[], Some(Some(&[1, 0, 0, 0]))));
        assert!(can_include(None));
    }

    #[test]
    fn drive_roots_and_labels() {
        assert_eq!(roots(0b111 | 1 << 4), vec!["C:\\", "E:\\"]);
        assert_eq!(label("  "), "USB drive");
        assert_eq!(label("STICK"), "STICK");
    }
}
