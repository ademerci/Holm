//! Eject a USB stick (WIN-032, C.16): the five answers.

/// How far an eject got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EjectStep {
    NotRemovable,
    NoDeviceNumber,
    NoDevice,
    Vetoed,
    Failed,
    Done,
}

/// The answer of `Ejected` for a step.
pub fn answer(step: EjectStep) -> Result<(), &'static str> {
    match step {
        EjectStep::NotRemovable => Err("Not a removable drive"),
        EjectStep::NoDeviceNumber => Err("Can't find the drive"),
        EjectStep::NoDevice => Err("Can't find the device"),
        EjectStep::Vetoed => Err("It's still in use – close what's open on it"),
        EjectStep::Failed => Err("It didn't let go"),
        EjectStep::Done => Ok(()),
    }
}

/// `CM_Request_Device_EjectW` three times, 500 ms apart: `try_once` answers `Ok` or `Err(vetoed)`; only the last try's
/// veto counts.
pub fn with_tries(
    mut try_once: impl FnMut() -> Result<(), bool>,
    mut pause: impl FnMut(),
) -> EjectStep {
    for i in 0..3 {
        match try_once() {
            Ok(()) => return EjectStep::Done,
            Err(vetoed) if i == 2 => {
                return if vetoed {
                    EjectStep::Vetoed
                } else {
                    EjectStep::Failed
                };
            }
            Err(_) => pause(),
        }
    }
    unreachable!()
}

/// `\\.\E:` from a drive root `E:\`; `None` for anything that is not one letter, colon, backslash.
pub fn volume_path(root: &str) -> Option<String> {
    let b = root.as_bytes();
    (b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\')
        .then(|| format!("\\\\.\\{}:", b[0] as char))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        assert_eq!(
            answer(EjectStep::NotRemovable),
            Err("Not a removable drive")
        );
        assert_eq!(
            answer(EjectStep::NoDeviceNumber),
            Err("Can't find the drive")
        );
        assert_eq!(answer(EjectStep::NoDevice), Err("Can't find the device"));
        assert_eq!(
            answer(EjectStep::Vetoed),
            Err("It's still in use – close what's open on it")
        );
        assert_eq!(answer(EjectStep::Failed), Err("It didn't let go"));
        assert_eq!(answer(EjectStep::Done), Ok(()));
    }

    #[test]
    fn three_tries_last_veto_counts() {
        let mut n = 0;
        let mut pauses = 0;
        let s = with_tries(
            || {
                n += 1;
                Err(n < 3)
            },
            || pauses += 1,
        );
        assert_eq!((s, n, pauses), (EjectStep::Failed, 3, 2));
        let mut n = 0;
        assert_eq!(
            with_tries(
                || {
                    n += 1;
                    Err(n == 3)
                },
                || ()
            ),
            EjectStep::Vetoed
        );
        let mut n = 0;
        assert_eq!(
            with_tries(
                || {
                    n += 1;
                    if n == 2 { Ok(()) } else { Err(true) }
                },
                || ()
            ),
            EjectStep::Done
        );
        assert_eq!(n, 2);
    }

    #[test]
    fn volume_paths() {
        assert_eq!(volume_path("E:\\").as_deref(), Some("\\\\.\\E:"));
        assert_eq!(volume_path("E:"), None);
        assert_eq!(volume_path("\\\\?\\E:\\"), None);
    }
}
