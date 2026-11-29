use super::{
    resources::{parse, tag},
    *,
};
use sha2::{Digest, Sha256};
use zephium_core::{ids::ResourceId, projects::*, resources::*};

const COLUMNS: &str = "id,area,title,goal,state,start_date,target_date,sort_key,revision,deleted,created_ms,updated_ms";
fn row(r: &rusqlite::Row) -> rusqlite::Result<Project> {
    Ok(Project {
        id: parse(r.get(0)?)?,
        draft: ProjectDraft {
            area: parse(r.get(1)?)?,
            title: r.get(2)?,
            goal: r.get(3)?,
            state: parse(r.get(4)?)?,
            start: r.get::<_, Option<String>>(5)?.map(parse).transpose()?,
            target: r.get::<_, Option<String>>(6)?.map(parse).transpose()?,
            sort_key: r.get(7)?,
        },
        revision: r.get(8)?,
        trashed: r.get(9)?,
        created_at: r.get(10)?,
        updated_at: r.get(11)?,
    })
}
fn read(db: &Connection, id: &str) -> rusqlite::Result<Option<Project>> {
    db.query_row(
        &format!("SELECT {COLUMNS} FROM projects WHERE id=?1"),
        [id],
        row,
    )
    .optional()
}
pub(super) fn picker(
    db: &Connection,
    space: SpaceId,
    after: Option<ResourceId>,
    limit: u16,
) -> rusqlite::Result<zephium_core::ports::store::SystemStoreReply> {
    use zephium_core::ports::store::SystemStoreReply as Reply;
    let space = space.to_string();
    let after = after.map(|id| id.to_string());
    if let Some(id) = &after {
        if !db
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1 AND area=?2)")?
            .query_row(params![id, space], |r| r.get::<_, bool>(0))?
        {
            return Ok(Reply::Error(ResourceError::Invalid));
        }
    }
    let mut stmt = db.prepare_cached("SELECT id,title FROM projects WHERE area=?1 AND deleted=0 AND id>ifnull(?2,'') ORDER BY id LIMIT ?3")?;
    let mut rows = stmt.query(params![space, after, limit + 1])?;
    let mut items: Vec<ProjectRef> = vec![];
    let mut bytes = 0;
    let mut next = None;
    while let Some(row) = rows.next()? {
        let project = ProjectRef {
            id: parse(row.get(0)?)?,
            title: row.get(1)?,
        };
        bytes += resources::json(&project)?.len() + 1;
        if items.len() == usize::from(limit) || bytes > 64 * 1024 - 128 {
            next = items.last().map(|p| p.id);
            break;
        }
        items.push(project);
    }
    Ok(Reply::AreaProjects { items, next })
}
pub(super) fn summaries(db: &Connection) -> rusqlite::Result<Vec<ProjectSummary>> {
    let mut stmt = db.prepare(&format!("SELECT {COLUMNS} FROM projects WHERE deleted=0 AND area IS NOT NULL ORDER BY sort_key IS NULL,sort_key,title COLLATE NOCASE,id"))?;
    let mut counts = db.prepare_cached("SELECT count(*) FILTER(WHERE completed=0),count(*) FILTER(WHERE status='done'),count(*) FILTER(WHERE status='needs_you'),count(*) FILTER(WHERE status='running') FROM user_resources WHERE task_project=?1 AND trashed=0")?;
    let rows = stmt
        .query_map([], row)?
        .map(|p| {
            let project = p?;
            counts.query_row([project.id.to_string()], |r| {
                Ok(ProjectSummary {
                    project,
                    open: r.get(0)?,
                    done: r.get(1)?,
                    needs_you: r.get(2)?,
                    running: r.get(3)?,
                })
            })
        })
        .collect();
    rows
}
pub(super) fn mutate(
    db: &mut Connection,
    command: ResourceCommand,
) -> rusqlite::Result<ResourceResponse> {
    let fail = |error| Ok(ResourceResponse::Error { error });
    let tx = db.transaction()?;
    let digest = Sha256::digest(resources::json(&command)?).to_vec();
    if let Some((prior, id)) = tx
        .query_row(
            "SELECT digest,project_id FROM project_receipts WHERE request_id=?1",
            [&command.request_id],
            |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    {
        if prior != digest {
            return fail(ResourceError::Conflict);
        }
        return Ok(ResourceResponse::ProjectApplied {
            request_id: command.request_id,
            project: read(&tx, &id)?.ok_or(rusqlite::Error::InvalidQuery)?,
        });
    }
    if tx.query_row("SELECT count(*)>=100000 FROM project_receipts", [], |r| {
        r.get(0)
    })? {
        return fail(ResourceError::Capacity);
    }
    let now = now_ms();
    let (id, create) = match command.intent {
        ResourceIntent::CreateProject { draft } => {
            if !draft.validate() {
                return fail(ResourceError::Invalid);
            }
            let id = ResourceId::generate().to_string();
            tx.execute("INSERT INTO projects(id,area,title,goal,state,start_date,target_date,sort_key,revision,deleted,created_ms,updated_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1,0,?9,?9)", params![id, draft.area.to_string(), draft.title, draft.goal, tag(draft.state)?, draft.start.map(String::from), draft.target.map(String::from), draft.sort_key, now])?;
            (id, true)
        }
        ResourceIntent::UpdateProject {
            id,
            expected_revision,
            ..
        }
        | ResourceIntent::TrashProject {
            id,
            expected_revision,
        }
        | ResourceIntent::RestoreProject {
            id,
            expected_revision,
        } => {
            let id = id.to_string();
            let Some(mut p) = read(&tx, &id)? else {
                return fail(ResourceError::NotFound);
            };
            if p.revision != expected_revision
                || p.trashed != matches!(command.intent, ResourceIntent::RestoreProject { .. })
            {
                return fail(ResourceError::Conflict);
            }
            let previous = p.area;
            match command.intent {
                ResourceIntent::UpdateProject { set, .. } => {
                    for field in set {
                        match field {
                            ProjectField::Title { value } => p.draft.title = value,
                            ProjectField::Goal { value } => p.draft.goal = value,
                            ProjectField::State { value } => p.draft.state = value,
                            ProjectField::Area { area } => p.draft.area = area,
                            ProjectField::Position { sort_key } => p.draft.sort_key = sort_key,
                            ProjectField::Dates { start, target } => {
                                p.draft.start = start;
                                p.draft.target = target;
                            }
                        }
                    }
                }
                ResourceIntent::TrashProject { .. } => p.trashed = true,
                ResourceIntent::RestoreProject { .. } => p.trashed = false,
                _ => unreachable!(),
            }
            if !p.draft.validate() {
                return fail(ResourceError::Invalid);
            }
            if p.trashed || p.area != previous {
                areas::move_tasks(
                    &tx,
                    areas::Move::Project {
                        id: p.id,
                        area: p.area,
                        detach: p.trashed,
                    },
                )?;
            }
            tx.execute("UPDATE projects SET area=?2,title=?3,goal=?4,state=?5,start_date=?6,target_date=?7,sort_key=?8,revision=revision+1,deleted=?9,updated_ms=?10 WHERE id=?1", params![id, p.area.to_string(), p.title, p.goal, tag(p.state)?, p.start.map(String::from), p.target.map(String::from), p.sort_key, p.trashed, now])?;
            (id, false)
        }
        _ => return fail(ResourceError::Invalid),
    };
    tx.execute(
        "INSERT INTO project_receipts(request_id,digest,project_id,retained) VALUES(?1,?2,?3,?4)",
        params![command.request_id, digest, id, create],
    )?;
    let project = read(&tx, &id)?.ok_or(rusqlite::Error::InvalidQuery)?;
    tx.commit()?;
    Ok(ResourceResponse::ProjectApplied {
        request_id: command.request_id,
        project,
    })
}
