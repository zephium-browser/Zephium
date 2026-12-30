//! The lower edge of the piece. It goes down at once where something needs the
//! room, and comes up only when the hands rest, softly.

use gpui::{px, Context, Pixels, Task, Window};
use zephium_ui::movement::Spring;
use zephium_ui::tokens::motion;

use super::Launcher;

pub(super) struct Foot {
    high: Spring,
    /// Runs until the hands rest.
    rests: Option<Task<()>>,
    /// They do, so it may come up.
    comes: bool,
    /// How high the window was told that the piece is.
    told: Pixels,
}

impl Default for Foot {
    fn default() -> Self {
        Self {
            high: Spring::at(0., motion::foot()),
            rests: None,
            comes: false,
            told: px(0.),
        }
    }
}

impl Foot {
    /// Somebody types or walks through the rows: it stays where it is.
    pub fn stays(&mut self) {
        self.rests = None;
        self.comes = false;
    }

    /// How high the piece is.
    pub fn told(&self) -> Pixels {
        self.told
    }

    /// Where it is, in whole pixels of any screen.
    fn high(&self) -> Pixels {
        px((self.high.value() * 2.).round() / 2.)
    }
}

impl Launcher {
    /// How high the piece is in this frame, for what wants so much room.
    pub(super) fn stands(
        &mut self,
        wanted: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pixels {
        let wants = f32::from(wanted);
        let foot = &mut self.foot;
        // What is done leaves nothing behind it.
        if wants == 0. || wants >= foot.high.value() {
            foot.high.aim(wants, motion::foot(), true);
            foot.stays();
        } else if foot.comes {
            foot.high.aim(wants, motion::foot(), self.still);
            if foot.high.step(cx.background_executor().now()) {
                window.request_animation_frame();
            }
        } else {
            foot.high.aim(foot.high.value(), motion::foot(), true);
            if foot.rests.is_none() && !self.is_coming() {
                self.foot.rests = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(super::find::RESTS).await;
                    let _ = this.update(cx, |this, cx| {
                        this.foot.comes = true;
                        cx.notify();
                    });
                }));
            }
        }
        let high = self.foot.high();
        if self.foot.told != high {
            self.foot.told = high;
            #[cfg(target_os = "macos")]
            cx.emit(super::Asked::Stands(high));
        }
        high
    }

    /// More may still come in, and would need the room again.
    fn is_coming(&self) -> bool {
        self.rests.is_some()
            || self.looks_for.is_some()
            || self.after.is_some()
            || self.waiting.is_some()
    }
}
