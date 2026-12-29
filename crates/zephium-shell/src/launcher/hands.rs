//! The keys, and where they go.

use std::time::Duration;

use gpui::{Context, Keystroke, Window};

use super::{At, Deed, Launcher};

/// A question that has only just come takes no answer: the press or the key was
/// meant for what lay there before.
const NEW: Duration = Duration::from_millis(500);

impl Launcher {
    /// Gives this answer to the question on screen.
    pub(super) fn give_answer(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if cx.background_executor().now() - self.asked < NEW {
            return;
        }
        let Some(question) = self.waits.get(self.wait) else {
            return;
        };
        let key = question.key.clone();
        let deed = match self.answers().into_iter().nth(i) {
            Some((words, _)) => Deed::Answer(key, words),
            None => Deed::See(key),
        };
        self.deed(deed, window, cx);
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let At::Answer(i) = self.at {
            self.give_answer(i, window, cx);
        } else if let At::Begin(i) = self.at {
            self.begin(i, window, cx);
        } else if let At::Next(i) = self.at {
            self.do_next(i, window, cx);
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
        // Every key is for the thing that gets one, also those that would
        // go to the text or to the system below.
        if self.gives.is_some() && !self.input.read(cx).is_composing() {
            return self.key_give(stroke, window, cx);
        }
        #[cfg(windows)]
        {
            // AltGr writes text. Alt+Enter is the only launcher command
            // with Alt. Leave Alt+Tab and Alt+F4 to the system.
            let second = stroke.key == "enter" && !keys.shift;
            if keys.platform || (keys.alt && !keys.control && !second) {
                return false;
            }
            if keys.control && keys.alt {
                // Keep the editor's block shortcuts. No other Ctrl+Alt
                // combination should run a Ctrl command or open a window.
                return stroke.key_char.is_none()
                    && !matches!(stroke.key.as_str(), "0" | "1" | "2" | "3" | "c");
            }
            // A window shortcut must neither create a note nor close the panel.
            if keys.control && keys.shift && matches!(stroke.key.as_str(), "n" | "w" | "t") {
                return true;
            }
            // Even a search with no results still has a caret.
            if !self.typed.is_empty()
                && matches!(stroke.key.as_str(), "left" | "right" | "home" | "end")
            {
                return false;
            }
            // Deleting words must not back out of a list or, on repeat,
            // remove a clipboard entry after the last word disappears.
            if keys.control
                && stroke.key == "backspace"
                && (self.copied.level.is_none()
                    || self.with.is_some()
                    || !self.typed.is_empty()
                    || keys.shift
                    || window.is_key_repeat())
            {
                return false;
            }
        }
        if self.input.read(cx).is_composing() {
            // Return, Escape and the arrows are for the word being composed.
            if !keys.secondary(cx) {
                return false;
            }
            if stroke.key != "w" {
                return true;
            }
        }
        let words = self.typed.trim().to_owned();
        let some = !words.is_empty();
        // Words about one thing are for that thing.
        let free = some && !self.is_listed();
        let key = match stroke.key.as_str() {
            "n" if keys.control && !keys.secondary(cx) => "down",
            "p" if keys.control && !keys.secondary(cx) => "up",
            key => key,
        };
        if self.pastes.is_some() {
            return self.key_paste(key, window, cx);
        }
        if self.notes.is_open()
            && self.with.is_none()
            && let Some(taken) = self.key_note(key, stroke, window, cx)
        {
            if taken {
                cx.notify();
            }
            return taken;
        }
        if self.talk.is_some() && self.key_talk(key, stroke, window, cx) {
            cx.notify();
            return true;
        }
        if self.tasks.is_open() && self.with.is_none() && self.key_task(key, stroke, window, cx) {
            cx.notify();
            return true;
        }
        match key {
            "escape" if !self.typed.is_empty() => {
                self.keep_figure();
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
            "enter" if self.talk.is_some() && some => self.ask_here(words, window, cx),
            "enter" if keys.secondary(cx) && free => self.ask_here(words, window, cx),
            "enter" if keys.shift && free => self.search(window, cx),
            "enter" if keys.alt => self.second(window, cx),
            "enter" => self.accept(window, cx),
            "w" if keys.secondary(cx) => self.close(cx),
            "n" if keys.secondary(cx) && self.with.is_none() => {
                self.begin_note(&words, window, cx);
            }
            "t" if keys.secondary(cx) && free => self.keep_task(&words, window, cx),
            "t" if keys.secondary(cx) && self.with.is_none() => self.open_tasks(window, cx),
            "o" if keys.secondary(cx) && self.with.is_none() => self.open_there(window, cx),
            "tab" if keys.shift => self.go_back(window, cx),
            "tab" => self.more(window, cx),
            "v" if keys.secondary(cx) && keys.shift => {
                self.turn_to_copied(window, cx);
            }
            "k" if keys.secondary(cx) => self.more(window, cx),
            "down" | "up" | "left" | "right" | "home" | "end" => {
                if !self.walk(key, some || self.is_listed()) {
                    return false;
                }
                self.tasks.let_go();
                self.go_on(cx);
            }
            digit if keys.secondary(cx) && digit.len() == 1 => {
                let Some(i) = digit.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) else {
                    return !in_words(digit);
                };
                let found = if self.with.is_some() {
                    self.row(i)
                } else if self.is_turned() || some {
                    // The first one stands large, and Return is for it.
                    self.row(i + usize::from(!self.is_turned()))
                } else {
                    self.likely.get(i)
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
    pub(super) fn is_listed(&self) -> bool {
        self.with.is_some() || self.is_turned()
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
        let empty = self.typed.is_empty();
        match key {
            "backspace" if empty && !keys.modified() => {
                self.leave_copied(window, cx);
                return true;
            }
            "left" | "right" if empty && !keys.modified() => {
                self.next_sort(key == "right");
                return true;
            }
            _ => {}
        }
        let id = match self.chosen().map(|found| &found.what) {
            Some(zephium_find::What::Copied(id)) => *id,
            _ => return false,
        };
        match key {
            "enter" if keys.secondary(cx) => self.take(cx),
            "enter" if keys.shift => self.paste(id, true, window, cx),
            // Held down to delete the words, it stops with them.
            "backspace" if keys.secondary(cx) && empty && !window.is_key_repeat() => {
                self.remove(id, cx);
            }
            "p" if keys.secondary(cx) => self.pin(cx),
            "b" if keys.secondary(cx) => self.back_there(id, window, cx),
            "o" if keys.secondary(cx) => self.follow(id, window, cx),
            // What looks like a secret goes nowhere it would be written down.
            "n" | "t" if keys.secondary(cx) && self.is_secret(id) => {}
            "n" if keys.secondary(cx) => self.words_of(id, Deed::Note, window, cx),
            "t" if keys.secondary(cx) => self.words_of(id, Deed::Task, window, cx),
            "c" if keys.secondary(cx) && empty => {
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
            if many == 0 {
                return matches!(key, "down" | "up");
            }
            let at = match (self.at, key) {
                (At::Row(at), _) => at,
                (_, "down") => many - 1,
                _ => 0,
            };
            self.at = At::Row(match key {
                "down" => (at + 1) % many,
                "up" => (at + many - 1) % many,
                _ => return false,
            });
            self.scroll_to_chosen();
            return true;
        }
        let lines = self.lie();
        let now = lines
            .iter()
            .enumerate()
            .find_map(|(line, all)| Some((line, all.iter().position(|at| *at == self.at)?)));
        let Some((line, i)) = now else {
            // Nothing was chosen yet: the first of all, or the last.
            let first = match key {
                "up" => lines.last().and_then(|all| all.first()),
                "left" | "right" | "down" => lines.first().and_then(|all| all.first()),
                _ => return false,
            };
            self.at = first.copied().unwrap_or(self.at);
            return true;
        };
        let many = lines[line].len();
        let to = match key {
            "right" => Some(&lines[line][(i + 1) % many]),
            "left" => Some(&lines[line][(i + many - 1) % many]),
            "down" | "up" => {
                let next = match key {
                    "down" => lines.get(line + 1),
                    _ => line.checked_sub(1).map(|above| &lines[above]),
                };
                // What lies right above or below it.
                next.and_then(|all| all.get((2 * i + 1) * all.len() / (2 * many)))
            }
            _ => return false,
        };
        self.at = to.copied().unwrap_or(self.at);
        true
    }

    /// What is there before anything is typed, line by line as it lies.
    fn lie(&self) -> Vec<Vec<At>> {
        let next = 0..self.next.len();
        let coming = |i: &usize| !matches!(self.next[*i], super::first::Next::Coming);
        let next = next.filter(coming).map(At::Next);
        let mut lines = Vec::with_capacity(4);
        if !self.waits.is_empty() {
            let answers = self.answers().len().max(1);
            lines.push((0..answers).map(At::Answer).collect());
            lines.extend(next.map(|next| vec![next]));
            return lines;
        }
        if self.is_first_day() {
            lines.push(vec![At::Begin(0), At::Begin(1)]);
        }
        lines.push((0..self.places.len()).map(At::Place).collect());
        let likely: Vec<_> = (0..self.likely.len()).map(At::Likely).collect();
        lines.extend(likely.chunks(super::LIKELY).map(<[At]>::to_vec));
        lines.push(next.collect());
        lines.retain(|line| !line.is_empty());
        lines
    }
}

/// Letters that do something with the words one types.
fn in_words(key: &str) -> bool {
    matches!(key, "a" | "c" | "v" | "x" | "z") || (cfg!(windows) && key == "y")
}
