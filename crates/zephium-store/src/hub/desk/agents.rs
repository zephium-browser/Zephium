use super::*;
use zephium_core::work::environment::WorkEnvironmentEdit;

fn objective_ids(desk: &WorkEnvironmentSnapshot) -> impl Iterator<Item = WorkId> + '_ {
    desk.elements
        .iter()
        .filter_map(|element| match element.reference {
            WorkEnvironmentReference::Objective { objective } => Some(objective),
            _ => None,
        })
}

fn thread_root(
    tx: &Transaction<'_>,
    desk: WorkEnvironmentId,
    parent: WorkId,
) -> Result<Option<WorkId>, WorkError> {
    let root = tx
        .query_row(
            "SELECT root_id FROM desk_agent_commands WHERE work_id=?1 AND environment_id=?2",
            params![parent.to_string(), desk.to_string()],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
        .map_err(db)?
        .flatten();
    let root = match root {
        Some(root) => WorkId::parse(&root).ok_or(WorkError::Invalid)?,
        None => parent,
    };
    let count: usize = tx
        .query_row(
            "SELECT count(*) FROM desk_agent_commands WHERE environment_id=?1 AND root_id=?2",
            params![desk.to_string(), root.to_string()],
            |row| row.get(0),
        )
        .map_err(db)?;
    Ok((count < MAX_DESK_AGENT_THREAD - 1).then_some(root))
}

pub(super) fn create(
    tx: &Transaction<'_>,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    space: SpaceId,
    input: DeskAgentCreate,
) -> Result<DeskReply, WorkError> {
    let current = read_desk(tx, profile, desk)?;
    if current.space != space || current.lifecycle != WorkLifecycle::Active {
        return Err(WorkError::NotFound);
    }
    let digest = Sha256::digest(serde_json::to_vec(&input).map_err(|_| WorkError::Invalid)?);
    let receipt = tx
        .query_row(
            "SELECT environment_id,work_id,digest FROM desk_agent_commands WHERE command_id=?1",
            [input.command.to_string()],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                ))
            },
        )
        .optional()
        .map_err(db)?;
    if let Some((environment, work, prior)) = receipt {
        if environment != desk.to_string() {
            return Err(WorkError::Conflict);
        }
        let work = WorkId::parse(&work.ok_or(WorkError::NotFound)?).ok_or(WorkError::Invalid)?;
        if prior != digest.as_slice() {
            return Err(WorkError::Conflict);
        }
        if owner_of(tx, work)? != Some(desk) || !objective_ids(&current).any(|id| id == work) {
            return Err(WorkError::NotFound);
        }
        let snapshot = super::super::read(tx, profile, work)?;
        let started = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM work_executions WHERE work_id=?1)",
                [work.to_string()],
                |row| row.get(0),
            )
            .map_err(db)?;
        return Ok(DeskReply::AgentCreated {
            work,
            revision: snapshot.revision,
            replayed: true,
            started,
        });
    }
    validate_agent_context(tx, profile, desk, space, &input.context)?;
    if objective_ids(&current).count() >= MAX_DESK_AGENTS {
        return Err(WorkError::Capacity);
    }
    let root =
        match input.about {
            Some(parent) => {
                if owner_of(tx, parent)? != Some(desk)
                    || !objective_ids(&current).any(|id| id == parent)
                {
                    return Err(WorkError::NotFound);
                }
                let already_steered: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM work_commands WHERE work_id=?1 AND command_id=?2)",
                params![parent.to_string(), input.command.to_string()],
                |row| row.get(0),
            ).map_err(db)?;
                if already_steered {
                    return Err(WorkError::Conflict);
                }
                super::super::read(tx, profile, parent)?;
                thread_root(tx, desk, parent)?
            }
            None => None,
        };
    let work = WorkId::generate();
    let snapshot = super::super::create_work(tx, profile, work, input.text, WorkAuthor::User)?;
    let edited = current.edit(
        WorkEnvironmentEdit::Add {
            reference: WorkEnvironmentReference::Objective { objective: work },
            area: None,
        },
        WorkElementId::generate(),
        WorkAreaId::generate(),
        WorkRelationId::generate(),
    )?;
    super::super::environment_store::write(tx, &edited, false)?;
    let context = serde_json::to_string(&input.context).map_err(|_| WorkError::Invalid)?;
    if context.len() > MAX_DESK_AGENT_CONTEXT_BYTES {
        return Err(WorkError::Capacity);
    }
    tx.execute(
        "INSERT INTO desk_agent_commands VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![
            input.command.to_string(),
            desk.to_string(),
            work.to_string(),
            digest.as_slice(),
            root.map(|id| id.to_string()),
            input
                .about
                .filter(|_| root.is_some())
                .map(|id| id.to_string()),
            context,
        ],
    )
    .map_err(db)?;
    Ok(DeskReply::AgentCreated {
        work,
        revision: snapshot.revision,
        replayed: false,
        started: false,
    })
}

fn record(
    conn: &Connection,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    work: WorkId,
    clock: runtime_store::RuntimeClock,
) -> Result<DeskAgentRecord, WorkError> {
    if owner_of(conn, work)? != Some(desk) {
        return Err(WorkError::NotFound);
    }
    let runtime = runtime_store::projection(conn, profile, work, clock)?;
    let at = conn
        .query_row(
            "SELECT created_unix_ms FROM works WHERE id=?1",
            [work.to_string()],
            |row| row.get(0),
        )
        .map_err(db)?;
    let metadata = conn
        .query_row(
            "SELECT root_id,about_id,CASE WHEN length(CAST(context AS BLOB))<=?2 THEN context END
         FROM desk_agent_commands WHERE work_id=?1 AND environment_id=?3",
            params![
                work.to_string(),
                MAX_DESK_AGENT_CONTEXT_BYTES,
                desk.to_string()
            ],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()
        .map_err(db)?;
    let mut record = DeskAgentRecord {
        work: Box::new(runtime),
        root: None,
        about: None,
        context: Vec::new(),
        at,
    };
    if let Some((root, about, context)) = metadata {
        let parse = |id: Option<String>| {
            id.map(|raw| WorkId::parse(&raw).ok_or(WorkError::Invalid))
                .transpose()
        };
        record.root = parse(root)?;
        record.about = parse(about)?;
        record.context = serde_json::from_str(&context).map_err(|_| WorkError::Invalid)?;
        validate_desk_agent_context(&record.context)?;
    }
    Ok(record)
}

pub(super) fn read(
    conn: &Connection,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    space: SpaceId,
    work: Option<WorkId>,
    clock: runtime_store::RuntimeClock,
) -> Result<DeskReply, WorkError> {
    require_desk(conn, desk)?;
    let current = read_desk(conn, profile, desk)?;
    if current.space != space || current.lifecycle != WorkLifecycle::Active {
        return Err(WorkError::NotFound);
    }
    let mut ids: Vec<_> = objective_ids(&current).collect();
    let mut records = DeskAgentRecords {
        name: current.title,
        records: Vec::new(),
        omitted: 0,
        unreadable: 0,
    };
    if let Some(work) = work {
        if !ids.contains(&work) {
            return Err(WorkError::NotFound);
        }
        records
            .records
            .push(record(conn, profile, desk, work, clock)?);
    } else {
        ids.sort_unstable();
        let omitted = ids.len().saturating_sub(MAX_DESK_AGENTS);
        let visible = ids.into_iter().skip(omitted);
        records.omitted = u16::try_from(omitted).map_err(unavailable)?;
        for id in visible {
            match record(conn, profile, desk, id, clock) {
                Ok(record) => records.records.push(record),
                Err(_) => records.unreadable = records.unreadable.saturating_add(1),
            }
        }
        records
            .records
            .sort_by_key(|record| (record.at, record.work.work.id));
    }
    Ok(DeskReply::Agents(Box::new(records)))
}

pub(super) fn require_objective(
    conn: &Connection,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    space: SpaceId,
    work: WorkId,
) -> Result<WorkEnvironmentSnapshot, WorkError> {
    let snapshot = read_desk(conn, profile, desk)?;
    if snapshot.space != space
        || snapshot.lifecycle != WorkLifecycle::Active
        || owner_of(conn, work)? != Some(desk)
        || !objective_ids(&snapshot).any(|id| id == work)
    {
        return Err(WorkError::NotFound);
    }
    Ok(snapshot)
}

pub(super) fn forget(
    tx: &Transaction<'_>,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    space: SpaceId,
    work: WorkId,
    expected: WorkRevision,
    clock: runtime_store::RuntimeClock,
) -> Result<bool, WorkError> {
    let current = require_objective(tx, profile, desk, space, work)?;
    let projection = runtime_store::projection(tx, profile, work, clock)?;
    if projection.work.revision != expected {
        return Err(WorkError::Conflict);
    }
    if projection
        .executions
        .iter()
        .any(|run| !run.status.terminal() && !projection.interrupted.contains(&run.id))
    {
        return Err(WorkError::Running);
    }
    let element = current
        .elements
        .iter()
        .find(|element| {
            element.reference == WorkEnvironmentReference::Objective { objective: work }
        })
        .ok_or(WorkError::NotFound)?;
    let edited = current.edit(
        WorkEnvironmentEdit::Remove {
            element: element.id,
        },
        WorkElementId::generate(),
        WorkAreaId::generate(),
        WorkRelationId::generate(),
    )?;
    super::super::environment_store::write(tx, &edited, false)?;
    if holders_of(tx, work)?.is_empty() {
        retire_work(tx, work, expected)?;
        return Ok(true);
    }
    tx.execute(
        "UPDATE desk_agent_commands SET work_id=NULL WHERE work_id=?1 AND environment_id=?2",
        params![work.to_string(), desk.to_string()],
    )
    .map_err(db)?;
    Ok(false)
}
