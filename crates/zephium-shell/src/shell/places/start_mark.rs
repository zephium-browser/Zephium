//! How the first start opens: Zephium's own mark with a line of what this is.
//! Then the mark goes to its place over the first step and the step comes in
//! around it. It is one picture on its way, never two.

use std::sync::Arc;
use std::time::Instant;

use gpui::{
    canvas, div, point, px, AnyElement, Bounds, Context, Corners, IntoElement, ParentElement,
    Pixels, RenderImage, Styled, Window,
};
use zephium_ui::movement::{between, Opening};
use zephium_ui::parts::Typed as _;
use zephium_ui::tokens::{motion, size, space, text, ActiveLook as _};

use crate::shell::Shell;

const LINE: &str = "Zephium is where you and your agents work together.";

pub(in crate::shell) struct Greeting {
    mark: Option<Arc<RenderImage>>,
    /// Open while it greets; it closes into the first step.
    stands: Opening,
    _leaves: Option<gpui::Task<()>>,
}

impl Greeting {
    /// Already over.
    pub(super) fn none() -> Self {
        let mark = include_bytes!("../../../../../packaging/icons/128x128@2x.png");
        Self {
            mark: crate::media::decode(mark, 256).map(Arc::new),
            stands: Opening::new(motion::open(), motion::greeted()),
            _leaves: None,
        }
    }
    pub(super) fn mark(&self) -> Option<Arc<RenderImage>> {
        self.mark.clone()
    }
    pub(super) fn step(&mut self, now: Instant) -> bool {
        self.stands.step(now)
    }
    /// How much of the first step has come in. It waits until the line under
    /// the mark has gone.
    pub(super) fn come(&self) -> f32 {
        between(1. - self.stands.part(), 0.72, 1.)
    }
}

/// Where the mark stands while it greets: a little above the window's middle.
fn greeting_place(window: &Window) -> Bounds<Pixels> {
    let whole = window.viewport_size();
    let side = size::greeting();
    let top = whole.height * 0.43 - side * 0.5 - space::s24();
    Bounds::new(
        point((whole.width - side) / 2., top),
        gpui::size(side, side),
    )
}

impl Shell {
    /// Begins with the mark. With less movement the first step is simply there.
    pub(super) fn greet(&mut self, cx: &mut Context<Self>) {
        if self.reduce() {
            return;
        }
        let leaves = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::greets()).await;
            let _ = this.update(cx, |this, cx| this.greeted(cx));
        });
        if let Some(start) = &mut self.everyday.start {
            start.greeting.stands = start.greeting.stands.opened();
            start.greeting._leaves = Some(leaves);
        }
    }

    /// Goes on to the first step. True when there was something to go on from.
    pub(super) fn greeted(&mut self, cx: &mut Context<Self>) -> bool {
        let reduce = self.reduce();
        let Some(start) = &mut self.everyday.start else {
            return false;
        };
        if !start.greeting.stands.heads_open() {
            return false;
        }
        start.greeting.stands.turn(false, reduce);
        cx.notify();
        true
    }

    /// The mark's place over the first step. It is painted from here, on its
    /// way from the middle of the window.
    pub(super) fn mark_slot(&self) -> Option<AnyElement> {
        let greeting = &self.everyday.start.as_ref()?.greeting;
        let (mark, part) = (greeting.mark()?, greeting.stands.part());
        let slot = canvas(
            |_, _, _| (),
            move |slot, _, window, _| {
                let from = greeting_place(window);
                let mix = |a: Pixels, b: Pixels| a + (b - a) * part;
                let side = mix(slot.size.width, from.size.width);
                let at = Bounds::new(
                    point(mix(slot.left(), from.left()), mix(slot.top(), from.top())),
                    gpui::size(side, side),
                );
                let _ = window.paint_image(at, at, Corners::all(px(0.)), mark, 0, false);
            },
        );
        Some(slot.size(size::greeting() / 2.).into_any_element())
    }

    /// The line under the mark, gone before the step comes in.
    pub(super) fn greeting_line(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let part = self.everyday.start.as_ref()?.greeting.stands.part();
        if part <= 0.5 {
            return None;
        }
        Some(
            div()
                .absolute()
                .top(greeting_place(window).bottom() + space::s32())
                .left_0()
                .w_full()
                .px(space::s24())
                .text_center()
                .step(text::heading())
                .text_color(cx.look().ink.primary)
                .opacity(between(part, 0.5, 1.))
                .child(LINE)
                .into_any_element(),
        )
    }
}
