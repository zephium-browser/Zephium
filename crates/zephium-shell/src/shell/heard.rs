//! What a screen reader hears by itself: where the person has come to, a page
//! that arrived, what an agent finished or needs. Only the words are made
//! here; the window keeps one place that says them.

use std::collections::HashSet;
use std::mem::discriminant;

use gpui::{Context, Window};
use zephium_host::contract::Frame;
use zephium_ui::parts::Announcer;

use super::answer::{Now, RunView};
use super::downloads::{Downloading, Got};
use super::Shell;

#[derive(Default)]
pub(super) struct Heard {
    pub(super) announcer: Announcer,
    /// What already waited for the person the last time anyone looked.
    waited: HashSet<gpui::SharedString>,
}

impl Heard {
    /// How a download ended.
    pub(super) fn download(&mut self, row: &Downloading) {
        let name = &row.name;
        let words = match &row.got {
            Got::Done => format!("{name} downloaded"),
            Got::Failed(why) => format!("{name} did not download. {why}"),
            Got::Held => format!("{name} is held until you keep it"),
            _ => return,
        };
        self.announcer.say(&words);
    }
}

impl Shell {
    /// Says when a run comes to an end or stops for the person.
    pub(super) fn hear_run(&mut self, next: Option<&RunView>, cx: &mut Context<Self>) {
        let Some(next) = next else {
            return;
        };
        let before = self.running.as_ref().filter(|r| r.view.id == next.id);
        if before.is_some_and(|r| discriminant(&r.view.now) == discriminant(&next.now)) {
            return;
        }
        let words = match &next.now {
            Now::Done(_) => "The answer is ready".to_owned(),
            Now::Failed { what, .. } => what.to_string(),
            Now::NeedsPage(_) => "Needs you: a page is waiting".to_owned(),
            Now::Asks(question) => question.to_string(),
            Now::Stopped(what) => format!("Stopped. {what}"),
            _ => return,
        };
        self.announce(&words, cx);
    }

    pub(super) fn announce(&mut self, words: &str, cx: &mut Context<Self>) {
        self.heard.announcer.say(words);
        cx.notify();
    }

    /// Says what is new in this frame. Of several at once the last is heard,
    /// so what needs the person comes last.
    pub(super) fn hear(&mut self, old: &Frame, window: &mut Window, cx: &mut Context<Self>) {
        // Nobody listening costs nothing.
        if !window.is_a11y_active() {
            return;
        }
        let now = self.store.state.clone();
        if old.canvas.scope != now.canvas.scope {
            let title = self.window_title();
            self.announce(&title, cx);
        } else if let Some(id) = self.open_page_id()
            && let Some(page) = now.pages.cards.get(&id)
            && let Some(before) = old.pages.cards.get(&id)
        {
            let name = if page.title.trim().is_empty() {
                "Page"
            } else {
                page.title.trim()
            };
            if page.failed && !before.failed {
                self.announce("The page could not be loaded", cx);
            } else if page.gone && !before.gone {
                self.announce("The page stopped working", cx);
            } else if before.loading && !page.loading && !page.failed {
                self.announce(&format!("{name}, loaded"), cx);
            }
        }
        let finished: Vec<_> = now
            .attention
            .outcomes
            .iter()
            .filter(|(id, _)| !old.attention.outcomes.contains_key(*id))
            .map(|(_, outcome)| outcome.line.clone())
            .collect();
        // A first look at a profile brings old results, which are not news.
        if old.attention.revision != 0
            && let Some(line) = finished.last()
        {
            self.announce(&format!("Finished: {line}"), cx);
        }
        let waits = self.needs();
        let new = waits
            .iter()
            .find(|need| !self.heard.waited.contains(&need.key));
        if let Some(need) = new {
            let words = format!("Needs you: {}", need.asks);
            self.announce(&words, cx);
        }
        self.heard.waited = waits.into_iter().map(|need| need.key).collect();
    }
}
