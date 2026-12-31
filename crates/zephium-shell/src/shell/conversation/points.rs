//! Pointing at a piece of the page in front, to say something about it.

use gpui::{Context, Window};
use zephium_host::cards::runs::Picked;

use super::ask::How;
use crate::shell::Shell;

/// So much of what stands there goes along.
const WORDS: usize = 600;

impl Shell {
    /// The next press on the page chooses what the words are about.
    pub(super) fn point_here(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.open_page_id() else {
            return;
        };
        if self.companion.points.take().is_some() {
            self.pages.borrow().stop_pointing(&self.store.link, page);
            return cx.notify();
        }
        let still = self.reduce();
        let asked = self.pages.borrow().point_at(&self.store.link, page, still);
        let Some(asked) = asked else {
            return self.notice("Nothing can be pointed at on this page.", cx);
        };
        self.companion.points = Some(cx.spawn_in(w, async move |this, cx| {
            let piece = asked.await.ok().flatten();
            let _ = this.update_in(cx, |s, w, cx| {
                s.companion.points = None;
                if let Some(piece) = piece.filter(|_| s.open_page_id() == Some(page)) {
                    let name = crate::shell::sessions::called(&piece).into();
                    let words: String = piece.text.chars().take(WORDS).collect();
                    let is = Picked {
                        selector: piece.selector.unwrap_or_default(),
                        words,
                    };
                    let known = !is.selector.is_empty();
                    s.turn_how(known.then_some(How::Piece { page, name, is }), w, cx);
                    if !known {
                        s.notice("This piece can’t be told apart from the rest.", cx);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Whether the page waits for them to point at something.
    pub(super) fn points_here(&self) -> bool {
        self.companion.points.is_some()
    }
}
