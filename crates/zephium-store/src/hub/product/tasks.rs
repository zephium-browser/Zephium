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
    let mut t = Task {
        id,
        title,
        state,
        run,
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
    if !run {
        let rec = resources::get(db, &key)?.ok_or(DbError::QueryReturnedNoRows)?;
        let ResourceContent::Task {
            description,
            due_date,
            due_time,
            details,
            repeat,
            project,
            owner,
            context,
            ..
        } = rec.draft.content
        else {
            return Err(DbError::InvalidQuery);
        };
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
        UNION ALL SELECT id,3,NULL FROM inbox_items i WHERE i.state='open' AND i.kind IN ('needs_you','result')
          AND NOT EXISTS(SELECT 1 FROM task_index t WHERE t.id=i.task AND (t.state='needs_you' OR t.review))
        ORDER BY 2,3,1")?.query_map([today.to_string(),space.to_string()],|r|{
            let id=parse(r.get(0)?)?;
            Ok(match r.get::<_,i64>(1)?{0=>Attention::Decision(id),1=>Attention::Review(id),2=>Attention::Due(id),_=>Attention::Inbox(id)})
        })?.collect()
}

impl Edit<'_> {
    pub(super) fn rehome(&mut self, id: ResourceId, w: WorkspaceId) -> Result<()> {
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
        }
        t.complete(self.today);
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
        draft.title = t.title;
        let Content {
            description,
            details,
            completed,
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
            "UPDATE user_resources SET task_context=?2,task_changed=?3 WHERE id=?1",
            params![key, json(ctx)?, self.next],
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
