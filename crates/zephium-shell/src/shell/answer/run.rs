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

impl RunIntent {
    /// The same, said to the run with this number.
    pub(in crate::shell) fn of(self, run: u64) -> Self {
        match self {
            Self::Say { text, .. } => Self::Say { run, text },
            Self::Stop(_) => Self::Stop(run),
            Self::Cancel(_) => Self::Cancel(run),
            Self::Continue(_) => Self::Continue(run),
            Self::TryAgain(_) => Self::TryAgain(run),
            Self::Dismiss(_) => Self::Dismiss(run),
            Self::Open(card) => Self::Open(card),
            Self::Result => Self::Result,
            Self::SetUp => Self::SetUp,
        }
    }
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
/// An answer stands no smaller than this, or it could not be read.
pub(in crate::shell) const READS: f32 = 0.68;

impl Shell {
    pub(in crate::shell) fn answer_room(&self, cx: &gpui::App) -> Option<Rect> {
        let mut r = self.answer_layer.read(cx).paper()?;
        r.size.x = r.size.x.max(sheet::WIDTH);
        Some(r)
    }

    /// Where what comes of asking on is to stand: to the right of the answer.
    pub(in crate::shell) fn next_turn(&self, cx: &gpui::App) -> Option<Point> {
        let from = self.answer_bounds(cx)?;
        Some(Point::new(from.end().x + TURN, from.origin.y))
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
                self.capsule.open = false;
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
                    InputState::new(window, cx).placeholder(zephium_ui::parts::inline::hint(
                        "Tell it what should change",
                    ))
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
        let rects = self.cards_laid();
        let held = self.answer_layer.read(cx).place();
        self.capsule.result = view.as_ref().map(AnswerView::name);
        let doc = view.map(|v| {
            // It stands at the end of the way that leads to it.
            let at = self.answer_layer.read(cx).at_its_end(&v);
            // Its row says where that is once it is there.
            let held = held.filter(|(id, _)| *id == v.card).map(|(_, at)| at);
            let at = at.or(held).unwrap_or_default();
            (v, at)
        });
        self.answer_layer.update(cx, |l, cx| {
            l.set_cards(rects, cx);
            l.set_answer(doc, cx);
        });
        self.settle_rows(cx);
        self.settle_dock(self.store.state.canvas.cards.is_empty(), cx);
    }

    /// What an empty canvas offers goes as soon as anything stands on it, a
    /// run that has no page yet too.
    pub(crate) fn settle_dock(&mut self, empty: bool, cx: &gpui::App) {
        let empty = empty && self.place == crate::shell::Place::Canvas && !self.is_covered(cx);
        self.dock.set(if empty { 0. } else { 1. }, self.reduce());
    }

    /// Something stands on the canvas that is no card.
    fn is_covered(&self, cx: &gpui::App) -> bool {
        self.has_answers()
            || !self.session_layer.read(cx).is_empty()
            || self.answer_layer.read(cx).whole().is_some()
    }

    /// Nothing at all lies on the canvas in front.
    pub(crate) fn is_bare(&self, cx: &gpui::App) -> bool {
        self.store.state.canvas.cards.is_empty() && !self.is_covered(cx)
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
                    after: f32::MAX,
                    before: f32::MAX,
                    enough: [0.; 3],
                };
                stand.view(area, |left, _| (left * ABOVE).min(OPEN))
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
    pub(in crate::shell) fn view_of_answer(
        &self,
        layer: &gpui::Entity<AnswerLayer>,
        cx: &gpui::App,
    ) -> Option<Camera> {
        // A longer one still grows, so it begins near the top at once.
        const MOST: f32 = 72.;
        // What stands beside it is not cut through: none of it is seen.
        const AFTER: f32 = 16.;
        let (area, layer) = (self.area(), layer.read(cx));
        let answer = layer.bounds()?;
        let free = area.free.size.x;
        let reads = layer.reads_from(answer.size.x);
        let enough = layer.enough(answer.size.y);
        let whole = match layer.before_it() {
            Some(before) => {
                let near = |of: &Rect| {
                    let size = of.size;
                    crate::shell::rest::near(area.free.size, size, enough, reads, 0.).0
                };
                // As much of it as can be read, and what stands before it.
                let with = |before: f32| Rect {
                    origin: answer.origin - Point::new(before, 0.),
                    size: Point::new(layer.whole_in(free, before) + before, answer.size.y),
                };
                // All of it alone, or from the lines that lead to it.
                let is_all = free / answer.size.x >= reads;
                let alone = match is_all {
                    true => answer,
                    false => with(stands::way::ENDS),
                };
                // None of it is given up for what stands before it.
                let all = match is_all {
                    true => vec![answer],
                    false => vec![answer, with(answer.origin.x - before.origin.x)],
                };
                let mut all = all.into_iter().map(|of| crate::model::union(before, of));
                // What those are called is to be read as well, or it stands
                // hardly nearer without them.
                let seen = all.find(|both| {
                    let near_both = near(both);
                    let is_near = near_both >= layer.reads_beside().min(near(&alone) - 0.05);
                    near_both >= reads && is_near
                });
                seen.unwrap_or(alone)
            }
            None => Rect {
                size: Point::new(layer.whole_in(free, 0.), answer.size.y),
                ..answer
            },
        };
        let stand = Stand {
            whole,
            // A little smaller where all of it fits then, once its height is
            // known and no guess.
            least: match layer.is_measured() {
                true if layer.is_spread() || layer.is_made() => {
                    let wide = (free / whole.size.x).min(1.);
                    (layer.reads_from(whole.end().x - answer.origin.x) / wide).min(LEAST)
                }
                true => LEAST,
                false => 1.,
            },
            // What they said to it stands at its end.
            ends: layer.has_reply(),
            after: match whole.end().x < answer.end().x - 1. {
                true => crate::shell::made::BESIDE - AFTER,
                false => f32::MAX,
            },
            before: match layer.before_it() {
                Some(before) if before.origin.x < whole.origin.x => {
                    let lines = answer.origin.x - whole.origin.x;
                    (stands::way::CLEAR - lines - AFTER).max(0.)
                }
                _ => f32::MAX,
            },
            enough,
        };
        // Over one whose row began out of sight lies the way back to there. It
        // is as large from wherever one looks, and over what stands highest.
        let higher = layer.before_it().filter(|_| stand.before < f32::MAX);
        let higher = higher.map(|before| (answer.origin.y - before.origin.y).max(0.));
        Some(stand.view(area, |left, zoom| {
            let name = crate::shell::edge::room_for_name() / zoom;
            let least = higher.map_or(0., |higher| higher + name);
            let over = match whole.size.x {
                wide if wide <= sheet::FACT => left * ABOVE,
                wide if wide >= area.free.size.x => OPEN,
                // Beside each other they are as high as they will be.
                _ if layer.is_measured() && layer.is_spread() => (left * ABOVE).min(2. * MOST),
                _ => (left * ABOVE).min(MOST),
            };
            over.max(least)
        }))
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
