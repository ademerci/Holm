//! Tests of `update.md` U1, U2, U3, U11, U14, U15, U17 and `release_signature` (`formats-update.md` 5).

use std::io::Cursor;
use std::path::{Path, PathBuf};

use crate::helper::{self, Cause, Found, Phase, RenameError, Step};
use crate::package::{PackageRule, unpack_program};
use crate::plan::{HelperTexts, Id, Plan};
use crate::sig::{Keys, verify_parts};
use crate::*;

const RUNNING: Version = Version([2, 10, 1, 0]);
const Z1_SHA: &str = "97b56b569908cec0ab9516a886294a57668128c6d5b9f24dfe7a4941ad88821d";

fn keys() -> Keys {
    Keys {
        one: test_keys::ONE,
        two: test_keys::TWO,
    }
}

// ------------------------------------------------------------------ U1: tags and answers

const PKG: &str = r#"{"name":"Holm-3.0.0-win-x64.zip","state":"uploaded","size":304,
  "digest":"sha256:97b56b569908cec0ab9516a886294a57668128c6d5b9f24dfe7a4941ad88821d",
  "browser_download_url":"https://github.com/ademerci/Holm/releases/download/v3.0.0/Holm-3.0.0-win-x64.zip"}"#;
const LINUX: &str = r#"{"name":"Holm-3.0.0-linux-x64.tar.gz","state":"uploaded","size":1,"digest":null,"browser_download_url":"x"}"#;
const SIG: &str = r#"{"name":"Holm-3.0.0-win-x64.zip.sig","state":"uploaded","size":100,"digest":null,
  "browser_download_url":"https://github.com/ademerci/Holm/releases/download/v3.0.0/Holm-3.0.0-win-x64.zip.sig"}"#;

fn answer(head: &str, assets: &[&str]) -> String {
    format!(r#"{{{head}"body":"...","assets":[{}]}}"#, assets.join(","))
}

fn base(head: &str) -> String {
    answer(head, &[PKG, LINUX, SIG])
}

const HEAD: &str = r#""tag_name":"v3.0.0","draft":false,"prerelease":false,"#;

fn verdict(body: &str) -> CheckVerdict {
    judge(200, body.as_bytes(), RUNNING)
}

fn offered(v: &CheckVerdict) -> bool {
    matches!(v, CheckVerdict::Offer(_))
}

/// An answer for tag `tag` with matching package and signature assets.
fn for_tag(tag: &str) -> String {
    let v = tag.strip_prefix('v').unwrap_or(tag);
    let url = |n: &str| {
        format!("https://github.com/ademerci/Holm/releases/download/{tag}/{n}").replace('\n', "\\n")
    };
    let n = format!("Holm-{v}-win-x64.zip").replace('\n', "\\n");
    format!(
        r#"{{"tag_name":"{}","assets":[{{"name":"{n}","state":"uploaded","size":304,"digest":"sha256:{Z1_SHA}","browser_download_url":"{}"}},{{"name":"{n}.sig","state":"uploaded","size":100,"browser_download_url":"{}"}}]}}"#,
        tag.replace('\n', "\\n"),
        url(&n),
        url(&format!("{n}.sig"))
    )
}

#[test]
fn u1_tags_t1_to_t14() {
    for (id, tag, offer) in [
        ("T1", "v3.0.0", true),
        ("T2", "3.0.0", true),
        ("T3", "v2.10.1.1", true),
        ("T4", "v2.10.1", false),
        ("T5", "v2.10.1.0", false),
        ("T6", "v2.9.9", false),
        ("T7", "v3.0.0-rust", false),
        ("T8", "v3.0.0+preview", false),
        ("T9", "v3.0", false),
        ("T10", "V3.0.0", false),
        ("T11", "vv3.0.0", false),
        ("T12", "v3.0.0\n", false),
        ("T13", "v2147483648.0.0", false),
        ("T14", "latest", false),
    ] {
        let v = verdict(&for_tag(tag));
        if offer {
            assert!(offered(&v), "{id}: {v:?}");
        } else {
            assert_eq!(v, CheckVerdict::NoUpdate, "{id}");
        }
    }
    // T2 and T3: name, address and the version the program must have.
    let CheckVerdict::Offer(o) = verdict(&for_tag("3.0.0")) else {
        panic!()
    };
    assert_eq!(
        o.package_url(),
        "https://github.com/ademerci/Holm/releases/download/3.0.0/Holm-3.0.0-win-x64.zip"
    );
    let CheckVerdict::Offer(o) = verdict(&for_tag("v2.10.1.1")) else {
        panic!()
    };
    assert_eq!(
        (o.package_name(), o.version()),
        ("Holm-2.10.1.1-win-x64.zip", Version([2, 10, 1, 1]))
    );
    assert_eq!(
        o.signature_url(),
        "https://github.com/ademerci/Holm/releases/download/v2.10.1.1/Holm-2.10.1.1-win-x64.zip.sig"
    );
    // A part that fits 32 bits is fine; leading zeros are read as the regular expression allows.
    assert_eq!(
        Version::from_tag("v2147483647.0.0"),
        Some(Version([2147483647, 0, 0, 0]))
    );
    assert_eq!(Version::from_tag("v03.0.0"), Some(Version([3, 0, 0, 0])));
}

#[test]
fn u1_answer_5_2_and_r_vectors() {
    // The answer of 5.2 without the signature asset: Unsigned; with it: offered.
    assert_eq!(
        verdict(&answer(HEAD, &[PKG, LINUX])),
        CheckVerdict::Unsigned
    );
    let CheckVerdict::Offer(o) = verdict(&base(HEAD)) else {
        panic!()
    };
    assert_eq!(
        (o.size(), hex(o.sha256()), o.tag()),
        (304, Z1_SHA.to_owned(), "v3.0.0")
    );
    assert_eq!(
        o.page_url(),
        "https://github.com/ademerci/Holm/releases/tag/v3.0.0"
    );
    assert_eq!(o.signature_size(), 100);

    let err = |e| CheckVerdict::Error(e);
    let release = err(CheckError::Release);
    let pkg = |from: &str, to: &str| base(HEAD).replacen(from, to, 1);
    let cases: Vec<(&str, String, CheckVerdict)> = vec![
        (
            "R1",
            base(r#""tag_name":"v3.0.0","prerelease":true,"#),
            CheckVerdict::NoUpdate,
        ),
        ("R3", answer(HEAD, &[PKG, PKG, SIG]), release.clone()),
        (
            "R4",
            pkg(
                r#""name":"Holm-3.0.0-win-x64.zip""#,
                r#""name":"holm-3.0.0-win-x64.zip""#,
            ),
            release.clone(),
        ),
        (
            "R5",
            pkg(
                r#""state":"uploaded","size":304"#,
                r#""state":"new","size":304"#,
            ),
            release.clone(),
        ),
        ("R6a", pkg(r#""size":304"#, r#""size":0"#), release.clone()),
        (
            "R6b",
            pkg(r#""size":304"#, r#""size":268435457"#),
            release.clone(),
        ),
        (
            "R6c",
            pkg(r#""size":304"#, r#""size":304.0"#),
            release.clone(),
        ),
        ("R7a", pkg("sha256:97b5", "sha256:7b5"), release.clone()),
        ("R7b", pkg("sha256:97b5", "SHA256:97b5"), release.clone()),
        (
            "R7c",
            pkg(&format!(r#""digest":"sha256:{Z1_SHA}","#), ""),
            release.clone(),
        ),
        (
            "R8",
            pkg(
                "download/v3.0.0/Holm-3.0.0-win-x64.zip\"",
                "download/3.0.0/Holm-3.0.0-win-x64.zip\"",
            ),
            release.clone(),
        ),
        ("R11", format!(r#"{{{HEAD}"body":"..."}}"#), release.clone()),
        (
            "R15",
            format!("\u{feff}{}", base(HEAD)),
            err(CheckError::Answer),
        ),
        (
            "R16",
            base(HEAD).replacen("]}", "],}", 1),
            err(CheckError::Answer),
        ),
        (
            "R17",
            base(&format!(
                r#"{HEAD}"deep":{}1{},"#,
                "[".repeat(64),
                "]".repeat(64)
            )),
            err(CheckError::Answer),
        ),
    ];
    for (id, body, want) in cases {
        assert_eq!(verdict(&body), want, "{id}");
    }
    // R2 and R18: only the literal true counts, and the last of two equal names wins.
    assert!(
        offered(&verdict(&base(r#""tag_name":"v3.0.0","draft":"true","#))),
        "R2"
    );
    assert!(
        offered(&verdict(&base(
            r#""tag_name":"v3.0.0","draft":true,"draft":false,"#
        ))),
        "R18"
    );
    // 63 nested arrays plus the root still read (64 levels).
    assert!(offered(&verdict(&base(&format!(
        r#"{HEAD}"deep":{}1{},"#,
        "[".repeat(63),
        "]".repeat(63)
    )))));
    // R9: a body over the limit.
    let mut big = base(HEAD);
    big.insert_str(1, &format!(r#""pad":"{}","#, "x".repeat(MAX_ANSWER)));
    assert_eq!(verdict(&big), err(CheckError::Answer), "R9");
    // R10, R12 to R14: status.
    assert_eq!(judge(404, b"", RUNNING), CheckVerdict::NoUpdate, "R10");
    assert_eq!(judge(403, b"", RUNNING), CheckVerdict::Limited, "R12");
    assert_eq!(judge(429, b"", RUNNING), CheckVerdict::Limited, "R13");
    assert_eq!(judge(500, b"", RUNNING), err(CheckError::Status), "R14");
    // Not JSON, not an object, bad UTF-8, a lone surrogate in a string that is read.
    assert_eq!(verdict("nope"), err(CheckError::Answer));
    assert_eq!(verdict("[1]"), err(CheckError::Answer));
    let mut bad = base(HEAD).into_bytes();
    bad.insert(bad.len() - 2, 0xFF);
    assert_eq!(judge(200, &bad, RUNNING), err(CheckError::Answer));
    assert_eq!(
        verdict(&base(HEAD).replacen(r#""body":"...""#, r#""body":"\ud800""#, 1)).clone(),
        verdict(&base(HEAD))
    );
    assert_eq!(
        verdict(&base(r#""tag_name":"v3.0.0\ud800","#)),
        err(CheckError::Answer)
    );
    // The digest's hex is compared after lower-casing.
    assert!(offered(&verdict(&pkg("sha256:97b56b", "sha256:97B56B"))));
}

#[test]
fn u1_signature_asset_and_running_version() {
    let sig = |from: &str, to: &str| SIG.replacen(from, to, 1);
    for (id, assets) in [
        ("missing", vec![PKG.to_owned()]),
        (
            "doubled",
            vec![PKG.to_owned(), SIG.to_owned(), SIG.to_owned()],
        ),
        (
            "misnamed",
            vec![PKG.to_owned(), sig(".zip.sig\",", ".zip.SIG\",")],
        ),
        ("state", vec![PKG.to_owned(), sig("uploaded", "new")]),
        (
            "size 0",
            vec![PKG.to_owned(), sig("\"size\":100", "\"size\":0")],
        ),
        (
            "size 513",
            vec![PKG.to_owned(), sig("\"size\":100", "\"size\":513")],
        ),
        ("address", vec![PKG.to_owned(), sig("/v3.0.0/", "/3.0.0/")]),
    ] {
        let a: Vec<&str> = assets.iter().map(String::as_str).collect();
        assert_eq!(verdict(&answer(HEAD, &a)), CheckVerdict::Unsigned, "{id}");
    }
    assert!(offered(&verdict(&answer(
        HEAD,
        &[PKG, &sig("\"size\":100", "\"size\":512")]
    ))));
    // With x running, a release tagged x or lower is no update (UPD-020).
    let x = Version([3, 0, 0, 0]);
    assert_eq!(judge(200, base(HEAD).as_bytes(), x), CheckVerdict::NoUpdate);
    assert_eq!(
        judge(200, for_tag("v2.99.0").as_bytes(), x),
        CheckVerdict::NoUpdate
    );
    assert!(offered(&judge(200, for_tag("v3.0.1").as_bytes(), x)));
}

// ------------------------------------------------------------------ U2: redirects H1 to H11

#[test]
fn u2_redirects_h1_to_h11() {
    let start = "https://github.com/ademerci/Holm/releases/download/v3.0.0/Holm-3.0.0-win-x64.zip";
    assert_eq!(check_address(start), Ok(()));
    assert_eq!(check_address(LATEST_URL), Ok(()));
    // H1 and H2: five are followed, a sixth is not.
    let mut at = start.to_owned();
    for hop in 1..=5 {
        at = redirect_target(&at, Some("https://objects.githubusercontent.com/x"), hop).unwrap();
    }
    assert_eq!(
        redirect_target(&at, Some("https://objects.githubusercontent.com/x"), 6),
        Err(BadAddress),
        "H2"
    );
    assert_eq!(
        redirect_target(start, Some("/x"), 1),
        Ok("https://github.com/x".into()),
        "H3"
    );
    assert!(
        redirect_target(
            start,
            Some("https://Objects.GitHubUserContent.COM.:443/x"),
            1
        )
        .is_ok(),
        "H4"
    );
    for (id, loc) in [
        ("H5", "http://objects.githubusercontent.com/x"),
        ("H6", "https://objects.githubusercontent.com:8443/x"),
        ("H7", "https://a@github.com/x"),
        ("H8", "https://192.0.2.1/x"),
        ("H9", "https://evilgithubusercontent.com/x"),
        ("H10", "https://githubusercontent.com.example/x"),
    ] {
        assert_eq!(
            redirect_target(start, Some(loc), 1),
            Err(BadAddress),
            "{id}"
        );
    }
    assert_eq!(redirect_target(start, None, 1), Err(BadAddress), "H11");
    assert!(redirect_target(start, Some("https://api.github.com/x"), 1).is_ok());
    assert!(redirect_target(start, Some("https://githubusercontent.com/x"), 1).is_ok());
}

// ------------------------------------------------------------------ building packages in memory

fn pad4(b: &mut Vec<u8>) {
    while !b.len().is_multiple_of(4) {
        b.push(0);
    }
}

fn record(key: &str, value: &[u8], kind: u16, vlen: u16, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0, 0];
    b.extend(vlen.to_le_bytes());
    b.extend(kind.to_le_bytes());
    for u in key.encode_utf16().chain([0]) {
        b.extend(u.to_le_bytes());
    }
    if !value.is_empty() {
        pad4(&mut b);
        b.extend(value);
    }
    for c in children {
        pad4(&mut b);
        b.extend(c);
    }
    let len = b.len() as u16;
    b[..2].copy_from_slice(&len.to_le_bytes());
    b
}

fn string(key: &str, text: &str) -> Vec<u8> {
    let mut v = Vec::new();
    for u in text.encode_utf16().chain([0]) {
        v.extend(u.to_le_bytes());
    }
    record(key, &v, 1, text.encode_utf16().count() as u16 + 1, &[])
}

#[derive(Clone)]
struct Pe {
    machine: u16,
    characteristics: u16,
    subsystem: u16,
    magic: u16,
    version: [u16; 4],
    fixed_signature: u32,
    block: &'static str,
    product: Option<&'static str>,
    file_version: Option<&'static str>,
    resources: usize,
    fourth_level: bool,
    stated_size: Option<u32>,
    data_outside: bool,
}

impl Default for Pe {
    fn default() -> Pe {
        Pe {
            machine: 0x8664,
            characteristics: 0x22,
            subsystem: 2,
            magic: 0x20B,
            version: [3, 0, 0, 0],
            fixed_signature: 0xFEEF_04BD,
            block: "040904B0",
            product: Some("Holm"),
            file_version: Some("3.0.0.0"),
            resources: 1,
            fourth_level: false,
            stated_size: None,
            data_outside: false,
        }
    }
}

impl Pe {
    fn version_info(&self) -> Vec<u8> {
        let [a, b, c, d] = self.version.map(u32::from);
        let mut fixed = Vec::new();
        for w in [
            self.fixed_signature,
            0x1_0000,
            a << 16 | b,
            c << 16 | d,
            a << 16 | b,
            c << 16 | d,
        ] {
            fixed.extend(w.to_le_bytes());
        }
        fixed.resize(52, 0);
        let mut strings = Vec::new();
        if let Some(p) = self.product {
            strings.push(string("ProductName", p));
        }
        if let Some(f) = self.file_version {
            strings.push(string("FileVersion", f));
        }
        let table = record(self.block, &[], 1, 0, &strings);
        let sfi = record("StringFileInfo", &[], 1, 0, &[table]);
        let var = record(
            "VarFileInfo",
            &[],
            1,
            0,
            &[record("Translation", &[0x09, 0x04, 0xB0, 0x04], 0, 4, &[])],
        );
        record("VS_VERSION_INFO", &fixed, 0, 52, &[sfi, var])
    }

    fn build(&self) -> Vec<u8> {
        let vi = self.version_info();
        // Resource section at file 0x200, address 0x1000.
        let mut rs = Vec::new();
        let dir = |rs: &mut Vec<u8>, entries: &[(u32, u32)]| {
            rs.extend([0u8; 12]);
            rs.extend(0u16.to_le_bytes());
            rs.extend((entries.len() as u16).to_le_bytes());
            for (id, off) in entries {
                rs.extend(id.to_le_bytes());
                rs.extend(off.to_le_bytes());
            }
        };
        let n = self.resources as u32;
        // Level 1 at 0, level 2 at 0x18, level 3 at 0x30, data entries from 0x30 + 16 + 8n.
        dir(&mut rs, &[(16, 0x8000_0000 | 0x18)]);
        dir(&mut rs, &[(1, 0x8000_0000 | 0x30)]);
        let data_at = 0x30 + 16 + 8 * n;
        let entries: Vec<(u32, u32)> = (0..n)
            .map(|i| {
                let off = data_at + 16 * i;
                (
                    0x409 + i,
                    if self.fourth_level {
                        0x8000_0000 | off
                    } else {
                        off
                    },
                )
            })
            .collect();
        dir(&mut rs, &entries);
        let vi_at = data_at + 16 * n;
        for _ in 0..n {
            let rva = if self.data_outside {
                0x9000
            } else {
                0x1000 + vi_at
            };
            rs.extend(rva.to_le_bytes());
            rs.extend(self.stated_size.unwrap_or(vi.len() as u32).to_le_bytes());
            rs.extend([0u8; 8]);
        }
        rs.extend(&vi);
        let mut f = vec![0u8; 0x200];
        f[..2].copy_from_slice(b"MZ");
        f[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        let p = 0x40;
        f[p..p + 4].copy_from_slice(b"PE\0\0");
        f[p + 4..p + 6].copy_from_slice(&self.machine.to_le_bytes());
        f[p + 6..p + 8].copy_from_slice(&1u16.to_le_bytes());
        f[p + 20..p + 22].copy_from_slice(&240u16.to_le_bytes());
        f[p + 22..p + 24].copy_from_slice(&self.characteristics.to_le_bytes());
        let o = p + 24;
        f[o..o + 2].copy_from_slice(&self.magic.to_le_bytes());
        f[o + 68..o + 70].copy_from_slice(&self.subsystem.to_le_bytes());
        f[o + 108..o + 112].copy_from_slice(&16u32.to_le_bytes());
        f[o + 128..o + 132].copy_from_slice(&0x1000u32.to_le_bytes());
        f[o + 132..o + 136].copy_from_slice(&(rs.len() as u32).to_le_bytes());
        let s = o + 240;
        f[s..s + 6].copy_from_slice(b".rsrc\0");
        f[s + 8..s + 12].copy_from_slice(&(rs.len() as u32).to_le_bytes());
        f[s + 12..s + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        f[s + 16..s + 20].copy_from_slice(&(rs.len() as u32).to_le_bytes());
        f[s + 20..s + 24].copy_from_slice(&0x200u32.to_le_bytes());
        f.extend(rs);
        f
    }
}

fn program() -> Vec<u8> {
    Pe::default().build()
}

#[derive(Clone)]
struct Entry {
    name: Vec<u8>,
    data: Vec<u8>,
    external: u32,
    flags: u16,
    method: u16,
    stated: Option<u32>,
    crc: Option<u32>,
    deflate: bool,
}

fn entry(name: &str, data: &[u8]) -> Entry {
    Entry {
        name: name.as_bytes().to_vec(),
        data: data.to_vec(),
        external: 0x20,
        flags: 0,
        method: 0,
        stated: None,
        crc: None,
        deflate: false,
    }
}

fn crc(data: &[u8]) -> u32 {
    let mut c = inflate::Crc32::default();
    c.update(data);
    c.finish()
}

/// Deflate made of stored blocks: valid method 8 data without a compressor.
fn stored_deflate(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let chunks: Vec<&[u8]> = if data.is_empty() {
        vec![&[][..]]
    } else {
        data.chunks(65_535).collect()
    };
    for (i, c) in chunks.iter().enumerate() {
        out.push((i == chunks.len() - 1) as u8);
        out.extend((c.len() as u16).to_le_bytes());
        out.extend((!(c.len() as u16)).to_le_bytes());
        out.extend(*c);
    }
    out
}

fn zip(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for e in entries {
        let packed = if e.deflate {
            stored_deflate(&e.data)
        } else {
            e.data.clone()
        };
        let method = if e.deflate { 8 } else { e.method };
        let size = e.stated.unwrap_or(e.data.len() as u32);
        let c = e.crc.unwrap_or_else(|| crc(&e.data));
        let local = out.len() as u32;
        let head = |sig: u32, cd: bool| {
            let mut h = Vec::new();
            h.extend(sig.to_le_bytes());
            if cd {
                h.extend(0x14u16.to_le_bytes());
            }
            h.extend(0x14u16.to_le_bytes());
            h.extend(e.flags.to_le_bytes());
            h.extend(method.to_le_bytes());
            h.extend(0u16.to_le_bytes());
            h.extend(0x5d9bu16.to_le_bytes());
            h.extend(c.to_le_bytes());
            h.extend((packed.len() as u32).to_le_bytes());
            h.extend(size.to_le_bytes());
            h.extend((e.name.len() as u16).to_le_bytes());
            h.extend(0u16.to_le_bytes());
            h
        };
        out.extend(head(0x0403_4b50, false));
        out.extend(&e.name);
        out.extend(&packed);
        let mut h = head(0x0201_4b50, true);
        h.extend([0u8; 6]);
        h.extend(e.external.to_le_bytes());
        h.extend(local.to_le_bytes());
        h.extend(&e.name);
        cd.extend(h);
    }
    let cd_at = out.len() as u32;
    out.extend(&cd);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((cd.len() as u32).to_le_bytes());
    out.extend(cd_at.to_le_bytes());
    out.extend([0u8; 2]);
    out
}

fn base_entries() -> Vec<Entry> {
    vec![
        entry("Holm.exe", &program()),
        entry("LICENSE", b"L"),
        entry("README.txt", b"R"),
    ]
}

fn unpack(bytes: &[u8]) -> Result<Vec<u8>, InstallError> {
    let mut out = Vec::new();
    unpack_program(Cursor::new(bytes), &mut out)?;
    Ok(out)
}

/// Unpacks and checks the program as C.4 does, for an offer of 3.0.0.
fn accepted(bytes: &[u8]) -> Result<(), InstallError> {
    let exe = unpack(bytes)?;
    pe::check_program(&mut Cursor::new(exe), Version([3, 0, 0, 0]))
        .map_err(InstallError::Package)?;
    Ok(())
}

// ------------------------------------------------------------------ U2: packages

#[test]
fn u2_z1_layout_is_built_byte_for_byte() {
    let z1 = zip(&[
        entry("Holm.exe", b"MZ"),
        entry("LICENSE", b"L"),
        entry("README.txt", b"R"),
    ]);
    assert_eq!(z1.len(), 304);
    assert_eq!(hex(&holm_crypto::sha256(&[&z1])), Z1_SHA);
    // It passes the archive rules and fails the program check (two bytes).
    assert_eq!(unpack(&z1), Ok(b"MZ".to_vec()));
    assert_eq!(
        accepted(&z1),
        Err(InstallError::Package(PackageRule::Header))
    );
}

#[test]
fn u2_archive_rules_z2_to_z27() {
    let with = |extra: Vec<Entry>| {
        let mut e = base_entries();
        e.extend(extra);
        zip(&e)
    };
    let ok = |id: &str, z: Vec<u8>| assert_eq!(accepted(&z), Ok(()), "{id}");
    ok("Z2", with(vec![]));
    ok("Z3", with(vec![entry("THIRD-PARTY.txt", b"x")]));
    ok("Z4", with(vec![entry("NOTES.MD", b"x")]));
    ok("Z5", with(vec![entry("big.txt", &vec![0; 16_777_216])]));
    let refused = |id: &str, z: Vec<u8>| assert!(accepted(&z).is_err(), "{id}");
    refused("Z6", with(vec![entry("NOTICE", b"")]));
    refused("Z7", with(vec![entry("LICENSE-MIT", b"x")]));
    refused("Z8", with(vec![entry("License", b"x")]));
    refused("Z9", with(vec![entry("holm.exe", b"x")]));
    refused("Z10", with(vec![entry("a.dll", b"x")]));
    refused("Z11", with(vec![entry("docs/", b"")]));
    refused("Z12", with(vec![entry("Holm.exe", &program())]));
    refused("Z13", with(vec![entry("big.txt", &vec![0; 16_777_217])]));
    let mut link = entry("x.txt", b"x");
    link.external = 0xA1FF_0000;
    refused("Z14", with(vec![link]));
    refused(
        "Z15",
        with((0..18).map(|i| entry(&format!("f{i}.txt"), b"x")).collect()),
    );
    assert_eq!(
        accepted(&zip(&[entry("LICENSE", b"L")])),
        Err(InstallError::Package(PackageRule::NoProgram)),
        "Z16"
    );
    let mut e = base_entries();
    e[0].stated = Some(0);
    refused("Z17", zip(&e));
    for (id, name) in [
        ("Z18", "a\\b.txt"),
        ("Z19", "C:x.txt"),
        ("Z20", "."),
        ("Z21", ".."),
        ("Z22", ""),
    ] {
        refused(id, with(vec![entry(name, b"x")]));
    }
    let mut e = base_entries();
    e[0] = entry("Holm.exe", &[0]);
    e[0].stated = Some(536_870_913);
    e[0].deflate = true;
    assert_eq!(
        accepted(&zip(&e)),
        Err(InstallError::Package(PackageRule::Entry(0))),
        "Z23"
    );
    let mut e = base_entries();
    e[0].stated = Some(e[0].data.len() as u32 + 1);
    assert_eq!(
        accepted(&zip(&e)),
        Err(InstallError::Package(PackageRule::ProgramSize)),
        "Z24"
    );
    e[0].deflate = true;
    assert_eq!(
        accepted(&zip(&e)),
        Err(InstallError::Package(PackageRule::ProgramSize)),
        "Z24 deflate"
    );
    let mut enc = entry("x.txt", b"x");
    enc.flags = 1;
    refused("Z25", with(vec![enc]));
    let mut m12 = entry("x.txt", b"x");
    m12.method = 12;
    refused("Z26", with(vec![m12]));
    let mut e = base_entries();
    e[0].crc = Some(crc(&e[0].data) ^ 1);
    assert_eq!(
        accepted(&zip(&e)),
        Err(InstallError::Package(PackageRule::ProgramSize)),
        "Z27"
    );
    e[0].deflate = true;
    assert_eq!(
        accepted(&zip(&e)),
        Err(InstallError::Package(PackageRule::ProgramSize)),
        "Z27 deflate"
    );
    // A Deflate `Holm.exe` is unpacked and accepted; 20 entries are fine; a wrong CRC of another entry is not read.
    let mut e = base_entries();
    e[0].deflate = true;
    ok("deflate", zip(&e));
    ok(
        "20 entries",
        with((0..17).map(|i| entry(&format!("f{i}.txt"), b"x")).collect()),
    );
    let mut other = entry("x.md", b"x");
    other.crc = Some(0);
    ok("other crc", with(vec![other, entry("a.PDB", b"x")]));
    // Garbage is not an archive.
    assert_eq!(
        accepted(b"PK not a zip"),
        Err(InstallError::Package(PackageRule::Archive))
    );
}

#[test]
fn u2_downloads_d1_to_d4() {
    let pkg = zip(&base_entries());
    let sha = hex(&holm_crypto::sha256(&[&pkg]));
    let body = answer(
        HEAD,
        &[
            &PKG.replace("304", &pkg.len().to_string())
                .replace(Z1_SHA, &sha),
            SIG,
        ],
    );
    let CheckVerdict::Offer(offer) = verdict(&body) else {
        panic!()
    };
    let run = |cl: Option<u64>, bytes: &[u8]| -> Result<(), InstallError> {
        let mut c = DownloadCheck::new(&offer, cl)?;
        for chunk in bytes.chunks(100) {
            c.feed(chunk)?;
        }
        c.finish()
    };
    let n = pkg.len() as u64;
    assert_eq!(run(Some(n), &pkg), Ok(()));
    assert_eq!(run(None, &pkg), Ok(()));
    assert_eq!(run(Some(n + 1), &pkg), Err(InstallError::Network), "D1");
    assert_eq!(
        run(None, &pkg[..pkg.len() - 1]),
        Err(InstallError::Network),
        "D2"
    );
    let mut long = pkg.clone();
    long.push(0);
    assert_eq!(run(None, &long), Err(InstallError::Network), "D3");
    let mut changed = pkg.clone();
    changed[10] ^= 1;
    assert_eq!(run(None, &changed), Err(InstallError::Digest), "D4");
    // A progress step at each new whole percent.
    let mut c = DownloadCheck::new(&offer, None).unwrap();
    let steps: Vec<u8> = pkg.iter().filter_map(|b| c.feed(&[*b]).unwrap()).collect();
    assert_eq!(steps, (1..=100).collect::<Vec<u8>>());
    // The verified package.
    let exe = unpack(&pkg).unwrap();
    let id = Id::from_random([7; 16]);
    let v = verify_program(
        &offer,
        id.clone(),
        PathBuf::from("Holm.exe"),
        Cursor::new(&exe),
    )
    .unwrap();
    assert_eq!(
        (v.size(), v.sha256(), v.version()),
        (
            exe.len() as u64,
            &holm_crypto::sha256(&[&exe]),
            Version([3, 0, 0, 0])
        )
    );
    assert_eq!(v.id(), &id);
    assert_eq!(still_newer(&offer, RUNNING), Ok(()));
    assert_eq!(
        still_newer(&offer, Version([3, 0, 0, 0])),
        Err(InstallError::NotNewer)
    );
}

#[test]
fn u2_program_p1_to_p9() {
    let check = |pe: Pe| pe::check_program(&mut Cursor::new(pe.build()), Version([3, 0, 0, 0]));
    assert!(check(Pe::default()).is_ok());
    let header = Err(PackageRule::Header);
    let version = Err(PackageRule::Version);
    assert_eq!(
        check(Pe {
            machine: 0x014C,
            ..Pe::default()
        })
        .map(|_| ()),
        header,
        "P1"
    );
    assert_eq!(
        check(Pe {
            characteristics: 0x2022,
            ..Pe::default()
        })
        .map(|_| ()),
        header,
        "P2"
    );
    assert_eq!(
        check(Pe {
            subsystem: 3,
            ..Pe::default()
        })
        .map(|_| ()),
        header,
        "P3"
    );
    assert_eq!(
        check(Pe {
            magic: 0x10B,
            ..Pe::default()
        })
        .map(|_| ()),
        header,
        "P4"
    );
    assert_eq!(
        check(Pe {
            resources: 2,
            ..Pe::default()
        })
        .map(|_| ()),
        version,
        "P5"
    );
    assert_eq!(
        check(Pe {
            fixed_signature: 0,
            ..Pe::default()
        })
        .map(|_| ()),
        version,
        "P6"
    );
    assert_eq!(
        check(Pe {
            fourth_level: true,
            ..Pe::default()
        })
        .map(|_| ()),
        version,
        "P7"
    );
    assert_eq!(
        check(Pe {
            stated_size: Some(65_536),
            ..Pe::default()
        })
        .map(|_| ()),
        version,
        "P8"
    );
    assert_eq!(
        check(Pe {
            data_outside: true,
            ..Pe::default()
        })
        .map(|_| ()),
        version,
        "P9"
    );
    // File version and the strings (UPD-024, UPD-025; 5.4 variants in memory).
    assert_eq!(
        check(Pe {
            version: [3, 0, 1, 0],
            ..Pe::default()
        })
        .map(|_| ()),
        version
    );
    let name = Err(PackageRule::ProductName);
    assert_eq!(
        check(Pe {
            product: Some("holm"),
            ..Pe::default()
        })
        .map(|_| ()),
        name
    );
    assert_eq!(
        check(Pe {
            product: Some("Holm "),
            ..Pe::default()
        })
        .map(|_| ()),
        name
    );
    assert_eq!(
        check(Pe {
            product: None,
            ..Pe::default()
        })
        .map(|_| ()),
        name
    );
    assert_eq!(
        check(Pe {
            file_version: None,
            ..Pe::default()
        })
        .map(|_| ()),
        name
    );
    assert_eq!(
        check(Pe {
            file_version: Some(""),
            ..Pe::default()
        })
        .map(|_| ()),
        name
    );
    assert_eq!(
        check(Pe {
            block: "040904E4",
            ..Pe::default()
        })
        .map(|_| ()),
        name
    );
    assert!(
        check(Pe {
            block: "040904b0",
            ..Pe::default()
        })
        .is_ok()
    );
    // A four-part tag needs its fourth part in the program (2.5).
    let four = Pe {
        version: [2, 10, 1, 1],
        ..Pe::default()
    }
    .build();
    assert!(pe::check_program(&mut Cursor::new(four), Version([2, 10, 1, 1])).is_ok());
    // Cut files never read outside themselves.
    let full = program();
    for cut in [0, 1, 0x3F, 0x50, 0x140, 0x200, full.len() - 1] {
        assert!(
            pe::read_program(&mut Cursor::new(&full[..cut])).is_err(),
            "cut at {cut}"
        );
    }
}

// ------------------------------------------------------------------ U3: signature

const SIG1: &str = "ed25519 1 xwt4pcUrojh1ptuHtjGBCl5EvNgM+fRB4ac+mzvCFSU8CzIWoTprAYtLw0Sil5+cEF+yjwsFpHm1p4EkBgFHAA==\n";
const SIG2: &str = "ed25519 2 5HAFwegLr7stajfMAQi5Gpm10pAK8IDA30DKzxVmawS32KxPznEzsfmbmjvIYhmBOraqkfIGrNQDQXhVuXEFCw==\n";

fn z1_sha() -> [u8; 32] {
    let mut s = [0u8; 32];
    for (i, b) in s.iter_mut().enumerate() {
        *b = u8::from_str_radix(&Z1_SHA[2 * i..2 * i + 2], 16).unwrap();
    }
    s
}

fn sig_ok(line: &str) -> bool {
    verify_parts(
        line.as_bytes(),
        "v3.0.0",
        "Holm-3.0.0-win-x64.zip",
        304,
        &z1_sha(),
        &keys(),
    )
    .is_ok()
}

#[test]
fn u3_signature() {
    assert!(sig_ok(SIG1));
    assert!(sig_ok(SIG2));
    // Through the offer of 5.2.
    let CheckVerdict::Offer(o) = verdict(&base(HEAD)) else {
        panic!()
    };
    assert_eq!(sig::verify(SIG1.as_bytes(), &o, &keys()), Ok(()));
    assert_eq!(
        sig::message("v3.0.0", "Holm-3.0.0-win-x64.zip", 304, &z1_sha()),
        format!("Holm update\nv3.0.0\nHolm-3.0.0-win-x64.zip\n304\n{Z1_SHA}\n")
    );
    // Each refusal of E.7.
    let refused = [
        SIG1.replacen("ed25519", "Ed25519", 1),
        SIG1.replacen("ed25519", "rsa", 1),
        SIG1.replacen(" 1 ", " 3 ", 1),
        SIG1.replacen(" 1 ", " 01 ", 1),
        SIG1.replacen(" 1 ", " 2 ", 1),
        SIG1.replacen(" 1 ", "  1 ", 1),
        SIG1.replacen(" 1 ", "\t1 ", 1),
        SIG1.trim_end().to_owned(),
        format!("{}\r\n", SIG1.trim_end()),
        format!("{SIG1}\n"),
        format!("{SIG1}x\n"),
        format!(" {SIG1}"),
        SIG1.replacen("==\n", "=\n", 1),
        SIG1.replacen("==\n", "\n", 1),
        SIG1.replacen("xwt4", "-wt4", 1),
        SIG1.replacen("xwt4", "ywt4", 1),
        SIG1.replacen("AA==", "AB==", 1),
        format!("{} extra\n", SIG1.trim_end()),
    ];
    for (i, line) in refused.iter().enumerate() {
        assert!(!sig_ok(line), "refusal {i}: {line:?}");
    }
    assert!(
        verify_parts(
            &vec![b'a'; 513],
            "v3.0.0",
            "Holm-3.0.0-win-x64.zip",
            304,
            &z1_sha(),
            &keys()
        )
        .is_err()
    );
    // A good signature with a changed digest, size, tag or name.
    let mut other = z1_sha();
    other[0] ^= 1;
    let line = SIG1.as_bytes();
    assert!(
        verify_parts(
            line,
            "v3.0.0",
            "Holm-3.0.0-win-x64.zip",
            304,
            &other,
            &keys()
        )
        .is_err()
    );
    assert!(
        verify_parts(
            line,
            "v3.0.0",
            "Holm-3.0.0-win-x64.zip",
            305,
            &z1_sha(),
            &keys()
        )
        .is_err()
    );
    assert!(
        verify_parts(
            line,
            "3.0.0",
            "Holm-3.0.0-win-x64.zip",
            304,
            &z1_sha(),
            &keys()
        )
        .is_err()
    );
    assert!(
        verify_parts(
            line,
            "v3.0.0",
            "Holm-3.0.1-win-x64.zip",
            304,
            &z1_sha(),
            &keys()
        )
        .is_err()
    );
    // Keys swapped: key 1's signature does not verify with key 2.
    let swapped = Keys {
        one: keys().two,
        two: keys().one,
    };
    assert!(
        verify_parts(
            line,
            "v3.0.0",
            "Holm-3.0.0-win-x64.zip",
            304,
            &z1_sha(),
            &swapped
        )
        .is_err()
    );
}

#[cfg(not(feature = "update-test"))]
#[test]
fn u3_built_in_keys_are_not_test_keys() {
    let k = sig::built_in_keys();
    assert_ne!(k.one, test_keys::ONE);
    assert_ne!(k.two, test_keys::TWO);
    assert!(!sig_ok_with(&k));
}

#[cfg(not(feature = "update-test"))]
fn sig_ok_with(k: &Keys) -> bool {
    verify_parts(
        SIG1.as_bytes(),
        "v3.0.0",
        "Holm-3.0.0-win-x64.zip",
        304,
        &z1_sha(),
        k,
    )
    .is_ok()
}

/// `ci.md` R5: the Judge's rules of E.7 with the two built-in keys on the release's own files.
#[test]
#[ignore = "run by ci.md R5 with HOLM_SIGNATURE_ZIP, HOLM_SIGNATURE_SIG and HOLM_SIGNATURE_TAG"]
fn release_signature() {
    let zip_path = std::env::var("HOLM_SIGNATURE_ZIP").expect("HOLM_SIGNATURE_ZIP");
    let sig_path = std::env::var("HOLM_SIGNATURE_SIG").expect("HOLM_SIGNATURE_SIG");
    let tag = std::env::var("HOLM_SIGNATURE_TAG").expect("HOLM_SIGNATURE_TAG");
    let pkg = std::fs::read(&zip_path).expect("package");
    let line = std::fs::read(&sig_path).expect("signature");
    let v = tag.strip_prefix('v').unwrap_or(&tag);
    let name = format!("Holm-{v}-win-x64.zip");
    let sha = holm_crypto::sha256(&[&pkg]);
    assert_eq!(
        verify_parts(
            &line,
            &tag,
            &name,
            pkg.len() as u64,
            &sha,
            &sig::built_in_keys()
        ),
        Ok(()),
        "the signature of {name} does not verify"
    );
}

// ------------------------------------------------------------------ U11, U14: versions

#[test]
fn u11_staged_version_equal_to_running_is_refused() {
    let pkg = zip(&base_entries());
    let sha = hex(&holm_crypto::sha256(&[&pkg]));
    let body = answer(
        HEAD,
        &[
            &PKG.replace("304", &pkg.len().to_string())
                .replace(Z1_SHA, &sha),
            SIG,
        ],
    );
    let CheckVerdict::Offer(offer) = verdict(&body) else {
        panic!()
    };
    let exe = unpack(&pkg).unwrap();
    let v = verify_program(
        &offer,
        Id::from_random([1; 16]),
        PathBuf::from("x"),
        Cursor::new(&exe),
    )
    .unwrap();
    assert_eq!(check_staged(&v, RUNNING, Cursor::new(&exe)), Ok(()));
    assert_eq!(
        check_staged(&v, Version([3, 0, 0, 0]), Cursor::new(&exe)),
        Err(InstallError::NotNewer)
    );
    let mut other = exe.clone();
    other.push(0);
    assert_eq!(
        check_staged(&v, RUNNING, Cursor::new(&other)),
        Err(InstallError::Disk)
    );
    // Rows and codes of T3.
    assert_eq!(
        (InstallError::Digest.row(), InstallError::Digest.code()),
        (4, "HM-C01")
    );
    assert_eq!(
        (
            InstallError::Signature.row(),
            InstallError::Signature.code()
        ),
        (5, "HM-C01")
    );
    assert_eq!(
        (
            InstallError::Package(PackageRule::Header).code(),
            InstallError::ProgramFolder.row()
        ),
        ("HM-P01", 7)
    );
    assert_eq!(
        (CheckError::Answer.row(), CheckError::Network.code()),
        (5, "HM-I01")
    );
}

#[test]
fn u14_label_and_file_version() {
    assert_eq!(label("3.0.0", "Grassholm"), "3.0.0 \u{2022} Grassholm");
    assert_eq!(label("3.0.0", ""), "3.0.0");
    let v = Version::from_build("3.0.0").unwrap();
    assert_eq!(v.to_string(), "3.0.0");
    assert_eq!(v.file_version(), Some((3 << 16, 0)));
    assert_eq!(Version::from_build("65536.0.0"), None);
    assert_eq!(Version::from_build("v3.0.0"), None);
    assert_eq!(Version::from_build("3.0.0.1"), None);
    assert_eq!(Version([2, 10, 1, 1]).to_string(), "2.10.1.1");
}

// ------------------------------------------------------------------ U15: left-overs

#[test]
fn u15_leftover_names() {
    let id = "0123456789abcdef0123456789abcdef";
    use cleanup::*;
    for n in [
        format!(".winnotch-write-{id}"),
        format!(".winnotch-update-{id}.tmp"),
        format!(".winnotch-failed-{id}.exe"),
    ] {
        assert!(is_program_leftover(&n), "{n}");
    }
    for n in [
        format!(".winnotch-previous-{id}.exe"),
        ".winnotch-update-x.tmp".to_owned(),
        ".winnotch-update-xyz.tmp".to_owned(),
        format!(".winnotch-update-{}.tmp", id.to_uppercase()),
        format!(".winnotch-update-{id}0.tmp"),
        format!(".winnotch-update-{id}.tmp.bak"),
        "Holm.exe".to_owned(),
    ] {
        assert!(!is_program_leftover(&n), "{n}");
    }
    assert!(is_download_folder(&format!("Holm-update-{id}")));
    assert!(is_download_folder(&format!("WinNotch-update-{id}")));
    assert!(!is_download_folder("Holm-update-notes"));
    assert!(is_download_file("Holm-update-x", "download.sig"));
    assert!(!is_download_file("WinNotch-update-x", "download.zip"));
    assert!(!is_download_file("Holm-update-x", "other.txt"));
    for n in [
        "install.ps1",
        "helper.exe",
        "plan.json",
        "ready",
        "go",
        "cancel",
        "error.txt",
    ] {
        assert!(is_work_file(n));
    }
    assert!(!is_work_file("notes.txt"));
    assert_eq!(badges_folder(&format!("Holm-badges-1234-{id}")), Some(1234));
    assert_eq!(badges_folder(&format!("WinNotch-badges-7-{id}")), Some(7));
    assert_eq!(badges_folder(&format!("Holm-badges--{id}")), None);
    assert_eq!(badges_folder(&format!("Holm-badges-12a-{id}")), None);
    assert!(is_badges_file("wpndatabase.db-wal") && !is_badges_file("other.db"));
    // T7: age, links, folders.
    assert!(may_delete(false, true, 61));
    assert!(may_delete(false, true, 60));
    assert!(!may_delete(false, true, 59), "fresh file stays");
    assert!(!may_delete(true, false, 600), "link stays");
    assert!(!may_delete(false, false, 600), "a folder is not a file");
    assert!(may_remove_folder(false, true, false, 0), "emptied just now");
    assert!(
        !may_remove_folder(false, true, true, 10),
        "empty from the start and fresh"
    );
    assert!(
        !may_remove_folder(false, false, false, 600),
        "unknown entry keeps the folder"
    );
    assert!(!may_remove_folder(true, true, false, 600));
    // error.txt.
    assert_eq!(
        error_row(
            b"5\nThe new version closed during startup. The previous version was restored.\n"
        ),
        Some(5)
    );
    assert_eq!(error_row(helper::error_txt(2, "x").as_bytes()), Some(2));
    assert_eq!(error_row(b"7\nx\n"), None);
    assert_eq!(error_row(b"Something went wrong"), None);
    assert_eq!(error_row(b"5\nx"), None);
    assert_eq!(error_row(b"5\nx\ny\n"), None);
}

// ------------------------------------------------------------------ plan and U17: helper phases

fn prog_path() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\Users\t\My Holm [x] & 'y'\My Holm.exe")
    } else {
        PathBuf::from("/home/t/My Holm [x] & 'y'/My Holm.exe")
    }
}

fn plan() -> Plan {
    Plan::new(
        Id::from_random([0xAB; 16]),
        &prog_path(),
        [1; 32],
        [2; 32],
        Version([3, 0, 1, 0]),
        4321,
        133_000_000_000_000_000,
        HelperTexts::english(),
    )
    .unwrap()
}

fn work_folder(p: &Plan) -> PathBuf {
    Path::new("Updates").join(p.id().as_str())
}

#[test]
fn plan_paths_and_round_trip() {
    let p = plan();
    let id = p.id().as_str().to_owned();
    assert_eq!(id, "ab".repeat(16));
    let dir = prog_path().parent().unwrap().to_owned();
    assert_eq!(p.staged(), dir.join(format!(".winnotch-update-{id}.tmp")));
    assert_eq!(p.backup(), dir.join(format!(".winnotch-previous-{id}.exe")));
    let json = p.to_json();
    assert!(json.len() <= plan::MAX_PLAN);
    assert_eq!(
        Plan::read(json.as_bytes(), &work_folder(&p)),
        Some(p.clone())
    );
    // Another folder, a changed path, a too large plan, a relative program.
    assert_eq!(
        Plan::read(json.as_bytes(), Path::new("Updates/other")),
        None
    );
    let moved = json.replace(".winnotch-previous-", ".winnotch-prev-");
    assert_eq!(Plan::read(moved.as_bytes(), &work_folder(&p)), None);
    let outside = json.replacen("\"Staged\":\"", "\"Staged\":\"..", 1);
    assert_eq!(Plan::read(outside.as_bytes(), &work_folder(&p)), None);
    let mut big = json.clone().into_bytes();
    big.extend(vec![b' '; plan::MAX_PLAN]);
    assert_eq!(Plan::read(&big, &work_folder(&p)), None);
    assert!(
        Plan::new(
            Id::from_random([0; 16]),
            Path::new("Holm.exe"),
            [0; 32],
            [0; 32],
            Version([3, 0, 0, 0]),
            1,
            1,
            HelperTexts::english()
        )
        .is_none()
    );
    assert_eq!(Id::parse(&"A".repeat(32)), None);
    assert_eq!(Id::parse(&"a".repeat(31)), None);
    let pp = prog_path();
    assert_eq!(
        plan::download_folder(Path::new("T"), p.id()),
        Path::new("T").join(format!("Holm-update-{id}")).join(&id)
    );
    assert!(
        plan::probe_path(&pp, p.id())
            .unwrap()
            .ends_with(format!(".winnotch-write-{id}"))
    );
    assert!(
        plan::failed_path(&pp, p.id())
            .unwrap()
            .ends_with(format!(".winnotch-failed-{id}.exe"))
    );
}

fn found(p: &Plan) -> Found {
    Found {
        link: false,
        program_sha256: *p.old_sha256(),
        staged_sha256: *p.new_sha256(),
        staged_version: p.version(),
        backup_exists: false,
    }
}

fn report_of(s: Step) -> helper::Report {
    match s {
        Step::Report(r) => r,
        other => panic!("{other:?}"),
    }
}

#[test]
fn u17_helper_phases_t6() {
    let p = plan();
    let t = HelperTexts::english();
    let own = Version([3, 0, 0, 0]);
    // Plan.
    assert_eq!(
        helper::after_plan(Some(&p), Some(p.parent_start())),
        Step::Next(Phase::WaitOld)
    );
    for s in [
        helper::after_plan(None, Some(p.parent_start())),
        helper::after_plan(Some(&p), None),
        helper::after_plan(Some(&p), Some(1)),
    ] {
        let r = report_of(s);
        assert_eq!(
            (r.row, r.message, r.show_box, r.start_old, r.delete_staged),
            (1, None, false, false, false)
        );
    }
    // WaitOld: no go ends and deletes T; go but still running is row 2 without a box.
    assert_eq!(
        helper::after_wait(&p, true, false),
        Step::End {
            delete_staged: true
        }
    );
    assert_eq!(
        helper::after_wait(&p, false, false),
        Step::End {
            delete_staged: true
        }
    );
    let r = report_of(helper::after_wait(&p, false, true));
    assert_eq!(
        (r.row, r.show_box, r.start_old, r.delete_staged),
        (2, false, false, true)
    );
    assert_eq!(r.message.as_deref(), Some(t.not_closed.as_str()));
    assert_eq!(
        helper::after_wait(&p, true, true),
        Step::Next(Phase::Recheck)
    );
    // Recheck.
    assert_eq!(
        helper::recheck(&p, own, &found(&p)),
        Step::Next(Phase::Backup)
    );
    let bad: Vec<Found> = vec![
        Found {
            link: true,
            ..found(&p)
        },
        Found {
            program_sha256: [9; 32],
            ..found(&p)
        },
        Found {
            staged_sha256: [9; 32],
            ..found(&p)
        },
        Found {
            staged_version: Version([3, 0, 2, 0]),
            ..found(&p)
        },
        Found {
            backup_exists: true,
            ..found(&p)
        },
    ];
    for f in bad {
        let r = report_of(helper::recheck(&p, own, &f));
        assert_eq!(
            (
                r.row,
                r.show_box,
                r.start_old,
                r.delete_staged,
                r.delete_backup
            ),
            (3, true, true, true, false),
            "{f:?}"
        );
        assert_eq!(r.message.as_deref(), Some(t.changed.as_str()));
    }
    // U11: the plan's version equal to the helper's own is refused.
    assert_eq!(
        report_of(helper::recheck(&p, Version([3, 0, 1, 0]), &found(&p))).row,
        3
    );
    // Backup: room, copy; B deleted only if this run created it.
    assert!(helper::room(10 << 20, 9 << 20));
    assert!(!helper::room((9 << 20) + 1024, 9 << 20));
    assert_eq!(
        helper::after_backup(&p, true, true, true),
        Step::Next(Phase::Swap)
    );
    let r = report_of(helper::after_backup(&p, false, false, false));
    assert_eq!(
        (r.row, r.delete_backup, r.message.as_deref()),
        (3, false, Some(t.no_backup.as_str()))
    );
    assert!(report_of(helper::after_backup(&p, true, false, true)).delete_backup);
    assert!(
        !report_of(helper::after_backup(&p, true, false, false)).delete_backup,
        "an existing B stays"
    );
    // Swap with retries.
    assert!(helper::retry(RenameError::Locked, 0));
    assert!(helper::retry(RenameError::Locked, 9_750));
    assert!(!helper::retry(RenameError::Locked, 9_751));
    assert!(!helper::retry(RenameError::Other, 0));
    assert_eq!(helper::after_swap(&p, true), Step::Next(Phase::Verify));
    let r = report_of(helper::after_swap(&p, false));
    assert_eq!(
        (r.row, r.start_old, r.show_box, r.message.as_deref()),
        (4, true, true, Some(t.not_replaced.as_str()))
    );
    // Verify, Launch, Watch.
    assert_eq!(
        helper::after_verify(&p, p.new_sha256()),
        Step::Next(Phase::Launch)
    );
    assert_eq!(
        helper::after_verify(&p, &[0; 32]),
        Step::Restore(Cause::Changed)
    );
    assert_eq!(helper::after_launch(true), Step::Next(Phase::Watch));
    assert_eq!(
        helper::after_launch(false),
        Step::Restore(Cause::NotStarted)
    );
    assert_eq!(helper::after_watch(false), Step::Next(Phase::Done));
    assert_eq!(helper::after_watch(true), Step::Restore(Cause::Closed));
    assert_eq!(
        helper::after_done(),
        Step::End {
            delete_staged: false
        }
    );
    // Restore: row 5 with "restored", row 5 without it, row 6 naming B.
    let r = report_of(helper::after_restore(&p, Cause::Closed, true, true));
    assert_eq!(
        (r.row, r.start_old, r.show_box, r.delete_staged),
        (5, true, true, false)
    );
    assert_eq!(
        r.message.unwrap(),
        "The new version closed during startup. The previous version was restored."
    );
    let r = report_of(helper::after_restore(&p, Cause::NotStarted, true, false));
    assert_eq!((r.row, r.start_old), (5, false));
    assert_eq!(r.message.unwrap(), "The new version could not be started.");
    let r = report_of(helper::after_restore(&p, Cause::Changed, false, false));
    assert_eq!((r.row, r.start_old, r.delete_backup), (6, false, false));
    assert_eq!(
        r.message.unwrap(),
        format!(
            "An update file changed unexpectedly. Nothing else will be replaced. The previous version is available at: {}",
            p.backup().display()
        )
    );
    // D.12 and the phase names.
    assert!(helper::may_start_old(&p, true, p.old_sha256()));
    assert!(!helper::may_start_old(&p, false, p.old_sha256()));
    assert!(!helper::may_start_old(&p, true, p.new_sha256()));
    assert_eq!(Phase::from_name("Watch"), Some(Phase::Watch));
    assert_eq!(Phase::from_name("watch"), None);
    assert_eq!(helper::error_txt(5, "m"), "5\nm\n");
}
