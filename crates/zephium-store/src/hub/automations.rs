use super::{
    inbox,
    resources::{decode, json, parse, tag},
};
use rusqlite::{params, Connection, OptionalExtension, Result};
use zephium_core::{
    automations::{port::*, *},
    ids::{ResourceId, SpaceId},
    inbox::{
        AnswerClass, InboxDraft, InboxEffect, InboxKind, InboxOption, InboxSource, OptionLabel,
        Tone,
    },
    ports::store::{SystemStoreCall, SystemStoreReply},
};

const _: [(); MAX_AUTOMATIONS] = [(); 64];
const _: [(); MAX_RUNS] = [(); 200];

fn refused(error: AutomationRefusal) -> Response {
    Response::User(AutomationReply::Error { error })
}
pub(super) fn record(db: &Connection, id: ResourceId) -> Result<Option<Automation>> {
    db.query_row(
        "SELECT body,area,desk,revision FROM automations WHERE id=?1",
        [id.to_string()],
        |r| {
            let a: Automation = decode(r.get_ref(0)?.as_str()?)?;
            let AutomationRecipe::V1 { desk, .. } = a.draft.recipe;
            if a.id != id
                || !a.draft.validate()
                || a.area != parse(r.get(1)?)?
                || desk != parse(r.get(2)?)?
                || a.revision != r.get::<_, u32>(3)?
            {
                return Err(rusqlite::Error::InvalidQuery);
            }
            Ok(a)
        },
    )
    .optional()
}

fn desk_matches(db: &Connection, area: SpaceId, draft: &AutomationDraft) -> Result<bool> {
    let AutomationRecipe::V1 { desk, .. } = &draft.recipe;
    let found: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_environments WHERE id=?1 AND space_id=?2 AND indexed=1)",
        params![desk.to_string(), area.to_string()],
        |r| r.get(0),
    )?;
    if let AutomationTrigger::V1(TriggerV1::TaskDue { task }) = draft.trigger {
        return Ok(found && db.query_row("SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1 AND kind='task' AND task_area=?2 AND trashed=0 AND task_unreadable=0)",params![task.to_string(),area.to_string()],|r|r.get(0))?);
    }
    Ok(found)
}

fn queue(db: &Connection, id: ResourceId, now: i64) -> Result<AutomationRun> {
    let run = AutomationRun {
        id: ResourceId::generate(),
        automation: id,
        started_at: now,
        finished_at: None,
        status: AutomationStatus::Queued,
        summary: AutomationSummary::Pending,
        result_version: None,
        diff: None,
        error: None,
    };
    db.execute(
        "INSERT INTO automation_runs(id,automation,status,body) VALUES(?1,?2,'queued',?3)",
        params![run.id.to_string(), id.to_string(), json(&run)?],
    )?;
    Ok(run)
}

fn active(db: &Connection, id: ResourceId) -> Result<Option<AutomationRun>> {
    db.query_row(
        "SELECT body FROM automation_runs WHERE automation=?1 AND status IN ('queued','running','waiting_on_you')",
        [id.to_string()],
        |r| decode(r.get_ref(0)?.as_str()?),
    )
    .optional()
}

fn interrupt(db: &Connection, id: Option<ResourceId>, now: i64) -> Result<()> {
    db.execute("UPDATE automation_runs SET pending=NULL,status='failed',body=json_set(body,'$.status','failed','$.error','interrupted','$.summary',json_object('kind','refused','reason','interrupted'),'$.finished_at',CAST(max(?2,CAST(json_extract(body,'$.started_at') AS INTEGER)) AS TEXT)) WHERE (?1 IS NULL OR automation=?1) AND (status='running' OR (?1 IS NOT NULL AND status IN ('queued','waiting_on_you')))",params![id.map(|id|id.to_string()),now])?;
    Ok(())
}

fn page<T: serde::de::DeserializeOwned>(
    rows: &mut rusqlite::Rows,
) -> Result<(Vec<T>, Option<ResourceId>)> {
    let mut items = Vec::new();
    let mut last = None;
    let mut bytes = 0;
    while let Some(row) = rows.next()? {
        let body = row.get_ref(1)?.as_str()?;
        bytes += body.len() + 1;
        if !items.is_empty() && (bytes > 61000 || items.len() == 32) {
            return Ok((items, last));
        }
        last = Some(parse(row.get(0)?)?);
        items.push(decode(body)?);
    }
    Ok((items, None))
}

fn user(db: &Connection, area: SpaceId, call: AutomationCall, now: i64) -> Result<Response> {
    use AutomationCall::*;
    let id = match call {
        List { after } => {
            let mut s = db.prepare_cached(
                "SELECT id,body FROM automations WHERE area=?1 AND id>?2 ORDER BY id LIMIT 33",
            )?;
            let (items, next) = page(&mut s.query(params![
                area.to_string(),
                after.map(|s| s.to_string()).unwrap_or_default()
            ])?)?;
            let mut newest = db.prepare_cached(
                "SELECT body FROM automation_runs WHERE automation=?1 ORDER BY rowid DESC LIMIT 1",
            )?;
            let times = items
                .iter()
                .map(|a: &Automation| {
                    let last_run = newest
                        .query_row([a.id.to_string()], |r| r.get::<_, String>(0))
                        .optional()?
                        .map(|body| decode::<AutomationRun>(&body))
                        .transpose()?
                        .map(|run| AutomationRun { diff: None, ..run });
                    Ok(AutomationTimes {
                        automation: a.id,
                        last_run,
                        next_run: None,
                    })
                })
                .collect::<rusqlite::Result<Vec<_>>>()?;
            return Ok(Response::User(AutomationReply::List { items, next, times }));
        }
        Create { draft } => {
            if !desk_matches(db, area, &draft)? {
                return Ok(refused(AutomationRefusal::NotFound));
            }
            let AutomationRecipe::V1 { desk, .. } = draft.recipe;
            let a = Automation {
                id: ResourceId::generate(),
                area,
                owner: None,
                draft,
                output: ResourceId::generate(),
                revision: 1,
                created_at: now,
                updated_at: now,
            };
            db.execute("INSERT INTO automations(id,area,desk,revision,body,cursor_ms,grant_hash) VALUES(?1,?2,?3,1,?4,?5,?6)",params![a.id.to_string(),area.to_string(),desk.to_string(),json(&a)?,now,a.draft.enabled.then(||a.grant_digest())])?;
            return Ok(Response::User(AutomationReply::Saved { automation: a }));
        }
        Update { id, .. }
        | SetEnabled { id, .. }
        | Delete { id, .. }
        | RunNow { id }
        | Runs { id, .. }
        | Result { id, .. } => id,
    };
    let Some(mut a) = record(db, id)?.filter(|a| a.area == area) else {
        return Ok(refused(AutomationRefusal::NotFound));
    };
    match call {
        Update { revision, .. } | SetEnabled { revision, .. } | Delete { revision, .. }
            if revision != a.revision =>
        {
            return Ok(refused(AutomationRefusal::Conflict))
        }
        _ => {}
    }
    let reply = match call {
        Delete { .. } => {
            db.execute("DELETE FROM automations WHERE id=?1", [id.to_string()])?;
            AutomationReply::Deleted
        }
        RunNow { .. } => {
            if let Err(e) = a.draft.runnable() {
                return Ok(refused(e));
            }
            if !desk_matches(db, area, &a.draft)? {
                return Ok(refused(AutomationRefusal::NotFound));
            }
            let run = match active(db, id)? {
                Some(run) => run,
                None => queue(db, id, now)?,
            };
            AutomationReply::Run { run }
        }
        Runs { before, .. } => {
            let mut s=db.prepare_cached("SELECT id,body FROM automation_runs WHERE automation=?1 AND (?2 IS NULL OR rowid<(SELECT rowid FROM automation_runs WHERE automation=?1 AND id=?2)) ORDER BY rowid DESC LIMIT 33")?;
            let (items, next) =
                page(&mut s.query(params![id.to_string(), before.map(|s| s.to_string())])?)?;
            AutomationReply::Runs { items, next }
        }
        Result { version, .. } => {
            let value=db.query_row("SELECT version,text,data FROM automation_versions WHERE automation=?1 AND version=coalesce(?2,(SELECT result_version FROM automations WHERE id=?1))",params![id.to_string(),version],|r|Ok(AutomationResult{object:a.output,version:r.get(0)?,text:r.get(1)?,data:r.get::<_,Option<String>>(2)?.as_deref().map(decode).transpose()?})).optional()?;
            AutomationReply::Result { value }
        }
        Update { .. } | SetEnabled { .. } => {
            let draft = match call {
                Update { draft, .. } if draft == a.draft => draft,
                Update { draft, .. } => AutomationDraft {
                    enabled: false,
                    ..draft
                },
                SetEnabled { enabled, .. } => AutomationDraft {
                    enabled,
                    ..a.draft.clone()
                },
                _ => unreachable!(),
            };
            if a.draft == draft {
                return Ok(Response::User(AutomationReply::Saved { automation: a }));
            }
            if (draft.enabled || draft.recipe != a.draft.recipe || draft.trigger != a.draft.trigger)
                && !desk_matches(db, area, &draft)?
            {
                return Ok(refused(AutomationRefusal::NotFound));
            }
            let reset = a.draft.trigger != draft.trigger;
            a.draft = draft;
            a.updated_at = now;
            a.revision = a
                .revision
                .checked_add(1)
                .ok_or(rusqlite::Error::InvalidQuery)?;
            let AutomationRecipe::V1 { desk, .. } = a.draft.recipe;
            interrupt(db, Some(id), now)?;
            close_waiting(db, id, now)?;
            db.execute("UPDATE automations SET body=?2,desk=?3,revision=?4,cursor_ms=?5,grant_hash=?7,retry_ms=0,failures=0,digest=CASE WHEN NOT ?6 THEN digest END,baseline=CASE WHEN NOT ?6 THEN baseline END WHERE id=?1",params![id.to_string(),json(&a)?,desk.to_string(),a.revision,now,reset,a.draft.enabled.then(||a.grant_digest())])?;
            AutomationReply::Saved { automation: a }
        }
        List { .. } | Create { .. } => unreachable!(),
    };
    Ok(Response::User(reply))
}

const CLOCKS:&str="SELECT a.id,a.revision,a.cursor_ms,a.retry_ms,r.id IS NOT NULL,json_extract(a.body,'$.draft.trigger'),t.due_date,coalesce(t.due_time,'00:00'),a.area FROM automations a
JOIN work_environments d ON d.id=a.desk AND d.space_id=a.area AND d.indexed=1
LEFT JOIN automation_runs r ON r.automation=a.id AND r.status='queued'
LEFT JOIN user_resources t ON t.id=json_extract(a.body,'$.draft.trigger.trigger.task') AND t.kind='task' AND t.task_area=a.area AND t.status NOT IN ('done','cancelled') AND t.trashed=0 AND t.task_unreadable=0
WHERE a.grant_hash IS NOT NULL AND NOT EXISTS(SELECT 1 FROM automation_runs w WHERE w.automation=a.id AND w.status IN ('waiting_on_you','running')) AND json_extract(a.body,'$.draft.enabled')=1 AND json_extract(a.body,'$.draft.location')='local'";

fn clock(r: &rusqlite::Row) -> Result<Clock> {
    let trigger: AutomationTrigger = decode(r.get_ref(5)?.as_str()?)?;
    let AutomationTrigger::V1(inner) = &trigger;
    if !inner.valid() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(Clock {
        area: parse(r.get(8)?)?,
        id: parse(r.get(0)?)?,
        revision: r.get(1)?,
        cursor: r.get(2)?,
        retry_at: r.get(3)?,
        queued: r.get(4)?,
        trigger,
        task_date: r.get::<_, Option<String>>(6)?.zip(r.get(7)?),
    })
}

fn close_waiting(db: &Connection, id: ResourceId, now: i64) -> Result<()> {
    db.execute("UPDATE inbox_items SET state=CASE WHEN state='open' THEN 'expired' ELSE state END,closed_ms=coalesce(closed_ms,?2),revision=revision+1,dedupe=NULL WHERE dedupe=?1",params![format!("automation-wait:{id}"),now])?;
    Ok(())
}

pub(super) fn answer_waiting(db: &Connection, item: &str, allow: bool, now: i64) -> Result<()> {
    let waiting = db.query_row("SELECT r.body FROM inbox_items i JOIN automation_runs r ON r.id=json_extract(i.body,'$.reason.run') AND i.dedupe='automation-wait:'||r.automation WHERE i.id=?1 AND r.status='waiting_on_you' AND r.pending IS NOT NULL",[item],|r|decode::<AutomationRun>(r.get_ref(0)?.as_str()?)).optional()?;
    let Some(mut run) = waiting else {
        return Ok(());
    };
    if allow {
        run.status = AutomationStatus::Queued;
        run.summary = AutomationSummary::Pending;
        run.error = None;
    } else {
        run.status = AutomationStatus::Cancelled;
        run.error = Some(AutomationRefusal::Denied);
        run.summary = AutomationSummary::Refused {
            reason: AutomationRefusal::Denied,
        };
        run.finished_at = Some(now.max(run.started_at));
    }
    db.execute("UPDATE automation_runs SET status=?2,body=?3,pending=CASE WHEN ?4 THEN pending END WHERE id=?1",params![run.id.to_string(),tag(run.status)?,json(&run)?,allow])?;
    db.execute("UPDATE inbox_items SET dedupe=NULL WHERE id=?1", [item])?;
    Ok(())
}

fn finish(
    db: &Connection,
    a: &Automation,
    mut run: AutomationRun,
    outcome: Completion,
    elapsed_ms: u64,
    now: i64,
) -> Result<Response> {
    let id = a.id.to_string();
    let (version, previous, failures, previous_data): (u32, Option<String>, u8, Option<String>) = db.query_row(
        "SELECT a.result_version,v.text,a.failures,v.data FROM automations a LEFT JOIN automation_versions v ON v.automation=a.id AND v.version=a.result_version WHERE a.id=?1",
        [&id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let data = outcome.data.as_ref().map(json).transpose()?;
    let result_diff = outcome
        .output
        .as_deref()
        .and_then(|text| difference(previous.as_deref().unwrap_or(""), text, 0));
    let changed = outcome.output.is_some() && (result_diff.is_some() || data != previous_data);
    let notify_result = result_diff.is_some() || (changed && outcome.output == previous);
    let version = version
        .checked_add(u32::from(changed))
        .ok_or(rusqlite::Error::InvalidQuery)?;
    run.status = outcome.status();
    run.error = outcome.error;
    run.diff = result_diff.or(outcome.diff);
    run.finished_at =
        (run.status != AutomationStatus::WaitingOnYou).then(|| now.max(run.started_at));
    let excerpt: String = outcome
        .output
        .as_deref()
        .unwrap_or_default()
        .chars()
        .take(240)
        .collect();
    run.summary = match (&outcome.output, run.error) {
        (_, Some(reason)) => AutomationSummary::Refused { reason },
        (Some(_), None) => AutomationSummary::Output {
            excerpt: excerpt.clone(),
        },
        _ if outcome.sample.is_some() => AutomationSummary::BaselineEstablished,
        _ => AutomationSummary::NoChange,
    };
    run.result_version = outcome.output.as_ref().map(|_| version);
    let failures = if run.status == AutomationStatus::Failed {
        failures.saturating_add(1).min(10)
    } else {
        0
    };
    let retry = if failures == 0 {
        0
    } else {
        now.saturating_add((60_000i64 << (failures - 1)).min(86_400_000))
    };
    db.execute("UPDATE automations SET baseline=coalesce(?2,baseline),digest=coalesce(?6,digest),result_version=?3,failures=?4,retry_ms=?5,result_grant=CASE WHEN ?7 THEN grant_hash ELSE result_grant END WHERE id=?1",params![id,outcome.sample.as_ref().map(PageSample::text),version,failures,retry,outcome.sample.as_ref().map(PageSample::digest),outcome.output.is_some()])?;
    if changed {
        db.execute(
            "INSERT INTO automation_versions(automation,version,text,data) VALUES(?1,?2,?3,?4)",
            params![id, version, outcome.output, data],
        )?;
    }
    db.execute(
        "UPDATE automation_runs SET body=?2,status=?3,output_version=?4,pending=?5,remaining_ms=max(0,remaining_ms-?6) WHERE id=?1",
        params![
            run.id.to_string(),
            json(&run)?,
            tag(run.status)?,
            run.result_version,
            outcome.pending.as_ref().map(json).transpose()?,
            elapsed_ms.min(MAX_RUN_SECONDS*1000),
        ],
    )?;
    let waiting = run.status == AutomationStatus::WaitingOnYou;
    let existed: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM inbox_items WHERE dedupe=?1)",
        [format!("automation-wait:{}", a.id)],
        |r| r.get(0),
    )?;
    if !waiting && existed {
        close_waiting(db, a.id, now)?;
    }
    if notify_result || (waiting && !existed) {
        let draft = InboxDraft {
            kind: if waiting {
                InboxKind::NeedsYou
            } else {
                InboxKind::Result
            },
            area: Some(a.area),
            area_name: None,
            source: InboxSource::System,
            task: None,
            task_title: None,
            title: a.draft.name.clone(),
            detail: match &outcome.pending {
                Some(step) => format!(
                    "{} · {} · {}{}",
                    step.url,
                    step.verb,
                    step.label,
                    step.value
                        .as_ref()
                        .map_or_else(String::new, |v| format!(" · {v}"))
                ),
                None => excerpt,
            },
            reason: Some(zephium_core::inbox::InboxReason::AutomationRun {
                automation: a.id,
                run: run.id,
            }),
            untrusted: true,
            danger: waiting,
            options: {
                let mut options = vec![InboxOption {
                    id: if waiting { "deny" } else { "dismiss" }.into(),
                    label: if waiting {
                        OptionLabel::Deny
                    } else {
                        OptionLabel::Dismiss
                    },
                    tone: Tone::Neutral,
                    class: if waiting {
                        AnswerClass::Negate
                    } else {
                        AnswerClass::Neutral
                    },
                    once: true,
                    effect: InboxEffect::Dismiss,
                }];
                if waiting {
                    options.push(InboxOption {
                        id: "allow".into(),
                        label: OptionLabel::Allow,
                        tone: Tone::Danger,
                        class: AnswerClass::Affirm,
                        once: true,
                        effect: InboxEffect::AcceptResult,
                    });
                }
                options
            },
            recommendation: None,
            group: None,
            created_at: now,
            expires_at: None,
        };
        let dedupe = if waiting {
            format!("automation-wait:{}", a.id)
        } else {
            format!("automation-result:{}", run.id)
        };
        if !matches!(
            inbox::run(
                db,
                SystemStoreCall::CreateInbox {
                    draft: Box::new(draft),
                    dedupe: Some(dedupe)
                }
            )?,
            SystemStoreReply::InboxItem(_)
        ) {
            return Err(rusqlite::Error::InvalidQuery);
        }
    }
    Ok(Response::Settled {
        inbox: notify_result || waiting != existed,
        notify_result,
    })
}

pub(super) fn run(db: &Connection, op: Operation) -> Result<Response> {
    match op {
        Operation::User { area, call } => user(db, area, call, super::now_ms()),
        Operation::Baseline {
            area,
            id,
            revision,
            run,
        } => {
            let value=db.query_row("SELECT baseline FROM automations a JOIN automation_runs r ON r.automation=a.id WHERE a.id=?1 AND a.revision=?2 AND r.id=?3 AND r.status='running' AND a.area=?4",params![id.to_string(),revision,run.to_string(),area.to_string()],|r|r.get(0)).optional()?;
            Ok(value.map_or_else(|| refused(AutomationRefusal::Conflict), Response::Baseline))
        }
        Operation::DraftDesk { area } => {
            let desk = db.query_row("SELECT d.id FROM work_environments d LEFT JOIN work_environment_selection s ON s.space_id=d.space_id AND s.environment_id=d.id WHERE d.space_id=?1 AND d.indexed=1 ORDER BY s.environment_id IS NULL,d.id LIMIT 1", [area.to_string()], |r| parse(r.get(0)?)).optional()?;
            Ok(desk.map_or_else(|| refused(AutomationRefusal::NotFound), Response::Desk))
        }
        Operation::Check {
            area,
            authority,
            read,
        } => {
            let zephium_core::work::runtime::WorkExecutionAuthorization::Automation { id, grant } =
                authority.kind
            else {
                return Ok(refused(AutomationRefusal::GrantRequired));
            };
            let run = authority.run;
            let revision = authority.revision;
            let current: Option<u8> = db.query_row("SELECT r.pages FROM automation_runs r JOIN automations a ON a.id=r.automation JOIN work_environments d ON d.id=a.desk AND d.space_id=a.area AND d.indexed=1 WHERE a.id=?1 AND a.area=?2 AND a.revision=?3 AND a.grant_hash=?4 AND r.id=?5 AND r.status='running'",
                params![id.to_string(),area.to_string(),revision,grant,run.to_string()], |r|r.get(0)).optional()?;
            match current {
                None => Ok(refused(AutomationRefusal::Interrupted)),
                Some(n) if read && n >= MAX_RUN_PAGES => Ok(refused(AutomationRefusal::Capacity)),
                Some(_) => {
                    if read {
                        db.execute(
                            "UPDATE automation_runs SET pages=pages+1 WHERE id=?1",
                            [run.to_string()],
                        )?;
                    }
                    Ok(Response::Applied)
                }
            }
        }
        Operation::Recover => {
            interrupt(db, None, super::now_ms())?;
            Ok(Response::Applied)
        }
        Operation::Clocks => Ok(Response::Clocks(
            db.prepare_cached(CLOCKS)?
                .query_map([], clock)?
                .collect::<Result<_>>()?,
        )),
        Operation::Claim {
            area,
            id,
            revision,
            cursor,
            now,
            task_date,
        } => {
            let current = db
                .query_row(&format!("{CLOCKS} AND a.id=?1"), [id.to_string()], clock)
                .optional()?;
            if !current.is_some_and(|c| {
                c.area == area
                    && c.revision == revision
                    && c.cursor == cursor
                    && (c.queued || c.task_date == task_date)
            }) {
                return Ok(refused(AutomationRefusal::Conflict));
            }
            let a = record(db, id)?.ok_or(rusqlite::Error::InvalidQuery)?;
            if let Err(e) = a.draft.runnable() {
                return Ok(refused(e));
            }
            let mut run = match active(db, id)? {
                Some(r) if r.status == AutomationStatus::Queued => r,
                Some(_) => return Ok(refused(AutomationRefusal::Conflict)),
                None => queue(db, id, now)?,
            };
            let grant = a.grant_digest();
            let stored: Option<[u8; 32]> = db.query_row(
                "SELECT grant_hash FROM automations WHERE id=?1",
                [id.to_string()],
                |r| r.get(0),
            )?;
            if stored != Some(grant) {
                interrupt(db, Some(id), now)?;
                close_waiting(db, id, now)?;
                db.execute("UPDATE automations SET grant_hash=NULL,body=json_set(body,'$.draft.enabled',json('false')) WHERE id=?1",[id.to_string()])?;
                return Ok(refused(AutomationRefusal::GrantRequired));
            }
            let (pending, remaining_ms): (Option<String>, u64) = db.query_row(
                "SELECT pending,remaining_ms FROM automation_runs WHERE id=?1",
                [run.id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let approved = pending.as_deref().map(decode::<PendingStep>).transpose()?;
            if approved.is_none() {
                run.started_at = now;
            }
            run.status = AutomationStatus::Running;
            db.execute(
                "UPDATE automation_runs SET status='running',body=?2,pending=NULL WHERE id=?1",
                params![run.id.to_string(), json(&run)?],
            )?;
            db.execute(
                "UPDATE automations SET cursor_ms=?2 WHERE id=?1",
                params![id.to_string(), now.max(cursor)],
            )?;
            let (baseline, previous_output) = db.query_row(
                "SELECT a.digest,v.text FROM automations a LEFT JOIN automation_versions v ON v.automation=a.id AND v.version=a.result_version AND a.result_grant=a.grant_hash WHERE a.id=?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Ok(Response::Attempt(Attempt {
                authority: RunAuthority {
                    kind: zephium_core::work::runtime::WorkExecutionAuthorization::Automation {
                        id,
                        grant,
                    },
                    run: run.id,
                    revision,
                },
                approved: approved.map(Box::new),
                remaining_ms,
                automation: Box::new(a),
                run,
                baseline,
                previous_output,
            }))
        }
        Operation::Finish {
            area,
            id,
            revision,
            run,
            outcome,
            elapsed_ms,
            now,
        } => {
            let Some(a) = record(db, id)?.filter(|a| a.area == area && a.revision == revision)
            else {
                return Ok(refused(AutomationRefusal::Conflict));
            };
            let Some(r) =
                active(db, id)?.filter(|r| r.id == run && r.status == AutomationStatus::Running)
            else {
                return Ok(refused(AutomationRefusal::Conflict));
            };
            finish(db, &a, r, *outcome, elapsed_ms, now)
        }
    }
}

#[cfg(test)]
mod tests;
