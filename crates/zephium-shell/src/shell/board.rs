//! How cards look on the canvas, and which pages are live on it.

pub(super) mod face;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use super::CardId;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, size, AnyElement, AnyView, App, Bounds, IntoElement, ParentElement,
    Pixels, SharedString, Styled, Window,
};
use zephium_canvas::model::rows::Wants;
use zephium_canvas::model::{Detail, Id, Rect};
use zephium_canvas::{CardFrame, Cards, PagePlacement, Shape};
use zephium_ui::look::Look;
use zephium_ui::parts::ground::paint_dots;
use zephium_ui::tokens::{radius, ActiveLook as _};

use zephium_ui::parts::RunState;

pub(super) use face::{highest, run_state};
use face::{paint_card, Plan, Unseen};

use crate::media::Media;
use crate::motion::Fade;
use crate::pages::{Live, Surfaces};

/// The smallest scale at which a page on the canvas is worth reading live.
pub const READABLE: f32 = 0.42;
/// A page already live stays so a little longer, so a small zoom back and
/// forth does not switch it on and off.
const STILL_READABLE: f32 = 0.39;
/// The same while an agent works on it: what happens there is followed from
/// farther off.
pub const FOLLOWED: f32 = 0.22;
/// How wide a page is laid out at least, however small its place is.
pub const READ_WIDE: f32 = 840.;
/// How large a page stands on the canvas until somebody changes it: as large
/// as what it was found with, so that both are read at one distance. It is
/// laid out as wide as it needs and drawn smaller.
pub const PAGE: Wants = Wants::new(512., 400.);
/// Below this a page read in a small place is drawn smaller as a whole.
const WHOLE: f32 = 0.6;
/// The height of a page nobody sees, as a share of its width.
const NEEDED_HIGH: f32 = 0.7;

/// Use the same pixel rounding and bar as the card on its last frame.
pub(super) fn open_pane(at: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
    Plan::at(at, 1., 1., 1. / window.scale_factor()).pane
}

/// Where a page lies that a run needs and nobody sees. It stays alive while a
/// window shows a point of it, and this one is in the window's round corner,
/// out of sight and reach.
pub fn out_of_sight(doc_width: f32, window: &Window) -> Live {
    let point = size(px(1.), px(1.)) / window.scale_factor();
    let end = window.viewport_size();
    let corner = gpui::point(end.width - point.width, end.height - point.height);
    let wide = px(doc_width);
    Live {
        bounds: Bounds::new(corner, size(wide, wide * NEEDED_HIGH)),
        clip: Bounds::new(corner, point),
        within: None,
        radius: 0.,
        foot: false,
        opened: false,
        scale: 1.,
        laid: None,
        order: 0,
        under: None,
    }
}

/// Draws such a page once everything else lies in its place. The canvas ends
/// before the window does and would cut the corner off, and a page with no
/// point left in the window goes to sleep.
pub fn keep_awake(mut page: AnyElement, window: &mut Window, cx: &mut App) {
    page.layout_as_root(window.viewport_size().into(), window, cx);
    window.defer_draw(page, gpui::Point::default(), 0, None);
}

/// The second of two open pages: where it lies in the window, and what of it
/// is seen there.
#[derive(Clone, Copy, PartialEq)]
pub struct Beside {
    pub id: CardId,
    pub at: Bounds<Pixels>,
    pub seen: Bounds<Pixels>,
}

/// The first of two open pages while the second comes or goes over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FirstLaid {
    pub wide: Pixels,
    /// How wide it is seen, where the ground between the two begins.
    pub seen: Pixels,
    /// The second comes; it goes otherwise.
    pub comes: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Calendar,
    Page,
    Note,
    Task(
        crate::model::ResourceId,
        Option<Box<zephium_core::product::TaskPin>>,
        gpui::WeakEntity<super::Shell>,
    ),
    Image,
    File {
        size: SharedString,
    },
}

/// What a card shows, kept in step with the store by the shell.
#[derive(Clone, Debug)]
pub struct Face {
    pub pdf: bool,
    pub kind: Kind,
    pub title: SharedString,
    pub site: Option<String>,
    pub url: Option<String>,
    pub body: Option<face::NotePreview>,
}

/// What a screen reader is told a card is: its name, then what kind it is,
/// which sight gets from how the card looks.
pub(crate) fn spoken(title: &str, kind: &str) -> SharedString {
    let title = title.trim();
    if title.is_empty() {
        let mut letters = kind.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        return first.chain(letters).collect::<String>().into();
    }
    format!("{title}, {kind}").into()
}

pub struct Board {
    pub faces: HashMap<CardId, Face>,
    /// Cards drawn by their own layer and not by a face, as they are spoken.
    pub spoken: HashMap<CardId, SharedString>,
    pub watches: HashMap<CardId, gpui::SharedString>,
    /// What a coding agent put here, by the mark of its maker.
    pub makers: HashMap<CardId, zephium_ui::maker::Maker>,
    pub media: Media,
    pub look: Look,
    /// Width a page is laid out at: the open card's width.
    pub doc_width: f32,
    /// How wide each page of the canvas is laid out for its place there.
    pub seated: HashMap<CardId, f32>,
    /// Those that lie in an answer to be read.
    pub read: HashSet<CardId>,
    /// Centre of the canvas, in window pixels.
    pub center: gpui::Point<Pixels>,
    /// As much of the canvas as the sidebar leaves free.
    pub seen: crate::pages::Canvas,
    /// The card filling the view, once it has arrived.
    pub open: Option<CardId>,
    /// The destination of a page opening from the canvas, even before it enters the window.
    pub opening: Option<(CardId, Bounds<Pixels>)>,
    /// Live pages fading in over their picture.
    pub reveals: HashMap<CardId, Fade>,
    /// Pages that drew themselves, or had long enough for it.
    pub stood: HashSet<CardId>,
    pub loading: HashSet<CardId>,
    pub devices: HashMap<CardId, zephium_ui::parts::Indicators>,
    pub(super) interruptions: HashMap<CardId, super::capture::Interruption>,
    /// Pages a run has open and has found nothing on yet.
    pub unread: HashSet<CardId>,
    pub crashed: HashSet<CardId>,
    /// Why a page did not come. Nothing of it can be live.
    pub halted: HashMap<CardId, SharedString>,
    /// A stop screen replaces the native view until Back or a retry.
    pub stopped: Vec<CardId>,
    pub notes: HashMap<CardId, AnyView>,
    /// The card that opens or closes, and the most its page is high on that
    /// way, as a part of its width.
    pub highest: Option<(CardId, f32)>,
    pub reduce_motion: bool,
    pub icons: super::icons::Icons,
    /// Installed extensions by their id, which is also the site of their
    /// own pages.
    pub extensions: HashMap<String, Extension>,
    /// Cards a running workflow is using, with what it is doing there.
    pub runs: HashMap<CardId, (super::flow::RunState, gpui::SharedString)>,
    /// The page a run needs. It stays live wherever the view goes.
    pub needed: Option<CardId>,
    /// The page the person uses in its place on the canvas.
    pub in_use: Option<CardId>,
    /// Who answers to a press on a card.
    pub shell: gpui::WeakEntity<super::Shell>,
    pub tiles: Vec<Beside>,
    pub beside: Option<Beside>,
    /// The one tile is what an agent serves, beside its words.
    pub staged: bool,
    /// How the first of them is laid out while they are on their way.
    pub first_laid: Option<FirstLaid>,
    /// Where words stand on the ground itself, which has no dots there.
    pub clear: Vec<Rect>,
    /// Its only card is still on its way here and drawn by somebody else.
    pub waits: bool,
    /// What stands over it while nothing lies on it.
    pub(super) sky: Option<super::sky::Laid>,
    /// Live pages that reach beyond the canvas, from back to front.
    beyond: Vec<AnyElement>,
}

/// What a page that belongs to an extension goes by.
pub struct Extension {
    pub name: SharedString,
    pub icon: Option<std::sync::Arc<gpui::RenderImage>>,
}

impl Board {
    /// The words for a site: an extension's name, or the site itself.
    pub fn site_words(&self, site: &str) -> SharedString {
        match self.extensions.get(site) {
            Some(own) => own.name.clone(),
            None if site.len() == 32 && !site.contains('.') => "Extension".into(),
            None => site.to_owned().into(),
        }
    }

    /// How wide a page on the canvas is laid out before it is made smaller.
    pub(super) fn width_of(&self, card: CardId) -> f32 {
        self.seated.get(&card).copied().unwrap_or(self.doc_width)
    }

    /// A card in the hand uses the canvas face without attaching a live page.
    pub(super) fn lifted(
        &self,
        id: CardId,
        at: Bounds<Pixels>,
        scale: f32,
        w: &mut Window,
        cx: &mut App,
    ) {
        let Some(face) = self.faces.get(&id) else {
            return;
        };
        let frame = CardFrame {
            id: super::canvas_id(id),
            bounds: rect(at),
            detail: Detail::Full.at(scale),
            scale,
            text_size: None,
            pixel: 1. / w.scale_factor(),
            selected: false,
            focused: false,
            over: false,
            lift: 1.,
            entered: false,
            opening: 0.,
            image: None,
        };
        paint_card(&frame, face, self, |_, _| false, (false, false), w, cx);
    }

    pub fn new(look: Look, shell: gpui::WeakEntity<super::Shell>) -> Self {
        Self {
            faces: HashMap::new(),
            spoken: HashMap::new(),
            media: Media::default(),
            look,
            doc_width: 1000.,
            seated: HashMap::new(),
            read: HashSet::new(),
            center: point(px(600.), px(400.)),
            seen: crate::pages::Canvas::default(),
            open: None,
            opening: None,
            reveals: HashMap::new(),
            stood: HashSet::new(),
            loading: HashSet::new(),
            devices: Default::default(),
            interruptions: Default::default(),
            unread: HashSet::new(),
            crashed: HashSet::new(),
            halted: HashMap::new(),
            stopped: Vec::new(),
            notes: HashMap::new(),
            waits: false,
            highest: None,
            reduce_motion: false,
            icons: Default::default(),
            extensions: HashMap::new(),
            runs: HashMap::new(),
            watches: HashMap::new(),
            makers: HashMap::new(),
            needed: None,
            in_use: None,
            shell,
            tiles: Vec::new(),
            beside: None,
            staged: false,
            first_laid: None,
            clear: Vec::new(),
            sky: None,
            beyond: Vec::new(),
        }
    }

    /// A card's icon, tuned to show on this appearance.
    pub fn icon(
        &self,
        id: CardId,
        site: Option<&str>,
    ) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let own = site.and_then(|s| self.extensions.get(s));
        let icon = own
            .and_then(|own| own.icon.clone())
            .or_else(|| self.media.icon(id, site))
            .or_else(|| site.and_then(|s| self.icons.bundled(s)))?;
        Some(self.icons.tune(icon, self.look.is_dark()))
    }

    /// A page that has loaded is often still an empty sheet, or one with a
    /// hole where its picture comes. What was known of it stays until it shows
    /// as much itself, or had its time. Who pressed it wants the page itself.
    fn may_be_bare(&self, id: CardId) -> bool {
        !self.stood.contains(&id) && self.in_use != Some(id)
    }

    /// A site's icon, tuned to show on this appearance.
    pub fn site_icon(&self, site: &str) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let own = self.extensions.get(site);
        let icon = own
            .and_then(|own| own.icon.clone())
            .or_else(|| self.media.site_icon(site))
            .or_else(|| self.icons.bundled(site))?;
        Some(self.icons.tune(icon, self.look.is_dark()))
    }
}

/// A card that fills the view or is on its way.
#[derive(Clone, Copy)]
struct Entered {
    id: CardId,
    corner: f32,
}

pub struct Painter {
    pub board: Rc<RefCell<Board>>,
    pub pages: Rc<RefCell<Surfaces>>,
    live: RefCell<HashMap<CardId, Vec<AnyElement>>>,
    entered: RefCell<Option<Entered>>,
}

impl Painter {
    pub fn new(board: Rc<RefCell<Board>>, pages: Rc<RefCell<Surfaces>>) -> Self {
        Self {
            board,
            pages,
            live: RefCell::default(),
            entered: RefCell::default(),
        }
    }
}

fn rect(b: Bounds<Pixels>) -> Rect {
    Rect::new(
        b.left().into(),
        b.top().into(),
        b.size.width.into(),
        b.size.height.into(),
    )
}

fn bounds(r: Rect) -> Bounds<Pixels> {
    Bounds::new(
        point(px(r.origin.x), px(r.origin.y)),
        size(px(r.size.x), px(r.size.y)),
    )
}

impl Cards for Painter {
    fn label(&self, id: Id) -> SharedString {
        let id = CardId::from(id);
        let board = self.board.borrow();
        let Some(face) = board.faces.get(&id) else {
            return board.spoken.get(&id).cloned().unwrap_or_default();
        };
        let kind = match &face.kind {
            _ if face.pdf => "PDF",
            Kind::Page => "page",
            Kind::Note => "note",
            Kind::Task(..) => "task",
            Kind::Image => "picture",
            Kind::File { .. } => "file",
            Kind::Calendar => return "Calendar".into(),
        };
        spoken(&face.title, kind)
    }

    fn full(&mut self, id: Id, _: &mut Window, _: &mut App) -> Option<AnyView> {
        let board = self.board.borrow();
        let note = board.notes.get(&CardId::from(id));
        note.filter(|_| !board.waits).cloned()
    }

    fn page(&self, frame: &CardFrame) -> Option<Rect> {
        let id = CardId::from(frame.id);
        let board = self.board.borrow();
        let face = board.faces.get(&id)?;
        if face.kind != Kind::Page {
            return None;
        }
        let plan = Plan::of(frame);
        let slot = rect(plan.pane);
        if frame.opening > 0. {
            *self.entered.borrow_mut() = Some(Entered {
                id,
                corner: f32::from(plan.corner) * frame.opening,
            });
            return Some(slot);
        }
        // An unopened document always shows its first page. A live viewer
        // would cover it and retain a native process just for a thumbnail.
        if face.pdf || board.halted.contains_key(&id) {
            return None;
        }
        let state = board.runs.get(&id).map(|(state, _)| run_state(*state));
        let least = match state {
            Some(RunState::Working(_) | RunState::Waiting) => FOLLOWED,
            _ if board.needed == Some(id) || board.in_use == Some(id) => FOLLOWED,
            _ if board.reveals.contains_key(&id) => STILL_READABLE,
            _ => READABLE,
        };
        (slot.size.x / board.width_of(id) >= least).then_some(slot)
    }

    /// Down to what is followed: then the page can be brought nearer from
    /// where it lies, and is live on the way.
    fn still(&self, frame: &CardFrame) -> Option<Rect> {
        let id = CardId::from(frame.id);
        let board = self.board.borrow();
        let page = board.faces.get(&id)?.kind == Kind::Page;
        let page = page && !board.halted.contains_key(&id);
        let slot = page.then(|| rect(Plan::of(frame).pane))?;
        (slot.size.x / board.width_of(id) >= FOLLOWED).then_some(slot)
    }

    fn ground(
        &self,
        area: Bounds<Pixels>,
        origin: zephium_canvas::model::Point,
        zoom: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let look = cx.look();
        let corner = radius::well();
        let pan = point(px(origin.x), px(origin.y)) - area.origin;
        #[cfg(feature = "measure")]
        if super::measure::material_ground(area, pan, zoom, window, cx) {
            return true;
        }
        window.paint_quad(gpui::fill(area, look.tone.well).corner_radii(corner));
        paint_dots(area, pan, zoom, window, cx);
        if let Some(sky) = &self.board.borrow().sky {
            sky.paint(area, window);
        }
        for clear in &self.board.borrow().clear {
            let at = Rect {
                origin: clear.origin.scaled(zoom) + origin,
                size: clear.size.scaled(zoom),
            };
            let at = bounds(at).intersect(&area);
            window.paint_quad(gpui::fill(at, look.tone.well));
        }
        true
    }

    fn beside(&self) -> Vec<AnyElement> {
        std::mem::take(&mut self.board.borrow_mut().beyond)
    }

    fn in_use(&self, card: Id) -> bool {
        self.board.borrow().in_use == Some(card.into())
    }

    #[cfg(target_os = "macos")]
    fn passes_wheel(&self) {
        zephium_page_surface::pass_wheel();
    }

    fn interactive(&self, card: Id) -> bool {
        let id = CardId::from(card);
        self.live.borrow().contains_key(&id) && self.board.borrow().reveals.contains_key(&id)
    }

    fn pressed(&mut self) {
        self.board.borrow_mut().in_use = None;
    }

    fn pages(
        &mut self,
        placements: &[PagePlacement],
        manipulating: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let entered = self.entered.borrow_mut().take();
        let mut live = self.live.borrow_mut();
        live.clear();
        let mut board = self.board.borrow_mut();
        // The shell also changes the shared board without moving the camera.
        let _ = board.shell.read_with(cx, |_, _| ());
        board.beyond.clear();
        let mut pages = self.pages.borrow_mut();

        let center = board.center;
        let distance = |p: &PagePlacement| {
            let c = p.bounds.center();
            (c.x - f32::from(center.x)).hypot(c.y - f32::from(center.y))
        };
        let tiles: Vec<_> = board
            .tiles
            .iter()
            .filter(|_| entered.is_some() || board.staged)
            .enumerate()
            .map(|(i, t)| PagePlacement {
                id: crate::shell::canvas_id(t.id),
                bounds: rect(t.at),
                clip: rect(t.seen),
                scale: 1.,
                display_scale: window.scale_factor(),
                order: placements.len() + i,
                moving: false,
                destination: None,
            })
            .collect();
        let beside = board.beside.filter(|_| entered.is_some());
        let beside = beside.map(|beside| PagePlacement {
            id: crate::shell::canvas_id(beside.id),
            bounds: rect(beside.at),
            clip: rect(beside.seen),
            scale: 1.,
            display_scale: window.scale_factor(),
            order: placements.len(),
            moving: false,
            destination: None,
        });
        let mut chosen: Vec<&PagePlacement> = placements
            .iter()
            .filter(|p| entered.is_none_or(|e| e.id != p.id.into()))
            .filter(|p| beside.is_none_or(|b| b.id != p.id))
            .collect();
        if manipulating {
            chosen.retain(|p| pages.at_hand(p.id.into()));
        }
        let needed = board
            .needed
            .filter(|id| !board.stopped.contains(id))
            .filter(|id| !manipulating || pages.at_hand(*id));
        let spare = |p: &PagePlacement| Some(CardId::from(p.id)) != needed;
        chosen.sort_by(|a, b| {
            let order = distance(a).total_cmp(&distance(b));
            spare(a)
                .cmp(&spare(b))
                .then_with(|| {
                    (Some(b.id.into()) == board.in_use).cmp(&(Some(a.id.into()) == board.in_use))
                })
                .then(order)
        });
        // A page nobody sees takes one of the places.
        let unseen = needed.filter(|_| {
            tiles.len() < 4 && placements.iter().chain(&beside).chain(&tiles).all(spare)
        });
        // Two open pages cover all the others.
        chosen.truncate(match (beside.is_some(), unseen.is_some()) {
            (true, _) => 0,
            (_, true) => 1,
            _ => 2,
        });
        chosen.extend(&beside);
        chosen.extend(
            placements
                .iter()
                .filter(|p| entered.is_some_and(|e| e.id == p.id.into())),
        );
        if !tiles.is_empty() {
            chosen.clear();
            chosen.extend(&tiles);
        }
        // A new page loads behind its picture. Only a page already at hand
        // travels with its card, even after the hidden controller attaches.
        let comes = board.first_laid.and(beside).map(|b| b.id);
        let mut wanted = Vec::with_capacity(3);
        let pixel = 1. / window.scale_factor();
        if !manipulating
            && let Some((id, at)) = board.opening
            && !pages.at_hand(id)
            && (board.first_laid.is_some()
                || !placements
                    .iter()
                    .any(|p| CardId::from(p.id) == id && !p.moving))
            && pages.start(id, at, 1.)
        {
            wanted.push(id);
        }
        chosen.retain(|p| {
            let id = CardId::from(p.id);
            if board.stopped.contains(&id) || wanted.contains(&id) {
                return false;
            }
            let rests = !p.moving && comes != Some(p.id);
            if (rests && !manipulating) || pages.at_hand(id) {
                wanted.push(id);
                return true;
            }
            if manipulating || entered.is_some_and(|e| e.id == id) {
                return false;
            }
            let second = comes == Some(p.id);
            if second && board.first_laid.is_some_and(|first| !first.comes) {
                return false;
            }
            let at = p.destination.map_or_else(
                || bounds(p.bounds),
                |(card, zoom)| Plan::at(bounds(card), zoom, 0., pixel).pane,
            );
            let scale = if second {
                1.
            } else {
                (f32::from(at.size.width) / board.width_of(id)).clamp(0.05, 1.)
            };
            if pages.start(id, at, scale) {
                wanted.push(id);
            }
            false
        });
        if let Some(id) = unseen
            && !wanted.contains(&id)
        {
            wanted.push(id);
        }
        let mut shown = HashSet::new();
        if manipulating {
            pages.moving();
        } else {
            pages.begin_place(wanted, window, cx);
        }
        let unseen = unseen
            .and_then(|id| pages.place(id, out_of_sight(board.doc_width, window), window, cx));
        for p in chosen {
            let id = CardId::from(p.id);
            let Some(face) = board.faces.get(&id).cloned() else {
                continue;
            };
            let second = !tiles.is_empty() || beside.is_some_and(|b| b.id == p.id);
            // The second of two lies as the first does, and never travels.
            let entered = entered
                .filter(|e| second || e.id == id)
                .map(|e| Entered { id, ..e });
            let mut slot = bounds(p.bounds);
            let mut clip = bounds(p.clip);
            let mut under = None;
            let wide = match entered {
                Some(_) => px(board.doc_width),
                None => slot.size.width,
            };
            let scale = match entered {
                Some(_) => 1.,
                None => (p.bounds.size.x / board.width_of(id)).clamp(0.05, 1.),
            };
            let high = match board.highest {
                Some((on, high)) if on == id && entered.is_some() => high,
                _ => p.bounds.size.y / p.bounds.size.x,
            };
            let mut laid = p.moving.then(|| size(wide, wide * high));
            let mut scale = scale;
            // A page never sets its words smaller than it can read them, so
            // made very small it would fall apart. It is laid out as wide as
            // it needs and drawn smaller as a whole.
            let seated = || board.seated.contains_key(&id);
            let followed = scale < READABLE && board.in_use != Some(id);
            if entered.is_none() && (followed || scale < WHOLE && seated()) {
                let wide = px(board.width_of(id));
                laid = Some(size(wide, wide * high));
                scale = 1.;
            }
            if let Some(first) = board.first_laid.filter(|_| entered.is_some() && !p.moving) {
                // Neither is laid out anew on the way. The first gets its whole
                // width back at once, for it is seen more and more.
                if second {
                    laid = Some(slot.size);
                } else {
                    slot.size.width = first.wide;
                    laid = first.comes.then_some(slot.size);
                    if cfg!(target_os = "macos") {
                        // Pages reach the screen a frame before what is drawn
                        // around them. So this one lies there whole, and the
                        // other and the ground between them move over it.
                        clip.size.width = first.wide;
                        under = Some(zephium_page_surface::Under {
                            from: f64::from(first.seen),
                            ground: cx.look().tone.well.into(),
                        });
                    }
                }
            }
            let place = Live {
                bounds: slot,
                clip,
                within: Some(board.seen),
                radius: match entered {
                    Some(e) => e.corner,
                    None if board.staged => zephium_ui::tokens::radius::card().into(),
                    None => 0.,
                },
                foot: entered.is_some(),
                opened: entered.is_some(),
                scale,
                laid,
                order: p.order as i32,
                under,
            };
            let Some(mut element) = pages.place(id, place, window, cx) else {
                continue;
            };
            let defer = second || under.is_some();
            let origin = point(px(0.), px(0.));
            let space = window.viewport_size().into();
            if !defer {
                element.prepaint_as_root(origin, space, window, cx);
            }
            let mut layers = vec![element];
            shown.insert(id);
            // Nothing is seen of a page on the canvas before it has loaded,
            // or it would flash white. What was seen once stays.
            let waits = board.loading.contains(&id) || board.unread.contains(&id);
            let blank = entered.is_none()
                && (waits || board.may_be_bare(id))
                && !board.reveals.contains_key(&id);
            let presented = pages.presented(id) && !blank;
            // A page that comes beside another moves by itself, and a picture
            // fading over it would not keep up.
            let comes = second && board.first_laid.is_some();
            let duration = if board.reduce_motion || comes {
                Duration::ZERO
            } else {
                zephium_ui::motion::REVEAL
            };
            let now = cx.background_executor().now();
            let alpha = if presented {
                let fade = *board
                    .reveals
                    .entry(id)
                    .or_insert_with(|| Fade::start(now, duration));
                let (t, running) = fade.progress(now);
                if running {
                    window.request_animation_frame();
                }
                1. - t
            } else {
                board.reveals.remove(&id);
                1.
            };
            if alpha > 0. {
                let picture = board.media.picture(id);
                let tone = cx.look().tone.raised;
                let mut cover = div()
                    .absolute()
                    .left(clip.origin.x)
                    .top(clip.origin.y)
                    .w(clip.size.width)
                    .h(clip.size.height)
                    .overflow_hidden()
                    .opacity(alpha)
                    .child(
                        div()
                            .absolute()
                            .left(slot.origin.x - clip.origin.x)
                            .top(slot.origin.y - clip.origin.y)
                            .w(slot.size.width)
                            .h(slot.size.height)
                            .overflow_hidden()
                            .map(|el| match picture {
                                // From its top left, as on the card itself.
                                Some(picture) => el.child(
                                    canvas(
                                        |_, _, _| (),
                                        move |at, _, window, _| {
                                            super::paint::cover(
                                                window,
                                                at,
                                                Default::default(),
                                                picture,
                                            )
                                        },
                                    )
                                    .size_full(),
                                ),
                                None => {
                                    let unseen = Unseen::of(&board, id, &face);
                                    let near = p.scale;
                                    // Only without a picture: under one, the
                                    // ground would darken the page as both fade.
                                    el.bg(tone).child(
                                        canvas(
                                            |_, _, _| (),
                                            move |at, _, window, cx| {
                                                let look = cx.look();
                                                unseen.paint(at, px(0.), near, &look, window, cx)
                                            },
                                        )
                                        .size_full(),
                                    )
                                }
                            }),
                    )
                    .into_any_element();
                if !defer {
                    cover.prepaint_as_root(origin, space, window, cx);
                }
                layers.push(cover);
            }
            if second {
                board.beyond.extend(layers);
            } else if under.is_some() {
                board.beyond.splice(..0, layers);
            } else {
                live.insert(id, layers);
            }
        }
        if let Some(page) = unseen {
            keep_awake(page, window, cx);
        }
        pages.placed();
        pages.end_frame(window, cx);
        board.reveals.retain(|id, _| shown.contains(id));
    }

    fn paint(&self, frame: &CardFrame, window: &mut Window, cx: &mut App) {
        let id = CardId::from(frame.id);
        let board = self.board.borrow();
        let Some(face) = board.faces.get(&id).filter(|_| !board.waits) else {
            return;
        };
        let live = |window: &mut Window, cx: &mut App| {
            let Some(layers) = self.live.borrow_mut().remove(&id) else {
                // Between pages in a grid only ground shows, no picture.
                return !board.tiles.is_empty();
            };
            for mut layer in layers {
                layer.paint(window, cx);
            }
            true
        };
        // A note that is open, or near enough to write in, is a view.
        let note = board
            .notes
            .get(&id)
            .filter(|_| frame.detail == Detail::Full);
        let writes = note.is_some();
        // Where one writes, the cursor says enough.
        let written = note
            .and_then(|view| view.clone().downcast::<super::note::NoteView>().ok())
            .is_some_and(|view| view.read(cx).is_written(window, cx));
        paint_card(frame, face, &board, live, (writes, written), window, cx);
    }

    fn over(&self, frame: &CardFrame, cx: &mut App) -> Option<AnyElement> {
        let board = self.board.borrow();
        let id = CardId::from(frame.id);
        let face = board.faces.get(&id)?;
        if board.waits {
            return None;
        }
        face::over(frame, face, &board, cx)
    }

    fn group(&self, shape: &Shape, at: Rect, zoom: f32, window: &mut Window, cx: &mut App) {
        face::group(shape, at, zoom, window, cx);
    }

    fn link(&self, from: Rect, to: Rect, window: &mut Window, cx: &mut App) {
        face::link(from, to, window, cx);
    }
}
