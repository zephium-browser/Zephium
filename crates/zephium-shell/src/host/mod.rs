//! Live pages over the engine: one stage per page, placed where the shell asks.

#[cfg(all(debug_assertions, feature = "check-app"))]
mod check;
pub mod dispatch;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
pub mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
pub mod platform;
mod position;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Instant;

use gpui::{AnyElement, App, Bounds, FocusHandle, IntoElement, Pixels, Window};
use zephium_core::geometry::Rect;
use zephium_core::ids::{ItemId, WindowId};
use zephium_core::ports::engine::{
    Engine, EngineEvent, NativeTabAdoption, NavigationPresentationId, NavigationRequestId,
    Shortcut, TabPreviewTarget, TabPreviewTiming,
};
use zephium_engine::WebviewEngine;
use zephium_host::cards::{Answer, CardPages, Prompt, Search, Ticket};
use zephium_page_surface::{PageSurface, Placement, Surface};
use zephium_shell::actions::*;
use zephium_shell::media;
use zephium_shell::pages::{CardId, Child, Live as Place, PageEvent, Pages};
use zephium_shell::Command;

/// Probe hidden pages for safe discard above this soft limit.
const VIEW_LIMIT: usize = 10;

struct Page {
    item: ItemId,
    stage: WindowId,
    surface: Option<Surface>,
    url: String,
    /// The latest navigation the page reported, waiting to be shown.
    pending: Option<NavigationPresentationId>,
    /// The navigation last revealed on screen.
    presented: Option<NavigationPresentationId>,
    restore: Option<(String, zephium_core::product::PagePosition)>,
    shown: bool,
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

pub struct Host {
    engine: Arc<WebviewEngine>,
    pub core: CardPages,
    search: Search,
    covered: bool,
    /// The check acts as the person in front of the window, whether or not
    /// the system brought it forward.
    held: bool,
    positions: position::Positions,
    crashed: HashSet<CardId>,
    me: Weak<RefCell<Host>>,
    pages: HashMap<CardId, Page>,
    items: HashMap<ItemId, CardId>,
    children: HashMap<u64, PendingChild>,
    icons: Vec<tokio::task::JoinHandle<()>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    frozen: Option<Vec<zephium_shell::check::Frame>>,
    frame: HashSet<CardId>,
    next: u64,
    request: u64,
    refresh: bool,
    pictures: async_channel::Sender<PageEvent>,
}

impl Host {
    pub fn new(
        core: CardPages,
        search: Search,
        pictures: async_channel::Sender<PageEvent>,
    ) -> Rc<RefCell<Self>> {
        let host = Rc::new(RefCell::new(Self {
            engine: core.engine(),
            core,
            search,
            covered: false,
            held: false,
            positions: Default::default(),
            crashed: Default::default(),
            me: Weak::new(),
            pages: HashMap::new(),
            items: HashMap::new(),
            children: HashMap::new(),
            icons: Vec::new(),
            #[cfg(all(debug_assertions, feature = "check-app"))]
            frozen: None,
            frame: HashSet::new(),
            next: 1,
            request: 0,
            refresh: false,
            pictures,
        }));
        host.borrow_mut().me = Rc::downgrade(&host);
        host
    }

    /// The keys a page keeps for the shell on Windows.
    pub fn shortcuts(&self) {
        let key = |id: &str, k: u32, shift: bool| Shortcut {
            id: id.into(),
            ctrl: true,
            shift,
            alt: false,
            key: k,
        };
        self.engine.set_shortcuts(vec![
            key("field", u32::from(b'L'), false),
            key("new", u32::from(b'T'), false),
            key("close", u32::from(b'W'), false),
            key("sidebar", 0xDC, false),
            key("downloads", u32::from(b'J'), false),
            key("recent", 0x09, false),
            key("reload", u32::from(b'R'), false),
        ]);
    }

    pub fn command(name: &str) -> Option<Command> {
        Some(match name {
            "field" => Command::Field,
            "new" => Command::New,
            "close" => Command::Close,
            "sidebar" => Command::Sidebar,
            "downloads" => Command::Downloads,
            "recent" => Command::Recent,
            "reload" => Command::Reload,
            _ => return None,
        })
    }

    /// Whether the person is in this window, as the system reports it.
    pub fn set_active(&mut self, active: bool) {
        self.core.active(active || self.held);
    }

    /// Keeps the window counted as in use from now on; only the check does.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub fn hold_active(&mut self) {
        self.held = true;
        self.core.active(true);
    }

    pub fn visibility(&mut self, visible: bool) {
        if !visible && !self.covered {
            self.save_positions();
        }
        self.covered = !visible;
        // A cover changes native visibility only. Keep the last placed set,
        // frame count and exact presentation acknowledgement through it.
        for p in self.pages.values_mut().filter(|p| p.shown) {
            if let Some(surface) = &mut p.surface {
                let _ = if visible {
                    surface.show()
                } else {
                    surface.hide()
                };
            }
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
        if self.pages.len() >= VIEW_LIMIT {
            let Some(oldest) = self
                .pages
                .iter()
                .filter(|(_, p)| !p.shown)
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
            return vec![PageEvent::Gone { id }];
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
                    out.push(PageEvent::Address { id: page, url });
                }
            }
            TitleChanged { id, title } => {
                if let Some(page) = self.page_of(id) {
                    if !self.core.anonymous(page) {
                        out.push(PageEvent::Title { id: page, title });
                    } else if !title.trim().is_empty()
                        // What the engine says for a page with no title.
                        && title != "Untitled"
                        && let Some(p) = self.pages.get_mut(&page)
                        && !p.titled
                    {
                        p.titled = true;
                        out.push(PageEvent::Title { id: page, title });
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
                }
            }
            LoadingChanged { id, loading } => {
                if let Some(page) = self.page_of(id) {
                    out.push(PageEvent::Loading { id: page, loading });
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
                if let Some(page) = self.page_of(id) {
                    out.push(PageEvent::History {
                        id: page,
                        back: can_go_back,
                        forward: can_go_forward,
                    });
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
                    out.push(PageEvent::Icon { id: page, icon })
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
                            let _ = tx.try_send(PageEvent::Icon { id: page, icon });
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
                if let Some(opener) = self.page_of(id)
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
                if let Some(opener) = self.page_of(id) {
                    out.push(PageEvent::Opened {
                        opener,
                        child: Child(0),
                        url,
                    });
                }
            }
            NativeTabCloseRequested { id } => {
                if let Some(page) = self.page_of(id)
                    && self.pages.get(&page).is_some_and(|p| p.adopted)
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
                if let Some(page) = self.page_of(id) {
                    out.push(PageEvent::Failed {
                        id: page,
                        reason: "Could not load this page",
                    });
                }
            }
            ViewCreationFailed { id } | Crashed { id } => {
                if let Some(page) = self.page_of(id) {
                    self.forget(page);
                    self.crashed.insert(page);
                    out.push(PageEvent::Crashed { id: page });
                }
            }
            ProfileProcessExited { ids, .. } => {
                for id in ids {
                    if let Some(page) = self.page_of(id) {
                        self.forget(page);
                        self.crashed.insert(page);
                        out.push(PageEvent::Crashed { id: page });
                    }
                }
            }
            _ => {}
        }
        out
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
            && p.url == url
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
fn icon(rgba: Vec<u8>) -> Option<Arc<gpui::RenderImage>> {
    zephium_core::icon::validated_rgba32(&rgba)?;
    Some(Arc::new(media::render(image::RgbaImage::from_raw(
        32, 32, rgba,
    )?)))
}

fn rect(b: Bounds<Pixels>) -> Rect {
    Rect::new(
        f64::from(f32::from(b.origin.x)),
        f64::from(f32::from(b.origin.y)),
        f64::from(f32::from(b.size.width)),
        f64::from(f32::from(b.size.height)),
    )
}

impl Pages for Host {
    fn bind_positions(&mut self, product: &zephium_shell::model::Product) {
        self.positions.bind(product);
    }
    fn save_positions(&mut self) {
        for id in self.pages.keys().copied().collect::<Vec<_>>() {
            self.sample(id);
        }
    }
    fn bind_cards(&self, window: zephium_host::cards::runs::Window) {
        self.core.bind_cards(window)
    }
    fn runs(&self) -> Option<zephium_host::cards::runs::Runs> {
        if self.covered {
            return None;
        }
        self.core.runs(self.search.clone())
    }
    fn product(&self) -> Option<zephium_host::product::ProductService> {
        Some(self.core.product())
    }
    fn search_pictures(&self) -> Option<zephium_search::Pictures> {
        self.core.search_pictures()
    }
    fn search(&self) -> Option<Search> {
        Some(self.search.clone())
    }
    fn workflows(
        &self,
        scope: zephium_core::product::Scope,
        card: Option<CardId>,
    ) -> Option<zephium_host::cards::workflows::Workflows> {
        if self.covered || card.is_some_and(|id| !self.presented(id)) {
            return None;
        }
        self.core.workflows(scope, card)
    }
    fn downloads(
        &self,
        call: zephium_core::downloads::DownloadCall,
        done: zephium_core::downloads::DownloadCompletion,
    ) -> bool {
        self.core.downloads(call, done)
    }
    fn questions(&self) -> Vec<Prompt> {
        self.core.questions()
    }
    fn answer(&mut self, ticket: Ticket, answer: Answer) -> bool {
        // The check can accept a real script dialog. All other affirmative
        // paths use shell-only tickets that never reach the native host.
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if std::env::args_os().any(|a| a == "--check-app")
            && !matches!(answer, Answer::Deny)
            && !self.core.questions().iter().any(|q| {
                q.ticket == ticket
                    && matches!(
                        q.question,
                        zephium_shell::pages::Question::Panel(
                            zephium_shell::pages::Panel::Dialog { .. }
                        )
                    )
            })
        {
            println!("FAIL unexpected native prompt");
            return self.core.answer(ticket, Answer::Deny);
        }
        self.core.answer(ticket, answer)
    }
    fn reject(&mut self, child: Child) {
        self.children.remove(&child.0);
    }
    fn foreground(&self, id: CardId) -> bool {
        self.pages.get(&id).is_some_and(|p| p.foreground)
    }
    fn open(&mut self, id: CardId, url: &str) -> bool {
        if self.pages.contains_key(&id) {
            return true;
        }
        if self.crashed.contains(&id) {
            return false;
        }
        self.trim();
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
                surface: None,
                url: if self.core.anonymous(id) {
                    zephium_host::cards::runs::page_url(url)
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

    fn adopt(&mut self, child: Child, id: CardId) -> bool {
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
        self.trim();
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
                surface: None,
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

    fn exists(&self, id: CardId) -> bool {
        self.pages.contains_key(&id)
    }

    fn navigate(&mut self, id: CardId, url: &str) -> bool {
        let Some(p) = self.pages.get(&id) else {
            return false;
        };
        if !zephium_core::navigation::is_allowed_str(url) {
            return false;
        }
        self.core.withdraw(id);
        self.request += 1;
        self.engine
            .navigate(p.item, url, NavigationRequestId(self.request))
    }

    fn back(&mut self, id: CardId) {
        if let Some(p) = self.pages.get(&id) {
            self.core.withdraw(id);
            let _ = self.engine.go_back(p.item);
        }
    }

    fn forward(&mut self, id: CardId) {
        if let Some(p) = self.pages.get(&id) {
            self.core.withdraw(id);
            let _ = self.engine.go_forward(p.item);
        }
    }

    fn reload(&mut self, id: CardId) {
        self.crashed.remove(&id);
        if let Some(p) = self.pages.get(&id) {
            self.core.withdraw(id);
            let _ = self.engine.reload(p.item);
        }
    }

    fn close(&mut self, id: CardId) {
        self.crashed.remove(&id);
        if let Some(mut p) = self.pages.remove(&id) {
            self.items.remove(&p.item);
            if let Some(s) = p.surface.as_mut() {
                let _ = s.hide();
            }
            self.children.retain(|_, c| c.opener != p.item);
            self.core.close(id);
            let _ = self.engine.release_window(p.stage);
        } else {
            self.core.close(id)
        }
    }

    fn capture(&mut self, id: CardId) -> bool {
        let Some(p) = self.pages.get(&id) else {
            return false;
        };
        let Some(navigation) = p.presented else {
            return false;
        };
        if !p.shown || p.url.is_empty() {
            return false;
        }
        let tx = self.pictures.clone();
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
                        id,
                        bytes: bytes.into(),
                    });
                }
            }),
        );
        true
    }

    fn presented(&self, id: CardId) -> bool {
        self.pages.get(&id).is_some_and(|p| {
            p.shown && p.frames >= 2 && p.presented.is_some() && p.pending.is_none()
        })
    }

    fn begin_place(&mut self) {
        self.frame.clear();
    }

    fn place(
        &mut self,
        id: CardId,
        live: Place,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let engine = self.engine.clone();
        let p = self.pages.get_mut(&id)?;
        if p.surface.is_none() {
            let surface = Surface::attach(engine, p.stage, p.item, window, cx).ok()?;
            surface.reserve::<FocusField>();
            surface.reserve::<NewPage>();
            surface.reserve::<CloseCard>();
            surface.reserve::<ToggleSidebar>();
            surface.reserve::<NextRecent>();
            surface.reserve::<PreviousRecent>();
            surface.reserve::<Reload>();
            surface.reserve::<GoBack>();
            surface.reserve::<GoForward>();
            p.surface = Some(surface);
        }
        let surface = p.surface.as_mut()?;
        let placement = Placement {
            bounds: rect(live.bounds),
            clip: rect(live.clip),
            radius: f64::from(live.radius),
            scale: f64::from(live.scale),
            order: live.order,
        };
        if surface
            .place(placement, window)
            .and_then(|_| {
                if self.covered {
                    surface.hide()
                } else {
                    surface.show()
                }
            })
            .is_err()
        {
            return None;
        }
        self.core.show(id, true);
        p.shown = true;
        p.used = Instant::now();
        self.frame.insert(id);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if let Some(frames) = &self.frozen {
            let frame = frames
                .iter()
                .find(|f| f.id == id && Some(f.navigation) == p.presented)?;
            frame.painted.set(true);
            return Some(zephium_shell::pages::picture_element(
                live,
                Some(&frame.pixels),
            ));
        }
        surface.element().map(|(_, el)| el.into_any_element())
    }

    fn placed(&mut self) {
        if self.covered {
            return;
        }
        for (id, p) in &mut self.pages {
            if p.shown && !self.frame.contains(id) {
                self.positions.sample(&self.engine, *id, p);
                p.shown = false;
                p.frames = 0;
                if let Some(s) = p.surface.as_mut() {
                    let _ = s.hide();
                }
                self.core.show(*id, false);
            }
        }
    }

    fn end_frame(&mut self, window: &mut Window, _: &mut App) {
        if self.covered {
            return;
        }
        for p in self.pages.values_mut().filter(|p| p.shown && p.frames < 2) {
            p.frames += 1;
            // The canvas reuses its last layout until something changes, so
            // it has to be asked to look at the page again.
            window.on_next_frame(|window, _| window.refresh());
        }
        // A page shows a new document only once it is on screen: acknowledge
        // in the following display turn, after this frame is drawn.
        for (id, p) in &self.pages {
            if !p.shown || !window.is_visible() {
                continue;
            }
            if let Some(navigation) = p.pending {
                let (me, id, url) = (self.me.clone(), *id, p.url.clone());
                window.on_next_frame(move |window, _| {
                    if let Some(host) = me.upgrade() {
                        host.borrow_mut().ack(id, navigation, &url);
                    }
                    window.refresh();
                });
            }
        }
    }

    fn focus(&mut self, id: CardId, window: &mut Window, cx: &mut App) {
        if let Some(s) = self.pages.get(&id).and_then(|p| p.surface.as_ref()) {
            s.focus(window, cx);
        }
    }

    #[cfg(target_os = "macos")]
    fn undo(&mut self, redo: bool) -> bool {
        platform::undo_in_page(redo)
    }

    fn blur(&mut self, id: CardId, to: &FocusHandle, window: &mut Window, cx: &mut App) {
        match self.pages.get(&id).and_then(|p| p.surface.as_ref()) {
            Some(s) => s.blur(to, window, cx),
            None => to.focus(window, cx),
        }
    }

    fn overlays(&mut self, regions: &[Bounds<Pixels>]) {
        let regions: Vec<Rect> = regions.iter().map(|b| rect(*b)).collect();
        for p in self.pages.values().filter(|p| p.shown) {
            if let Some(s) = &p.surface {
                s.overlays(&regions);
            }
        }
    }

    fn fetch_icon(&mut self, url: &str) {
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if std::env::args_os().any(|arg| arg == "--check-app")
            && std::env::var_os("ZEPHIUM_CHECK_LIVE_ONLY").is_none()
        {
            return;
        }
        let icons = self.core.icons.clone();
        let tx = self.pictures.clone();
        let url = url.to_owned();
        self.spawn_icon(async move {
            if let Some(rgba) = icons.load(&url).await
                && let Some(icon) = icon(rgba)
            {
                let _ = tx.try_send(PageEvent::SiteIcon { url, icon });
            }
        })
    }

    fn live_limit(&self) -> usize {
        2
    }
}
