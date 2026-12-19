#![cfg(target_os = "windows")]

//! Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`, CurrentUser scope) and
//! Windows display-name resolution (`WindowsIdentityPlatform.cs`).

use std::ptr;

use holm_platform::{IdentityError, IdentityPlatform};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData,
};

use crate::logic::identity::CRYPTPROTECT_UI_FORBIDDEN;
use crate::win32::native::display_name;

#[derive(Debug, Default)]
pub struct WindowsIdentityPlatform;

impl WindowsIdentityPlatform {
    pub fn new() -> Self {
        Self
    }
}

fn make_blob(bytes: &[u8], err: &'static str) -> Result<CRYPT_INTEGER_BLOB, IdentityError> {
    let len = u32::try_from(bytes.len()).map_err(|_| IdentityError::Crypto(err))?;
    Ok(CRYPT_INTEGER_BLOB {
        cbData: len,
        pbData: if bytes.is_empty() {
            ptr::null_mut()
        } else {
            bytes.as_ptr() as *mut u8
        },
    })
}

impl IdentityPlatform for WindowsIdentityPlatform {
    fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, IdentityError> {
        let in_blob = make_blob(data, "Data too large for DPAPI.")?;
        let entropy_blob = make_blob(entropy, "Entropy too large for DPAPI.")?;
        let entropy_ptr = if entropy.is_empty() {
            ptr::null()
        } else {
            &entropy_blob as *const CRYPT_INTEGER_BLOB
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                ptr::null(),
                entropy_ptr,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 {
            return Err(IdentityError::Crypto("DPAPI CryptProtectData failed."));
        }
        let sealed = if out_blob.cbData > 0 && !out_blob.pbData.is_null() {
            unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) }
                .to_vec()
        } else {
            Vec::new()
        };
        if !out_blob.pbData.is_null() {
            unsafe {
                LocalFree(out_blob.pbData.cast());
            }
        }
        Ok(sealed)
    }

    fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, IdentityError> {
        let in_blob = make_blob(data, "Data too large for DPAPI.")?;
        let entropy_blob = make_blob(entropy, "Entropy too large for DPAPI.")?;
        let entropy_ptr = if entropy.is_empty() {
            ptr::null()
        } else {
            &entropy_blob as *const CRYPT_INTEGER_BLOB
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                ptr::null_mut(),
                entropy_ptr,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 {
            return Err(IdentityError::Crypto("DPAPI CryptUnprotectData failed."));
        }
        let plain = if out_blob.cbData > 0 && !out_blob.pbData.is_null() {
            unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) }
                .to_vec()
        } else {
            Vec::new()
        };
        if !out_blob.pbData.is_null() {
            unsafe {
                LocalFree(out_blob.pbData.cast());
            }
        }
        Ok(plain)
    }

    fn account_name(&self) -> String {
        display_name()
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use crate::logic::identity::{ACCOUNT_ENTROPY, FRIENDS_KEY_ENTROPY};

    #[test]
    fn dpapi_protect_unprotect_roundtrip_and_entropy_isolation() {
        let id = WindowsIdentityPlatform::new();
        let plain = b"holm-dpapi-secret-payload";
        let sealed = id.protect(plain, FRIENDS_KEY_ENTROPY).unwrap();
        assert_ne!(sealed, plain);
        assert_eq!(id.unprotect(&sealed, FRIENDS_KEY_ENTROPY).unwrap(), plain);
        assert!(id.unprotect(&sealed, ACCOUNT_ENTROPY).is_err());

        let name = id.account_name();
        assert!(name.chars().count() <= 40);
    }
}
