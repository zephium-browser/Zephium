//! What needs the person: every open question in one list, each with enough
//! to decide and its answers beside it.

use gpui::{
    div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled,
};
use zephium_ui::parts::place::{Empty, PlaceHead};
use zephium_ui::parts::{Ask, Button, ButtonKind, RunState, Tone, Turning};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::space;

use super::hands::At;
use super::{act, Panel, PlaceIntent, TaskState};
use crate::model::{CardId, ResourceId};
use crate::shell::ask::{self, Question};
use crate::shell::connect::agent;
use crate::shell::downloads::{DownloadIntent, Got};
use crate::shell::flow::FlowIntent;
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
}

/// What a button on a question does.
#[derive(Clone)]
enum Act {
    Flow(FlowIntent),
    Open(ResourceId),
    Page(CardId),
    /// The refusal of a page's question, by its number.
    Refuse(CardId, u64),
    Download(DownloadIntent),
    Decide(ResourceId, bool),
}

pub(super) struct Need {
    key: SharedString,
    sign: Sign,
    tone: Tone,
    over: Option<SharedString>,
    asks: SharedString,
    means: SharedString,
    facts: Vec<(&'static str, SharedString)>,
    aside: Option<(&'static str, Act)>,
    /// In reading order; the last is the safe one or the plain next step.
    answers: Vec<(SharedString, ButtonKind, Act)>,
    waits: bool,
}

/// What it belongs to, after the space it is in where that is another one.
fn named(name: Option<SharedString>, space: Option<SharedString>) -> Option<SharedString> {
    let parts: Vec<_> = [space, name].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" · ").into())
}

/// The same in one line, for the day.
pub(in crate::shell) struct DayNeed {
    key: SharedString,
    pub sign: Sign,
    pub tone: Tone,
    pub asks: SharedString,
    pub about: SharedString,
}

impl Shell {
    pub(in crate::shell) fn day_needs(&self) -> Vec<DayNeed> {
        // What an answer would mean is said where it is given.
        let short = |need: Need| DayNeed {
            key: need.key,
            sign: need.sign,
            tone: need.tone,
            asks: need.asks,
            about: need.over.unwrap_or(need.means),
        };
        self.needs().into_iter().map(short).collect()
    }
    pub(in crate::shell) fn day_changes(&self) -> Vec<DayNeed> {
        self.findings()
            .into_iter()
            .take(3)
            .map(|(r, f)| {
                let (title, change, details) = self.finding_words(r, f);
                DayNeed {
                    key: format!("watch-{}-{}", r.key.task, f.id).into(),
                    sign: Sign::Show,
                    tone: Tone::Plain,
                    asks: format!("{title} {change}").into(),
                    about: details.into(),
                }
            })
            .collect()
    }

    /// Goes to where this is answered: the work or the page itself, else the
    /// list of everything that waits.
    pub(in crate::shell) fn go_to_need(
        &mut self,
        need: &DayNeed,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if need.key.starts_with("watch-")
            && let Some((key, id)) = self
                .findings()
                .into_iter()
                .take(3)
                .find(|(r, f)| format!("watch-{}-{}", r.key.task, f.id) == need.key.as_ref())
                .map(|(r, f)| (r.key, f.id.clone()))
        {
            return self.read_finding(key, &id, true, window, cx);
        }
        let mut needs = self.needs().into_iter();
        let there = needs.find(|known| known.key == need.key);
        match there.and_then(|mut known| known.answers.pop()) {
            Some((_, _, act @ (Act::Open(_) | Act::Page(_)))) => self.need_act(&act, window, cx),
            _ => self.show_panel(Some(Panel::Needs), cx),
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
    pub(super) fn open_work(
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
            self.show_panel(Some(Panel::Needs), cx);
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

    /// Everything that waits, the most pressing first: steps that would
    /// change something, pages, agents elsewhere, files, things to remember.
    pub(super) fn needs(&self) -> Vec<Need> {
        let mut needs = Vec::new();
        if let Some(stop) = &self.flow.stop {
            let manual = self.connected.workflow.manual;
            let mut answers = vec![];
            if !manual {
                answers.push((
                    stop.kind.allow().into(),
                    ButtonKind::Usual,
                    Act::Flow(FlowIntent::AllowOnce),
                ));
            }
            answers.push((
                stop.kind.refuse(manual).into(),
                ButtonKind::Usual,
                Act::Flow(FlowIntent::DoItMyself),
            ));
            let mut facts = Vec::new();
            if !stop.site.is_empty() {
                facts.push(("On", stop.site.clone()));
            }
            if let Some(target) = &stop.target {
                facts.push((stop.kind.to(), target.clone()));
            }
            needs.push(Need {
                key: "stop".into(),
                sign: stop.kind.sign(),
                tone: stop.kind.tone(),
                over: (!stop.command.is_empty())
                    .then(|| stop.command.clone())
                    .or_else(|| self.running.as_ref().map(|run| run.view.asked.clone())),
                asks: stop.step.clone(),
                means: if manual {
                    "Complete this step yourself, then continue.".into()
                } else {
                    stop.kind.means().into()
                },
                facts,
                aside: Some(("Stop the run", Act::Flow(FlowIntent::Stop))),
                answers,
                waits: self.connected.workflow.waiting,
            });
        }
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
                key: format!("page-{}", asking.id).into(),
                sign,
                tone,
                over: None,
                asks,
                means,
                facts: vec![],
                aside: None,
                answers,
                waits: false,
            });
        }
        for (key, card) in &self.store.state.runs.waiting {
            let here = key.scope().workspace == self.workspace();
            let task = self.places.tasks.tasks.iter().find(|t| t.id == key.run);
            let space = self.other_space(key.space);
            let title = here
                .then(|| self.board.borrow().faces.get(card)?.title.clone().into())
                .flatten();
            needs.push(Need {
                key: format!("run-{}", key.run).into(),
                sign: Sign::Show,
                tone: Tone::Wait,
                over: named(task.map(|t| t.title.clone()), space),
                asks: title.map_or_else(
                    || "The agent needs a page that is not open".into(),
                    |t: SharedString| format!("Show the agent “{t}”").into(),
                ),
                means: "It goes on as soon as you can see the page.".into(),
                facts: vec![],
                aside: None,
                answers: vec![(
                    "Show the page".into(),
                    ButtonKind::Usual,
                    if here {
                        Act::Page(*card)
                    } else {
                        Act::Open(key.run)
                    },
                )],
                waits: false,
            });
        }
        for task in &self.places.tasks.tasks {
            let waits = self.store.state.runs.waiting.iter();
            if waits.into_iter().any(|(key, _)| key.run == task.id) {
                continue;
            }
            let failed = task.state == TaskState::Failed;
            if !failed && task.state != TaskState::Waiting || self.answers_here(task.id) {
                continue;
            }
            needs.push(Need {
                key: format!("task-{}", task.id).into(),
                sign: if failed { Sign::Wrong } else { Sign::Agent },
                tone: if failed { Tone::Bad } else { Tone::Wait },
                over: named(
                    task.workspace.as_ref().map(|(_, name)| name.clone()),
                    task.space.clone(),
                ),
                asks: task.title.clone(),
                means: if task.detail.is_empty() {
                    let run = self.store.state.runs.entries.get(&task.id);
                    run.and_then(|run| agent::asks(run)).unwrap_or_else(|| {
                        "It stopped at a step only you can allow. Open it to see the step.".into()
                    })
                } else {
                    task.detail.clone()
                },
                facts: vec![],
                aside: None,
                answers: vec![("Open".into(), ButtonKind::Usual, Act::Open(task.id))],
                waits: false,
            });
        }
        for d in self.downloads.iter().filter(|d| d.got == Got::Held) {
            needs.push(Need {
                key: format!("download-{}", d.id).into(),
                sign: Sign::Download,
                tone: Tone::Wait,
                over: None,
                asks: format!("{} sent “{}”. Keep it?", d.site, d.name).into(),
                means: "Files of this kind can harm your computer. Keep it only if you trust \
                        where it came from."
                    .into(),
                facts: vec![],
                aside: None,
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
                waits: false,
            });
        }
        needs.extend(self.places.suggestions.iter().map(|s| {
            Need {
                key: format!("remember-{}", s.id).into(),
                sign: if s.watches { Sign::Show } else { Sign::Note },
                tone: Tone::Plain,
                over: Some(
                    if s.watches {
                        "Zephium would watch a page for you"
                    } else {
                        "Zephium would like to remember"
                    }
                    .into(),
                ),
                asks: s.text.clone(),
                means: match (s.from.is_empty(), s.holds.is_empty()) {
                    (true, true) => "".into(),
                    (true, false) => format!("Kept {}.", s.holds).into(),
                    (false, true) => s.from.clone(),
                    (false, false) => format!("{}. Kept {}.", s.from, s.holds).into(),
                },
                facts: vec![],
                aside: None,
                answers: vec![
                    ("No".into(), ButtonKind::Bare, Act::Decide(s.id, false)),
                    (
                        if s.watches { "Watch it" } else { "Remember" }.into(),
                        ButtonKind::Usual,
                        Act::Decide(s.id, true),
                    ),
                ],
                waits: false,
            }
        }));
        needs
    }

    fn need_act(&mut self, act: &Act, window: &mut gpui::Window, cx: &mut Context<Self>) {
        match act {
            Act::Flow(intent) => {
                if self.flow.stop.is_some() {
                    self.flow_intent(intent.clone(), cx)
                }
            }
            Act::Open(id) => self.place_intent(PlaceIntent::OpenTask(*id), window, cx),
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
        }
    }

    pub(super) fn render_needs(
        &mut self,
        wide: Pixels,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let needs = self.needs();
        let running = self
            .places
            .tasks
            .tasks
            .iter()
            .filter(|t| t.state == TaskState::Running)
            .count();
        let mut list = div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .w(wide)
            .mx_auto()
            .pb(space::s32());
        list = list.children(self.watch_list(
            wide,
            window.last_input_was_keyboard() || window.last_input_was_touch(),
            cx,
        ));
        if needs.is_empty() && self.connected.watch.rows.is_empty() {
            let about = match running {
                0 => "Requests from pages, agents and downloads will appear here.".to_owned(),
                1 => "One task is running. You’ll see any requests here.".to_owned(),
                n => format!("{n} tasks are running. You’ll see any requests here."),
            };
            let mut empty = Empty::new("Nothing needs you", about);
            if running > 0 {
                empty = empty.action(
                    Button::new("see-tasks", "View tasks").on_press(act(cx, |this, _, cx| {
                        this.show_panel(Some(Panel::Tasks), cx)
                    })),
                );
            }
            list = list.child(empty);
        }
        for need in needs {
            let key = need.key.clone();
            let button = |n: usize, name: SharedString, kind: ButtonKind, what: Act| {
                Button::new(SharedString::from(format!("{key}-{n}")), name)
                    .kind(kind)
                    .disabled(need.waits)
                    .on_press(act(cx, move |this, window, cx| {
                        this.need_act(&what, window, cx)
                    }))
            };
            let mut card = Ask::new(need.key.clone(), need.sign, need.asks)
                .flat()
                .tone(need.tone)
                .means(need.means);
            if let Some(over) = need.over {
                card = card.over(over);
            }
            for (name, value) in need.facts {
                card = card.fact(name, value);
            }
            if let Some((name, what)) = need.aside {
                card = card.aside(button(9, name.into(), ButtonKind::Bare, what));
            }
            for (n, (name, kind, what)) in need.answers.into_iter().enumerate() {
                card = card.answer(button(n, name, kind, what));
            }
            list = list.child(card);
        }
        self.place_frame(At::Middle, "needs-place", cx)
            .gap(space::s16())
            .child(
                div()
                    .flex_none()
                    .w(wide)
                    .mx_auto()
                    .child(PlaceHead::new("Needs you")),
            )
            .child(
                div()
                    .id("needs-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.places.hands.middle.scroll)
                    .child(list),
            )
            .into_any_element()
    }
}
