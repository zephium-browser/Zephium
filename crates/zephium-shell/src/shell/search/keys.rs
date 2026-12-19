//! What the person does on the map, with the keyboard or the pointer: open,
//! look, keep, mark, unfold and step back.

use super::*;
use gpui::{KeyDownEvent, Window};
use zephium_canvas::model::search::Way;

impl SearchLayer {
    /// F6 goes from the canvas to the map.
    pub(super) fn listen(cx: &mut Context<Self>) -> Subscription {
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key != "f6"
                || event.keystroke.modifiers != gpui::Modifiers::default()
            {
                return;
            }
            let _ = weak.update(cx, |this, cx| {
                use gpui::Focusable as _;
                let canvas = this.canvas.read(cx);
                let free = canvas.entered().is_none();
                if this.is_shown() && free && canvas.focus_handle(cx).is_focused(window) {
                    this.go(Spot::Subject, cx);
                    this.focus.focus(window, cx);
                    cx.stop_propagation();
                }
            });
        })
    }

    pub(super) fn go(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.cursor = Some(spot);
        self.over = None;
        if self.look.is_some() {
            self.look = Some(spot);
        }
        if let Some(rect) = self.laid.map.rect(spot) {
            cx.emit(Reveal(self.world(rect.expand(Point::new(16., 16.)))));
        }
        cx.notify();
    }

    pub(super) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if key.modifiers.platform || key.modifiers.control || key.modifiers.alt {
            return;
        }
        let at = self.cursor.unwrap_or(Spot::Subject);
        let way = match key.key.as_str() {
            "left" => Some(Way::Left),
            "right" => Some(Way::Right),
            "up" => Some(Way::Up),
            "down" => Some(Way::Down),
            _ => None,
        };
        match (way, key.key.as_str()) {
            (Some(_), _) if self.cursor.is_none() => self.go(at, cx),
            (Some(way), _) => self.go(self.laid.map.next(at, way), cx),
            // With several marked, what is asked for is to compare them.
            (_, "enter") if self.marked.len() > 1 && !self.comparing => {
                self.comparing = true;
                cx.notify();
            }
            (_, "enter") => self.press(at, cx),
            (_, "space") => self.peek(at, cx),
            (_, "k") => self.choose(at, true, None, cx),
            (_, "c") => self.mark(at, cx),
            (_, "escape") => self.step_back(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Leaves one thing at a time: the look, the comparison, the marks, and
    /// last the map.
    fn step_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::Focusable as _;
        if self.look.take().is_some() {
        } else if self.comparing {
            self.comparing = false;
        } else if !self.marked.is_empty() {
            self.marked.clear();
        } else {
            self.cursor = None;
            self.canvas.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// What one press does.
    pub(super) fn press(&mut self, spot: Spot, cx: &mut Context<Self>) {
        match spot {
            Spot::More(arm) => self.unfold(arm, cx),
            Spot::Past(i) => self.past(i, cx),
            _ => self.choose(spot, false, None, cx),
        }
    }

    fn past(&mut self, i: usize, cx: &mut Context<Self>) {
        let shown = self.past_shown();
        let more = self.trail.len() > shown + 1;
        if more && i == shown {
            self.listed = !self.listed;
            self.lay(cx);
            let past = self.laid.map.past.iter().map(|p| p.0);
            if let Some(all) = past.reduce(|a, b| a.union(b)) {
                cx.emit(Reveal(self.world(all.expand(Point::new(16., 16.)))));
            }
        } else {
            // The card that lists the others is not a search itself.
            self.reopen(if more && i > shown { i - 1 } else { i }, cx);
        }
    }

    fn unfold(&mut self, arm: usize, cx: &mut Context<Self>) {
        let Some(topic) = self.laid.arms.get(arm).map(|a| a.topic) else {
            return;
        };
        if let Some(now) = &mut self.now
            && !now.unfolded.remove(&topic)
        {
            now.unfolded.insert(topic);
        }
        self.lay(cx);
        if self.cursor == Some(Spot::More(arm)) && self.laid.map.rect(Spot::More(arm)).is_none() {
            self.cursor = Some(Spot::Cell(arm, 0));
        }
    }

    /// Shows more of a thing without opening it.
    pub(super) fn peek(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.look = match spot {
            Spot::Subject | Spot::Cell(..) if self.look != Some(spot) => Some(spot),
            _ => None,
        };
        cx.notify();
    }

    /// Marks a thing to be compared, or lets it go.
    pub(super) fn mark(&mut self, spot: Spot, cx: &mut Context<Self>) {
        if !matches!(spot, Spot::Cell(..)) {
            return;
        }
        let Some(key) = self.spot_key(spot) else {
            return;
        };
        if let Some(i) = self.marked.iter().position(|k| *k == key) {
            self.marked.remove(i);
        } else if self.marked.len() < MARKED {
            self.marked.push(key);
        }
        self.comparing &= self.marked.len() > 1;
        cx.notify();
    }

    pub(super) fn choose(
        &mut self,
        spot: Spot,
        keep: bool,
        drop_at: Option<Point>,
        cx: &mut Context<Self>,
    ) {
        let Some(now) = &self.now else { return };
        let about = &now.story.about;
        let chosen = match spot {
            Spot::Subject => about
                .url
                .as_ref()
                .map(|u| (self.subject_key(), u, about.name.clone(), None)),
            Spot::Part(i) => self
                .parts()
                .nth(i)
                .map(|p| (key(p.url.as_str()), &p.url, p.name.clone(), None)),
            Spot::Cell(arm, i) => self.entry(arm, i).and_then(|e| {
                let plate = self.laid.arms[arm].topic == Topic::Pictures;
                let picture = (keep && plate).then(|| e.id.clone());
                Some((key(&e.id), e.url.as_ref()?, e.title.clone(), picture))
            }),
            Spot::More(_) | Spot::Past(_) => None,
        };
        if let Some((key, url, title, picture)) = chosen {
            let chosen = Chosen {
                key,
                url: url.to_string(),
                title: title.into(),
                picture,
                keep,
                drop_at,
            };
            self.look = None;
            cx.emit(chosen);
        }
    }

    /// Keeps everything that is marked.
    pub(super) fn keep_marked(&mut self, cx: &mut Context<Self>) {
        for key in std::mem::take(&mut self.marked) {
            let spot = self
                .spots()
                .into_iter()
                .find(|s| self.spot_key(*s) == Some(key));
            if let Some(spot) = spot {
                self.choose(spot, true, None, cx);
            }
        }
        self.comparing = false;
        cx.notify();
    }
}
