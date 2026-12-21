//! A run at work, as the rest of the window knows it.

use super::*;

/// Where a run stands, as the field says it.
#[derive(Clone)]
pub enum Now {
    /// Accepted; nothing done yet.
    Starting,
    /// Working: what it does right now, in words.
    Working(SharedString),
    NeedsPage(CardId),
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
fn clear_place(at: Point, taken: Vec<Rect>) -> Point {
    clear_width(at, taken, sheet::WIDTH)
}

fn clear_width(mut at: Point, mut taken: Vec<Rect>, width: f32) -> Point {
    taken.retain(|r| r.end().y > at.y && r.end().x > at.x);
    taken.sort_unstable_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
    for r in taken {
        if r.origin.x >= at.x + width {
            break;
        }
        if r.end().x > at.x {
            at.x = r.end().x + 120.;
        }
    }
    at
}

impl Shell {
    /// System pages stand beside their thread. Dragged cards retain their
    /// saved position and reserve space before the first page is placed.
    pub(in crate::shell) fn arrange_thread(
        cards: &[Arc<crate::model::Card>],
        run: &zephium_host::contract::CanvasRun,
        at: Point,
        hidden: &HashSet<CardId>,
    ) -> (Point, HashMap<CardId, Rect>) {
        use crate::model::{CardKind, PlacedBy};
        const GUTTER: f32 = 96.;
        const GAP: f32 = 32.;
        let mut pages = HashMap::new();
        let mut taken = Vec::new();
        let mut width = 0_f32;
        for card in cards.iter().filter(|c| !hidden.contains(&c.id)) {
            let rect = card.bounds.rect();
            if run.opened_by.contains_key(&card.id) && card.placed_by == PlacedBy::System {
                width = width.max(rect.size.x);
                pages.insert(card.id, rect);
            } else if !matches!(card.kind, CardKind::Search(_)) {
                taken.push(rect);
            }
        }
        let at = clear_width(
            at,
            taken,
            sheet::WIDTH + if pages.is_empty() { 0. } else { GUTTER + width },
        );
        let mut y = at.y;
        for id in &run.pages {
            if let Some(rect) = pages.get_mut(id) {
                rect.origin = Point::new(at.x + sheet::WIDTH + GUTTER, y);
                y = rect.end().y + GAP;
            }
        }
        (at, pages)
    }

    pub(in crate::shell) fn canvas_rect(&self, card: &crate::model::Card, cx: &gpui::App) -> Rect {
        self.search
            .read(cx)
            .spine
            .positions
            .get(&card.id)
            .copied()
            .unwrap_or_else(|| card.bounds.rect())
    }

    /// Keep hit testing, source wires and the sheet on the same positions
    /// after a drag, including a move that did not change the run itself.
    pub(in crate::shell) fn move_answer(
        &self,
        changed: &[(u128, Rect)],
        removed: &[u128],
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self
            .search
            .read(cx)
            .spine
            .paper
            .filter(|_| self.shows_answer(cx))
        else {
            return;
        };
        self.answer_layer.update(cx, |layer, cx| {
            if let Some(q) = &mut layer.question {
                q.at = at;
            }
            if let Some((_, point)) = &mut layer.doc {
                *point = at;
            }
            for &id in removed {
                layer.cards.remove(&CardId::from(id));
            }
            for &(id, rect) in changed {
                layer.cards.insert(CardId::from(id), rect);
            }
            cx.notify();
        });
    }

    pub(in crate::shell) fn answer_room(&self, cx: &gpui::App) -> Option<Rect> {
        let mut r = self.answer_bounds(cx)?;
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
                .filter(|c| {
                    c.id != card
                        && !search.spine.hidden.contains(&c.id)
                        && self.store.subject(c.id).is_none()
                        && !of_run(c)
                })
                .map(|c| c.bounds.rect()),
        );
        let free = clear_place(at, taken.clone());
        if free == at {
            return at;
        }
        // Something of the person's is in the way, so the pages count too.
        let pages = self
            .cards()
            .iter()
            .filter(|c| !search.spine.hidden.contains(&c.id) && self.is_run_card(c));
        taken.extend(
            pages
                .filter(|c| matches!(c.kind, crate::model::CardKind::Page(_)))
                .map(|c| c.bounds.rect()),
        );
        clear_place(at, taken)
    }

    pub(in crate::shell) fn shows_answer(&self, cx: &gpui::App) -> bool {
        let layer = self.search.read(cx);
        !layer.spine.folded
            && layer.asked().is_none()
            && layer.spine.active.is_none_or(|id| {
                self.store.state.canvas.row(id).is_some_and(|card| {
                    matches!(card.kind, crate::model::CardKind::AgentSession(_))
                })
            })
    }

    pub(crate) fn keep_answer_clear(&mut self, cx: &mut Context<Self>) {
        if !self.shows_answer(cx) {
            return;
        }
        if let Some((card, at)) = self.answer_layer.read(cx).place() {
            let free = self.answer_place(card, at, cx);
            if free != at {
                self.answer_layer.update(cx, |l, cx| {
                    if let Some((_, pos)) = &mut l.doc {
                        *pos = free;
                        cx.notify();
                    }
                });
            }
        }
    }

    /// What draws answers and the runs that make them.
    pub fn answers(&self) -> Entity<AnswerLayer> {
        self.answer_layer.clone()
    }

    /// The run working in this workspace, or none.
    pub fn set_run(&mut self, run: Option<RunView>, window: &mut Window, cx: &mut Context<Self>) {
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
                // Loading an old turn must not undo a pan since it was selected.
                if self.connected.agent.load.is_none() && self.connected.agent.projected.is_none() {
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
        let now = self.running.as_ref();
        let now = now.map(|r| (r.view.id, r.view.now.clone()));
        self.answer_layer.update(cx, |l, cx| l.set_now(now, cx));
        cx.notify();
    }

    /// Shows the answer of this workspace, or none. It keeps the place it
    /// was first given: its own card's, or beside every card.
    pub fn show_answer(&mut self, view: Option<AnswerView>, cx: &mut Context<Self>) {
        let spine = &self.search.read(cx).spine;
        let rects: HashMap<CardId, Rect> = self
            .cards()
            .iter()
            .filter(|c| !spine.hidden.contains(&c.id))
            .map(|c| (c.id, self.canvas_rect(c, cx)))
            .collect();
        let held = self.answer_layer.read(cx).place();
        self.island.result = view.as_ref().map(AnswerView::name);
        let doc = view.map(|v| {
            let question = self.answer_layer.read(cx).question.as_ref();
            let at = question
                .map(|q| q.at)
                .or_else(|| held.filter(|(id, _)| *id == v.card).map(|(_, at)| at))
                .or_else(|| rects.get(&v.card).map(|r| r.origin))
                .or_else(|| {
                    let b = self.run_cards().get(&v.card)?.bounds;
                    Some(Point::new(b.x as f32, b.y as f32))
                })
                .unwrap_or_else(|| self.free_spot());
            let at = if question.is_some() {
                at
            } else {
                self.answer_place(v.card, at, cx)
            };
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
            && self.run_cards().is_empty()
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
        const ABOVE: f32 = 0.4;
        // A longer one still grows, so it begins near the top at once.
        const MOST: f32 = 72.;
        if !self.shows_answer(cx) {
            return;
        }
        let spine = &self.search.read(cx).spine;
        if self.answer_in_field()
            && let Some(card) = spine.active_card()
        {
            self.followed = None;
            return self.look_at(card, cx);
        }
        // The latest turn can still be just a question, even after earlier answers.
        let Some(mut answer) = self.answer_layer.read(cx).latest(cx) else {
            return;
        };
        self.followed = None;
        let area = self.area();
        answer.size.x = answer.size.x.min(sheet::room(area.view.size.x));
        let zoom = (area.free.size.x / answer.size.x).min(1.);
        let room = area.free.size.scaled(1. / zoom);
        let free = Point::new(
            (room.x - answer.size.x).max(0.) / 2.,
            match (room.y - answer.size.y).max(0.) * ABOVE {
                above if answer.size.x <= sheet::FACT => above,
                _ if spine.paper == Some(answer.origin) => {
                    crate::shell::search::timeline::REACH.min(room.y * ABOVE)
                }
                above => above.min(MOST),
            },
        );
        let off = (area.view.center() - area.free.origin).scaled(1. / zoom);
        let to = Camera::new(answer.origin - free + off, zoom);
        self.canvas.update(cx, |c, cx| {
            if matches!(self.place, crate::shell::Place::Closing(_)) {
                c.frame_view(to, zephium_ui::tokens::motion::lead(), cx);
            } else {
                c.glide(to, cx);
            }
        });
        cx.notify();
    }

    /// Whether what the answer comes to can be read where the person is.
    pub(in crate::shell) fn answer_in_sight(&self, cx: &gpui::App) -> bool {
        let Some(answer) = self
            .answer_layer
            .read(cx)
            .latest(cx)
            .filter(|_| self.shows_answer(cx) && self.answer_layer.read(cx).doc.is_some())
        else {
            return false;
        };
        let now = self.canvas.read(cx).camera();
        let high = answer.size.y.min(200.);
        let says = Rect::new(answer.origin.x, answer.origin.y, answer.size.x, high);
        self.place == crate::shell::Place::Canvas
            && now.zoom() >= 0.5
            && crate::shell::camera::shows(now, says, self.area())
    }

    /// The answer's extent on the canvas.
    pub fn answer_bounds(&self, cx: &gpui::App) -> Option<Rect> {
        self.shows_answer(cx)
            .then(|| self.answer_layer.read(cx).bounds())
            .flatten()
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
            self.connected.agent.preview = None;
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
    fn opened_pages_clear_the_sheet_each_other_and_a_hand_placed_page() {
        use crate::model::{Bounds, Card, CardKind, Origin, PlacedBy};
        let session = CardId::generate();
        let page = |x, placed_by| {
            Arc::new(Card {
                id: CardId::generate(),
                kind: CardKind::Page(1.into()),
                title: String::new(),
                origin: Origin::Agent(session),
                group: 1.into(),
                placed_by,
                bounds: Bounds {
                    x,
                    y: 0,
                    width: 480,
                    height: 394,
                },
                open: false,
                changed: 0,
            })
        };
        let cards = [
            page(0, PlacedBy::System),
            page(0, PlacedBy::System),
            page(1100, PlacedBy::Person),
        ];
        let run = zephium_host::contract::CanvasRun {
            root: session,
            requests: vec![session],
            started_ms: 0,
            pages: cards.iter().map(|c| c.id).collect(),
            opened_by: cards.iter().map(|c| (c.id, session)).collect(),
        };
        let (at, pages) = Shell::arrange_thread(&cards, &run, Point::default(), &HashSet::new());
        assert!(!pages.contains_key(&cards[2].id));
        let occupied = [
            Rect::new(at.x, at.y, sheet::WIDTH, 1800.),
            pages[&cards[0].id],
            pages[&cards[1].id],
            cards[2].bounds.rect(),
        ];
        for (i, rect) in occupied.iter().enumerate() {
            assert!(occupied[..i].iter().all(|other| !other.overlaps(*rect)));
        }
    }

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
