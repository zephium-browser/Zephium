use super::*;
use zephium_core::work::environment::WorkEnvironmentEdit;

fn objective_ids(conn: &Connection, desk: WorkEnvironmentId) -> Result<Vec<WorkId>, WorkError> {
    let mut statement = conn.prepare_cached(
        "SELECT work_id FROM desk_agent_commands WHERE environment_id=?1 AND work_id IS NOT NULL
         UNION SELECT target FROM work_environment_refs WHERE environment_id=?1 AND kind='objective'"
    ).map_err(db)?;
    let ids = statement
        .query_map([desk.to_string()], |row| row.get::<_, String>(0))
        .map_err(db)?;
    ids.map(|id| WorkId::parse(&id.map_err(db)?).ok_or(WorkError::Invalid))
        .collect()
}

type StartKey = (WorkId, WorkCommandId);

fn reserve(
    tx: &Transaction<'_>,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    space: SpaceId,
    (work, command): StartKey,
    session: WorkRuntimeSessionId,
) -> Result<(), WorkError> {
    let added = tx
        .execute(
            "INSERT INTO desk_agent_starts VALUES (?1,?2,?3,?4,?5,?6,'pending',NULL,NULL)
         ON CONFLICT(command_id) DO NOTHING",
            params![
                command.to_string(),
                profile.to_string(),
                space.to_string(),
                desk.to_string(),
                work.to_string(),
                session.to_string()
            ],
        )
        .map_err(db)?;
    if added != 1 {
        return Err(WorkError::Conflict);
    }
    Ok(())
}

fn start_proved(
    conn: &Connection,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    space: SpaceId,
    (work, command): StartKey,
) -> Result<Option<bool>, WorkError> {
    let receipt = conn.query_row(
        "SELECT s.state,e.execution_id,CASE WHEN length(CAST(c.body AS BLOB))<=?6 THEN c.body END
         FROM desk_agent_starts s
         LEFT JOIN work_commands c ON c.work_id=s.work_id AND c.command_id=s.command_id
         LEFT JOIN work_executions e ON e.work_id=s.work_id AND e.execution_id=s.execution_id
         WHERE s.command_id=?1 AND s.profile_id=?2 AND s.space_id=?3
            AND s.environment_id=?4 AND s.work_id=?5",
        params![command.to_string(), profile.to_string(), space.to_string(), desk.to_string(),
            work.to_string(), runtime_store::MAX_WORK_RECEIPT_BYTES],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?)),
    ).optional().map_err(db)?;
    match receipt {
        None => Ok(None),
        Some((state, _, _)) if state != "consumed" => Ok(Some(false)),
        Some((_, Some(execution), Some(body))) => {
            let receipt: runtime::WorkCommandReceipt =
                serde_json::from_str(&body).map_err(|_| WorkError::OutcomeUnknown)?;
            if receipt.command != command || receipt.execution.to_string() != execution {
                return Err(WorkError::OutcomeUnknown);
            }
            Ok(Some(true))
        }
        _ => Err(WorkError::OutcomeUnknown),
    }
}

pub(super) fn replay(
    conn: &Connection,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    space: SpaceId,
    command: WorkCommandId,
    input: DeskAgentReplayInput,
) -> Result<Option<DeskAgentReceipt>, WorkError> {
    let current = read_desk(conn, profile, desk)?;
    if current.space != space || current.lifecycle != WorkLifecycle::Active {
        return Err(WorkError::NotFound);
    }
    let key = command.to_string();
    let creation = conn
        .query_row(
            "SELECT environment_id,work_id,digest FROM desk_agent_commands WHERE command_id=?1",
            [&key],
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
    if let Some((environment, work, digest)) = creation {
        if environment != desk.to_string() {
            return Err(WorkError::NotFound);
        }
        let work = WorkId::parse(&work.ok_or(WorkError::NotFound)?).ok_or(WorkError::Invalid)?;
        match &input {
            DeskAgentReplayInput::Ask(ask) if creation_digest(false, ask)? == digest => {}
            DeskAgentReplayInput::Again => {}
            _ => return Err(WorkError::Conflict),
        }
        require_objective(conn, profile, desk, space, work)?;
        let started = start_proved(conn, profile, desk, space, (work, command))?.unwrap_or(false);
        return Ok(Some(DeskAgentReceipt::Start { work, started }));
    }

    let reservation = conn
        .query_row(
            "SELECT work_id FROM desk_agent_starts WHERE command_id=?1",
            [&key],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(db)?;
    if let Some(work) = reservation {
        let work = WorkId::parse(&work).ok_or(WorkError::Invalid)?;
        if !matches!(input, DeskAgentReplayInput::Continue(request) if work == request) {
            return Err(WorkError::Conflict);
        }
        require_objective(conn, profile, desk, space, work)?;
        let started = start_proved(conn, profile, desk, space, (work, command))?
            .ok_or(WorkError::Conflict)?;
        return Ok(Some(DeskAgentReceipt::Start { work, started }));
    }

    let (cancelled, count) = conn
        .query_row(
            "SELECT min(work_id),count(*) FROM desk_agent_starts
         WHERE environment_id=?1 AND state='cancelled' AND cancel_command_id=?2",
            params![desk.to_string(), key],
            |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, u32>(1)?)),
        )
        .map_err(db)?;
    if let Some(work) = cancelled {
        if count != 1 {
            return Err(WorkError::Conflict);
        }
        let work = WorkId::parse(&work).ok_or(WorkError::Invalid)?;
        if !matches!(input, DeskAgentReplayInput::Stop(request) if work == request) {
            return Err(WorkError::Conflict);
        }
        require_objective(conn, profile, desk, space, work)?;
        return Ok(Some(DeskAgentReceipt::Applied));
    }
    runtime_receipt(conn, profile, desk, space, command, input)
}

fn runtime_receipt(
    conn: &Connection,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    space: SpaceId,
    command: WorkCommandId,
    input: DeskAgentReplayInput,
) -> Result<Option<DeskAgentReceipt>, WorkError> {
    let mut statement = conn.prepare_cached(
        "SELECT c.work_id,c.request_digest,w.revision,
                CASE WHEN length(CAST(c.body AS BLOB))<=?3 THEN c.body END
         FROM (
             SELECT work_id FROM desk_agent_commands WHERE environment_id=?1 AND work_id IS NOT NULL
             UNION SELECT target FROM work_environment_refs WHERE environment_id=?1 AND kind='objective'
         ) d JOIN work_commands c ON c.work_id=d.work_id AND c.command_id=?2
         JOIN works w ON w.id=c.work_id LIMIT 2",
    ).map_err(db)?;
    let mut rows = statement
        .query(params![
            desk.to_string(),
            command.to_string(),
            runtime_store::MAX_WORK_RECEIPT_BYTES
        ])
        .map_err(db)?;
    let Some(row) = rows.next().map_err(db)? else {
        return Ok(None);
    };
    let work: String = row.get(0).map_err(db)?;
    let digest: Vec<u8> = row.get(1).map_err(db)?;
    let revision: u64 = row.get(2).map_err(db)?;
    let body: Option<String> = row.get(3).map_err(db)?;
    if rows.next().map_err(db)?.is_some() {
        return Err(WorkError::Conflict);
    }
    let work = WorkId::parse(&work).ok_or(WorkError::Invalid)?;
    require_objective(conn, profile, desk, space, work)?;
    let body = body.ok_or(WorkError::OutcomeUnknown)?;
    let receipt: runtime::WorkCommandReceipt =
        serde_json::from_str(&body).map_err(|_| WorkError::OutcomeUnknown)?;
    if receipt.command != command || receipt.applied_revision.get() > revision {
        return Err(WorkError::OutcomeUnknown);
    }
    // Desk runtime commands advance one revision when their receipt is written.
    let expected =
        WorkRevision::new(receipt.applied_revision.get() - 1).ok_or(WorkError::OutcomeUnknown)?;
    let execution = receipt.execution;
    use runtime::WorkRuntimeIntent as Intent;
    let intent = match input {
        DeskAgentReplayInput::Ask(ask) if ask.about == Some(work) && ask.context.is_empty() => {
            Intent::Steer {
                execution,
                text: ask.text,
            }
        }
        DeskAgentReplayInput::Stop(request) if work == request => Intent::Cancel {
            execution,
            intervention: None,
        },
        DeskAgentReplayInput::Answer {
            work: request,
            step,
            choice,
            option,
        } if work == request => {
            runtime_store::desk_answer_replay(conn, work, execution, step, choice, option)?
        }
        _ => return Err(WorkError::Conflict),
    };
    if runtime_store::desk_command_digest(expected, &intent)? != digest {
        return Err(WorkError::Conflict);
    }
    Ok(Some(DeskAgentReceipt::Applied))
}

fn creation_digest(again: bool, input: &DeskAgentCreate) -> Result<Vec<u8>, WorkError> {
    let encoded = serde_json::to_vec(&(again, input)).map_err(|_| WorkError::Invalid)?;
    Ok(Sha256::digest(encoded).to_vec())
}

pub(in crate::hub) fn check_start(
    tx: &Transaction<'_>,
    profile: ProfileId,
    spaces: &HashSet<SpaceId>,
    settings: Result<(), WorkError>,
    (work, command): StartKey,
    session: WorkRuntimeSessionId,
) -> Result<bool, WorkError> {
    let reservation = tx
        .query_row(
            "SELECT profile_id,space_id,environment_id,work_id,owner_session,state
         FROM desk_agent_starts WHERE command_id=?1",
            [command.to_string()],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            },
        )
        .optional()
        .map_err(db)?;
    let Some((owner, space, desk, request, incarnation, state)) = reservation else {
        return Ok(false);
    };
    if owner != profile.to_string() || request != work.to_string() {
        return Err(WorkError::NotFound);
    }
    let space = SpaceId::parse(&space).ok_or(WorkError::Invalid)?;
    let desk = WorkEnvironmentId::parse(&desk).ok_or(WorkError::Invalid)?;
    if !spaces.contains(&space) {
        return Err(WorkError::NotFound);
    }
    require_objective(tx, profile, desk, space, work)?;
    if state == "consumed" {
        return match start_proved(tx, profile, desk, space, (work, command))? {
            Some(true) => Ok(false),
            _ => Err(WorkError::OutcomeUnknown),
        };
    }
    if incarnation != session.to_string() || state != "pending" {
        return Err(WorkError::Conflict);
    }
    settings?;
    let selected = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_environment_selection WHERE space_id=?1 AND environment_id=?2)",
        params![space.to_string(), desk.to_string()], |row| row.get::<_, bool>(0),
    ).map_err(db)?;
    if !selected {
        return Err(WorkError::NotFound);
    }
    let record = record(
        tx,
        profile,
        desk,
        work,
        runtime_store::RuntimeClock {
            session,
            tick_ms: 0,
        },
    )?;
    validate_agent_context(tx, profile, desk, space, &record.context)?;
    Ok(true)
}

pub(in crate::hub) fn consume_start(
    tx: &Transaction<'_>,
    (work, command): StartKey,
    receipt: &runtime::WorkCommandReceipt,
) -> Result<(), WorkError> {
    if receipt.command != command
        || tx
            .execute(
                "UPDATE desk_agent_starts SET state='consumed',execution_id=?3
         WHERE command_id=?1 AND work_id=?2 AND state='pending'",
                params![
                    command.to_string(),
                    work.to_string(),
                    receipt.execution.to_string()
                ],
            )
            .map_err(db)?
            != 1
    {
        return Err(WorkError::OutcomeUnknown);
    }
    Ok(())
}

fn pending_start(
    conn: &Connection,
    work: WorkId,
    clock: runtime_store::RuntimeClock,
) -> Result<bool, WorkError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM desk_agent_starts
            WHERE work_id=?1 AND owner_session=?2 AND state='pending')",
        params![work.to_string(), clock.session.to_string()],
        |row| row.get(0),
    )
    .map_err(db)
}

pub(super) fn cancel_start(
    tx: &Transaction<'_>,
    work: WorkId,
    command: Option<WorkCommandId>,
    session: WorkRuntimeSessionId,
) -> Result<bool, WorkError> {
    let command = command.map(|id| id.to_string());
    if let Some(command) = &command {
        let replayed: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM desk_agent_starts WHERE work_id=?1 AND cancel_command_id=?2)",
            params![work.to_string(), command], |row| row.get(0),
        ).map_err(db)?;
        if replayed {
            return Ok(true);
        }
    }
    let changed = tx
        .execute(
            "UPDATE desk_agent_starts SET state='cancelled',cancel_command_id=?3
         WHERE work_id=?1 AND owner_session=?2 AND state='pending'",
            params![work.to_string(), session.to_string(), command],
        )
        .map_err(db)?;
    Ok(changed != 0)
}

pub(super) fn continue_request(
    tx: &Transaction<'_>,
    profile: ProfileId,
    (desk, space): (WorkEnvironmentId, SpaceId),
    (work, command): StartKey,
    (expected, orphaned, may_create): (WorkRevision, Vec<WorkExecutionId>, bool),
    clock: runtime_store::RuntimeClock,
) -> Result<DeskReply, WorkError> {
    require_objective(tx, profile, desk, space, work)?;
    let mut record = record(tx, profile, desk, work, clock)?;
    let revision = record.work.work.revision;
    if let Some(started) = start_proved(tx, profile, desk, space, (work, command))? {
        let create_command: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM desk_agent_commands WHERE command_id=?1)",
                [command.to_string()],
                |row| row.get(0),
            )
            .map_err(db)?;
        if create_command {
            return Err(WorkError::Conflict);
        }
        return Ok(DeskReply::AgentCreated {
            work,
            revision,
            replayed: true,
            started,
        });
    }
    if !may_create || revision != expected {
        return Err(WorkError::Conflict);
    }
    record.work.interrupted.extend(orphaned);
    let run = match record.state() {
        DeskRequestState::Settled(run) => run,
        DeskRequestState::Unknown { .. } => return Err(WorkError::OutcomeUnknown),
        DeskRequestState::Active(_) | DeskRequestState::Starting => return Err(WorkError::Running),
        _ => return Err(WorkError::Conflict),
    };
    if !run.agent_budget_ended()
        || !record.work.executions.iter().all(|run| {
            run.steps
                .iter()
                .all(|step| desk_budget_step_can_repeat(&step.kind))
        })
    {
        return Err(WorkError::OutcomeUnknown);
    }
    if tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM desk_agent_commands WHERE work_id=?1)",
            [work.to_string()],
            |row| row.get::<_, bool>(0),
        )
        .map_err(db)?
    {
        reserve(tx, profile, desk, space, (work, command), clock.session)?;
    } else {
        return Err(WorkError::NotFound);
    }
    Ok(DeskReply::AgentCreated {
        work,
        revision,
        replayed: false,
        started: false,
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

pub(super) enum CreateRequest {
    Ask,
    Again {
        expected: WorkRevision,
        orphaned: Vec<WorkExecutionId>,
        may_create: bool,
    },
}

pub(super) fn create(
    tx: &Transaction<'_>,
    profile: ProfileId,
    (desk, space): (WorkEnvironmentId, SpaceId),
    input: DeskAgentCreate,
    clock: runtime_store::RuntimeClock,
    request: CreateRequest,
) -> Result<DeskReply, WorkError> {
    let current = read_desk(tx, profile, desk)?;
    if current.space != space || current.lifecycle != WorkLifecycle::Active {
        return Err(WorkError::NotFound);
    }
    let again = matches!(request, CreateRequest::Again { .. });
    let digest = creation_digest(again, &input)?;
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
        if prior != digest {
            return Err(WorkError::Conflict);
        }
        if owner_of(tx, work)? != Some(desk) {
            return Err(WorkError::NotFound);
        }
        let snapshot = super::super::read(tx, profile, work)?;
        let started =
            start_proved(tx, profile, desk, space, (work, input.command))?.unwrap_or(false);
        return Ok(DeskReply::AgentCreated {
            work,
            revision: snapshot.revision,
            replayed: true,
            started,
        });
    }
    match request {
        CreateRequest::Again {
            may_create: false, ..
        } => {
            return Err(WorkError::NotFound);
        }
        CreateRequest::Ask => {}
        CreateRequest::Again {
            expected,
            orphaned,
            may_create: true,
        } => {
            let original = input.about.ok_or(WorkError::Invalid)?;
            let mut original = record(tx, profile, desk, original, clock)?;
            if original.work.work.revision != expected {
                return Err(WorkError::Conflict);
            }
            original.work.interrupted.extend(orphaned);
            match original.state() {
                DeskRequestState::Settled(_) | DeskRequestState::Interrupted => {}
                DeskRequestState::Unknown { .. } => return Err(WorkError::OutcomeUnknown),
                DeskRequestState::Starting | DeskRequestState::Active(_) => {
                    return Err(WorkError::Running)
                }
                DeskRequestState::NotStarted => return Err(WorkError::Conflict),
            }
        }
    }
    validate_agent_context(tx, profile, desk, space, &input.context)?;
    if objective_ids(tx, desk)?.len() >= MAX_DESK_AGENTS {
        return Err(WorkError::Capacity);
    }
    let root =
        match input.about {
            Some(parent) => {
                if owner_of(tx, parent)? != Some(desk) {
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
    super::threads::record(
        tx,
        &desk.to_string(),
        &work.to_string(),
        &snapshot.objective,
        i64::try_from(work.timestamp_ms()).map_err(|_| WorkError::Invalid)?,
        input.source_moment.as_deref(),
        false,
    )
    .map_err(db)?;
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
    reserve(
        tx,
        profile,
        desk,
        space,
        (work, input.command),
        clock.session,
    )?;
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
        pending_start: pending_start(conn, work, clock)?,
        expired_waits: runtime_store::expired_waits(conn, work, clock)?,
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
    let mut ids = objective_ids(conn, desk)?;
    ids.retain(|id| owner_of(conn, *id).is_ok_and(|owner| owner == Some(desk)));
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
    {
        return Err(WorkError::NotFound);
    }
    Ok(snapshot)
}

pub(super) fn forget(
    tx: &Transaction<'_>,
    profile: ProfileId,
    (desk, space): (WorkEnvironmentId, SpaceId),
    work: WorkId,
    expected: WorkRevision,
    orphaned: Vec<WorkExecutionId>,
    clock: runtime_store::RuntimeClock,
) -> Result<bool, WorkError> {
    let current = require_objective(tx, profile, desk, space, work)?;
    let mut record = record(tx, profile, desk, work, clock)?;
    if record.work.work.revision != expected {
        return Err(WorkError::Conflict);
    }
    record.work.interrupted.extend(orphaned);
    if matches!(
        record.state(),
        DeskRequestState::Active(_) | DeskRequestState::Unknown { active: true, .. }
    ) {
        return Err(WorkError::Running);
    }
    cancel_start(tx, work, None, clock.session)?;
    if let Some(element) = current.elements.iter().find(|element| {
        element.reference == WorkEnvironmentReference::Objective { objective: work }
    }) {
        let edited = current.edit(
            WorkEnvironmentEdit::Remove {
                element: element.id,
            },
            WorkElementId::generate(),
            WorkAreaId::generate(),
            WorkRelationId::generate(),
        )?;
        super::super::environment_store::write(tx, &edited, false)?;
    }
    if holders_of(tx, work)?.is_empty() {
        retire_work(tx, work, expected)?;
        return Ok(true);
    }
    tx.execute(
        "DELETE FROM desk_moments WHERE work=?1 AND desk=?2",
        params![work.to_string(), desk.to_string()],
    )
    .map_err(db)?;
    tx.execute(
        "UPDATE desk_agent_commands SET work_id=NULL WHERE work_id=?1 AND environment_id=?2",
        params![work.to_string(), desk.to_string()],
    )
    .map_err(db)?;
    Ok(false)
}
