//! Host-side Autofill & Save Manager bridge for WebView2 content views.
//!
//! Preserves `SetIsWebMessageEnabled(false)` and `SetAreHostObjectsAllowed(false)`
//! on raw content views: a main-frame document-start script captures focus/submit
//! events in a closed IIFE behind an unpredictable per-view key, and the Rust host
//! drains bounded events only for visible, non-private foreground tabs while
//! binding every event and fill action to WebView2's committed URL, exact
//! `storage_profile`, and `NavigationEpoch`.

use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use zeroize::Zeroizing;

use zephium_core::geometry::Rect;
use zephium_core::ids::{ItemId, ProfileId};
use zephium_core::ports::engine::Partition;

use super::EngineHost;

#[cfg(target_os = "windows")]
const AUTOFILL_SCRIPT_TEMPLATE: &str = include_str!("autofill_script.js");

#[cfg(target_os = "windows")]
const FAST_POLL_INTERVAL: Duration = Duration::from_millis(120);
#[cfg(target_os = "windows")]
const BACKGROUND_POLL_INTERVAL: Duration = Duration::from_millis(1000);

/// Input element bounding box in logical chrome window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutofillFieldRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One reusable general form entry emitted by the page script on submit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedFormEntry {
    pub field_key: String,
    pub value: String,
    pub input_type: String,
    pub autocomplete: String,
}

/// Typed, host-verified signal emitted from a non-private content tab.
#[derive(Clone, Debug)]
pub enum AutofillPageSignal {
    Focus {
        field_id: String,
        category: String,
        field_key: String,
        rect: AutofillFieldRect,
        query: String,
    },
    Blur,
    LoginSubmit {
        username: String,
        password: Zeroizing<String>,
    },
    /// Payment card candidate. CVV/CVC is NEVER captured or transmitted.
    CardSubmit {
        cardholder_name: String,
        pan: Zeroizing<String>,
        exp_month: u8,
        exp_year: u16,
    },
    FormSubmit {
        entries: Vec<ObservedFormEntry>,
    },
    NavigatedAway,
}

/// Envelope delivered to the desktop autofill controller with authoritative
/// Rust-verified tab, Space `storage_profile`, committed URL, and epoch.
#[derive(Clone, Debug)]
pub struct AutofillObservedEvent {
    pub tab_id: ItemId,
    pub storage_profile: ProfileId,
    pub committed_url: String,
    pub epoch: u64,
    pub signal: AutofillPageSignal,
}

/// Decrypted fill command submitted by the desktop controller strictly after
/// explicit user selection from the privileged suggestion dropdown.
pub enum AutofillFillPayload {
    Password {
        field_id: Option<String>,
        username: String,
        password: Zeroizing<String>,
    },
    /// Payment card fill (name + PAN + expiry; NEVER CVV).
    Payment {
        field_id: Option<String>,
        cardholder_name: String,
        pan: Zeroizing<String>,
        exp_month: u8,
        exp_year: u16,
    },
    Form {
        field_id: Option<String>,
        value: String,
    },
}

/// Verified target + payload for one explicit user-triggered autofill action.
pub struct AutofillFillRequest {
    pub tab_id: ItemId,
    pub expected_storage_profile: ProfileId,
    pub expected_origin: String,
    pub expected_epoch: u64,
    pub payload: AutofillFillPayload,
}

pub type AutofillObserver = Arc<dyn Fn(AutofillObservedEvent) + Send + Sync>;

fn observer_slot() -> &'static RwLock<Option<AutofillObserver>> {
    static OBSERVER: OnceLock<RwLock<Option<AutofillObserver>>> = OnceLock::new();
    OBSERVER.get_or_init(|| RwLock::new(None))
}

pub(crate) fn set_observer(observer: AutofillObserver) {
    *observer_slot()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(observer);
}

fn emit_observed(event: AutofillObservedEvent) {
    let observer = observer_slot()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if let Some(callback) = observer {
        callback(event);
    }
}

/// Typed settlement of one explicit autofill action. Never carries page data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutofillFillOutcome {
    /// The page script wrote at least one field.
    Filled,
    /// The tracked field is gone, hidden or no longer connected.
    StaleTarget,
    /// The tab's storage partition differs from the one the request names.
    PartitionMismatch,
    /// The tab navigated since the suggestion was shown.
    EpochMismatch,
    /// The committed origin differs from the one the request names.
    OriginMismatch,
    /// The page script refused the field (CVV, password-as-form, read-only…).
    RejectedField,
    /// The script could not run or returned something unrecognised.
    ScriptError,
    /// The native view never answered within the bounded wait.
    Timeout,
    /// No native host was available to run the request.
    Unavailable,
}

/// Maps the page script's JSON-encoded return value to an outcome.
pub(crate) fn parse_fill_result(raw: &str) -> AutofillFillOutcome {
    match serde_json::from_str::<String>(raw).as_deref() {
        Ok("filled") => AutofillFillOutcome::Filled,
        Ok("stale_target") => AutofillFillOutcome::StaleTarget,
        Ok("rejected_field") => AutofillFillOutcome::RejectedField,
        _ => AutofillFillOutcome::ScriptError,
    }
}

/// The exact `ExecuteScript` expression for one fill: the page script's
/// `fill()` called with the JSON payload. It evaluates to the JSON-encoded
/// string outcome that `parse_fill_result` reads.
#[cfg(target_os = "windows")]
pub(super) fn fill_script(nonce: &str, payload: &AutofillFillPayload) -> Zeroizing<String> {
    let payload_json = match payload {
        AutofillFillPayload::Password {
            field_id,
            username,
            password,
        } => serde_json::json!({
            "kind": "password",
            "fieldId": field_id,
            "username": username,
            "password": password.as_str(),
        }),
        AutofillFillPayload::Payment {
            field_id,
            cardholder_name,
            pan,
            exp_month,
            exp_year,
        } => serde_json::json!({
            "kind": "payment",
            "fieldId": field_id,
            "cardholderName": cardholder_name,
            "pan": pan.as_str(),
            "expMonth": exp_month,
            "expYear": exp_year,
        }),
        AutofillFillPayload::Form { field_id, value } => serde_json::json!({
            "kind": "form",
            "fieldId": field_id,
            "value": value,
        }),
    };
    let payload_text = Zeroizing::new(payload_json.to_string());
    Zeroizing::new(format!(
        "globalThis[{nonce:?}]?.fill({})",
        payload_text.as_str()
    ))
}

/// Where the page's CSS pixels land in chrome coordinates.
#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
struct Viewport {
    origin: (f64, f64),
    zoom: f64,
}

/// One-shot completion handle for a fill request.
pub type AutofillFillDone = Box<dyn FnOnce(AutofillFillOutcome) + Send>;

/// Holds a fill's completion until it is answered. Answering is exactly once:
/// whoever takes it first wins, and if every holder is dropped unanswered
/// (a task discarded at shutdown, a callback WebView2 never runs) the caller
/// still hears `Unavailable` instead of waiting for its timeout.
#[cfg(any(target_os = "windows", test))]
pub(crate) struct FillCell(std::sync::Mutex<Option<AutofillFillDone>>);

#[cfg(any(target_os = "windows", test))]
pub(crate) type FillSlot = Arc<FillCell>;

#[cfg(any(target_os = "windows", test))]
impl FillCell {
    fn new(done: AutofillFillDone) -> FillSlot {
        Arc::new(Self(std::sync::Mutex::new(Some(done))))
    }

    fn take(&self) -> Option<AutofillFillDone> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
}

#[cfg(any(target_os = "windows", test))]
impl Drop for FillCell {
    fn drop(&mut self) {
        let done = self
            .0
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(done) = done {
            done(AutofillFillOutcome::Unavailable);
        }
    }
}

/// Carries a fill from any thread to the engine host thread.
///
/// The host lives in a thread-local on the native UI thread, so a fill must
/// be posted there through the main-thread dispatcher (`run`) and only then
/// admitted to the host (`admit`, which hands the slot to
/// `perform_autofill_fill`). Calling the host directly from a worker thread
/// finds no host and fails every fill. A refusal at either step answers
/// `Unavailable`; `done` runs exactly once on every path.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn route_fill<A>(
    run: impl FnOnce(Box<dyn FnOnce() + Send>) -> bool,
    admit: A,
    done: AutofillFillDone,
) where
    A: FnOnce(FillSlot) -> bool + Send + 'static,
{
    let slot = FillCell::new(done);
    let queued_slot = slot.clone();
    let queued = run(Box::new(move || {
        if !admit(queued_slot.clone()) {
            complete_fill(&queued_slot, AutofillFillOutcome::Unavailable);
        }
    }));
    if !queued {
        complete_fill(&slot, AutofillFillOutcome::Unavailable);
    }
}

#[cfg(any(target_os = "windows", test))]
fn complete_fill(slot: &FillSlot, outcome: AutofillFillOutcome) {
    if let Some(done) = slot.take() {
        done(outcome);
    }
}

#[derive(Default)]
pub(super) struct AutofillSlot {
    #[cfg(target_os = "windows")]
    nonce: Option<String>,
    #[cfg(target_os = "windows")]
    viewport_origin: (f64, f64),
    #[cfg(target_os = "windows")]
    poll: Option<crate::platform::imp::ContentPolicyTimeout>,
    #[cfg(target_os = "windows")]
    in_flight: bool,
    #[cfg(target_os = "windows")]
    last_epoch: Option<u64>,
}

#[cfg(target_os = "windows")]
impl AutofillSlot {
    pub(super) fn new_enabled() -> (Self, String) {
        let nonce = generate_nonce();
        let script = AUTOFILL_SCRIPT_TEMPLATE.replace("__ZEPHIUM_AF_KEY__", &nonce);
        (
            Self {
                nonce: Some(nonce),
                viewport_origin: (0.0, 0.0),
                poll: None,
                in_flight: false,
                last_epoch: None,
            },
            script,
        )
    }
}

#[cfg(all(test, target_os = "windows"))]
impl AutofillSlot {
    /// The page-script key, for native probes that drive the real script.
    pub(super) fn probe_nonce(&self) -> &str {
        self.nonce.as_deref().unwrap_or_default()
    }
}

#[cfg(target_os = "windows")]
fn generate_nonce() -> String {
    let raw = windows_core::GUID::new()
        .map(|g| g.to_u128())
        .unwrap_or_else(|_| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1);
            now ^ (u128::from(std::process::id()) << 64)
        });
    format!("__zephium_af_{raw:032x}__")
}

#[cfg(target_os = "windows")]
fn view_window_foreground(view: &wry::WebView) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, GA_ROOT};
    use wry::WebViewExtWindows;
    let mut parent = HWND::default();
    // SAFETY: reads the live controller's parent HWND and foreground root window.
    unsafe {
        view.controller().ParentWindow(&mut parent).is_ok()
            && GetAncestor(parent, GA_ROOT) == GetForegroundWindow()
    }
}

#[cfg(target_os = "windows")]
fn parse_raw_signals(
    json_result: &str,
    viewport_origin: (f64, f64),
    zoom: f64,
) -> Vec<AutofillPageSignal> {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    // WebView2's evaluate_script_with_callback returns a JSON-encoded string
    // (because `drain()` returns a JS string). Unwrap once if string-encoded.
    let inner: String = match serde_json::from_str::<String>(json_result) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(&inner)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items.into_iter().take(16) {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(kind) = obj.get("kind").and_then(serde_json::Value::as_str) else {
            continue;
        };
        match kind {
            "blur" => out.push(AutofillPageSignal::Blur),
            "focus" => {
                let Some(field_id) = obj.get("fieldId").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let Some(category) = obj.get("category").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let Some(field_key) = obj.get("fieldKey").and_then(serde_json::Value::as_str)
                else {
                    continue;
                };
                let Some(rect) = obj.get("rect").and_then(serde_json::Value::as_object) else {
                    continue;
                };
                let x = rect
                    .get("x")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                let y = rect
                    .get("y")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                let width = rect
                    .get("width")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                let height = rect
                    .get("height")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                if ![x, y, width, height].iter().all(|v| v.is_finite())
                    || width < 2.0
                    || height < 2.0
                {
                    continue;
                }
                let query = obj
                    .get("query")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .chars()
                    .take(64)
                    .collect();
                out.push(AutofillPageSignal::Focus {
                    field_id: field_id.chars().take(32).collect(),
                    category: category.to_owned(),
                    field_key: field_key.chars().take(64).collect(),
                    rect: AutofillFieldRect {
                        x: viewport_origin.0 + x * zoom,
                        y: viewport_origin.1 + y * zoom,
                        width: width * zoom,
                        height: height * zoom,
                    },
                    query,
                });
            }
            "login_submit" => {
                let username = obj
                    .get("username")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let Some(password) = obj.get("password").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                if !password.is_empty()
                    && password.len() <= zephium_core::autofill::MAX_PASSWORD_BYTES
                {
                    out.push(AutofillPageSignal::LoginSubmit {
                        username,
                        password: Zeroizing::new(password.to_owned()),
                    });
                }
            }
            "card_submit" => {
                let cardholder_name = obj
                    .get("cardholderName")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let Some(pan) = obj.get("pan").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let exp_month = obj
                    .get("expMonth")
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|v| u8::try_from(v).ok())
                    .unwrap_or(0);
                let exp_year = obj
                    .get("expYear")
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|v| u16::try_from(v).ok())
                    .unwrap_or(0);
                if (1..=12).contains(&exp_month) && (2000..=2100).contains(&exp_year) {
                    out.push(AutofillPageSignal::CardSubmit {
                        cardholder_name,
                        pan: Zeroizing::new(pan.to_owned()),
                        exp_month,
                        exp_year,
                    });
                }
            }
            "form_submit" => {
                let Some(entries_arr) = obj.get("entries").and_then(serde_json::Value::as_array)
                else {
                    continue;
                };
                let mut entries = Vec::new();
                for entry in entries_arr.iter().take(16) {
                    let Some(eo) = entry.as_object() else {
                        continue;
                    };
                    let Some(field_key) = eo.get("fieldKey").and_then(serde_json::Value::as_str)
                    else {
                        continue;
                    };
                    let Some(value) = eo.get("value").and_then(serde_json::Value::as_str) else {
                        continue;
                    };
                    let input_type = eo
                        .get("inputType")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("text");
                    let autocomplete = eo
                        .get("autocomplete")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    entries.push(ObservedFormEntry {
                        field_key: field_key.to_owned(),
                        value: value.to_owned(),
                        input_type: input_type.to_owned(),
                        autocomplete: autocomplete.to_owned(),
                    });
                }
                if !entries.is_empty() {
                    out.push(AutofillPageSignal::FormSubmit { entries });
                }
            }
            _ => {}
        }
    }
    out
}

impl EngineHost {
    /// Updates the logical chrome-window origin of `id`'s pane and starts or
    /// pauses its autofill poll according to visibility and privacy partition.
    #[cfg(target_os = "windows")]
    pub(super) fn sync_autofill_for_visible_tab(&mut self, id: ItemId, region: Rect) {
        let is_private = self
            .partitions
            .get(&id)
            .is_none_or(|p| matches!(p, Partition::Ephemeral(_)));
        if is_private {
            return;
        }
        let Some(view) = self.views.get_mut(&id) else {
            return;
        };
        if view.autofill.nonce.is_none() {
            return;
        }
        view.autofill.viewport_origin = (region.x, region.y);
        if view.autofill.poll.is_none() && !self.hidden.contains(&id) {
            self.schedule_autofill_poll(id);
        }
    }

    #[cfg(target_os = "windows")]
    pub(super) fn pause_autofill_poll(&mut self, id: ItemId) {
        if let Some(view) = self.views.get_mut(&id) {
            view.autofill.poll = None;
        }
    }

    #[cfg(target_os = "windows")]
    fn schedule_autofill_poll(&mut self, id: ItemId) {
        if self.hidden.contains(&id) {
            self.pause_autofill_poll(id);
            return;
        }
        let Some(view) = self.views.get_mut(&id) else {
            return;
        };
        if view.autofill.nonce.is_none() {
            return;
        }
        let interval = if view_window_foreground(&view.view) {
            FAST_POLL_INTERVAL
        } else {
            BACKGROUND_POLL_INTERVAL
        };
        view.autofill.poll = crate::platform::imp::schedule_browser_timeout(interval, move || {
            let _ = super::try_with(move |host| host.poll_autofill(id));
        });
    }

    #[cfg(target_os = "windows")]
    fn poll_autofill(&mut self, id: ItemId) {
        if self.hidden.contains(&id) {
            self.pause_autofill_poll(id);
            return;
        }
        let Some(partition) = self.partitions.get(&id).copied() else {
            return;
        };
        if matches!(partition, Partition::Ephemeral(_)) {
            return;
        }
        let storage_profile = partition.profile();
        let Some(view) = self.views.get_mut(&id) else {
            return;
        };
        view.autofill.poll = None;
        if view.autofill.in_flight {
            self.schedule_autofill_poll(id);
            return;
        }
        let Some(nonce) = view.autofill.nonce.clone() else {
            return;
        };
        let Some((committed_epoch, committed_url)) = view.navigation.committed_snapshot() else {
            self.schedule_autofill_poll(id);
            return;
        };
        let epoch_num = committed_epoch.raw();
        if view
            .autofill
            .last_epoch
            .is_some_and(|prev| prev != epoch_num)
        {
            emit_observed(AutofillObservedEvent {
                tab_id: id,
                storage_profile,
                committed_url: committed_url.clone(),
                epoch: epoch_num,
                signal: AutofillPageSignal::NavigatedAway,
            });
        }
        view.autofill.last_epoch = Some(epoch_num);
        view.autofill.in_flight = true;

        let script = format!("globalThis[{nonce:?}]?.drain() ?? \"[]\"");
        let viewport = Viewport {
            origin: view.autofill.viewport_origin,
            zoom: view.applied_zoom.get(),
        };
        let eval_result = view
            .view
            .evaluate_script_with_callback(&script, move |raw| {
                let committed_url = committed_url.clone();
                let _ = super::try_with(move |host| {
                    host.handle_autofill_drain(
                        id,
                        storage_profile,
                        committed_url,
                        epoch_num,
                        viewport,
                        &raw,
                    );
                });
            });
        if eval_result.is_err() {
            if let Some(view) = self.views.get_mut(&id) {
                view.autofill.in_flight = false;
            }
            self.schedule_autofill_poll(id);
        }
    }

    #[cfg(target_os = "windows")]
    fn handle_autofill_drain(
        &mut self,
        id: ItemId,
        storage_profile: ProfileId,
        committed_url: String,
        epoch_num: u64,
        viewport: Viewport,
        raw_result: &str,
    ) {
        let still_matches = self.views.get_mut(&id).is_some_and(|view| {
            view.autofill.in_flight = false;
            view.navigation
                .committed_snapshot()
                .is_some_and(|(ep, url)| ep.raw() == epoch_num && url == committed_url)
        });
        if still_matches {
            for signal in parse_raw_signals(raw_result, viewport.origin, viewport.zoom) {
                emit_observed(AutofillObservedEvent {
                    tab_id: id,
                    storage_profile,
                    committed_url: committed_url.clone(),
                    epoch: epoch_num,
                    signal,
                });
            }
        }
        self.schedule_autofill_poll(id);
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn perform_autofill_fill(&mut self, request: AutofillFillRequest, done: FillSlot) {
        let fail = |outcome| complete_fill(&done, outcome);
        let Some(partition) = self.partitions.get(&request.tab_id).copied() else {
            return fail(AutofillFillOutcome::StaleTarget);
        };
        if matches!(partition, Partition::Ephemeral(_))
            || partition.profile() != request.expected_storage_profile
        {
            return fail(AutofillFillOutcome::PartitionMismatch);
        }
        if self.hidden.contains(&request.tab_id) {
            return fail(AutofillFillOutcome::StaleTarget);
        }
        let Some(view) = self.views.get(&request.tab_id) else {
            return fail(AutofillFillOutcome::StaleTarget);
        };
        let Some(nonce) = view.autofill.nonce.as_deref() else {
            return fail(AutofillFillOutcome::Unavailable);
        };
        let Some((committed_epoch, committed_url)) = view.navigation.committed_snapshot() else {
            return fail(AutofillFillOutcome::StaleTarget);
        };
        if committed_epoch.raw() != request.expected_epoch {
            return fail(AutofillFillOutcome::EpochMismatch);
        }
        let Ok(actual_origin) = zephium_core::autofill::NormalizedOrigin::from_url(&committed_url)
        else {
            return fail(AutofillFillOutcome::OriginMismatch);
        };
        if actual_origin.as_str() != request.expected_origin {
            return fail(AutofillFillOutcome::OriginMismatch);
        }
        let script = fill_script(nonce, &request.payload);
        let tab_id = request.tab_id;
        let callback_done = done.clone();
        let started = view
            .view
            .evaluate_script_with_callback(script.as_str(), move |raw| {
                let outcome = parse_fill_result(&raw);
                let inner = callback_done.clone();
                let queued = super::try_with(move |host| {
                    if outcome == AutofillFillOutcome::Filled {
                        // Hand the keyboard back to the page that was filled.
                        let _ = host.focus_page(tab_id);
                    }
                    complete_fill(&inner, outcome);
                });
                if !queued {
                    complete_fill(&callback_done, outcome);
                }
            });
        if started.is_err() {
            fail(AutofillFillOutcome::ScriptError);
        }
    }
}

#[cfg(test)]
mod fill_outcome_tests {
    use super::*;

    #[test]
    fn page_script_results_map_to_typed_outcomes() {
        assert_eq!(parse_fill_result("\"filled\""), AutofillFillOutcome::Filled);
        assert_eq!(
            parse_fill_result("\"stale_target\""),
            AutofillFillOutcome::StaleTarget
        );
        assert_eq!(
            parse_fill_result("\"rejected_field\""),
            AutofillFillOutcome::RejectedField
        );
        // A bare boolean (the old contract), null, or garbage is never success.
        for raw in ["true", "null", "", "\"ok\"", "{}"] {
            assert_eq!(
                parse_fill_result(raw),
                AutofillFillOutcome::ScriptError,
                "{raw}"
            );
        }
    }

    type Task = Box<dyn FnOnce() + Send>;

    fn recorder() -> (
        AutofillFillDone,
        std::sync::mpsc::Receiver<AutofillFillOutcome>,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        (
            Box::new(move |outcome| {
                let _ = tx.send(outcome);
            }),
            rx,
        )
    }

    fn answers(rx: &std::sync::mpsc::Receiver<AutofillFillOutcome>) -> Vec<AutofillFillOutcome> {
        rx.try_iter().collect()
    }

    #[test]
    fn a_dispatcher_that_refuses_the_task_answers_unavailable_exactly_once() {
        let (done, rx) = recorder();
        let admitted = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = admitted.clone();
        route_fill(
            |_task: Task| false,
            move |_slot| {
                seen.store(true, std::sync::atomic::Ordering::SeqCst);
                true
            },
            done,
        );
        assert_eq!(answers(&rx), [AutofillFillOutcome::Unavailable]);
        assert!(!admitted.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn a_host_that_refuses_admission_answers_unavailable_exactly_once() {
        let (done, rx) = recorder();
        route_fill(
            |task: Task| {
                task();
                true
            },
            |_slot| false,
            done,
        );
        assert_eq!(answers(&rx), [AutofillFillOutcome::Unavailable]);
    }

    #[test]
    fn a_dispatched_task_reaches_the_host_step_and_its_outcome_wins() {
        let (done, rx) = recorder();
        route_fill(
            |task: Task| {
                task();
                true
            },
            // Stands in for `try_with(|host| host.perform_autofill_fill(..))`:
            // the host answers through the slot it was handed.
            |slot| {
                complete_fill(&slot, AutofillFillOutcome::Filled);
                true
            },
            done,
        );
        assert_eq!(answers(&rx), [AutofillFillOutcome::Filled]);
    }

    #[test]
    fn a_task_dropped_unrun_still_answers_instead_of_hanging() {
        let (done, rx) = recorder();
        // A dispatcher that accepts and then discards the task, as a closing
        // event loop does.
        route_fill(
            |task: Task| {
                drop(task);
                true
            },
            |_slot| true,
            done,
        );
        assert_eq!(answers(&rx), [AutofillFillOutcome::Unavailable]);
    }

    #[test]
    fn a_held_slot_that_is_never_answered_reports_unavailable_on_drop() {
        let (done, rx) = recorder();
        let kept = Arc::new(std::sync::Mutex::new(None::<FillSlot>));
        let keep = kept.clone();
        route_fill(
            |task: Task| {
                task();
                true
            },
            move |slot| {
                // An `ExecuteScript` callback that has not run yet.
                *keep.lock().unwrap() = Some(slot);
                true
            },
            done,
        );
        assert!(
            answers(&rx).is_empty(),
            "no answer while the page is working"
        );
        kept.lock().unwrap().take();
        assert_eq!(answers(&rx), [AutofillFillOutcome::Unavailable]);
    }

    #[test]
    fn a_fill_from_a_worker_thread_crosses_to_the_host_thread_and_back() {
        // A dedicated "UI" thread owns the host, like the native event loop.
        let (post, inbox) = std::sync::mpsc::channel::<Task>();
        let ui = std::thread::spawn(move || {
            let ui_thread = std::thread::current().id();
            for task in inbox {
                task();
            }
            ui_thread
        });
        let host_thread = Arc::new(std::sync::Mutex::new(None));
        let record = host_thread.clone();
        // The caller is a worker, like `spawn_blocking` in the desktop command.
        let worker = std::thread::spawn(move || {
            let (done, rx) = recorder();
            route_fill(
                move |task: Task| post.send(task).is_ok(),
                move |slot| {
                    *record.lock().unwrap() = Some(std::thread::current().id());
                    complete_fill(&slot, AutofillFillOutcome::Filled);
                    true
                },
                done,
            );
            let outcome = rx.recv_timeout(std::time::Duration::from_secs(5));
            (std::thread::current().id(), outcome)
        });
        let (worker_thread, outcome) = worker.join().unwrap();
        let ui_thread = ui.join().unwrap();
        assert_eq!(outcome, Ok(AutofillFillOutcome::Filled));
        let ran_on = host_thread.lock().unwrap().expect("host step ran");
        assert_eq!(ran_on, ui_thread);
        assert_ne!(ran_on, worker_thread);
    }
}
