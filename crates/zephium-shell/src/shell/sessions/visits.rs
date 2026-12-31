//! A program that works in its own window and came in by itself. What it says,
//! reads and asks is told here as it is of every other agent.

use zephium_core::product::{CardKind, ResourceId, TaskState};
use zephium_host::cards::outside::protocol::{
    self as agent, Item, ItemBody, ItemStatus, Request, RequestKind, State, TurnOutcome,
};
use zephium_host::cards::outside::{TaskQuestion, Visited};
use zephium_host::cards::runs::{Activity, RunAsk, RunView};

use super::asks::Pick;
use super::menu::Earlier;
use super::model::Work;
use super::*;
use crate::model::Ask;

/// Something of a program here that has words of ours, and not its own.
pub(in crate::shell) const HERE: &str = "here";

pub(in crate::shell) struct Visit {
    told: Visited,
    /// The person said that it should stop.
    stopped: bool,
    shown: Option<Now>,
    /// What it had opened when the view last went along.
    pages: usize,
}

/// All that is seen of it.
#[derive(Clone, PartialEq)]
struct Now {
    title: SharedString,
    items: Vec<Item>,
    state: State,
    ended: Option<TurnOutcome>,
    asks: Option<Request>,
}

fn turn() -> agent::TurnId {
    agent::TurnId("visit".into())
}

fn choice(label: &str, note: &str) -> agent::QuestionChoice {
    agent::QuestionChoice {
        label: label.to_owned(),
        description: (!note.is_empty()).then(|| note.to_owned()),
    }
}

fn asks(id: String, text: String, options: Vec<agent::QuestionChoice>) -> Request {
    let question = agent::Question {
        id: id.clone(),
        text,
        options,
        multiple: false,
    };
    Request {
        id: agent::RequestId(id),
        item: None,
        kind: RequestKind::Question {
            questions: vec![question],
        },
        options: vec![],
    }
}

fn asked(asked: &TaskQuestion) -> Request {
    let choices = asked.choices.iter().map(|c| choice(c, "")).collect();
    asks(asked.id.to_string(), asked.words.clone(), choices)
}

impl Visit {
    fn run(&self) -> ResourceId {
        self.told.key.run
    }

    /// What it said before this window heard it, and then everything in the
    /// order it came.
    fn items(&self, row: Option<&RunView>, called: impl Fn(CardId) -> String) -> Vec<Item> {
        let mut all: Vec<Item> = vec![];
        let mut add = |body, status| {
            // Its name says that already.
            if matches!(&body, ItemBody::Agent { markdown } if *markdown == self.told.title) {
                return;
            }
            let seq = all.len() as u64 + 1;
            all.push(Item {
                id: agent::ItemId(format!("visit-{seq}")),
                turn: turn(),
                seq,
                rev: 1,
                status,
                body,
                parent: None,
            });
        };
        let line = |words: &str| ItemBody::Agent {
            markdown: words.to_owned(),
        };
        let heard = row.map(|r| r.told.as_slice()).unwrap_or_default();
        let first = heard.iter().find(|l| !l.yours).map(|l| &l.words);
        let kept = &self.told.told;
        let before = first.and_then(|first| kept.iter().rposition(|l| l == first));
        for words in &kept[..before.unwrap_or(kept.len())] {
            add(line(words), ItemStatus::Done);
        }
        let Some(row) = row else {
            return all;
        };
        let mut said = heard.iter().peekable();
        for n in 0..=row.activity.len() {
            while let Some(line) = said.next_if(|l| l.after <= n) {
                let words = line.words.clone();
                let body = match line.yours {
                    true => ItemBody::User {
                        text: words,
                        attachments: vec![],
                        handoff: None,
                    },
                    false => ItemBody::Agent { markdown: words },
                };
                add(body, ItemStatus::Done);
            }
            if let Some(body) = row.activity.get(n).and_then(|a| did(a, &called)) {
                add(body, ItemStatus::Done);
            }
        }
        if let Some(card) = row.reading.filter(|_| row.live && row.permission.is_none()) {
            add(reads(called(card)), ItemStatus::Running);
        }
        all
    }
}

fn reads(title: String) -> ItemBody {
    ItemBody::Tool {
        server: Some(HERE.into()),
        name: "webfetch".into(),
        input: title,
        result: String::new(),
        error: false,
    }
}

/// What it did with a thing here, as a step.
fn did(step: &Activity, called: impl Fn(CardId) -> String) -> Option<ItemBody> {
    let ours = |words: String| ItemBody::Tool {
        server: Some(HERE.into()),
        name: words,
        input: String::new(),
        result: String::new(),
        error: false,
    };
    Some(match step {
        Activity::Read(card, _) => reads(called(*card)),
        Activity::Search(card) => ItemBody::Search {
            query: called(*card),
        },
        Activity::Note(_) => ours("Wrote a note".into()),
        Activity::Answer(_) => ours("Wrote an answer".into()),
        Activity::Arranged(_) => ours("Put things in order".into()),
        Activity::Used(card, _) => ours(format!("Used {}", called(*card))),
        Activity::Declined => ours("You didn’t allow this".into()),
        _ => return None,
    })
}

impl Working {
    /// Where the work of this card is told, whoever started it.
    pub(super) fn key_of(&self, card: CardId) -> Option<super::live::Key> {
        let live = self.live.get(&card).map(|l| l.key);
        live.or_else(|| self.visits.get(&card).map(|v| v.told.key))
    }
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn run_of(&self, card: CardId) -> Option<ResourceId> {
        self.key_of(card).map(|k| k.run)
    }
    /// No work of an agent from outside lies here.
    pub(in crate::shell) fn is_empty(&self) -> bool {
        self.live.is_empty() && self.visits.is_empty()
    }
    pub(in crate::shell) fn knows(&self, card: CardId) -> bool {
        self.key_of(card).is_some()
    }
    /// The card of a run from outside, whoever started it.
    pub(in crate::shell) fn card_of(&self, run: ResourceId) -> Option<CardId> {
        let live = self.live.values().map(|l| l.key);
        let visits = self.visits.values().map(|v| v.told.key);
        live.chain(visits).find(|k| k.run == run).map(|k| k.card)
    }
}

impl Shell {
    pub(super) fn take_visits(&mut self, rows: Vec<Visited>, cx: &mut Context<Self>) {
        let (away, rows): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.archived);
        let earlier = |v: Visited| Earlier {
            key: v.key,
            maker: super::model::maker_of(&v.who),
            title: v.title.into(),
        };
        self.working.left = away.into_iter().map(earlier).collect();
        let here: HashSet<CardId> = rows.iter().map(|r| r.key.card).collect();
        let gone: Vec<_> = self.working.visits.keys().copied().collect();
        for card in gone.into_iter().filter(|c| !here.contains(c)) {
            self.working.visits.remove(&card);
            self.drop_session(card, cx);
        }
        for told in rows {
            match self.working.visits.get_mut(&told.key.card) {
                Some(visit) => visit.told = told,
                None => {
                    let visit = Visit {
                        told,
                        stopped: false,
                        shown: None,
                        pages: 0,
                    };
                    self.working.visits.insert(visit.told.key.card, visit);
                }
            }
        }
        self.tell_visits(cx);
    }

    /// Brings every one up to what is known now.
    pub(in crate::shell) fn tell_visits(&mut self, cx: &mut Context<Self>) {
        let cards: Vec<_> = self.working.visits.keys().copied().collect();
        for card in cards {
            self.tell_visit(card, cx);
        }
    }

    fn tell_visit(&mut self, card: CardId, cx: &mut Context<Self>) {
        let Some(visit) = self.working.visits.get(&card) else {
            return;
        };
        let (now, known) = (self.visit_now(visit), visit.shown.is_some());
        if visit.shown == now {
            return;
        }
        let who = visit.told.who.clone();
        let run = visit.run();
        let Some(now) = now else {
            // It only looked. What it left stands for itself.
            if let Some(visit) = self.working.visits.get_mut(&card) {
                visit.shown = None;
            }
            self.drop_session(card, cx);
            self.tell_sessions(cx);
            return;
        };
        let live = self.store.state.runs.entries.get(&run);
        let live = live.is_some_and(|r| r.live);
        if !known {
            let mut work = Work::visiting(card, &who, now.title.clone());
            // What was over before anybody looked is simply there.
            work.seen = !live;
            self.session_layer.update(cx, |l, cx| l.add(work, cx));
            self.place_sessions(cx);
        }
        self.session_layer.update(cx, |l, cx| {
            l.change(card, |w| w.visits(&now), cx);
        });
        if let Some(visit) = self.working.visits.get_mut(&card) {
            visit.shown = Some(now);
        }
        if self.working.chosen == Some(card) && self.visit_over(card) {
            // The field is for something else again.
            self.keep_draft(cx);
            self.working.chosen = None;
        }
        self.tell_sessions(cx);
        if live {
            self.go_along(card, cx);
        }
        self.show_wanted(card, run, cx);
        cx.notify();
    }

    fn visit_now(&self, visit: &Visit) -> Option<Now> {
        let run = visit.run();
        let row = self.store.state.runs.entries.get(&run).map(AsRef::as_ref);
        let live = row.is_some_and(|r| r.live);
        let says = |r: &RunView| r.told.iter().any(|l| !l.yours);
        let told = !visit.told.told.is_empty() || row.is_some_and(says);
        if !told && !live {
            return None;
        }
        let task = self.store.state.attention.tasks.get(&run);
        let stands = task.map(|(task, _)| task.state);
        let asks = self.visit_asks(run, row);
        let over = match (told, stands) {
            (true, Some(state)) => state.closed(),
            _ => !live,
        };
        let failed = agent::Failure::Exited {
            code: None,
            signal: None,
        };
        let rests = !told && row.is_some_and(|r| r.rests);
        let (state, ended) = match (asks.is_some(), over) {
            (true, _) => (State::NeedsYou { turn: None }, None),
            (_, true) if visit.stopped => (State::Stopped(agent::StopReason::Person), None),
            (_, true) => (
                State::Ready { awake: false },
                Some(match stands {
                    Some(TaskState::Cancelled) => TurnOutcome::Failed(failed),
                    _ => TurnOutcome::Completed,
                }),
            ),
            _ if rests => (State::Ready { awake: true }, None),
            _ => (State::Working { turn: turn() }, None),
        };
        let called = |card: CardId| self.visit_called(card);
        Some(Now {
            title: visit.told.title.clone().into(),
            items: visit.items(row, called),
            state,
            ended,
            asks,
        })
    }

    fn visit_called(&self, card: CardId) -> String {
        let board = self.board.borrow();
        let title = board.faces.get(&card).map(|f| f.title.to_string());
        let title = title.filter(|t| !t.trim().is_empty());
        let kept = || self.run_cards().get(&card).map(|c| c.title.clone());
        let title = title.or_else(kept).unwrap_or_default();
        super::given::short(&title).to_owned()
    }

    /// What it waits for: an answer about its work, or a yes for something it
    /// would do here.
    fn visit_asks(&self, run: ResourceId, row: Option<&RunView>) -> Option<Request> {
        if let Some(row) = row {
            if let Some(q) = &row.permission {
                let view = self.stop_view(row, q);
                let mut words = view.step.to_string();
                if !view.site.is_empty() && !words.contains(view.site.as_ref()) {
                    words = format!("{} on {}", words.trim_end_matches('?'), view.site);
                }
                let mut note = view.kind.means().to_owned();
                if let Some(cost) = &view.cost {
                    note = format!("{cost} {note}");
                }
                let each = vec![
                    choice(view.kind.allow(), &note),
                    choice(view.kind.refuse(false), ""),
                ];
                return Some(asks(q.id.to_string(), words, each));
            }
            if let Some(page) = row.needs_page {
                let words = format!("It reads “{}” from your screen", self.visit_called(page));
                let each = vec![choice("Show the page", "")];
                return Some(asks(format!("page-{page}"), words, each));
            }
        }
        self.asked_by_program(run)
            .filter(|q| !q.answered)
            .map(asked)
    }

    /// The page a yes was given for is read on the screen, so it comes there.
    fn show_wanted(&mut self, card: CardId, run: ResourceId, cx: &mut Context<Self>) {
        let row = self.store.state.runs.entries.get(&run);
        let Some(page) = row.and_then(|r| r.needs_page) else {
            return;
        };
        if self.place == Place::Canvas && std::mem::take(&mut self.working.let_read) {
            self.show_wanted_page(card, page, cx);
        }
    }

    fn show_wanted_page(&mut self, card: CardId, page: CardId, cx: &mut Context<Self>) {
        self.touch(page);
        let at = self.card(page).map(|c| c.bounds.rect());
        self.show_with(card, at, cx);
    }

    /// The view goes to one that begins, and along with what it opens.
    fn go_along(&mut self, card: CardId, cx: &mut Context<Self>) {
        let opened = self.opened_by(card).count();
        let Some(visit) = self.working.visits.get_mut(&card) else {
            return;
        };
        if visit.pages > opened {
            return;
        }
        visit.pages = opened + 1;
        self.show_all_opened(card, cx);
    }

    fn opened_by(&self, card: CardId) -> impl Iterator<Item = Rect> + '_ {
        let mine = move |c: &&std::sync::Arc<crate::model::Card>| {
            c.origin.parent() == Some(card) && !matches!(c.kind, crate::model::CardKind::Search(_))
        };
        self.cards().iter().filter(mine).map(|c| c.bounds.rect())
    }

    /// The work with all it opened, for as long as the person has not gone
    /// elsewhere themselves.
    fn show_all_opened(&mut self, card: CardId, cx: &mut Context<Self>) {
        let calm = self.place == Place::Canvas
            && self.places.open.is_none()
            && self.working.new.is_none()
            && self.working.chosen.is_none_or(|c| c == card)
            && !self.canvas.read(cx).touched();
        if calm {
            let all = self.opened_by(card).reduce(super::given::around);
            self.view_with(card, all, true, cx);
        }
    }

    /// Whether a piece of work here opened this page. The view goes to both,
    /// never to the page alone.
    pub(in crate::shell) fn opened_at_work(
        &mut self,
        page: &crate::model::Card,
        cx: &mut Context<Self>,
    ) -> bool {
        let by = page.origin.parent();
        let Some(by) = by.filter(|card| self.working.knows(*card)) else {
            return false;
        };
        // One that it made gets its place beside the words first.
        if self.working.live.contains_key(&by) && !self.makes(page) {
            self.show_all_opened(by, cx);
        }
        true
    }

    /// True where it was asked by a program that came in by itself.
    pub(super) fn answer_visit(
        &mut self,
        card: CardId,
        pick: Pick,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(run) = self.working.visits.get(&card).map(Visit::run) else {
            return false;
        };
        let row = self.store.state.runs.entries.get(&run);
        let permission = row.and_then(|r| r.permission.as_ref());
        let permission = permission.map(|q| (q.id, q.effect));
        let page = row.and_then(|r| r.needs_page);
        if let Some((id, effect)) = permission {
            let (Pick::Choice(n), Some(key)) = (pick, self.run_key(run)) else {
                return false;
            };
            self.working.let_read = n == 0 && effect == zephium_host::cards::runs::Effect::Enter;
            let ask = match n {
                0 => RunAsk::Allow(key, id),
                _ => RunAsk::Refuse(key, id),
            };
            self.visit_answered(card, true, cx);
            self.then(Ask::Run(ask), move |s, done, _, cx| {
                if done.is_none() {
                    s.visit_answered(card, false, cx);
                    s.notice("It no longer waits for this answer.", cx);
                }
            });
            return true;
        }
        if let Some(page) = page {
            self.show_wanted_page(card, page, cx);
            return true;
        }
        let asked = self.asked_by_program(run).filter(|q| !q.answered);
        let Some(question) = asked.map(|q| q.id) else {
            self.notice("It no longer waits for this answer.", cx);
            return true;
        };
        self.visit_answered(card, true, cx);
        self.answer_program(run, question, pick, cx);
        true
    }

    pub(super) fn visit_answered(&mut self, card: CardId, on: bool, cx: &mut Context<Self>) {
        self.session_layer
            .update(cx, |l, cx| l.change(card, |w| w.answered = on, cx));
        cx.notify();
    }

    /// It hears this with the next thing it does here.
    pub(super) fn tell_visitor(&mut self, card: CardId, words: &str) -> bool {
        let Some(run) = self.working.visits.get(&card).map(Visit::run) else {
            return false;
        };
        let Some(key) = self.run_key(run) else {
            return true;
        };
        let (words, back) = (words.to_owned(), words.to_owned());
        self.then(
            Ask::Run(RunAsk::Steer(key, words)),
            move |s, done, w, cx| {
                if done.is_none() {
                    s.notice("It is not here any more, so it did not hear this.", cx);
                    if s.working.chosen == Some(card) {
                        s.set_field(back.clone(), w, cx);
                    }
                }
            },
        );
        true
    }

    pub(super) fn stop_visit(&mut self, card: CardId) -> bool {
        let Some(visit) = self.working.visits.get_mut(&card) else {
            return false;
        };
        visit.stopped = true;
        let run = visit.run();
        if let Some(key) = self.run_key(run) {
            self.then(Ask::Run(RunAsk::Stop(key)), move |s, done, _, cx| {
                if done.is_none() {
                    if let Some(visit) = s.working.visits.get_mut(&card) {
                        visit.stopped = false;
                    }
                    s.notice("It could not be stopped just now.", cx);
                }
            });
        }
        true
    }

    /// Nobody hears what is said to it any more, and it asks nothing.
    pub(super) fn visit_over(&self, card: CardId) -> bool {
        let visit = self.working.visits.get(&card);
        visit.is_some_and(|v| {
            let row = self.store.state.runs.entries.get(&v.run());
            let asks = self.asked_by_program(v.run()).is_some_and(|q| !q.answered);
            !row.is_some_and(|r| r.live) && !asks
        })
    }
}

impl Work {
    fn visiting(card: CardId, who: &str, title: SharedString) -> Self {
        let provider = agent::Provider::Acp {
            preset_or_custom: String::new(),
        };
        let place = format!("{who}, in its own window");
        let mut work = Self::new(card, &provider, &title, &place);
        (work.maker, work.who) = (super::model::maker_of(who), who.to_owned().into());
        // What it opens lies at its right.
        (work.beside, work.visitor) = (true, true);
        work
    }

    fn visits(&mut self, now: &Now) {
        self.count += 1;
        self.title = now.title.clone();
        self.items = now.items.clone();
        self.since.retain(|id, _| {
            let live = |i: &&Item| i.status == ItemStatus::Running;
            self.items.iter().filter(live).any(|i| i.id == *id)
        });
        for item in self
            .items
            .iter()
            .filter(|i| i.status == ItemStatus::Running)
        {
            self.since
                .entry(item.id.clone())
                .or_insert_with(Instant::now);
        }
        let begins = matches!(now.state, State::Working { .. }) && self.began.is_none();
        if begins {
            self.began = Some(Instant::now());
        }
        (self.state, self.ended) = (now.state.clone(), now.ended.clone());
        match &now.asks {
            Some(asked) if self.request().map(|r| &r.id) != Some(&asked.id) => {
                self.asks(asked.clone(), None);
            }
            Some(_) => {}
            None => (self.asking, self.answered) = (None, false),
        }
    }
}

impl Shell {
    /// Whether this card is where a program works that came in by itself.
    pub(in crate::shell) fn is_visit(&self, card: CardId) -> bool {
        let known = self.working.visits.contains_key(&card);
        known
            && matches!(
                self.run_cards().get(&card).map(|c| &c.kind),
                Some(CardKind::AgentSession(_))
            )
    }
}

#[cfg(test)]
impl Shell {
    /// A program that came in, as far as it is, without one.
    pub(in crate::shell) fn pretend_visit(
        &mut self,
        told: Visited,
        row: RunView,
        asked: Option<TaskQuestion>,
        cx: &mut Context<Self>,
    ) {
        let (card, run) = (told.key.card, told.key.run);
        let state = std::sync::Arc::make_mut(&mut self.store.state);
        let tasks = std::sync::Arc::make_mut(&mut state.attention);
        if let Some(entry) = tasks.tasks.get_mut(&run) {
            entry.0.state = row.state;
        }
        std::sync::Arc::make_mut(&mut state.runs)
            .entries
            .insert(run, row.into());
        self.working.programs.asked = asked.into_iter().collect();
        self.working.visits.remove(&card);
        self.drop_session(card, cx);
        self.take_visits(vec![told], cx);
        self.session_layer.update(cx, |l, cx| {
            l.change(card, |w| w.seen = false, cx);
        });
        self.tell_sessions(cx);
    }
}
