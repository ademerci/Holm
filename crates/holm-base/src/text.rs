//! Text rules of `formats-basics.md` sections 2 and 7.

use std::cmp::Ordering;
use unicode_segmentation::UnicodeSegmentation;

/// Order of texts, unit by unit as UTF-16 (2 item 4).
pub fn cmp_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Decodes a JSON file by its byte order mark (2 item 2); bad bytes become U+FFFD.
pub fn decode_file(b: &[u8]) -> String {
    let utf32 = |rest: &[u8], be: bool| {
        let mut s = String::new();
        for c in rest.chunks(4) {
            let ch = if c.len() < 4 {
                None
            } else {
                let a = [c[0], c[1], c[2], c[3]];
                char::from_u32(if be {
                    u32::from_be_bytes(a)
                } else {
                    u32::from_le_bytes(a)
                })
            };
            s.push(ch.unwrap_or('\u{FFFD}'));
        }
        s
    };
    let utf16 = |rest: &[u8], be: bool| {
        let units = rest.as_chunks::<2>().0.iter().map(|c| {
            if be {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        });
        let mut s: String = char::decode_utf16(units)
            .map(|r| r.unwrap_or('\u{FFFD}'))
            .collect();
        if rest.len() % 2 == 1 {
            s.push('\u{FFFD}');
        }
        s
    };
    match b {
        [0xFF, 0xFE, 0, 0, rest @ ..] => utf32(rest, false),
        [0, 0, 0xFE, 0xFF, rest @ ..] => utf32(rest, true),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, false),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, true),
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}

/// Length in extended grapheme clusters (7.1).
pub fn length(s: &str) -> usize {
    s.graphemes(true).count()
}

/// Control (7.4): 00-1F and 7F-9F.
pub fn is_control(c: char) -> bool {
    c.is_control()
}

/// Letter (7.4), per UTF-16 unit: general category Lu, Ll, Lt, Lm or Lo; a surrogate is never one.
pub fn is_letter_unit(unit: u16) -> bool {
    char::from_u32(unit as u32).is_some_and(is_letter)
}

/// Letter (7.4) of a whole character, for a contract that counts a surrogate pair as one character.
pub fn is_letter(c: char) -> bool {
    use unicode_general_category::{GeneralCategory as G, get_general_category};
    matches!(
        get_general_category(c),
        G::UppercaseLetter
            | G::LowercaseLetter
            | G::TitlecaseLetter
            | G::ModifierLetter
            | G::OtherLetter
    )
}

/// Decimal digit: general category Nd.
pub fn is_decimal_digit(c: char) -> bool {
    use unicode_general_category::{GeneralCategory as G, get_general_category};
    get_general_category(c) == G::DecimalNumber
}

/// The extended grapheme clusters of a text (7.1), for cutting between whole clusters.
pub fn clusters(s: &str) -> impl DoubleEndedIterator<Item = &str> {
    s.graphemes(true)
}

/// Small letter, per UTF-16 unit: general category Ll; a surrogate is never one.
pub fn is_small_letter_unit(unit: u16) -> bool {
    use unicode_general_category::{GeneralCategory as G, get_general_category};
    char::from_u32(unit as u32).is_some_and(|c| get_general_category(c) == G::LowercaseLetter)
}

/// A unit of the general category Cc or Cf (`formats-neighbours.md` 4.5); a surrogate is neither.
pub fn is_control_or_format_unit(unit: u16) -> bool {
    use unicode_general_category::{GeneralCategory as G, get_general_category};
    char::from_u32(unit as u32)
        .is_some_and(|c| matches!(get_general_category(c), G::Control | G::Format))
}

/// Units removed by 7.2 rules 3, 4 and 6 (Cf of .NET 10, carried as a table).
const UNSAFE: &[(u16, u16)] = &[
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x180E, 0x180E),
    (0x200B, 0x200C),
    (0x200E, 0x200F),
    (0x2028, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
];

/// Removes unsafe characters (7.2).
pub fn remove_unsafe(s: &str, keep_line_breaks: bool, allow_joiner: bool) -> String {
    let s = if keep_line_breaks {
        s.replace("\r\n", "\n")
    } else {
        s.to_owned()
    };
    s.chars()
        .filter(|&c| {
            let u = c as u32;
            if (0xE0000..=0xE03FF).contains(&u) {
                return false; // rule 1: DB40 with its low surrogate
            }
            if c.is_control() {
                return keep_line_breaks && c == '\n';
            }
            if c == '\u{200D}' {
                return allow_joiner;
            }
            u > 0xFFFF
                || !UNSAFE
                    .iter()
                    .any(|&(a, b)| (a as u32..=b as u32).contains(&u))
        })
        .collect()
}

/// One clean line of at most `n` characters (7.3); `None` when empty.
pub fn clean_line(s: &str, n: usize) -> Option<String> {
    let s = remove_unsafe(s, false, true);
    let mut t = s.trim().to_owned();
    if length(&t) > n {
        t = t
            .graphemes(true)
            .take(n)
            .collect::<String>()
            .trim()
            .to_owned();
    }
    (!t.is_empty()).then_some(t)
}
