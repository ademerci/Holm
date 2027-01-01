//! The five answers of `Eject` (WIN-032, C.16).

pub const NOT_REMOVABLE: &str = "Not a removable drive";
pub const NO_DRIVE: &str = "Can't find the drive";
pub const NO_DEVICE: &str = "Can't find the device";
pub const IN_USE: &str = "It's still in use – close what's open on it";
pub const NO_LET_GO: &str = "It didn't let go";

/// How one `CM_Request_Device_EjectW` try ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Try {
    Done,
    Vetoed,
    Failed,
}

/// The answer after the tries (at most three); only the last try's veto means "in use".
pub fn answer(tries: &[Try]) -> Result<(), &'static str> {
    match tries.last() {
        Some(Try::Done) => Ok(()),
        Some(Try::Vetoed) => Err(IN_USE),
        _ => Err(NO_LET_GO),
    }
}

/// The volume root `E:\` as the device path `\\.\E:`; `None` for anything that is not a drive root.
pub fn volume_path(root: &str) -> Option<String> {
    let b = root.as_bytes();
    (b.len() == 3 && b[0].is_ascii_alphabetic() && &b[1..] == b":\\")
        .then(|| format!("\\\\.\\{}:", b[0] as char))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        assert_eq!(answer(&[Try::Done]), Ok(()));
        assert_eq!(
            answer(&[Try::Vetoed, Try::Vetoed, Try::Vetoed]),
            Err(IN_USE)
        );
        assert_eq!(
            answer(&[Try::Vetoed, Try::Vetoed, Try::Failed]),
            Err(NO_LET_GO)
        );
        assert_eq!(answer(&[]), Err(NO_LET_GO));
        assert_eq!(volume_path("E:\\").as_deref(), Some("\\\\.\\E:"));
        assert_eq!(volume_path("E:"), None);
        assert_eq!(volume_path("\\\\?\\Volume{x}\\"), None);
    }
}
