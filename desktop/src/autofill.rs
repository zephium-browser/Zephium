//! Desktop Autofill & Save Manager controller:
//! - DPAPI encryption at rest (`zephium_credentials::dpapi`) for passwords,
//!   payment card PANs (**never CVV/CVC**), and general form answers
//! - Space-isolated (`storage_profile`) SQLite vault queries via `SqliteStore`
//! - Non-blocking Save/Update/Never prompt state + inline suggestion dropdown
//! - Privileged chrome-only Tauri IPC commands & events

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager as _, WebviewWindow};
use tauri_specta::Event;
use zephium_app::Handle;
use zephium_core::autofill::{
    classify_card_candidate, classify_login_candidate, normalize_form_field_key,
    validate_card_nickname, validate_cardholder_name, validate_form_entry, validate_password,
    validate_username, AutofillNeverCategory, CardBrand, CardExpiry, NormalizedOrigin,
    SavePromptDecision, ValidatedCardNumber,
};
use zephium_core::ids::{ItemId, ProfileId, SpaceId};
use zephium_core::ports::store::Store as _;
use zephium_engine::{
    AutofillFieldRect, AutofillFillOutcome, AutofillFillPayload, AutofillFillRequest,
    AutofillObservedEvent, AutofillPageSignal,
};
use zephium_store::{
    form_entry_dedup_hash, AutofillStoreCall, AutofillStoreReply, SqliteStore, UpsertCardInput,
    UpsertFormEntryInput, UpsertLoginInput,
};

use crate::{authorize, emit_to_privileged, shutdown_started, CallerPolicy, APP_STORE, MAIN_LABEL};

#[cfg(windows)]
use zephium_credentials::dpapi::Zeroizing;

#[cfg(not(windows))]
struct Zeroizing<T>(T);
#[cfg(not(windows))]
impl<T> Zeroizing<T> {
    fn new(value: T) -> Self {
        Self(value)
    }
}
#[cfg(not(windows))]
impl<T> std::ops::Deref for Zeroizing<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg(windows)]
const PURPOSE_LOGIN: &[u8] = b"autofill-login";
#[cfg(windows)]
const PURPOSE_CARD: &[u8] = b"autofill-card";
#[cfg(windows)]
const PURPOSE_FORM: &[u8] = b"autofill-form";

const RESOLVE_SPACE_TIMEOUT: Duration = Duration::from_millis(500);
/// How long a suggestion list survives its field losing page focus. Clicking
/// the list moves OS focus to the chrome WebView, so the page reports a blur
/// before the click lands; the list must stay pickable for that moment only.
const BLUR_GRACE: Duration = Duration::from_secs(3);
/// Upper bound on waiting for the page to settle one fill.
const FILL_TIMEOUT: Duration = Duration::from_secs(4);
const EVENT_PROMPT: &str = "zephium:autofill-prompt";
const EVENT_SUGGESTIONS: &str = "zephium:autofill-suggestions";

// ── Specta DTOs & Events ────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct AutofillPromptView {
    /// `"save_password"` | `"update_password"` | `"save_card"` | `"update_card"`
    pub kind: String,
    pub origin: String,
    pub host: String,
    pub visible: bool,
    pub username: String,
    pub password_length: u32,
    pub card_brand: String,
    pub card_last4: String,
    pub cardholder_name: String,
    pub exp_month: u8,
    pub exp_year: u16,
    pub nickname: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, Event)]
pub(crate) struct AutofillPromptChanged {
    pub prompt: Option<AutofillPromptView>,
    /// True while a candidate is pending on the active tab so the address bar
    /// can show a subtle key/card indicator to reopen before navigating away.
    pub indicator: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct AutofillRectView {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct AutofillSuggestionItemView {
    pub id: String,
    /// `"password"` | `"payment"` | `"form"`
    pub kind: String,
    pub primary: String,
    pub secondary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct AutofillSuggestionsView {
    /// Monotonic token of the focus this list belongs to; echoed on pick.
    pub generation: u32,
    pub rect: AutofillRectView,
    pub items: Vec<AutofillSuggestionItemView>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, Event)]
pub(crate) struct AutofillSuggestionsChanged {
    pub suggestions: Option<AutofillSuggestionsView>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct AutofillPromptAcceptInput {
    pub username: Option<String>,
    pub nickname: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct SavedLoginView {
    pub id: String,
    pub origin: String,
    pub host: String,
    pub username: String,
    pub updated_at: f64,
    pub last_used_at: Option<f64>,
    pub use_count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct SavedCardView {
    pub id: String,
    pub nickname: String,
    pub cardholder_name: String,
    pub last4: String,
    pub brand: String,
    pub exp_month: u8,
    pub exp_year: u16,
    pub updated_at: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct SavedFormEntryView {
    pub id: String,
    pub field_key: String,
    pub value: String,
    pub origin_scope: Option<String>,
    pub last_used_at: f64,
    pub use_count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct NeverSaveSiteView {
    pub origin: String,
    pub category: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct AutofillVaultView {
    pub space_id: Option<String>,
    pub space_name: Option<String>,
    pub is_private: bool,
    pub logins: Vec<SavedLoginView>,
    pub cards: Vec<SavedCardView>,
    pub form_entries: Vec<SavedFormEntryView>,
    pub never_save: Vec<NeverSaveSiteView>,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct AutofillLoginSaveInput {
    pub id: Option<String>,
    pub space_id: Option<String>,
    pub origin: String,
    pub username: String,
    pub password: String,
}

/// Payment card save input. Intentionally has ZERO CVV/CVC fields.
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct AutofillCardSaveInput {
    pub id: Option<String>,
    pub space_id: Option<String>,
    pub nickname: String,
    pub cardholder_name: String,
    /// Full PAN when adding or replacing; `None` when editing metadata only.
    pub pan: Option<String>,
    pub exp_month: u8,
    pub exp_year: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct AutofillMutationResult {
    pub ok: bool,
    pub id: Option<String>,
    pub error: Option<String>,
}

// ── Internal Pending Runtime State ──────────────────────────────────────────

enum PendingCandidate {
    Login {
        existing_id: Option<String>,
        username: String,
        password: Zeroizing<String>,
    },
    Card {
        existing_id: Option<String>,
        cardholder_name: String,
        pan: Zeroizing<String>,
        last4: String,
        brand: CardBrand,
        expiry: CardExpiry,
        nickname: String,
    },
}

struct PendingPromptState {
    tab_id: ItemId,
    storage_profile: ProfileId,
    origin: NormalizedOrigin,
    visible: bool,
    candidate: PendingCandidate,
}

impl PendingPromptState {
    fn to_view(&self) -> AutofillPromptView {
        match &self.candidate {
            PendingCandidate::Login {
                existing_id,
                username,
                password,
            } => AutofillPromptView {
                kind: if existing_id.is_some() {
                    "update_password"
                } else {
                    "save_password"
                }
                .to_owned(),
                origin: self.origin.as_str().to_owned(),
                host: self.origin.host(),
                visible: self.visible,
                username: username.clone(),
                password_length: u32::try_from(password.chars().count()).unwrap_or(12),
                card_brand: String::new(),
                card_last4: String::new(),
                cardholder_name: String::new(),
                exp_month: 0,
                exp_year: 0,
                nickname: String::new(),
            },
            PendingCandidate::Card {
                existing_id,
                cardholder_name,
                last4,
                brand,
                expiry,
                nickname,
                ..
            } => AutofillPromptView {
                kind: if existing_id.is_some() {
                    "update_card"
                } else {
                    "save_card"
                }
                .to_owned(),
                origin: self.origin.as_str().to_owned(),
                host: self.origin.host(),
                visible: self.visible,
                username: String::new(),
                password_length: 0,
                card_brand: brand.display_name().to_owned(),
                card_last4: last4.clone(),
                cardholder_name: cardholder_name.clone(),
                exp_month: expiry.month,
                exp_year: expiry.year,
                nickname: nickname.clone(),
            },
        }
    }

    fn indicator_kind(&self) -> &'static str {
        match self.candidate {
            PendingCandidate::Login { .. } => "password",
            PendingCandidate::Card { .. } => "payment",
        }
    }

    fn never_category(&self) -> AutofillNeverCategory {
        match self.candidate {
            PendingCandidate::Login { .. } => AutofillNeverCategory::Password,
            PendingCandidate::Card { .. } => AutofillNeverCategory::Payment,
        }
    }
}

struct ActiveFocusState {
    generation: u32,
    /// Set when the page reported a blur; the list stays pickable until
    /// [`BLUR_GRACE`] elapses or a terminal event clears it.
    blurred_at: Option<Instant>,
    tab_id: ItemId,
    storage_profile: ProfileId,
    origin: String,
    epoch: u64,
    field_id: String,
    category: String,
}

#[derive(Default)]
struct RuntimeState {
    prompt: Option<PendingPromptState>,
    focus: Option<ActiveFocusState>,
}

static FOCUS_GENERATION: AtomicU32 = AtomicU32::new(1);

fn next_focus_generation() -> u32 {
    FOCUS_GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// Result of one suggestion pick, reported to the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AutofillPickOutcome {
    /// A field was written; the list can close.
    Filled,
    /// The page moved on (navigation, tab, newer focus); the list is stale.
    Stale,
    /// The page refused the field; nothing was written.
    Rejected,
    /// A transient failure; the list stays so the user can retry.
    Failed,
}

/// The engine that fills pages. Weak so this module never extends the
/// engine's life past the shell's ordered shutdown.
static FILL_ENGINE: OnceLock<std::sync::Weak<zephium_engine::WebviewEngine>> = OnceLock::new();

/// Connects fills to the running engine. The engine owns the dispatcher that
/// carries a fill onto its UI thread, where the page host lives.
pub(crate) fn attach_engine(engine: &Arc<zephium_engine::WebviewEngine>) {
    let _ = FILL_ENGINE.set(Arc::downgrade(engine));
}

/// Hands one fill to `schedule` and waits, bounded, for its answer.
///
/// Runs on a blocking worker, never the UI thread: the UI thread must stay
/// free to run the page script and its completion. `schedule` must not hold
/// a lock the answer needs; nothing here is locked while waiting.
fn await_fill(
    schedule: impl FnOnce(zephium_engine::AutofillFillDone),
    timeout: Duration,
) -> AutofillFillOutcome {
    let (tx, rx) = std::sync::mpsc::channel();
    schedule(Box::new(move |outcome| {
        let _ = tx.send(outcome);
    }));
    rx.recv_timeout(timeout)
        .unwrap_or(AutofillFillOutcome::Timeout)
}

/// Records why a fill did not complete. Reason codes only: never the page,
/// its origin, the field or any value.
fn log_unfilled(reason: &str) {
    eprintln!("autofill: fill not completed: {reason}");
}

fn pick_outcome(outcome: AutofillFillOutcome) -> AutofillPickOutcome {
    match outcome {
        AutofillFillOutcome::Filled => AutofillPickOutcome::Filled,
        AutofillFillOutcome::StaleTarget
        | AutofillFillOutcome::PartitionMismatch
        | AutofillFillOutcome::EpochMismatch
        | AutofillFillOutcome::OriginMismatch => AutofillPickOutcome::Stale,
        AutofillFillOutcome::RejectedField => AutofillPickOutcome::Rejected,
        AutofillFillOutcome::ScriptError
        | AutofillFillOutcome::Timeout
        | AutofillFillOutcome::Unavailable => AutofillPickOutcome::Failed,
    }
}

/// Marks the active focus blurred (keeping it pickable) and returns its
/// generation so a grace timer can expire exactly that focus.
fn mark_blurred(state: &mut RuntimeState, now: Instant) -> Option<u32> {
    let focus = state.focus.as_mut()?;
    focus.blurred_at.get_or_insert(now);
    Some(focus.generation)
}

/// Clears `generation`'s focus if it is still blurred. True when cleared.
fn expire_blurred(state: &mut RuntimeState, generation: u32) -> bool {
    let expired = state
        .focus
        .as_ref()
        .is_some_and(|f| f.generation == generation && f.blurred_at.is_some());
    if expired {
        state.focus = None;
    }
    expired
}

/// The pick target for `generation`, or `None` when that focus is gone or
/// superseded. Does not consume the focus: only a settled fill does.
fn pick_target(state: &RuntimeState, generation: u32) -> Option<PickTarget> {
    let focus = state.focus.as_ref()?;
    (focus.generation == generation).then(|| PickTarget {
        tab_id: focus.tab_id,
        storage_profile: focus.storage_profile,
        origin: focus.origin.clone(),
        epoch: focus.epoch,
        field_id: focus.field_id.clone(),
        category: focus.category.clone(),
    })
}

struct PickTarget {
    tab_id: ItemId,
    storage_profile: ProfileId,
    origin: String,
    epoch: u64,
    field_id: String,
    category: String,
}

fn runtime_state() -> &'static Mutex<RuntimeState> {
    static STATE: OnceLock<Mutex<RuntimeState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(RuntimeState::default()))
}

// ── DPAPI Seal / Unseal Helpers ─────────────────────────────────────────────

fn seal_secret(plaintext: &[u8], purpose: &[u8]) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        let sealed = zephium_credentials::dpapi::protect_current_user(plaintext, purpose)
            .map_err(|e| e.to_string())?;
        Ok(sealed.into_bytes())
    }
    #[cfg(not(windows))]
    {
        let _ = (plaintext, purpose);
        Err("Encrypted vault storage requires Windows DPAPI on this host.".to_owned())
    }
}

fn unseal_secret(ciphertext: &[u8], purpose: &[u8]) -> Result<Zeroizing<String>, String> {
    #[cfg(windows)]
    {
        let sealed = zephium_credentials::dpapi::EncryptedSecret::from_bytes(ciphertext.to_vec())
            .map_err(|e| e.to_string())?;
        let plain = zephium_credentials::dpapi::unprotect_current_user(&sealed, purpose)
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8(plain.to_vec())
            .map_err(|_| "Decrypted secret is not valid UTF-8".to_owned())?;
        Ok(Zeroizing::new(text))
    }
    #[cfg(not(windows))]
    {
        let _ = (ciphertext, purpose);
        Err("Encrypted vault storage requires Windows DPAPI on this host.".to_owned())
    }
}

fn pref_enabled(store: &SqliteStore, key: &str) -> bool {
    store.app_setting(key).as_deref() != Some("false")
}

fn emit_prompt_state(app: &AppHandle, state: &RuntimeState) {
    let payload = AutofillPromptChanged {
        prompt: state
            .prompt
            .as_ref()
            .filter(|p| p.visible)
            .map(|p| p.to_view()),
        indicator: state.prompt.as_ref().map(|p| p.indicator_kind().to_owned()),
    };
    emit_to_privileged(app, MAIN_LABEL, EVENT_PROMPT, &payload);
}

fn emit_suggestions(app: &AppHandle, suggestions: Option<AutofillSuggestionsView>) {
    let payload = AutofillSuggestionsChanged { suggestions };
    emit_to_privileged(app, MAIN_LABEL, EVENT_SUGGESTIONS, &payload);
}

/// Registers the engine observer so host-verified page focus/submit signals
/// drive the non-blocking Save/Update popover and inline suggestion dropdown.
pub(crate) fn init(app: AppHandle) {
    zephium_engine::set_autofill_observer(Arc::new(move |event| {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || handle_observed_event(&app, event));
    }));
}

fn handle_observed_event(app: &AppHandle, event: AutofillObservedEvent) {
    let Some(store) = APP_STORE.get().cloned() else {
        return;
    };
    match event.signal {
        AutofillPageSignal::Blur => {
            let generation = {
                let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
                mark_blurred(&mut state, Instant::now())
            };
            if let Some(generation) = generation {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(BLUR_GRACE).await;
                    let expired = {
                        let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
                        expire_blurred(&mut state, generation)
                    };
                    if expired {
                        emit_suggestions(&app, None);
                    }
                });
            }
        }
        AutofillPageSignal::NavigatedAway => {
            let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
            let mut changed_prompt = false;
            if state
                .prompt
                .as_ref()
                .is_some_and(|p| p.tab_id == event.tab_id)
            {
                state.prompt = None;
                changed_prompt = true;
            }
            let had_focus = state.focus.take().is_some();
            if changed_prompt {
                emit_prompt_state(app, &state);
            }
            drop(state);
            if had_focus {
                emit_suggestions(app, None);
            }
        }
        AutofillPageSignal::Focus {
            field_id,
            category,
            field_key,
            rect,
            query,
        } => {
            handle_focus(
                app,
                &store,
                event.tab_id,
                event.storage_profile,
                &event.committed_url,
                event.epoch,
                field_id,
                category,
                field_key,
                rect,
                query,
            );
        }
        AutofillPageSignal::LoginSubmit { username, password } => {
            handle_login_submit(
                app,
                &store,
                event.tab_id,
                event.storage_profile,
                &event.committed_url,
                username,
                password,
            );
        }
        AutofillPageSignal::CardSubmit {
            cardholder_name,
            pan,
            exp_month,
            exp_year,
        } => {
            handle_card_submit(
                app,
                &store,
                event.tab_id,
                event.storage_profile,
                &event.committed_url,
                cardholder_name,
                pan,
                exp_month,
                exp_year,
            );
        }
        AutofillPageSignal::FormSubmit { entries } => {
            if !pref_enabled(&store, "autofill.save-forms") {
                return;
            }
            let origin_scope = NormalizedOrigin::from_url(&event.committed_url)
                .ok()
                .map(|o| o.as_str().to_owned());
            if let Some(ref origin) = origin_scope {
                if matches!(
                    store.autofill_call(
                        event.storage_profile,
                        AutofillStoreCall::IsNeverSave {
                            origin: origin.clone(),
                            category: AutofillNeverCategory::Form,
                        },
                    ),
                    AutofillStoreReply::Bool(true)
                ) {
                    return;
                }
            }
            for entry in entries {
                let Ok((key, value)) = validate_form_entry(
                    &entry.field_key,
                    &entry.value,
                    &entry.input_type,
                    &entry.autocomplete,
                ) else {
                    continue;
                };
                #[cfg(windows)]
                let Ok(value_enc) = seal_secret(value.as_bytes(), PURPOSE_FORM) else {
                    continue;
                };
                #[cfg(not(windows))]
                let value_enc = {
                    let _ = (key, value);
                    continue;
                };
                let value_hash = form_entry_dedup_hash(event.storage_profile, &key, &value);
                let _ = store.autofill_call(
                    event.storage_profile,
                    AutofillStoreCall::UpsertFormEntry(UpsertFormEntryInput {
                        field_key: key,
                        value_enc,
                        value_hash,
                        origin_scope: origin_scope.clone(),
                    }),
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_focus(
    app: &AppHandle,
    store: &SqliteStore,
    tab_id: ItemId,
    storage_profile: ProfileId,
    committed_url: &str,
    epoch: u64,
    field_id: String,
    category: String,
    field_key: String,
    rect: AutofillFieldRect,
    query: String,
) {
    let Ok(origin) = NormalizedOrigin::from_url(committed_url) else {
        emit_suggestions(app, None);
        return;
    };
    let q_lower = query.trim().to_ascii_lowercase();
    let mut items = Vec::new();
    match category.as_str() {
        "password" => {
            if let AutofillStoreReply::Logins(logins) = store.autofill_call(
                storage_profile,
                AutofillStoreCall::ListLogins {
                    origin: Some(origin.as_str().to_owned()),
                },
            ) {
                let host = origin.host();
                for login in logins {
                    if !q_lower.is_empty()
                        && !login.username.to_ascii_lowercase().contains(&q_lower)
                    {
                        continue;
                    }
                    items.push(AutofillSuggestionItemView {
                        id: login.id,
                        kind: "password".to_owned(),
                        primary: if login.username.is_empty() {
                            host.clone()
                        } else {
                            login.username
                        },
                        secondary: host.clone(),
                    });
                    if items.len() >= 8 {
                        break;
                    }
                }
            }
        }
        "payment" => {
            if let AutofillStoreReply::Cards(cards) =
                store.autofill_call(storage_profile, AutofillStoreCall::ListCards)
            {
                for card in cards {
                    let brand = match card.brand.as_str() {
                        "visa" => "Visa",
                        "mastercard" => "Mastercard",
                        "amex" => "Amex",
                        "discover" => "Discover",
                        "jcb" => "JCB",
                        "diners_club" => "Diners",
                        "unionpay" => "UnionPay",
                        _ => "Card",
                    };
                    let title = if card.nickname.is_empty() {
                        format!("{brand} •••• {}", card.last4)
                    } else {
                        format!("{} ({brand} •••• {})", card.nickname, card.last4)
                    };
                    let exp = format!("{:02}/{:02}", card.exp_month, card.exp_year % 100);
                    let secondary = if card.cardholder_name.is_empty() {
                        format!("Exp {exp}")
                    } else {
                        format!("{} · Exp {exp}", card.cardholder_name)
                    };
                    items.push(AutofillSuggestionItemView {
                        id: card.id,
                        kind: "payment".to_owned(),
                        primary: title,
                        secondary,
                    });
                    if items.len() >= 6 {
                        break;
                    }
                }
            }
        }
        "form" => {
            if !pref_enabled(store, "autofill.save-forms") {
                emit_suggestions(app, None);
                return;
            }
            let Ok(norm_key) = normalize_form_field_key(&field_key) else {
                emit_suggestions(app, None);
                return;
            };
            if let AutofillStoreReply::FormEntries(entries) = store.autofill_call(
                storage_profile,
                AutofillStoreCall::ListFormEntries {
                    field_key: Some(norm_key.clone()),
                },
            ) {
                for entry in entries {
                    #[cfg(windows)]
                    let Ok(val) = unseal_secret(&entry.value_enc, PURPOSE_FORM) else {
                        continue;
                    };
                    #[cfg(not(windows))]
                    let val: Zeroizing<String> = {
                        let _ = entry;
                        continue;
                    };
                    if !q_lower.is_empty() && !val.to_ascii_lowercase().starts_with(&q_lower) {
                        continue;
                    }
                    items.push(AutofillSuggestionItemView {
                        id: entry.id,
                        kind: "form".to_owned(),
                        primary: val.as_str().to_owned(),
                        secondary: norm_key.clone(),
                    });
                    if items.len() >= 6 {
                        break;
                    }
                }
            }
        }
        _ => {}
    }

    if items.is_empty() {
        let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
        state.focus = None;
        drop(state);
        emit_suggestions(app, None);
        return;
    }

    let generation = next_focus_generation();
    {
        let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
        state.focus = Some(ActiveFocusState {
            generation,
            blurred_at: None,
            tab_id,
            storage_profile,
            origin: origin.as_str().to_owned(),
            epoch,
            field_id,
            category,
        });
    }
    emit_suggestions(
        app,
        Some(AutofillSuggestionsView {
            generation,
            rect: AutofillRectView {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
            },
            items,
        }),
    );
}

fn handle_login_submit(
    app: &AppHandle,
    store: &SqliteStore,
    tab_id: ItemId,
    storage_profile: ProfileId,
    committed_url: &str,
    raw_username: String,
    raw_password: Zeroizing<String>,
) {
    let Ok(origin) = NormalizedOrigin::from_url(committed_url) else {
        return;
    };
    let Ok(username) = validate_username(&raw_username) else {
        return;
    };
    let Ok(password) = validate_password(raw_password.as_str()) else {
        return;
    };
    let save_enabled = pref_enabled(store, "autofill.save-passwords");
    let never_saved = matches!(
        store.autofill_call(
            storage_profile,
            AutofillStoreCall::IsNeverSave {
                origin: origin.as_str().to_owned(),
                category: AutofillNeverCategory::Password,
            },
        ),
        AutofillStoreReply::Bool(true)
    );

    let mut existing_match: Option<(String, Zeroizing<String>)> = None;
    if let AutofillStoreReply::Logins(logins) = store.autofill_call(
        storage_profile,
        AutofillStoreCall::ListLogins {
            origin: Some(origin.as_str().to_owned()),
        },
    ) {
        if let Some(found) = logins.into_iter().find(|l| l.username == username) {
            #[cfg(windows)]
            if let Ok(plain) = unseal_secret(&found.password_enc, PURPOSE_LOGIN) {
                existing_match = Some((found.id, plain));
            }
            #[cfg(not(windows))]
            let _ = found;
        }
    }

    let decision = classify_login_candidate(
        save_enabled,
        never_saved,
        existing_match
            .as_ref()
            .map(|(id, pw)| (id.as_str(), pw.as_str())),
        password.as_str(),
    );
    let existing_id = match decision {
        SavePromptDecision::OfferSave => None,
        SavePromptDecision::OfferUpdate { existing_id } => Some(existing_id),
        SavePromptDecision::Ignore | SavePromptDecision::Unchanged => return,
    };

    let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
    state.prompt = Some(PendingPromptState {
        tab_id,
        storage_profile,
        origin,
        visible: true,
        candidate: PendingCandidate::Login {
            existing_id,
            username,
            password,
        },
    });
    emit_prompt_state(app, &state);
}

#[allow(clippy::too_many_arguments)]
fn handle_card_submit(
    app: &AppHandle,
    store: &SqliteStore,
    tab_id: ItemId,
    storage_profile: ProfileId,
    committed_url: &str,
    raw_cardholder: String,
    raw_pan: Zeroizing<String>,
    exp_month: u8,
    exp_year: u16,
) {
    let Ok(origin) = NormalizedOrigin::from_url(committed_url) else {
        return;
    };
    let Ok(card) = ValidatedCardNumber::parse(raw_pan.as_str()) else {
        return;
    };
    let Ok(expiry) = CardExpiry::new(exp_month, exp_year) else {
        return;
    };
    let Ok(cardholder_name) = validate_cardholder_name(&raw_cardholder) else {
        return;
    };
    let save_enabled = pref_enabled(store, "autofill.save-cards");
    let never_saved = matches!(
        store.autofill_call(
            storage_profile,
            AutofillStoreCall::IsNeverSave {
                origin: origin.as_str().to_owned(),
                category: AutofillNeverCategory::Payment,
            },
        ),
        AutofillStoreReply::Bool(true)
    );

    let mut existing_match: Option<(String, String, CardExpiry)> = None;
    if let AutofillStoreReply::Cards(cards) =
        store.autofill_call(storage_profile, AutofillStoreCall::ListCards)
    {
        for stored in cards {
            if stored.last4 != card.last4() {
                continue;
            }
            #[cfg(windows)]
            if let Ok(plain_pan) = unseal_secret(&stored.pan_enc, PURPOSE_CARD) {
                if plain_pan.as_str() == card.digits() {
                    if let Ok(stored_exp) = CardExpiry::new(stored.exp_month, stored.exp_year) {
                        existing_match = Some((stored.id, stored.cardholder_name, stored_exp));
                        break;
                    }
                }
            }
            #[cfg(not(windows))]
            let _ = stored;
        }
    }

    let decision = classify_card_candidate(
        save_enabled,
        never_saved,
        existing_match
            .as_ref()
            .map(|(id, holder, exp)| (id.as_str(), holder.as_str(), *exp)),
        &cardholder_name,
        expiry,
    );
    let existing_id = match decision {
        SavePromptDecision::OfferSave => None,
        SavePromptDecision::OfferUpdate { existing_id } => Some(existing_id),
        SavePromptDecision::Ignore | SavePromptDecision::Unchanged => return,
    };

    let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
    state.prompt = Some(PendingPromptState {
        tab_id,
        storage_profile,
        origin,
        visible: true,
        candidate: PendingCandidate::Card {
            existing_id,
            cardholder_name,
            pan: Zeroizing::new(card.digits().to_owned()),
            last4: card.last4().to_owned(),
            brand: card.brand(),
            expiry,
            nickname: String::new(),
        },
    });
    emit_prompt_state(app, &state);
}

fn resolve_space(shell: &Handle, requested: Option<&str>) -> Option<zephium_app::SpaceStorageInfo> {
    let parsed = match requested {
        Some(raw) if !raw.is_empty() => Some(SpaceId::parse(raw)?),
        _ => None,
    };
    shell
        .resolve_space_storage(parsed)
        .recv_timeout(RESOLVE_SPACE_TIMEOUT)
        .ok()
        .flatten()
}

// ── Tauri IPC Commands (Privileged Chrome Only) ─────────────────────────────

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_prompt_accept(
    caller: WebviewWindow,
    input: AutofillPromptAcceptInput,
) -> bool {
    if !authorize(&caller, CallerPolicy::Main, "autofill_prompt_accept")
        || shutdown_started(caller.app_handle())
    {
        return false;
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return false;
    };
    let app = caller.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let taken = {
            let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
            let prompt = state.prompt.take();
            emit_prompt_state(&app, &state);
            prompt
        };
        let Some(pending) = taken else {
            return false;
        };
        match pending.candidate {
            PendingCandidate::Login {
                existing_id,
                username,
                password,
            } => {
                let final_user = match input.username.as_deref() {
                    Some(u) => match validate_username(u) {
                        Ok(valid) => valid,
                        Err(_) => username,
                    },
                    None => username,
                };
                #[cfg(windows)]
                let Ok(password_enc) = seal_secret(password.as_bytes(), PURPOSE_LOGIN) else {
                    return false;
                };
                #[cfg(not(windows))]
                let password_enc: Vec<u8> = {
                    let _ = (existing_id, final_user, password);
                    return false;
                };
                matches!(
                    store.autofill_call(
                        pending.storage_profile,
                        AutofillStoreCall::UpsertLogin(UpsertLoginInput {
                            id: existing_id,
                            origin: pending.origin.as_str().to_owned(),
                            username: final_user,
                            password_enc,
                        }),
                    ),
                    AutofillStoreReply::Id(Some(_))
                )
            }
            PendingCandidate::Card {
                existing_id,
                cardholder_name,
                pan,
                last4,
                brand,
                expiry,
                nickname,
            } => {
                let final_nick = match input.nickname.as_deref() {
                    Some(n) => validate_card_nickname(n).unwrap_or(nickname),
                    None => nickname,
                };
                #[cfg(windows)]
                let Ok(pan_enc) = seal_secret(pan.as_bytes(), PURPOSE_CARD) else {
                    return false;
                };
                #[cfg(not(windows))]
                let pan_enc: Vec<u8> = {
                    let _ = (
                        existing_id,
                        cardholder_name,
                        pan,
                        last4,
                        brand,
                        expiry,
                        final_nick,
                    );
                    return false;
                };
                matches!(
                    store.autofill_call(
                        pending.storage_profile,
                        AutofillStoreCall::UpsertCard(UpsertCardInput {
                            id: existing_id,
                            nickname: final_nick,
                            cardholder_name,
                            pan_enc,
                            last4,
                            brand: brand.as_str().to_owned(),
                            exp_month: expiry.month,
                            exp_year: expiry.year,
                        }),
                    ),
                    AutofillStoreReply::Id(Some(_))
                )
            }
        }
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
#[specta::specta]
pub(crate) fn autofill_prompt_dismiss(caller: WebviewWindow) -> bool {
    if !authorize(&caller, CallerPolicy::Main, "autofill_prompt_dismiss") {
        return false;
    }
    let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(prompt) = state.prompt.as_mut() {
        prompt.visible = false;
        emit_prompt_state(caller.app_handle(), &state);
        return true;
    }
    false
}

#[tauri::command]
#[specta::specta]
pub(crate) fn autofill_prompt_reopen(caller: WebviewWindow) -> bool {
    if !authorize(&caller, CallerPolicy::Main, "autofill_prompt_reopen") {
        return false;
    }
    let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(prompt) = state.prompt.as_mut() {
        prompt.visible = true;
        emit_prompt_state(caller.app_handle(), &state);
        return true;
    }
    false
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_prompt_never(caller: WebviewWindow) -> bool {
    if !authorize(&caller, CallerPolicy::Main, "autofill_prompt_never")
        || shutdown_started(caller.app_handle())
    {
        return false;
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return false;
    };
    let app = caller.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let taken = {
            let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
            let prompt = state.prompt.take();
            emit_prompt_state(&app, &state);
            prompt
        };
        let Some(pending) = taken else {
            return false;
        };
        matches!(
            store.autofill_call(
                pending.storage_profile,
                AutofillStoreCall::AddNeverSave {
                    origin: pending.origin.as_str().to_owned(),
                    category: pending.never_category(),
                },
            ),
            AutofillStoreReply::Bool(true)
        )
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
#[specta::specta]
pub(crate) fn autofill_suggestions_dismiss(caller: WebviewWindow) -> bool {
    if !authorize(&caller, CallerPolicy::Main, "autofill_suggestions_dismiss") {
        return false;
    }
    let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
    state.focus = None;
    drop(state);
    emit_suggestions(caller.app_handle(), None);
    true
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_suggestion_pick(
    caller: WebviewWindow,
    item_id: String,
    generation: u32,
) -> AutofillPickOutcome {
    if !authorize(&caller, CallerPolicy::Main, "autofill_suggestion_pick")
        || shutdown_started(caller.app_handle())
    {
        return AutofillPickOutcome::Failed;
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return AutofillPickOutcome::Failed;
    };
    let app = caller.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let target = {
            let state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
            pick_target(&state, generation)
        };
        let Some(focus) = target else {
            emit_suggestions(&app, None);
            return AutofillPickOutcome::Stale;
        };
        let outcome = pick_and_fill(&store, focus, item_id);
        let settled = matches!(
            outcome,
            AutofillPickOutcome::Filled | AutofillPickOutcome::Stale
        );
        if settled {
            let mut state = runtime_state().lock().unwrap_or_else(|p| p.into_inner());
            if state
                .focus
                .as_ref()
                .is_some_and(|f| f.generation == generation)
            {
                state.focus = None;
            }
            drop(state);
            emit_suggestions(&app, None);
        }
        outcome
    })
    .await
    .unwrap_or(AutofillPickOutcome::Failed)
}

fn pick_and_fill(store: &SqliteStore, focus: PickTarget, item_id: String) -> AutofillPickOutcome {
    {
        let payload = match focus.category.as_str() {
            "password" => {
                let AutofillStoreReply::Login(Some(record)) = store.autofill_call(
                    focus.storage_profile,
                    AutofillStoreCall::GetLogin {
                        id: item_id.clone(),
                    },
                ) else {
                    log_unfilled("RecordUnavailable");
                    return AutofillPickOutcome::Failed;
                };
                // Enforce exact-origin match on fill as well as lookup!
                if record.origin != focus.origin {
                    return AutofillPickOutcome::Stale;
                }
                #[cfg(windows)]
                let Ok(password) = unseal_secret(&record.password_enc, PURPOSE_LOGIN) else {
                    log_unfilled("UnsealFailed");
                    return AutofillPickOutcome::Failed;
                };
                #[cfg(not(windows))]
                let password: Zeroizing<String> = {
                    let _ = record;
                    return AutofillPickOutcome::Failed;
                };
                let _ = store.autofill_call(
                    focus.storage_profile,
                    AutofillStoreCall::TouchLogin { id: item_id },
                );
                AutofillFillPayload::Password {
                    field_id: Some(focus.field_id),
                    username: record.username,
                    password,
                }
            }
            "payment" => {
                let AutofillStoreReply::Card(Some(record)) = store.autofill_call(
                    focus.storage_profile,
                    AutofillStoreCall::GetCard {
                        id: item_id.clone(),
                    },
                ) else {
                    log_unfilled("RecordUnavailable");
                    return AutofillPickOutcome::Failed;
                };
                #[cfg(windows)]
                let Ok(pan) = unseal_secret(&record.pan_enc, PURPOSE_CARD) else {
                    log_unfilled("UnsealFailed");
                    return AutofillPickOutcome::Failed;
                };
                #[cfg(not(windows))]
                let pan: Zeroizing<String> = {
                    let _ = record;
                    return AutofillPickOutcome::Failed;
                };
                let _ = store.autofill_call(
                    focus.storage_profile,
                    AutofillStoreCall::TouchCard { id: item_id },
                );
                AutofillFillPayload::Payment {
                    field_id: Some(focus.field_id),
                    cardholder_name: record.cardholder_name,
                    pan,
                    exp_month: record.exp_month,
                    exp_year: record.exp_year,
                }
            }
            "form" => {
                let AutofillStoreReply::FormEntries(entries) = store.autofill_call(
                    focus.storage_profile,
                    AutofillStoreCall::ListFormEntries { field_key: None },
                ) else {
                    log_unfilled("RecordUnavailable");
                    return AutofillPickOutcome::Failed;
                };
                let Some(record) = entries.into_iter().find(|e| e.id == item_id) else {
                    log_unfilled("RecordUnavailable");
                    return AutofillPickOutcome::Failed;
                };
                #[cfg(windows)]
                let Ok(value) = unseal_secret(&record.value_enc, PURPOSE_FORM) else {
                    log_unfilled("UnsealFailed");
                    return AutofillPickOutcome::Failed;
                };
                #[cfg(not(windows))]
                let value: Zeroizing<String> = {
                    let _ = record;
                    return AutofillPickOutcome::Failed;
                };
                AutofillFillPayload::Form {
                    field_id: Some(focus.field_id),
                    value: value.as_str().to_owned(),
                }
            }
            _ => return AutofillPickOutcome::Failed,
        };

        let request = AutofillFillRequest {
            tab_id: focus.tab_id,
            expected_storage_profile: focus.storage_profile,
            expected_origin: focus.origin,
            expected_epoch: focus.epoch,
            payload,
        };
        let Some(engine) = FILL_ENGINE.get().and_then(std::sync::Weak::upgrade) else {
            log_unfilled("EngineDetached");
            return AutofillPickOutcome::Failed;
        };
        let outcome = await_fill(
            // The strong handle lives only for the scheduling call; it is
            // released before the wait, so shutdown is never held up here.
            move |done| engine.autofill_fill(request, done),
            FILL_TIMEOUT,
        );
        if outcome != AutofillFillOutcome::Filled {
            log_unfilled(fill_reason(outcome));
        }
        pick_outcome(outcome)
    }
}

/// Stable, non-identifying reason code for a fill outcome.
fn fill_reason(outcome: AutofillFillOutcome) -> &'static str {
    match outcome {
        AutofillFillOutcome::Filled => "Filled",
        AutofillFillOutcome::StaleTarget => "StaleTarget",
        AutofillFillOutcome::PartitionMismatch => "PartitionMismatch",
        AutofillFillOutcome::EpochMismatch => "EpochMismatch",
        AutofillFillOutcome::OriginMismatch => "OriginMismatch",
        AutofillFillOutcome::RejectedField => "RejectedField",
        AutofillFillOutcome::ScriptError => "ScriptError",
        AutofillFillOutcome::Timeout => "Timeout",
        AutofillFillOutcome::Unavailable => "Unavailable",
    }
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_vault_list(
    caller: WebviewWindow,
    space_id: Option<String>,
) -> Option<AutofillVaultView> {
    if !authorize(&caller, CallerPolicy::Main, "autofill_vault_list") {
        return None;
    }
    let store = APP_STORE.get()?.clone();
    let shell_handle = caller.app_handle().try_state::<Handle>()?.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let info = resolve_space(&shell_handle, space_id.as_deref())?;
        if info.is_private {
            return Some(AutofillVaultView {
                space_id: Some(info.space_id.to_string()),
                space_name: Some(info.space_name),
                is_private: true,
                logins: Vec::new(),
                cards: Vec::new(),
                form_entries: Vec::new(),
                never_save: Vec::new(),
            });
        }
        let logins = match store.autofill_call(
            info.storage_profile,
            AutofillStoreCall::ListLogins { origin: None },
        ) {
            AutofillStoreReply::Logins(rows) => rows
                .into_iter()
                .map(|r| {
                    let host = NormalizedOrigin::from_url(&r.origin)
                        .map(|o| o.host())
                        .unwrap_or_else(|_| r.origin.clone());
                    SavedLoginView {
                        id: r.id,
                        origin: r.origin,
                        host,
                        username: r.username,
                        updated_at: r.updated_at as f64,
                        last_used_at: r.last_used_at.map(|v| v as f64),
                        use_count: r.use_count,
                    }
                })
                .collect(),
            _ => Vec::new(),
        };
        let cards = match store.autofill_call(info.storage_profile, AutofillStoreCall::ListCards) {
            AutofillStoreReply::Cards(rows) => rows
                .into_iter()
                .map(|r| SavedCardView {
                    id: r.id,
                    nickname: r.nickname,
                    cardholder_name: r.cardholder_name,
                    last4: r.last4,
                    brand: r.brand,
                    exp_month: r.exp_month,
                    exp_year: r.exp_year,
                    updated_at: r.updated_at as f64,
                })
                .collect(),
            _ => Vec::new(),
        };
        let form_entries = match store.autofill_call(
            info.storage_profile,
            AutofillStoreCall::ListFormEntries { field_key: None },
        ) {
            AutofillStoreReply::FormEntries(rows) => rows
                .into_iter()
                .filter_map(|r| {
                    #[cfg(windows)]
                    let val = unseal_secret(&r.value_enc, PURPOSE_FORM).ok()?;
                    #[cfg(not(windows))]
                    let val: Zeroizing<String> = {
                        let _ = r;
                        return None;
                    };
                    Some(SavedFormEntryView {
                        id: r.id,
                        field_key: r.field_key,
                        value: val.as_str().to_owned(),
                        origin_scope: r.origin_scope,
                        last_used_at: r.last_used_at as f64,
                        use_count: r.use_count,
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        let never_save =
            match store.autofill_call(info.storage_profile, AutofillStoreCall::ListNeverSave) {
                AutofillStoreReply::NeverSaveList(rows) => rows
                    .into_iter()
                    .map(|r| NeverSaveSiteView {
                        origin: r.origin,
                        category: r.category.as_str().to_owned(),
                    })
                    .collect(),
                _ => Vec::new(),
            };
        Some(AutofillVaultView {
            space_id: Some(info.space_id.to_string()),
            space_name: Some(info.space_name),
            is_private: false,
            logins,
            cards,
            form_entries,
            never_save,
        })
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_login_reveal(
    caller: WebviewWindow,
    id: String,
    space_id: Option<String>,
) -> Option<String> {
    if !authorize(&caller, CallerPolicy::Main, "autofill_login_reveal") {
        return None;
    }
    let store = APP_STORE.get()?.clone();
    let shell_handle = caller.app_handle().try_state::<Handle>()?.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let info = resolve_space(&shell_handle, space_id.as_deref())?;
        if info.is_private {
            return None;
        }
        let AutofillStoreReply::Login(Some(record)) =
            store.autofill_call(info.storage_profile, AutofillStoreCall::GetLogin { id })
        else {
            return None;
        };
        #[cfg(windows)]
        let plain = unseal_secret(&record.password_enc, PURPOSE_LOGIN).ok()?;
        #[cfg(not(windows))]
        let plain: Zeroizing<String> = {
            let _ = record;
            return None;
        };
        Some(plain.as_str().to_owned())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_login_save(
    caller: WebviewWindow,
    input: AutofillLoginSaveInput,
) -> AutofillMutationResult {
    if !authorize(&caller, CallerPolicy::Main, "autofill_login_save")
        || shutdown_started(caller.app_handle())
    {
        return AutofillMutationResult {
            ok: false,
            id: None,
            error: Some("Unauthorized.".to_owned()),
        };
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return AutofillMutationResult {
            ok: false,
            id: None,
            error: Some("Vault store unavailable.".to_owned()),
        };
    };
    let Some(shell_handle) = caller
        .app_handle()
        .try_state::<Handle>()
        .map(|s| s.inner().clone())
    else {
        return AutofillMutationResult {
            ok: false,
            id: None,
            error: Some("Shell unavailable.".to_owned()),
        };
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Some(info) = resolve_space(&shell_handle, input.space_id.as_deref()) else {
            return AutofillMutationResult {
                ok: false,
                id: None,
                error: Some("Active Space could not be resolved.".to_owned()),
            };
        };
        if info.is_private {
            return AutofillMutationResult {
                ok: false,
                id: None,
                error: Some("Cannot save passwords in a private window.".to_owned()),
            };
        }
        let origin = match NormalizedOrigin::from_url(&input.origin) {
            Ok(o) => o,
            Err(err) => {
                return AutofillMutationResult {
                    ok: false,
                    id: None,
                    error: Some(err.to_string()),
                };
            }
        };
        let username = match validate_username(&input.username) {
            Ok(u) => u,
            Err(err) => {
                return AutofillMutationResult {
                    ok: false,
                    id: None,
                    error: Some(err.to_string()),
                };
            }
        };
        let password = match validate_password(&input.password) {
            Ok(p) => p,
            Err(err) => {
                return AutofillMutationResult {
                    ok: false,
                    id: None,
                    error: Some(err.to_string()),
                };
            }
        };
        #[cfg(windows)]
        let password_enc = match seal_secret(password.as_bytes(), PURPOSE_LOGIN) {
            Ok(b) => b,
            Err(err) => {
                return AutofillMutationResult {
                    ok: false,
                    id: None,
                    error: Some(err),
                };
            }
        };
        #[cfg(not(windows))]
        let password_enc: Vec<u8> = {
            let _ = (origin, username, password);
            return AutofillMutationResult {
                ok: false,
                id: None,
                error: Some("Windows DPAPI is required.".to_owned()),
            };
        };
        match store.autofill_call(
            info.storage_profile,
            AutofillStoreCall::UpsertLogin(UpsertLoginInput {
                id: input.id,
                origin: origin.as_str().to_owned(),
                username,
                password_enc,
            }),
        ) {
            AutofillStoreReply::Id(Some(id)) => AutofillMutationResult {
                ok: true,
                id: Some(id),
                error: None,
            },
            _ => AutofillMutationResult {
                ok: false,
                id: None,
                error: Some("Failed to save login.".to_owned()),
            },
        }
    })
    .await
    .unwrap_or_else(|_| AutofillMutationResult {
        ok: false,
        id: None,
        error: Some("Save task cancelled.".to_owned()),
    })
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_login_delete(
    caller: WebviewWindow,
    id: String,
    space_id: Option<String>,
) -> bool {
    if !authorize(&caller, CallerPolicy::Main, "autofill_login_delete")
        || shutdown_started(caller.app_handle())
    {
        return false;
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return false;
    };
    let Some(shell_handle) = caller
        .app_handle()
        .try_state::<Handle>()
        .map(|s| s.inner().clone())
    else {
        return false;
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Some(info) = resolve_space(&shell_handle, space_id.as_deref()) else {
            return false;
        };
        matches!(
            store.autofill_call(info.storage_profile, AutofillStoreCall::DeleteLogin { id }),
            AutofillStoreReply::Bool(true)
        )
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_card_save(
    caller: WebviewWindow,
    input: AutofillCardSaveInput,
) -> AutofillMutationResult {
    if !authorize(&caller, CallerPolicy::Main, "autofill_card_save")
        || shutdown_started(caller.app_handle())
    {
        return AutofillMutationResult {
            ok: false,
            id: None,
            error: Some("Unauthorized.".to_owned()),
        };
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return AutofillMutationResult {
            ok: false,
            id: None,
            error: Some("Vault store unavailable.".to_owned()),
        };
    };
    let Some(shell_handle) = caller
        .app_handle()
        .try_state::<Handle>()
        .map(|s| s.inner().clone())
    else {
        return AutofillMutationResult {
            ok: false,
            id: None,
            error: Some("Shell unavailable.".to_owned()),
        };
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Some(info) = resolve_space(&shell_handle, input.space_id.as_deref()) else {
            return AutofillMutationResult {
                ok: false,
                id: None,
                error: Some("Active Space could not be resolved.".to_owned()),
            };
        };
        if info.is_private {
            return AutofillMutationResult {
                ok: false,
                id: None,
                error: Some("Cannot save payment cards in a private window.".to_owned()),
            };
        }
        let nickname = match validate_card_nickname(&input.nickname) {
            Ok(n) => n,
            Err(err) => {
                return AutofillMutationResult {
                    ok: false,
                    id: None,
                    error: Some(err.to_string()),
                };
            }
        };
        let cardholder_name = match validate_cardholder_name(&input.cardholder_name) {
            Ok(h) => h,
            Err(err) => {
                return AutofillMutationResult {
                    ok: false,
                    id: None,
                    error: Some(err.to_string()),
                };
            }
        };
        let expiry = match CardExpiry::new(input.exp_month, input.exp_year) {
            Ok(e) => e,
            Err(err) => {
                return AutofillMutationResult {
                    ok: false,
                    id: None,
                    error: Some(err.to_string()),
                };
            }
        };

        let (pan_enc, last4, brand) = match input.pan.as_deref().map(str::trim) {
            Some(raw) if !raw.is_empty() => {
                let parsed = match ValidatedCardNumber::parse(raw) {
                    Ok(c) => c,
                    Err(err) => {
                        return AutofillMutationResult {
                            ok: false,
                            id: None,
                            error: Some(err.to_string()),
                        };
                    }
                };
                #[cfg(windows)]
                let enc = match seal_secret(parsed.digits().as_bytes(), PURPOSE_CARD) {
                    Ok(b) => b,
                    Err(err) => {
                        return AutofillMutationResult {
                            ok: false,
                            id: None,
                            error: Some(err),
                        };
                    }
                };
                #[cfg(not(windows))]
                let enc: Vec<u8> = {
                    let _ = parsed;
                    return AutofillMutationResult {
                        ok: false,
                        id: None,
                        error: Some("Windows DPAPI is required.".to_owned()),
                    };
                };
                (
                    enc,
                    parsed.last4().to_owned(),
                    parsed.brand().as_str().to_owned(),
                )
            }
            _ => {
                let Some(existing_id) = input.id.clone() else {
                    return AutofillMutationResult {
                        ok: false,
                        id: None,
                        error: Some("Card number is required.".to_owned()),
                    };
                };
                let AutofillStoreReply::Card(Some(existing)) = store.autofill_call(
                    info.storage_profile,
                    AutofillStoreCall::GetCard { id: existing_id },
                ) else {
                    return AutofillMutationResult {
                        ok: false,
                        id: None,
                        error: Some("Card not found.".to_owned()),
                    };
                };
                (existing.pan_enc, existing.last4, existing.brand)
            }
        };

        match store.autofill_call(
            info.storage_profile,
            AutofillStoreCall::UpsertCard(UpsertCardInput {
                id: input.id,
                nickname,
                cardholder_name,
                pan_enc,
                last4,
                brand,
                exp_month: expiry.month,
                exp_year: expiry.year,
            }),
        ) {
            AutofillStoreReply::Id(Some(id)) => AutofillMutationResult {
                ok: true,
                id: Some(id),
                error: None,
            },
            _ => AutofillMutationResult {
                ok: false,
                id: None,
                error: Some("Failed to save payment card.".to_owned()),
            },
        }
    })
    .await
    .unwrap_or_else(|_| AutofillMutationResult {
        ok: false,
        id: None,
        error: Some("Save card task cancelled.".to_owned()),
    })
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_card_delete(
    caller: WebviewWindow,
    id: String,
    space_id: Option<String>,
) -> bool {
    if !authorize(&caller, CallerPolicy::Main, "autofill_card_delete")
        || shutdown_started(caller.app_handle())
    {
        return false;
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return false;
    };
    let Some(shell_handle) = caller
        .app_handle()
        .try_state::<Handle>()
        .map(|s| s.inner().clone())
    else {
        return false;
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Some(info) = resolve_space(&shell_handle, space_id.as_deref()) else {
            return false;
        };
        matches!(
            store.autofill_call(info.storage_profile, AutofillStoreCall::DeleteCard { id }),
            AutofillStoreReply::Bool(true)
        )
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_form_entry_delete(
    caller: WebviewWindow,
    id: String,
    space_id: Option<String>,
) -> bool {
    if !authorize(&caller, CallerPolicy::Main, "autofill_form_entry_delete")
        || shutdown_started(caller.app_handle())
    {
        return false;
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return false;
    };
    let Some(shell_handle) = caller
        .app_handle()
        .try_state::<Handle>()
        .map(|s| s.inner().clone())
    else {
        return false;
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Some(info) = resolve_space(&shell_handle, space_id.as_deref()) else {
            return false;
        };
        matches!(
            store.autofill_call(
                info.storage_profile,
                AutofillStoreCall::DeleteFormEntry { id }
            ),
            AutofillStoreReply::Bool(true)
        )
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_form_entries_clear(
    caller: WebviewWindow,
    space_id: Option<String>,
) -> u32 {
    if !authorize(&caller, CallerPolicy::Main, "autofill_form_entries_clear")
        || shutdown_started(caller.app_handle())
    {
        return 0;
    }
    let Some(store) = APP_STORE.get().cloned() else {
        return 0;
    };
    let Some(shell_handle) = caller
        .app_handle()
        .try_state::<Handle>()
        .map(|s| s.inner().clone())
    else {
        return 0;
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Some(info) = resolve_space(&shell_handle, space_id.as_deref()) else {
            return 0;
        };
        match store.autofill_call(info.storage_profile, AutofillStoreCall::ClearFormEntries) {
            AutofillStoreReply::Count(n) => n,
            _ => 0,
        }
    })
    .await
    .unwrap_or(0)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn autofill_never_save_remove(
    caller: WebviewWindow,
    origin: String,
    category: String,
    space_id: Option<String>,
) -> bool {
    if !authorize(&caller, CallerPolicy::Main, "autofill_never_save_remove")
        || shutdown_started(caller.app_handle())
    {
        return false;
    }
    let Some(cat) = AutofillNeverCategory::parse(&category) else {
        return false;
    };
    let Some(store) = APP_STORE.get().cloned() else {
        return false;
    };
    let Some(shell_handle) = caller
        .app_handle()
        .try_state::<Handle>()
        .map(|s| s.inner().clone())
    else {
        return false;
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Some(info) = resolve_space(&shell_handle, space_id.as_deref()) else {
            return false;
        };
        matches!(
            store.autofill_call(
                info.storage_profile,
                AutofillStoreCall::RemoveNeverSave {
                    origin,
                    category: cat,
                }
            ),
            AutofillStoreReply::Bool(true)
        )
    })
    .await
    .unwrap_or(false)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use zephium_core::profiles::ProfileKind;
    use zephium_core::session::{PersistedProfile, PersistedSpace, SessionState};

    fn focus_state(generation: u32) -> ActiveFocusState {
        ActiveFocusState {
            generation,
            blurred_at: None,
            tab_id: ItemId::generate(),
            storage_profile: ProfileId::generate(),
            origin: "https://site.example".to_owned(),
            epoch: 3,
            field_id: "f1".to_owned(),
            category: "form".to_owned(),
        }
    }

    #[test]
    fn pick_after_blur_with_matching_generation_still_resolves() {
        let mut state = RuntimeState {
            focus: Some(focus_state(7)),
            ..RuntimeState::default()
        };
        assert_eq!(mark_blurred(&mut state, Instant::now()), Some(7));
        let target = pick_target(&state, 7).expect("blurred focus stays pickable");
        assert_eq!(target.origin, "https://site.example");
        assert_eq!(target.epoch, 3);
        // Picking does not consume the focus; only a settled fill does.
        assert!(state.focus.is_some());
    }

    #[test]
    fn pick_with_stale_generation_is_rejected() {
        let mut state = RuntimeState {
            focus: Some(focus_state(8)),
            ..RuntimeState::default()
        };
        assert!(pick_target(&state, 7).is_none());
        state.focus = None;
        assert!(pick_target(&state, 8).is_none());
    }

    #[test]
    fn blur_grace_expires_only_the_blurred_focus_it_was_started_for() {
        let mut state = RuntimeState::default();
        assert_eq!(mark_blurred(&mut state, Instant::now()), None);
        state.focus = Some(focus_state(5));
        let generation = mark_blurred(&mut state, Instant::now()).unwrap();
        // A newer focus replaced it: the old timer must not clear the new one.
        state.focus = Some(focus_state(6));
        assert!(!expire_blurred(&mut state, generation));
        assert!(state.focus.is_some());
        // A focus that never blurred is not expired either.
        assert!(!expire_blurred(&mut state, 6));
        mark_blurred(&mut state, Instant::now());
        assert!(expire_blurred(&mut state, 6));
        assert!(state.focus.is_none());
    }

    #[test]
    fn fill_outcomes_never_report_success_for_failures() {
        use AutofillFillOutcome as O;
        use AutofillPickOutcome as P;
        assert_eq!(pick_outcome(O::Filled), P::Filled);
        for stale in [
            O::StaleTarget,
            O::PartitionMismatch,
            O::EpochMismatch,
            O::OriginMismatch,
        ] {
            assert_eq!(pick_outcome(stale), P::Stale);
        }
        assert_eq!(pick_outcome(O::RejectedField), P::Rejected);
        for failed in [O::ScriptError, O::Timeout, O::Unavailable] {
            assert_eq!(pick_outcome(failed), P::Failed);
        }
    }

    #[test]
    fn focus_generations_are_monotonic() {
        let a = next_focus_generation();
        let b = next_focus_generation();
        assert!(b > a);
    }

    #[test]
    fn sqlite_file_on_disk_contains_zero_plaintext_passwords_or_card_pans() {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(dir.path()).unwrap();
        let profile = ProfileId::generate();
        let space = SpaceId::generate();
        let session = SessionState {
            profiles: vec![PersistedProfile {
                id: profile,
                name: "Default".into(),
                kind: ProfileKind::Default,
            }],
            spaces: vec![PersistedSpace {
                id: space,
                profile,
                storage_profile: Some(profile),
                name: "Main".into(),
                look: Default::default(),
            }],
            items: Vec::new(),
            active_item: None,
            active_space: Some(space),
            splits: None,
            recently_closed: Vec::new(),
        };
        store.save_session(session);
        assert!(store.flush());

        let secret_pass = "ZephiumRawDiskScanPass!7799";
        let secret_pan = "4242424242424242";
        let pass_enc = seal_secret(secret_pass.as_bytes(), PURPOSE_LOGIN).unwrap();
        let pan_enc = seal_secret(secret_pan.as_bytes(), PURPOSE_CARD).unwrap();

        let login_id = match store.autofill_call(
            profile,
            AutofillStoreCall::UpsertLogin(UpsertLoginInput {
                id: None,
                origin: "https://vault.example".into(),
                username: "alice@example.com".into(),
                password_enc: pass_enc,
            }),
        ) {
            AutofillStoreReply::Id(Some(id)) => id,
            other => panic!("unexpected login reply: {other:?}"),
        };
        assert!(matches!(
            store.autofill_call(
                profile,
                AutofillStoreCall::UpsertCard(UpsertCardInput {
                    id: None,
                    nickname: "Personal".into(),
                    cardholder_name: "Alice".into(),
                    pan_enc,
                    last4: "4242".into(),
                    brand: "visa".into(),
                    exp_month: 11,
                    exp_year: 2029,
                }),
            ),
            AutofillStoreReply::Id(Some(_))
        ));

        // Round-trip decrypt via store.
        let AutofillStoreReply::Login(Some(rec)) =
            store.autofill_call(profile, AutofillStoreCall::GetLogin { id: login_id })
        else {
            panic!("missing stored login");
        };
        let opened = unseal_secret(&rec.password_enc, PURPOSE_LOGIN).unwrap();
        assert_eq!(opened.as_str(), secret_pass);

        assert!(store.flush());
        drop(store);

        // Scan raw SQLite database file + any WAL/SHM bytes on disk.
        for name in ["meta.sqlite", "meta.sqlite-wal", "meta.sqlite-shm"] {
            let path = dir.path().join(name);
            let Ok(raw) = std::fs::read(&path) else {
                continue;
            };
            assert!(
                !raw.windows(secret_pass.len())
                    .any(|w| w == secret_pass.as_bytes()),
                "{name} must NEVER contain plaintext password bytes"
            );
            assert!(
                !raw.windows(secret_pan.len())
                    .any(|w| w == secret_pan.as_bytes()),
                "{name} must NEVER contain plaintext PAN bytes"
            );
        }
    }
    #[test]
    fn a_fill_answered_on_another_thread_reaches_the_waiting_worker() {
        let outcome = await_fill(
            |done| {
                std::thread::spawn(move || done(AutofillFillOutcome::Filled));
            },
            Duration::from_secs(5),
        );
        assert_eq!(outcome, AutofillFillOutcome::Filled);
    }

    #[test]
    fn an_unanswered_fill_times_out_instead_of_hanging() {
        let kept = Arc::new(Mutex::new(None));
        let keep = kept.clone();
        let outcome = await_fill(
            move |done| {
                *keep.lock().unwrap() = Some(done);
            },
            Duration::from_millis(50),
        );
        assert_eq!(outcome, AutofillFillOutcome::Timeout);
        assert_eq!(pick_outcome(outcome), AutofillPickOutcome::Failed);
    }

    #[test]
    fn fill_reasons_are_fixed_codes_that_never_carry_page_data() {
        let all = [
            AutofillFillOutcome::Filled,
            AutofillFillOutcome::StaleTarget,
            AutofillFillOutcome::PartitionMismatch,
            AutofillFillOutcome::EpochMismatch,
            AutofillFillOutcome::OriginMismatch,
            AutofillFillOutcome::RejectedField,
            AutofillFillOutcome::ScriptError,
            AutofillFillOutcome::Timeout,
            AutofillFillOutcome::Unavailable,
        ];
        for outcome in all {
            let reason = fill_reason(outcome);
            assert!(!reason.is_empty());
            assert!(
                reason.chars().all(|c| c.is_ascii_alphabetic()),
                "{reason} must be a bare code"
            );
            assert_eq!(reason, format!("{outcome:?}"));
        }
    }
}
