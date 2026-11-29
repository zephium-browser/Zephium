use super::*;
use rusqlite::{Result as Sql, Transaction};
use zephium_core::{
    ports::store::{
        DueTask, SystemStoreCall, SystemStoreReply as Reply, TaskClock, TaskCommit,
        TaskStoreCall as Call,
    },
    tasks::{reducer::TaskEffect, SystemEvent},
};

pub(super) const DUE_PICKUP:&str="SELECT id,task_area,revision,task_pickup_ms,pickup_retries,pickup_resume
    FROM user_resources WHERE task_pickup_ms<=?1 AND trashed=0 ORDER BY priority_rank,task_pickup_ms,id LIMIT 1";
pub(super) const DUE_REMINDER:&str="SELECT id,task_area,revision,task_reminder_ms,0,NULL
    FROM user_resources WHERE task_reminder_ms<=?1 AND trashed=0 ORDER BY task_reminder_ms,id LIMIT 1";

fn due(row: &rusqlite::Row) -> Sql<DueTask> {
    Ok(DueTask {
        task: parse(row.get(0)?)?,
        area: row.get::<_, Option<String>>(1)?.map(parse).transpose()?,
        revision: row.get::<_, i64>(2)?.to_string(),
        at: row.get(3)?,
        retries: row.get(4)?,
        resume: row.get(5)?,
    })
}

pub(in crate::hub) fn run(db: &mut Connection, profile: ProfileId, call: Call) -> Sql<Reply> {
    let tx = db.transaction()?;
    let reply = match call {
        Call::TakeSettlements => {
            let mut read = tx.prepare_cached(
                "SELECT request_id,operation_applied FROM user_resource_receipts
                 WHERE operation_pending=1 ORDER BY request_id LIMIT 64",
            )?;
            let operations = read.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Sql<Vec<(String,bool)>>>()?;
            let mut acknowledge = tx.prepare_cached(
                "UPDATE user_resource_receipts SET operation_pending=0 WHERE request_id=?1"
            )?;
            for (id, _) in &operations {
                acknowledge.execute([id])?;
            }
            Reply::Settlements(operations)
        }
        Call::Earliest(clock) => {
            let sql = match clock {
                TaskClock::Pickup => "SELECT min(task_pickup_ms) FROM user_resources WHERE task_pickup_ms IS NOT NULL AND trashed=0",
                TaskClock::Reminder => "SELECT min(task_reminder_ms) FROM user_resources WHERE task_reminder_ms IS NOT NULL AND trashed=0",
            };
            Reply::Earliest(tx.query_row(sql, [], |r| r.get(0))?)
        }
        Call::ClaimPickup { now, claim } => {
            let next = tx.query_row(DUE_PICKUP, [now], due).optional()?;
            if let Some(row) = &next {
                tx.execute(
                    "UPDATE user_resources SET pickup_claim=?2,task_pickup_ms=NULL WHERE id=?1",
                    params![row.task.to_string(),claim.to_string()],
                )?;
            }
            Reply::Due(next)
        }
        Call::RetryPickup { task, claim, at } => changed(tx.execute(
            "UPDATE user_resources SET pickup_claim=NULL,task_pickup_ms=?3,pickup_retries=pickup_retries+1
             WHERE id=?1 AND pickup_claim=?2 AND pickup_retries<10",
            params![task.to_string(), claim.to_string(), at],
        )?),
        Call::DisarmPickups => {
            tx.execute("UPDATE user_resources SET task_pickup_ms=NULL,pickup_request=NULL,pickup_resume=NULL,pickup_retries=0 WHERE task_pickup_ms IS NOT NULL", [])?;
            tx.execute("UPDATE user_resources SET pickup_claim=NULL,pickup_request=NULL,pickup_resume=NULL,pickup_retries=0 WHERE pickup_claim IS NOT NULL", [])?;
            Reply::Applied
        }
        Call::DueReminder { now } => Reply::Due(tx.query_row(DUE_REMINDER, [now], due).optional()?),
        Call::SettleReminder { task, revision, at, next } => changed(tx.execute(
            "UPDATE user_resources SET task_reminder_ms=?4 WHERE id=?1 AND revision=?2 AND task_reminder_ms=?3 AND trashed=0",
            params![task.to_string(),revision,at,next],
        )?),
        Call::PendingStop => {
            let pending = tx.query_row(
                "SELECT stop_request FROM user_resources WHERE stop_request IS NOT NULL ORDER BY id LIMIT 1",
                [],
                |row| decode(row.get_ref(0)?.as_str()?),
            ).optional()?;
            Reply::Stop(pending)
        }
        Call::Recover { after } => {
            let mut select = tx.prepare_cached(
                "SELECT id FROM user_resources WHERE id>?1 AND kind='task' AND trashed=0 AND stop_request IS NULL
                 AND (status='running' OR pickup_claim IS NOT NULL OR (status='needs_you' AND NOT EXISTS(
                     SELECT 1 FROM inbox_items WHERE task=user_resources.id AND state='open' AND kind='needs_you'
                 ))) ORDER BY id LIMIT 100",
            )?;
            let rows = select.query_map([after], |r| parse(r.get(0)?))?.collect::<Sql<_>>()?;
            Reply::Recover(rows)
        }
        Call::Links(task) => Reply::Links(github::links(&tx, &task.to_string())?.into_iter().map(|l| l.item).collect()),
        Call::Receipt(cmd) => receipt(&tx, &cmd)?.unwrap_or(Reply::Applied),
        Call::CommitGithub(change) => github::commit(&tx, profile, *change)?,
        Call::Commit(commit) => commit_tasks(&tx, profile, *commit)?,
    };
    if !matches!(reply, Reply::Error(_)) {
        tx.commit()?;
    }
    Ok(reply)
}

fn changed(rows: usize) -> Reply {
    if rows == 1 {
        Reply::Applied
    } else {
        Reply::Error(ResourceError::Conflict)
    }
}

fn digest(cmd: &ResourceCommand) -> Sql<Vec<u8>> {
    Ok(Sha256::digest(json(cmd)?.as_bytes()).to_vec())
}

fn receipt(tx: &Connection, cmd: &ResourceCommand) -> Sql<Option<Reply>> {
    let stored = tx.query_row(
        "SELECT digest,resource_id,revision,batch_ids,operation_applied FROM user_resource_receipts WHERE request_id=?1",
        [&cmd.request_id],
        |r| Ok((r.get::<_,Vec<u8>>(0)?, r.get::<_,String>(1)?, r.get::<_,i64>(2)?,
               r.get::<_,Option<String>>(3)?, r.get::<_,Option<bool>>(4)?)),
    ).optional()?;
    let Some((old, id, revision, batch, applied)) = stored else {
        return Ok(None);
    };
    if old != digest(cmd)? {
        return Ok(Some(Reply::Error(ResourceError::Conflict)));
    }
    if applied == Some(false) {
        return Ok(Some(Reply::Error(ResourceError::Unavailable)));
    }
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1 AND pickup_request=?2 AND (task_pickup_ms IS NOT NULL OR pickup_claim IS NOT NULL))",params![id,cmd.request_id],|r|r.get::<_,bool>(0))? {
        return Ok(Some(Reply::Resource(Box::new(ResourceResponse::Deferred{operation:cmd.request_id.clone()}))));
    }
    let request_id = cmd.request_id.clone();
    let response = if let Some(batch) = batch {
        let mut records = vec![];
        for id in decode::<Vec<String>>(&batch)? {
            let Some(r) = get(tx, &id)? else {
                return Ok(Some(Reply::Error(ResourceError::NotFound)));
            };
            records.push(r);
        }
        ResourceResponse::TasksCreated {
            request_id,
            records,
        }
    } else {
        let Some(record) = get(tx, &id)? else {
            return Ok(Some(Reply::Error(ResourceError::NotFound)));
        };
        ResourceResponse::Applied {
            request_id,
            record,
            applied_revision: revision.to_string(),
        }
    };
    Ok(Some(Reply::Resource(Box::new(response))))
}

pub(in crate::hub) fn commit_tasks(
    tx: &Transaction,
    profile: ProfileId,
    commit: TaskCommit,
) -> Sql<Reply> {
    let TaskCommit {
        command,
        writes,
        claim,
        answer,
    } = commit;
    if writes.is_empty() || writes.len() > 20 {
        return Ok(Reply::Error(ResourceError::Invalid));
    }
    let mut records = Vec::with_capacity(writes.len());
    let mut events = vec![];
    let mut batch = false;
    let mut settled_stop = None;
    let start = matches!(
        command.as_ref().map(|c| &c.intent),
        Some(ResourceIntent::StartAgent { .. })
    ) || (answer.is_some()
        && writes
            .iter()
            .any(|w| w.outcome.effects.contains(&TaskEffect::StartSession)));
    if let Some(cmd) = &command {
        if let Some(reply) = receipt(tx, cmd)? {
            return Ok(if answer.is_some() {
                Reply::Error(ResourceError::Conflict)
            } else {
                reply
            });
        }
        use crate::hub::work_document::desk_store::{erased_request_for_asset, ErasedRequest};
        if let Some(ErasedRequest::Receipt(previous)) =
            erased_request_for_asset(tx, &cmd.request_id, false)?
        {
            return Ok(Reply::Error(if previous == digest(cmd)? {
                ResourceError::NotFound
            } else {
                ResourceError::Conflict
            }));
        }
        if tx.query_row("SELECT count(*) FROM user_resource_receipts", [], |r| {
            r.get::<_, i64>(0)
        })? >= MAX_RESOURCE_RECEIPTS
        {
            return Ok(Reply::Error(ResourceError::Capacity));
        }
        if let ResourceIntent::CreateTasks { drafts, source } = &cmd.intent {
            if drafts.len() != writes.len() || !batch_source(tx, source)? {
                return Ok(Reply::Error(ResourceError::NotFound));
            }
            batch = true;
        }
    }
    let request_id = command
        .as_ref()
        .map(|c| c.request_id.clone())
        .unwrap_or_default();
    for w in writes {
        let id = w.outcome.next.id.to_string();
        let result_key = w.finished_turn.map(|hash| {
            format!(
                "result:{id}:{:x}",
                sha2::digest::Output::<Sha256>::from(hash)
            )
        });
        if let Some(key) = &result_key {
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM inbox_items WHERE dedupe=?1)",
                [key],
                |r| r.get::<_, bool>(0),
            )? {
                return Ok(Reply::Resource(Box::new(ResourceResponse::Acknowledged)));
            }
        }
        let row=tx.query_row("SELECT revision,created_at,trashed,pickup_claim,stop_request,kind FROM user_resources WHERE id=?1",[&id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,bool>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,String>(5)?))).optional()?;
        let (rev, created, active_claim, pending) = match (row, w.expected.as_deref()) {
            (None, None) => (1, now_secs(), None, None),
            (Some((rev, created, trashed, c, p, kind)), Some(expected))
                if kind == "task"
                    && rev.to_string() == expected
                    && (!trashed
                        || matches!(
                            command.as_ref().map(|c| &c.intent),
                            Some(ResourceIntent::Restore { .. })
                        )) =>
            {
                (rev + 1, created, c, p)
            }
            _ => return Ok(Reply::Error(ResourceError::Conflict)),
        };
        if claim.is_some() && active_claim != claim.map(|c| c.to_string()) {
            return Ok(Reply::Error(ResourceError::Conflict));
        }
        let trash = matches!(
            command.as_ref().map(|c| &c.intent),
            Some(ResourceIntent::Trash { .. })
        );
        let stop = trash
            || w.outcome.effects.contains(&TaskEffect::StopSessions)
            || matches!(
                command.as_ref().map(|c| &c.intent),
                Some(ResourceIntent::StopAgent { .. })
            );
        if let Some(pending) = pending.as_deref() {
            settled_stop = (!start).then_some(true);
            let existing: zephium_core::ports::store::PendingTaskStop = decode(pending)?;
            if command.as_ref().map(json).transpose()? != Some(json(&existing.command)?)
                || json(&answer)? != json(&existing.answer)?
            {
                return Ok(Reply::Error(ResourceError::Conflict));
            }
        }
        let answered_item = if let Some(a) = &answer {
            use zephium_core::inbox::{InboxEffect, InboxKind};
            let Reply::InboxItem(item) = inbox::run(tx, SystemStoreCall::GetInbox { id: a.item })?
            else {
                return Ok(Reply::Error(ResourceError::Conflict));
            };
            if item.generation != a.generation.to_string() {
                return Ok(Reply::Error(ResourceError::Conflict));
            }
            let Some(choice) = item.options.iter().find(|o| o.id == a.option) else {
                return Ok(Reply::Error(ResourceError::Invalid));
            };
            let target = w.outcome.next.id;
            let matches = match (&choice.effect, a.selected_task) {
                (InboxEffect::MakeTaskFromUpdate, Some(task)) => {
                    item.kind == InboxKind::Update
                        && item.task.is_none()
                        && task == target
                        && w.expected.is_some()
                }
                (InboxEffect::MakeTaskFromUpdate, None) => {
                    item.kind == InboxKind::Update && item.task.is_none() && w.expected.is_none()
                }
                (InboxEffect::LinkUpdateTo { task }, None) => {
                    item.kind == InboxKind::Update
                        && item.task.is_none()
                        && *task == target
                        && w.expected.is_some()
                }
                (_, None) => item.task == Some(target),
                _ => false,
            };
            if !matches {
                return Ok(Reply::Error(ResourceError::Conflict));
            }
            Some((choice.effect.clone(), item.area, item.detail.clone(), a))
        } else {
            None
        };
        if stop && (active_claim.is_some() || tx.query_row("SELECT EXISTS(SELECT 1 FROM agent_sessions WHERE home_task=?1 AND json_extract(state,'$.kind') NOT IN ('stopped','failed'))",[&id],|r|r.get::<_,bool>(0))?) {
            let Some(cmd)=&command else {return Ok(Reply::Error(ResourceError::Invalid))};
            let deferred = ResourceResponse::Deferred { operation:request_id };
            if pending.is_some(){return Ok(Reply::Resource(Box::new(deferred)));}
            let stop=zephium_core::ports::store::PendingTaskStop{command:cmd.clone(),answer};
            tx.execute("UPDATE user_resources SET stop_request=?2,task_pickup_ms=NULL,pickup_request=NULL,pickup_claim=NULL WHERE id=?1",params![id,json(&stop)?])?;
            return Ok(Reply::Committed(Box::new(deferred),vec![]));
        }
        let mut resume = None;
        if let Some((effect, area, detail, a)) = answered_item {
            use zephium_core::inbox::InboxEffect;
            match &effect {
                InboxEffect::ResumeAgent { session, .. } => {
                    resume = Some(session.clone());
                }
                InboxEffect::TrustFolderAndStart { folder, .. } => {
                    let Some(area) = area else {
                        return Ok(Reply::Error(ResourceError::Conflict));
                    };
                    let settings = areas::settings(tx, area)?;
                    if !settings
                        .connections
                        .folders
                        .iter()
                        .any(|f| f.id == *folder && f.path == detail)
                    {
                        return Ok(Reply::Error(ResourceError::Conflict));
                    }
                    tx.execute("INSERT OR IGNORE INTO agent_folder_trust VALUES(?1,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",[&detail])?;
                }
                _ => {}
            }
            tx.execute("UPDATE inbox_items SET state='answered',closed_ms=?2,task=?3,revision=revision+1 WHERE id=?1",params![a.item.to_string(),now_ms(),id])?;
        }
        let record = match save_record(
            tx,
            profile,
            false,
            Write {
                id: id.clone(),
                draft: w.outcome.next.draft,
                log_created: false,
                created,
                revision: rev,
                now: now_secs(),
                trashed: trash,
            },
        )? {
            Ok(r) => r,
            Err(e) => return Ok(Reply::Error(e)),
        };
        tx.execute(
            "UPDATE user_resources SET stop_request=NULL WHERE id=?1",
            [&id],
        )?;
        for entry in &w.outcome.activity {
            task_activity::append(tx, &id, entry)?;
            if matches!(
                entry.kind,
                ActivityKind::State {
                    to: TaskState::Done,
                    ..
                }
            ) {
                let actor = match entry.actor {
                    ActivityActor::System
                    | ActivityActor::Agent { .. }
                    | ActivityActor::LegacyAgent => "agent",
                    ActivityActor::GitHub { .. } => "github",
                    ActivityActor::You => "you",
                };
                tx.execute(
                    "UPDATE user_resources SET task_done_by=?2 WHERE id=?1",
                    params![id, actor],
                )?;
            }
        }
        for effect in w.outcome.effects {
            match effect {
                TaskEffect::Event(e) => events.push(e),
                TaskEffect::ScheduleReminders => {
                    tx.execute(
                        "UPDATE user_resources SET task_reminder_ms=?2 WHERE id=?1",
                        params![id, w.reminder],
                    )?;
                }
                TaskEffect::ReschedulePickup { at } => {
                    tx.execute("UPDATE user_resources SET task_pickup_ms=?2,pickup_claim=NULL WHERE id=?1 AND (task_pickup_ms IS NOT NULL OR pickup_claim IS NOT NULL)",params![id,at])?;
                }
                TaskEffect::Disarm | TaskEffect::ArmPickup { .. } | TaskEffect::StartSession => {
                    let at = match effect {
                        TaskEffect::ArmPickup { at } => Some(at),
                        TaskEffect::StartSession => Some(now_ms()),
                        _ => None,
                    };
                    tx.execute("UPDATE user_resources SET pickup_request=?4,task_pickup_ms=?2,pickup_claim=NULL,pickup_retries=0,pickup_resume=?3 WHERE id=?1",params![id,at,resume,(start && at.is_some()).then_some(&request_id)])?;
                }
                TaskEffect::StopSessions => {}
                TaskEffect::ResolveInbox { .. } => {
                    tx.execute("UPDATE inbox_items SET state='expired',revision=revision+1,closed_ms=?2 WHERE task=?1 AND state='open' AND kind='needs_you'",params![id,now_ms()])?;
                }
                TaskEffect::CreateInbox(draft) => {
                    if !draft.durable() || draft.task.map(|t| t.to_string()).as_ref() != Some(&id) {
                        return Ok(Reply::Error(ResourceError::Invalid));
                    }
                    let dedupe = if draft.kind == zephium_core::inbox::InboxKind::NeedsYou {
                        let key = if draft.reason
                            == Some(zephium_core::inbox::InboxReason::ReviewFinished)
                        {
                            format!("system:{id}:review")
                        } else {
                            let reason = Sha256::digest(
                                json(&(&draft.options, &draft.title, &draft.detail))?.as_bytes(),
                            );
                            format!("system:{id}:{reason:x}")
                        };
                        tx.execute(
                            "UPDATE inbox_items SET dedupe=NULL WHERE dedupe=?1 AND state!='open'",
                            [&key],
                        )?;
                        Some(key)
                    } else if draft.kind == zephium_core::inbox::InboxKind::Result {
                        result_key.clone()
                    } else {
                        None
                    };
                    match inbox::run(tx, SystemStoreCall::CreateInbox { draft, dedupe })? {
                        Reply::InboxItem(item) => events.push(SystemEvent::InboxCreated {
                            item: item.id,
                            item_kind: item.body.kind,
                        }),
                        other => return Ok(other),
                    }
                }
                TaskEffect::AddLink(link) => {
                    match task_links::add(tx, &id, &link.target, Some(&link.title)) {
                        Ok(Ok(_)) => {}
                        Ok(Err(e)) => return Ok(Reply::Error(e)),
                        Err(rusqlite::Error::SqliteFailure(e, _))
                            if e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
                        {
                            return Ok(Reply::Error(ResourceError::Conflict))
                        }
                        Err(e) => return Err(e),
                    }
                }
                TaskEffect::RemoveLink(link) => {
                    if tx.execute(
                        "DELETE FROM task_links WHERE task=?1 AND id=?2",
                        params![id, link.to_string()],
                    )? == 0
                    {
                        return Ok(Reply::Error(ResourceError::NotFound));
                    }
                }
                TaskEffect::CreateSubtask(child) => {
                    if let Err(e) = save_record(
                        tx,
                        profile,
                        false,
                        Write {
                            id: ResourceId::generate().to_string(),
                            draft: *child,
                            revision: 1,
                            log_created: true,
                            created: now_secs(),
                            now: now_secs(),
                            trashed: false,
                        },
                    )? {
                        return Ok(Reply::Error(e));
                    }
                }
                TaskEffect::GithubWrite { field } => {
                    use zephium_core::github::{GithubField, GithubKind};
                    let value = match field {
                        GithubField::Title => record.draft.title.as_str(),
                        GithubField::State => {
                            if matches!(
                                &record.draft.content,
                                ResourceContent::Task {
                                    completed: true,
                                    ..
                                }
                            ) {
                                "closed"
                            } else {
                                "open"
                            }
                        }
                        GithubField::Comment => w
                            .outcome
                            .activity
                            .iter()
                            .find_map(|a| match &a.kind {
                                ActivityKind::Comment { text, .. } => Some(text.as_str()),
                                _ => None,
                            })
                            .ok_or(rusqlite::Error::InvalidQuery)?,
                    };
                    for link in github::links(tx, &id)? {
                        if field != GithubField::State || link.item.kind == GithubKind::Issue {
                            github::enqueue(tx, &link.id, field, value, now_ms())?;
                        }
                    }
                }
            }
        }
        if trash {
            tx.execute("UPDATE user_resources SET task_pickup_ms=NULL,pickup_claim=NULL,task_reminder_ms=NULL WHERE id=?1",[&id])?;
            tx.execute("UPDATE inbox_items SET state='expired',revision=revision+1,closed_ms=?2 WHERE task=?1 AND state='open'",params![id,now_ms()])?;
        }
        records.push(record);
    }
    let first = &records[0];
    if let Some(cmd) = &command {
        let ids: Vec<_> = records.iter().map(|r| &r.id).collect();
        tx.execute("INSERT INTO user_resource_receipts(request_id,digest,resource_id,revision,retained,batch_ids,operation_applied,operation_pending) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![request_id,digest(cmd)?,first.id,first.revision,first.revision=="1",batch.then(||json(&ids)).transpose()?,settled_stop,settled_stop.is_some()])?;
    }
    let response = if start {
        ResourceResponse::Deferred {
            operation: request_id,
        }
    } else if batch {
        ResourceResponse::TasksCreated {
            request_id,
            records,
        }
    } else {
        ResourceResponse::Applied {
            request_id,
            applied_revision: first.revision.clone(),
            record: records.pop().unwrap(),
        }
    };
    Ok(Reply::Committed(Box::new(response), events))
}
