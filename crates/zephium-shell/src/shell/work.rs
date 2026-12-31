//! What goes on and who does it, in one form for every place it stands in:
//! the day, a workspace, the hours and a task.

use std::sync::Arc;

use gpui::{
    div, AnyElement, Context, IntoElement, ParentElement as _, Pixels, RenderImage, SharedString,
    Styled,
};
use zephium_ui::maker::{Maker, MakerMark};
use zephium_ui::parts::{RunMark, RunState, Turning};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::Look;

use super::{creature, Shell};
use crate::model::{ResourceId, WorkspaceId};
use zephium_core::product::{self as p, WorkState};
use zephium_core::tasks::Date;
use zephium_host::cards::outside::Coder;

/// Who does a piece of work.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Doer {
    Zephium,
    /// Another agent, by the name the person knows it by.
    Agent(SharedString),
    /// Something that was recorded once.
    Workflow(SharedString),
}

impl Doer {
    pub fn name(&self) -> SharedString {
        match self {
            Self::Zephium => "Zephium".into(),
            Self::Agent(name) | Self::Workflow(name) => name.clone(),
        }
    }
    /// Who made it, where that is known.
    pub(super) fn maker(&self) -> Option<Maker> {
        let Self::Agent(name) = self else {
            return None;
        };
        (name != UNKNOWN).then(|| super::sessions::maker_of(name))
    }
}

/// Somebody whose name was never told.
const UNKNOWN: &str = "Another agent";

/// Where a piece of work stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    Planned,
    Working,
    /// It waits for an answer.
    Asks,
    /// It is there, and nobody has looked at it.
    Ready,
    Done,
    Stopped,
    Failed,
}

impl At {
    pub fn of(state: WorkState) -> Self {
        match state {
            WorkState::Planned => Self::Planned,
            WorkState::Working => Self::Working,
            WorkState::NeedsYou => Self::Asks,
            WorkState::Review => Self::Ready,
            WorkState::Done => Self::Done,
            WorkState::Paused | WorkState::Cancelled => Self::Stopped,
            WorkState::Failed => Self::Failed,
        }
    }
    pub(super) fn run(self) -> RunState {
        match self {
            Self::Planned => RunState::Starting,
            Self::Working => RunState::Working(Turning::Going),
            Self::Asks => RunState::Waiting,
            Self::Ready | Self::Done => RunState::Done,
            Self::Stopped => RunState::Stopped,
            Self::Failed => RunState::Failed,
        }
    }
}

/// One piece of work, as it stands now.
#[derive(Clone, Debug)]
pub(super) struct Job {
    pub id: ResourceId,
    pub title: SharedString,
    pub doer: Doer,
    pub at: At,
    /// What it does, asks, found or failed at.
    pub line: SharedString,
    /// When it began or is to begin, and when it ended.
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub place: Option<(WorkspaceId, SharedString)>,
}

/// Who does it, with the mark they are known by.
#[derive(Clone)]
pub(super) struct Face(Doer);

/// The mark of who does it.
pub(super) fn mark(doer: &Face, at: At, side: Pixels, look: &Look) -> AnyElement {
    let Face(doer) = doer;
    if at == At::Failed {
        return RunMark::new(at.run()).size(side).into_any_element();
    }
    match doer {
        Doer::Zephium => creature::works(at.run(), side),
        Doer::Workflow(_) => Glyph::new(Sign::Play)
            .size(side)
            .color(look.ink.secondary)
            .into_any_element(),
        Doer::Agent(name) => match doer.maker() {
            Some(maker) => MakerMark::new(maker)
                .size(side)
                .ink(look.ink.primary)
                .into_any_element(),
            None => div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(side)
                .rounded(side * 0.28)
                .bg(look.fill.quiet_on)
                .text_size(side * 0.62)
                .text_color(look.ink.secondary)
                .children(name.chars().next().map(|c| c.to_uppercase().to_string()))
                .into_any_element(),
        },
    }
}

/// So many questions of connected programs are read at once.
const ASKING: usize = 16;

/// When the person was last away, so that they can be told what they missed.
#[derive(Default)]
pub(super) struct Work {
    came: bool,
    /// They left the window, and have not come back.
    left: Option<i64>,
    away: Option<i64>,
    key: Option<(p::Scope, p::Revision, Date, Option<Date>)>,
    spans: Vec<p::WorkSpan>,
    /// The same of a day further away, while the hours show it.
    shown: Option<(Date, Vec<p::WorkSpan>)>,
    /// What was given to somebody and is not over, or was not long ago.
    pub given: Vec<p::WorkItem>,
    /// Plans the person changed before they let them begin.
    pub drafts: std::collections::HashMap<ResourceId, Vec<p::PlanStep>>,
    /// The coding agents on this machine, once somebody asked.
    pub coders: Option<Vec<Coder>>,
    pub(super) read: Option<gpui::Task<()>>,
    #[cfg(test)]
    pub pretend: Option<Pretend>,
    /// How often a check opened the words beside the name.
    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub unfolds: usize,
}

impl Work {
    pub fn item(&self, task: ResourceId) -> Option<&p::WorkItem> {
        self.given.iter().find(|item| item.task == task)
    }
    /// Somebody else has it, and what they do speaks for it.
    pub fn is_away(&self, task: ResourceId) -> bool {
        self.item(task)
            .is_some_and(|item| item.run.is_some() && item.assignment.doer != p::Doer::Person)
    }
    /// The person gave this run a task.
    pub fn was_given(&self, run: ResourceId) -> bool {
        self.given.iter().any(|item| item.run == Some(run))
    }
}

/// Being away for less than this is no absence.
const ABSENT: i64 = 20 * 60 * 1000;

impl Shell {
    pub(super) fn came_or_went(&mut self, here: bool) {
        let now = self.clock_ms();
        if !here {
            self.work.left.get_or_insert(now);
            return;
        }
        // The app was closed: what they opened last is when they left.
        let places = &self.store.state.places;
        let last = || places.active.iter().filter_map(|row| row.opened_ms).max();
        let first = !std::mem::replace(&mut self.work.came, true);
        let left = self.work.left.take().or_else(|| last().filter(|_| first));
        if let Some(left) = left.filter(|left| now - left >= ABSENT) {
            self.work.away = Some(left);
        }
    }

    /// Since when they were away, while that is still today or last night.
    pub(super) fn away_since(&self) -> Option<i64> {
        #[cfg(test)]
        if let Some(pretend) = &self.work.pretend {
            return pretend.away;
        }
        let today = self.today();
        self.work.away.filter(|ms| {
            spot(*ms).is_some_and(|(day, _)| day == today || day.add_days(1) == Some(today))
        })
    }

    pub(super) fn minute_now(&self) -> u16 {
        minute(self.clock_ms()).unwrap_or_default()
    }

    pub(super) fn clock_ms(&self) -> i64 {
        #[cfg(test)]
        if let Some(pretend) = &self.work.pretend {
            return pretend.now;
        }
        jiff::Timestamp::now().as_millisecond()
    }
}

/// The hour of a moment, here.
pub(super) fn hour(ms: i64) -> SharedString {
    minute(ms)
        .map(|m| super::places::words::clock(m).into())
        .unwrap_or_default()
}

pub(super) fn minute(ms: i64) -> Option<u16> {
    spot(ms).map(|(_, minute)| minute)
}

impl Shell {
    pub(super) fn doer_face(&self, doer: &Doer) -> Face {
        Face(doer.clone())
    }

    /// Everything somebody else does for the person, what is over last.
    pub(super) fn jobs(&self) -> Vec<Job> {
        #[cfg(test)]
        if let Some(pretend) = &self.work.pretend {
            return pretend.jobs.clone();
        }
        let shown = self.work.shown.iter().flat_map(|(_, spans)| spans);
        let mut jobs: Vec<_> = self
            .work
            .spans
            .iter()
            .chain(shown)
            .filter_map(|span| self.job(span))
            .collect();
        jobs.sort_by_key(|job| (job.to.is_some(), job.to, job.from));
        jobs.dedup_by_key(|job| job.id);
        jobs
    }

    /// The piece of work a run is.
    pub(super) fn job_of(&self, run: ResourceId) -> Option<Job> {
        #[cfg(test)]
        if let Some(pretend) = &self.work.pretend {
            return pretend.jobs.iter().find(|job| job.id == run).cloned();
        }
        let of = |span: &&p::WorkSpan| span.source == p::Proof::Run(run);
        self.work.spans.iter().find(of).and_then(|s| self.job(s))
    }

    /// Work that broke off is not over and not paused, whatever an answer
    /// before it left behind: every place says that it failed, and why.
    pub(super) fn tell_failed(&mut self) {
        use super::places::TaskState as T;
        let mut failed = Vec::new();
        for task in &self.places.tasks.tasks {
            if task.state == T::Running {
                self.places.passed.remove(&task.id);
            }
            if !task.run || !matches!(task.state, T::Done | T::Paused) {
                continue;
            }
            let run = self.store.state.runs.entries.get(&task.id);
            let said = match run {
                Some(run) if run.live => None,
                Some(run) if run.error.is_some() => Some(super::connect::agent::said_of(run)),
                _ => self
                    .job_of(task.id)
                    .filter(|job| job.at == At::Failed)
                    .map(|job| job.line),
            };
            failed.extend(said.map(|said| (task.id, said)));
        }
        for (id, said) in failed {
            let mut tasks = self.places.tasks.tasks.iter_mut();
            if let Some(task) = tasks.find(|task| task.id == id) {
                task.state = T::Failed;
                task.detail = said;
                task.fresh = false;
            }
        }
    }

    /// Whether it goes on in a program of its own, where it is answered too.
    pub(super) fn runs_elsewhere(&self, run: ResourceId) -> bool {
        let mut spans = self.work.spans.iter();
        spans.any(|span| {
            span.source == p::Proof::Run(run)
                && matches!(span.doer, p::Doer::Offered(_) | p::Doer::Session(_))
        })
    }

    /// The mark of whoever does this run, and of nobody else.
    pub(super) fn run_mark(
        &self,
        run: ResourceId,
        state: RunState,
        side: Pixels,
        look: &Look,
    ) -> AnyElement {
        match self.job_of(run) {
            Some(job) if job.doer != Doer::Zephium => {
                mark(&self.doer_face(&job.doer), job.at, side, look)
            }
            _ => creature::works(state, side),
        }
    }

    /// What somebody else does; the person's own time is no job.
    fn job(&self, span: &p::WorkSpan) -> Option<Job> {
        let id = match (span.source, &span.doer) {
            (_, p::Doer::Person) => return None,
            (p::Proof::Run(id) | p::Proof::Task(id), _) => id,
            _ => return None,
        };
        let place = span.workspace.and_then(|id| {
            let places = &self.store.state.places;
            let mut rows = places.active.iter();
            rows.find(|row| row.id == id)
                .map(|row| (id, row.name.clone().into()))
        });
        Some(Job {
            id,
            title: span.title.clone().into(),
            doer: self.doer(&span.doer, id),
            at: At::of(span.state),
            line: span.line.clone().into(),
            from: Some(span.start_ms),
            to: span.end_ms,
            place,
        })
    }

    /// A picture of what came of it, where it left one.
    pub(super) fn outcome_picture_of(&self, run: ResourceId) -> Option<Arc<RenderImage>> {
        #[cfg(test)]
        if let Some(pretend) = &self.work.pretend {
            return pretend.pictures.get(&run).cloned();
        }
        let mut tasks = self.places.tasks.tasks.iter();
        let outcome = tasks.find(|t| t.id == run)?.outcome.as_ref()?;
        outcome.picture.clone()
    }

    pub(super) fn doer(&self, doer: &p::Doer, id: ResourceId) -> Doer {
        let known = || {
            let task = self.places.tasks.tasks.iter().find(|t| t.id == id);
            task.and_then(|t| t.by.clone())
        };
        match doer {
            p::Doer::Person | p::Doer::Zephium => Doer::Zephium,
            p::Doer::Coding { agent, .. } => {
                Doer::Agent(Coder::named(agent).map_or_else(|| UNKNOWN.into(), |c| c.name.into()))
            }
            p::Doer::Workflow(flow) => {
                let known = self.store.state.attention.workflows.get(flow);
                Doer::Workflow(known.map_or_else(|| "A workflow".into(), |w| w.name.clone().into()))
            }
            p::Doer::Offered(_) | p::Doer::Session(_) => {
                let program = |client: &ResourceId| {
                    let mut all = self.programs();
                    all.find(|(id, _)| id == client).map(|(_, name)| name)
                };
                let named = match doer {
                    p::Doer::Offered(client) => program(client),
                    p::Doer::Session(run) => self.working.who.get(run).cloned(),
                    _ => None,
                };
                let name = named.or_else(known);
                Doer::Agent(name.unwrap_or_else(|| UNKNOWN.into()))
            }
        }
    }

    /// Reads what others do around today, and on the day the hours show.
    pub(super) fn refresh_work(&mut self, cx: &mut Context<Self>) {
        let ((scope, rev), today) = (self.store.scope(), self.today());
        let near = |day: Date| {
            [Some(day), day.add_days(1)].contains(&Some(today)) || today.add_days(1) == Some(day)
        };
        let shown = self.shown_day().filter(|day| !near(*day));
        let key = (scope, rev, today, shown);
        if self.store.link.private || self.work.key == Some(key) {
            return;
        }
        if self.work.key.is_some_and(|(old, ..)| old != scope) {
            self.work.spans.clear();
            self.work.given.clear();
            self.work.shown = None;
        }
        self.work.key = Some(key);
        let (Some(from), Some(until)) = (
            today.add_days(-1).and_then(midnight),
            today.add_days(2).and_then(midnight),
        ) else {
            return;
        };
        let outside = self.connected.outside.clone();
        let other = shown.and_then(|day| Some((day, midnight(day)?, midnight(day.add_days(1)?)?)));
        self.work.read = Some(cx.spawn(async move |weak, cx| {
            let time = |from, until| {
                super::places::load(&weak, cx, scope, move |link| {
                    link.work(p::WorkRead::Time(from, until))
                })
            };
            let given = super::places::load(&weak, cx, scope, move |link| {
                link.work(p::WorkRead::Given(from))
            });
            let (spans, given) = futures_util::future::join(time(from, until), given).await;
            // Whoever does it from outside may have asked something.
            let mut asking = Vec::new();
            if let Ok(p::WorkView::Time(page)) = &spans {
                let asks = |span: &&p::WorkSpan| {
                    matches!(span.doer, p::Doer::Offered(_))
                        && matches!(span.state, WorkState::NeedsYou | WorkState::Paused)
                };
                let rows = page.rows.iter().filter(asks);
                let runs = rows.filter_map(|span| match span.source {
                    p::Proof::Run(run) => Some(run),
                    _ => None,
                });
                asking.extend(runs.take(ASKING));
            }
            let mut asked = Vec::new();
            if let Some(outside) = outside {
                for run in asking {
                    asked.extend(outside.question(scope, run).await.ok().flatten());
                }
            }
            let other = match other {
                Some((day, from, until)) => time(from, until).await.ok().map(|view| (day, view)),
                None => None,
            };
            let _ = weak.update(cx, |s, cx| {
                s.work.read = None;
                if s.work.key != Some(key) {
                    return;
                }
                let Ok(p::WorkView::Time(page)) = spans else {
                    s.work.key = None;
                    return;
                };
                s.work.spans = page.rows;
                s.set_program_questions(asked, cx);
                if let Ok(p::WorkView::Plan(page, _)) = given {
                    s.work.given = page.rows;
                    s.make_room(cx);
                }
                s.work.shown = other.and_then(|(day, view)| match view {
                    p::WorkView::Time(page) => Some((day, page.rows)),
                    _ => None,
                });
                s.tell_failed();
                cx.notify();
                s.day_layer.update(cx, |_, cx| cx.notify());
            });
        }));
    }
}

pub(super) fn midnight(day: Date) -> Option<i64> {
    let date = jiff::civil::Date::new(
        day.year().try_into().ok()?,
        day.month() as i8,
        day.day() as i8,
    );
    let zone = jiff::tz::TimeZone::system();
    let at = date.ok()?.to_zoned(zone).ok()?.timestamp();
    Some(at.as_millisecond())
}

/// The day and the minute of a moment, here.
pub(super) fn spot(ms: i64) -> Option<(Date, u16)> {
    let at = jiff::Timestamp::from_millisecond(ms).ok()?;
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    let (year, month, day) = (at.year().try_into().ok()?, at.month() as u8, at.day() as u8);
    let day = Date::new(year, month, day)?;
    Some((day, at.hour() as u16 * 60 + at.minute() as u16))
}

/// An evening for the pictures.
#[cfg(test)]
pub(super) struct Pretend {
    pub now: i64,
    pub away: Option<i64>,
    pub jobs: Vec<Job>,
    pub asks: Vec<Asked>,
    pub pictures: std::collections::HashMap<ResourceId, Arc<RenderImage>>,
}

#[cfg(test)]
pub(super) struct Asked {
    pub about: &'static str,
    pub asks: &'static str,
    pub means: &'static str,
    pub answers: Vec<&'static str>,
    pub place: Option<WorkspaceId>,
}

#[cfg(test)]
impl Pretend {
    pub fn waits(&self) -> Vec<super::places::Need> {
        use super::places::{Act, Need};
        let asked = self.asks.iter().map(|asked| {
            let answers = asked.answers.iter().map(|name| {
                let act = Act::Open(ResourceId::from(1u128));
                ((*name).into(), zephium_ui::parts::ButtonKind::Usual, act)
            });
            Need {
                about: asked.about.into(),
                means: asked.means.into(),
                answers: answers.collect(),
                place: asked.place,
                waits: true,
                ..Need::new("asked", Sign::Agent, asked.asks)
            }
        });
        asked.collect()
    }
}
