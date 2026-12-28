//! How high the launcher is. It is as high as what it shows, in whole rows,
//! and its first line never moves. While someone types it waits: the list
//! changes with every letter, and the window under it doesn't.

use std::time::Duration;

use gpui::{Context, Pixels, Task};
use zephium_ui::parts::field::under::Hit;
use zephium_ui::tokens::{size, space};

use super::{Asked, Launcher};

/// So long after the last letter it takes its new height.
const WAITS: Duration = Duration::from_millis(140);

#[derive(Default)]
pub(super) struct High {
    /// What it has, once it was drawn.
    now: Option<Pixels>,
    wants: Pixels,
    waits: Option<Task<()>>,
    /// What the window has in this picture. It follows a picture later.
    pub window: Pixels,
}

impl High {
    /// A letter came: the wait begins again.
    pub fn wait(&mut self) {
        self.waits = None;
        self.wants = self.now.unwrap_or_default();
    }

    #[cfg(test)]
    pub fn now(&self) -> Pixels {
        self.now.unwrap_or_else(size::launcher_high)
    }
}

/// What is there above the rows, and all of it.
#[derive(Clone, Copy)]
pub(super) struct Holds {
    pub above: Pixels,
    pub all: Pixels,
    pub foot: Pixels,
}

/// The height for it: all of it, or as many whole rows as there is room for.
fn high(holds: Holds) -> Pixels {
    let line = size::launcher_line();
    let room = size::launcher_high() - line - holds.foot;
    let body = if holds.all <= room {
        holds.all
    } else {
        let row = Hit::height();
        let rows = ((room - holds.above - space::s8()) / row).floor();
        holds.above + row * rows + space::s8()
    };
    line + body + holds.foot
}

/// What has to be seen at once: the first row and all that lies around it.
/// With less than this it doesn't wait.
fn least(holds: Holds) -> Pixels {
    let row = holds.above + Hit::height() + space::s8();
    size::launcher_line() + holds.all.min(row) + holds.foot
}

impl Launcher {
    /// Only its line is left.
    pub(super) fn fold(&mut self, cx: &mut Context<Self>) {
        let line = size::launcher_line();
        self.high = High {
            now: Some(line),
            wants: line,
            waits: None,
            window: self.high.window,
        };
        cx.emit(Asked::High(line, true));
    }

    /// Called with every picture that was drawn.
    pub(super) fn holds(&mut self, holds: Holds, cx: &mut Context<Self>) {
        let wants = high(holds);
        let Some(now) = self.high.now else {
            self.high.now = Some(wants);
            self.high.wants = wants;
            cx.emit(Asked::High(wants, false));
            return;
        };
        if self.high.wants == wants && (wants == now || self.high.waits.is_some()) {
            return;
        }
        self.high.wants = wants;
        if now < least(holds) {
            self.high.waits = None;
            self.high.now = Some(wants);
            cx.emit(Asked::High(wants, false));
            cx.notify();
            return;
        }
        self.high.waits = (wants != now).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(WAITS).await;
                let _ = this.update(cx, |this, cx| {
                    this.high.waits = None;
                    this.high.now = Some(this.high.wants);
                    cx.emit(Asked::High(this.high.wants, true));
                    cx.notify();
                });
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_rows_only() {
        let foot = size::control_l();
        for rows in 0..40 {
            let above = Hit::height() * 3.3;
            let all = above + Hit::height() * rows as f32 + space::s8();
            let high = high(Holds { above, all, foot });
            assert!(high <= size::launcher_high());
            let list = high - size::launcher_line() - foot - above - space::s8();
            let part = list / Hit::height();
            assert!((part - part.round()).abs() < 0.001, "{rows} {part}");
        }
    }
}
