//! Encrypting API keys for this Windows user (DPAPI) before they are stored.

/// Encrypts and decrypts what is written to disk. `protect` gives `None` when
/// this system has no way to, and the value is then kept in memory only.
pub trait Vault: Send + Sync {
    fn protect(&self, plain: &[u8]) -> Option<Vec<u8>>;
    fn unprotect(&self, sealed: &[u8]) -> Option<Vec<u8>>;
}

/// The operating system's protection.
pub struct SystemVault;

#[cfg(not(windows))]
impl Vault for SystemVault {
    fn protect(&self, _plain: &[u8]) -> Option<Vec<u8>> {
        None
    }

    fn unprotect(&self, _sealed: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

// The only unsafe code in the program: calls into Windows (DPAPI).
#[cfg(windows)]
#[allow(unsafe_code)]
mod dpapi {
    use super::{SystemVault, Vault};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr().cast_mut(),
        }
    }

    /// Copies what the system allocated and frees it.
    ///
    /// # Safety
    /// `out` must be what a successful DPAPI call filled in.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if out.pbData.is_null() {
            return Vec::new();
        }
        // SAFETY: the pointer is not null and the call said it holds cbData bytes.
        let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
        // SAFETY: the system allocated the buffer for us to free, once.
        unsafe { LocalFree(out.pbData.cast()) };
        bytes
    }

    impl Vault for SystemVault {
        fn protect(&self, plain: &[u8]) -> Option<Vec<u8>> {
            let input = blob(plain);
            let mut out = blob(&[]);
            // SAFETY: the input outlives the call, which only reads it, every
            // optional argument is null, and `out` is ours to be written.
            let ok = unsafe {
                CryptProtectData(
                    &input,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            // SAFETY: the call succeeded, so it filled `out`.
            (ok != 0).then(|| unsafe { take(out) })
        }

        fn unprotect(&self, sealed: &[u8]) -> Option<Vec<u8>> {
            let input = blob(sealed);
            let mut out = blob(&[]);
            // SAFETY: as for protect; no description is asked for.
            let ok = unsafe {
                CryptUnprotectData(
                    &input,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            // SAFETY: the call succeeded, so it filled `out`.
            (ok != 0).then(|| unsafe { take(out) })
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn what_windows_protects_it_can_read_back() {
        let sealed = SystemVault.protect(b"a key").unwrap();
        assert!(!sealed.windows(5).any(|w| w == b"a key"));
        assert_eq!(SystemVault.unprotect(&sealed).unwrap(), b"a key");
        assert_eq!(SystemVault.unprotect(b"not sealed"), None);
        for size in [0, 1, 4096, 1 << 20] {
            let plain = vec![7_u8; size];
            let sealed = SystemVault.protect(&plain).unwrap();
            assert_eq!(SystemVault.unprotect(&sealed).unwrap(), plain);
        }
    }
}
