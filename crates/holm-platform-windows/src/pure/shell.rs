//! Opening links, files, folders and apps (WIN-047, C.23): the checks of `storage.md` S11 that run before any call.
//! shortcut: S11 belongs in `holm-base` (docs/findings-pkg-1-2.md 1); this copy moves there when package 0.5 adds it.

const DANGEROUS: &str = ".exe .dll .bat .cmd .com .pif .scr .msi .msp .msix .appx .ps1 .psm1 .psd1 .ps2 .ps1xml .vbs .vbe .vb .js .jse .wsf .wsh .ws .wsc .hta .lnk .url .reg .inf .cpl .msc .chm .gadget .scf .settingcontent-ms .library-ms .application .jnlp .sct .shb .shs .appref-ms .psc1 .job .ins .isp .ocx .sys .drv .ahk .au3 .website .desktop .sh .bash .zsh .csh .ksh .fish .appimage .jar .py .pyw .pyc .rb .pl .pm .lua .tcl .php .phtml .command .app .apk .dmg .pkg .deb .rpm .run .bin .snap .flatpak .webloc .service .socket .timer .target .mount .automount .swap .path .iso .img .vhd .vhdx .docm .xlsm .pptm .dotm .xltm .potm .xlam .ppam .xll .wll .rdp .search-ms .searchconnector-ms .diagcab .theme .themepack .iqy .slk .appinstaller .msixbundle .appxbundle .msu .cab .wim .vsto .xbap .cdxml .xaml .ade .adp .mdb .mde .accdb .hlp .cer .crt .pfx .p12 .pyz .pyzw .mht .mhtml .svg";

/// What the backend read about a local path, without following links.
#[derive(Clone, Debug, Default)]
pub struct PathFacts {
    pub exists: bool,
    pub link: bool,
    pub folder: bool,
    /// The first 256 bytes of a regular file; `None` if it could not be read.
    pub head: Option<Vec<u8>>,
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn trimmed_name(path: &str) -> &str {
    let last = path
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("");
    last.trim().trim_end_matches(['.', ' '])
}

fn head_is_program(head: &[u8]) -> bool {
    const MAGIC: [&[u8]; 7] = [
        b"MZ",
        &[0x7F, 0x45, 0x4C, 0x46],
        &[0xFE, 0xED, 0xFA, 0xCE],
        &[0xFE, 0xED, 0xFA, 0xCF],
        &[0xCE, 0xFA, 0xED, 0xFE],
        &[0xCF, 0xFA, 0xED, 0xFE],
        &[0xCA, 0xFE, 0xBA, 0xBE],
    ];
    if MAGIC.iter().any(|m| head.starts_with(m)) {
        return true;
    }
    let h = head.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(head);
    if h.starts_with(b"#!") {
        return true;
    }
    // After blanks, tabs, line ends and whole `#` comment lines: `[Desktop Entry]`.
    let mut i = 0;
    loop {
        while i < head.len() && matches!(head[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        if i < head.len() && head[i] == b'#' {
            match head[i..].iter().position(|&b| b == b'\n') {
                Some(n) => i += n + 1,
                None => return false,
            }
            continue;
        }
        break;
    }
    let tag = b"[desktop entry]";
    head.len() >= i + tag.len() && head[i..i + tag.len()].eq_ignore_ascii_case(tag)
}

/// Rules 1, 2, 4 and 5 of S11 (rule 3 is the asking area's).
pub fn dangerous(path: &str, facts: &PathFacts) -> bool {
    let name = trimmed_name(path);
    if name.is_empty() {
        return true;
    }
    if let Some(dot) = name.rfind('.') {
        let ending = name[dot..].to_ascii_lowercase();
        if DANGEROUS.split(' ').any(|d| d == ending) {
            return true;
        }
    }
    if facts.link {
        return true;
    }
    if !facts.folder {
        return match &facts.head {
            None => true,
            Some(h) => head_is_program(h),
        };
    }
    false
}

fn plain_rules(t: &str, max: usize) -> bool {
    utf16_len(t) <= max && !t.chars().any(char::is_control) && !t.starts_with('-')
}

fn has_drive(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

/// Whether a link or path may be opened. `facts` is asked only for a local path.
pub fn may_open(target: &str, facts: impl FnOnce(&str) -> PathFacts) -> bool {
    let t = target.trim();
    if let Some(rest) = t.strip_prefix("https://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        return plain_rules(t, 8192) && !t.chars().any(char::is_whitespace) && !host.is_empty();
    }
    if !plain_rules(t, 4096) {
        return false;
    }
    if let Some(page) = t.strip_prefix("ms-settings:") {
        return (1..=64).contains(&page.len())
            && page
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    }
    for scheme in ["whatsapp:", "discord:", "tg:", "slack:"] {
        if let Some(rest) = t.strip_prefix(scheme) {
            return rest.len() <= 200
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/_?&=%.-".contains(&b));
        }
    }
    if !has_drive(t) {
        return false;
    }
    let f = facts(t);
    f.exists && !f.link && !dangerous(t, &f)
}

/// Whether a path may be shown in its folder.
pub fn may_show(path: &str) -> bool {
    utf16_len(path) <= 4096
        && !path.contains('"')
        && !path.chars().any(char::is_control)
        && !path.starts_with('-')
        && !path.starts_with("\\\\")
        && !path.starts_with("//")
        && has_drive(path)
}

/// The arguments for `%WINDIR%\explorer.exe`: a whole drive opens the drive.
pub fn explorer_args(path: &str) -> String {
    let p = path.trim_end_matches(['\\', '/']);
    if p.len() == 2 && p.ends_with(':') {
        format!("{p}\\")
    } else {
        format!("/select,\"{p}\"")
    }
}

/// Windows app ids: `[A-Za-z0-9][A-Za-z0-9._!-]{0,199}`, without `..`.
pub fn app_id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= 200
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || b"._!-".contains(c))
        && !id.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(head: &[u8]) -> PathFacts {
        PathFacts {
            exists: true,
            head: Some(head.to_vec()),
            ..Default::default()
        }
    }

    #[test]
    fn links_and_schemes() {
        let none = |_: &str| -> PathFacts { panic!("no path read for a link") };
        assert!(may_open("https://example.com/a?b", none));
        assert!(!may_open("https://", none));
        assert!(!may_open("https://exa mple.com", none));
        assert!(!may_open("http://example.com", none));
        assert!(!may_open("ms-msdt:/id PCWDiagnostic", none));
        assert!(!may_open("file:///C:/x", none));
        assert!(!may_open("\\\\server\\share\\x.txt", none));
        assert!(!may_open("-x", none));
        assert!(!may_open("https://a.b/\u{7}", none));
        assert!(may_open("ms-settings:storagesense", none));
        assert!(!may_open("ms-settings:Bad", none));
        assert!(may_open("discord:/channels/1", none));
        assert!(!may_open("discord:a b", none));
    }

    #[test]
    fn local_paths() {
        assert!(may_open("C:\\Users\\u\\Pictures\\a b.png", |_| file(
            b"\x89PNG"
        )));
        assert!(!may_open("C:\\x\\setup.exe", |_| file(b"")));
        assert!(!may_open("C:\\x\\readme.txt", |_| file(b"MZ\x90")));
        assert!(!may_open("C:\\x\\run", |_| file(b"\xEF\xBB\xBF#!/bin/sh")));
        assert!(!may_open("C:\\x\\a.txt", |_| file(
            b"  # c\n\n[DESKTOP ENTRY]\n"
        )));
        assert!(may_open("C:\\x\\a.txt", |_| file(b"  # c\n\n")));
        assert!(!may_open("C:\\x\\a.txt", |_| PathFacts {
            exists: true,
            ..Default::default()
        }));
        assert!(!may_open("C:\\x\\link", |_| PathFacts {
            exists: true,
            link: true,
            folder: true,
            head: None
        }));
        assert!(may_open("C:\\x\\folder", |_| PathFacts {
            exists: true,
            folder: true,
            ..Default::default()
        }));
        assert!(!may_open("C:\\x\\gone.txt", |_| PathFacts::default()));
        assert!(!may_open("C:\\x\\a.EXE. .", |_| file(b"")));
        assert!(dangerous("C:\\x\\ .. ", &file(b"")));
    }

    #[test]
    fn show_in_folder_and_app_ids() {
        assert!(may_show("C:\\Users\\u\\My file.txt"));
        assert_eq!(
            explorer_args("C:\\Users\\u\\My file.txt"),
            "/select,\"C:\\Users\\u\\My file.txt\""
        );
        assert_eq!(explorer_args("E:\\"), "E:\\");
        for bad in [
            "C:\\a\"b",
            "relative\\x",
            "-C:\\x",
            "\\\\srv\\x",
            "//srv/x",
            "C:\\a\nb",
        ] {
            assert!(!may_show(bad), "{bad}");
        }
        assert!(app_id_ok(
            "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"
        ));
        assert!(!app_id_ok("app\" /c calc"));
        assert!(!app_id_ok(".app"));
        assert!(!app_id_ok("a..b"));
        assert!(!app_id_ok(&"a".repeat(201)));
    }
}
