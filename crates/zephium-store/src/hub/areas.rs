use super::{
    resources::{decode, json, parse},
    *,
};
use zephium_core::{
    areas::*,
    ports::store::{SystemStoreCall as Call, SystemStoreReply as Reply, TaskStoreCall, TaskWrite},
    resources::*,
};

pub(super) fn sql_error(e: rusqlite::Error) -> ResourceError {
    match e {
        rusqlite::Error::SqliteFailure(_, Some(message))
            if message.contains("capacity") || message.contains("budget") =>
        {
            ResourceError::Capacity
        }
        _ => ResourceError::Unavailable,
    }
}

impl Hub {
    pub fn system_call(&mut self, profile: ProfileId, call: Call) -> Reply {
        if !call.validate() {
            return Reply::Error(ResourceError::Invalid);
        }
        if !self.knows(profile) {
            return Reply::Error(ResourceError::Unavailable);
        }
        let owns = |space: SpaceId| self.session_scopes.contains(&(profile, space));
        if let Call::Tasks(task) = call {
            let writes: &[TaskWrite] = match &task {
                TaskStoreCall::Commit(c) => &c.writes,
                TaskStoreCall::CommitGithub(c) => c.write.as_slice(),
                _ => &[],
            };
            if writes.iter().any(|w| !matches!(&w.outcome.next.draft.content, ResourceContent::Task { area, .. } if area.is_none_or(owns))) {
                return Reply::Error(ResourceError::NotFound);
            }
            return self
                .profile_conn(profile)
                .and_then(|db| resources::coordination::run(db, profile, task))
                .unwrap_or_else(|e| Reply::Error(sql_error(e)));
        }
        let permitted = match &call {
            Call::Automation(op) => match op.as_ref() {
                zephium_core::automations::port::Operation::User { area, .. }
                | zephium_core::automations::port::Operation::DraftDesk { area }
                | zephium_core::automations::port::Operation::Check { area, .. }
                | zephium_core::automations::port::Operation::Claim { area, .. }
                | zephium_core::automations::port::Operation::Finish { area, .. }
                | zephium_core::automations::port::Operation::Baseline { area, .. } => owns(*area),
                _ => true,
            },
            Call::ListAreas => {
                let mut spaces: Vec<_> = self
                    .session_scopes
                    .iter()
                    .filter_map(|(p, s)| (*p == profile).then_some(*s))
                    .collect();
                spaces.sort();
                return self
                    .profile_conn(profile)
                    .and_then(|db| spaces.into_iter().map(|s| settings(db, s)).collect())
                    .map(Reply::Areas)
                    .unwrap_or(Reply::Error(ResourceError::Unavailable));
            }
            Call::GetArea { space }
            | Call::DeskCount { space }
            | Call::AreaProjects { space, .. }
            | Call::UpdateArea { space, .. } => owns(*space),
            Call::DisposeArea { area, disposal } => {
                owns(*area)
                    && match disposal {
                        AreaDisposal::Trash => true,
                        AreaDisposal::MoveTo(to) => owns(*to),
                    }
            }
            Call::Adopt { areas, .. } => {
                areas.iter().all(|a| owns(*a))
                    && self
                        .session_scopes
                        .iter()
                        .filter(|(p, _)| *p == profile)
                        .count()
                        == areas.len()
            }
            Call::CreateInbox { draft, .. } => draft.area.is_none_or(owns),
            _ => true,
        };
        if !permitted {
            return Reply::Error(ResourceError::NotFound);
        }
        let mut reply = self
            .profile_conn(profile)
            .and_then(|db| run(db, call))
            .unwrap_or_else(|e| Reply::Error(sql_error(e)));
        if let Reply::Automation(response) = &mut reply {
            if let zephium_core::automations::port::Response::Clocks(clocks) = response.as_mut() {
                clocks.retain(|c| self.session_scopes.contains(&(profile, c.area)));
            }
        }
        reply
    }
}

pub(super) fn settings(db: &Connection, space: SpaceId) -> rusqlite::Result<AreaSettings> {
    db.query_row(
        "SELECT revision,body FROM areas WHERE space=?1",
        [space.to_string()],
        |r| {
            let mut value: serde_json::Value = decode(r.get_ref(1)?.as_str()?)?;
            let object = value.as_object_mut().ok_or(rusqlite::Error::InvalidQuery)?;
            object.insert("space".into(), serde_json::json!(space));
            object.insert(
                "revision".into(),
                serde_json::json!(r.get::<_, i64>(0)?.to_string()),
            );
            let settings: AreaSettings =
                serde_json::from_value(value).map_err(|_| rusqlite::Error::InvalidQuery)?;
            settings
                .validate()
                .then_some(settings)
                .ok_or(rusqlite::Error::InvalidQuery)
        },
    )
    .optional()
    .map(|v| v.unwrap_or_else(|| AreaSettings::new(space)))
}

pub(super) enum Move {
    Area {
        id: SpaceId,
        disposal: AreaDisposal,
    },
    Project {
        id: zephium_core::ids::ResourceId,
        area: SpaceId,
        detach: bool,
    },
}
pub(super) fn move_tasks(db: &Connection, movement: Move) -> rusqlite::Result<()> {
    let (column, source, trash) = match movement {
        Move::Area { id, disposal } => {
            ("task_area", id.to_string(), disposal == AreaDisposal::Trash)
        }
        Move::Project { id, .. } => ("task_project", id.to_string(), false),
    };
    let mut select = db.prepare(&format!(
        "SELECT id,task_area,task_project FROM user_resources NOT INDEXED
        WHERE kind='task' AND {column}=?1 ORDER BY rowid"
    ))?;
    let mut update=db.prepare_cached("UPDATE user_resources SET task_area=?2,task_project=?3,
        trashed=max(trashed,?4),revision=revision+1,updated_at=?5,
        task_pickup_ms=CASE WHEN ?4=0 THEN coalesce(task_pickup_ms,CASE WHEN pickup_claim IS NOT NULL THEN ?6 END) END,
        pickup_claim=NULL,pickup_request=CASE WHEN ?4=0 THEN pickup_request END,stop_request=CASE WHEN ?4=0 THEN stop_request END,
        task_reminder_ms=CASE WHEN ?4=0 THEN task_reminder_ms END,
        body=CASE WHEN task_unreadable=0 THEN json_set(body,'$.content.area',?2,'$.content.project',?3) ELSE body END WHERE id=?1")?;
    let mut rows = select.query([source])?;
    let at = now_ms();
    while let Some(row) = rows.next()? {
        let task: String = row.get(0)?;
        let from = row.get::<_, Option<String>>(1)?.map(parse).transpose()?;
        let prior = row.get::<_, Option<String>>(2)?.map(parse).transpose()?;
        let (area, project, kind) = match movement {
            Move::Area { disposal, .. } => {
                let to = match disposal {
                    AreaDisposal::MoveTo(to) => Some(to),
                    AreaDisposal::Trash => None,
                };
                (
                    to.or(from),
                    prior,
                    ActivityKind::Moved {
                        from_area: from,
                        to_area: to,
                    },
                )
            }
            Move::Project { id, area, detach } => {
                let to = Some(area);
                let project = (!detach).then_some(id);
                (
                    to,
                    project,
                    ActivityKind::Field {
                        field: FieldName::Home,
                        before: Some(FieldValue::Home {
                            area: from,
                            project: prior,
                        }),
                        after: Some(FieldValue::Home { area: to, project }),
                    },
                )
            }
        };
        update.execute(params![
            task,
            area.map(|v| v.to_string()),
            project.map(|v| v.to_string()),
            trash,
            at / 1000,
            at
        ])?;
        task_activity::append(
            db,
            &task,
            &ActivityEntry {
                at,
                actor: ActivityActor::System,
                kind,
            },
        )?;
        if matches!(movement, Move::Project { .. }) && area != from {
            db.execute(
                "UPDATE inbox_items SET area=?2,revision=revision+1 WHERE task=?1",
                params![task, area.map(|v| v.to_string())],
            )?;
        }
    }
    resources::check_body_budget(db)
}
pub(super) fn run(db: &mut Connection, call: Call) -> rusqlite::Result<Reply> {
    let tx = db.transaction()?;
    let reply = match call {
        Call::Automation(op) => Reply::Automation(Box::new(automations::run(&tx, *op)?)),
        Call::DeskCount { space } => Reply::DeskCount(
            tx.prepare_cached("SELECT count(*) FROM work_environments WHERE space_id=?1")?
                .query_row([space.to_string()], |r| r.get(0))?,
        ),
        Call::AreaProjects {
            space,
            after,
            limit,
        } => projects::picker(&tx, space, after, limit)?,
        Call::GetArea { space } => Reply::Area(settings(&tx, space)?),
        Call::UpdateArea {
            space,
            expected_revision,
            set,
        } => {
            let mut a = settings(&tx, space)?;
            if a.revision != expected_revision {
                return Ok(Reply::Error(ResourceError::Conflict));
            }
            for field in set {
                match field {
                    AreaField::Rules(r) => a.rules = r,
                    AreaField::Connections(c) => a.connections = c,
                    AreaField::DefaultAgent(d) => a.default_agent = d,
                }
            }
            if !a.validate() {
                return Ok(Reply::Error(ResourceError::Invalid));
            }
            if !a.rules.start_on_ready {
                tx.execute("UPDATE user_resources SET task_pickup_ms=NULL,pickup_claim=NULL,pickup_retries=0 WHERE task_area=?1 AND pickup_request IS NULL AND (task_pickup_ms IS NOT NULL OR pickup_claim IS NOT NULL)",[space.to_string()])?;
            }
            a.revision += 1;
            let body = serde_json::json!({"rules":a.rules,"connections":a.connections,"default_agent":a.default_agent});
            tx.execute("INSERT INTO areas(space,revision,body,updated_ms) VALUES(?1,?2,?3,?4) ON CONFLICT(space) DO UPDATE SET revision=excluded.revision,body=excluded.body,updated_ms=excluded.updated_ms",params![space.to_string(),a.revision,json(&body)?,now_ms()])?;
            Reply::Area(a)
        }
        Call::DisposeArea { area, disposal } => {
            let id = area.to_string();
            let to = match disposal {
                AreaDisposal::MoveTo(to) => Some(to),
                AreaDisposal::Trash => None,
            };
            if to.is_none() {
                let mut sessions = tx.prepare_cached(
                    "SELECT s.space,s.id FROM agent_sessions s JOIN user_resources t ON t.id=s.home_task
                     WHERE t.task_area=?1 AND t.trashed=0 AND json_extract(s.state,'$.kind') NOT IN ('failed','stopped')",
                )?;
                let active = sessions
                    .query_map([&id], |r| Ok((parse(r.get(0)?)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                if !active.is_empty() {
                    return Ok(Reply::AreaSessions(active));
                }
            }
            move_tasks(&tx, Move::Area { id: area, disposal })?;
            tx.execute("UPDATE projects SET area=coalesce(?2,area),deleted=max(deleted,?2 IS NULL),revision=revision+1,updated_ms=?3 WHERE area=?1",params![id,to.map(|v|v.to_string()),now_ms()])?;
            tx.execute("UPDATE inbox_items SET area=?2,revision=revision+1,closed_ms=CASE WHEN ?2 IS NULL AND state='open' THEN ?3 ELSE closed_ms END,state=CASE WHEN ?2 IS NULL AND state='open' THEN 'expired' ELSE state END WHERE area=?1",params![id,to.map(|v|v.to_string()),now_ms()])?;
            tx.execute("DELETE FROM automations WHERE area=?1", [&id])?;
            tx.execute("DELETE FROM areas WHERE space=?1", [id])?;
            Reply::Applied
        }
        Call::Adopt { first, areas } => {
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM settings WHERE key='system.adopted' AND value='1')",
                [],
                |r| r.get(0),
            )? {
                return Ok(Reply::Applied);
            }
            let live = json(&areas)?;
            tx.execute("UPDATE projects SET area=?1,revision=revision+1 WHERE area IS NULL OR area NOT IN (SELECT value FROM json_each(?2))",params![first.to_string(),live])?;
            let mut s=tx.prepare("SELECT id, task_area,coalesce((SELECT area FROM projects WHERE id=u.task_project),?1) FROM user_resources u NOT INDEXED WHERE kind='task' AND status!='inbox' AND (task_area IS NULL OR task_area NOT IN (SELECT value FROM json_each(?2))) ORDER BY rowid")?;
            let mut rows = s.query(params![first.to_string(), live])?;
            while let Some(r) = rows.next()? {
                let id: String = r.get(0)?;
                let to: String = r.get(2)?;
                tx.execute("UPDATE user_resources SET task_area=?2,revision=revision+1,body=CASE WHEN task_unreadable=0 THEN json_set(body,'$.content.area',?2) ELSE body END WHERE id=?1",params![id,to])?;
                if let Some(old) = r.get::<_, Option<String>>(1)? {
                    task_activity::append(
                        &tx,
                        &id,
                        &ActivityEntry {
                            at: now_ms(),
                            actor: ActivityActor::System,
                            kind: ActivityKind::Moved {
                                from_area: Some(parse(old)?),
                                to_area: Some(parse(to)?),
                            },
                        },
                    )?;
                }
            }
            resources::check_body_budget(&tx)?;
            tx.execute(
                "INSERT OR REPLACE INTO settings(key,value) VALUES('system.adopted','1')",
                [],
            )?;
            Reply::Applied
        }
        call => inbox::run(&tx, call)?,
    };
    tx.commit()?;
    Ok(reply)
}
