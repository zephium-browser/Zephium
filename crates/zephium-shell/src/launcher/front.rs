//! What is in front, in words, for who listens to the screen: the keyboard
//! stays in the line, so nothing says it by itself.

use gpui::{Context, SharedString};

use super::{At, Launcher};

impl Launcher {
    /// The one place that knows that another row came to the front, or that
    /// nothing was found. It runs before every drawing.
    pub(super) fn front_came(&mut self, cx: &Context<Self>) {
        let front = self.in_front(cx);
        if front != self.front {
            if !front.is_empty() {
                self.announcer.say(&front);
            }
            self.front = front;
        }
    }

    fn in_front(&self, cx: &Context<Self>) -> SharedString {
        if self.pastes.is_some() || self.notes.is_wide() {
            return SharedString::default();
        }
        if let Some(none) = self.none_fits(cx) {
            return none.into();
        }
        match self.at {
            At::Answer(i) => {
                let asks = self.waits.get(self.wait).map(|question| &question.asks);
                let answer = self.answers().into_iter().nth(i);
                let words = answer.map_or("See it".into(), |answer| answer.0);
                asks.map(|asks| format!("{asks} {words}").into())
            }
            At::Begin(0) => Some("Import from another browser".into()),
            At::Begin(_) => Some("Write a note".into()),
            At::Next(i) if self.next_thing(i).is_none() => match self.next.get(i) {
                Some(super::first::Next::Waits(other)) => {
                    self.waits.get(*other).map(|question| question.asks.clone())
                }
                _ => None,
            },
            _ => self.chosen().map(|found| {
                let parts = [found.name.as_str(), found.detail.as_str()];
                let said = parts.into_iter().filter(|part| !part.is_empty());
                said.collect::<Vec<_>>().join(", ").into()
            }),
        }
        .unwrap_or_default()
    }

    /// Why there is no row, when there could be some.
    pub(super) fn none_fits(&self, cx: &Context<Self>) -> Option<&'static str> {
        let words = !self.typed.trim().is_empty();
        if self.many() > 0 || self.is_done() {
            return None;
        }
        match &self.copied.level {
            _ if self.with.is_some() => Some("Nothing fits these words."),
            Some(_) if !self.keeps_copies(cx) => None,
            Some(level) if !words && level.sort.is_none() => {
                Some("Nothing yet. What you copy from now on is here.")
            }
            Some(_) => Some("Nothing you copied fits."),
            None if self.notes.is_open() => Some("No notes yet. Type how the first one begins."),
            None if self.tasks.is_open() => Some("No open tasks. Type one to add it."),
            None => words.then_some("Nothing fits these words."),
        }
    }
}
