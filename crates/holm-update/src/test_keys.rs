//! Public halves of the two test keys (`update.md` U3, W1, W2). Made with OpenSSL for tests only; the private
//! halves are not in the repository. Never built into a release (`sig.rs`).

pub const ONE: [u8; 32] = hex("9146d3fbc54c59fe8731e191d7554bdadfb877ec20d5f350620d13ebd4a1f58a");
pub const TWO: [u8; 32] = hex("40a1368e95818a475d1670e325cec293fdef01d9712e80bbcb0d055e63398f3f");

const fn nib(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => panic!("not hex"),
    }
}

const fn hex(s: &str) -> [u8; 32] {
    let b = s.as_bytes();
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = nib(b[2 * i]) << 4 | nib(b[2 * i + 1]);
        i += 1;
    }
    out
}
