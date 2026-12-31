//! The work of every coding agent here, drawn over the canvas where its card
//! lies.

use gpui::prelude::FluentBuilder as _;
use zephium_canvas::model::rows::Wants;
use zephium_ui::movement::Opening;
use zephium_ui::parts::answer::{Marks, Scale, Trace};
use zephium_ui::parts::Turning;

use super::pace::Manner;
use super::page::{traceless, Page};
use super::whole::{Stage, Whole};
use super::*;

/// How large a piece of work is on the canvas.
pub(in crate::shell) const WIDE: f32 = 800.;
pub(in crate::shell) const HIGH: f32 = 460.;

/// Farther off than the first it becomes its plate, nearer than the second it
/// is all there again. Between them it stays what it is.
const FAR: f32 = 0.6;
const NEAR: f32 = 0.66;

/// Whether `at` lies in it.
pub(super) fn holds(rect: Rect, at: Point) -> bool {
    let end = rect.end();
    (rect.origin.x..end.x).contains(&at.x) && (rect.origin.y..end.y).contains(&at.y)
}

/// What a person does to a piece of work.
#[derive(Clone, Debug)]
pub enum SessionIntent {
    /// It is the one that is spoken to now.
    Choose(CardId),
    Open(CardId),
    /// Shows all of what it asks, only to be answered.
    Look(CardId),
    /// What else can be done with it, where the pointer is.
    Menu(CardId, gpui::Point<gpui::Pixels>),
    /// The choice of the request that is open, from 0.
    Answer(CardId, usize),
    /// Shows a file it changed.
    File(CardId, usize),
    Link(String),
    /// Puts the page it serves beside it.
    Serve(CardId),
    Copy(String),
    Moved(CardId, Point),
    /// Lets another one look over it, or go on with it.
    Over(CardId, protocol::Provider),
    GoOn(CardId),
    /// The one that waits for this one, from 0, starts now or not at all.
    Next(CardId, usize, bool),
    /// Speaks of a place in a file.
    Point(String),
    /// Takes back what it changed in its last turn.
    Undo(CardId),
    /// The person lets it read a page it was given by name.
    LetRead(CardId, CardId),
    /// What it changed in its own copy goes into the folder, or out again.
    Join(CardId),
    Part(CardId),
    /// Another side of the one that is open in full is looked at.
    Staged,
    /// The page beside it is loaded again, or stops loading.
    Reload(CardId),
    /// Leaves the full view for the page where it lies.
    Find(CardId),
}

/// What the bar over the page beside it says.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::shell) struct Address {
    pub words: SharedString,
    pub loading: bool,
    pub failed: bool,
    /// It is on the screen, and nothing may be drawn over it.
    pub there: bool,
}

/// A piece of work that is being moved.
struct Held {
    card: CardId,
    from: gpui::Point<gpui::Pixels>,
    at: Point,
    /// The page at its side goes along.
    page: Option<(CardId, Rect)>,
    moved: bool,
}

pub struct SessionLayer {
    pub(super) frame: Entity<(Camera, Rect)>,
    canvas: Option<gpui::WeakEntity<Canvas>>,
    pub(in crate::shell) works: Vec<Work>,
    places: HashMap<CardId, Point>,
    pub(super) far: Opening,
    pub(super) distant: Option<bool>,
    pub(in crate::shell) whole: Option<Whole>,
    pub(super) chosen: Option<CardId>,
    /// How high the field stands over the foot of the talk.
    pub(super) foot: gpui::Pixels,
    /// How its page looked last, until the page itself is there.
    pub(in crate::shell) picture: Option<std::sync::Arc<gpui::RenderImage>>,
    /// Where that page is.
    pub(super) address: Address,
    held: Option<Held>,
    /// The others on this computer, for a second look.
    pub(super) others: Vec<protocol::Provider>,
    /// Where the light of a ring stands, for a still picture.
    pub(super) turning: Turning,
    /// The words that are marked in the one that is open in full.
    pub(in crate::shell) marks: Marks,
    /// How high the words of each came out, and the room they had.
    pub(super) high: HashMap<CardId, std::rc::Rc<std::cell::Cell<(f32, f32)>>>,
}

impl EventEmitter<SessionIntent> for SessionLayer {}

impl SessionLayer {
    pub fn new(canvas: Entity<Canvas>, cx: &mut Context<Self>) -> Self {
        Self {
            frame: canvas.read(cx).projection.frame.clone(),
            canvas: Some(canvas.downgrade()),
            works: vec![],
            places: HashMap::new(),
            far: Opening::fold(),
            distant: None,
            whole: None,
            chosen: None,
            foot: px(0.),
            picture: None,
            address: Address::default(),
            held: None,
            others: vec![],
            turning: Turning::Going,
            marks: Marks::default(),
            high: HashMap::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.works.is_empty()
    }

    #[cfg(test)]
    pub fn hold_still(&mut self, seconds: f32) {
        self.turning = Turning::Caught(seconds);
    }

    pub fn work(&self, card: CardId) -> Option<&Work> {
        self.works.iter().find(|w| w.card == card)
    }

    pub fn change(&mut self, card: CardId, change: impl FnOnce(&mut Work), cx: &mut Context<Self>) {
        if let Some(work) = self.works.iter_mut().find(|w| w.card == card) {
            let had = work.page.is_some();
            change(work);
            let made = !had && work.page.is_some();
            if let Some(whole) = self.whole.as_mut().filter(|w| made && w.card == card) {
                whole.made();
            }
            cx.notify();
        }
    }

    pub fn add(&mut self, work: Work, cx: &mut Context<Self>) {
        self.works.retain(|w| w.card != work.card);
        self.works.push(work);
        cx.notify();
    }

    pub fn remove(&mut self, card: CardId, cx: &mut Context<Self>) {
        self.works.retain(|w| w.card != card);
        self.high.remove(&card);
        if self.whole.as_ref().is_some_and(|w| w.card == card) {
            self.whole = None;
        }
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.works.clear();
        self.places.clear();
        self.high.clear();
        self.whole = None;
        cx.notify();
    }

    pub fn place(&mut self, places: &[(CardId, Point)], cx: &mut Context<Self>) {
        let mut moved = false;
        for (card, at) in places {
            moved |= self.places.insert(*card, *at) != Some(*at);
        }
        if moved {
            cx.notify();
        }
    }

    /// The piece of work that lies at `at` on the canvas.
    pub fn under(&self, at: Point) -> Option<CardId> {
        let here = |w: &&Work| self.bounds(w.card).is_some_and(|r| holds(r, at));
        self.works.iter().rev().find(here).map(|w| w.card)
    }

    /// How large it is.
    pub fn wants(&self, card: CardId) -> Wants {
        let beside = self.work(card).is_some_and(|w| w.beside);
        let wide = if beside { super::near::SAID } else { WIDE };
        Wants::new(wide, HIGH)
    }

    pub fn bounds(&self, card: CardId) -> Option<Rect> {
        self.bounds_as(card, self.work(card).is_some_and(|w| w.beside))
    }

    fn bounds_as(&self, card: CardId, beside: bool) -> Option<Rect> {
        let at = self.places.get(&card)?;
        let wide = if beside { super::near::SAID } else { WIDE };
        Some(Rect::new(at.x, at.y, wide, HIGH))
    }

    pub(super) fn origin(&self, card: CardId) -> Option<Point> {
        self.places.get(&card).copied()
    }

    /// Tells the canvas where lines to the work end: at its head.
    pub(super) fn tell_ends(&self, cx: &mut Context<Self>) {
        /// So far from its mark.
        const OFF: f32 = 12.;
        let ends = self.works.iter().filter_map(|w| {
            let at = self.bounds(w.card)?;
            let high = zephium_ui::parts::session::Head::MARK;
            let end = Rect::new(at.origin.x - OFF, at.origin.y, at.size.x + OFF, high);
            Some((super::super::canvas_id(w.card), end))
        });
        let ends = ends.collect();
        if let Some(canvas) = self.canvas.as_ref().and_then(|c| c.upgrade()) {
            canvas.update(cx, |c, cx| c.others(ends, cx));
        }
    }

    pub fn open(&mut self, card: Option<CardId>, cx: &mut Context<Self>) {
        let same = self.whole.as_ref().map(|w| w.card) == card;
        if !same {
            let page = card.and_then(|c| self.work(c)).and_then(|w| w.page);
            let stage = match page {
                Some(_) => Stage::Page,
                None => Stage::Changes,
            };
            self.whole = card.map(|c| Whole::new(c, stage));
            self.marks.clear();
        }
        cx.notify();
    }

    /// Whether it is only open so that `card` could be answered.
    pub fn brief(&self, card: CardId) -> bool {
        self.whole
            .as_ref()
            .is_some_and(|w| w.card == card && w.brief)
    }

    /// The page the open one serves, and where it belongs in the window.
    pub fn staged(&self) -> Option<(CardId, gpui::Bounds<gpui::Pixels>)> {
        let whole = self.whole.as_ref().filter(|w| w.stage == Stage::Page)?;
        let page = self.work(whole.card)?.page?;
        Some((page, whole.place.get()?))
    }

    pub fn stands_at(&mut self, address: Address, cx: &mut Context<Self>) {
        if self.address != address {
            self.address = address;
            cx.notify();
        }
    }

    pub fn choose(&mut self, card: Option<CardId>, cx: &mut Context<Self>) {
        self.chosen = card;
        cx.notify();
    }

    /// Whoever reads one in full reads on in the one that goes on from it.
    pub fn goes_on_as(&mut self, before: CardId, now: CardId) {
        if let Some(whole) = self.whole.as_mut().filter(|w| w.card == before) {
            whole.card = now;
        }
    }

    pub fn stands_over(&mut self, foot: gpui::Pixels, cx: &mut Context<Self>) {
        if self.foot != foot {
            self.foot = foot;
            cx.notify();
        }
    }

    pub fn knows(&mut self, others: Vec<protocol::Provider>) {
        self.others = others;
    }

    /// Shows the lines of the `n`th file it changed.
    pub fn show_file(&mut self, n: usize, cx: &mut Context<Self>) {
        if let Some(whole) = &mut self.whole {
            whole.reach(n);
            cx.notify();
        }
    }

    /// What was just said is seen, wherever one was reading.
    pub fn follow_talk(&mut self) {
        if let Some(whole) = &mut self.whole {
            whole.talk.follow();
        }
    }

    /// `el` as something to take hold of. A press on it would otherwise start
    /// to choose cards on the canvas under it.
    pub(super) fn holds<E: gpui::InteractiveElement>(
        &self,
        card: CardId,
        el: E,
        cx: &mut Context<Self>,
    ) -> E {
        el.on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(SessionIntent::Menu(card, e.position));
            }),
        )
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                let Some(canvas) = this.canvas.as_ref().and_then(|c| c.upgrade()) else {
                    return;
                };
                if !canvas.read(cx).moves_by_hand() {
                    gpui::Focusable::focus_handle(canvas.read(cx), cx).focus(window, cx);
                    if let Some(at) = this.places.get(&card).copied() {
                        let beside = this.work(card).filter(|w| w.beside);
                        let page = beside.and_then(|w| w.page).and_then(|page| {
                            let id = super::super::canvas_id(page);
                            Some((page, canvas.read(cx).lies(id)?))
                        });
                        this.held = Some(Held {
                            card,
                            from: e.position,
                            at,
                            page,
                            moved: false,
                        });
                        cx.notify();
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }),
        )
    }

    fn carry(&mut self, e: &gpui::MouseMoveEvent, zoom: f32, cx: &mut Context<Self>) {
        /// So far a press is still a press.
        const STILL: f32 = 4.;
        let Some(held) = &mut self.held else { return };
        if e.pressed_button != Some(gpui::MouseButton::Left) {
            self.let_go(cx);
            return;
        }
        let by = e.position - held.from;
        let (x, y) = (f32::from(by.x), f32::from(by.y));
        if !held.moved && x.hypot(y) < STILL {
            return;
        }
        held.moved = true;
        let by = Point::new(x / zoom, y / zoom);
        let at = Point::new(held.at.x + by.x, held.at.y + by.y);
        self.places.insert(held.card, at);
        let page = held.page;
        if let Some(((page, was), canvas)) =
            page.zip(self.canvas.as_ref().and_then(|c| c.upgrade()))
        {
            let id = super::super::canvas_id(page);
            canvas.update(cx, |c, cx| c.carry(id, was.translated(by), cx));
        }
        self.tell_ends(cx);
        cx.notify();
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(held) = self.held.take() {
            if held.moved
                && let Some(at) = self.places.get(&held.card)
            {
                cx.emit(SessionIntent::Moved(held.card, *at));
            }
            cx.notify();
        }
    }

    pub(super) fn tells(
        &self,
        intent: impl Fn() -> SessionIntent + 'static,
        cx: &mut Context<Self>,
    ) -> zephium_ui::parts::Handler {
        let layer = cx.weak_entity();
        std::rc::Rc::new(move |_, cx| {
            let _ = layer.update(cx, |_, cx| cx.emit(intent()));
        })
    }

    /// `marks` are kept by what is read in full. On the canvas a drag moves
    /// the card.
    pub(super) fn page(&self, scale: Scale, marks: Marks, cx: &Context<Self>) -> Page {
        let (layer, marking) = (cx.weak_entity(), cx.weak_entity());
        let trace = Trace {
            marks,
            marking: std::rc::Rc::new(move |cx| {
                let _ = marking.update(cx, |_, cx| cx.notify());
            }),
            ..traceless()
        };
        Page {
            scale,
            look: cx.look(),
            trace,
            open: std::rc::Rc::new(move |url: SharedString, _, cx| {
                let _ = layer.update(cx, |_, cx| {
                    cx.emit(SessionIntent::Link(url.to_string()));
                });
            }),
        }
    }
}

impl Render for SessionLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .quantize_glyphs()
            .absolute()
            .top_0()
            .left_0()
            .size_full();
        let (camera, view): (Camera, Rect) = *self.frame.read(cx);
        if view.size.x < 1. {
            return root;
        }
        let now = cx.background_executor().now();
        let manner = match cx.look().reduce_motion {
            _ if matches!(self.turning, Turning::Caught(_)) => Manner::Now,
            true => Manner::Calm,
            false => Manner::Words,
        };
        let open = self.whole.as_ref().map(|w| w.card);
        let mut writes = false;
        for work in &mut self.works {
            // Nobody watches the words of what is far off or out of sight.
            let read = match open {
                Some(card) => card == work.card,
                None => {
                    let at = self.places.get(&work.card);
                    let at = at.map(|at| Rect::new(at.x, at.y, WIDE, HIGH));
                    self.distant != Some(true)
                        && at.is_some_and(|at| camera.project(at, view).overlaps(view))
                }
            };
            writes |= work.write_on(now, if read { manner } else { Manner::Now });
        }
        if writes {
            window.request_animation_frame();
        }
        if let Some(mut whole) = self.whole.take() {
            let drawn = self.draw_whole(&mut whole, view, cx);
            self.whole = Some(whole);
            return root.child(drawn);
        }
        let zoom = camera.zoom();
        let distant = zoom
            < if self.distant == Some(true) {
                NEAR
            } else {
                FAR
            };
        if self.distant != Some(distant) {
            let reduce = self.distant.is_none() || cx.look().reduce_motion;
            self.distant = Some(distant);
            self.far.turn(distant, reduce);
        }
        let turns = self.far.step(cx.background_executor().now());
        if turns {
            window.request_animation_frame();
        }
        let far = self.far.part();
        let mut works = std::mem::take(&mut self.works);
        let mut kids: Vec<AnyElement> = Vec::new();
        for work in &mut works {
            let Some(world) = self.bounds_as(work.card, work.beside) else {
                continue;
            };
            let at = camera.project(world, view);
            let at = at.translated(Point::default() - view.origin);
            // Its mark and its shadow reach a little over its edge.
            let near = Rect::new(-40., -40., view.size.x + 80., view.size.y + 80.);
            if !at.overlaps(near) {
                continue;
            }
            let place = |el: AnyElement, seen: f32| {
                div()
                    .absolute()
                    .left(px(at.origin.x))
                    .top(px(at.origin.y))
                    .opacity(seen)
                    .child(el)
                    .into_any_element()
            };
            if far < 1. {
                let near = self.near(work, Scale(zoom), window, cx);
                kids.push(place(near, 1. - far));
            }
            if far > 0. {
                let plate = self.plate(work, px(at.size.x), cx);
                kids.push(place(plate, far));
            }
        }
        self.works = works;
        root.children(kids).when(self.held.is_some(), |el| {
            el.on_mouse_move(cx.listener(move |this, e, _, cx| this.carry(e, zoom, cx)))
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.let_go(cx)),
                )
                .on_mouse_up_out(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.let_go(cx)),
                )
        })
    }
}
