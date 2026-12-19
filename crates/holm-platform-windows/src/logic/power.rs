//! `SYSTEM_POWER_STATUS` decoder (`Native.cs:254-262`).

use holm_platform::PowerState;

pub const fn decode_power_status(ac_line: u8, battery_flag: u8, life_percent: u8) -> PowerState {
    let has_battery = (battery_flag & 128) == 0 && life_percent <= 100;
    PowerState {
        has_battery,
        percent: life_percent as i32,
        on_ac: ac_line == 1,
        charging: battery_flag != 255 && (battery_flag & 8) != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_power_status_variants() {
        assert_eq!(
            decode_power_status(1, 128, 255),
            PowerState {
                has_battery: false,
                percent: 255,
                on_ac: true,
                charging: false,
            }
        );
        assert_eq!(
            decode_power_status(1, 8 | 1, 65),
            PowerState {
                has_battery: true,
                percent: 65,
                on_ac: true,
                charging: true,
            }
        );
        assert_eq!(
            decode_power_status(0, 1, 42),
            PowerState {
                has_battery: true,
                percent: 42,
                on_ac: false,
                charging: false,
            }
        );
        assert_eq!(
            decode_power_status(0, 255, 50),
            PowerState {
                has_battery: false,
                percent: 50,
                on_ac: false,
                charging: false,
            }
        );
    }
}
