//! Publish only the ordinary page in front. Native code owns permission
//! checks and the popup. A stale toolbar never addresses the next document.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use zephium_core::{extensions::*, ids::ProfileId, ports::engine::NativeDispatch};

static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(super) struct Actions {
    target: Option<(
        ItemId,
        NavigationPresentationId,
        ExtensionBrowserSurfaceGeneration,
    )>,
    state: Option<Arc<PageState>>,
    snapshot: Option<Arc<ExtensionActionSnapshot>>,
    pending: Option<ExtensionActionRequestId>,
}

impl MainThread {
    pub fn extension_profile(event: &EngineEvent) -> Option<ProfileId> {
        use EngineEvent::*;
        Some(match event {
            ExtensionBrowserRequested { request } => request.profile(),
            WebExtensionAccessRequested(r) => r.profile,
            WebExtensionAccessRemoved(r) => r.profile,
            WebExtensionDataRequested(r) => r.profile,
            ExtensionActionsInvalidated { profile }
            | WebExtensionSettled { profile, .. }
            | ExtensionActionSettled { profile, .. } => *profile,
            _ => return None,
        })
    }

    pub fn update_extensions(
        &mut self,
        card: Option<CardId>,
    ) -> Option<Arc<ExtensionActionSnapshot>> {
        if !self.core.active_for_extensions() || self.guest.is_some() {
            return None;
        }
        let page = card
            .filter(|&c| !self.core.anonymous(c))
            .and_then(|c| self.resident(c))
            .filter(|p| !p.state.failed && !p.state.gone && p.state.navigation.is_some());
        if let Some(p) = page {
            if self
                .extensions
                .target
                .is_some_and(|(item, _, _)| item == p.item)
                && self
                    .extensions
                    .state
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, &p.state))
            {
                return self.extensions.snapshot.clone();
            }
        } else if self.extensions.target.is_none() {
            return None;
        }
        let generation =
            ExtensionBrowserSurfaceGeneration::new(NEXT.fetch_add(1, Ordering::Relaxed))?;
        let profile = self.core.profile();
        let data = page.and_then(|p| {
            let url = url::Url::parse(&p.state.url).ok()?;
            let tab = ExtensionBrowserTab::from_snapshot(
                None,
                p.item,
                true,
                &zephium_core::item::sanitize_page_title(&p.state.title),
                Some(&url),
                p.state.loading,
                false,
            )
            .ok()?
            .with_audio(false, p.state.audible);
            let win = ExtensionBrowserWindow::new(p.stage, false, Some(p.item), vec![tab]).ok()?;
            Some((
                win,
                p.state.clone(),
                (p.item, p.state.navigation?, generation),
            ))
        });
        let mut actions = Actions::default();
        let (focus, windows) = if let Some((win, state, target)) = data {
            actions.target = Some(target);
            actions.state = Some(state);
            (Some(win.id()), vec![win])
        } else {
            (None, Vec::new())
        };
        let surface = ExtensionBrowserSurface::new(profile, generation, focus, windows).ok()?;
        self.extensions = actions;
        if self.engine.set_extension_browser_surface(surface) == NativeDispatch::Scheduled
            && let Some((item, _, _)) = self.extensions.target
        {
            let _ = self
                .engine
                .request_extension_actions(profile, item, generation);
        }
        None
    }

    fn current_extension_tab(&self, tab: ItemId) -> Option<CardId> {
        let (item, nav, _) = self.extensions.target?;
        let id = self.page_of(tab)?;
        let p = self.resident(id)?;
        (self.core.active_for_extensions()
            && self.guest.is_none()
            && tab == item
            && !self.core.anonymous(id)
            && p.state.navigation == Some(nav)
            && p.shown
            && !self.covered
            && !p.state.failed
            && !p.state.gone)
            .then_some(id)
    }

    pub fn invoke_extension(
        &mut self,
        snapshot: &ExtensionActionSnapshot,
        action: &ExtensionActionState,
        bounds: Rect,
    ) -> bool {
        let Some(request) = ExtensionActionRequestId::new(NEXT.fetch_add(1, Ordering::Relaxed))
        else {
            return false;
        };
        let Ok(anchor) = ExtensionPopupAnchor::new(bounds) else {
            return false;
        };
        if !action.is_enabled()
            || self.current_extension_tab(snapshot.tab()).is_none()
            || self.extensions.snapshot.as_deref() != Some(snapshot)
            || !snapshot.actions().contains(action)
        {
            return false;
        }
        let invocation = ExtensionActionRequest::new(
            request,
            action.runtime(),
            snapshot.tab(),
            snapshot.surface_generation(),
            action.revision(),
            anchor,
        );
        self.extensions.pending = Some(request);
        self.engine.invoke_extension_action(invocation) == NativeDispatch::Scheduled
    }

    pub(super) fn extension_event(
        &mut self,
        event: &EngineEvent,
        out: &mut Vec<PageEvent>,
    ) -> bool {
        use EngineEvent::*;
        if Self::extension_profile(event).is_some_and(|p| p != self.core.profile()) {
            return false;
        }
        match event {
            ExtensionActionsSnapshotSettled {
                profile,
                tab,
                surface_generation,
                settlement,
            } => {
                if *profile == self.core.profile()
                    && self
                        .extensions
                        .target
                        .is_some_and(|(t, _, g)| t == *tab && g == *surface_generation)
                {
                    self.extensions.snapshot = match settlement {
                        ExtensionActionSnapshotSettlement::Applied(s)
                            if s.profile() == *profile
                                && s.tab() == *tab
                                && s.surface_generation() == *surface_generation =>
                        {
                            Some(Arc::new(s.clone()))
                        }
                        _ => None,
                    };
                    self.refresh = true;
                }
            }
            ExtensionActionSettled {
                request,
                settlement,
                ..
            } => {
                if self.extensions.pending == Some(*request) {
                    self.extensions.pending = None;
                    if matches!(settlement, ExtensionActionSettlement::Rejected(_)) {
                        out.push(PageEvent::ExtensionFailed);
                    }
                }
            }
            PresentationPending { id, navigation, .. }
            | PresentationReady { id, navigation, .. }
                if self.guest == Some(*id) =>
            {
                let _ = self.engine.present_navigation(*id, *navigation);
            }
            ExtensionPageClosed { profile, id }
                if *profile == self.core.profile() && Some(*id) == self.guest =>
            {
                out.push(PageEvent::ExtensionClosed(*id))
            }
            NativeTabCloseRequested { id } | ViewCreationFailed { id } | Crashed { id }
                if Some(*id) == self.guest =>
            {
                out.push(PageEvent::ExtensionClosed(*id))
            }
            ExtensionActionsInvalidated { .. } | WebExtensionSettled { .. } => {
                #[cfg(windows)]
                if let WebExtensionSettled {
                    install, result, ..
                } = event
                {
                    self.options.remove(install);
                    if self.options.len() < MAX_EXTENSION_INSTALLS_PER_PROFILE
                        && let Ok(loaded) = result
                        && let Some(url) = &loaded.options
                    {
                        self.options.insert(*install, url.clone());
                    }
                }
                if self.core.active_for_extensions()
                    && let Some((item, _, generation)) = self.extensions.target
                {
                    let _ = self.engine.request_extension_actions(
                        self.core.profile(),
                        item,
                        generation,
                    );
                }
            }
            WebExtensionAccessRequested(r) if self.core.active_for_extensions() => {
                out.push(PageEvent::ExtensionAccess(r.clone()))
            }
            ExtensionBrowserRequested { request } => {
                use ExtensionBrowserRequestAction::*;
                if matches!(request.action(), OpenExtensionPage)
                    && self.core.active_for_extensions()
                    && self.guest.is_none()
                {
                    out.push(PageEvent::ExtensionPage(request.id()));
                    return true;
                }
                if let CreateTab {
                    window,
                    url: Some(address),
                    active,
                } = request.action()
                    && let Some((tab, nav, _)) = self.extensions.target
                    && let Some(opener) = self.current_extension_tab(tab)
                    && self
                        .resident(opener)
                        .is_some_and(|p| window.is_none_or(|w| w == p.stage))
                    && safe_page_address(address)
                {
                    out.push(PageEvent::ExtensionOpen {
                        request: request.id(),
                        opener,
                        nav,
                        address: address.clone(),
                        active: *active,
                    });
                    return true;
                }
                let (ReloadTab { tab }
                | GoBack { tab }
                | GoForward { tab }
                | SetTabMuted { tab, .. }
                | LoadTabUrl { tab, .. }
                | ActivateTab { tab }) = request.action()
                else {
                    return false;
                };
                let Some(card) = self.current_extension_tab(*tab) else {
                    return false;
                };
                let ok = match request.action() {
                    ReloadTab { .. } => self.engine.reload(*tab) == NativeDispatch::Scheduled,
                    GoBack { .. } => self.engine.go_back(*tab) == NativeDispatch::Scheduled,
                    GoForward { .. } => self.engine.go_forward(*tab) == NativeDispatch::Scheduled,
                    SetTabMuted { muted, .. } => {
                        self.engine.set_muted(*tab, *muted) == NativeDispatch::Scheduled
                    }
                    LoadTabUrl { url, .. } => safe_page_address(url) && self.navigate(card, url),
                    ActivateTab { .. } => true,
                    _ => false,
                };
                let reply = if ok {
                    ExtensionBrowserRequestSettlement::Applied(
                        ExtensionBrowserRequestResult::Complete,
                    )
                } else {
                    ExtensionBrowserRequestSettlement::Rejected(
                        ExtensionBrowserRequestRejection::NativeAdmissionFailed,
                    )
                };
                let _ = self.engine.settle_extension_browser_request(
                    request.profile(),
                    request.id(),
                    reply,
                    None,
                );
            }
            _ => return false,
        }
        true
    }
}

impl MainThread {
    pub fn answer_extension_open(&self, request: ExtensionBrowserRequestId, card: Option<CardId>) {
        let reply = match card
            .filter(|&c| !self.core.anonymous(c))
            .and_then(|c| self.resident(c))
        {
            Some(p) => ExtensionBrowserRequestSettlement::Applied(
                ExtensionBrowserRequestResult::CreatedTab(p.item),
            ),
            None => ExtensionBrowserRequestSettlement::Rejected(
                ExtensionBrowserRequestRejection::InvalidScope,
            ),
        };
        let _ =
            self.engine
                .settle_extension_browser_request(self.core.profile(), request, reply, None);
    }

    pub fn extension_guest(&mut self) -> Option<PageHandle> {
        if self.guest.is_some() || !self.core.active_for_extensions() {
            return None;
        }
        let item = ItemId::generate();
        self.guest = Some(item);
        Some(PageHandle {
            item,
            stage: crate::door::window_id(),
            engine: self.engine.clone(),
        })
    }

    pub fn retire_guest(&mut self, handle: &PageHandle) {
        if self.guest == Some(handle.item) {
            self.guest = None;
            self.extensions.state = None;
            let _ = self.engine.close(handle.item);
            let _ = self.engine.release_window(handle.stage);
        }
    }

    pub fn answer_guest(
        &self,
        request: ExtensionBrowserRequestId,
        handle: Option<&PageHandle>,
    ) -> bool {
        let reply = match handle
            .filter(|h| self.guest == Some(h.item) && self.core.active_for_extensions())
        {
            Some(h) => ExtensionBrowserRequestSettlement::Applied(
                ExtensionBrowserRequestResult::ExtensionPageAuthorized {
                    tab: h.item,
                    window: h.stage,
                },
            ),
            None => ExtensionBrowserRequestSettlement::Rejected(
                ExtensionBrowserRequestRejection::InvalidScope,
            ),
        };
        self.engine
            .settle_extension_browser_request(self.core.profile(), request, reply, None)
            == NativeDispatch::Scheduled
    }

    #[cfg(windows)]
    pub fn open_guest_options(
        &self,
        h: &PageHandle,
        install: zephium_core::ids::ExtensionInstallId,
        id: &str,
        bounds: Rect,
    ) -> bool {
        self.guest == Some(h.item)
            && self.core.active_for_extensions()
            && self.options.get(&install).is_some_and(|url| {
                zephium_core::navigation::extension_document_id(url) == Some(id)
                    && self.core.open_options(h.item, url, bounds)
            })
    }
}

impl MainThread {
    pub(super) fn reset_extension_focus(&mut self) {
        self.extensions.state = None;
    }
}

fn safe_page_address(address: &str) -> bool {
    url::Url::parse(address).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && zephium_core::navigation::is_allowed(&url)
    })
}

#[test]
fn extension_cannot_turn_a_guest_or_credentials_into_a_web_card() {
    for target in [
        "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/p.html",
        "file:///example",
        "https://u:pw@example.org/",
        "data:text/plain,x",
        "about:blank",
    ] {
        assert!(!safe_page_address(target));
    }
    assert!(safe_page_address("https://example.org/"));
}
