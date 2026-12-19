//! The system's own check of who is at the computer: Windows Hello, with the
//! account's PIN or password where there is no camera or reader. Only whether
//! it was the person comes back.

use windows::core::HSTRING;
use windows::Security::Credentials::UI::{
    UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
};

/// Shows the system's question. Only ever called because the person pressed
/// something.
pub(crate) fn check(
    why: &'static str,
    done: impl FnOnce(bool) + Send + 'static,
) -> Result<(), String> {
    let failed = |_| "the system's check failed to start".to_owned();
    // Both answers take as long as the person does, so neither is waited for
    // on the window's thread.
    std::thread::Builder::new()
        .name("zephium-person".into())
        .spawn(move || {
            let ask = || -> windows::core::Result<bool> {
                let ready = UserConsentVerifier::CheckAvailabilityAsync()?.get()?;
                if ready != UserConsentVerifierAvailability::Available {
                    return Ok(false);
                }
                let why = HSTRING::from(format!("Zephium wants to {why}."));
                let said = UserConsentVerifier::RequestVerificationAsync(&why)?.get()?;
                Ok(said == UserConsentVerificationResult::Verified)
            };
            done(ask().unwrap_or(false));
        })
        .map(drop)
        .map_err(failed)
}
