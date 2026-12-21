//! Commands belong to the list and the revision on which the person saw it.
use super::{week_start, words, Panel, Shell, Written};
use crate::model::{Ask, ResourceId};
use gpui::{AppContext as _, Context, Entity, KeyDownEvent, ListAlignment, ListState, Window};
use std::ops::Range;
use zephium_core::{
    product::{self as p, PlannerEdit as Edit, TaskChange as Change, TaskList as List},
    tasks::{Date, TaskPriority as Priority},
};
use zephium_ui::parts::inline::{InputEvent, InputState, TextareaState};

mod calendar;
mod draw;
mod note;

// The window's attention feed contains only a sample of planned tasks.
// Use the first unfiltered page for both badges, including its overflow mark.
#[derive(Default)]
pub(super) struct TodayBadge {
    key: Option<(p::Scope, p::Revision, Date)>,
    label: Option<gpui::SharedString>,
    read: Option<gpui::Task<()>>,
}

impl TodayBadge {
    fn show(&mut self, page: &p::TaskPage) {
        self.label = (!page.rows.is_empty())
            .then(|| format!("{}{}", page.rows.len(), if page.more { "+" } else { "" }).into());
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
                    badge.show(&page);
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
    ids: Vec<ResourceId>,
    _delay: gpui::Task<()>,
}

#[derive(Default)]
pub(super) struct Planner {
    calendar: Option<calendar::Calendar>,
    board_scroll: gpui::ScrollHandle,
    lanes: [Option<ListState>; 4],
    columns: [Vec<usize>; 4],
    // The calendar and the list have different Return actions.
    other_line: Option<super::Line>,
    before_command: Option<super::Line>,
    pub(super) runs: bool,
    card: Option<p::CardId>,
    quote: String,
    selection: Option<gpui::Task<()>>,
    pub(super) list: List,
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
    menu: bool,
    nav: bool,
    gap: Option<ResourceId>,
    pub(super) split: bool,
    command: Option<&'static str>,
    pub(super) paste: Vec<Written>,
    literal: Option<(Range<usize>, String)>,
    opening: Option<gpui::Task<()>>,
    editor: Option<Editor>,
}
struct Editor {
    dirty: bool,
    steps: bool,
    task: Box<p::Task>,
    base: p::Revision,
    title: Entity<InputState>,
    text: Entity<TextareaState>,
    _subscription: gpui::Subscription,
}

impl Planner {
    pub(super) fn read(&mut self, text: &str, today: Date) -> Written {
        if self.command.is_some() || self.in_calendar() {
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
        words::parse(
            text,
            today,
            week_start(),
            self.literal.as_ref().map(|(r, _)| r.clone()),
        )
    }
    pub(super) fn subview(&self) -> usize {
        if self.runs {
            2
        } else {
            usize::from(self.in_calendar())
        }
    }

    pub(super) fn in_calendar(&self) -> bool {
        self.calendar.is_some()
    }

    pub(super) fn has_draft(&self, cx: &Context<Shell>) -> bool {
        !self.paste.is_empty()
            || self
                .before_command
                .as_ref()
                .is_some_and(|(l, _)| !l.read(cx).value().is_empty())
            || self
                .other_line
                .as_ref()
                .is_some_and(|(l, _)| !l.read(cx).value().is_empty())
    }

    pub(super) fn pause(&mut self) {
        self.menu = false;
        self.nav = false;
        self.loading = None;
        self.opening = None;
        self.key = None;
        self.selection = None;
        self.suggestion = None;
        if let Some(cal) = self.calendar.as_mut() {
            cal.pulse = None;
        }
    }

    pub(super) fn editing(&self) -> bool {
        self.editor.is_some()
    }
    fn rows(&self) -> &[p::TaskSummary] {
        self.page.as_ref().map_or(&[], |p| &p.rows)
    }
    fn ids(&self, id: ResourceId) -> Vec<ResourceId> {
        if self.selected.contains(&id) {
            self.selected.clone()
        } else {
            vec![id]
        }
    }
    fn reveal_board(&self, id: ResourceId) {
        let Some(row) = self.rows().iter().find(|r| r.id == id) else {
            return;
        };
        let col = draw::column_for(row.state);
        let at = self
            .rows()
            .iter()
            .take_while(|r| r.id != id)
            .filter(|r| draw::column_for(r.state) == col)
            .count();
        self.board_scroll.scroll_to_item(col);
        if let Some(scroll) = &self.lanes[col] {
            scroll.scroll_to_reveal_item(at);
        }
    }
    fn scroll(&mut self) -> ListState {
        let n = self.rows().len();
        self.scroll
            .get_or_insert_with(|| ListState::new(n, ListAlignment::Top, Default::default()))
            .clone()
    }
    fn capture(&self, w: Written, today: Date) -> p::Task {
        let someday =
            w.later || self.list == List::Someday && w.due.is_none() && w.deadline.is_none();
        let fallback = match self.list {
            List::Today => Some(today),
            List::Upcoming => today.add_days(1),
            _ => None,
        };
        p::Task {
            id: ResourceId::generate(),
            title: w.title,
            notes: String::new(),
            due: if someday { None } else { w.due.or(fallback) },
            due_time: w.time,
            deadline: w.deadline,
            repeat: w.repeat,
            project: if let List::Project(id) = self.list {
                Some(id)
            } else {
                None
            },
            plan: Box::new(p::TaskPlan {
                priority: w.priority,
                duration: w.duration,
                labels: w.labels,
                someday,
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
        self.show_panel(Some(Panel::Tasks), cx);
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
    fn begin_command(&mut self, key: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        let line = self.places.line.take();
        if plan.command.replace(key).is_none() {
            plan.before_command = line;
        }
        self.places.written = None;
        self.line("", Self::write_task, w, cx);
        self.focus_line(w, cx);
    }

    fn finish_command(&mut self, cx: &Context<Self>) -> bool {
        let plan = &mut self.places.planner;
        if plan.command.take().is_none() {
            return false;
        }
        self.places.line = plan.before_command.take();
        self.read_line(cx);
        true
    }

    pub(super) fn cancel_command(&mut self, cx: &Context<Self>) -> bool {
        let plan = &mut self.places.planner;
        if plan.in_calendar() || plan.runs {
            return false;
        }
        if std::mem::take(&mut plan.menu) || std::mem::take(&mut plan.nav) {
            return true;
        }
        if plan.command.is_some() {
            return self.finish_command(cx);
        }
        if !plan.paste.is_empty() {
            plan.paste.clear();
            return true;
        }
        false
    }

    fn load_list(&mut self, cx: &mut Context<Self>) {
        let (scope, rev) = self.store.scope();
        let key = (scope, rev, self.today());
        let plan = &mut self.places.planner;
        if plan.key == Some(key) {
            return;
        }
        if plan.key.is_some_and(|(old, ..)| old != scope) {
            *plan = Planner::default();
            self.places.cursor = None;
        }
        plan.key = Some(key);
        let query = p::Query::TaskList(plan.list, plan.offset, plan.filter.clone());
        plan.loading = Some(cx.spawn(async move |weak, cx| {
            let (rows, projects) = futures_util::future::join(
                super::load(&weak, cx, scope, |link| link.read(query.clone())),
                super::load(&weak, cx, scope, |link| link.read(p::Query::TaskProjects)),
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
            self.places.today_badge.show(&page);
        }
        plan.projects = projects;
        match list {
            List::Today => page.rows.sort_by_key(|r| {
                r.due
                    .into_iter()
                    .chain(r.deadline)
                    .min()
                    .is_none_or(|d| d >= today)
            }),
            List::Upcoming => page
                .rows
                .sort_by_key(|r| r.due.into_iter().chain(r.deadline).min()),
            List::Project(id) if let Some(project) = plan.projects.iter().find(|p| p.id == id) => {
                page.rows.sort_by_key(|r| {
                    r.heading
                        .as_ref()
                        .and_then(|h| project.headings.iter().position(|v| v == h))
                });
            }
            _ => {}
        }
        if page.rows.is_empty() && plan.offset > 0 {
            plan.offset = plan.offset.saturating_sub(p::TASK_PAGE as u32);
            plan.key = None;
        }
        let exists = |id: &ResourceId| page.rows.iter().any(|r| r.id == *id);
        plan.selected.retain(exists);
        if plan.opening.is_none() && plan.editor.is_none() {
            self.places.cursor = self.places.cursor.filter(exists);
        }
        if let Some(scroll) = &plan.scroll {
            let first = plan
                .rows()
                .iter()
                .zip(&page.rows)
                .take_while(|(a, b)| a == b)
                .count();
            if first != page.rows.len() || first != plan.rows().len() {
                let top = scroll.logical_scroll_top();
                scroll.splice(first..plan.rows().len(), page.rows.len() - first);
                if top.item_ix < page.rows.len() {
                    scroll.scroll_to(top);
                }
            }
        }
        if list == List::Board {
            for column in &mut plan.columns {
                column.clear();
            }
            for (index, row) in page.rows.iter().enumerate() {
                plan.columns[draw::column_for(row.state)].push(index);
            }
            for (lane, column) in plan.lanes.iter_mut().zip(&plan.columns) {
                let count = column.len();
                if let Some(scroll) = lane {
                    let top = scroll.logical_scroll_top();
                    scroll.reset(count);
                    if top.item_ix < count {
                        scroll.scroll_to(top);
                    }
                } else {
                    *lane = Some(ListState::new(
                        count,
                        ListAlignment::Top,
                        Default::default(),
                    ));
                }
            }
        }
        plan.page = Some(page);
        if list == List::Board
            && let Some(id) = self.places.cursor
        {
            plan.reveal_board(id)
        }
        cx.notify();
    }

    pub fn split_tasks(&mut self, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        plan.split = !plan.split;
        plan.nav = false;
        plan.menu = false;
        cx.notify();
    }

    pub fn task_menu(&mut self, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        plan.nav = false;
        plan.menu = !plan.menu;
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
        plan.nav = false;
        plan.runs = false;
        plan.list = list;
        plan.after = None;
        plan.suggestion = None;
        plan.offset = offset;
        plan.selected.clear();
        plan.anchor = None;
        plan.menu = false;
        plan.loading = None;
        plan.key = None;
        plan.page = None;
        plan.scroll = None;
        self.finish_command(cx);
        self.places.cursor = None;
        self.focus_place(window, cx);
        cx.notify();
    }

    fn commit_plan(&mut self, edit: Edit, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        let base = plan
            .calendar
            .as_ref()
            .and_then(|c| c.agenda.as_ref().map(|a| a.revision))
            .or_else(|| plan.page.as_ref().map(|p| p.revision))
            .unwrap_or(self.store.state.revision);
        plan.menu = false;
        plan.selected.clear();
        let start = match &edit {
            Edit::Add(tasks, _)
                if tasks.len() == 1
                    && self.places.to_agent
                    && self
                        .places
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
        let scope = self.store.scope().0;
        self.then(Ask::Planner(base, edit), move |s, done, w, cx| {
            if s.store.scope().0 != scope {
                return;
            }
            if let Some(intent) = start
                && done.is_some()
            {
                s.place_intent(intent, w, cx);
            }
            s.places.planner.key = None;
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
        if self.places.open == Some(Panel::Tasks)
            && plan
                .key
                .is_some_and(|(scope, ..)| scope == self.store.scope().0)
            && plan.rows().iter().any(|t| t.id == id)
        {
            self.change_tasks(id, change, cx);
        }
    }

    fn change_tasks(&mut self, id: ResourceId, change: Change, cx: &mut Context<Self>) {
        let ids = self.places.planner.ids(id);
        self.commit_plan(Edit::Change(ids, change), cx);
    }

    pub(super) fn submit_plan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let today = self.today();
        let raw = self
            .places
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
                self.focus_place(window, cx);
                return;
            }
            Some("/") => {
                if text.len() > 256 {
                    return self.notice("Use a shorter search", cx);
                }
                self.places.planner.filter = text.to_owned();
                self.show_list(self.places.planner.list, 0, window, cx);
                return;
            }
            Some("project") if !text.is_empty() => Edit::Project(p::TaskProject {
                id: ResourceId::generate(),
                title: text.into(),
                notes: String::new(),
                headings: vec![],
            }),
            Some("heading" | "notes")
                if let List::Project(id) = plan.list
                    && let Some(mut project) =
                        plan.projects.iter().find(|p| p.id == id).cloned() =>
            {
                if command == Some("notes") {
                    project.notes = text.into();
                } else {
                    project.headings.push(text.into());
                }
                Edit::Project(project)
            }
            Some(key) => {
                let parsed = words::parse(&format!("Task {text}"), today, week_start(), None);
                let change = match key {
                    "s" if parsed.later => Change::Someday,
                    "s" if parsed.due.is_some() || text.is_empty() => {
                        Change::Schedule(parsed.due, parsed.time)
                    }
                    "d" if parsed.due.or(parsed.deadline).is_some() || text.is_empty() => {
                        Change::Deadline(parsed.deadline.or(parsed.due))
                    }
                    "p" if text.is_empty() => Change::Project(None, None),
                    "p" => {
                        let (name, heading) = text
                            .split_once('/')
                            .map_or((text, None), |(n, h)| (n.trim(), Some(h.trim().into())));
                        let mut matches = plan
                            .projects
                            .iter()
                            .filter(|p| p.title.eq_ignore_ascii_case(name));
                        let Some(p) = matches.next().filter(|_| matches.next().is_none()) else {
                            return self.notice("Enter a unique project name", cx);
                        };
                        Change::Project(Some(p.id), heading)
                    }
                    "l" if !text.is_empty() => Change::Label(text.trim_start_matches('#').into()),
                    "m" => {
                        let mut matches = self
                            .store
                            .state
                            .places
                            .active
                            .iter()
                            .filter(|w| self.name_of(w).eq_ignore_ascii_case(text));
                        let Some(w) = matches.next().filter(|_| matches.next().is_none()) else {
                            return self.notice("Enter a unique workspace name", cx);
                        };
                        Change::Workspace(w.id)
                    }
                    _ => return self.notice("Check the value and try again", cx),
                };
                if plan.selected.is_empty() {
                    return self.notice("Choose a task first", cx);
                }
                Edit::Change(plan.selected.clone(), change)
            }
            None => {
                let items = if plan.paste.is_empty() {
                    self.places.written.iter().cloned().collect()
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
                let mut tasks: Vec<_> = items.into_iter().map(|w| plan.capture(w, today)).collect();
                if self.places.to_agent && plan.paste.is_empty() {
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
                                List::Someday => t.plan.someday,
                                List::Anytime => !t.plan.someday && day.is_none(),
                                List::Project(id) => t.project == Some(id),
                                List::Done | List::Board | List::Trash => false,
                            }
                        })
                    })
                    .map(|id| (plan.list, id));
                Edit::Add(tasks, after)
            }
        };
        if command.is_none() {
            self.places.planner.after = None;
            self.places.planner.card = None;
            self.places.planner.quote.clear();
        }
        self.commit_plan(edit, cx);
        if self.finish_command(cx) {
            self.focus_place(window, cx);
        } else {
            self.places.planner.paste.clear();
            self.places.to_agent = false;
            self.clear_line(window, cx);
        }
    }

    pub(super) fn compose_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((line, _)) = &self.places.line else {
            return;
        };
        let state = line.read(cx);
        let raw = state.value();
        let k = &e.keystroke;
        if k.key == "backspace"
            && !k.modifiers.modified()
            && state.selected_range().is_empty()
            && let Some(r) = self
                .places
                .written
                .as_ref()
                .and_then(|w| w.marks.iter().find(|r| r.end == state.cursor()))
                .cloned()
            && let Some(word) = raw.get(r.clone())
        {
            self.places.planner.literal = Some((r.clone(), word.into()));
            self.places.written = Some(words::parse(&raw, self.today(), week_start(), Some(r)));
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
    pub(super) fn fold_task(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_editor(None, cx)
    }
    fn save_editor(&mut self, promote: Option<String>, cx: &mut Context<Self>) -> bool {
        let plan = &mut self.places.planner;
        plan.opening = None;
        let Some(mut editor) = plan.editor.take() else {
            return false;
        };
        let Some(changed) = self.read_editor(&mut editor, cx) else {
            self.places.planner.editor = Some(editor);
            return true;
        };
        if let Some(step) = promote {
            self.enqueue(Ask::Planner(editor.base, Edit::Promote(editor.task, step)));
        } else if changed || editor.dirty {
            self.enqueue(Ask::Planner(editor.base, Edit::Update(editor.task)));
        }
        cx.notify();
        true
    }

    fn read_editor(&mut self, editor: &mut Editor, cx: &mut Context<Self>) -> Option<bool> {
        let title = editor.title.read(cx).value();
        let title = title.trim();
        if title.is_empty() || title.len() > 1024 {
            self.notice("Use a short title", cx);
            return None;
        }
        if title != editor.task.title {
            editor.task.title = title.into();
            editor.dirty = true;
        }
        let raw = editor.text.read(cx).value();
        let changed = if editor.steps {
            let old = &editor.task.plan.steps;
            let steps = raw
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .enumerate()
                .map(|(i, line)| {
                    let (title, completed) = if let Some(title) = line
                        .strip_prefix("[x] ")
                        .or_else(|| line.strip_prefix("[X] "))
                    {
                        (title, true)
                    } else {
                        (line.strip_prefix("[ ] ").unwrap_or(line), false)
                    };
                    let id = old.get(i).map_or_else(
                        || ResourceId::generate().to_string(),
                        |step| step.id.clone(),
                    );
                    zephium_core::tasks::TaskStep {
                        id,
                        title: title.into(),
                        completed,
                    }
                })
                .collect::<Vec<_>>();
            if steps.len() > 100 || steps.iter().any(|s| s.title.len() > 1024) {
                self.notice("Use up to 100 short steps", cx);
                return None;
            } else if *old != steps {
                editor.task.plan.steps = steps;
                true
            } else {
                false
            }
        } else {
            if raw.len() > 16384 {
                self.notice("Use a shorter note", cx);
                return None;
            } else if raw.as_ref() != editor.task.notes {
                editor.task.notes = raw.to_string();
                true
            } else {
                false
            }
        };
        Some(changed)
    }
    pub(in crate::shell) fn open_pin(
        &mut self,
        id: ResourceId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(Some(Panel::Tasks), cx);
        self.split_tasks(cx);
        self.places.arriving = false;
        self.focus_place(w, cx);
        self.unfold(id, false, w, cx);
    }

    pub(in crate::shell) fn pin_task(
        &mut self,
        id: ResourceId,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        use zephium_ui::tokens::{size, space};
        let plan = &self.places.planner;
        if !self.tasks_beside()
            || self.place != crate::shell::Place::Canvas
            || !plan.rows().iter().any(|r| r.id == id)
            || w.mouse_position().x >= self.well().right() - Self::task_width()
        {
            return;
        }
        let at = self.drop_world(w.mouse_position(), cx);
        let width = f32::from(size::peek()) as u16;
        let height = f32::from(size::table_row() + space::s32()) as u16;
        self.commit_plan(
            Edit::Pin(
                id,
                p::Bounds {
                    x: at.x.round() as i32 - i32::from(width) / 2,
                    y: at.y.round() as i32 - i32::from(height) / 2,
                    width,
                    height,
                },
            ),
            cx,
        );
    }

    fn unfold(&mut self, id: ResourceId, steps: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.fold_task(cx);
        if self.places.planner.editor.is_some() {
            return;
        }
        let scope = self.store.scope().0;
        let plan = &mut self.places.planner;
        let base = plan
            .page
            .as_ref()
            .map_or(self.store.state.revision, |p| p.revision);
        self.places.cursor = Some(id);
        plan.opening = Some(cx.spawn_in(window, async move |weak, cx| {
            let task =
                super::load(&weak, cx, scope, |link| link.read(p::Query::TaskDetail(id))).await;
            let _ = weak.update_in(cx, |s, w, cx| {
                s.places.planner.opening = None;
                if s.store.scope().0 != scope
                    || s.places.open != Some(Panel::Tasks)
                    || s.places.cursor != Some(id)
                {
                    return;
                }
                let Ok(p::View::Task(task)) = task else {
                    return s.notice("Couldn’t open this task", cx);
                };
                s.edit_task(task, steps, base, w, cx);
            });
        }));
    }

    pub fn edit_task(
        &mut self,
        task: Box<p::Task>,
        steps: bool,
        base: p::Revision,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.places.cursor = Some(task.id);
        let text = cx.new(|cx| {
            let initial = if steps {
                task.plan
                    .steps
                    .iter()
                    .map(|step| {
                        format!(
                            "[{}] {}",
                            if step.completed { "x" } else { " " },
                            step.title
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                task.notes.clone()
            };
            let input = TextareaState::new(w, cx)
                .placeholder(if steps {
                    "One step per line. Start with [x] for done."
                } else {
                    "Add notes"
                })
                .default_value(initial);
            let mut input = input;
            if !steps {
                zephium_ui::parts::inline::links(&mut input, p::valid_url, cx);
            }
            input.focus(w, cx);
            input
        });
        let sub = cx.subscribe_in(&text, w, move |s, text, event: &InputEvent, w, cx| {
            if !s
                .places
                .planner
                .editor
                .as_ref()
                .is_some_and(|e| e.text == *text)
            {
                return;
            }
            if matches!(event, InputEvent::Change) {
                if !steps {
                    text.update(cx, |input, cx| {
                        zephium_ui::parts::inline::links(input, p::valid_url, cx)
                    });
                }
                cx.notify();
            }
            if matches!(
                event,
                InputEvent::PressEnter {
                    secondary: true,
                    ..
                }
            ) {
                s.fold_task(cx);
                s.focus_place(w, cx);
            }
        });
        self.places.planner.editor = Some(Editor {
            title: cx.new(|cx| InputState::new(w, cx).default_value(task.title.clone())),
            dirty: false,
            steps,
            task,
            base,
            text,
            _subscription: sub,
        });
        cx.notify();
    }

    pub fn plan_move(&mut self, step: isize, extend: bool, cx: &mut Context<Self>) -> bool {
        let plan = &mut self.places.planner;
        let rows = plan.rows();
        let at = rows.iter().position(|r| Some(r.id) == self.places.cursor);
        if step < 0 && at.is_none_or(|i| i == 0) {
            return false;
        }
        let next = at
            .map_or(0, |i| i.saturating_add_signed(step))
            .min(rows.len().saturating_sub(1));
        let Some(id) = rows.get(next).map(|r| r.id) else {
            return false;
        };
        if extend {
            let from = rows
                .iter()
                .position(|r| Some(r.id) == plan.anchor)
                .or(at)
                .unwrap_or(next);
            let anchor = rows[from].id;
            plan.selected = rows[from.min(next)..=from.max(next)]
                .iter()
                .map(|r| r.id)
                .collect();
            plan.anchor = Some(anchor);
        } else {
            plan.anchor = Some(id);
        }
        self.places.cursor = Some(id);
        if plan.list == List::Board {
            plan.reveal_board(id)
        } else {
            plan.scroll().scroll_to_reveal_item(next);
        }
        cx.notify();
        true
    }

    fn reorder_task(&mut self, up: bool, cx: &mut Context<Self>) {
        let plan = &self.places.planner;
        let rows = plan.rows();
        let Some(i) = rows.iter().position(|r| Some(r.id) == self.places.cursor) else {
            return;
        };
        let Some(first) = i.checked_sub(usize::from(up)) else {
            return;
        };
        let Some(next) = rows.get(first + 1) else {
            return;
        };
        // Moving the lower row before its neighbour also works for the last
        // pair on a page, without jumping over the unseen remainder.
        self.commit_plan(
            Edit::Change(
                vec![next.id],
                Change::Before(plan.list, Some(rows[first].id)),
            ),
            cx,
        );
    }
    fn plan_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .places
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
            && !matches!(plan.list, List::Board | List::Trash)
        {
            self.reorder_task(key == "up", cx);
        } else if k.modifiers.platform || k.modifiers.control || k.modifiers.alt {
            return;
        } else if plan.list == List::Board && matches!(key, "left" | "right") {
            let Some(row) = plan
                .rows()
                .iter()
                .find(|r| Some(r.id) == self.places.cursor)
            else {
                return;
            };
            let i = draw::column_for(row.state);
            let next = if key == "left" {
                i.saturating_sub(1)
            } else {
                (i + 1).min(3)
            };
            if i != next {
                self.commit_plan(
                    Edit::Change(vec![row.id], Change::MoveTo(draw::STATES[next].0)),
                    cx,
                );
            }
        } else if plan.list == List::Trash && key == "enter" {
            if let Some(id) = self.places.cursor {
                self.commit_plan(Edit::Change(vec![id], Change::Restore), cx)
            }
        } else if plan.list == List::Trash && !matches!(key, "up" | "down") {
            return;
        } else if matches!(k.key.as_str(), "up" | "down") {
            if !self.plan_move(if k.key == "up" { -1 } else { 1 }, k.modifiers.shift, cx) {
                self.focus_line(window, cx);
            }
        } else if let Some(&(key, _)) = COMMANDS
            .iter()
            .find(|(key, _)| *key == k.key.as_str() || *key == "enter" && k.key == "space")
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
            .rposition(|t| t.scope == self.store.scope().0)
        {
            self.places.ticks.remove(i);
            cx.notify();
        } else {
            self.enqueue(Ask::Planner(self.store.state.revision, Edit::Undo));
            cx.notify();
        }
    }

    pub(in crate::shell) fn tick_task(
        &mut self,
        id: ResourceId,
        done: bool,
        cx: &mut Context<Self>,
    ) {
        let (scope, revision) = self.store.scope();
        let plan = &self.places.planner;
        let ids = plan.ids(id);
        let base = plan
            .page
            .as_ref()
            .filter(|_| plan.rows().iter().any(|r| r.id == id))
            .map_or(revision, |p| p.revision);
        if self
            .places
            .planner
            .editor
            .as_ref()
            .is_some_and(|e| e.task.id == id)
            && let Some(mut editor) = self.places.planner.editor.take()
        {
            let Some(changed) = self.read_editor(&mut editor, cx) else {
                self.places.planner.editor = Some(editor);
                return;
            };
            if changed || editor.dirty {
                self.then(
                    Ask::Planner(editor.base, Edit::Update(editor.task)),
                    move |s, saved, _, cx| {
                        if let Some(saved) = saved
                            && s.store.scope().0 == scope
                        {
                            s.stage_tick(ids, done, saved.revision, cx);
                        }
                    },
                );
                return cx.notify();
            }
        }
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
            self.places.ticks.remove(i);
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
                let tick = s.places.ticks.remove(i);
                if s.store.scope().0 == scope {
                    s.enqueue(Ask::Planner(
                        base,
                        Edit::Change(
                            tick.ids,
                            if done {
                                Change::Reopen
                            } else {
                                Change::Complete
                            },
                        ),
                    ));
                }
                cx.notify();
            });
        });
        self.places.ticks.push(Tick {
            scope,
            ids,
            _delay: delay,
        });
        cx.notify();
    }

    fn run_command(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        plan.menu = false;
        if matches!(key, "raise" | "lower") {
            return self.reorder_task(key == "raise", cx);
        }
        if matches!(key, "up" | "down" | "extend") {
            self.plan_move(if key == "up" { -1 } else { 1 }, key == "extend", cx);
            return;
        }
        if key == "b" {
            return self.split_tasks(cx);
        }

        if key == "undo" {
            return self.undo_task(cx);
        }
        if key == "n" {
            plan.after = self.places.cursor.filter(|_| plan.list != List::Board);
            self.finish_command(cx);
            return self.focus_line(window, cx);
        }
        if key == "?" {
            self.begin_command(key, window, cx);
            return self.submit_plan(window, cx);
        }
        if matches!(key, "f" | "/" | "project" | "notes" | "heading") {
            return self.begin_command(key, window, cx);
        }
        let Some(id) = self
            .places
            .cursor
            .or_else(|| plan.selected.first().copied())
        else {
            return self.notice("Choose a task first", cx);
        };
        let change = match key {
            "enter" | "i" => return self.unfold(id, key == "i", window, cx),
            "g" => return self.start_focus(25, Some(id), cx),
            "e" => {
                let done = plan
                    .rows()
                    .iter()
                    .any(|r| r.id == id && r.state == p::TaskState::Done);
                return self.tick_task(id, done, cx);
            }
            "a" => {
                if let Some(row) = plan
                    .rows()
                    .iter()
                    .find(|r| r.id == id && r.run.is_none() && r.state == p::TaskState::Ready)
                {
                    let intent = super::PlaceIntent::Start(id, row.title.clone(), row.workspace);
                    self.place_intent(intent, window, cx);
                }
                return;
            }
            "t" => Change::Schedule(Some(self.today()), None),
            "1" => Change::Priority(Priority::Low),
            "2" => Change::Priority(Priority::Medium),
            "3" => Change::Priority(Priority::High),
            "4" => Change::Priority(Priority::Urgent),
            "0" => Change::Priority(Priority::None),
            "backspace" => Change::Remove,
            "x" => {
                if let Some(i) = plan.selected.iter().position(|v| *v == id) {
                    plan.selected.remove(i);
                } else {
                    plan.selected.push(id);
                }
                plan.anchor = Some(id);
                self.focus_place(window, cx);
                return cx.notify();
            }
            "s" | "d" | "p" | "l" | "m" => {
                plan.selected = plan.ids(id);
                return self.begin_command(key, window, cx);
            }
            _ => return,
        };
        self.change_tasks(id, change, cx);
    }
}

const COMMANDS: &[(&str, &str)] = &[
    ("up", "Previous task"),
    ("down", "Next task"),
    ("extend", "Extend selection"),
    ("raise", "Move up"),
    ("lower", "Move down"),
    ("enter", "Open"),
    ("i", "Edit steps"),
    ("a", "Give to agent"),
    ("e", "Done or reopen"),
    ("g", "Focus for 25 minutes"),
    ("t", "Today"),
    ("s", "Schedule"),
    ("d", "Deadline"),
    ("p", "Project"),
    ("l", "Label"),
    ("1", "Low priority"),
    ("2", "Medium priority"),
    ("3", "High priority"),
    ("4", "Urgent priority"),
    ("0", "No priority"),
    ("m", "Move"),
    ("n", "New task"),
    ("x", "Select"),
    ("/", "Find"),
    ("?", "What now"),
    ("f", "Fit to free time"),
    ("b", "Toggle split view"),
    ("undo", "Undo"),
    ("backspace", "Remove"),
];

impl Planner {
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
        let editor = self.editor.as_ref()?;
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
        let today = self.today();
        let mut plan = Planner::default();
        let parsed = plan.read(words, today);
        if parsed.title.is_empty() || parsed.title.len() > 1024 || parsed.labels.len() > 32 {
            return self.notice("Use a short title and at most 32 labels", cx);
        }
        let task = plan.capture(parsed, today);
        let scope = self.store.scope().0;
        self.then(
            Ask::Planner(self.store.state.revision, Edit::Add(vec![task], None)),
            move |s, done, _, cx| {
                if s.store.scope().0 == scope && done.is_some() {
                    s.places.planner.key = None;
                    s.confirmed("Task added", cx);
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
        self.planner.list == List::Board && !self.planner.rows().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_from_calendar_restores_the_task_draft_without_submitting_it() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
            b.update(|s, w, cx| {
                s.write_in_place("Book a train tomorrow", w, cx);
                s.run_command("/", w, cx);
                s.write_in_place("Work", w, cx);
                s.places_escape(w, cx);
                s.open_calendar(false, w, cx);
                assert!(s.places.line.is_none());
                s.show_panel(Some(Panel::Needs), cx);
                s.places_escape(w, cx);
                assert!(s.places.planner.in_calendar());
                s.places_escape(w, cx);
                assert_eq!(s.places.open, Some(Panel::Tasks));
                assert_eq!(
                    s.places.line.as_ref().unwrap().0.read(cx).value().as_ref(),
                    "Book a train tomorrow"
                );
                s.focus_line(w, cx);
                s.places_escape(w, cx);
                assert_eq!(s.places.open, Some(Panel::Tasks));
                s.places_escape(w, cx);
                assert!(s.places.open.is_none());
                s.show_panel(Some(Panel::Tasks), cx);
                assert_eq!(
                    s.places.line.as_ref().unwrap().0.read(cx).value().as_ref(),
                    "Book a train tomorrow"
                );
            })
        })
    }
}
