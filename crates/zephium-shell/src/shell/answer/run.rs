//! A run at work, as the rest of the window knows it.

use super::*;
use crate::shell::rest::{Asked, Stand, LEAST};

/// Where a run stands, as the field says it.
#[derive(Clone)]
pub enum Now {
    /// Accepted; nothing done yet.
    Starting,
    /// Working: what it does right now, in words.
    Working(SharedString),
    NeedsPage(CardId),
    /// It asked them something and waits until they say it.
    Asks(SharedString),
    /// Asked to stop; the host has not said it has.
    Stopping,
    /// Stopped by the person: what it finished and kept. It can go on from
    /// there.
    Stopped(SharedString),
    /// It could not go on: what happened, and what can be done.
    Failed {
        what: SharedString,
        remedies: Vec<Remedy>,
    },
    /// No model is chosen yet. Calm: nothing went wrong.
    NotSetUp,
    /// Finished: what it made.
    Done(SharedString),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Remedy {
    TryAgain,
    /// Go on from what the run has read and kept.
    Continue,
    /// Open the page it needs, to sign in or look.
    Open(CardId, SharedString),
    /// Change what it uses to answer.
    SetUp,
}

#[derive(Clone)]
pub struct RunView {
    pub id: u64,
    pub asked: SharedString,
    pub now: Now,
    /// The pages it reads right now, newest first.
    pub pages: Vec<String>,
}

/// What the person told a run, for the host.
#[derive(Clone, Debug)]
pub enum RunIntent {
    /// Words typed while it works: a correction or something to add.
    Say {
        run: u64,
        text: String,
    },
    Stop(u64),
    Cancel(u64),
    Continue(u64),
    TryAgain(u64),
    Open(CardId),
    /// Opens what the finished run made.
    Result,
    SetUp,
    Dismiss(u64),
}

pub struct Running {
    pub(in crate::shell) view: RunView,
    pub(in crate::shell) say: Entity<InputState>,
    /// The words last sent, shown until the run takes them in.
    pub(in crate::shell) said: Option<SharedString>,
}

impl EventEmitter<RunIntent> for Shell {}
impl EventEmitter<AnswerIntent> for Shell {}

// Reserve the widest sheet. Parts may grow downwards as controls change or
// the reader unfolds the way there.
/// So much of what is left over stands above, and over what is long.
const ABOVE: f32 = 0.4;
const OPEN: f32 = 40.;
/// How far down an answer reaches at least, for what lies beside it.
const BESIDE: f32 = 900.;
/// An answer stands no smaller than this, or it could not be read.
pub(in crate::shell) const READS: f32 = 0.68;

fn clear_place(mut at: Point, mut taken: Vec<Rect>) -> Point {
    taken.retain(|r| r.end().y > at.y && r.end().x > at.x);
    taken.sort_unstable_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
    for r in taken {
        if r.origin.x >= at.x + sheet::WIDTH {
            break;
        }
        if r.end().x > at.x {
            at.x = r.end().x + 120.;
        }
    }
    at
}

impl Shell {
    pub(in crate::shell) fn answer_room(&self, cx: &gpui::App) -> Option<Rect> {
        let mut r = self.answer_layer.read(cx).paper()?;
        r.size.x = r.size.x.max(sheet::WIDTH);
        Some(r)
    }

    pub(in crate::shell) fn answer_place(&self, card: CardId, at: Point, cx: &gpui::App) -> Point {
        let search = self.search.read(cx);
        let mut taken = search.taken();
        taken.extend(search.bounds());
        // The sheet says what a run searched for, and the pages the run opens
        // come to lie beside it. Neither may push it away.
        let runs = self.run_cards();
        let of_run = |c: &crate::model::Card| match runs.get(&c.id) {
            Some(card) => matches!(card.kind, zephium_host::product::CardKind::Search(_)),
            None => self.is_run_card(c),
        };
        taken.extend(
            self.cards()
                .iter()
                .filter(|c| c.id != card && self.store.subject(c.id).is_none() && !of_run(c))
                .map(|c| c.bounds.rect()),
        );
        let free = clear_place(at, taken.clone());
        if free == at {
            return at;
        }
        // Something of the person's is in the way, so the pages count too.
        let pages = self.cards().iter().filter(|c| self.is_run_card(c));
        taken.extend(
            pages
                .filter(|c| matches!(c.kind, crate::model::CardKind::Page(_)))
                .map(|c| c.bounds.rect()),
        );
        clear_place(at, taken)
    }

    /// Where what comes of asking on is to stand: to the right of the answer,
    /// past whatever lies there.
    pub(in crate::shell) fn next_turn(&self, cx: &gpui::App) -> Option<Point> {
        let from = self.answer_bounds(cx)?;
        let at = Point::new(from.end().x + TURN, from.origin.y);
        let search = self.search.read(cx);
        let mut taken = search.taken();
        taken.extend(search.bounds());
        let laid = self.cards().iter().filter(|c| self.laid(c));
        taken.extend(laid.map(|c| c.bounds.rect()));
        // Only what lies beside it is in the way.
        taken.retain(|r| r.origin.y < at.y + from.size.y.max(BESIDE));
        Some(clear_place(at, taken))
    }

    pub(crate) fn keep_answer_clear(&mut self, cx: &mut Context<Self>) {
        let layer = self.answer_layer.read(cx);
        let Some((card, at)) = layer.place() else {
            return;
        };
        let at = layer.question.as_ref().map_or(at, |q| q.at);
        let free = self.answer_place(card, at, cx);
        if free != at {
            self.answer_layer.update(cx, |l, cx| l.stand_at(free, cx));
        }
    }

    /// What draws answers and the runs that make them.
    pub fn answers(&self) -> Entity<AnswerLayer> {
        self.answer_layer.clone()
    }

    /// The run working in this workspace, or none.
    pub fn set_run(&mut self, run: Option<RunView>, window: &mut Window, cx: &mut Context<Self>) {
        if run
            .as_ref()
            .is_some_and(|r| matches!(r.now, Now::NeedsPage(_)))
        {
            self.stop_live(cx)
        }
        self.hear_run(run.as_ref(), cx);
        self.running = match (self.running.take(), run) {
            (_, None) => {
                self.island.open = false;
                None
            }
            (Some(mut r), Some(mut v)) if r.view.id == v.id => {
                // A run asked to stop says so until the host says it has.
                if matches!(r.view.now, Now::Stopping)
                    && matches!(v.now, Now::Starting | Now::Working(_) | Now::NeedsPage(_))
                {
                    v.now = Now::Stopping;
                }
                if matches!(v.now, Now::Working(_)) && !matches!(r.view.now, Now::Working(_)) {
                    r.said = None;
                }
                r.view = v;
                Some(r)
            }
            (_, Some(v)) => {
                // The view goes along with a new run from its start.
                if !self.connected.agent.aside {
                    self.lead_view(cx);
                }
                let say = cx.new(|cx| {
                    InputState::new(window, cx).placeholder("Tell it what should change")
                });
                Some(Running {
                    view: v,
                    say,
                    said: None,
                })
            }
        };
        // What is said in the chat is nothing the canvas hears of.
        if !self.connected.agent.aside {
            let now = self.running.as_ref();
            let now = now.map(|r| (r.view.id, r.view.now.clone()));
            self.answer_layer.update(cx, |l, cx| l.set_now(now, cx));
        }
        cx.notify();
    }

    /// Shows the answer of this workspace, or none. It keeps the place it
    /// was first given: its own card's, or beside every card.
    pub fn show_answer(&mut self, view: Option<AnswerView>, cx: &mut Context<Self>) {
        let rects: HashMap<CardId, Rect> = self
            .cards()
            .iter()
            .filter(|c| self.laid(c))
            .map(|c| (c.id, c.bounds.rect()))
            .collect();
        let held = self.answer_layer.read(cx).place();
        self.island.result = view.as_ref().map(AnswerView::name);
        let doc = view.map(|v| {
            // It stands at the end of the way that leads to it.
            let at = self.answer_layer.read(cx).at_its_end(&v);
            let at = at.unwrap_or_else(|| {
                let at = held
                    .filter(|(id, _)| *id == v.card)
                    .map(|(_, at)| at)
                    .or_else(|| rects.get(&v.card).map(|r| r.origin))
                    .or_else(|| {
                        let b = self.run_cards().get(&v.card)?.bounds;
                        Some(Point::new(b.x as f32, b.y as f32))
                    })
                    .unwrap_or_else(|| self.free_spot());
                self.answer_place(v.card, at, cx)
            });
            (v, at)
        });
        self.answer_layer.update(cx, |l, cx| {
            l.set_cards(rects, cx);
            l.set_answer(doc, cx);
        });
        self.settle_dock(self.store.state.canvas.cards.is_empty(), cx);
    }

    /// What an empty canvas offers goes as soon as anything stands on it, a
    /// run that has no page yet too.
    pub(crate) fn settle_dock(&mut self, empty: bool, cx: &gpui::App) {
        let empty = empty
            && self.place == crate::shell::Place::Canvas
            && !self.has_answers()
            && self.answer_layer.read(cx).whole().is_none();
        self.dock.set(if empty { 0. } else { 1. }, self.reduce());
    }

    /// Every card's place on the canvas.
    pub fn card_rects(&self) -> Vec<Rect> {
        self.cards().iter().map(|c| c.bounds.rect()).collect()
    }

    /// Brings the answer before the person at its full size, or as near to
    /// it as its width allows. A small one stands a little over the middle.
    pub fn face_answer(&mut self, cx: &mut Context<Self>) {
        self.come_to(Asked::Answer, None, cx);
    }

    /// The view at a question. It stands close while there is nothing but the
    /// question, and goes back once for all the room its pages will need. So
    /// it can stay as it is from there until there is an answer.
    pub(in crate::shell) fn face_question(&mut self, at: Point, cx: &mut Context<Self>) {
        const LEAST: f32 = 0.8;
        /// So much nearer a question alone is.
        const NEAR: f32 = 1.2;
        let layer = self.answer_layer.read(cx);
        let area = self.area();
        let to = match layer.asked_alone() {
            Some(asked) => {
                // As near as all of it can be seen.
                let most = area.free.size.x / (asked.size.x + 2. * OPEN);
                let near = NEAR.min(most).max(LEAST);
                let room = area.free.size.scaled(1. / near);
                let over = Point::new(
                    ((room.x - asked.size.x) / 2.).max(0.),
                    (room.y * ABOVE).max(0.),
                );
                let off = (area.view.center() - area.free.origin).scaled(1. / near);
                Camera::new(asked.origin - over + off, near)
            }
            None => {
                let ahead = AnswerLayer::way_ahead(at);
                let stand = Stand {
                    whole: (layer.way()).map_or(ahead, |way| crate::model::union(ahead, way)),
                    least: LEAST,
                    ends: false,
                };
                stand.view(area, |left| (left * ABOVE).min(OPEN))
            }
        };
        self.followed = None;
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        cx.notify();
    }

    /// What it began is taken back, and the question stands there again. The
    /// view goes back to it, unless they have moved it.
    pub(in crate::shell) fn take_back_answer(&mut self, cx: &mut Context<Self>) {
        self.show_answer(None, cx);
        let asked = self.answer_layer.read(cx).question.as_ref().map(|q| q.at);
        if let Some(at) = asked
            && self.place == crate::shell::Place::Canvas
            && !self.canvas.read(cx).touched()
        {
            self.face_question(at, cx);
        }
    }

    /// The view at an answer: with the pages it is from where both can be
    /// read, and else with the lines that lead to it from there.
    pub(in crate::shell) fn view_of_answer(&self, answer: Rect, cx: &gpui::App) -> Camera {
        // A longer one still grows, so it begins near the top at once.
        const MOST: f32 = 72.;
        let (area, layer) = (self.area(), self.answer_layer.read(cx));
        let seen = area.free.size.x / READS;
        let whole = match layer.before_it() {
            Some(before) => {
                let both = crate::model::union(before, answer);
                let lines = stands::way::ON / 2.;
                match both.size.x <= seen {
                    true => both,
                    // All of it alone, or from the lines that lead to it as
                    // far as one can read.
                    false if answer.size.x <= seen => answer,
                    false => Rect::new(
                        answer.origin.x - lines,
                        answer.origin.y,
                        layer.whole_in(seen - lines) + lines,
                        answer.size.y,
                    ),
                }
            }
            None => Rect {
                size: Point::new(layer.whole_in(seen), answer.size.y),
                ..answer
            },
        };
        let stand = Stand {
            whole,
            // A little smaller where all of it fits then, once its height is
            // known and no guess.
            least: match layer.is_measured() {
                true if layer.is_spread() => (READS * whole.size.x / area.free.size.x).min(LEAST),
                true => LEAST,
                false => 1.,
            },
            // What they said to it stands at its end.
            ends: layer.has_reply(),
        };
        stand.view(area, |left| match whole.size.x {
            wide if wide <= sheet::FACT => left * ABOVE,
            wide if wide >= area.free.size.x => OPEN,
            // Beside each other they are as high as they will be.
            _ if layer.is_measured() && layer.is_spread() => (left * ABOVE).min(2. * MOST),
            _ => (left * ABOVE).min(MOST),
        })
    }

    /// Whether the answer has all it comes to and nothing in it moves, or
    /// waits as it is for what they said to it.
    pub(in crate::shell) fn is_answer_whole(&self, cx: &gpui::App) -> bool {
        let layer = self.answer_layer.read(cx);
        !layer.busy() && (!self.connected.agent.live || layer.has_reply())
    }

    /// Whether what the answer comes to can be read where the person is.
    pub(in crate::shell) fn answer_in_sight(&self, cx: &gpui::App) -> bool {
        let Some(answer) = self.answer_bounds(cx) else {
            return false;
        };
        let now = self.canvas.read(cx).camera();
        let high = answer.size.y.min(200.);
        let wide = self.answer_layer.read(cx).first_wide();
        let says = Rect::new(answer.origin.x, answer.origin.y, wide, high);
        self.place == crate::shell::Place::Canvas
            && now.zoom() >= 0.5
            && crate::shell::camera::shows(now, says, self.area())
    }

    /// The answer's extent on the canvas.
    pub fn answer_bounds(&self, cx: &gpui::App) -> Option<Rect> {
        self.answer_layer.read(cx).bounds()
    }

    /// Points at a source of the answer, as hovering a figure does.
    pub fn point_at_source(&mut self, cite: Option<Cite>, cx: &mut Context<Self>) {
        self.answer_layer.update(cx, |l, cx| {
            l.point_at(cite, cx);
        });
    }

    pub(in crate::shell) fn run_intent(
        &mut self,
        i: RunIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Stop says Stopping at once, and a second Stop changes nothing.
        if let (RunIntent::Stop(id) | RunIntent::Cancel(id), Some(r)) = (&i, &mut self.running)
            && r.view.id == *id
        {
            match r.view.now {
                Now::Stopping => return,
                Now::Starting | Now::Working(_) | Now::NeedsPage(_) => r.view.now = Now::Stopping,
                _ => {}
            }
        }
        if let (RunIntent::Say { text, .. }, Some(r)) = (&i, &mut self.running) {
            r.said = Some(text.clone().into());
            r.say.update(cx, |s, cx| s.set_value("", window, cx));
        }
        if let (RunIntent::Dismiss(_), true) = (&i, self.running.is_some()) {
            self.running = None;
        }
        cx.emit(i);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_answer_clears_the_map_and_cards_beyond_it() {
        let start = Point::new(200., 100.);
        let map = Rect::new(800., 40., 1100., 520.);
        let kept = Rect::new(1950., 850., 480., 394.);
        let at = clear_place(start, vec![kept, map]);
        assert!(at.x > kept.end().x);
        let opened = Rect::new(at.x + sheet::WIDTH + 160., 0., 1200., 800.);
        assert_eq!(clear_place(at, vec![opened, kept, map]), at);
    }
}
