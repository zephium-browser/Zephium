//! One engine stage per live page. Positions and clips are window logical pixels.
use anyhow::{ensure, Result};
use gpui::{div, prelude::*, px, App, Div, FocusHandle, Window};
use std::sync::Arc;
use zephium_core::{
    geometry::Rect,
    ids::{ItemId, WindowId},
    ports::engine::{Engine, NativeDispatch},
    split::Pane,
};
use zephium_engine::WebviewEngine;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows/mod.rs"]
mod platform;

mod dragged;
pub use dragged::{Drag, Dragged, What};
mod press;
pub use press::last_press;
#[cfg(feature = "reveal")]
mod reveal;
pub use platform::configure_frame;
#[cfg(target_os = "macos")]
pub use platform::pass_wheel;
#[cfg(all(target_os = "macos", debug_assertions, feature = "check-app"))]
pub use platform::trace_press;
#[cfg(all(windows, feature = "measure-overlay"))]
pub use platform::OverlayState;
pub use platform::Tap;
pub use platform::{catch_drags, Catch};
#[cfg(all(target_os = "macos", debug_assertions, feature = "check-app"))]
pub use platform::{pulled, Fingers, Hand, Pulled};
#[cfg(windows)]
pub use platform::{EdgeSlide, FindFocus, MaterialCard, MaterialLayer};
#[cfg(target_os = "macos")]
pub use platform::{Hung, Piece, Veil};
#[cfg(feature = "reveal")]
pub use reveal::{Presented, Reveal};
#[cfg(all(windows, debug_assertions, feature = "check-app"))]
pub use zephium_engine::erasure_check;
#[cfg(all(windows, debug_assertions, feature = "check-app"))]
pub use zephium_engine::workflow::{check_reads, closed_reads};
#[cfg(all(debug_assertions, feature = "check-app"))]
pub use zephium_engine::{
    check_extension_profile, page_reader::PageReadFailure, workflow::check_fixture,
};

gpui::actions!(pages, [FocusAddress, TogglePanel]);

/// Which corners of a page are round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Round {
    #[default]
    All,
    /// A page under a bar, at the foot of what holds it.
    Foot,
}

/// What lies over a page while another moves over it. It is part of the page,
/// so that nothing the window draws has to keep up with the two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Under {
    /// Where the ground between them begins, from the page's left side.
    pub from: f64,
    pub ground: gpui::Rgba,
}

/// The shape a page is seen in, with round corners of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Within {
    pub at: Rect,
    pub radius: f64,
    /// How deep its upper corners are cut out, left and right.
    pub notches: [Option<f64>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub bounds: Rect,
    /// Set while the page is on its way. It then keeps the layout it has, or
    /// takes this width and height if it has none, and is only drawn as wide
    /// as `bounds`. What is higher is cut off at its foot.
    pub laid: Option<(f64, f64)>,
    pub clip: Rect,
    pub within: Option<Within>,
    /// Where it was and where it goes, set while a side of the window comes
    /// or goes. What of it isn't the page is as the page's own ground.
    pub room: Option<Rect>,
    pub radius: f64,
    pub round: Round,
    pub scale: f64,
    pub order: i32,
    /// Drawn on macOS only.
    pub under: Option<Under>,
}

impl Placement {
    pub fn viewport(self) -> Result<Rect> {
        let b = self.bounds;
        let c = self.clip;
        ensure!([
            b.x,
            b.y,
            b.width,
            b.height,
            c.x,
            c.y,
            c.width,
            c.height,
            self.radius,
            self.scale
        ]
        .iter()
        .all(|v| v.is_finite() && v.abs() <= 1_000_000.0));
        ensure!(self.radius >= 0. && self.scale > 0. && self.scale <= 16.);
        ensure!(c.width >= 0. && c.height >= 0.);
        let frame = self.native_frame();
        let width = frame.width / self.scale;
        let height = frame.height / self.scale;
        ensure!((1.0..=16384.).contains(&width) && (1.0..=16384.).contains(&height));
        Ok(Rect::new(0., 0., width, height))
    }

    // Only the renderer scales content. Wrapping a document-sized native
    // view in a transform leaves accessibility extents in document units.
    fn native_frame(self) -> Rect {
        let (width, height) = self.laid.unwrap_or((self.bounds.width, self.bounds.height));
        Rect::new(0., 0., width, height)
    }

    /// How much larger the page is drawn than it is laid out.
    fn stretch(self) -> f64 {
        self.laid.map_or(1., |(width, _)| self.bounds.width / width)
    }

    fn contains(self, x: f64, y: f64, overlays: &[Rect]) -> bool {
        let Some(c) = self.visible() else {
            return false;
        };
        if overlays
            .iter()
            .any(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
        {
            return false;
        }
        if x < c.x || x >= c.x + c.width || y < c.y || y >= c.y + c.height {
            return false;
        }
        let b = self.bounds;
        let r = self.radius.min(b.width.min(b.height) * 0.5);
        let dx = (r - (x - b.x).min(b.x + b.width - x)).max(0.);
        let from_top = match self.round {
            Round::All => y - b.y,
            Round::Foot => r,
        };
        let dy = (r - from_top.min(b.y + b.height - y)).max(0.);
        dx * dx + dy * dy <= r * r
    }

    /// In its last place already, while it is seen where it is now: what comes
    /// into sight is there, and nothing in the page goes along with an edge.
    pub fn ahead(mut self, last: Rect, room: Rect) -> Self {
        self.clip = self.visible().unwrap_or(Rect::new(0., 0., 0., 0.));
        self.bounds = last;
        self.room = Some(room);
        self
    }

    /// Its edges are still seen elsewhere than in its last place. A spring
    /// goes on for a while after that.
    #[cfg(any(target_os = "macos", test))]
    fn on_way(self) -> bool {
        let (b, c) = (self.bounds, self.clip);
        let off = |a: f64, b: f64| (a - b).abs() > 1.;
        self.room.is_some() && (off(b.x, c.x) || off(b.x + b.width, c.x + c.width))
    }

    /// The view the page lies in.
    fn frame(self) -> Rect {
        self.room.unwrap_or(self.bounds)
    }

    // Clip a narrowing pane. When it grows beyond the old surface, fill
    // both axes uniformly, keeping the document anchored at the top left.
    fn holding(mut self, previous: Placement) -> Self {
        // Keep the intended hit region even when the caller supplied a clip
        // spanning several panes and the old surface is wider than this one.
        self.clip = self.visible().unwrap_or(Rect::new(0., 0., 0., 0.));
        let frame = previous.native_frame();
        let fill = (self.bounds.height / frame.height).max(1.);
        self.bounds.width = self.bounds.width.max(frame.width * fill);
        self.laid = Some((frame.width, frame.height));
        self.scale = previous.scale;
        self
    }

    fn visible(self) -> Option<Rect> {
        let both = |a: Rect, b: Rect| {
            let x = a.x.max(b.x);
            let y = a.y.max(b.y);
            let w = (a.x + a.width).min(b.x + b.width) - x;
            let h = (a.y + a.height).min(b.y + b.height) - y;
            (w > 0. && h > 0.).then(|| Rect::new(x, y, w, h))
        };
        let seen = both(self.frame(), self.clip)?;
        match self.within {
            Some(within) => both(seen, within.at),
            None => Some(seen),
        }
    }

    /// How round what is seen of it is cut where it reaches into a corner of
    /// the shape it is seen in, clockwise from the upper left.
    fn cut(self) -> [f64; 4] {
        let (Some(within), Some(c)) = (self.within, self.visible()) else {
            return [0.; 4];
        };
        let w = within.at;
        let at = |a: f64, b: f64| (a - b).abs() < 0.01;
        let (left, top) = (at(c.x, w.x), at(c.y, w.y));
        let right = at(c.x + c.width, w.x + w.width);
        let foot = at(c.y + c.height, w.y + w.height);
        let round = |corner| if corner { within.radius } else { 0. };
        let upper = |side: bool, notch: Option<f64>| match notch {
            // It may begin a little below the turn, whose foot it then keeps.
            Some(deep) if side => {
                let left = (within.radius - (c.y - w.y - deep).abs()).max(0.);
                left * left / within.radius
            }
            _ => round(side && top),
        };
        let [near, far] = within.notches;
        [
            upper(left, near),
            upper(right, far),
            round(right && foot),
            round(left && foot),
        ]
    }
}

pub trait PageSurface: Sized {
    fn attach(
        engine: Arc<WebviewEngine>,
        stage: WindowId,
        item: ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self>;
    fn place(&mut self, placement: Placement, window: &mut Window) -> Result<()>;
    fn show(&mut self) -> Result<()>;
    fn hide(&mut self) -> Result<()>;
    fn focus(&self, window: &mut Window, cx: &mut App);
    fn blur(&self, target: &FocusHandle, window: &mut Window, cx: &mut App);
    fn reserve<A: gpui::Action>(&self);
    /// Additional hit exclusions for native input that bypasses GPUI's mouse dispatch.
    fn overlays(&self, regions: &[Rect]);
    fn element(&self) -> Option<(i32, Div)>;
}

pub struct Surface {
    engine: Arc<WebviewEngine>,
    stage: WindowId,
    item: ItemId,
    pdf: Option<platform::PdfWatch>,
    native: platform::Host,
    placement: Option<Placement>,
    active: Option<Rect>,
    shown: bool,
    /// A page that came to rest and waits for its picture before it is laid
    /// out anew under it.
    #[cfg(target_os = "macos")]
    rest: Option<platform::Rest>,
}

/// What a page does when it comes to rest at another size than it is laid out.
#[cfg(target_os = "macos")]
enum Turn {
    /// Stay as it was on its way until there is a picture of it.
    Wait(Box<Placement>),
    /// Be laid out anew, under the picture if it needs one.
    Now(Option<zephium_engine::Still>),
}

impl Surface {
    pub fn pdf_input(&mut self, input: Option<&Arc<zephium_engine::PdfInput>>) {
        match input {
            None => self.pdf = None,
            Some(input)
                if self
                    .pdf
                    .as_ref()
                    .is_none_or(|p| p.input.as_ptr() != Arc::as_ptr(input)) =>
            {
                self.pdf = self.native.watch_pdf(Arc::downgrade(input));
            }
            _ => {}
        }
    }

    /// Whether the page is seen somewhere within `at`.
    pub fn lies_under(&self, at: Rect) -> bool {
        let seen = self.laid().and_then(Placement::visible);
        seen.is_some_and(|c| {
            c.x < at.x + at.width
                && at.x < c.x + c.width
                && c.y < at.y + at.height
                && at.y < c.y + c.height
        })
    }

    /// It is on screen, or was told to leave it and could not yet.
    pub fn is_out(&self) -> bool {
        self.shown || self.active.is_some()
    }

    /// The layout the page has now, if it is on screen.
    fn laid(&self) -> Option<Placement> {
        self.placement.filter(|_| self.active.is_some())
    }

    /// Keep a live viewport fixed until the divider is released.
    pub fn during_resize(&self, next: Placement) -> Placement {
        #[cfg(windows)]
        if !self.native.composed() {
            return next;
        }
        match self.laid() {
            Some(previous) if next.laid.is_none() => next.holding(previous),
            _ => next,
        }
    }

    /// On its way a page keeps the layout it has. It only grows at its foot,
    /// where that would not reach.
    fn settled(&self, next: Placement) -> Placement {
        let (Some((width, height)), Some(now)) = (next.laid, self.laid()) else {
            return next;
        };
        let has = now.native_frame();
        let needs = has.width * height / width;
        let height = if needs > has.height + 1. {
            needs
        } else {
            has.height
        };
        Placement {
            laid: Some((has.width, height)),
            scale: now.scale,
            ..next
        }
    }

    /// Size and scale reach the screen one after the other, so a page that is
    /// laid out anew is seen only once both have.
    #[cfg(target_os = "macos")]
    fn still(&mut self, next: &Placement) -> Turn {
        let anew = |now: &Placement| {
            let off = |a: f64, b: f64| (a - b).abs() > 1.;
            let elsewhere =
                off(now.bounds.width, next.bounds.width) || off(now.bounds.x, next.bounds.x);
            now.scale != next.scale
                || now
                    .laid
                    .is_some_and(|(width, _)| off(width, next.bounds.width))
                || (next.room.or(now.room).is_some() && elsewhere)
        };
        let now = self.laid().filter(anew);
        let Some(now) = now.filter(|_| next.laid.is_none()) else {
            self.rest = None;
            return Turn::Now(None);
        };
        let rest = match &self.rest {
            Some(rest) => rest,
            None => self.rest.insert(self.native.rest(&self.engine, self.item)),
        };
        if let Some(still) = rest.answer() {
            self.rest = None;
            return Turn::Now(still);
        }
        let has = now.native_frame();
        let mut bounds = next.bounds;
        if now.laid.is_some() {
            // As large as it was drawn when it came to rest.
            bounds.width = now.bounds.width;
        }
        let room = next.room.or(now.room);
        if room.is_some() {
            return Turn::Wait(Box::new(Placement {
                bounds: now.bounds,
                laid: now.laid,
                scale: now.scale,
                room,
                ..*next
            }));
        }
        Turn::Wait(Box::new(Placement {
            bounds,
            laid: Some((has.width, has.height)),
            scale: now.scale,
            ..*next
        }))
    }

    /// The view it is placed by, which is drawn again when it has to be.
    #[cfg(target_os = "macos")]
    pub fn drawn_by(&self, view: gpui::EntityId) {
        self.native.drawn_by(view);
    }

    /// Enter at the first or last web tab stop when traversing from GPUI.
    pub fn tab_into(&self, backwards: bool, window: &mut Window, cx: &mut App) {
        #[cfg(target_os = "windows")]
        if self.native.composed() && self.active.is_some() {
            self.native.focus(window, cx, Some(backwards));
            return;
        }
        #[cfg(target_os = "macos")]
        let _ = backwards;
        self.focus(window, cx);
    }

    /// The keyboard is meant for this page, which takes it once it is seen.
    pub fn take_keyboard(&self) {
        #[cfg(target_os = "macos")]
        self.native.take_keyboard();
    }

    /// The keyboard is in this page.
    pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.native.has_keyboard(window, cx)
    }

    /// Whether this stage has revealed the controller on screen.
    #[cfg(windows)]
    pub fn showing(&self) -> bool {
        self.active.is_some() && self.native.showing()
    }

    pub fn is_child_window(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            !self.native.composed()
        }
        #[cfg(target_os = "macos")]
        {
            false
        }
    }

    fn update(&mut self) -> Result<()> {
        let next = match self.placement {
            Some(p) if self.shown && p.visible().is_some() => Some(self.native.region(p)?),
            _ => None,
        };
        self.native.visible(next.is_some())?;
        if self.active != next {
            let status = self.engine.set_content(
                self.stage,
                next.map(|_| Pane::Leaf(self.item)),
                next,
                next.map(|_| self.item),
            );
            ensure!(status == NativeDispatch::Scheduled, "stage layout refused");
            self.active = next;
        }
        Ok(())
    }
}

impl PageSurface for Surface {
    fn attach(
        engine: Arc<WebviewEngine>,
        stage: WindowId,
        item: ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let native = platform::Host::new(&engine, stage, item, window, cx)?;
        Ok(Self {
            pdf: None,
            engine,
            stage,
            item,
            native,
            placement: None,
            active: None,
            shown: false,
            #[cfg(target_os = "macos")]
            rest: None,
        })
    }

    fn place(&mut self, placement: Placement, window: &mut Window) -> Result<()> {
        placement.viewport()?;
        let placement = self.settled(placement);
        #[cfg(target_os = "macos")]
        self.native.goes(placement.on_way());
        #[cfg(target_os = "macos")]
        let was = self.laid();
        #[cfg(target_os = "macos")]
        let still = self.still(&placement);
        #[cfg(target_os = "macos")]
        let placement = match &still {
            Turn::Wait(held) => **held,
            // Its picture lies where it was, in the same view.
            Turn::Now(still) if still.is_some() || self.native.covered() => Placement {
                room: placement.room.or(was.and_then(|was| was.room)),
                ..placement
            },
            Turn::Now(_) => placement,
        };
        #[cfg(target_os = "macos")]
        if self
            .placement
            .is_none_or(|old| old.scale != placement.scale)
        {
            ensure!(
                self.engine.surface_scale(self.item, placement.scale) == NativeDispatch::Scheduled,
                "page scale refused"
            );
        }
        self.native
            .place(placement, placement.native_frame(), window)?;
        self.placement = Some(placement);
        self.update()?;
        #[cfg(target_os = "macos")]
        if let Turn::Now(Some(still)) = still {
            let was = was.map_or(placement.bounds, |was| was.bounds);
            self.native
                .cover(&self.engine, self.item, &still, (placement, was));
        }
        Ok(())
    }

    fn show(&mut self) -> Result<()> {
        self.shown = true;
        self.update()
    }

    fn hide(&mut self) -> Result<()> {
        self.shown = false;
        self.update()
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        if self.active.is_some() {
            #[cfg(target_os = "windows")]
            {
                self.native.focus(window, cx, None);
                if self.native.composed() {
                    return;
                }
            }
            #[cfg(target_os = "macos")]
            self.native.focus(window, cx);
            let _ = self.engine.focus_page(self.item);
        }
    }

    fn blur(&self, target: &FocusHandle, window: &mut Window, cx: &mut App) {
        self.native.blur(window);
        target.focus(window, cx);
    }

    fn reserve<A: gpui::Action>(&self) {
        self.native.reserve::<A>();
    }

    fn overlays(&self, regions: &[Rect]) {
        self.native.overlays(regions);
    }

    fn element(&self) -> Option<(i32, Div)> {
        self.active?;
        let p = self.placement?;
        let c = p.visible()?;
        let at = |r: Rect, x: f64, y: f64| {
            div()
                .absolute()
                .left(px((r.x - x) as f32))
                .top(px((r.y - y) as f32))
                .w(px(r.width as f32))
                .h(px(r.height as f32))
        };
        Some((
            p.order,
            at(c, 0., 0.)
                .overflow_hidden()
                .child(at(p.frame(), c.x, c.y).child(self.native.element())),
        ))
    }
}

impl Surface {
    /// Whether the page has the pinch and the wheel for itself. On the canvas
    /// that hears of them first. Elsewhere a page is never handed a pinch, and
    /// what it is sent of the wheel goes by the window anyway.
    pub fn alone(&self, alone: bool) {
        #[cfg(target_os = "macos")]
        self.native.alone(alone);
        #[cfg(windows)]
        let _ = alone;
    }

    /// A press where the person pressed a picture of this page, at shares of
    /// its width and height. Send it outside any borrow of the pages.
    pub fn tap(&self, x: f64, y: f64) -> Option<Tap> {
        let p = self.laid().filter(|_| self.shown)?;
        let (x, y) = (x * p.bounds.width, y * p.bounds.height);
        if !p.contains(p.bounds.x + x, p.bounds.y + y, &[]) {
            return None;
        }
        self.native.tap(x, y, p)
    }
}

#[cfg(feature = "measure")]
impl Surface {
    #[cfg(target_os = "macos")]
    pub fn measured_renderer(&self) -> Option<i32> {
        self.native.renderer()
    }

    /// Local fixture only. Exercise the renderer zoom without moving keyboard focus.
    pub fn measure_click(&self) -> Result<f64> {
        let p = self
            .placement
            .ok_or_else(|| anyhow::anyhow!("missing placement"))?;
        ensure!(self.shown && p.laid.is_none() && p.scale < 1.);
        let (x, y) = (p.bounds.width / 2., p.bounds.height / 2.);
        ensure!(p.contains(p.bounds.x + x, p.bounds.y + y, &[]));
        self.native.measure_click(x, y)?;
        Ok(p.scale)
    }
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Surface {
    pub fn ready_for_input(&self) -> bool {
        #[cfg(target_os = "macos")]
        let ready = self.native.ready_for_input();
        #[cfg(windows)]
        let ready = self.showing();
        self.shown && self.placement.is_some_and(|p| p.scale == 1.) && ready
    }

    pub fn replay_click(&self, x: f64, y: f64) -> Result<()> {
        let p = self
            .placement
            .ok_or_else(|| anyhow::anyhow!("missing placement"))?;
        ensure!(self.shown && p.scale == 1. && p.contains(p.bounds.x + x, p.bounds.y + y, &[]));
        self.native.click(x, y)
    }

    /// Prepare a window press once the page has painted.
    pub fn replay_press(&self, x: f64, y: f64) -> Result<Option<platform::Sent>> {
        let p = self
            .placement
            .ok_or_else(|| anyhow::anyhow!("missing placement"))?;
        ensure!(self.shown && p.scale == 1. && p.contains(p.bounds.x + x, p.bounds.y + y, &[]));
        self.native.press(x, y)
    }

    /// Prepare a window press at a point of the window, however the page lies
    /// there and however large it is drawn.
    pub fn replay_press_at(&self, x: f64, y: f64) -> Result<Option<platform::Sent>> {
        let p = self
            .placement
            .ok_or_else(|| anyhow::anyhow!("missing placement"))?;
        ensure!(self.shown && p.contains(x, y, &[]), "no page there");
        #[cfg(target_os = "macos")]
        let (x, y) = self.native.page_point(x, y)?;
        #[cfg(windows)]
        let (x, y) = (x - p.bounds.x, y - p.bounds.y);
        self.native.press(x, y)
    }

    /// The point of the window at shares of the page's width and height.
    #[cfg(target_os = "macos")]
    pub fn point_of(&self, x: f64, y: f64) -> Result<gpui::Point<gpui::Pixels>> {
        let p = self
            .placement
            .ok_or_else(|| anyhow::anyhow!("missing placement"))?;
        ensure!(self.shown, "the page is not shown");
        let (x, y) = (
            p.bounds.x + x * p.bounds.width,
            p.bounds.y + y * p.bounds.height,
        );
        Ok(gpui::point(gpui::px(x as f32), gpui::px(y as f32)))
    }

    /// The page goes on although nobody can see its window.
    #[cfg(target_os = "macos")]
    pub fn awake(&self) -> Result<()> {
        self.native.awake()
    }

    /// Its window says from now on that it is the one they type in.
    #[cfg(target_os = "macos")]
    pub fn feel_front(&self) -> Result<()> {
        self.native.feel_front()
    }

    /// What a hand does in the page or on its way out of it. Send it outside
    /// any borrow of the pages.
    #[cfg(target_os = "macos")]
    pub fn hand(
        &self,
        hand: platform::Hand,
        at: gpui::Point<gpui::Pixels>,
    ) -> Result<platform::Sent> {
        self.native.hand(hand, at)
    }

    #[cfg(target_os = "macos")]
    pub fn wheel(
        &self,
        fingers: platform::Fingers,
        at: gpui::Point<gpui::Pixels>,
    ) -> Result<platform::Turned> {
        self.native.wheel(fingers, at)
    }

    pub fn native_keyboard(&self) -> bool {
        self.native.native_keyboard()
    }

    #[cfg(windows)]
    pub fn replay_letter(&self, letter: char) -> Result<()> {
        self.native.letter(letter)
    }

    /// A letter from the keyboard, to whatever has it in the page's window.
    #[cfg(target_os = "macos")]
    pub fn replay_letter(&self, letter: char) -> Result<platform::Sent> {
        self.native.letter(letter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipping_a_scaled_card_does_not_reflow_the_document() -> Result<()> {
        let p = Placement {
            bounds: Rect::new(-120., 20., 640., 360.),
            laid: None,
            clip: Rect::new(0., 0., 900., 300.),
            within: None,
            radius: 12.,
            round: Round::All,
            scale: 0.5,
            order: 1,
            under: None,
            room: None,
        };
        assert_eq!(p.viewport()?, Rect::new(0., 0., 1280., 720.));
        assert_eq!(p.native_frame(), Rect::new(0., 0., 640., 360.));
        assert_eq!(p.native_frame().width / p.scale, p.viewport()?.width);
        assert_eq!(p.visible(), Some(Rect::new(0., 20., 520., 280.)));
        assert!(!p.contains(1., 5., &[]));
        assert!(p.contains(10., 30., &[]));
        assert!(!p.contains(10., 30., &[Rect::new(0., 0., 40., 40.)]));
        assert!(!p.contains(519., 21., &[]));
        for scale in [0., f64::NAN, -1., 0.00001] {
            assert!(Placement { scale, ..p }.viewport().is_err());
        }
        Ok(())
    }

    #[test]
    fn a_page_is_cut_round_only_where_it_reaches_the_canvas_corners() {
        let page = Placement {
            bounds: Rect::new(56., 52., 900., 540.),
            laid: None,
            clip: Rect::new(56., 52., 900., 540.),
            within: Some(Within {
                at: Rect::new(326., 8., 630., 584.),
                radius: 10.,
                notches: [None; 2],
            }),
            radius: 10.,
            round: Round::Foot,
            scale: 1.,
            order: 1,
            under: None,
            room: None,
        };
        assert_eq!(page.visible(), Some(Rect::new(326., 52., 630., 540.)));
        assert_eq!(page.native_frame(), Rect::new(0., 0., 900., 540.));
        assert_eq!(page.cut(), [0., 0., 10., 10.]);
        assert!(!page.contains(200., 300., &[]) && page.contains(400., 300., &[]));
        let (last, room) = (Rect::new(326., 52., 630., 540.), page.bounds);
        let ahead = page.ahead(last, room);
        assert_eq!(ahead.visible(), page.visible());
        assert_eq!(ahead.native_frame(), Rect::new(0., 0., 630., 540.));
        assert_eq!(ahead.cut(), page.cut());
        assert!(!page.on_way() && !ahead.on_way());
        let back = ahead.ahead(room, room);
        assert_eq!(back.visible(), page.visible());
        assert_eq!(back.native_frame(), page.native_frame());
        assert!(back.on_way());
        let mut hidden = page;
        hidden.within = Some(Within {
            at: Rect::new(56., 8., 900., 584.),
            radius: 10.,
            notches: [Some(40.), None],
        });
        let [near, far, ..] = hidden.cut();
        assert!((near - 3.6).abs() < 0.01 && far == 0.);
        let card = Placement {
            bounds: Rect::new(400., 100., 300., 200.),
            ..page
        };
        assert_eq!(card.cut(), [0.; 4]);
    }

    #[test]
    fn reversing_a_divider_keeps_one_viewport_until_release() -> Result<()> {
        let original = Placement {
            bounds: Rect::new(0., 0., 800., 600.),
            clip: Rect::new(0., 0., 800., 600.),
            within: None,
            laid: None,
            scale: 0.8,
            radius: 0.,
            round: Round::All,
            order: 0,
            under: None,
            room: None,
        };
        let mut shown = original;
        for i in 0..240 {
            let offset = f64::from(i - 120);
            let slot = Rect::new(offset, 10., 800. - offset, 600. + offset);
            let target = Placement {
                bounds: slot,
                clip: Rect::new(-200., 0., 1400., 800.),
                ..original
            };
            shown = target.holding(shown);
            assert_eq!(shown.viewport()?, original.viewport()?);
            assert_eq!(shown.visible(), Some(slot));
            assert!(shown.native_frame().height * shown.stretch() >= slot.height - 0.001);
        }
        let released = Placement {
            bounds: shown.clip,
            laid: None,
            ..shown
        };
        assert_ne!(released.viewport()?, original.viewport()?);
        Ok(())
    }

    #[test]
    fn a_page_on_its_way_is_drawn_larger_without_being_laid_out_anew() -> Result<()> {
        let laid = Some((640., 400.));
        let on_the_way = |width, height| Placement {
            bounds: Rect::new(0., 0., width, height),
            laid,
            clip: Rect::new(0., 0., 2000., 2000.),
            within: None,
            radius: 0.,
            round: Round::All,
            scale: 0.5,
            order: 0,
            under: None,
            room: None,
        };
        let (small, large) = (on_the_way(640., 360.), on_the_way(1280., 800.));
        assert_eq!(small.viewport()?, large.viewport()?);
        assert_eq!(small.native_frame(), large.native_frame());
        assert_eq!((small.stretch(), large.stretch()), (1., 2.));
        let nowhere = Placement {
            laid: Some((0., 400.)),
            ..small
        };
        assert!(nowhere.viewport().is_err());
        Ok(())
    }
}

// Space scrolls the viewer. AppKit reserves private-use codes for arrows,
// paging and function keys. Never record the characters themselves.
fn document_edit(code: u32, shortcut: bool) -> bool {
    if shortcut {
        return matches!(code, 86 | 88 | 118 | 120);
    }
    matches!(code, 8 | 127 | 0xf728) || (code > 32 && !(0xf700..=0xf8ff).contains(&code))
}

#[test]
fn documents_ignore_find_scroll_copy_and_shortcuts() {
    for key in ['c', 'f', 'r', 'w', '+', '0'] {
        assert!(!document_edit(key as u32, true));
    }
    for key in [9, 13, 27, 32, 0xf700, 0xf72d] {
        assert!(!document_edit(key, false));
    }
    for key in ['é', 'あ', 'a', '\u{7f}'] {
        assert!(document_edit(key as u32, false));
    }
    assert!(document_edit('v' as u32, true) && document_edit('X' as u32, true));
}
