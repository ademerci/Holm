//! The vectors of `crypto.md` *Tests* (CRY-036): `formats-identity.md`, `formats-notes.md` 7, `formats-files.md` 12,
//! `formats-channel.md`, `formats-account.md` 2.3 and 3.4, `formats-neighbours.md` 5.2. Test keys only, no network.

use crate::channel::reconnect_of;
use crate::identity::own_inbox_valid;
use crate::*;
use holm_base::base64;
use std::io::Cursor;
use zeroize::Zeroizing;

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}
fn hex32(s: &str) -> [u8; 32] {
    hex(s).try_into().unwrap()
}
fn up(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}
fn n(a: u8) -> [u8; 12] {
    std::array::from_fn(|i| a + i as u8)
}

const D_A: &str = "8C79571E3614178B847D0EFD939967E5676AACE497F675CE26EBA30F73582567";
const D_B: &str = "C97FA0295D0C300484E4F8F281E5C6F7BF007E0BA817A514946C3B3D58B9AD60";
const K1: &str = "308187020100301306072A8648CE3D020106082A8648CE3D030107046D306B02010104208C79571E3614178B847D0EFD939967E5676AACE497F675CE26EBA30F73582567A1440342000456DC4B3AEA96ED5F5E9422C8997D46BE7487A1EE9A784564BF360AEAC545A9EA9EFB6C63C0D2E75F1F549CA8145182C5E297DC14A1E41D365F4D1D218E8335B5";
const K1_B64: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgjHlXHjYUF4uEfQ79k5ln5WdqrOSX9nXOJuujD3NYJWehRANCAARW3Es66pbtX16UIsiZfUa+dIeh7pp4RWS/NgrqxUWp6p77bGPA0udfH1ScqBRRgsXil9wUoeQdNl9NHSGOgzW1";
const P1: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ";
const P4: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEFsJKwAEz0F1yHLivRKOq8eXdGBNaH71PSaRAYV43nl_gSaz3ukFTRLbaX6XrIN4WDfONtGbiPM5KwYThKxiIEQ";
const P7: &str = "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAEtaAUK339PhjAcv0TTa4zvaXsQXD0Uy4ORe-J51CkEHui8CGfFhFVG96SUhjBOWtCOkvyUZOmn38w0ma6jASwXNAH2uZ2MIFV0mWB0ItJofu1wlReYlpe4i7QcQ2d1jt6";
const R2: &str = "wnf-w5ldl65a5wszbikvrhuwqfsoly";
const BEN_INBOX: &str = "wnf-pid7whbfy3q43onp4fssuvfqbe";

/// The PKCS#8 of a scalar in the 138-byte form, built from its parts.
fn pkcs8(d: &[u8; 32]) -> Vec<u8> {
    let point = prim::p256_public(d).unwrap();
    [
        hex(&K1[..72]),
        d.to_vec(),
        hex("A144034200"),
        point.to_vec(),
    ]
    .concat()
}
fn identity(d: &str, inbox: &str) -> Identity {
    Identity::from_pkcs8(&pkcs8(&hex32(d)), inbox).unwrap()
}
fn ann() -> Identity {
    identity(D_A, R2)
}
fn ben() -> Identity {
    identity(D_B, BEN_INBOX)
}

// ---- formats-identity.md 2.1: F2, K1 to K13 ----

#[test]
fn k1_read_write_and_base64() {
    let k1 = hex(K1);
    let id = Identity::from_pkcs8(&k1, R2).unwrap();
    assert_eq!(id.d(), &hex32(D_A));
    assert_eq!(&id.to_pkcs8().expose()[..], &k1[..]);
    assert_eq!(base64::decode(K1_B64).unwrap(), k1);
    // CRY-005: the base64 form of the account reads to the same key on both systems.
    assert_eq!(
        Identity::from_pkcs8(&base64::decode(K1_B64).unwrap(), R2)
            .unwrap()
            .public_text()
            .as_str(),
        P1
    );
}

#[test]
fn k2_to_k4_wider_shapes_read_and_write_back_as_k1() {
    let (k1, da) = (hex(K1), hex(D_A));
    let tail70 = &k1[68..];
    let k2 = [
        hex("3041020100301306072A8648CE3D020106082A8648CE3D030107042730250201010420"),
        da.clone(),
    ]
    .concat();
    let k3 = [
        hex("308193020100301306072A8648CE3D020106082A8648CE3D030107047930770201010420"),
        da.clone(),
        hex("A00A06082A8648CE3D030107"),
        tail70.to_vec(),
    ]
    .concat();
    let k4 = [
        hex("304D020100301306072A8648CE3D020106082A8648CE3D030107043330310201010420"),
        da.clone(),
        hex("A00A06082A8648CE3D030107"),
    ]
    .concat();
    for (k, len) in [(k2, 67), (k3, 150), (k4, 79)] {
        assert_eq!(k.len(), len);
        let id = Identity::from_pkcs8(&k, R2).unwrap();
        assert_eq!(&id.to_pkcs8().expose()[..], &k1[..]);
    }
}

#[test]
fn k5_to_k13_refused() {
    let k1 = hex(K1);
    let changed = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut k = k1.clone();
        f(&mut k);
        k
    };
    let pb = prim::p256_public(&hex32(D_B)).unwrap();
    let refused = [
        changed(&|k| k[26] = 0x01),
        changed(&|k| k[36..68].fill(0)),
        changed(&|k| {
            k[36..68].copy_from_slice(&hex(
                "FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551",
            ))
        }),
        changed(&|k| k.push(0)),
        changed(&|k| k[73..].copy_from_slice(&pb)),
        changed(&|k| k.extend([0u8; 375])),
        changed(&|k| k[5] = 1),
        [
            hex("308186020100301306072A8648CE3D020106082A8648CE3D030107046C306A020101041F"),
            hex(D_A)[1..].to_vec(),
            k1[68..].to_vec(),
        ]
        .concat(),
        changed(&|k| {
            k[2] = 0x89;
            k.extend([0xA0, 0x00]);
        }),
    ];
    for (i, k) in refused.iter().enumerate() {
        assert_eq!(
            Identity::from_pkcs8(k, R2).err(),
            Some(CryptoError::Refused),
            "K{}",
            i + 5
        );
    }
}

#[test]
fn leading_zero_scalar_written_as_138_bytes() {
    let mut d = [0u8; 32];
    d[1..].copy_from_slice(&hex(D_A)[1..]);
    let id = Identity::from_pkcs8(&pkcs8(&d), R2).unwrap();
    assert_eq!(id.to_pkcs8().expose().len(), 138);
    assert_eq!(id.to_pkcs8().expose()[36], 0);
}

#[test]
fn r7_own_inbox_rule() {
    assert!(Identity::from_pkcs8(&hex(K1), "abc").is_err());
    assert!(Identity::from_pkcs8(&hex(K1), "wnf-w5ldl65a5wszbikvrhuwqfsol1").is_err());
    assert!(own_inbox_valid(R2));
    assert!(!own_inbox_valid("wnf-W5ldl65a5wszbikvrhuwqfsoly"));
    assert!(!own_inbox_valid(&format!("{R2}\n")));
}

// ---- 3: F3, P1 to P13 ----

#[test]
fn p_vectors() {
    let id = ann();
    assert_eq!(id.public_text().as_str(), P1);
    assert_eq!(KeyText::parse(P1).unwrap().as_str(), P1);
    assert_eq!(KeyText::parse(&format!("{P1}==")).unwrap().as_str(), P1);
    assert_eq!(
        KeyText::parse(&format!("{}==", P1.replace('-', "+").replace('_', "/")))
            .unwrap()
            .as_str(),
        P1
    );
    assert_eq!(ben().public_text().as_str(), P4);
    let refused = [
        "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQA",
        "MDkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDIgADVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeo",
        P7,
        "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tA",
        "MFwwDQYJKoZIhvcNAQEBBQADSwAwSAJBAMHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcECAwEAAQ",
        "not a key",
        "",
        "   ",
    ];
    for r in refused {
        assert!(KeyText::parse(r).is_err(), "{r}");
    }
    assert!(KeyText::parse(&"A".repeat(201)).is_err());
    let p12 = "MIIBSzCCAQMGByqGSM49AgEwgfcCAQEwLAYHKoZIzj0BAQIhAP____8AAAABAAAAAAAAAAAAAAAA________________MFsEIP____8AAAABAAAAAAAAAAAAAAAA_______________8BCBaxjXYqjqT57PrvVV2mIa8ZR0GsMxTsPY7zjw-J9JgSwMVAMSdNgiG5wSTamZ44ROdJreBn36QBEEEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9QIhAP____8AAAAA__________-85vqtpxeehPO5ysL8YyVRAgEBA0IABFbcSzrqlu1fXpQiyJl9Rr50h6HumnhFZL82CurFRanqnvtsY8DS518fVJyoFFGCxeKX3BSh5B02X00dIY6DNbU";
    assert!(KeyText::parse(p12).is_err());
}

// ---- 4: F4, R1 to R3; F1 ----

#[test]
fn r_vectors_tokens_and_inbox() {
    let v2 = ann().read_token();
    assert_eq!(
        std::str::from_utf8(v2.expose()).unwrap(),
        "v9b7Gd9DzGukedWNRD2RR54Aoer9FUUIkVB3LfL10JE"
    );
    assert_eq!(inbox_of("v9b7Gd9DzGukedWNRD2RR54Aoer9FUUIkVB3LfL10JE"), R2);
    let old = identity(D_A, "wnf-abcdefghijklmnopqrstuvwxyz");
    assert_eq!(
        std::str::from_utf8(old.read_token().expose()).unwrap(),
        "YW5QxXpuqDX0qDXIKb3JCCOtZXMbWB2GMuuUXm9ideM"
    );
    assert_eq!(old.inbox(), "wnf-abcdefghijklmnopqrstuvwxyz");
}

#[test]
fn generate_makes_a_v2_identity_that_reads_back() {
    let id = Identity::generate().unwrap();
    assert!(own_inbox_valid(id.inbox()));
    assert_eq!(
        inbox_of(std::str::from_utf8(id.read_token().expose()).unwrap()),
        id.inbox()
    );
    let again = Identity::from_pkcs8(id.to_pkcs8().expose(), id.inbox()).unwrap();
    assert_eq!(again.public_text(), id.public_text());
    assert_ne!(
        Identity::generate().unwrap().public_text(),
        id.public_text()
    );
}

// ---- 5: N1, H1; formats-files C1, C2, G2 ----

#[test]
fn n1_note_key_both_ways() {
    let (da, db) = (hex32(D_A), hex32(D_B));
    let (pa, pb) = (
        prim::p256_public(&da).unwrap(),
        prim::p256_public(&db).unwrap(),
    );
    let (zab, zba) = (
        prim::p256_ecdh(&da, &pb).unwrap(),
        prim::p256_ecdh(&db, &pa).unwrap(),
    );
    assert_eq!(
        up(&zab[..]),
        "9CC8500DF8AA061BD4D27941229EAEB3B3947B8C255DB668E35FDE2AACCD7AB5"
    );
    assert_eq!(zab, zba);
    assert_eq!(
        up(&prim::sha256(&[b"WinNotch friends v1", &zab[..]])),
        "4EE1635FC90B402EDB72634522247AA999A066A81405F94C88192458EA699E7B"
    );
}

#[test]
fn h1_and_files_c1_chat_keys() {
    let mut k = [0u8; 32];
    prim::hkdf(
        &hex32(D_A),
        Some(b"Holm-ChatStore-v1"),
        P1.as_bytes(),
        &mut k,
    )
    .unwrap();
    assert_eq!(
        up(&k),
        "C70F50DE4ECA8D6191BA34A8FA8D57292BD8FE18A808F85B1F18904250A3AF90"
    );
    let files_k1 = Identity::from_pkcs8(&pkcs8(&[0x11; 32]), R2).unwrap();
    assert_eq!(
        files_k1.public_text().as_str(),
        "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEAhfmF_C2RDkoJ4-WmZ5pojpPLBUr321s32bluAKC1O0ZSn3ry5dxLS3aPKhaqHZaVvRfx1hZllLyiXxlMG5XlA"
    );
    prim::hkdf(
        &[0x11; 32],
        Some(b"Holm-ChatStore-v1"),
        files_k1.public_text().as_str().as_bytes(),
        &mut k,
    )
    .unwrap();
    assert_eq!(
        up(&k),
        "5EACCDAD1E6D049D6272C12973914C4207EBA3E1AF39F3731B3A958662818267"
    );
}

const C2_B64: &str = "AAECAwQFBgcICQoL5HbB/NY8bM106lwIaN9kKr4NLnLM4GwsTQQ4BrJU47hHnYvU8LNFMMi5zLoGoIcAu3nrXY+uHJpXlD6bQM7A3SOhnWKcRhcLq9KcBtqI\
HFoLTeKIPX+OX1Uqwtmd0lfVQg8sN8C3n8L/5SewuL23Dz3yEHPgFb0k7ElhxL6VTJt1/c9FzQON5kXRXUoiKUNB65i7z6E88QuP2yGmliKLc62kbBF1qbKf\
wZyqJx+NQ15zjpsn4eC1nTTj+BNX9V5DfMQXYvE6mvUkiVdPekHdcx0J5grO83Bj6BpqacMO0JKOmt+TkNPGLVPbDOG0wjXSoNipdtZPIZIZNu0uaBHv0DJi\
t0hmSDfxKggDMhk7RptbXMjXihf3xiTmOcXINOu1xD+y7Pz4n5sRpGmf42r5VWk4PfbQueF5MaqGQDTAnKGs2lQU/rKjhYfD7NkYSSG3yr9rYuF9y0hN+g2Q\
X/3hHHyBYzu6AgFnExHF7uEaghuUhei6MaURJDpDw2ueC6F4gpQXJ+53Qn3OsWqA4xH2POJImH5ydgIaehtm7BpUUHlcTyPfTojVnXN+KNJcRjyZ3PAkOJ/a\
SMB/nPK12YU9Z90QWjrVgZBAKEm7NXjbHKlKJhdi18xKU21u2g0IN0Z184TZV5tAnyEcw6JjCzV5jeSDNnQQCAamWOMHvGIzzw==";

fn files_k1() -> Identity {
    Identity::from_pkcs8(&pkcs8(&[0x11; 32]), R2).unwrap()
}

#[test]
fn files_c2_sealed_chats() {
    let id = files_k1();
    let k = id.public_text().as_str();
    let plain = format!(
        "{{\"Chats\":{{\"{k}\":[{{\"Id\":\"m1\",\"Mine\":true,\"Text\":\"Hi\",\"Sent\":1798000000,\"State\":\"Sent\",\"MyReaction\":null,\"TheirReaction\":null,\"Gif\":null,\"SenderKey\":null,\"SenderName\":null,\"GroupReactions\":null,\"Edited\":false}}]}},\"Unread\":{{\"{k}\":0}},\"Groups\":[],\"LeftGroups\":[]}}"
    );
    let file = seal::seal_chats_with(id.chat_file_key(), plain.as_bytes(), n(0)).unwrap();
    assert_eq!(file, [&b"HMC1\n"[..], C2_B64.as_bytes()].concat());
    assert_eq!(
        hex::lower(&sha256(&[&file])),
        "ee64e40dfc23794991c0e672effdaac03ce2f493c77b03f3ceaa8c922a5d4e7c"
    );
    assert_eq!(
        open_chats(id.chat_file_key(), &file).unwrap(),
        plain.as_bytes()
    );
    // A trailing newline opens (CRY-035); a changed bit does not; short and bad Base64 are damaged.
    assert!(open_chats(id.chat_file_key(), &[&file[..], b"\r\n"].concat()).is_ok());
    let mut bad = base64::decode(C2_B64).unwrap();
    bad[40] ^= 1;
    let bad = [&b"HMC1\n"[..], base64::encode(&bad).as_bytes()].concat();
    assert_eq!(
        open_chats(id.chat_file_key(), &bad).err(),
        Some(CryptoError::WrongKey)
    );
    assert_eq!(
        open_chats(id.chat_file_key(), b"HMC1\nAAECAwQFBgcICQoL").err(),
        Some(CryptoError::Damaged)
    );
    assert_eq!(
        open_chats(id.chat_file_key(), b"HMC1\n!!!!").err(),
        Some(CryptoError::Damaged)
    );
    assert_eq!(
        open_chats(ann().chat_file_key(), &file).err(),
        Some(CryptoError::WrongKey)
    );
    // A fresh nonce at every save.
    assert_ne!(
        seal_chats(id.chat_file_key(), b"{}").unwrap(),
        seal_chats(id.chat_file_key(), b"{}").unwrap()
    );
}

#[test]
fn files_g2_sealed_gif() {
    let id = files_k1();
    let gk = gif_key(id.chat_file_key());
    let mut k = [0u8; 32];
    let mut ck = [0u8; 32];
    prim::hkdf(
        &[0x11; 32],
        Some(b"Holm-ChatStore-v1"),
        id.public_text().as_str().as_bytes(),
        &mut ck,
    )
    .unwrap();
    prim::hkdf_expand(&ck, b"Holm-GifCache-v1", &mut k).unwrap();
    assert_eq!(
        hex::lower(&k),
        "198df2b02043b451c0a61c15056c5a31dbc2ef1fa9eb929f0f161455f97d181c"
    );
    let name = "93D7889A7E8C82543E6BFA380389FBF2.gif";
    let file = seal::seal_gif_with(&gk, name, b"GIF89a", n(0x50)).unwrap();
    assert_eq!(
        hex::lower(&file),
        "484d47310a505152535455565758595a5bfba1975cf387c3869a5735f45d75e42f71183476c3a9"
    );
    assert_eq!(open_gif(&gk, name, &file).unwrap(), b"GIF89a");
    assert_eq!(
        open_gif(&gk, "93D7889A7E8C82543E6BFA380389FBF3.gif", &file).err(),
        Some(CryptoError::WrongKey)
    );
    assert_eq!(
        open_gif(&gk, name, b"GIF89a").err(),
        Some(CryptoError::Damaged)
    );
    assert_eq!(
        open_gif(&gif_key(ann().chat_file_key()), name, &file).err(),
        Some(CryptoError::WrongKey)
    );
}

// ---- 2.3 and formats-files 4.3: F10, S1 to S4, files S1, S2, T1 ----

#[test]
fn identity_s1_to_s4() {
    let key = LocalKey::from_bytes(std::array::from_fn(|i| 0x20 + i as u8));
    let s1 = seal::seal_local_with(&key, Purpose::FriendsKey, &[1, 2, 3], n(0x40)).unwrap();
    assert_eq!(
        up(&s1),
        "01404142434445464748494A4B6D29C8F56CFD14BFFA7A565BC1F49A5FC356BE"
    );
    assert_eq!(
        open_local(&key, Purpose::FriendsKey, &s1).unwrap().expose(),
        &[1, 2, 3]
    );
    let mut s2 = s1.clone();
    s2[0] = 2;
    assert_eq!(
        open_local(&key, Purpose::FriendsKey, &s2).err(),
        Some(CryptoError::Damaged)
    );
    let mut s3 = s1.clone();
    *s3.last_mut().unwrap() ^= 1;
    assert_eq!(
        open_local(&key, Purpose::FriendsKey, &s3).err(),
        Some(CryptoError::WrongKey)
    );
    let s4 = [&[1u8][..], &[0u8; 27]].concat();
    assert_eq!(
        open_local(&key, Purpose::FriendsKey, &s4).err(),
        Some(CryptoError::Damaged)
    );
    assert!(base64::decode("AQID-A==").is_none()); // S5: not standard Base64, cannot be opened
}

#[test]
fn files_s1_s2_t1_and_purposes() {
    let l1 = LocalKey::from_bytes([0x42; 32]);
    let s1 = seal::seal_local_with(
        &l1,
        Purpose::FriendsKey,
        files_k1().to_pkcs8().expose(),
        n(0x20),
    )
    .unwrap();
    assert_eq!(
        base64::encode(&s1),
        "ASAhIiMkJSYnKCkqKwhjQIR2sjJvhoVAJGmhetECF8QB5emfLLfgVUG3BA30QG5F/8VjxwWbHc9XPfqX58fcVEMTGMOO06bxstvy54YbulxooyXYdGIerGdTdMTuzoYzqTTQq2+uSk+QJju3Z/fwJMTdypbI7x+c7aTVYK1c2Azl4XD+An92y9V+kmVZtJ1NgK1WijLso/vODXnmMMTiZdkPOTnCdDc="
    );
    let s2 = seal::seal_local_with(&l1, Purpose::Account, b"hello", n(0x30)).unwrap();
    assert_eq!(
        base64::encode(&s2),
        "ATAxMjM0NTY3ODk6O0ht+q7XupN557v1izO6RUdzeqaC4Q=="
    );
    let list = br#"[{"Id":"00000000000000000000000000000001","Title":"Example","Account":"test@example.com","Secret":"JBSWY3DPEHPK3PXP","Digits":6,"Period":30,"Algorithm":"SHA1"}]"#;
    let t1 = seal::seal_local_with(&l1, Purpose::TotpStore, list, n(0x40)).unwrap();
    assert_eq!(
        format!("HOLMTOTP1.{}", base64::encode(&t1)),
        "HOLMTOTP1.AUBBQkNERUZHSElKS20hmbL6Jf3WV9TOJOSQVqh2PUn+faPCylrfT81GYi9hchR28Jrds3T549TEoyJ6H8V3MWC+JWolSt8CWPyjRwc7shBaKoOy4aHb1QR00mCt13zSawTtpBZwOU91ht5kS3Fbz6FSxaHpuFo/IRKUMcEyIzS4o86HV0wD0Br48lgk6NcelgBpGiDfFjOjz94jj8fbXwJa1vVpuw9DsJFk/+4LT0/fwfTFWNsDq/iIZ+Zy"
    );
    // A value sealed for one purpose never opens for another (D, a test per pair).
    let all = [Purpose::FriendsKey, Purpose::Account, Purpose::TotpStore];
    for a in all {
        let sealed = seal_local(&l1, a, b"x").unwrap();
        for b in all {
            assert_eq!(open_local(&l1, b, &sealed).is_ok(), a == b);
        }
    }
    assert_eq!(
        open_local(&LocalKey::from_bytes([0x43; 32]), Purpose::Account, &s2).err(),
        Some(CryptoError::WrongKey)
    );
}

// ---- formats-notes.md 7: F6, F7 ----

const V1_JSON: &str = r#"{"K":"chat","F":"Ann","T":1798358400,"S":null,"C":null,"R":null,"A":null,"U":null,"O":null,"P":null,"M":"SGkg8J+Riw==","I":"0f8fad5bd9cb469fa16570867728950e","Y":null,"V":null,"W":null,"Z":null,"Q":null,"G":null,"X":null,"D":null,"N":null,"H":null,"J":"AAECAwQFBgcICQoL","B":"holm","E":null}"#;
const V1: &str = "wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ EBESExQVFhcYGRobvLK6_8ZsSQmaYdFICru1Xz7DsqYzSys5SVTBpcrOM2X91u2pKjw9ACui7ijZho8BChdiI-F0MtOvoSdZzWzGKr31m2ZUc9ues1A2mdJ0KnS3IdZHZpdQs_0DShsOSK8wCPZD76fCXMq1YvSMjRIpsYfhTYiujEzChLnhQDznW_beHW74UHDZcrirhz4qufFcwjrcv08K0E3XCtFs62h8-Q3RED6bhQ1TUPzUT74eaULCkVbN4zx82iiSxaEO7laPI5biQA3nUG3So-gsLPLJjJhX_Yqa4EG3l2QvY2EK28IWEAdXDNNPHNezWXyWVM5ybXsfxUG2za8pAB5UvCLpalhVz1qtwPezaWkCOUQSr7HnjXGcw0FIQEutM2nhljfNsxsXVyy5_hyCzKNmh5PZH3NlNg";
const V2: &str = "wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ EBESExQVFhcYGRobmRZlkcAIGn1QhSH7ltG-4z7DsqYzSys5SVTBpcrOM2X91u2pKjw9ACui7ijZho8BChdiI-F0MtOvoSdZzWzGKr31m2ZUc9ues1A2mdJ0KnS3IdZHZpdQs_0DShsOSK8wCPZD76fCXMq1YvSMjRIpsYfhTYiujEzChLnhQDznW_beHW74UHDZcrirhz4qufFcwjrcv08K0E3XCtFs62h8-Q3RED6bhQ1TUPzUT74eaULCkVbN4zx82iiSxaEO7laPI5biQA3nUG3So-gsLPLJjJhX_Yqa4EG3l2QvY2EK28IWEAdXDNNPHNezWXyWVM5ybXsfxUG2za8pAB5UvCLpalhVz1qtwPezaWkCOQgmgpiI7kTvvyFHTG6DQCqP8TnVn0xBGTk";

#[test]
fn notes_v1_v2_seal_open_and_replay_ids() {
    let (a, b) = (ann(), ben());
    let to_b = KeyText::parse(P4).unwrap();
    let v1 = note::seal_note_with(
        Suite::Suite1,
        &a,
        &to_b,
        BEN_INBOX,
        V1_JSON.as_bytes(),
        n(0x10),
    )
    .unwrap();
    assert_eq!(v1, V1);
    assert_eq!(v1.len(), 554);
    let (sender, json) = open_note(Suite::Suite1, &b, V1).unwrap();
    assert_eq!((sender.as_str(), &json[..]), (P1, V1_JSON.as_bytes()));
    let v2_json = V1_JSON.replace(r#""J":"AAECAwQFBgcICQoL""#, r#""J":null"#);
    assert_eq!(
        note::seal_note_with(
            Suite::Suite1,
            &a,
            &to_b,
            BEN_INBOX,
            v2_json.as_bytes(),
            n(0x10)
        )
        .unwrap(),
        V2
    );
    assert_eq!(
        open_note(Suite::Suite1, &b, V2).unwrap().1,
        v2_json.as_bytes()
    );
    assert_eq!(
        replay_id(V1, Some("AAECAwQFBgcICQoL")),
        "n:AAECAwQFBgcICQoL"
    );
    assert_eq!(
        replay_id(V2, None),
        "h:OuW7UGgybuBXByO5p3bC38VHbufEy6ybAppsHzyeeuk"
    );
    // The padded form gives the same id, so ids of old Holm match.
    let sealed_len = V2.rsplit(' ').next().unwrap().len();
    let padded = format!("{V2}{}", "=".repeat((4 - sealed_len % 4) % 4));
    assert_ne!(padded, V2);
    assert_eq!(
        replay_id(&padded, None),
        "h:OuW7UGgybuBXByO5p3bC38VHbufEy6ybAppsHzyeeuk"
    );
    // An own note: the own key twice, the own inbox.
    let own = seal_note(Suite::Suite1, &a, a.public_text(), a.inbox(), b"{}").unwrap();
    assert_eq!(open_note(Suite::Suite1, &a, &own).unwrap().1, b"{}");
}

#[test]
fn notes_refusals_are_one_kind() {
    let (a, b) = (ann(), ben());
    // R1: opened with Ann's inbox as AAD (Ann is not the receiver).
    assert_eq!(
        open_note(Suite::Suite1, &a, V1).err(),
        Some(CryptoError::NotForUs)
    );
    assert_eq!(
        open_note(Suite::Suite1, &b, &format!("{V1} x")).err(),
        Some(CryptoError::NotForUs)
    ); // R2
    assert!(open_note(Suite::Suite1, &b, &format!("{V1}==")).is_ok()); // R4
    let other_inbox = identity(D_B, "wnf-abcdefghijklmnopqrstuvwxyz");
    assert_eq!(
        open_note(Suite::Suite1, &other_inbox, V1).err(),
        Some(CryptoError::NotForUs)
    );
    let mut changed = V1.to_owned();
    changed.replace_range(V1.len() - 3..V1.len() - 2, "A");
    let bad = [
        changed.as_str(),
        &V1[1..],
        &V1.replacen(P1, P7, 1),
        "wnf1 x y",
        &format!("wnf1 {P1} AAAA"),
        &format!("{V1}{}", "A".repeat(4096)),
    ];
    for t in bad {
        assert_eq!(
            open_note(Suite::Suite1, &b, t).err(),
            Some(CryptoError::NotForUs)
        );
    }
    // CRY-012: a bad note among good ones does not harm the good ones.
    let mixed = [V1, bad[0], V2, "wnf1 x y", V1];
    assert_eq!(
        mixed
            .iter()
            .filter(|t| open_note(Suite::Suite1, &b, t).is_ok())
            .count(),
        3
    );
    // W9: a note over 4,096 characters is TooLarge before anything is sent.
    let to_b = KeyText::parse(P4).unwrap();
    assert_eq!(
        seal_note(Suite::Suite1, &a, &to_b, BEN_INBOX, &[b'x'; 3000]).err(),
        Some(CryptoError::TooLarge)
    );
}

// ---- 7: F11 to F13 ----

#[test]
fn invite_v1_derivation_and_proof() {
    let keys = InviteKeys::derive("HOLM-7KQ2-X9XF-4M8P-2RTV").unwrap();
    assert_eq!(keys.inbox(), "holm-inv-ocw7qdbnubmygcgub5yz");
    assert_eq!(keys.proof(), "f76853d5ebfc73e2f0e2d40f5a585778");
    let mut stretched = [0u8; 32];
    prim::pbkdf2_sha256(
        b"HOLM-7KQ2-X9XF-4M8P-2RTV",
        b"Holm friend invite v2",
        600_000,
        &mut stretched,
    );
    assert_eq!(
        up(&stretched),
        "6F5855264C7C7C2C63821084542D29051DB9652A707AF0173E654EDC768712B7"
    );
    let mut card = [0u8; 32];
    prim::hkdf_expand(&stretched, b"key", &mut card).unwrap();
    assert_eq!(
        up(&card),
        "A3C04EE41C1B3BE556D6BEA14BDD7DDDD011A69634C77E3EB460DACA53D8445B"
    );
    assert!(proof_matches(&keys, "f76853d5ebfc73e2f0e2d40f5a585778"));
    assert!(!proof_matches(&keys, "F76853D5EBFC73E2F0E2D40F5A585778"));
    assert!(!proof_matches(&keys, "f76853d5ebfc73e2f0e2d40f5a585779"));
    assert!(!proof_matches(&keys, "f76853d5"));
    // Only the canonical text is derived.
    assert!(InviteKeys::derive("holm-7kq2-x9xf-4m8p-2rtv").is_none());
    assert!(InviteKeys::derive("HOLM-7KQ2-X9XF-4M8P-2RTU").is_none());
}

const F2_CODE: &str = "WNF1.eyJuIjoiTGVuYSIsInQiOiJ3bmYtdzVsZGw2NWE1d3N6YmlrdnJodXdxZnNvbHkiLCJrIjoiTUZrd0V3WUhLb1pJemowQ0FRWUlLb1pJemowREFRY0RRZ0FFVnR4TE91cVc3VjllbENMSW1YMUd2blNIb2U2YWVFVmt2ellLNnNWRnFlcWUtMnhqd05Mblh4OVVuS2dVVVlMRjRwZmNGS0hrSFRaZlRSMGhqb00xdFEifQ";
const CARD_V2: &str = "hinv1 AAECAwQFBgcICQoLRZ1LKypHMaTilJWgWdXKYrOJLJl9qix4Mdzyd_hxNk5LnBVe9GP6fvpKg_CXfqiAr2rotkG2N_ecOUwwEkxnJzImdfGJXxCTUbxx1ya3qPC_TVgLP6oAS_F12x15i35aXAWm1AQTqlHl06JE6vTqfXQxqG4jtoV2TFHzg7TJJ9d9xT5U_ZW7HlqRpZ38TAbj4yrPD8mNelQy0u-CtUjlsW0M6qirb1fDAOd3ykMAjR2qtgHJ3E0_q2-lgT24cWNmNxP2T0ZZ772r8G2momIm2RNZum6wXghBNLTlRuXrMGCPN1w1cGdCd3Fy8Z38wPOPPxrTt70fndWnpuboYgugpme9DIBc-FaCq0UvCJMbSn4jx3eS9GJedZXE";

#[test]
fn invite_cards_v2_and_refusals() {
    let keys = InviteKeys::derive("HOLM-7KQ2-X9XF-4M8P-2RTV").unwrap();
    let json = format!("{{\"C\":\"{F2_CODE}\",\"E\":1798416000}}");
    assert_eq!(
        invite::seal_card_with(&keys, json.as_bytes(), n(0)).unwrap(),
        CARD_V2
    );
    assert_eq!(open_card(&keys, CARD_V2).unwrap(), json.as_bytes());
    let other = InviteKeys::derive("HOLM-7KQ2-X9XF-4M8P-2RTW").unwrap(); // V6
    assert_eq!(open_card(&other, CARD_V2).err(), Some(CryptoError::NoCard));
    let mut v7 = CARD_V2.to_owned();
    v7.replace_range(20..21, if &CARD_V2[20..21] == "A" { "B" } else { "A" });
    for bad in [
        v7.as_str(),
        &CARD_V2.replacen("hinv1 ", "HINV1 ", 1),
        &format!("hinv1 {}", "A".repeat(39)),
        &format!("hinv1 {}", "A".repeat(4091)),
        &format!("hinv1 {}", "!".repeat(40)),
    ] {
        assert_eq!(open_card(&keys, bad).err(), Some(CryptoError::NoCard));
    }
    // V12 and V15 open here; holm-wire refuses `[]` and `null` (step 5).
    assert_eq!(
        open_card(&keys, "hinv1 AAECAwQFBgcICQoLzg_esymrZpLrRFIqBih6oZP2").unwrap(),
        b"[]"
    );
    assert_eq!(
        open_card(&keys, "hinv1 AAECAwQFBgcICQoLG9PMxI14_QAK4i4Ipg6A8KbeA9c").unwrap(),
        b"null"
    );
    assert!(seal_card(&keys, b"{}").unwrap().starts_with("hinv1 "));
}

#[test]
fn invite_finding_i1_to_i17() {
    let code = "HOLM-7KQ2-X9XF-4M8P-2RTV";
    let rows: [(&str, Option<&str>, Option<&str>); 15] = [
        ("holm 7kq2 x9xf 4m8p 2rtv", Some(code), Some(code)),
        ("Here: HOLM-7KQ2-X9XF-4M8P-2RTV!", Some(code), Some(code)),
        ("7kq2x9xf4m8p2rtv", Some(code), None),
        ("  7KQ2-X9XF 4M8P-2RTV  ", Some(code), None),
        ("HOLM7KQ2X9XF4M8P2RTV", Some(code), Some(code)),
        ("xHOLM-7KQ2-X9XF-4M8P-2RTV", None, None),
        ("HOLM-7KQ2-X9XF-4M8P-2RTVx", None, None),
        (
            "HOLM-OIL0-X9XF-4M8P-2RTV",
            Some("HOLM-0110-X9XF-4M8P-2RTV"),
            Some("HOLM-0110-X9XF-4M8P-2RTV"),
        ),
        ("HOLM-UUUU-X9XF-4M8P-2RTV", None, None),
        (
            "holm\t7kq2\u{A0}x9xf\u{2003}4m8p\n2rtv",
            Some(code),
            Some(code),
        ),
        ("HOLM--7KQ2-X9XF-4M8P-2RTV", Some(code), None),
        ("7KQ2\tX9XF4M8P2RTV", None, None),
        ("HOLM7KQ2X9XF4M8P2RT", None, None),
        ("HOLM-\u{212A}qq2-X9XF-4M8P-2RTV", None, None),
        (
            "7KQ2X9XF4M8P2RT\u{017F}",
            Some("HOLM-7KQ2-X9XF-4M8P-2RTS"),
            None,
        ),
    ];
    for (text, find, copied) in rows {
        assert_eq!(find_invite_code(text, false).as_deref(), find, "{text:?}");
        assert_eq!(
            find_invite_code(text, true).as_deref(),
            copied,
            "{text:?} copied"
        );
    }
    let long = format!("{code}{}", " ".repeat(10_001 - 24));
    assert_eq!(find_invite_code(&long, false), None);
    for t in ["", "   "] {
        assert_eq!(find_invite_code(t, false), None);
    }
    let made = new_invite_code().unwrap();
    assert_eq!(
        find_invite_code(&made, true).as_deref(),
        Some(made.as_str())
    );
    assert!(InviteKeys::derive(&made).is_some());
}

// ---- 8: F14, Y1 to Y6 ----

#[test]
fn safety_numbers() {
    let y1 = "30949 06327 79310 19969 67732 95804\n46755 53608 26267 32880 80434 71728";
    assert_eq!(safety_number(P1, P4).as_deref(), Some(y1));
    assert_eq!(safety_number(P4, P1).as_deref(), Some(y1));
    assert_eq!(safety_number(&format!("{P1}=="), P4).as_deref(), Some(y1));
    assert_eq!(safety_number(P1, P7), None);
    assert_eq!(y1.len(), 71);
    let y2 = "11728 03459 89600 15653 65157 65320\n72546 16729 63398 45738 10564 82657";
    assert_eq!(
        group_safety_number("g1", &[P4, P1, P1]).as_deref(),
        Some(y2)
    );
    let y4 = "98806 68734 13642 86609 90697 84026\n23173 81755 61766 56398 04704 72447";
    assert_eq!(
        group_safety_number("0123456789abcdef0123456789abcdef", &[P1, P4]).as_deref(),
        Some(y4)
    );
    assert_eq!(group_safety_number("g1", &[P1, P7]), None);
    let y6 = "95650 89112 86810 72415 92010 37865\n02646 50907 37824 82586 38207 48451";
    assert_eq!(group_safety_number("g1", &[P1]).as_deref(), Some(y6));
}

// ---- formats-channel.md 3 and 4: F15 ----

#[test]
fn channel_s1_to_s13() {
    let s: [u8; 16] = std::array::from_fn(|i| i as u8);
    let keys = channel_keys(ShareSecret::from_bytes(s).channel()).unwrap();
    assert_eq!(
        up(keys.key.expose()),
        "1650FD33AE80D3B084DE13954054A0AADF30B88C1274EE8EEBC42C2DA39BAD70"
    );
    assert_eq!(
        up(keys.meeting_token().unwrap()),
        "A7D6F4F7B951C242F30437EF2801029C824006A3304B14AE0EC9ED7E800FC3E8"
    );
    let ff = channel_keys(ShareSecret::from_bytes([0xFF; 16]).channel()).unwrap();
    assert_eq!(
        up(ff.key.expose()),
        "75B39275C96D2F0E8360EEC9D5B5788CB44C1BD614ED963B589625A35A76958F"
    );
    assert_eq!(
        up(ff.meeting_token().unwrap()),
        "7C47618EC52E769D77A4DAEF497116D4D296798CAF346067F1A17987BBD07DD8"
    );
    let share = ShareSecret::from_bytes(s);
    let rows = [
        (
            ReconnectKind::Stream,
            1,
            "D106B8D7FD0DBED3ED6073952D9DD105C0FA11DCE9104F79ED4CC6BC8683BD80",
        ),
        (
            ReconnectKind::Stream,
            2,
            "76D0F4982C39720CAC52E2104BA4989F629B947CF55170AE7A004D97F3C3D283",
        ),
        (
            ReconnectKind::Call,
            1,
            "7F699244207D5AA255452C2F4047A04470F25D270AEB6281EC50381CA07EABDA",
        ),
        (
            ReconnectKind::Call,
            2,
            "144BAF33B6672E1F5D39698AD2E316194E2B58BF353C9EA4C8491D465636E0C9",
        ),
        (
            ReconnectKind::Stream,
            4,
            "396871F2D1033E7EFF680F2E56D044F6BCF7F9F64587DBAE3BAEEE7D8EFB9D7B",
        ),
        (
            ReconnectKind::Stream,
            10,
            "37C6AB3A182409C562DCC781A03B777CEFF828BACC37C188AE71B8A6EDD5E81D",
        ),
        (
            ReconnectKind::Call,
            4,
            "155DF892E12B43DA1DA4F3832CBA82CD41F27F987536A7AB4EF6AC21E5242C95",
        ),
        (
            ReconnectKind::Call,
            10,
            "58777896019AE9EDF7B0F02D87C85EF9AB66B31A8507A763F661ED9D7FA76E1F",
        ),
    ];
    for (kind, i, want) in rows {
        assert_eq!(
            up(reconnect_secret(&share, kind, i).unwrap().0.expose()),
            want
        );
    }
    assert_eq!(
        reconnect_secret(&share, ReconnectKind::Call, 0).err(),
        Some(CryptoError::BadAttempt)
    );
    let s32: Vec<u8> = (0..32).collect();
    let s9 = reconnect_of(&s32, ReconnectKind::Call, 1).unwrap();
    assert_eq!(
        up(s9.0.expose()),
        "94DBC9614D7AE4F7AE5EB89B1B72F3B8F5C697222BD8CD22EC49867CD1B94537"
    );
    let k9 = channel_keys(s9).unwrap();
    assert_eq!(
        up(k9.meeting_token().unwrap()),
        "2192982D77AB712304E5C1275896DEDAE1B46C19ECA8169C4BAFAFDD7F5C3FA2"
    );
    assert_eq!(
        up(k9.key.expose()),
        "CEB4C7264D322F2FDB119877C9CA73276751DB40F6DF14252A039CC6050F398A"
    );
}

#[test]
fn beam_code_c1_to_c11() {
    let c1 = ShareSecret::from_bytes(std::array::from_fn(|i| i as u8));
    assert_eq!(c1.beam_code(), "WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4");
    assert_eq!(
        ShareSecret::from_bytes([0xFF; 16]).beam_code(),
        "WN-77777-77777-77777-77777-777774"
    );
    let found = |t: &str| find_beam_code(t).map(|s| *s.expose());
    assert_eq!(
        found("hey, holm beam code: wn-aaaqe-ayeau-daoca-jbifq-ydiob4"),
        Some(*c1.expose())
    );
    assert_eq!(found("XWN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4"), None);
    assert_eq!(found("WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4X"), None);
    assert_eq!(
        found("éWN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4é"),
        Some(*c1.expose())
    );
    assert_eq!(
        found("_WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4_"),
        Some(*c1.expose())
    );
    let c7 = find_beam_code("WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB7").unwrap();
    assert_eq!(
        (c7.expose(), c7.beam_code().as_str()),
        (c1.expose(), "WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4")
    );
    assert_eq!(found("WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIO1B4"), None);
    assert_eq!(found("WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB"), None);
    let c9 = ShareSecret::from_bytes([0x52; 16]);
    assert_eq!(c9.beam_code(), "WN-KJJFE-USSKJ-JFEUS-SKJJF-EUSSKI");
    assert_eq!(found("WN-KJJFE-USSKJ-JFEUS-SKJJF-EUSSKI"), Some([0x52; 16]));
    assert_eq!(found("WN-\u{212A}JJFE-USSKJ-JFEUS-SKJJF-EUSSKI"), None);
    assert_eq!(found("WN-KJJFE-U\u{017F}SKJ-JFEUS-SKJJF-EUSSKI"), None);
    let long = format!(
        "{}{}",
        "x ".repeat(4984),
        "WN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4"
    );
    assert_eq!(long.len(), 10_001);
    assert_eq!(found(&long), None);
    assert_eq!(found(""), None);
    // A later valid code after a refused first place is found.
    assert_eq!(
        found("XWN-AAAQE-AYEAU-DAOCA-JBIFQ-YDIOB4 WN-KJJFE-USSKJ-JFEUS-SKJJF-EUSSKI"),
        Some([0x52; 16])
    );
    let (text, secret) = new_beam_code().unwrap();
    assert_eq!(
        found(&format!("Holm Beam code: {text}")),
        Some(*secret.expose())
    );
}

// ---- 7: F16, F1 to F13 and the channel table ----

fn s1_keys() -> ChannelKeys {
    channel_keys(ShareSecret::from_bytes(std::array::from_fn(|i| i as u8)).channel()).unwrap()
}
fn chan(role: Role, input: Vec<u8>) -> Channel<Cursor<Vec<u8>>, Vec<u8>> {
    Channel::new(s1_keys(), role, Cursor::new(input), Vec::new())
}
fn written(c: Channel<Cursor<Vec<u8>>, Vec<u8>>) -> Vec<u8> {
    c.send.into_inner().unwrap().io
}
const F1: &str = "000000156205C6BF2D78A53066F64B9D70CE104070115A4367";
const F2: &str = "000000102D2F8078D7A20E8B87716F6D15A7DE89";
const F3: &str = "00000012770DB186579669BA5D981211E5D348DD1C6D";

#[test]
fn channel_frames_f1_to_f3_and_f11() {
    let ini = chan(Role::Initiator, vec![]);
    assert_eq!(
        ini.send(&vec![0; 1_048_577]).err(),
        Some(CryptoError::TooLarge)
    ); // F11
    ini.send(b"hello").unwrap();
    ini.send(b"").unwrap();
    assert_eq!(up(&written(ini)), format!("{F1}{F2}"));
    let res = chan(Role::Responder, vec![]);
    res.send(b"hi").unwrap();
    assert_eq!(up(&written(res)), F3);
    let big = chan(Role::Initiator, vec![]);
    big.send(&vec![7; 1_048_576]).unwrap();
}

#[test]
fn channel_receiving_f4_to_f10() {
    let r = chan(Role::Responder, hex(&format!("{F1}{F2}")));
    assert_eq!(r.receive().unwrap(), b"hello"); // F4
    assert_eq!(r.receive().unwrap(), b"");
    let mut f5 = hex(F1);
    *f5.last_mut().unwrap() ^= 1;
    let r = chan(Role::Responder, f5);
    assert_eq!(r.receive().err(), Some(CryptoError::BadFrame));
    assert_eq!(r.closed(), (true, true));
    assert_eq!(r.send(b"x").err(), Some(CryptoError::Closed));
    let r = chan(Role::Responder, hex(&format!("{F1}{F1}"))); // F6
    assert!(r.receive().is_ok());
    assert_eq!(r.receive().err(), Some(CryptoError::BadFrame));
    let r = chan(Role::Responder, hex(&format!("{F2}{F1}"))); // F7
    assert_eq!(r.receive().err(), Some(CryptoError::BadFrame));
    for h in ["0000000F", "00100011", "80000000", "7FFFFFFF"] {
        // F8: refused before memory is reserved (the reader holds only the header).
        let r = chan(Role::Responder, hex(h));
        assert_eq!(r.receive().err(), Some(CryptoError::BadFrame));
        assert_eq!(r.closed(), (true, true));
    }
    let r = chan(Role::Responder, [hex("00100010"), vec![0; 100]].concat()); // F9
    assert_eq!(r.receive().err(), Some(CryptoError::Io));
    assert_eq!(r.closed(), (false, true));
    assert_eq!(r.receive().err(), Some(CryptoError::Closed));
    r.send(b"still").unwrap(); // RecvClosed: sending works
    let r = chan(Role::Initiator, hex(F1)); // F10: reflected
    assert_eq!(r.receive().err(), Some(CryptoError::BadFrame));
    let r = chan(Role::Initiator, hex(F3));
    assert_eq!(r.receive().unwrap(), b"hi");
    let r = chan(Role::Responder, vec![]); // end of connection while waiting for a header
    assert_eq!(r.receive().err(), Some(CryptoError::Io));
    assert_eq!(r.closed(), (false, true));
}

#[test]
fn channel_counters_f12_f13() {
    let c = chan(Role::Initiator, hex(F3));
    c.set_counters(1 << 48, 0);
    assert_eq!(c.send(b"x").err(), Some(CryptoError::Closed));
    assert_eq!(c.closed(), (true, false));
    assert_eq!(c.receive().unwrap(), b"hi"); // SendClosed still receives
    assert!(written(c).is_empty());
    let c = chan(Role::Initiator, hex(F3));
    c.set_counters(0, 1 << 48);
    assert_eq!(c.receive().err(), Some(CryptoError::Closed));
    assert_eq!(c.closed(), (true, true));
}

struct FailingWriter;
impl std::io::Write for FailingWriter {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn channel_failed_write_closes_send_for_good() {
    let c = Channel::new(
        s1_keys(),
        Role::Initiator,
        Cursor::new(hex(F3)),
        FailingWriter,
    );
    assert_eq!(c.send(b"hello").err(), Some(CryptoError::Io));
    assert_eq!(c.send(b"hello").err(), Some(CryptoError::Closed));
    assert_eq!(c.receive().unwrap(), b"hi");
}

#[test]
fn channel_64_threads_send_whole_frames_with_distinct_counters() {
    let c = std::sync::Arc::new(chan(Role::Initiator, vec![]));
    let threads: Vec<_> = (0..64u8)
        .map(|i| {
            let c = c.clone();
            std::thread::spawn(move || c.send(&[i; 1000]).unwrap())
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    let bytes = written(std::sync::Arc::try_unwrap(c).ok().unwrap());
    let r = chan(Role::Responder, bytes);
    let mut seen: Vec<u8> = (0..64)
        .map(|_| r.receive().unwrap())
        .map(|m| m[0])
        .collect();
    seen.sort();
    assert_eq!(seen, (0..64).collect::<Vec<u8>>());
}

// ---- 6: F17, N1 to N14 ----

fn nearby_bytes(d: u8, role: Role) -> (Nearby, [u8; 93]) {
    Nearby::start_with(Zeroizing::new([d; 32]), role).unwrap()
}

#[test]
fn nearby_n1_to_n7() {
    let (a, a_out) = nearby_bytes(0x11, Role::Initiator);
    let (b, b_out) = nearby_bytes(0x22, Role::Responder);
    assert_eq!(&a_out[..2], &[0x00, 0x5B]);
    assert_eq!(
        up(&a_out[2..]),
        "3059301306072A8648CE3D020106082A8648CE3D030107034200040217E617F0B6443928278F96999E69A23A4F2C152BDF6D6CDF66E5B80282D4ED194A7DEBCB97712D2DDA3CA85AA8765A56F45FC758599652F2897C65306E5794"
    );
    assert_eq!(
        up(&b_out[2..]),
        "3059301306072A8648CE3D020106082A8648CE3D03010703420004D65A93977CAA3D1B081852FF57A79E465F1660577304BAEAD505DD3A48589CF350185E895372DF6221EA3A137557E473FDDB6755F05BD507C3C533FCE9C91285"
    );
    let z = prim::p256_ecdh(&[0x11; 32], &b_out[28..].try_into().unwrap()).unwrap();
    assert_eq!(
        up(&z[..]),
        "CCFC261F58193C98CA4AD4A53BBAC6F0EE29BC4D48438090446908622CA79AF6"
    );
    assert_eq!(
        up(&prim::sha256(&[&a_out[2..], &b_out[2..]])),
        "D0AA8A2876B5D169470BFB6F5867E05A28B317F1C0DF983ACA78781A50218C70"
    );
    assert_eq!(Nearby::peer_length([b_out[0], b_out[1]]), Ok(91));
    let (ka, ca) = a.finish(&b_out[2..]).unwrap();
    let (kb, cb) = b.finish(&a_out[2..]).unwrap();
    assert_eq!(
        up(ka.key.expose()),
        "F62AD101C9646BE7501E2A2DB9BFCBDE1B3437F1415F9CBB5632F41B3051E551"
    );
    assert_eq!(ka.key.expose(), kb.key.expose());
    assert!(ka.meeting_token().is_none());
    assert_eq!((ca.text(), cb.text()), ("465838".into(), "465838".into()));
    // N7: M between A and B, with key M toward both.
    let (a, _) = nearby_bytes(0x11, Role::Initiator);
    let (b, _) = nearby_bytes(0x22, Role::Responder);
    let (m_to_a, m_out_a) = nearby_bytes(0x33, Role::Responder);
    let (m_to_b, m_out_b) = nearby_bytes(0x33, Role::Initiator);
    let (_, ca) = a.finish(&m_out_a[2..]).unwrap();
    let (_, cb) = b.finish(&m_out_b[2..]).unwrap();
    drop((m_to_a, m_to_b));
    assert_eq!((ca.text(), cb.text()), ("170010".into(), "789174".into()));
    // Both ends with real keys talk over the channel.
    let (a, a_out) = Nearby::start(Role::Initiator).unwrap();
    let (b, b_out) = Nearby::start(Role::Responder).unwrap();
    let ((ka, ca), (kb, cb)) = (
        a.finish(&b_out[2..]).unwrap(),
        b.finish(&a_out[2..]).unwrap(),
    );
    assert_eq!(ca, cb);
    let sender = Channel::new(ka, Role::Initiator, Cursor::new(vec![]), Vec::new());
    sender.send(b"near").unwrap();
    let recv = Channel::new(
        kb,
        Role::Responder,
        Cursor::new(sender.send.into_inner().unwrap().io),
        Vec::new(),
    );
    assert_eq!(recv.receive().unwrap(), b"near");
}

#[test]
fn nearby_refusals_n8_to_n14() {
    assert_eq!(Nearby::peer_length([0x00, 0x1F]), Err(CryptoError::BadKey));
    assert_eq!(Nearby::peer_length([0x02, 0x01]), Err(CryptoError::BadKey));
    assert_eq!(Nearby::peer_length([0x00, 0x20]), Ok(32));
    assert_eq!(Nearby::peer_length([0x02, 0x00]), Ok(512));
    let n1 = hex(
        "3059301306072A8648CE3D020106082A8648CE3D030107034200040217E617F0B6443928278F96999E69A23A4F2C152BDF6D6CDF66E5B80282D4ED194A7DEBCB97712D2DDA3CA85AA8765A56F45FC758599652F2897C65306E5794",
    );
    let finish = |their: &[u8]| nearby_bytes(0x22, Role::Responder).0.finish(their).err();
    let n9 = hex(
        "3039301306072A8648CE3D020106082A8648CE3D030107032200020217E617F0B6443928278F96999E69A23A4F2C152BDF6D6CDF66E5B80282D4ED",
    );
    let mut n10 = n1.clone();
    *n10.last_mut().unwrap() = 0x95;
    let n11 = [n1.clone(), vec![0]].concat();
    let n12 = hex(
        "3076301006072A8648CE3D020106052B8104002203620004386E767EA5CB716C9CD620FF7342129C892A6FCCEFE612140C80BFF59E943468019DDA16E5079B0C1D9001D23A624B6DD088D0C3826394194787403E8A7D07E5E22F7E9C0B8E80FA1FAFF5D28B4BB597B267F0B87023CA61FC8454BDDEFD2E0E",
    );
    let n13 = hex(
        "3082014B3082010306072A8648CE3D02013081F7020101302C06072A8648CE3D0101022100FFFFFFFF00000001000000000000000000000000FFFFFFFFFFFFFFFFFFFFFFFF305B0420FFFFFFFF00000001000000000000000000000000FFFFFFFFFFFFFFFFFFFFFFFC04205AC635D8AA3A93E7B3EBBD55769886BC651D06B0CC53B0F63BCE3C3E27D2604B031500C49D360886E704936A6678E1139D26B7819F7E900441046B17D1F2E12C4247F8BCE6E563A440F277037D812DEB33A0F4A13945D898C2964FE342E2FE1A7F9B8EE7EB4A7C0F9E162BCE33576B315ECECBB6406837BF51F5022100FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551020101034200040217E617F0B6443928278F96999E69A23A4F2C152BDF6D6CDF66E5B80282D4ED194A7DEBCB97712D2DDA3CA85AA8765A56F45FC758599652F2897C65306E5794",
    );
    assert_eq!(n13.len(), 335);
    let mut n14 = n1.clone();
    n14[22] = 0x06;
    for bad in [n9, n10, n11, n12, n13, n14] {
        assert_eq!(finish(&bad), Some(CryptoError::BadKey));
    }
    assert!(finish(&n1).is_none());
}

// ---- formats-account.md 2.3 and 3.4: F18 ----

#[test]
fn lower_table_hash() {
    let text: String = crate::lower::LOWER
        .iter()
        .map(|(a, b)| format!("{a:04X} {b:04X}\n"))
        .collect();
    assert_eq!(
        hex::lower(&sha256(&[text.as_bytes()])),
        "2614df9c6137d8b8ce09d43e189634014ce53673a6126c34a0b42ad518d55a7a"
    );
    assert_eq!(
        crate::lower::LOWER.iter().filter(|p| p.0 > 0xFFFF).count(),
        260
    );
}

#[test]
fn account_email_k1_to_k4_k9() {
    assert_eq!(normalize_email(" Test@Example.COM\t"), "test@example.com");
    assert_eq!(
        normalize_email("İSTANBUL@EXAMPLE.COM"),
        "\u{130}stanbul@example.com"
    );
    assert_eq!(
        normalize_email("ODYSSEUΣ@EXAMPLE.COM"),
        "odysseuσ@example.com"
    );
    assert_eq!(
        normalize_email("A\u{308}@EXAMPLE.COM"),
        "\u{E4}@example.com"
    );
    assert_eq!(
        normalize_email("\u{10400}@EXAMPLE.COM"),
        "\u{10428}@example.com"
    );
}

#[test]
fn account_keys_k5_to_k8() {
    let k5 = AccountKeys::derive("test@example.com", "Correct horse 1");
    assert_eq!(
        k5.sign_in_secret(),
        "1WjLZDlvUytWN80Q4MFU15VJslE_8K1Ne1zJGbdyFcA"
    );
    assert_eq!(
        up(k5.vault_key().expose()),
        "845BFB601826377CECE51F49C9D9AE5940D31A54DED685FB920CE892DF1BF3FF"
    );
    let k6 = AccountKeys::derive(" Test@Example.COM\t", "Correct horse 1");
    assert_eq!(k6.sign_in_secret(), k5.sign_in_secret());
    let k7 = AccountKeys::derive("test@example.com", "p\u{E4}ss");
    assert_eq!(
        k7.sign_in_secret(),
        "J1lh1a49p35E0yqQR5zqpY-6xQ7zJiPapAH0xdaUtL8"
    );
    assert_eq!(
        up(k7.vault_key().expose()),
        "72B46EFF29C105A54CEF5A335A0E217DB7626D52CA90F35E3B27A2B8BB0A4C0C"
    );
    let k8 = AccountKeys::derive("test@example.com", "pa\u{308}ss");
    assert_eq!(k8.sign_in_secret(), k7.sign_in_secret());
}

#[test]
fn account_sealed_s1_s2_r1_to_r6() {
    let vault_key = Secret::from_bytes(hex32(
        "845BFB601826377CECE51F49C9D9AE5940D31A54DED685FB920CE892DF1BF3FF",
    ));
    let data_key = Secret::from_bytes(std::array::from_fn(|i| i as u8));
    let s1 = account::vault_seal_with(&vault_key, "TESTUID0001", &data_key, n(0)).unwrap();
    assert_eq!(
        s1,
        "v1.AAECAwQFBgcICQoLvv7Qahr5NPPzNoMrCC82VKFJngCzPvPsm9Piy-_8-zi2102jdEbIzoAbMydpNied"
    );
    assert_eq!(
        vault_open(&vault_key, "TESTUID0001", &s1).unwrap().expose(),
        data_key.expose()
    );
    let p1 = br##"{"Name":"Test","Status":null,"Color":"#FF8800","Picture":null,"Stamp":1767000000000}"##;
    let s2 = account::section_seal_with(&data_key, "TESTUID0001", "profile", p1, n(0)).unwrap();
    assert_eq!(
        s2,
        "v1.AAECAwQFBgcICQoLobFz_cSxWbqQIikCxQ65xjwgmHqogOAhrxXy-MXLVE_QouZAhQh9RlYSiekxS0PdbX_c3pXjMd4ynEfduKUEGr4wA_kvpMb4BflfdXTP172EXasK8esXVipjml7fvz7YCLr5Hw"
    );
    assert_eq!(
        section_open(&data_key, "TESTUID0001", "profile", &s2)
            .unwrap()
            .expose(),
        p1
    );
    assert_eq!(
        section_open(&data_key, "TESTUID0001", "settings", &s2).err(),
        Some(CryptoError::WrongKey)
    );
    assert_eq!(
        vault_open(&vault_key, "TESTUID0002", &s1).err(),
        Some(CryptoError::WrongKey)
    );
    assert_eq!(
        vault_open(&vault_key, "TESTUID0001", &s1[3..]).err(),
        Some(CryptoError::UnknownFormat)
    );
    assert_eq!(
        vault_open(&vault_key, "TESTUID0001", &s1.replacen("v1.", "V1.", 1)).err(),
        Some(CryptoError::UnknownFormat)
    );
    assert_eq!(
        vault_open(
            &vault_key,
            "TESTUID0001",
            "v1.AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBka"
        )
        .err(),
        Some(CryptoError::TooShort)
    );
    let r5 = format!("{}e", &s1[..s1.len() - 1]);
    assert_eq!(
        vault_open(&vault_key, "TESTUID0001", &r5).err(),
        Some(CryptoError::WrongKey)
    );
    assert_eq!(
        vault_open(&vault_key, "TESTUID0001", "v1.A").err(),
        Some(CryptoError::Damaged)
    );
    // A vault holding anything but 32 bytes is damaged.
    let short = account::section_seal_with(&vault_key, "TESTUID0001", "x", b"abc", n(0)).unwrap();
    assert!(vault_open(&vault_key, "TESTUID0001", &short).is_err());
    let three = account::seal_text(vault_key.expose(), "vault:TESTUID0001", b"abc", n(0)).unwrap();
    assert_eq!(
        vault_open(&vault_key, "TESTUID0001", &three).err(),
        Some(CryptoError::Damaged)
    );
    let s = vault_seal(&vault_key, "u", &data_key).unwrap();
    assert_ne!(s, vault_seal(&vault_key, "u", &data_key).unwrap());
}

// ---- F19 and F20 ----

#[test]
fn lock_hash_f3() {
    let salt: [u8; 16] = std::array::from_fn(|i| i as u8);
    let f3 = "v1:AAECAwQFBgcICQoLDA0ODw==:epAWJiSoYzzzBLLJgRJptS7Co4VKVLCi3k+91Iw5IDw=";
    assert_eq!(misc::lock_with_salt("test", salt), f3);
    assert!(lock_matches(f3, "test"));
    assert!(!lock_matches(f3, "Test"));
    assert!(!lock_matches(f3, ""));
    for bad in [
        "v2:AAECAwQFBgcICQoLDA0ODw==:epAWJiSoYzzzBLLJgRJptS7Co4VKVLCi3k+91Iw5IDw=",
        "v1:AAECAwQFBgcICQoLDA0O:epAWJiSoYzzzBLLJgRJptS7Co4VKVLCi3k+91Iw5IDw=",
        "v1:a:b:c",
    ] {
        assert!(lock_is_damaged(bad) && !lock_matches(bad, "test"));
    }
    assert!(!lock_is_damaged(f3));
    assert_eq!(lock_hash("").err(), Some(CryptoError::Refused));
    let h = lock_hash("pw").unwrap();
    assert!(lock_matches(&h, "pw") && h != lock_hash("pw").unwrap());
}

#[test]
fn totp_to1_to_to5() {
    let k20 = b"12345678901234567890";
    assert_eq!(totp(k20, 59, 30, TotpAlg::Sha1, 8).unwrap().0, "94287082");
    assert_eq!(
        totp(k20, 1111111109, 30, TotpAlg::Sha1, 8).unwrap().0,
        "07081804"
    );
    assert_eq!(totp(k20, 59, 30, TotpAlg::Sha1, 6).unwrap().0, "287082");
    assert_eq!(
        totp(
            b"12345678901234567890123456789012",
            59,
            30,
            TotpAlg::Sha256,
            8
        )
        .unwrap()
        .0,
        "46119246"
    );
    let k64 = b"1234567890123456789012345678901234567890123456789012345678901234";
    assert_eq!(totp(k64, 59, 30, TotpAlg::Sha512, 8).unwrap().0, "90693936");
    // The next code is the one of counter + 1.
    assert_eq!(
        totp(k20, 29, 30, TotpAlg::Sha1, 8).unwrap().1,
        totp(k20, 59, 30, TotpAlg::Sha1, 8).unwrap().0
    );
    for (k, p, d) in [
        (&b""[..], 30, 6),
        (k20, 30, 5),
        (k20, 30, 9),
        (k20, 4, 6),
        (k20, 301, 6),
    ] {
        assert_eq!(
            totp(k, 59, p, TotpAlg::Sha1, d).err(),
            Some(CryptoError::Refused)
        );
    }
    assert_eq!(base64::encode_base32(b"f"), "MY"); // TO6
}

#[test]
fn cursor_v10_both_systems() {
    // The Linux key is PBKDF2-HMAC-SHA1(peanuts, saltysalt, 1 round, 16): the first block of one HMAC-SHA1.
    let block = prim::hmac(prim::Hash::Sha1, b"peanuts", b"saltysalt\x00\x00\x00\x01");
    assert_eq!(&block[..16], &misc::CURSOR_KEY_FOR_TEST);
    assert_eq!(
        up(&misc::CURSOR_KEY_FOR_TEST),
        "FD621FE5A2B402539DFA147CA9272778"
    );
    let mut ct = b"token.payload.sig".to_vec();
    prim::cbc_seal_pkcs7(&misc::CURSOR_KEY_FOR_TEST, &[0x20; 16], &mut ct);
    let value = [&b"v10"[..], &ct].concat();
    assert_eq!(
        cursor_open(&value, &CursorKey::Linux).unwrap().expose(),
        b"token.payload.sig"
    );
    let mut v11 = value.clone();
    v11[2] = b'1';
    assert_eq!(
        cursor_open(&v11, &CursorKey::Linux).err(),
        Some(CryptoError::CannotOpen)
    );
    // AI14 (formats-neighbours 9.14): the Linux stored value opens to its token text.
    let ai14 = holm_base::base64::decode(
        "djEwZwZsRBKU9vYxvdKI48S74MNgmQEiv/7GL8cWL+J1zWI0O+IdP9cXzyw4pu0cl2Vr",
    )
    .unwrap();
    assert_eq!(
        cursor_open(&ai14, &CursorKey::Linux).unwrap().expose(),
        b"aaaaaaaaaa.bbbbbbbbbb.cccccccccc"
    );
    let key = [9u8; 32];
    let sealed = seal::seal_ntc(&key, n(1), &[], b"abc").unwrap(); // nonce, tag, text
    let win = [&b"v10"[..], &sealed[..12], &sealed[28..], &sealed[12..28]].concat(); // nonce, text, tag
    let wk = CursorKey::Windows(Secret::from_bytes(key));
    assert_eq!(cursor_open(&win, &wk).unwrap().expose(), b"abc");
    let mut bad = win.clone();
    bad[16] ^= 1;
    assert_eq!(cursor_open(&bad, &wk).err(), Some(CryptoError::CannotOpen));
    assert_eq!(
        cursor_open(b"v10short", &wk).err(),
        Some(CryptoError::CannotOpen)
    );
}

#[test]
fn ed25519_rfc8032_test_1() {
    let pk = hex32("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    let sig: [u8; 64] = hex("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b").try_into().unwrap();
    assert!(verify_release(&pk, b"", &sig));
    assert!(!verify_release(&pk, b"x", &sig));
}

#[test]
fn sha256_f20() {
    let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(hex::lower(&sha256(&[b"abc"])), abc);
    let mut s = Sha256::new();
    s.update(b"a");
    s.update(b"bc");
    assert_eq!(hex::lower(&s.finish()), abc);
    assert_eq!(sha256(&[b"a", b"bc"]), sha256(&[b"abc"]));
}

#[test]
fn random_helpers() {
    assert_ne!(random_bytes::<16>().unwrap(), random_bytes::<16>().unwrap());
    assert_ne!(
        new_key_bytes().unwrap().expose(),
        new_key_bytes().unwrap().expose()
    );
}

mod hex {
    pub fn lower(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }
}
