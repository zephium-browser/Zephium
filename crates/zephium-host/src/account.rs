//! The window receives account state and closed faults. The account service
//! retains the bearer.
use super::*;
use zephium_account::wire::{self, Billing, PlanChange, Purchase, Receipt, SignupMode, Usage};
use zephium_account::{AccountError, AccountSettings, CallSource, Service, SystemVault, View};

pub mod avatar;

/// Four a minute, under the service's six, so a refresh by hand still fits.
const CHECKOUT_POLL: std::time::Duration = std::time::Duration::from_secs(15);
/// How often a queued or running plan change is read, and a slower pace for
/// one whose payment is unconfirmed; the wait ends after this long.
const PLAN_CHANGE_POLL: std::time::Duration = std::time::Duration::from_secs(4);
const PLAN_CHANGE_UNCERTAIN: std::time::Duration = std::time::Duration::from_secs(20);
const PLAN_CHANGE_WATCH: std::time::Duration = std::time::Duration::from_secs(12 * 60 * 60);
const MAX_EMAIL_INPUT_BYTES: usize = 320;
const MAX_SERVER_INPUT_BYTES: usize = 512;
const MAX_NAME_INPUT_BYTES: usize = 512;
const MAX_CURSOR_INPUT_BYTES: usize = 256;
/// When to read an unconfirmed hosted call's receipt again: soon, then after
/// the service's recovery has had time to settle or refund it.
const RECEIPT_CHECKS: [std::time::Duration; 3] = [
    std::time::Duration::from_secs(3),
    std::time::Duration::from_secs(30),
    std::time::Duration::from_secs(180),
];

static SERVICE: OnceLock<Arc<Service>> = OnceLock::new();

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AccountFaultV1 {
    Offline,
    /// The session ended; sign in again.
    SignedOut,
    RateLimited,
    InvalidCode,
    SignupClosed,
    /// The service, or the part asked for, is off.
    Unavailable,
    /// Nothing has been bought, so there is nothing to manage.
    NoBillingAccount,
    Server,
    /// The Keychain or Credential Manager refused.
    Vault,
    Invalid,
    /// The change needs a fresh sign-in; the session itself is still valid.
    ReauthRequired,
    /// Another account already uses that address.
    EmailTaken,
    NotFound,
    /// Under billing review: no purchase or upgrade; export, the portal and
    /// downgrades still work.
    BillingReview,
    /// A subscription checkout is already open.
    CheckoutInProgress,
    /// There is a subscription already: change it instead of buying another.
    SubscriptionChangeRequired,
    /// Billing is read again before another try.
    BillingRefreshRequired,
    PlanChangeInProgress,
    PlanChangeExpired,
    PlanChangeUnavailable,
    /// The picture is missing, empty or could not be read.
    AvatarInvalid,
    /// The picture's upload took too long.
    AvatarTimeout,
    /// The picture is over 2 MiB.
    AvatarTooLarge,
    /// Not a still PNG, JPEG or WebP picture.
    AvatarUnsupported,
    /// The picture has more pixels than the service takes.
    AvatarDimensions,
    /// The service could not convert the picture.
    AvatarProcessing,
    /// The service is busy with pictures; try again after `retry_after`.
    AvatarBusy,
    /// The upload was stopped here; nothing to tell the person.
    AvatarCancelled,
}

impl From<AccountError> for AccountFaultV1 {
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::Offline => Self::Offline,
            AccountError::SignedOut => Self::SignedOut,
            AccountError::RateLimited { .. } => Self::RateLimited,
            AccountError::InvalidCode => Self::InvalidCode,
            AccountError::SignupClosed => Self::SignupClosed,
            AccountError::Unavailable => Self::Unavailable,
            AccountError::NoBillingAccount => Self::NoBillingAccount,
            AccountError::Server | AccountError::Protocol => Self::Server,
            AccountError::Vault => Self::Vault,
            AccountError::Invalid => Self::Invalid,
            AccountError::ReauthRequired => Self::ReauthRequired,
            AccountError::EmailTaken => Self::EmailTaken,
            AccountError::NotFound => Self::NotFound,
            AccountError::BillingReview => Self::BillingReview,
            AccountError::CheckoutInProgress => Self::CheckoutInProgress,
            AccountError::SubscriptionChangeRequired => Self::SubscriptionChangeRequired,
            AccountError::BillingRefreshRequired => Self::BillingRefreshRequired,
            AccountError::PlanChangeInProgress => Self::PlanChangeInProgress,
            AccountError::PlanChangeExpired => Self::PlanChangeExpired,
            AccountError::PlanChangeUnavailable => Self::PlanChangeUnavailable,
            AccountError::AvatarInvalid => Self::AvatarInvalid,
            AccountError::AvatarTimedOut => Self::AvatarTimeout,
            AccountError::AvatarTooLarge => Self::AvatarTooLarge,
            AccountError::AvatarUnsupported => Self::AvatarUnsupported,
            AccountError::AvatarDimensions => Self::AvatarDimensions,
            AccountError::AvatarProcessing => Self::AvatarProcessing,
            AccountError::AvatarBusy { .. } => Self::AvatarBusy,
            AccountError::AvatarCancelled => Self::AvatarCancelled,
        }
    }
}

/// Usage as the server counts it. Amounts are decimal strings of integer
/// units, `unit_scale` to one credit; they are shown divided, never summed
/// into a charge. Held units are for calls still running.
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountUsageV1 {
    /// Share of the plan's allowance used or held, 0–100; null without an allowance.
    pub used_percent: Option<u8>,
    /// When the allowance renews, as the server states it (ISO 8601).
    pub resets_at: Option<String>,
    /// Bought usage remains beyond the plan's allowance.
    pub extra: bool,
    pub unit_scale: u32,
    pub remaining: Option<String>,
    pub allowance_total: Option<String>,
    pub allowance_used: Option<String>,
    pub held: Option<String>,
    pub bonus_remaining: Option<String>,
    pub bonus_expires_at: Option<String>,
    pub purchased_remaining: Option<String>,
    pub spent_today: Option<String>,
    /// The daily cap; null when there is none.
    pub daily_limit: Option<String>,
    /// Units to one credit as the server states it. Null: show percentages
    /// only, never credit numbers.
    pub credit_units: Option<String>,
    /// What the plan's allowance still holds, in units.
    pub allowance_left: Option<String>,
    /// The allowance is a one-time grant that never refills.
    pub one_time: bool,
    /// The free allowance is used up for now; purchased credit still works.
    pub free_paused: bool,
    /// Purchased credit can be spent while the free allowance is paused.
    pub purchased_usable: Option<bool>,
}

/// One hosted request's accounting; never its content.
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountRequestV1 {
    pub id: String,
    pub model_id: Option<String>,
    /// `settled` is final; anything else is still held or being checked.
    pub state: String,
    /// Charged, in units; final only when settled.
    pub charged: Option<String>,
    pub reserved: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub error_class: Option<String>,
    /// Which balance paid: `allowance`, `purchased` or `mixed`.
    pub funding: Option<String>,
    /// What the call was made for, from this computer's own record.
    pub source: Option<AccountCallSourceV1>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccountCallSourceV1 {
    Task { profile: String, work: String },
    Voice,
    Page,
}

impl From<CallSource> for AccountCallSourceV1 {
    fn from(source: CallSource) -> Self {
        match source {
            CallSource::Task { profile, work } => Self::Task { profile, work },
            CallSource::Voice => Self::Voice,
            CallSource::Page => Self::Page,
        }
    }
}

/// How the server takes new accounts.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AccountSignupModeV1 {
    Open,
    /// By invitation only.
    Allowlist,
    Closed,
    Unknown,
}

/// A Pro/Max change: a quote to confirm, or the operation after it.
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountPlanChangeV1 {
    pub id: String,
    /// `quoted`, `queued`, `executing`, `uncertain`, `applied`, `scheduled` or `failed`.
    pub status: String,
    pub current_plan: String,
    pub target_plan: String,
    pub interval: String,
    /// `upgrade` or `downgrade`.
    pub direction: String,
    /// Null for an immediate upgrade; the renewal for a downgrade.
    pub effective_at: Option<String>,
    /// An estimate before tax; the provider decides the final charge.
    pub charge: Option<AccountPriceV1>,
    pub recurring: Option<AccountPriceV1>,
    pub expires_at: Option<String>,
    /// The stable code of a failed change.
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountHistoryV1 {
    pub requests: Vec<AccountRequestV1>,
    /// Opaque; passed back unchanged for the next page.
    pub next_cursor: Option<String>,
    pub fault: Option<AccountFaultV1>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountReceiptV1 {
    pub request: Option<AccountRequestV1>,
    pub fault: Option<AccountFaultV1>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountExportV1 {
    /// The export was written where the person chose.
    pub saved: bool,
    pub fault: Option<AccountFaultV1>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountSubscriptionV1 {
    /// `active`, `inactive` or `unknown`.
    pub status: String,
    /// The paid plan held; null with no paid subscription. Model access follows `plan`, not this.
    pub plan: Option<String>,
    /// `monthly` or `yearly`; null with no paid subscription.
    pub interval: Option<String>,
    pub paid_until: Option<String>,
    pub cancel_at_period_end: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountPriceV1 {
    /// In the currency's minor unit, as the billing provider states it.
    pub amount_minor: u32,
    pub currency: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccountOfferV1 {
    Plan {
        plan: String,
        interval: String,
        name: Option<String>,
        price: Option<AccountPriceV1>,
        features: Vec<String>,
    },
    TopUp {
        id: String,
        name: Option<String>,
        /// Credit it adds, in units of the usage's scale.
        units: Option<String>,
        price: Option<AccountPriceV1>,
        expires_days: Option<u32>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountNoticeV1 {
    pub id: String,
    pub text: String,
    pub warning: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountV1 {
    pub version: u16,
    /// Accounts work on this platform and build.
    pub available: bool,
    pub server: String,
    pub custom_server: bool,
    /// What the server offers; null until it has answered once.
    pub hosted_models: Option<bool>,
    /// Purchases and the billing portal are offered here.
    pub billing: Option<bool>,
    pub signup_open: Option<bool>,
    /// The server asks for a newer Zephium than this one.
    pub update_required: bool,
    pub signed_in: bool,
    /// Signed in, but the Keychain or Credential Manager will not give up the
    /// session, so hosted calls cannot run until the person signs in again.
    pub vault_fault: bool,
    /// The address a sign-in code was sent to, while waiting for it.
    pub pending_email: Option<String>,
    pub resend_in: Option<u32>,
    pub email: Option<String>,
    pub name: Option<String>,
    /// The account picture's revision, served by `zephium-media` at
    /// `account-avatar/<revision>`; null shows initials. Never the service's
    /// address for it.
    pub avatar: Option<u32>,
    pub plan: Option<String>,
    pub usage: Option<AccountUsageV1>,
    pub subscription: Option<AccountSubscriptionV1>,
    pub offers: Vec<AccountOfferV1>,
    /// A checkout was opened and is being watched for completion.
    pub checkout_open: bool,
    /// The billing portal was opened and billing is being read until it changes.
    pub portal_open: bool,
    pub signup_mode: Option<AccountSignupModeV1>,
    /// Under billing review: a calm state in place of purchase buttons.
    pub billing_review: bool,
    pub plan_change: Option<AccountPlanChangeV1>,
    pub notice: Option<AccountNoticeV1>,
    /// Hosted calls whose charge was not confirmed when they ended.
    pub unsettled: Vec<AccountRequestV1>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountReplyV1 {
    pub account: AccountV1,
    pub fault: Option<AccountFaultV1>,
    /// Seconds to wait before trying again, with `rate_limited` or `avatar_busy`.
    pub retry_after: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountSessionV1 {
    pub id: String,
    pub device: Option<String>,
    pub created_at: Option<String>,
    pub last_used_at: Option<String>,
    pub current: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct AccountSessionsV1 {
    pub sessions: Vec<AccountSessionV1>,
    pub fault: Option<AccountFaultV1>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccountPurchaseV1 {
    Plan { plan: String, interval: String },
    TopUp { id: String },
}

/// The account changed; read it again.
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]

pub struct AccountChanged {
    pub version: u16,
}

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
fn device_label() -> String {
    let system = if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else {
        "Linux"
    };
    format!("Zephium {} · {system}", env!("CARGO_PKG_VERSION"))
}

/// Creates the account service after the app store exists. A session left in
/// the vault is refreshed in the background.
pub(crate) fn install(app: &Events, store: &Arc<SqliteStore>) {
    let service = match Service::new(
        Arc::new(AppSettings(Arc::downgrade(store))),
        Arc::new(SystemVault),
        &device_label(),
        env!("CARGO_PKG_VERSION"),
    ) {
        Ok(service) => Arc::new(service),
        Err(error) => {
            write_diagnostic(format_args!("account: install fault={error:?}"));
            return;
        }
    };
    let events = app.clone();
    service.set_observer(Box::new(move || {
        events.send(Event::AccountChanged);

        hosted::account_changed();
    }));
    if SERVICE.set(service.clone()).is_err() {
        return;
    }

    hosted::install(service.clone());
    // Nobody who has not chosen an account, or another server, is ever
    // connected to one: the server is asked only once they have.
    if !contacted(&service) {
        return;
    }
    tokio::spawn(async move {
        let _ = service.load_config().await;
        if let Err(error) = service.refresh(true).await {
            write_diagnostic(format_args!("account: refresh fault={error:?}"));
        }
        // A plan change started before the app closed is followed to its end.
        if service.plan_change_open() {
            watch_plan_change(service);
        }
    });
}

/// Whether the person has chosen to involve an account server.
fn contacted(service: &Service) -> bool {
    service.signed_in() || service.view().custom_server
}

/// The signed-in account as Work's hosted model provider.
mod hosted {
    use super::*;
    use zephium_agentic::lead::{LeadCloudRecord, LeadCredential, LeadSecret, LeadSecretFuture};
    use zephium_app::work_models::{self, WorkCallSource, WorkCloudSession};
    use zephium_core::work::model::WorkModelError;

    static SIGNED_IN: AtomicBool = AtomicBool::new(false);

    pub(super) struct Hosted(pub(super) Arc<Service>);

    impl WorkCloudSession for Hosted {
        fn signed_in(&self) -> bool {
            self.0.signed_in()
        }
        fn plan(&self) -> Option<String> {
            self.0.plan()
        }
        fn base(&self) -> String {
            self.0.origin()
        }
        fn credential(&self) -> Arc<dyn LeadCredential> {
            Arc::new(Bearer(self.0.clone()))
        }
        fn sourced(&self, request_id: &str, source: &WorkCallSource) {
            self.0.record_call_source(
                request_id,
                match source {
                    WorkCallSource::Task { profile, work } => CallSource::Task {
                        profile: profile.clone(),
                        work: work.clone(),
                    },
                    WorkCallSource::Voice => CallSource::Voice,
                    WorkCallSource::Page {
                        conversation,
                        reply,
                    } => {
                        crate::page_assist::hosted_sourced(request_id, conversation, *reply);
                        CallSource::Page
                    }
                },
            );
        }
        fn recorded(&self, record: LeadCloudRecord) {
            self.0.usage_changed();
            let per_credit =
                |service: &Service| service.view().usage.and_then(|usage| usage.credit_units());
            let unsettled = record.unsettled();
            if let (Some(id), zephium_agentic::lead::LeadCloudAccounting::Settled { charged }) =
                (&record.request_id, &record.accounting)
            {
                crate::page_assist::hosted_charged(
                    id,
                    charged.as_deref().and_then(|units| units.parse().ok()),
                    per_credit(&self.0),
                );
            }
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
                            crate::page_assist::hosted_charged(
                                &id,
                                receipt
                                    .charged
                                    .as_deref()
                                    .and_then(|units| units.parse().ok()),
                                per_credit(&service),
                            );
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

    pub(super) fn install(service: Arc<Service>) {
        SIGNED_IN.store(service.signed_in(), Ordering::Release);
        work_models::install_cloud_session(Arc::new(Hosted(service)));
        refresh_catalog();
    }

    /// Only a sign-in or sign-out changes what the picker offers.
    pub(super) fn account_changed() {
        let Some(service) = super::service() else {
            return;
        };
        let now = service.signed_in();
        if SIGNED_IN.swap(now, Ordering::AcqRel) != now {
            work_models::cloud_session_changed();
            refresh_catalog();
        }
    }

    fn refresh_catalog() {
        tokio::spawn(work_models::refresh_cloud_catalog());
    }
}

/// Lazily bind the account to the card profile. Do not start account UI or polling.
pub(crate) fn card_session(
    store: &Arc<SqliteStore>,
) -> Option<Arc<dyn zephium_app::work_models::WorkCloudSession>> {
    let session = Service::new(
        Arc::new(AppSettings(Arc::downgrade(store))),
        Arc::new(SystemVault),
        &device_label(),
        env!("CARGO_PKG_VERSION"),
    )
    .ok()?;
    session
        .signed_in()
        .then(|| Arc::new(hosted::Hosted(Arc::new(session))) as _)
}

pub fn service() -> Option<Arc<Service>> {
    SERVICE.get().cloned()
}

fn available() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows")) && SERVICE.get().is_some()
}

fn project(view: View) -> AccountV1 {
    let config = view.config.as_ref();
    let billing = view.billing.as_ref();
    // Until Zephium's own server has been asked, what it offers is known.
    let ours = (!view.custom_server).then_some(true);
    // The signed-in account's own answers outrank the public hints.
    let hosted_models = view
        .usage
        .as_ref()
        .map(|usage| usage.cloud_enabled)
        .or(billing
            .map(|billing| billing.capabilities.hosted_ai)
            .filter(|on| *on))
        .or(config.map(|c| c.cloud_enabled))
        .or(ours);
    let sells = config
        .map(|c| c.billing_enabled)
        .or(ours)
        .map(|on| on && billing.is_none_or(Billing::sells));
    AccountV1 {
        version: 1,
        available: available(),
        server: view.server,
        custom_server: view.custom_server,
        hosted_models,
        billing: sells,
        signup_open: config.map(|c| c.signup_open).or(ours),
        update_required: view.update_required,
        signed_in: view.signed_in,
        vault_fault: view.vault_fault,
        pending_email: view.pending_email,
        resend_in: view.resend_in,
        email: view.profile.as_ref().map(|p| p.email.clone()),
        name: view.profile.as_ref().and_then(|p| p.name.clone()),
        avatar: view.avatar,
        plan: view.usage.as_ref().and_then(|u| u.plan.clone()),
        usage: view.usage.as_ref().map(usage),
        subscription: billing.map(|billing| AccountSubscriptionV1 {
            status: billing.subscription.status.clone(),
            plan: billing.subscription.plan.clone(),
            interval: billing.subscription.interval.clone(),
            paid_until: billing.subscription.paid_until.clone(),
            cancel_at_period_end: billing.subscription.cancel_at_period_end,
        }),
        offers: billing
            .filter(|billing| billing.sells())
            .map(offers)
            .unwrap_or_default(),
        checkout_open: view.checkout_open,
        portal_open: view.portal_open,
        signup_mode: config.and_then(|c| c.signup_mode).map(signup_mode),
        billing_review: view.billing_review,
        plan_change: view.plan_change.as_ref().map(plan_change),
        notice: config
            .and_then(|c| c.notice.as_ref())
            .map(|notice| AccountNoticeV1 {
                id: notice.id.clone(),
                text: notice.text.clone(),
                warning: notice.severity.as_deref() == Some("warning"),
            }),
        unsettled: view.unsettled.iter().map(request).collect(),
    }
}

fn signup_mode(mode: SignupMode) -> AccountSignupModeV1 {
    match mode {
        SignupMode::Open => AccountSignupModeV1::Open,
        SignupMode::Allowlist => AccountSignupModeV1::Allowlist,
        SignupMode::Closed => AccountSignupModeV1::Closed,
        SignupMode::Unknown => AccountSignupModeV1::Unknown,
    }
}

fn plan_change(change: &PlanChange) -> AccountPlanChangeV1 {
    AccountPlanChangeV1 {
        id: change.id.clone(),
        status: change.status.clone(),
        current_plan: change.current_plan.clone(),
        target_plan: change.target_plan.clone(),
        interval: change.interval.clone(),
        direction: change.direction.clone(),
        effective_at: change.effective_at.clone(),
        charge: price(&change.amount_due_estimate),
        recurring: price(&change.recurring_price),
        expires_at: change.expires_at.clone(),
        error: change.error.as_ref().map(|fault| fault.code.clone()),
    }
}

fn usage(usage: &Usage) -> AccountUsageV1 {
    let units = |value: &Option<String>| wire::amount(value.as_deref());
    AccountUsageV1 {
        used_percent: usage.used_percent(),
        // A one-time allowance never renews, whatever a date field says.
        resets_at: usage
            .period_end
            .clone()
            .filter(|_| !usage.one_time_allowance()),
        credit_units: usage.credit_units().map(|units| units.to_string()),
        allowance_left: usage.allowance_left(),
        one_time: usage.one_time_allowance(),
        free_paused: usage.free_usage_paused,
        purchased_usable: usage.purchased_usage_available,
        extra: usage.has_extra(),
        unit_scale: u32::try_from(usage.scale()).unwrap_or(1_000_000),
        remaining: units(&usage.credits_remaining),
        allowance_total: units(&usage.allowance.total_units),
        allowance_used: units(&usage.allowance.used_units),
        held: units(&usage.reserved_units).or_else(|| units(&usage.allowance.reserved_units)),
        bonus_remaining: units(&usage.bonus_remaining),
        bonus_expires_at: usage.bonus_expires_at.clone(),
        purchased_remaining: units(&usage.purchased_remaining),
        spent_today: units(&usage.spent_today),
        daily_limit: units(&usage.daily_limit_units),
    }
}

fn request(receipt: &Receipt) -> AccountRequestV1 {
    AccountRequestV1 {
        id: receipt.id.clone(),
        model_id: receipt.model_id.clone(),
        state: receipt.state.clone(),
        charged: wire::amount(receipt.charged.as_deref()),
        reserved: wire::amount(receipt.reserved.as_deref()),
        started_at: receipt.started_at.clone(),
        finished_at: receipt.finished_at.clone(),
        error_class: receipt.error_class.clone(),
        funding: funding(receipt.funding_source.as_deref()),
        source: None,
    }
}

/// The funding source the contract names; anything else reads as unknown.
fn funding(source: Option<&str>) -> Option<String> {
    source
        .filter(|source| matches!(*source, "allowance" | "purchased" | "mixed"))
        .map(str::to_owned)
}

fn price(price: &Option<zephium_account::wire::Price>) -> Option<AccountPriceV1> {
    let price = price.as_ref()?;
    Some(AccountPriceV1 {
        amount_minor: u32::try_from(price.amount_minor).ok()?,
        currency: price.currency.clone(),
    })
}

fn offers(billing: &Billing) -> Vec<AccountOfferV1> {
    let Some(offers) = &billing.offers else {
        return Vec::new();
    };
    let plans = offers
        .subscriptions
        .iter()
        .map(|offer| AccountOfferV1::Plan {
            plan: offer.plan.clone(),
            interval: offer.interval.clone(),
            name: offer.product_name.clone(),
            price: price(&offer.price),
            features: offer.features.clone(),
        });
    let topups = offers.topups.iter().map(|offer| AccountOfferV1::TopUp {
        id: offer.id.clone(),
        name: offer.product_name.clone(),
        units: wire::amount(offer.units.as_deref()),
        price: price(&offer.price),
        expires_days: offer.expires_days,
    });
    plans.chain(topups).collect()
}

fn unavailable_view() -> AccountV1 {
    AccountV1 {
        version: 1,
        available: false,
        server: zephium_account::DEFAULT_ORIGIN.to_owned(),
        custom_server: false,
        hosted_models: None,
        billing: None,
        signup_open: None,
        update_required: false,
        signed_in: false,
        vault_fault: false,
        pending_email: None,
        resend_in: None,
        email: None,
        name: None,
        avatar: None,
        plan: None,
        usage: None,
        subscription: None,
        offers: Vec::new(),
        checkout_open: false,
        portal_open: false,
        signup_mode: None,
        billing_review: false,
        plan_change: None,
        notice: None,
        unsettled: Vec::new(),
    }
}

fn reply(result: Result<(), AccountError>) -> AccountReplyV1 {
    let account = service()
        .map(|service| project(service.view()))
        .unwrap_or_else(unavailable_view);
    let (fault, retry_after) = match result {
        Ok(()) => (None, None),
        Err(AccountError::RateLimited { retry_after }) => {
            (Some(AccountFaultV1::RateLimited), Some(retry_after))
        }
        Err(AccountError::AvatarBusy { retry_after }) => {
            (Some(AccountFaultV1::AvatarBusy), Some(retry_after))
        }
        Err(error) => (Some(error.into()), None),
    };
    AccountReplyV1 {
        account,
        fault,
        retry_after,
    }
}

fn admitted(caller: &Client, _label: &str) -> Result<Arc<Service>, AccountError> {
    if !caller.current() {
        return Err(AccountError::Invalid);
    }
    service().ok_or(AccountError::Unavailable)
}

fn log(action: &str, result: &Result<(), AccountError>) {
    if let Err(error) = result {
        write_diagnostic(format_args!("account: action={action} fault={error:?}"));
    }
}

/// The account now, refreshing what is stale in the background. Asks no
/// server unless the person is signed in or chose one.
pub async fn account_get(caller: &Client) -> AccountReplyV1 {
    let service = match admitted(caller, "account_get") {
        Ok(service) => service,
        Err(error) => return reply(Err(error)),
    };
    if contacted(&service) {
        let background = service.clone();
        tokio::spawn(async move {
            if background.view().config.is_none() {
                let _ = background.load_config().await;
            }
            let _ = background.refresh(false).await;
            // Shown means revalidated: a picture changed on another device appears here.
            let _ = background.load_avatar().await;
            if background.plan_change_in_flight() {
                watch_plan_change(background);
            }
        });
    }
    reply(Ok(()))
}

pub async fn account_send_code(caller: &Client, email: String) -> AccountReplyV1 {
    let result = match admitted(caller, "account_send_code") {
        Ok(_) if email.len() > MAX_EMAIL_INPUT_BYTES => Err(AccountError::Invalid),
        Ok(service) => service.send_code(&email).await,
        Err(error) => Err(error),
    };
    log("send_code", &result);
    reply(result)
}

pub async fn account_verify(caller: &Client, code: String) -> AccountReplyV1 {
    let result = match admitted(caller, "account_verify") {
        Ok(_) if code.len() > 16 => Err(AccountError::InvalidCode),
        Ok(service) => service.verify(&code).await,
        Err(error) => Err(error),
    };
    log("verify", &result);
    reply(result)
}

pub fn account_cancel_code(caller: &Client) -> AccountReplyV1 {
    reply(admitted(caller, "account_cancel_code").map(|service| service.cancel_code()))
}

pub async fn account_sign_out(caller: &Client) -> AccountReplyV1 {
    let result = match admitted(caller, "account_sign_out") {
        Ok(service) => service.sign_out().await,
        Err(error) => Err(error),
    };
    log("sign_out", &result);
    reply(result)
}

pub async fn account_refresh(caller: &Client) -> AccountReplyV1 {
    let result = match admitted(caller, "account_refresh") {
        Ok(service) => {
            let _ = service.load_config().await;
            service.refresh(true).await
        }
        Err(error) => Err(error),
    };
    log("refresh", &result);
    reply(result)
}

/// Opens the billing provider's checkout in a new tab and watches for the
/// purchase to land, so the plan updates without the person coming back.
pub async fn account_buy(caller: &Client, purchase: AccountPurchaseV1) -> AccountReplyV1 {
    let purchase = match purchase {
        AccountPurchaseV1::Plan { plan, interval } => Purchase::Plan { plan, interval },
        AccountPurchaseV1::TopUp { id } => Purchase::TopUp { id },
    };
    let result = match admitted(caller, "account_buy") {
        Ok(service) => match service.checkout(&purchase).await {
            Ok(url) => {
                open_tab(caller, url.as_str());
                watch_checkout(service);
                Ok(())
            }
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    };
    log("buy", &result);
    reply(result)
}

/// Opens the billing provider's portal, where the subscription is managed.
pub async fn account_manage(caller: &Client) -> AccountReplyV1 {
    let result = match admitted(caller, "account_manage") {
        Ok(service) => match service.portal().await {
            Ok(url) => {
                open_tab(caller, url.as_str());
                Ok(())
            }
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    };
    log("manage", &result);
    reply(result)
}

/// Sets the daily spending limit, in units, or removes it with null.
pub async fn account_set_daily_limit(caller: &Client, limit: Option<String>) -> AccountReplyV1 {
    let result = match admitted(caller, "account_set_daily_limit") {
        Ok(_) if limit.as_ref().is_some_and(|limit| limit.len() > 20) => Err(AccountError::Invalid),
        Ok(service) => service.set_daily_limit(limit.as_deref()).await,
        Err(error) => Err(error),
    };
    log("set_daily_limit", &result);
    reply(result)
}

/// Asks for a quote to move to another paid plan. Nothing is charged.
pub async fn account_plan_preview(
    caller: &Client,
    plan: String,
    interval: String,
) -> AccountReplyV1 {
    let result = match admitted(caller, "account_plan_preview") {
        Ok(_) if plan.len() > 64 || interval.len() > 16 => Err(AccountError::Invalid),
        Ok(service) => service
            .preview_plan_change(&plan, &interval)
            .await
            .map(drop),
        Err(error) => Err(error),
    };
    log("plan_preview", &result);
    reply(result)
}

/// Confirms the quote on the account page and follows the change to its end.
pub async fn account_plan_confirm(caller: &Client) -> AccountReplyV1 {
    let result = match admitted(caller, "account_plan_confirm") {
        Ok(service) => match service.confirm_plan_change().await {
            Ok(_) => {
                watch_plan_change(service);
                Ok(())
            }
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    };
    log("plan_confirm", &result);
    reply(result)
}

/// Puts away a quote or a finished change.
pub fn account_plan_dismiss(caller: &Client) -> AccountReplyV1 {
    reply(admitted(caller, "account_plan_dismiss").map(|service| service.dismiss_plan_change()))
}

/// Reads a held plan change until it ends. `uncertain` is waited on, never
/// paid again; the wait is slower and survives a long outage.
fn watch_plan_change(service: Arc<Service>) {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        let started = std::time::Instant::now();
        while started.elapsed() < PLAN_CHANGE_WATCH {
            let wait = match service.refresh_plan_change().await {
                Ok(Some(change)) if change.in_flight() => {
                    if change.status == "uncertain" {
                        PLAN_CHANGE_UNCERTAIN
                    } else {
                        PLAN_CHANGE_POLL
                    }
                }
                // A quote is read once; there is nothing to wait for.
                Ok(_) => break,
                Err(AccountError::SignedOut | AccountError::NotFound) => break,
                Err(AccountError::RateLimited { retry_after }) => {
                    std::time::Duration::from_secs(retry_after.into())
                }
                Err(_) => PLAN_CHANGE_UNCERTAIN,
            };
            tokio::time::sleep(wait).await;
        }
        WATCHING.store(false, Ordering::Release);
    });
}

fn open_tab(caller: &Client, url: &str) {
    let app = caller;
    let shell = &app.services.shell;
    let _ = dispatch_operation(
        app,
        shell,
        Command::OpenUrl {
            input: url.to_owned(),
            new_tab: true,
        },
    );
}

fn watch_checkout(service: Arc<Service>) {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        while service.checkout_open() {
            tokio::time::sleep(CHECKOUT_POLL).await;
            match service.refresh_billing().await {
                Err(AccountError::SignedOut) => break,
                Err(AccountError::RateLimited { retry_after }) => {
                    tokio::time::sleep(std::time::Duration::from_secs(retry_after.into())).await;
                }
                _ => {}
            }
        }
        WATCHING.store(false, Ordering::Release);
    });
}

pub async fn account_sessions(caller: &Client) -> AccountSessionsV1 {
    let result = match admitted(caller, "account_sessions") {
        Ok(service) => service.sessions().await,
        Err(error) => Err(error),
    };
    match result {
        Ok(sessions) => AccountSessionsV1 {
            sessions: sessions
                .into_iter()
                .map(|session| AccountSessionV1 {
                    id: session.id,
                    device: session.device,
                    created_at: session.created_at,
                    last_used_at: session.updated_at,
                    current: session.current,
                })
                .collect(),
            fault: None,
        },
        Err(error) => AccountSessionsV1 {
            sessions: Vec::new(),
            fault: Some(error.into()),
        },
    }
}

pub async fn account_revoke_session(caller: &Client, id: String) -> AccountReplyV1 {
    let result = match admitted(caller, "account_revoke_session") {
        Ok(_) if id.len() > 128 => Err(AccountError::Invalid),
        Ok(service) => service.revoke_session(&id).await,
        Err(error) => Err(error),
    };
    log("revoke_session", &result);
    reply(result)
}

/// Points accounts at another server, or back at Zephium's with null.
pub async fn account_set_server(caller: &Client, server: Option<String>) -> AccountReplyV1 {
    let result = match admitted(caller, "account_set_server") {
        Ok(_)
            if server
                .as_ref()
                .is_some_and(|s| s.len() > MAX_SERVER_INPUT_BYTES) =>
        {
            Err(AccountError::Invalid)
        }
        Ok(service) => match service.set_server(server.as_deref()).await {
            Ok(()) => {
                let _ = service.load_config().await;
                Ok(())
            }
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    };
    log("set_server", &result);
    reply(result)
}

pub async fn account_deletion_code(caller: &Client) -> AccountReplyV1 {
    let result = match admitted(caller, "account_deletion_code") {
        Ok(service) => service.send_deletion_code().await,
        Err(error) => Err(error),
    };
    log("deletion_code", &result);
    reply(result)
}

pub async fn account_delete(caller: &Client, code: String) -> AccountReplyV1 {
    let result = match admitted(caller, "account_delete") {
        Ok(_) if code.len() > 16 => Err(AccountError::InvalidCode),
        Ok(service) => service.delete_account(&code).await,
        Err(error) => Err(error),
    };
    log("delete", &result);
    reply(result)
}

/// Renames the account; null or blank clears the name.
pub async fn account_set_name(caller: &Client, name: Option<String>) -> AccountReplyV1 {
    let result = match admitted(caller, "account_set_name") {
        Ok(_)
            if name
                .as_ref()
                .is_some_and(|n| n.len() > MAX_NAME_INPUT_BYTES) =>
        {
            Err(AccountError::Invalid)
        }
        Ok(service) => service.set_name(name.as_deref()).await,
        Err(error) => Err(error),
    };
    log("set_name", &result);
    reply(result)
}

/// Sends a sign-in code to the account's own address, for a change that
/// needs a session from the last few minutes.
pub async fn account_reauth_code(caller: &Client) -> AccountReplyV1 {
    let result = match admitted(caller, "account_reauth_code") {
        Ok(service) => service.send_reauth_code().await,
        Err(error) => Err(error),
    };
    log("reauth_code", &result);
    reply(result)
}

/// Sends a code to the address the account would move to.
pub async fn account_email_code(caller: &Client, email: String) -> AccountReplyV1 {
    let result = match admitted(caller, "account_email_code") {
        Ok(_) if email.len() > MAX_EMAIL_INPUT_BYTES => Err(AccountError::Invalid),
        Ok(service) => service.send_email_change_code(&email).await,
        Err(error) => Err(error),
    };
    log("email_code", &result);
    reply(result)
}

/// Moves the account to `email`. Every session ends, this one included.
pub async fn account_change_email(caller: &Client, email: String, code: String) -> AccountReplyV1 {
    let result = match admitted(caller, "account_change_email") {
        Ok(_) if email.len() > MAX_EMAIL_INPUT_BYTES || code.len() > 16 => {
            Err(AccountError::Invalid)
        }
        Ok(service) => service.change_email(&email, &code).await,
        Err(error) => Err(error),
    };
    log("change_email", &result);
    reply(result)
}

/// Ends every session of the account, on every device.
pub async fn account_sign_out_everywhere(caller: &Client) -> AccountReplyV1 {
    let result = match admitted(caller, "account_sign_out_everywhere") {
        Ok(service) => service.sign_out_everywhere().await,
        Err(error) => Err(error),
    };
    log("sign_out_everywhere", &result);
    reply(result)
}

/// Saves the server's account export where the person chooses. The file
/// holds what the server sent: no bearer, no browsing data.
pub async fn account_export(caller: &Client, path: std::path::PathBuf) -> AccountExportV1 {
    let refused = |error: AccountError| AccountExportV1 {
        saved: false,
        fault: Some(error.into()),
    };
    let service = match admitted(caller, "account_export") {
        Ok(service) => service,
        Err(error) => return refused(error),
    };
    let export = match service.export().await {
        Ok(export) => export,
        Err(error) => {
            log("export", &Err(error));
            return refused(error);
        }
    };
    let Ok(bytes) = serde_json::to_vec_pretty(&export) else {
        return refused(AccountError::Server);
    };
    if !caller.current() {
        return refused(AccountError::Unavailable);
    }
    match tokio::task::spawn_blocking(move || {
        crate::data_export::write_export(&path, bytes.as_slice())
    })
    .await
    {
        Ok(Ok(())) => AccountExportV1 {
            saved: true,
            fault: None,
        },
        _ => refused(AccountError::Invalid),
    }
}

/// One page of the account's hosted requests, newest first.
pub async fn account_usage_history(caller: &Client, cursor: Option<String>) -> AccountHistoryV1 {
    let result = match admitted(caller, "account_usage_history") {
        Ok(_)
            if cursor
                .as_ref()
                .is_some_and(|c| c.len() > MAX_CURSOR_INPUT_BYTES) =>
        {
            Err(AccountError::Invalid)
        }
        Ok(service) => service.usage_history(cursor.as_deref()).await,
        Err(error) => Err(error),
    };
    match result {
        Ok(page) => {
            let ids: Vec<String> = page.requests.iter().map(|row| row.id.clone()).collect();
            let sources = service()
                .map(|service| service.call_sources(&ids))
                .unwrap_or_default();
            AccountHistoryV1 {
                requests: page
                    .requests
                    .into_iter()
                    .enumerate()
                    .map(|(index, row)| AccountRequestV1 {
                        id: row.id,
                        model_id: row.model_id,
                        state: row.state,
                        charged: wire::amount(row.units.as_deref()),
                        reserved: wire::amount(row.reserved.as_deref()),
                        started_at: row.started_at,
                        finished_at: row.finished_at,
                        error_class: None,
                        funding: funding(row.funding_source.as_deref()),
                        source: sources.get(index).cloned().flatten().map(Into::into),
                    })
                    .collect(),
                next_cursor: page.next_cursor,
                fault: None,
            }
        }
        Err(error) => {
            log("usage_history", &Err(error));
            AccountHistoryV1 {
                requests: Vec::new(),
                next_cursor: None,
                fault: Some(error.into()),
            }
        }
    }
}

/// One hosted request's receipt.
pub async fn account_receipt(caller: &Client, id: String) -> AccountReceiptV1 {
    let result = match admitted(caller, "account_receipt") {
        Ok(_) if id.len() > 64 => Err(AccountError::Invalid),
        Ok(service) => service.receipt(&id).await,
        Err(error) => Err(error),
    };
    match result {
        Ok(receipt) => AccountReceiptV1 {
            request: Some(request(&receipt)),
            fault: None,
        },
        Err(error) => AccountReceiptV1 {
            request: None,
            fault: Some(error.into()),
        },
    }
}
