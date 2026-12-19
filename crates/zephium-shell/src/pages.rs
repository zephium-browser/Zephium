//! Live pages: the shell asks for them by card id and places the few it shows.
//! The window's host implements [`Pages`] over the engine; [`StandIn`] draws
//! made-up pages for previews without one.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{
    div, img, px, AnyElement, App, Bounds, FocusHandle, Hsla, IntoElement, ParentElement, Pixels,
    RenderImage, Styled, Window,
};

pub use zephium_host::cards::{runs, workflows};
pub use zephium_host::cards::{Answer, Dialog, Panel, Prompt, Question, Search, Ticket};
pub type PageId = u64;

/// Where a live page shows, in window pixels. `scale` shrinks the document:
/// a page laid out `bounds.size / scale` wide is drawn into `bounds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live {
    pub bounds: Bounds<Pixels>,
    pub clip: Bounds<Pixels>,
    pub radius: f32,
    pub scale: f32,
    pub order: i32,
}

/// A page another page opened, waiting to be given a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Child(pub u64);

/// What pages report. The host delivers these to [`crate::Shell::page_event`].
#[derive(Clone, Debug)]
pub enum PageEvent {
    Address {
        id: PageId,
        url: String,
    },
    Title {
        id: PageId,
        title: String,
    },
    /// The site's icon, decoded.
    Icon {
        id: PageId,
        icon: Arc<RenderImage>,
    },
    /// A picture of the page as it was last shown, encoded.
    Picture {
        id: PageId,
        bytes: Arc<[u8]>,
    },
    Loading {
        id: PageId,
        loading: bool,
    },
    History {
        id: PageId,
        back: bool,
        forward: bool,
    },
    /// A link opened a new page from `opener`.
    Opened {
        opener: PageId,
        child: Child,
        url: String,
    },
    Closed {
        id: PageId,
    },
    Failed {
        id: PageId,
        reason: &'static str,
    },
    Crashed {
        id: PageId,
    },
    /// A discarded page opens again when shown.
    Gone {
        id: PageId,
    },
    /// A site's icon, asked for with [`Pages::fetch_icon`].
    SiteIcon {
        url: String,
        icon: Arc<RenderImage>,
    },
}

pub struct DownloadProgress(pub zephium_core::downloads::DownloadResponse);
impl gpui::EventEmitter<DownloadProgress> for crate::Shell {}

pub trait Pages {
    fn bind_cards(&self, _: runs::Window) {}
    fn bind_positions(&mut self, _: &crate::model::Product) {}
    fn save_positions(&mut self) {}

    fn runs(&self) -> Option<runs::Runs> {
        None
    }
    fn workflows(
        &self,
        _scope: zephium_core::product::Scope,
        _card: Option<PageId>,
    ) -> Option<workflows::Workflows> {
        None
    }

    fn search_pictures(&self) -> Option<zephium_search::Pictures> {
        None
    }
    fn search(&self) -> Option<Search> {
        None
    }
    fn downloads(
        &self,
        _call: zephium_core::downloads::DownloadCall,
        _done: zephium_core::downloads::DownloadCompletion,
    ) -> bool {
        false
    }
    fn questions(&self) -> Vec<Prompt> {
        vec![]
    }
    fn answer(&mut self, _ticket: Ticket, _answer: Answer) -> bool {
        false
    }
    fn reject(&mut self, _child: Child) {}
    fn foreground(&self, _id: PageId) -> bool {
        false
    }
    /// Starts a page at `url`, hidden until placed.
    fn open(&mut self, id: PageId, url: &str) -> bool;
    /// Gives a page another page opened its card id.
    fn adopt(&mut self, child: Child, id: PageId) -> bool;
    fn exists(&self, id: PageId) -> bool;
    fn navigate(&mut self, id: PageId, url: &str) -> bool;
    fn back(&mut self, id: PageId);
    fn forward(&mut self, id: PageId);
    fn reload(&mut self, id: PageId);
    fn close(&mut self, id: PageId);
    /// Asks for a picture of a shown page; it arrives as [`PageEvent::Picture`].
    fn capture(&mut self, id: PageId) -> bool;
    /// Whether the page has drawn since it was last shown.
    fn presented(&self, id: PageId) -> bool;
    /// Starts a layout of the canvas. Pages not placed before [`Pages::placed`] hide.
    fn begin_place(&mut self);

    /// Every page the canvas shows now has its place.
    fn placed(&mut self);
    /// Shows a page this frame and returns the element that shows it, laid out
    /// in window pixels. Prepaint it at the window's origin during prepaint and
    /// paint it in z-order.
    fn place(
        &mut self,
        id: PageId,
        live: Live,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement>;
    fn end_frame(&mut self, window: &mut Window, cx: &mut App);
    fn focus(&mut self, id: PageId, window: &mut Window, cx: &mut App);
    /// Undoes typing in the page that holds the keyboard. False when none does.
    fn undo(&mut self, _redo: bool) -> bool {
        false
    }
    /// Takes the keyboard from a page back to `to`.
    fn blur(&mut self, id: PageId, to: &FocusHandle, window: &mut Window, cx: &mut App);
    /// Interface drawn over pages this frame, where pages must not take the mouse.
    fn overlays(&mut self, regions: &[Bounds<Pixels>]);
    /// Finds the icon of the site at `url` without showing it.
    fn fetch_icon(&mut self, _url: &str) {}
    /// How many pages may show at once on a canvas, besides an open one.
    fn live_limit(&self) -> usize {
        2
    }
}

/// Made-up pages: a picture per id drawn where the page would show.
#[derive(Default)]
pub struct StandIn {
    pub pictures: HashMap<PageId, Arc<RenderImage>>,
    pub tint: HashMap<PageId, Hsla>,
    open: HashSet<PageId>,
    shown: HashSet<PageId>,
}

impl StandIn {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Pages for StandIn {
    fn open(&mut self, id: PageId, _: &str) -> bool {
        self.open.insert(id);
        true
    }
    fn adopt(&mut self, _: Child, id: PageId) -> bool {
        self.open.insert(id);
        true
    }
    fn exists(&self, id: PageId) -> bool {
        self.open.contains(&id)
    }
    fn navigate(&mut self, id: PageId, _: &str) -> bool {
        self.open.contains(&id)
    }
    fn back(&mut self, _: PageId) {}
    fn forward(&mut self, _: PageId) {}
    fn reload(&mut self, _: PageId) {}
    fn close(&mut self, id: PageId) {
        self.open.remove(&id);
    }
    fn capture(&mut self, _: PageId) -> bool {
        false
    }
    fn presented(&self, id: PageId) -> bool {
        self.open.contains(&id)
    }
    fn placed(&mut self) {}

    fn begin_place(&mut self) {
        self.shown.clear();
    }
    fn place(&mut self, id: PageId, live: Live, _: &mut Window, _: &mut App) -> Option<AnyElement> {
        if !self.open.contains(&id) {
            return None;
        }
        self.shown.insert(id);
        Some(picture_element(live, self.pictures.get(&id)))
    }
    fn end_frame(&mut self, _: &mut Window, _: &mut App) {}
    fn focus(&mut self, _: PageId, _: &mut Window, _: &mut App) {}
    fn blur(&mut self, _: PageId, to: &FocusHandle, window: &mut Window, cx: &mut App) {
        to.focus(window, cx);
    }
    fn overlays(&mut self, _: &[Bounds<Pixels>]) {}
}

pub fn picture_element(live: Live, picture: Option<&Arc<RenderImage>>) -> AnyElement {
    let b = live.bounds;
    let c = live.clip;
    let mut page = div()
        .absolute()
        .left(b.origin.x - c.origin.x)
        .top(b.origin.y - c.origin.y)
        .w(b.size.width)
        .h(b.size.height)
        .bg(gpui::white());
    if let Some(picture) = picture {
        page = page.child(img(picture.clone()).size_full());
    }
    div()
        .absolute()
        .left(c.origin.x)
        .top(c.origin.y)
        .w(c.size.width)
        .h(c.size.height)
        .overflow_hidden()
        .rounded(px(live.radius))
        .child(page)
        .into_any_element()
}
