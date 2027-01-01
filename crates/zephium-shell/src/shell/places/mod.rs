//! The places a person lives in beside the workspaces: what needs them, their
//! tasks, and what Zephium knows. Each takes the canvas's room. They draw
//! plain values the host sets; choices go back as [`PlaceIntent`].

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement,
    IntoElement, ParentElement, RenderImage, SharedString, Styled, Window,
};
pub(in crate::shell) use settings_owned::about;
use zephium_core::tasks::Date;
use zephium_ui::parts::inline::InputState;
use zephium_ui::parts::place::column;
use zephium_ui::tokens::{radius, size, space, ActiveLook as _};

use super::Shell;
use crate::model::{ResourceId, SpaceId, WorkspaceId};
use hands::{At, Hand, Hands};

// Only reads and receipt-backed creation may be replayed. A full writer
// queue or a lost reply must not leave the first frame permanently empty.
pub(super) async fn load<T, F: Future<Output = Result<T, crate::model::Error>>>(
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

mod behind;
pub(super) mod bell;
mod bookmarks;
pub(crate) mod books;
mod downloads;
pub(super) mod everyday;
pub(super) mod extensions;
mod halt;
pub(in crate::shell) mod hands;
mod history;
mod hours;
pub(crate) mod keyboard;
pub(crate) mod keys;
mod lexicon;
pub(super) mod library;
pub(super) mod listed;
mod needs;
mod offers;
mod passwords;
pub(super) mod people;
mod person;
mod plan;
pub(crate) mod planner;
mod runs;
pub(super) mod settings;
mod settings_owned;
mod start;
mod start_field;
mod start_launcher;
mod start_mark;
mod system;
mod tasks;

#[cfg(target_os = "macos")]
pub(crate) fn week_start() -> u8 {
    ((objc2_foundation::NSCalendar::currentCalendar().firstWeekday() + 5) % 7) as u8
}

#[cfg(windows)]
pub(crate) fn week_start() -> u8 {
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

pub use behind::{open_software_update, system_is};
pub use needs::Suggestion;
pub(super) use needs::{named, Act, Need};
pub use settings::Group as SettingsGroup;
pub use start::Step as StartStep;
pub use system::{Fact, Known, Outside};
pub use words::Written;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    Tasks,
    Notes,
    Time,
    Knows,
    Settings,
    History,
    Bookmarks,
    Downloads,
    Extensions,
    /// Whole, they are a part of the settings.
    Passwords,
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
    /// Whether there is a picture, also before it was read.
    pub pictured: bool,
    /// The thing it left.
    pub came: Option<zephium_core::product::Came>,
    /// When it ended, in words: "07:40", "Yesterday".
    pub when: Option<SharedString>,
    pub ended_ms: Option<i64>,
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
    LetWork(ResourceId, bool),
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
pub struct PlacesState {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) control: crate::shell::check::Target,
    /// Time can stand in the sidebar while the bell is open.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) answer: crate::shell::check::Target,
    scope: Option<zephium_core::product::Scope>,
    /// Runs that were just answered, until they heard it.
    replying: std::collections::HashSet<ResourceId>,
    trail: Vec<Panel>,
    /// Where each place in the middle was left, on the way back to it.
    left: HashMap<Panel, Hand>,
    hands: Hands,
    planner: planner::Planner,
    today_badge: planner::TodayBadge,
    sending: planner::Sending,
    books: books::Books,
    hours: hours::Hours,
    ticks: Vec<planner::Tick>,
    /// Tasks whose hour came and that nobody has dealt with.
    due: Vec<zephium_core::product::Due>,
    rung: zephium_core::product::Revision,
    lines: bell::Lines,
    /// The bell shows what is watched.
    watching: bool,
    /// Failed work they know of. It is told anew once it fails again.
    pub(super) passed: std::collections::HashSet<ResourceId>,
    /// Agent’s work as it stands in the middle.
    runs: listed::Listed,
    watching_high: std::rc::Rc<std::cell::Cell<gpui::Pixels>>,
    pub(super) open: Option<Panel>,
    pub(super) today: Option<Date>,
    pub(super) tasks: TasksView,
    known: Vec<Known>,
    pub(super) suggestions: Vec<Suggestion>,
    /// When each workspace was last open, in words.
    pub(super) visits: HashMap<WorkspaceId, SharedString>,
    /// It was just opened and has not taken the keyboard yet.
    pub(super) arriving: Option<Panel>,
    editing: Option<(ResourceId, Entity<InputState>, gpui::Subscription)>,
    pub(in crate::shell) done_open: bool,
}

impl PlacesState {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) fn task_open(&self) -> bool {
        self.planner.task_open()
    }

    fn move_to(&mut self, panel: Option<Panel>, cx: &Context<Shell>) {
        if let Some(old) = self.open {
            if At::of(old) == At::Middle {
                let hand = std::mem::take(&mut self.hands.middle);
                self.hands.middle.focus = hand.focus.clone();
                self.left.insert(old, hand);
            }
            if let Some(next) = panel {
                // A place occurs at most once in the return path.
                if let Some(index) = self.trail.iter().position(|p| *p == next) {
                    self.trail.truncate(index);
                } else {
                    self.trail.push(old);
                }
            } else {
                self.trail.clear();
                self.left.retain(|_, hand| {
                    let line = hand.line.as_ref();
                    line.is_some_and(|(line, _)| !line.read(cx).value().is_empty())
                });
            }
        }
        if let Some(mut hand) = panel.and_then(|p| self.left.remove(&p)) {
            hand.focus = self.hands.middle.focus.take();
            self.hands.middle = hand;
        }
        self.arriving = panel;
        self.open = panel;
        self.editing = None;
    }

    /// Never carries an editor or its input over to another profile, and to
    /// another workspace only the words half written in a tool.
    pub(super) fn keep_scope(&mut self, scope: zephium_core::product::Scope) {
        let Some(old) = self.scope.replace(scope).filter(|old| *old != scope) else {
            return;
        };
        self.left.clear();
        self.trail.clear();
        if old.profile != scope.profile {
            self.planner = Default::default();
            self.books = Default::default();
            self.hours = Default::default();
            self.due.clear();
            self.hands = Default::default();
        } else if old.space != scope.space {
            self.planner.leave_space();
            self.hands.tasks.line = None;
            self.hands.tasks.cursor = None;
            self.hands.time.line = None;
        }
    }
}

impl gpui::EventEmitter<PlaceIntent> for Shell {}

impl Shell {
    pub fn set_tasks(&mut self, tasks: TasksView, cx: &mut Context<Self>) {
        // One that was begun again may fail again, which is news.
        let again = tasks.tasks.iter().filter(|t| t.state == TaskState::Running);
        for task in again {
            self.places.passed.remove(&task.id);
        }
        self.places.tasks = tasks;
        self.refresh_calendar_cards();
        cx.notify();
    }

    pub fn set_known(&mut self, known: Vec<Known>, cx: &mut Context<Self>) {
        self.places.known = known;
        cx.notify();
    }

    pub fn set_suggestions(&mut self, suggestions: Vec<Suggestion>, cx: &mut Context<Self>) {
        if suggestions.iter().any(|s| !s.steps.is_empty()) {
            self.find_coders(cx);
        }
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
        if panel == Some(Panel::Passwords) {
            return self.show_settings(settings::Group::Passwords, cx);
        }
        if panel == self.places.open {
            if let Some(panel) = panel {
                self.leave_view(At::of(panel), cx);
            }
            return;
        }
        // An open task goes with the place it was opened in.
        if let Some(old) = self.places.open
            && self.places.planner.is_opened(At::of(old))
            && !self.card_shows(old)
        {
            self.fold_task(cx);
            if self.places.planner.editing() {
                return;
            }
        }
        match self.places.open {
            Some(Panel::Settings) => self.leave_account(),
            // In the card its list stands first.
            Some(Panel::Notes) => self.places.books.list_first(true),
            _ => {}
        }
        let scope = self.store.scope().0;
        self.places.keep_scope(scope);
        self.places.move_to(panel, cx);
        self.places.books.from = None;
        if let Some(panel) = panel {
            self.card_gives(panel, cx);
            self.read_line(At::of(panel), cx);
        }
        self.everyday_turned(panel, cx);
        cx.notify();
    }

    /// Escape in a place: first out of what is written, then out of it.
    pub(super) fn places_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cancel_slot(window, cx) || self.everyday_escape(window, cx) {
            return;
        }
        let Some(at) = self.places.open.map(At::of) else {
            return;
        };
        if at == At::Notes && self.leave_note(window, cx) {
            return;
        }
        if self.step_back(at, cx) || self.places.editing.take().is_some() {
            self.focus_at(at, window, cx);
        } else if let Some(words) = self.places.planner.words().filter(|_| at == At::Tasks)
            && gpui::Focusable::focus_handle(words.read(cx), cx).is_focused(window)
        {
            self.focus_at(at, window, cx);
        } else if let Some((line, _)) = &self.places.hands.at(at).line
            && !line.read(cx).value().is_empty()
        {
            if !matches!(
                self.places.open,
                Some(Panel::Tasks | Panel::Knows | Panel::Time)
            ) {
                self.clear_line(at, window, cx);
            } else if line.focus_handle(cx).is_focused(window) {
                self.focus_at(at, window, cx);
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

    /// Leaves what a tool shows over what it is, one thing at a time.
    fn step_back(&mut self, at: At, cx: &mut Context<Self>) -> bool {
        at == At::Tasks && (self.fold_part(cx) || self.cancel_command(cx) || self.pick_none(cx))
            || self.places.planner.is_opened(at) && self.fold_task(cx)
            || self.leave_view(at, cx)
    }

    /// Agent's work among the tasks, the report among the hours.
    fn leave_view(&mut self, at: At, cx: &mut Context<Self>) -> bool {
        let left = match at {
            At::Tasks => std::mem::take(&mut self.places.planner.runs),
            At::Time => self.places.hours.leave_report(),
            _ => false,
        };
        if left {
            cx.notify();
        }
        left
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

    fn read_line(&mut self, at: At, cx: &Context<Self>) {
        let today = self.today();
        let places = &mut self.places;
        let hand = places.hands.at_mut(at);
        let text = match places.planner.words().filter(|_| at == At::Tasks) {
            Some(words) => Some(words.read(cx).value()),
            None => hand.line.as_ref().map(|(line, _)| line.read(cx).value()),
        };
        let text = text.filter(|text| !text.trim().is_empty());
        hand.written = text.map(|text| match at {
            At::Tasks => places.planner.read(&text, today),
            _ => words::parse(&text, today, week_start(), None),
        });
    }

    /// The keyboard goes to the place in the middle.
    fn focus_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.places.open.map_or(At::Middle, At::of);
        self.focus_at(at, window, cx);
    }

    fn focus_at(&mut self, at: At, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.places.hands.at_mut(at).focus(cx);
        focus.focus(window, cx);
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
        self.write_at(self.at(), words, window, cx);
    }

    fn write_at(&mut self, at: At, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(area) = self.places.planner.words().filter(|_| at == At::Tasks) {
            let area = area.clone();
            area.update(cx, |area, cx| {
                area.focus(window, cx);
                area.set_value(words.to_owned(), window, cx);
            });
            self.read_line(at, cx);
            return cx.notify();
        }
        let today = self.today();
        let hand = self.places.hands.at_mut(at);
        let Some((line, _)) = &hand.line else {
            return;
        };
        let line = line.clone();
        hand.written = Some(words::parse(words, today, week_start(), None));
        line.update(cx, |line, cx| {
            line.focus(window, cx);
            line.set_value(words.to_owned(), window, cx);
        });
        if at == At::Tasks {
            self.find_as_typed(cx);
        }
        cx.notify();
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
        // What is late comes first, then the hours of today. The rest stands
        // as the person ordered it in the list.
        due.sort_by_cached_key(|t| {
            let hour = t.time.clone().filter(|_| t.due == Some(today));
            (
                t.is_over(),
                t.due >= Some(today),
                hour.is_none(),
                hour,
                self.place_today(t.id),
            )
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

    /// The page in front, where there is one.
    fn front_page(&self) -> Option<crate::model::CardId> {
        use zephium_core::product::CardKind;
        let id = self.front_card()?;
        matches!(self.card(id)?.kind, CardKind::Page(_)).then_some(id)
    }

    /// What is said now is written down.
    fn hears(&self) -> bool {
        use super::capsule::Voice;
        matches!(
            self.capsule.voice,
            Some(Voice::Listening(_) | Voice::Finishing)
        )
    }

    pub(super) fn arrive_once(
        &mut self,
        panel: Panel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.places.arriving.take_if(|p| *p == panel).is_some() {
            self.arrive(panel, window, cx);
        }
    }

    /// The first line of a place. In the sidebar it stands beside the system's
    /// buttons, on the line of the field.
    fn first_line(&self, side: bool) -> gpui::Div {
        let line = zephium_ui::parts::place::toolbar().pl(space::s8());
        if !side {
            return line;
        }
        line.min_h(size::field_bar()).ml(self.side_inset())
    }

    /// What a place shows, `side` in the width of the card.
    pub(super) fn panel_body(
        &mut self,
        panel: Panel,
        width: gpui::Pixels,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wide = column(width);
        match panel {
            _ if self.store.link.private && panel != Panel::Downloads => {
                self.render_not_here(panel, wide, cx)
            }
            Panel::Tasks => self.render_tasks(width, side, window, cx),
            Panel::Notes => self.render_books(width, side, window, cx),
            Panel::Time => self.render_hours(width, side, window, cx),
            Panel::Knows => self.render_system(wide, window, cx),
            Panel::Settings => self.render_settings(width - space::s24() * 2., window, cx),
            Panel::History => self.render_history(width, side, window, cx),
            Panel::Bookmarks => self.render_bookmarks(width, side, window, cx),
            Panel::Downloads => self.render_downloaded(width, side, window, cx),
            Panel::Passwords => self.passwords_beside(width, window, cx),
            Panel::Extensions if side => self.extensions_beside(window, cx),
            Panel::Extensions => self.render_extensions(wide, window, cx),
        }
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
        let width = px(cw);
        self.arrive_once(panel, window, cx);
        // It is laid out once for where the window comes to rest.
        let settled = self.settled_well().size.width;
        let body = self.panel_body(panel, settled, false, window, cx);
        let body = div().h_full().w(settled).child(body).into_any_element();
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
            .bg(look.tone.well)
            .pt(size::field_bar() + space::s32())
            .child(body);
        let el = if panel == Panel::Notes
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
        let at = At::of(panel);
        self.focus_at(at, window, cx);
        let weak = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            let _ = weak.update(cx, |this, cx| {
                if !this.in_sight(panel) {
                    return;
                }
                if let Some(id) = this.front_card() {
                    let focus = this.places.hands.at_mut(at).focus(cx);
                    this.pages.borrow_mut().blur(id, &focus, window, cx);
                }
                if panel == Panel::Settings {
                    this.ask_system(cx);
                    this.focus_find(window, cx);
                }
                let writes = match panel {
                    Panel::Tasks => true,
                    // Its list, where a note is found or begun.
                    Panel::Notes => this.places.open != Some(panel) && this.places.books.lists(),
                    Panel::History | Panel::Bookmarks | Panel::Downloads | Panel::Passwords => true,
                    Panel::Extensions => this.places.open != Some(panel),
                    _ => false,
                };
                if writes && this.places.hands.at(at).cursor.is_none() {
                    this.focus_line(at, window, cx);
                }
            });
        });
    }

    /// Something done from a place moved the keyboard away; it comes back.
    pub(super) fn stay_in_place(&mut self, cx: &mut Context<Self>) {
        let card = self.tools.tool.whole().filter(|p| self.card_shows(*p));
        self.places.arriving = self.places.open.or(card);
        cx.notify();
    }

    fn focus_line(&mut self, at: At, window: &mut Window, cx: &mut Context<Self>) {
        if at == At::Tasks {
            self.start_words(window, cx);
            if let Some(words) = self.places.planner.words().cloned() {
                self.places.hands.tasks.cursor = None;
                words.update(cx, |words, cx| words.focus(window, cx));
                return cx.notify();
            }
        }
        let hand = self.places.hands.at_mut(at);
        if let Some((line, _)) = &hand.line {
            let line = line.clone();
            hand.cursor = None;
            line.update(cx, |line, cx| line.focus(window, cx));
            cx.notify();
        }
    }

    /// The line things are written on in this place, made when it is first
    /// drawn.
    fn line(
        &mut self,
        at: At,
        placeholder: &'static str,
        enter: fn(&mut Self, bool, &mut Window, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some((line, _)) = &self.places.hands.at(at).line {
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
                    .hands
                    .at(at)
                    .line
                    .as_ref()
                    .is_none_or(|(active, _)| active != line) => {}
                InputEvent::Change => {
                    this.read_line(at, cx);
                    if at == At::Tasks {
                        this.find_as_typed(cx);
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { secondary, .. } => enter(this, *secondary, window, cx),
                InputEvent::Focus => {
                    this.places.hands.at_mut(at).cursor = None;
                    cx.notify();
                }
                InputEvent::Blur => cx.notify(),
            },
        );
        self.places.hands.at_mut(at).line = Some((line.clone(), sub));
        line
    }

    fn clear_line(&mut self, at: At, window: &mut Window, cx: &mut Context<Self>) {
        let hand = self.places.hands.at_mut(at);
        hand.written = None;
        if let Some(words) = self.places.planner.words().filter(|_| at == At::Tasks) {
            let words = words.clone();
            return words.update(cx, |words, cx| words.set_value("", window, cx));
        }
        if let Some((line, _)) = &hand.line {
            let line = line.clone();
            line.update(cx, |line, cx| line.set_value("", window, cx));
        }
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

/// Something a button does to who draws it.
fn act<T: 'static>(
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
    let this = cx.weak_entity();
    move |window, cx| {
        let _ = this.update(cx, |this, cx| f(this, window, cx));
    }
}

/// [`act`] for what opens at a point.
fn act_at(
    cx: &Context<Shell>,
    f: impl Fn(&mut Shell, gpui::Point<gpui::Pixels>, &mut Window, &mut Context<Shell>) + 'static,
) -> impl Fn(gpui::Point<gpui::Pixels>, &mut Window, &mut gpui::App) + 'static {
    let shell = cx.entity().downgrade();
    move |at, window, cx| {
        let _ = shell.update(cx, |this, cx| f(this, at, window, cx));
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
        let hands = self.places.hands.all();
        let lines = hands.into_iter().filter_map(|h| Some(&h.line.as_ref()?.0));
        let editing = self.places.editing.as_ref().map(|l| &l.1);
        for input in lines.chain(editing) {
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
