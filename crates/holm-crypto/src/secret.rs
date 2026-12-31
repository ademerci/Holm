//! Wiping holders of secrets (`crypto.md` *Types*): no `Debug`, no `Display`, wiped on drop.

use crate::{CryptoError, prim};
use zeroize::Zeroizing;

/// `N` secret bytes, wiped on drop.
pub struct Secret<const N: usize>(Zeroizing<[u8; N]>);

impl<const N: usize> Secret<N> {
    pub fn from_bytes(b: [u8; N]) -> Self {
        Self(Zeroizing::new(b))
    }
    pub fn expose(&self) -> &[u8; N] {
        &self.0
    }
}

impl<const N: usize> Clone for Secret<N> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// Secret bytes of any length, wiped on drop.
pub struct SecretBytes(Zeroizing<Vec<u8>>);

impl SecretBytes {
    pub fn new(b: Vec<u8>) -> Self {
        Self(Zeroizing::new(b))
    }
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

/// Random bytes for values that are not keys (device id, `J`, the meeting side, file names).
pub fn random_bytes<const N: usize>() -> Result<[u8; N], CryptoError> {
    let mut b = [0; N];
    prim::random(&mut b)?;
    Ok(b)
}

/// 32 new key bytes (the account data key, `secret.key`).
pub fn new_key_bytes() -> Result<Secret<32>, CryptoError> {
    let mut b = Zeroizing::new([0; 32]);
    prim::random(&mut *b)?;
    Ok(Secret(b))
}
