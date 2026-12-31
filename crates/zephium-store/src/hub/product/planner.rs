//! Task lists read only the indexed resource projection. Only unfolding a row
//! or writing an edit needs the document.
use super::*;
use std::collections::HashSet;

const LIVE: &str = "kind='task' AND trashed=0 AND task_unreadable=0";
const AREA: &str = "(task_area IS NULL OR task_area=?1)";
const MAX_BATCH: usize = 256;

pub(super) fn detail(db: &Connection, space: SpaceId, id: ResourceId) -> Result<Task> {
    found(
        db.prepare_cached(&format!(
            "SELECT 1 FROM user_resources WHERE {LIVE} AND {AREA} AND id=?2"
        ))?
        .exists(params![space.to_string(), id.to_string()])?,
    )?;
    let item = tasks::task(db, id)?;
    require(!item.run)?;
    Ok(item)
}

fn names(values: &[String], max: usize) -> bool {
    let mut seen = HashSet::new();
    values.len() <= max
        && values.iter().all(|s| {
            bounded(s, 96)
                && s == s.trim()
                && !s.chars().any(char::is_control)
                && seen.insert(s.to_lowercase())
        })
}

pub(super) fn validate(db: &Connection, space: SpaceId, t: &Task) -> Result<()> {
    require(
        names(&t.plan.labels, 32) && (!t.plan.someday || (t.due.is_none() && t.repeat.is_none())),
    )?;
    if let Some(heading) = &t.plan.heading {
        let project = t.project.ok_or(DbError::InvalidQuery)?;
        found(db.prepare_cached("SELECT 1 FROM projects p,json_each(p.headings) h WHERE p.id=?1 AND p.area=?2 AND p.deleted=0 AND h.value=?3")?.exists(params![project.to_string(),space.to_string(),heading])?)?;
    }
    Ok(())
}

pub(super) fn projects(db: &Connection, space: SpaceId) -> Result<Vec<TaskProject>> {
    db.prepare_cached("SELECT id,title,goal,headings,ink FROM projects WHERE deleted=0 AND area=?1 ORDER BY sort_key,title,id LIMIT 512")?
    .query_map([space.to_string()],|r|Ok(TaskProject{id:parse(r.get(0)?)?,title:r.get(1)?,notes:r.get(2)?,headings:decode(r.get_ref(3)?.as_str()?)?,ink:r.get(4)?}))?.collect()
}

const GONE: &str = "kind='task' AND trashed=1 AND task_unreadable=0";
/// What was given away and is not over, and what of a plan is the person's turn.
const GIVEN: &str = "SELECT a.task FROM assignments a WHERE a.state NOT IN ('done','cancelled')
 AND (a.spec->>'$.doer'!='Person' OR a.deps!='[]' AND NOT EXISTS (SELECT 1 FROM json_each(a.deps) d
 LEFT JOIN user_resources p ON p.id=d.value WHERE p.status IS NOT 'done' OR p.trashed=1))";
/// A plan that is offered and not yet taken is in no list.
const SAID: &str = "NOT EXISTS (SELECT 1 FROM watches WHERE watches.id=user_resources.id
 AND ordinal=0 AND json_type(body,'$.plan')='object')";
/// How far past today the first list looks.
const AHEAD: &str = "'+7 days'";

// The only SQL fragments below are fixed by the list enum.
fn parts(list: TaskList) -> (&'static str, &'static str, &'static str) {
    match list {
        TaskList::All => ("1", "sort_key", "id"),
        TaskList::Trash => ("1", "task_changed DESC", "id"),
        TaskList::Today => (
            "completed=0 AND day_due IS NOT NULL AND day_due<=?2",
            "today_order",
            "day_due",
        ),
        // It has no order apart from that of all that has no day.
        TaskList::Inbox => (
            "completed=0 AND day_due IS NULL AND someday=0 AND task_project IS NULL",
            "anytime_order",
            "sort_key",
        ),
        TaskList::Upcoming => (
            "completed=0 AND day_due IS NOT NULL AND day_due>?2",
            "upcoming_order",
            "day_due",
        ),
        TaskList::Anytime => (
            "completed=0 AND day_due IS NULL AND someday=0",
            "anytime_order",
            "sort_key",
        ),
        TaskList::Someday => ("completed=0 AND someday=1", "someday_order", "sort_key"),
        TaskList::Done => (
            "completed=1",
            "coalesce(task_completed_at,updated_at) DESC",
            "id",
        ),
        TaskList::Project(_) => ("task_project=?2", "project_order", "sort_key"),
    }
}

/// What a list shows, which can be more than what can be put in order in it.
fn shown(list: TaskList) -> (String, String) {
    let (membership, rank, secondary) = parts(list);
    match list {
        // Local midnight, as the day of the person is.
        TaskList::Today => (
            format!(
                "((completed=0 AND (status IN ('running','needs_you') OR day_due<=date(?2,{AHEAD})
                    OR task_run IN (SELECT id FROM runs WHERE state IN ('running','waiting','needs_you'))
                    OR someday=0 AND id IN ({GIVEN})))
                OR (completed=1 AND CAST(coalesce(task_completed_at,updated_at) AS INTEGER)
                    >=unixepoch(?2,'utc')*1000))"
            ),
            format!("completed,ifnull(day_due,?2)>?2,CASE WHEN day_due>?2 THEN day_due END,{rank},{secondary}"),
        ),
        TaskList::Upcoming => (membership.into(), format!("day_due,{rank}")),
        // What was put off stands after the rest, in an order of its own.
        TaskList::Anytime => (
            "(completed=0 AND (day_due IS NULL OR someday=1))".into(),
            format!("someday,CASE WHEN someday THEN someday_order ELSE {rank} END,{secondary}"),
        ),
        TaskList::Project(_) | TaskList::All => {
            (membership.into(), format!("completed,{rank},{secondary}"))
        }
        _ => (membership.into(), format!("{rank},{secondary}")),
    }
}

fn key(list: TaskList, today: Date) -> String {
    if let TaskList::Project(id) = list {
        id.to_string()
    } else {
        today.to_string()
    }
}

pub(super) fn list(
    db: &Connection,
    scope: Scope,
    today: Date,
    list: TaskList,
    offset: u32,
    filter: &str,
) -> Result<TaskPage> {
    require(text(filter, 256) && offset <= 100_000)?;
    let (membership, order) = shown(list);
    let live = if list == TaskList::Trash { GONE } else { LIVE };
    let mut query=db.prepare_cached(&format!("SELECT id,title,due_date,due_time,task_deadline,task_priority,task_duration,labels,heading,status,task_steps_done,task_steps,task_owner,task_run,
    (SELECT state FROM runs WHERE runs.id=user_resources.task_run),task_context->>'$.workspace',task_project,
    task_context->>'$.cards[0]',someday
    FROM user_resources WHERE {live} AND {AREA} AND {membership}
    AND {SAID}
    AND (?3='' OR instr(lower(title),lower(?3)) OR instr(lower(labels),lower(?3)))
    ORDER BY {order},id LIMIT ?4 OFFSET ?5"))?;
    let mut rows = query
        .query_map(
            params![
                scope.space.to_string(),
                key(list, today),
                filter,
                TASK_PAGE + 1,
                offset
            ],
            |r| {
                let date = |i: usize| r.get::<_, Option<String>>(i)?.map(parse).transpose();
                Ok(TaskSummary {
                    id: parse(r.get(0)?)?,
                    title: r.get(1)?,
                    due: date(2)?,
                    time: r.get(3)?,
                    deadline: date(4)?,
                    priority: parse(r.get(5)?)?,
                    duration: r.get(6)?,
                    labels: decode(r.get_ref(7)?.as_str()?)?,
                    heading: r.get(8)?,
                    state: parse(r.get(9)?)?,
                    steps: (r.get(10)?, r.get(11)?),
                    agent: r.get_ref(12)?.as_str()? == "agent",
                    run: r
                        .get::<_, Option<String>>(13)?
                        .map(parse)
                        .transpose()?
                        .zip(r.get::<_, Option<String>>(14)?.map(parse).transpose()?),
                    workspace: r.get::<_, Option<String>>(15)?.map(parse).transpose()?,
                    project: r.get::<_, Option<String>>(16)?.map(parse).transpose()?,
                    page: r.get::<_, Option<String>>(17)?.map(parse).transpose()?,
                    someday: r.get(18)?,
                })
            },
        )?
        .collect::<Result<Vec<_>>>()?;
    let more = rows.len() > TASK_PAGE;
    rows.truncate(TASK_PAGE);
    Ok(TaskPage {
        rows,
        more,
        revision: revision(db, scope.profile)?,
    })
}

/// How many weeks of the days ahead are counted one by one.
const DAYS: usize = 6 * 7;

pub(super) fn counts(db: &Connection, space: SpaceId, today: Date) -> Result<TaskCounts> {
    let open = format!("FROM user_resources WHERE {LIVE} AND {AREA} AND {SAID} AND completed=0");
    let (space, today) = (space.to_string(), today.to_string());
    let mut counts = db
        .prepare_cached(&format!(
            "SELECT coalesce(sum(day_due IS NULL AND someday=0 AND task_project IS NULL),0),
            coalesce(sum(day_due<=?2),0),coalesce(sum(day_due>?2),0),coalesce(sum(someday),0) {open}"
        ))?
        .query_row(params![space, today], |r| {
            Ok(TaskCounts {
                inbox: r.get(0)?,
                today: r.get(1)?,
                upcoming: r.get(2)?,
                someday: r.get(3)?,
                ..Default::default()
            })
        })?;
    counts.projects = db
        .prepare_cached(&format!(
            "SELECT task_project,count(*) {open} AND task_project IS NOT NULL GROUP BY 1 LIMIT 512"
        ))?
        .query_map([&space], |r| Ok((parse(r.get(0)?)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    counts.days = db
        .prepare_cached(&format!(
            "SELECT day_due,count(*) {open} AND day_due>=?2 GROUP BY 1 ORDER BY 1 LIMIT {DAYS}"
        ))?
        .query_map([&space, &today], |r| Ok((parse(r.get(0)?)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    Ok(counts)
}

pub(super) fn pin(db: &Connection, space: SpaceId, id: ResourceId) -> Result<Option<TaskPin>> {
    db.prepare_cached(&format!(
        "SELECT title,status,day_due,task_project,
        (SELECT title FROM projects WHERE id=task_project AND area=?1 AND deleted=0)
        FROM user_resources WHERE {LIVE} AND {AREA} AND id=?2"
    ))?
    .query_row(params![space.to_string(), id.to_string()], |r| {
        Ok(TaskPin {
            title: r.get(0)?,
            state: parse(r.get(1)?)?,
            date: r.get::<_, Option<String>>(2)?.map(parse).transpose()?,
            project: r
                .get::<_, Option<String>>(3)?
                .map(parse)
                .transpose()?
                .zip(r.get(4)?),
        })
    })
    .optional()
}

pub(super) fn suggest(
    db: &Connection,
    space: SpaceId,
    today: Date,
    minutes: Option<u32>,
) -> Result<Option<TaskSuggestion>> {
    require(minutes.is_none_or(|m| (1..=1440).contains(&m)))?;
    db.prepare_cached(&format!(
        "SELECT title,task_duration,task_deadline FROM user_resources
        WHERE {LIVE} AND {AREA} AND completed=0 AND day_due<=?2 AND (?3 IS NULL OR task_duration<=?3)
        AND status IN ('ready','inbox') AND task_owner IN ('you','both')
        ORDER BY task_deadline IS NULL,task_deadline,task_duration IS NULL,task_duration,today_order,id LIMIT 1"
    ))?
    .query_row(
        params![space.to_string(), today.to_string(), minutes],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, Option<String>>(2)?.map(parse).transpose()?,
            ))
        },
    )
    .optional()
}

pub(super) fn conflicts(
    db: &Connection,
    scope: Scope,
    base: Revision,
    edit: &PlannerEdit,
) -> Result<bool> {
    let stale = |id| edits::conflicts(db, scope, base, &Intent::Complete(id));
    match edit {
        PlannerEdit::Change(ids, _) => {
            limit(ids.len() <= MAX_BATCH)?;
            for id in ids {
                if stale(*id)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        PlannerEdit::LinkRun(id, _) | PlannerEdit::Pin(id, _) => stale(*id),
        PlannerEdit::Update(t) | PlannerEdit::Promote(t, _) => stale(t.id),
        PlannerEdit::Project(p) => stale(p.id),
        PlannerEdit::RemoveProject(id) => stale(*id),
        PlannerEdit::Add(_, Some((_, id))) => stale(*id),
        PlannerEdit::Calendar(_) | PlannerEdit::Add(_, None) => Ok(false),
        PlannerEdit::Assign(id, _) | PlannerEdit::FromRun(id) => stale(*id),
        PlannerEdit::Approve(..) | PlannerEdit::Accept(_) => Ok(false),
        PlannerEdit::Limit(_) | PlannerEdit::Undo => Ok(true),
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Previous {
    Plan(Vec<ResourceId>),
    Tasks(Vec<Task>),
    Order(TaskList, Vec<(ResourceId, i64)>),
    Added(Vec<ResourceId>),
    Promoted(Box<Task>, ResourceId),
    Trashed(Vec<ResourceId>),
    Restored(Vec<ResourceId>),
    Project(ResourceId, Vec<Task>),
}

impl Edit<'_> {
    pub(super) fn plan(&mut self, edit: PlannerEdit) -> Result<()> {
        let db = self.db;
        let space = self.scope.space;
        let area = space.to_string();
        let previous = match edit {
            PlannerEdit::Approve(..) => return Err(DbError::InvalidQuery),
            PlannerEdit::Limit(n) => {
                require((1..=16).contains(&n))?;
                db.execute("UPDATE work_limit SET slots=?1", [n])?;
                self.changes.push(Change::Space(space));
                return Ok(());
            }
            PlannerEdit::Assign(id, spec) => {
                self.assign(detail(db, space, id)?, spec, None, 0)?;
                return Ok(());
            }
            PlannerEdit::Accept(steps) => {
                require(valid_plan(&steps))?;
                let mut ids = vec![];
                for step in steps {
                    let mut task = self.new_task(step.title)?;
                    task.due = step.due;
                    let deps = step
                        .after
                        .into_iter()
                        .map(|n| ids[usize::from(n)])
                        .collect();
                    let id = task.id;
                    self.assign(task, step.assignment, Some(deps), ids.len())?;
                    ids.push(id);
                }
                Previous::Plan(ids)
            }
            PlannerEdit::FromRun(run) => {
                let t = self.new_task(tasks::scoped(db, space, run)?.title)?;
                self.link(t, run)?;
                return Ok(());
            }
            PlannerEdit::LinkRun(id, run) => return self.link(detail(db, space, id)?, run),
            PlannerEdit::Project(p) => {
                require(
                    bounded(&p.title, 1024)
                        && p.title.trim() == p.title
                        && text(&p.notes, 1024)
                        && !p.notes.contains(['\n', '\r'])
                        && names(&p.headings, 64),
                )?;
                let id = p.id.to_string();
                let headings = json(&p.headings)?;
                require(!db.prepare_cached("SELECT 1 FROM user_resources WHERE task_project=?1 AND heading IS NOT NULL AND heading NOT IN (SELECT value FROM json_each(?2))")?.exists(params![id,headings])?)?;
                let updated=db.execute("UPDATE projects SET title=?3,goal=?4,headings=?5,updated_ms=?6,ink=?7,revision=revision+1 WHERE id=?1 AND area=?2 AND deleted=0",params![id,area,p.title,p.notes,headings,self.now,p.ink])?;
                if updated == 0 {
                    limit(
                        db.query_row("SELECT count(*) FROM projects WHERE deleted=0", [], |r| {
                            r.get::<_, usize>(0)
                        })? < zephium_core::projects::MAX_PROJECTS,
                    )?;
                    limit(
                        db.query_row(
                            "SELECT count(*) FROM projects WHERE area=?1 AND deleted=0",
                            [&area],
                            |r| r.get::<_, usize>(0),
                        )? < zephium_core::projects::MAX_AREA_PROJECTS,
                    )?;
                    db.execute("INSERT INTO projects(id,area,title,goal,headings,created_ms,updated_ms,ink,revision,deleted) VALUES(?1,?2,?3,?4,?5,?6,?6,?7,1,0)",params![id,area,p.title,p.notes,headings,self.now,p.ink])?;
                }
                self.changes.push(Change::Task(p.id));
                return Ok(());
            }
            PlannerEdit::RemoveProject(id) => {
                let ids = db
                    .prepare_cached(&format!(
                        "SELECT id FROM user_resources WHERE {LIVE} AND {AREA} AND task_project=?2"
                    ))?
                    .query_map(params![area, id.to_string()], |r| {
                        parse::<ResourceId>(r.get(0)?)
                    })?
                    .collect::<Result<Vec<_>>>()?;
                let mut old = Vec::new();
                for task in ids {
                    let mut t = detail(db, space, task)?;
                    old.push(t.clone());
                    t.project = None;
                    t.plan.heading = None;
                    self.save_task(t)?;
                }
                self.keep_project(id, false)?;
                Previous::Project(id, old)
            }
            PlannerEdit::Add(tasks, after) => {
                require(!tasks.is_empty())?;
                limit(tasks.len() <= MAX_BATCH)?;
                let mut ids = Vec::new();
                for t in tasks {
                    require(
                        t.state == TaskState::Ready
                            && matches!(t.context.owner, Owner::Person | Owner::Agent)
                            && t.context.watch.is_none()
                            && !contains(db, "SELECT 1 FROM user_resources WHERE id=?1", t.id)?,
                    )?;
                    ids.push(t.id);
                    self.save_task(t)?;
                }
                if let Some((list, id)) = after {
                    self.order(&ids, list, Some(id), true)?;
                }
                Previous::Added(ids)
            }
            PlannerEdit::Calendar(bounds) => {
                require(bounds.valid())?;
                return self.open(
                    Open::Batch(vec![(
                        Open::Reference {
                            kind: CardKind::Calendar,
                            title: "Calendar".into(),
                        },
                        Some(bounds),
                    )]),
                    Origin::Field,
                );
            }
            PlannerEdit::Pin(id, bounds) => {
                let t = detail(db, space, id)?;
                require(bounds.valid())?;
                return self.open(
                    Open::Batch(vec![(
                        Open::Reference {
                            kind: CardKind::Task(id),
                            title: t.title,
                        },
                        Some(bounds),
                    )]),
                    Origin::Field,
                );
            }
            PlannerEdit::Promote(mut parent, step) => {
                let old = detail(db, space, parent.id)?;
                require(
                    old.context == parent.context
                        && old.state == parent.state
                        && !old.state.closed(),
                )?;
                let index = parent
                    .plan
                    .steps
                    .iter()
                    .position(|s| s.id == step && !s.completed)
                    .ok_or(DbError::InvalidQuery)?;
                let item = parent.plan.steps.remove(index);
                let id = ResourceId::generate();
                let child = Task {
                    id,
                    title: item.title,
                    notes: String::new(),
                    due: parent.due,
                    due_time: None,
                    deadline: None,
                    repeat: None,
                    project: parent.project,
                    plan: Box::new(TaskPlan {
                        heading: parent.plan.heading.clone(),
                        someday: parent.plan.someday,
                        ..Default::default()
                    }),
                    context: TaskContext {
                        owner: Owner::Person,
                        workspace: parent.context.workspace,
                        cards: vec![],
                        source: None,
                        watch: None,
                    },
                    state: TaskState::Ready,
                    run: false,
                    review: false,
                };
                self.save_task(*parent)?;
                self.save_task(child)?;
                Previous::Promoted(Box::new(old), id)
            }
            PlannerEdit::Update(t) => {
                let old = detail(db, space, t.id)?;
                require(old.context == t.context && old.state == t.state)?;
                self.save_task(*t)?;
                Previous::Tasks(vec![old])
            }
            PlannerEdit::Change(ids, change) => {
                require(!ids.is_empty() && ids.iter().collect::<HashSet<_>>().len() == ids.len())?;
                limit(ids.len() <= MAX_BATCH)?;
                if let TaskChange::Before(list, before) = change {
                    self.order(&ids, list, before, false)?
                } else if matches!(change, TaskChange::Remove | TaskChange::Restore) {
                    let gone = matches!(change, TaskChange::Remove);
                    for id in &ids {
                        self.trash(*id, gone)?;
                    }
                    if gone {
                        Previous::Trashed(ids)
                    } else {
                        Previous::Restored(ids)
                    }
                } else {
                    let mut old = Vec::new();
                    let mut bytes = 0;
                    if let TaskChange::Plan(_, times) = &change {
                        require(times.len() == ids.len())?;
                    }
                    for (at, id) in ids.into_iter().enumerate() {
                        let t = detail(db, space, id)?;
                        bytes += json(&t)?.len();
                        limit(bytes <= 4 * 1024 * 1024)?;
                        let mut next = t.clone();
                        old.push(t);
                        match &change {
                            TaskChange::Complete => {
                                require(!next.state.closed())?;
                                next.complete(self.today)
                            }
                            TaskChange::Reopen => {
                                require(next.state.closed())?;
                                // What was made for it is there to be looked at.
                                next.state = match self.made_for(id)? {
                                    true => TaskState::NeedsYou,
                                    false => TaskState::Ready,
                                }
                            }
                            TaskChange::MoveTo(state) => {
                                require(
                                    match state {
                                        TaskState::Ready
                                        | TaskState::Done
                                        | TaskState::Cancelled => true,
                                        TaskState::Running | TaskState::Waiting => {
                                            next.context.owner == Owner::Person
                                                && next.state != TaskState::NeedsYou
                                        }
                                        TaskState::Inbox | TaskState::NeedsYou => false,
                                    } && !self.works(id)?,
                                )?;
                                if *state == TaskState::Done && !next.state.closed() {
                                    next.complete(self.today)
                                } else {
                                    next.state = *state
                                }
                            }
                            TaskChange::Schedule(date, time) => {
                                next.due = *date;
                                next.due_time = time.clone();
                                next.plan.someday = false;
                                if date.is_none() {
                                    next.repeat = None;
                                }
                            }
                            TaskChange::Day(date) => {
                                next.due = *date;
                                next.plan.someday = false;
                                if date.is_none() {
                                    next.due_time = None;
                                    next.repeat = None;
                                }
                            }
                            TaskChange::Time(time) => {
                                next.due_time = time.clone();
                                if time.is_some() {
                                    next.due = next.due.or(Some(self.today));
                                    next.plan.someday = false;
                                }
                            }
                            TaskChange::Repeat(repeat) => {
                                next.repeat = *repeat;
                                if repeat.is_some() {
                                    next.due = next.due.or(Some(self.today));
                                    next.plan.someday = false;
                                }
                            }
                            TaskChange::Duration(minutes) => {
                                require(minutes.is_none_or(|m| {
                                    !next.state.closed() && (1..=1440).contains(&m)
                                }))?;
                                next.plan.duration = *minutes;
                            }
                            TaskChange::Span(day, time, minutes) => {
                                require(!next.state.closed() && (1..=1440).contains(minutes))?;
                                next.due = Some(*day);
                                next.due_time = Some(time.clone());
                                next.plan.duration = Some(*minutes);
                                next.plan.someday = false;
                            }
                            TaskChange::Plan(day, times) => {
                                let (time, minutes) = &times[at];
                                require(!next.state.closed() && (1..=1440).contains(minutes))?;
                                next.due = Some(*day);
                                next.due_time = Some(time.clone());
                                next.plan.duration = Some(*minutes);
                                next.plan.someday = false;
                            }
                            TaskChange::Deadline(date) => {
                                next.deadline = *date;
                            }
                            TaskChange::Remind(before) => {
                                use zephium_core::tasks::Reminder::BeforeDue;
                                require(next.due_time.is_some() || before.is_none())?;
                                next.plan
                                    .reminders
                                    .retain(|r| !matches!(r, BeforeDue { .. }));
                                let minutes = before.map(|minutes| BeforeDue { minutes });
                                next.plan.reminders.extend(minutes);
                            }
                            TaskChange::Someday => {
                                next.plan.someday = true;
                                next.due = None;
                                next.due_time = None;
                                next.repeat = None;
                            }
                            TaskChange::Priority(p) => next.plan.priority = *p,
                            TaskChange::Label(l, on) => {
                                next.plan.labels.retain(|label| label != l);
                                if *on {
                                    next.plan.labels.push(l.clone())
                                }
                            }
                            TaskChange::Project(p, h) => {
                                next.project = *p;
                                next.plan.heading = h.clone();
                            }
                            TaskChange::Workspace(w) => {
                                require(next.context.cards.is_empty())?;
                                next.context.workspace = Some(*w);
                            }
                            TaskChange::Before(..) | TaskChange::Remove | TaskChange::Restore => {
                                return Err(DbError::InvalidQuery)
                            }
                        }
                        if next.due_time.is_none() {
                            next.plan
                                .reminders
                                .retain(|r| matches!(r, zephium_core::tasks::Reminder::At { .. }));
                        }
                        self.save_task(next)?;
                    }
                    Previous::Tasks(old)
                }
            }
            PlannerEdit::Undo => {
                let (changed, body): (i64, String) = db.query_row(
                    "SELECT changed,body FROM task_undo WHERE space=?1",
                    [&area],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                let unchanged = |id: ResourceId| {
                    found(db.prepare_cached(&format!("SELECT 1 FROM user_resources WHERE {LIVE} AND {AREA} AND id=?2 AND task_changed=?3"))?.exists(params![area,id.to_string(),changed])?)
                };
                match decode(&body)? {
                    Previous::Plan(ids) => {
                        for id in ids {
                            detail(db, space, id)?;
                            found(
                                db.prepare_cached(
                                    "SELECT 1 FROM assignments WHERE task=?1 AND batch=?2",
                                )?
                                .exists(params![id.to_string(), changed])?,
                            )?;
                            self.detach(id)?;
                            self.trash(id, true)?;
                        }
                    }
                    Previous::Tasks(tasks) => {
                        for t in tasks {
                            unchanged(t.id)?;
                            self.save_task(t)?;
                        }
                    }
                    Previous::Promoted(parent, id) => {
                        unchanged(parent.id)?;
                        unchanged(id)?;
                        self.trash(id, true)?;
                        self.save_task(*parent)?;
                    }
                    Previous::Added(ids) => {
                        for id in ids {
                            unchanged(id)?;
                            self.trash(id, true)?;
                        }
                    }
                    Previous::Trashed(ids) => {
                        for id in ids {
                            self.trash(id, false)?;
                        }
                    }
                    Previous::Restored(ids) => {
                        for id in ids {
                            unchanged(id)?;
                            self.trash(id, true)?;
                        }
                    }
                    Previous::Project(id, tasks) => {
                        self.keep_project(id, true)?;
                        for t in tasks {
                            unchanged(t.id)?;
                            self.save_task(t)?;
                        }
                    }
                    Previous::Order(list, values) => {
                        let (_, rank, _) = parts(list);
                        let mut set = db.prepare_cached(&format!(
                            "UPDATE user_resources SET {rank}=?1,task_changed=?2 WHERE id=?3"
                        ))?;
                        for (id, pos) in values {
                            unchanged(id)?;
                            set.execute(params![pos, self.next, id.to_string()])?;
                            self.changes.push(Change::Task(id));
                        }
                    }
                }
                db.execute("DELETE FROM task_undo WHERE space=?1", [area])?;
                return Ok(());
            }
        };
        let body = json(&previous)?;
        limit(body.len() <= 4 * 1024 * 1024)?;
        db.execute(
            "INSERT OR REPLACE INTO task_undo VALUES(?1,?2,?3)",
            params![area, self.next, body],
        )?;
        Ok(())
    }

    /// An agent is at it now.
    fn works(&self, id: ResourceId) -> Result<bool> {
        self.db
            .prepare_cached(
                "SELECT 1 FROM user_resources u JOIN runs r ON r.id=u.task_run
                 WHERE u.id=?1 AND r.state NOT IN ('done','cancelled')",
            )?
            .exists([id.to_string()])
    }

    /// A task in the trash keeps its state, and comes back in it.
    fn trash(&mut self, id: ResourceId, gone: bool) -> Result<()> {
        require(!self.works(id)?)?;
        let changed = self.db.execute(
            &format!(
                "UPDATE user_resources SET trashed=?3,task_changed=?4,revision=revision+1,updated_at=?5
                 WHERE {} AND {AREA} AND id=?2",
                if gone { LIVE } else { GONE }
            ),
            params![self.scope.space.to_string(), id.to_string(), gone, self.next, self.now],
        )?;
        found(changed == 1)?;
        self.changes.push(Change::Task(id));
        Ok(())
    }

    fn keep_project(&mut self, id: ResourceId, keep: bool) -> Result<()> {
        let changed = self.db.execute(
            "UPDATE projects SET deleted=?3,updated_ms=?4,revision=revision+1
             WHERE id=?1 AND area=?2 AND deleted<>?3",
            params![
                id.to_string(),
                self.scope.space.to_string(),
                !keep,
                self.now
            ],
        )?;
        found(changed == 1)?;
        self.changes.push(Change::Task(id));
        Ok(())
    }

    fn order(
        &mut self,
        ids: &[ResourceId],
        list: TaskList,
        before: Option<ResourceId>,
        after: bool,
    ) -> Result<Previous> {
        require(!matches!(
            list,
            TaskList::All | TaskList::Done | TaskList::Trash
        ))?;
        let (membership, rank, secondary) = parts(list);
        let mut query=self.db.prepare_cached(&format!("SELECT id,{rank} FROM user_resources WHERE {LIVE} AND {AREA} AND {membership} AND ?2 IS NOT NULL ORDER BY {rank},{secondary},id LIMIT 100001"))?;
        let rows = query
            .query_map(
                params![self.scope.space.to_string(), key(list, self.today)],
                |r| Ok((parse::<ResourceId>(r.get(0)?)?, r.get::<_, i64>(1)?)),
            )?
            .collect::<Result<Vec<_>>>()?;
        limit(rows.len() <= 100000)?;
        let selected: HashSet<_> = ids.iter().copied().collect();
        let (moving, mut rest): (Vec<_>, Vec<_>) =
            rows.into_iter().partition(|(id, _)| selected.contains(id));
        found(moving.len() == ids.len())?;
        let at = match before {
            None => rest.len(),
            Some(to) => rest
                .iter()
                .position(|(id, _)| *id == to)
                .ok_or(DbError::QueryReturnedNoRows)?,
        };
        let at = at + usize::from(after);
        // Most inserts fit between adjacent ranks. On a tie (including
        // imported lists at rank zero) spread only the prefix up to the drop.
        let end = at + moving.len();
        let lower = at.checked_sub(1).map(|i| rest[i].1).unwrap_or(i64::MIN / 2);
        let upper = rest.get(at).map_or(i64::MAX / 2, |r| r.1);
        let gap = upper.saturating_sub(lower) / (moving.len() as i64 + 1);
        let (start, stride) = if gap > 0 {
            (at, gap.min(1 << 32))
        } else {
            (0, 1 << 32)
        };
        let base = upper
            .checked_sub(stride * (end - start) as i64)
            .ok_or(DbError::InvalidQuery)?;
        rest.truncate(at);
        rest.extend(moving);
        let mut set = self.db.prepare_cached(&format!(
            "UPDATE user_resources SET {rank}=?1,task_changed=?2 WHERE id=?3"
        ))?;
        let mut old = vec![];
        for (i, (id, pos)) in rest.into_iter().skip(start).enumerate() {
            let new = base + stride * i as i64;
            if pos != new {
                set.execute(params![new, self.next, id.to_string()])?;
                old.push((id, pos));
                self.changes.push(Change::Task(id));
            }
        }
        Ok(Previous::Order(list, old))
    }
}

// Windows share a profile writer. Claim missed reminders in the same transaction
// as the count, so a second window or a wake after a clock change stays quiet.
impl ProductEdit<'_> {
    pub fn take_reminders(
        &self,
        day: Date,
        minute: u16,
        heard: Option<ResourceId>,
    ) -> std::result::Result<Reminders, Error> {
        if minute >= 1440 {
            return Err(Error::Invalid);
        }
        reminders(self.tx, day, minute, heard).map_err(error)
    }
}

// Seen is 0 before its hour was said, 1 after, and 2 once the person dealt
// with it.
pub(super) fn reminders(
    db: &Connection,
    day: Date,
    minute: u16,
    heard: Option<ResourceId>,
) -> Result<Reminders> {
    let now = format!("{day} {:02}:{:02}", minute / 60, minute % 60);
    if let Some(task) = heard {
        db.prepare_cached("UPDATE task_alerts SET seen=2 WHERE task=?1 AND at<=?2")?
            .execute([&task.to_string(), &now])?;
    }
    let say = say(db, &now)?;
    let since = day.add_days(-1).unwrap_or(day).to_string();
    let due = db
        .prepare_cached(
            "SELECT u.id,u.title,u.task_area,max(a.at),NOT u.task_has_reminders
            AND u.body->>'$.content.repeat' IS NULL
        FROM task_alerts a JOIN user_resources u ON u.id=a.task
        WHERE a.seen=1 AND a.at<=?1 AND a.at>=?2
        AND u.trashed=0 AND u.completed=0 AND u.task_unreadable=0
        AND (u.task_area IS NULL OR EXISTS (SELECT 1 FROM spaces s WHERE s.id=u.task_area AND s.removed=0))
        GROUP BY u.id ORDER BY max(a.at) DESC,u.id LIMIT 50",
        )?
        .query_map([&now, &since], |r| {
            let at: String = r.get(3)?;
            let (date, time) = at.split_once(' ').ok_or(DbError::InvalidQuery)?;
            Ok(Due {
                task: parse(r.get(0)?)?,
                title: r.get(1)?,
                space: r.get::<_, Option<String>>(2)?.map(parse).transpose()?,
                date: parse(date.to_owned())?,
                time: time.to_owned(),
                moves: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    let next = db
        .prepare_cached(
            "SELECT at FROM task_alerts INDEXED BY planner_alerts WHERE seen=0 AND at>?1
        ORDER BY at LIMIT 1",
        )?
        .query_row([&now], |r| r.get::<_, String>(0))
        .optional()?
        .and_then(|at| {
            let (day, time) = at.split_once(' ')?;
            let (hour, minute) = time.split_once(':')?;
            Some((
                day.parse().ok()?,
                hour.parse::<u16>().ok()? * 60 + minute.parse::<u16>().ok()?,
            ))
        });
    Ok(Reminders { say, due, next })
}

fn say(db: &Connection, now: &str) -> Result<Option<String>> {
    let (n,title)=db.query_row("SELECT count(DISTINCT a.task),min(u.title) FROM task_alerts a INDEXED BY planner_alerts
    JOIN user_resources u ON u.id=a.task WHERE a.seen=0 AND a.at<=?1 AND u.trashed=0 AND u.completed=0 AND u.task_unreadable=0
    AND (u.task_area IS NULL OR EXISTS (SELECT 1 FROM spaces s WHERE s.id=u.task_area AND s.removed=0))",
    [now],|r|Ok((r.get::<_,usize>(0)?,r.get::<_,Option<String>>(1)?)))?;
    if n == 0 {
        return Ok(None);
    }
    db.execute(
        "UPDATE task_alerts SET seen=1 WHERE seen=0 AND at<=?1",
        [now],
    )?;
    Ok(if n == 1 {
        title
    } else {
        Some(format!("{n} tasks are due"))
    })
}

pub(super) fn calendar(db: &Connection, scope: Scope, from: Date) -> Result<Agenda> {
    let until = from.add_days(7).ok_or(DbError::InvalidQuery)?;
    let area = scope.space.to_string();
    let mut tasks = db
        .prepare_cached(&format!(
            "SELECT id,title,coalesce(due_date,task_deadline),due_time,task_duration,completed,task_project
        FROM user_resources WHERE {LIVE} AND {AREA} AND someday=0
        AND (completed=0 OR (due_time IS NOT NULL AND status='done'))
        AND (coalesce(due_date,task_deadline) BETWEEN ?2 AND ?3 OR day_due IS NULL
            OR (completed=0 AND coalesce(due_date,task_deadline)<?2))
        AND NOT EXISTS (SELECT 1 FROM watches WHERE watches.id=user_resources.id
                    AND ordinal=0 AND json_type(body,'$.plan')='object')
        ORDER BY CASE WHEN day_due IS NULL THEN 1
            WHEN coalesce(due_date,task_deadline)<?2 THEN 2 ELSE 0 END,
            due_date,due_time,id LIMIT 257"
        ))?
        .query_map(
            params![
                area,
                from.to_string(),
                from.add_days(6).ok_or(DbError::InvalidQuery)?.to_string()
            ],
            |r| {
                Ok(Planned {
                    id: parse(r.get(0)?)?,
                    title: r.get(1)?,
                    date: r.get::<_, Option<String>>(2)?.map(parse).transpose()?,
                    time: r.get(3)?,
                    minutes: r.get(4)?,
                    done: r.get(5)?,
                    project: r.get::<_, Option<String>>(6)?.map(parse).transpose()?,
                })
            },
        )?
        .collect::<Result<Vec<_>>>()?;
    let midnight = |d: Date| i64::from(d.epoch_days()) * 86_400_000;
    let mut events = db
        .prepare_cached(
            "SELECT started_ms,focused_ms,coalesce(
            (SELECT title FROM user_resources WHERE id=f.task),
            (SELECT name FROM live_workspaces WHERE id=f.workspace),'')
        FROM focus_sessions f
        WHERE started_ms>=?1 AND started_ms<?2 AND (workspace IS NULL OR EXISTS
        (SELECT 1 FROM live_workspaces WHERE id=f.workspace AND space_id=?3))
        ORDER BY started_ms LIMIT 257",
        )?
        .query_map(params![midnight(from), midnight(until), area], |r| {
            let mins = (r.get::<_, i64>(0)? - midnight(from)) / 60_000;
            Ok(Event {
                date: from
                    .add_days((mins / 1440) as i32)
                    .ok_or(DbError::InvalidQuery)?,
                minute: (mins % 1440) as u16,
                title: r.get(2)?,
                minutes: Some(r.get::<_, u32>(1)?.div_ceil(60_000)),
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    let more = events.len() > 256 || tasks.len() > 256;
    tasks.truncate(256);
    events.truncate(256);
    Ok(Agenda {
        tasks,
        events,
        more,
        revision: revision(db, scope.profile)?,
    })
}
