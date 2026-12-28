//! What letting go may take in something that came out under the hand.
//!
//! A menu opens on the press. When it has no room beside its opener it lies
//! over it, so the release of that very press comes down on whatever line came
//! up under the pointer. Such a release takes nothing: only one the person
//! went to, or one whose press began after the menu was out.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{InteractiveElement, MouseButton, Pixels, Point};

use super::Handler;
use crate::tokens::size;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Release {
    /// Where the pointer was as it came out, until the pointer has left there.
    stayed: Option<Point<Pixels>>,
}

impl Release {
    pub fn out_at(at: Point<Pixels>) -> Self {
        Self { stayed: Some(at) }
    }

    pub fn moved(&mut self, to: Point<Pixels>) {
        let slop = f64::from(size::menu_slop());
        if self
            .stayed
            .is_some_and(|from| (to - from).magnitude() > slop)
        {
            self.stayed = None;
        }
    }

    pub fn pressed(&mut self) {
        self.stayed = None;
    }

    pub fn takes(&mut self, at: Point<Pixels>) -> bool {
        self.moved(at);
        self.stayed.is_none()
    }
}

/// Makes `el` a line that is taken by letting go on it, as far as `armed`
/// allows. Either button chooses, as a menu held open by the one that brought
/// it up lets go of it over a line.
pub(super) fn line<E: InteractiveElement>(
    mut el: E,
    armed: &Rc<Cell<Release>>,
    take: Handler,
) -> E {
    let gone = armed.clone();
    el = el.on_mouse_move(move |event, _, _| {
        let mut now = gone.get();
        now.moved(event.position);
        gone.set(now);
    });
    for button in [MouseButton::Left, MouseButton::Right] {
        let (pressed, let_go) = (armed.clone(), armed.clone());
        let take = take.clone();
        el = el
            .on_mouse_down(button, move |_, _, _| {
                let mut now = pressed.get();
                now.pressed();
                pressed.set(now);
            })
            .on_mouse_up(button, move |event, window, cx| {
                let mut now = let_go.get();
                let takes = now.takes(event.position);
                let_go.set(now);
                if takes {
                    take(window, cx)
                }
            });
    }
    el
}
