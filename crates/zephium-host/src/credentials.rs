use crate::Client;
// On-demand browser credential capability projection.
//
// Password AutoFill remains owned by the native web engine. This module owns
// only the privileged-chrome visibility boundary for browser-level passkey
// authorization and never enumerates credentials or relying parties.

#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
#[cfg(target_os = "macos")]
static PASSKEY_AUTHORIZATION_REQUEST_PENDING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum BrowserPasskeyAuthorizationView {
    Authorized,
    Denied,
    NotDetermined,
    EntitlementRequired,
    Unknown,
    Unavailable,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type)]
pub struct BrowserCredentialCapabilityView {
    pub system_password_autofill: bool,
    pub passkey_authorization: BrowserPasskeyAuthorizationView,
    pub can_request_passkey_authorization: bool,
}

#[cfg(target_os = "macos")]
fn capability_view() -> BrowserCredentialCapabilityView {
    capability_view_from_state(zephium_engine::macos_passkey_authorization_state())
}

#[cfg(target_os = "macos")]
fn capability_view_from_state(
    state: zephium_engine::MacosPasskeyAuthorizationState,
) -> BrowserCredentialCapabilityView {
    let passkey_authorization = match state {
        zephium_engine::MacosPasskeyAuthorizationState::Authorized => {
            BrowserPasskeyAuthorizationView::Authorized
        }
        zephium_engine::MacosPasskeyAuthorizationState::Denied => {
            BrowserPasskeyAuthorizationView::Denied
        }
        zephium_engine::MacosPasskeyAuthorizationState::NotDetermined => {
            BrowserPasskeyAuthorizationView::NotDetermined
        }
        zephium_engine::MacosPasskeyAuthorizationState::EntitlementRequired => {
            BrowserPasskeyAuthorizationView::EntitlementRequired
        }
        zephium_engine::MacosPasskeyAuthorizationState::Unknown => {
            BrowserPasskeyAuthorizationView::Unknown
        }
        zephium_engine::MacosPasskeyAuthorizationState::Unavailable => {
            BrowserPasskeyAuthorizationView::Unavailable
        }
    };
    if !matches!(
        passkey_authorization,
        BrowserPasskeyAuthorizationView::NotDetermined
    ) {
        PASSKEY_AUTHORIZATION_REQUEST_PENDING.store(false, Ordering::Release);
    }
    BrowserCredentialCapabilityView {
        system_password_autofill: true,
        passkey_authorization,
        can_request_passkey_authorization: matches!(
            passkey_authorization,
            BrowserPasskeyAuthorizationView::NotDetermined
        ),
    }
}

#[cfg(not(target_os = "macos"))]
const fn capability_view() -> BrowserCredentialCapabilityView {
    BrowserCredentialCapabilityView {
        system_password_autofill: false,
        passkey_authorization: BrowserPasskeyAuthorizationView::Unsupported,
        can_request_passkey_authorization: false,
    }
}

/// Reads only platform capability state. It never enumerates credentials,
/// relying parties, or extension-owned vault data and never opens native UI.
pub fn browser_credential_capability(caller: &Client) -> BrowserCredentialCapabilityView {
    if !caller.current() {
        return BrowserCredentialCapabilityView {
            system_password_autofill: false,
            passkey_authorization: BrowserPasskeyAuthorizationView::Unavailable,
            can_request_passkey_authorization: false,
        };
    }
    capability_view()
}

/// Admits one user-initiated AuthenticationServices request. Native
/// settlement is projected back only to privileged browser chrome, and a
/// second request cannot overlap the first.
pub fn browser_passkey_authorization_request(caller: &Client) -> bool {
    if !caller.current() {
        return false;
    }

    #[cfg(not(target_os = "macos"))]
    {
        false
    }

    #[cfg(target_os = "macos")]
    {
        let current = capability_view();
        if !current.can_request_passkey_authorization
            || PASSKEY_AUTHORIZATION_REQUEST_PENDING
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            return false;
        }
        let app = caller.clone();
        let callback_app = app.clone();
        let scheduled = (app.services.dispatch)(Box::new(move || {
            if !callback_app.current() {
                PASSKEY_AUTHORIZATION_REQUEST_PENDING.store(false, Ordering::Release);
                return;
            }
            let completion_app = callback_app.clone();
            let result = zephium_engine::request_macos_passkey_authorization(move |state| {
                PASSKEY_AUTHORIZATION_REQUEST_PENDING.store(false, Ordering::Release);
                let view = capability_view_from_state(state);
                completion_app
                    .services
                    .events
                    .send(crate::Event::Credentials(view));
            });
            if result.is_err() {
                PASSKEY_AUTHORIZATION_REQUEST_PENDING.store(false, Ordering::Release);
                let view = BrowserCredentialCapabilityView {
                    system_password_autofill: true,
                    passkey_authorization: BrowserPasskeyAuthorizationView::Unavailable,
                    can_request_passkey_authorization: false,
                };
                callback_app
                    .services
                    .events
                    .send(crate::Event::Credentials(view));
            }
        }));
        if !scheduled {
            PASSKEY_AUTHORIZATION_REQUEST_PENDING.store(false, Ordering::Release);
            return false;
        }
        true
    }
}
