//! What the person does with the searches, with the keyboard or the pointer:
//! open, keep, unfold, and step back.

use super::place::{Below, Beside};
use super::*;
use gpui::{KeyDownEvent, Window};
use url::Url;
use zephium_canvas::model::search::{next, Way};

/// What one thing leads to: what stands for it on its card, its page, the
/// title of that, and the result whose picture it is.
type Thing<'a> = (u64, &'a Url, SharedString, Option<&'a str>);

impl SearchLayer {
    /// F6 goes from the canvas to the searches.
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
                if this.is_shown()
                    && free
                    && canvas.focus_handle(cx).is_focused(window)
                    && let Some(first) = this.first()
                {
                    this.go(first, cx);
                    this.focus.focus(window, cx);
                    cx.stop_propagation();
                }
            });
        })
    }

    /// Where the keyboard begins: the first page, or whatever is there.
    fn first(&self) -> Option<Spot> {
        let spots = || self.laid.spots.iter().map(|(spot, ..)| *spot);
        spots()
            .find(|s| matches!(s, Spot::Page(0) | Spot::Shot(0)))
            .or_else(|| spots().find(|s| matches!(s, Spot::Half(0) | Spot::Step(0))))
            .or_else(|| spots().find(|s| matches!(s, Spot::Foot(0))))
            .or_else(|| spots().next_back())
    }

    pub(super) fn go(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.cursor = Some(spot);
        self.over = None;
        if let Some(rect) = self.rect(spot) {
            cx.emit(Reveal(Some(self.world(rect.expand(Point::new(16., 16.))))));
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
        if self.is_alone() {
            cx.stop_propagation();
            return self.key_alone(key.key.as_str(), cx);
        }
        if self.wall_key(key.key.as_str(), key.modifiers.shift, cx) {
            return cx.stop_propagation();
        }
        let Some(at) = self.cursor.or_else(|| self.first()) else {
            return;
        };
        let way = match key.key.as_str() {
            "left" => Some(Way::Left),
            "right" => Some(Way::Right),
            "up" => Some(Way::Up),
            "down" => Some(Way::Down),
            _ => None,
        };
        match (way, key.key.as_str()) {
            (Some(_), _) if self.cursor.is_none() => self.go(at, cx),
            (Some(way), _) => {
                let spots: Vec<_> = self.laid.spots.iter().map(|(s, _, r)| (*s, *r)).collect();
                self.go(next(&spots, at, way), cx);
            }
            (_, "enter") if !matches!(at, Spot::Foot(_)) && self.open_picked(cx) => {}
            (_, "enter") if key.modifiers.shift => self.choose(at, Wish::Whole, cx),
            (_, "enter") => self.press(at, cx),
            (_, "space") if self.cursor.is_some() => self.pick(at, cx),
            (_, "k") => self.choose(at, Wish::Keep, cx),
            (_, "c") => self.compare_at(at, cx),
            (_, "n") => self.note(cx),
            (_, "b") if self.bookmark(cx) => {}
            (_, "escape") if self.pick_none(cx) => {}
            (_, "escape") if self.back_to_both(cx) => {}
            (_, "escape") if self.leave_steps(cx) => {}
            (_, "escape") => {
                self.step_back(window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Any other key does nothing while one step has all the room.
    fn key_alone(&mut self, key: &str, cx: &mut Context<Self>) {
        match key {
            "space" | "enter" | "right" | "down" | "pagedown" => self.turn(true, cx),
            "left" | "up" | "pageup" | "backspace" => self.turn(false, cx),
            "escape" => {
                self.end_alone(cx);
            }
            _ => {}
        }
    }

    /// Leaves the searches for the canvas they lie on.
    /// False if there is nothing to leave.
    pub fn step_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        use gpui::Focusable as _;
        if !self.focus.is_focused(window) {
            return false;
        }
        self.cursor = None;
        self.canvas.read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
        true
    }

    pub(in crate::shell) fn spoken_pages(&self) -> Vec<u64> {
        let Some((_, layout)) = &self.laid.open else {
            return vec![];
        };
        let count = layout.pages.len();
        self.sheet().map_or_else(Vec::new, |sheet| {
            let shown = self.spoken_order(count).into_iter();
            shown.map(|i| key(&sheet.pages[i].id)).collect()
        })
    }

    /// The same pages by name and site, in the same order.
    pub(in crate::shell) fn spoken_names(&self) -> Vec<(String, String)> {
        let Some((_, layout)) = &self.laid.open else {
            return vec![];
        };
        let Some(sheet) = self.sheet() else {
            return vec![];
        };
        let shown = self.spoken_order(layout.pages.len()).into_iter();
        shown
            .map(|i| {
                let p = &sheet.pages[i];
                let site = p.url.host_str().unwrap_or_default();
                (
                    p.title.to_string(),
                    site.trim_start_matches("www.").to_owned(),
                )
            })
            .collect()
    }

    /// The results one can ask for by their number. In a form not all of them
    /// stand there.
    fn spoken_order(&self, count: usize) -> Vec<usize> {
        match &self.laid.form {
            Some(_) => self.shown_pages(),
            None => (0..count).collect(),
        }
    }

    pub(in crate::shell) fn spoken_result(
        &mut self,
        number: usize,
        before: &[u64],
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(i) = number.checked_sub(1) else {
            return false;
        };
        let Some(&expected) = before.get(i) else {
            return false;
        };
        let count = self.laid.open.as_ref().map_or(0, |(_, s)| s.pages.len());
        let Some(i) = self.spoken_order(count).get(i).copied() else {
            return false;
        };
        if !self.is_shown()
            || self
                .thing(Spot::Page(i))
                .is_none_or(|(id, ..)| id != expected)
        {
            return false;
        }
        self.press(Spot::Page(i), cx);
        true
    }

    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn go_to_page(&mut self, page: usize, cx: &mut Context<Self>) {
        self.go(Spot::Page(page), cx);
    }

    /// What one press does.
    pub(super) fn press(&mut self, spot: Spot, cx: &mut Context<Self>) {
        match spot {
            Spot::Name => self.fold(cx),
            Spot::Grow(i) => {
                let formed = self.laid.form.as_ref();
                let branch = formed.and_then(|formed| formed.form.branches.get(i));
                if let Some(of) = branch.and_then(|branch| branch.grows) {
                    self.grow(of, cx);
                }
            }
            Spot::Piece(i) => self.press_piece(i, cx),
            Spot::Past(i) if i == self.trail.len() => {
                self.earlier = !self.earlier;
                self.lay(cx);
            }
            Spot::Past(i) => self.reopen(i, cx),
            Spot::Foot(i) => self.press_foot(i, cx),
            Spot::Rest => {
                if let Some(now) = &mut self.now {
                    now.ways = !now.ways;
                    self.lay(cx);
                }
            }
            Spot::Half(i) => self.look_at(i, cx),
            Spot::Steps => self.ask_steps(cx),
            Spot::Step(i) => self.look_alone(Some(i), cx),
            Spot::Kind(i) => self.choose_kind(i, cx),
            // The film has all the room it can have.
            Spot::Film => self.choose(spot, Wish::Whole, cx),
            // There is no place for a page beside two answers.
            Spot::Held(..) => self.choose(spot, Wish::Whole, cx),
            Spot::Missing => {
                if let Some(now) = &self.now {
                    cx.emit(Complete(format!("{} ", now.row.search.query).into()));
                }
            }
            Spot::Day(day) => {
                if self.has_course(day)
                    && let Some(now) = &mut self.now
                {
                    now.day = day;
                    self.lay(cx);
                }
            }
            Spot::Side(g, i) if self.laid.sides.get(g).is_some_and(|s| s.0 == Beside::Asks) => {
                let asked = self.sheet().and_then(|s| s.asks.get(i)).cloned();
                if let Some(query) = asked {
                    let next = Search {
                        query: query.into(),
                        mode: Mode::Everything,
                    };
                    cx.emit(Again(next, zephium_search::Depth::Engine));
                }
            }
            // What has no page here is looked for by its name.
            Spot::Page(_) | Spot::Mark(_) | Spot::Side(..) | Spot::Cast(_) | Spot::Turn(_)
                if self.ask_of(spot).is_some() =>
            {
                if let Some(query) = self.ask_of(spot) {
                    let next = Search {
                        query: query.into(),
                        mode: Mode::Everything,
                    };
                    cx.emit(Again(next, zephium_search::Depth::Engine));
                }
            }
            // Large among all the others, with the way to its page there.
            Spot::Shot(i) if self.may_grow(zephium_search::form::Grow::Images) => {
                self.show_large(i, cx)
            }
            // A picture whose page is not known leads to the engine's own.
            Spot::Shot(_) if !self.has_page(spot) => {
                if let Some(page) = self.engine_pictures() {
                    self.open_engine(page, Wish::Open, cx);
                }
            }
            _ => self.choose(spot, Wish::Open, cx),
        }
    }

    /// Holds the open search against the folded one at `spot`, or against
    /// whatever the person looks for next.
    pub(super) fn compare_at(&mut self, spot: Spot, cx: &mut Context<Self>) {
        let folded = match spot {
            Spot::Past(i) => self.trail.get(i).and_then(Row::card),
            _ => None,
        };
        match folded {
            Some(card) => self.compare(card, cx),
            None if self.both().is_some() || self.stand_beside(cx) => {}
            None => {
                if let Some(card) = self.card().filter(|_| self.can_compare()) {
                    cx.emit(Compare(card));
                }
            }
        }
    }

    fn engine_pictures(&self) -> Option<Url> {
        let subject = self.subject()?;
        let mut request = subject.request().clone();
        request.parts = vec![zephium_search::Kind::Image];
        request.engine_page(subject.engine()?)
    }

    /// A page of the engine lies with the search it is opened from, as every
    /// other page does, and is there only once.
    pub(super) fn open_engine(&self, page: Url, wish: Wish, cx: &mut Context<Self>) {
        let Some(now) = &self.now else { return };
        cx.emit(Chosen {
            key: super::key(page.as_str()),
            url: page.into(),
            title: now.row.search.query.clone(),
            picture: None,
            wish,
            of: None,
        });
    }

    fn press_foot(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(now) = &mut self.now else { return };
        match self.laid.below.get(i) {
            Some(Below::More(_)) => {
                now.more = true;
                self.lay(cx);
            }
            Some(Below::Fewer) => {
                now.more = false;
                self.lay(cx);
            }
            Some(Below::Rest) => {
                now.ways = !now.ways;
                self.lay(cx);
            }
            Some(Below::Again) => {
                cx.emit(Again(now.row.search.clone(), zephium_search::Depth::Engine));
            }
            Some(Below::Deeper) => {
                cx.emit(Again(now.row.search.clone(), zephium_search::Depth::Deeper));
            }
            Some(Below::Agent) => {
                let words = now.row.search.query.clone();
                if let Some(card) = self.card() {
                    cx.emit(Handed(card, words));
                }
            }
            Some(Below::Compare) => {
                if !self.stand_beside(cx)
                    && let Some(card) = self.card()
                {
                    cx.emit(Compare(card));
                }
            }
            Some(Below::Apart) => self.take_apart(cx),
            Some(Below::Note) => self.note(cx),
            Some(Below::Together(_)) => {
                self.open_picked(cx);
            }
            Some(Below::Bookmark) => {
                self.bookmark(cx);
            }
            Some(Below::Leave) => {
                self.pick_none(cx);
            }
            Some(Below::One) => self.look_alone(None, cx),
            Some(Below::Pages(_)) => {
                self.leave_steps(cx);
            }
            Some(Below::Page) => {
                let page = self.steps_page();
                if let Some((url, title)) = page.map(|(url, title)| (url.clone(), title)) {
                    cx.emit(Chosen {
                        key: super::key(url.as_str()),
                        url: url.into(),
                        title,
                        picture: None,
                        wish: Wish::Whole,
                        of: None,
                    });
                }
            }
            Some(Below::Engine) => {
                if let Some(page) = self.engine_page() {
                    self.open_engine(page, Wish::Whole, cx);
                }
            }
            None => {}
        }
    }

    /// The words that find what is told of without a page.
    fn ask_of(&self, spot: Spot) -> Option<String> {
        let sheet = self.sheet()?;
        match spot {
            Spot::Page(i) => sheet.pages.get(i)?.ask.clone(),
            Spot::Mark(i) => sheet.figures.get(i)?.ask.clone(),
            Spot::Cast(i) => sheet.people.get(i).cloned(),
            Spot::Turn(i) => {
                let formed = self.laid.form.as_ref()?;
                formed.form.turns.get(i).map(|(_, words)| words.clone())
            }
            Spot::Side(g, i) => match self.laid.sides.get(g)?.0 {
                kind @ (Beside::Wares | Beside::Near) => kind.pages(sheet)?.get(i)?.ask.clone(),
                _ => None,
            },
            _ => None,
        }
    }

    /// The page behind something, if it has one.
    pub(super) fn thing(&self, spot: Spot) -> Option<Thing<'_>> {
        if let Spot::Held(row, i) = spot {
            let (_, url, name) = self.held_page(row, i)?;
            return Some((key(url.as_str()), url, name, None));
        }
        if self.has_steps() {
            let (url, name) = self.steps_film().filter(|_| spot == Spot::Film)?;
            return Some((key(url.as_str()), url, name, None));
        }
        let sheet = self.sheet()?;
        Some(match spot {
            Spot::Page(i) => {
                let page = sheet.pages.get(i).filter(|page| page.ask.is_none())?;
                (key(&page.id), &page.url, page.title.clone().into(), None)
            }
            Spot::Meet(i) => {
                let (url, _) = sheet.meets.get(i)?.recap.as_ref()?;
                (key(url.as_str()), url, sheet.name.clone().into(), None)
            }
            Spot::Mark(i) => {
                let figure = sheet.figures.get(i)?;
                let url = figure.of.as_ref()?;
                // It is the same page as its card.
                let page = sheet.pages.iter().find(|page| page.url == *url);
                let id = page.map_or(url.as_str(), |page| &page.id);
                (key(id), url, figure.note.clone().into(), None)
            }
            Spot::Jump(i) => {
                let jump = sheet.jumps.get(i)?;
                (key(&jump.id), &jump.url, jump.name.clone().into(), None)
            }
            Spot::Shot(i) => {
                let shot = sheet.shots.get(*self.laid.band.get(i)?)?;
                let (url, title) = shot.page.as_ref()?;
                (key(&shot.id), url, title.clone().into(), Some(&shot.id))
            }
            Spot::Side(g, i) => match self.laid.sides.get(g)?.0 {
                kind @ (Beside::Voices | Beside::About) => {
                    let voice = kind.pages(sheet)?.get(i)?;
                    (key(&voice.id), &voice.url, voice.title.clone().into(), None)
                }
                Beside::Added(_) => {
                    let page = &sheet.brought.get(i)?.page;
                    (key(&page.id), &page.url, page.title.clone().into(), None)
                }
                Beside::Clips => {
                    let clip = sheet.clips.get(i)?;
                    (key(&clip.id), &clip.url, clip.title.clone().into(), None)
                }
                Beside::Offers => {
                    let offer = sheet.offers.get(i)?;
                    (key(&offer.id), &offer.url, offer.shop.clone().into(), None)
                }
                Beside::Wares | Beside::Asks | Beside::Near => return None,
            },
            Spot::Own => {
                let (key, url, name) = self.own_thing(sheet)?;
                (key, url, name, None)
            }
            Spot::Piece(i) => {
                let piece = self.piece(i)?;
                let own = piece.clip.is_none().then_some(piece.id.as_str());
                let url = piece.url.as_ref()?;
                (key(&piece.id), url, piece.title.clone().into(), own)
            }
            Spot::Name
            | Spot::Foot(_)
            | Spot::Past(_)
            | Spot::Day(_)
            | Spot::Rest
            | Spot::Half(_)
            | Spot::Held(..)
            | Spot::Steps
            | Spot::Step(_)
            | Spot::Kind(_)
            | Spot::Film
            | Spot::Grow(_)
            | Spot::Cast(_)
            | Spot::Turn(_)
            | Spot::Missing => return None,
        })
    }

    pub(super) fn choose(&mut self, spot: Spot, wish: Wish, cx: &mut Context<Self>) {
        let Some((key, url, title, picture)) = self.thing(spot) else {
            return;
        };
        // Only a picture that is kept becomes a picture.
        let kept = matches!(wish, Wish::Keep | Wish::Lay(_));
        let chosen = Chosen {
            key,
            url: url.to_string(),
            title,
            picture: picture.filter(|_| kept).map(str::to_owned),
            wish,
            of: match spot {
                Spot::Held(row, i) => self.held_page(row, i).map(|(card, ..)| card),
                _ => None,
            },
        };
        cx.emit(chosen);
    }
}
