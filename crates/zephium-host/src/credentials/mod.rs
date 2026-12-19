//! No credential values or relying parties enter the host. The engine owns
//! form filling. Passkey approval is a browser-wide, explicit native action.
use crate::owner::Result;
use std::sync::Arc;
use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Passkeys {
    Unchecked,
    Authorized,
    Denied,
    CanAsk,
    Pending,
    MissingEntitlement,
    Unavailable,
    SystemManaged,
}
pub struct Credentials {
    pub revision: u64,
    pub passkeys: Passkeys,
    pub manual_fill: bool,
}
pub enum CredentialAsk {
    Check,
    AuthorizePasskeys,
}
pub struct CredentialOwner(watch::Sender<Arc<Credentials>>);
impl CredentialOwner {
    pub(crate) fn new() -> Self {
        Self(
            watch::channel(Arc::new(Credentials {
                revision: 0,
                passkeys: Passkeys::Unchecked,
                manual_fill: cfg!(target_os = "macos"),
            }))
            .0,
        )
    }
    pub fn feed(&self) -> watch::Receiver<Arc<Credentials>> {
        self.0.subscribe()
    }
    /// Must be called by the foreground host on an explicit settings action.
    pub fn ask(&self, ask: CredentialAsk) -> Result<()> {
        #[cfg(windows)]
        {
            if matches!(ask, CredentialAsk::AuthorizePasskeys) {
                return Err("Windows manages passkeys.");
            }
            publish(&self.0, Passkeys::SystemManaged);
        }
        #[cfg(target_os = "macos")]
        {
            use std::sync::atomic::{AtomicBool, Ordering};
            static PENDING: AtomicBool = AtomicBool::new(false);
            if PENDING.load(Ordering::Acquire) {
                return Err("Finish the current passkey request first.");
            }
            let state = classify(zephium_engine::macos_passkey_authorization_state());
            if matches!(ask, CredentialAsk::Check) {
                publish(&self.0, state);
                return Ok(());
            }
            if state != Passkeys::CanAsk {
                return Err("Passkey approval isn’t available. Check system settings.");
            }
            if PENDING.swap(true, Ordering::AcqRel) {
                return Err(crate::owner::BUSY);
            }
            let owner = self.0.clone();
            publish(&self.0, Passkeys::Pending);
            if zephium_engine::request_macos_passkey_authorization(move |status| {
                publish(&owner, classify(status));
                PENDING.store(false, Ordering::Release)
            })
            .is_err()
            {
                PENDING.store(false, Ordering::Release);
                publish(&self.0, Passkeys::Unavailable);
                return Err("Couldn’t request passkey approval.");
            }
        }
        Ok(())
    }
}
/// The native control offers saved entries only in its focused text field.
/// No password is requested by, or returned to, the application.
pub(crate) fn suggestions(
    engine: &zephium_engine::WebviewEngine,
    item: zephium_core::ids::ItemId,
    url: &str,
) -> Result<()> {
    use zephium_core::ports::engine::{Engine, NativeDispatch};
    if !url::Url::parse(url)
        .is_ok_and(|u| u.scheme() == "https" && zephium_core::navigation::is_allowed(&u))
    {
        return Err("Open the secure version of this page first.");
    }
    match engine.autofill_password(item) {
        NativeDispatch::Scheduled => Ok(()),
        NativeDispatch::Unsupported => Err("Select the password field for system suggestions."),
        NativeDispatch::Rejected => Err("Select a sign-in field and try again."),
    }
}
fn publish(tx: &watch::Sender<Arc<Credentials>>, passkeys: Passkeys) {
    tx.send_modify(|old| {
        *old = Arc::new(Credentials {
            revision: old.revision + 1,
            passkeys,
            manual_fill: old.manual_fill,
        })
    });
}
#[cfg(target_os = "macos")]
fn classify(state: zephium_engine::MacosPasskeyAuthorizationState) -> Passkeys {
    use zephium_engine::MacosPasskeyAuthorizationState::*;
    match state {
        Authorized => Passkeys::Authorized,
        Denied => Passkeys::Denied,
        NotDetermined => Passkeys::CanAsk,
        EntitlementRequired => Passkeys::MissingEntitlement,
        Unknown | Unavailable => Passkeys::Unavailable,
    }
}
