//! Only the authenticated manager can request a background tab. Never accept
//! a Shell item id from script or infer ownership from a URL or an event.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zephium_core::extensions::{
    ExtensionBrowserRequest, ExtensionBrowserRequestAction as ActionKind,
    ExtensionBrowserRequestId as RequestId, ExtensionBrowserRequestResult as ResultKind,
    ExtensionBrowserRequestSettlement as Settlement,
};

#[derive(Default)]
pub(super) struct Broker {
    pub(super) enabled: bool,
    pending: HashMap<RequestId, (u32, Instant, ActionKind)>,
    owned: HashMap<u64, ItemId>,
}

impl Broker {
    fn admit(&mut self, profile: ProfileId, value: &Value) -> Option<ExtensionBrowserRequest> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.pending
            .retain(|_, (_, at, _)| at.elapsed() < Duration::from_secs(20));
        if !self.enabled || self.pending.len() >= 8 {
            return None;
        }
        let seq = u32::try_from(value["seq"].as_u64()?).ok()?;
        let url = || {
            value["url"]
                .as_str()
                .filter(|s| zephium_core::navigation::is_allowed_str(s))
                .map(std::sync::Arc::<str>::from)
        };
        let owned = || self.owned.get(&value["owner"].as_u64()?).copied();
        let action = match value["op"].as_str()? {
            "create" if self.owned.len() + self.pending.len() < 64 => ActionKind::CreateTab {
                window: None,
                url: Some(url()?),
                active: false,
            },
            "navigate" => ActionKind::LoadTabUrl {
                tab: owned()?,
                url: url()?,
            },
            "close" => ActionKind::CloseTab { tab: owned()? },
            _ => return None,
        };
        let id = RequestId::new(NEXT.fetch_add(1, Ordering::Relaxed))?;
        let request = ExtensionBrowserRequest::new(profile, id, action.clone()).ok()?;
        self.pending.insert(id, (seq, Instant::now(), action));
        Some(request)
    }
}

fn reply(install: &Install, seq: u32, result: Value) {
    let _ = install
        .bridge
        .view
        .evaluate_script(&format!("window.__zephiumTabReply?.({seq},{result})"));
}

impl super::super::EngineHost {
    pub(super) fn request_worker_tab(&mut self, runtime: ExtensionRuntimeInstance, value: Value) {
        let profile = runtime.profile();
        let Some(install) = self
            .windows_extensions
            .installs
            .get(&(profile, runtime.install_id()))
            .filter(|i| i.runtime == runtime && i.bridge.alive.get())
        else {
            return;
        };
        let Some(seq) = value["seq"].as_u64().and_then(|n| u32::try_from(n).ok()) else {
            return;
        };
        if !self.windows_view_admission_blocked(profile)
            && !self.erasure_tombstones.contains(&profile)
        {
            let request = install.action.borrow_mut().tabs.admit(profile, &value);
            if let Some(request) = request {
                self.sink
                    .emit(EngineEvent::ExtensionBrowserRequested { request });
                return;
            }
        }
        reply(install, seq, Value::Null);
    }

    pub(crate) fn settle_worker_tab(
        &mut self,
        profile: ProfileId,
        request: RequestId,
        settlement: Settlement,
    ) {
        for install in self.windows_extensions.installs.values() {
            if install.runtime.profile() != profile || !install.bridge.alive.get() {
                continue;
            }
            let pending = install.action.borrow_mut().tabs.pending.remove(&request);
            let Some((seq, _, action)) = pending else {
                continue;
            };
            let result = match (action, settlement) {
                (
                    ActionKind::CreateTab { .. },
                    Settlement::Applied(ResultKind::CreatedTab(tab)),
                ) => {
                    let view = self.views.get(&tab).filter(|_| {
                        self.partitions
                            .get(&tab)
                            .is_some_and(|p| p.profile() == profile)
                    });
                    let window = view.and_then(|view| extension_window(view).ok());
                    // Chromium can expose a debugger target before registering
                    // the controller in tabs.query. Only return its opaque id.
                    let target = view
                        .and_then(|view| {
                            native::cdp(&view.webview(), "Target.getTargetInfo", json!({})).ok()
                        })
                        .and_then(|info| {
                            info.pointer("/targetInfo/targetId")?
                                .as_str()
                                .map(str::to_owned)
                        });
                    install
                        .action
                        .borrow_mut()
                        .tabs
                        .owned
                        .insert(request.get(), tab);
                    json!({
                        "windowId": window,
                        "target": target,
                        "owner": request.get(),
                        "adoptedSpare": view.is_some_and(|view| view.from_warm_spare),
                    })
                }
                (ActionKind::CloseTab { tab }, Settlement::Applied(ResultKind::Complete)) => {
                    install
                        .action
                        .borrow_mut()
                        .tabs
                        .owned
                        .retain(|_, item| *item != tab);
                    json!({"ok":true})
                }
                (ActionKind::LoadTabUrl { .. }, Settlement::Applied(ResultKind::Complete)) => {
                    json!({"ok":true})
                }
                _ => json!({"error":"Shell rejected worker tab request"}),
            };
            reply(install, seq, result);
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worker_requests_require_permission_safe_urls_and_local_ownership() {
        let mut broker = Broker::default();
        let profile = ProfileId::generate();
        let mut request = json!({"seq":1,"op":"create","url":"https://example.com/"});
        assert!(broker.admit(profile, &request).is_none());
        broker.enabled = true;
        assert!(matches!(
            broker.admit(profile, &request).unwrap().action(),
            ActionKind::CreateTab { active: false, .. }
        ));
        for url in [
            "file:///tmp/x",
            "javascript:void(0)",
            "https://user:pass@example.com/",
            "chrome-extension://invalid/",
        ] {
            request["url"] = json!(url);
            assert!(broker.admit(profile, &request).is_none());
        }
        assert!(broker
            .admit(profile, &json!({"seq":2,"op":"close","owner":1}))
            .is_none());
    }
}
