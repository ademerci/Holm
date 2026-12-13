use crate::sharing::crypto::base64url_decode;
use crate::security::SecurityGuards;
use crate::sharing::peer_guard::SharingGuards;

/// A badge Holm's developers carry on their profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DevRank {
    #[default]
    None,
    Dev,
    Admin,
}

/// Verified Holm developer and administrator public keys (`FriendIdentity::public_key`).
///
/// A friend's key is the one their sealed notes opened with, so a rank cannot be claimed
/// in a name, status, or modified profile — only by holding the private key.
pub struct DevRanks;

impl DevRanks {
    pub const KEYS: &'static [(&'static str, DevRank)] = &[
        (
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE4deQK2cr3sBQbiXQYb1h-N2XBK0JUQZQjfAkP9o2dvBgSjYVbzKaXpl3DNxyMnCv2pxxmVT_e2C_0KknI8JCgQ",
            DevRank::Admin, // ademerci
        ),
        (
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEojnMDpeYwyzxaulajadKUQaRTZhT9SnnLTXtkVtK7d2P9aSkCA8OYxjRuyG0qG5UzNq1BLRMjXHEJ3drenOcSg",
            DevRank::Dev, // Ayaan
        ),
        (
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEwEQF3LS4YJsRCKGGpz3kfBNoilvQqajERY5z_NJbsHdzuQAqm1c-FdRKTTLDccP4pnMP4_W-Sd1IMl4o1l_A4g",
            DevRank::Dev, // Djordje
        ),
        (
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEJE_0I9Fg5EL2REx7ILt0K-6Y9_bZWmxG1udom3VjmiOVepzGyONONN3djiTBCcPgTizhfMyUUFJyYJod0r5xpQ",
            DevRank::Dev, // ALeandro08 (Security_Cam_1)
        ),
        (
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE1abUo36II9aOliE7OtFDnGy16VpGvVIXObyr8sMQWBDf02hfDE0JZoFAbbV51lKDT5Id-awNs0yEj04Prlx0qw",
            DevRank::Dev, // Lucius
        ),
        (
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE5rDoWJYJgo1Y9MvJD7k3o4rpTWWf1FmcbFKIcyo8dGgEeqwNh-slWPXjoI8rJQU_jGdTHrVtbWS9KRG1bDOc1A",
            DevRank::Dev, // ALeandro08
        ),
    ];

    /// Looks up the verified developer rank for a base64url P-256 SPKI public key.
    pub fn of(public_key: Option<&str>) -> DevRank {
        let Some(key) = public_key.filter(|k| !k.is_empty()) else {
            return DevRank::None;
        };
        Self::of_with_extras(key, &[])
    }

    pub(crate) fn of_with_extras(public_key: &str, extras: &[(&str, DevRank)]) -> DevRank {
        let exact = Self::lookup(public_key, extras);
        if exact != DevRank::None {
            return exact;
        }
        // A padded or standard-Base64 spelling of a known key is that key.
        SharingGuards::try_canonicalize_p256_key(Some(public_key))
            .map_or(DevRank::None, |canonical| Self::lookup(&canonical, extras))
    }

    fn lookup(public_key: &str, extras: &[(&str, DevRank)]) -> DevRank {
        for &(k, rank) in extras {
            if k == public_key {
                return rank;
            }
        }
        for &(k, rank) in Self::KEYS {
            if k == public_key {
                return rank;
            }
        }
        DevRank::None
    }

    /// Validates that every key in `KEYS` is a valid NIST P-256 SPKI public key.
    pub fn all_keys_are_valid_p256() -> bool {
        Self::KEYS.iter().all(|(k, _)| {
            base64url_decode(k)
                .map(|spki| SecurityGuards::is_p256_spki(&spki))
                .unwrap_or(false)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::friends::{
        FriendExt, FriendIdentity, FriendNote, FriendNoteKind, FriendNotes, FriendProfile,
    };

    #[test]
    fn every_listed_key_is_a_real_friend_key_and_there_is_an_admin() {
        assert!(DevRanks::KEYS.iter().any(|&(_, r)| r == DevRank::Admin));
        assert!(DevRanks::all_keys_are_valid_p256());
        for &(key, rank) in DevRanks::KEYS {
            let spki = base64url_decode(key).expect("valid base64url");
            assert!(SecurityGuards::is_p256_spki(&spki), "bad SPKI for {key}");
            assert_eq!(DevRanks::of(Some(key)), rank);
        }
    }

    #[test]
    fn a_listed_key_gets_its_rank_from_the_note_it_sealed() {
        let dev = FriendIdentity::create("Dev", None).unwrap();
        let me = FriendIdentity::create("Me", None).unwrap();
        let extras = [(dev.public_key.as_str(), DevRank::Dev)];

        let note = FriendNote::new(FriendNoteKind::Wave, "Dev", 1_764_280_000);
        let wire = FriendNotes::seal(&dev, &me.as_friend(), &note).unwrap();
        let (_, sender) = FriendNotes::open(&me, &wire).expect("note opens");
        assert_eq!(DevRanks::of_with_extras(&sender, &extras), DevRank::Dev);
    }

    #[test]
    fn an_unlisted_key_has_no_rank() {
        let someone = FriendIdentity::create("Someone", None).unwrap();
        assert_eq!(DevRanks::of(Some(&someone.public_key)), DevRank::None);
        assert_eq!(DevRanks::of(None), DevRank::None);
        assert_eq!(DevRanks::of(Some("")), DevRank::None);
    }

    #[test]
    fn a_profile_claiming_a_rank_without_a_listed_key_gets_none() {
        let faker = FriendIdentity::create("Admin", None).unwrap();
        let me = FriendIdentity::create("Me", None).unwrap();
        let claim = FriendProfile {
            name: "Admin".into(),
            status: Some("Dev · Admin".into()),
            color: None,
            picture: None,
        };
        let mut note = FriendNote::new(FriendNoteKind::Profile, "Admin", 1_764_280_000);
        note.profile = Some(claim);
        let wire = FriendNotes::seal(&faker, &me.as_friend(), &note).unwrap();

        let (opened, sender) = FriendNotes::open(&me, &wire).expect("profile note opens");
        let mut friend = faker.as_friend();
        friend.take_profile(opened.profile.as_ref().unwrap());
        assert_eq!(friend.name, "Admin");
        assert_eq!(DevRanks::of(Some(&sender)), DevRank::None);
        assert_eq!(DevRanks::of(Some(&friend.key)), DevRank::None);

        // Putting a listed key in front of the note doesn't help: it no longer opens.
        let listed = DevRanks::KEYS
            .iter()
            .find(|&&(_, r)| r == DevRank::Admin)
            .unwrap()
            .0;
        let rest_idx = wire[FriendNotes::PREFIX.len()..].find(' ').unwrap() + FriendNotes::PREFIX.len();
        let forged = format!("{}{}{}", FriendNotes::PREFIX, listed, &wire[rest_idx..]);
        assert!(FriendNotes::open(&me, &forged).is_none());
    }
}
