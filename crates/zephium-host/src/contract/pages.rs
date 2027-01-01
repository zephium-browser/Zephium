//! One profile's native pages. Only the GPUI attachment stays in the window.
mod events;
mod extensions;
mod position;
#[cfg(target_os = "macos")]
mod unopenable;
use super::{Ask, CanvasView, Intent, Queue, Window};
use crate::cards::{CardPages, Search};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;
use zephium_core::geometry::Rect;
use zephium_core::ids::{CardId, ItemId, WindowId};
use zephium_core::ports::engine::{
    Engine, EngineEvent, NativeDispatch, NativeTabAdoption, NavigationFailureReason,
    NavigationPresentationId, NavigationRequestId, TabPreviewTarget, TabPreviewTiming,
};
pub use zephium_engine::page_reader::{PagePointed, PagePointedKind};
use zephium_engine::WebviewEngine;
/// A page another page opened, waiting to be given a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Child(pub u64);

/// A shared allocation. Native captures keep their reservation through
/// delivery and decoding, including when a newer capture overtakes them.
#[derive(Clone)]
pub struct PictureBytes(Arc<Capture>);
struct Capture {
    bytes: Vec<u8>,
    _permit: Option<tokio::sync::OwnedSemaphorePermit>,
}
impl PictureBytes {
    fn reserve(bytes: Vec<u8>, budget: Arc<tokio::sync::Semaphore>) -> Option<Self> {
        let permit = budget
            .try_acquire_many_owned(bytes.capacity().try_into().ok()?)
            .ok()?;
        Some(Self(Arc::new(Capture {
            bytes,
            _permit: Some(permit),
        })))
    }
}
impl std::fmt::Debug for PictureBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PictureBytes")
            .field("len", &self.0.bytes.len())
            .finish()
    }
}
impl AsRef<[u8]> for PictureBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0.bytes
    }
}
impl From<Vec<u8>> for PictureBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Arc::new(Capture {
            bytes,
            _permit: None,
        }))
    }
}

/// A page with words marked on it.
pub struct AtLine {
    pub picture: Vec<u8>,
    /// How wide and high the page is in view, and the left, top, right and
    /// bottom of the words in that.
    pub place: [u32; 6],
}

/// What pages report.
#[derive(Clone, Debug)]
pub enum PageEvent {
    Document(
        CardId,
        u64,
        Result<crate::documents::Opened, crate::documents::Problem>,
    ),
    Notification {
        card: CardId,
        item: ItemId,
        navigation: NavigationPresentationId,
        serial: u64,
        notice: Option<zephium_core::ports::engine::PageNotice>,
    },
    ExtensionAccess(Box<zephium_core::ports::engine::WebExtensionAccessRequest>),
    ExtensionFailed,
    ExtensionOpen {
        request: zephium_core::extensions::ExtensionBrowserRequestId,
        /// The extension that asked; none for a sign-in of ours.
        by: Option<Arc<str>>,
        opener: Option<CardId>,
        address: Arc<str>,
        active: bool,
    },
    ExtensionShow(zephium_core::extensions::ExtensionBrowserRequestId, CardId),
    ExtensionClose(zephium_core::extensions::ExtensionBrowserRequestId, CardId),
    ExtensionMove(
        zephium_core::extensions::ExtensionBrowserRequestId,
        Vec<CardId>,
        Option<CardId>,
    ),
    /// Zephium's own button on the store's page of this extension.
    StorePressed(CardId, String),
    /// The person pressed the shortcut an extension gave its button.
    ExtensionShortcut(zephium_core::ids::ExtensionInstallId),
    AskAbout {
        id: CardId,
    },
    /// The key in a sign-in field was pressed.
    Passwords {
        id: CardId,
    },
    /// The video's own window was asked to go back to its page.
    MediaReturn {
        id: CardId,
    },
    /// A document the viewer shows nothing of.
    Unopenable {
        id: CardId,
        navigation: NavigationPresentationId,
    },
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
        bytes: PictureBytes,
    },
    /// A link opened a new page from `opener`.
    Opened {
        opener: CardId,
        foreground: bool,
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

/// One thing on a page that the person pointed at.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointed {
    /// What it is, in a few words.
    pub label: String,
    pub text: String,
    /// How the page itself finds it.
    pub selector: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageState {
    pub document_error: Option<crate::documents::Problem>,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub failed: bool,
    pub can_continue: bool,
    /// Why it could not be shown, when the page's engine said so.
    pub failure: Option<NavigationFailureReason>,
    /// The address that could not be shown, when it isn't the page's own.
    pub refused: Option<String>,
    pub gone: bool,
    pub audible: bool,
    pub capture: zephium_core::ports::engine::MediaCaptureState,
    pub capture_navigation: Option<NavigationPresentationId>,
    pub capture_site: Option<String>,
    /// Turned silent, by hand, by its app or by an extension. It still plays.
    pub muted: bool,
    /// Something on it asks for the whole screen, and the window has to give
    /// it. Never set where the page's engine has a window of its own for that.
    pub fills_screen: bool,
    /// Two requests can come from the same page between window frames.
    pub screen_request: u64,
    pub navigation: Option<NavigationPresentationId>,
}
impl PageState {
    /// An exception always names the very address the lists refused.
    pub fn list_stop(&self) -> Option<&str> {
        if !self.can_continue
            || self.loading
            || self.gone
            || !self.failed
            || !matches!(self.failure, Some(NavigationFailureReason::Blocked(_)))
        {
            return None;
        }
        let address = self.refused.as_deref()?;
        let url = url::Url::parse(address).ok()?;
        (matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && zephium_core::navigation::is_allowed(&url))
        .then_some(address)
    }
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

pub(crate) type AppViews =
    tokio::sync::watch::Sender<Arc<super::BTreeMap<super::ResourceId, bool>>>;

struct AppLease(AppViews, super::ResourceId);

impl AppLease {
    fn acquire(views: &AppViews, id: super::ResourceId) -> Option<Self> {
        views
            .send_if_modified(|live| {
                if live.contains_key(&id) {
                    return false;
                }
                Arc::make_mut(live).insert(id, false);
                true
            })
            .then(|| Self(views.clone(), id))
    }
    fn sound(&self, audible: bool) {
        self.0.send_if_modified(|live| {
            if live.get(&self.1) == Some(&audible) {
                return false;
            }
            Arc::make_mut(live).insert(self.1, audible);
            true
        });
    }
}
impl Drop for AppLease {
    fn drop(&mut self) {
        self.0.send_modify(|live| {
            Arc::make_mut(live).remove(&self.1);
        });
    }
}

#[test]
fn one_native_app_per_profile_until_the_view_retires() {
    let views = AppViews::default();
    let id = super::ResourceId::generate();
    let lease = AppLease::acquire(&views, id).unwrap();
    lease.sound(true);
    assert_eq!(views.borrow().get(&id), Some(&true));
    assert!(AppLease::acquire(&views, id).is_none());
    let private = AppViews::default();
    let _other = AppLease::acquire(&private, id).unwrap();
    assert_eq!(private.borrow().get(&id), Some(&false));
    drop(lease);
    assert!(views.borrow().is_empty());
    assert!(AppLease::acquire(&views, id).is_some());
}

#[derive(Default)]
struct Playback {
    title: String,
    playing: bool,
}

#[cfg(windows)]
fn pressure_priority(
    used: Instant,
    shown: bool,
    playing: bool,
    rank: Option<bool>,
) -> Option<(bool, Instant)> {
    if shown || playing {
        return None;
    }
    Some((rank?, used))
}

#[cfg(windows)]
#[test]
fn pressure_keeps_protected_pages_and_orders_the_rest_by_last_use() {
    let now = Instant::now();
    let old = now - std::time::Duration::from_secs(30);
    let mut due = [
        pressure_priority(now, false, false, Some(false)),
        pressure_priority(old, true, false, Some(false)),
        pressure_priority(old, false, true, Some(false)),
        pressure_priority(old, false, false, None),
        pressure_priority(old, false, false, Some(true)),
        pressure_priority(old, false, false, Some(false)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    due.sort_unstable();
    assert_eq!(due, [(false, old), (false, now), (true, old)]);
}

pub struct Page {
    document: Option<crate::documents::Opened>,
    /// The look for a document that shows nothing, while one goes on.
    #[cfg(target_os = "macos")]
    look: Option<unopenable::Look>,
    playback: Playback,
    /// Where its icon may be, best first, while none has been drawn.
    named_icons: Vec<String>,
    app: Option<AppLease>,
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
    /// Where it was when its title last came.
    titled_at: String,
    used: Instant,
}

impl Page {
    pub fn playback(&self) -> Option<(&str, bool)> {
        let title = &self.playback.title;
        (!title.is_empty() || self.state.audible).then(|| {
            (
                if !self.state.title.is_empty() {
                    self.state.title.as_str()
                } else if !title.is_empty() {
                    title.as_str()
                } else {
                    "Media"
                },
                self.playback.playing || self.state.audible,
            )
        })
    }

    pub fn state_navigation(&self) -> Option<NavigationPresentationId> {
        self.state.navigation
    }
    pub fn capture_navigation(&self) -> Option<NavigationPresentationId> {
        self.state.capture_navigation
    }
    pub fn capture_site(&self) -> Option<&str> {
        self.state.capture_site.as_deref()
    }
    pub fn capture_title(&self) -> &str {
        &self.state.title
    }
    pub fn devices(&self) -> zephium_core::ports::engine::MediaCaptureState {
        self.state.capture
    }
    pub fn location(&self) -> (zephium_core::product::Scope, Option<super::ResourceId>) {
        (self.scope, self.app.as_ref().map(|lease| lease.1))
    }

    /// Nothing of a page is in the window before its document is. Until then
    /// its place is drawn by the window itself.
    #[cfg(debug_assertions)]
    pub fn has_come(&self) -> bool {
        self.presented.is_some() || self.pending.is_some()
    }

    #[cfg(debug_assertions)]
    pub fn presentation_status(&self) -> String {
        format!(
            "shown={} frames={} presented={:?} pending={:?} loading={} failed={}",
            self.shown,
            self.frames,
            self.presented,
            self.pending,
            self.state.loading,
            self.state.failed
        )
    }

    /// Move the document only after both the issued canvas and the live
    /// partition binding have accepted it. Discard its old surface identity.
    fn transfer(
        source: &mut HashMap<CardId, Self>,
        target: &mut HashMap<CardId, Self>,
        id: CardId,
        scope: zephium_core::product::Scope,
        admit: impl FnOnce() -> bool,
    ) -> Option<(ItemId, WindowId)> {
        if source.get(&id)?.scope.profile != scope.profile || target.contains_key(&id) || !admit() {
            return None;
        }
        let mut page = source.remove(&id)?;
        let old = (page.item, page.stage);
        page.stage = crate::door::window_id();
        page.scope = scope;
        page.shown = false;
        page.foreground = false;
        page.frames = 0;
        target.insert(id, page);
        Some(old)
    }
}

struct PendingChild {
    opener: ItemId,
    item: ItemId,
    lease: NativeTabAdoption,
    foreground: bool,
    early: Vec<EngineEvent>,
}

const CAPTURE_BYTES: usize = 12 << 20;

pub struct MainThread {
    reading: HashMap<CardId, (u64, tokio::task::JoinHandle<()>)>,
    ready: HashMap<CardId, crate::documents::Opened>,
    sealed: bool,
    pub engine: Arc<WebviewEngine>,
    pub core: CardPages,
    extensions: extensions::Actions,
    search: Search,
    app_views: AppViews,
    looks: (
        crate::owner::Line<crate::looks::LookAsk>,
        crate::owner::Feed<crate::looks::LookState>,
    ),
    pub covered: bool,
    /// The check acts as the person in front of the window, whether or not
    /// the system brought it forward.
    held: bool,
    positions: position::Positions,
    stopped: HashMap<CardId, Arc<PageState>>,
    /// Turned silent by hand. A page that rests comes back silent.
    muted: std::collections::HashSet<CardId>,
    thread: std::marker::PhantomData<*const ()>,
    canvas: Arc<CanvasView>,
    current: super::Feed<CanvasView>,
    runs: Option<super::Feed<super::RunsView>>,
    pub(super) queue: Queue,
    pages: HashMap<CardId, Page>,
    items: HashMap<ItemId, CardId>,
    children: HashMap<u64, PendingChild>,
    icons: Vec<(Option<CardId>, tokio::task::JoinHandle<()>)>,

    frame: HashSet<CardId>,
    next: u64,
    request: u64,
    refresh: bool,
    pictures: async_channel::Sender<PageEvent>,
    picture_bytes: Arc<tokio::sync::Semaphore>,
}

impl MainThread {
    fn new(
        window: &Window,
        core: CardPages,
        search: Search,
        pictures: async_channel::Sender<PageEvent>,
    ) -> Self {
        Self {
            sealed: false,
            reading: Default::default(),
            ready: Default::default(),
            extensions: Default::default(),
            engine: core.engine(),
            core,
            search,
            app_views: window.app_views.clone(),
            looks: (window.looks.0.clone(), window.looks.1.clone()),
            covered: false,
            held: false,
            positions: Default::default(),
            stopped: Default::default(),
            muted: Default::default(),
            thread: Default::default(),
            canvas: window.issued.canvas.clone(),
            current: window.feeds.canvas.clone(),
            runs: (!window.private).then(|| window.runs.views.subscribe()),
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
            picture_bytes: Arc::new(tokio::sync::Semaphore::new(CAPTURE_BYTES)),
        }
    }

    /// Whether the person is in this window, as the system reports it.
    pub fn set_active(&mut self, active: bool) {
        if active {
            self.queue.locate(self.scope(), true);
        }
        if active && !self.core.active_for_extensions() {
            self.reset_extension_focus();
        }
        self.core.active(!self.sealed && (active || self.held));
        self.extension_front();
    }

    /// Keeps the window counted as in use from now on; only the check does.
    #[cfg(debug_assertions)]
    pub fn hold_active(&mut self) {
        self.held = true;
        self.core.active(true);
    }

    pub fn scope(&self) -> zephium_core::product::Scope {
        self.canvas.scope
    }
    pub fn has_page(&self, id: CardId) -> bool {
        self.pages.contains_key(&id)
    }
    #[cfg(all(windows, debug_assertions, feature = "measure"))]
    pub fn measured_captures(&self) -> (usize, usize) {
        (
            self.pictures.len(),
            CAPTURE_BYTES - self.picture_bytes.available_permits(),
        )
    }
    #[cfg(all(windows, debug_assertions, feature = "measure"))]
    pub fn measured_renderers(
        &self,
        cards: &[CardId],
        done: impl FnOnce(Vec<(usize, u32)>) + 'static,
    ) -> bool {
        if self.sealed {
            return false;
        }
        let pages: Vec<_> = cards
            .iter()
            .enumerate()
            .filter_map(|(index, id)| {
                let page = self.pages.get(id)?;
                (!self.core.anonymous(*id) && page.scope.profile == self.scope().profile)
                    .then_some((index, page.item))
            })
            .collect();
        self.engine
            .measured_renderers(self.scope().profile, &pages, done)
    }
    #[cfg(all(windows, debug_assertions, feature = "measure"))]
    pub fn measured_sleep(&self, id: CardId) -> Option<zephium_engine::MeasuredSleep> {
        let page = self.pages.get(&id)?;
        if self.sealed || self.core.anonymous(id) || page.scope.profile != self.scope().profile {
            return None;
        }
        self.engine.measured_sleep(page.item)
    }
    pub fn owns_item(&self, item: ItemId) -> bool {
        self.items.contains_key(&item)
            || self.children.values().any(|c| c.item == item)
            || self.extensions.nowhere == item
    }
    pub fn transfer(&mut self, id: CardId, to: &mut Self) -> bool {
        if self.sealed || to.sealed {
            return false;
        }
        let Some((item, stage)) =
            Page::transfer(&mut self.pages, &mut to.pages, id, to.canvas.scope, || {
                let current = to.current.borrow();
                current.scope == to.canvas.scope
                    && to.canvas.bindings.pages.contains(&id)
                    && current.bindings.pages.contains(&id)
                    && current.bindings.anonymous.contains(&id)
                        == to.canvas.bindings.anonymous.contains(&id)
                    && self.core.transfer(id, &mut to.core)
            })
        else {
            return false;
        };
        // The document moves, but its fullscreen request belonged to this window.
        if let Some(page) = to.pages.get_mut(&id)
            && page.state.fills_screen
        {
            Arc::make_mut(&mut page.state).fills_screen = false;
            let _ = self.engine.exit_fullscreen(item);
        }
        self.cancel_icon(id);
        self.positions.transfer(id, &mut to.positions);
        self.frame.remove(&id);
        self.items.remove(&item);
        self.children.retain(|_, c| c.opener != item);
        let _ = self.engine.release_window(stage);
        to.stopped.remove(&id);
        if self.muted.remove(&id) {
            to.muted.insert(id);
        }
        to.items.insert(item, id);
        self.publish();
        to.publish();
        true
    }
    pub fn visibility(&mut self, visible: bool) {
        if !visible && !self.covered {
            self.save_positions();
            for id in self.pages.keys() {
                self.core.capture_surface(*id, false);
            }
            if self.end_screen() {
                self.publish();
            }
        }
        self.covered = !visible;
    }
    pub fn resident(&self, id: CardId) -> Option<&Page> {
        self.pages.get(&id).filter(|p| p.scope == self.canvas.scope)
    }
    /// Only the anonymous stage already in this window may follow a run.
    /// This grants placement, never access through `resident`.
    pub fn run_page(&self, key: super::runs::Key) -> Option<(CardId, WindowId)> {
        let runs = self.runs.as_ref()?.borrow();
        let run = runs.entries.get(&key.run)?;
        let id = run.needs_page.or(run.show)?;
        let page = self.pages.get(&id)?;
        (run.live
            && run.key == key
            && key.profile == self.canvas.scope.profile
            && page.scope == key.scope()
            && self.core.anonymous(id))
        .then_some((id, page.stage))
    }

    pub fn can_place(&self, id: CardId, stage: WindowId) -> bool {
        if !self.holds(id, stage) {
            return false;
        }
        if self.exists(id) {
            return true;
        }
        // Release the window feed before consulting the profile's run book.
        let runs = self.queue.runs.borrow().clone();
        runs.active
            .iter()
            .any(|&key| self.run_page(key) == Some((id, stage)))
    }
    /// Whether `id` still lives on `stage`, also while another workspace is
    /// shown. The engine attaches a stage once, so its surface stays with it.
    pub fn holds(&self, id: CardId, stage: WindowId) -> bool {
        self.pages.get(&id).is_some_and(|p| p.stage == stage)
    }
    /// A notification may follow a tab across workspaces within this window.
    pub fn owns_notice(
        &self,
        card: CardId,
        item: ItemId,
        navigation: NavigationPresentationId,
    ) -> bool {
        self.pages.get(&card).is_some_and(|page| {
            page.item == item
                && page.scope.profile == self.canvas.scope.profile
                && page.state.navigation == Some(navigation)
        })
    }

    /// Where a live page belongs, whichever space is on screen.
    pub fn page_location(
        &self,
        id: CardId,
    ) -> Option<(zephium_core::product::Scope, Option<super::ResourceId>)> {
        self.pages.get(&id).map(Page::location)
    }
    pub fn media_pages(&self) -> impl Iterator<Item = (CardId, &Page)> {
        self.pages
            .iter()
            .filter(|(_, p)| p.state.capture.is_capturing() || p.playback().is_some())
            .map(|(&id, p)| (id, p))
    }

    pub fn shown_pages(&self) -> impl Iterator<Item = (CardId, &Page)> {
        self.pages
            .iter()
            .filter(|(_, p)| p.shown)
            .map(|(&id, p)| (id, p))
    }
    pub fn bind(&mut self, window: &Window) {
        if self.sealed {
            return;
        }
        if !self.queue.changed.same_channel(&window.queue.changed) {
            return;
        }
        let canvas = &window.issued.canvas;
        if !Arc::ptr_eq(&self.canvas.documents, &canvas.documents) {
            let previous = self.canvas.documents.clone();
            for (&id, old) in previous.iter() {
                if canvas.documents.get(&id) == Some(old) {
                    continue;
                }
                self.cancel_document(id);
                self.stopped.remove(&id);
                if canvas.documents.contains_key(&id) {
                    self.close(id)
                }
            }
        }
        if self.canvas.scope != canvas.scope {
            self.end_screen();
            self.frame.clear();
            self.hide_unused();
        }
        // A moved card keeps its native document only within the same partition.
        for (&id, p) in &mut self.pages {
            if canvas.bindings.pages.contains(&id) {
                if let Some(app) = canvas.app(id)
                    && self.canvas.app(id).is_none_or(|old| old.muted != app.muted)
                {
                    let _ = self.engine.set_muted(p.item, app.muted);
                    Arc::make_mut(&mut p.state).muted = app.muted;
                }
                p.scope = canvas.scope;
            }
        }
        if self.canvas.scope == canvas.scope {
            // A stopped preview has no resident view for the partition check
            // below. Its refusal must not prevent a committed visit.
            self.stopped.retain(|id, _| {
                !self.canvas.bindings.anonymous.contains(id)
                    || canvas.bindings.anonymous.contains(id)
                    || !canvas.bindings.pages.contains(id)
            });
            let removed: Vec<_> = self
                .canvas
                .bindings
                .pages
                .difference(&canvas.bindings.pages)
                .copied()
                .collect();
            for id in removed {
                match (canvas.moved.get(&id), self.pages.get_mut(&id)) {
                    (Some(to), Some(page)) => page.scope = *to,
                    _ => self.close(id),
                }
            }
        }
        let removed = self
            .pages
            .iter()
            .filter_map(|(&id, p)| {
                ((p.scope == canvas.scope || p.app.is_some())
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
        self.extensions.changed.set(true);
        let cards = self
            .pages
            .iter()
            .filter(|(id, p)| {
                p.scope == self.canvas.scope && self.canvas.bindings.pages.contains(id)
            })
            .map(|(&id, p)| (id, p.state.clone()))
            .chain(
                self.stopped
                    .iter()
                    .filter(|(id, _)| self.canvas.bindings.pages.contains(id))
                    .map(|(&id, state)| (id, state.clone())),
            )
            .collect();
        self.queue
            .publish_pages(&self.current, self.canvas.scope, cards);
    }
    fn save(&self, id: CardId) {
        let Some(p) = self.pages.get(&id) else { return };
        if zephium_core::product::valid_page(&p.state.url) {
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
        crate::door::window_id()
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
                .filter_map(|(id, p)| Some(((self.core.rest_priority(*id)?, p.used), *id)))
                .min_by_key(|(priority, _)| *priority)
                .map(|(_, id)| id)
            else {
                return;
            };
            self.rest(oldest);
        }
    }

    #[cfg(windows)]
    pub fn pressure(
        windows: &[std::rc::Rc<std::cell::RefCell<Self>>],
        level: zephium_core::ports::engine::MemoryPressure,
    ) {
        // Use the same order as trim, across windows. Safety probes are
        // asynchronous, so the order of their replies can still differ.
        let mut due = Vec::new();
        for window in windows {
            let mut host = window.borrow_mut();
            host.save_positions();
            if level == zephium_core::ports::engine::MemoryPressure::Normal {
                continue;
            }
            host.core.sleep_hidden();
            for (&id, page) in &host.pages {
                if let Some(priority) = host.pressure_priority(id, page) {
                    due.push((priority, window, id));
                }
            }
        }
        due.sort_unstable_by_key(|(priority, _, _)| *priority);
        for (_, window, id) in due {
            let mut host = window.borrow_mut();
            if let Some(page) = host.pages.get(&id)
                && host.pressure_priority(id, page).is_some()
            {
                if page.document.is_some() {
                    host.rest(id);
                } else {
                    host.core.discard(id);
                }
            }
        }
    }

    #[cfg(windows)]
    fn pressure_priority(&self, id: CardId, page: &Page) -> Option<(bool, Instant)> {
        if !self.core.discardable(id) {
            return None;
        }
        pressure_priority(
            page.used,
            page.shown,
            page.playback.playing,
            self.core.rest_priority(id),
        )
    }

    // A local viewer has no script world to probe and no replayable URL.
    // Keep the position and reopen the reference under a fresh origin.
    fn rest(&mut self, id: CardId) {
        self.sample(id);
        if self.pages.get(&id).is_some_and(|p| p.document.is_some()) {
            self.release(id);
            self.publish();
        } else {
            self.core.discard(id);
        }
    }

    pub fn rest_documents(&mut self, pressure: bool) {
        let due = self
            .pages
            .iter()
            .filter(|(id, p)| {
                p.document.is_some()
                    && !p.shown
                    && (pressure || self.core.due(**id))
                    && self.core.discardable(**id)
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        for id in due {
            self.rest(id);
        }
    }

    fn spawn_icon(
        &mut self,
        owner: Option<CardId>,
        task: impl Future<Output = ()> + Send + 'static,
    ) {
        if let Some(id) = owner {
            self.cancel_icon(id);
        }
        self.icons.retain(|(_, h)| !h.is_finished());
        if self.icons.len() < 12 {
            self.icons.push((owner, tokio::spawn(task)));
        }
    }

    fn cancel_icon(&mut self, id: CardId) {
        self.icons.retain(|(card, task)| {
            if *card == Some(id) {
                task.abort();
                false
            } else {
                true
            }
        });
    }
    /// Forgets a page whose process went away; it opens again when next shown.
    fn forget(&mut self, page: CardId) {
        self.cancel_icon(page);
        self.positions.forget(page);
        self.core.forget(page);
        if let Some(p) = self.pages.remove(&page) {
            self.items.remove(&p.item);
            self.children.retain(|_, c| c.opener != p.item);
            let _ = self.engine.release_window(p.stage);
            self.left_site(&p.url, "");
        }
    }

    fn ack(&mut self, page: CardId, navigation: NavigationPresentationId, url: &str) {
        let Some(p) = self.pages.get_mut(&page) else {
            return;
        };
        if !self.covered
            && p.shown
            && p.pending == Some(navigation)
            && (p.document.is_some() && url == "about:blank"
                || p.url == url
                || self.core.anonymous(page) && p.url == crate::cards::runs::page_url(url))
            && self.core.present(page, navigation)
        {
            p.pending = None;
            p.presented = Some(navigation);
            if let Some((expected, position)) = p.restore.take()
                && expected == url
            {
                self.core.restore_zoom(page, position.zoom_percent);
                if position.scroll > 0 {
                    self.engine.restore_map_scroll(
                        p.item,
                        url.to_owned(),
                        navigation,
                        position.scroll,
                    );
                }
            }
            #[cfg(target_os = "macos")]
            self.look_for_nothing(page);
        }
    }

    /// Says of a document on screen that it can't be opened. True if it was
    /// still the one looked at.
    pub fn unopenable(&mut self, id: CardId, navigation: NavigationPresentationId) -> bool {
        let Some(page) = self
            .pages
            .get_mut(&id)
            .filter(|p| p.document.is_some() && p.presented == Some(navigation) && !p.state.failed)
        else {
            return false;
        };
        let state = Arc::make_mut(&mut page.state);
        state.failed = true;
        state.document_error = Some(crate::documents::Problem::Invalid);
        self.publish();
        true
    }

    pub fn seal_pages(&mut self) {
        self.sealed = true;
        self.core.active(false);
        for id in self.pages.keys() {
            self.core.withdraw_device(*id);
        }
    }

    pub fn edited_pdfs(&self) -> Vec<(CardId, u64)> {
        self.pages
            .keys()
            .filter_map(|&id| Some((id, self.core.pdf_input(id)?.revision()?)))
            .collect()
    }
    pub fn document(&self, id: CardId) -> Option<&crate::documents::Opened> {
        self.resident(id)?.document.as_ref()
    }

    pub fn resolved(
        &mut self,
        id: CardId,
        serial: u64,
        result: Result<crate::documents::Opened, crate::documents::Problem>,
    ) -> bool {
        if self.sealed || !self.reading.get(&id).is_some_and(|(key, _)| *key == serial) {
            return false;
        }
        self.reading.remove(&id);
        let Some(source) = self.canvas.documents.get(&id) else {
            return false;
        };
        match result {
            Ok(file) if *source == file.source => {
                self.ready.insert(id, file);
            }
            Ok(_) => return false,
            Err(error) => {
                self.stopped.insert(
                    id,
                    Arc::new(PageState {
                        failed: true,
                        document_error: Some(error),
                        ..Default::default()
                    }),
                );
                self.publish();
            }
        }
        true
    }

    pub fn cancel_document(&mut self, id: CardId) {
        if let Some((_, task)) = self.reading.remove(&id) {
            task.abort()
        }
        self.ready.remove(&id);
    }

    pub fn close_all(&mut self) {
        for (_, (_, task)) in self.reading.drain() {
            task.abort()
        }
        self.ready.clear();
        self.leave_extensions();
        self.core.stop();
        let ids: Vec<_> = self.pages.keys().copied().collect();
        for id in ids {
            self.close(id);
        }
        self.children.clear();
        for (_, task) in self.icons.drain(..) {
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
    /// Who draws maps for what stands on the canvas.
    pub fn atlas(&self) -> Option<Arc<crate::maps::Atlas>> {
        (!self.covered).then(|| self.search.atlas())?
    }
    pub fn search_pictures(&self) -> Option<zephium_search::Pictures> {
        self.core.search_pictures()
    }
    pub fn page_check(&self) -> Option<crate::cards::PageCheck> {
        self.core.page_check()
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
    pub fn reject(&mut self, child: Child) {
        self.children.remove(&child.0);
    }
    pub fn foreground(&self, id: CardId) -> bool {
        self.pages.get(&id).is_some_and(|p| p.foreground)
    }
    fn open(&mut self, id: CardId, url: &str, viewport: Option<Rect>) -> bool {
        if self.sealed || crate::cards::ViewConstruction::current().stopping() {
            return false;
        }
        if self.pages.contains_key(&id) {
            return true;
        }
        if self.stopped.contains_key(&id) {
            return false;
        }

        let app = if let Some(page) = self.canvas.app(id) {
            let Some(lease) = AppLease::acquire(&self.app_views, page.app) else {
                return false;
            };
            Some(lease)
        } else {
            None
        };
        let document = if let Some(source) = self.canvas.documents.get(&id) {
            if let Some(file) = self.ready.remove(&id).filter(|f| f.source == *source) {
                Some(file)
            } else {
                if !self.reading.contains_key(&id) && self.reading.len() + self.ready.len() < 32 {
                    let source = source.clone();
                    let tx = self.pictures.clone();
                    self.next += 1;
                    let serial = self.next;
                    let task = tokio::spawn(async move {
                        let read =
                            tokio::task::spawn_blocking(move || crate::documents::resolve(source));
                        let result = tokio::time::timeout(std::time::Duration::from_secs(15), read)
                            .await
                            .ok()
                            .and_then(Result::ok)
                            .unwrap_or(Err(crate::documents::Problem::Unreadable));
                        let _ = tx.send(PageEvent::Document(id, serial, result)).await;
                    });
                    self.reading.insert(id, (serial, task));
                }
                return false;
            }
        } else {
            None
        };
        let native = document
            .as_ref()
            .map(|f| zephium_engine::Document::new(f.file.clone(), f.len, &f.path));
        let native_url = native.as_ref().map(|d| d.url().to_owned());
        let Some(item) = self.core.open_with_document(id, url, viewport, native) else {
            return false;
        };
        let muted = match self.canvas.app(id) {
            Some(app) => app.muted,
            None => self.muted.contains(&id),
        };
        if muted {
            let _ = self.engine.set_muted(item, true);
        }
        let stage = self.stage();
        self.items.insert(item, id);
        self.pages.insert(
            id,
            Page {
                document,
                playback: Default::default(),
                named_icons: vec![],
                #[cfg(target_os = "macos")]
                look: None,
                app,
                item,
                stage,
                scope: self.canvas.scope,
                state: Arc::new(PageState {
                    muted,
                    url: self.canvas.addresses.get(&id).cloned().unwrap_or_default(),
                    title: self
                        .canvas
                        .card(id)
                        .map(|c| c.title.clone())
                        .unwrap_or_default(),
                    ..Default::default()
                }),
                url: if let Some(target) = native_url {
                    target
                } else if self.core.anonymous(id) {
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
                titled_at: String::new(),
                used: Instant::now(),
            },
        );
        true
    }

    pub fn adopt(&mut self, child: Child, id: CardId) -> bool {
        if !self.canvas.bindings.cards.contains_key(&id)
            || !self.canvas.bindings.pages.contains(&id)
        {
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
                document: None,
                playback: Default::default(),
                named_icons: vec![],
                #[cfg(target_os = "macos")]
                look: None,
                app: None,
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
                titled_at: String::new(),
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

    pub fn continue_blocked(&mut self, id: CardId, stopped: &Arc<PageState>) -> bool {
        let Some(p) = self.resident(id) else {
            return false;
        };
        let Some(url) = stopped.list_stop() else {
            return false;
        };
        if !Arc::ptr_eq(&p.state, stopped) || self.core.anonymous(id) {
            return false;
        }
        self.engine.allow_blocked_navigation(p.item, url.to_owned()) == NativeDispatch::Scheduled
            && self.navigate(id, url)
    }

    pub fn navigate(&mut self, id: CardId, url: &str) -> bool {
        if self.canvas.documents.contains_key(&id) {
            return false;
        }
        let Some(item) = self.resident(id).map(|p| p.item) else {
            return false;
        };
        let own = zephium_core::navigation::extension_page(url);
        if own.is_none() && !zephium_core::navigation::is_allowed_str(url) {
            return false;
        }
        self.sample(id);
        self.core.withdraw(id);
        // A view is made for sites, for one extension or for what lies in one
        // folder, never for two of them.
        let other = self.resident(id).is_some_and(|p| {
            let now = if p.url.is_empty() {
                &p.state.url
            } else {
                &p.url
            };
            cfg!(target_os = "macos") && zephium_core::navigation::extension_page(now) != own
                || zephium_engine::Local::of(now) != zephium_engine::Local::of(url)
        });
        if other {
            self.release(id);
            self.stopped.remove(&id);
            let opened = self.open(id, url, None);
            self.publish();
            self.refresh = true;
            return opened;
        }
        self.request += 1;
        self.engine
            .navigate(item, url, NavigationRequestId(self.request))
    }

    pub fn back(&mut self, id: CardId) {
        if let Some(item) = self.resident(id).map(|p| p.item) {
            self.sample(id);
            self.core.withdraw(id);
            let _ = self.engine.go_back(item);
        }
    }

    pub fn forward(&mut self, id: CardId) {
        if let Some(item) = self.resident(id).map(|p| p.item) {
            self.sample(id);
            self.core.withdraw(id);
            let _ = self.engine.go_forward(item);
        }
    }

    pub fn inspect(&self, id: CardId) {
        if let Some(p) = self.resident(id)
            && !self.core.anonymous(id)
        {
            let _ = self.engine.open_devtools(p.item);
        }
    }
    pub fn hard_reload(&mut self, id: CardId) {
        if self.canvas.documents.contains_key(&id) {
            return self.reload(id);
        }
        if let Some(item) = self.resident(id).map(|p| p.item) {
            self.sample(id);
            self.stopped.remove(&id);
            self.core.withdraw(id);
            let _ = self.engine.hard_reload(item);
        }
    }
    /// Silent or not. An app is asked itself, it keeps this for good.
    pub fn mute(&mut self, id: CardId, muted: bool) -> NativeDispatch {
        let Some(p) = self.pages.get_mut(&id) else {
            return NativeDispatch::Rejected;
        };
        let sent = self.engine.set_muted(p.item, muted);
        if sent == NativeDispatch::Scheduled {
            Arc::make_mut(&mut p.state).muted = muted;
            if !muted {
                self.muted.remove(&id);
            } else if p.app.is_none() {
                self.muted.insert(id);
            }
            self.publish();
        }
        sent
    }

    pub fn reload(&mut self, id: CardId) {
        if self.canvas.documents.contains_key(&id) {
            self.sample(id);
            self.close(id);
            self.publish();
            return;
        }
        if !self.canvas.bindings.pages.contains(&id) {
            return;
        }
        self.stopped.remove(&id);
        self.publish();
        if let Some(item) = self.resident(id).map(|p| p.item) {
            self.sample(id);
            self.core.withdraw(id);
            let _ = self.engine.reload(item);
        }
    }

    /// The cards whose page belongs to an extension that runs now.
    pub fn wake_own(&mut self, runs: &dyn Fn(&str) -> bool) -> Vec<CardId> {
        let own: Vec<_> = self
            .canvas
            .addresses
            .iter()
            .filter(|(_, url)| {
                zephium_core::navigation::extension_page(url).is_some_and(|id| runs(&id))
            })
            .map(|(&id, _)| id)
            .collect();
        for id in &own {
            self.stopped.remove(id);
        }
        self.publish();
        own
    }

    /// A hidden window or workspace cannot wait for the page to answer.
    fn end_screen(&mut self) -> bool {
        let Some(p) = self.pages.values_mut().find(|p| p.state.fills_screen) else {
            return false;
        };
        Arc::make_mut(&mut p.state).fills_screen = false;
        let _ = self.engine.exit_fullscreen(p.item);
        true
    }

    /// Asks the page to give the screen back.
    pub fn leave_screen(&self, id: CardId, request: u64) {
        if let Some(p) = self.resident(id)
            && p.state.fills_screen
            && p.state.screen_request == request
        {
            let _ = self.engine.exit_fullscreen(p.item);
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

    /// Only the unopened view is going away. The card keeps its reading position.
    pub fn abandon(&mut self, id: CardId, stage: WindowId) {
        if self
            .pages
            .get(&id)
            .is_some_and(|p| p.stage == stage && !p.shown && !p.adopted && p.presented.is_none())
        {
            self.release(id);
            self.publish();
        }
    }

    pub fn stop_capture(
        &mut self,
        card: CardId,
        item: ItemId,
        nav: NavigationPresentationId,
    ) -> bool {
        if !self
            .pages
            .get(&card)
            .is_some_and(|p| p.item == item && p.state.capture_navigation == Some(nav))
        {
            return false;
        }
        let sent = self.engine.stop_media_capture(item, nav);
        self.core.withdraw_device(card);
        sent == NativeDispatch::Scheduled
    }

    /// Tear down just this resident view. Its saved card remains available.
    pub fn close_capture(&mut self, card: CardId, item: ItemId, nav: NavigationPresentationId) {
        if self.pages.get(&card).is_some_and(|p| {
            p.item == item && p.state.capture_navigation == Some(nav) && p.devices().is_capturing()
        }) {
            self.stop_capture(card, item, nav);
            self.release(card);
            self.publish();
        }
    }

    fn close(&mut self, id: CardId) {
        self.cancel_document(id);
        self.positions.forget(id);
        self.stopped.remove(&id);
        self.muted.remove(&id);
        self.release(id);
    }

    fn release(&mut self, id: CardId) {
        self.cancel_icon(id);
        if let Some(p) = self.pages.remove(&id) {
            self.items.remove(&p.item);
            self.children.retain(|_, c| c.opener != p.item);
            self.core.close(id);
            let _ = self.engine.release_window(p.stage);
            self.left_site(&p.url, "");
        } else {
            self.core.close(id)
        }
    }

    /// How far down a page is that has nothing over it. A dialog the site put
    /// there may be what a picture shows, and so may anything on a page that
    /// couldn't be read: then there is no answer.
    pub fn clear_at(&self, id: CardId) -> Option<tokio::sync::oneshot::Receiver<Option<i32>>> {
        let page = self.resident(id).filter(|p| p.shown)?;
        let (send, reply) = tokio::sync::oneshot::channel();
        self.engine.read_page_frame(
            TabPreviewTarget {
                scroll_y: 0,
                window: page.stage,
                id: page.item,
                url: page.url.clone(),
                navigation: Some(page.presented?),
                timing: TabPreviewTiming::BeforeLayout,
            },
            Box::new(move |read| {
                let _ = send.send(read.scroll.filter(|_| !read.veiled));
            }),
        );
        Some(reply)
    }

    pub fn capture(&mut self, id: CardId) -> bool {
        let Some(p) = self.resident(id) else {
            return false;
        };
        let Some(navigation) = p.presented else {
            return false;
        };
        // An extension's page may hold what nobody else should see.
        if !p.shown || p.document.is_some() || p.url.is_empty() || self.core.own(id) {
            return false;
        }
        let tx = self.pictures.clone();
        let available = self.picture_bytes.clone();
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
                // Charge queued and decoding snapshots together, until the
                // consumer finishes or drops a superseded capture.
                if let Some(bytes) = bytes.and_then(|v| PictureBytes::reserve(v, available)) {
                    let _ = tx.try_send(PageEvent::Picture {
                        stage,
                        navigation,
                        id,
                        bytes,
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

    /// Keep positioning existing surfaces without requesting new captures.
    pub fn begin_motion(&mut self) {
        self.frame.clear();
    }

    pub fn begin_place(&mut self) {
        // One that is not on screen now is taken when it is again.
        for id in self.core.pictures().outdated() {
            if self.capture(id) {
                self.core.pictures().pictured(id);
            }
        }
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
                self.positions.sample(&self.engine, *id, p, false);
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
        self.spawn_icon(None, async move {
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
        let queue = self.queue.clone();
        let current = self.feeds.canvas.clone();
        main.core.prompts = Some(Box::new(move |entries| {
            queue.publish_prompts(&current, entries)
        }));
        main.bind(self);
        if let Some(runs) = main.core.profile_runs(main.search.clone()) {
            self.runs.install(runs, main.core.ready.clone());
        }
        Ok(main)
    }
    #[cfg(windows)]
    pub fn clear_previous_passwords(
        &self,
        main: &MainThread,
    ) -> Option<tokio::sync::oneshot::Receiver<bool>> {
        let profile = self.issued.canvas.scope.profile;
        (!self.private
            && main.core.profile() == profile
            && self.issued.profiles.value.shared.contains(&profile))
        .then(|| main.core.clear_previous_passwords())
    }
    pub fn sign_in_document(&self, card: CardId) -> Option<NavigationPresentationId> {
        self.sign_in_site(card)?;
        self.issued.pages.cards.get(&card)?.navigation
    }

    /// Only the focused native field receives suggestions. Recheck the
    /// document shown when the person asked, even if the card is unchanged.
    pub fn password_suggestions(
        &self,
        main: &mut MainThread,
        card: CardId,
    ) -> crate::owner::Result<()> {
        if self.private || !self.owns(main, card) || !self.issued.credentials.manual_fill {
            return Err(crate::owner::STALE);
        }
        let navigation = self
            .issued
            .pages
            .cards
            .get(&card)
            .and_then(|page| page.navigation)
            .ok_or(crate::owner::STALE)?;
        main.core.page_ask(
            card,
            navigation,
            crate::page_tools::PageAsk::PasswordSuggestions,
        )
    }
    /// Fills in what the person chose from their own passwords, on the page
    /// and the site it was kept for.
    pub fn fill_password(
        &self,
        main: &mut MainThread,
        card: CardId,
        expected: zephium_core::ports::engine::NavigationPresentationId,
        filling: crate::passwords::Filling,
    ) -> crate::owner::Result<tokio::sync::oneshot::Receiver<bool>> {
        if self.private || !self.owns(main, card) {
            return Err(crate::owner::STALE);
        }
        main.core.fill(card, expected, filling)
    }
    /// Whether this page can be signed in to, and where.
    pub fn sign_in_site(&self, card: CardId) -> Option<zephium_core::sign_in::SignInSite> {
        let page =
            self.issued.pages.cards.get(&card).filter(|_| {
                !self.private && !self.issued.canvas.bindings.anonymous.contains(&card)
            })?;
        zephium_core::sign_in::SignInSite::of(&url::Url::parse(&page.url).ok()?)
    }
    /// Only a live, accepted prompt can mint a remembered grant.
    pub fn remember_permission(
        &self,
        main: &mut MainThread,
        ticket: crate::cards::Ticket,
        allow: bool,
    ) -> Option<super::Asked> {
        use crate::{
            cards::Question,
            sites::{Allowed, SiteAsk},
        };
        if self.private {
            return None;
        }
        let prompt = self
            .issued
            .prompts
            .entries
            .iter()
            .find(|p| p.ticket == ticket)?;
        if main.core.anonymous(prompt.card) {
            return None;
        }
        // A yes to a file is for that one file.
        if let Question::Download(r) = &prompt.question {
            let site = r.site.clone();
            return (!allow && self.answer(main, ticket, crate::cards::Answer::Never))
                .then(|| self.ask(Ask::Site(SiteAsk::NoDownloads(site))));
        }
        let grant = match &prompt.question {
            Question::Permission(r) if !r.blocked_by_system => Allowed {
                allow,
                origin: r.origin.clone(),
                kind: r.kind,
            },
            #[cfg(windows)]
            Question::Panel(crate::cards::Panel::Device { origin, kind, .. }) => Allowed {
                allow,
                origin: origin.clone(),
                kind: *kind,
            },
            #[cfg(windows)]
            Question::Panel(crate::cards::Panel::Notifications { origin }) => Allowed {
                allow,
                origin: origin.clone(),
                kind: zephium_core::permissions::PagePermissionRequestKind::Single(
                    zephium_core::permissions::PagePermissionKind::Notifications,
                ),
            },
            #[cfg(windows)]
            Question::Panel(crate::cards::Panel::Location { origin }) => Allowed {
                allow,
                origin: origin.clone(),
                kind: zephium_core::permissions::PagePermissionRequestKind::Single(
                    zephium_core::permissions::PagePermissionKind::Geolocation,
                ),
            },
            _ => return None,
        };
        self.answer(
            main,
            ticket,
            if allow {
                crate::cards::Answer::AllowOnce
            } else {
                crate::cards::Answer::Deny
            },
        )
        .then(|| self.ask(Ask::Site(SiteAsk::Remember(grant))))
    }
    /// Replies can carry credentials. Consume them on the foreground thread,
    /// without copying them into a queued edit, retry or feed.
    pub fn answer(
        &self,
        main: &mut MainThread,
        ticket: crate::cards::Ticket,
        answer: crate::cards::Answer,
    ) -> bool {
        let Some(prompt) = self
            .issued
            .prompts
            .entries
            .iter()
            .find(|p| p.ticket == ticket)
        else {
            return false;
        };
        if main.sealed
            || !self.owns(main, prompt.card)
            || !self
                .queue
                .prompts
                .borrow()
                .entries
                .iter()
                .any(|p| p.ticket == ticket)
        {
            return false;
        }
        main.core.answer(ticket, answer)
    }
    fn owns(&self, main: &MainThread, id: CardId) -> bool {
        self.queue.changed.same_channel(&main.queue.changed)
            && self.issued.canvas.scope == main.canvas.scope
            && self.issued.canvas.bindings.pages.contains(&id)
    }
    fn runs(&self, extension: &str) -> bool {
        let extensions = &self.latest().extensions.value;
        extensions
            .installed
            .iter()
            .any(|e| e.running && e.id == extension)
    }
    pub fn prepare_page(&self, main: &mut MainThread, id: CardId, viewport: Option<Rect>) {
        if self.owns(main, id)
            && let Some(url) = self.issued.canvas.addresses.get(&id)
            && zephium_core::navigation::extension_page(url).is_none_or(|own| self.runs(&own))
        {
            main.open(id, url, viewport);
        }
        main.publish();
    }
    /// Only the displayed document may supply a picture for a note.
    pub fn note_picture(
        &self,
        main: &MainThread,
        id: CardId,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<String>>> {
        if self.private
            || !self.owns(main, id)
            || self.issued.canvas.bindings.anonymous.contains(&id)
        {
            return None;
        }
        let page = main.resident(id).filter(|_| !main.core.own(id))?;
        let navigation = page.presented?;
        if !page.shown || self.issued.pages.cards.get(&id)?.navigation != Some(navigation) {
            return None;
        }
        let (send, recv) = tokio::sync::oneshot::channel();
        main.engine.capture_tab_preview(
            TabPreviewTarget {
                scroll_y: 0,
                window: page.stage,
                id: page.item,
                url: page.url.clone(),
                navigation: Some(navigation),
                timing: TabPreviewTiming::BeforeLayout,
            },
            Box::new(move |bytes| {
                use base64::Engine as _;
                let data = bytes.filter(|v| v.len() <= 512 * 1024).and_then(|v| {
                    let kind = match image::guess_format(&v).ok()? {
                        image::ImageFormat::Png => "png",
                        image::ImageFormat::Jpeg => "jpeg",
                        image::ImageFormat::WebP => "webp",
                        _ => return None,
                    };
                    Some(format!(
                        "![Page picture](data:image/{kind};base64,{})",
                        base64::engine::general_purpose::STANDARD.encode(v)
                    ))
                });
                let _ = send.send(data);
            }),
        );
        Some(recv)
    }

    /// Goes to these words on a page that is on screen and marks them there for
    /// a moment. Says whether they stand on it.
    pub fn show_line(
        &self,
        main: &MainThread,
        id: CardId,
        words: String,
    ) -> Option<tokio::sync::oneshot::Receiver<bool>> {
        let (item, nav) = self.on_screen(main, id)?;
        let (send, recv) = tokio::sync::oneshot::channel();
        let spot = [String::new(), words, String::new()];
        main.engine
            .page_mark_spot(item, nav.into_raw(), spot, move |found| {
                let _ = send.send(found);
            });
        Some(recv)
    }

    /// All that page shows now, and where in it the words stand that
    /// [`Self::show_line`] marked. None once something lies over them.
    pub fn at_line(
        &self,
        main: &MainThread,
        id: CardId,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<AtLine>>> {
        let (item, nav) = self.on_screen(main, id)?;
        let page = main.resident(id)?;
        let target = TabPreviewTarget {
            scroll_y: 0,
            window: page.stage,
            id: item,
            url: page.url.clone(),
            navigation: Some(nav),
            timing: TabPreviewTiming::BeforeLayout,
        };
        let engine = main.engine.clone();
        let (send, recv) = tokio::sync::oneshot::channel();
        main.engine
            .page_mark_place(item, nav.into_raw(), move |place| {
                let Some(place) = place else {
                    let _ = send.send(None);
                    return;
                };
                engine.capture_screen_page(
                    target,
                    Box::new(move |bytes| {
                        let _ = send.send(bytes.map(|picture| AtLine { picture, place }));
                    }),
                );
            });
        Some(recv)
    }

    /// Whether words of a card's page may be taken from it: never in a
    /// private window, nor from a page read without an account.
    pub(super) fn may_quote(&self, id: CardId) -> bool {
        !self.private && !self.issued.canvas.bindings.anonymous.contains(&id)
    }

    /// The document on screen on a card, when words may be taken from it.
    fn quotable(
        &self,
        main: &MainThread,
        id: CardId,
    ) -> Option<(ItemId, NavigationPresentationId)> {
        self.may_quote(id).then(|| self.on_screen(main, id))?
    }

    fn on_screen(
        &self,
        main: &MainThread,
        id: CardId,
    ) -> Option<(ItemId, NavigationPresentationId)> {
        if !self.owns(main, id) {
            return None;
        }
        let page = main.resident(id).filter(|_| !main.core.own(id))?;
        let nav = page.presented?;
        if !page.shown || self.issued.pages.cards.get(&id)?.navigation != Some(nav) {
            return None;
        }
        Some((page.item, nav))
    }

    pub fn task_selection(
        &self,
        main: &MainThread,
        id: CardId,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<String>>> {
        let (item, nav) = self.quotable(main, id)?;
        let (send, recv) = tokio::sync::oneshot::channel();
        main.engine
            .page_selection(item, nav.into_raw(), move |text| {
                let _ = send.send(text.filter(|s| {
                    s.len() <= 16384
                        && !s.contains('\0')
                        && !zephium_agents::contains_recognized_secret(s)
                }));
            });
        Some(recv)
    }

    /// The document on screen when they may point at things on it, which
    /// takes in a page an agent made in a folder here.
    fn pointable(
        &self,
        main: &MainThread,
        id: CardId,
    ) -> Option<(ItemId, NavigationPresentationId)> {
        let url = self.issued.canvas.addresses.get(&id);
        let made = !self.private && url.is_some_and(|url| zephium_product::outside::made_here(url));
        (made || self.may_quote(id)).then(|| self.on_screen(main, id))?
    }

    /// The person points at one thing on a card's page with their own hand,
    /// also on one an agent made in a folder here, which nobody else sees.
    /// Nothing comes of it once they let it be, or the page is another one.
    pub fn point_at(
        &self,
        main: &MainThread,
        id: CardId,
        still: bool,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<Pointed>>> {
        let (item, nav) = self.pointable(main, id)?;
        let (send, recv) = tokio::sync::oneshot::channel();
        let engine = main.engine.clone();
        main.engine
            .page_pick(item, nav.into_raw(), still, move |picked| {
                // What was picked stands in the field: no mark stays on the page.
                if let Ok(picked) = &picked {
                    engine.page_pick_clear(item, picked.pick);
                }
                let _ = send.send(picked.ok().map(|p| Pointed {
                    label: p.label,
                    text: p.text,
                    selector: p.selector,
                }));
            });
        Some(recv)
    }
    /// What is under their pointer on a card's page: at `at`, as fractions
    /// of the view's width and height, or where the pointer last was in it.
    pub fn task_under(
        &self,
        main: &MainThread,
        id: CardId,
        at: Option<[f32; 2]>,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<PagePointed>>> {
        let (item, nav) = self.pointable(main, id)?;
        let (send, recv) = tokio::sync::oneshot::channel();
        main.engine
            .page_under(item, nav.into_raw(), at, move |found| {
                let _ = send.send(found.filter(|found| {
                    !zephium_agents::contains_recognized_secret(&found.text)
                        && !zephium_agents::contains_recognized_secret(&found.label)
                }));
            });
        Some(recv)
    }

    /// Marks up to three quotes of a card's page; answers those found,
    /// counted from 1.
    pub fn task_mark(
        &self,
        main: &MainThread,
        id: CardId,
        quotes: Vec<String>,
    ) -> Option<tokio::sync::oneshot::Receiver<Vec<u8>>> {
        let (item, nav) = self.pointable(main, id)?;
        let (send, recv) = tokio::sync::oneshot::channel();
        main.engine
            .page_mark_quotes(item, nav.into_raw(), quotes, move |found| {
                let _ = send.send(found);
            });
        Some(recv)
    }

    /// Our ring, numbered 1 or 2, around what `selector` finds on a card's
    /// page; answers whether there was such a thing.
    pub fn task_ring(
        &self,
        main: &MainThread,
        id: CardId,
        selector: String,
        n: u8,
        still: bool,
    ) -> Option<tokio::sync::oneshot::Receiver<bool>> {
        let (item, nav) = self.pointable(main, id)?;
        let (send, recv) = tokio::sync::oneshot::channel();
        main.engine
            .page_ring(item, nav.into_raw(), selector, n, still, move |drawn| {
                let _ = send.send(drawn);
            });
        Some(recv)
    }

    /// Takes ring `n` off a card's page; none takes both.
    pub fn unring(&self, main: &MainThread, id: CardId, n: Option<u8>) {
        if let Some(page) = main.resident(id).filter(|_| self.owns(main, id)) {
            main.engine.page_unring(page.item, n);
        }
    }

    /// They point at nothing any more.
    pub fn stop_pointing(&self, main: &MainThread, id: CardId) {
        if let Some(page) = main.resident(id).filter(|_| self.owns(main, id)) {
            main.engine.page_pick_cancel(page.item);
        }
    }

    /// Where the words selected on a card's page stand, under the same terms
    /// as [`Self::task_selection`].
    pub fn task_spot(
        &self,
        main: &MainThread,
        id: CardId,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<crate::spot::Spot>>> {
        let (item, nav) = self.quotable(main, id)?;
        let (send, recv) = tokio::sync::oneshot::channel();
        main.engine.page_spot(item, nav.into_raw(), move |words| {
            let spot = words.filter(|words| {
                let whole = words.concat();
                !whole.contains('\0') && !zephium_agents::contains_recognized_secret(&whole)
            });
            let _ = send.send(spot.and_then(|[before, text, after]| {
                crate::spot::Spot {
                    before,
                    text,
                    after,
                }
                .bounded()
            }));
        });
        Some(recv)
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
    pub fn placed_page(&mut self, id: CardId, stage: WindowId, open: bool) {
        if self.frame.len() < 4
            && self.can_place(id, stage)
            && let Some(p) = self.pages.get_mut(&id)
        {
            self.core.show(id, true);
            self.core.capture_surface(id, open && !self.covered);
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

#[test]
fn superseded_captures_release_their_budget_only_after_the_last_reader() {
    let budget = Arc::new(tokio::sync::Semaphore::new(1024));
    let reserve = || PictureBytes::reserve(Vec::with_capacity(640), budget.clone());
    let image = reserve().unwrap();
    let queued = image.clone();
    drop(image);
    assert!(reserve().is_none());
    drop(queued);
    assert_eq!(budget.available_permits(), 1024);
    assert!(reserve().is_some());
}

#[test]
fn moving_a_live_document_keeps_its_item_and_navigation_but_retires_its_stage() {
    use zephium_core::{
        ids::ProfileId,
        product::{Scope, SpaceId, WorkspaceId},
    };
    let scope = Scope {
        profile: ProfileId::generate(),
        space: SpaceId::generate(),
        workspace: Some(WorkspaceId::generate()),
    };
    let id = CardId::generate();
    let item = ItemId::generate();
    let stage = crate::door::window_id();
    let nav = NavigationPresentationId::from_raw(12);
    let state = Arc::new(PageState {
        navigation: Some(nav),
        back: true,
        ..Default::default()
    });
    let mut a = HashMap::from([(
        id,
        Page {
            document: None,
            playback: Default::default(),
            named_icons: vec![],
            #[cfg(target_os = "macos")]
            look: None,
            app: None,
            scope,
            item,
            stage,
            state: state.clone(),
            url: "https://example.org/".into(),
            pending: None,
            presented: Some(nav),
            restore: None,
            shown: true,
            frames: 9,
            foreground: true,
            adopted: false,
            titled: true,
            titled_at: String::new(),
            used: Instant::now(),
        },
    )]);
    let mut b = HashMap::new();
    let foreign = Scope {
        profile: ProfileId::generate(),
        ..scope
    };
    assert!(Page::transfer(&mut a, &mut b, id, foreign, || true).is_none());
    assert!(Page::transfer(&mut a, &mut b, id, scope, || false).is_none());
    assert_eq!(
        Page::transfer(&mut a, &mut b, id, scope, || true),
        Some((item, stage))
    );
    assert!(a.is_empty() && !b[&id].shown && b[&id].stage != stage);
    assert_eq!(b[&id].item, item);
    assert_eq!(b[&id].presented, Some(nav));
    assert!(Arc::ptr_eq(&state, &b[&id].state));
    assert!(Page::transfer(&mut a, &mut b, id, scope, || true).is_none());
}

#[test]
fn list_exception_requires_the_exact_refusal_and_a_web_target() {
    use zephium_core::ports::engine::NavigationBlockReason;
    let mut page = PageState {
        failed: true,
        url: "https://first.example/".into(),
        failure: Some(NavigationFailureReason::Blocked(
            NavigationBlockReason::FilterLists,
        )),
        ..Default::default()
    };
    assert_eq!(page.list_stop(), None);
    page.refused = Some("file:///example".into());
    assert_eq!(page.list_stop(), None);
    page.refused = Some("https://redirect.example/".into());
    assert_eq!(page.list_stop(), None);
    page.can_continue = true;
    assert_eq!(page.list_stop(), page.refused.as_deref());
    page.loading = true;
    assert_eq!(page.list_stop(), None);
    page.loading = false;
    page.failure = Some(NavigationFailureReason::Insecure);
    assert_eq!(page.list_stop(), None);
}
