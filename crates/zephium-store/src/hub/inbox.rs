use super::{
    resources::{decode, json, parse, tag},
    *,
};
use zephium_core::{
    ids::ResourceId,
    inbox::*,
    ports::store::{InboxClose, SystemStoreCall as Call, SystemStoreReply as Reply},
    resources::ResourceError,
};

const COLUMNS: &str = "id,revision,body,area,task";
fn item(r: &rusqlite::Row) -> rusqlite::Result<InboxItem> {
    let mut body: InboxDraft = decode(r.get_ref(2)?.as_str()?)?;
    let area = r.get::<_, Option<String>>(3)?.map(parse).transpose()?;
    if body.area != area {
        body.area = area;
        body.area_name = None;
    }
    body.task = r.get::<_, Option<String>>(4)?.map(parse).transpose()?;
    let item = InboxItem {
        id: InboxId::Durable(parse(r.get(0)?)?),
        generation: r.get::<_, u64>(1)?.to_string(),
        body,
    };
    if !item.validate() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(item)
}
fn get(db: &Connection, id: &str) -> rusqlite::Result<Reply> {
    let result = db.query_row(&format!("SELECT {COLUMNS} FROM inbox_items WHERE id=?1 AND state='open' AND (expires_ms IS NULL OR expires_ms>?2)"), params![id, now_ms()], item).optional()?;
    Ok(result.map_or(Reply::Error(ResourceError::NotFound), |v| {
        Reply::InboxItem(Box::new(v))
    }))
}

pub(super) fn run(db: &Connection, call: Call) -> rusqlite::Result<Reply> {
    match call {
        Call::GetInbox { id } => get(db, &id.to_string()),
        Call::CreateInbox { draft, dedupe } => {
            if let Some(id) = db.query_row("SELECT id FROM inbox_items WHERE dedupe=?1", [&dedupe], |r| r.get::<_, String>(0)).optional()? {
                return get(db, &id);
            }
            if draft.expires_at.is_some_and(|at| at <= now_ms()) {
                return Ok(Reply::Error(ResourceError::Invalid));
            }
            if let Some(task) = draft.task
                && !db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM user_resources WHERE kind='task' AND id=?1)",
                    [task.to_string()],
                    |r| r.get(0),
                )?
            {
                return Ok(Reply::Error(ResourceError::NotFound));
            }
            let body = json(&draft)?;
            let group = draft.group.as_ref().map(json).transpose()?;
            if body.len() > 16384 || group.as_ref().is_some_and(|s| s.len() > 256) {
                return Ok(Reply::Error(ResourceError::Invalid));
            }
            let id = ResourceId::generate().to_string();
            let insert=||db.execute("INSERT INTO inbox_items(id,revision,kind,area,task,body,group_key,dedupe,state,created_ms,expires_ms) VALUES(?1,1,?2,?3,?4,?5,?6,?7,'open',?8,?9)", params![id, tag(draft.kind)?, draft.area.map(|v| v.to_string()), draft.task.map(|v| v.to_string()), body, group, dedupe, draft.created_at, draft.expires_at]);
            match insert() {
                Err(rusqlite::Error::SqliteFailure(_,Some(ref message))) if message=="inbox capacity" => {
                    db.execute("UPDATE inbox_items SET state='expired',closed_ms=?1,revision=revision+1 WHERE id=(SELECT id FROM inbox_items WHERE kind='update' AND state='open' ORDER BY created_ms,id LIMIT 1)",[now_ms()])?;
                    insert()?;
                }
                result=>{result?;}
            }
            get(db, &id)
        }
        Call::CloseInbox { id, expected_revision, state } => {
            let id = id.to_string();
            let state = match state {
                InboxClose::Answered => "answered",
                InboxClose::Dismissed => "dismissed",
                InboxClose::Expired => "expired",
            };
            if db.execute("UPDATE inbox_items SET revision=revision+1,closed_ms=?4,state=?3 WHERE id=?1 AND revision=?2 AND state='open' AND (?3='expired' OR expires_ms IS NULL OR expires_ms>?4)", params![id, expected_revision, state, now_ms()])? == 1 {
                super::automations::answer_waiting(db, &id, state == "answered", now_ms())?;
                return Ok(Reply::Applied);
            }
            Ok(Reply::Error(if db.query_row("SELECT EXISTS(SELECT 1 FROM inbox_items WHERE id=?1)", [id], |r| r.get(0))? { ResourceError::Conflict } else { ResourceError::NotFound }))
        }
        Call::InboxCounts => db.query_row("SELECT count(*) FILTER(WHERE kind='needs_you'),count(*) FILTER(WHERE kind='result'),count(*) FILTER(WHERE kind='update'),(SELECT count(*) FROM user_resources WHERE kind='task' AND task_unreadable=0 AND trashed=0 AND status='inbox') FROM inbox_items WHERE state='open' AND (expires_ms IS NULL OR expires_ms>?1)", [now_ms()], |r| {
            Ok(Reply::InboxCounts(InboxCounts { needs_you: r.get(0)?, results: r.get(1)?, updates: r.get(2)?, captures: r.get(3)? }))
        }),
        Call::InboxPage { section, after, limit } => {
            type Position = (i64, i64, i64, String);
            let boundary = match after {
                Some(cursor) => match decode::<(Option<InboxKind>, Position)>(&cursor) {
                    Ok((s, p)) if s == section => p,
                    _ => return Ok(Reply::Error(ResourceError::Invalid)),
                },
                None => (-1, 0, 0, String::new()),
            };
            let mut s = db.prepare_cached(&format!(
                "WITH ranked AS (SELECT *,CASE kind WHEN 'needs_you' THEN 0 WHEN 'result' THEN 1 ELSE 2 END AS rank,
                CASE WHEN kind='needs_you' THEN coalesce(expires_ms,9223372036854775807) ELSE 0 END AS expiry,
                CASE WHEN kind='needs_you' THEN created_ms ELSE ~created_ms END AS stamp FROM inbox_items WHERE state='open' AND (expires_ms IS NULL OR expires_ms>?1) AND (?2 IS NULL OR kind=?2))
                SELECT {COLUMNS},rank,expiry,stamp FROM ranked WHERE (rank,expiry,stamp,id)>(?3,?4,?5,?6) ORDER BY rank,expiry,stamp,id LIMIT ?7"
            ))?;
            let mut rows = s.query(params![now_ms(), section.map(tag).transpose()?, boundary.0, boundary.1, boundary.2, boundary.3, limit + 1])?;
            let mut items = Vec::new();
            let mut last = None;
            let mut next = None;
            let mut bytes = 0;
            while let Some(r) = rows.next()? {
                if items.len() == usize::from(limit) {
                    next = Some(json(&(section, last))?);
                    break;
                }
                let item = item(r)?;
                bytes += json(&item)?.len() + 1;
                if bytes > 62000 && !items.is_empty() {
                    next = Some(json(&(section, last))?);
                    break;
                }
                last = Some((r.get::<_, i64>(5)?, r.get::<_, i64>(6)?, r.get::<_, i64>(7)?, r.get::<_, String>(0)?));
                items.push(item);
            }
            Ok(Reply::InboxPage { items, next })
        }
        _ => Ok(Reply::Error(ResourceError::Invalid)),
    }
}
