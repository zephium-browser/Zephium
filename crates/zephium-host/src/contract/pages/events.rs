use super::*;
use zephium_core::ports::engine::FullscreenPresentation;
impl MainThread {
    /// Translates one engine event into what the shell understands.
    pub fn event(&mut self, event: EngineEvent) -> Vec<PageEvent> {
        use EngineEvent::*;
        let mut out = Vec::new();
        let item = match &event {
            UrlChanged { id, .. }
            | TitleChanged { id, .. }
            | PresentationPending { id, .. }
            | PresentationReady { id, .. }
            | NavState { id, .. }
            | LoadingChanged { id, .. }
            | PermissionRequested { id, .. }
            | HttpAuthRequested { id, .. }
            | HttpAuthEnded { id, .. }
            | DownloadPermissionEnded { id, .. }
            | DownloadPermissionRequested { id, .. }
            | NativeTabCloseRequested { id }
            | NavigationFailureReported { id, .. }
            | Crashed { id }
            | ViewCreationFailed { id } => Some(*id),
            _ => None,
        };
        if let Some(item) = item
            && let Some(child) = self.children.values_mut().find(|c| c.item == item)
        {
            if child.early.len() < 32 {
                child.early.push(event)
            } else {
                self.children.retain(|_, c| c.item != item)
            }
            return out;
        }
        if let Some(id) = self.core.observe(&event) {
            self.forget(id);
            self.publish();
            self.refresh = true;
            return out;
        }
        match event {
            UrlChanged { id, url } => {
                if let Some(page) = self.page_of(id) {
                    if let Some(p) = self.pages.get_mut(&page) {
                        if (p.url == url || url == "about:blank") && self.core.anonymous(page) {
                            return out;
                        }
                        if p.url != url {
                            p.pending = None;
                        }
                        p.url = url.clone();
                    }
                    if let Some(p) = self.pages.get_mut(&page)
                        && p.state.url != url
                    {
                        p.presented = None;
                        let state = Arc::make_mut(&mut p.state);
                        state.url = url;
                        state.failed = false;
                        state.failure = None;
                        state.refused = None;
                        if std::mem::take(&mut state.fills_screen) {
                            let _ = self.engine.exit_fullscreen(id);
                        }
                        state.navigation = None;
                        self.save(page);
                    }
                }
            }
            TitleChanged { id, title } => {
                if let Some(page) = self.page_of(id) {
                    if !self.core.anonymous(page) {
                        self.title(page, title);
                    } else if !title.trim().is_empty()
                        // What the engine says for a page with no title.
                        && title != "Untitled"
                        && let Some(p) = self.pages.get_mut(&page)
                        && !p.titled
                    {
                        p.titled = true;
                        self.title(page, title);
                    }
                }
            }
            PresentationPending {
                id,
                navigation,
                url,
            }
            | PresentationReady {
                id,
                navigation,
                url,
            } => {
                if let Some(page) = self.page_of(id)
                    && let Some(p) = self.pages.get_mut(&page)
                    && p.url == url
                    && !url.is_empty()
                    && p.presented != Some(navigation)
                    && p.pending != Some(navigation)
                {
                    self.refresh = true;
                    p.pending = Some(navigation);
                    let state = Arc::make_mut(&mut p.state);
                    if state.navigation.is_some_and(|was| was != navigation) {
                        state.fills_screen = false;
                    }
                    state.navigation = Some(navigation);
                }
            }
            LoadingChanged { id, loading } => {
                if let Some(page) = self.page_of(id)
                    && let Some(p) = self.pages.get_mut(&page)
                {
                    let state = Arc::make_mut(&mut p.state);
                    state.loading = loading;
                    if loading {
                        // The address is tried again.
                        state.failed = false;
                        state.failure = None;
                        state.refused = None;
                    }
                }
                if !loading && self.items.contains_key(&id) {
                    let _ = self.engine.discover_favicon(id);
                }
            }
            NavState {
                id,
                can_go_back,
                can_go_forward,
            } => {
                if let Some(page) = self.page_of(id)
                    && let Some(p) = self.pages.get_mut(&page)
                {
                    let state = Arc::make_mut(&mut p.state);
                    state.back = can_go_back;
                    state.forward = can_go_forward;
                }
            }
            AudioChanged { id, audible, .. } => {
                if let Some(p) = self.page_of(id).and_then(|id| self.pages.get_mut(&id)) {
                    Arc::make_mut(&mut p.state).audible = audible;
                }
            }
            FullscreenChanged { id, active } => {
                if self.engine.fullscreen_presentation() == FullscreenPresentation::FillHostWindow
                    && let Some(p) = self.page_of(id).and_then(|id| self.pages.get_mut(&id))
                {
                    if active && (self.covered || !p.shown || p.scope != self.canvas.scope) {
                        let _ = self.engine.exit_fullscreen(id);
                    } else {
                        let state = Arc::make_mut(&mut p.state);
                        if active {
                            self.next += 1;
                            state.screen_request = self.next;
                        }
                        state.fills_screen = active;
                    }
                }
            }
            FaviconCandidates {
                id,
                page_url,
                candidates,
                ..
            } => {
                if !self.matches(id, &page_url) {
                    return out;
                }
                let best = url::Url::parse(&page_url)
                    .ok()
                    .map(|u| zephium_core::icon::rank(&u, &candidates))
                    .and_then(|ranked| ranked.into_iter().next());
                if let Some(best) = best {
                    let _ = self.engine.rasterize_favicon(id, &best.url);
                }
            }
            FaviconPixels { id, page_url, rgba } if self.matches(id, &page_url) => {
                if let Some(icon) = icon(rgba.clone())
                    && let Some(page) = self.page_of(id)
                {
                    self.core.icons.save(&page_url, &rgba);
                    out.push(PageEvent::Icon {
                        id: page,
                        url: page_url,
                        icon,
                    })
                }
            }
            FaviconImage { id, page_url, png } if self.matches(id, &page_url) => {
                if let Some(page) = self.page_of(id) {
                    let icons = self.core.icons.clone();
                    let tx = self.pictures.clone();
                    self.spawn_icon(Some(page), async move {
                        if let Some(rgba) = icons.decode(&page_url, png).await
                            && let Some(icon) = icon(rgba)
                        {
                            let _ = tx.try_send(PageEvent::Icon {
                                id: page,
                                url: page_url,
                                icon,
                            });
                        }
                    })
                }
            }
            NativeTabOpened {
                id,
                child,
                adoption,
                foreground,
            } => {
                if let Some(opener) = self
                    .page_of(id)
                    .filter(|card| self.resident(*card).is_some_and(|p| p.shown))
                    && self.children.len() < 12
                {
                    self.next += 1;
                    let token = self.next;
                    self.children.insert(
                        token,
                        PendingChild {
                            item: child,
                            opener: id,
                            lease: adoption,
                            foreground,
                            early: vec![],
                        },
                    );
                    out.push(PageEvent::Opened {
                        opener,
                        child: Child(token),
                        url: String::new(),
                    });
                } else {
                    adoption.finish(false);
                }
            }
            NewWindowRequested { id, url } => {
                if let Some(opener) = self
                    .page_of(id)
                    .filter(|card| self.resident(*card).is_some_and(|p| p.shown))
                {
                    out.push(PageEvent::Opened {
                        opener,
                        child: Child(0),
                        url,
                    });
                }
            }
            NativeTabCloseRequested { id } => {
                if let Some(page) = self.page_of(id)
                    && self.resident(page).is_some_and(|p| p.adopted)
                {
                    out.push(PageEvent::Closed { id: page })
                }
            }
            NavigationBlocked { id, .. }
            | NativeNavigationRefused {
                id,
                embedded: false,
            }
            | NavigationFailed { id, .. }
            | NavigationFailureReported { id, .. } => {
                let (why, at) = match event {
                    NavigationFailureReported { reason, url, .. } => (Some(reason), url),
                    NavigationBlocked { url, reason, .. } => {
                        (Some(NavigationFailureReason::Blocked(reason)), Some(url))
                    }
                    _ => (None, None),
                };
                if let Some(page) = self.page_of(id)
                    && let Some(p) = self.pages.get_mut(&page)
                {
                    let state = Arc::make_mut(&mut p.state);
                    state.failed = true;
                    if std::mem::take(&mut state.fills_screen) {
                        let _ = self.engine.exit_fullscreen(id);
                    }
                    state.failure = why.or(state.failure);
                    state.refused = at.or(state.refused.take());
                    state.loading = false;
                }
            }
            ViewCreationFailed { id } | Crashed { id } => {
                if let Some(page) = self.page_of(id) {
                    self.forget(page);
                    self.crashed.insert(page);
                    self.core.stopped(page);
                    self.refresh = true;
                }
            }
            ProfileProcessExited { ids, .. } => {
                for id in ids {
                    if let Some(page) = self.page_of(id) {
                        self.forget(page);
                        self.crashed.insert(page);
                        self.core.stopped(page);
                        self.refresh = true;
                    }
                }
            }
            _ => {}
        }
        self.publish();
        out
    }
    pub(super) fn title(&mut self, id: CardId, title: String) {
        let title: String = title
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        // A page that opens again has no title at first. It keeps the one it had.
        if !title.trim().is_empty()
            && let Some(p) = self.pages.get_mut(&id)
            && title != p.state.title
            && (title != "Untitled" || p.state.title.is_empty())
        {
            Arc::make_mut(&mut p.state).title = title;
            self.save(id);
        }
    }

    pub(super) fn matches(&self, id: ItemId, url: &str) -> bool {
        self.page_of(id)
            .and_then(|card| self.pages.get(&card))
            .is_some_and(|p| p.url == url)
    }
}
