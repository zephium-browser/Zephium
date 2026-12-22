//! The work of every coding agent here, drawn over the canvas where its card
//! lies.

use zephium_ui::movement::Opening;
use zephium_ui::parts::answer::Scale;
use zephium_ui::parts::Turning;

use super::whole::Whole;
use super::words::{traceless, Page};
use super::*;

/// How large a piece of work is on the canvas.
pub(in crate::shell) const WIDE: f32 = 800.;
pub(in crate::shell) const HIGH: f32 = 460.;

/// Farther off than the first it becomes its plate, nearer than the second it
/// is all there again. Between them it stays what it is.
const FAR: f32 = 0.6;
const NEAR: f32 = 0.66;

/// What a person does to a piece of work.
#[derive(Clone, Debug)]
pub enum SessionIntent {
    Open(CardId),
    Close,
    /// The choice of the request that is open, from 0.
    Answer(CardId, usize),
    /// Shows a file it changed.
    File(CardId, usize),
    Link(CardId, String),
    Stop(CardId),
}

pub struct SessionLayer {
    pub(super) frame: Entity<(Camera, Rect)>,
    canvas: Option<gpui::WeakEntity<Canvas>>,
    pub(super) works: Vec<Work>,
    places: HashMap<CardId, Point>,
    pub(super) far: Opening,
    distant: Option<bool>,
    pub(in crate::shell) whole: Option<Whole>,
    /// Where the light of a ring stands, for a still picture.
    pub(super) turning: Turning,
    /// How high the words of each came out.
    pub(super) high: HashMap<CardId, std::rc::Rc<std::cell::Cell<f32>>>,
    #[cfg(test)]
    pub(in crate::shell) column: bool,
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
            turning: Turning::Going,
            high: HashMap::new(),
            #[cfg(test)]
            column: false,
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
            change(work);
            cx.notify();
        }
    }

    pub fn add(&mut self, work: Work, at: Point, cx: &mut Context<Self>) {
        self.places.insert(work.card, at);
        self.works.retain(|w| w.card != work.card);
        self.works.push(work);
        cx.notify();
    }

    pub fn bounds(&self, card: CardId) -> Option<Rect> {
        let at = self.places.get(&card)?;
        Some(Rect::new(at.x, at.y, WIDE, HIGH))
    }

    pub fn open(&mut self, card: Option<CardId>, cx: &mut Context<Self>) {
        self.whole = card.map(Whole::new);
        cx.notify();
    }

    /// `el` with the presses in it, which would start to choose cards on the
    /// canvas under it.
    pub(super) fn holds<E: gpui::InteractiveElement>(&self, el: E, cx: &mut Context<Self>) -> E {
        el.on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                let Some(canvas) = this.canvas.as_ref().and_then(|c| c.upgrade()) else {
                    return;
                };
                if !canvas.read(cx).moves_by_hand() {
                    gpui::Focusable::focus_handle(canvas.read(cx), cx).focus(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }),
        )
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

    pub(super) fn page(&self, card: CardId, scale: Scale, cx: &mut Context<Self>) -> Page {
        let layer = cx.weak_entity();
        Page {
            scale,
            look: cx.look(),
            trace: traceless(),
            open: std::rc::Rc::new(move |url: SharedString, _, cx| {
                let _ = layer.update(cx, |_, cx| {
                    cx.emit(SessionIntent::Link(card, url.to_string()));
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
        if let Some(whole) = self.whole.take() {
            let drawn = self.draw_whole(&whole, view, window, cx);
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
            let Some(world) = self.bounds(work.card) else {
                continue;
            };
            let at = camera.project(world, view);
            let at = at.translated(Point::default() - view.origin);
            if !at.overlaps(Rect::new(0., 0., view.size.x, view.size.y)) {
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
        root.children(kids)
    }
}
