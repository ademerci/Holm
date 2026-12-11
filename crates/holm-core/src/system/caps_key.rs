/// Debounces key auto-repeat on Caps Lock (`VK_CAPITAL` = `0x14`).
#[derive(Debug, Default)]
pub struct CapsKey {
    down: bool,
}

impl CapsKey {
    pub const VIRTUAL_KEY: u32 = 0x14;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn pressed(&mut self, vk: u32, down: bool, up: bool) -> bool {
        if vk != Self::VIRTUAL_KEY {
            return false;
        }
        if up {
            self.down = false;
            return false;
        }
        if !down || self.down {
            return false;
        }
        self.down = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounces_caps_repeat_and_ignores_other_keys() {
        let mut caps = CapsKey::new();
        assert!(caps.pressed(0x14, true, false));
        assert!(!caps.pressed(0x14, true, false));
        assert!(!caps.pressed(0x14, true, false));
        assert!(!caps.pressed(0x41, false, true)); // release of 'A' doesn't release Caps
        assert!(!caps.pressed(0x14, true, false));
        assert!(!caps.pressed(0x14, false, true)); // release of Caps
        assert!(caps.pressed(0x14, true, false));
        assert!(!caps.pressed(0x10, true, false));
        assert!(!caps.pressed(0x90, true, false));
    }
}
