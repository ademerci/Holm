//! Battery and sleep (WIN-021, C.9): the values of `GetSystemPowerStatus` and the power broadcasts.

use holm_platform::{Capability, PlatformEvent};

/// The raw fields of `SYSTEM_POWER_STATUS` that Holm reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawPower {
    pub ac_line_status: u8,
    pub battery_flag: u8,
    pub battery_life_percent: u8,
}

/// The `Power` event and, when the flags say it, the `Battery` capability (255 leaves it as it is).
pub fn power(raw: RawPower) -> (PlatformEvent, Option<Capability>) {
    let no_battery = raw.battery_flag != 255 && raw.battery_flag & 128 != 0;
    let percent = if no_battery || raw.battery_life_percent == 255 {
        None
    } else {
        Some(raw.battery_life_percent.min(100))
    };
    let charging = raw.battery_flag != 255 && raw.battery_flag & 8 != 0;
    let cap = match raw.battery_flag {
        255 => None,
        f if f & 128 != 0 => Some(Capability::Missing("no battery")),
        _ => Some(Capability::Available),
    };
    (
        PlatformEvent::Power {
            percent,
            charging,
            on_mains: raw.ac_line_status == 1,
        },
        cap,
    )
}

pub const PBT_APMSUSPEND: u32 = 4;
pub const PBT_APMRESUMEAUTOMATIC: u32 = 18;
pub const WTS_SESSION_UNLOCK: u32 = 8;

/// `WM_POWERBROADCAST` and `WM_WTSSESSION_CHANGE` to events.
pub fn broadcast(power_event: Option<u32>, session_event: Option<u32>) -> Option<PlatformEvent> {
    match (power_event, session_event) {
        (Some(PBT_APMSUSPEND), _) => Some(PlatformEvent::Suspending),
        (Some(PBT_APMRESUMEAUTOMATIC), _) => Some(PlatformEvent::Resumed { slept: true }),
        (_, Some(WTS_SESSION_UNLOCK)) => Some(PlatformEvent::Resumed { slept: false }),
        _ => None,
    }
}

/// "One event per percent": sends only a changed value.
#[derive(Debug, Default)]
pub struct LastPower(Option<PlatformEvent>);

impl LastPower {
    pub fn changed(&mut self, e: PlatformEvent) -> Option<PlatformEvent> {
        (self.0.as_ref() != Some(&e)).then(|| {
            self.0 = Some(e.clone());
            e
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_broadcasts_give_one_event_per_percent() {
        let mut last = LastPower::default();
        let raws = [(1, 8, 41), (1, 8, 41), (1, 8, 42), (0, 0, 42), (0, 0, 42)];
        let sent: Vec<_> = raws
            .iter()
            .filter_map(|&(a, f, p)| {
                last.changed(
                    power(RawPower {
                        ac_line_status: a,
                        battery_flag: f,
                        battery_life_percent: p,
                    })
                    .0,
                )
            })
            .collect();
        assert_eq!(sent.len(), 3);
        assert_eq!(
            sent[0],
            PlatformEvent::Power {
                percent: Some(41),
                charging: true,
                on_mains: true
            }
        );
    }

    #[test]
    fn a_desktop_gives_no_battery() {
        let (e, cap) = power(RawPower {
            ac_line_status: 1,
            battery_flag: 128,
            battery_life_percent: 255,
        });
        assert_eq!(
            e,
            PlatformEvent::Power {
                percent: None,
                charging: false,
                on_mains: true
            }
        );
        assert_eq!(cap, Some(Capability::Missing("no battery")));
        assert_eq!(
            power(RawPower {
                ac_line_status: 255,
                battery_flag: 255,
                battery_life_percent: 255
            })
            .1,
            None
        );
    }

    #[test]
    fn resume_gives_resumed() {
        assert_eq!(
            broadcast(Some(18), None),
            Some(PlatformEvent::Resumed { slept: true })
        );
        assert_eq!(broadcast(Some(4), None), Some(PlatformEvent::Suspending));
        assert_eq!(
            broadcast(None, Some(8)),
            Some(PlatformEvent::Resumed { slept: false })
        );
        assert_eq!(broadcast(Some(10), None), None);
    }
}
