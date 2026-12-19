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
#[cfg(feature = "reveal")]
pub use reveal::{Presented, Reveal};
#[cfg(all(debug_assertions, feature = "check-app"))]
pub use zephium_engine::workflow::check_fixture;

gpui::actions!(pages, [FocusAddress, TogglePanel]);

/// Which corners of a page are round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Round {
    #[default]
    All,
    /// A page under a bar, at the foot of what holds it.
    Foot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub bounds: Rect,
    pub clip: Rect,
    pub radius: f64,
    pub round: Round,
    pub scale: f64,
    pub order: i32,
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
        let width = b.width / self.scale;
        let height = b.height / self.scale;
        ensure!((1.0..=16384.).contains(&width) && (1.0..=16384.).contains(&height));
        Ok(Rect::new(0., 0., width, height))
    }

    // Only the renderer scales content. Wrapping a document-sized native
    // view in a transform leaves accessibility extents in document units.
    fn native_frame(self) -> Rect {
        Rect::new(0., 0., self.bounds.width, self.bounds.height)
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
    active: Option<Rect>,
    shown: bool,
}

impl Surface {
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

    /// The keyboard is in this page.
    pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.native.has_keyboard(window, cx)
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
            active: None,
            shown: false,
        })
    }

    fn place(&mut self, placement: Placement, window: &mut Window) -> Result<()> {
        placement.viewport()?;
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
        self.update()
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
    pub fn replay_click(&self, x: f64, y: f64) -> Result<()> {
        let p = self
            .placement
            .ok_or_else(|| anyhow::anyhow!("missing placement"))?;
        ensure!(self.shown && p.scale == 1. && p.contains(p.bounds.x + x, p.bounds.y + y, &[]));
        self.native.click(x, y)
    }

    /// The same press sent to the window, which finds the page under it and
    /// gives it the keyboard.
    #[cfg(target_os = "macos")]
    pub fn replay_press(&self, x: f64, y: f64) -> Result<()> {
        let p = self
            .placement
            .ok_or_else(|| anyhow::anyhow!("missing placement"))?;
        ensure!(self.shown && p.scale == 1. && p.contains(p.bounds.x + x, p.bounds.y + y, &[]));
        self.native.press(x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipping_a_scaled_card_does_not_reflow_the_document() -> Result<()> {
        let p = Placement {
            bounds: Rect::new(-120., 20., 640., 360.),
            clip: Rect::new(0., 0., 900., 300.),
            radius: 12.,
            round: Round::All,
            scale: 0.5,
            order: 1,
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
}
