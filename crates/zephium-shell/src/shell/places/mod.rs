//! The places a person lives in beside the workspaces: what needs them, their
//! tasks, and what Zephium knows. Each takes the canvas's room. They draw
//! plain values the host sets; choices go back as [`PlaceIntent`].

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement, IntoElement, ParentElement, RenderImage, SharedString, Styled,
    UniformListScrollHandle, Window,
};
pub(in crate::shell) use settings_owned::about;
use zephium_core::tasks::Date;
use zephium_ui::parts::inline::InputState;
use zephium_ui::parts::place::column;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, ActiveLook as _};

use super::Shell;
use crate::model::{ResourceId, SpaceId, WorkspaceId};

// Only reads and receipt-backed creation may be replayed. A full writer
// queue or a lost reply must not leave the first frame permanently empty.
async fn load<T, F: Future<Output = Result<T, crate::model::Error>>>(
    weak: &gpui::WeakEntity<Shell>,
    cx: &gpui::AsyncApp,
    scope: zephium_core::product::Scope,
    request: impl Fn(&zephium_host::contract::Window) -> F,
) -> Result<T, crate::model::Error> {
    use crate::model::Error;
    let mut attempt = 0;
    loop {
        let read = weak
            .read_with(cx, |s, _| {
                (s.store.scope().0 == scope).then(|| request(&s.store.link))
            })
            .ok()
            .flatten()
            .ok_or(Error::Missing)?;
        let error = match read.await {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        let Some(delay) = zephium_host::contract::read_backoff(error, attempt) else {
            return Err(error);
        };
        cx.background_executor().timer(delay).await;
        attempt += 1;
    }
}

mod bookmarks;
pub(super) mod books;
mod downloads;
pub(super) mod everyday;
mod halt;
mod history;
mod hours;
pub(super) mod keys;
mod lexicon;
mod needs;
mod passwords;
pub(super) mod people;
mod person;
mod planner;
mod settings;
mod settings_owned;
mod start;
mod start_field;
mod start_mark;
mod system;
mod tasks;

#[cfg(target_os = "macos")]
fn week_start() -> u8 {
    ((objc2_foundation::NSCalendar::currentCalendar().firstWeekday() + 5) % 7) as u8
}

#[cfg(windows)]
fn week_start() -> u8 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocaleInfoEx(locale: *const u16, kind: u32, data: *mut u16, count: i32) -> i32;
    }
    let mut day = [0u16; 2];
    // LOCALE_IFIRSTDAYOFWEEK, user default. The buffer holds a digit and NUL.
    if unsafe { GetLocaleInfoEx(std::ptr::null(), 0x100c, day.as_mut_ptr(), 2) } == 2
        && (48..=54).contains(&day[0])
    {
        (day[0] - 48) as u8
    } else {
        0
    }
}

pub mod words;

pub(super) use needs::DayNeed;
pub use needs::Suggestion;
pub use settings::Group as SettingsGroup;
pub use start::Step as StartStep;
pub use system::{Fact, Known, Outside};
pub use words::Written;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    Agent,
    Brief,
    Needs,
    Tasks,
    Notes,
    Time,
    Knows,
    Settings,
    History,
    Bookmarks,
    Downloads,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    /// Not begun: the person's, or an agent's that waits for its day.
    Ready,
    Running,
    /// Stopped by the person or a restart; it can go on.
    Paused,
    /// Stopped for the person: a step to allow, a sign-in, a choice.
    Waiting,
    Failed,
    Stopped,
    Done,
}

#[derive(Clone)]
pub struct TaskRow {
    pub id: ResourceId,
    pub title: SharedString,
    pub state: TaskState,
    /// Where it stands, in words: "Reading 3 pages", "Send the email to Anna?".
    pub detail: SharedString,
    pub workspace: Option<(WorkspaceId, SharedString)>,
    /// Who does it, when it is neither the person nor Zephium.
    pub by: Option<SharedString>,
    pub due: Option<Date>,
    pub time: Option<SharedString>,
    pub repeat: Option<SharedString>,
    /// An agent does it.
    pub agent: bool,
    /// Work that runs by itself, not something a person ticks off.
    pub run: bool,
    /// Done, and nobody has looked at it yet.
    pub fresh: bool,
    /// What came of it.
    pub outcome: Option<Outcome>,
    /// The space it is in, where that is not the one shown.
    pub space: Option<SharedString>,
}

/// What came of work that ended.
#[derive(Clone, Default)]
pub struct Outcome {
    /// The result in one line.
    pub line: SharedString,
    pub picture: Option<Arc<RenderImage>>,
    /// When it ended, in words: "07:40", "Yesterday".
    pub when: Option<SharedString>,
}

impl TaskRow {
    pub fn new(id: ResourceId, title: impl Into<SharedString>, state: TaskState) -> Self {
        Self {
            id,
            title: title.into(),
            state,
            detail: SharedString::default(),
            workspace: None,
            by: None,
            due: None,
            time: None,
            repeat: None,
            agent: false,
            run: false,
            fresh: false,
            outcome: None,
            space: None,
        }
    }

    pub(super) fn is_over(&self) -> bool {
        matches!(self.state, TaskState::Done | TaskState::Stopped)
    }
}

#[derive(Clone, Default)]
pub struct TasksView {
    pub tasks: Vec<TaskRow>,
    pub outside: Vec<Outside>,
}

/// What the person did in these places, for the host.
#[derive(Clone, Debug)]
pub enum PlaceIntent {
    OpenTask(ResourceId),
    OpenWorkspace(WorkspaceId),
    Write {
        task: Written,
        agent: bool,
    },
    Complete(ResourceId),
    Reopen(ResourceId),
    /// Gives an agent's task to it now.
    Start(ResourceId, String, Option<WorkspaceId>),
    CutAccess(ResourceId),
    Correct {
        fact: ResourceId,
        text: String,
    },
    Forget(ResourceId),
    Teach(String),
    Decide {
        suggestion: ResourceId,
        keep: bool,
    },
}

type Line = (Entity<InputState>, gpui::Subscription);

#[derive(Default)]
struct Position {
    scroll: gpui::ScrollHandle,
    list: UniformListScrollHandle,
    cursor: Option<ResourceId>,
    beside: bool,
    line: Option<Line>,
    to_agent: bool,
    planner: Option<Box<planner::Planner>>,
}

#[derive(Default)]
pub struct PlacesState {
    pub(super) coder: usize,
    brief_kind: usize,
    saving_brief: bool,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) control: crate::shell::check::Target,
    scope: Option<zephium_core::product::Scope>,
    trail: Vec<Panel>,
    positions: HashMap<Panel, Position>,
    planner: planner::Planner,
    today_badge: planner::TodayBadge,
    books: books::Books,
    hours: hours::Hours,
    beside: bool,
    ticks: Vec<planner::Tick>,
    pub(super) open: Option<Panel>,
    pub(super) today: Option<Date>,
    pub(super) tasks: TasksView,
    known: Vec<Known>,
    pub(super) suggestions: Vec<Suggestion>,
    /// When each workspace was last open, in words.
    pub(super) visits: HashMap<WorkspaceId, SharedString>,
    /// It was just opened and has not taken the keyboard yet.
    arriving: bool,
    focus: Option<FocusHandle>,
    /// The line new things are written on, and what was understood.
    line: Option<Line>,
    written: Option<Written>,
    to_agent: bool,
    editing: Option<(ResourceId, Entity<InputState>, gpui::Subscription)>,
    cursor: Option<ResourceId>,
    done_open: bool,
    list: UniformListScrollHandle,
    scroll: gpui::ScrollHandle,
}

impl PlacesState {
    fn move_to(
        &mut self,
        panel: Option<Panel>,
        scope: zephium_core::product::Scope,
        cx: &Context<Shell>,
    ) -> bool {
        // A place occurs at most once in the return path. Never carry an
        // editor or its input across a profile, space or workspace change.
        if self.scope != Some(scope) {
            if self.scope.is_some_and(|old| old.profile != scope.profile) {
                self.books = Default::default();
                self.hours = Default::default();
            }
            self.positions.clear();
            self.trail.clear();
            self.scope = Some(scope);
        } else if let Some(old) = self.open {
            if old == Panel::Notes {
                self.books.end_folder(&mut self.line);
            }
            let planner = (old == Panel::Tasks).then(|| {
                self.planner.pause();
                Box::new(std::mem::take(&mut self.planner))
            });
            self.positions.insert(
                old,
                Position {
                    scroll: std::mem::take(&mut self.scroll),
                    list: std::mem::take(&mut self.list),
                    cursor: self.cursor,
                    beside: self.beside,
                    line: self.line.take(),
                    to_agent: self.to_agent,
                    planner,
                },
            );
            if let Some(next) = panel {
                if let Some(index) = self.trail.iter().position(|p| *p == next) {
                    self.trail.truncate(index);
                } else {
                    self.trail.push(old);
                }
            } else {
                self.trail.clear();
                self.positions.retain(|p, pos| {
                    matches!(
                        p,
                        Panel::Tasks | Panel::Knows | Panel::Time | Panel::Agent | Panel::Brief
                    ) && (pos
                        .line
                        .as_ref()
                        .is_some_and(|(l, _)| !l.read(cx).value().is_empty())
                        || pos.planner.as_ref().is_some_and(|plan| plan.has_draft(cx)))
                });
            }
        }
        let saved = panel.and_then(|p| self.positions.remove(&p));
        let returning = saved.is_some();
        let position = saved.unwrap_or_default();
        self.planner = position.planner.map(|p| *p).unwrap_or_default();
        self.beside = if returning { position.beside } else { true };
        if !returning && panel == Some(Panel::Tasks) {
            self.planner.split = true;
        }
        self.arriving = panel.is_some();
        self.open = panel;
        self.editing = None;
        self.cursor = position.cursor;
        self.line = position.line;
        self.to_agent = position.to_agent;
        self.scroll = position.scroll;
        self.list = position.list;
        returning
    }
}

impl gpui::EventEmitter<PlaceIntent> for Shell {}

impl Shell {
    pub fn set_tasks(&mut self, tasks: TasksView, cx: &mut Context<Self>) {
        self.places.tasks = tasks;
        self.refresh_calendar_cards();
        cx.notify();
    }

    pub fn set_known(&mut self, known: Vec<Known>, cx: &mut Context<Self>) {
        self.places.known = known;
        cx.notify();
    }

    pub fn set_suggestions(&mut self, suggestions: Vec<Suggestion>, cx: &mut Context<Self>) {
        self.places.suggestions = suggestions;
        cx.notify();
    }

    /// When each workspace was last open, in words: "Yesterday".
    pub fn set_visits(
        &mut self,
        visits: HashMap<WorkspaceId, SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.places.visits = visits;
        cx.notify();
    }

    pub fn set_today(&mut self, today: Date, cx: &mut Context<Self>) {
        if self.places.today != Some(today) {
            self.places.today = Some(today);
            self.refresh_calendar_cards();
            cx.notify();
        }
    }

    /// Goes to a place, or back to what was there before.
    pub fn show_panel(&mut self, panel: Option<Panel>, cx: &mut Context<Self>) {
        if panel == self.places.open {
            if panel == Some(Panel::Tasks) {
                self.leave_task_view(cx);
            }
            return;
        }
        self.fold_task(cx);
        if self.places.planner.editing() {
            return;
        }
        if self.places.open == Some(Panel::Settings) {
            self.leave_account();
        }
        let scope = self.store.scope().0;
        let places = &mut self.places;
        places.books.watching = None;
        let returning = places.move_to(panel, scope, cx);
        if panel == Some(Panel::Notes) {
            places.books.reopen(returning);
        }
        if panel == Some(Panel::Time) {
            places.hours.reopen(returning);
        }
        self.read_line(cx);
        self.everyday_turned(panel, cx);
        cx.notify();
    }

    /// Escape in a place: first out of what is written, then out of it.
    pub(super) fn places_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cancel_slot(window, cx) || self.everyday_escape(window, cx) {
            return;
        }
        if self.cancel_command(cx)
            || self.fold_task(cx)
            || self.leave_task_view(cx)
            || self.places.editing.take().is_some()
        {
            self.focus_place(window, cx);
        } else if let Some((line, _)) = &self.places.line
            && !line.read(cx).value().is_empty()
        {
            if !matches!(
                self.places.open,
                Some(Panel::Tasks | Panel::Knows | Panel::Time | Panel::Brief | Panel::Agent)
            ) {
                self.clear_line(window, cx);
            } else if line.focus_handle(cx).is_focused(window) {
                self.focus_place(window, cx);
            } else {
                self.previous_panel(cx);
            }
        } else {
            self.previous_panel(cx);
        }
        if self.places.open.is_none() {
            self.return_focus(window, cx);
        }
        cx.notify();
    }

    fn leave_task_view(&mut self, cx: &mut Context<Self>) -> bool {
        if std::mem::take(&mut self.places.planner.runs) {
            cx.notify();
            return true;
        }
        self.leave_calendar(cx)
    }

    fn previous_panel(&mut self, cx: &mut Context<Self>) {
        let back = self
            .places
            .trail
            .last()
            .copied()
            .filter(|_| self.places.scope == Some(self.store.scope().0));
        self.show_panel(back, cx);
    }

    fn read_line(&mut self, cx: &Context<Self>) {
        let today = self.today();
        self.places.written = self.places.line.as_ref().and_then(|(line, _)| {
            let text = line.read(cx).value();
            (!text.trim().is_empty()).then(|| self.places.planner.read(&text, today))
        });
    }

    fn focus_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.places.focus.get_or_insert_with(|| cx.focus_handle());
        focus.clone().focus(window, cx);
    }

    /// The day it is for the person. Until the system has said it, the day it
    /// is in Greenwich.
    pub(super) fn today(&self) -> Date {
        self.places.today.unwrap_or_else(|| {
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            let (y, m, d) = super::civil(seconds.div_euclid(86_400));
            Date::new(y as u16, m as u8, d as u8)
                .or(Date::new(2000, 1, 1))
                .unwrap_or_else(|| unreachable!("the first of January is a day"))
        })
    }

    /// Writes on the open place's line, as from the keyboard.
    pub fn write_in_place(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(line) = self.places.line.as_ref().map(|l| l.0.clone()) {
            line.update(cx, |line, cx| {
                line.focus(window, cx);
                line.set_value(words.to_owned(), window, cx);
            });
            self.places.written = Some(words::parse(words, self.today(), week_start(), None));
            cx.notify();
        }
    }

    /// How many things wait for the person, for the sidebar.
    pub(super) fn waiting(&self) -> usize {
        self.needs().len() + self.findings().len()
    }

    /// Work that ended and has not been looked at, the newest first.
    pub(super) fn finished(&self) -> Vec<TaskRow> {
        let tasks = self.places.tasks.tasks.iter();
        let mut ended: Vec<_> = tasks.filter(|task| task.fresh).cloned().collect();
        let outcomes = &self.store.state.attention.outcomes;
        ended.sort_by_key(|task| {
            (
                task.by.as_deref() != Some("/morning"),
                outcomes.get_index_of(&task.id).unwrap_or(usize::MAX),
            )
        });
        ended
    }

    /// What the person has to do today, what is done of it last.
    pub(super) fn due_today(&self) -> Vec<TaskRow> {
        let today = self.today();
        let tasks = self.places.tasks.tasks.iter();
        let mut due: Vec<_> = tasks
            .filter(|task| {
                let over = !task.run && task.state == TaskState::Done && task.due == Some(today);
                over || tasks::Stage::of(task, today) == tasks::Stage::Today
            })
            .cloned()
            .collect();
        due.sort_by(|a, b| {
            (a.is_over(), a.due, a.time.is_none(), &a.time).cmp(&(
                b.is_over(),
                b.due,
                b.time.is_none(),
                &b.time,
            ))
        });
        due
    }

    /// The name of a space, unless it is the one shown.
    pub(super) fn other_space(&self, space: SpaceId) -> Option<SharedString> {
        let places = &self.store.state.places;
        if space == places.space {
            return None;
        }
        let mut spaces = places.spaces.iter();
        spaces
            .find(|known| known.id == space)
            .map(|known| known.name.clone().into())
    }

    pub(super) fn places_task(&self, id: ResourceId) -> Option<TaskRow> {
        self.places.tasks.tasks.iter().find(|t| t.id == id).cloned()
    }

    /// The most pressing state of what runs in each workspace: waiting for
    /// the person first, then failed, then working.
    pub(super) fn workspace_runs(
        &self,
    ) -> std::collections::HashMap<WorkspaceId, zephium_ui::parts::RunState> {
        use zephium_ui::parts::{RunState, Turning};
        let rank = |s: RunState| match s {
            RunState::Waiting => 3,
            RunState::Failed => 2,
            _ => 1,
        };
        let mut runs = std::collections::HashMap::new();
        for t in &self.places.tasks.tasks {
            let state = match t.state {
                TaskState::Running => RunState::Working(Turning::Going),
                TaskState::Waiting => RunState::Waiting,
                TaskState::Failed => RunState::Failed,
                TaskState::Ready | TaskState::Paused | TaskState::Stopped | TaskState::Done => {
                    continue
                }
            };
            if let Some((w, _)) = &t.workspace {
                let slot = runs.entry(*w).or_insert(state);
                if rank(state) > rank(*slot) {
                    *slot = state;
                }
            }
        }
        runs
    }

    #[cfg(feature = "check-app")]
    pub(super) fn has_places(&self) -> (bool, bool) {
        (
            !self.places.tasks.tasks.is_empty() || !self.places.tasks.outside.is_empty(),
            !self.places.known.is_empty(),
        )
    }

    pub(super) fn place_intent(
        &mut self,
        i: PlaceIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &i {
            PlaceIntent::OpenWorkspace(w) => {
                self.show_panel(None, cx);
                self.enter_workspace(*w, window, cx);
            }
            PlaceIntent::Correct { .. } => self.places.editing = None,
            PlaceIntent::OpenTask(_) => self.show_panel(None, cx),
            _ => {}
        }
        cx.emit(i);
        cx.notify();
    }

    pub(super) fn task_width() -> gpui::Pixels {
        size::menu_wide() * 2.
    }

    pub fn split_panel(&mut self, cx: &mut Context<Self>) {
        self.places.beside = !self.places.beside;
        cx.notify()
    }
    pub(super) fn panel_beside(&self) -> bool {
        matches!(
            self.places.open,
            Some(
                Panel::Agent
                    | Panel::Brief
                    | Panel::Needs
                    | Panel::Bookmarks
                    | Panel::Downloads
                    | Panel::History
            )
        ) || self.tasks_beside()
            || self.places.beside && matches!(self.places.open, Some(Panel::Notes | Panel::Time))
    }

    pub(super) fn tasks_beside(&self) -> bool {
        self.places.open == Some(Panel::Tasks)
            && self.places.planner.split
            && !self.places.planner.in_calendar()
    }

    /// An open place, over the whole room of the canvas.
    pub(super) fn render_panel(
        &mut self,
        cw: f32,
        ch: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        let panel = self.places.open?;
        let look = cx.look();
        let split = self.panel_beside();
        let width = if split {
            Self::task_width().min(px(cw))
        } else {
            px(cw)
        };
        let wide = column(width);
        if std::mem::take(&mut self.places.arriving) {
            self.arrive(panel, window, cx);
        }
        let body = match panel {
            _ if self.store.link.private && panel != Panel::Downloads => {
                self.render_not_here(panel, wide, cx)
            }
            Panel::Brief => self.render_brief(window, cx),
            Panel::Agent => self.render_agent_panel(wide, window, cx),
            Panel::Needs => self.render_needs(wide, window, cx),
            Panel::Tasks => self.render_tasks(width, window, cx),
            Panel::Notes => self.render_books(width, window, cx),
            Panel::Time => self.render_hours(width, window, cx),
            Panel::Knows => self.render_system(wide, window, cx),
            Panel::Settings => self.render_settings(px(cw) - space::s24() * 2., window, cx),
            Panel::History => self.render_history(wide, window, cx),
            Panel::Bookmarks => {
                self.render_bookmarks(zephium_ui::parts::place::content_width(width), window, cx)
            }
            Panel::Downloads => self.render_downloaded(wide, window, cx),
        };
        // The well stays opaque even on the first frame over a page.
        let body = if self.reduce() || (panel == Panel::Notes && self.places.books.from.is_some()) {
            body
        } else {
            use gpui::AnimationExt as _;
            let view = self.places.planner.subview();
            div()
                .size_full()
                .child(body)
                .with_animation(
                    ("place-arrival", panel as usize * 3 + view),
                    gpui::Animation::new(zephium_ui::motion::FADE),
                    |el, t| {
                        el.opacity(1. - (1. - t).powi(3) * zephium_ui::tokens::opacity::disabled())
                    },
                )
                .into_any_element()
        };
        let el = div()
            .id("place")
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(width)
            .occlude()
            .rounded(radius::well())
            .overflow_hidden()
            .bg(if split {
                gpui::transparent_black()
            } else {
                look.tone.well
            })
            .pt(if split {
                space::s8()
            } else {
                size::field_bar() + space::s32()
            })
            .child(body);
        let el = if panel == Panel::Notes
            && !split
            && !self.reduce()
            && let Some(start) = self.places.books.from
        {
            use gpui::AnimationExt as _;
            let view = self.area().view;
            el.with_animation(
                "note-from-card",
                gpui::Animation::new(zephium_ui::tokens::motion::open()),
                move |el, t| {
                    let remain = (1. - t).powi(3);
                    el.left(px((start.origin.x - view.origin.x) * remain))
                        .top(px((start.origin.y - view.origin.y) * remain))
                        .w(px(cw + (start.size.x - cw) * remain))
                        .h(px(ch + (start.size.y - ch) * remain))
                },
            )
            .into_any_element()
        } else {
            el.into_any_element()
        };
        let room = gpui::Bounds::new(
            gpui::point(px(cw) - width, px(0.)),
            gpui::size(width, px(ch)),
        );
        Some((el, room))
    }

    /// The place takes the keyboard from what it covers.
    fn arrive(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_place(window, cx);
        let weak = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let _ = weak.update(cx, |this, cx| {
                if this.places.open != Some(panel) {
                    return;
                }
                if let Some(id) = this.front_card() {
                    let focus = this
                        .places
                        .focus
                        .clone()
                        .unwrap_or_else(|| this.focus.clone());
                    this.pages.borrow_mut().blur(id, &focus, window, cx);
                }
                if panel == Panel::Settings {
                    this.ask_system(cx);
                }
                if this.places.cursor.is_none()
                    && !this.places.planner.in_calendar()
                    && matches!(
                        panel,
                        Panel::Agent
                            | Panel::Brief
                            | Panel::Tasks
                            | Panel::History
                            | Panel::Bookmarks
                            | Panel::Downloads
                    )
                {
                    this.focus_line(window, cx);
                }
            });
        });
    }

    /// Something done from a place moved the keyboard away; it comes back.
    pub(super) fn stay_in_place(&mut self, cx: &mut Context<Self>) {
        self.places.arriving = self.places.open.is_some();
        cx.notify();
    }

    fn focus_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(line) = self.places.line.as_ref().map(|l| l.0.clone()) {
            line.update(cx, |line, cx| line.focus(window, cx));
            self.places.cursor = None;
            cx.notify();
        }
    }

    /// The line things are written on in this place, made when it is first
    /// drawn.
    fn line(
        &mut self,
        placeholder: &'static str,
        enter: fn(&mut Self, bool, &mut Window, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some((line, _)) = &self.places.line {
            return line.clone();
        }
        use zephium_ui::parts::inline::InputEvent;
        let line = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let sub = cx.subscribe_in(
            &line,
            window,
            move |this, line, e: &InputEvent, window, cx| match e {
                _ if this
                    .places
                    .line
                    .as_ref()
                    .is_none_or(|(active, _)| active != line) => {}
                InputEvent::Change => {
                    this.read_line(cx);
                    cx.notify();
                }
                InputEvent::PressEnter { secondary, .. } => enter(this, *secondary, window, cx),
                InputEvent::Focus => {
                    this.places.cursor = None;
                    cx.notify();
                }
                InputEvent::Blur => cx.notify(),
            },
        );
        self.places.line = Some((line.clone(), sub));
        line
    }

    fn clear_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(line) = self.places.line.as_ref().map(|l| l.0.clone()) {
            line.update(cx, |line, cx| line.set_value("", window, cx));
        }
        self.places.written = None;
    }

    /// Opens an editor over one thing's words. `enter` takes what is written.
    fn edit_words(
        &mut self,
        id: ResourceId,
        words: String,
        enter: fn(&mut Self, ResourceId, String, &mut Window, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use zephium_ui::parts::inline::InputEvent;
        let input = cx.new(|cx| {
            let input = InputState::new(window, cx).default_value(words);
            input.focus(window, cx);
            input
        });
        let sub = cx.subscribe_in(&input, window, move |this, input, e: &InputEvent, w, cx| {
            // A click beside it keeps what was written, as Return does.
            if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                if this.places.editing.take().is_none() {
                    return;
                }
                let words = input.read(cx).value().trim().to_owned();
                if matches!(e, InputEvent::PressEnter { .. }) {
                    this.focus_place(w, cx);
                }
                enter(this, id, words, w, cx);
                cx.notify();
            }
        });
        self.places.editing = Some((id, input, sub));
        cx.notify();
    }
}

/// Something a button does to the shell.
fn act(
    cx: &Context<Shell>,
    f: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
    let shell = cx.entity().downgrade();
    move |window, cx| {
        let _ = shell.update(cx, |this, cx| f(this, window, cx));
    }
}

impl Shell {
    pub(super) fn place_subjects(&self) -> Vec<crate::model::CardId> {
        use zephium_core::product::CardKind;
        let subject = match self.places.open {
            Some(Panel::Notes) => self.places.books.current_note().map(CardKind::Note),
            Some(Panel::Tasks) => self.places.planner.current_task().map(CardKind::Task),
            _ => None,
        };
        subject
            .and_then(|kind| self.cards().iter().find(|c| c.kind == kind).map(|c| c.id))
            .into_iter()
            .collect()
    }
    pub(super) fn place_editor(&self, w: &Window, cx: &gpui::App) -> Option<super::voice::Editor> {
        use super::voice::Editor;
        use gpui::Focusable as _;
        let line = self.places.line.as_ref().map(|l| &l.0);
        let editing = self.places.editing.as_ref().map(|l| &l.1);
        for input in line.into_iter().chain(editing) {
            if input.read(cx).focus_handle(cx).is_focused(w) {
                return Some(Editor::Line(input.clone()));
            }
        }
        self.places
            .planner
            .focused_editor(w, cx)
            .or_else(|| self.places.books.focused_editor(w, cx))
    }
}

pub(super) const CODING: [(&str, Sign); 3] = [
    ("Codex", Sign::Code),
    ("Claude Code", Sign::Keys),
    ("Gemini", Sign::Monitor),
];
const BRIEFS: [&str; 3] = ["Build", "Fix", "Review"];

impl Shell {
    fn save_brief(&mut self, _: bool, _: &mut Window, cx: &mut Context<Self>) {
        if self.places.saving_brief
            || self.places.open != Some(Panel::Brief)
            || self.store.link.private
        {
            return;
        }
        let Some((line, _)) = &self.places.line else {
            return;
        };
        let line = line.clone();
        let words = line.read(cx).value().trim().to_owned();
        if words.is_empty() {
            return;
        }
        let scope = self.store.scope().0;
        let (name, _) = CODING[self.places.coder];
        let kind = BRIEFS[self.places.brief_kind];
        let text = format!("{name} · {kind}\n\n{words}");
        self.places.saving_brief = true;
        self.then(
            crate::model::Ask::Note {
                note: None,
                text: text.into(),
            },
            move |s, done, w, cx| {
                s.places.saving_brief = false;
                cx.notify();
                if s.store.scope().0 != scope || done.as_ref().and_then(|d| d.card).is_none() {
                    return;
                }
                if line.read(cx).value().trim() == words {
                    line.update(cx, |v, cx| v.set_value("", w, cx));
                    if s.places.open == Some(Panel::Brief)
                        && s.places.line.as_ref().is_some_and(|(l, _)| l == &line)
                    {
                        s.note_saved(done, w, cx)
                    }
                }
            },
        );
    }

    fn render_brief(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use zephium_ui::{
            parts::{place::Compose, Button, Segment, Segmented, Typed as _},
            tokens::text,
        };
        let line = self.line("Describe the task", Self::save_brief, w, cx);
        let look = cx.look();
        let weak = cx.weak_entity();
        let choice = Segmented::new(
            "brief-kind",
            "Task",
            BRIEFS.map(Segment::new).to_vec(),
            self.places.brief_kind,
        )
        .on_change(move |i, _, cx| {
            let _ = weak.update(cx, |s, cx| {
                s.places.brief_kind = i;
                cx.notify()
            });
        });
        let (name, sign) = CODING[self.places.coder];
        self.place_frame("brief", cx)
            .px(space::s24())
            .pb(space::s16())
            .gap(space::s16())
            .child(div().step(text::title()).child(name))
            .child(
                div()
                    .step(text::body())
                    .truncate()
                    .child(self.workspace_name()),
            )
            .child(choice)
            .child(Compose::new(&line, "Describe the task").sign(sign))
            .child(
                div()
                    .step(text::caption())
                    .text_color(look.ink.secondary)
                    .child("Save an editable note in this workspace. The agent won’t start."),
            )
            .child(
                Button::new("save-brief", "Save brief on canvas")
                    .sign(Sign::Note)
                    .disabled(self.places.saving_brief || line.read(cx).value().trim().is_empty())
                    .on_press(act(cx, |s, w, cx| s.save_brief(false, w, cx))),
            )
            .into_any_element()
    }

    fn send_workspace(&mut self, _: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some((line, _)) = &self.places.line else {
            return;
        };
        let words = line.read(cx).value().trim().to_owned();
        if words.is_empty() || self.places.open != Some(Panel::Agent) {
            return;
        }
        if self.connected.agent.live
            || self.connected.agent.start.is_some()
            || self.connected.workflow.busy()
        {
            return self.notice("Finish the current run first", cx);
        }
        self.start_agent(words, None, w, cx);
        if self.connected.agent.start.is_some() {
            self.clear_line(w, cx);
            self.focus_line(w, cx);
        }
    }

    fn render_agent_panel(
        &mut self,
        wide: gpui::Pixels,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui::StatefulInteractiveElement as _;
        use zephium_ui::{
            parts::{place::Compose, Button, Typed as _},
            tokens::text,
        };
        let line = self.line("Ask Zephium", Self::send_workspace, w, cx);
        let busy = self.connected.agent.live || self.connected.agent.start.is_some();
        let look = cx.look();
        let mut feed = div()
            .id("workspace-conversation")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.places.scroll)
            .flex()
            .flex_col()
            .gap(space::s24());
        let runs = self.store.state.runs.clone();
        let recent: Vec<_> = runs
            .entries
            .values()
            .rev()
            .filter(|r| {
                Some(r.key.workspace) == self.workspace() && self.thread_page(r.key.run).is_none()
            })
            .take(6)
            .collect();
        if recent.is_empty() && !busy {
            feed = feed.child(
                div()
                    .step(text::title())
                    .child("What would you like to work on?"),
            );
        }
        let last = recent.first().and_then(|r| r.answer);
        for row in recent.into_iter().rev() {
            let run = row.key.run;
            let turn = self.turn_body(row, last, None, wide, cx);
            feed = feed.child(
                div()
                    .id(SharedString::from(format!("workspace-turn-{run}")))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(space::s8())
                    .child(turn)
                    .child(
                        Button::new(
                            "run-on-canvas",
                            if row.live {
                                crate::shell::connect::agent::doing(row)
                            } else {
                                "View in workspace".into()
                            },
                        )
                        .sign(Sign::Canvas)
                        .on_press(act(cx, move |s, w, cx| {
                            s.show_panel(None, cx);
                            s.go_back(w, cx);
                            s.view_agent(run, w, cx);
                            s.face_answer(cx)
                        })),
                    ),
            );
        }
        if self.connected.agent.start.is_some() {
            feed = feed.child(div().step(text::body()).child("Starting…"));
        }
        if self.places.scroll.max_offset().y + self.places.scroll.offset().y <= space::s2() {
            self.places.scroll.scroll_to_bottom();
        }
        self.place_frame("agent-panel", cx)
            .px(space::s24())
            .pb(space::s16())
            .gap(space::s12())
            .child(
                div()
                    .step(text::title())
                    .truncate()
                    .child(self.workspace_name()),
            )
            .child(feed)
            .child(
                Compose::new(&line, "Ask Zephium").sign(Sign::Agent).end(
                    Button::icon("ask-workspace", Sign::Send, "Send")
                        .disabled(busy || line.read(cx).value().trim().is_empty())
                        .on_press(act(cx, |s, w, cx| s.send_workspace(false, w, cx))),
                ),
            )
            .text_color(look.ink.primary)
            .into_any_element()
    }
}
