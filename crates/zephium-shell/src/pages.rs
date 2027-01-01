//! Live pages: the shell asks for them by card id and places the few it shows.
//! Surfaces hold GPUI attachments. [`StandIn`] draws
//! made-up pages for previews without one.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, AnyElement, App, Bounds, FocusHandle, Hsla, IntoElement, ParentElement, Pixels,
    RenderImage, Size, Styled, StyledImage as _, Window,
};

pub use crate::model::CardId;
pub use zephium_host::cards::{runs, workflows};
pub use zephium_host::cards::{Answer, Dialog, Panel, Prompt, Question, Search, Ticket};

/// The canvas as far as it is seen, with its round corners.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Canvas {
    pub at: Bounds<Pixels>,
    /// Whether the window's buttons take its upper corners, left and right.
    pub cut: [bool; 2],
}

/// Where a live page shows, in window pixels. `scale` shrinks the document:
/// a page laid out `bounds.size / scale` wide is drawn into `bounds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live {
    pub bounds: Bounds<Pixels>,
    pub clip: Bounds<Pixels>,
    pub within: Option<Canvas>,
    pub radius: f32,
    /// Only the corners at its foot are round: it lies under a bar.
    pub foot: bool,
    /// A page opened for use, including full screen. Board previews never qualify.
    pub opened: bool,
    pub scale: f32,
    /// Set while the page moves: how large it is laid out if it isn't yet.
    pub laid: Option<Size<Pixels>>,
    pub order: i32,
    /// Set while another page moves over it.
    pub under: Option<Under>,
}

fn capture_target(opened: bool, keyboard: bool, visible: bool) -> bool {
    visible && (opened || keyboard)
}

#[test]
fn only_the_live_card_with_the_keyboard_can_start_a_call() {
    assert!(!capture_target(false, false, true));
    assert!(capture_target(false, true, true));
    assert!(!capture_target(false, true, false));
    assert!(capture_target(true, false, true));
}

pub struct DownloadProgress(pub zephium_core::downloads::DownloadResponse);
impl gpui::EventEmitter<DownloadProgress> for crate::Shell {}

use crate::actions::*;
use std::{cell::RefCell, rc::Rc};
use zephium_core::geometry::Rect;
use zephium_host::contract::Window as Link;
pub use zephium_host::contract::{Child, MainThread, PageEvent};
use zephium_page_surface::{PageSurface, Placement, Round, Surface, Under, Within};

#[cfg(all(debug_assertions, feature = "check-app"))]
#[path = "host/check.rs"]
pub(crate) mod check;

#[derive(PartialEq)]
enum When {
    Arrived,
    Placed,
    Beside,
}

struct FocusOnShow {
    card: CardId,
    prior: Option<FocusHandle>,
    when: When,
}

#[derive(Default)]
pub struct Surfaces {
    pub(crate) resizing: bool,
    /// The last place of each page in front while a side of the window comes
    /// or goes, and the room they are seen in until then.
    pub(crate) ahead: Vec<(CardId, Bounds<Pixels>)>,
    pub(crate) room: Bounds<Pixels>,
    peers: Vec<std::rc::Weak<RefCell<Surfaces>>>,
    window: Option<gpui::AnyWindowHandle>,
    claim: Option<CardId>,
    pub(crate) main: Option<Rc<RefCell<MainThread>>>,
    surfaces: HashMap<CardId, (u64, Surface)>,
    /// Why a page could not be shown, as last logged.
    faults: HashMap<CardId, String>,
    frame: HashSet<CardId>,
    /// For how many frames a page could not leave the screen.
    stays: u8,
    requested: HashSet<CardId>,
    /// Attached at their destination size, but never placed on screen.
    starting: HashMap<CardId, Placement>,
    /// One pending hand-off per window, cancelled if focus moves elsewhere.
    focus_on_show: Option<FocusOnShow>,
    #[cfg(test)]
    stand_ins: HashMap<CardId, (FocusHandle, Rect, f64)>,
    /// The presses passed on to stand-ins.
    #[cfg(test)]
    pub(crate) tapped: Vec<(CardId, f32, f32)>,
    #[cfg(test)]
    pub(crate) pictured: std::cell::RefCell<Vec<CardId>>,
    #[cfg(test)]
    pub(crate) passages: RefCell<Vec<(CardId, String, bool, u64)>>,
    #[cfg(test)]
    pub(crate) navigated: RefCell<Vec<CardId>>,
    #[cfg(test)]
    pub(crate) page_feed: Option<(CardId, zephium_host::page_tools::PageFeed)>,
    pub(crate) drawn: Arc<zephium_host::contract::PagesView>,
    shell: Option<gpui::WeakEntity<crate::Shell>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    frozen: Option<Vec<crate::check::Frame>>,
    pub pictures: HashMap<CardId, Arc<RenderImage>>,
    pub tint: HashMap<CardId, Hsla>,
}
pub type StandIn = Surfaces;
/// So many frames in a row a page that could not leave is told to again.
const AGAIN: u8 = 8;

/// Says once why a page is not on screen. Placing runs on every frame, and the
/// page's address stays out of the log.
fn fail(faults: &mut HashMap<CardId, String>, id: CardId, step: &str, error: &anyhow::Error) {
    let fault = format!("{step}: {error:#}");
    if faults.get(&id) != Some(&fault) {
        eprintln!("page not shown: {fault}");
        faults.insert(id, fault);
    }
}

pub(crate) fn rect(b: Bounds<Pixels>) -> Rect {
    Rect::new(
        f64::from(f32::from(b.origin.x)),
        f64::from(f32::from(b.origin.y)),
        f64::from(f32::from(b.size.width)),
        f64::from(f32::from(b.size.height)),
    )
}

impl Surfaces {
    pub(crate) fn credential(
        &self,
        window: &zephium_host::contract::Window,
        ask: zephium_host::credentials::CredentialAsk,
    ) -> Result<(), &'static str> {
        let main = self
            .main
            .as_ref()
            .ok_or("Passkeys need a browser window.")?;
        window.credential(&main.borrow(), ask)
    }

    pub fn clear_focus_on_close(&self) -> Option<Box<dyn FnOnce()>> {
        let main = self.main.as_ref()?.borrow();
        let engine = main.engine.clone();
        let profile = main.scope().profile;
        Some(Box::new(move || engine.set_profile_focus(profile, None)))
    }
    pub fn focus_gate(&self, gate: Option<zephium_core::time::FocusGate>) {
        if let Some(main) = &self.main {
            let main = main.borrow();
            main.engine.set_profile_focus(main.scope().profile, gate);
        }
    }

    pub fn new() -> Self {
        Self::default()
    }
    pub fn join(
        this: &Rc<RefCell<Self>>,
        others: impl Iterator<Item = Rc<RefCell<Self>>>,
        window: &Window,
    ) {
        this.borrow_mut().window = Some(window.window_handle());
        for other in others {
            let mut peer = other.borrow_mut();
            peer.peers.retain(|p| p.strong_count() > 0);
            peer.peers.push(Rc::downgrade(this));
            this.borrow_mut().peers.push(Rc::downgrade(&other));
        }
    }
    pub(crate) fn claim(&mut self, id: CardId) {
        self.focus_on_show = None;
        self.claim = Some(id);
        self.requested.remove(&id);
    }
    pub fn native(main: Rc<RefCell<MainThread>>) -> Self {
        Self {
            main: Some(main),
            ..Self::default()
        }
    }
    pub(crate) fn bind(&mut self, link: &Link, shell: gpui::WeakEntity<crate::Shell>) {
        self.shell = Some(shell);
        self.requested.clear();
        let bound = &link.current().canvas.bindings.pages;
        self.focus_on_show
            .take_if(|request| !bound.contains(&request.card));
        self.frame.retain(|id| bound.contains(id));
        self.keep_starts(|id| bound.contains(id));
        if let Some(main) = &self.main {
            let mut main = main.borrow_mut();
            for (id, (_, surface)) in &mut self.surfaces {
                if !bound.contains(id) {
                    let _ = surface.hide();
                }
            }
            main.bind(link);
            self.surfaces
                .retain(|id, (stage, _)| main.holds(*id, *stage));
        }
    }
    pub fn visibility(&mut self, visible: bool) {
        if !visible {
            self.keep_starts(|_| false);
        }
        for id in &self.frame {
            if let Some((_, s)) = self.surfaces.get_mut(id) {
                let _ = if visible { s.show() } else { s.hide() };
            }
        }
    }
    pub fn save_closing(&mut self, ids: &[CardId]) {
        if let Some(main) = &self.main {
            let mut main = main.borrow_mut();
            for id in ids {
                main.sample(*id);
            }
        }
    }
    pub fn save_positions(&mut self) {
        if let Some(m) = &self.main {
            m.borrow_mut().save_positions()
        }
    }
    pub fn runs(&self) -> Option<runs::Runs> {
        self.main.as_ref()?.borrow().runs()
    }
    pub(crate) fn run_page(&self, key: runs::Key) -> Option<CardId> {
        let (id, stage) = self.main.as_ref()?.borrow().run_page(key)?;
        (self.surfaces.get(&id)?.0 == stage).then_some(id)
    }

    pub(crate) fn held_elsewhere(&self, id: CardId) -> bool {
        self.peers.iter().filter_map(|p| p.upgrade()).any(|peer| {
            peer.try_borrow().map_or(true, |s| {
                s.main.as_ref().is_some_and(|m| m.borrow().has_page(id))
            })
        })
    }
    pub fn workflows(
        &self,
        scope: zephium_core::product::Scope,
        card: Option<CardId>,
    ) -> Option<workflows::Workflows> {
        self.main.as_ref()?.borrow().workflows(scope, card)
    }
    pub fn search(&self) -> Option<Search> {
        self.main.as_ref()?.borrow().search()
    }
    pub fn atlas(&self) -> Option<Arc<zephium_host::maps::Atlas>> {
        self.main.as_ref()?.borrow().atlas()
    }
    pub fn search_pictures(&self) -> Option<zephium_search::Pictures> {
        self.main.as_ref()?.borrow().search_pictures()
    }
    pub fn page_check(&self) -> Option<zephium_host::cards::PageCheck> {
        self.main.as_ref()?.borrow().page_check()
    }
    pub fn downloads(
        &self,
        call: zephium_core::downloads::DownloadCall,
        done: zephium_core::downloads::DownloadCompletion,
    ) -> bool {
        self.main
            .as_ref()
            .is_some_and(|m| m.borrow().downloads(call, done))
    }
    pub fn remember_permission(
        &mut self,
        link: &Link,
        ticket: Ticket,
        allow: bool,
    ) -> Option<zephium_host::contract::Asked> {
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if std::env::args_os().any(|a| a == "--check-app") {
            self.answer(link, ticket, Answer::Deny);
            return None;
        }
        link.remember_permission(&mut self.main.as_ref()?.borrow_mut(), ticket, allow)
    }
    pub fn answer(&mut self, link: &Link, ticket: Ticket, answer: Answer) -> bool {
        let Some(main) = &self.main else { return false };
        let mut main = main.borrow_mut();
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if std::env::args_os().any(|a| a == "--check-app")
            && !matches!(answer, Answer::Deny)
            && !check::allow_answer(&main, link, ticket, &answer)
        {
            return link.answer(&mut main, ticket, Answer::Deny);
        }
        link.answer(&mut main, ticket, answer)
    }
    pub fn reject(&mut self, child: Child) {
        if let Some(m) = &self.main {
            m.borrow_mut().reject(child)
        }
    }
    pub fn stored_icon(&self, url: &str) {
        if let Some(m) = &self.main {
            m.borrow_mut().stored_icon(url)
        }
    }
    pub fn fetch_icon(&mut self, url: &str) {
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if std::env::args_os().any(|arg| arg == "--check-app")
            && std::env::var_os("ZEPHIUM_CHECK_LIVE_ONLY").is_none()
            && !crate::check::windows::asked()
        {
            return;
        }
        if let Some(m) = &self.main {
            m.borrow_mut().fetch_icon(url)
        }
    }
    pub fn inspect(&self, id: CardId) {
        if let Some(m) = &self.main {
            m.borrow().inspect(id)
        }
    }
    pub fn hard_reload(&mut self, id: CardId) {
        self.requested.remove(&id);
        if let Some(m) = &self.main {
            m.borrow_mut().hard_reload(id)
        }
    }
    pub fn reload(&mut self, id: CardId) {
        self.requested.remove(&id);
        if let Some(m) = &self.main {
            m.borrow_mut().reload(id)
        }
    }
    /// Whether the page could be turned silent, or loud again.
    pub fn mute(&mut self, id: CardId, muted: bool) -> bool {
        let main = self.main.as_ref();
        let done = zephium_core::ports::engine::NativeDispatch::Scheduled;
        main.is_some_and(|m| m.borrow_mut().mute(id, muted) == done)
    }
    pub fn leave_screen(&self, id: CardId, request: u64) {
        if let Some(m) = &self.main {
            m.borrow().leave_screen(id, request)
        }
    }
    pub fn stop(&mut self, id: CardId) {
        if let Some(m) = &self.main {
            m.borrow_mut().stop(id)
        }
    }
    pub fn tools(&self, id: CardId) -> Option<zephium_host::page_tools::PageFeed> {
        #[cfg(test)]
        if let Some((card, feed)) = &self.page_feed
            && *card == id
        {
            return Some(feed.clone());
        }
        self.main.as_ref()?.borrow().tools(id)
    }
    pub fn ask_page(
        &self,
        id: CardId,
        ask: zephium_host::page_tools::PageAsk,
    ) -> Result<(), &'static str> {
        #[cfg(test)]
        if let zephium_host::page_tools::PageAsk::Passage {
            quote,
            scroll,
            epoch,
        } = &ask
        {
            self.passages
                .borrow_mut()
                .push((id, quote.clone(), *scroll, *epoch));
        }
        match &self.main {
            Some(m) => m.borrow_mut().ask_page(id, ask),
            None => Ok(()),
        }
    }
    pub fn note_picture(
        &self,
        link: &Link,
        id: CardId,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<String>>> {
        link.note_picture(&self.main.as_ref()?.borrow(), id)
    }
    pub fn show_line(
        &self,
        link: &Link,
        id: CardId,
        words: String,
    ) -> Option<tokio::sync::oneshot::Receiver<bool>> {
        link.show_line(&self.main.as_ref()?.borrow(), id, words)
    }
    pub fn at_line(
        &self,
        link: &Link,
        id: CardId,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<zephium_host::contract::AtLine>>> {
        link.at_line(&self.main.as_ref()?.borrow(), id)
    }
    pub fn task_selection(
        &self,
        link: &Link,
        id: CardId,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<String>>> {
        link.task_selection(&self.main.as_ref()?.borrow(), id)
    }
    pub fn point_at(
        &self,
        link: &Link,
        id: CardId,
        still: bool,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<zephium_host::contract::Pointed>>> {
        link.point_at(&self.main.as_ref()?.borrow(), id, still)
    }
    pub fn stop_pointing(&self, link: &Link, id: CardId) {
        if let Some(main) = &self.main {
            link.stop_pointing(&main.borrow(), id)
        }
    }
    /// What is under their pointer on this page.
    pub fn under(
        &self,
        link: &Link,
        id: CardId,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<zephium_host::contract::PagePointed>>> {
        link.task_under(&self.main.as_ref()?.borrow(), id, None)
    }
    pub fn ring(&self, link: &Link, id: CardId, selector: String, n: u8, still: bool) {
        if let Some(main) = &self.main {
            link.task_ring(&main.borrow(), id, selector, n, still);
        }
    }
    pub fn unring(&self, link: &Link, id: CardId) {
        if let Some(main) = &self.main {
            link.unring(&main.borrow(), id, None);
        }
    }
    pub fn mark(&self, link: &Link, id: CardId, quotes: Vec<String>) {
        if let Some(main) = &self.main {
            link.task_mark(&main.borrow(), id, quotes);
        }
    }
    pub fn task_spot(
        &self,
        link: &Link,
        id: CardId,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<zephium_host::spot::Spot>>> {
        link.task_spot(&self.main.as_ref()?.borrow(), id)
    }
    #[cfg(windows)]
    pub fn clear_previous_passwords(
        &self,
        link: &Link,
    ) -> Option<tokio::sync::oneshot::Receiver<bool>> {
        link.clear_previous_passwords(&self.main.as_ref()?.borrow())
    }
    pub fn system_passwords(&self, link: &Link, id: CardId) -> Result<(), &'static str> {
        match &self.main {
            #[cfg(all(debug_assertions, feature = "check-app"))]
            Some(m) if m.borrow().core.fixture().is_some() => {
                Err("System passwords are unavailable in the app check.")
            }
            Some(m) => link.password_suggestions(&mut m.borrow_mut(), id),
            None => Ok(()),
        }
    }
    pub fn fill_password(
        &self,
        link: &Link,
        id: CardId,
        expected: zephium_core::ports::engine::NavigationPresentationId,
        filling: zephium_host::passwords::Filling,
    ) -> Result<tokio::sync::oneshot::Receiver<bool>, &'static str> {
        match &self.main {
            Some(m) => link.fill_password(&mut m.borrow_mut(), id, expected, filling),
            None => Err("This page can’t be filled in."),
        }
    }
    /// The page of a card that is open in this window.
    pub fn item(&self, id: CardId) -> Option<zephium_core::ids::ItemId> {
        #[cfg(test)]
        if self.stand_ins.contains_key(&id) {
            return Some(u128::from_be_bytes(id.bytes()).into());
        }
        Some(self.main.as_ref()?.borrow().resident(id)?.item)
    }
    pub(crate) fn owns_item(&self, id: CardId, item: zephium_core::ids::ItemId) -> bool {
        self.item(id) == Some(item)
    }
    /// Whether a page is seen somewhere within `at`.
    pub fn lies_under(&self, at: Bounds<Pixels>) -> bool {
        self.surfaces.values().any(|(_, s)| s.lies_under(rect(at)))
    }
    /// Whether there is any live page, which may be on the screen with this
    /// very frame.
    pub fn any_live(&self) -> bool {
        !self.surfaces.is_empty()
    }
    /// The keyboard is in this page.
    pub fn has_keyboard(&self, id: CardId, window: &Window, cx: &App) -> bool {
        #[cfg(test)]
        if let Some((handle, ..)) = self.stand_ins.get(&id) {
            return handle.is_focused(window);
        }
        self.surfaces
            .get(&id)
            .is_some_and(|(_, s)| s.has_keyboard(window, cx))
    }
    pub fn back(&mut self, id: CardId) {
        #[cfg(test)]
        self.navigated.get_mut().push(id);
        if let Some(m) = &self.main {
            m.borrow_mut().back(id)
        }
    }
    pub fn forward(&mut self, id: CardId) {
        #[cfg(test)]
        self.navigated.get_mut().push(id);
        if let Some(m) = &self.main {
            m.borrow_mut().forward(id)
        }
    }
    pub fn foreground(&self, id: CardId) -> bool {
        self.main
            .as_ref()
            .is_some_and(|m| m.borrow().foreground(id))
    }
    pub fn adopt(&self, child: Child, id: CardId) -> bool {
        self.main
            .as_ref()
            .is_some_and(|m| m.borrow_mut().adopt(child, id))
    }
    /// Where the page goes once it shows this address.
    pub fn return_to(&self, id: CardId, url: String, at: zephium_core::product::PagePosition) {
        if let Some(main) = &self.main {
            main.borrow_mut().return_to(id, url, at);
        }
    }
    pub fn navigate(&self, id: CardId, url: &str) -> bool {
        #[cfg(test)]
        self.navigated.borrow_mut().push(id);
        self.main
            .as_ref()
            .is_some_and(|m| m.borrow_mut().navigate(id, url))
    }
    pub(crate) fn matches_icon(&self, id: CardId, url: &str) -> bool {
        self.main
            .as_ref()
            .is_none_or(|m| m.borrow().resident(id).is_some_and(|p| p.url == url))
    }
    pub(crate) fn matches_picture(
        &self,
        id: CardId,
        stage: u64,
        nav: zephium_core::ports::engine::NavigationPresentationId,
    ) -> bool {
        self.main.as_ref().is_none_or(|m| {
            m.borrow()
                .resident(id)
                .is_some_and(|p| p.stage == stage && p.presented == Some(nav))
        })
    }
    /// See [`Surfaces::clear_at`].
    pub fn clear_at(&self, id: CardId) -> Option<tokio::sync::oneshot::Receiver<Option<i32>>> {
        self.main.as_ref()?.borrow().clear_at(id)
    }
    pub fn capture(&self, id: CardId) -> bool {
        #[cfg(test)]
        self.pictured.borrow_mut().push(id);
        self.main
            .as_ref()
            .is_some_and(|m| m.borrow_mut().capture(id))
    }
    #[cfg(all(
        debug_assertions,
        feature = "check-app",
        feature = "measure",
        target_os = "macos"
    ))]
    pub fn day_renderers(&self) -> Vec<i32> {
        self.measured_renderers()
    }

    #[cfg(all(feature = "measure", target_os = "macos"))]
    pub(crate) fn measured_renderers(&self) -> Vec<i32> {
        self.surfaces
            .values()
            .filter_map(|(_, s)| s.measured_renderer())
            .collect()
    }

    #[cfg(feature = "measure")]
    pub(crate) fn measure_click(&self, id: CardId) -> anyhow::Result<f64> {
        let (_, surface) = self
            .surfaces
            .get(&id)
            .ok_or_else(|| anyhow::anyhow!("missing page"))?;
        surface.measure_click()
    }

    #[cfg(all(windows, feature = "measure-overlay"))]
    pub(crate) fn measured_surface(&self, id: CardId) -> Option<(u64, &Surface)> {
        self.surfaces
            .get(&id)
            .map(|(stage, surface)| (*stage, surface))
    }

    pub fn presented(&self, id: CardId) -> bool {
        let Some(main) = &self.main else {
            return self.frame.contains(&id);
        };
        let main = main.borrow();
        #[cfg(windows)]
        if !self
            .surfaces
            .get(&id)
            .is_some_and(|(stage, surface)| main.holds(id, *stage) && surface.showing())
        {
            return false;
        }
        main.presented(id)
    }
    #[cfg(test)]
    pub(crate) fn stand_in(&self, id: CardId) -> Option<(FocusHandle, Rect, f64)> {
        self.stand_ins.get(&id).cloned()
    }
    pub fn exists(&self, id: CardId) -> bool {
        #[cfg(test)]
        if self.stand_ins.contains_key(&id) {
            return true;
        }
        self.main
            .as_ref()
            .map_or_else(|| self.frame.contains(&id), |m| m.borrow().exists(id))
    }

    pub fn prepare(&mut self, link: &Link, wanted: &[CardId], window: &mut Window, cx: &mut App) {
        let Some(main) = self.main.clone() else {
            #[cfg(test)]
            for &id in wanted {
                if let Some(p) = self.starting.get(&id) {
                    self.stand_ins
                        .entry(id)
                        .or_insert_with(|| (cx.focus_handle(), p.bounds, p.scale));
                }
            }
            return;
        };
        let mut main = main.borrow_mut();
        if !main.core.ready() || main.covered {
            self.requested.clear();
            return;
        }
        // WebView2 can pump this frame inside another controller's creation.
        // Retry from the next layout before consuming a claim or opening a
        // page that would otherwise be built without its composition visual.
        #[cfg(windows)]
        if main.engine.surface_busy() {
            self.requested.clear();
            window.refresh();
            return;
        }
        for &id in wanted.iter().take(4) {
            if !self.requested.contains(&id) {
                continue;
            }
            let start = self.starting.get(&id).copied();
            let claim = self.claim == Some(id);
            if start.is_some() && main.has_page(id) {
                continue;
            }
            let mut available = true;
            for peer in self.peers.iter().filter_map(|p| p.upgrade()) {
                let Ok(mut peer) = peer.try_borrow_mut() else {
                    available = false;
                    break;
                };
                let Some(other) = peer.main.clone() else {
                    continue;
                };
                let mut other = other.borrow_mut();
                if !other.has_page(id) {
                    continue;
                }
                if start.is_some() || !claim || !other.transfer(id, &mut main) {
                    available = false;
                    break;
                }
                if let Some((_, mut surface)) = peer.surfaces.remove(&id) {
                    let _ = surface.hide();
                }
                peer.frame.remove(&id);
                peer.starting.remove(&id);
                peer.claim = None;
                peer.cancel_focus(id);
                if let (Some(handle), Some(shell)) = (peer.window, peer.shell.clone()) {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                            let _ = shell.update(cx, |s, cx| s.page_moved(id, window, cx));
                        });
                    });
                }
                break;
            }
            if !available {
                if start.is_some() {
                    self.starting.remove(&id);
                    self.requested.remove(&id);
                }
                continue;
            }
            if claim {
                self.claim = None;
            }
            link.prepare_page(&mut main, id, start.and_then(|p| p.viewport().ok()));
            let Some(page) = link.page(&main, id) else {
                self.cancel_focus(id);
                continue;
            };
            if self
                .surfaces
                .get(&id)
                .is_some_and(|(stage, _)| *stage == page.stage)
            {
                continue;
            }
            let mut surface = match Surface::attach(page.engine, page.stage, page.item, window, cx)
            {
                Ok(surface) => surface,
                Err(error) => {
                    fail(&mut self.faults, id, "attach", &error);
                    if start.is_some() {
                        main.abandon(id, page.stage);
                    }
                    self.cancel_focus(id);
                    continue;
                }
            };
            // The composition controller reads this geometry when it binds.
            // No stage content, element or input until the first real placement.
            if let Some(p) = start
                && let Err(error) = surface.place(p, window)
            {
                fail(&mut self.faults, id, "size", &error);
                main.abandon(id, page.stage);
                self.cancel_focus(id);
                continue;
            }
            surface.reserve::<FocusField>();
            surface.reserve::<NewPage>();
            surface.reserve::<NewWindow>();
            surface.reserve::<PrivateWindow>();
            surface.reserve::<ProfileWindow>();
            surface.reserve::<CloseWindow>();
            surface.reserve::<CloseCard>();
            surface.reserve::<ToggleSidebar>();
            surface.reserve::<ReopenPage>();
            surface.reserve::<NextPage>();
            surface.reserve::<PreviousPage>();
            surface.reserve::<HardReload>();
            surface.reserve::<StopPage>();
            surface.reserve::<Inspector>();
            surface.reserve::<OpenNotes>();
            surface.reserve::<BlankNote>();
            surface.reserve::<OpenTasks>();
            surface.reserve::<OpenTime>();
            surface.reserve::<AskField>();
            surface.reserve::<FullScreen>();
            surface.reserve::<CatchTask>();
            surface.reserve::<ClipNote>();
            surface.reserve::<ClipPicture>();
            surface.reserve::<NextRecent>();
            surface.reserve::<PreviousRecent>();
            surface.reserve::<Reload>();
            surface.reserve::<GoBack>();
            surface.reserve::<GoForward>();
            surface.reserve::<OpenSettings>();
            surface.reserve::<OpenHistory>();
            surface.reserve::<OpenBookmarks>();
            surface.reserve::<Downloads>();
            surface.reserve::<KeepPage>();
            surface.reserve::<FindWords>();
            surface.reserve::<FindNext>();
            surface.reserve::<FindPrevious>();
            surface.reserve::<TalkPage>();
            surface.reserve::<ReadPage>();
            surface.reserve::<SideBySide>();
            surface.reserve::<CopyLink>();
            surface.reserve::<SavePage>();
            surface.reserve::<PrintPage>();
            surface.reserve::<PageSource>();
            surface.reserve::<ZoomIn>();
            surface.reserve::<ZoomOut>();
            surface.reserve::<ShowAll>();

            self.surfaces.insert(id, (page.stage, surface));
            window.refresh();
        }
    }
    /// Only a page already seen may travel with its card.
    pub fn at_hand(&self, id: CardId) -> bool {
        if self.starting.contains_key(&id) {
            return false;
        }
        #[cfg(test)]
        if self.main.is_none() {
            return self.stand_ins.contains_key(&id);
        }
        self.main.is_none() || self.surfaces.contains_key(&id)
    }

    pub fn open_early(
        &mut self,
        link: &Link,
        id: CardId,
        at: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut App,
    ) {
        if !self.at_hand(id)
            && !self.drawn.cards.get(&id).is_some_and(|p| p.gone)
            && self.start(id, at, 1.)
            && self.requested.insert(id)
        {
            self.prepare(link, &[id], w, cx);
        }
    }

    pub fn start(&mut self, id: CardId, at: Bounds<Pixels>, scale: f32) -> bool {
        if self.starting.contains_key(&id) {
            return true;
        }
        if self.starting.len() >= 4 {
            return false;
        }
        // Leave adoption and a move between windows to the actual hand-off.
        if self.main.as_ref().is_some_and(|m| {
            let m = m.borrow();
            m.covered || m.has_page(id)
        }) || self.held_elsewhere(id)
        {
            return false;
        }
        let bounds = rect(at);
        let placement = Placement {
            bounds,
            clip: bounds,
            within: None,
            scale: scale.into(),
            laid: None,
            radius: 0.,
            round: Round::All,
            order: 0,
            under: None,
            room: None,
        };
        if placement.viewport().is_err() {
            return false;
        }
        self.starting.insert(id, placement);
        true
    }

    fn keep_starts(&mut self, keep: impl Fn(&CardId) -> bool) {
        self.starting.retain(|id, _| {
            if keep(id) {
                return true;
            }
            if let Some(main) = &self.main {
                main.borrow_mut().cancel_document(*id);
            }
            if let Some((stage, _)) = self.surfaces.remove(id)
                && let Some(main) = &self.main
            {
                main.borrow_mut().abandon(*id, stage);
            }
            #[cfg(test)]
            self.stand_ins.remove(id);
            self.requested.remove(id);
            self.focus_on_show.take_if(|r| r.card == *id);
            false
        });
    }
    /// Pages of an extension that waited for it to run may open now.
    pub(crate) fn wake_own(&mut self, runs: &dyn Fn(&str) -> bool) {
        let Some(main) = &self.main else { return };
        for id in main.borrow_mut().wake_own(runs) {
            self.requested.remove(&id);
        }
    }
    pub fn cancel_requests(&mut self, wanted: &[CardId]) {
        self.requested.retain(|id| !wanted.contains(id));
    }

    pub fn moving(&mut self) {
        self.frame.clear();
        if let Some(main) = &self.main {
            main.borrow_mut().begin_motion();
        }
    }

    pub fn begin_place(&mut self, wanted: Vec<CardId>, window: &mut Window, cx: &mut App) {
        self.frame.clear();
        self.keep_starts(|id| wanted.contains(id));
        self.focus_on_show
            .take_if(|r| r.when == When::Placed && !wanted.contains(&r.card));
        if let Some(main) = &self.main {
            let mut main = main.borrow_mut();
            main.begin_place();
            if !main.core.ready() || main.covered {
                return;
            }
        } else if self.starting.is_empty() {
            return;
        }
        self.requested
            .retain(|id| wanted.contains(id) && !self.surfaces.contains_key(id));
        if wanted.iter().any(|id| {
            !self.requested.contains(id)
                && !self.drawn.cards.get(id).is_some_and(|p| p.gone)
                && !self.surfaces.get(id).is_some_and(|(stage, _)| {
                    self.main
                        .as_ref()
                        .is_some_and(|m| m.borrow().holds(*id, *stage))
                })
        }) && let Some(shell) = self.shell.clone()
        {
            self.requested.extend(wanted.iter().copied());
            let prepare = move |w: &mut Window, cx: &mut App| {
                let _ = shell.update(cx, |s, cx| s.prepare_pages(wanted, w, cx));
            };
            if self.starting.is_empty() {
                window.on_next_frame(prepare);
            } else {
                // Leave paint before registering native views, without waiting a frame.
                window.defer(cx, prepare);
            }
        }
    }
    pub fn place(
        &mut self,
        id: CardId,
        live: Live,
        window: &mut Window,
        _cx: &mut App,
    ) -> Option<AnyElement> {
        let Some(main) = &self.main else {
            self.starting.remove(&id);
            #[cfg(test)]
            {
                let (_, at, scale) = self
                    .stand_ins
                    .entry(id)
                    .or_insert_with(|| (_cx.focus_handle(), rect(live.bounds), live.scale.into()));
                *at = rect(live.bounds);
                *scale = live.scale.into();
            }
            self.frame.insert(id);
            let page = picture_div(live, self.pictures.get(&id));
            // It takes the pointer and the keyboard as a page of the system
            // does: only once the window has let the press go.
            #[cfg(test)]
            let page = {
                use gpui::InteractiveElement as _;
                let keys = self.stand_ins[&id].0.clone();
                let takes = div().absolute().inset_0().occlude();
                page.track_focus(&keys).child(
                    takes.on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                        keys.focus(window, cx)
                    }),
                )
            };
            return Some(page.into_any_element());
        };
        let mut main = main.borrow_mut();
        let (stage, surface) = self.surfaces.get_mut(&id)?;
        if !main.can_place(id, *stage) {
            return None;
        }
        let placement = Placement {
            bounds: rect(live.bounds),
            laid: live
                .laid
                .map(|size| (f64::from(size.width), f64::from(size.height))),
            clip: rect(live.clip),
            within: live.within.map(|canvas| Within {
                at: rect(canvas.at),
                radius: f64::from(f32::from(zephium_ui::tokens::radius::well())),
                notches: canvas.cut.map(|cut| {
                    cut.then(|| f64::from(f32::from(zephium_ui::tokens::size::field_bar())))
                }),
            }),
            radius: f64::from(live.radius),
            round: if live.foot { Round::Foot } else { Round::All },
            scale: f64::from(live.scale),
            order: live.order,
            under: live.under,
            room: None,
        };
        let ahead = self.ahead.iter().find(|(page, _)| *page == id);
        let placement = match ahead.filter(|_| live.laid.is_none()) {
            Some((_, last)) => {
                // It is as high there as here.
                let mut room = rect(self.room);
                (room.y, room.height) = (placement.bounds.y, placement.bounds.height);
                placement.ahead(rect(*last), room)
            }
            None if self.resizing => surface.during_resize(placement),
            None => placement,
        };
        #[cfg(target_os = "macos")]
        surface.drawn_by(window.current_view());
        surface.pdf_input(main.core.pdf_input(id));
        // Open, a pinch and the wheel are the page's. On the canvas they are
        // the canvas's first.
        surface.alone(live.foot);
        let placed = surface.place(placement, window).and_then(|_| {
            if main.covered {
                surface.hide()
            } else {
                surface.show()
            }
        });
        if let Err(error) = placed {
            fail(&mut self.faults, id, "place", &error);
            if self.starting.remove(&id).is_some() {
                main.abandon(id, *stage);
            }
            return None;
        }
        self.faults.remove(&id);

        self.starting.remove(&id);
        let eligible = capture_target(
            live.opened,
            surface.has_keyboard(window, _cx),
            !live.clip.is_empty(),
        );
        main.placed_page(id, *stage, eligible);
        self.frame.insert(id);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if let Some(frames) = &self.frozen {
            let frame = frames.iter().find(|f| {
                f.id == id && Some(f.navigation) == main.resident(id).and_then(|p| p.presented)
            })?;
            frame.painted.set(true);
            return Some(crate::pages::picture_element(live, Some(&frame.pixels)));
        }
        surface.element().map(|(_, el)| el.into_any_element())
    }

    pub fn placed(&mut self) {
        if let Some(m) = &self.main {
            let mut m = m.borrow_mut();
            // The view itself says whether it is out, and not what was last
            // told of it: one that could not leave is told so again.
            let mut stays = false;
            for (id, (_, surface)) in &mut self.surfaces {
                if !self.frame.contains(id) && surface.is_out() {
                    stays |= surface.hide().is_err();
                }
            }
            self.stays = if stays {
                self.stays.saturating_add(1)
            } else {
                0
            };
            m.placed();
            self.surfaces.retain(|id, (stage, _)| m.holds(*id, *stage));
            self.faults.retain(|id, _| m.exists(*id));
        }
    }
    pub fn end_frame(&mut self, window: &mut Window, cx: &mut App) {
        if !window.is_visible() {
            return;
        }
        self.focus_on_show.take_if(|r| {
            window.focused(cx) != r.prior
                || self.faults.contains_key(&r.card)
                || self
                    .drawn
                    .cards
                    .get(&r.card)
                    .is_some_and(|p| p.gone || p.failed)
        });
        if let Some(r) = &self.focus_on_show
            && r.when == When::Placed
            && self.frame.contains(&r.card)
            && self.main.as_ref().is_none_or(|m| !m.borrow().covered)
            && let Some(shell) = self.shell.clone()
        {
            window.on_next_frame(move |w, cx| {
                let _ = shell.update(cx, |s, cx| s.give_keyboard(w, cx));
            });
        }
        let Some(main) = &self.main else { return };
        let mut drawn = vec![];
        // It is tried again at once a few times, and then whenever something
        // is drawn.
        let stays = (1..=AGAIN).contains(&self.stays);
        let refresh = main.borrow_mut().frame(&mut drawn) || stays;
        drawn.retain(|(id, nav)| {
            self.drawn
                .cards
                .get(id)
                .is_some_and(|p| p.navigation == Some(*nav))
        });
        let mut pages = self.surfaces.values().map(|(_, page)| page);
        if let Some(page) = pages.find(|page| page.has_keyboard(window, cx)) {
            page.take_keyboard();
        }
        if (refresh || !drawn.is_empty())
            && let Some(shell) = self.shell.clone()
        {
            let main = Rc::downgrade(main);
            window.on_next_frame(move |w, cx| {
                if !drawn.is_empty()
                    && w.is_visible()
                    && let Some(main) = main.upgrade()
                {
                    let _ = shell.update(cx, |s, _| s.ack_pages(&mut main.borrow_mut(), &drawn));
                }
                w.refresh();
            });
        }
    }
    /// Passes a press on to the page, at shares of its width and height. What
    /// is returned sends it, and is called outside any borrow of this.
    pub(crate) fn tap(&mut self, id: CardId, x: f32, y: f32) -> Option<Box<dyn FnOnce()>> {
        #[cfg(test)]
        if self.stand_ins.contains_key(&id) {
            self.tapped.push((id, x, y));
            return Some(Box::new(|| ()));
        }
        let (_, surface) = self.surfaces.get(&id)?;
        let tap = surface.tap(x.into(), y.into())?;
        Some(Box::new(move || tap.send()))
    }

    pub fn focus(&mut self, id: CardId, window: &mut Window, cx: &mut App) {
        // Opening a page asks for this before the page is made.
        if !self.frame.contains(&id) || self.main.as_ref().is_some_and(|m| m.borrow().covered) {
            self.focus_on_show = Some(FocusOnShow {
                card: id,
                prior: window.focused(cx),
                when: When::Placed,
            });
            return;
        }
        self.focus_on_show = None;
        if let Some(s) = self.surfaces.get(&id).map(|(_, s)| s) {
            s.focus(window, cx);
        }
        #[cfg(test)]
        if let Some((handle, ..)) = self.stand_ins.get(&id) {
            handle.focus(window, cx);
        }
    }

    pub(crate) fn focus_on_arrival(&mut self, card: CardId, window: &Window, cx: &App) {
        self.focus_on_show = Some(FocusOnShow {
            card,
            prior: window.focused(cx),
            when: When::Arrived,
        });
    }

    pub(crate) fn focus_beside(&mut self, card: CardId, window: &Window, cx: &App) {
        self.focus_on_show = Some(FocusOnShow {
            card,
            prior: window.focused(cx),
            when: When::Beside,
        });
    }

    pub(crate) fn waiting_beside(&self) -> Option<CardId> {
        self.focus_on_show
            .as_ref()
            .filter(|r| r.when == When::Beside)
            .map(|r| r.card)
    }

    /// Check the current owner again at hand-off. A press can come between
    /// placement and the next frame.
    pub(crate) fn give_keyboard(
        &mut self,
        front: Option<CardId>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(request) = self.focus_on_show.take() else {
            return;
        };
        let id = request.card;
        if front != Some(id) || window.focused(cx) != request.prior {
            return;
        }
        // Another app is in front, or the page is not there yet: it waits.
        if !window.is_visible()
            || !window.is_window_active()
            || request.when == When::Beside && !self.presented(id)
        {
            let when = match request.when {
                When::Beside => When::Beside,
                When::Arrived | When::Placed => When::Placed,
            };
            self.focus_on_show = Some(FocusOnShow { when, ..request });
            return;
        }
        self.focus(id, window, cx);
    }

    #[cfg(target_os = "macos")]
    pub fn undo(&mut self, redo: bool) -> bool {
        undo_in_page(redo)
    }

    /// Whoever had the keyboard is not drawn any more, so `to` has it. A page
    /// that was to have it next still is.
    pub(crate) fn keep_keyboard(
        &mut self,
        front: Option<CardId>,
        to: &FocusHandle,
        window: &mut Window,
        cx: &mut App,
    ) {
        let gone = window.focused(cx);
        let covered = self.main.as_ref().is_some_and(|m| m.borrow().covered);
        let front = front.filter(|id| self.frame.contains(id) && !covered);
        let waits = self.focus_on_show.take().filter(|r| r.prior == gone);
        if let Some(id) = front {
            return self.focus(id, window, cx);
        }
        let mut pages = self.surfaces.values().map(|(_, page)| page);
        match pages.find(|page| page.has_keyboard(window, cx)) {
            Some(page) => page.blur(to, window, cx),
            None => to.focus(window, cx),
        }
        self.focus_on_show = waits.map(|r| FocusOnShow {
            prior: Some(to.clone()),
            ..r
        });
    }

    pub(crate) fn cancel_focus(&mut self, id: CardId) {
        self.focus_on_show.take_if(|r| r.card == id);
    }

    pub fn blur(&mut self, id: CardId, to: &FocusHandle, window: &mut Window, cx: &mut App) {
        self.cancel_focus(id);
        if self.starting.contains_key(&id) {
            return;
        }
        match self.surfaces.get(&id).map(|(_, s)| s) {
            Some(s) => s.blur(to, window, cx),
            None => to.focus(window, cx),
        }
    }

    pub fn overlays(&mut self, regions: &[Bounds<Pixels>]) {
        let regions: Vec<Rect> = regions.iter().map(|b| rect(*b)).collect();
        for id in &self.frame {
            if let Some((_, s)) = self.surfaces.get(id) {
                s.overlays(&regions);
            }
        }
    }

    #[cfg(windows)]
    pub fn undo(&mut self, _redo: bool) -> bool {
        false
    }
}
#[cfg(target_os = "macos")]
/// Undoes or redoes typing in the web page that holds the keyboard.
pub fn undo_in_page(redo: bool) -> bool {
    use objc2::ClassType;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_web_kit::WKWebView;
    // SAFETY: GPUI calls this on the main thread; every receiver is a live
    // AppKit object and the selectors have these signatures.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let window: Option<Retained<AnyObject>> = msg_send![&*app, keyWindow];
        let Some(window) = window else { return false };
        let holder: Option<Retained<AnyObject>> = msg_send![&*window, firstResponder];
        let Some(holder) = holder else { return false };
        let page: bool = msg_send![&*holder, isKindOfClass: WKWebView::class()];
        if !page {
            return false;
        }
        let manager: Option<Retained<AnyObject>> = msg_send![&*holder, undoManager];
        if let Some(manager) = manager {
            if redo {
                let _: () = msg_send![&*manager, redo];
            } else {
                let _: () = msg_send![&*manager, undo];
            }
        }
        true
    }
}

pub fn picture_element(live: Live, picture: Option<&Arc<RenderImage>>) -> AnyElement {
    picture_div(live, picture).into_any_element()
}

fn picture_div(live: Live, picture: Option<&Arc<RenderImage>>) -> gpui::Div {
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
        // One that was taken in another shape is cut, and has no edge.
        let picture = img(picture.clone()).object_fit(gpui::ObjectFit::Cover);
        page = page.child(picture.size_full());
    }
    div()
        .absolute()
        .left(c.origin.x)
        .top(c.origin.y)
        .w(c.size.width)
        .h(c.size.height)
        .overflow_hidden()
        .rounded(px(live.radius))
        .when(live.foot, |el| el.rounded_t(px(0.)))
        .child(page)
}
