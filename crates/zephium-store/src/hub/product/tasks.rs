use super::super::resources;
use super::*;
use zephium_core::{
    resources::{ResourceContent, ResourceDraft},
    tasks::TaskOwner,
};

pub(super) fn list(
    db: &Connection,
    space: SpaceId,
    after: Option<ResourceId>,
) -> Result<Vec<Task>> {
    db.prepare_cached("SELECT id FROM task_index WHERE id>?1 AND id NOT IN (SELECT r.id FROM runs r JOIN workflows w ON r.workflow=w.id WHERE w.space IS NOT ?2) ORDER BY id LIMIT 100")?
        .query_map([after.map(|id| id.to_string()).unwrap_or_default(),space.to_string()], |r| {
            parse(r.get(0)?)
        })?
        .map(|id| task(db, id?))
        .collect()
}

pub(super) fn scoped(db: &Connection, space: SpaceId, id: ResourceId) -> Result<Task> {
    let t = task(db, id)?;
    if let Owner::Workflow(owner) = t.context.owner {
        found(
            db.prepare_cached("SELECT 1 FROM workflows WHERE id=?1 AND space=?2")?
                .exists(params![owner.to_string(), space.to_string()])?,
        )?;
    }
    Ok(t)
}

pub(super) fn task(db: &Connection, id: ResourceId) -> Result<Task> {
    let key = id.to_string();
    let (title, state, context, run, review): (String, TaskState, Option<TaskContext>, bool, bool) =
        db.query_row(
            "SELECT title,state,context,run,review FROM task_index WHERE id=?1",
            [&key],
            |r| {
                Ok((
                    r.get(0)?,
                    parse(r.get(1)?)?,
                    r.get::<_, Option<String>>(2)?
                        .as_deref()
                        .map(decode)
                        .transpose()?,
                    r.get(3)?,
                    r.get(4)?,
                ))
            },
        )?;
    let draft = if run {
        None
    } else {
        Some(
            resources::get(db, &key)?
                .ok_or(DbError::QueryReturnedNoRows)?
                .draft,
        )
    };
    let mut task = make_task(id, title, state, context, review, draft)?;
    if !run {
        db.query_row(
            "SELECT labels,heading,someday FROM user_resources WHERE id=?1",
            [key],
            |r| {
                task.plan.labels = decode(r.get_ref(0)?.as_str()?)?;
                task.plan.heading = r.get(1)?;
                task.plan.someday = r.get(2)?;
                Ok(())
            },
        )?;
    }
    Ok(task)
}

fn make_task(
    id: ResourceId,
    title: String,
    state: TaskState,
    context: Option<TaskContext>,
    review: bool,
    draft: Option<ResourceDraft>,
) -> Result<Task> {
    let mut t = Task {
        plan: Default::default(),
        id,
        title,
        state,
        run: draft.is_none(),
        review,
        notes: String::new(),
        due: None,
        due_time: None,
        deadline: None,
        repeat: None,
        project: None,
        context: context.unwrap_or(TaskContext {
            owner: Owner::Person,
            workspace: None,
            cards: vec![],
            source: None,
            watch: None,
        }),
    };
    if let Some(draft) = draft {
        let ResourceContent::Task {
            description,
            due_date,
            due_time,
            details,
            reminders,
            repeat,
            project,
            owner,
            context,
            ..
        } = draft.content
        else {
            return Err(DbError::InvalidQuery);
        };
        t.plan.steps = details.steps;
        t.plan.duration = details.duration;
        t.plan.priority = details.priority;
        t.plan.reminders = reminders;
        t.notes = description;
        t.due = due_date.map(parse).transpose()?;
        t.due_time = due_time;
        t.deadline = details.deadline.map(parse).transpose()?;
        t.repeat = repeat;
        t.project = project;
        if t.context.owner == Owner::Person && owner != TaskOwner::You {
            t.context.owner = Owner::Agent;
        }
        if t.context.source.is_none() {
            t.context.source = context.map(|c| PagePlace {
                url: c.url,
                selector: ":root".into(),
                quote: String::new(),
            });
        }
    }
    Ok(t)
}

pub(super) fn attention(db: &Connection, space: SpaceId, today: Date) -> Result<Vec<Attention>> {
    db.prepare_cached("SELECT id,CASE WHEN state='needs_you' THEN 0 WHEN review THEN 1 ELSE 2 END AS reason,day_due
        FROM task_index WHERE (state='needs_you' OR review OR (state NOT IN ('done','cancelled') AND day_due<=?1)) AND id NOT IN (SELECT r.id FROM runs r JOIN workflows w ON r.workflow=w.id WHERE w.space IS NOT ?2)
          AND id NOT IN (SELECT id FROM runs WHERE state='needs_you' AND context ->> '$.aside' IS NOT NULL)
        UNION ALL SELECT id,3,NULL FROM inbox_items i WHERE i.state='open' AND i.kind IN ('needs_you','result')
          AND NOT EXISTS(SELECT 1 FROM task_index t WHERE t.id=i.task AND (t.state='needs_you' OR t.review))
        ORDER BY 2,3,1")?.query_map([today.to_string(),space.to_string()],|r|{
            let id=parse(r.get(0)?)?;
            Ok(match r.get::<_,i64>(1)?{0=>Attention::Decision(id),1=>Attention::Review(id),2=>Attention::Due(id),_=>Attention::Inbox(id)})
        })?.collect()
}

impl Edit<'_> {
    pub(super) fn rehome(&mut self, id: ResourceId, w: WorkspaceId) -> Result<()> {
        self.db.execute(
            "UPDATE assignments SET workspace=?2 WHERE task=?1",
            params![id.to_string(), w.to_string()],
        )?;
        let args = params![id.to_string(), w.to_string(), self.next];
        let changed = self.db.execute(
            "UPDATE runs SET changed=?3,context=json_set(context,'$.workspace',?2) WHERE id=?1",
            args,
        )?;
        if changed == 0 {
            self.db.execute(
                "UPDATE user_resources SET task_changed=?3,task_context=json_set(task_context,'$.workspace',?2)
                WHERE kind='task' AND id=?1 AND task_context IS NOT NULL",
                args,
            )?;
        }
        self.changes.push(Change::Task(id));
        Ok(())
    }

    pub(super) fn complete(
        &mut self,
        id: ResourceId,
        observation: Option<(PagePlace, Observation)>,
    ) -> Result<()> {
        let mut t = task(self.db, id)?;
        require(!t.run && !t.state.closed())?;
        if let Some((at, value)) = observation {
            require(
                t.context
                    .watch
                    .as_ref()
                    .is_some_and(|watch| watch.satisfied(&at, &value)),
            )?;
            require(t.state != TaskState::NeedsYou)?;
            t.state = TaskState::NeedsYou;
        } else {
            t.complete(self.today);
        }
        self.save_task(t)
    }

    pub(super) fn save_task(&mut self, t: Task) -> Result<()> {
        use ResourceContent::Task as Content;
        let db = self.db;
        let key = t.id.to_string();
        let ctx = &t.context;
        require(
            !t.run
                && !t.review
                && ctx.source.as_ref().is_none_or(PagePlace::valid)
                && ctx.watch.as_ref().is_none_or(|watch| {
                    watch.at.valid()
                        && !matches!(&watch.condition,Condition::TextEquals(s) if !bounded(s,4096))
                }),
        )?;
        self.validate_owner(ctx.owner)?;
        if let Some(w) = ctx.workspace {
            canvas::workspace(db, w, Some(self.scope.space))?;
            canvas::check_cards(db, w, &ctx.cards)?;
        } else {
            require(ctx.cards.is_empty())?;
        }
        self.check_assignment(&t)?;
        let existing = resources::get(db, &key)?;
        let (mut draft, revision, created) = match existing {
            Some(r) => {
                require(
                    !r.trashed
                        && matches!(&r.draft.content,Content{area,..} if area.is_none_or(|id|id==self.scope.space)),
                )?;
                let revision = r
                    .revision
                    .parse::<i64>()
                    .ok()
                    .and_then(|v| v.checked_add(1))
                    .ok_or(DbError::InvalidQuery)?;
                (
                    r.draft,
                    revision,
                    r.created_at.parse().map_err(|_| DbError::InvalidQuery)?,
                )
            }
            None => {
                require(!contains(db, "SELECT 1 FROM task_index WHERE id=?1", &key)?)?;
                (
                    ResourceDraft {
                        title: String::new(),
                        pinned: false,
                        related: vec![],
                        content: Content {
                            details: Default::default(),
                            description: String::new(),
                            completed: false,
                            due_date: None,
                            due_time: None,
                            status: TaskState::Ready,
                            owner: TaskOwner::You,
                            origin: Default::default(),
                            area: None,
                            project: None,
                            agent: None,
                            next_action: None,
                            repeat: None,
                            reminders: vec![],
                            context: None,
                            sort_key: None,
                            work: None,
                        },
                    },
                    1,
                    self.now,
                )
            }
        };
        planner::validate(db, self.scope.space, &t)?;
        draft.title = t.title;
        let Content {
            description,
            details,
            completed,
            reminders,
            due_date,
            due_time,
            status,
            owner,
            agent,
            area,
            project,
            repeat,
            ..
        } = &mut draft.content
        else {
            return Err(DbError::InvalidQuery);
        };
        *description = t.notes;
        details.priority = t.plan.priority;
        details.duration = t.plan.duration;
        details.steps = t.plan.steps;
        *reminders = t.plan.reminders;
        details.deadline = t.deadline.map(Into::into);
        *completed = t.state.closed();
        *status = t.state;
        *owner = if ctx.owner == Owner::Person {
            *agent = None;
            TaskOwner::You
        } else {
            TaskOwner::Agent
        };
        *area = (t.state != TaskState::Inbox).then_some(self.scope.space);
        *project = t.project;
        *repeat = t.repeat;
        *due_date = t.due.map(Into::into);
        *due_time = t.due_time;
        let write = resources::Write {
            log_created: true,
            id: key.clone(),
            draft,
            revision,
            created,
            now: self.now,
            trashed: false,
        };
        resources::save_record(db, self.scope.profile, true, write)?
            .map_err(|_| DbError::InvalidQuery)?;
        db.execute(
            "UPDATE user_resources SET task_context=?2,task_changed=?3,labels=?4,heading=?5,someday=?6 WHERE id=?1",
            params![key, json(ctx)?, self.next,json(&t.plan.labels)?,t.plan.heading,t.plan.someday],
        )?;
        self.changes.push(Change::Task(t.id));
        if let Some(w) = ctx.workspace {
            self.touch(w)?;
        }
        Ok(())
    }

    pub(super) fn reviewed(&mut self, id: ResourceId) -> Result<()> {
        require(scoped(self.db, self.scope.space, id)?.review)?;
        if self
            .db
            .execute("UPDATE runs SET review=0 WHERE id=?1", [id.to_string()])?
            == 0
        {
            self.db
                .execute("INSERT INTO reviewed_runs VALUES(?1)", [id.to_string()])?;
        }
        self.changes.push(Change::Task(id));
        Ok(())
    }
}

/// What a run came to, or the question it waits with.
pub(super) fn says(db: &Connection, space: SpaceId, run: ResourceId) -> Result<RunSays> {
    db.prepare_cached(
        "SELECT CASE WHEN r.state='done' THEN r.result ->> '$.summary' END,
                CASE WHEN r.state NOT IN ('done','cancelled')
                          AND json_valid(CAST(k.body AS TEXT))
                          AND CAST(k.body AS TEXT) ->> '$.asks.said' IS NULL
                     THEN CAST(k.body AS TEXT) ->> '$.asks.question' END
         FROM runs r LEFT JOIN run_checkpoints k ON k.run=r.id AND k.space=?2
         WHERE r.id=?1 AND CASE WHEN r.workflow IS NULL
             THEN r.context ->> '$.workspace' IN (SELECT id FROM workspaces WHERE space_id=?2)
             ELSE r.workflow IN (SELECT id FROM workflows WHERE space=?2) END",
    )?
    .query_row(params![run.to_string(), space.to_string()], |r| {
        let some = |at| -> Result<Option<String>> {
            let words: Option<String> = r.get(at)?;
            Ok(words.filter(|words| !words.trim().is_empty()))
        };
        Ok(RunSays {
            came: some(0)?,
            asks: some(1)?,
        })
    })
}

pub(super) const VISITS: &str = "SELECT id,last_visit_ms FROM workspaces
    WHERE removed=0 AND archived=0 AND last_visit_ms IS NOT NULL ORDER BY last_visit_ms DESC,id";

pub(super) fn visits(db: &Connection) -> Result<Vec<(WorkspaceId, i64)>> {
    db.prepare_cached(VISITS)?
        .query_map([], |r| Ok((parse(r.get(0)?)?, r.get(1)?)))?
        .collect()
}

pub(super) const WINDOW_TASKS: &str = include_str!("window_tasks.sql");

pub(super) fn window(db: &Connection, space: SpaceId) -> Result<Vec<WindowTask>> {
    let mut rows = db
        .prepare_cached(WINDOW_TASKS)?
        .query_map(
            params![space.to_string(), resources::MAX_RESOURCE_BODY_BYTES],
            |r| {
                let draft = if r.get::<_, bool>(4)? {
                    None
                } else {
                    let draft: ResourceDraft = decode(r.get_ref(6)?.as_str()?)?;
                    require(draft.validate())?;
                    Some(draft)
                };
                let mut task = make_task(
                    parse(r.get(0)?)?,
                    r.get(1)?,
                    parse(r.get(2)?)?,
                    r.get::<_, Option<String>>(3)?
                        .as_deref()
                        .map(decode)
                        .transpose()?,
                    r.get(5)?,
                    draft,
                )?;
                if !task.run {
                    task.plan.labels = decode(r.get_ref(15)?.as_str()?)?;
                    task.plan.heading = r.get(16)?;
                    task.plan.someday = r.get(17)?;
                }
                let ended: Option<i64> = r.get(11)?;
                let came = task.review || ended.is_some();
                let outcome = if came && task.state == TaskState::Done {
                    let line = r.get::<_, Option<String>>(12)?.unwrap_or_default();
                    // Older summaries stored the answer template without its values.
                    let template = line.split('{').skip(1).any(|s| {
                        s.split_once('}')
                            .is_some_and(|(key, _)| key.parse::<u16>().is_ok())
                    });
                    let line = if line.trim().is_empty() || template {
                        &task.title
                    } else {
                        &line
                    };
                    let came: Option<String> = r.get(18)?;
                    Some(RunOutcome {
                        // One of another version is only not shown.
                        came: came.and_then(|came| serde_json::from_str(&came).ok()),
                        line: line.split_whitespace().collect::<Vec<_>>().join(" "),
                        finished_ms: ended,
                        picture: r.get::<_, Option<String>>(13)?.map(parse).transpose()?,
                        shows: (r.get::<_, Option<String>>(19)?)
                            .and_then(|shows| serde_json::from_str(&shows).ok())
                            .unwrap_or_default(),
                    })
                } else {
                    None
                };
                let (outcome, past) = match task.review {
                    true => (outcome, None),
                    false => (None, outcome),
                };
                let failed = (task.run
                    && task.state == TaskState::Waiting
                    && task.context.owner == Owner::Agent)
                    .then(|| r.get::<_, Option<String>>(12))
                    .transpose()?
                    .flatten()
                    .filter(|line| !line.trim().is_empty());
                Ok((
                    r.get::<_, i64>(14)?,
                    WindowTask {
                        failed,
                        task,
                        outcome,
                        past,
                        workspace: match r.get::<_, Option<String>>(7)? {
                            Some(id) => Some((parse(id)?, r.get(8)?)),
                            None => None,
                        },
                        space: match r.get::<_, Option<String>>(9)? {
                            Some(id) => Some((parse(id)?, r.get(10)?)),
                            None => None,
                        },
                    },
                ))
            },
        )?
        .collect::<Result<Vec<_>>>()?;
    // Sort handles here so SQLite never buffers task bodies in its sorter.
    // Imported executions predate product revisions and share the same caps.
    rows.sort_unstable_by_key(|(revision, row)| std::cmp::Reverse((*revision, row.task.id)));
    let (mut finished, mut waiting) = (0, 0);
    rows.retain(|(_, row)| {
        if row.outcome.is_some() {
            finished += 1;
            finished <= 20
        } else if row.task.run && row.task.state == TaskState::NeedsYou {
            waiting += 1;
            waiting <= 20
        } else {
            true
        }
    });
    Ok(rows.into_iter().rev().map(|(_, row)| row).collect())
}
