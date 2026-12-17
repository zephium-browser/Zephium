pub(super) mod coordination;
use super::*;
use sha2::{Digest, Sha256};
mod migration;
pub(crate) use migration::rewrite_task_bodies_v50;
#[path = "resources/task_query.rs"]
mod task_query;
use zephium_core::ids::{ProfileId, ResourceId};
use zephium_core::resources::*;
use zephium_core::work::{
    artifact::WorkArtifactDataV1, WorkArtifactId, WorkError, WorkExecutionId, WorkId,
};

/// Receipts carried into a new run, newest first. Every caller keeps its
/// request IDs in memory, so an older receipt can only answer a replay from
/// an earlier run; past this many they would only creep toward the receipt
/// cap and lengthen the count every write makes.
const KEPT_RECEIPTS: i64 = 1000;
pub(super) const MAX_RESOURCE_RECEIPTS: i64 = 100_000;
pub(super) const MAX_RESOURCE_BODY_BYTES: usize = 524_288;

const RESOURCE_BYTE_BUDGET: i64 = 64 * 1024 * 1024;

pub(super) fn check_body_budget(db: &Connection) -> rusqlite::Result<()> {
    let bytes: i64 = db.query_row(
        "SELECT bytes FROM user_resource_usage WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    if bytes > RESOURCE_BYTE_BUDGET {
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT),
            Some("resource byte budget".into()),
        ));
    }
    Ok(())
}

fn error(error: ResourceError) -> ResourceResponse {
    ResourceResponse::Error { error }
}

/// Runs when a profile's database is opened, before any write of this run.
pub(super) fn prune_receipts(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM user_resource_receipts
         WHERE rowid <= (SELECT rowid FROM user_resource_receipts ORDER BY rowid DESC LIMIT 1 OFFSET ?1)
         AND NOT (retained=1 AND EXISTS(
             SELECT 1 FROM user_resources u WHERE u.id=resource_id AND u.kind='media'
             AND CASE WHEN json_valid(u.body) THEN json_extract(u.body,'$.content.asset.origin.kind')='fetched' ELSE 1 END))",
        [KEPT_RECEIPTS],
    )?;
    conn.execute(
        "DELETE FROM project_receipts WHERE rowid <= (
             SELECT rowid FROM project_receipts ORDER BY rowid DESC LIMIT 1 OFFSET ?1)",
        [KEPT_RECEIPTS],
    )?;
    Ok(())
}
fn kind(value: ResourceKind) -> &'static str {
    match value {
        ResourceKind::Note => "note",
        ResourceKind::Task => "task",
        ResourceKind::Object => "object",
        ResourceKind::Media => "media",
    }
}
pub(super) fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<ResourceRecord>> {
    conn.query_row(
        "SELECT id,revision,created_at,updated_at,trashed,
                CASE WHEN task_unreadable=0 AND length(CAST(body AS BLOB))<=?2 THEN body END
         FROM user_resources WHERE id=?1",
        params![id, MAX_RESOURCE_BODY_BYTES],
        |row| {
            let body = row
                .get::<_, Option<String>>(5)?
                .ok_or(rusqlite::Error::InvalidQuery)?;
            let draft: ResourceDraft =
                serde_json::from_str(&body).map_err(|_| rusqlite::Error::InvalidQuery)?;
            if !draft.validate() {
                return Err(rusqlite::Error::InvalidQuery);
            }
            Ok(ResourceRecord {
                id: row.get(0)?,
                revision: row.get::<_, i64>(1)?.to_string(),
                created_at: row.get::<_, i64>(2)?.to_string(),
                updated_at: row.get::<_, i64>(3)?.to_string(),
                trashed: row.get(4)?,
                draft,
            })
        },
    )
    .optional()
}
/// A live media resource already holding this fetched asset: the same public
/// URL, or the same bytes fetched from elsewhere. Imported files never merge.
fn existing_fetched_media(conn: &Connection, asset: &MediaAssetV1) -> Option<ResourceRecord> {
    let MediaOrigin::Fetched { url, .. } = &asset.origin else {
        return None;
    };
    let id: String = conn
        .query_row(
            "SELECT id FROM user_resources WHERE kind='media' AND trashed=0
             AND CASE WHEN json_valid(body) THEN json_extract(body,'$.content.asset.origin.kind')='fetched'
                 AND (json_extract(body,'$.content.asset.origin.url')=?1 OR json_extract(body,'$.content.asset.digest')=?2) ELSE 0 END
             ORDER BY id DESC LIMIT 1",
            params![url, asset.digest],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()?;
    get(conn, &id).ok().flatten()
}
/// The listing projection, in one place so every caller reads the same columns
/// in the same order as `summary_row`.
const SUMMARY_COLUMNS: &str = "id,revision,title,pinned,updated_at,completed,due_date,status,task_owner,origin,context_url,context_title,sort_key,work,due_time";
pub(super) fn parse<T: serde::de::DeserializeOwned>(value: String) -> rusqlite::Result<T> {
    T::deserialize(serde_json::Value::String(value)).map_err(|_| rusqlite::Error::InvalidQuery)
}
pub(super) fn tag<T: serde::Serialize>(value: T) -> rusqlite::Result<String> {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .ok_or(rusqlite::Error::InvalidQuery)
}
pub(super) fn json<T: serde::Serialize>(v: &T) -> rusqlite::Result<String> {
    serde_json::to_string(v).map_err(|_| rusqlite::Error::InvalidQuery)
}
pub(super) fn decode<T: serde::de::DeserializeOwned>(s: &str) -> rusqlite::Result<T> {
    serde_json::from_str(s).map_err(|_| rusqlite::Error::InvalidQuery)
}
fn summary_row(row: &rusqlite::Row) -> rusqlite::Result<ResourceSummary> {
    Ok(ResourceSummary {
        id: row.get(0)?,
        revision: row.get::<_, i64>(1)?.to_string(),
        title: row.get(2)?,
        pinned: row.get(3)?,
        updated_at: row.get::<_, i64>(4)?.to_string(),
        completed: row.get(5)?,
        due_date: row.get(6)?,
        status: row.get::<_, Option<String>>(7)?.map(parse).transpose()?,
        owner: row.get::<_, Option<String>>(8)?.map(parse).transpose()?,
        origin: row
            .get::<_, Option<String>>(9)?
            .map(|s| {
                if s == "agent" {
                    Ok(TaskOrigin::Agent { session: None })
                } else if s.starts_with('{') {
                    decode(&s)
                } else {
                    parse(s)
                }
            })
            .transpose()?,
        context: match (row.get::<_, Option<String>>(10)?, row.get(11)?) {
            (Some(url), Some(title)) => Some(TaskContext { url, title }),
            _ => None,
        },
        sort_key: row.get(12)?,
        work: row.get(13)?,
        due_time: row.get(14)?,
    })
}
/// The columns a task projects out of its body. A note contributes none.
struct TaskProjection<'a> {
    completed: Option<bool>,
    due_date: Option<&'a str>,
    due_time: Option<&'a str>,
    status: Option<String>,
    task_owner: Option<String>,
    origin: Option<String>,
    context_url: Option<&'a str>,
    context_title: Option<&'a str>,
    sort_key: Option<&'a str>,
    work: Option<&'a str>,
}
fn project(draft: &ResourceDraft) -> rusqlite::Result<TaskProjection<'_>> {
    Ok(match &draft.content {
        ResourceContent::Task {
            completed,
            due_date,
            due_time,
            status,
            owner,
            origin,
            context,
            sort_key,
            work,
            ..
        } => TaskProjection {
            completed: Some(*completed),
            due_date: due_date.as_deref(),
            due_time: due_time.as_deref(),
            status: Some(tag(status)?),
            task_owner: Some(tag(owner)?),
            origin: Some(match origin {
                TaskOrigin::Agent { .. } => json(origin)?,
                _ => tag(origin)?,
            }),
            context_url: context.as_ref().map(|c| c.url.as_str()),
            context_title: context.as_ref().map(|c| c.title.as_str()),
            sort_key: sort_key.as_deref(),
            work: work.as_deref(),
        },
        ResourceContent::Note { .. }
        | ResourceContent::Object { .. }
        | ResourceContent::Media { .. } => TaskProjection {
            completed: None,
            due_date: None,
            due_time: None,
            status: None,
            task_owner: None,
            origin: None,
            context_url: None,
            context_title: None,
            sort_key: None,
            work: None,
        },
    })
}
pub(super) fn search_text(draft: &ResourceDraft) -> String {
    let mut text = draft.title.clone();
    match &draft.content {
        ResourceContent::Task {
            description,
            next_action,
            details,
            ..
        } => {
            text.push('\n');
            text.push_str(description);
            if let Some(next) = next_action {
                text.push('\n');
                text.push_str(next);
            }
            for step in &details.steps {
                text.push('\n');
                text.push_str(&step.title);
            }
        }
        ResourceContent::Note { document } => {
            let mut pending = vec![&document.document];
            while let Some(node) = pending.pop() {
                if let Some(value) = &node.text {
                    text.push('\n');
                    text.push_str(value);
                }
                pending.extend(node.content.iter().rev());
            }
        }
        ResourceContent::Object { object } => text.push_str(&object.data.plain_text()),
        ResourceContent::Media { asset } => {
            text.push('\n');
            text.push_str(&asset.name);
        }
    }
    text.to_lowercase()
}
impl Hub {
    pub fn resource_call(&mut self, profile: ProfileId, call: ResourceCall) -> ResourceResponse {
        if !call.validate() {
            return error(ResourceError::Invalid);
        }
        if !self.knows(profile) {
            return error(ResourceError::Unavailable);
        }
        let owns = |space: SpaceId| self.session_scopes.contains(&(profile, space));
        let owns_draft = |draft: &ResourceDraft| match &draft.content {
            ResourceContent::Task {
                area: Some(area), ..
            } => owns(*area),
            _ => true,
        };
        let in_scope = match &call {
            ResourceCall::ListTasks { query } => query.area.is_none_or(owns),
            ResourceCall::Mutate { command } => match &command.intent {
                ResourceIntent::CreateProject { draft } => owns(draft.area),
                ResourceIntent::CreateTasks { drafts, .. } => drafts.iter().all(owns_draft),
                ResourceIntent::UpdateProject { set, .. } => set.iter().all(|field| match field {
                    zephium_core::projects::ProjectField::Area { area } => owns(*area),
                    _ => true,
                }),
                ResourceIntent::Create { draft } | ResourceIntent::Replace { draft, .. } => {
                    owns_draft(draft)
                }
                ResourceIntent::UpdateTask { set, .. } => set.iter().all(|field| match field {
                    TaskField::Home {
                        area: Some(area), ..
                    } => owns(*area),
                    _ => true,
                }),
                _ => true,
            },
            _ => true,
        };
        if !in_scope {
            return error(ResourceError::NotFound);
        }
        let protected = self.protected_work_media();
        let Ok(conn) = self.profile_conn(profile) else {
            return error(ResourceError::Unavailable);
        };
        match call {
            ResourceCall::Acknowledge { request_id } => {
                if conn
                    .execute(
                        "DELETE FROM project_receipts WHERE request_id=?1 AND retained=0",
                        [&request_id],
                    )
                    .is_err()
                {
                    return error(ResourceError::Unavailable);
                }
                match conn.execute(
                    "DELETE FROM user_resource_receipts WHERE request_id=?1 AND retained=0",
                    [request_id],
                ) {
                    Ok(_) => ResourceResponse::Acknowledged,
                    Err(_) => error(ResourceError::Unavailable),
                }
            }
            ResourceCall::Get { id } => match get(conn, &id) {
                Ok(Some(record)) => ResourceResponse::Record { record },
                Ok(None) => error(ResourceError::NotFound),
                Err(_) => error(ResourceError::Unavailable),
            },
            ResourceCall::GetTask { id } => {
                task_query::detail(conn, &id).unwrap_or_else(|_| error(ResourceError::Unavailable))
            }
            ResourceCall::TaskActivity {
                task,
                before,
                limit,
            } => task_activity::page(conn, &task, before.as_deref(), limit)
                .unwrap_or_else(|_| error(ResourceError::Unavailable)),
            ResourceCall::ListTasks { query } => {
                task_query::list(conn, query).unwrap_or_else(|_| error(ResourceError::Unavailable))
            }
            ResourceCall::TaskOverview { today } => task_query::overview(conn, &today)
                .unwrap_or_else(|_| error(ResourceError::Unavailable)),
            ResourceCall::List { query } => {
                list(conn, query).unwrap_or_else(|_| error(ResourceError::Unavailable))
            }
            ResourceCall::Mutate { command } => {
                let result = mutate_before_commit(conn, profile, *command, protected, |_| Ok(()))
                    .unwrap_or_else(|e| {
                        error(if areas::sql_error(e) == ResourceError::Capacity {
                            ResourceError::Capacity
                        } else {
                            ResourceError::OutcomeUnknown
                        })
                    });
                if matches!(
                    result,
                    ResourceResponse::Applied { .. } | ResourceResponse::TasksCreated { .. }
                ) {
                    self.resume_desk_works(profile);
                }
                result
            }
        }
    }
}
/// Notes are Markdown files now. These read out and then delete the rows
/// written before that, once each has a file.
impl Hub {
    pub fn legacy_notes(&mut self, profile: ProfileId) -> Option<Vec<ResourceRecord>> {
        let conn = self.profile_conn(profile).ok()?;
        let ids = conn
            .prepare("SELECT id FROM user_resources WHERE kind='note' ORDER BY id")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| row.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .ok()?;
        let mut records = Vec::with_capacity(ids.len());
        for id in ids {
            // A row that no longer validates cannot be converted; it stays.
            if let Ok(Some(record)) = get(conn, &id) {
                records.push(record);
            }
        }
        Some(records)
    }

    pub fn retire_legacy_notes(&mut self, profile: ProfileId, ids: &[String]) -> bool {
        let Ok(conn) = self.profile_conn(profile) else {
            return false;
        };
        let retire = |conn: &mut Connection| -> rusqlite::Result<()> {
            let tx = conn.transaction()?;
            for id in ids {
                tx.execute(
                    "DELETE FROM user_resource_receipts WHERE resource_id=?1",
                    [id],
                )?;
                tx.execute(
                    "DELETE FROM user_resources WHERE id=?1 AND kind='note'",
                    [id],
                )?;
            }
            tx.commit()
        };
        retire(conn).is_ok()
    }
}

fn list(conn: &Connection, query: ResourceQuery) -> rusqlite::Result<ResourceResponse> {
    let (pin, after) = match query.after.as_deref() {
        None => (2, String::new()),
        Some(cursor) => match cursor.split_once(':') {
            Some((p, id)) if (p == "0" || p == "1") && valid_id(id) => {
                (if p == "1" { 1 } else { 0 }, id.to_string())
            }
            _ => return Ok(error(ResourceError::Invalid)),
        },
    };
    let mut statement = conn.prepare(&format!("SELECT {SUMMARY_COLUMNS} FROM user_resources WHERE kind=?1 AND trashed=?2 AND (?7 IS NULL OR completed=?7) AND instr(search_text,?3)>0 AND (pinned<?4 OR (pinned=?4 AND id<?5)) ORDER BY pinned DESC,id DESC LIMIT ?6"))?;
    let mut items = statement
        .query_map(
            params![
                kind(query.kind),
                query.trashed,
                query.search.to_lowercase(),
                pin,
                after,
                u32::from(query.limit) + 1,
                query.completed
            ],
            summary_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = items.len() > usize::from(query.limit);
    items.truncate(usize::from(query.limit));
    let next = if more {
        items
            .last()
            .map(|item| format!("{}:{}", u8::from(item.pinned), item.id))
    } else {
        None
    };
    Ok(ResourceResponse::Page { items, next })
}
fn preserve_artifact(
    tx: &Connection,
    profile: ProfileId,
    objective: WorkId,
    execution: WorkExecutionId,
    artifact: WorkArtifactId,
    basis: WorkObjectBasis,
    title: Option<String>,
) -> Result<ResourceDraft, ResourceError> {
    let (fact, value) = super::work_document::runtime_store::read_artifact_fact(
        tx, profile, objective, execution, artifact,
    )
    .map_err(|error| match error {
        WorkError::NotFound => ResourceError::NotFound,
        _ => ResourceError::Unavailable,
    })?;
    let user = fact.user_artifacts.iter().find(|u| u.artifact == artifact);
    let (data, evidence) = match basis {
        WorkObjectBasis::Original => (value.data.clone(), value.evidence.clone()),
        WorkObjectBasis::UserRevision { revision } => {
            let Some(user) = user.filter(|u| u.revision == revision && u.edited_data.is_some())
            else {
                return Err(ResourceError::NotFound);
            };
            (user.edited_data.clone().unwrap(), user.evidence.clone())
        }
    };
    if matches!(data, WorkArtifactDataV1::BrowserResourcePreview { .. }) {
        return Err(ResourceError::Invalid);
    }
    Ok(ResourceDraft {
        title: title.unwrap_or_else(|| value.title.clone()),
        pinned: false,
        content: ResourceContent::Object {
            object: WorkObjectV1 {
                version: 1,
                data,
                evidence,
                provenance: Some(WorkObjectProvenance {
                    objective,
                    execution,
                    artifact,
                    basis,
                    review: value.review,
                }),
            },
        },
        related: vec![],
    })
}

#[cfg(test)]
pub(super) fn mutate(
    conn: &mut Connection,
    profile: ProfileId,
    command: ResourceCommand,
) -> rusqlite::Result<ResourceResponse> {
    mutate_before_commit(conn, profile, command, false, |_| Ok(()))
}

/// Runs publication only after every admission check and SQL mutation has
/// succeeded, but before the transaction can durably reference external bytes.
pub(super) fn mutate_before_commit(
    conn: &mut Connection,
    profile: ProfileId,
    command: ResourceCommand,
    protected: bool,
    publish: impl FnOnce(&ResourceContent) -> rusqlite::Result<()>,
) -> rusqlite::Result<ResourceResponse> {
    if matches!(
        &command.intent,
        ResourceIntent::CreateProject { .. }
            | ResourceIntent::UpdateProject { .. }
            | ResourceIntent::TrashProject { .. }
            | ResourceIntent::RestoreProject { .. }
    ) {
        return projects::mutate(conn, command);
    }
    // Notes are Markdown files; the rows left here are only read out by the
    // one-time move and never written again.
    if let ResourceIntent::Create { draft } | ResourceIntent::Replace { draft, .. } =
        &command.intent
    {
        if draft.kind() == ResourceKind::Note {
            return Ok(error(ResourceError::Invalid));
        }
    }
    let retained_receipt = matches!(&command.intent, ResourceIntent::Create { .. });
    let encoded = serde_json::to_vec(&command).map_err(|_| rusqlite::Error::InvalidQuery)?;
    if encoded.len() > 524288 {
        return Ok(error(ResourceError::Invalid));
    }
    let digest = Sha256::digest(&encoded).to_vec();
    let tx = conn.transaction()?;
    let receipt: Option<(Vec<u8>, String, i64)> = tx
        .query_row(
            "SELECT digest,resource_id,revision FROM user_resource_receipts WHERE request_id=?1",
            [&command.request_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let fetched = match &command.intent {
        ResourceIntent::Create {
            draft:
                ResourceDraft {
                    content: ResourceContent::Media { asset },
                    ..
                },
        } if matches!(asset.origin, MediaOrigin::Fetched { .. }) => Some(asset),
        _ => None,
    };
    let existing = fetched.and_then(|asset| existing_fetched_media(&tx, asset));
    let unsigned_history_unknown = if let Some(MediaAssetV1 {
        origin: MediaOrigin::Fetched { url, .. },
        digest,
        ..
    }) = fetched
    {
        let id = receipt
            .as_ref()
            .map(|(_, id, _)| id)
            .or_else(|| existing.as_ref().map(|r| &r.id));
        tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM user_resources WHERE unsigned_history_unknown=1
                AND (id=?1 OR CASE WHEN json_valid(body) THEN
                    json_extract(body,'$.content.asset.origin.url')=?2
                    OR json_extract(body,'$.content.asset.digest')=?3 ELSE 1 END))",
            params![id, url, digest],
            |row| row.get::<_, bool>(0),
        )?
    } else {
        false
    };
    use super::work_document::desk_store::{erased_request_for_asset, ErasedRequest};
    let erased = erased_request_for_asset(&tx, &command.request_id, unsigned_history_unknown);
    match &erased {
        Ok(Some(ErasedRequest::UnknownAssetHistory)) => return Ok(error(ResourceError::NotFound)),
        Err(_) if unsigned_history_unknown => return Ok(error(ResourceError::Unavailable)),
        _ => {}
    }
    if let Some((previous, id, applied)) = receipt {
        if previous != digest {
            return Ok(error(ResourceError::Conflict));
        }
        if matches!(command.intent, ResourceIntent::CreateTasks { .. }) {
            let members: String = tx.query_row(
                "SELECT batch_ids FROM user_resource_receipts WHERE request_id=?1",
                [&command.request_id],
                |r| r.get(0),
            )?;
            let ids: Vec<String> = decode(&members)?;
            let mut records = Vec::new();
            for id in ids {
                let Some(record) = get(&tx, &id)? else {
                    return Ok(error(ResourceError::NotFound));
                };
                records.push(record);
            }
            return Ok(ResourceResponse::TasksCreated {
                request_id: command.request_id,
                records,
            });
        }
        let record = get(&tx, &id)?.ok_or(rusqlite::Error::InvalidQuery)?;
        publish(&record.draft.content)?;
        return Ok(ResourceResponse::Applied {
            request_id: command.request_id,
            applied_revision: applied.to_string(),
            record,
        });
    }
    match erased {
        Ok(Some(ErasedRequest::Receipt(previous))) => {
            return Ok(error(if previous == digest {
                ResourceError::NotFound
            } else {
                ResourceError::Conflict
            }));
        }
        Ok(Some(ErasedRequest::Retired)) if fetched.is_some() => {
            return Ok(error(ResourceError::NotFound));
        }
        Err(_) => return Ok(error(ResourceError::Unavailable)),
        _ => {}
    }
    let receipt_count: i64 =
        tx.query_row("SELECT count(*) FROM user_resource_receipts", [], |r| {
            r.get(0)
        })?;
    if receipt_count >= MAX_RESOURCE_RECEIPTS {
        let alias: Option<(String, String)> = if fetched.is_some() {
            tx.query_row(
                "SELECT r.request_id,r.resource_id FROM user_resource_receipts r
                 JOIN user_resources u ON u.id=r.resource_id
                 WHERE r.retained=1 AND u.kind='media'
                 AND CASE WHEN json_valid(u.body) THEN json_extract(u.body,'$.content.asset.origin.kind')='fetched' ELSE 1 END
                 ORDER BY r.rowid LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
        } else {
            None
        };
        let Some((alias, resource)) = alias else {
            return Ok(error(ResourceError::Capacity));
        };
        super::work_document::desk_store::retire_media_alias(&tx, &alias, &resource)?;
    }
    if let Some(record) = existing {
        let applied = record
            .revision
            .parse::<i64>()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        tx.execute(
            "INSERT INTO user_resource_receipts(request_id,digest,resource_id,revision,retained) VALUES(?1,?2,?3,?4,1)",
            params![command.request_id, digest, record.id, applied],
        )?;
        publish(&record.draft.content)?;
        tx.commit()?;
        return Ok(ResourceResponse::Applied {
            request_id: command.request_id,
            applied_revision: record.revision.clone(),
            record,
        });
    }
    let now = now_secs();
    let (id, draft, revision, created, trashed) = match command.intent {
        ResourceIntent::Create { draft } => {
            let count: i64 =
                tx.query_row("SELECT count(*) FROM user_resources", [], |r| r.get(0))?;
            if count >= MAX_RESOURCES as i64 {
                return Ok(error(ResourceError::Capacity));
            }
            (ResourceId::generate().to_string(), draft, 1, now, false)
        }
        ResourceIntent::CreateTasks { drafts, source } => {
            if drafts.is_empty()
                || drafts.len() > 20
                || drafts
                    .iter()
                    .any(|d| d.kind() != ResourceKind::Task || !d.validate())
            {
                return Ok(error(ResourceError::Invalid));
            }
            let source_exists = batch_source(&tx, &source)?;
            if !source_exists {
                return Ok(error(ResourceError::NotFound));
            }
            if tx.query_row("SELECT count(*) FROM user_resources", [], |r| {
                r.get::<_, usize>(0)
            })? + drafts.len()
                > MAX_RESOURCES
            {
                return Ok(error(ResourceError::Capacity));
            }
            let mut records = Vec::with_capacity(drafts.len());
            for draft in drafts {
                let write = Write {
                    log_created: true,
                    id: ResourceId::generate().to_string(),
                    draft,
                    revision: 1,
                    created: now,
                    now,
                    trashed: false,
                };
                match save_record(&tx, profile, protected, write)? {
                    Ok(r) => records.push(r),
                    Err(e) => return Ok(error(e)),
                }
            }
            let ids: Vec<_> = records.iter().map(|r| &r.id).collect();
            tx.execute("INSERT INTO user_resource_receipts(request_id,digest,resource_id,revision,retained,batch_ids) VALUES(?1,?2,?3,1,1,?4)",params![command.request_id,digest,ids[0],json(&ids)?])?;
            tx.commit()?;
            return Ok(ResourceResponse::TasksCreated {
                request_id: command.request_id,
                records,
            });
        }
        ResourceIntent::PreserveArtifact {
            objective,
            execution,
            artifact,
            basis,
            title,
        } => {
            let count: i64 =
                tx.query_row("SELECT count(*) FROM user_resources", [], |r| r.get(0))?;
            if count >= MAX_RESOURCES as i64 {
                return Ok(error(ResourceError::Capacity));
            }
            let draft =
                match preserve_artifact(&tx, profile, objective, execution, artifact, basis, title)
                {
                    Ok(draft) => draft,
                    Err(error) => return Ok(ResourceResponse::Error { error }),
                };
            if !draft.validate() {
                return Ok(error(ResourceError::Invalid));
            }
            (ResourceId::generate().to_string(), draft, 1, now, false)
        }
        intent => {
            let (id, expected) = match &intent {
                ResourceIntent::Replace {
                    id,
                    expected_revision,
                    ..
                }
                | ResourceIntent::Trash {
                    id,
                    expected_revision,
                }
                | ResourceIntent::Restore {
                    id,
                    expected_revision,
                } => (id, Some(expected_revision)),
                ResourceIntent::UpdateTask { id, .. }
                | ResourceIntent::Comment { task: id, .. }
                | ResourceIntent::Link { task: id, .. }
                | ResourceIntent::Unlink { task: id, .. } => (id, None),
                _ => return Ok(error(ResourceError::Invalid)),
            };
            let Some(record) = get(&tx, id)? else {
                return Ok(error(ResourceError::NotFound));
            };
            if expected.is_some_and(|expected| record.revision != *expected) {
                return Ok(error(ResourceError::Conflict));
            }
            let Some(next) = revision(&record.revision).and_then(|n| n.checked_add(1)) else {
                return Ok(error(ResourceError::Capacity));
            };
            let mut draft = record.draft.clone();
            let trashed = match intent {
                ResourceIntent::Replace {
                    draft: replacement, ..
                } => {
                    if record.trashed || replacement.kind() != draft.kind() {
                        return Ok(error(ResourceError::Conflict));
                    }
                    draft = replacement;
                    false
                }
                ResourceIntent::UpdateTask { set, expect, .. } => {
                    if record.trashed {
                        return Ok(error(ResourceError::Conflict));
                    }
                    draft = match update_task(&draft, &set, &expect) {
                        Ok(next) if next.validate() => next,
                        Ok(_) => return Ok(error(ResourceError::Invalid)),
                        Err(failure) => return Ok(error(failure)),
                    };
                    false
                }
                ResourceIntent::Comment { .. }
                | ResourceIntent::Link { .. }
                | ResourceIntent::Unlink { .. } => {
                    if record.trashed || draft.kind() != ResourceKind::Task {
                        return Ok(error(ResourceError::NotFound));
                    }
                    let kind = match intent {
                        ResourceIntent::Comment { text, .. } => ActivityKind::Comment {
                            text,
                            untrusted: false,
                        },
                        ResourceIntent::Link { url, title, .. } => {
                            match task_links::add(&tx, &record.id, &url, title.as_deref()) {
                                Ok(Ok(link_kind)) => ActivityKind::Linked { link_kind },
                                Ok(Err(e)) => return Ok(error(e)),
                                Err(rusqlite::Error::SqliteFailure(e, _))
                                    if e.extended_code
                                        == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
                                {
                                    return Ok(error(ResourceError::Conflict))
                                }
                                Err(e) => return Ok(error(areas::sql_error(e))),
                            }
                        }
                        ResourceIntent::Unlink { link, .. } => {
                            if tx.execute(
                                "DELETE FROM task_links WHERE task=?1 AND id=?2",
                                params![record.id, link],
                            )? == 0
                            {
                                return Ok(error(ResourceError::NotFound));
                            }
                            ActivityKind::Unlinked { link: parse(link)? }
                        }
                        _ => unreachable!(),
                    };
                    task_activity::append(
                        &tx,
                        &record.id,
                        &ActivityEntry {
                            at: now_ms(),
                            actor: ActivityActor::You,
                            kind,
                        },
                    )?;
                    false
                }
                ResourceIntent::Trash { .. } => true,
                ResourceIntent::Restore { .. } => false,
                _ => return Ok(error(ResourceError::Invalid)),
            };
            task_activity::changes(&tx, &record.id, &record.draft, &draft)?;
            (
                record.id,
                draft,
                next,
                record
                    .created_at
                    .parse::<i64>()
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
                trashed,
            )
        }
    };
    let record = match save_record(
        &tx,
        profile,
        protected,
        Write {
            log_created: true,
            id,
            draft,
            revision,
            created,
            now,
            trashed,
        },
    )? {
        Ok(r) => r,
        Err(e) => return Ok(error(e)),
    };
    tx.execute("INSERT INTO user_resource_receipts(request_id,digest,resource_id,revision,retained) VALUES(?1,?2,?3,?4,?5)",params![command.request_id,digest,record.id,revision,retained_receipt])?;
    publish(&record.draft.content)?;
    tx.commit()?;
    Ok(ResourceResponse::Applied {
        request_id: command.request_id,
        applied_revision: record.revision.clone(),
        record,
    })
}

pub(super) struct Write {
    pub(super) log_created: bool,
    pub(super) id: String,
    pub(super) draft: ResourceDraft,
    pub(super) revision: i64,
    pub(super) created: i64,
    pub(super) now: i64,
    pub(super) trashed: bool,
}
pub(super) fn save_record(
    tx: &rusqlite::Transaction<'_>,
    profile: ProfileId,
    protected: bool,
    write: Write,
) -> rusqlite::Result<Result<ResourceRecord, ResourceError>> {
    let Write {
        log_created,
        id,
        mut draft,
        revision,
        created,
        now,
        trashed,
    } = write;
    if let ResourceContent::Task {
        details,
        status,
        project,
        area,
        ..
    } = &mut draft.content
    {
        if let Some(project) = project {
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1 AND area=?2 AND deleted=0)",
                params![project.to_string(), area.map(|a| a.to_string())],
                |r| r.get::<_, bool>(0),
            )? {
                return Ok(Err(ResourceError::NotFound));
            }
        }
        details.completed_at = if *status == TaskState::Done {
            match get(tx, &id)?.map(|record| record.draft.content) {
                Some(ResourceContent::Task {
                    status: TaskState::Done,
                    details: previous,
                    ..
                }) => previous.completed_at,
                _ => Some(now.to_string()),
            }
        } else {
            None
        };
    }
    for related in &draft.related {
        if related != &id
            && !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1)",
                [related],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Ok(Err(ResourceError::NotFound));
        }
    }
    if let ResourceContent::Note { document } = &draft.content {
        for target in document.references() {
            if target != id
                && !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1 AND kind='note')",
                    [target],
                    |r| r.get::<_, bool>(0),
                )?
            {
                return Ok(Err(ResourceError::NotFound));
            }
        }
    }
    if !draft.validate() {
        return Ok(Err(ResourceError::Invalid));
    }
    let body = serde_json::to_string(&draft).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let retained:i64=tx.query_row("SELECT bytes-coalesce((SELECT length(CAST(body AS BLOB)) FROM user_resources WHERE id=?1),0) FROM user_resource_usage WHERE id=1",[&id],|r|r.get(0))?;
    if retained + body.len() as i64 > RESOURCE_BYTE_BUDGET {
        return Ok(Err(ResourceError::Capacity));
    }
    if revision > 1 {
        if let ResourceContent::Object { object } = &draft.content {
            let record = get(tx, &id)?.ok_or(rusqlite::Error::InvalidQuery)?;
            let ResourceContent::Object { object: previous } = record.draft.content else {
                return Ok(Err(ResourceError::Conflict));
            };
            let retained = object.data.record_media_references();
            for media in previous.data.record_media_references() {
                if media.profile == profile && !retained.contains(&media) {
                    super::work_document::desk_store::record_media_cleanup(
                        tx, media.work, protected,
                    )?;
                }
            }
        }
    }
    let task = project(&draft)?;
    tx.execute("INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text,completed,due_date,status,task_owner,origin,context_url,context_title,sort_key,work,due_time) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,title=excluded.title,pinned=excluded.pinned,trashed=excluded.trashed,updated_at=excluded.updated_at,body=excluded.body,search_text=excluded.search_text,completed=excluded.completed,due_date=excluded.due_date,status=excluded.status,task_owner=excluded.task_owner,origin=excluded.origin,context_url=excluded.context_url,context_title=excluded.context_title,sort_key=excluded.sort_key,work=excluded.work,due_time=excluded.due_time",params![id,kind(draft.kind()),revision,draft.title,draft.pinned,trashed,created,now,body,search_text(&draft),task.completed,task.due_date,task.status,task.task_owner,task.origin,task.context_url,task.context_title,task.sort_key,task.work,task.due_time])?;
    if let ResourceContent::Task {
        details,
        status,
        project,
        area,
        next_action,
        repeat,
        agent,
        reminders,
        origin,
        ..
    } = &draft.content
    {
        tx.execute("UPDATE user_resources SET task_project=?2,task_area=?3,task_priority=?4,task_steps=?5,task_steps_done=?6,task_completed_at=?7,task_deadline=?8,task_duration=?9,task_next=?10,task_repeat=?11,task_done_by=CASE WHEN ?12='done' THEN coalesce(task_done_by,'you') END,task_agent=?13,task_has_reminders=?14 WHERE id=?1",
            params![id,project.map(|p|p.to_string()),area.map(|a|a.to_string()),tag(details.priority)?,details.steps.len(),details.steps.iter().filter(|step|step.completed).count(),details.completed_at,details.deadline,details.duration,next_action,repeat.is_some(),tag(status)?,agent.as_ref().map(json).transpose()?,!reminders.is_empty()])?;
        if revision == 1 && log_created {
            task_activity::created(tx, &id, created, origin)?;
        }
    }
    Ok(Ok(ResourceRecord {
        id,
        draft,
        revision: revision.to_string(),
        created_at: created.to_string(),
        updated_at: now.to_string(),
        trashed,
    }))
}

#[cfg(test)]
#[path = "resources/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "resources/system_tests.rs"]
mod system_tests;

fn batch_source(db: &Connection, source: &MakeTasksSource) -> rusqlite::Result<bool> {
    Ok(match source {
        MakeTasksSource::Checklist { resource } => db.query_row(
            "SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1 AND trashed=0)",
            [resource.to_string()],
            |r| r.get(0),
        )?,
        MakeTasksSource::Agent { task, session } => db.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_sessions WHERE id=?1 AND home_task=?2)",
            params![session, task.to_string()],
            |r| r.get(0),
        )?,
        MakeTasksSource::Result {
            item: zephium_core::inbox::InboxId::Durable(id),
            task,
        } => db.query_row(
            "SELECT EXISTS(SELECT 1 FROM inbox_items WHERE id=?1 AND kind='result' AND state='open'
                     AND task IS ?2 AND (expires_ms IS NULL OR expires_ms>?3))",
            params![id.to_string(), task.map(|t| t.to_string()), now_ms()],
            |r| r.get(0),
        )?,
        _ => false,
    })
}
