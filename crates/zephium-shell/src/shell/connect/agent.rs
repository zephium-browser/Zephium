use super::*;
mod aside;
mod conversation;
mod lines;
pub(super) use aside::Behind;
pub(in crate::shell) use conversation::words_of;
mod road;
pub(in crate::shell) mod stands;
use runs::{Activity, RunAsk};
use std::sync::Arc;
use zephium_host::cards::runs as core;
use zephium_host::contract::{Outcome, Refusal, Ticket};

// Other workspaces expose active keys only. Resolve them against this window's
// attached anonymous pages, without asking to open or transfer a page.
fn needed_elsewhere(
    here: p::Scope,
    active: &[runs::Key],
    attached: impl Fn(runs::Key) -> Option<CardId>,
) -> Option<CardId> {
    active
        .iter()
        .copied()
        .filter(|key| key.profile == here.profile && key.scope() != here)
        .find_map(attached)
}

#[test]
fn only_a_live_run_with_a_page_in_this_window_follows_the_person() {
    let key = runs::Key {
        profile: zephium_core::ids::ProfileId::generate(),
        space: p::SpaceId::generate(),
        workspace: WorkspaceId::generate(),
        run: p::ResourceId::generate(),
    };
    let mut today = key.scope();
    today.workspace = Some(WorkspaceId::generate());
    let page = CardId::generate();
    let attached = |k| (k == key).then_some(page);
    assert_eq!(needed_elsewhere(today, &[key], attached), Some(page));
    assert_eq!(needed_elsewhere(today, &[], attached), None);
    assert_eq!(needed_elsewhere(today, &[key], |_| None), None);
    today.profile = zephium_core::ids::ProfileId::generate();
    assert_eq!(needed_elsewhere(today, &[key], attached), None);
}

#[derive(Default)]
pub(in crate::shell) struct Agent {
    /// It speaks in the chat, and nothing of that stands on the canvas.
    pub(in crate::shell) aside: bool,
    pub(in crate::shell) key: Option<runs::Key>,
    pub(in crate::shell) answer: Option<p::CardId>,
    pub(in crate::shell) document: Option<Arc<runs::Document>>,
    pub(in crate::shell) live: bool,
    pub(in crate::shell) permission: Option<p::ResourceId>,
    pub(in crate::shell) start: Option<Ticket>,
    pub(in crate::shell) edit: Option<Ticket>,
    /// The last thing they did was to change the answer by hand, where these
    /// two are the same.
    hand: Option<Ticket>,
    pub(in crate::shell) latest: std::cell::Cell<Option<Ticket>>,
    pub(in crate::shell) load: Option<Ticket>,
    pub(in crate::shell) projected: Option<Arc<runs::RunView>>,
    /// They asked here and have not been shown yet what came of it. A quick
    /// run may be done before anything else is heard of it.
    waits: bool,
    /// The view is to go to the answer as soon as it is drawn.
    faces: bool,
    /// The pages on the canvas it was asked of. They are read in sight, so
    /// the view stays with them until there is an answer.
    of_pages: Vec<CardId>,
    /// The row of what it was asked about.
    pub(in crate::shell) row: Option<p::GroupId>,
    /// The page of the run the view last went to.
    shown: Option<CardId>,
    requested: std::collections::HashSet<p::ResourceId>,
    /// Those read only to know where they were asked, and whether they were.
    looks: std::collections::HashMap<p::ResourceId, bool>,
    pub(in crate::shell) page: Option<CardId>,
    pub(in crate::shell) words: String,
    serial: u64,
    pending: Option<(p::Scope, RunAsk)>,
    stop_after_start: Option<bool>,
    /// Sites whose icons were asked for.
    icons: std::collections::HashSet<String>,
    pub(in crate::shell) lines: lines::Lines,
    pub(in crate::shell) done: bool,
    /// What they replied to the answer, which is gone through again with it.
    said: Option<gpui::SharedString>,
    road: road::Road,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) script: Option<runs::replay::Scripted>,
}

/// How far an answer has come.
#[derive(Default)]
pub(super) struct Way {
    /// What is done next, while it is worked on.
    pub next: Option<gpui::SharedString>,
    /// What they said to it, which it is gone through again with.
    pub said: Option<gpui::SharedString>,
    pub done: bool,
}

pub(super) struct Drawn {
    pub view: answer::AnswerView,
    pub written: HashMap<u16, i64>,
    pub picks: HashMap<u16, Option<answer::Cite>>,
    pub missing: Vec<String>,
}

/// Whether it came to its end, and to nothing else.
fn has_come(row: &runs::RunView) -> bool {
    row.state == p::TaskState::Done && row.error.is_none()
}

/// Whose words they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::shell) enum Whose {
    /// They typed them.
    Typed,
    /// They said them, and that is what was heard.
    Spoken,
    /// They said them aloud, and the conversation wrote them down in its own
    /// words. Theirs, and not what they chose by a press.
    Told,
    /// They were offered, or a conversation made them of what was said.
    #[default]
    Put,
}

/// What goes along with something that is said to the agent.
#[derive(Clone, Default)]
pub(in crate::shell) struct With {
    pub selected: Vec<runs::Selection>,
    pub whose: Whose,
    /// It is answered where the agent stands, and not on the canvas.
    pub aside: bool,
    /// They said that it is to be done on the page in front.
    pub does: bool,
    /// The piece of that page they pointed at.
    pub picked: Option<runs::Picked>,
}

/// Something they asked, to be begun with.
pub(in crate::shell) struct Later {
    words: String,
    resume: Option<runs::Key>,
    with: With,
}
/// So many of them wait their turn. Each takes a moment to begin.
const MOST_LATER: usize = 4;

/// So many questions are read in search of the last one on the canvas.
const LOOKS: usize = 12;

/// What is about to be paid for, where, and how much it is.
fn asks_to_pay(what: &str, site: &str, cost: Option<&str>) -> String {
    let mut does = what.trim_end_matches(['.', '?', '!']).to_owned();
    if !does.contains(site) {
        does.push_str(&format!(" at {site}"));
    }
    if let Some(cost) = cost.filter(|cost| !does.contains(cost)) {
        does.push_str(&format!(" for {cost}"));
    }
    does
}

impl Agent {
    pub(in crate::shell) fn serial(&self) -> u64 {
        self.serial
    }
    /// This is how it stood before they replied, and says nothing new.
    fn is_before(&self, row: &runs::RunView) -> bool {
        let rests =
            row.waits_for().is_some() || row.state == p::TaskState::Done && row.error.is_none();
        let said = (self.said.as_ref()).filter(|_| self.projected.is_none() && !row.live && rests);
        said.is_some_and(|said| row.said.last().map(|s| s.trim()) != Some(said.trim()))
    }

    /// The view goes to the answer as soon as it is drawn.
    pub(in crate::shell) fn face_soon(&mut self) {
        self.faces = true;
    }
}

impl Shell {
    pub(in crate::shell) fn start_agent(
        &mut self,
        words: String,
        resume: Option<runs::Key>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let aside = resume.is_some_and(|key| self.is_talk(key.run));
        let with = With {
            aside,
            ..Default::default()
        };
        self.begin_agent(words, resume, with, window, cx);
    }

    pub(in crate::shell) fn begin_agent(
        &mut self,
        words: String,
        resume: Option<runs::Key>,
        with: With,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(condition) = crate::shell::watch::request(&words)
            && let Some(id) = with
                .selected
                .first()
                .map(|v| v.card)
                .or_else(|| self.open_page_id())
                .or_else(|| resume.and_then(|k| self.thread_page(k.run)))
                .or_else(|| self.canvas_selection(cx).first().copied())
        {
            return self.watch_card(id, condition, None, window, cx);
        }
        if words.len() > runs::MOST_WORDS {
            self.field_accepted(false, window, cx);
            return self.notice(TOO_LONG, cx);
        }
        let waits = self.connected.agent.start.is_some();
        if self.connected.workflow.busy() || waits && self.connected.later.len() == MOST_LATER {
            self.field_accepted(false, window, cx);
            return self.notice("Finish the current run first", cx);
        }
        if waits {
            return self.connected.later.push_back(Later {
                words,
                resume,
                with,
            });
        }
        let With {
            selected,
            whose,
            aside,
            does,
            picked,
        } = with;
        // What is asked aloud over a page is answered beside it.
        let aloud = matches!(whose, Whose::Spoken | Whose::Told);
        if aloud && resume.is_none() && self.front.talk.is_none() {
            self.talk_beside(window, cx);
        }
        let page = selected
            .first()
            .map(|s| s.card)
            .filter(|id| self.front.talk.is_some() && self.open_page_id() == Some(*id))
            .or_else(|| resume.and_then(|key| self.thread_page(key.run)));
        let aside = aside || page.is_some();
        if aside {
            self.turn_aside(cx);
        } else if !self.come_back(cx) {
            return;
        }
        self.connected.agent.page = page;
        if !aside {
            // What comes is said where the agent stands, so whoever has it
            // open stays where they are.
            let beside = self.aside_out();
            if self.place != Place::Canvas && !beside {
                self.go_back(window, cx)
            }
            if self.place == Place::Canvas && !self.speaks_here(window, cx) {
                self.focus_canvas(window, cx);
            }
        }
        if resume.is_none() && !aside {
            // They ask where they look now, so the view goes along.
            self.canvas.update(cx, |c, _| c.untouch());
            if self
                .connected
                .agent
                .answer
                .is_some_and(|id| selected.iter().any(|s| s.card == id))
            {
                let at = self.next_turn(cx).unwrap_or_default();
                self.answer_layer
                    .update(cx, |l, cx| l.extend_answer(words.clone().into(), at, cx));
                self.face_question(at, cx);
            } else {
                self.take_to_hand(None, cx);
            }
            self.show_answer(None, cx);
            self.stop_before(None, cx);
            let agent = &mut self.connected.agent;
            agent.permission = None;
            agent.live = false;
            agent.done = false;
            agent.said = None;
            agent.load = None;
            agent.edit = None;
            agent.answer = None;
            agent.document = None;
        }
        // The canvas knows then what it follows, also where that has no answer.
        let after = self.dialogue.read(cx).follows();
        let after = after.and_then(|run| {
            let asked = |c: &&p::Card| c.kind == p::CardKind::AgentSession(run);
            Some(self.run_cards().values().find(asked)?.id)
        });
        if !aside {
            // It goes on in the row of what it is asked about.
            let about = selected.iter().find_map(|s| self.card(s.card));
            self.connected.agent.row = about.map(|card| card.group);
        }
        let pages = &self.store.state.canvas.bindings.pages;
        let of_pages = selected.iter().map(|s| s.card);
        let of_pages = of_pages.filter(|id| !aside && pages.contains(id));
        self.connected.agent.of_pages = of_pages.collect();
        let request = runs::Request {
            spoken: aloud,
            does: does && page.is_some(),
            picked: picked.filter(|_| page.is_some()),
            words: words.clone(),
            typed: whose == Whose::Typed,
            selected,
            beside: page.is_some(),
            aside,
            workspace: false,
            workflows: vec![],
            before: vec![],
            after,
        };
        let ask = resume.map_or(RunAsk::Start(request), RunAsk::Continue);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let ask = if let Some(script) = self.connected.agent.script.clone() {
            let request = match ask {
                RunAsk::Start(r) => r,
                _ => runs::Request {
                    spoken: false,
                    does: false,
                    picked: None,
                    words: words.clone(),
                    typed: false,
                    selected: vec![],
                    beside: false,
                    aside,
                    workspace: false,
                    workflows: vec![],
                    before: vec![],
                    after: None,
                },
            };
            RunAsk::Script(script, request, resume)
        } else {
            ask
        };
        self.connected.agent.pending = Some((self.store.state.canvas.scope, ask.clone()));
        let ticket = self.track(self.store.link.ask(m::Ask::Run(ask)), true, None);
        self.question_serial += 1;
        let a = &mut self.connected.agent;
        a.serial = self.question_serial;
        a.start = Some(ticket);
        a.words = words.clone();
        a.key = resume;
        a.stop_after_start = None;
        a.projected = None;
        (a.waits, a.faces) = (true, false);
        a.shown = None;
        a.requested.clear();
        self.set_run(
            Some(RunView {
                id: self.question_serial,
                asked: words.into(),
                now: Now::Starting,
                pages: vec![],
            }),
            window,
            cx,
        );
    }
    /// What was asked meanwhile, once the one before it has begun. Where that
    /// did not get through, nothing after it would, and it is theirs again.
    fn ask_later(&mut self, begun: bool, w: &mut Window, cx: &mut Context<Self>) {
        if begun {
            if let Some(next) = self.connected.later.pop_front() {
                self.begin_agent(next.words, next.resume, next.with, w, cx);
            }
            return;
        }
        let all = std::mem::take(&mut self.connected.later);
        let said = all
            .into_iter()
            .filter(|one| one.with.aside && one.with.whose == Whose::Typed);
        let said: Vec<_> = said.map(|one| one.words).collect();
        if !said.is_empty() && self.aside_out() {
            self.write_here(&said.join("\n"), w, cx);
        }
    }

    /// Asks on from a finished answer. What comes stands beside it.
    fn ask_on(
        &mut self,
        card: CardId,
        words: String,
        whose: Whose,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agent = &self.connected.agent;
        let bindings = &self.store.state.canvas.bindings;
        let changed = bindings.cards.get(&card);
        let changed = changed.filter(|_| agent.answer == Some(card) && agent.done);
        let Some(&changed) = changed else {
            return self.notice("This answer has changed", cx);
        };
        let selected = runs::Selection {
            card,
            changed,
            quote: None,
        };
        let with = With {
            selected: vec![selected],
            whose,
            ..Default::default()
        };
        self.begin_agent(words, None, with, w, cx)
    }

    /// Whether this is the answer in front, and it asks them something.
    pub(in crate::shell) fn waits_for_reply(&self, card: CardId, cx: &gpui::App) -> bool {
        let agent = &self.connected.agent;
        let layer = self.answer_layer.read(cx);
        agent.answer == Some(card)
            && agent.done
            && agent.page.is_none()
            && (layer.doc.as_ref()).is_some_and(|(doc, _)| doc.card == card && doc.asks_back())
    }

    /// Goes on with their reply to what it asked, or through its answer again.
    /// That stays where it is, and as it is until the new one is whole.
    pub(in crate::shell) fn go_through_again(
        &mut self,
        reply: runs::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.connected.agent.key else {
            return;
        };
        if self.connected.agent.start.is_some() || self.connected.workflow.busy() {
            return self.notice("Finish the current run first", cx);
        }
        self.stop_before(None, cx);
        let words = reply.words.clone();
        let ask = RunAsk::Reply(key, reply);
        let pending = Some((self.store.state.canvas.scope, ask.clone()));
        let ticket = self.track(self.store.link.ask(m::Ask::Run(ask)), true, None);
        self.question_serial += 1;
        let a = &mut self.connected.agent;
        (a.serial, a.start, a.pending) = (self.question_serial, Some(ticket), pending);
        let said = gpui::SharedString::from(words);
        a.said = Some(said.clone());
        a.stop_after_start = None;
        a.projected = None;
        (a.live, a.done) = (true, false);
        (a.waits, a.faces) = (true, false);
        a.shown = None;
        let asked = a.words.clone();
        self.set_run(
            Some(RunView {
                id: self.question_serial,
                asked: asked.into(),
                now: Now::Starting,
                pages: vec![],
            }),
            window,
            cx,
        );
        if !self.connected.agent.aside {
            self.answer_layer
                .update(cx, |l, cx| l.answered_with(said, cx));
            self.draw_answer(cx);
        }
    }

    pub(in crate::shell) fn run_settled(
        &mut self,
        ticket: Ticket,
        result: &Outcome,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connected.agent.start == Some(ticket) {
            self.start_settled(ticket, result, w, cx);
            let begun = matches!(result, Outcome::Done(_));
            return self.ask_later(begun, w, cx);
        }
        let agent = &mut self.connected.agent;
        if agent.edit == Some(ticket) {
            agent.edit = None;
            self.connected.agent.projected = None;
            self.restore_agent(w, cx);
        } else if agent.load == Some(ticket) {
            agent.load = None;
            if !matches!(result, Outcome::Done(_)) {
                self.notice("Could not read the answer", cx)
            }
        }
    }

    /// Whether what they asked got through.
    fn start_settled(
        &mut self,
        ticket: Ticket,
        result: &Outcome,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agent = &mut self.connected.agent;
        if agent.start == Some(ticket) {
            agent.start = None;
            let pending = agent.pending.take();
            let serial = agent.serial;
            let sign_in = matches!(result, Outcome::Refused(Refusal::SignIn))
                && agent.stop_after_start.is_none()
                && self.store.link.keeps_secrets();
            let ok = matches!(result, Outcome::Done(_));
            if let Some((_, RunAsk::Reply(_, reply))) = pending.as_ref().filter(|_| !ok) {
                let words = &reply.words;
                // The answer stands as it did.
                if let Some(key) = agent.key {
                    self.dialogue.update(cx, |d, _| d.unsay(key.run, words));
                }
                if self.connected.agent.aside {
                    return self.send_again(words, w, cx);
                }
                let agent = &mut self.connected.agent;
                let whole = agent.document.is_some();
                (agent.live, agent.done, agent.said) = (false, whole, None);
                let full = matches!(
                    result,
                    Outcome::Refused(Refusal::Run(runs::Error::Capacity))
                );
                if let Some(card) = agent.answer.filter(|_| full) {
                    let words = words.clone();
                    return self.ask_on(card, words, Whose::Typed, w, cx);
                }
                self.draw_answer(cx);
            }
            let agent = &mut self.connected.agent;
            let draft = if agent.aside {
                None
            } else if sign_in {
                self.field.pending.take()
            } else {
                self.field_accepted(ok, w, cx);
                None
            };
            if !ok {
                let task = if sign_in {
                    self.connected.place.starting.take()
                } else {
                    self.hand_over();
                    None
                };
                let now = match result {
                    Outcome::Refused(Refusal::NotSetUp | Refusal::SignIn) => Now::NotSetUp,
                    Outcome::Refused(Refusal::Off) => Now::Failed {
                        what: "The agent is turned off. Turn it on in Settings, under Agent."
                            .into(),
                        remedies: Vec::new(),
                    },
                    Outcome::Refused(Refusal::Run(e)) => failure(*e),
                    Outcome::Refused(Refusal::Busy) => failure(runs::Error::Capacity),
                    _ => failure(runs::Error::Stale),
                };
                let a = &self.connected.agent;
                self.set_run(
                    Some(RunView {
                        id: a.serial,
                        asked: a.words.clone().into(),
                        now,
                        pages: vec![],
                    }),
                    w,
                    cx,
                );
                if sign_in
                    && let Some((scope, ask)) = pending
                    && scope == self.store.state.canvas.scope
                {
                    self.sign_in(w, cx, move |this, w, cx| {
                        let agent = &this.connected.agent;
                        if this.store.link.sealed() {
                            return;
                        }
                        if this.store.state.canvas.scope != scope
                            || agent.serial != serial
                            || agent.start.is_some()
                            || this.connected.workflow.busy()
                            || !this.running.as_ref().is_some_and(|r| {
                                r.view.id == serial && matches!(r.view.now, Now::NotSetUp)
                            })
                        {
                            return this
                                .notice("Signed in. The workspace changed, so ask again.", cx);
                        }
                        // Only a refusal before launch reaches here. The host checks
                        // the original selections and their revisions again.
                        let words = agent.words.clone();
                        let ticket = this.track(this.store.link.ask(m::Ask::Run(ask)), true, None);
                        this.connected.place.starting = task;
                        if draft.is_some() {
                            this.field.pending = draft;
                        }
                        this.connected.agent.start = Some(ticket);
                        this.set_run(
                            Some(RunView {
                                id: serial,
                                asked: words.into(),
                                now: Now::Starting,
                                pages: vec![],
                            }),
                            w,
                            cx,
                        );
                    });
                }
                return;
            }
            if let Outcome::Done(done) = result {
                self.connected.agent.key = done.run;
                self.hand_over();
            }
            self.restore_agent(w, cx);
            if let Some(cancel) = self.connected.agent.stop_after_start.take()
                && let Some(k) = self.connected.agent.key
            {
                self.enqueue(m::Ask::Run(if cancel {
                    RunAsk::Stop(k)
                } else {
                    RunAsk::Pause(k)
                }));
            }
        }
    }
    /// A run that stopped at its limit keeps what it read and wrote, and
    /// says so; continuing goes on from there.
    fn stopped_at_limit(&self, error: runs::Error, pages: usize) -> Option<Now> {
        use zephium_core::work::model::WorkModelError as M;
        if !matches!(
            error,
            runs::Error::Capacity | runs::Error::Model(M::ContextTooLong)
        ) {
            return None;
        }
        Some(Now::Failed {
            what: self.ended("Reached its limit", pages).into(),
            remedies: vec![answer::Remedy::Continue],
        })
    }
    fn pages_read(&self) -> usize {
        let agent = &self.connected.agent;
        self.pages_of(agent.document.as_deref(), agent.projected.as_deref())
    }

    /// The pages behind the answer, or those read so far; each once.
    pub(super) fn pages_of(
        &self,
        doc: Option<&runs::Document>,
        row: Option<&runs::RunView>,
    ) -> usize {
        let behind = doc.map_or(0, |d| {
            let pages = d.sources.iter().filter_map(|s| s.page.as_ref());
            answer::pages(pages.map(|(url, _)| url.as_str()))
        });
        if behind > 0 {
            return behind;
        }
        let Some(row) = row else {
            return 0;
        };
        let found = row.results.values().flatten();
        let found = found.filter(|r| r.1 == answer::Fate::Read);
        let opened: Vec<String> = row
            .activity
            .iter()
            .filter_map(|a| match a {
                Activity::Read(card, ..) => self.card_url(*card),
                _ => None,
            })
            .collect();
        answer::pages(
            found
                .map(|r| r.0.as_str())
                .chain(opened.iter().map(String::as_str)),
        )
    }

    /// How a run ended and how far it had come. What it has stands on the
    /// canvas.
    fn ended(&self, how: &str, pages: usize) -> String {
        match pages {
            0 => format!("{how} before it read a page"),
            1 => format!("{how} after 1 page"),
            n => format!("{how} after {n} pages"),
        }
    }

    /// A page the person's own agent opened to read, which they never went to
    /// themselves. It belongs to the answer and is no card of theirs.
    pub(crate) fn read_for_answer(&self, card: &crate::model::Card) -> bool {
        let canvas = &self.store.state.canvas;
        if !canvas.bindings.anonymous.contains(&card.id) {
            return false;
        }
        let of = |id: CardId| canvas.run_cards.get(&id);
        let Some(from) = card.origin.parent().and_then(of) else {
            return false;
        };
        let session = match (&from.kind, from.origin) {
            (p::CardKind::AgentSession(_), _) => Some(from),
            (_, p::Origin::Agent(session)) => of(session),
            _ => None,
        };
        let Some(p::CardKind::AgentSession(run)) = session.map(|s| s.kind.clone()) else {
            return false;
        };
        // A program from outside has no answer its pages could belong to, and
        // of a run that ended without one they are all there is.
        match self.store.state.runs.entries.get(&run) {
            Some(row) => {
                let works = row.live || row.state == p::TaskState::NeedsYou;
                let is_answered = row.answer.is_some() || row.document.is_some();
                row.by.is_none() && (works || is_answered)
            }
            None => canvas.run_cards.values().any(|c| {
                matches!(c.kind, p::CardKind::Answer(_))
                    && c.origin == p::Origin::Agent(session.map_or(from.id, |s| s.id))
            }),
        }
    }

    /// Whether the canvas shows this card: what an agent read stands there
    /// only while the answer gives it a place, and what rests is seen in its
    /// cover.
    pub(crate) fn laid(&self, card: &crate::model::Card) -> bool {
        if self.rows.aged.holds(card.id) {
            return false;
        }
        self.store.seats.contains_key(&card.id) || !self.read_for_answer(card)
    }

    /// The address of a card the run opened.
    pub(in crate::shell) fn card_url(&self, card: p::CardId) -> Option<String> {
        self.board.borrow().faces.get(&card)?.url.clone()
    }

    /// Whether one of the pages it was asked of is in sight and not read yet.
    /// It would be lost if the view left it now.
    fn still_reads(&self, row: &runs::RunView) -> bool {
        let read = |id: &CardId| {
            (row.activity.iter()).any(|step| matches!(step, Activity::Read(card, _) if card == id))
        };
        let skipped = row
            .activity
            .iter()
            .filter(|step| **step == Activity::Refused);
        let pages = self.pages.borrow();
        let of = &self.connected.agent.of_pages;
        let open = of.iter().filter(|id| pages.presented(**id) && !read(id));
        open.count() > skipped.count()
    }

    /// The page a run was asked beside. One that was asked of cards on the
    /// canvas begins at the first of them too, and is none.
    pub(in crate::shell) fn thread_page(&self, run: p::ResourceId) -> Option<CardId> {
        let known = self.store.state.runs.entries.get(&run);
        if known.is_some_and(|row| !row.beside) {
            return None;
        }
        let session = self
            .run_cards()
            .values()
            .find(|c| c.kind == p::CardKind::AgentSession(run))?;
        let p::Origin::Card(id) = session.origin else {
            return None;
        };
        self.store
            .state
            .canvas
            .bindings
            .pages
            .contains(&id)
            .then_some(id)
    }

    pub(in crate::shell) fn view_agent(
        &mut self,
        id: p::ResourceId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One from outside is shown as the work it is.
        if let Some(card) = self.working.card_of(id) {
            self.reach_session(card, w, cx);
            return;
        }
        if self.works_outside(id) {
            self.working.shows = Some(id);
            self.read_sessions(cx);
            return;
        }
        if self.connected.agent.start.is_some() || self.connected.workflow.busy() {
            return;
        }
        if self.is_talk(id) {
            return match self.thread_page(id) {
                Some(page) => self.show_thread(page, w, cx),
                None => self.show_talk(id, w, cx),
            };
        }
        self.select_agent(id, w, cx);
    }

    fn show_thread(&mut self, page: CardId, w: &mut Window, cx: &mut Context<Self>) {
        if self.open_page_id() != Some(page) {
            self.show_page(page, w, cx);
        }
        self.open_talk(w, cx);
    }

    fn select_agent(&mut self, id: p::ResourceId, w: &mut Window, cx: &mut Context<Self>) {
        let scope = self.store.state.canvas.scope;
        let Some(workspace) = scope.workspace else {
            return;
        };
        let key = runs::Key {
            profile: scope.profile,
            space: scope.space,
            workspace,
            run: id,
        };
        if !self.come_back(cx) {
            return;
        }
        self.stop_before(None, cx);
        self.take_to_hand(Some(id), cx);
        let agent = &mut self.connected.agent;
        agent.live = false;
        agent.done = false;
        agent.said = None;
        agent.answer = None;
        agent.load = None;
        agent.permission = None;
        agent.page = None;
        agent.key = Some(key);
        agent.projected = None;
        (agent.waits, agent.faces) = (false, false);
        agent.shown = None;
        agent.requested.clear();
        agent.document = None;
        agent.edit = None;
        self.question_serial += 1;
        agent.serial = self.question_serial;
        let serial = agent.serial;
        self.answer_layer.update(cx, |l, _| l.goes_by(serial));
        if !self.store.state.runs.entries.contains_key(&id) {
            self.connected.agent.load = Some(self.track(
                self.store.link.ask(m::Ask::Run(RunAsk::Inspect(key))),
                true,
                None,
            ));
        } else {
            self.restore_agent(w, cx)
        }
    }
    /// Keeps the page a run is at live, also when the view is elsewhere. A
    /// page with the person's sign-in is never read unseen, so it is not kept.
    fn keep_needed(&self, cx: &mut Context<Self>) {
        let state = &self.store.state;
        let pages = self.pages.borrow();
        let needed = state
            .runs
            .entries
            .values()
            .rev()
            .filter(|r| r.live && r.key.scope() == state.canvas.scope)
            .filter_map(|r| {
                let id = r.needs_page.or(r.show)?;
                if pages.held_elsewhere(id) {
                    return None;
                }
                state.canvas.bindings.anonymous.contains(&id).then_some((
                    (
                        r.permission.is_some() || r.acts,
                        r.needs_page.is_some(),
                        r.reading.is_some(),
                        Some(r.key) == self.connected.agent.key,
                    ),
                    id,
                ))
            })
            .max_by_key(|(priority, _)| *priority)
            .map(|(_, id)| id)
            .or_else(|| {
                needed_elsewhere(state.canvas.scope, &state.runs.active, |key| {
                    pages.run_page(key)
                })
            });
        drop(pages);
        let previous = self.board.borrow().needed;
        if previous != needed {
            if let Some(id) = previous
                && state.canvas.bindings.anonymous.contains(&id)
                && self.pages.borrow().presented(id)
            {
                self.pages.borrow().capture(id);
            }
            self.board.borrow_mut().needed = needed;
            self.canvas.update(cx, |_, cx| cx.notify());
            cx.notify();
        }
    }

    /// One of our own that waits here for an answer comes before the last.
    fn asks_on_canvas(&self) -> Option<p::ResourceId> {
        let cards = self.run_cards();
        let ours = |run: &p::ResourceId| {
            let is_card = |c: &p::Card| c.kind == p::CardKind::AgentSession(*run);
            !self.works_outside(*run)
                && !self.store.state.canvas.talks.contains(run)
                && cards.values().any(is_card)
        };
        self.asking_here().into_iter().find(ours)
    }

    /// The last question asked on the canvas, whose answer stands there. The
    /// canvas does not say of one with pages whether it was asked beside the
    /// first of them, so that is read.
    pub(in crate::shell) fn last_on_canvas(&mut self) -> Option<p::ResourceId> {
        let state = self.store.state.clone();
        let pages = &state.canvas.bindings.pages;
        let of_page = |c: &p::Card| matches!(c.origin, p::Origin::Card(id) if pages.contains(&id));
        let mut asked: Vec<_> = (state.canvas.run_cards.values())
            .filter_map(|c| match c.kind {
                p::CardKind::AgentSession(id)
                    if !self.works_outside(id) && !state.canvas.talks.contains(&id) =>
                {
                    Some((c.changed, id, of_page(c)))
                }
                _ => None,
            })
            .collect();
        asked.sort_unstable_by(|a, b| b.cmp(a));
        for (_, run, of_page) in asked {
            if !of_page {
                return Some(run);
            }
            match state.runs.entries.get(&run) {
                Some(row) if !row.beside => return Some(run),
                Some(_) => {}
                None => match self.connected.agent.looks.get(&run) {
                    // It could not be read.
                    Some(true) => {}
                    Some(false) => return None,
                    None if self.connected.agent.looks.len() < LOOKS => {
                        let key = self.run_key(run)?;
                        self.connected.agent.looks.insert(run, false);
                        self.then(m::Ask::Run(RunAsk::Inspect(key)), move |s, _, w, cx| {
                            if let Some(over) = s.connected.agent.looks.get_mut(&run) {
                                *over = true;
                                s.restore_agent(w, cx);
                                s.find_sight(cx);
                            }
                        });
                        return None;
                    }
                    None => return None,
                },
            }
        }
        None
    }

    /// Whether what stands on the canvas for a question is not known yet.
    pub(in crate::shell) fn looks_for_answer(&self) -> bool {
        let agent = &self.connected.agent;
        let reads = agent.key.is_some() && agent.projected.is_none();
        agent.load.is_some() && reads || agent.looks.values().any(|over| !over)
    }

    /// What an agent would do and waits with until the person said yes.
    pub(in crate::shell) fn stop_view(
        &self,
        row: &runs::RunView,
        q: &runs::DecisionView,
    ) -> flow::StopView {
        use flow::Consequence as C;
        use runs::Effect as E;
        let kind = match q.effect {
            E::Send => C::Send,
            E::Pay => C::Pay,
            E::Publish => C::Publish,
            E::Delete => C::Delete,
            E::Irreversible => C::Irreversible,
            E::Enter => C::Enter,
            E::Local => C::Local,
            E::Here => C::Here,
        };
        let site = media::site_name(&q.target).unwrap_or_else(|| "this site".into());
        if kind == C::Enter
            && let Some(by) = &row.by
        {
            return flow::StopView {
                command: "".into(),
                step: format!("Let {by} read {site} as you?").into(),
                page: None,
                why: None,
                site: "".into(),
                target: None,
                cost: None,
                always: None,
                kind: C::LetRead,
            };
        }
        if kind == C::Enter {
            let pages = q.preview.lines();
            let pages = pages.map(|p| p.trim_start_matches("https://"));
            return flow::StopView {
                command: "".into(),
                step: format!("Open {site} signed in as you?").into(),
                page: None,
                why: None,
                site: "".into(),
                target: Some(pages.collect::<Vec<_>>().join("\n").into()),
                cost: None,
                always: q
                    .target
                    .strip_prefix("https://")
                    .filter(|_| self.store.link.persistent())
                    .map(|s| s.to_owned().into()),
                kind,
            };
        }
        let does = match kind {
            C::Pay => asks_to_pay(&q.preview, &site, q.cost.as_deref()),
            _ => q.preview.clone(),
        };
        flow::StopView {
            command: "".into(),
            site: match kind {
                C::Here => "".into(),
                _ => site.into(),
            },
            target: None,
            cost: (kind == C::Pay && q.cost.is_none())
                .then(|| "The page names no single total. Look there before you answer.".into()),
            always: None,
            kind,
            page: q
                .card
                .and_then(|id| self.card(id))
                .map(|c| {
                    zephium_core::work::desk::desk_display(
                        &c.title,
                        80,
                        zephium_host::voice::contains_recognized_secret,
                    )
                    .into()
                })
                .filter(|title: &SharedString| !title.is_empty()),
            why: Some(q.why.clone().into()).filter(|why: &SharedString| !why.is_empty()),
            step: match &row.by {
                Some(by) => {
                    let mut does = does.chars();
                    let first = does.next().map(|c| c.to_lowercase().to_string());
                    let does = first.unwrap_or_default() + does.as_str();
                    format!("{by} wants to {does}").into()
                }
                None => format!("{does}?").into(),
            },
        }
    }

    pub(in crate::shell) fn restore_agent(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.keep_needed(cx);
        self.hear_talks();
        if self.connected.agent.start.is_some() {
            return;
        }
        self.turn_to_whoever_asks(cx);
        if self.connected.agent.aside && !self.follow_talk(w, cx) {
            self.canvas_goes_on(w, cx);
            return self.follow_stands(cx);
        }
        self.restore_canvas(w, cx);
        self.follow_stands(cx);
        self.take_up_talk(w, cx);
    }

    /// Where a run is, in the words of the canvas or of the chat.
    pub(super) fn now_of(&self, row: &runs::RunView, aside: bool, pages: usize) -> Now {
        let asks = row.waits_for();
        if let Some(e) = row.error {
            self.stopped_at_limit(e, pages)
                .unwrap_or_else(|| failure(e))
        } else if let Some(id) = row.needs_page {
            Now::NeedsPage(id)
        } else if row.live {
            // On the canvas its work is seen where it happens.
            Now::Working(match aside {
                true => doing(row, &self.store),
                false => as_you(row, &self.store).unwrap_or_else(|| {
                    let asked = row.words.lines().next();
                    answer::short(asked.unwrap_or_default(), 40).into()
                }),
            })
        } else if let Some(asks) = asks {
            Now::Asks(asks.question.clone().into())
        } else if row.state == p::TaskState::Done {
            Now::Done(match pages {
                0 if aside => "Answer ready".into(),
                0 => "The answer is on the canvas".into(),
                1 => "An answer from 1 page".into(),
                n => format!("An answer from {n} pages").into(),
            })
        } else if aside {
            Now::Stopped("Stopped".into())
        } else {
            Now::Stopped(self.ended("Stopped", pages).into())
        }
    }

    /// What a run says of itself now. Whether that is new, and whether it came
    /// to its end before their eyes.
    fn take_in(
        &mut self,
        row: &Arc<runs::RunView>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> (bool, bool) {
        let agent = &mut self.connected.agent;
        let changed = agent
            .projected
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, row));
        if !changed {
            return (false, false);
        }
        // One that was there before is left as the person last saw it.
        let mut ended = false;
        if row.document.is_some() {
            let live = row.live || agent.live;
            let ends = !agent.done && row.state == p::TaskState::Done;
            ended = ends && (live || agent.waits);
            agent.faces |= live && agent.document.is_none() || ended;
            agent.waits &= !ends;
        }
        agent.projected.replace(row.clone());
        agent.words = row.words.clone();
        agent.live = row.live;
        agent.done = has_come(row);
        if agent.done {
            agent.said = None;
        }
        if agent.edit.is_none() {
            agent.document = row.document.clone();
        }
        agent.answer = row.answer;
        let permission = row.permission.as_ref().map(|q| q.id);
        if agent.permission != permission && !self.connected.aback {
            agent.permission = permission;
            self.connected.workflow.waiting = false;
            let view = row.permission.as_ref().map(|q| self.stop_view(row, q));
            self.stop_before(view, cx);
        }
        let now = self.now_of(row, self.connected.agent.aside, self.pages_read());
        let serial = self.connected.agent.serial;
        let asks = row.waits_for();
        if let Some(asks) = asks.filter(|_| self.awaiting_voice_answer(serial)) {
            self.speak_words(serial, asks.question.clone(), cx);
        }
        let view = RunView {
            id: serial,
            asked: row.words.clone().into(),
            now,
            pages: row.pages.clone(),
        };
        let view = (row.state != p::TaskState::Cancelled).then_some(view);
        self.set_run(view, w, cx);
        (true, ended)
    }

    /// A page of theirs is only read in their sight. The view goes to one that
    /// is waited for, and not before: another may be read right now.
    fn come_to_needed(&mut self, row: &runs::RunView, cx: &mut Context<Self>) {
        let waits = row
            .needs_page
            .and_then(|id| Some((id, self.card(id)?.bounds.rect())));
        if let Some((id, page)) = waits
            && self.connected.agent.shown != Some(id)
            && self.place == Place::Canvas
            && !self.canvas.read(cx).touched()
            && !self.store.state.canvas.bindings.anonymous.contains(&id)
            && !self.pages.borrow().presented(id)
            && !self.still_reads(row)
        {
            self.connected.agent.shown = Some(id);
            self.look_near(page, board::READABLE, cx);
        }
    }

    /// Shows on the pages what is done with them.
    fn mark_pages(&mut self, key: runs::Key, cx: &mut Context<Self>) {
        let mut board = self.board.borrow_mut();
        board.runs.clear();
        let rows = self.store.state.runs.entries.values();
        for row in rows.filter(|r| r.live || r.key == key) {
            for step in &row.activity {
                if let Activity::Read(id, ..) | Activity::Used(id, ..) = step {
                    board.runs.insert(*id, (RunState::Done, "Done".into()));
                }
            }
            if row.live
                && let Some(id) = row.reading
            {
                board.runs.insert(id, (RunState::Working, "Reading".into()));
            }
            // The page it asks about waits too, read or not.
            let asks = row.permission.as_ref().and(row.show);
            if let Some(id) = row.needs_page.or(asks) {
                board
                    .runs
                    .insert(id, (RunState::NeedsYou, "Waiting for you".into()));
            }
        }
        drop(board);
        self.canvas.update(cx, |_, cx| cx.notify());
    }

    /// What was asked with all that was looked through for it, which stands at
    /// `at`. With it the lines that pages were read for, and those whose sites
    /// have no icon yet.
    pub(super) fn question_of(
        &self,
        row: &runs::RunView,
        parent: CardId,
        at: Point,
    ) -> (
        answer::QuestionCard,
        Vec<(CardId, String, SharedString)>,
        Vec<String>,
    ) {
        let cards = &self.store.state.canvas.run_cards;
        let open: Vec<(CardId, Option<String>, Origin)> = self
            .cards()
            .iter()
            .filter(|c| {
                c.origin.parent().is_some_and(|id| {
                    id == parent
                        || cards.get(&id).is_some_and(|from| {
                            from.origin == p::Origin::Agent(parent)
                                && matches!(from.kind, p::CardKind::Search(_))
                        })
                })
            })
            .filter(|c| matches!(c.kind, CardKind::Page(_)))
            .map(|c| (c.id, self.card_url(c.id), c.origin))
            .collect();
        // Each search looks for one thing: the step of the plan it serves, or
        // simply what it was asked.
        let mut threads: Vec<SharedString> = Vec::new();
        let mut thread_of: HashMap<CardId, usize> = HashMap::new();
        let mut queries: Vec<&str> = Vec::new();
        for step in &row.activity {
            let Activity::Search(id) = step else { continue };
            let subject = self.store.search_results(*id);
            queries.extend(subject.map(|s| s.request().query.as_str()));
            let planned = row.serves.get(id).and_then(|n| row.plan.get(*n));
            // A sentence is no heading. What was asked for says it shorter.
            let short = |name: &&String| name.split_whitespace().count() <= 6;
            let name = planned.filter(short).cloned();
            let name = name.or_else(|| Some(subject?.request().query.clone()));
            let name = SharedString::from(name.unwrap_or_default());
            let at = threads.iter().position(|t| *t == name);
            let at = at.unwrap_or_else(|| {
                threads.push(name);
                threads.len() - 1
            });
            thread_of.insert(*id, at);
        }
        // What something is called was looked for too, not only said over it.
        let named = |word: &str| {
            let mut words = (queries.iter()).flat_map(|q| q.split(|c: char| !c.is_alphanumeric()));
            words.any(|w| w.eq_ignore_ascii_case(word))
        };
        let (threads, about) = answer::subjects(&threads, named);
        // A page that no search led to stands with what it is about, or with
        // the next that comes.
        let loose = std::cell::Cell::new(0);
        let thread = |id: Option<CardId>, url: &str, title: &str| {
            let of = id.and_then(|id| about.get(*thread_of.get(&id)?).copied());
            of.or_else(|| answer::belongs(&threads, url, title))
                .unwrap_or_else(|| {
                    let next = loose.get();
                    loose.set(next + 1);
                    next % threads.len().max(1)
                })
        };
        // The page's own words, with their measures before its own.
        let person = zephium_search::Person::here();
        let quoted = |words: &String| match person {
            Some(person) => person.text(words, true),
            None => words.clone(),
        };
        let hits: Vec<_> = {
            let board = self.board.borrow();
            let media = &board.media;
            let mut hits = Vec::new();
            for (url, (id, title, found)) in &row.findings {
                let live = open
                    .iter()
                    .find(|(card, at, _)| card == id || at.as_ref() == Some(url));
                let from = live.map_or(Some(*id), |(.., origin)| origin.parent());
                let live = live.map(|(card, ..)| *card);
                let host = media::site(url);
                hits.push(answer::Hit {
                    url: url.clone(),
                    card: live,
                    thread: thread(from, url, title),
                    says: SharedString::default(),
                    title: title.clone().into(),
                    found: quoted(found).into(),
                    site: media::site_name(url).unwrap_or_default().into(),
                    icon: live
                        .and_then(|card| media.icon(card, host.as_deref()))
                        .or_else(|| {
                            host.as_deref()
                                .and_then(|h| media.site_icon(h).or_else(|| board.icons.bundled(h)))
                        }),
                    picture: media
                        .at_line(url)
                        .or_else(|| live.and_then(|card| media.picture(card))),
                    at_line: media.at_line(url).is_some(),
                    fate: answer::Fate::Read,
                    open: Some(live.map_or_else(
                        || AnswerIntent::OpenRead(*id, url.clone()),
                        AnswerIntent::OpenSource,
                    )),
                });
            }
            // Open, and still being read.
            for (card, url, origin) in &open {
                let there = |h: &answer::Hit| h.card == Some(*card);
                let Some(url) = url.as_ref().filter(|_| !hits.iter().any(there)) else {
                    continue;
                };
                let host = media::site(url);
                let title = self.card(*card).map(|c| c.title.clone());
                let title = title.unwrap_or_default();
                hits.push(answer::Hit {
                    url: url.clone(),
                    card: Some(*card),
                    thread: thread(origin.parent(), url, &title),
                    title: title.into(),
                    site: media::site_name(url).unwrap_or_default().into(),
                    icon: media.icon(*card, host.as_deref()),
                    picture: media.picture(*card),
                    fate: match row.live {
                        true => answer::Fate::Reading,
                        false => answer::Fate::Failed,
                    },
                    open: Some(AnswerIntent::OpenSource(*card)),
                    ..Default::default()
                });
            }
            for (id, results) in &row.results {
                let subject = self.store.search_results(*id);
                for (url, fate) in results {
                    // What was read has said what it gave. One that did not
                    // is known by another address.
                    let read = row.live && matches!(fate, answer::Fate::Read);
                    if read || hits.iter().any(|h| h.url == *url) {
                        continue;
                    }
                    let hit = subject
                        .into_iter()
                        .flat_map(|s| s.hits())
                        .find(|h| h.first.item.url.as_str() == url);
                    let site = media::site_name(url).unwrap_or_default();
                    let host = media::site(url);
                    let icon = host.as_deref().and_then(|h| {
                        let known = media.site_icon(h);
                        known.or_else(|| board.icons.bundled(h))
                    });
                    let says = hit.as_ref().and_then(|h| h.first.item.text.clone());
                    hits.push(answer::Hit {
                        url: url.clone(),
                        thread: thread(Some(*id), url, ""),
                        says: says.unwrap_or_default().into(),
                        title: hit
                            .as_ref()
                            .map_or_else(|| site.clone(), |h| h.first.item.title.clone())
                            .into(),
                        site: site.into(),
                        icon,
                        // One that is still to be read when the run ends
                        // was not read.
                        fate: match fate {
                            answer::Fate::Reading if !row.live => answer::Fate::Failed,
                            fate => *fate,
                        },
                        open: hit.map(|h| AnswerIntent::Result(*id, h.first.item.id.clone())),
                        ..Default::default()
                    });
                }
            }
            hits
        };
        let lines = (hits.iter())
            .filter(|h| h.fate == answer::Fate::Read && !h.found.is_empty())
            .filter_map(|h| Some((h.card?, h.url.clone(), h.found.clone())));
        let lines: Vec<_> = lines.collect();
        let missing = hits
            .iter()
            .filter(|h| h.fate != answer::Fate::Failed && h.icon.is_none())
            .map(|h| h.url.clone())
            .collect();
        let question = answer::QuestionCard {
            hits,
            asks: row.asks.clone(),
            given: row.said.last().map(Into::into),
            threads,
            pages: open.into_iter().map(|(id, url, _)| (id, url)).collect(),
            shows: row.show.filter(|_| row.live),
            at,
            words: row.words.clone().into(),
            plan: row.plan.iter().cloned().map(Into::into).collect(),
            done: has_come(row),
        };
        (question, lines, missing)
    }

    fn restore_canvas(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let state = self.store.state.clone();
        let cards = &state.canvas.run_cards;
        let Some(key) = self.connected.agent.key else {
            if self.running.is_none()
                && !self.connected.workflow.busy()
                && let Some(id) = state
                    .runs
                    .entries
                    .values()
                    .filter(|r| r.live && r.by.is_none() && !r.aside && !r.beside)
                    .find(|r| r.key.scope() == state.canvas.scope)
                    .map(|r| r.key.run)
                    .or_else(|| self.asks_on_canvas())
                    .or_else(|| self.last_on_canvas())
            {
                self.select_agent(id, w, cx)
            }
            return;
        };
        let Some(row) = state
            .runs
            .entries
            .get(&key.run)
            .filter(|r| r.key == key && key.scope() == state.canvas.scope)
            .filter(|r| !self.connected.agent.is_before(r))
        else {
            return;
        };
        let (changed, mut ended) = self.take_in(row, w, cx);
        self.come_to_needed(row, cx);
        let Some(parent) = cards
            .values()
            .find(|c| c.kind == p::CardKind::AgentSession(key.run))
        else {
            return;
        };
        let words = self.connected.agent.words.clone();
        self.earlier_turns(&self.answer_layer.clone(), (key, &words), parent.origin, cx);
        let parent = parent.id;
        let answer = cards
            .values()
            .find(|c| {
                c.origin == p::Origin::Agent(parent) && matches!(c.kind, p::CardKind::Answer(_))
            })
            .map(|c| c.id);
        let asked = self.answer_layer.read(cx).question.as_ref();
        let at = asked.map(|q| q.at).unwrap_or_default();
        let (question, lines, missing) = self.question_of(row, parent, at);
        // Close to the question first, farther off for what it asks them, and
        // back once when its pages come.
        let alone = |this: &Self, cx: &gpui::App| {
            let layer = this.answer_layer.read(cx);
            let waits = layer.waits_for_them();
            (layer.question.is_some()).then(|| layer.asked_alone().map(|_| waits))
        };
        let was = alone(self, cx);
        let reader = self.pages.borrow().search_pictures();
        let finds = self.finds();
        self.answer_layer.update(cx, |l, cx| {
            l.set_finds(finds, cx);
            l.set_reader(reader);
            l.set_question(Some(question), cx)
        });
        self.settle_rows(cx);
        let at = self.answer_layer.read(cx).question.as_ref();
        let at = at.map_or(Point::default(), |q| q.at);
        // Once the run is at a page, that is what there is to see.
        if was != alone(self, cx)
            && was != Some(None)
            && !self.canvas.read(cx).touched()
            && self.answer_layer.read(cx).doc.is_none()
            && self.place == Place::Canvas
            && {
                let agent = &self.connected.agent;
                let asks = self.answer_layer.read(cx).waits_for_them();
                let leads = self.coming.leads_to(key.run);
                (agent.live || asks) && !leads && agent.shown.is_none() && agent.of_pages.is_empty()
            }
        {
            self.face_question(at, cx);
        }
        self.settle_dock(self.store.state.canvas.cards.is_empty(), cx);
        self.go_to_lines(lines, w, cx);
        self.ask_icons(missing);
        if changed {
            self.mark_pages(key, cx);
        }
        // What it began was taken back, and it goes on looking.
        let withdrawn = row.document.is_none()
            && (row.live || matches!(row.state, p::TaskState::Cancelled | p::TaskState::Waiting));
        let stands = self.answer_layer.read(cx).place();
        if withdrawn && stands.is_some_and(|(card, _)| Some(card) == row.answer) {
            self.take_back_answer(cx);
        }
        if answer.is_some() && answer == row.answer {
            let wide = |this: &Self, cx: &gpui::App| Some(this.answer_bounds(cx)?.size.x);
            let was = wide(self, cx);
            self.draw_answer(cx);
            // One that turned out wider than it began needs more of the view.
            let grew = was.is_some() && was < wide(self, cx);
            // What it only began may be taken back, and the question with its
            // view returns. So the view waits for what it comes to.
            let begun = self.connected.agent.live && !self.answer_layer.read(cx).says();
            self.connected.agent.faces |= !begun && self.connected.agent.live && grew;
            if !begun && self.face_waiting(cx) {
                ended = false;
            }
            // One line they saw come leaves nothing to come back to, and no row
            // that says so.
            if ended && self.answer_in_sight(cx) && self.answer_layer.read(cx).is_a_line() {
                self.enqueue(m::Ask::Edit(p::Intent::Reviewed(key.run)));
            }
        } else if self.answer_layer.read(cx).doc.is_some() {
            self.show_answer(None, cx)
        } else {
            let cards = self.cards_laid();
            self.answer_layer.update(cx, |l, cx| l.set_cards(cards, cx));
        }
    }
    /// Goes to an answer that came, and says whether it is seen with that. One
    /// that came while a page was open waits for the canvas.
    pub(in crate::shell) fn face_waiting(&mut self, cx: &mut Context<Self>) -> bool {
        if self.place != Place::Canvas
            || !std::mem::take(&mut self.connected.agent.faces)
            || self.canvas.read(cx).touched()
        {
            return false;
        }
        self.face_answer(cx);
        let run = self.connected.agent.key.map(|key| key.run);
        let reviewed = run
            .filter(|run| self.connected.agent.done && self.connected.place.review == Some(*run));
        if let Some(run) = reviewed {
            self.connected.place.review = None;
            self.enqueue(m::Ask::Edit(p::Intent::Reviewed(run)));
        }
        reviewed.is_some()
    }
    /// Asks once per site for the icons results and sources are drawn with.
    pub(in crate::shell) fn ask_icons(&mut self, urls: Vec<String>) {
        for url in urls {
            let Some(site) = media::site(&url) else {
                continue;
            };
            if self.connected.agent.icons.len() < 256
                && self.board.borrow().media.site_icon(&site).is_none()
                && self.connected.agent.icons.insert(site)
            {
                self.pages.borrow_mut().fetch_icon(&url);
            }
        }
    }
    /// Tells the answer which note holds what it wrote.
    pub(in crate::shell) fn link_note(&mut self, cx: &mut Context<Self>) {
        let own = self.connected.agent.answer;
        let others = self.answer_layers().skip(1);
        let others = others.filter_map(|layer| Some(layer.read(cx).place()?.0));
        let whole: Vec<CardId> = own
            .into_iter()
            .chain(others)
            .filter_map(|answer| self.lying_note(answer))
            .collect();
        for (id, (view, _)) in &self.notes {
            let whole = whole.contains(id);
            if view.read(cx).whole != whole {
                view.update(cx, |view, cx| {
                    view.whole = whole;
                    cx.notify();
                });
            }
        }
        let note = own.and_then(|answer| self.note_of(answer, cx));
        self.answer_layer.update(cx, |l, cx| l.set_note(note, cx));
    }

    /// The note an answer wrote, where nobody put it elsewhere.
    fn lying_note(&self, answer: CardId) -> Option<CardId> {
        let lies = |id: &CardId| {
            let card = self.card(*id);
            card.is_some_and(|c| c.placed_by != crate::model::PlacedBy::Person)
        };
        self.kept_note(answer).filter(lies)
    }

    pub(super) fn note_of(
        &self,
        answer: CardId,
        cx: &gpui::App,
    ) -> Option<(CardId, Option<SharedString>)> {
        let id = self.lying_note(answer)?;
        let view = self.notes.get(&id);
        let words = view.map(|(view, _)| view.read(cx).text().to_string());
        Some((id, words.map(SharedString::from)))
    }

    /// An answer as it is drawn, or none where it was stopped before it said
    /// anything. The question then stands there with what was read.
    pub(super) fn answer_of(
        &self,
        run: Option<p::ResourceId>,
        card: CardId,
        doc: &runs::Document,
        way: Way,
    ) -> Option<Drawn> {
        let mut view = self.answer_view(card, doc);
        let missing = view
            .sources
            .iter()
            .filter(|s: &&answer::Source| s.icon.is_none())
            .filter_map(|s| s.url.as_ref().map(|u| u.to_string()))
            .collect();
        let live = way.next.is_some();
        view.next = way.next;
        view.road = run.and_then(|run| self.road_view(doc, way.done, run));
        // The one they replied to is whole, and so is the one after it.
        if live && way.said.is_none() {
            view.stands = answer::stands_as(doc.layout_so_far());
        }
        view.said = way.said;
        let says = |block: &answer::Block| !matches!(block.part, answer::Part::Control { .. });
        let stands = view.stands.is_some() || !doc.answer.made().is_empty();
        if !live && !way.done && !stands && !view.blocks.iter().any(says) {
            return None;
        }
        let written = doc
            .answer
            .written_for()
            .iter()
            .map(|(k, v)| (*k, *v))
            .collect();
        let picks = doc
            .outputs
            .iter()
            .filter_map(|(&id, out)| match out {
                runs::Output::Comparison { recommended, .. } => Some((id, *recommended)),
                _ => None,
            })
            .collect();
        Some(Drawn {
            view,
            written,
            picks,
            missing,
        })
    }

    fn draw_answer(&mut self, cx: &mut Context<Self>) {
        let agent = &self.connected.agent;
        let Some(card) = agent
            .answer
            .filter(|id| self.store.state.canvas.bindings.cards.contains_key(id))
        else {
            return;
        };
        let Some(doc) = agent.document.as_ref() else {
            return;
        };
        let (live, done) = (agent.live, agent.done);
        let next = match &agent.projected {
            Some(row) => doing(row, &self.store),
            None => "Working on it".into(),
        };
        let way = Way {
            next: live.then_some(next),
            said: agent.said.clone().filter(|_| live),
            done,
        };
        let run = agent.key.map(|key| key.run);
        let Some(answer) = self.answer_of(run, card, doc, way) else {
            let place = self.answer_layer.read(cx).place();
            if place.is_some_and(|(shown, _)| shown == card) {
                self.take_back_answer(cx);
            }
            return;
        };
        let Drawn {
            view,
            written,
            picks,
            missing,
        } = answer;
        self.answer_layer
            .update(cx, |l, _| l.set_choices(written, picks));
        if agent.done {
            self.speak_answer(agent.serial, &view, cx);
        }
        self.link_note(cx);
        self.ask_icons(missing);
        self.show_answer(Some(view), cx)
    }
    pub(super) fn handle_run(&mut self, i: &RunIntent, w: &mut Window, cx: &mut Context<Self>) {
        use RunIntent::*;
        let a = &self.connected.agent;
        let result = match i {
            Stop(0) => return self.stop_workflow(),
            Say { run, text } if *run == a.serial => a.key.map(|k| RunAsk::Steer(k, text.clone())),
            Cancel(id) | Stop(id) if *id == a.serial && a.start.is_some() => {
                self.connected.agent.stop_after_start = Some(matches!(i, Cancel(_)));
                return;
            }
            Cancel(id) if *id == a.serial => a.key.map(RunAsk::Stop),
            Stop(id) if *id == a.serial => a.key.map(RunAsk::Pause),
            Continue(id) | TryAgain(id) if *id == a.serial => {
                return self.start_agent(a.words.clone(), a.key, w, cx)
            }
            SetUp => return self.start_agent(a.words.clone(), a.key, w, cx),
            Open(id) => return self.open_card(*id, w, cx),
            Result => {
                if let Some(run) = a.key.filter(|_| a.aside).map(|key| key.run) {
                    return match a.page {
                        Some(page) => self.show_thread(page, w, cx),
                        None => self.show_talk(run, w, cx),
                    };
                }
                if self.place != Place::Canvas {
                    self.go_back(w, cx)
                }
                return self.face_answer(cx);
            }
            _ => return,
        };
        if let Some(ask) = result {
            // One that ended in the meantime has nothing left to stop.
            let stops = matches!(i, Stop(_) | Cancel(_));
            self.then(m::Ask::Run(ask), move |s, d, w, cx| {
                if d.is_none() && !(stops && !s.connected.agent.live) {
                    // It goes on, so nothing may say that it stops.
                    s.connected.agent.projected = None;
                    s.restore_agent(w, cx);
                    s.notice("The run could not accept that change", cx)
                }
            });
        }
    }
    /// Opens where somebody asks and puts the answer into the field there. They
    /// send it themselves.
    fn answer_there(&self, from: CardId, url: String, words: String) {
        let origin = Origin::Card(from);
        let open = m::Ask::Edit(Intent::Open {
            content: Open::Page {
                url: url.clone(),
                title: String::new(),
            },
            origin,
        });
        self.then_page(open, true, move |this, done, w, cx| {
            let Some(card) = done.as_ref().and_then(|d| d.card) else {
                return this.notice("The page could not be opened", cx);
            };
            this.page_saved(origin, None, done, w, cx);
            this.show_page(card, w, cx);
            let write = m::Ask::Run(RunAsk::Answer(card, url, words.clone()));
            this.then(write, move |this, written, _, cx| {
                if written.is_some() {
                    return this.notice("Your answer is in the field. Read it, then send it.", cx);
                }
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(words));
                this.notice("There is no free field for your answer. It is copied.", cx)
            });
        });
    }
    pub(super) fn handle_answer(
        &mut self,
        i: &AnswerIntent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let card = match i {
            AnswerIntent::Seen => {
                self.capsule.had = self.running.as_ref().map(|run| run.view.id);
                return cx.notify();
            }
            AnswerIntent::Search(id) => return self.open_run_map(*id, cx),
            AnswerIntent::Result(id, hit) => {
                if let Some(subject) = self.store.search_results(*id)
                    && let Ok(edit) = subject.keep(*id, &[(hit, None)])
                {
                    let origin = Origin::Card(*id);
                    self.then_page(
                        m::Ask::Edit(edit),
                        self.place != Place::Canvas,
                        move |this, d, w, cx| this.page_saved(origin, None, d, w, cx),
                    );
                }
                return;
            }
            AnswerIntent::OpenRead(id, url) => {
                let hit = self.store.search_results(*id).and_then(|s| {
                    s.hits()
                        .iter()
                        .find(|h| h.first.item.url.as_str() == url)
                        .map(|h| h.first.item.id.clone())
                });
                return match hit {
                    Some(hit) => self.handle_answer(&AnswerIntent::Result(*id, hit), w, cx),
                    // The search it came from has gone; its address has not.
                    None => self.open_page(url.clone(), Origin::Card(*id)),
                };
            }
            AnswerIntent::OpenLink(card, url) => {
                return self.open_page(url.clone(), Origin::Card(*card))
            }
            // Their words are theirs to send, so they go along to be pasted.
            AnswerIntent::Reply { card, url, words } => {
                return self.answer_there(*card, url.clone(), words.clone());
            }
            AnswerIntent::Tasks(card, block) => return self.make_tasks(*card, *block),
            AnswerIntent::Task(card, name) => {
                let title = name.chars().take(200).collect();
                let ask = m::Ask::AddTask {
                    answer: *card,
                    title,
                };
                return self.then(ask, |this, done, _, cx| {
                    let says = match done {
                        Some(_) => "Added to Tasks",
                        None => "Could not add it to Tasks",
                    };
                    this.notice(says, cx)
                });
            }
            AnswerIntent::Road(card, does) => {
                if self.come_back(cx) && self.connected.agent.answer == Some(*card) {
                    self.on_road(*does, w, cx);
                }
                return;
            }
            AnswerIntent::Keep(words) => return self.new_note(words.clone()),
            AnswerIntent::Said(text) => {
                if self.come_back(cx)
                    && let Some(key) = self.connected.agent.key
                {
                    self.reply_to(key, self.reply_now(key, text.clone()), w, cx);
                }
                return;
            }
            AnswerIntent::Further { card, words, typed } => {
                if !self.come_back(cx) {
                    return;
                }
                if *typed && self.waits_for_reply(*card, cx) {
                    let words = words.clone();
                    return self.go_through_again(runs::Reply { words, to: None }, w, cx);
                }
                return {
                    let whose = match typed {
                        true => Whose::Typed,
                        false => Whose::Put,
                    };
                    self.ask_on(*card, words.clone(), whose, w, cx)
                };
            }
            AnswerIntent::Look(_) | AnswerIntent::Run(_) => return,
            AnswerIntent::OpenSource(id) => return self.open_card(*id, w, cx),
            AnswerIntent::Set { card, .. } | AnswerIntent::Hand(card, _) => *card,
        };
        if !self.come_back(cx) {
            return;
        }
        if self
            .connected
            .agent
            .answer
            .filter(|id| self.store.state.canvas.bindings.cards.contains_key(id))
            != Some(card)
        {
            return;
        }
        if self.runs().is_none() {
            self.draw_answer(cx);
            return self.notice("This workspace is no longer active", cx);
        }
        let a = &mut self.connected.agent;
        if let AnswerIntent::Set { block, value, .. } = i
            && a.document
                .as_mut()
                .is_none_or(|doc| Arc::make_mut(doc).recalculate(*block, *value).is_err())
        {
            return self.draw_answer(cx);
        }
        if let AnswerIntent::Hand(_, hand) = i {
            let document = a.document.as_mut();
            if document.is_none_or(|doc| Arc::make_mut(doc).by_hand(hand).is_err()) {
                self.draw_answer(cx);
                return self.notice("That could not be changed", cx);
            }
        }
        let Some(key) = a.key else { return };
        let ask = match i {
            AnswerIntent::Hand(_, hand) => RunAsk::Hand(key, hand.clone()),
            AnswerIntent::Set { block, value, .. } => RunAsk::Adjust(key, *block, *value),
            _ => return,
        };
        let ticket = self.track(self.store.link.ask(m::Ask::Run(ask)), false, None);
        self.connected.agent.edit = Some(ticket);
        if matches!(i, AnswerIntent::Hand(..)) {
            self.connected.agent.hand = Some(ticket);
        }
        self.draw_answer(cx);
    }
    /// Takes back what they changed in the answer, where that was the last
    /// thing they did.
    pub(in crate::shell) fn undo_by_hand(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let agent = &self.connected.agent;
        let (Some(card), Some(doc)) = (agent.answer, &agent.document) else {
            return false;
        };
        let last = agent.hand.is_some() && agent.hand == agent.latest.get();
        if !last || !doc.answer.goes_back() {
            return false;
        }
        self.handle_answer(&AnswerIntent::Hand(card, runs::Hand::Back), w, cx);
        true
    }
    /// A plan's steps, saved as the person's own tasks in this workspace.
    fn make_tasks(&mut self, card: CardId, block: u16) {
        if self
            .connected
            .agent
            .answer
            .filter(|id| self.store.state.canvas.bindings.cards.contains_key(id))
            != Some(card)
        {
            return;
        }
        let Some(doc) = self.connected.agent.document.as_ref() else {
            return;
        };
        let part = doc.answer.blocks().iter().find(|b| b.id == block);
        let items: Vec<String> = match part.map(|b| &b.part) {
            Some(core::Part::Plan { items, .. }) => items.iter().map(|i| i.text.clone()).collect(),
            Some(core::Part::Written {
                section: core::Section::List { items, .. },
            }) => {
                // What is done already is nothing to keep.
                let done = doc.answer.ticked();
                let lines = items.iter().map(|words| core::spoken(words));
                lines.filter(|line| !done.contains(line)).collect()
            }
            _ => return,
        };
        if items.is_empty() {
            return;
        }
        let remaining = std::rc::Rc::new(std::cell::Cell::new(items.len().min(16)));
        for item in items.iter().take(16) {
            let remaining = remaining.clone();
            self.then(
                m::Ask::AddTask {
                    answer: card,
                    title: item.chars().take(200).collect(),
                },
                move |this, done, _, cx| {
                    if done.is_some() {
                        remaining.set(remaining.get() - 1);
                        if remaining.get() == 0 {
                            this.confirmed("Added to Tasks", cx)
                        }
                    }
                },
            );
        }
    }
}

#[test]
fn a_late_reply_never_lands_in_another_conversation() -> anyhow::Result<()> {
    super::super::bench::run(|b| {
        b.update(|s, w, cx| {
            let scope = s.store.state.canvas.scope;
            let key = || runs::Key {
                profile: scope.profile,
                space: scope.space,
                workspace: scope.workspace.expect("a workspace"),
                run: p::ResourceId::generate(),
            };
            let (first, second) = (key(), key());
            s.start_agent("The first question".into(), None, w, cx);
            let late = s.connected.agent.start.expect("a question on its way");
            // The person is with something else before the first one starts.
            s.connected.agent = Agent {
                key: Some(second),
                words: "The second question".into(),
                ..Agent::default()
            };
            let done = zephium_host::contract::Done {
                #[cfg(feature = "measure")]
                timing: None,
                run: Some(first),
                revision: 1,
                card: None,
                workspace: None,
                preview: None,
                earlier: None,
            };
            s.run_settled(late, &Outcome::Done(done), w, cx);
            let agent = &s.connected.agent;
            assert!(agent.key == Some(second) && agent.words == "The second question");

            // What is too long is not asked at all, and takes nothing away.
            s.start_agent("w".repeat(runs::MOST_WORDS + 1), None, w, cx);
            let agent = &s.connected.agent;
            assert!(agent.start.is_none() && agent.words == "The second question");
        })
    })
}

/// Two questions right after each other: the second waits for the first to
/// begin, and is theirs again where that does not get through.
#[test]
fn what_is_asked_too_soon_comes_right_after() -> anyhow::Result<()> {
    super::super::bench::run(|b| {
        b.update(|s, w, cx| {
            let scope = s.store.state.canvas.scope;
            let talk = With {
                whose: Whose::Typed,
                aside: true,
                ..Default::default()
            };
            s.toggle_talk(w, cx);
            s.keep_speaking(w, cx);
            for words in ["The first question", "The second question"] {
                s.begin_agent(words.into(), None, talk.clone(), w, cx);
            }
            assert_eq!(s.connected.agent.words, "The first question");
            let first = s.connected.agent.start.expect("a question on its way");
            let done = zephium_host::contract::Done {
                #[cfg(feature = "measure")]
                timing: None,
                run: Some(runs::Key {
                    profile: scope.profile,
                    space: scope.space,
                    workspace: scope.workspace.expect("a workspace"),
                    run: p::ResourceId::generate(),
                }),
                revision: 1,
                card: None,
                workspace: None,
                preview: None,
                earlier: None,
            };
            s.run_settled(first, &Outcome::Done(done), w, cx);
            assert_eq!(s.connected.agent.words, "The second question");
            let second = s.connected.agent.start.expect("the next one on its way");

            s.begin_agent("The third question".into(), None, talk, w, cx);
            s.run_settled(second, &Outcome::Refused(Refusal::NotSetUp), w, cx);
            assert!(s.connected.later.is_empty() && s.connected.agent.start.is_none());
            assert_eq!(s.typed_here(cx), "The third question");
        })
    })
}

/// What they pasted or the pages they gave are more than can be read.
pub(in crate::shell) const TOO_LONG: &str =
    "This is too long to read at once. Shorten it, or ask about a part of it.";

fn failure(error: runs::Error) -> Now {
    use runs::Error::*;
    use zephium_core::work::model::WorkModelError as M;
    let what = match error {
        Model(M::Network) => "Can’t reach the answer service. Check your connection.",
        Model(M::Unauthorized | M::MissingKey) => "The answer service needs a new session.",
        Model(M::RateLimited { .. } | M::Overloaded) => {
            "The answer service is busy. Try again shortly."
        }
        Model(M::OverBudget | M::PlanLimit | M::Hosted { .. }) => {
            "The service declined this request. Check your account limits."
        }
        Model(M::Protocol | M::BadRequest) => "The service couldn’t return a usable response.",
        Capacity => "This run reached its limit.",
        Model(M::ContextTooLong) => {
            return Now::Failed {
                what: TOO_LONG.into(),
                remedies: vec![],
            }
        }
        Stale | Missing => "The workspace changed. Check the source cards.",
        Unknown => {
            return Now::Failed {
                what: "The last action could not be confirmed. Check the page.".into(),
                remedies: vec![],
            }
        }
        _ => "The run could not continue.",
    };
    Now::Failed {
        what: what.into(),
        remedies: vec![answer::Remedy::TryAgain],
    }
}

/// What a run does right now, waits for or stopped at, in a line.
pub(in crate::shell) fn said_of(row: &runs::RunView) -> gpui::SharedString {
    let asked = || Some(row.waits_for()?.question.clone().into());
    let waits = asks(row).or_else(asked);
    let failed = || match failure(row.error?) {
        Now::Failed { what, .. } => Some(what),
        _ => None,
    };
    let page = || row.needs_page.map(|_| "It needs a page to be shown".into());
    let line = waits.or_else(failed).or_else(page);
    line.unwrap_or_else(|| row.status.clone().into())
}

/// What a run waits for the person to allow.
pub(in crate::shell) fn asks(row: &runs::RunView) -> Option<gpui::SharedString> {
    use runs::Effect as E;
    let q = row.permission.as_ref()?;
    let site = media::site_name(&q.target);
    let on = site
        .as_ref()
        .map(|s| format!(" on {s}"))
        .unwrap_or_default();
    Some(match q.effect {
        E::Send => format!("Needs your OK to send{on}").into(),
        E::Pay => format!("Needs your OK to pay{on}").into(),
        E::Publish => format!("Needs your OK to publish{on}").into(),
        E::Delete => format!("Needs your OK to delete{on}").into(),
        E::Here => "Needs your OK".into(),
        E::Enter => match site {
            Some(site) => format!("Needs your OK to open {site} as you").into(),
            None => "Needs your OK to open a page as you".into(),
        },
        E::Local | E::Irreversible if q.preview.is_empty() => "Needs your OK".into(),
        E::Local | E::Irreversible => format!("Needs your OK: {}", q.preview).into(),
    })
}

/// The site it reads signed in as the person. Whose eyes it reads with is said
/// as long as it reads.
fn as_you(row: &runs::RunView, store: &Product) -> Option<gpui::SharedString> {
    let site = row.activity.iter().rev().find_map(|a| match a {
        Activity::Visited(card) => store.address(*card).and_then(media::site_name),
        _ => None,
    });
    let reads = matches!(
        row.activity.last(),
        Some(Activity::Visited(_) | Activity::Read(..) | Activity::Reading)
    );
    let site = site.filter(|_| reads)?;
    Some(format!("Reading {site} as you").into())
}

/// What a run is at, in a few words: what goes on, not what was logged last.
pub(in crate::shell) fn doing(row: &runs::RunView, store: &Product) -> gpui::SharedString {
    let results = row.results.values().flatten();
    match results.filter(|r| r.1 == answer::Fate::Reading).count() {
        0 => {}
        1 => return "Reading a page".into(),
        n => return format!("Reading {n} pages").into(),
    }
    let written = row.answer.is_some();
    if let Some(reads) = as_you(row, store) {
        return reads;
    }
    let looks = |a: &Activity| matches!(a, Activity::Search(_) | Activity::Opened(_));
    let looked = row.activity.iter().any(looks);
    match row.activity.last() {
        None | Some(Activity::Started(_) | Activity::Corrected) => "Thinking it through".into(),
        Some(Activity::Search(_)) => "Looking for pages".into(),
        Some(Activity::Opened(_) | Activity::Read(..) | Activity::Reading) => {
            "Reading what it found".into()
        }
        Some(Activity::Answer(_) | Activity::Part(_) | Activity::Writing) => {
            "Writing the answer".into()
        }
        Some(Activity::Visited(_)) => "Reading as you".into(),
        Some(Activity::Checking) => "Checking it against the pages".into(),
        Some(Activity::Model(_)) if written => "Writing the answer".into(),
        Some(Activity::Model(_)) if !looked => "Thinking it through".into(),
        Some(Activity::Model(_)) if row.pages.is_empty() => "Looking for pages".into(),
        Some(Activity::Model(_)) => "Comparing what the pages say".into(),
        _ if row.status.is_empty() => "Working on it".into(),
        _ => row.status.clone().into(),
    }
}
