//! One profile's native pages. Only the GPUI attachment stays in the window.
mod position;
use super::{Ask, CanvasView, Intent, Queue, Window};
use crate::cards::{CardPages, Search};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;
use zephium_core::ids::{CardId, ItemId, WindowId};
use zephium_core::ports::engine::{
    Engine, EngineEvent, NativeTabAdoption, NavigationFailureReason, NavigationPresentationId,
    NavigationRequestId, TabPreviewTarget, TabPreviewTiming,
};
use zephium_engine::WebviewEngine;
/// A page another page opened, waiting to be given a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Child(pub u64);

/// What pages report.
#[derive(Clone, Debug)]
pub enum PageEvent {
    /// The site's icon, decoded.
    Icon {
        url: String,
        id: CardId,
        icon: image::RgbaImage,
    },
    /// A picture of the page as it was last shown, encoded.
    Picture {
        stage: WindowId,
        navigation: NavigationPresentationId,
        id: CardId,
        bytes: Arc<[u8]>,
    },
    /// A link opened a new page from `opener`.
    Opened {
        opener: CardId,
        child: Child,
        url: String,
    },
    Closed {
        id: CardId,
    },
    /// A site's icon, asked for with the window.
    SiteIcon {
        url: String,
        icon: image::RgbaImage,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageState {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub failed: bool,
    /// Why it could not be shown, when the page's engine said so.
    pub failure: Option<NavigationFailureReason>,
    /// The address that could not be shown, when it isn't the page's own.
    pub refused: Option<String>,
    pub gone: bool,
    pub audible: bool,
    pub navigation: Option<NavigationPresentationId>,
}
#[derive(Clone, Default)]
pub struct PagesView {
    pub revision: u64,
    pub cards: HashMap<CardId, Arc<PageState>>,
}
#[derive(Clone)]
pub struct PageHandle {
    pub item: ItemId,
    pub stage: WindowId,
    pub engine: Arc<WebviewEngine>,
}
/// Probe hidden pages for safe discard above this soft limit.
const VIEW_LIMIT: usize = 10;

pub struct Page {
    scope: zephium_core::product::Scope,
    state: Arc<PageState>,
    pub item: ItemId,
    pub stage: WindowId,

    pub url: String,
    /// The latest navigation the page reported, waiting to be shown.
    pending: Option<NavigationPresentationId>,
    /// The navigation last revealed on screen.
    pub presented: Option<NavigationPresentationId>,
    restore: Option<(String, zephium_core::product::PagePosition)>,
    pub shown: bool,
    /// Frames drawn since it was last shown.
    frames: u8,
    foreground: bool,
    adopted: bool,
    /// A page read without the person's session names its card once, from
    /// the title it first shows, so it reads as itself and not as its site.
    titled: bool,
    used: Instant,
}

struct PendingChild {
    opener: ItemId,
    item: ItemId,
    lease: NativeTabAdoption,
    foreground: bool,
    early: Vec<EngineEvent>,
}

pub struct MainThread {
    pub engine: Arc<WebviewEngine>,
    pub core: CardPages,
    search: Search,
    pub covered: bool,
    /// The check acts as the person in front of the window, whether or not
    /// the system brought it forward.
    held: bool,
    positions: position::Positions,
    crashed: HashSet<CardId>,
    thread: std::marker::PhantomData<*const ()>,
    canvas: Arc<CanvasView>,
    current: super::Feed<CanvasView>,
    queue: Queue,
    pages: HashMap<CardId, Page>,
    items: HashMap<ItemId, CardId>,
    children: HashMap<u64, PendingChild>,
    icons: Vec<tokio::task::JoinHandle<()>>,

    frame: HashSet<CardId>,
    next: u64,
    request: u64,
    refresh: bool,
    pictures: async_channel::Sender<PageEvent>,
}

impl MainThread {
    fn new(
        window: &Window,
        core: CardPages,
        search: Search,
        pictures: async_channel::Sender<PageEvent>,
    ) -> Self {
        Self {
            engine: core.engine(),
            core,
            search,
            covered: false,
            held: false,
            positions: Default::default(),
            crashed: Default::default(),
            thread: Default::default(),
            canvas: window.issued.canvas.clone(),
            current: window.feeds.canvas.clone(),
            queue: window.queue.clone(),
            pages: HashMap::new(),
            items: HashMap::new(),
            children: HashMap::new(),
            icons: Vec::new(),

            frame: HashSet::new(),
            next: 1,
            request: 0,
            refresh: false,
            pictures,
        }
    }

    /// Whether the person is in this window, as the system reports it.
    pub fn set_active(&mut self, active: bool) {
        self.core.active(active || self.held);
    }

    /// Keeps the window counted as in use from now on; only the check does.
    #[cfg(debug_assertions)]
    pub fn hold_active(&mut self) {
        self.held = true;
        self.core.active(true);
    }

    pub fn visibility(&mut self, visible: bool) {
        if !visible && !self.covered {
            self.save_positions();
        }
        self.covered = !visible;
    }
    pub fn resident(&self, id: CardId) -> Option<&Page> {
        self.pages.get(&id).filter(|p| p.scope == self.canvas.scope)
    }
    /// Whether `id` still lives on `stage`, also while another workspace is
    /// shown. The engine attaches a stage once, so its surface stays with it.
    pub fn holds(&self, id: CardId, stage: WindowId) -> bool {
        self.pages.get(&id).is_some_and(|p| p.stage == stage)
    }
    pub fn shown_pages(&self) -> impl Iterator<Item = (CardId, &Page)> {
        self.pages
            .iter()
            .filter(|(_, p)| p.shown)
            .map(|(&id, p)| (id, p))
    }
    pub fn bind(&mut self, window: &Window) {
        if !self.queue.changed.same_channel(&window.queue.changed) {
            return;
        }
        let canvas = &window.issued.canvas;
        if self.canvas.scope != canvas.scope {
            self.frame.clear();
            self.hide_unused();
        }
        // A moved card keeps its native document only within the same partition.
        for (&id, p) in &mut self.pages {
            if canvas.bindings.pages.contains(&id) {
                p.scope = canvas.scope;
            }
        }
        if self.canvas.scope == canvas.scope {
            let removed: Vec<_> = self
                .canvas
                .bindings
                .pages
                .difference(&canvas.bindings.pages)
                .copied()
                .collect();
            for id in removed {
                self.close(id)
            }
        }
        let removed = self
            .pages
            .iter()
            .filter_map(|(&id, p)| {
                (p.scope == canvas.scope
                    && (!canvas.bindings.pages.contains(&id)
                        || self.core.anonymous(id) != canvas.bindings.anonymous.contains(&id)))
                .then_some(id)
            })
            .collect::<Vec<_>>();
        for id in removed {
            self.close(id)
        }
        self.core.bind_cards(canvas.bindings.clone());
        self.canvas = canvas.clone();
        self.positions.bind(window);
        self.publish();
    }
    fn publish(&self) {
        let cards = self
            .pages
            .iter()
            .filter(|(id, p)| {
                p.scope == self.canvas.scope && self.canvas.bindings.pages.contains(id)
            })
            .map(|(&id, p)| (id, p.state.clone()))
            .chain(
                self.crashed
                    .iter()
                    .filter(|id| self.canvas.bindings.pages.contains(id))
                    .map(|&id| {
                        (
                            id,
                            Arc::new(PageState {
                                gone: true,
                                url: self.canvas.addresses.get(&id).cloned().unwrap_or_default(),
                                ..Default::default()
                            }),
                        )
                    }),
            )
            .collect();
        self.queue
            .publish_pages(&self.current, self.canvas.scope, cards);
    }
    fn save(&self, id: CardId) {
        let Some(p) = self.pages.get(&id) else { return };
        if zephium_core::navigation::is_allowed_str(&p.state.url) {
            self.queue.push(
                p.scope,
                None,
                Ask::Edit(Intent::PageChanged {
                    card: id,
                    url: p.state.url.clone(),
                    title: p.state.title.clone(),
                }),
                None,
                true,
            );
        }
    }
    pub fn take_refresh(&mut self) -> bool {
        std::mem::take(&mut self.refresh)
    }

    fn stage(&mut self) -> WindowId {
        self.next += 1;
        self.next
    }

    fn page_of(&self, item: ItemId) -> Option<CardId> {
        self.items.get(&item).copied()
    }

    /// An unsafe page stays resident.
    fn trim(&mut self) {
        if self.pages.len() > VIEW_LIMIT {
            let Some(oldest) = self
                .pages
                .iter()
                .filter(|(id, p)| !p.shown && self.core.discardable(**id))
                .min_by_key(|(_, p)| p.used)
                .map(|(id, _)| *id)
            else {
                return;
            };
            self.sample(oldest);
            self.core.discard(oldest);
        }
    }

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
                    Arc::make_mut(&mut p.state).navigation = Some(navigation);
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
                    self.spawn_icon(async move {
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
                    state.failure = why.or(state.failure);
                    state.refused = at.or(state.refused.take());
                    state.loading = false;
                }
            }
            ViewCreationFailed { id } | Crashed { id } => {
                if let Some(page) = self.page_of(id) {
                    self.forget(page);
                    self.crashed.insert(page);
                    self.refresh = true;
                }
            }
            ProfileProcessExited { ids, .. } => {
                for id in ids {
                    if let Some(page) = self.page_of(id) {
                        self.forget(page);
                        self.crashed.insert(page);
                        self.refresh = true;
                    }
                }
            }
            _ => {}
        }
        self.publish();
        out
    }
    fn title(&mut self, id: CardId, title: String) {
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

    fn matches(&self, id: ItemId, url: &str) -> bool {
        self.page_of(id)
            .and_then(|card| self.pages.get(&card))
            .is_some_and(|p| p.url == url)
    }
    fn spawn_icon(&mut self, task: impl Future<Output = ()> + Send + 'static) {
        self.icons.retain(|h| !h.is_finished());
        if self.icons.len() < 12 {
            self.icons.push(tokio::spawn(task));
        }
    }

    /// Forgets a page whose process went away; it opens again when next shown.
    fn forget(&mut self, page: CardId) {
        self.core.forget(page);
        if let Some(p) = self.pages.remove(&page) {
            self.items.remove(&p.item);
            let _ = self.engine.release_window(p.stage);
        }
    }

    fn ack(&mut self, page: CardId, navigation: NavigationPresentationId, url: &str) {
        let Some(p) = self.pages.get_mut(&page) else {
            return;
        };
        if !self.covered
            && p.shown
            && p.pending == Some(navigation)
            && (p.url == url
                || self.core.anonymous(page) && p.url == crate::cards::runs::page_url(url))
            && self.core.present(page, navigation)
        {
            p.pending = None;
            p.presented = Some(navigation);
            if let Some((expected, position)) = p.restore.take()
                && expected == url
            {
                let _ = self.engine.zoom(
                    p.item,
                    zephium_core::zoom::scale(position.zoom_percent),
                    zephium_core::ports::engine::ZoomRequestId(navigation.into_raw()),
                );
                if position.scroll > 0 {
                    self.engine.restore_map_scroll(
                        p.item,
                        url.to_owned(),
                        navigation,
                        position.scroll,
                    );
                }
            }
        }
    }

    pub fn close_all(&mut self) {
        self.core.stop();
        let ids: Vec<_> = self.pages.keys().copied().collect();
        for id in ids {
            self.close(id);
        }
        self.children.clear();
        for task in self.icons.drain(..) {
            task.abort()
        }
    }
}
fn icon(rgba: Vec<u8>) -> Option<image::RgbaImage> {
    zephium_core::icon::validated_rgba32(&rgba)?;
    image::RgbaImage::from_raw(32, 32, rgba)
}

impl MainThread {
    pub fn save_positions(&mut self) {
        for id in self.pages.keys().copied().collect::<Vec<_>>() {
            self.sample(id);
        }
    }
    pub fn runs(&self) -> Option<crate::cards::runs::Runs> {
        if self.covered {
            return None;
        }
        self.core.runs(self.search.clone())
    }
    pub fn search_pictures(&self) -> Option<zephium_search::Pictures> {
        self.core.search_pictures()
    }
    pub fn search(&self) -> Option<Search> {
        Some(self.search.clone())
    }
    pub fn workflows(
        &self,
        scope: zephium_core::product::Scope,
        card: Option<CardId>,
    ) -> Option<crate::cards::workflows::Workflows> {
        if self.covered || card.is_some_and(|id| !self.presented(id)) {
            return None;
        }
        self.core.workflows(scope, card)
    }
    pub fn downloads(
        &self,
        call: zephium_core::downloads::DownloadCall,
        done: zephium_core::downloads::DownloadCompletion,
    ) -> bool {
        self.core.downloads(call, done)
    }
    pub fn questions(&self) -> Vec<crate::cards::Prompt> {
        self.core.questions()
    }
    pub fn reject(&mut self, child: Child) {
        self.children.remove(&child.0);
    }
    pub fn foreground(&self, id: CardId) -> bool {
        self.pages.get(&id).is_some_and(|p| p.foreground)
    }
    fn open(&mut self, id: CardId, url: &str) -> bool {
        if self.pages.contains_key(&id) {
            return true;
        }
        if self.crashed.contains(&id) {
            return false;
        }

        let Some(item) = self.core.open(id, url) else {
            return false;
        };
        let stage = self.stage();
        self.items.insert(item, id);
        self.pages.insert(
            id,
            Page {
                item,
                stage,
                scope: self.canvas.scope,
                state: Arc::new(PageState {
                    url: self.canvas.addresses.get(&id).cloned().unwrap_or_default(),
                    title: self
                        .canvas
                        .card(id)
                        .map(|c| c.title.clone())
                        .unwrap_or_default(),
                    ..Default::default()
                }),
                url: if self.core.anonymous(id) {
                    crate::cards::runs::page_url(url)
                } else {
                    String::new()
                },
                pending: None,
                presented: None,
                restore: self.positions.restore(id, url),
                shown: false,
                frames: 0,
                foreground: false,
                adopted: false,
                titled: false,
                used: Instant::now(),
            },
        );
        true
    }

    pub fn adopt(&mut self, child: Child, id: CardId) -> bool {
        if !self.canvas.bindings.pages.contains(&id) {
            self.reject(child);
            return false;
        }
        let Some(PendingChild {
            item,
            opener,
            lease,
            foreground,
            early,
        }) = self.children.remove(&child.0)
        else {
            return false;
        };

        if !self.core.adopt(id, opener, item, lease) {
            return false;
        }
        let stage = self.stage();
        self.items.insert(item, id);
        self.pages.insert(
            id,
            Page {
                item,
                stage,
                scope: self.canvas.scope,
                state: Arc::new(PageState {
                    url: self.canvas.addresses.get(&id).cloned().unwrap_or_default(),
                    title: self
                        .canvas
                        .card(id)
                        .map(|c| c.title.clone())
                        .unwrap_or_default(),
                    ..Default::default()
                }),
                url: String::new(),
                pending: None,
                presented: None,
                restore: None,
                shown: false,
                frames: 0,
                foreground,
                adopted: true,
                titled: false,
                used: Instant::now(),
            },
        );
        self.publish();
        self.trim();
        for event in early {
            for event in self.event(event) {
                if self.pictures.try_send(event).is_err() {
                    self.close(id);
                    return false;
                }
            }
        }
        true
    }

    pub fn exists(&self, id: CardId) -> bool {
        self.resident(id).is_some()
    }

    pub fn navigate(&mut self, id: CardId, url: &str) -> bool {
        let Some(item) = self.resident(id).map(|p| p.item) else {
            return false;
        };
        if !zephium_core::navigation::is_allowed_str(url) {
            return false;
        }
        self.core.withdraw(id);
        self.request += 1;
        self.engine
            .navigate(item, url, NavigationRequestId(self.request))
    }

    pub fn back(&mut self, id: CardId) {
        if let Some(item) = self.resident(id).map(|p| p.item) {
            self.core.withdraw(id);
            let _ = self.engine.go_back(item);
        }
    }

    pub fn forward(&mut self, id: CardId) {
        if let Some(item) = self.resident(id).map(|p| p.item) {
            self.core.withdraw(id);
            let _ = self.engine.go_forward(item);
        }
    }

    pub fn reload(&mut self, id: CardId) {
        if !self.canvas.bindings.pages.contains(&id) {
            return;
        }
        self.crashed.remove(&id);
        self.publish();
        if let Some(item) = self.resident(id).map(|p| p.item) {
            self.core.withdraw(id);
            let _ = self.engine.reload(item);
        }
    }

    /// Stops loading; what has come stays.
    pub fn stop(&mut self, id: CardId) {
        if let Some(item) = self.resident(id).map(|p| p.item) {
            let _ = self.engine.stop(item);
        }
    }

    /// What is done with the page: words found in it, its size, its sound.
    pub fn tools(&self, id: CardId) -> Option<crate::page_tools::PageFeed> {
        self.resident(id)?;
        self.core.page_feed(id)
    }

    /// Asks for the document that is on screen, never for one behind it.
    pub fn ask_page(
        &mut self,
        id: CardId,
        ask: crate::page_tools::PageAsk,
    ) -> crate::owner::Result<()> {
        let shown = self.resident(id).and_then(|p| p.presented);
        self.core
            .page_ask(id, shown.ok_or(crate::owner::STALE)?, ask)
    }

    fn close(&mut self, id: CardId) {
        self.crashed.remove(&id);
        if let Some(p) = self.pages.remove(&id) {
            self.items.remove(&p.item);
            self.children.retain(|_, c| c.opener != p.item);
            self.core.close(id);
            let _ = self.engine.release_window(p.stage);
        } else {
            self.core.close(id)
        }
    }

    pub fn capture(&mut self, id: CardId) -> bool {
        let Some(p) = self.resident(id) else {
            return false;
        };
        let Some(navigation) = p.presented else {
            return false;
        };
        if !p.shown || p.url.is_empty() {
            return false;
        }
        let tx = self.pictures.clone();
        let stage = p.stage;
        self.engine.capture_tab_preview(
            TabPreviewTarget {
                scroll_y: 0,
                window: p.stage,
                id: p.item,
                url: p.url.clone(),
                navigation: Some(navigation),
                timing: TabPreviewTiming::BeforeLayout,
            },
            Box::new(move |bytes| {
                if let Some(bytes) = bytes {
                    let _ = tx.try_send(PageEvent::Picture {
                        stage,
                        navigation,
                        id,
                        bytes: bytes.into(),
                    });
                }
            }),
        );
        true
    }

    pub fn presented(&self, id: CardId) -> bool {
        self.pages.get(&id).is_some_and(|p| {
            p.shown && p.frames >= 2 && p.presented.is_some() && p.pending.is_none()
        })
    }

    pub fn begin_place(&mut self) {
        self.frame.clear();
    }

    pub fn placed(&mut self) {
        if self.covered {
            return;
        }
        self.hide_unused();
    }
    fn hide_unused(&mut self) {
        for (id, p) in &mut self.pages {
            if p.shown && !self.frame.contains(id) {
                self.positions.sample(&self.engine, *id, p);
                p.shown = false;
                p.frames = 0;
                self.core.show(*id, false);
            }
        }
        self.trim();
    }

    pub fn fetch_icon(&mut self, url: &str) {
        self.find_icon(url, true)
    }
    /// The icon kept from an earlier visit, without asking the site.
    pub fn stored_icon(&mut self, url: &str) {
        self.find_icon(url, false)
    }
    fn find_icon(&mut self, url: &str, ask: bool) {
        let icons = self.core.icons.clone();
        let tx = self.pictures.clone();
        let url = url.to_owned();
        self.spawn_icon(async move {
            let found = if ask {
                icons.load(&url).await
            } else {
                icons.stored(&url).await
            };
            if let Some(rgba) = found
                && let Some(icon) = icon(rgba)
            {
                let _ = tx.try_send(PageEvent::SiteIcon { url, icon });
            }
        })
    }
}

impl Window {
    pub fn main_thread(
        &self,
        core: CardPages,
        search: Search,
        pictures: async_channel::Sender<PageEvent>,
    ) -> anyhow::Result<MainThread> {
        anyhow::ensure!(
            core.profile() == self.issued.canvas.scope.profile,
            "Page profile mismatch"
        );
        let mut main = MainThread::new(self, core, search, pictures);
        main.bind(self);
        if let Some(runs) = main.core.profile_runs(main.search.clone()) {
            self.runs.install(runs, main.core.ready.clone());
        }
        Ok(main)
    }
    fn owns(&self, main: &MainThread, id: CardId) -> bool {
        self.queue.changed.same_channel(&main.queue.changed)
            && self.issued.canvas.scope == main.canvas.scope
            && self.issued.canvas.bindings.pages.contains(&id)
    }
    pub fn visible(&self, main: &mut MainThread, wanted: &[CardId]) {
        for &id in wanted.iter().take(3) {
            if self.owns(main, id)
                && let Some(url) = self.issued.canvas.addresses.get(&id)
            {
                main.open(id, url);
            }
        }
        main.publish();
    }
    pub fn page(&self, main: &MainThread, id: CardId) -> Option<PageHandle> {
        if !self.owns(main, id) {
            return None;
        }
        let p = main.resident(id)?;
        Some(PageHandle {
            engine: main.engine.clone(),
            stage: p.stage,
            item: p.item,
        })
    }
    pub fn shown(&self, main: &mut MainThread, drawn: &[(CardId, NavigationPresentationId)]) {
        for &(id, nav) in drawn {
            if self.owns(main, id)
                && let Some(state) = self.issued.pages.cards.get(&id)
                && state.navigation == Some(nav)
            {
                main.ack(id, nav, &state.url);
            }
        }
    }
}
impl MainThread {
    pub fn placed_page(&mut self, id: CardId) {
        if let Some(p) = self.pages.get_mut(&id)
            && p.scope == self.canvas.scope
            && self.frame.len() < 3
        {
            self.core.show(id, true);
            p.shown = true;
            p.used = Instant::now();
            self.frame.insert(id);
        }
    }
    pub fn frame(&mut self, drawn: &mut Vec<(CardId, NavigationPresentationId)>) -> bool {
        if self.covered {
            return false;
        }
        let mut refresh = false;
        for (&id, p) in self.pages.iter_mut().filter(|(_, p)| p.shown) {
            if p.frames < 2 {
                p.frames += 1;
                refresh = true;
            }
            if let Some(nav) = p.pending {
                drawn.push((id, nav))
            }
        }
        refresh
    }
}
