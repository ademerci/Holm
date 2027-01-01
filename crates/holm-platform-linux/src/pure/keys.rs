//! K.1 and K.3 on numbers: the combo as X modifiers and keysym, the media keysyms, auto-repeat.

use holm_platform::{HotKeyCombo, MediaKey};

/// X modifier bits of K.1.
pub const SHIFT: u16 = 1;
pub const LOCK: u16 = 2;
pub const CTRL: u16 = 4;
pub const ALT: u16 = 8;
pub const SUPER: u16 = 64;
pub const ESCAPE: u32 = 0xFF1B;
pub const NUM_LOCK: u32 = 0xFF7F;

/// The modifiers and keysym of a combo: letters lower case, digits their ASCII code, space 0x20, F1 to F12 =
/// 0xFFBE to 0xFFC9. Any other key is `None`.
pub fn combo(c: &HotKeyCombo) -> Option<(u16, u32)> {
    let mods = [
        (c.shift, SHIFT),
        (c.ctrl, CTRL),
        (c.alt, ALT),
        (c.win, SUPER),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .fold(0, |m, (_, b)| m | b);
    let k = c.key.as_str();
    let sym = match k.as_bytes() {
        [b] if b.is_ascii_alphabetic() => b.to_ascii_lowercase() as u32,
        [b] if b.is_ascii_digit() => *b as u32,
        _ if k.eq_ignore_ascii_case("space") => 0x20,
        [b'F' | b'f', rest @ ..] => match std::str::from_utf8(rest).ok()?.parse::<u32>() {
            Ok(n @ 1..=12) if !rest.starts_with(b"0") => 0xFFBE + n - 1,
            _ => return None,
        },
        _ => return None,
    };
    Some((mods, sym))
}

/// The four lock states of a grab: plain, Lock, Num Lock, both. Without a Num Lock modifier two.
pub fn lock_states(num_lock: u16) -> Vec<u16> {
    if num_lock == 0 {
        vec![0, LOCK]
    } else {
        vec![0, LOCK, num_lock, LOCK | num_lock]
    }
}

/// The seven media keysyms of K.3 (`XF86Audio*`).
pub const MEDIA: [(MediaKey, u32); 7] = [
    (MediaKey::Mute, 0x1008FF12),
    (MediaKey::VolumeDown, 0x1008FF11),
    (MediaKey::VolumeUp, 0x1008FF13),
    (MediaKey::Next, 0x1008FF17),
    (MediaKey::Previous, 0x1008FF16),
    (MediaKey::Stop, 0x1008FF15),
    (MediaKey::PlayPause, 0x1008FF14),
];

/// The keycode of a keysym (K.2): the first key whose unshifted symbol in the active group is that keysym; none there:
/// group 1, then the other groups. `syms` is the core keyboard mapping, `per` symbols a key, from `first`.
pub fn keycode(syms: &[u32], per: usize, first: u8, group: usize, sym: u32) -> Option<u8> {
    if per == 0 {
        return None;
    }
    let groups = per.div_ceil(2);
    let order = std::iter::once(group.min(groups - 1))
        .chain(0..groups)
        .collect::<Vec<_>>();
    order.into_iter().find_map(|g| {
        syms.chunks(per)
            .position(|k| k.get(2 * g) == Some(&sym))
            .and_then(|i| u8::try_from(first as usize + i).ok())
    })
}

/// Auto-repeat: a press whose release came at the same server time is dropped (K.1).
pub fn is_repeat(last_release: Option<u32>, press_time: u32) -> bool {
    last_release == Some(press_time)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> HotKeyCombo {
        HotKeyCombo {
            ctrl,
            alt,
            shift,
            win,
            key: key.into(),
        }
    }

    #[test]
    fn combo_to_modifiers_and_keysym() {
        assert_eq!(combo(&c(true, false, false, false, "H")), Some((4, 0x68)));
        assert_eq!(combo(&c(true, true, true, true, "7")), Some((77, 0x37)));
        assert_eq!(
            combo(&c(false, false, false, false, "Space")),
            Some((0, 0x20))
        );
        assert_eq!(
            combo(&c(false, true, false, false, "F1")),
            Some((8, 0xFFBE))
        );
        assert_eq!(
            combo(&c(false, false, false, false, "F12")),
            Some((0, 0xFFC9))
        );
        for bad in ["F0", "F13", "F01", "", "Ä", "Tab", "HH"] {
            assert_eq!(combo(&c(true, false, false, false, bad)), None, "{bad}");
        }
    }

    #[test]
    fn four_lock_states_or_two() {
        assert_eq!(lock_states(16), vec![0, 2, 16, 18]);
        assert_eq!(lock_states(0), vec![0, 2]);
    }

    #[test]
    fn keycode_prefers_active_group_then_first() {
        // keys 8, 9, 10 with two groups: [g1 lower, g1 upper, g2 lower, g2 upper]
        let syms = [
            0x61, 0x41, 0x71, 0x51, 0x71, 0x51, 0x61, 0x41, 0x7a, 0, 0, 0,
        ];
        assert_eq!(keycode(&syms, 4, 8, 0, 0x71), Some(9));
        assert_eq!(keycode(&syms, 4, 8, 1, 0x71), Some(8));
        assert_eq!(keycode(&syms, 4, 8, 1, 0x7a), Some(10));
        assert_eq!(
            keycode(&syms, 4, 8, 0, 0x41),
            None,
            "shifted symbols do not count"
        );
        assert_eq!(keycode(&syms, 0, 8, 0, 0x61), None);
    }

    #[test]
    fn repeat_is_dropped() {
        assert!(is_repeat(Some(5), 5));
        assert!(!is_repeat(Some(5), 6));
        assert!(!is_repeat(None, 5));
    }
}
