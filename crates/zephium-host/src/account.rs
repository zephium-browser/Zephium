//! Lazy account access for the current card profile.
use std::sync::Arc;
use zephium_account::{AccountError, AccountSettings, Service, SystemVault};
use zephium_agentic::lead::{LeadCloudRecord, LeadCredential, LeadSecret, LeadSecretFuture};
use zephium_core::ports::store::Store;
use zephium_core::work::model::WorkModelError;
use zephium_store::SqliteStore;

/// When to read an unconfirmed hosted call's receipt again: soon, then after
/// the service's recovery has had time to settle or refund it.
const RECEIPT_CHECKS: [std::time::Duration; 3] = [
    std::time::Duration::from_secs(3),
    std::time::Duration::from_secs(30),
    std::time::Duration::from_secs(180),
];
struct AppSettings(std::sync::Weak<SqliteStore>);

impl AccountSettings for AppSettings {
    fn get(&self, key: &str) -> Option<String> {
        self.0.upgrade().and_then(|store| store.app_setting(key))
    }
    fn set(&self, key: String, value: String) -> bool {
        self.0
            .upgrade()
            .is_some_and(|store| store.set_app_setting(key, value))
    }
}

/// A label the person recognises in their list of signed-in devices. It names
/// the app and the system only: no host name, model or user name.
fn device_label(version: &str) -> String {
    let system = if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else {
        "Linux"
    };
    format!("Zephium {version} · {system}")
}

pub(super) struct Hosted(pub(crate) Arc<Service>);

impl Hosted {
    pub(crate) fn session(&self) -> &Service {
        &self.0
    }
    pub fn base(&self) -> String {
        self.0.origin()
    }
    pub fn credential(&self) -> Arc<dyn LeadCredential> {
        Arc::new(Bearer(self.0.clone()))
    }
    pub fn recorded(&self, record: LeadCloudRecord) {
        self.0.usage_changed();
        let unsettled = record.unsettled();
        let Some(id) = record.request_id.filter(|_| unsettled) else {
            return;
        };
        let service = self.0.clone();
        // Read the receipt; a hosted call is never sent again on its own.
        tokio::spawn(async move {
            for wait in RECEIPT_CHECKS {
                tokio::time::sleep(wait).await;
                match service.confirm_request(&id).await {
                    Ok(receipt) if receipt.settled() => {
                        return;
                    }
                    Err(AccountError::SignedOut | AccountError::NotFound) => return,
                    _ => {}
                }
            }
        });
    }
}
struct Bearer(Arc<Service>);

impl LeadCredential for Bearer {
    fn secret(&self) -> LeadSecretFuture<'_> {
        let service = self.0.clone();
        Box::pin(async move {
            use zephium_agentic::lead::keys;
            let token = keys::read_before(
                tokio::time::Instant::now() + keys::KEY_READ_TIMEOUT,
                move || service.bearer(),
            )
            .await
            .map_err(|_| WorkModelError::MissingKey)?
            .map_err(|_| WorkModelError::MissingKey)?;
            LeadSecret::new(token.expose().to_owned())
                .map(Arc::new)
                .map_err(|_| WorkModelError::MissingKey)
        })
    }

    fn rejected(&self) {
        self.0.bearer_refused();
    }
}
/// Lazily bind the account to the card profile. Do not start account UI or polling.
pub(crate) fn card_session(store: &Arc<SqliteStore>) -> Option<Hosted> {
    let session = session(store)?;
    session.0.signed_in().then_some(session)
}
pub(crate) fn session(store: &Arc<SqliteStore>) -> Option<Hosted> {
    let version = crate::launch::version()?;
    let session = Service::new(
        Arc::new(AppSettings(Arc::downgrade(store))),
        Arc::new(SystemVault),
        &device_label(version),
        version,
    )
    .ok()?;
    Some(Hosted(Arc::new(session)))
}
