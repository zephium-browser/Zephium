//! Live pages: the shell asks for them by card id and places the few it shows.
//! The window's host implements [`Pages`] over the engine; [`StandIn`] draws
//! made-up pages for previews without one.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{
    div, img, px, AnyElement, App, Bounds, FocusHandle, Hsla, IntoElement, ParentElement, Pixels,
    RenderImage, Styled, Window,
};

pub use crate::model::CardId;
pub use zephium_host::cards::{runs, workflows};
pub use zephium_host::cards::{Answer, Dialog, Panel, Prompt, Question, Search, Ticket};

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
        id: CardId,
        url: String,
    },
    Title {
        id: CardId,
        title: String,
    },
    /// The site's icon, decoded.
    Icon {
        id: CardId,
        icon: Arc<RenderImage>,
    },
    /// A picture of the page as it was last shown, encoded.
    Picture {
        id: CardId,
        bytes: Arc<[u8]>,
    },
    Loading {
        id: CardId,
        loading: bool,
    },
    History {
        id: CardId,
        back: bool,
        forward: bool,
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
    Failed {
        id: CardId,
        reason: &'static str,
    },
    Crashed {
        id: CardId,
    },
    /// A discarded page opens again when shown.
    Gone {
        id: CardId,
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
    /// What is stored for this profile, for what the window's own link does
    /// not carry yet: suggestions to remember.
    fn product(&self) -> Option<zephium_host::product::ProductService> {
        None
    }
    fn workflows(
        &self,
        _scope: zephium_core::product::Scope,
        _card: Option<CardId>,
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
    fn foreground(&self, _id: CardId) -> bool {
        false
    }
    /// Starts a page at `url`, hidden until placed.
    fn open(&mut self, id: CardId, url: &str) -> bool;
    /// Gives a page another page opened its card id.
    fn adopt(&mut self, child: Child, id: CardId) -> bool;
    fn exists(&self, id: CardId) -> bool;
    fn navigate(&mut self, id: CardId, url: &str) -> bool;
    fn back(&mut self, id: CardId);
    fn forward(&mut self, id: CardId);
    fn reload(&mut self, id: CardId);
    fn close(&mut self, id: CardId);
    /// Asks for a picture of a shown page; it arrives as [`PageEvent::Picture`].
    fn capture(&mut self, id: CardId) -> bool;
    /// Whether the page has drawn since it was last shown.
    fn presented(&self, id: CardId) -> bool;
    /// Starts a layout of the canvas. Pages not placed before [`Pages::placed`] hide.
    fn begin_place(&mut self);

    /// Every page the canvas shows now has its place.
    fn placed(&mut self);
    /// Shows a page this frame and returns the element that shows it, laid out
    /// in window pixels. Prepaint it at the window's origin during prepaint and
    /// paint it in z-order.
    fn place(
        &mut self,
        id: CardId,
        live: Live,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement>;
    fn end_frame(&mut self, window: &mut Window, cx: &mut App);
    fn focus(&mut self, id: CardId, window: &mut Window, cx: &mut App);
    /// Undoes typing in the page that holds the keyboard. False when none does.
    fn undo(&mut self, _redo: bool) -> bool {
        false
    }
    /// Takes the keyboard from a page back to `to`.
    fn blur(&mut self, id: CardId, to: &FocusHandle, window: &mut Window, cx: &mut App);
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
    pub pictures: HashMap<CardId, Arc<RenderImage>>,
    pub tint: HashMap<CardId, Hsla>,
    open: HashSet<CardId>,
    shown: HashSet<CardId>,
}

impl StandIn {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Pages for StandIn {
    fn open(&mut self, id: CardId, _: &str) -> bool {
        self.open.insert(id);
        true
    }
    fn adopt(&mut self, _: Child, id: CardId) -> bool {
        self.open.insert(id);
        true
    }
    fn exists(&self, id: CardId) -> bool {
        self.open.contains(&id)
    }
    fn navigate(&mut self, id: CardId, _: &str) -> bool {
        self.open.contains(&id)
    }
    fn back(&mut self, _: CardId) {}
    fn forward(&mut self, _: CardId) {}
    fn reload(&mut self, _: CardId) {}
    fn close(&mut self, id: CardId) {
        self.open.remove(&id);
    }
    fn capture(&mut self, _: CardId) -> bool {
        false
    }
    fn presented(&self, id: CardId) -> bool {
        self.open.contains(&id)
    }
    fn placed(&mut self) {}

    fn begin_place(&mut self) {
        self.shown.clear();
    }
    fn place(&mut self, id: CardId, live: Live, _: &mut Window, _: &mut App) -> Option<AnyElement> {
        if !self.open.contains(&id) {
            return None;
        }
        self.shown.insert(id);
        Some(picture_element(live, self.pictures.get(&id)))
    }
    fn end_frame(&mut self, _: &mut Window, _: &mut App) {}
    fn focus(&mut self, _: CardId, _: &mut Window, _: &mut App) {}
    fn blur(&mut self, _: CardId, to: &FocusHandle, window: &mut Window, cx: &mut App) {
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
