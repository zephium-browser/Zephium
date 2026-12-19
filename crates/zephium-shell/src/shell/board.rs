//! How cards look on the canvas, and which pages are live on it.

mod face;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use super::CardId;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, img, point, px, size, AnyElement, AnyView, App, AppContext as _, Bounds, Context,
    IntoElement, ObjectFit, ParentElement, Pixels, Render, SharedString, Styled, StyledImage as _,
    Window,
};
use zephium_canvas::model::{Detail, Id, Rect};
use zephium_canvas::{CardFrame, Cards, PagePlacement, Shape};
use zephium_ui::look::Look;
use zephium_ui::parts::ground::paint_dots;
use zephium_ui::tokens::{radius, ActiveLook as _};

use zephium_ui::parts::RunState;

pub(super) use face::run_state;
use face::{paint_card, plate, Plan};

use crate::media::Media;
use crate::motion::Fade;
use crate::pages::{Live, Pages};

/// The smallest scale at which a page on the canvas is worth reading live.
pub const READABLE: f32 = 0.42;
/// The same while an agent works on it: what happens there is followed from
/// farther off.
pub const FOLLOWED: f32 = 0.22;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Page,
    Note,
    Image,
    File { size: SharedString },
}

/// What a card shows, kept in step with the store by the shell.
#[derive(Clone, Debug)]
pub struct Face {
    pub kind: Kind,
    pub title: SharedString,
    pub site: Option<String>,
    pub url: Option<String>,
    pub body: Option<SharedString>,
}

pub struct Board {
    pub faces: HashMap<CardId, Face>,
    pub media: Media,
    pub look: Look,
    /// Width a page is laid out at: the open card's width.
    pub doc_width: f32,
    /// Centre of the canvas, in window pixels.
    pub center: gpui::Point<Pixels>,
    /// The card filling the view, once it has arrived.
    pub open: Option<CardId>,
    /// Live pages fading in over their picture.
    pub reveals: HashMap<CardId, Fade>,
    pub loading: HashSet<CardId>,
    pub crashed: HashSet<CardId>,
    pub notes: HashMap<CardId, AnyView>,
    /// Pages kept as pictures for now, such as one about to travel.
    pub hold: HashSet<CardId>,
    pub reduce_motion: bool,
    pub icons: super::icons::Icons,
    /// Cards a running workflow is using, with what it is doing there.
    pub runs: HashMap<CardId, (super::flow::RunState, gpui::SharedString)>,
}

impl Board {
    pub fn new(look: Look) -> Self {
        Self {
            faces: HashMap::new(),
            media: Media::default(),
            look,
            doc_width: 1000.,
            center: point(px(600.), px(400.)),
            open: None,
            reveals: HashMap::new(),
            loading: HashSet::new(),
            crashed: HashSet::new(),
            notes: HashMap::new(),
            hold: HashSet::new(),
            reduce_motion: false,
            icons: Default::default(),
            runs: HashMap::new(),
        }
    }

    /// A card's icon, tuned to show on this appearance.
    pub fn icon(
        &self,
        id: CardId,
        site: Option<&str>,
    ) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let icon = self.media.icon(id, site)?;
        Some(self.icons.tune(icon, self.look.is_dark()))
    }

    /// A site's icon, tuned to show on this appearance.
    pub fn site_icon(&self, site: &str) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let icon = self.media.site_icon(site)?;
        Some(self.icons.tune(icon, self.look.is_dark()))
    }
}

struct Blank;
impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub struct Painter {
    pub board: Rc<RefCell<Board>>,
    pub pages: Rc<RefCell<dyn Pages>>,
    live: RefCell<HashMap<CardId, Vec<AnyElement>>>,
    entered: RefCell<Option<CardId>>,
    blank: Option<AnyView>,
}

impl Painter {
    pub fn new(board: Rc<RefCell<Board>>, pages: Rc<RefCell<dyn Pages>>) -> Self {
        Self {
            board,
            pages,
            live: RefCell::default(),
            entered: RefCell::default(),
            blank: None,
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
        self.board
            .borrow()
            .faces
            .get(&id)
            .map(|f| f.title.clone())
            .unwrap_or_default()
    }

    fn full(&mut self, id: Id, _: &mut Window, cx: &mut App) -> AnyView {
        let id = CardId::from(id);
        if let Some(note) = self.board.borrow().notes.get(&id) {
            return note.clone();
        }
        self.blank
            .get_or_insert_with(|| cx.new(|_| Blank).into())
            .clone()
    }

    fn page(&self, frame: &CardFrame) -> Option<Rect> {
        let id = CardId::from(frame.id);
        let board = self.board.borrow();
        let face = board.faces.get(&id)?;
        if face.kind != Kind::Page || board.hold.contains(&id) {
            return None;
        }
        if frame.entered {
            *self.entered.borrow_mut() = Some(id);
            return Some(rect(Plan::of(frame).pane));
        }
        if frame.opening > 0. || frame.detail != Detail::Full {
            return None;
        }
        let slot = rect(Plan::of(frame).pane);
        let state = board.runs.get(&id).map(|(state, _)| *state);
        let least = match state.map(run_state) {
            Some(RunState::Working(_) | RunState::Waiting) => FOLLOWED,
            _ => READABLE,
        };
        (slot.size.x / board.doc_width >= least).then_some(slot)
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
        window.paint_quad(gpui::fill(area, look.tone.well).corner_radii(corner));
        let pan = point(px(origin.x), px(origin.y)) - area.origin;
        paint_dots(area, pan, zoom, window, cx);
        true
    }

    fn pages(&mut self, placements: &[PagePlacement], window: &mut Window, cx: &mut App) {
        let entered = self.entered.borrow_mut().take();
        let mut live = self.live.borrow_mut();
        live.clear();
        let mut board = self.board.borrow_mut();
        let mut pages = self.pages.borrow_mut();
        pages.begin_place();
        let center = board.center;
        let distance = |p: &PagePlacement| {
            let c = p.bounds.center();
            (c.x - f32::from(center.x)).hypot(c.y - f32::from(center.y))
        };
        let mut chosen: Vec<&PagePlacement> = placements
            .iter()
            .filter(|p| Some(CardId::from(p.id)) != entered)
            .collect();
        chosen.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
        chosen.truncate(pages.live_limit());
        chosen.extend(
            placements
                .iter()
                .filter(|p| Some(CardId::from(p.id)) == entered),
        );

        let mut shown = HashSet::new();
        for p in chosen {
            let id = CardId::from(p.id);
            let Some(face) = board.faces.get(&id).cloned() else {
                continue;
            };
            if !pages.exists(id) {
                let Some(url) = face.url.clone() else {
                    continue;
                };
                if !pages.open(id, &url) {
                    continue;
                }
            }
            let open = Some(CardId::from(p.id)) == entered;
            let slot = bounds(p.bounds);
            let clip = bounds(p.clip);
            let place = Live {
                bounds: slot,
                clip,
                radius: if open { f32::from(radius::well()) } else { 0. },
                foot: open,
                scale: if open {
                    1.
                } else {
                    (p.bounds.size.x / board.doc_width).clamp(0.05, 1.)
                },
                order: p.order as i32,
            };
            let Some(mut element) = pages.place(id, place, window, cx) else {
                continue;
            };
            let origin = point(px(0.), px(0.));
            let space = window.viewport_size().into();
            element.prepaint_as_root(origin, space, window, cx);
            let mut layers = vec![element];
            shown.insert(id);
            let presented = pages.presented(id);
            let duration = if board.reduce_motion {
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
                            .bg(tone)
                            .map(|el| match picture {
                                Some(picture) => el.child(
                                    img(picture).w_full().h_full().object_fit(ObjectFit::Cover),
                                ),
                                None => {
                                    let icon = board.icon(id, face.site.as_deref());
                                    let near = p.scale;
                                    el.child(
                                        canvas(
                                            |_, _, _| (),
                                            move |at, _, window, cx| {
                                                let look = cx.look();
                                                plate(at, px(0.), icon, near, &look, window, cx)
                                            },
                                        )
                                        .size_full(),
                                    )
                                }
                            }),
                    )
                    .into_any_element();
                cover.prepaint_as_root(origin, space, window, cx);
                layers.push(cover);
            }
            live.insert(id, layers);
        }
        pages.placed();
        board.reveals.retain(|id, _| shown.contains(id));
    }

    fn paint(&self, frame: &CardFrame, window: &mut Window, cx: &mut App) {
        let id = CardId::from(frame.id);
        let board = self.board.borrow();
        let Some(face) = board.faces.get(&id) else {
            return;
        };
        let live = |window: &mut Window, cx: &mut App| {
            let Some(layers) = self.live.borrow_mut().remove(&id) else {
                return false;
            };
            for mut layer in layers {
                layer.paint(window, cx);
            }
            true
        };
        // A note that is open, or near enough to write in, is a view.
        let writes = frame.detail == Detail::Full && board.notes.contains_key(&id);
        paint_card(frame, face, &board, live, writes, window, cx);
    }

    fn over(&self, frame: &CardFrame, cx: &mut App) -> Option<AnyElement> {
        let board = self.board.borrow();
        let face = board.faces.get(&CardId::from(frame.id))?;
        face::over(frame, face, &board, cx)
    }

    fn group(&self, shape: &Shape, at: Rect, zoom: f32, window: &mut Window, cx: &mut App) {
        face::group(shape, at, zoom, window, cx);
    }

    fn link(&self, from: Rect, to: Rect, window: &mut Window, cx: &mut App) {
        face::link(from, to, window, cx);
    }
}
