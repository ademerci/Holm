//! Library run of `crypto.md`: the computed identity vectors of `formats-identity.md`, run with
//! `aws-lc-rs`. Exits 1 if any vector differs. Test keys only, no network, no files written.

use aws_lc_rs::{agreement, digest, hkdf, hmac};
use std::collections::HashMap;

const VECTORS: &str = include_str!("../../../fixtures/crypto-vectors.txt");
const PKCS8_HEAD: &str = "308187020100301306072A8648CE3D020106082A8648CE3D030107046D306B0201010420";
const PKCS8_MID: &str = "A144034200";
const SPKI_HEAD: &str = "3059301306072A8648CE3D020106082A8648CE3D030107034200";
// Group order n of P-256; D must be 1 <= D < n (crypto.md B.2).
const ORDER: &str = "FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551";
const CURVE_PARAM: &str = "A00A06082A8648CE3D030107";

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}
fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

// Encoding, not cryptography (architecture 8.4): base64url without padding; reading also takes
// standard Base64 and padding (formats-basics 6.4).
const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
fn b64url(b: &[u8]) -> String {
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(B64URL[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}
fn b64_read(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=');
    let mut bits = 0u32;
    let mut nbits = 0;
    let mut out = Vec::new();
    for ch in s.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | v as u32;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((bits >> nbits) as u8);
        }
    }
    if s.len() % 4 == 1 { None } else { Some(out) }
}

fn public_point(d: &[u8]) -> Option<Vec<u8>> {
    let k = agreement::PrivateKey::from_private_key(&agreement::ECDH_P256, d).ok()?;
    Some(k.compute_public_key().ok()?.as_ref().to_vec())
}
fn ecdh(d: &[u8], point: &[u8]) -> Option<Vec<u8>> {
    let k = agreement::PrivateKey::from_private_key(&agreement::ECDH_P256, d).ok()?;
    agreement::agree(&k, &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, point), (), |z| Ok(z.to_vec())).ok()
}
fn sha256(parts: &[&[u8]]) -> Vec<u8> {
    let mut c = digest::Context::new(&digest::SHA256);
    parts.iter().for_each(|p| c.update(p));
    c.finish().as_ref().to_vec()
}

/// F2 reading: exactly the four shapes of formats-identity 2.1, our own byte comparison first.
fn from_pkcs8(b: &[u8]) -> Option<Vec<u8>> {
    if b.len() > 512 {
        return None;
    }
    let shapes = [
        (PKCS8_HEAD, false, true),
        ("3041020100301306072A8648CE3D020106082A8648CE3D030107042730250201010420", false, false),
        ("308193020100301306072A8648CE3D020106082A8648CE3D030107047930770201010420", true, true),
        ("304D020100301306072A8648CE3D020106082A8648CE3D030107043330310201010420", true, false),
    ];
    for (head, param, public) in shapes {
        let head = hex(head);
        let len = head.len() + 32 + if param { 12 } else { 0 } + if public { 70 } else { 0 };
        if b.len() != len || !b.starts_with(&head) {
            continue;
        }
        let d = &b[head.len()..head.len() + 32];
        let mut rest = &b[head.len() + 32..];
        if param {
            if !rest.starts_with(&hex(CURVE_PARAM)) {
                return None;
            }
            rest = &rest[12..];
        }
        if d.iter().all(|&x| x == 0) || d >= &hex(ORDER)[..] {
            return None;
        }
        let point = public_point(d)?;
        if public && (rest[..5] != hex(PKCS8_MID)[..] || rest[5..] != point[..]) {
            return None;
        }
        return Some(d.to_vec());
    }
    None
}
fn to_pkcs8(d: &[u8]) -> Vec<u8> {
    [hex(PKCS8_HEAD), d.to_vec(), hex(PKCS8_MID), public_point(d).unwrap()].concat()
}
/// F3: key text rules 1 to 5 of formats-identity 3; rule 4 by byte comparison before the library.
fn key_text(t: &str) -> Option<String> {
    if t.trim().is_empty() || t.encode_utf16().count() > 200 {
        return None;
    }
    let b = b64_read(t)?;
    let head = hex(SPKI_HEAD);
    if b.len() != 91 || !b.starts_with(&head) || b[26] != 4 {
        return None;
    }
    // The library checks the point is on the curve (crypto.md B.1): an agreement with a fixed test key.
    ecdh(&hex(D_A_HEX), &b[26..])?;
    Some(b64url(&b))
}
const D_A_HEX: &str = "8C79571E3614178B847D0EFD939967E5676AACE497F675CE26EBA30F73582567";
fn text_of(d: &[u8]) -> String {
    b64url(&[hex(SPKI_HEAD), public_point(d).unwrap()].concat())
}
fn token(d: &[u8], label: &[u8]) -> String {
    b64url(hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, d), label).as_ref())
}
fn inbox(tok: &str) -> String {
    const A: &[u8] = b"abcdefghijklmnopqrstuvwxyz234567";
    let h = sha256(&[tok.as_bytes()]);
    format!("wnf-{}", h[..26].iter().map(|&x| A[(x & 31) as usize] as char).collect::<String>())
}
struct Len(usize);
impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}
fn hkdf32(ikm: &[u8], salt: &[u8], info: &[u8]) -> Vec<u8> {
    let mut out = vec![0; 32];
    hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(ikm).expand(&[info], Len(32)).unwrap().fill(&mut out).unwrap();
    out
}
fn safety(a: &str, b: &str) -> Option<String> {
    let (a, b) = (key_text(a)?, key_text(b)?);
    let (first, second) = if a <= b { (a, b) } else { (b, a) };
    let h1 = sha256(&[b"Holm-E2E-v1|", first.as_bytes(), b"|", second.as_bytes()]);
    let h2 = sha256(&[&h1]);
    let groups = |h: &[u8]| {
        (0..6).map(|i| format!("{:05}", u32::from_be_bytes(h[4 * i..4 * i + 4].try_into().unwrap()) % 100_000)).collect::<Vec<_>>().join(" ")
    };
    Some(format!("{}\n{}", groups(&h1), groups(&h2)))
}

fn main() {
    let v: HashMap<&str, &str> = VECTORS
        .lines()
        .filter(|l| !l.starts_with('#') && l.contains(" = "))
        .map(|l| l.split_once(" = ").unwrap())
        .collect();
    let (da, db) = (hex(v["D_A"]), hex(v["D_B"]));
    let k1 = hex(v["K1"]);
    let mut fails = 0;
    let mut runs = 0;
    let mut check = |id: &str, ok: bool| {
        runs += 1;
        println!("{} {id}", if ok { "pass" } else { "FAIL" });
        if !ok {
            fails += 1;
        }
    };

    // F2: K1 to K13.
    check("K1 read", from_pkcs8(&k1).as_deref() == Some(&da[..]));
    check("K1 write", to_pkcs8(&da) == k1 && to_pkcs8(&da).len() == 138);
    check("K1 base64", b64_read(v["K1_B64"]).as_deref() == Some(&k1[..]));
    let tail70 = &k1[68..];
    let k2 = [hex("3041020100301306072A8648CE3D020106082A8648CE3D030107042730250201010420"), da.clone()].concat();
    let k3 = [hex("308193020100301306072A8648CE3D020106082A8648CE3D030107047930770201010420"), da.clone(), hex(CURVE_PARAM), tail70.to_vec()].concat();
    let k4 = [hex("304D020100301306072A8648CE3D020106082A8648CE3D030107043330310201010420"), da.clone(), hex(CURVE_PARAM)].concat();
    for (id, k, n) in [("K2", &k2, 67), ("K3", &k3, 150), ("K4", &k4, 79)] {
        check(id, k.len() == n && from_pkcs8(k).as_deref() == Some(&da[..]) && to_pkcs8(&from_pkcs8(k).unwrap()) == k1);
    }
    let changed = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut k = k1.clone();
        f(&mut k);
        k
    };
    let refused = [
        ("K5", changed(&|k| k[26] = 0x01)),
        ("K6", changed(&|k| k[36..68].fill(0))),
        ("K7", changed(&|k| k[36..68].copy_from_slice(&hex(ORDER)))),
        ("K8", changed(&|k| k.push(0))),
        ("K9", changed(&|k| k[73..].copy_from_slice(&public_point(&db).unwrap()))),
        ("K10", changed(&|k| k.extend([0u8; 375]))),
        ("K11", changed(&|k| k[5] = 1)),
        ("K12", [hex("308186020100301306072A8648CE3D020106082A8648CE3D030107046C306A020101041F"), da[1..].to_vec(), tail70.to_vec()].concat()),
        ("K13", changed(&|k| {
            k[2] = 0x89;
            k.extend([0xA0, 0x00]);
        })),
    ];
    for (id, k) in refused {
        check(id, from_pkcs8(&k).is_none());
    }

    // F3: P1 to P13.
    let p1 = v["P1"];
    check("P1", key_text(p1).as_deref() == Some(p1) && text_of(&da) == p1);
    check("P2", key_text(&format!("{p1}==")).as_deref() == Some(p1));
    check("P3", key_text(&format!("{}==", p1.replace('-', "+").replace('_', "/"))).as_deref() == Some(p1));
    check("P4", text_of(&db) == v["P4"] && key_text(v["P4"]).as_deref() == Some(v["P4"]));
    for id in ["P5", "P6", "P7", "P10", "P11", "P12"] {
        check(id, key_text(v[id]).is_none());
    }
    check("P8", key_text(&"A".repeat(201)).is_none());
    check("P9", key_text("not a key").is_none());
    check("P13", key_text("").is_none() && key_text("   ").is_none());

    // F4: R1 to R3.
    let v2 = token(&da, b"Holm relay read v2");
    check("R1", v2 == v["R1"]);
    check("R2", inbox(&v2) == v["R2"]);
    check("R3", token(&da, b"Holm relay read v1\0wnf-abcdefghijklmnopqrstuvwxyz") == v["R3"]);

    // F5: N1, both directions.
    let (pa, pb) = (public_point(&da).unwrap(), public_point(&db).unwrap());
    let (zab, zba) = (ecdh(&da, &pb).unwrap(), ecdh(&db, &pa).unwrap());
    check("N1 Z", to_hex(&zab) == v["N1_Z"] && zab == zba);
    check("N1 note key", to_hex(&sha256(&[b"WinNotch friends v1", &zab])) == v["N1_KEY"]);

    // F8: H1.
    check("H1", to_hex(&hkdf32(&da, b"Holm-ChatStore-v1", p1.as_bytes())) == v["H1"]);

    // F14: Y1, Y3.
    let y1 = v["Y1"].replace('|', "\n");
    check("Y1", safety(p1, v["P4"]).as_deref() == Some(&y1[..]) && safety(v["P4"], p1).as_deref() == Some(&y1[..]));
    check("Y1 padded", safety(&format!("{p1}=="), v["P4"]).as_deref() == Some(&y1[..]));
    check("Y3", safety(p1, v["P7"]).is_none());

    // F20: FIPS 180-4 "abc", in one call and in parts.
    check("F20", to_hex(&sha256(&[b"abc"])) == v["F20_ABC"] && sha256(&[b"a", b"bc"]) == sha256(&[b"abc"]));

    println!("not run yet: identity K-to-Y rows outside 1.3-5.2 and 8.1 (6.5 friend code, 7 invite I/V, 8.2 Y2), notes, files, channel, account, update vectors; seal vectors are *missing* (crypto.md Tests)");
    println!("{runs} vectors run, {fails} failed");
    std::process::exit(if fails == 0 { 0 } else { 1 });
}
