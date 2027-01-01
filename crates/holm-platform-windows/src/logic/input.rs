//! Low-level keyboard hook virtual-key mapping and Caps Lock debouncer re-export
//! (`WindowsCapsLockPlatform.cs`, `WindowsMediaKeysPlatform.cs`).

pub use holm_core::system::caps_key::CapsKey;
use holm_platform::MediaKey;

pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;

pub const VK_VOLUME_MUTE: u32 = 0xAD;
pub const VK_VOLUME_DOWN: u32 = 0xAE;
pub const VK_VOLUME_UP: u32 = 0xAF;
pub const VK_MEDIA_NEXT_TRACK: u32 = 0xB0;
pub const VK_MEDIA_PREV_TRACK: u32 = 0xB1;
pub const VK_MEDIA_STOP: u32 = 0xB2;
pub const VK_MEDIA_PLAY_PAUSE: u32 = 0xB3;

pub const fn map_media_vk(vk: u32) -> Option<MediaKey> {
    match vk {
        VK_VOLUME_MUTE => Some(MediaKey::VolumeMute),
        VK_VOLUME_DOWN => Some(MediaKey::VolumeDown),
        VK_VOLUME_UP => Some(MediaKey::VolumeUp),
        VK_MEDIA_NEXT_TRACK => Some(MediaKey::NextTrack),
        VK_MEDIA_PREV_TRACK => Some(MediaKey::PreviousTrack),
        VK_MEDIA_STOP => Some(MediaKey::StopMedia),
        VK_MEDIA_PLAY_PAUSE => Some(MediaKey::PlayPause),
        _ => None,
    }
}

pub const fn is_key_down(msg: u32) -> bool {
    msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN
}

pub const fn is_key_up(msg: u32) -> bool {
    msg == WM_KEYUP || msg == WM_SYSKEYUP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_media_vks_and_debounces_caps() {
        assert_eq!(map_media_vk(0xAD), Some(MediaKey::VolumeMute));
        assert_eq!(map_media_vk(0xAE), Some(MediaKey::VolumeDown));
        assert_eq!(map_media_vk(0xAF), Some(MediaKey::VolumeUp));
        assert_eq!(map_media_vk(0xB0), Some(MediaKey::NextTrack));
        assert_eq!(map_media_vk(0xB1), Some(MediaKey::PreviousTrack));
        assert_eq!(map_media_vk(0xB2), Some(MediaKey::StopMedia));
        assert_eq!(map_media_vk(0xB3), Some(MediaKey::PlayPause));
        assert_eq!(map_media_vk(0xAC), None);
        assert_eq!(map_media_vk(0xB4), None);
        assert_eq!(map_media_vk(0), None);

        assert!(is_key_down(WM_KEYDOWN));
        assert!(is_key_down(WM_SYSKEYDOWN));
        assert!(!is_key_down(WM_KEYUP));
        assert!(is_key_up(WM_KEYUP));
        assert!(is_key_up(WM_SYSKEYUP));

        let mut caps = CapsKey::new();
        assert!(caps.pressed(CapsKey::VIRTUAL_KEY, true, false));
        assert!(!caps.pressed(CapsKey::VIRTUAL_KEY, true, false));
        assert!(!caps.pressed(CapsKey::VIRTUAL_KEY, false, true));
        assert!(caps.pressed(CapsKey::VIRTUAL_KEY, true, false));
    }
}
