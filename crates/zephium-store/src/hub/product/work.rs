//! Task ownership is changed in the same transaction as the run. A worker
//! must present the generation that was current when it accepted the job.
use super::*;
use WorkState::*;

mod questions;
mod reads;

const ITEM:&str="SELECT a.task,u.title,a.spec,a.deps,a.run,a.state,a.line,a.at_ms,a.token,a.workspace,w.space_id
 FROM assignments a JOIN user_resources u ON u.id=a.task JOIN live_workspaces w ON w.id=a.workspace
 WHERE u.trashed=0 AND u.task_unreadable=0 AND u.task_area=w.space_id";
fn item(r: &Row) -> Result<WorkItem> {
    Ok(WorkItem {
        task: parse(r.get(0)?)?,
        title: r.get(1)?,
        assignment: decode(r.get_ref(2)?.as_str()?)?,
        after: decode(r.get_ref(3)?.as_str()?)?,
        run: r.get::<_, Option<String>>(4)?.map(parse).transpose()?,
        state: parse(r.get(5)?)?,
        line: r.get(6)?,
        at_ms: r.get(7)?,
    })
}

fn state_of(state: TaskState) -> WorkState {
    match state {
        TaskState::Inbox | TaskState::Ready => Planned,
        TaskState::Running => Working,
        TaskState::Waiting => Paused,
        TaskState::NeedsYou => NeedsYou,
        TaskState::Done => Done,
        TaskState::Cancelled => Cancelled,
    }
}
fn plain(s: &str) -> String {
    s.chars()
        .take(360)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn room(db: &Connection) -> Result<bool> {
    db.query_row("SELECT (SELECT count(*) FROM assignments WHERE (state IN ('working','needs_you') OR run IN (SELECT run FROM outside_questions)) AND run IS NOT NULL)<slots FROM work_limit",[],|r|r.get(0))
}
const FREE:&str=" AND a.state='planned' AND (a.due IS NULL OR a.due<=?1) AND w.archived=0 AND u.completed=0
 AND NOT EXISTS (SELECT 1 FROM json_each(a.deps) d LEFT JOIN user_resources p ON p.id=d.value WHERE p.status IS NOT 'done' OR p.trashed=1)";

impl ProductEdit<'_> {
    pub fn work_plan(&self, scope: Scope) -> std::result::Result<WorkPage<WorkItem>, Error> {
        let workspace = scope.workspace.ok_or(Error::Missing)?;
        let db = self.tx;
        let revision = revision(db, scope.profile).map_err(error)?;
        canvas::workspace(db, workspace, Some(scope.space)).map_err(error)?;
        let mut rows = db
            .prepare_cached(&format!(
                "{ITEM} AND a.workspace=?1 ORDER BY a.batch DESC,a.position LIMIT 201"
            ))
            .map_err(error)?
            .query_map([workspace.to_string()], item)
            .map_err(error)?
            .collect::<Result<Vec<_>>>()
            .map_err(error)?;
        let more = rows.len() > 200;
        rows.truncate(200);
        Ok(WorkPage {
            rows,
            more,
            revision,
        })
    }

    pub fn work_given(
        &self,
        scope: Scope,
        since: i64,
    ) -> std::result::Result<WorkPage<WorkItem>, Error> {
        let revision = revision(self.tx, scope.profile).map_err(error)?;
        let mut rows = self
            .tx
            .prepare_cached(&format!(
                "{ITEM} AND w.space_id=?1 AND (a.state NOT IN ('done','cancelled') OR a.at_ms>?2)
                 ORDER BY a.batch DESC,a.position LIMIT 201"
            ))
            .map_err(error)?
            .query_map(params![scope.space.to_string(), since], item)
            .map_err(error)?
            .collect::<Result<Vec<_>>>()
            .map_err(error)?;
        let more = rows.len() > 200;
        rows.truncate(200);
        Ok(WorkPage {
            rows,
            more,
            revision,
        })
    }

    pub fn dispatch(&self, now: i64) -> std::result::Result<Option<Dispatch>, Error> {
        if !room(self.tx).map_err(error)? {
            return Ok(None);
        }
        self.tx
            .prepare_cached(&format!(
                "{ITEM}{FREE} AND a.client IS NULL AND a.spec->>'$.doer'!='Person'
            ORDER BY a.batch,a.position LIMIT 1"
            ))
            .map_err(error)?
            .query_row([now], |r| {
                Ok(Dispatch {
                    scope: Scope {
                        profile: self.profile,
                        space: parse(r.get(10)?)?,
                        workspace: Some(parse(r.get(9)?)?),
                    },
                    token: parse(r.get(8)?)?,
                    item: item(r)?,
                })
            })
            .optional()
            .map_err(error)
    }
    pub fn wake_at(&self, now: i64) -> std::result::Result<Option<i64>, Error> {
        self.tx.query_row("SELECT min(t) FROM (SELECT min(due) t FROM assignments WHERE state='planned' AND due>?1 UNION ALL SELECT min(lease) FROM remote_work WHERE lease IS NOT NULL AND run NOT IN (SELECT run FROM outside_questions) UNION ALL SELECT min(lease) FROM assignments WHERE lease IS NOT NULL AND run NOT IN (SELECT run FROM outside_questions))",[now],|r|r.get(0)).map_err(error)
    }
}

impl Edit<'_> {
    pub(super) fn new_task(&self, title: String) -> Result<Task> {
        Ok(Task {
            id: ResourceId::generate(),
            title,
            notes: String::new(),
            due: None,
            due_time: None,
            deadline: None,
            repeat: None,
            project: None,
            plan: Default::default(),
            context: TaskContext {
                owner: Owner::Person,
                workspace: Some(self.current()?),
                cards: vec![],
                source: None,
                watch: None,
            },
            state: TaskState::Ready,
            run: false,
            review: false,
        })
    }

    pub(super) fn detach(&mut self, id: ResourceId) -> Result<()> {
        let db = self.db;
        let key = id.to_string();
        let run: Option<String> = db
            .query_row(
                "SELECT task_run FROM user_resources WHERE id=?1",
                [&key],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if let Some(run) = run {
            if db.execute("UPDATE runs SET state='cancelled',finished=?2,changed=?3 WHERE id=?1 AND finished IS NULL",params![run,self.now,self.next])?!=0 {
                db.execute("INSERT OR IGNORE INTO stop_requests SELECT r.id,w.id,w.space_id,r.workflow FROM runs r JOIN workspaces w ON w.id=r.context->>'$.workspace' WHERE r.id=?1",[&run])?;
                self.changes.push(Change::Task(parse(run.clone())?));
            }
            db.execute("UPDATE remote_work SET lease=NULL WHERE run=?1", [&run])?;
            db.execute(
                "UPDATE user_resources SET task_run=NULL WHERE id=?1",
                [&key],
            )?;
        }
        db.execute("DELETE FROM assignments WHERE task=?1", [key])?;
        Ok(())
    }

    pub(super) fn assign(
        &mut self,
        mut t: Task,
        spec: Assignment,
        deps: Option<Vec<ResourceId>>,
        position: usize,
    ) -> Result<()> {
        let w = t
            .context
            .workspace
            .or(self.scope.workspace)
            .ok_or(DbError::InvalidQuery)?;
        canvas::workspace(self.db, w, Some(self.scope.space))?;
        require(
            !t.run
                && !t.state.closed()
                && t.context.watch.is_none()
                && t.repeat.is_none()
                && spec.valid(),
        )?;
        let key = t.id.to_string();
        let old = self
            .db
            .query_row(
                "SELECT deps,batch,position FROM assignments WHERE task=?1",
                [&key],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, usize>(2)?,
                    ))
                },
            )
            .optional()?;
        let (deps, batch, pos) = match (deps, old) {
            (None, Some(row)) => row,
            (new, _) => (json(&new.unwrap_or_default())?, self.next, position),
        };
        self.detach(t.id)?;
        t.context.workspace = Some(w);
        t.context.owner = match spec.doer {
            Doer::Person => Owner::Person,
            Doer::Workflow(id) => Owner::Workflow(id),
            _ => Owner::Agent,
        };
        t.state = TaskState::Ready;
        self.save_task(t)?;
        let client = if let Doer::Offered(id) = spec.doer {
            Some(id.to_string())
        } else {
            None
        };
        self.db.execute("INSERT INTO assignments(task,workspace,token,spec,deps,state,line,at_ms,batch,position,due,client)
            VALUES(?1,?2,?3,?4,?5,'planned','',?6,?7,?8,?9,?10)",params![key,w.to_string(),ResourceId::generate().to_string(),json(&spec)?,deps,self.now,batch,pos,spec.start_ms,client])?;
        Ok(())
    }

    pub(super) fn link(&mut self, mut task: Task, run: ResourceId) -> Result<()> {
        let session = tasks::scoped(self.db, self.scope.space, run)?;
        let w = self.current()?;
        canvas::workspace(self.db, w, Some(self.scope.space))?;
        require(
            session.run
                && session.context.workspace == Some(w)
                && !task.state.closed()
                && task.context.workspace.is_none_or(|v| v == w)
                && task.context.watch.is_none()
                && task.repeat.is_none(),
        )?;
        let key = task.id.to_string();
        require(!contains(
            self.db,
            "SELECT 1 FROM assignments WHERE task=?1",
            &key,
        )?)?;
        let mut spec = Assignment {
            review: true,
            start_ms: None,
            without: vec![],
            doer: match session.context.owner {
                Owner::Workflow(id) => Doer::Workflow(id),
                _ => Doer::Zephium,
            },
        };
        let outside = contains(self.db, "SELECT 1 FROM outside_runs WHERE id=?1 UNION ALL SELECT 1 FROM remote_work WHERE run=?1", run)?;
        if outside {
            spec.doer = Doer::Session(run)
        }
        let id = task.id;
        task.context.workspace = Some(w);
        task.context.owner = session.context.owner;
        self.save_task(task)?;
        self.db.execute("INSERT INTO assignments(task,workspace,token,spec,deps,state,line,at_ms,batch,position)
         VALUES(?1,?2,?3,?4,'[]','planned','',?5,?6,0)",params![key,w.to_string(),ResourceId::generate().to_string(),json(&spec)?,self.now,self.next])?;
        self.bind(id, run)?;
        let summary: Option<String> = self.db.query_row(
            "SELECT coalesce((SELECT line FROM remote_work WHERE run=?1),result->>'$.summary') FROM runs WHERE id=?1",
            [run.to_string()],
            |r| r.get(0),
        )?;
        self.follow(run, session.state, summary.as_deref())
    }
    fn bind(&self, id: ResourceId, run: ResourceId) -> Result<()> {
        let args = params![id.to_string(), run.to_string()];
        found(
            self.db.execute(
                "UPDATE assignments SET run=?2 WHERE task=?1 AND run IS NULL",
                args,
            )? == 1,
        )?;
        self.db
            .execute("UPDATE user_resources SET task_run=?2 WHERE id=?1", args)?;
        Ok(())
    }
    fn update_work(&mut self, id: ResourceId, state: WorkState, line: &str) -> Result<()> {
        let mut task = planner::detail(self.db, self.scope.space, id)?;
        let next = match state {
            Working => TaskState::Running,
            Review | NeedsYou | Failed => TaskState::NeedsYou,
            Done => TaskState::Done,
            Paused => TaskState::Waiting,
            Cancelled => TaskState::Cancelled,
            _ => TaskState::Ready,
        };
        self.db.execute("UPDATE assignments SET state=?2,line=?3,at_ms=?4,lease=CASE WHEN client IS NOT NULL AND ?2 IN ('working','needs_you') THEN ?4+300000 END WHERE task=?1",
            params![id.to_string(),tag(state)?,plain(line),self.now])?;
        if task.state != next {
            task.state = next;
            self.save_task(task)?
        } else {
            self.changes.push(Change::Task(id))
        }
        Ok(())
    }
    pub(super) fn follow(
        &mut self,
        run: ResourceId,
        state: TaskState,
        summary: Option<&str>,
    ) -> Result<()> {
        let Some(row) = self
            .db
            .prepare_cached(&format!("{ITEM} AND a.run=?1"))?
            .query_row([run.to_string()], item)
            .optional()?
        else {
            return Ok(());
        };
        if matches!(state, TaskState::Running | TaskState::NeedsYou)
            && !matches!(row.state, Working | NeedsYou)
            && !contains(self.db, "SELECT 1 FROM outside_questions WHERE run=?1", run)?
        {
            limit(room(self.db)?)?;
        }
        let (state, line) = match state {
            TaskState::Done
                if row.assignment.review || matches!(row.assignment.doer, Doer::Offered(_)) =>
            {
                (Review, summary.unwrap_or(&row.title))
            }
            TaskState::Done => (Done, summary.unwrap_or(&row.title)),
            TaskState::Cancelled => (
                Failed,
                summary.unwrap_or("The run stopped before it finished"),
            ),
            TaskState::NeedsYou => (NeedsYou, summary.unwrap_or("Can this run continue?")),
            TaskState::Running => (Working, summary.unwrap_or(&row.title)),
            _ => (Paused, "Paused. Resume when you’re ready."),
        };
        if state == Done {
            self.db
                .execute("UPDATE runs SET review=0 WHERE id=?1", [run.to_string()])?;
        }
        self.update_work(row.task, state, line)
    }
    pub(super) fn drive(&mut self, action: Drive) -> Result<()> {
        let db = self.db;
        let w = self.current()?;
        canvas::workspace(db, w, Some(self.scope.space))?;
        let start = match action {
            Drive::Question {
                client,
                run,
                words,
                choices,
            } => return self.ask_person(client, run, words, choices),
            Drive::Answer {
                run,
                question,
                answer,
            } => return self.answer_person(run, question, answer),
            Drive::Collect {
                client,
                run,
                question,
                withdraw,
            } => return self.collect(client, run, question, withdraw),
            Drive::Start(token, owner, title, cards) => {
                let row = db
                    .prepare_cached(&format!(
                        "{ITEM}{FREE} AND a.token=?2 AND a.workspace=?3 AND a.client IS NULL"
                    ))?
                    .query_row(params![self.now, token.to_string(), w.to_string()], item)?;
                require(match row.assignment.doer {
                    Doer::Zephium | Doer::Coding { .. } => owner == Owner::Agent,
                    Doer::Workflow(id) => owner == Owner::Workflow(id),
                    _ => false,
                })?;
                (row.task, owner, title, cards)
            }
            Drive::Announce(client, line, begun) => {
                require(bounded(&line, 512) && !line.chars().any(char::is_control))?;
                limit(
                    db.query_row(
                        "SELECT count(*) FROM remote_work WHERE lease IS NOT NULL",
                        [],
                        |r| r.get::<_, usize>(0),
                    )? < 64,
                )?;
                let run = match begun {
                    Some(run) => {
                        found(db.execute(
                            "UPDATE runs SET title=?3,changed=?4 WHERE id=?1 AND context->>'$.workspace'=?2 AND state='running' AND workflow IS NULL",
                            params![run.to_string(), w.to_string(), line, self.next],
                        )? == 1)?;
                        self.changes.push(Change::Task(run));
                        run
                    }
                    None => {
                        self.start_run(Owner::Agent, line.clone(), vec![], false)?;
                        let Some(Change::Task(run)) = self.changes.first() else {
                            return Err(DbError::InvalidQuery);
                        };
                        *run
                    }
                };
                db.execute(
                    "INSERT INTO remote_work VALUES(?1,?2,?3+300000,?4,?3)",
                    params![run.to_string(), client.to_string(), self.now, line],
                )?;
                return Ok(());
            }
            Drive::Take(client, id) => {
                let row = db
                    .prepare_cached(&format!(
                        "{ITEM}{FREE} AND a.task=?2 AND a.workspace=?3 AND a.client=?4"
                    ))?
                    .query_row(
                        params![self.now, id.to_string(), w.to_string(), client.to_string()],
                        item,
                    )?;
                // What the task is about goes along, as far as it is here.
                let mut cards = planner::detail(db, self.scope.space, id)?.context.cards;
                let mut here = db.prepare_cached(
                    "SELECT 1 FROM placements WHERE workspace=?1 AND card=?2 AND removed=0",
                )?;
                let mut there = vec![];
                for card in cards.drain(..) {
                    if here.exists(params![w.to_string(), card.to_string()])? {
                        there.push(card);
                    }
                }
                (id, Owner::Agent, row.title, there)
            }
            Drive::Say {
                client,
                run,
                state,
                line,
            } => {
                require(bounded(&line, 512) && !line.chars().any(char::is_control))?;
                require(!contains(
                    db,
                    "SELECT 1 FROM outside_questions WHERE run=?1",
                    run,
                )?)?;
                let task:Option<ResourceId>=db.query_row("SELECT task FROM assignments WHERE run=?1 AND client=?2 AND workspace=?3 AND lease>?4",
                    params![run.to_string(),client.to_string(),w.to_string(),self.now],|r|parse(r.get(0)?)).optional()?;
                let status = match state {
                    Working => TaskState::Running,
                    NeedsYou => TaskState::NeedsYou,
                    Review => TaskState::Done,
                    Failed => TaskState::Cancelled,
                    _ => return Err(DbError::InvalidQuery),
                };
                let result = (state == Review).then(|| ResultBoard {
                    shows: vec![],
                    came: None,
                    picture: None,
                    summary: line.clone(),
                    pieces: vec![],
                });
                if task.is_none() {
                    found(db.execute("UPDATE remote_work SET line=?4,updated=?5,lease=?6 WHERE run=?1 AND client=?2 AND lease>?5 AND EXISTS(SELECT 1 FROM runs WHERE id=?1 AND context->>'$.workspace'=?3)",
                        params![run.to_string(),client.to_string(),w.to_string(),line,self.now,(!status.closed()).then_some(self.now.saturating_add(300000))])?==1)?;
                }
                self.set_run(run, status, result)?;
                if let Some(id) = task.or(db
                    .query_row(
                        "SELECT task FROM assignments WHERE run=?1",
                        [run.to_string()],
                        |r| parse(r.get(0)?),
                    )
                    .optional()?)
                {
                    self.update_work(id, state, &line)?
                }
                return Ok(());
            }
            Drive::Failed(token, line) => {
                let id=db.query_row("SELECT task FROM assignments WHERE token=?1 AND workspace=?2 AND state='planned'",params![token.to_string(),w.to_string()],|r|parse(r.get(0)?))?;
                require(bounded(&line, 512))?;
                return self.update_work(id, Failed, &line);
            }
            Drive::Report(run, state, line) => {
                require(bounded(&line, 512))?;
                let Some(row) = db
                    .prepare_cached(&format!("{ITEM} AND a.run=?1 AND a.workspace=?2"))?
                    .query_row(params![run.to_string(), w.to_string()], item)
                    .optional()?
                else {
                    return Ok(());
                };
                if state == Failed && matches!(row.state, Working | NeedsYou | Paused) {
                    if row.state != Paused {
                        self.set_run(run, TaskState::Waiting, None)?;
                    }
                    return self.update_work(row.task, state, &line);
                }
                require(row.state == state && !matches!(state, Done | Planned | Cancelled))?;
                return self.update_work(row.task, state, &line);
            }
        };
        limit(room(db)?)?;
        let (task, owner, title, cards) = start;
        self.start_run(owner, title, cards, false)?;
        let run = self
            .changes
            .iter()
            .find_map(|c| {
                if let Change::Task(id) = c {
                    Some(*id)
                } else {
                    None
                }
            })
            .ok_or(DbError::InvalidQuery)?;
        self.bind(task, run)?;
        self.follow(run, TaskState::Running, None)
    }
}

impl Edit<'_> {
    /// Somebody else finished it, and their work is still there.
    pub(super) fn made_for(&self, task: ResourceId) -> Result<bool> {
        let sql = "SELECT 1 FROM assignments WHERE task=?1 AND run IS NOT NULL AND state='done'";
        contains(self.db, sql, task)
    }

    pub(super) fn check_assignment(&self, t: &Task) -> Result<()> {
        let db = self.db;
        let key = t.id.to_string();
        let Some((workspace, state, run)) = db
            .query_row(
                "SELECT workspace,state,run FROM assignments WHERE task=?1",
                [&key],
                |r| {
                    Ok((
                        parse(r.get(0)?)?,
                        parse::<WorkState>(r.get(1)?)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?
        else {
            return Ok(());
        };
        require(
            t.context.workspace == Some(workspace)
                && t.state != TaskState::Inbox
                && t.repeat.is_none()
                && t.context.watch.is_none(),
        )?;
        let mut next = state_of(t.state);
        let again = state == Done && next == NeedsYou && run.is_some();
        if again {
            next = Review;
        }
        if state == next || (next == NeedsYou && matches!(state, Review | Failed)) {
            return Ok(());
        }
        require(!matches!(state, Working | NeedsYou) || run.is_none())?;
        require(
            again || matches!(next, Done | Cancelled | Planned) || t.context.owner == Owner::Person,
        )?;
        if let Some(run) = run {
            require(
                next != Planned
                    && !contains(db, "SELECT 1 FROM outside_questions WHERE run=?1", &run)?,
            )?;
            db.execute("UPDATE runs SET review=0 WHERE id=?1", [run])?;
        }
        db.execute(
            "UPDATE assignments SET state=?2,line='',at_ms=?3 WHERE task=?1",
            params![key, tag(next)?, self.now],
        )?;
        Ok(())
    }
}

impl ProductEdit<'_> {
    pub fn slots(&self) -> std::result::Result<u8, Error> {
        self.tx
            .query_row("SELECT slots FROM work_limit", [], |r| r.get(0))
            .map_err(error)
    }
    pub fn stops(&self) -> std::result::Result<Vec<StopWork>, Error> {
        self.tx
            .prepare_cached("SELECT run,workspace,space,workflow FROM stop_requests LIMIT 64")
            .map_err(error)?
            .query_map([], |r| {
                Ok(StopWork {
                    scope: Scope {
                        profile: self.profile,
                        workspace: Some(parse(r.get(1)?)?),
                        space: parse(r.get(2)?)?,
                    },
                    run: parse(r.get(0)?)?,
                    workflow: r.get::<_, Option<String>>(3)?.map(parse).transpose()?,
                })
            })
            .map_err(error)?
            .collect::<Result<_>>()
            .map_err(error)
    }
    pub fn stopped(&self, run: ResourceId) -> std::result::Result<(), Error> {
        self.tx
            .execute("DELETE FROM stop_requests WHERE run=?1", [run.to_string()])
            .map_err(error)?;
        Ok(())
    }
    pub fn interruptions(
        &self,
        now: i64,
        startup: bool,
    ) -> std::result::Result<Vec<(Scope, ResourceId, TaskState)>, Error> {
        if startup {
            self.tx
                .execute("DELETE FROM stop_requests", [])
                .map_err(error)?;
        }
        // Neither has one that asked something and waits for the answer.
        // A saved conversation waiting to start has no interrupted process.
        // Its fifth field is the conversation, absent on older records.
        let sql = if startup {
            "SELECT w.id,w.space_id,r.id,r.workflow IS NOT NULL OR EXISTS(SELECT 1 FROM remote_work WHERE run=r.id) OR a.client IS NOT NULL OR EXISTS(SELECT 1 FROM outside_runs WHERE id=r.id)
            FROM runs r JOIN live_workspaces w ON w.id=r.context->>'$.workspace' LEFT JOIN assignments a ON a.run=r.id
            WHERE (r.state IN ('running','needs_you') AND r.id NOT IN (SELECT run FROM outside_questions)
                   AND NOT (r.state='needs_you' AND EXISTS(SELECT 1 FROM run_checkpoints k
                       WHERE k.run=r.id AND json_type(CAST(k.body AS TEXT),'$.asks')='object'
                       AND json_type(CAST(k.body AS TEXT),'$.asks.said') IS NULL)))
               OR (r.state='waiting' AND (r.workflow IS NOT NULL OR EXISTS(
                   SELECT 1 FROM outside_runs WHERE id=r.id
                   AND json_type(body,'$[4].waiting') IS NOT 'object'
               ))) LIMIT 64"
        } else {
            "SELECT w.id,w.space_id,a.run,1 FROM assignments a JOIN live_workspaces w ON w.id=a.workspace WHERE lease<=?1 AND a.run NOT IN (SELECT run FROM outside_questions)
            UNION ALL SELECT w.id,w.space_id,r.id,1 FROM remote_work m JOIN runs r ON r.id=m.run JOIN live_workspaces w ON w.id=r.context->>'$.workspace' WHERE m.lease<=?1 AND m.run NOT IN (SELECT run FROM outside_questions) LIMIT 64"
        };
        let mut stmt = self.tx.prepare_cached(sql).map_err(error)?;
        if !startup {
            stmt.raw_bind_parameter(1, now).map_err(error)?
        }
        stmt.raw_query()
            .mapped(|r| {
                Ok((
                    Scope {
                        profile: self.profile,
                        workspace: Some(parse(r.get(0)?)?),
                        space: parse(r.get(1)?)?,
                    },
                    parse(r.get(2)?)?,
                    if r.get::<_, bool>(3)? {
                        TaskState::Cancelled
                    } else {
                        TaskState::Waiting
                    },
                ))
            })
            .collect::<Result<_>>()
            .map_err(error)
    }
}
