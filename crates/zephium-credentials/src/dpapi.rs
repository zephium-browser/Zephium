//! Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`) encryption at rest
//! scoped to the current Windows user account.
//!
//! Plaintext secrets are returned inside `Zeroizing<Vec<u8>>` and OS-allocated
//! output buffers are zeroized (when plaintext) and freed via an RAII drop
//! guard calling `LocalFree`.

pub use zeroize::Zeroizing;

/// Upper bound on a single secret payload encrypted through DPAPI (64 KiB).
pub const MAX_DPAPI_BYTES: usize = 64 * 1024;

/// Errors returned by DPAPI sealing and unsealing operations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DpapiError {
    /// Input exceeded [`MAX_DPAPI_BYTES`] or was invalid.
    InputTooLarge,
    /// Ciphertext payload was empty or malformed.
    InvalidCiphertext,
    /// OS DPAPI encryption failed.
    ProtectFailed,
    /// OS DPAPI decryption failed (wrong user, wrong purpose entropy, or corrupted blob).
    UnprotectFailed,
    /// DPAPI is only available on Windows.
    UnsupportedPlatform,
}

impl std::fmt::Display for DpapiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge => f.write_str("secret payload exceeds DPAPI size limit"),
            Self::InvalidCiphertext => f.write_str("encrypted payload is empty or malformed"),
            Self::ProtectFailed => f.write_str("Windows DPAPI failed to encrypt secret"),
            Self::UnprotectFailed => f.write_str("Windows DPAPI failed to decrypt secret"),
            Self::UnsupportedPlatform => f.write_str("Windows DPAPI is unavailable on this host"),
        }
    }
}

impl std::error::Error for DpapiError {}

/// Opaque encrypted secret bytes whose `Debug` implementation never reveals content.
#[derive(Clone, PartialEq, Eq)]
pub struct EncryptedSecret(Vec<u8>);

impl EncryptedSecret {
    /// Wraps raw ciphertext bytes after checking non-empty and upper size bounds.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, DpapiError> {
        if bytes.is_empty() || bytes.len() > MAX_DPAPI_BYTES * 2 {
            return Err(DpapiError::InvalidCiphertext);
        }
        Ok(Self(bytes))
    }

    /// Returns the opaque ciphertext bytes for persistence.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Consumes the wrapper and returns the opaque ciphertext bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

impl std::fmt::Debug for EncryptedSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EncryptedSecret([REDACTED; {} bytes])", self.0.len())
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ptr;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use zeroize::Zeroize;

    const ENTROPY_PREFIX: &[u8] = b"zephium:dpapi:v1:";

    /// RAII guard for a `CRYPT_INTEGER_BLOB` allocated by `CryptProtectData` or
    /// `CryptUnprotectData`. Optionally zeroizes the OS buffer before calling
    /// `LocalFree` so decrypted plaintext never lingers on the heap.
    struct LocalBlobGuard {
        blob: CRYPT_INTEGER_BLOB,
        zeroize_on_drop: bool,
    }

    impl LocalBlobGuard {
        fn slice(&self) -> Result<&[u8], DpapiError> {
            let len = self.blob.cbData as usize;
            if len == 0 {
                return Ok(&[]);
            }
            if self.blob.pbData.is_null() {
                return Err(DpapiError::UnprotectFailed);
            }
            // SAFETY: `pbData` was allocated by CryptProtectData/CryptUnprotectData
            // with `cbData` valid initialized bytes and remains owned until Drop.
            Ok(unsafe { std::slice::from_raw_parts(self.blob.pbData, len) })
        }
    }

    impl Drop for LocalBlobGuard {
        fn drop(&mut self) {
            if !self.blob.pbData.is_null() {
                if self.zeroize_on_drop && self.blob.cbData > 0 {
                    // SAFETY: `pbData` points to `cbData` writable bytes owned by this guard.
                    unsafe {
                        std::slice::from_raw_parts_mut(self.blob.pbData, self.blob.cbData as usize)
                            .zeroize();
                    }
                }
                // SAFETY: `pbData` was allocated by Win32 DPAPI via LocalAlloc and is freed once.
                unsafe {
                    LocalFree(self.blob.pbData.cast());
                }
                self.blob.pbData = ptr::null_mut();
                self.blob.cbData = 0;
            }
        }
    }

    fn build_entropy(purpose: &[u8]) -> Vec<u8> {
        let mut entropy = Vec::with_capacity(ENTROPY_PREFIX.len() + purpose.len());
        entropy.extend_from_slice(ENTROPY_PREFIX);
        entropy.extend_from_slice(purpose);
        entropy
    }

    pub(super) fn protect(plaintext: &[u8], purpose: &[u8]) -> Result<EncryptedSecret, DpapiError> {
        if plaintext.len() > MAX_DPAPI_BYTES {
            return Err(DpapiError::InputTooLarge);
        }
        let mut input_buf = Zeroizing::new(plaintext.to_vec());
        let input = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(input_buf.len()).map_err(|_| DpapiError::InputTooLarge)?,
            pbData: if input_buf.is_empty() {
                ptr::null_mut()
            } else {
                input_buf.as_mut_ptr()
            },
        };
        let mut entropy_buf = build_entropy(purpose);
        let entropy = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(entropy_buf.len()).map_err(|_| DpapiError::InputTooLarge)?,
            pbData: entropy_buf.as_mut_ptr(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        // SAFETY: `input` and `entropy` point to valid live buffers for the duration
        // of this synchronous Win32 call; `output` receives a LocalAlloc buffer owned
        // immediately by `LocalBlobGuard`.
        let ok = unsafe {
            CryptProtectData(
                &input,
                ptr::null(),
                &entropy,
                ptr::null_mut(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(DpapiError::ProtectFailed);
        }
        let guard = LocalBlobGuard {
            blob: output,
            zeroize_on_drop: false,
        };
        let bytes = guard.slice()?.to_vec();
        EncryptedSecret::from_bytes(bytes)
    }

    pub(super) fn unprotect(
        ciphertext: &EncryptedSecret,
        purpose: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, DpapiError> {
        let raw = ciphertext.as_bytes();
        if raw.is_empty() || raw.len() > MAX_DPAPI_BYTES * 2 {
            return Err(DpapiError::InvalidCiphertext);
        }
        let mut input_buf = raw.to_vec();
        let input = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(input_buf.len()).map_err(|_| DpapiError::InvalidCiphertext)?,
            pbData: input_buf.as_mut_ptr(),
        };
        let mut entropy_buf = build_entropy(purpose);
        let entropy = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(entropy_buf.len()).map_err(|_| DpapiError::InputTooLarge)?,
            pbData: entropy_buf.as_mut_ptr(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        // SAFETY: `input` and `entropy` reference valid live buffers for the duration
        // of this call; `output` is wrapped immediately by `LocalBlobGuard` with
        // zeroize-on-drop enabled so decrypted bytes are erased before `LocalFree`.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &entropy,
                ptr::null_mut(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(DpapiError::UnprotectFailed);
        }
        let guard = LocalBlobGuard {
            blob: output,
            zeroize_on_drop: true,
        };
        let slice = guard.slice()?;
        if slice.len() > MAX_DPAPI_BYTES {
            return Err(DpapiError::InputTooLarge);
        }
        Ok(Zeroizing::new(slice.to_vec()))
    }
}

/// Encrypts `plaintext` with Windows DPAPI scoped to the current Windows user
/// and bound to domain-separation `purpose` entropy.
pub fn protect_current_user(
    plaintext: &[u8],
    purpose: &[u8],
) -> Result<EncryptedSecret, DpapiError> {
    #[cfg(windows)]
    {
        imp::protect(plaintext, purpose)
    }
    #[cfg(not(windows))]
    {
        let _ = (plaintext, purpose);
        Err(DpapiError::UnsupportedPlatform)
    }
}

/// Decrypts an [`EncryptedSecret`] sealed by [`protect_current_user`] with the
/// matching `purpose` entropy, returning plaintext inside `Zeroizing<Vec<u8>>`.
pub fn unprotect_current_user(
    ciphertext: &EncryptedSecret,
    purpose: &[u8],
) -> Result<Zeroizing<Vec<u8>>, DpapiError> {
    #[cfg(windows)]
    {
        imp::unprotect(ciphertext, purpose)
    }
    #[cfg(not(windows))]
    {
        let _ = (ciphertext, purpose);
        Err(DpapiError::UnsupportedPlatform)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trip_hides_plaintext_and_enforces_purpose_entropy() {
        let secret = b"correct-horse-battery-staple-9876543210";
        let sealed = protect_current_user(secret, b"proxy-auth").expect("dpapi protect");
        assert!(
            !sealed
                .as_bytes()
                .windows(secret.len())
                .any(|window| window == secret),
            "ciphertext must not contain plaintext bytes"
        );
        let debug_text = format!("{sealed:?}");
        assert!(debug_text.contains("REDACTED"));
        assert!(!debug_text.contains("correct-horse"));

        let opened = unprotect_current_user(&sealed, b"proxy-auth").expect("dpapi unprotect");
        assert_eq!(opened.as_slice(), secret);

        // Wrong purpose entropy must fail decryption.
        assert_eq!(
            unprotect_current_user(&sealed, b"autofill-login"),
            Err(DpapiError::UnprotectFailed)
        );

        // Tampered ciphertext must fail decryption.
        let mut tampered = sealed.as_bytes().to_vec();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        let tampered = EncryptedSecret::from_bytes(tampered).expect("non-empty tampered");
        assert_eq!(
            unprotect_current_user(&tampered, b"proxy-auth"),
            Err(DpapiError::UnprotectFailed)
        );
    }

    #[test]
    fn dpapi_rejects_oversized_inputs() {
        let oversized = vec![b'a'; MAX_DPAPI_BYTES + 1];
        assert_eq!(
            protect_current_user(&oversized, b"test"),
            Err(DpapiError::InputTooLarge)
        );
    }
}
