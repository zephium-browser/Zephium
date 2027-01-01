//! What needs the person: every open question, each with enough to decide and
//! its answers. The bell shows them, and the day says them in short.

use gpui::{Context, SharedString};
use zephium_core::product::{Due, PlannerEdit, TaskChange};
use zephium_host::contract::Ask;
use zephium_host::watching::{Key as WatchKey, WatchAsk};
use zephium_ui::parts::{ButtonKind, RunState, Tone, Turning};
use zephium_ui::sign::Sign;

use super::{PlaceIntent, TaskState};
use crate::model::{CardId, ResourceId, SpaceId, WorkspaceId};
use crate::shell::ask::{self, Question};
use crate::shell::connect::agent;
use crate::shell::downloads::{DownloadIntent, Got};
use crate::shell::flow::FlowIntent;
use crate::shell::work::At;
use crate::shell::Shell;

/// Something an agent would like to remember. Nothing is kept until the
/// person says so.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub id: ResourceId,
    pub text: SharedString,
    /// Where it was read.
    pub from: SharedString,
    /// What it would be kept for: "for “Trip to Lisbon” only".
    pub holds: SharedString,
    /// A page to watch for a task rather than something to know.
    pub watches: bool,
    /// A few tasks in an order, and who would do each.
    pub steps: Vec<zephium_core::product::PlanStep>,
}

/// What a button on a line of the bell does.
#[derive(Clone)]
pub(in crate::shell) enum Act {
    Flow(FlowIntent),
    Open(ResourceId),
    Page(CardId),
    /// The refusal of a page's question, by its number.
    Refuse(CardId, u64),
    Download(DownloadIntent),
    Decide(ResourceId, bool),
    /// Lets a plan begin as it stands now.
    Begin(ResourceId),
    /// The person's own task, in the list of all.
    Task(ResourceId),
    Tick(ResourceId),
    Later(Due),
    /// The hour of a task was heard, and nothing else.
    Heard(ResourceId),
    Space(SpaceId),
    /// Finished work was looked at.
    Looked(ResourceId),
    /// They know that it failed.
    Passed(ResourceId),
    /// Something a watched page showed: goes there, or only takes note.
    Finding(WatchKey, String, bool),
    Watch(WatchAsk),
    Got(SharedString),
    /// Their answer to exactly this request of a coding agent.
    Allow(
        CardId,
        zephium_host::cards::outside::protocol::RequestId,
        usize,
    ),
    /// Their answer to what a run asked, wherever that is.
    Reply(
        zephium_host::cards::runs::Key,
        zephium_host::cards::runs::Reply,
    ),
    Notification(u64, crate::shell::page_notices::Response),
}

impl Act {
    /// Whether it leads somewhere else, and is not dealt with on the spot.
    pub(super) fn goes(&self) -> bool {
        use crate::shell::page_notices::Response;
        matches!(
            self,
            Self::Open(_)
                | Self::Page(_)
                | Self::Task(_)
                | Self::Space(_)
                | Self::Finding(_, _, true)
                | Self::Notification(_, Response::Open)
        )
    }
}

/// One line of the bell.
#[derive(Clone)]
pub(in crate::shell) struct Need {
    pub key: SharedString,
    pub sign: Sign,
    pub tone: Tone,
    /// The agent that says it, in place of the sign.
    pub by: Option<RunState>,
    /// The run it is about.
    pub run: Option<ResourceId>,
    pub asks: SharedString,
    /// Who asks and where, over a question that stands for itself.
    pub over: SharedString,
    pub means: SharedString,
    pub facts: Vec<(&'static str, SharedString)>,
    /// When it was and what it belongs to.
    pub about: SharedString,
    /// The workspace it is asked in.
    pub place: Option<WorkspaceId>,
    /// In reading order; the last is the safe one or the plain next step.
    pub answers: Vec<(SharedString, ButtonKind, Act)>,
    pub waits: bool,
    /// The site they can say yes to once and for all, by its own name.
    pub always: Option<SharedString>,
    /// The plan that stands under it.
    pub plan: Option<ResourceId>,
    /// The run of a connected program whose question stands under it.
    pub asked: Option<ResourceId>,
    pub opens: Option<Act>,
    pub more: Vec<(Sign, &'static str, Act)>,
    /// Takes it off the list without doing anything else.
    pub leaves: Option<Act>,
}

impl Need {
    pub fn new(key: impl Into<SharedString>, sign: Sign, asks: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            sign,
            tone: Tone::Plain,
            by: None,
            run: None,
            asks: asks.into(),
            over: "".into(),
            means: "".into(),
            facts: vec![],
            about: "".into(),
            place: None,
            answers: vec![],
            waits: false,
            always: None,
            plan: None,
            asked: None,
            opens: None,
            more: vec![],
            leaves: None,
        }
    }

    /// What an answer is about, for a card that has no lines of its own for it.
    pub fn told(&self) -> SharedString {
        let means = (!self.means.is_empty()).then(|| self.means.to_string());
        let facts = self.facts.iter();
        let facts = facts.map(|(name, value)| format!("{name}: {}", value.replace('\n', ", ")));
        let lines: Vec<String> = means.into_iter().chain(facts).collect();
        lines.join("\n").into()
    }
}

/// Tells one question of a run from the next.
fn number(asked: &zephium_host::cards::runs::Asks) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut number = std::hash::DefaultHasher::new();
    (&asked.question, &asked.answers).hash(&mut number);
    number.finish()
}

/// What it belongs to, after the space it is in where that is another one.
pub(in crate::shell) fn named(
    name: Option<SharedString>,
    space: Option<SharedString>,
) -> SharedString {
    let parts = [space, name].into_iter().flatten();
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    parts.join(" · ").into()
}

/// The same in one line, for the day.
pub(in crate::shell) struct DayNeed {
    key: SharedString,
    pub sign: Sign,
    pub asks: SharedString,
    pub about: SharedString,
}

impl DayNeed {
    pub fn key(&self) -> &SharedString {
        &self.key
    }
}

impl Shell {
    pub(in crate::shell) fn day_changes(&self) -> Vec<DayNeed> {
        self.findings()
            .into_iter()
            .take(3)
            .map(|(r, f)| {
                let (title, change, details) = self.finding_words(r, f);
                DayNeed {
                    key: format!("watch-{}-{}", r.key.task, f.id).into(),
                    sign: Sign::Show,
                    asks: format!("{title} {change}").into(),
                    about: details.into(),
                }
            })
            .collect()
    }

    /// Shows what a watched page brought.
    pub(in crate::shell) fn open_change(
        &mut self,
        change: &SharedString,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let there = self
            .findings()
            .into_iter()
            .take(3)
            .find(|(r, f)| format!("watch-{}-{}", r.key.task, f.id) == change.as_ref())
            .map(|(r, f)| (r.key, f.id.clone()));
        if let Some((key, id)) = there {
            self.read_finding(key, &id, true, window, cx);
        }
    }

    /// Whether the question of this run can be answered without opening it.
    pub(super) fn answers_here(&self, run: ResourceId) -> bool {
        self.flow.stop.is_some() && self.asking_run() == Some(run)
    }

    /// What an agent does right now or needs from the person, in one line.
    pub(super) fn say_work(
        &self,
        run: ResourceId,
        state: zephium_core::product::TaskState,
    ) -> (RunState, SharedString) {
        use zephium_core::product::TaskState as T;
        #[cfg(test)]
        if let Some((_, doing)) = self.places.planner.pretends.iter().find(|p| p.0 == run) {
            let at = match state {
                T::NeedsYou => RunState::Waiting,
                _ => RunState::Working(Turning::Going),
            };
            return (at, doing.clone());
        }
        let runs = &self.store.state.runs;
        if let Some((_, card)) = runs.waiting.iter().find(|(key, _)| key.run == run) {
            let board = self.board.borrow();
            let title = board.faces.get(card).map(|f| f.title.clone());
            return (
                RunState::Waiting,
                match title.filter(|t| !t.is_empty()) {
                    Some(title) => format!("Needs to see “{title}”").into(),
                    None => "Needs to see a page".into(),
                },
            );
        }
        let row = runs.entries.get(&run);
        if let Some(asks) = row.and_then(|row| agent::asks(row)) {
            return (RunState::Waiting, asks);
        }
        match state {
            T::NeedsYou => (RunState::Waiting, "Needs your answer".into()),
            T::Done => (RunState::Done, "Ready to look at".into()),
            T::Cancelled => (RunState::Stopped, "The agent stopped".into()),
            T::Waiting => (RunState::Stopped, "The agent is paused".into()),
            _ => match row.filter(|row| row.live) {
                Some(row) => (
                    RunState::Working(Turning::Going),
                    agent::doing(row, &self.store),
                ),
                None if state == T::Running => (
                    RunState::Working(Turning::Going),
                    "The agent is on it".into(),
                ),
                None => (RunState::Starting, "About to start".into()),
            },
        }
    }

    /// Goes to an agent's work: to its question where it has one.
    pub(in crate::shell) fn open_work(
        &mut self,
        run: ResourceId,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let waiting = self.store.state.runs.waiting.iter();
        let mut page = waiting
            .filter(|(key, _)| key.run == run && key.scope().workspace == self.workspace())
            .map(|(_, card)| *card);
        if let Some(card) = page.next() {
            self.need_act(&Act::Page(card), window, cx);
        } else if self.answers_here(run) {
            self.show_bell(cx);
        } else {
            self.place_intent(PlaceIntent::OpenTask(run), window, cx);
        }
    }

    /// The run whose question stands in the window now.
    fn asking_run(&self) -> Option<ResourceId> {
        self.connected
            .agent
            .permission
            .and(self.connected.agent.key)
            .map(|key| key.run)
    }

    /// The step the person's own agent stopped before.
    pub(in crate::shell) fn stop_need(&self) -> Option<Need> {
        let stop = self.flow.stop.as_ref()?;
        let manual = self.connected.workflow.manual;
        let mut answers = vec![];
        if !manual {
            answers.push((
                stop.kind.allow().into(),
                ButtonKind::Usual,
                Act::Flow(FlowIntent::AllowOnce(self.flow_serial())),
            ));
        }
        answers.push((
            stop.kind.refuse(manual).into(),
            ButtonKind::Usual,
            Act::Flow(FlowIntent::DoItMyself(self.flow_serial())),
        ));
        answers.insert(
            0,
            (
                "Stop the run".into(),
                ButtonKind::Bare,
                Act::Flow(FlowIntent::Stop(self.flow_serial())),
            ),
        );
        let mut facts = stop.facts();
        if !manual
            && !self.connected.workflow.waiting
            && let Some(words) = self.spoken_agreement(stop)
        {
            facts.push(("Say", words.into()));
        }
        let about = Some(stop.command.clone()).filter(|c| !c.is_empty());
        Some(Need {
            place: self.workspace(),
            tone: stop.kind.tone(),
            about: about
                .or_else(|| self.running.as_ref().map(|run| run.view.asked.clone()))
                .unwrap_or_default(),
            means: if manual {
                "Complete this step yourself, then continue.".into()
            } else {
                stop.kind.means().into()
            },
            facts,
            always: stop.always.clone(),
            answers,
            waits: self.connected.workflow.waiting,
            ..Need::new(
                format!("stop-{}", self.flow_serial()),
                stop.kind.sign(),
                stop.step.clone(),
            )
        })
    }

    /// Everything that waits, the most pressing first: steps that would
    /// change something, pages, agents elsewhere, files, things to remember.
    pub(in crate::shell) fn needs(&self) -> Vec<Need> {
        let mut needs: Vec<Need> = self.stop_need().into_iter().collect();
        for asking in &self.asking {
            // An offer, or what the person is choosing from just now, is no
            // reason to come back to a page.
            if matches!(
                asking.question,
                Question::Keep { .. } | Question::SignIn { .. }
            ) {
                continue;
            }
            let (sign, tone, asks, means) = ask::words(asking);
            let mut answers = Vec::new();
            if !matches!(asking.question, Question::Certificate { .. }) {
                answers.push((
                    ask::refusal_name(&asking.question).into(),
                    ButtonKind::Bare,
                    Act::Refuse(asking.card, asking.id),
                ));
            }
            answers.push((
                "Go to the page".into(),
                ButtonKind::Usual,
                Act::Page(asking.card),
            ));
            needs.push(Need {
                tone,
                means,
                answers,
                opens: Some(Act::Page(asking.card)),
                ..Need::new(format!("page-{}", asking.id), sign, asks)
            });
        }
        for (key, card) in &self.store.state.runs.waiting {
            let here = key.scope().workspace == self.workspace();
            let task = self.places.tasks.tasks.iter().find(|t| t.id == key.run);
            let space = self.other_space(key.space);
            let title = here
                .then(|| self.board.borrow().faces.get(card)?.title.clone().into())
                .flatten();
            let asks = title.map_or_else(
                || "The agent needs a page that is not open".into(),
                |t: SharedString| format!("Show the agent “{t}”"),
            );
            let shows = if here {
                Act::Page(*card)
            } else {
                Act::Open(key.run)
            };
            needs.push(Need {
                tone: Tone::Wait,
                by: Some(RunState::Waiting),
                place: key.scope().workspace,
                about: named(task.map(|t| t.title.clone()), space),
                means: "It goes on as soon as you can see the page.".into(),
                opens: Some(shows.clone()),
                answers: vec![("Show the page".into(), ButtonKind::Usual, shows)],
                ..Need::new(format!("run-{}", key.run), Sign::Show, asks)
            });
        }
        for task in &self.places.tasks.tasks {
            let waits = self.store.state.runs.waiting.iter();
            if waits.into_iter().any(|(key, _)| key.run == task.id) {
                continue;
            }
            if let Some(q) = self.asked_by_program(task.id) {
                // Two rows for a task and its run would ask the same twice.
                if task.id == q.run && !q.answered {
                    let given = self.work.given.iter().find(|i| i.run == Some(q.run));
                    let home = named(
                        task.workspace.as_ref().map(|(_, name)| name.clone()),
                        task.space.clone(),
                    );
                    needs.push(Need {
                        place: Some(q.workspace),
                        tone: Tone::Wait,
                        by: Some(RunState::Waiting),
                        run: Some(q.run),
                        asked: Some(q.run),
                        over: named(Some(home), Some(self.program_name(q.client))),
                        // Its words are written in the row itself.
                        opens: given
                            .filter(|_| !self.writes_answer(q.id))
                            .map(|item| Act::Task(item.task)),
                        ..Need::new(format!("asked-{}", q.id), Sign::Agent, q.words.clone())
                    });
                }
                continue;
            }
            if let Some((key, asked)) = self.store.state.attention.asked.get(&task.id) {
                needs.push(self.run_asks(task, *key, asked));
                continue;
            }
            let failed = task.state == TaskState::Failed;
            if failed && self.places.passed.contains(&task.id) {
                continue;
            }
            if !failed && task.state != TaskState::Waiting || self.answers_here(task.id) {
                continue;
            }
            // Its run says the same, with the words of who does it.
            if !task.run && self.work.is_away(task.id) {
                continue;
            }
            let job = self.job_of(task.id).filter(|job| job.at == At::Asks);
            let wants = self.store.state.attention.wants.get(&task.id);
            let wants = wants.map(|wants| SharedString::from(wants.clone()));
            let asked = wants.or_else(|| job.as_ref().map(|job| job.line.clone()));
            let asked = asked.filter(|line| !line.is_empty()).or_else(|| {
                let run = self.store.state.runs.entries.get(&task.id)?;
                agent::asks(run)
            });
            let home = named(
                task.workspace.as_ref().map(|(_, name)| name.clone()),
                task.space.clone(),
            );
            let (asks, about, means) = match asked {
                Some(asked) if !failed => (
                    asked,
                    named(Some(home), Some(task.title.clone())),
                    "".into(),
                ),
                _ if !task.detail.is_empty() => (task.title.clone(), home, task.detail.clone()),
                _ => (
                    task.title.clone(),
                    home,
                    "It stopped at a step only you can allow. Open it to see the step.".into(),
                ),
            };
            let opens = Act::Open(task.id);
            let open = || vec![("Open".into(), ButtonKind::Usual, opens.clone())];
            // What is read whole in its line is answered here as well.
            let plainly = match failed {
                true => None,
                false => self.asks_plainly(task.id),
            };
            let (asks, means, answers) = match plainly {
                Some((card, it)) => {
                    // Where running it is no matter of course, not running it
                    // stands first.
                    let usual = it.answers.iter().any(|(_, usual, _)| *usual);
                    let each = it.answers.into_iter().map(|(name, usual, at)| {
                        let kind = match usual {
                            true => ButtonKind::Usual,
                            false => ButtonKind::Soft,
                        };
                        (name, kind, Act::Allow(card, it.request.clone(), at))
                    });
                    let mut each: Vec<_> = each.collect();
                    if usual {
                        each.reverse();
                    }
                    (it.asks, it.means, each)
                }
                None => (asks, means, open()),
            };
            needs.push(Need {
                place: task.workspace.as_ref().map(|(id, _)| *id),
                tone: if failed { Tone::Bad } else { Tone::Wait },
                by: Some(if failed {
                    RunState::Failed
                } else {
                    RunState::Waiting
                }),
                run: Some(task.id),
                about,
                means,
                opens: Some(Act::Open(task.id)),
                leaves: failed.then_some(Act::Passed(task.id)),
                answers,
                ..Need::new(
                    format!("task-{}", task.id),
                    if failed { Sign::Wrong } else { Sign::Agent },
                    asks,
                )
            });
        }
        for d in self.downloads.iter().filter(|d| d.got == Got::Held) {
            needs.push(Need {
                tone: Tone::Wait,
                means: "Files of this kind can harm your computer. Keep it only if you trust \
                        where it came from."
                    .into(),
                answers: vec![
                    (
                        "Keep".into(),
                        ButtonKind::Bare,
                        Act::Download(DownloadIntent::Keep(d.id.clone())),
                    ),
                    (
                        "Delete".into(),
                        ButtonKind::Usual,
                        Act::Download(DownloadIntent::Delete(d.id.clone())),
                    ),
                ],
                ..Need::new(
                    format!("download-{}", d.id),
                    Sign::Download,
                    format!("{} sent “{}”. Keep it?", d.site, d.name),
                )
            });
        }
        let (plans, known): (Vec<_>, Vec<_>) = self
            .places
            .suggestions
            .iter()
            .partition(|s| !s.steps.is_empty());
        needs.extend(plans.into_iter().map(|s| {
            let steps = self.plan_steps(s.id).unwrap_or(&s.steps);
            let titles = steps.iter().map(|step| step.title.as_str());
            let titles: Vec<_> = titles.collect();
            let mut need = Need::new(
                format!("plan-{}", s.id),
                Sign::Task,
                if steps.len() == 1 {
                    "Shall this begin?".into()
                } else {
                    format!("Shall these {} begin?", steps.len())
                },
            );
            need.means = titles.join(" · ").into();
            need.plan = Some(s.id);
            need.place = self.workspace();
            need.answers = vec![
                ("Not now".into(), ButtonKind::Bare, Act::Decide(s.id, false)),
                ("Begin".into(), ButtonKind::Usual, Act::Begin(s.id)),
            ];
            need
        }));
        needs.extend(known.into_iter().map(|s| Need {
            means: {
                match (s.watches, s.holds.is_empty()) {
                    (true, true) => "May Zephium watch this?".into(),
                    (true, false) => format!("May Zephium watch this? {}.", s.holds).into(),
                    (false, true) => "Remember this?".into(),
                    (false, false) => format!("Remember this {}?", s.holds).into(),
                }
            },
            about: s.from.clone(),
            answers: vec![
                ("No".into(), ButtonKind::Bare, Act::Decide(s.id, false)),
                (
                    if s.watches { "Watch it" } else { "Remember" }.into(),
                    ButtonKind::Usual,
                    Act::Decide(s.id, true),
                ),
            ],
            ..Need::new(
                format!("remember-{}", s.id),
                if s.watches { Sign::Show } else { Sign::Note },
                s.text.clone(),
            )
        }));
        needs
    }

    /// A question of a run, with the answers it offers.
    fn run_asks(
        &self,
        task: &super::TaskRow,
        key: zephium_host::cards::runs::Key,
        asked: &zephium_host::cards::runs::Asks,
    ) -> Need {
        // The first of them stands first.
        let answers = asked.answers.iter().rev().map(|answer| {
            let reply = zephium_host::cards::runs::Reply {
                words: answer.clone(),
                to: Some(asked.clone()),
            };
            (
                answer.clone().into(),
                ButtonKind::Usual,
                Act::Reply(key, reply),
            )
        });
        Need {
            place: Some(key.workspace),
            tone: Tone::Wait,
            by: Some(RunState::Waiting),
            run: Some(task.id),
            over: task.title.clone(),
            about: named(
                task.workspace.as_ref().map(|(_, name)| name.clone()),
                task.space.clone(),
            ),
            answers: answers.collect(),
            waits: self.places.replying.contains(&key.run),
            opens: Some(Act::Open(task.id)),
            // Another question is another line, so an answer that was meant
            // for this one finds nothing there.
            ..Need::new(
                format!("asks-{}-{:x}", task.id, number(asked)),
                Sign::Agent,
                asked.question.clone(),
            )
        }
    }

    /// Hands on what they said to a run that waits for it. They stay where
    /// they are.
    fn answer_run(
        &mut self,
        key: zephium_host::cards::runs::Key,
        reply: zephium_host::cards::runs::Reply,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if self.connected.agent.key == Some(key) {
            return self.reply_to(key, reply, window, cx);
        }
        let ask = zephium_host::cards::runs::RunAsk::Reply(key, reply);
        let asked = self.store.link.ask(Ask::Run(ask));
        self.places.replying.insert(key.run);
        let heard = move |s: &mut Self, done: Option<_>, _: &mut _, cx: &mut Context<Self>| {
            s.places.replying.remove(&key.run);
            if done.is_none() {
                s.notice("That did not get through. Open it to answer there.", cx);
            }
            cx.notify();
        };
        self.track(asked, true, Some(Box::new(heard)));
        cx.notify();
    }

    pub(in crate::shell) fn need_act(
        &mut self,
        act: &Act,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            Act::Flow(intent) => {
                if self.flow.stop.is_some() {
                    self.flow_intent(intent.clone(), cx)
                }
            }
            Act::Open(id) => {
                self.places.passed.insert(*id);
                self.place_intent(PlaceIntent::OpenTask(*id), window, cx)
            }
            Act::Passed(id) => {
                self.places.passed.insert(*id);
                cx.notify()
            }
            Act::Page(card) => {
                self.show_panel(None, cx);
                self.open_card(*card, window, cx);
            }
            Act::Refuse(card, id) => self.refuse(*card, *id, cx),
            Act::Download(intent) => self.download_intent(intent.clone(), cx),
            Act::Decide(id, keep) => self.place_intent(
                PlaceIntent::Decide {
                    suggestion: *id,
                    keep: *keep,
                },
                window,
                cx,
            ),
            Act::Begin(id) => self.begin_plan(*id, window, cx),
            Act::Task(id) => {
                self.ring(Some(*id), cx);
                self.open_pin(*id, window, cx);
            }
            Act::Tick(id) => {
                let done = PlannerEdit::Change(vec![*id], TaskChange::Complete);
                self.commit_plan(done, cx);
                self.ring(Some(*id), cx);
            }
            Act::Later(due) => self.put_off(due, cx),
            Act::Heard(id) => self.ring(Some(*id), cx),
            Act::Space(id) => self.select_space(*id, window, cx),
            Act::Looked(id) => {
                let looked = zephium_core::product::Intent::Reviewed(*id);
                self.enqueue(Ask::Edit(looked));
            }
            Act::Finding(key, id, open) => self.read_finding(*key, id, *open, window, cx),
            Act::Watch(ask) => self.change_watch(ask.clone()),
            Act::Notification(serial, response) => {
                self.respond_notice(*serial, *response, window, cx)
            }
            Act::Got(id) => self.got_seen(id, cx),
            Act::Reply(key, reply) => self.answer_run(*key, reply.clone(), window, cx),
            Act::Allow(card, request, n) => {
                let work = self.session_layer.read(cx).work(*card);
                if work.is_some_and(|work| work.asks_this(request)) {
                    self.answer_session(*card, *n, window, cx);
                }
            }
        }
    }
}
