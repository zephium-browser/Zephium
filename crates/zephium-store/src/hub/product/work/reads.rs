use super::*;
use std::collections::HashSet;

fn detail(title: &str, line: &str, state: WorkState) -> String {
    let action = match state {
        Planned => "is next",
        Working => "is in progress",
        NeedsYou => "needs your input",
        Review => "is ready for review",
        Done => "is complete",
        Failed => "couldn’t be finished",
        Paused => "is paused",
        Cancelled => "was stopped",
    };
    let title = plain(title);
    let line = plain(line);
    if line.is_empty() || line == title {
        format!("“{title}” {action}")
    } else {
        format!("“{title}” {action} — {line}")
    }
}

impl Edit<'_> {
    pub(in super::super) fn remember_work(&self) -> Result<()> {
        let mut seen = HashSet::new();
        for change in &self.changes {
            let Change::Task(id) = change else { continue };
            if !seen.insert(*id) {
                continue;
            }
            let Some((w,source,line,state))=self.db.prepare_cached(
                "SELECT u.task_context->>'$.workspace',u.title,u.status,a.state,a.line,0,u.trashed
                 FROM user_resources u LEFT JOIN assignments a ON a.task=u.id WHERE u.kind='task' AND u.id=?1
                 UNION ALL SELECT context->>'$.workspace',title,state,NULL,coalesce((SELECT line FROM remote_work WHERE run=r.id),substr(result->>'$.summary',1,360)),1,0 FROM runs r
                 WHERE id=?1 AND context->>'$.aside' IS NULL AND NOT EXISTS(SELECT 1 FROM assignments WHERE run=r.id)")?
                .query_row([id.to_string()],|r|{
                    let run=r.get::<_,bool>(5)?;
                    let state=if r.get::<_,bool>(6)?{Cancelled}else if let Some(s)=r.get::<_,Option<String>>(3)? {parse(s)?}else{state_of(parse(r.get(2)?)?)};
                    Ok((r.get::<_,Option<String>>(0)?,if run{Proof::Run(*id)}else{Proof::Task(*id)},
                        detail(r.get_ref(1)?.as_str()?,&r.get::<_,Option<String>>(4)?.unwrap_or_default(),state),state))
                }).optional()? else{continue};
            // An outside question is live data. Withdrawing it must also
            // remove it from the workspace recap.
            if state == NeedsYou && self.db.prepare_cached(
                "SELECT 1 FROM outside_questions WHERE run=?1 OR run=(SELECT run FROM assignments WHERE task=?1)"
            )?.exists([id.to_string()])? {
                continue;
            }
            if let Some(w) = w {
                event(self.db, &w, source, state, &line, self.now)?;
            }
        }
        Ok(())
    }
}
fn event(
    db: &Connection,
    w: &str,
    source: Proof,
    state: WorkState,
    line: &str,
    now: i64,
) -> Result<()> {
    db.execute(
        "INSERT INTO planner_events(workspace,source,state,line,at_ms) VALUES(?1,?2,?3,?4,?5)",
        params![w, json(&source)?, tag(state)?, line, now],
    )?;
    Ok(())
}
impl ProductEdit<'_> {
    pub fn record_fact(&self, scope: Scope, fact: WorkFact) -> std::result::Result<(), Error> {
        if self.profile != scope.profile || !bounded(&fact.line, 1024) {
            return Err(Error::Invalid);
        }
        let w = scope.workspace.ok_or(Error::Missing)?;
        canvas::workspace(self.tx, w, Some(scope.space)).map_err(error)?;
        event(
            self.tx,
            &w.to_string(),
            fact.source,
            fact.state,
            &fact.line,
            fact.at_ms,
        )
        .map_err(error)
    }
    pub fn standings(
        &self,
        scope: Scope,
        since: i64,
    ) -> std::result::Result<WorkPage<Standing>, Error> {
        let db = self.tx;
        let revision = revision(db, scope.profile).map_err(error)?;
        let mut places=db.prepare_cached("SELECT id FROM live_workspaces WHERE space_id=?1 AND (?2 IS NULL OR id=?2)
             AND (archived=0 OR EXISTS(SELECT 1 FROM planner_events WHERE workspace=live_workspaces.id AND at_ms>?3))
             ORDER BY (SELECT at_ms FROM planner_events WHERE workspace=live_workspaces.id ORDER BY at_ms DESC LIMIT 1) DESC,id LIMIT 65").map_err(error)?
            .query_map(params![scope.space.to_string(),scope.workspace.map(|w|w.to_string()),since],|r|parse(r.get(0)?)).map_err(error)?.collect::<Result<Vec<_>>>().map_err(error)?;
        let more = places.len() > 64;
        places.truncate(64);
        let rows = places
            .into_iter()
            .map(|w| standing(db, w, since))
            .collect::<Result<_>>()
            .map_err(error)?;
        Ok(WorkPage {
            rows,
            more,
            revision,
        })
    }
    pub fn work_time(
        &self,
        scope: Scope,
        from: i64,
        until: i64,
    ) -> std::result::Result<WorkPage<WorkSpan>, Error> {
        if from < 0 || until <= from || until - from > 366 * 86_400_000 || until > 253402300799999 {
            return Err(Error::Invalid);
        }
        let revision = revision(self.tx, scope.profile).map_err(error)?;
        let mut rows = time(self.tx, scope, from, until).map_err(error)?;
        rows.sort_by_key(|r| r.start_ms);
        let more = rows.len() > 256;
        rows.truncate(256);
        Ok(WorkPage {
            rows,
            more,
            revision,
        })
    }
}

fn standing(db: &Connection, workspace: WorkspaceId, since: i64) -> Result<Standing> {
    let w = workspace.to_string();
    let mut happened=db.prepare_cached("SELECT source,state,line,at_ms FROM planner_events WHERE workspace=?1 AND at_ms>?2 ORDER BY at_ms DESC,seq DESC LIMIT 33")?
        .query_map(params![w,since],|r|Ok(WorkFact{doer:None,source:decode(r.get_ref(0)?.as_str()?)?,state:parse(r.get(1)?)?,line:r.get(2)?,at_ms:r.get(3)?}))?.collect::<Result<Vec<_>>>()?;
    let more = happened.len() > 32;
    happened.truncate(32);
    let mut out = Standing {
        workspace,
        happened,
        moves: vec![],
        waits: vec![],
        next: vec![],
        more,
    };
    let mut query=db.prepare_cached("SELECT u.id,u.title,u.status,a.state,a.line,coalesce(a.at_ms,u.updated_at),0,0,a.spec,NULL,0,a.run,
        u.status='ready' AS pending,coalesce(a.due,0) AS scheduled,a.batch,a.position
        FROM user_resources u LEFT JOIN assignments a ON a.task=u.id WHERE u.kind='task' AND u.trashed=0 AND u.task_context->>'$.workspace'=?1
        AND u.status IN ('ready','running','waiting','needs_you') AND u.task_unreadable=0
        AND (a.state IS NOT 'planned' OR NOT EXISTS (SELECT 1 FROM json_each(a.deps) d LEFT JOIN user_resources p ON p.id=d.value WHERE p.status IS NOT 'done' OR p.trashed=1))
        UNION ALL SELECT r.id,r.title,r.state,NULL,coalesce((SELECT line FROM remote_work WHERE run=r.id),substr(r.result->>'$.summary',1,360)),coalesce((SELECT updated FROM remote_work WHERE run=r.id),r.finished,r.started),1,r.review,NULL,r.workflow,
        EXISTS(SELECT 1 FROM outside_runs WHERE id=r.id) OR EXISTS(SELECT 1 FROM remote_work WHERE run=r.id),NULL,0,0,NULL,NULL
        FROM runs r INDEXED BY run_active WHERE r.context->>'$.workspace'=?1 AND (r.state IN ('running','waiting','needs_you') OR r.review=1)
        AND r.context->>'$.aside' IS NULL
        AND NOT EXISTS(SELECT 1 FROM assignments WHERE run=r.id) ORDER BY pending,scheduled,batch DESC,position,6 DESC LIMIT 257")?;
    for row in query.query_map([w], |r| {
        let id = parse(r.get(0)?)?;
        let state = if r.get::<_, bool>(7)? {
            Review
        } else if let Some(s) = r.get::<_, Option<String>>(3)? {
            parse(s)?
        } else {
            state_of(parse(r.get(2)?)?)
        };
        let line = detail(
            r.get_ref(1)?.as_str()?,
            &r.get::<_, Option<String>>(4)?.unwrap_or_default(),
            state,
        );
        Ok(WorkFact {
            doer: Some(if let Some(spec) = r.get::<_, Option<String>>(8)? {
                decode::<Assignment>(&spec)?.doer
            } else if let Some(flow) = r.get::<_, Option<String>>(9)? {
                Doer::Workflow(parse(flow)?)
            } else if r.get::<_, bool>(10)? {
                Doer::Session(id)
            } else if r.get::<_, bool>(6)? {
                Doer::Zephium
            } else {
                Doer::Person
            }),
            source: if r.get::<_, bool>(6)? {
                Proof::Run(id)
            } else if let Some(run) = r.get::<_, Option<String>>(11)? {
                Proof::Run(parse(run)?)
            } else {
                Proof::Task(id)
            },
            state,
            line,
            at_ms: r.get(5)?,
        })
    })? {
        let f = row?;
        let list = match f.state {
            Working => &mut out.moves,
            NeedsYou | Review | Failed | Paused => &mut out.waits,
            Planned => &mut out.next,
            _ => continue,
        };
        if list.len() < 32 {
            list.push(f)
        } else {
            out.more = true
        }
    }
    out.waits.sort_by_key(|f| match f.state {
        NeedsYou => 0,
        Failed => 1,
        Review => 2,
        _ => 3,
    });
    Ok(out)
}

fn time(db: &Connection, scope: Scope, from: i64, until: i64) -> Result<Vec<WorkSpan>> {
    let mut rows = Vec::new();
    let area = scope.space.to_string();
    let args = params![area, from, until];
    // Runs can straddle the left edge. Read new starts and overlapping older runs separately.
    for (index,filter) in [
        ("run_time","r.started>=?2 AND r.started<?3"),
        ("run_end","r.finished IS NULL AND r.started<?2 AND r.started<?3"),
        ("run_end","r.finished>?2 AND r.finished<=?2+86400000 AND r.started<?2 AND r.started<?3"),
        ("run_long","r.finished-started>86400000 AND r.finished>?2+86400000 AND r.started<?2 AND r.started<?3"),
    ] {
        let mut stmt=db.prepare_cached(&format!("SELECT w.id,r.id,r.title,r.state,r.started,r.finished,a.spec,r.workflow,coalesce(a.state,CASE WHEN r.review THEN 'review' END),
            EXISTS(SELECT 1 FROM outside_runs WHERE id=r.id) OR EXISTS(SELECT 1 FROM remote_work WHERE run=r.id),
            coalesce(nullif(a.line,''),(SELECT line FROM remote_work WHERE run=r.id),substr(r.result->>'$.summary',1,360),'')
            FROM runs r INDEXED BY {index} JOIN live_workspaces w ON w.id=r.context->>'$.workspace' LEFT JOIN assignments a ON a.run=r.id
            WHERE w.space_id=?1 AND r.context->>'$.aside' IS NULL AND {filter} ORDER BY r.started LIMIT 257"))?;
        for row in stmt.query_map(args, |r| {
            let id = parse(r.get(1)?)?;
            let doer = if let Some(spec) = r.get::<_, Option<String>>(6)? {
                decode::<Assignment>(&spec)?.doer
            } else if let Some(flow) = r.get::<_, Option<String>>(7)? {
                Doer::Workflow(parse(flow)?)
            } else if r.get::<_, bool>(9)? {
                Doer::Session(id)
            } else {
                Doer::Zephium
            };
            Ok(WorkSpan {all_day:false,
                workspace: Some(parse(r.get(0)?)?),
                source: Proof::Run(id),
                title: r.get(2)?,
                line: plain(r.get_ref(10)?.as_str()?),
                state: if let Some(s) = r.get::<_, Option<String>>(8)? {
                    parse(s)?
                } else {
                    state_of(parse(r.get(3)?)?)
                },
                start_ms: r.get(4)?,
                end_ms: r.get(5)?,
                doer,
            })
        })? {
            rows.push(row?)
        }
    }
    let mut stmt=db.prepare_cached("SELECT a.workspace,a.task,u.title,a.due,a.spec,u.task_duration FROM assignments a
        JOIN user_resources u ON u.id=a.task WHERE a.state='planned' AND a.due>=?2-86400000 AND (a.due>=?2 OR a.due+u.task_duration*60000>?2) AND a.due<?3 AND u.task_area=?1 AND u.trashed=0 ORDER BY a.due LIMIT 257")?;
    for row in stmt.query_map(args, |r| {
        let start_ms = r.get::<_, i64>(3)?;
        Ok(WorkSpan {
            all_day: false,
            workspace: Some(parse(r.get(0)?)?),
            source: Proof::Task(parse(r.get(1)?)?),
            title: r.get(2)?,
            line: String::new(),
            state: Planned,
            start_ms,
            end_ms: r
                .get::<_, Option<u32>>(5)?
                .map(|n| start_ms + i64::from(n) * 60000),
            doer: decode::<Assignment>(r.get_ref(4)?.as_str()?)?.doer,
        })
    })? {
        rows.push(row?)
    }
    let mut stmt=db.prepare_cached("SELECT u.task_context->>'$.workspace',u.id,u.title,u.status,
        unixepoch(coalesce(u.due_date,u.task_deadline)||' '||coalesce(u.due_time,'00:00'),'utc')*1000 AS start,u.task_duration,a.spec,u.due_time IS NULL
        FROM user_resources u LEFT JOIN assignments a ON u.id=a.task
        WHERE u.kind='task' AND u.trashed=0 AND u.task_unreadable=0 AND (u.task_area=?1 OR u.task_area IS NULL)
        AND u.someday=0 AND coalesce(u.due_date,u.task_deadline) BETWEEN date(?2/1000,'unixepoch','-2 days') AND date(?3/1000,'unixepoch','+1 day')
        AND a.due IS NULL AND a.run IS NULL AND start<?3 AND (start>=?2 OR start+u.task_duration*60000>?2
        OR (u.due_time IS NULL AND unixepoch(coalesce(u.due_date,u.task_deadline),'+1 day','utc')*1000>?2))
        ORDER BY coalesce(u.due_date,u.task_deadline),u.due_time LIMIT 257")?;
    for row in stmt.query_map(args, |r| {
        let start_ms = r.get::<_, i64>(4)?;
        Ok(WorkSpan {
            all_day: r.get(7)?,
            workspace: r.get::<_, Option<String>>(0)?.map(parse).transpose()?,
            source: Proof::Task(parse(r.get(1)?)?),
            title: r.get(2)?,
            line: String::new(),
            state: state_of(parse(r.get(3)?)?),
            start_ms,
            end_ms: r
                .get::<_, Option<u32>>(5)?
                .map(|n| start_ms + i64::from(n) * 60000),
            doer: r
                .get::<_, Option<String>>(6)?
                .map(|s| decode::<Assignment>(&s).map(|a| a.doer))
                .transpose()?
                .unwrap_or_default(),
        })
    })? {
        rows.push(row?)
    }
    let mut stmt=db.prepare_cached("SELECT f.workspace,f.started_ms,f.ended_ms,coalesce(u.title,w.name,'Focus') FROM focus_sessions f
        LEFT JOIN live_workspaces w ON w.id=f.workspace LEFT JOIN user_resources u ON u.id=f.task
        WHERE f.started_ms>=?2-10800000 AND f.started_ms<?3 AND f.ended_ms>?2 AND (w.space_id=?1 OR (f.workspace IS NULL AND (u.task_area IS NULL OR u.task_area=?1))) ORDER BY f.started_ms LIMIT 257")?;
    for row in stmt.query_map(args, |r| {
        Ok(WorkSpan {
            all_day: false,
            workspace: r.get::<_, Option<String>>(0)?.map(parse).transpose()?,
            source: Proof::Focus(r.get(1)?),
            title: r.get(3)?,
            line: String::new(),
            state: Done,
            start_ms: r.get(1)?,
            end_ms: Some(r.get(2)?),
            doer: Doer::Person,
        })
    })? {
        rows.push(row?)
    }
    Ok(rows)
}
