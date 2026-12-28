//! What extensions know of a profile's windows, and the buttons they put here.
//!
//! An extension sees what the person sees in the rail: every regular page of
//! the workspace each window shows, asleep or awake, and the pages of other
//! workspaces that still run. It never sees a private window or a page an
//! agent reads without the person's session. Native code owns permission
//! checks and the popup.
use super::*;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use zephium_core::{
    extensions::*,
    ids::ProfileId,
    ports::engine::NativeDispatch,
    product::{CardKind, Scope},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// The engine takes all windows of a profile as one fact, so the windows on
/// this thread bring theirs together here.
#[derive(Default)]
struct Seen {
    /// The window last in front comes first: a page without a named window
    /// opens in that one.
    hosts: Vec<Host>,
    /// The window last in front. A private window leaves none.
    front: Option<(ProfileId, WindowId)>,
    sent: HashMap<ProfileId, ExtensionBrowserSurfaceGeneration>,
    /// Where the person last pressed a button of an extension.
    pressed: Option<(WindowId, Instant)>,
}

struct Host {
    id: WindowId,
    profile: ProfileId,
    /// The workspace on screen comes first.
    windows: Vec<ExtensionBrowserWindow>,
}

/// How long after a press an extension may still open the page it is for.
const PRESSED: Duration = Duration::from_secs(30);

thread_local! {
    static SEEN: std::cell::RefCell<Seen> = std::cell::RefCell::default();
}

impl Seen {
    /// Puts a window in front, and answers with the profiles this changes.
    fn lead(&mut self, front: Option<(ProfileId, WindowId)>) -> Vec<ProfileId> {
        let before = std::mem::replace(&mut self.front, front);
        if before == front {
            return Vec::new();
        }
        if let Some(at) = front.and_then(|f| self.hosts.iter().position(|h| h.id == f.1)) {
            self.hosts[..=at].rotate_right(1);
        }
        let mut profiles: Vec<_> = before.iter().chain(&front).map(|f| f.0).collect();
        profiles.dedup();
        profiles.retain(|p| self.hosts.iter().any(|h| h.profile == *p));
        profiles
    }

    fn surface(
        &self,
        profile: ProfileId,
        generation: ExtensionBrowserSurfaceGeneration,
    ) -> Option<ExtensionBrowserSurface> {
        let hosts = || self.hosts.iter().filter(|h| h.profile == profile);
        let focused = self
            .front
            .filter(|f| f.0 == profile)
            .and_then(|(_, id)| hosts().find(|h| h.id == id))
            .and_then(|h| h.windows.first())
            .map(ExtensionBrowserWindow::id);
        let windows = hosts().flat_map(|h| h.windows.iter().cloned()).collect();
        ExtensionBrowserSurface::new(profile, generation, focused, windows).ok()
    }

    /// A page that moved belongs to the window that names it last.
    fn put(&mut self, host: Host) {
        let known = self.hosts.iter().position(|h| h.id == host.id);
        known.map(|at| self.hosts.remove(at));
        let taken: HashSet<_> = host
            .windows
            .iter()
            .flat_map(|w| w.tabs().iter().map(ExtensionBrowserTab::id))
            .collect();
        for window in self.hosts.iter_mut().flat_map(|h| &mut h.windows) {
            if window.tabs().iter().any(|t| taken.contains(&t.id())) {
                let left: Vec<_> = window
                    .tabs()
                    .iter()
                    .filter(|t| !taken.contains(&t.id()))
                    .cloned()
                    .collect();
                let active = window.active().filter(|a| !taken.contains(a));
                if let Ok(rest) = ExtensionBrowserWindow::new(window.id(), false, active, left) {
                    *window = rest;
                }
            }
        }
        let in_front = self.front.is_some_and(|f| f.1 == host.id);
        let last = self.hosts.len();
        let at = if in_front { 0 } else { known.unwrap_or(last) };
        self.hosts.insert(at.min(last), host);
    }
}

fn publish(
    engine: &WebviewEngine,
    profile: ProfileId,
) -> Option<ExtensionBrowserSurfaceGeneration> {
    let generation = ExtensionBrowserSurfaceGeneration::new(NEXT.fetch_add(1, Ordering::Relaxed))?;
    let surface = SEEN.with_borrow(|seen| seen.surface(profile, generation))?;
    if engine.set_extension_browser_surface(surface) != NativeDispatch::Scheduled {
        return None;
    }
    SEEN.with_borrow_mut(|seen| seen.sent.insert(profile, generation));
    Some(generation)
}

/// Extensions act in the window last in front, also while another app is.
fn bring_to_front(engine: &WebviewEngine, front: Option<(ProfileId, WindowId)>) {
    let changed = SEEN.with_borrow_mut(|seen| seen.lead(front));
    for profile in changed {
        publish(engine, profile);
    }
}

pub(super) struct Actions {
    /// This window, to the profile's extensions.
    host: WindowId,
    workspaces: Vec<(Scope, WindowId)>,
    /// A page, its address, its title or its place changed.
    pub(super) changed: std::cell::Cell<bool>,
    told: Option<Option<CardId>>,
    /// Stands for having no page in front.
    pub(super) nowhere: ItemId,
    target: Option<(ItemId, Option<NavigationPresentationId>)>,
    /// What the page was when its buttons were asked for.
    state: Option<Option<Arc<PageState>>>,
    asked: Option<ExtensionBrowserSurfaceGeneration>,
    snapshot: Option<Arc<ExtensionActionSnapshot>>,
    pending: Option<ExtensionActionRequestId>,
}

impl Default for Actions {
    fn default() -> Self {
        Self {
            host: crate::door::window_id(),
            workspaces: Vec::new(),
            changed: std::cell::Cell::new(true),
            told: None,
            nowhere: ItemId::generate(),
            target: None,
            state: None,
            asked: None,
            snapshot: None,
            pending: None,
        }
    }
}

impl MainThread {
    pub fn extension_profile(event: &EngineEvent) -> Option<ProfileId> {
        use EngineEvent::*;
        Some(match event {
            ExtensionBrowserRequested { request } => request.profile(),
            ExtensionStopped { profile, .. } => *profile,
            WebExtensionAccessRequested(r) => r.profile,
            WebExtensionAccessRemoved(r) => r.profile,
            WebExtensionDataRequested(r) => r.profile,
            ExtensionActionsInvalidated { profile }
            | WebExtensionSettled { profile, .. }
            | ExtensionActionSettled { profile, .. } => *profile,
            ExtensionActionShortcutRequested { runtime, .. } => runtime.profile(),
            _ => return None,
        })
    }

    /// Whether an extension's request is about a page of this window.
    pub fn owns_extension_request(&self, event: &EngineEvent) -> bool {
        let EngineEvent::ExtensionBrowserRequested { request } = event else {
            return false;
        };
        use ExtensionBrowserRequestAction::*;
        match request.action() {
            ActivateTab { tab }
            | CloseTab { tab }
            | CloseTabIfUnchanged { tab, .. }
            | CloseTabIfPristine { tab }
            | LoadTabUrl { tab, .. }
            | ReloadTab { tab }
            | GoBack { tab }
            | GoForward { tab }
            | DuplicateTab { tab }
            | SetTabMuted { tab, .. }
            | SetTabZoom { tab, .. } => self.extension_card(*tab).is_some(),
            MoveTabs { tabs, .. } => tabs
                .first()
                .is_some_and(|tab| self.extension_card(*tab).is_some()),
            // A tab manager that puts a whole window away opens its page in
            // another one. Here the window stays, so its page opens where the
            // person pressed it.
            CreateTab {
                by: Some(by),
                url: Some(url),
                ..
            } if own_page(by, url)
                && let Some(at) = pressed() =>
            {
                at == self.extensions.host
            }
            CreateTab {
                window: Some(window),
                ..
            } => self.extensions.workspaces.iter().any(|(_, w)| w == window),
            CreateTab { .. } => false,
        }
    }

    pub(super) fn extension_front(&self) {
        if self.core.in_front() {
            bring_to_front(
                &self.engine,
                self.core
                    .active_for_extensions()
                    .then(|| (self.core.profile(), self.extensions.host)),
            );
        }
    }

    /// Takes this window away from extensions: it closed, or none is on.
    pub(super) fn leave_extensions(&mut self) {
        let host = self.extensions.host;
        let left = SEEN.with_borrow_mut(|seen| {
            let before = seen.hosts.len();
            seen.hosts.retain(|h| h.id != host);
            seen.hosts.len() != before
        });
        if left {
            publish(&self.engine, self.core.profile());
        }
        self.extensions.target = None;
        self.extensions.snapshot = None;
        self.extensions.changed.set(true);
    }

    /// Tells extensions of what changed in this window, and answers with the
    /// buttons they have for the open page.
    pub fn update_extensions(
        &mut self,
        card: Option<CardId>,
        any: bool,
    ) -> Option<Arc<ExtensionActionSnapshot>> {
        if !self.core.sees_extensions() {
            return None;
        }
        if !any {
            if self.extensions.told.take().is_some() {
                self.leave_extensions();
            }
            return None;
        }
        self.extension_front();
        let card = card.filter(|&c| !self.core.anonymous(c));
        let told = self.extensions.told.replace(card) == Some(card);
        let changed = self.extensions.changed.replace(false) || !told;
        let generation = if changed {
            let windows = self.extension_windows(card);
            SEEN.with_borrow_mut(|seen| {
                seen.put(Host {
                    id: self.extensions.host,
                    profile: self.core.profile(),
                    windows,
                })
            });
            publish(&self.engine, self.core.profile())
        } else {
            None
        };
        let page = card
            .and_then(|c| self.resident(c))
            .filter(|p| !p.state.failed && !p.state.gone)
            .and_then(|p| Some((p.item, Some(p.state.navigation?), Some(p.state.clone()))));
        // Without a page they still open what is theirs. WebView2 hangs a
        // popup from a page only.
        let nowhere = || (self.extensions.nowhere, None, None);
        let page = page.or_else(|| (cfg!(target_os = "macos") && card.is_none()).then(nowhere));
        let Some((item, navigation, state)) = page else {
            self.extensions.target = None;
            self.extensions.state = None;
            self.extensions.snapshot = None;
            return None;
        };
        let same = self.extensions.target == Some((item, navigation));
        let fresh = same
            && self
                .extensions
                .state
                .as_ref()
                .is_some_and(|s| match (s, &state) {
                    (Some(s), Some(state)) => Arc::ptr_eq(s, state),
                    (None, None) => !changed,
                    _ => false,
                });
        if !same {
            // A button never acts on the next document.
            self.extensions.snapshot = None;
        }
        self.extensions.target = Some((item, navigation));
        // A page that only loaded again changes nothing extensions see, but
        // its buttons are asked for anew.
        let generation = generation.or_else(|| {
            let known = SEEN.with_borrow(|seen| seen.sent.get(&self.core.profile()).copied());
            known.filter(|_| self.extensions.snapshot.is_none())
        });
        if !fresh && let Some(generation) = generation {
            self.extensions.state = Some(state);
            self.ask_actions(item, generation);
        }
        self.extensions.snapshot.clone()
    }

    fn ask_actions(&mut self, item: ItemId, generation: ExtensionBrowserSurfaceGeneration) {
        self.extensions.asked = Some(generation);
        let _ = self
            .engine
            .request_extension_actions(self.core.profile(), item, generation);
    }

    fn extension_windows(&mut self, front: Option<CardId>) -> Vec<ExtensionBrowserWindow> {
        let canvas = self.canvas.clone();
        let cards: HashMap<_, _> = canvas.cards.iter().map(|c| (c.id, c)).collect();
        let mut here = Vec::new();
        for page in canvas.app_pages.iter().filter(|p| p.open) {
            here.extend(self.extension_tab(page.view, &page.title, None, true));
        }
        for id in canvas.outline.iter() {
            if let Some(card) = cards.get(id)
                && matches!(card.kind, CardKind::Page(_))
            {
                let address = canvas.addresses.get(id).map(String::as_str);
                here.extend(self.extension_tab(*id, &card.title, address, false));
            }
        }
        let active = front
            .and_then(|id| self.page_item(id))
            .filter(|item| here.iter().any(|t| t.id() == *item));
        let mut out = Vec::new();
        out.extend(
            ExtensionBrowserWindow::new(self.workspace_window(canvas.scope), false, active, here)
                .ok(),
        );
        let mut others: Vec<(Scope, Vec<CardId>)> = Vec::new();
        for (&id, page) in &self.pages {
            if page.scope == canvas.scope || page.app.is_some() {
                continue;
            }
            match others.iter_mut().find(|(s, _)| *s == page.scope) {
                Some((_, ids)) => ids.push(id),
                None => others.push((page.scope, vec![id])),
            }
        }
        for (scope, mut ids) in others {
            ids.sort_by_key(|id| self.pages.get(id).map(|p| p.item));
            let tabs = ids
                .into_iter()
                .filter_map(|id| self.extension_tab(id, "", None, false))
                .collect::<Vec<_>>();
            if !tabs.is_empty() {
                out.extend(
                    ExtensionBrowserWindow::new(self.workspace_window(scope), false, None, tabs)
                        .ok(),
                );
            }
        }
        out
    }

    fn page_item(&self, id: CardId) -> Option<ItemId> {
        self.pages
            .get(&id)
            .map(|p| p.item)
            .or_else(|| self.core.resting(id))
    }

    fn workspace_window(&mut self, scope: Scope) -> WindowId {
        let known = &mut self.extensions.workspaces;
        if let Some((_, id)) = known.iter().find(|(s, _)| *s == scope) {
            return *id;
        }
        let id = crate::door::window_id();
        known.push((scope, id));
        id
    }

    fn extension_tab(
        &mut self,
        id: CardId,
        title: &str,
        address: Option<&str>,
        pinned: bool,
    ) -> Option<ExtensionBrowserTab> {
        if self.core.anonymous(id) {
            return None;
        }
        let live = self.pages.get(&id);
        let state = live.map(|p| &*p.state);
        let url = state
            .map(|s| s.url.as_str())
            .filter(|u| !u.is_empty())
            .or(address)
            .and_then(|u| url::Url::parse(u).ok())
            .filter(zephium_core::navigation::is_browser_target);
        let title = state
            .map(|s| s.title.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or(title);
        let title = zephium_core::item::sanitize_page_title(title);
        let loading = state.is_some_and(|s| s.loading);
        let audible = state.is_some_and(|s| s.audible);
        let muted = state.is_some_and(|s| s.muted);
        let item = match live {
            Some(p) => p.item,
            None => self.core.rest(id),
        };
        ExtensionBrowserTab::from_snapshot(
            None,
            item,
            live.is_some(),
            &title,
            url.as_ref(),
            loading,
            pinned,
        )
        .ok()
        .map(|t| t.with_audio(muted, audible))
    }

    /// The page an extension names, asleep or awake.
    fn extension_card(&self, tab: ItemId) -> Option<CardId> {
        self.page_of(tab)
            .or_else(|| self.core.resting_card(tab))
            .filter(|&id| !self.core.anonymous(id))
    }

    fn current_extension_tab(&self, tab: ItemId) -> Option<CardId> {
        let (item, nav) = self.extensions.target?;
        let nav = nav?;
        let id = self.page_of(tab)?;
        let p = self.resident(id)?;
        (self.core.active_for_extensions()
            && tab == item
            && !self.core.anonymous(id)
            && p.state.navigation == Some(nav)
            && p.shown
            && !self.covered
            && !p.state.failed
            && !p.state.gone)
            .then_some(id)
    }

    /// The page its buttons were given for is still in front, or none is.
    fn acts_on(&self, tab: ItemId) -> bool {
        let nowhere = self.extensions.nowhere;
        self.current_extension_tab(tab).is_some()
            || tab == nowhere
                && self.extensions.target == Some((nowhere, None))
                && self.core.active_for_extensions()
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
            || !self.acts_on(snapshot.tab())
            || !self
                .extensions
                .snapshot
                .as_ref()
                .is_some_and(|s| s.tab() == snapshot.tab() && s.actions().contains(action))
        {
            return false;
        }
        let sent = SEEN.with_borrow(|seen| seen.sent.get(&self.core.profile()).copied());
        let Some(generation) = sent else {
            return false;
        };
        let invocation = ExtensionActionRequest::new(
            request,
            action.runtime(),
            snapshot.tab(),
            generation,
            action.revision(),
            anchor,
        );
        self.extensions.pending = Some(request);
        SEEN.with_borrow_mut(|seen| {
            seen.pressed = Some((self.extensions.host, Instant::now()));
        });
        self.engine.invoke_extension_action(invocation) == NativeDispatch::Scheduled
    }

    pub fn extension_action(
        &self,
        install: zephium_core::ids::ExtensionInstallId,
    ) -> Option<ExtensionActionState> {
        let actions = self.extensions.snapshot.as_ref()?.actions();
        actions
            .iter()
            .find(|a| a.runtime().install_id() == install)
            .cloned()
    }

    pub fn press_extension(
        &mut self,
        install: zephium_core::ids::ExtensionInstallId,
        bounds: Rect,
    ) -> bool {
        let Some(snapshot) = self.extensions.snapshot.clone() else {
            return false;
        };
        self.extension_action(install)
            .is_some_and(|action| self.invoke_extension(&snapshot, &action, bounds))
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
                    && self.extensions.target.is_some_and(|(t, _)| t == *tab)
                    && self.extensions.asked == Some(*surface_generation)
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
            // Its pages wait without a view until it runs again.
            ExtensionStopped { extension, .. } => {
                let own: Vec<_> = self
                    .pages
                    .iter()
                    .filter(|(_, p)| {
                        zephium_core::navigation::extension_page(&p.state.url).as_deref()
                            == Some(extension)
                    })
                    .map(|(&id, _)| id)
                    .collect();
                for id in own {
                    self.release(id);
                }
                self.publish();
                self.refresh = true;
            }
            ExtensionActionsInvalidated { .. } | WebExtensionSettled { .. } => {
                if let WebExtensionSettled {
                    install, result, ..
                } = event
                {
                    self.queue.push(
                        self.canvas.scope,
                        None,
                        Ask::Extension(crate::extensions::ExtensionAsk::Settled(
                            *install,
                            result.as_ref().err().cloned(),
                        )),
                        None,
                        true,
                    );
                }
                if self.core.active_for_extensions()
                    && let Some((item, _)) = self.extensions.target
                    && let Some(generation) = publish(&self.engine, self.core.profile())
                {
                    self.ask_actions(item, generation);
                } else {
                    // A window behind asks once it is drawn again.
                    self.extensions.state = None;
                    self.extensions.changed.set(true);
                }
            }
            StoreButtonClicked { id, extension } => {
                if let Some(card) = self.extension_card(*id) {
                    out.push(PageEvent::StorePressed(card, extension.clone()))
                }
            }
            ExtensionActionShortcutRequested { runtime, .. }
                if self.core.active_for_extensions() =>
            {
                out.push(PageEvent::ExtensionShortcut(runtime.install_id()))
            }
            WebExtensionAccessRequested(r) if self.core.active_for_extensions() => {
                out.push(PageEvent::ExtensionAccess(r.clone()))
            }
            ExtensionBrowserRequested { request } => {
                self.extension_request(request.id(), request.action(), out)
            }
            _ => return false,
        }
        true
    }
}

impl MainThread {
    fn extension_request(
        &mut self,
        id: ExtensionBrowserRequestId,
        action: &ExtensionBrowserRequestAction,
        out: &mut Vec<PageEvent>,
    ) {
        use ExtensionBrowserRequestAction::*;
        use ExtensionBrowserRequestRejection as No;
        let refuse = |no| self.refuse_extension(id, no);
        if !self.core.sees_extensions() {
            return refuse(No::InvalidScope);
        }
        if let LoadTabUrl { tab, url } = action {
            let ok = shows(url)
                && self
                    .extension_card(*tab)
                    .is_some_and(|c| self.navigate(c, url));
            return self.answer_extension(id, ok);
        }
        if let SetTabMuted { tab, muted } = action {
            let page = self.extension_card(*tab);
            let awake = |c: &CardId| self.pages.get(c).is_some_and(|p| !p.state.gone);
            return match page {
                None => refuse(No::InvalidScope),
                Some(c) if !awake(&c) => refuse(No::TabDiscarded),
                Some(c) if self.mute(c, *muted) == NativeDispatch::Scheduled => {
                    self.answer_extension(id, true)
                }
                Some(_) => self.refuse_extension(id, No::NativeAdmissionFailed),
            };
        }
        let card = |tab: ItemId| self.extension_card(tab).ok_or(No::InvalidScope);
        // A page asleep stays asleep; only the person or a new address wakes it.
        let awake = |tab: ItemId| {
            card(tab).and_then(|c| {
                self.pages
                    .get(&c)
                    .filter(|p| !p.state.gone)
                    .map(|_| c)
                    .ok_or(No::TabDiscarded)
            })
        };
        let native = |tab: ItemId, act: &dyn Fn() -> bool| {
            awake(tab).and_then(|_| act().then_some(()).ok_or(No::NativeAdmissionFailed))
        };
        let sent = |d: NativeDispatch| d == NativeDispatch::Scheduled;
        let done = match action {
            CreateTab {
                by,
                window,
                url: Some(address),
                active,
            } => {
                let own = by.as_ref().is_some_and(|by| own_page(by, address));
                if !shows(address)
                    || window.filter(|_| !own).is_some_and(|w| {
                        !self
                            .extensions
                            .workspaces
                            .iter()
                            .any(|(s, id)| *id == w && *s == self.canvas.scope)
                    })
                {
                    Err(No::InvalidRequest)
                } else {
                    let opener = self
                        .extensions
                        .told
                        .flatten()
                        .filter(|c| self.canvas.bindings.pages.contains(c));
                    out.push(PageEvent::ExtensionOpen {
                        request: id,
                        by: by.clone(),
                        opener,
                        address: address.clone(),
                        active: *active,
                    });
                    return;
                }
            }
            DuplicateTab { tab } => match awake(*tab) {
                Ok(c) if self.resident(c).is_some_and(|p| shows(&p.state.url)) => {
                    out.push(PageEvent::ExtensionOpen {
                        request: id,
                        by: None,
                        opener: Some(c),
                        address: self
                            .resident(c)
                            .map(|p| Arc::from(p.state.url.as_str()))
                            .unwrap_or_default(),
                        active: true,
                    });
                    return;
                }
                Ok(_) => Err(No::InvalidRequest),
                Err(no) => Err(no),
            },
            ActivateTab { tab } => match card(*tab) {
                Ok(c) if self.canvas.bindings.pages.contains(&c) => {
                    out.push(PageEvent::ExtensionShow(id, c));
                    return;
                }
                Ok(_) => Err(No::Unsupported),
                Err(no) => Err(no),
            },
            CloseTab { tab } => match card(*tab) {
                Ok(c) => {
                    out.push(PageEvent::ExtensionClose(id, c));
                    return;
                }
                Err(no) => Err(no),
            },
            CloseTabIfUnchanged {
                tab,
                navigation,
                url,
                cleanup,
            } => match awake(*tab) {
                Ok(c)
                    if cleanup.is_owned()
                        && self.pages.get(&c).is_some_and(|p| {
                            p.state.navigation == Some(*navigation) && p.state.url == **url
                        }) =>
                {
                    out.push(PageEvent::ExtensionClose(id, c));
                    return;
                }
                Ok(_) => Err(No::InvalidScope),
                Err(no) => Err(no),
            },
            MoveTabs { tabs, before } => {
                let cards: Result<Vec<_>, _> = tabs.iter().map(|t| card(*t)).collect();
                match (cards, before.map(card).transpose()) {
                    (Ok(cards), Ok(before)) if !cards.is_empty() => {
                        out.push(PageEvent::ExtensionMove(id, cards, before));
                        return;
                    }
                    _ => Err(No::InvalidScope),
                }
            }
            ReloadTab { tab } => native(*tab, &|| sent(self.engine.reload(*tab))),
            GoBack { tab } => native(*tab, &|| sent(self.engine.go_back(*tab))),
            GoForward { tab } => native(*tab, &|| sent(self.engine.go_forward(*tab))),
            // An extension cannot open an empty page: there is no such page here.
            SetTabMuted { .. }
            | SetTabZoom { .. }
            | CloseTabIfPristine { .. }
            | CreateTab { .. }
            | LoadTabUrl { .. } => Err(No::Unsupported),
        };
        match done {
            Ok(()) => self.answer_extension(id, true),
            Err(no) => refuse(no),
        }
    }

    fn refuse_extension(
        &self,
        id: ExtensionBrowserRequestId,
        why: ExtensionBrowserRequestRejection,
    ) {
        let reply = ExtensionBrowserRequestSettlement::Rejected(why);
        let _ = self
            .engine
            .settle_extension_browser_request(self.core.profile(), id, reply, None);
    }

    pub fn answer_extension(&self, request: ExtensionBrowserRequestId, done: bool) {
        let reply = if done {
            ExtensionBrowserRequestSettlement::Applied(ExtensionBrowserRequestResult::Complete)
        } else {
            ExtensionBrowserRequestSettlement::Rejected(
                ExtensionBrowserRequestRejection::InvalidScope,
            )
        };
        let _ =
            self.engine
                .settle_extension_browser_request(self.core.profile(), request, reply, None);
    }

    pub fn answer_extension_open(&self, request: ExtensionBrowserRequestId, card: Option<CardId>) {
        let reply = match card
            .filter(|&c| !self.core.anonymous(c))
            .and_then(|c| self.resident(c))
        {
            Some(p) => {
                // The extension may ask about its new page at once.
                self.extensions.changed.set(true);
                ExtensionBrowserRequestSettlement::Applied(
                    ExtensionBrowserRequestResult::CreatedTab(p.item),
                )
            }
            None => ExtensionBrowserRequestSettlement::Rejected(
                ExtensionBrowserRequestRejection::InvalidScope,
            ),
        };
        let _ =
            self.engine
                .settle_extension_browser_request(self.core.profile(), request, reply, None);
    }
}

impl MainThread {
    pub(super) fn reset_extension_focus(&mut self) {
        self.extensions.state = None;
        self.extensions.changed.set(true);
    }
}

fn own_page(by: &str, address: &str) -> bool {
    zephium_core::navigation::extension_page(address).as_deref() == Some(by)
}

/// The window a button of an extension was pressed in a moment ago.
fn pressed() -> Option<WindowId> {
    SEEN.with_borrow(|seen| seen.pressed)
        .filter(|(_, at)| at.elapsed() < PRESSED)
        .map(|(host, _)| host)
}

/// What an extension may put in a page: a site, or a page of an extension.
/// The engine shows the latter only while that extension runs.
fn shows(address: &str) -> bool {
    safe_page_address(address) || zephium_core::navigation::extension_page(address).is_some()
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
fn an_extension_opens_sites_and_extension_pages_and_nothing_else() {
    let own = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/p.html";
    assert!(shows(own) && !safe_page_address(own));
    for target in [
        "chrome-extension://short/p.html",
        "chrome://settings",
        "javascript:alert(1)",
        "file:///example",
        "https://u:pw@example.org/",
        "data:text/plain,x",
        "about:blank",
    ] {
        assert!(!shows(target));
    }
    assert!(safe_page_address("https://example.org/"));
}

#[test]
fn the_window_last_in_front_is_the_first_an_extension_sees() {
    let profile = ProfileId::generate();
    let [a, b] = [WindowId::from(1u64), WindowId::from(2u64)];
    let host = |id| Host {
        id,
        profile,
        windows: Vec::new(),
    };
    let order = |seen: &Seen| seen.hosts.iter().map(|h| h.id).collect::<Vec<_>>();
    let mut seen = Seen::default();
    seen.lead(Some((profile, a)));
    seen.put(host(a));
    seen.put(host(b));
    assert_eq!(order(&seen), [a, b]);
    // A change in the window behind leaves it behind.
    seen.put(host(a));
    seen.put(host(b));
    assert_eq!(order(&seen), [a, b]);
    seen.lead(Some((profile, b)));
    seen.put(host(a));
    assert_eq!(order(&seen), [b, a]);
}
