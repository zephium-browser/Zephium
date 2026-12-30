//! What a run took from a page it has open is seen on that page. The page goes
//! to the line and marks it, and how it looks there is what stays of it.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use super::*;

/// So long a page takes to go to a line and to mark it.
const GOES: Duration = Duration::from_millis(900);
/// As many addresses are remembered as gone to.
const MOST: usize = 128;

#[derive(Default)]
pub(in crate::shell) struct Lines {
    gone_to: HashSet<String>,
    on_way: HashMap<CardId, gpui::Task<()>>,
}

impl Shell {
    /// Goes to each of these lines, on a page the run opened itself and only
    /// once. One nobody could see yet is tried again with the next change.
    pub(super) fn go_to_lines(
        &mut self,
        lines: Vec<(CardId, String, SharedString)>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        for (page, url, words) in lines {
            let known = self.connected.agent.lines.gone_to.contains(&url);
            // Never under the hand of somebody who has it open themselves.
            if known || self.place.card() == Some(page) || !self.pages.borrow().presented(page) {
                continue;
            }
            let words = words.trim_end_matches('…').to_owned();
            let asked = (self.pages.borrow()).show_line(&self.store.link, page, words);
            let Some(found) = asked else { continue };
            let gone_to = &mut self.connected.agent.lines.gone_to;
            if gone_to.len() >= MOST {
                gone_to.clear();
            }
            gone_to.insert(url.clone());
            let goes = cx.spawn_in(w, async move |this, cx| {
                if !found.await.unwrap_or(false) {
                    return;
                }
                cx.background_executor().timer(GOES).await;
                // A question of the site may lie over the page. Then its own
                // picture says more.
                let clear = this.update(cx, |this, _| this.pages.borrow().clear_at(page));
                let Ok(Some(clear)) = clear else { return };
                if !matches!(clear.await, Ok(Some(_))) {
                    return;
                }
                let seen = this.update(cx, |this, _| {
                    this.pages.borrow().at_line(&this.store.link, page)
                });
                let Ok(Some(seen)) = seen else { return };
                let Ok(Some(seen)) = seen.await else { return };
                let drawn = cx
                    .background_executor()
                    .spawn(async move { crate::media::at_line(&seen.picture, seen.place) });
                let Some(picture) = drawn.await else { return };
                let _ = this.update_in(cx, |this, w, cx| {
                    let mut board = this.board.borrow_mut();
                    board.media.set_at_line(url, Arc::new(picture), cx);
                    drop(board);
                    this.restore_agent(w, cx);
                    cx.notify();
                });
            });
            self.connected.agent.lines.on_way.insert(page, goes);
        }
    }
}
