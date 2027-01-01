//! Keys (WIN-012 to WIN-015, C.4, C.5): the shortcut's virtual keys, the volume step and the decision of the keyboard
//! hook. The hook procedure reads two atomics and calls `decide`; nothing here allocates.

use holm_platform::{HotKeyCombo, KeySet, MediaKey};

pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;
pub const MOD_NOREPEAT: u32 = 0x4000;

/// `RegisterHotKey` modifiers and virtual key; `None` for a key outside A-Z, 0-9, F1-F12, Space.
pub fn hot_key(c: &HotKeyCombo) -> Option<(u32, u32)> {
    let k = c.key.trim().to_ascii_uppercase();
    let vk = match k.as_str() {
        "SPACE" => 0x20,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0] as u32,
        s if s.starts_with('F') => match s[1..].parse::<u32>() {
            Ok(n @ 1..=12) => 0x70 + n - 1,
            _ => return None,
        },
        _ => return None,
    };
    let mods = MOD_NOREPEAT
        | if c.alt { MOD_ALT } else { 0 }
        | if c.ctrl { MOD_CONTROL } else { 0 }
        | if c.shift { MOD_SHIFT } else { 0 }
        | if c.win { MOD_WIN } else { 0 };
    Some((mods, vk))
}

/// A volume key moves to the next even percent (WIN-015).
pub fn volume_step(level: f32, up: bool) -> f32 {
    let p = (level * 100.0).round() as i32;
    let next = if up {
        p.div_euclid(2) * 2 + 2
    } else {
        (p + 1).div_euclid(2) * 2 - 2
    };
    next.clamp(0, 100) as f32 / 100.0
}

pub const VK_CAPITAL: u32 = 0x14;
pub const VK_ESCAPE: u32 = 0x1B;

/// The seven media keys in the order of `MediaKey`.
pub fn media_key(vk: u32) -> Option<MediaKey> {
    Some(match vk {
        0xAF => MediaKey::VolumeUp,
        0xAE => MediaKey::VolumeDown,
        0xAD => MediaKey::Mute,
        0xB0 => MediaKey::Next,
        0xB1 => MediaKey::Previous,
        0xB2 => MediaKey::Stop,
        0xB3 => MediaKey::PlayPause,
        _ => return None,
    })
}

// `HookTable` bits (written by the main thread only).
pub const T_CAPS: u64 = 1;
pub const T_MOUSE: u64 = 1 << 8;
pub const T_ESCAPE: u64 = 1 << 9;
/// The "take" bit of a media key.
pub const fn t_take(k: MediaKey) -> u64 {
    1 << (1 + k as u64)
}

/// The table for a `TakeKeys` set, keeping the other bits.
pub fn with_keys(table: u64, keys: KeySet) -> u64 {
    let mut t = table & !(0x7F << 1);
    for k in ALL_KEYS {
        if keys.has(k) {
            t |= t_take(k);
        }
    }
    t
}

pub const ALL_KEYS: [MediaKey; 7] = [
    MediaKey::VolumeUp,
    MediaKey::VolumeDown,
    MediaKey::Mute,
    MediaKey::Next,
    MediaKey::Previous,
    MediaKey::Stop,
    MediaKey::PlayPause,
];

// `HookState` bits (written by the hook only): per slot "is down" and "taken"; slots 0-6 media keys, 7 Caps, 8 Escape.
const fn down(slot: u32) -> u64 {
    1 << (2 * slot)
}
const fn taken(slot: u32) -> u64 {
    1 << (2 * slot + 1)
}

/// What the hook posts to the system events thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Post {
    MediaKey(MediaKey, bool),
    CapsDown,
    Escape,
}

/// One key event through the hook: (swallow, what to post, new state).
pub fn decide(table: u64, state: u64, vk: u32, is_down: bool) -> (bool, Option<Post>, u64) {
    let (slot, take, post) = if let Some(k) = media_key(vk) {
        (
            k as u32,
            table & t_take(k) != 0,
            Some(Post::MediaKey(k, false)),
        )
    } else if vk == VK_CAPITAL {
        (
            7,
            false,
            if table & T_CAPS != 0 {
                Some(Post::CapsDown)
            } else {
                None
            },
        )
    } else if vk == VK_ESCAPE {
        (8, table & T_ESCAPE != 0, Some(Post::Escape))
    } else {
        return (false, None, state);
    };
    let was_down = state & down(slot) != 0;
    let was_taken = state & taken(slot) != 0;
    if !is_down {
        return (was_taken, None, state & !(down(slot) | taken(slot)));
    }
    if was_down {
        // A repeat follows the mark of its first down.
        let post = match post {
            Some(Post::MediaKey(k, _)) if was_taken => Some(Post::MediaKey(k, true)),
            _ => None,
        };
        return (was_taken, post, state);
    }
    let new = state | down(slot) | if take { taken(slot) } else { 0 };
    match post {
        Some(Post::CapsDown) => (false, post, new),
        _ if take => (true, post, new),
        _ => (false, None, new),
    }
}

/// True while a press is still taken (the hook thread must stay).
pub fn any_taken(state: u64) -> bool {
    (0..9).any(|s| state & taken(s) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos() {
        let c = |k: &str| HotKeyCombo {
            ctrl: true,
            alt: true,
            key: k.into(),
            ..Default::default()
        };
        assert_eq!(
            hot_key(&c("n")),
            Some((MOD_NOREPEAT | MOD_ALT | MOD_CONTROL, b'N' as u32))
        );
        assert_eq!(hot_key(&c("7")), Some((MOD_NOREPEAT | 3, b'7' as u32)));
        assert_eq!(hot_key(&c("F12")).unwrap().1, 0x7B);
        assert_eq!(hot_key(&c("Space")).unwrap().1, 0x20);
        assert_eq!(hot_key(&c("F13")), None);
        assert_eq!(hot_key(&c("Tab")), None);
    }

    #[test]
    fn volume_goes_to_the_next_even_percent() {
        assert_eq!(volume_step(0.38, true), 0.40);
        assert_eq!(volume_step(0.39, true), 0.40);
        assert_eq!(volume_step(0.38, false), 0.36);
        assert_eq!(volume_step(0.39, false), 0.38);
        assert_eq!(volume_step(1.0, true), 1.0);
        assert_eq!(volume_step(0.0, false), 0.0);
    }

    const PLAY: u32 = 0xB3;

    #[test]
    fn untaken_play_pause_passes() {
        let (sw, post, s) = decide(0, 0, PLAY, true);
        assert!(!sw && post.is_none());
        assert!(!decide(0, s, PLAY, false).0);
    }

    #[test]
    fn a_taken_press_is_swallowed_to_its_release_even_if_take_ends() {
        let t = t_take(MediaKey::PlayPause);
        let (sw, post, s) = decide(t, 0, PLAY, true);
        assert!(sw);
        assert_eq!(post, Some(Post::MediaKey(MediaKey::PlayPause, false)));
        assert!(any_taken(s));
        // The player is gone and the core gives the key back before the release.
        let (sw, post, s2) = decide(0, s, PLAY, true);
        assert!(sw);
        assert_eq!(post, Some(Post::MediaKey(MediaKey::PlayPause, true)));
        let (sw, _, s3) = decide(0, s2, PLAY, false);
        assert!(sw);
        assert_eq!(s3, 0);
        assert!(!any_taken(s3));
    }

    #[test]
    fn take_turned_on_during_a_held_key_passes_press_and_release() {
        let (sw, _, s) = decide(0, 0, PLAY, true);
        assert!(!sw);
        let t = t_take(MediaKey::PlayPause);
        assert!(!decide(t, s, PLAY, true).0);
        assert!(!decide(t, s, PLAY, false).0);
    }

    #[test]
    fn caps_lock_held_counts_once_and_passes() {
        let (sw, post, s) = decide(T_CAPS, 0, VK_CAPITAL, true);
        assert!(!sw);
        assert_eq!(post, Some(Post::CapsDown));
        let (sw, post, s) = decide(T_CAPS, s, VK_CAPITAL, true);
        assert!(!sw && post.is_none());
        assert_eq!(decide(T_CAPS, s, VK_CAPITAL, false).2, 0);
    }

    #[test]
    fn escape_grab() {
        let (sw, post, s) = decide(T_ESCAPE, 0, VK_ESCAPE, true);
        assert!(sw);
        assert_eq!(post, Some(Post::Escape));
        assert!(decide(0, s, VK_ESCAPE, true).0);
        assert!(decide(0, s, VK_ESCAPE, false).0);
        assert!(!decide(0, 0, VK_ESCAPE, true).0);
    }

    #[test]
    fn other_keys_are_never_touched() {
        assert_eq!(decide(u64::MAX, 0, 0x41, true), (false, None, 0));
    }

    #[test]
    fn take_keys_sets_only_the_key_bits() {
        let t = with_keys(
            T_CAPS | T_ESCAPE | t_take(MediaKey::Next),
            KeySet::default().with(MediaKey::Mute),
        );
        assert_eq!(t, T_CAPS | T_ESCAPE | t_take(MediaKey::Mute));
    }
}
