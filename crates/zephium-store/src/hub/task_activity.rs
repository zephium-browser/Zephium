use super::{resources::*, *};
use zephium_core::resources::*;

pub(super) fn created(
    db: &Connection,
    task: &str,
    seconds: i64,
    origin: &TaskOrigin,
) -> rusqlite::Result<()> {
    let actor = match origin {
        TaskOrigin::You | TaskOrigin::Capture => ActivityActor::You,
        TaskOrigin::Agent {
            session: Some(session),
        } => db
            .query_row(
                "SELECT provider FROM agent_sessions WHERE id=?1",
                [session],
                |row| {
                    Ok(ActivityActor::Agent {
                        session: session.clone(),
                        provider: parse(row.get(0)?)?,
                    })
                },
            )
            .optional()?
            .unwrap_or(ActivityActor::LegacyAgent),
        TaskOrigin::Agent { session: None } => ActivityActor::LegacyAgent,
        _ => ActivityActor::System,
    };
    append(
        db,
        task,
        &ActivityEntry {
            at: seconds.saturating_mul(1000),
            actor,
            kind: ActivityKind::Created {
                origin: origin.clone(),
            },
        },
    )
}

pub(super) fn append(db: &Connection, task: &str, entry: &ActivityEntry) -> rusqlite::Result<()> {
    let actor = serde_json::to_value(&entry.actor).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let kind = serde_json::to_value(&entry.kind).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let actor_tag = match entry.actor {
        ActivityActor::LegacyAgent => Some("agent"),
        _ => actor["kind"].as_str(),
    };
    db.execute(
        "INSERT INTO task_activity(task,at_ms,actor,actor_ref,kind,body) VALUES(?1,?2,?3,?4,?5,?6)",
        params![
            task,
            entry.at,
            actor_tag,
            actor["session"].as_str().or(actor["login"].as_str()),
            kind["kind"].as_str(),
            json(entry)?
        ],
    )?;
    Ok(())
}

pub(super) fn page(
    db: &Connection,
    task: &str,
    before: Option<&str>,
    limit: u16,
) -> rusqlite::Result<ResourceResponse> {
    let error = |error| Ok(ResourceResponse::Error { error });
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1 AND kind='task')",
        [task],
        |r| r.get::<_, bool>(0),
    )? {
        return error(ResourceError::NotFound);
    }
    let (at, id) = match before {
        None => (i64::MAX, i64::MAX),
        Some(cursor) => match decode::<(String, i64, i64)>(cursor) {
            Ok((t, at, id)) if t == task => (at, id),
            _ => return error(ResourceError::Invalid),
        },
    };
    let mut stmt=db.prepare_cached("SELECT at_ms,id,body FROM task_activity WHERE task=?1 AND (at_ms,id)<(?2,?3) ORDER BY at_ms DESC,id DESC LIMIT ?4")?;
    let mut rows = stmt.query(params![task, at, id, limit + 1])?;
    let mut entries = Vec::new();
    let mut last = None;
    let mut before = None;
    let mut bytes = 0;
    while let Some(r) = rows.next()? {
        let body = r.get_ref(2)?.as_str()?;
        bytes += body.len() + 1;
        if entries.len() == usize::from(limit) || bytes > 62000 {
            before = Some(json(&last)?);
            break;
        }
        entries.push(decode(body)?);
        last = Some((task, r.get::<_, i64>(0)?, r.get::<_, i64>(1)?));
    }
    Ok(ResourceResponse::TaskActivity {
        page: ActivityPage { entries, before },
    })
}

pub(super) fn changes(
    db: &Connection,
    task: &str,
    old: &ResourceDraft,
    new: &ResourceDraft,
) -> rusqlite::Result<()> {
    let (ResourceContent::Task { status: from, .. }, ResourceContent::Task { status: to, .. }) =
        (&old.content, &new.content)
    else {
        return Ok(());
    };
    let at = now_ms();
    let log = |kind| {
        append(
            db,
            task,
            &ActivityEntry {
                at,
                actor: ActivityActor::You,
                kind,
            },
        )
    };
    if from != to {
        log(ActivityKind::State {
            from: *from,
            to: *to,
        })?
    }
    if old.title != new.title {
        log(ActivityKind::Field {
            field: FieldName::Title,
            before: None,
            after: None,
        })?
    }
    for field in [
        FieldName::Description,
        FieldName::Schedule,
        FieldName::Deadline,
        FieldName::Duration,
        FieldName::Home,
        FieldName::Owner,
        FieldName::Next,
        FieldName::Repeat,
        FieldName::Reminders,
        FieldName::Priority,
        FieldName::Steps,
        FieldName::Pinned,
        FieldName::Position,
    ] {
        let before = field.value(old);
        let after = field.value(new);
        let changed = match (&old.content, &new.content, field) {
            (
                ResourceContent::Task { description: a, .. },
                ResourceContent::Task { description: b, .. },
                FieldName::Description,
            ) => a != b,
            (
                ResourceContent::Task { details: a, .. },
                ResourceContent::Task { details: b, .. },
                FieldName::Steps,
            ) => a.steps != b.steps,
            _ => before != after,
        };
        if changed {
            log(ActivityKind::Field {
                field,
                before,
                after,
            })?
        }
    }
    Ok(())
}
