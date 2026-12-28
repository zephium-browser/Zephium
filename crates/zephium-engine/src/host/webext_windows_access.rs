//! Runtime authority belongs to the install that owns the management view.
//! No call here waits for script execution, a dialog or a native grant.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zephium_core::ports::engine::WebExtensionAccessRequest;

static NEXT: AtomicU64 = AtomicU64::new(1);

pub(super) struct Question {
    id: u64,
    ticket: String,
    access: Access,
    deadline: Instant,
}

impl Install {
    fn respond(&self, ticket: &str, result: Value) {
        let response =
            windows::core::HSTRING::from(json!({"ticket":ticket, "result":result}).to_string());
        // This is the hidden per-install controller, never a browsing view.
        unsafe {
            let _ = self.bridge.view.webview().PostWebMessageAsJson(&response);
        }
    }
}

impl WindowsExtensions {
    // WebView2 shares a switch for address and card autofill. A refusal by
    // either service wins, including across multiple password managers.
    pub(in crate::host) fn autofill(&self, profile: ProfileId) -> [bool; 2] {
        let mut on = [true; 2];
        for i in self
            .installs
            .values()
            .filter(|i| i.runtime.profile() == profile)
        {
            on[0] &= i.preferences[0] != Some(false);
            on[1] &= !i.preferences[1..].contains(&Some(false));
        }
        on
    }
}

impl super::super::EngineHost {
    fn refresh_autofill(&self, profile: ProfileId) -> bool {
        let [allowed, forms] = self.windows_extensions.autofill(profile);
        let password = allowed && !crate::platform::sign_in::keeps(profile);
        let mut ok = true;
        for (id, partition) in &self.partitions {
            if partition.profile() != profile || matches!(partition, Partition::Ephemeral(_)) {
                continue;
            }
            if let Some(view) = self.views.get(id) {
                ok &= apply(&view.view, password, forms);
            }
        }
        if let Some(spare) = self.spare.as_ref().filter(|s| {
            s.partition.profile() == profile && !matches!(s.partition, Partition::Ephemeral(_))
        }) {
            ok &= apply(&spare.view.view, password, forms);
        }
        ok
    }

    fn preference(&mut self, runtime: ExtensionRuntimeInstance, value: &Value) -> Value {
        let profile = runtime.profile();
        let key = (profile, runtime.install_id());
        let Some(i) = self
            .windows_extensions
            .installs
            .get_mut(&key)
            .filter(|i| i.granted.permissions.contains("privacy"))
        else {
            return json!(false);
        };
        let index = match value["setting"].as_str() {
            Some("passwordSavingEnabled") => 0,
            Some("autofillAddressEnabled") => 1,
            Some("autofillCreditCardEnabled") => 2,
            _ => return json!(false),
        };
        let old = i.preferences[index];
        i.preferences[index] = match value["action"].as_str() {
            Some("get") => {
                let control = if old.is_some() {
                    "controlled_by_this_extension"
                } else {
                    "controllable_by_this_extension"
                };
                return json!({"value":self.windows_extensions.autofill(profile)[index.min(1)],"levelOfControl":control});
            }
            Some("clear") => None,
            Some("set") if value["value"].is_boolean() => value["value"].as_bool(),
            _ => return json!(false),
        };
        if self.refresh_autofill(profile) {
            return json!(true);
        }
        if let Some(i) = self.windows_extensions.installs.get_mut(&key) {
            i.preferences[index] = old;
        }
        self.refresh_autofill(profile);
        json!(false)
    }

    pub(super) fn extension_access_message(
        &mut self,
        runtime: ExtensionRuntimeInstance,
        mut message: Value,
        gesture: bool,
    ) {
        let profile = runtime.profile();
        let key = (profile, runtime.install_id());
        let Some(ticket) = message["ticket"]
            .as_str()
            .filter(|t| t.len() == 36 && t.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-'))
            .map(str::to_owned)
        else {
            return;
        };
        let Some(i) = self
            .windows_extensions
            .installs
            .get_mut(&key)
            .filter(|i| i.runtime == runtime && i.bridge.alive.get())
        else {
            return;
        };
        let value = message["value"].take();
        let op = message["op"].as_str();
        match op {
            Some("cancel") => {
                if let Some(q) = i.pending.as_ref().filter(|q| q.ticket == ticket) {
                    let id = q.id;
                    self.answer_web_extension_access(profile, id, false);
                }
                return;
            }
            Some("read") => return i.respond(&ticket, json!(i.granted)),
            Some("privacy") => {
                let result = self.preference(runtime, &value);
                if let Some(i) = self.windows_extensions.installs.get(&key) {
                    i.respond(&ticket, result);
                }
                return;
            }
            _ => (),
        }
        let Ok(access) = serde_json::from_value::<Access>(value) else {
            return i.respond(&ticket, json!(false));
        };
        if op == Some("remove") {
            let removed = i.granted.revoke(&access);
            i.respond(&ticket, json!(removed));
            if removed && access.permissions.contains("privacy") {
                i.preferences = [None; 3];
                self.refresh_autofill(profile);
            }
            return;
        }
        let admitted = match op {
            Some("ask") => gesture,
            Some("toolbar") => {
                let mut a = i.action.borrow_mut();
                a.access_click.take().is_some_and(|(tab, when)| {
                    when.elapsed() < Duration::from_secs(5)
                        && a.binding.is_some_and(|(current, _)| current == tab)
                        && self
                            .extension_browser_surfaces
                            .get(&profile)
                            .is_some_and(|s| s.windows().iter().any(|w| w.active() == Some(tab)))
                })
            }
            _ => false,
        };
        if !admitted || i.pending.is_some() || !i.optional.admits(&access) {
            return i.respond(&ticket, json!(false));
        }
        let beyond = access.beyond_reach();
        if !beyond.is_empty() {
            return i.respond(&ticket, json!({"unavailable": beyond}));
        }
        let access = i.granted.missing(&access);
        if access.empty() {
            return i.respond(&ticket, json!(true));
        }
        let permissions = access.permissions.iter().cloned().collect::<Vec<_>>();
        let patterns = access.origins.iter().cloned().collect::<Vec<_>>();
        let request = NEXT.fetch_add(1, Ordering::Relaxed);
        i.pending = Some(Question {
            id: request,
            ticket,
            access,
            deadline: Instant::now() + Duration::from_secs(25),
        });
        if let Some(p) = self
            .windows_extensions
            .popup
            .as_ref()
            .filter(|p| p.runtime == runtime)
        {
            p.window.pause();
        }
        self.sink
            .emit(EngineEvent::WebExtensionAccessRequested(Box::new(
                WebExtensionAccessRequest {
                    profile,
                    request,
                    extension_id: i.id.clone(),
                    warnings: zephium_webext::permissions::access_warnings(&permissions, &patterns),
                    permissions,
                    patterns,
                },
            )));
    }

    pub(super) fn cancel_question(&mut self, profile: ProfileId, install: ExtensionInstallId) {
        if let Some(i) = self
            .windows_extensions
            .installs
            .get_mut(&(profile, install))
            && let Some(q) = i.pending.take()
        {
            i.respond(&q.ticket, json!(false));
        }
    }

    pub(super) fn cancel_access(&mut self, profile: ProfileId, install: ExtensionInstallId) {
        self.cancel_question(profile, install);
        if let Some(i) = self
            .windows_extensions
            .installs
            .get_mut(&(profile, install))
        {
            if i.preferences == [None; 3] {
                return;
            }
            i.preferences = [None; 3];
            self.refresh_autofill(profile);
        }
    }

    pub(crate) fn answer_web_extension_access(
        &mut self,
        profile: ProfileId,
        request: u64,
        allow: bool,
    ) {
        let Some(i) = self.windows_extensions.installs.values_mut().find(|i| {
            i.runtime.profile() == profile && i.pending.as_ref().is_some_and(|q| q.id == request)
        }) else {
            return;
        };
        let Some(q) = i.pending.take() else { return };
        let allowed =
            allow && Instant::now() < q.deadline && i.bridge.alive.get() && i.granted.add(q.access);
        i.respond(&q.ticket, json!(allowed));
        if let Some(p) = self
            .windows_extensions
            .popup
            .as_ref()
            .filter(|p| p.runtime == i.runtime && p.window.paused())
        {
            if p.window.resume() {
                let _ = p.view.view.focus();
            } else {
                self.close_windows_extension_popup();
            }
        }
    }
}

fn apply(view: &wry::WebView, password: bool, forms: bool) -> bool {
    // Only regular controllers belonging to this profile reach here.
    unsafe {
        view.webview()
            .Settings()
            .and_then(|s| s.cast::<ICoreWebView2Settings4>())
            .and_then(|s| {
                s.SetIsPasswordAutosaveEnabled(password)?;
                s.SetIsGeneralAutofillEnabled(forms)
            })
            .is_ok()
    }
}
