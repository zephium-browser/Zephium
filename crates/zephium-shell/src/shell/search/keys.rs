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
                    if this.now.is_some() {
                        this.go(this.first_page(), cx);
                    } else {
                        this.focus_timeline(0, cx);
                    }
                    this.focus.focus(window, cx);
                    cx.stop_propagation();
                }
            });
        })
    }

    pub(super) fn go(&mut self, spot: Spot, cx: &mut Context<Self>) {
        if spot == Spot::Subject && self.query_only() {
            return;
        }
        self.pin();
        self.spine.cursor = None;
        self.cursor = Some(spot);
        self.over = None;
        if self.look.is_some() {
            self.look = Some(spot);
            self.looked = Instant::now();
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
        if self.spine.cursor.is_some() {
            match key.key.as_str() {
                "left" => self.focus_timeline(-1, cx),
                "right" => self.focus_timeline(1, cx),
                "enter" | "space" => self.visit_focused(cx),
                "down" if self.now.is_some() => self.go(self.first_page(), cx),
                "escape" | "down" => {
                    self.step_back(window, cx);
                }
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        self.pin();
        let at = self.cursor.unwrap_or_else(|| self.first_page());
        let way = match key.key.as_str() {
            "left" => Some(Way::Left),
            "right" => Some(Way::Right),
            "up" => Some(Way::Up),
            "down" => Some(Way::Down),
            _ => None,
        };
        match (way, key.key.as_str()) {
            (Some(_), _) if self.cursor.is_none() => self.go(at, cx),
            (Some(Way::Up), _)
                if !self.spine.rows.is_empty()
                    && (self.laid.map.next(at, Way::Up) == at
                        || self.laid.map.next(at, Way::Up) == Spot::Subject
                            && self.query_only()) =>
            {
                self.focus_timeline(0, cx)
            }
            (Some(way), _) => self.go(self.laid.map.next(at, way), cx),
            // With several marked, what is asked for is to compare them.
            (_, "enter") if self.marked.len() > 1 && !self.comparing => self.compare(true, cx),
            (_, "enter") => self.activate(at, true, cx),
            (_, "space") => self.peek(at, cx),
            (_, "o") => self.open_engine(cx),
            (_, "d") if self.can_deepen() => self.deepen(cx),
            (_, "k") => self.choose(at, true, None, cx),
            (_, "c") => self.mark(at, cx),
            (_, "escape") => {
                self.step_back(window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Leaves one thing at a time: the look, the comparison, the marks, and
    /// last the map.
    /// False if there is nothing to leave.
    pub fn step_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        use gpui::Focusable as _;
        if self.spine.cursor.take().is_some() {
            self.canvas.read(cx).focus_handle(cx).focus(window, cx);
        } else if self.look.take().is_some() {
        } else if self.comparing {
            self.compare(false, cx);
        } else if !self.marked.is_empty() {
            self.marked.clear();
        } else if let Some(arm) = self.laid.arms.iter().position(|a| a.open) {
            self.cursor = Some(Spot::More(arm));
            self.unfold(arm, cx);
            self.go(Spot::More(arm), cx);
        } else if self.focus.is_focused(window) {
            self.cursor = None;
            self.canvas.read(cx).focus_handle(cx).focus(window, cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// A question has no site. Enter and Space start at its first live result.
    pub(super) fn first_page(&self) -> Spot {
        if self.query_only()
            || self
                .now
                .as_ref()
                .is_some_and(|n| n.story.about.url.is_none())
        {
            for (arm, laid) in self.laid.arms.iter().enumerate() {
                for i in 0..laid.slots.len() {
                    let spot = Spot::Cell(arm, i);
                    if self.has_page(spot) {
                        return spot;
                    }
                }
            }
        }
        Spot::Subject
    }

    /// What one press does.
    pub(super) fn press(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.activate(spot, false, cx)
    }

    pub(super) fn activate(&mut self, spot: Spot, full: bool, cx: &mut Context<Self>) {
        let spot = if spot == Spot::Subject {
            self.first_page()
        } else {
            spot
        };
        match spot {
            Spot::Subject if self.wall().is_some() => {
                self.open_engine(cx);
            }
            Spot::Subject
                if self.now.as_ref().is_some_and(|n| {
                    matches!(n.state, State::Failed(_)) && n.story.about.url.is_none()
                }) =>
            {
                if let Some(now) = &self.now {
                    cx.emit(Again(now.search.clone(), zephium_search::Depth::Engine));
                }
            }
            Spot::More(arm) => self.unfold(arm, cx),
            Spot::Past(i) => self.past(i, cx),
            _ => self.choose_page(spot, false, None, full, cx),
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
        let folded = !self.laid.arms[arm].open;
        let previous = self.laid.arms[arm].slots.len();
        if let Some(now) = &mut self.now
            && !now.unfolded.remove(&topic)
        {
            now.unfolded.clear();
            now.unfolded.insert(topic);
        }
        self.lay(cx);
        if folded
            && let Some(place) = self.laid.map.arms.get(arm)
            && let Some(first) = place.cells.get(previous)
        {
            // The opened group may begin below the island.
            let area = *first;
            cx.emit(Reveal(self.world(area.expand(Point::new(16., 16.)))));
        }
        if self.cursor == Some(Spot::More(arm))
            && (folded || self.laid.map.rect(Spot::More(arm)).is_none())
        {
            self.cursor = Some(Spot::Cell(
                arm,
                previous.min(self.laid.arms[arm].slots.len().saturating_sub(1)),
            ));
        }
    }

    /// Shows more of a thing without opening it.
    pub(super) fn peek(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.look = match spot {
            Spot::Subject | Spot::Cell(..) if self.look != Some(spot) => Some(spot),
            _ => None,
        };
        if self.look.is_some() {
            // The arrow keys go on from here.
            self.cursor = Some(spot);
            self.looked = Instant::now();
        }
        cx.notify();
    }

    /// Marks a thing to be compared, or lets it go.
    pub(super) fn mark(&mut self, spot: Spot, cx: &mut Context<Self>) {
        if !self.can_compare(spot) {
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
        if self.comparing && self.marked.len() < 2 {
            self.compare(false, cx);
        }
        cx.notify();
    }

    /// Lays what is marked side by side, or folds that away.
    pub(super) fn compare(&mut self, on: bool, cx: &mut Context<Self>) {
        self.comparing = on;
        self.sheet = 0.;
        // Unless the person moved the view themselves meanwhile.
        if !on
            && let Some((was, went)) = self.aside.take()
            && self.canvas.read(cx).camera() == went
        {
            cx.emit(Return(was));
        }
        cx.notify();
    }

    /// The sheet is this high now, so what it compares moves over it.
    pub(super) fn sheet_is(&mut self, high: f32, cx: &mut Context<Self>) {
        if !self.comparing || (high - self.sheet).abs() < 1. {
            return;
        }
        self.sheet = high;
        let spots = self.spots();
        let marked = spots.filter(|s| self.spot_key(*s).is_some_and(|k| self.marked.contains(&k)));
        if let Some(rect) = marked
            .filter_map(|s| self.laid.map.rect(s))
            .reduce(|a, b| a.union(b))
        {
            cx.emit(Clear {
                rect: self.world(rect.expand(Point::new(12., 12.))),
                below: high,
            });
        }
    }

    /// The view was moved from `was` to `to` for the sheet.
    pub fn moved_aside(&mut self, was: Camera, to: Camera) {
        let first = self.aside.map_or(was, |(first, _)| first);
        self.aside = Some((first, to));
    }

    pub(super) fn choose(
        &mut self,
        spot: Spot,
        keep: bool,
        drop_at: Option<Point>,
        cx: &mut Context<Self>,
    ) {
        self.choose_page(spot, keep, drop_at, false, cx)
    }
    fn choose_page(
        &mut self,
        spot: Spot,
        keep: bool,
        drop_at: Option<Point>,
        full: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(now) = &self.now else { return };
        if let Spot::Cell(arm, i) = spot
            && let Some(asks) = self.entry(arm, i).and_then(|e| e.asks.clone())
        {
            // A name without a page of its own is searched for next.
            if !keep {
                let mode = match now.search.mode {
                    Mode::Companies => Mode::People,
                    mode => mode,
                };
                let query = asks.into();
                cx.emit(Again(Search { query, mode }, zephium_search::Depth::Engine));
            }
            return;
        }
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
                full,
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
            let spot = self.spots().find(|s| self.spot_key(*s) == Some(key));
            if let Some(spot) = spot {
                self.choose(spot, true, None, cx);
            }
        }
        self.compare(false, cx);
    }
}
