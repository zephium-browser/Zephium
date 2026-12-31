use super::*;
use zephium_core::icon::IconCandidate;
use zephium_core::ports::engine::FullscreenPresentation;

/// How many addresses a page may name for its icon before it has none.
const ICONS_TRIED: usize = 4;

/// What a document or a picture at this address is called: by its file.
fn document_name(url: &str) -> Option<String> {
    const FILES: [&str; 10] = [
        "pdf", "png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "txt", "mp4",
    ];
    let url = url::Url::parse(url).ok()?;
    let file = url.path_segments()?.next_back()?;
    let (stem, kind) = file.rsplit_once('.')?;
    if stem.is_empty() || !FILES.contains(&&*kind.to_ascii_lowercase()) {
        return None;
    }
    let plain = file
        .replace('+', "%2B")
        .replace('&', "%26")
        .replace('=', "%3D");
    let (name, _) = url::form_urlencoded::parse(plain.as_bytes()).next()?;
    Some(zephium_core::downloads::safe_filename(&name))
}

/// The addresses worth asking for a page's icon, the best first. The one every
/// site has at the same address is the last of them, however many are named.
fn named_icons(page: &str, candidates: &[IconCandidate]) -> Vec<String> {
    let Ok(page) = url::Url::parse(page) else {
        return vec![];
    };
    let ranked = zephium_core::icon::rank(&page, candidates);
    let mut named: Vec<_> = ranked.into_iter().map(|c| c.url).collect();
    if named.len() > ICONS_TRIED {
        named.drain(ICONS_TRIED - 1..named.len() - 1);
    }
    named
}
impl MainThread {
    /// What was only tried on a site goes once no page is there.
    pub(super) fn left_site(&self, from: &str, to: &str) {
        let (line, feed) = &self.looks;
        if from == to || feed.borrow().value.sites.is_empty() {
            return;
        }
        let Some(site) = crate::looks::site(from) else {
            return;
        };
        let tried = feed
            .borrow()
            .value
            .sites
            .get(&site)
            .is_some_and(|looks| looks.looks.iter().any(|look| !look.kept));
        let there = |url: &str| crate::looks::site(url).as_ref() == Some(&site);
        if tried && !there(to) && !self.pages.values().any(|page| there(&page.url)) {
            let _ = line.ask(crate::looks::LookAsk::Left { site });
        }
    }

    /// Translates one engine event into what the shell understands.
    pub fn event(&mut self, event: EngineEvent) -> Vec<PageEvent> {
        use EngineEvent::*;
        if self.sealed {
            return Vec::new();
        }
        let mut out = Vec::new();
        let item = Self::event_item(&event);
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
        if self.extension_event(&event, &mut out) {
            return out;
        }
        if let Some(id) = self.core.observe(&event) {
            self.forget(id);
            self.publish();
            self.refresh = true;
            return out;
        }
        match event {
            PageScroll {
                id,
                navigation,
                position,
            } => {
                if let Some(card) = self.page_of(id)
                    && let Some(p) = self.pages.get(&card)
                    && p.presented == Some(navigation)
                    && p.pending.is_none()
                    && p.document.is_none()
                    && !p.url.is_empty()
                {
                    self.positions.scroll(card, &p.url, position);
                }
                return out;
            }
            ZoomSettled {
                id,
                applied_scale: scale,
                succeeded: true,
                ..
            }
            | ZoomGesture { id, scale } => {
                if let Some(card) = self.page_of(id) {
                    self.positions.zoomed(card, scale);
                }
            }
            PageNotification {
                id,
                navigation,
                serial,
                notice,
            } => {
                if let Some(card) = self.page_of(id)
                    && let Some(page) = self.pages.get(&card)
                    && (notice.is_none() || page.state.navigation == Some(navigation))
                {
                    out.push(PageEvent::Notification {
                        card,
                        item: id,
                        navigation,
                        serial,
                        notice,
                    });
                }
            }
            UrlChanged { id, url } => {
                if let Some(page) = self.page_of(id) {
                    if let Some(p) = self.pages.get_mut(&page) {
                        if url == "about:blank" && p.state.list_stop().is_some() {
                            return out;
                        }
                        if (p.url == url || url == "about:blank") && self.core.anonymous(page) {
                            return out;
                        }
                        if p.url != url {
                            p.pending = None;
                        }
                        let left = std::mem::replace(&mut p.url, url.clone());
                        self.left_site(&left, &url);
                    }
                    if let Some(p) = self.pages.get_mut(&page)
                        && p.state.url != url
                    {
                        self.positions.navigated(page, p.document.is_none());
                        p.presented = None;
                        p.playback = Default::default();
                        let state = Arc::make_mut(&mut p.state);
                        state.url = url;
                        state.failed = false;
                        state.can_continue = false;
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
                if self
                    .page_of(id)
                    .and_then(|card| self.pages.get(&card))
                    .is_some_and(|p| p.document.is_some())
                {
                    return out;
                }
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
                    if p.presented.is_some() {
                        self.positions.navigated(page, false);
                    }
                    self.refresh = true;
                    p.pending = Some(navigation);
                    let state = Arc::make_mut(&mut p.state);
                    if state.navigation.is_some_and(|was| was != navigation) {
                        state.fills_screen = false;
                        p.playback = Default::default();
                    }
                    if state.capture_navigation != Some(navigation) {
                        state.capture = Default::default();
                        state.capture_navigation = Some(navigation);
                        state.capture_site = url::Url::parse(&url)
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_owned));
                    }
                    state.navigation = Some(navigation);
                }
            }
            LoadingChanged { id, loading } => {
                if let Some(page) = self.page_of(id)
                    && let Some(p) = self.pages.get_mut(&page)
                {
                    let state = Arc::make_mut(&mut p.state);
                    if loading && state.navigation.is_none() && state.list_stop().is_some() {
                        return out;
                    }
                    state.loading = loading;
                    if loading {
                        // The address is tried again.
                        state.failed = false;
                        state.can_continue = false;
                        state.failure = None;
                        state.refused = None;
                    }
                }
                if !loading && let Some(card) = self.page_of(id) {
                    #[cfg(target_os = "macos")]
                    self.look_for_nothing(card);
                    if !self.core.own(card) && self.document(card).is_none() {
                        let _ = self.engine.discover_favicon(id);
                    }
                    // A document has no title, and would keep that of the
                    // page that led to it.
                    let untitled = |p: &&Page| p.titled_at != p.url && !p.state.failed;
                    if !self.core.anonymous(card)
                        && let Some(p) = self.pages.get(&card).filter(untitled)
                        && let Some(name) = document_name(&p.url)
                    {
                        self.title(card, name);
                    }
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
            CaptureSelection { id, page, .. } => {
                if let Some(id) = self.page_of(id)
                    && self
                        .pages
                        .get(&id)
                        .is_some_and(|p| p.shown && p.presented.is_some() && p.url == page.url)
                {
                    out.push(PageEvent::AskAbout { id });
                }
            }
            MediaReturnRequested { id } => {
                if let Some(id) = self.page_of(id) {
                    out.push(PageEvent::MediaReturn { id });
                }
            }
            PasswordsRequested { id } => {
                if let Some(id) = self.page_of(id) {
                    out.push(PageEvent::Passwords { id });
                }
            }
            MediaCaptureChanged {
                id,
                navigation,
                state,
            } => {
                if let Some(p) = self.page_of(id).and_then(|c| self.pages.get_mut(&c))
                    && PageState::observe_capture(&mut p.state, navigation, state)
                {
                    self.refresh = true;
                }
            }
            MediaChanged { id, media } => {
                if let Some(p) = self.page_of(id).and_then(|c| self.pages.get_mut(&c)) {
                    let mut title = String::new();
                    let mut playing = false;
                    if let Some(m) = media.filter(|m| {
                        !m.ended && (m.playing || !p.playback.title.is_empty() || p.state.audible)
                    }) {
                        playing = m.playing;
                        let name = if m.title.trim().is_empty() {
                            &p.state.title
                        } else {
                            &m.title
                        };
                        title = zephium_core::item::sanitize_page_title(name);
                        if title.is_empty() {
                            title = "Media".into();
                        }
                    }
                    if title != p.playback.title || playing != p.playback.playing {
                        p.playback.title = title;
                        p.playback.playing = playing;
                        self.refresh = true;
                    }
                }
            }
            AudioChanged { id, audible, .. } => {
                if let Some(p) = self.page_of(id).and_then(|id| self.pages.get_mut(&id)) {
                    if let Some(app) = &p.app {
                        app.sound(audible);
                    }
                    if audible && !p.state.audible {
                        let _ = self.engine.watch_media(p.item);
                    }
                    self.refresh |= p.state.audible != audible;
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
                let named = named_icons(&page_url, &candidates);
                if let Some(best) = named.first() {
                    let _ = self.engine.rasterize_favicon(id, best);
                }
                if let Some(page) = self.page_of(id)
                    && let Some(p) = self.pages.get_mut(&page)
                {
                    p.named_icons = named;
                }
            }
            // A page may not read a picture from another site, and many keep
            // their icon on one. Outside the page there is no such border.
            FaviconRasterFailed { id, page_url, url } if self.matches(id, &page_url) => {
                if let Some(page) = self.page_of(id)
                    && let Some(p) = self.pages.get_mut(&page)
                    && p.named_icons.first() == Some(&url)
                {
                    let named = std::mem::take(&mut p.named_icons);
                    let icons = self.core.icons.clone();
                    let tx = self.pictures.clone();
                    self.spawn_icon(Some(page), async move {
                        if let Some(icon) = icons.first_of(&page_url, &named).await.and_then(icon) {
                            let _ = tx.try_send(PageEvent::Icon {
                                id: page,
                                url: page_url,
                                icon,
                            });
                        }
                    })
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
                        foreground,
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
                        foreground: true,
                        child: Child(0),
                        url,
                    });
                }
            }
            NativeTabCloseRequested { id } => {
                if let Some(page) = self.page_of(id)
                    && (self.core.own(page) || self.resident(page).is_some_and(|p| p.adopted))
                {
                    out.push(PageEvent::Closed { id: page })
                }
            }
            FocusBlocked { id, .. }
            | NavigationBlocked { id, .. }
            | NativeNavigationRefused {
                id,
                embedded: false,
            }
            | NavigationFailed { id, .. }
            | NavigationFailureReported { id, .. } => {
                let can_continue = matches!(
                    &event,
                    NavigationBlocked {
                        can_continue: true,
                        ..
                    }
                );
                let refused = matches!(&event, NativeNavigationRefused { .. });
                let (why, at) = match event {
                    NavigationFailureReported { reason, url, .. } => (Some(reason), url),
                    FocusBlocked { url, .. } => (None, Some(url)),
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
                    if p.document.is_some() && p.presented.is_none() {
                        state.document_error = Some(crate::documents::Problem::Invalid);
                    }
                    if std::mem::take(&mut state.fills_screen) {
                        let _ = self.engine.exit_fullscreen(id);
                    }
                    // A second refusal must never inherit an earlier exception.
                    if why.is_some() || at.is_some() || refused {
                        state.can_continue = can_continue;
                        state.failure = why;
                        state.refused = at;
                    }
                    state.loading = false;
                }
            }
            ViewCreationFailed { id } | Crashed { id } => {
                self.stopped_page(id, matches!(event, ViewCreationFailed { .. }));
            }
            ProfileProcessExited { ids, .. } => {
                for id in ids {
                    self.stopped_page(id, false);
                }
            }
            _ => {}
        }
        self.publish();
        out
    }
    fn stopped_page(&mut self, item: ItemId, creation_failed: bool) {
        let Some(id) = self.page_of(item) else { return };
        let Some(page) = self.pages.get(&id) else {
            return;
        };
        let state = page.state.stopped(creation_failed);
        self.forget(id);
        self.stopped.insert(id, Arc::new(state));
        self.core.stopped(id);
        self.refresh = true;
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
            && (title != "Untitled" || p.state.title.is_empty())
        {
            p.titled_at.clone_from(&p.url);
            if title != p.state.title {
                Arc::make_mut(&mut p.state).title = title;
                self.save(id);
            }
        }
    }

    pub(super) fn matches(&self, id: ItemId, url: &str) -> bool {
        self.page_of(id)
            .and_then(|card| self.pages.get(&card))
            .is_some_and(|p| p.url == url)
    }
}

impl MainThread {
    pub fn event_item(event: &EngineEvent) -> Option<ItemId> {
        use EngineEvent::*;
        match event {
            ExtensionActionsSnapshotSettled { tab: id, .. }
            | StoreButtonClicked { id, .. }
            | PageNotification { id, .. }
            | UrlChanged { id, .. }
            | TitleChanged { id, .. }
            | PresentationPending { id, .. }
            | PresentationReady { id, .. }
            | NavState { id, .. }
            | LoadingChanged { id, .. }
            | PermissionRequested { id, .. }
            | SignInSent { id, .. }
            | SignInGone { id }
            | PasswordsRequested { id }
            | HttpAuthRequested { id, .. }
            | HttpAuthEnded { id, .. }
            | DownloadPermissionEnded { id, .. }
            | DownloadPermissionRequested { id, .. }
            | NativeTabCloseRequested { id }
            | NavigationFailureReported { id, .. }
            | Crashed { id }
            | ViewCreationFailed { id }
            | NativeTabOpened { id, .. }
            | NewWindowRequested { id, .. }
            | FocusBlocked { id, .. }
            | NavigationBlocked { id, .. }
            | NativeNavigationRefused { id, .. }
            | NavigationFailed { id, .. }
            | FindResult { id, .. }
            | PageScroll { id, .. }
            | ZoomSettled { id, .. }
            | ZoomGesture { id, .. }
            | MediaChanged { id, .. }
            | MediaReturnRequested { id }
            | DocumentRead { id, .. }
            | MediaCaptureChanged { id, .. }
            | AudioChanged { id, .. }
            | DiscardSafety { id, .. }
            | ViewDiscarded { id, .. }
            | ViewDiscardRefused { id, .. }
            | PageResponsiveness { id, .. }
            | FaviconCandidates { id, .. }
            | FaviconImage { id, .. }
            | FaviconRasterFailed { id, .. }
            | FaviconPixels { id, .. } => Some(*id),
            ShortcutPressed { item, .. } | ShortcutReleased { item, .. } => Some(*item),
            _ => None,
        }
    }
}

impl PageState {
    fn observe_capture(
        page: &mut Arc<Self>,
        navigation: NavigationPresentationId,
        state: zephium_core::ports::engine::MediaCaptureState,
    ) -> bool {
        // A provisional URL clears navigation, but the committed document
        // can still be capturing until the next presentation takes over.
        if page.capture_navigation != Some(navigation)
            || state.stop_generation < page.capture.stop_generation
            || page.capture == state
        {
            return false;
        }
        Arc::make_mut(page).capture = state;
        true
    }

    fn stopped(&self, creation_failed: bool) -> Self {
        // The engine retires a view whose first navigation failed before
        // commit. Keep the reported cause, but never mask a renderer exit.
        let failed = creation_failed && self.navigation.is_none() && self.failed;
        Self {
            url: self.url.clone(),
            gone: true,
            failed,
            document_error: self.document_error.filter(|_| failed),
            failure: if failed { self.failure } else { None },
            refused: if failed { self.refused.clone() } else { None },
            ..Self::default()
        }
    }
}

#[test]
fn renewed_camera_survives_a_late_stop_in_the_same_document() {
    use zephium_core::ports::engine::{CaptureDeviceState, MediaCaptureState};
    let nav = NavigationPresentationId::from_raw(1);
    let mut page = Arc::new(PageState {
        capture_navigation: Some(nav),
        ..Default::default()
    });
    let mut camera = MediaCaptureState {
        camera: CaptureDeviceState::Active,
        ..Default::default()
    };
    assert!(PageState::observe_capture(&mut page, nav, camera));
    // Both live states may reach the window in a single frame.
    camera.stop_generation = 1;
    assert!(PageState::observe_capture(&mut page, nav, camera));
    let late = MediaCaptureState {
        camera: CaptureDeviceState::Unverified,
        ..Default::default()
    };
    assert!(!PageState::observe_capture(&mut page, nav, late));
    assert_eq!(page.capture, camera);
}

#[test]
fn a_late_stop_from_an_old_document_cannot_hide_a_live_microphone() {
    use zephium_core::ports::engine::{CaptureDeviceState, MediaCaptureState};
    let old = NavigationPresentationId::from_raw(1);
    let current = NavigationPresentationId::from_raw(2);
    let mut page = Arc::new(PageState {
        capture_navigation: Some(current),
        ..Default::default()
    });
    let muted = MediaCaptureState {
        microphone: CaptureDeviceState::Muted,
        ..Default::default()
    };
    assert!(PageState::observe_capture(&mut page, current, muted));
    assert!(!PageState::observe_capture(
        &mut page,
        old,
        Default::default()
    ));
    assert!(page.capture.is_capturing());
    assert!(PageState::observe_capture(
        &mut page,
        current,
        Default::default()
    ));
    assert!(!page.capture.is_capturing());
}

#[test]
fn retiring_an_uncommitted_view_preserves_the_load_error_only_for_creation_failure() {
    let mut page = PageState {
        failed: true,
        failure: Some(NavigationFailureReason::Unreachable),
        ..Default::default()
    };
    let stopped = page.stopped(true);
    assert!(stopped.gone && stopped.failed && !stopped.loading);
    assert_eq!(stopped.failure, Some(NavigationFailureReason::Unreachable));
    assert!(!page.stopped(false).failed);
    page.navigation = Some(NavigationPresentationId::from_raw(1));
    assert!(!page.stopped(true).failed);
}

#[test]
fn a_document_is_called_by_its_file() {
    let name = |url| document_name(url);
    let ends = |url, file: &str| assert_eq!(name(url).as_deref(), Some(file));
    ends(
        "https://example.org/plans/Two%20days.pdf?page=2",
        "Two days.pdf",
    );
    ends("https://example.org/a+b=c&d.PNG", "a+b=c&d.PNG");
    for page in [
        "https://example.org/",
        "https://example.org/pdf",
        "https://example.org/.pdf",
        "https://example.org/index.html",
        "https://example.org/v1.2",
        "nowhere",
    ] {
        assert_eq!(name(page), None, "{page}");
    }
}

#[test]
fn a_page_with_many_icons_is_asked_for_the_best_few_and_the_usual_one() {
    let icon = |n: u32| IconCandidate {
        url: format!("https://images.example/{n}.png"),
        kind: zephium_core::icon::IconKind::Icon,
        side: Some(n),
        scalable: false,
        svg: false,
    };
    let own = "https://mail.example/favicon.ico".to_owned();
    let named = |n: u32| {
        let icons: Vec<_> = (0..n).map(|n| icon(32 + n * 32)).collect();
        named_icons("https://mail.example/inbox?of=me", &icons)
    };
    assert_eq!(named(0), std::slice::from_ref(&own));
    assert_eq!(named(2).len(), 3);
    let many = named(9);
    assert_eq!(many.len(), ICONS_TRIED);
    assert_eq!(many[0], "https://images.example/32.png");
    assert_eq!(many.last(), Some(&own));
    assert!(named_icons("not an address", &[]).is_empty());
}
