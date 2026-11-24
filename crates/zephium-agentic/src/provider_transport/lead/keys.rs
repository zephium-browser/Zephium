//! One login-Keychain generic password per provider. Secrets are read only to
//! authenticate a call; presence is answered from attributes alone.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{oneshot, Semaphore};
use tokio::time::Instant;

#[cfg(feature = "probe-harness")]
use zephium_core::work::model::WorkModelError;
use zephium_core::work::model::WorkModelProvider;

use super::LeadSecret;
#[cfg(feature = "probe-harness")]
use super::{LeadCredential, LeadSecretFuture};

pub(crate) const OPENAI_SERVICE: &str = "app.zephium.agent-provider.openai";
pub(crate) const TYPESAFE_SERVICE: &str = "app.zephium.agent-provider.typesafe";
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) const PROVIDER_ACCOUNT: &str = "development";

/// Maximum time to get a model key, including time spent waiting for locks.
pub const KEY_READ_TIMEOUT: Duration = Duration::from_secs(15);
const NATIVE_READ_SLOTS: usize = 1;

/// Runs one blocking credential read at a time. An expired caller drops its
/// result channel while the worker keeps the slot until the native call ends.
pub async fn read_before<T: Send + 'static>(
    deadline: Instant,
    read: impl FnOnce() -> T + Send + 'static,
) -> Result<T, LeadKeyError> {
    static READER: Semaphore = Semaphore::const_new(NATIVE_READ_SLOTS);
    tokio::time::timeout_at(deadline, async {
        let slot = READER
            .acquire()
            .await
            .map_err(|_| LeadKeyError::Inaccessible)?;
        let (sender, receiver) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            if !sender.is_closed() && Instant::now() < deadline {
                let _ = sender.send(read());
            }
        });
        let result = receiver.await;
        if Instant::now() >= deadline {
            return Err(LeadKeyError::AwaitingApproval);
        }
        result.map_err(|_| LeadKeyError::Inaccessible)
    })
    .await
    .map_err(|_| LeadKeyError::AwaitingApproval)?
}

/// The Keychain service holding `provider`'s key, if it takes one.
pub fn service(provider: WorkModelProvider) -> Option<&'static str> {
    Some(match provider {
        WorkModelProvider::OpenAi => OPENAI_SERVICE,
        WorkModelProvider::Anthropic => "app.zephium.agent-provider.anthropic",
        WorkModelProvider::Google => "app.zephium.agent-provider.google",
        WorkModelProvider::DeepSeek => "app.zephium.agent-provider.deepseek",
        WorkModelProvider::OpenRouter => "app.zephium.agent-provider.openrouter",
        WorkModelProvider::XAi => "app.zephium.agent-provider.xai",
        WorkModelProvider::Mistral => "app.zephium.agent-provider.mistral",
        WorkModelProvider::Groq => "app.zephium.agent-provider.groq",
        WorkModelProvider::Cerebras => "app.zephium.agent-provider.cerebras",
        WorkModelProvider::Compatible => "app.zephium.agent-provider.compatible",
        WorkModelProvider::Cloud => return None,
    })
}

/// Content-free Keychain failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeadKeyError {
    /// No item for this provider.
    Missing,
    /// The Keychain refused or is unavailable.
    Inaccessible,
    /// The value is not a usable key.
    Invalid,
    /// The deadline expired during native access or while waiting for a turn.
    AwaitingApproval,
}

fn cache() -> &'static Mutex<HashMap<WorkModelProvider, Arc<LeadSecret>>> {
    static CACHE: std::sync::OnceLock<Mutex<HashMap<WorkModelProvider, Arc<LeadSecret>>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn forget(provider: WorkModelProvider) {
    if let Ok(mut cache) = cache().lock() {
        cache.remove(&provider);
    }
}

fn cached(provider: WorkModelProvider) -> Option<Arc<LeadSecret>> {
    cache().lock().ok()?.get(&provider).cloned()
}

/// Secret storage boundary. Tests supply memory implementations, never the OS vault.
pub trait KeyVault: Send + Sync {
    /// Read a key off the async executor.
    fn load(&self, provider: WorkModelProvider) -> Result<Arc<LeadSecret>, LeadKeyError>;
    /// Retain a key only after the caller accepts its timely result.
    fn remember(&self, _provider: WorkModelProvider, _secret: Arc<LeadSecret>) {}
    /// Replace a key off the async executor.
    fn store(&self, provider: WorkModelProvider, secret: LeadSecret) -> Result<(), LeadKeyError>;
    /// Remove a key off the async executor.
    fn clear(&self, provider: WorkModelProvider) -> Result<(), LeadKeyError>;
    /// Read presence without reading the secret.
    fn present(&self, provider: WorkModelProvider) -> Result<bool, LeadKeyError>;
}

/// The operating system key vault used by the production app.
pub struct SystemVault;
impl KeyVault for SystemVault {
    fn load(&self, provider: WorkModelProvider) -> Result<Arc<LeadSecret>, LeadKeyError> {
        load(provider)
    }
    fn remember(&self, provider: WorkModelProvider, secret: Arc<LeadSecret>) {
        if let Ok(mut cache) = cache().lock() {
            cache.insert(provider, secret);
        }
    }
    fn store(&self, provider: WorkModelProvider, secret: LeadSecret) -> Result<(), LeadKeyError> {
        store(provider, secret)
    }
    fn clear(&self, provider: WorkModelProvider) -> Result<(), LeadKeyError> {
        clear(provider)
    }
    fn present(&self, provider: WorkModelProvider) -> Result<bool, LeadKeyError> {
        present(provider)
    }
}

/// Loads `provider`'s key. Blocking; call off the async executor.
pub fn load(provider: WorkModelProvider) -> Result<Arc<LeadSecret>, LeadKeyError> {
    if let Some(secret) = cached(provider) {
        return Ok(secret);
    }
    let service = service(provider).ok_or(LeadKeyError::Missing)?;
    platform::read(service, None).map(Arc::new)
}

/// Stores `secret` as `provider`'s key, replacing any earlier one. Blocking.
pub fn store(provider: WorkModelProvider, secret: LeadSecret) -> Result<(), LeadKeyError> {
    let service = service(provider).ok_or(LeadKeyError::Invalid)?;
    forget(provider);
    platform::write(service, &secret)?;
    if let Ok(mut cache) = cache().lock() {
        cache.insert(provider, Arc::new(secret));
    }
    Ok(())
}

/// Removes `provider`'s key. Removing a missing key succeeds. Blocking.
pub fn clear(provider: WorkModelProvider) -> Result<(), LeadKeyError> {
    let service = service(provider).ok_or(LeadKeyError::Invalid)?;
    forget(provider);
    platform::delete(service)
}

/// Whether an item exists, from its attributes only (never its secret). Blocking.
pub fn present(provider: WorkModelProvider) -> Result<bool, LeadKeyError> {
    let service = service(provider).ok_or(LeadKeyError::Missing)?;
    platform::present(service, None)
}

/// Stores the separate TypeSafe/Jev decision credential at its existing fixed
/// native target. This never adds TypeSafe to the general model-provider list.
/// Blocking; the validated secret is zeroized when ownership ends.
pub fn store_typesafe(secret: LeadSecret) -> Result<(), LeadKeyError> {
    if secret.expose().len() > crate::MAX_AGENT_PROVIDER_CREDENTIAL_BYTES {
        return Err(LeadKeyError::Invalid);
    }
    platform::write(TYPESAFE_SERVICE, &secret)
}

/// Removes only the fixed TypeSafe/Jev decision credential. Missing succeeds.
/// Blocking; no secret is read back to perform removal.
pub fn clear_typesafe() -> Result<(), LeadKeyError> {
    platform::delete(TYPESAFE_SERVICE)
}

/// Whether the running identity has a TypeSafe item, from its attributes.
pub fn typesafe_present() -> Result<bool, LeadKeyError> {
    platform::present(TYPESAFE_SERVICE, None)
}

/// Loads one probe key for an explicitly supplied identity.
#[cfg(feature = "probe-harness")]
pub fn load_for_probe(
    provider: WorkModelProvider,
    identifier: &str,
) -> Result<Arc<LeadSecret>, LeadKeyError> {
    platform::read(
        service(provider).ok_or(LeadKeyError::Missing)?,
        Some(identifier),
    )
    .map(Arc::new)
}

/// Checks one probe key for an explicitly supplied identity.
#[cfg(feature = "probe-harness")]
pub fn present_for_probe(
    provider: WorkModelProvider,
    identifier: &str,
) -> Result<bool, LeadKeyError> {
    platform::present(
        service(provider).ok_or(LeadKeyError::Missing)?,
        Some(identifier),
    )
}

/// Credential owned by a release-excluded smoke probe.
#[cfg(feature = "probe-harness")]
pub struct KeychainCredential {
    provider: WorkModelProvider,
    identifier: &'static str,
    cached: Mutex<Option<Arc<LeadSecret>>>,
}

#[cfg(feature = "probe-harness")]
impl KeychainCredential {
    /// Creates the probe key source for the given provider and identity.
    pub fn new(provider: WorkModelProvider, identifier: &'static str) -> Self {
        Self {
            provider,
            identifier,
            cached: Mutex::new(None),
        }
    }
}

#[cfg(feature = "probe-harness")]
impl LeadCredential for KeychainCredential {
    fn secret(&self) -> LeadSecretFuture<'_> {
        Box::pin(async move {
            if let Some(secret) = self.cached.lock().ok().and_then(|cache| cache.clone()) {
                return Ok(secret);
            }
            let provider = self.provider;
            let identifier = self.identifier;
            let secret = read_before(Instant::now() + KEY_READ_TIMEOUT, move || {
                load_for_probe(provider, identifier)
            })
            .await
            .and_then(std::convert::identity)
            .map_err(|_| WorkModelError::MissingKey)?;
            if let Ok(mut cache) = self.cached.lock() {
                *cache = Some(secret.clone());
            }
            Ok(secret)
        })
    }

    fn rejected(&self) {
        if let Ok(mut cache) = self.cached.lock() {
            *cache = None;
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod platform {
    use super::{LeadKeyError, LeadSecret, PROVIDER_ACCOUNT};
    use zephium_credentials::{CredentialIdentity, VaultError};

    fn map(error: VaultError) -> LeadKeyError {
        match error {
            VaultError::Missing => LeadKeyError::Missing,
            VaultError::Invalid => LeadKeyError::Invalid,
            VaultError::Inaccessible | VaultError::Capacity => LeadKeyError::Inaccessible,
            VaultError::AwaitingApproval => LeadKeyError::AwaitingApproval,
        }
    }

    pub(super) fn read(
        service: &str,
        identifier: Option<&str>,
    ) -> Result<LeadSecret, LeadKeyError> {
        let identity = identifier
            .map(CredentialIdentity::new)
            .transpose()
            .map_err(map)?;
        let identity = identity
            .as_ref()
            .or_else(|| zephium_credentials::running_identity());
        let _turn = crate::provider_transport::keychain_turn().map_err(map)?;
        let read = || zephium_credentials::read_password(identity, service, PROVIDER_ACCOUNT);
        let loaded = match read() {
            Err(VaultError::Inaccessible) => {
                std::thread::sleep(std::time::Duration::from_millis(40));
                read()
            }
            loaded => loaded,
        };
        let bytes = loaded.map_err(map)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| LeadKeyError::Invalid)?;
        LeadSecret::new(text.to_owned()).map_err(|_| LeadKeyError::Invalid)
    }

    pub(super) fn write(service: &str, secret: &LeadSecret) -> Result<(), LeadKeyError> {
        let _turn = crate::provider_transport::keychain_turn().map_err(map)?;
        zephium_credentials::replace_provider_password(
            service,
            PROVIDER_ACCOUNT,
            secret.expose().as_bytes(),
        )
        .map_err(map)
    }

    pub(super) fn delete(service: &str) -> Result<(), LeadKeyError> {
        let _turn = crate::provider_transport::keychain_turn().map_err(map)?;
        zephium_credentials::delete_password(service, PROVIDER_ACCOUNT).map_err(map)
    }

    pub(super) fn present(service: &str, identifier: Option<&str>) -> Result<bool, LeadKeyError> {
        let identity = identifier
            .map(CredentialIdentity::new)
            .transpose()
            .map_err(map)?;
        let identity = identity
            .as_ref()
            .or_else(|| zephium_credentials::running_identity());
        let _turn = crate::provider_transport::keychain_turn().map_err(map)?;
        zephium_credentials::password_present(identity, service, PROVIDER_ACCOUNT).map_err(map)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use super::{LeadKeyError, LeadSecret};

    pub(super) fn read(_: &str, _: Option<&str>) -> Result<LeadSecret, LeadKeyError> {
        Err(LeadKeyError::Missing)
    }
    pub(super) fn write(_: &str, _: &LeadSecret) -> Result<(), LeadKeyError> {
        Err(LeadKeyError::Inaccessible)
    }
    pub(super) fn delete(_: &str) -> Result<(), LeadKeyError> {
        Ok(())
    }
    pub(super) fn present(_: &str, _: Option<&str>) -> Result<bool, LeadKeyError> {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn release_only_store_has_no_key_for_development_or_qa() {
        use zephium_credentials::{native_name, CredentialIdentity, LogicalName, RELEASE_IDENTITY};

        let service = service(WorkModelProvider::OpenAi).unwrap();
        for logical in [
            LogicalName::Keychain {
                service,
                account: Some(PROVIDER_ACCOUNT),
            },
            LogicalName::CredentialManager {
                target: service,
                inventory: false,
            },
        ] {
            let target = |id| {
                let identity = CredentialIdentity::new(id).unwrap();
                native_name(Some(&identity), logical).unwrap().name
            };
            let released = HashMap::from([(target(RELEASE_IDENTITY), b"fixture")]);
            assert!(released.contains_key(&target(RELEASE_IDENTITY)));
            for identity in ["app.zephium.dev", "app.zephium.home-qa"] {
                assert!(!released.contains_key(&target(identity)));
            }
        }
    }

    #[test]
    fn typesafe_setup_refuses_beyond_its_loader_bound_before_any_native_write() {
        let secret = LeadSecret::new("x".repeat(crate::MAX_AGENT_PROVIDER_CREDENTIAL_BYTES + 1))
            .expect("fits the general provider secret owner");
        assert_eq!(store_typesafe(secret), Err(LeadKeyError::Invalid));
        // This separate target does not alter the closed LLM provider mapping.
        assert_eq!(
            service(WorkModelProvider::OpenAi),
            Some("app.zephium.agent-provider.openai")
        );
        assert_eq!(service(WorkModelProvider::Cloud), None);
    }
}
