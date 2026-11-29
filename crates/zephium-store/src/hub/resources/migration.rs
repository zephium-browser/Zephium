use super::*;
use serde_json::{json, Value};

pub(crate) fn rewrite_task_bodies_v49(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    let mut select = tx.prepare("SELECT id,body,status,task_area,created_at,origin FROM user_resources NOT INDEXED WHERE kind='task' ORDER BY rowid")?;
    let mut rows = select.query([])?;
    let mut write = tx.prepare("UPDATE user_resources SET body=?2,search_text=?3,revision=revision+1,task_next=?4 WHERE id=?1")?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let area: Option<String> = row.get(3)?;
        let status: String = row.get(2)?;
        let origin = if row.get::<_, Option<String>>(5)?.as_deref() == Some("agent") {
            TaskOrigin::Agent { session: None }
        } else {
            TaskOrigin::You
        };
        task_activity::created(tx, &id, row.get(4)?, &origin)?;
        let bytes = row.get_ref(1)?.as_bytes()?;
        let rewritten = (bytes.len() <= MAX_RESOURCE_BODY_BYTES)
            .then(|| rewrite(bytes, &status, area.as_deref()))
            .flatten();
        if let Some((body, search, next)) = rewritten {
            write.execute(params![id, body, search, next])?;
        } else {
            tx.execute(
                "UPDATE user_resources SET task_unreadable=1 WHERE id=?1",
                [id],
            )?;
        }
    }
    check_body_budget(tx)
}

fn rewrite(
    bytes: &[u8],
    status: &str,
    area: Option<&str>,
) -> Option<(String, String, Option<String>)> {
    let mut body: Value = serde_json::from_slice(bytes).ok()?;
    let c = body.get_mut("content")?.as_object_mut()?;
    if c.get("kind")?.as_str()? != "task"
        || c.keys().any(|key| {
            !matches!(
                key.as_str(),
                "kind"
                    | "details"
                    | "description"
                    | "completed"
                    | "due_date"
                    | "due_time"
                    | "status"
                    | "assignee"
                    | "origin"
                    | "context"
                    | "sort_key"
                    | "work"
            )
        })
        || c.get("origin")
            .is_some_and(|v| !matches!(v.as_str(), Some("user" | "agent")))
        || c.get("completed")?.as_bool()?
            != (c.get("status").and_then(Value::as_str) == Some("done"))
    {
        return None;
    }
    let owner = match c.remove("assignee").as_ref().map(Value::as_str) {
        None | Some(Some("user")) => "you",
        Some(Some("agent")) => "agent",
        _ => return None,
    };
    if c.get("status")
        .is_some_and(|v| !matches!(v.as_str(), Some("open" | "active" | "blocked" | "done")))
    {
        return None;
    }
    if let Some(details) = c.get_mut("details") {
        let d = details.as_object_mut()?;
        let inbox = d
            .remove("inbox")
            .map(|v| v.as_bool())
            .unwrap_or(Some(false))?;
        if let Some(project) = d.remove("list").filter(|v| !v.is_null()) {
            if inbox || ResourceId::parse(project.as_str()?).is_none() {
                return None;
            }
            c.insert("project".into(), project);
        }
    }
    c.insert("status".into(), json!(status));
    c.insert("owner".into(), json!(owner));
    c.insert("area".into(), json!(area));
    let mut next = None;
    if c.get("origin").and_then(Value::as_str) == Some("agent") {
        let description = c.get("description")?.as_str()?;
        if !description.is_empty()
            && description.trim() == description
            && description.chars().count() <= 280
            && !description.chars().any(char::is_control)
        {
            next = Some(description.to_owned());
            c.insert("next_action".into(), json!(next));
            c.insert("description".into(), json!(""));
        }
    }
    let encoded = serde_json::to_string(&body).ok()?;
    let mut draft: ResourceDraft = serde_json::from_value(body).ok()?;
    // Spaces are restored from the meta database after migration. Validate the
    // remaining fields even when a legacy task still awaits its first home.
    if let ResourceContent::Task {
        area: home, status, ..
    } = &mut draft.content
    {
        if home.is_none() && *status != TaskState::Inbox {
            *home = Some(0.into());
        }
    }
    draft
        .validate()
        .then(|| (encoded, search_text(&draft), next))
}
