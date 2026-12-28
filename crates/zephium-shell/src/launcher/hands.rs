//! The keys, and where they go.

use std::time::Duration;

use gpui::{Context, Keystroke, Window};
use zephium_ui::parts::launcher::Tiles;

use super::{At, Deed, Launcher};

/// A question that has only just come takes no answer: the press or the key was
/// meant for what lay there before.
const NEW: Duration = Duration::from_millis(500);
/// Where the due tasks are among the parts of the empty launcher.
const DUE: usize = 4;

impl Launcher {
    /// Gives this answer to the question on screen.
    pub(super) fn give_answer(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if cx.background_executor().now() - self.asked < NEW {
            return;
        }
        if let Some(question) = self.waits.first()
            && let Some((words, _)) = question.answers.get(i)
        {
            let answer = Deed::Answer(question.key.clone(), words.clone());
            self.deed(answer, window, cx);
        }
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let At::Answer(i) = self.at {
            self.give_answer(i, window, cx);
        } else if let At::Just(i) = self.at {
            self.do_just(i, window, cx);
        } else if let Some(found) = self.chosen().cloned() {
            self.pick(found, window, cx);
        }
    }

    /// Keys come here before the app's own, which mean its windows: with the
    /// launcher over another app, closing or quitting is never meant for them.
    pub(super) fn key(
        &mut self,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let keys = &stroke.modifiers;
        let words = self.typed.trim().to_owned();
        let some = !words.is_empty();
        // Words about one thing are for that thing.
        let free = some && self.with.is_none() && self.copied.level.is_none();
        let key = match stroke.key.as_str() {
            "n" if keys.control && !keys.secondary(cx) => "down",
            "p" if keys.control && !keys.secondary(cx) => "up",
            key => key,
        };
        if self.pastes.is_some() {
            return self.key_paste(key, window, cx);
        }
        match key {
            "escape" if !self.typed.is_empty() => {
                self.high.wait();
                self.write("", window, cx);
                self.answer(cx);
            }
            "escape" if self.with.is_some() => self.go_back(window, cx),
            "escape" if self.copied.level.is_some() => self.leave_copied(window, cx),
            "escape" => self.close(cx),
            "backspace" if self.typed.is_empty() && self.with.is_some() => {
                self.go_back(window, cx);
            }
            _ if self.copied.level.is_some()
                && self.with.is_none()
                && self.key_copied(key, stroke, window, cx) => {}
            "enter" if keys.secondary(cx) && free => self.deed(Deed::Ask(words), window, cx),
            "enter" if keys.shift && free => self.search(window, cx),
            "enter" if keys.alt => self.second(window, cx),
            "enter" => self.accept(window, cx),
            "w" if keys.secondary(cx) => self.close(cx),
            "n" if keys.secondary(cx) && free => self.deed(Deed::Note(words), window, cx),
            "t" if keys.secondary(cx) && free => self.deed(Deed::Task(words), window, cx),
            "tab" if keys.shift => self.go_back(window, cx),
            "tab" => self.more(window, cx),
            "k" if keys.secondary(cx) => self.more(window, cx),
            "down" | "up" | "left" | "right" | "home" | "end" => {
                if !self.walk(key, some || self.listed()) {
                    return false;
                }
            }
            digit if keys.secondary(cx) && digit.len() == 1 => {
                let Some(i) = digit.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) else {
                    return !in_words(digit);
                };
                let found = if some || self.listed() {
                    self.row(i)
                } else {
                    self.tiles.get(i)
                };
                let Some(found) = found.cloned() else {
                    return true;
                };
                self.pick(found, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The list is about something, also without words.
    fn listed(&self) -> bool {
        self.with.is_some() || self.copied.level.is_some()
    }

    /// Keys that mean what was copied. Whether it was one of them.
    fn key_copied(
        &mut self,
        key: &str,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let keys = &stroke.modifiers;
        if !self.keeps_copies(cx) {
            match key {
                "enter" => self.turn_on_copied(window, cx),
                "left" => self.copied.days = self.copied.days.saturating_sub(1),
                "right" => {
                    let last = zephium_host::clipboard::DAYS.len() - 1;
                    self.copied.days = (self.copied.days + 1).min(last);
                }
                _ => return false,
            }
            return true;
        }
        let id = match self.chosen().map(|found| &found.what) {
            Some(zephium_find::What::Copied(id)) => *id,
            _ => return false,
        };
        match key {
            "backspace" if self.typed.is_empty() && !keys.modified() => {
                self.leave_copied(window, cx);
            }
            "enter" if keys.secondary(cx) => self.take(cx),
            "enter" if keys.shift => self.paste(id, true, window, cx),
            "backspace" if keys.secondary(cx) && self.typed.is_empty() => self.remove(id, cx),
            "p" if keys.secondary(cx) => self.pin(cx),
            // What looks like a secret goes nowhere it would be written down.
            "n" | "t" if keys.secondary(cx) && self.is_secret(id) => {}
            "n" if keys.secondary(cx) => self.words_of(id, Deed::Note, window, cx),
            "t" if keys.secondary(cx) => self.words_of(id, Deed::Task, window, cx),
            "c" if keys.secondary(cx) && self.typed.is_empty() => {
                self.only_copy(id, window, cx);
            }
            _ => return false,
        }
        true
    }

    /// The question whether Zephium may paste has the keys while it is there.
    fn key_paste(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(asked) = &mut self.pastes else {
            return false;
        };
        match key {
            "left" => asked.yes = false,
            "right" | "tab" => asked.yes = !asked.yes || key == "right",
            "enter" => {
                let yes = asked.yes;
                self.answer_paste(yes, window, cx);
            }
            "escape" => self.pastes = None,
            _ => {}
        }
        cx.notify();
        true
    }

    /// What else can be done with the chosen thing.
    pub(super) fn more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(found) = self.chosen().cloned() {
            self.about(found, window, cx);
        }
    }

    /// The arrows. Among words they belong to the words, but for up and down.
    fn walk(&mut self, key: &str, some: bool) -> bool {
        self.by_keys = true;
        if some {
            let many = self.many();
            let At::Row(at) = self.at else { return false };
            if many == 0 {
                return true;
            }
            let many = if key == "down" && at + 1 == many && self.more_pieces() {
                self.many()
            } else {
                many
            };
            self.at = At::Row(match key {
                "down" => (at + 1) % many,
                "up" => (at + many - 1) % many,
                _ => return false,
            });
            self.scroll_to_chosen();
            return true;
        }
        let answers = self.waits.first().map_or(0, |q| q.answers.len());
        let sections = [
            (answers, At::Answer as fn(usize) -> At),
            (self.justs(), At::Just),
            (self.tiles.len(), At::Tile),
            (self.places.len(), At::Place),
            (self.dues_shown(), At::Due),
        ];
        let (mut section, mut i) = match self.at {
            At::Answer(i) => (0, i),
            At::Just(i) => (1, i),
            At::Tile(i) => (2, i),
            At::Place(i) => (3, i),
            At::Due(i) => (DUE, i),
            At::Row(_) | At::Nowhere => (2, 0),
        };
        let many = sections[section].0;
        match key {
            "down" if section == DUE && i + 1 < many => i += 1,
            "up" if section == DUE && i > 0 => i -= 1,
            "right" if many > 0 => i = (i + 1) % many,
            "left" if many > 0 => i = (i + many - 1) % many,
            "down" | "up" => {
                let next = if key == "down" {
                    (section + 1..sections.len()).find(|s| sections[*s].0 > 0)
                } else {
                    (0..section).rev().find(|s| sections[*s].0 > 0)
                };
                let Some(next) = next else { return true };
                // The one that lies closest below or above.
                let wide = |s: usize| match s {
                    1 | DUE => 1,
                    2 => Tiles::MANY,
                    _ => 4,
                };
                i = (i * wide(next) / wide(section)).min(sections[next].0 - 1);
                section = next;
            }
            _ => return false,
        }
        self.at = sections[section].1(i);
        true
    }
}

/// Letters that do something with the words one types.
fn in_words(key: &str) -> bool {
    matches!(key, "a" | "c" | "v" | "x" | "z")
}
