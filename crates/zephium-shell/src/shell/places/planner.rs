//! Commands belong to the list and the revision on which the person saw it.
use super::hands::At;
use super::{week_start, words, Panel, Shell, Written};
use crate::model::{Ask, ResourceId};
use gpui::{
    AppContext as _, Context, Entity, KeyDownEvent, ListAlignment, ListState, Pixels, Window,
};
use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use zephium_core::{
    product::{self as p, PlannerEdit as Edit, TaskChange as Change, TaskList as List},
    tasks::{Date, TaskPriority as Priority},
};
use zephium_ui::parts::inline::{InputEvent, InputState, TextareaState};

mod add;
mod beside;
mod board;
mod calendar;
mod draw;
mod gives;
mod lines;
mod menus;
mod opened;
pub(in crate::shell) mod who;
mod whole;

pub(crate) use beside::EXAMPLES;
pub(super) use calendar::{hour_from_now, now};
pub(super) use draw::page_mark;
pub(crate) use draw::{facts, stand, understood};
pub(crate) use lines::{day, Group as Days};
use lines::{Group, Line};
pub(in crate::shell) use menus::TaskMenu;
pub(super) use menus::{planner_month, week_letters};
use opened::Editor;

// The window's attention feed contains only a sample of planned tasks.
// Use the first unfiltered page for both badges, including its overflow mark.
#[derive(Default)]
pub(super) struct TodayBadge {
    key: Option<(p::Scope, p::Revision, Date)>,
    label: Option<gpui::SharedString>,
    /// The order the person gave them.
    order: HashMap<ResourceId, usize>,
    read: Option<gpui::Task<()>>,
}

impl TodayBadge {
    fn show(&mut self, page: &p::TaskPage, today: Date) {
        let due = |t: &&p::TaskSummary| {
            !t.state.closed() && lines::day(t).is_some_and(|day| day <= today)
        };
        let count = page.rows.iter().filter(due).count();
        let more = page.more && count == page.rows.len();
        self.label = (count > 0).then(|| format!("{count}{}", if more { "+" } else { "" }).into());
        self.order = page
            .rows
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id, i))
            .collect();
        self.read = None;
    }
}

impl Shell {
    pub(in crate::shell) fn task_count(&self) -> Option<gpui::SharedString> {
        let badge = &self.places.today_badge;
        badge
            .key
            .filter(|(scope, _, date)| *scope == self.store.scope().0 && *date == self.today())?;
        badge.label.clone()
    }

    /// Where a task stands among those of today.
    pub(super) fn place_today(&self, id: ResourceId) -> usize {
        let order = &self.places.today_badge.order;
        order.get(&id).copied().unwrap_or(usize::MAX)
    }

    pub(in crate::shell) fn refresh_today_badge(&mut self, cx: &mut Context<Self>) {
        let scope = self.store.scope().0;
        let key = (scope, self.store.state.attention.revision, self.today());
        let badge = &mut self.places.today_badge;
        if self.store.link.private || badge.key == Some(key) {
            return;
        }
        if self.store.state.attention.tasks.is_empty() {
            *badge = TodayBadge::default();
            return;
        }
        if badge.key.is_some_and(|(old, ..)| old != scope) {
            badge.label = None;
            badge.order.clear();
        }
        badge.key = Some(key);
        badge.read = Some(cx.spawn(async move |weak, cx| {
            let result = super::load(&weak, cx, scope, |link| {
                link.read(p::Query::TaskList(List::Today, 0, String::new()))
            })
            .await;
            let _ = weak.update(cx, |s, cx| {
                let badge = &mut s.places.today_badge;
                if badge.key != Some(key) {
                    return;
                }
                if let Ok(p::View::TaskList(page)) = result {
                    badge.show(&page, key.2);
                } else {
                    *badge = TodayBadge::default();
                }
                cx.notify();
            });
        }));
    }
}

pub(super) struct Tick {
    scope: p::Scope,
    base: p::Revision,
    change: Change,
    ids: Vec<ResourceId>,
    /// They are on their way out of the list, and it is told to the store.
    leaves: bool,
    /// The store has it since this. The list read then no longer needs it.
    saved: Option<p::Revision>,
    _delay: gpui::Task<()>,
}

/// Where the tasks that show stand.
type Seats = std::rc::Rc<std::cell::RefCell<HashMap<ResourceId, gpui::Bounds<Pixels>>>>;

#[derive(Default)]
pub(super) struct Planner {
    calendar: Option<calendar::Calendar>,
    /// Its tasks stand in columns, where there is room for them.
    board: bool,
    /// They do now.
    on_board: bool,
    /// What is about to go to an agent, until the person says so.
    pub(in crate::shell) giving: Option<gives::Giving>,
    board_scroll: gpui::ScrollHandle,
    lines: Vec<Line>,
    /// Groups that are not as they start: open, or folded.
    turned: Vec<Group>,
    /// How high the open task is.
    high: std::rc::Rc<std::cell::Cell<gpui::Pixels>>,
    turns: usize,
    /// The month a day is picked in.
    month: Option<Date>,
    /// Where what opens a menu was drawn last.
    spots: draw::Spots,
    lanes: [Option<ListState>; 4],
    columns: [Vec<usize>; 4],
    /// Where a task is written, what was pressed for it, and what of that is
    /// unfolded.
    words: Option<(Entity<TextareaState>, gpui::Subscription)>,
    /// How wide the open task is.
    wide: Pixels,
    chosen: add::Chosen,
    unfolded: Option<add::Part>,
    counts: p::TaskCounts,
    /// They were written just now, and come in.
    fresh: Vec<ResourceId>,
    pub(super) runs: bool,
    card: Option<p::CardId>,
    quote: String,
    selection: Option<gpui::Task<()>>,
    pub(super) list: List,
    /// The list to go back to after looking for a task in all of them.
    before_search: Option<List>,
    #[cfg(test)]
    pub(super) pretends: Vec<(ResourceId, gpui::SharedString)>,
    offset: u32,
    filter: String,
    after: Option<ResourceId>,
    suggestion: Option<gpui::Task<()>>,
    key: Option<(p::Scope, p::Revision, Date)>,
    page: Option<p::TaskPage>,
    projects: Vec<p::TaskProject>,
    loading: Option<gpui::Task<()>>,
    scroll: Option<ListState>,
    selected: Vec<ResourceId>,
    anchor: Option<ResourceId>,
    /// What is carried, and where it would come to stand.
    carried: board::Carried,
    landing: Option<board::Landing>,
    seats: Seats,
    command: Option<&'static str>,
    pub(super) paste: Vec<Written>,
    literal: Option<(Range<usize>, String)>,
    opening: Option<gpui::Task<()>>,
    editor: Option<Editor>,
    /// Where the open task was opened: among the tasks or in the hours.
    opened_at: At,
}
#[cfg(test)]
impl Shell {
    /// The tasks of the list that shows, by their names.
    pub(in crate::shell) fn list_called(&self, title: &str) -> Option<ResourceId> {
        let mut lists = self.places.planner.projects.iter();
        lists.find(|p| p.title == title).map(|p| p.id)
    }
    pub(in crate::shell) fn task_named(&self, title: &str) -> Option<ResourceId> {
        let mut rows = self.places.planner.rows().iter();
        rows.find(|t| t.title.starts_with(title)).map(|t| t.id)
    }
    /// Where it stands in the window.
    pub(in crate::shell) fn task_seat(&self, title: &str) -> Option<gpui::Bounds<Pixels>> {
        let id = self.task_named(title)?;
        self.places.planner.seats.borrow().get(&id).copied()
    }
    /// An agent works on it, without one.
    pub(in crate::shell) fn agent_works(
        &mut self,
        title: &str,
        state: p::TaskState,
        doing: &'static str,
    ) {
        let Some(id) = self.task_named(title) else {
            return;
        };
        let today = self.today();
        let plan = &mut self.places.planner;
        let was = plan.page.clone();
        if let Some(page) = &mut plan.page {
            if let Some(row) = page.rows.iter_mut().find(|t| t.id == id) {
                let run = ResourceId::generate();
                if !doing.is_empty() {
                    plan.pretends.push((run, doing.into()));
                }
                row.run = Some((run, state));
                row.agent = true;
            }
            lines::sort(&mut page.rows, plan.list, &plan.projects, today);
        }
        plan.lay(was, today);
    }
    pub(in crate::shell) fn tasks_on_board(&mut self, cx: &mut Context<Self>) {
        self.places.planner.board = true;
        cx.notify();
    }
    pub(in crate::shell) fn tasks_in_list(
        &mut self,
        list: List,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.places.planner.board = false;
        self.show_list(list, 0, w, cx);
    }
    pub(in crate::shell) fn settled_tasks(&self) -> bool {
        !self.places.sending.busy && self.places.sending.waiting.is_empty()
    }
}

impl Planner {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) fn task_open(&self) -> bool {
        self.editor.is_some()
    }

    pub(super) fn task_opened(&self) -> Option<ResourceId> {
        self.editor.as_ref().map(|e| e.task.id)
    }

    pub(super) fn read(&mut self, text: &str, today: Date) -> Written {
        if self.command.is_some() {
            return words::parse(text, today, week_start(), None);
        }
        self.paste.clear();
        if self
            .literal
            .as_ref()
            .is_some_and(|(r, s)| text.get(r.clone()) != Some(s))
        {
            self.literal = None;
        }
        let literal = self.literal.as_ref().map(|(r, _)| r.clone());
        words::parse_for(text, today, week_start(), literal, &self.lists_by_name())
    }
    fn lists_by_name(&self) -> Vec<(ResourceId, String)> {
        let lists = self.projects.iter();
        lists.map(|p| (p.id, p.title.clone())).collect()
    }
    pub(super) fn subview(&self) -> usize {
        usize::from(self.runs)
    }

    /// Forgets everything of a space but the words half written.
    pub(super) fn leave_space(&mut self) {
        let words = self.words.take();
        *self = Self {
            words,
            ..Default::default()
        };
    }

    /// Where a task is written, while nothing else is asked there.
    pub(super) fn words(&self) -> Option<&Entity<TextareaState>> {
        let words = self.words.as_ref().map(|(words, _)| words);
        words.filter(|_| self.command.is_none() && !self.runs)
    }

    pub(super) fn is_opened(&self, at: At) -> bool {
        self.opened(at).is_some()
    }

    fn open_task(&self) -> Option<ResourceId> {
        self.editor.as_ref().map(|e| e.task.id)
    }

    /// The open task, where it was opened.
    fn opened(&self, at: At) -> Option<&Editor> {
        self.editor.as_ref().filter(|_| self.opened_at == at)
    }

    /// An open task lies over what it is of, rather than among it.
    fn lies_over(&self) -> bool {
        match self.opened_at {
            At::Time => self.calendar.as_ref().is_some_and(|c| c.whole),
            _ => false,
        }
    }

    pub(super) fn pause(&mut self) {
        self.loading = None;
        self.opening.take_if(|_| self.opened_at == At::Tasks);
        self.key = None;
        self.selection = None;
        self.suggestion = None;
    }

    /// The hours are no longer seen.
    pub(super) fn pause_calendar(&mut self) {
        self.opening.take_if(|_| self.opened_at == At::Time);
        if let Some(cal) = &mut self.calendar {
            cal.pause();
        }
    }

    pub(super) fn command(&self) -> Option<&'static str> {
        self.command
    }
    pub(super) fn editing(&self) -> bool {
        self.editor.is_some()
    }
    fn rows(&self) -> &[p::TaskSummary] {
        self.page.as_ref().map_or(&[], |p| &p.rows)
    }
    /// Among tasks without a day those put off have an order of their own, and
    /// one that is let go on the other side of the line crosses it.
    fn before_any(&self, id: ResourceId, before: Option<ResourceId>) -> Change {
        let someday = |id: ResourceId| self.rows().iter().any(|t| t.id == id && t.someday);
        let ids = self.ids(id);
        // Before nothing it goes to the end of those it is among.
        let there = before.map_or(ids.first().is_some_and(|id| someday(*id)), someday);
        if ids.iter().all(|id| someday(*id) == there) {
            let list = if there { List::Someday } else { List::Anytime };
            Change::Before(list, before)
        } else if there {
            Change::Someday
        } else {
            Change::Schedule(None, None)
        }
    }
    /// The rows that stand together with this one, and the line they begin at.
    fn group_around(&self, at: usize) -> Option<(usize, Vec<usize>)> {
        let line = self.lines.iter().position(|l| *l == Line::Task(at))?;
        let row = |l: &Line| match l {
            Line::Task(at) => Some(*at),
            _ => None,
        };
        let above = self.lines[..line].iter().rev().map_while(row).count();
        let from = line - above;
        Some((from, self.lines[from..].iter().map_while(row).collect()))
    }
    fn ids(&self, id: ResourceId) -> Vec<ResourceId> {
        if self.selected.contains(&id) {
            self.selected.clone()
        } else {
            vec![id]
        }
    }
    fn reveal_board(&self, id: ResourceId) {
        for (col, rows) in self.columns.iter().enumerate() {
            if let Some(at) = rows.iter().position(|i| self.rows()[*i].id == id) {
                self.board_scroll.scroll_to_item(col);
                if let Some(scroll) = &self.lanes[col] {
                    scroll.scroll_to_reveal_item(at);
                }
            }
        }
    }
    fn reveal(&mut self, id: ResourceId) {
        if self.on_board {
            return self.reveal_board(id);
        }
        let at = self
            .lines
            .iter()
            .position(|l| matches!(l, Line::Task(i) if self.rows()[*i].id == id));
        if let Some(at) = at {
            self.scroll().scroll_to_reveal_item(at);
        }
    }
    fn scroll(&mut self) -> ListState {
        let n = self.lines.len();
        self.scroll
            .get_or_insert_with(|| ListState::new(n, ListAlignment::Top, Default::default()))
            .clone()
    }
    /// Lays the rows out anew, and leaves what did not change where it is.
    fn lay(&mut self, was: Option<p::TaskPage>, today: Date) {
        let lines = lines::lay(self, today);
        let mut columns = <[Vec<usize>; 4]>::default();
        for (index, row) in self.rows().iter().enumerate() {
            if !lines::on_board(self, row, today) {
                continue;
            }
            columns[lines::column_for(row)].push(index);
        }
        self.columns = columns;
        for (lane, column) in self.lanes.iter_mut().zip(&self.columns) {
            let count = column.len();
            let lane = lane.get_or_insert_with(|| {
                ListState::new(count, ListAlignment::Top, Default::default())
            });
            let top = lane.logical_scroll_top();
            lane.reset(count);
            if top.item_ix < count {
                lane.scroll_to(top);
            }
        }
        let old = std::mem::replace(&mut self.lines, lines);
        let Some(scroll) = &self.scroll else { return };
        let before = was.as_ref().map_or(self.rows(), |p| &p.rows);
        let same = |a: &Line, b: &Line| match (a, b) {
            (Line::Task(a), Line::Task(b)) => before.get(*a) == self.rows().get(*b),
            (a, b) => a == b,
        };
        let new = &self.lines;
        let first = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
        if first == new.len() && first == old.len() {
            return;
        }
        let last = old[first..]
            .iter()
            .rev()
            .zip(new[first..].iter().rev())
            .take_while(|(a, b)| same(a, b))
            .count();
        scroll.splice(first..old.len() - last, new.len() - last - first);
    }
    /// The tasks that show, in the order they are read.
    /// The task right above or below in the same group or column.
    fn neighbour(&self, id: ResourceId, up: bool) -> Option<ResourceId> {
        let group: Vec<Option<ResourceId>> = if self.on_board {
            let holds = |c: &&Vec<usize>| c.iter().any(|i| self.rows()[*i].id == id);
            let column = self.columns.iter().find(holds)?;
            column.iter().map(|i| Some(self.rows()[*i].id)).collect()
        } else {
            let task = |l: &Line| match l {
                Line::Task(i) => Some(self.rows()[*i].id),
                _ => None,
            };
            self.lines.iter().map(task).collect()
        };
        let at = group.iter().position(|other| *other == Some(id))?;
        let beside = if up { at.checked_sub(1)? } else { at + 1 };
        group.get(beside).copied().flatten()
    }
    fn visible(&self) -> Vec<ResourceId> {
        if self.on_board {
            let rows = self.columns.iter().flatten();
            return rows.map(|i| self.rows()[*i].id).collect();
        }
        self.lines
            .iter()
            .filter_map(|l| match l {
                Line::Task(i) => Some(self.rows()[*i].id),
                _ => None,
            })
            .collect()
    }
    fn capture(&self, w: Written, today: Date) -> p::Task {
        let w = self.meant(Some(&w), today);
        p::Task {
            id: ResourceId::generate(),
            title: w.title,
            notes: String::new(),
            due: w.due,
            due_time: w.time,
            deadline: w.deadline,
            repeat: w.repeat,
            project: w.list,
            plan: Box::new(p::TaskPlan {
                priority: w.priority,
                duration: w.duration,
                labels: w.labels,
                someday: w.later,
                heading: self
                    .chosen
                    .heading
                    .clone()
                    .filter(|_| w.list == self.project().map(|p| p.id)),
                ..Default::default()
            }),
            context: p::TaskContext {
                owner: p::Owner::Person,
                workspace: None,
                cards: vec![],
                source: None,
                watch: None,
            },
            state: p::TaskState::Ready,
            run: false,
            review: false,
        }
    }
}

impl Shell {
    pub(super) fn catch_task(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            return self.notice("Tasks stay out of private pages", cx);
        }
        if self.places.open == Some(Panel::Tasks) {
            return self.stay_in_place(cx);
        }
        let card = self.front_card();
        let selection =
            card.and_then(|id| self.pages.borrow().task_selection(&self.store.link, id));
        self.bring(Panel::Tasks, cx);
        let Some(card) = card else {
            return;
        };
        let scope = self.store.scope().0;
        let nav = self
            .store
            .state
            .pages
            .cards
            .get(&card)
            .and_then(|p| p.navigation);
        self.places.planner.card = Some(card);
        if let Some(recv) = selection {
            self.places.planner.selection = Some(cx.spawn(async move |weak, cx| {
                let result = tokio::time::timeout(std::time::Duration::from_secs(2), recv).await;
                let _ = weak.update(cx, |s, cx| {
                    let plan = &mut s.places.planner;
                    if plan.card != Some(card) || s.store.scope().0 != scope {
                        return;
                    }
                    plan.selection = None;
                    if nav
                        == s.store
                            .state
                            .pages
                            .cards
                            .get(&card)
                            .and_then(|p| p.navigation)
                        && let Ok(Ok(Some(text))) = result
                    {
                        plan.quote = text;
                    }
                    cx.notify();
                });
            }));
        }
    }

    fn task_card(
        &mut self,
        workspace: p::WorkspaceId,
        card: p::CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if Some(workspace) == self.workspace() {
            self.open_card(card, window, cx);
            return;
        }
        self.show_panel(None, cx);
        self.leave_workspace(window, cx);
        self.then(Ask::Enter(workspace), move |s, done, w, cx| {
            Self::switched(s, done, w, cx);
            if Some(workspace) == s.workspace()
                && s.store.state.canvas.bindings.cards.contains_key(&card)
            {
                s.open_card(card, w, cx);
            }
        });
    }

    pub(super) fn has_plan_command(&self) -> bool {
        self.places.planner.command.is_some() || !self.places.planner.paste.is_empty()
    }

    // A project edit or search borrows the composer, never its contents.
    pub(super) fn find_as_typed(&mut self, cx: &mut Context<Self>) {
        if self.places.planner.command != Some("/") {
            return;
        }
        if let Some((line, _)) = &self.places.hands.tasks.line {
            let words = line.read(cx).value();
            let words = words.trim();
            let plan = &mut self.places.planner;
            if words.len() <= 256 && words != plan.filter {
                // A name is looked for among all of them, not only here.
                if words.is_empty() {
                    plan.list = plan.before_search.take().unwrap_or(plan.list);
                } else if plan.before_search.is_none() && plan.list != List::Trash {
                    plan.before_search = Some(std::mem::replace(&mut plan.list, List::All));
                }
                plan.filter = words.to_owned();
                plan.offset = 0;
                plan.key = None;
            }
        }
    }

    fn begin_command(&mut self, key: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        self.places.planner.command = Some(key);
        self.places.planner.unfolded = None;
        self.places.hands.tasks.line = None;
        self.places.hands.tasks.written = None;
        let asks = match key {
            "/" => "Find a task",
            "f" => "How many minutes do you have?",
            "heading" => "Name the new heading",
            "notes" => "What is this list about?",
            "rename" => "Name the list",
            _ => "Name the new list",
        };
        self.line(At::Tasks, asks, Self::write_task, w, cx);
        self.focus_line(At::Tasks, w, cx);
    }

    fn finish_command(&mut self, cx: &Context<Self>) -> bool {
        let plan = &mut self.places.planner;
        if plan.command.take().is_none() {
            return false;
        }
        self.places.hands.tasks.line = None;
        self.read_line(At::Tasks, cx);
        true
    }

    pub(super) fn cancel_command(&mut self, cx: &Context<Self>) -> bool {
        let plan = &mut self.places.planner;
        if plan.runs {
            return false;
        }
        if plan.command.is_some() {
            if !std::mem::take(&mut plan.filter).is_empty() {
                plan.key = None;
            }
            plan.list = plan.before_search.take().unwrap_or(plan.list);
            return self.finish_command(cx);
        }
        if !plan.paste.is_empty() {
            plan.paste.clear();
            return true;
        }
        false
    }

    /// The same words among the tasks that were removed.
    fn find_removed(&mut self, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        plan.before_search.get_or_insert(plan.list);
        plan.list = List::Trash;
        plan.offset = 0;
        plan.key = None;
        plan.page = None;
        plan.lines.clear();
        plan.scroll = None;
        self.places.hands.tasks.cursor = None;
        cx.notify();
    }

    fn load_list(&mut self, cx: &mut Context<Self>) {
        let (scope, rev) = self.store.scope();
        let key = (scope, rev, self.today());
        let plan = &mut self.places.planner;
        if plan.key == Some(key) {
            return;
        }
        plan.key = Some(key);
        let query = p::Query::TaskList(plan.list, plan.offset, plan.filter.clone());
        plan.loading = Some(cx.spawn(async move |weak, cx| {
            let (rows, projects, counts) = futures_util::future::join3(
                super::load(&weak, cx, scope, |link| link.read(query.clone())),
                super::load(&weak, cx, scope, |link| link.read(p::Query::TaskProjects)),
                super::load(&weak, cx, scope, |link| link.read(p::Query::TaskCounts)),
            )
            .await;
            let _ = weak.update(cx, |s, cx| {
                let now = s.store.scope();
                let plan = &mut s.places.planner;
                plan.loading = None;
                if plan.key != Some(key) || now != (scope, rev) {
                    plan.key = None;
                    return cx.notify();
                }
                if let Ok(p::View::TaskProjects(value)) = projects {
                    plan.projects = value;
                }
                if let Ok(p::View::TaskCounts(value)) = counts {
                    plan.counts = value;
                }
                if let Ok(p::View::TaskList(page)) = rows {
                    let projects = std::mem::take(&mut plan.projects);
                    let list = plan.list;
                    s.present_tasks(list, page, projects, cx);
                } else {
                    plan.page = None;
                    cx.notify();
                }
            });
        }));
    }

    pub fn present_tasks(
        &mut self,
        list: List,
        mut page: p::TaskPage,
        projects: Vec<p::TaskProject>,
        cx: &mut Context<Self>,
    ) {
        let (scope, rev) = self.store.scope();
        let today = self.today();
        let plan = &mut self.places.planner;
        plan.list = list;
        plan.key = Some((scope, rev, today));
        if list == List::Today && plan.offset == 0 && plan.filter.is_empty() {
            self.places.today_badge.key = Some((scope, self.store.state.attention.revision, today));
            self.places.today_badge.show(&page, today);
        }
        // What was let go can take two edits; between them nothing moves.
        let sending = &self.places.sending;
        if plan.carried.lands && !sending.busy && sending.waiting.is_empty() {
            plan.carried = Default::default();
        }
        let read = page.revision;
        self.places
            .ticks
            .retain(|t| t.saved.is_none_or(|saved| saved > read));
        plan.projects = projects;
        lines::sort(&mut page.rows, list, &plan.projects, today);
        if page.rows.is_empty() && plan.offset > 0 {
            plan.offset = plan.offset.saturating_sub(p::TASK_PAGE as u32);
            plan.key = None;
        }
        let exists = |id: &ResourceId| page.rows.iter().any(|r| r.id == *id);
        plan.selected.retain(exists);
        if plan.opening.is_none() && plan.editor.is_none() {
            self.places.hands.tasks.cursor = self.places.hands.tasks.cursor.filter(exists);
        }
        let was = plan.page.replace(page);
        plan.lay(was, today);
        cx.notify();
    }

    fn fold_group(&mut self, group: Group, cx: &mut Context<Self>) {
        let today = self.today();
        let plan = &mut self.places.planner;
        match plan.turned.iter().position(|g| *g == group) {
            Some(at) => {
                plan.turned.remove(at);
            }
            None => plan.turned.push(group),
        }
        plan.lay(None, today);
        cx.notify();
    }

    fn show_list(&mut self, list: List, offset: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.fold_task(cx);
        let plan = &mut self.places.planner;
        if plan.editor.is_some() {
            return;
        }
        if list != plan.list {
            plan.filter.clear();
        }
        plan.runs = false;
        plan.before_search = None;
        plan.list = list;
        plan.turned.clear();
        plan.fresh.clear();
        plan.seats.borrow_mut().clear();
        plan.after = None;
        plan.suggestion = None;
        plan.offset = offset;
        plan.selected.clear();
        plan.anchor = None;
        plan.loading = None;
        plan.key = None;
        plan.page = None;
        plan.lines.clear();
        plan.scroll = None;
        self.finish_command(cx);
        self.places.hands.tasks.cursor = None;
        self.focus_at(At::Tasks, window, cx);
        cx.notify();
    }

    pub(in crate::shell) fn commit_plan(&mut self, edit: Edit, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        let agenda = plan.calendar.as_ref().and_then(|c| c.agenda.as_ref());
        // Whichever of the two was read last is what the person sees.
        let seen = plan.page.as_ref().map(|p| p.revision);
        let base = seen
            .max(agenda.map(|a| a.revision))
            .unwrap_or(self.store.state.revision);
        plan.selected.clear();
        let start = match &edit {
            Edit::Add(tasks, _)
                if tasks.len() == 1
                    // What was drawn into the hours is the person's.
                    && tasks[0].due_time.is_none()
                    && self.places.hands.tasks.to_agent
                    && self
                        .places
                        .hands
                        .tasks
                        .written
                        .as_ref()
                        .is_some_and(|w| w.due.is_none() && !w.later) =>
            {
                let t = &tasks[0];
                Some(super::PlaceIntent::Start(
                    t.id,
                    t.title.clone(),
                    t.context.workspace,
                ))
            }
            _ => None,
        };
        let after = start
            .map(|intent| -> After { Box::new(move |s, w, cx| s.place_intent(intent, w, cx)) });
        self.send_plan(base, edit, after, cx);
        cx.notify();
    }

    /// Edits go out one by one: each is made on what the one before it left.
    fn send_plan(
        &mut self,
        base: p::Revision,
        edit: Edit,
        after: Option<After>,
        cx: &mut Context<Self>,
    ) {
        let scope = self.store.scope().0;
        let sending = &mut self.places.sending;
        if sending.scope != Some(scope) {
            *sending = Sending {
                scope: Some(scope),
                ..Default::default()
            };
        }
        sending.waiting.push_back((base, edit, after));
        self.next_plan(cx);
    }

    fn next_plan(&mut self, cx: &mut Context<Self>) {
        let sending = &mut self.places.sending;
        if sending.busy {
            return;
        }
        let Some((base, edit, after)) = sending.waiting.pop_front() else {
            return;
        };
        sending.busy = true;
        let base = base.max(sending.last);
        let scope = sending.scope;
        let ticked = match &edit {
            Edit::Change(ids, Change::Complete | Change::Reopen) => ids.clone(),
            _ => Vec::new(),
        };
        self.then(Ask::Planner(base, edit), move |s, done, w, cx| {
            if s.places.sending.scope != scope {
                return;
            }
            s.places.sending.busy = false;
            let mut ticks = s.places.ticks.iter_mut();
            if let Some(i) = ticks.position(|t| t.leaves && t.saved.is_none() && t.ids == ticked) {
                match &done {
                    Some(done) => s.places.ticks[i].saved = Some(done.revision),
                    None => drop(s.places.ticks.remove(i)),
                }
            }
            if done.is_none() {
                s.places.planner.carried = Default::default();
            }
            if let Some(done) = done {
                s.places.sending.last = done.revision;
                if Some(s.store.scope().0) == scope {
                    if let Some(after) = after {
                        after(s, w, cx);
                    }
                    s.refresh_opened(w, cx);
                }
            }
            s.places.planner.key = None;
            s.next_plan(cx);
            cx.notify();
        });
        cx.notify();
    }

    pub(in crate::shell) fn drop_task(
        &mut self,
        id: ResourceId,
        change: Change,
        cx: &mut Context<Self>,
    ) {
        let plan = &self.places.planner;
        if self.in_sight(Panel::Tasks)
            && plan
                .key
                .is_some_and(|(scope, ..)| scope == self.store.scope().0)
            && plan.rows().iter().any(|t| t.id == id)
        {
            let change = match change {
                Change::Before(List::Anytime, before) => self.places.planner.before_any(id, before),
                change => change,
            };
            self.set_down();
            self.change_tasks(id, change, cx);
        }
    }

    fn change_tasks(&mut self, id: ResourceId, change: Change, cx: &mut Context<Self>) {
        if id == add::new() {
            return self.choose_part(change, cx);
        }
        self.keep_opened(cx);
        let ids = self.places.planner.ids(id);
        self.commit_plan(Edit::Change(ids, change), cx);
    }

    pub(super) fn submit_plan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let today = self.today();
        let raw = self
            .places
            .hands
            .tasks
            .line
            .as_ref()
            .map(|(l, _)| l.read(cx).value())
            .unwrap_or_default();
        let text = raw.trim();
        let plan = &self.places.planner;
        let command = plan.command;
        let edit = match command {
            Some("?" | "f") => {
                let minutes = if command == Some("?") || text.is_empty() {
                    None
                } else {
                    let Some(m) = text.parse::<u32>().ok().filter(|n| (1..=1440).contains(n))
                    else {
                        return self.notice("Enter minutes from 1 to 1440", cx);
                    };
                    Some(m)
                };
                let read = self.store.link.read(p::Query::SuggestTask(minutes));
                let scope = self.store.scope();
                let plan = &mut self.places.planner;
                plan.suggestion = Some(cx.spawn(async move |weak, cx| {
                    let reply = read.await;
                    let _ = weak.update(cx, |s, cx| {
                        if s.store.scope() != scope {
                            return;
                        }
                        match reply {
                            Ok(p::View::SuggestedTask(Some((title, m, d)))) => {
                                let reason = m
                                    .map(|m| format!("{m} min"))
                                    .unwrap_or_else(|| "Ready today".into());
                                let by = d
                                    .map(|day| format!(", due {}", words::say_day(day, today)))
                                    .unwrap_or_default();
                                s.say_once(
                                    format!("{title} · {reason}{by}").into(),
                                    zephium_ui::sign::Sign::Calendar,
                                    cx,
                                );
                            }
                            Ok(p::View::SuggestedTask(None)) => s.notice(
                                if minutes.is_some() {
                                    "No timed task in Today fits"
                                } else {
                                    "No tasks ready today"
                                },
                                cx,
                            ),
                            _ => s.notice("Couldn’t read Today", cx),
                        }
                    });
                }));
                self.finish_command(cx);
                self.focus_at(At::Tasks, window, cx);
                return;
            }
            Some("/") => {
                if text.len() > 256 {
                    return self.notice("Use a shorter search", cx);
                }
                // On to what was found, with the words still there to change.
                if text.is_empty() {
                    self.cancel_command(cx);
                } else {
                    self.places.hands.tasks.cursor = self.places.planner.visible().first().copied();
                }
                self.focus_at(At::Tasks, window, cx);
                return cx.notify();
            }
            Some("project") if !text.is_empty() => {
                let id = ResourceId::generate();
                let edit = Edit::Project(p::TaskProject {
                    id,
                    title: text.into(),
                    notes: String::new(),
                    headings: vec![],
                    ink: p::TaskProject::next_ink(&plan.projects),
                });
                self.finish_command(cx);
                let shown: After =
                    Box::new(move |s, w, cx| s.show_list(List::Project(id), 0, w, cx));
                return self.send_plan(self.store.state.revision, edit, Some(shown), cx);
            }
            Some("heading" | "notes" | "rename")
                if let List::Project(id) = plan.list
                    && (command == Some("notes") || !text.is_empty())
                    && let Some(mut project) =
                        plan.projects.iter().find(|p| p.id == id).cloned() =>
            {
                if command == Some("notes") {
                    project.notes = text.into();
                } else if command == Some("rename") {
                    project.title = text.into();
                } else {
                    project.headings.push(text.into());
                }
                Edit::Project(project)
            }
            Some(_) => return self.notice("Write a name first", cx),
            None => {
                let items = if plan.paste.is_empty() {
                    self.places.hands.tasks.written.iter().cloned().collect()
                } else {
                    plan.paste.clone()
                };
                if items.is_empty() {
                    return;
                }
                if items
                    .iter()
                    .any(|w| w.title.is_empty() || w.title.len() > 1024 || w.labels.len() > 32)
                {
                    return self.notice("Use a short title and at most 32 labels", cx);
                }
                if plan.selection.is_some() {
                    return self.notice("Still reading the selection", cx);
                }
                let plan = &self.places.planner;
                let mut tasks: Vec<_> = items.into_iter().map(|w| plan.capture(w, today)).collect();
                if self.places.hands.tasks.to_agent && plan.paste.is_empty() {
                    for task in &mut tasks {
                        task.context.owner = p::Owner::Agent;
                        task.context.workspace = self.workspace();
                    }
                }
                if let Some(card) = plan.card {
                    if tasks.len() > 1 && !plan.quote.is_empty() {
                        return self.notice("Remove the selection before adding several tasks", cx);
                    }
                    for task in &mut tasks {
                        task.context.workspace = self.workspace();
                        task.context.cards.push(card);
                        task.notes = plan.quote.clone();
                    }
                }
                let after = plan
                    .after
                    .filter(|_| {
                        tasks.iter().all(|t| {
                            let day = t.due.into_iter().chain(t.deadline).min();
                            match plan.list {
                                List::Today => day.is_some_and(|d| d <= today),
                                List::Upcoming => day.is_some_and(|d| d > today),
                                List::Inbox => {
                                    !t.plan.someday && day.is_none() && t.project.is_none()
                                }
                                List::Someday => t.plan.someday,
                                List::Anytime => !t.plan.someday && day.is_none(),
                                List::Project(id) => t.project == Some(id),
                                List::Done | List::All | List::Trash => false,
                            }
                        })
                    })
                    .map(|id| (plan.list, id));
                Edit::Add(tasks, after)
            }
        };
        let mut then = None;
        if command.is_none() {
            let plan = &mut self.places.planner;
            if let Edit::Add(tasks, _) = &edit {
                let ids = || tasks.iter().map(|t| t.id).collect();
                then = plan.chosen.state.map(|to| (ids(), Change::MoveTo(to)));
                plan.fresh = tasks.iter().map(|t| t.id).collect();
                cx.spawn(async move |weak, cx| {
                    cx.background_executor()
                        .timer(zephium_ui::tokens::motion::fold() * 6)
                        .await;
                    let _ = weak.update(cx, |s, _| s.places.planner.fresh.clear());
                })
                .detach();
            }
            plan.chosen = plan.chosen.over();
            plan.unfolded = None;
            plan.after = None;
            plan.literal = None;
            self.places.planner.card = None;
            self.places.planner.quote.clear();
        }
        self.commit_plan(edit, cx);
        if let Some((ids, change)) = then {
            let base = self.store.state.revision;
            self.send_plan(base, Edit::Change(ids, change), None, cx);
        }
        if self.finish_command(cx) {
            self.focus_at(At::Tasks, window, cx);
        } else {
            self.places.planner.paste.clear();
            self.places.hands.tasks.to_agent = false;
            self.clear_line(At::Tasks, window, cx);
        }
    }

    pub(super) fn compose_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(words) = self.places.planner.words() else {
            return;
        };
        let state = words.read(cx);
        let raw = state.value();
        let k = &e.keystroke;
        if k.key == "backspace"
            && !k.modifiers.modified()
            && state.selected_range().is_empty()
            && let Some(r) = self
                .places
                .hands
                .tasks
                .written
                .as_ref()
                .and_then(|w| w.marks.iter().find(|r| r.end == state.cursor()))
                .cloned()
            && let Some(word) = raw.get(r.clone())
        {
            self.places.planner.literal = Some((r.clone(), word.into()));
            self.places.hands.tasks.written = Some(words::parse_for(
                &raw,
                self.today(),
                week_start(),
                Some(r),
                &self.places.planner.lists_by_name(),
            ));
        } else if k.key == "v"
            && k.modifiers.secondary(cx)
            && raw.is_empty()
            && self.places.planner.command.is_none()
            && !self.places.planner.runs
            && let Some(paste) = cx.read_from_clipboard().and_then(|item| item.text())
            && paste.lines().take(2).count() > 1
        {
            if paste.len() > 65536 || paste.lines().take(257).count() > 256 {
                self.notice("Paste up to 256 short tasks", cx);
            } else {
                let today = self.today();
                let start = week_start();
                self.places.planner.paste = paste
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| words::parse(s, today, start, None))
                    .collect();
            }
        } else {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

impl Shell {
    pub(in crate::shell) fn open_pin(
        &mut self,
        id: ResourceId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bring(Panel::Tasks, cx);
        self.places.arriving = None;
        self.focus_at(At::Tasks, w, cx);
        self.unfold(id, false, w, cx);
    }

    /// A new task for today, in this workspace and on its canvas. What it is
    /// called is written beside it.
    pub(in crate::shell) fn add_task_here(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let today = crate::shell::over::today();
        let mut task = self.places.planner.capture(Written::default(), today);
        task.title = "New task".into();
        task.due = Some(today);
        task.context.workspace = self.workspace();
        let id = task.id;
        let at = self.drop_world(self.seen().center(), cx);
        let add = Ask::Planner(self.store.state.revision, Edit::Add(vec![task], None));
        self.then(add, move |s, added, _, cx| {
            if added.is_none() {
                return s.notice("Couldn’t add the task. Please try again", cx);
            }
            let pin = Edit::Pin(id, pin_at(at));
            s.then(
                Ask::Planner(s.store.state.revision, pin),
                move |s, _, w, cx| s.open_pin(id, w, cx),
            );
        });
        w.refresh();
    }

    pub(in crate::shell) fn pin_task(
        &mut self,
        id: ResourceId,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let plan = &self.places.planner;
        let at = w.mouse_position();
        if self.places.open.is_some()
            || self.place != crate::shell::Place::Canvas
            || !plan.rows().iter().any(|r| r.id == id)
            || !self.seen().contains(&at)
        {
            return;
        }
        let at = self.drop_world(w.mouse_position(), cx);
        self.commit_plan(Edit::Pin(id, pin_at(at)), cx);
    }

    pub fn plan_move(&mut self, step: isize, extend: bool, cx: &mut Context<Self>) -> bool {
        let plan = &mut self.places.planner;
        let rows = plan.visible();
        let at = rows
            .iter()
            .position(|id| Some(*id) == self.places.hands.tasks.cursor);
        if step < 0 && at.is_none_or(|i| i == 0) {
            return false;
        }
        let next = at
            .map_or(0, |i| i.saturating_add_signed(step))
            .min(rows.len().saturating_sub(1));
        let Some(&id) = rows.get(next) else {
            return false;
        };
        if extend {
            let from = rows
                .iter()
                .position(|id| Some(*id) == plan.anchor)
                .or(at)
                .unwrap_or(next);
            plan.anchor = Some(rows[from]);
            plan.selected = rows[from.min(next)..=from.max(next)].to_vec();
        } else {
            plan.anchor = Some(id);
        }
        self.places.hands.tasks.cursor = Some(id);
        plan.reveal(id);
        cx.notify();
        true
    }

    fn reorder_task(&mut self, up: bool, cx: &mut Context<Self>) {
        let plan = &self.places.planner;
        let Some((first, next)) = self
            .places
            .hands
            .tasks
            .cursor
            .and_then(|id| Some((id, plan.neighbour(id, up)?)))
            .map(|(id, other)| if up { (other, id) } else { (id, other) })
        else {
            return;
        };
        // Moving the lower row before its neighbour also works for the last
        // pair on a page, without jumping over the unseen remainder.
        let change = match plan.list {
            List::Anytime => plan.before_any(next, Some(first)),
            list => Change::Before(list, Some(first)),
        };
        self.commit_plan(Edit::Change(vec![next], change), cx);
    }
    fn plan_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .places
            .hands
            .tasks
            .focus
            .as_ref()
            .is_some_and(|f| f.is_focused(window))
        {
            return;
        }
        let k = &e.keystroke;
        let plan = &self.places.planner;
        let key = k.key.as_str();
        if k.modifiers.secondary(cx)
            && k.modifiers.alt
            && matches!(key, "up" | "down")
            && !matches!(plan.list, List::All | List::Done | List::Trash)
        {
            self.reorder_task(key == "up", cx);
        } else if k.modifiers.platform || k.modifiers.control || k.modifiers.alt {
            return;
        } else if plan.on_board && matches!(key, "left" | "right") {
            let Some(row) = plan
                .rows()
                .iter()
                .find(|r| Some(r.id) == self.places.hands.tasks.cursor)
            else {
                return;
            };
            let i = lines::column_for(row);
            let next = if key == "left" {
                i.saturating_sub(1)
            } else {
                (i + 1).min(lines::STATES.len() - 1)
            };
            if i != next {
                self.change_tasks(row.id, Change::MoveTo(lines::STATES[next].0), cx);
            }
        } else if plan.list == List::Trash && key == "enter" {
            if let Some(id) = self.places.hands.tasks.cursor {
                self.commit_plan(Edit::Change(vec![id], Change::Restore), cx)
            }
        } else if plan.list == List::Trash && !matches!(key, "up" | "down") {
            return;
        } else if matches!(key, "up" | "down" | "j" | "k") {
            let up = matches!(key, "up" | "k");
            let open = plan.opened(At::Tasks).is_some();
            if self.plan_move(if up { -1 } else { 1 }, k.modifiers.shift && !open, cx) {
                // The open one goes along.
                if let Some(id) = self.places.hands.tasks.cursor.filter(|_| open) {
                    self.unfold(id, false, window, cx);
                }
            } else if !open {
                self.focus_line(At::Tasks, window, cx);
            }
        } else if k.modifiers.shift && matches!(key, "d" | "l") {
            let what = if key == "d" { "deadline" } else { "labels" };
            self.run_command(what, window, cx);
        } else if let Some(&key) = COMMANDS
            .iter()
            .find(|key| **key == k.key.as_str() || **key == "enter" && k.key == "space")
        {
            self.run_command(key, window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn undo_task(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self
            .places
            .ticks
            .iter()
            .rposition(|t| t.scope == self.store.scope().0 && !t.leaves)
        {
            self.places.ticks.remove(i);
            cx.notify();
        } else {
            self.send_plan(self.store.state.revision, Edit::Undo, None, cx);
            cx.notify();
        }
    }

    /// Take delayed ticks and the edits queued behind an outstanding receipt.
    /// The window can go away before either the timer or next frame runs.
    pub(in crate::shell) fn finish_tasks(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<Vec<(p::Revision, Edit)>> {
        self.fold_task(cx);
        let scope = self.store.scope().0;
        let sending = std::mem::take(&mut self.places.sending);
        let mut ticks = std::mem::take(&mut self.places.ticks);
        ticks.retain(|t| !t.leaves);
        if self.places.planner.editor.is_some()
            || (!sending.waiting.is_empty() && sending.scope != Some(scope))
            || ticks.iter().any(|tick| tick.scope != scope)
        {
            return None;
        }
        let queued = sending
            .waiting
            .into_iter()
            .map(|(base, edit, _)| (base, edit));
        let delayed = ticks
            .into_iter()
            .map(|tick| (tick.base, Edit::Change(tick.ids, tick.change)));
        Some(
            queued
                .chain(delayed)
                .map(|(base, edit)| (base.max(sending.last), edit))
                .collect(),
        )
    }

    pub(in crate::shell) fn tick_task(
        &mut self,
        id: ResourceId,
        done: bool,
        cx: &mut Context<Self>,
    ) {
        let revision = self.store.scope().1;
        let plan = &self.places.planner;
        let ids = plan.ids(id);
        let base = plan
            .page
            .as_ref()
            .filter(|_| plan.rows().iter().any(|r| r.id == id))
            .map_or(revision, |p| p.revision);
        self.keep_opened(cx);
        self.stage_tick(ids, done, base, cx);
    }

    fn stage_tick(
        &mut self,
        ids: Vec<ResourceId>,
        done: bool,
        base: p::Revision,
        cx: &mut Context<Self>,
    ) {
        let Some(&id) = ids.first() else { return };
        let scope = self.store.scope().0;
        if let Some(i) = self
            .places
            .ticks
            .iter()
            .position(|tick| tick.scope == scope && ids.iter().any(|id| tick.ids.contains(id)))
        {
            if !self.places.ticks[i].leaves {
                self.places.ticks.remove(i);
            }
            return cx.notify();
        }
        let delay = cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(zephium_ui::tokens::motion::close())
                .await;
            let _ = weak.update(cx, |s, cx| {
                let Some(i) = s
                    .places
                    .ticks
                    .iter()
                    .position(|t| t.scope == scope && t.ids.contains(&id))
                else {
                    return;
                };
                if s.store.scope().0 != scope {
                    s.places.ticks.remove(i);
                    return cx.notify();
                }
                let tick = &mut s.places.ticks[i];
                tick.leaves = true;
                let (base, ids, change) = (tick.base, tick.ids.clone(), tick.change.clone());
                // The next one is at hand for the keys.
                let plan = &mut s.places.planner;
                let cursor = &mut s.places.hands.tasks.cursor;
                if plan.editor.is_none() && cursor.is_some_and(|id| ids.contains(&id)) {
                    let rows = plan.visible();
                    let from = rows.iter().position(|id| Some(*id) == *cursor).unwrap_or(0);
                    let stays = |id: &&ResourceId| !ids.contains(id);
                    let next = rows[from.min(rows.len())..].iter().find(stays);
                    *cursor = next.or(rows.iter().rfind(stays)).copied();
                }
                plan.selected.retain(|id| !ids.contains(id));
                s.send_plan(base, Edit::Change(ids, change), None, cx);
                cx.notify();
            });
        });
        self.places.ticks.push(Tick {
            scope,
            base,
            change: if done {
                Change::Reopen
            } else {
                Change::Complete
            },
            ids,
            leaves: false,
            saved: None,
            _delay: delay,
        });
        cx.notify();
    }

    pub(in crate::shell) fn run_command(
        &mut self,
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let plan = &mut self.places.planner;
        match key {
            "b" => return self.split_panel(Panel::Tasks, cx),
            "undo" => return self.undo_task(cx),
            "n" | "c" => {
                plan.after = self
                    .places
                    .hands
                    .tasks
                    .cursor
                    .filter(|_| !matches!(plan.list, List::All | List::Done));
                self.finish_command(cx);
                return self.focus_line(At::Tasks, window, cx);
            }
            "?" => {
                self.begin_command(key, window, cx);
                return self.submit_plan(window, cx);
            }
            "f" | "/" | "project" | "notes" | "heading" | "rename" => {
                self.begin_command(key, window, cx);
                let project = self.places.planner.project();
                let words = match key {
                    "notes" => project.map(|p| p.notes.clone()),
                    "rename" => project.map(|p| p.title.clone()),
                    _ => None,
                };
                if let Some(words) = words {
                    self.write_at(At::Tasks, &words, window, cx);
                }
                return;
            }
            _ => {}
        }
        let Some(id) = self
            .places
            .hands
            .tasks
            .cursor
            .or_else(|| plan.selected.first().copied())
        else {
            return self.notice("Choose a task first", cx);
        };
        let row = plan.rows().iter().find(|r| r.id == id);
        let change = match key {
            // Pressed again it goes on to the name.
            "enter" if plan.opened(At::Tasks).is_some_and(|e| e.task.id == id) => {
                return self.write_title(window, cx)
            }
            "enter" | "i" => return self.unfold(id, key == "i", window, cx),
            "g" => return self.start_focus(25, Some(id), cx),
            "e" => {
                let done = row.is_some_and(|r| r.state.closed());
                return self.tick_task(id, done, cx);
            }
            "a" => {
                if self.about(id).is_some_and(|t| t.free()) {
                    self.task_menu(TaskMenu::Who(id), window, cx);
                }
                return;
            }
            "t" => Change::Day(Some(self.today())),
            "1" => Change::Priority(Priority::Low),
            "2" => Change::Priority(Priority::Medium),
            "3" => Change::Priority(Priority::High),
            "4" => Change::Priority(Priority::Urgent),
            "0" => Change::Priority(Priority::None),
            "backspace" | "delete" => Change::Remove,
            "x" => {
                if let Some(i) = plan.selected.iter().position(|v| *v == id) {
                    plan.selected.remove(i);
                } else {
                    plan.selected.push(id);
                }
                plan.anchor = Some(id);
                self.focus_at(At::Tasks, window, cx);
                return cx.notify();
            }
            "s" => return self.task_menu(TaskMenu::State(id), window, cx),
            "d" => return self.task_menu(TaskMenu::Day(id), window, cx),
            "deadline" => return self.task_menu(TaskMenu::Deadline(id), window, cx),
            "l" => return self.task_menu(TaskMenu::Project(id), window, cx),
            "labels" => return self.task_menu(TaskMenu::Labels(id), window, cx),
            "p" => return self.task_menu(TaskMenu::Priority(id), window, cx),
            "." => return self.task_menu(TaskMenu::Task(id), window, cx),
            _ => return,
        };
        self.change_tasks(id, change, cx);
    }
}

/// The keys of the list.
const COMMANDS: &[&str] = &[
    "enter",
    "i",
    "a",
    "e",
    "g",
    "t",
    "s",
    "d",
    "p",
    "l",
    "1",
    "2",
    "3",
    "4",
    "0",
    "n",
    "c",
    "x",
    "/",
    "?",
    "f",
    "b",
    ".",
    "backspace",
    "delete",
];

type After = Box<dyn FnOnce(&mut Shell, &mut Window, &mut Context<Shell>)>;

/// Edits on their way to the store.
#[derive(Default)]
pub(super) struct Sending {
    scope: Option<p::Scope>,
    waiting: VecDeque<(p::Revision, Edit, Option<After>)>,
    busy: bool,
    /// What the last of them left.
    last: p::Revision,
}

impl Planner {
    fn project(&self) -> Option<&p::TaskProject> {
        self.projects
            .iter()
            .find(|p| List::Project(p.id) == self.list)
    }
    pub(super) fn current_task(&self) -> Option<ResourceId> {
        match &self.editor {
            Some(editor) => Some(editor.task.id),
            None => self.selected.first().copied(),
        }
    }
    pub(super) fn focused_editor(
        &self,
        w: &Window,
        cx: &gpui::App,
    ) -> Option<crate::shell::voice::Editor> {
        use crate::shell::voice::Editor;
        use gpui::Focusable as _;
        if let Some(words) = self.words()
            && words.read(cx).focus_handle(cx).is_focused(w)
        {
            return Some(Editor::Area(words.clone()));
        }
        let editor = self.editor.as_ref()?;
        if let Some((_, step, _)) = &editor.step
            && step.read(cx).focus_handle(cx).is_focused(w)
        {
            return Some(Editor::Line(step.clone()));
        }
        if editor.title.read(cx).focus_handle(cx).is_focused(w) {
            return Some(Editor::Line(editor.title.clone()));
        }
        editor
            .text
            .read(cx)
            .focus_handle(cx)
            .is_focused(w)
            .then(|| Editor::Area(editor.text.clone()))
    }
}

impl Shell {
    pub(in crate::shell) fn voice_task(&mut self, words: &str, cx: &mut Context<Self>) {
        if self.store.link.private {
            return self.notice("Tasks stay out of private pages", cx);
        }
        self.add_voice_tasks(std::iter::once(words), cx)
    }
    pub(in crate::shell) fn add_voice_tasks<'a>(
        &mut self,
        words: impl Iterator<Item = &'a str>,
        cx: &mut Context<Self>,
    ) {
        if self.store.link.private {
            return;
        }
        let today = self.today();
        let mut plan = Planner::default();
        let mut tasks = Vec::new();
        for word in words {
            let parsed = plan.read(word, today);
            if tasks.len() >= 16
                || parsed.title.is_empty()
                || parsed.title.len() > 1024
                || parsed.labels.len() > 32
            {
                return self.notice("Use a short title and at most 32 labels", cx);
            }
            tasks.push(plan.capture(parsed, today))
        }
        let count = tasks.len();
        if count == 0 {
            return;
        }
        let scope = self.store.scope().0;
        self.then(
            Ask::Planner(self.store.state.revision, Edit::Add(tasks, None)),
            move |s, done, _, cx| {
                if s.store.scope().0 == scope && done.is_some() {
                    s.places.planner.key = None;
                    s.confirmed(
                        if count == 1 {
                            "Task added"
                        } else {
                            "Tasks added"
                        },
                        cx,
                    );
                }
            },
        );
    }
}

impl super::PlacesState {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn first_pair(&self) -> Option<[ResourceId; 2]> {
        let rows = self.planner.rows();
        (self.planner.list == List::Today && rows.len() >= 2).then(|| [rows[0].id, rows[1].id])
    }
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn board_counts(&self) -> Option<[usize; 4]> {
        (self.board_ready() && self.planner.loading.is_none())
            .then(|| self.planner.columns.each_ref().map(Vec::len))
    }
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn board_ready(&self) -> bool {
        self.planner.board && !self.planner.rows().is_empty()
    }
}

/// Where the card of a task lies around a point of the canvas.
fn pin_at(at: zephium_canvas::model::Point) -> p::Bounds {
    use zephium_ui::tokens::{size, space};
    let width = f32::from(size::peek()) as u16;
    let height = f32::from(size::table_row() + space::s32()) as u16;
    p::Bounds {
        x: at.x.round() as i32 - i32::from(width) / 2,
        y: at.y.round() as i32 - i32::from(height) / 2,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_in_the_card_leaves_one_thing_at_a_time() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, _, cx| s.bring(Panel::Tasks, cx))?;
            let draw = |b: &mut crate::shell::bench::Bench| {
                b.cx.run_until_parked();
                b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))
            };
            draw(b)?;
            b.update(|s, w, cx| {
                s.write_a_task(w, cx);
                s.write_in_place("Call Ada", w, cx);
                s.submit_plan(w, cx);
            })?;
            b.settle(
                |_| true,
                |s| s.settled_tasks() && !s.places.planner.rows().is_empty(),
            )?;
            draw(b)?;
            b.update(|s, w, cx| {
                s.plan_move(1, false, cx);
                s.run_command("x", w, cx);
                s.write_a_task(w, cx);
                s.press_part("day", w, cx);
            })?;
            draw(b)?;
            let mut left = Vec::new();
            for _ in 0..3 {
                b.update(|s, w, cx| s.escape(w, cx))?;
                draw(b)?;
                left.push(b.read(|s| {
                    let plan = &s.places.planner;
                    (plan.unfolded.is_some(), plan.selected.len())
                }));
            }
            assert_eq!(left, [(false, 1), (false, 0), (false, 0)]);
            Ok(())
        })
    }

    #[test]
    fn a_task_half_written_is_there_after_a_look_at_the_calendar() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
            b.update(|s, w, cx| {
                s.write_in_place("Book a train tomorrow", w, cx);
                s.run_command("/", w, cx);
                s.write_in_place("Work", w, cx);
                s.places_escape(w, cx);
                // A day has room in the card, a week in the middle.
                s.open_calendar(false, w, cx);
                assert!(s.card_shows(Panel::Time));
                assert_eq!(s.places.open, Some(Panel::Tasks));
                s.open_calendar(true, w, cx);
                assert_eq!(s.places.open, Some(Panel::Time));
                assert!(s.places.hands.time.line.is_none());
                s.show_panel(Some(Panel::History), cx);
                s.places_escape(w, cx);
                assert_eq!(s.places.open, Some(Panel::Time));
                s.places_escape(w, cx);
                assert_eq!(s.places.open, Some(Panel::Tasks));
                assert_eq!(
                    s.places.planner.words().unwrap().read(cx).value().as_ref(),
                    "Book a train tomorrow"
                );
                s.focus_line(At::Tasks, w, cx);
                s.places_escape(w, cx);
                assert_eq!(s.places.open, Some(Panel::Tasks));
                s.places_escape(w, cx);
                assert!(s.places.open.is_none());
                s.show_panel(Some(Panel::Tasks), cx);
                assert_eq!(
                    s.places.planner.words().unwrap().read(cx).value().as_ref(),
                    "Book a train tomorrow"
                );
            })
        })
    }

    /// Time in the card beside Tasks in the middle: each has its own line and
    /// its own open task.
    #[test]
    fn the_hours_and_the_tasks_are_used_beside_each_other() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            let draw = |b: &mut crate::shell::bench::Bench| {
                b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))
            };
            b.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
            b.update(|s, _, cx| s.bring(Panel::Time, cx))?;
            draw(b)?;
            b.settle(|_| true, |s| s.calendar_agenda().is_some())?;
            b.settle(|_| true, |s| s.places.planner.page.is_some())?;
            assert!(b.read(|s| s.in_sight(Panel::Tasks) && s.in_sight(Panel::Time)));

            // Words for the agent stand in the tasks while hours are drawn.
            b.update(|s, w, cx| {
                s.write_at(At::Tasks, "Find a hotel", w, cx);
                s.places.hands.tasks.to_agent = true;
                s.draw_slot([20 * 60, 21 * 60], true, w, cx);
                s.write_at(At::Time, "Swim", w, cx);
            })?;
            draw(b)?;
            b.update(|s, w, cx| {
                let save = s.places.hands.time.line.is_some();
                assert!(save, "the line of the hours is its own");
                s.calendar_slot_saved(w, cx);
            })?;
            b.settle(
                |_| true,
                |s| s.settled_tasks() && s.planned("Swim").is_some(),
            )?;
            let line = |s: &Shell| {
                s.places
                    .hands
                    .tasks
                    .written
                    .as_ref()
                    .map(|w| w.title.clone())
            };
            assert_eq!(b.read(line).as_deref(), Some("Find a hotel"));
            assert!(b.read(|s| s.places.hands.tasks.to_agent && !s.places.planner.runs));

            // It opens where it was pressed, and only there.
            b.update(|s, w, cx| {
                let id = s.planned("Swim").expect("planned");
                s.unfold_at(At::Time, id, w, cx);
            })?;
            b.settle(|_| true, |s| s.places.planner.is_opened(At::Time))?;
            assert!(!b.read(|s| s.places.planner.is_opened(At::Tasks)));
            // Leaving the tasks leaves it open.
            b.update(|s, _, cx| s.show_panel(None, cx))?;
            assert!(b.read(|s| s.places.planner.is_opened(At::Time)));

            // Escape closes one thing at a time and leaves the card.
            b.cx.update(crate::shell::bind_keys);
            let escape = |b: &mut crate::shell::bench::Bench| -> anyhow::Result<()> {
                let key = gpui::Keystroke::parse("escape")?;
                b.cx.update_window(b.window, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.dispatch_keystroke(key, cx);
                    w.draw(cx).clear(cx);
                })?;
                b.cx.run_until_parked();
                Ok(())
            };
            b.update(|s, w, cx| {
                let id = s.planned("Swim").expect("planned");
                s.focus_at(At::Time, w, cx);
                s.task_menu(TaskMenu::Priority(id), w, cx);
            })?;
            escape(b)?;
            let open = |s: &Shell| s.places.planner.is_opened(At::Time);
            assert!(b.read(|s| s.card_shows(Panel::Time)) && b.read(open));
            escape(b)?;
            assert!(b.read(|s| s.card_shows(Panel::Time)) && !b.read(open));

            // A note in the card goes back to the list first.
            b.update(|s, w, cx| {
                s.bring(Panel::Notes, cx);
                s.start_note("Paper", w, cx);
            })?;
            b.settle(|_| true, |s| !s.places.books.lists())?;
            escape(b)?;
            assert!(b.read(|s| s.card_shows(Panel::Notes) && s.places.books.lists()));
            Ok(())
        })
    }
}
