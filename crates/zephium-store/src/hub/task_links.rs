use super::{
    resources::{parse, tag},
    *,
};
use zephium_core::{ids::ResourceId, resources::*};

pub(super) fn list(db: &Connection, task: &str) -> rusqlite::Result<Vec<TaskLink>> {
    db.prepare_cached("SELECT id,kind,target,title,created_ms FROM task_links WHERE task=?1 ORDER BY created_ms,id")?.query_map([task], |r| Ok(TaskLink { id: parse(r.get(0)?)?, kind: parse(r.get(1)?)?, target: r.get(2)?, title: r.get(3)?, created_at: r.get(4)? }))?.collect()
}
pub(super) fn add(
    db: &Connection,
    task: &str,
    url: &str,
    title: Option<&str>,
) -> rusqlite::Result<Result<LinkKind, ResourceError>> {
    let item = zephium_core::github::parse(url);
    let kind = if item.is_some() {
        LinkKind::Github
    } else if std::path::Path::new(url).is_absolute() {
        LinkKind::File
    } else {
        LinkKind::Page
    };
    let link = TaskLink {
        id: ResourceId::generate(),
        kind,
        target: url.into(),
        title: title.unwrap_or_default().into(),
        created_at: now_ms(),
    };
    if !link.validate() {
        return Ok(Err(ResourceError::Invalid));
    }
    let id = link.id.to_string();
    db.execute(
        "INSERT INTO task_links(task,id,kind,target,title,created_ms) VALUES(?1,?2,?3,?4,?5,?6)",
        params![task, id, tag(kind)?, url, link.title, link.created_at],
    )?;
    if let Some(item) = item {
        github::attach(db, &id, task, item)?;
    }
    Ok(Ok(kind))
}
