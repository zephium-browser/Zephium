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

#[cfg(feature = "reveal")]
mod reveal;
pub use platform::configure_frame;
#[cfg(all(target_os = "macos", debug_assertions, feature = "check-app"))]
pub use platform::trace_press;
#[cfg(feature = "reveal")]
pub use reveal::{Presented, Reveal};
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub bounds: Rect,
    /// Set while the page is on its way. It then keeps the layout it has, or
    /// takes this width and height if it has none, and is only drawn as wide
    /// as `bounds`. What is higher is cut off at its foot.
    pub laid: Option<(f64, f64)>,
    pub clip: Rect,
    pub radius: f64,
    pub round: Round,
    pub scale: f64,
    pub order: i32,
    /// Drawn on macOS only.
    pub under: Option<Under>,
}

impl Placement {
    fn during_drag(mut self, previous: Option<Self>) -> Self {
        if let Some(now) = previous
            && now.scale == self.scale
            && self.laid.is_none()
            && now.laid.is_none()
        {
            // The caller's clip can span both panes. Constrain hit testing
            // and painting to the new pane before keeping the old viewport.
            if let Some(clip) = self.visible() {
                self.clip = clip
            } else {
                self.clip.width = 0.;
            }
            self.bounds.width = now.bounds.width;
            self.bounds.height = now.bounds.height;
        }
        self
    }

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

    fn visible(self) -> Option<Rect> {
        let a = self.bounds;
        let b = self.clip;
        let x = a.x.max(b.x);
        let y = a.y.max(b.y);
        let w = (a.x + a.width).min(b.x + b.width) - x;
        let h = (a.y + a.height).min(b.y + b.height) - y;
        (w > 0. && h > 0.).then(|| Rect::new(x, y, w, h))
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
    native: platform::Host,
    placement: Option<Placement>,
    #[cfg(target_os = "macos")]
    input: Option<gpui::Task<()>>,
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
    Wait(Placement),
    /// Be laid out anew, under the picture if it needs one.
    Now(Option<zephium_engine::Still>),
}

impl Surface {
    /// The layout the page has now, if it is on screen.
    fn laid(&self) -> Option<Placement> {
        self.placement.filter(|_| self.active.is_some())
    }

    /// A divider moves the origin and clip while the web view keeps its viewport.
    pub fn moving_frame(&self, next: Placement) -> Placement {
        next.during_drag(self.laid())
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
            let other = |(width, _): (f64, f64)| (width - next.bounds.width).abs() > 1.;
            now.scale != next.scale || now.laid.is_some_and(other)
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
        Turn::Wait(Placement {
            bounds,
            laid: Some((has.width, has.height)),
            scale: now.scale,
            ..*next
        })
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

    pub fn check_chrome(&self, epoch: u64, escape: bool, done: impl FnOnce(bool) + Send + 'static) {
        self.engine.page_chrome(self.item, epoch, escape, done);
    }

    #[cfg(target_os = "macos")]
    pub fn keep_input(&mut self, task: gpui::Task<()>) {
        self.input = Some(task);
    }
    #[cfg(target_os = "macos")]
    pub fn observe_exit(&mut self, send: tokio::sync::mpsc::Sender<bool>) {
        self.native.observe_exit(send);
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
            engine,
            stage,
            item,
            native,
            placement: None,
            #[cfg(target_os = "macos")]
            input: None,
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
        let drawn = self.laid().map(|now| now.bounds.width);
        #[cfg(target_os = "macos")]
        let still = self.still(&placement);
        #[cfg(target_os = "macos")]
        let placement = match &still {
            Turn::Wait(held) => *held,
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
            let wide = drawn.unwrap_or(placement.bounds.width);
            self.native
                .cover(&self.engine, self.item, &still, (placement, wide));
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
                .child(at(p.bounds, c.x, c.y).child(self.native.element())),
        ))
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
    fn dragging_a_divider_moves_and_clips_until_release() -> Result<()> {
        let initial = Placement {
            bounds: Rect::new(200., 0., 620., 500.),
            clip: Rect::new(0., 0., 900., 500.),
            scale: 1.,
            order: 1,
            radius: 0.,
            round: Round::All,
            under: None,
            laid: None,
        };
        let mut last = initial;
        for x in [220., 240., 210., 180., 260.] {
            let target = Placement {
                bounds: Rect::new(x, 0., 820. - x, 500.),
                ..initial
            };
            last = target.during_drag(Some(last));
            assert_eq!(last.viewport()?, initial.viewport()?);
            assert_eq!(
                last.visible(),
                Some(Rect::new(x, 0., (820. - x).min(620.), 500.))
            );
            assert!(!last.contains(821., 200., &[]));
        }
        assert_eq!(
            Placement {
                bounds: Rect::new(260., 0., 560., 500.),
                ..initial
            }
            .viewport()?
            .width,
            560.
        );
        Ok(())
    }

    #[test]
    fn clipping_a_scaled_card_does_not_reflow_the_document() -> Result<()> {
        let p = Placement {
            bounds: Rect::new(-120., 20., 640., 360.),
            laid: None,
            clip: Rect::new(0., 0., 900., 300.),
            radius: 12.,
            round: Round::All,
            scale: 0.5,
            order: 1,
            under: None,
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
    fn a_page_on_its_way_is_drawn_larger_without_being_laid_out_anew() -> Result<()> {
        let laid = Some((640., 400.));
        let on_the_way = |width, height| Placement {
            bounds: Rect::new(0., 0., width, height),
            laid,
            clip: Rect::new(0., 0., 2000., 2000.),
            radius: 0.,
            round: Round::All,
            scale: 0.5,
            order: 0,
            under: None,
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
