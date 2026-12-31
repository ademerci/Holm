//! The stable error codes of transfers, streams and calls (`storage.md` S10, SET-023).

/// Exactly the nine codes of SET-023; a code never changes its meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// Could not reach the relay.
    R01,
    /// The other side did not come to the relay in time.
    R02,
    /// The connection dropped, was reset or closed.
    R03,
    /// The encrypted data did not check out.
    C01,
    /// Unexpected data from the other side.
    P01,
    /// An inbox or another server answered with a status or could not be reached.
    I01,
    /// A file on this computer: no rights or disk full.
    F01,
    /// The screen could not be captured.
    S01,
    /// Anything else.
    X00,
}

impl ErrorCode {
    pub const ALL: [ErrorCode; 9] = [
        Self::R01,
        Self::R02,
        Self::R03,
        Self::C01,
        Self::P01,
        Self::I01,
        Self::F01,
        Self::S01,
        Self::X00,
    ];

    /// The code as it is shown and logged, for example `HM-R01`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::R01 => "HM-R01",
            Self::R02 => "HM-R02",
            Self::R03 => "HM-R03",
            Self::C01 => "HM-C01",
            Self::P01 => "HM-P01",
            Self::I01 => "HM-I01",
            Self::F01 => "HM-F01",
            Self::S01 => "HM-S01",
            Self::X00 => "HM-X00",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_distinct_codes() {
        let mut s: Vec<_> = ErrorCode::ALL.iter().map(|c| c.as_str()).collect();
        s.sort();
        s.dedup();
        assert_eq!(s.len(), 9);
        assert!(s.iter().all(|c| c.len() == 6 && c.starts_with("HM-")));
    }
}
