//! Dangerous files and links (`storage.md` S11, SET-024). No input or output here: the caller reads the link
//! state and the first 256 bytes and hands them in.

/// Endings that make a file dangerous (S11, rule 2), compared ignoring ASCII case.
const ENDINGS: &str = ".exe .dll .bat .cmd .com .pif .scr .msi .msp .msix .appx .ps1 .psm1 .psd1 .ps2 .ps1xml .vbs .vbe .vb .js .jse .wsf .wsh .ws .wsc .hta .lnk .url .reg .inf .cpl .msc .chm .gadget .scf .settingcontent-ms .library-ms .application .jnlp .sct .shb .shs .appref-ms .psc1 .job .ins .isp .ocx .sys .drv .ahk .au3 .website .desktop .sh .bash .zsh .csh .ksh .fish .appimage .jar .py .pyw .pyc .rb .pl .pm .lua .tcl .php .phtml .command .app .apk .dmg .pkg .deb .rpm .run .bin .snap .flatpak .webloc .service .socket .timer .target .mount .automount .swap .path .iso .img .vhd .vhdx .docm .xlsm .pptm .dotm .xltm .potm .xlam .ppam .xll .wll .rdp .search-ms .searchconnector-ms .diagcab .theme .themepack .iqy .slk .appinstaller .msixbundle .appxbundle .msu .cab .wim .vsto .xbap .cdxml .xaml .ade .adp .mdb .mde .accdb .hlp .cer .crt .pfx .p12 .pyz .pyzw .mht .mhtml .svg";

/// How many leading bytes the caller reads for rule 5.
pub const HEAD_LEN: usize = 256;

/// What the caller found at the path, read without following links.
#[derive(Clone, Copy, Debug)]
pub enum Entry<'a> {
    /// A link, also a folder that is a link (rule 4).
    Link,
    Folder,
    /// A regular file and up to its first 256 bytes; `None` when they could not be read.
    File(Option<&'a [u8]>),
}

/// The last path part without white space at both ends and without dots and spaces at the end (rule 1).
pub fn trimmed_name(path: &str) -> &str {
    let last = path.rsplit(['/', '\\']).next().unwrap_or("");
    last.trim().trim_end_matches(['.', ' '])
}

fn ending(name: &str) -> Option<&str> {
    name.rfind('.').map(|i| &name[i..])
}

/// Rule 5: the first bytes of a regular file.
fn program_head(head: &[u8]) -> bool {
    const MAGIC: [&[u8]; 7] = [
        b"MZ",
        &[0x7F, b'E', b'L', b'F'],
        &[0xFE, 0xED, 0xFA, 0xCE],
        &[0xFE, 0xED, 0xFA, 0xCF],
        &[0xCE, 0xFA, 0xED, 0xFE],
        &[0xCF, 0xFA, 0xED, 0xFE],
        &[0xCA, 0xFE, 0xBA, 0xBE],
    ];
    if MAGIC.iter().any(|m| head.starts_with(m)) {
        return true;
    }
    if head
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(head)
        .starts_with(b"#!")
    {
        return true;
    }
    // Blanks, tabs, line ends and whole `#` comment lines, then `[Desktop Entry]`.
    let mut i = 0;
    loop {
        while i < head.len() && matches!(head[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        if i < head.len() && head[i] == b'#' {
            match head[i..].iter().position(|&b| b == b'\n') {
                Some(p) => i += p + 1,
                None => return false, // ends inside a comment
            }
        } else {
            break;
        }
    }
    const DESKTOP: &[u8] = b"[desktop entry]";
    head.len() >= i + DESKTOP.len() && head[i..i + DESKTOP.len()].eq_ignore_ascii_case(DESKTOP)
}

/// S11: rules 1, 2, 4 and 5, and rule 3 when `received` (a received file or a file on the shelf).
pub fn is_dangerous(path: &str, entry: Entry, received: bool) -> bool {
    let name = trimmed_name(path);
    if name.is_empty() {
        return true;
    }
    if ending(name).is_some_and(|e| ENDINGS.split(' ').any(|d| d.eq_ignore_ascii_case(e))) {
        return true;
    }
    match entry {
        Entry::Link => true,
        Entry::Folder => false,
        Entry::File(head) => (received && ending(name).is_none()) || head.is_none_or(program_head),
    }
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// What a link or path that may open is (S11, *A link or path opens*).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Openable {
    Web(String),
    Settings(String),
    App(String),
    /// An absolute local path: the caller checks that it exists, is no link and is not dangerous.
    Local(String),
}

/// The text checks of a link or path that opens; `None` is refused.
pub fn openable(text: &str) -> Option<Openable> {
    let t = text.trim();
    let web = t.starts_with("https://");
    if units(t) > if web { 8192 } else { 4096 }
        || t.chars().any(crate::text::is_control)
        || t.starts_with('-')
    {
        return None;
    }
    if web {
        let rest = &t[8..];
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit('@').next().unwrap_or("");
        return (!host.is_empty() && !t.chars().any(char::is_whitespace))
            .then(|| Openable::Web(t.into()));
    }
    if let Some(page) = t.strip_prefix("ms-settings:") {
        let ok = (1..=64).contains(&page.len())
            && page
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        return ok.then(|| Openable::Settings(t.into()));
    }
    for scheme in ["whatsapp:", "discord:", "tg:", "slack:"] {
        if let Some(rest) = t.strip_prefix(scheme) {
            let ok = rest.len() <= 200
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/_?&=%.-".contains(&b));
            return ok.then(|| Openable::App(t.into()));
        }
    }
    if t.starts_with("\\\\") || t.starts_with("//") {
        return None;
    }
    let b = t.as_bytes();
    let drive =
        b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    let colon_before_sep = t
        .find(':')
        .is_some_and(|c| t.find(['/', '\\']).is_none_or(|s| c < s));
    if drive || (t.starts_with('/') && !colon_before_sep) {
        if drive && t[2..].contains(':') {
            return None; // an alternate data stream or another scheme
        }
        return Some(Openable::Local(t.into()));
    }
    None
}

/// A path to show in its folder (S11).
pub fn may_show_in_folder(path: &str) -> bool {
    let abs = path.starts_with('/')
        || (path.len() >= 3
            && path.as_bytes()[0].is_ascii_alphabetic()
            && &path[1..2] == ":"
            && matches!(&path[2..3], "\\" | "/"));
    abs && units(path) <= 4096
        && !path.chars().any(|c| c == '"' || crate::text::is_control(c))
        && !path.starts_with('-')
        && !path.starts_with("\\\\")
        && !path.starts_with("//")
}

/// App ids (S11): Windows `[A-Za-z0-9][A-Za-z0-9._!-]{0,199}`, Linux `[A-Za-z0-9][A-Za-z0-9._@-]{0,127}`, no `..`.
pub fn app_id_ok(id: &str, windows: bool) -> bool {
    let (extra, max) = if windows { (b'!', 200) } else { (b'@', 128) };
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= max
        && b[0].is_ascii_alphanumeric()
        && b.iter().all(|&c| {
            c.is_ascii_alphanumeric() || c == b'.' || c == b'_' || c == b'-' || c == extra
        })
        && !id.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: Entry = Entry::File(Some(b"hello"));

    #[test]
    fn program_disguised_as_picture() {
        for head in [
            &b"MZ\x90\x00"[..],
            b"\x7FELF\x02",
            b"\xFE\xED\xFA\xCF\x07",
            b"\xCF\xFA\xED\xFE\x07",
            b"\xCA\xFE\xBA\xBE\x00",
            b"\xEF\xBB\xBF#!/bin/sh",
            b"  \n# a comment\n\t[DESKTOP entry]\nExec=x",
        ] {
            for received in [true, false] {
                assert!(is_dangerous("photo.jpg", Entry::File(Some(head)), received));
            }
        }
        assert!(!is_dangerous(
            "photo.jpg",
            Entry::File(Some(b"\xFF\xD8\xFF")),
            true
        ));
        // 256 bytes that end inside a comment do not match.
        let mut long = b"#".to_vec();
        long.resize(256, b'x');
        assert!(!is_dangerous("a.txt", Entry::File(Some(&long)), true));
    }

    #[test]
    fn names_and_endings() {
        assert!(is_dangerous("README", TEXT, true));
        assert!(!is_dangerous("README", TEXT, false));
        assert!(!is_dangerous("notes.txt", TEXT, true));
        assert!(is_dangerous("x.EXE", TEXT, false));
        assert!(is_dangerous("evil.exe. . ", TEXT, false));
        assert!(is_dangerous("dir/ .. ", TEXT, false));
        assert!(is_dangerous("a.settingcontent-ms", TEXT, false));
        assert!(is_dangerous("pic.svg", TEXT, false));
        assert!(is_dangerous("pic.jpg", Entry::Link, false));
        assert!(is_dangerous("pic.jpg", Entry::File(None), false));
        assert!(!is_dangerous("Folder", Entry::Folder, true));
    }

    #[test]
    fn links_that_open() {
        assert!(matches!(
            openable(" https://example.com/a "),
            Some(Openable::Web(_))
        ));
        assert_eq!(openable("https:///nohost"), None);
        assert_eq!(openable("https://a b"), None);
        assert_eq!(openable("file:///etc/passwd"), None);
        assert_eq!(openable("javascript:alert(1)"), None);
        assert_eq!(openable("ms-msdt:/id"), None);
        assert_eq!(openable("\\\\server\\share\\a.txt"), None);
        assert_eq!(openable("//server/share"), None);
        assert_eq!(openable("-flag"), None);
        assert_eq!(openable("C:\\a.txt:stream"), None);
        assert!(matches!(
            openable("ms-settings:bluetooth"),
            Some(Openable::Settings(_))
        ));
        assert_eq!(openable("ms-settings:"), None);
        assert!(matches!(
            openable("tg:resolve?domain=x"),
            Some(Openable::App(_))
        ));
        assert_eq!(openable("slack:a b"), None);
        assert!(matches!(
            openable("C:\\Users\\a.txt"),
            Some(Openable::Local(_))
        ));
        assert!(matches!(
            openable("/home/a/b.txt"),
            Some(Openable::Local(_))
        ));
        assert_eq!(openable("relative/path"), None);
        assert_eq!(openable("a\u{7}b"), None);
        let long = format!("https://example.com/{}", "a".repeat(8192));
        assert_eq!(openable(&long), None);
        let ok = format!("https://example.com/{}", "a".repeat(8000));
        assert!(openable(&ok).is_some());
    }

    #[test]
    fn show_in_folder_and_app_ids() {
        assert!(may_show_in_folder("/home/a"));
        assert!(may_show_in_folder("C:\\Users"));
        assert!(!may_show_in_folder("\\\\srv\\x"));
        assert!(!may_show_in_folder("C:\\a\"b"));
        assert!(!may_show_in_folder("rel"));
        assert!(app_id_ok("Microsoft.Teams_8wekyb3d8bbwe!App", true));
        assert!(!app_id_ok("a!b", false));
        assert!(app_id_ok("org.gnome.Nautilus@1", false));
        assert!(!app_id_ok("a..b", true));
        assert!(!app_id_ok(".a", true));
        assert!(!app_id_ok(&"a".repeat(129), false));
    }
}
