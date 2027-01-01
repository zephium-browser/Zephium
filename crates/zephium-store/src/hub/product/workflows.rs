use super::*;

// Ordinary imported media remains profile-wide. A workflow picture
// inherits the space of the workflow that captured it.
pub(super) fn check_picture(db: &Connection, space: SpaceId, id: ResourceId) -> Result<()> {
    found(!db.prepare_cached("SELECT 1 FROM workflow_pictures p JOIN workflows w ON w.id=p.workflow WHERE p.picture=?1 AND w.space IS NOT ?2")?.exists(params![id.to_string(),space.to_string()])?)
}

pub(super) fn list(db: &Connection, space: SpaceId) -> Result<Vec<Workflow>> {
    db.prepare_cached("SELECT definition FROM workflows WHERE space=?1 ORDER BY command_key")?
        .query_map([space.to_string()], |r| decode(r.get_ref(0)?.as_str()?))?
        .collect()
}
pub(super) fn detail(db: &Connection, space: SpaceId, id: ResourceId) -> Result<WorkflowDetail> {
    let (workflow,last_good)=db.query_row("SELECT definition,result FROM workflows w LEFT JOIN runs r ON r.id=w.last_good AND r.workflow=w.id WHERE w.id=?1 AND w.space=?2",
        params![id.to_string(),space.to_string()],|r| Ok((decode(r.get_ref(0)?.as_str()?)?,r.get::<_,Option<String>>(1)?.as_deref().map(decode).transpose()?)))?;
    let runs = db
        .prepare_cached(
            "SELECT id FROM runs WHERE workflow=?1 ORDER BY started DESC,id DESC LIMIT 200",
        )?
        .query_map([id.to_string()], |r| parse(r.get(0)?))?
        .collect::<Result<_>>()?;
    Ok(WorkflowDetail {
        workflow,
        runs,
        last_good,
    })
}
pub(super) fn knowledge(db: &Connection) -> Result<Vec<Knowledge>> {
    db.prepare_cached("SELECT id,text,source,learned_by,applies,created_ms FROM work_memories ORDER BY created_ms DESC,id")?
        .query_map([],|r|Ok(Knowledge{id:parse(r.get(0)?)?,text:r.get(1)?,source:r.get(2)?,learned_by:decode(r.get_ref(3)?.as_str()?)?,applies:decode(r.get_ref(4)?.as_str()?)?,learned_ms:r.get(5)?}))?.collect()
}

impl Edit<'_> {
    pub(super) fn validate_owner(&self, owner: Owner) -> Result<()> {
        found(match owner{
            Owner::Workflow(id)=>self.db.prepare_cached("SELECT 1 FROM workflows WHERE id=?1 AND space=?2")?.exists(params![id.to_string(),self.scope.space.to_string()])?,
            Owner::OutsideAgent(id)=>contains(self.db,"SELECT 1 FROM agent_sessions WHERE id=?1 UNION ALL SELECT 1 FROM agent_acp_agents WHERE id=?1",id)?,
            _=>true,
        })
    }

    pub(super) fn learn(
        &mut self,
        value: String,
        source: String,
        owner: Owner,
        applies: AppliesTo,
    ) -> Result<()> {
        require(bounded(&value, 1120) && bounded(&source, 8192))?;
        self.validate_owner(owner)?;
        match applies {
            AppliesTo::Profile => {}
            AppliesTo::Space(space) => require(space == self.scope.space)?,
            AppliesTo::Workspace(id) => {
                canvas::workspace(self.db, id, Some(self.scope.space))?;
            }
        }
        let id = ResourceId::generate();
        self.db.execute("INSERT INTO work_memories(id,text,kind,created_ms,source,learned_by,applies) VALUES(?1,?2,'fact',?3,?4,?5,?6)",
            params![id.to_string(),value,self.now,source,json(&owner)?,json(&applies)?])?;
        self.changes.push(Change::Learned(id));
        Ok(())
    }

    pub(super) fn save_workflow(&mut self, w: Workflow) -> Result<()> {
        require(w.valid())?;
        let key = w.id.to_string();
        require(!contains(
            self.db,
            "SELECT 1 FROM runs WHERE workflow=?1 AND state IN ('running','needs_you','waiting')",
            &key,
        )?)?;
        let mut seen = std::collections::HashSet::new();
        for p in &w.collects {
            require(seen.insert(p.id) && !self.db.prepare_cached("SELECT 1 FROM workflows w,json_each(w.definition,'$.collects') j WHERE w.id<>?1 AND j.value ->> '$.id'=?2")?
                .exists(params![key,p.id.to_string()])?)?;
        }
        let body = json(&w)?;
        limit(body.len() <= 262144)?;
        let space = self.scope.space.to_string();
        found(self.db.execute(
            "INSERT INTO workflows(id,command_key,definition,space) VALUES(?1,?2,?3,?4)
            ON CONFLICT(id) DO UPDATE SET command_key=excluded.command_key,definition=excluded.definition WHERE workflows.space=excluded.space",
            params![key, format!("{space}:{}",w.command), body,space],
        )? == 1)?;
        self.changes.push(Change::Workflow(w.id));
        Ok(())
    }

    pub(super) fn start_run(
        &mut self,
        owner: Owner,
        title: String,
        cards: Vec<CardId>,
        aside: bool,
    ) -> Result<()> {
        require(owner != Owner::Person && bounded(&title, 1024))?;
        self.validate_owner(owner)?;
        let w = self.current()?;
        canvas::check_cards(self.db, w, &cards)?;
        let id = ResourceId::generate();
        let context = TaskContext {
            owner,
            workspace: Some(w),
            cards,
            source: None,
            watch: None,
        };
        let workflow = if let Owner::Workflow(id) = owner {
            self.changes.push(Change::Workflow(id));
            Some(id.to_string())
        } else {
            None
        };
        self.db.execute("INSERT INTO runs(id,title,workflow,context,state,started,changed)
            VALUES(?1,?2,?3,CASE WHEN ?7 THEN json_set(?4,'$.aside',json('true')) ELSE ?4 END,'running',?5,?6)",
            params![id.to_string(),title,workflow,json(&context)?,self.now,self.next,aside])?;
        self.changes.push(Change::Task(id));
        self.touch(w)
    }

    pub(super) fn place_talk(&mut self, id: ResourceId) -> Result<()> {
        found(
            self.db.execute(
                "UPDATE runs SET context=json_remove(context,'$.aside'),changed=?2 WHERE id=?1",
                params![id.to_string(), self.next],
            )? == 1,
        )?;
        self.changes.push(Change::Task(id));
        Ok(())
    }

    pub(super) fn set_run(
        &mut self,
        id: ResourceId,
        state: TaskState,
        mut result: Option<ResultBoard>,
    ) -> Result<()> {
        let db = self.db;
        let t = tasks::task(db, id)?;
        // A finished answer goes on once the person replied to what it asks.
        let again = t.state == TaskState::Done
            && state == TaskState::Running
            && t.context.owner == Owner::Agent;
        // An agent that was asked for more has another result. Where the
        // plan stands was settled by the first.
        let more = t.state == TaskState::Done
            && state == TaskState::Done
            && result.is_some()
            && matches!(t.context.owner, Owner::Agent | Owner::OutsideAgent(_));
        require(
            t.run
                && (again || more || !t.state.closed())
                && !matches!(state, TaskState::Inbox | TaskState::Ready),
        )?;
        let w = t.context.workspace.ok_or(DbError::InvalidQuery)?;
        canvas::workspace(db, w, Some(self.scope.space))?;
        require(
            result.is_none()
                || state == TaskState::Done
                // Why it stopped by itself.
                || state == TaskState::Waiting && t.context.owner == Owner::Agent
                || matches!(t.context.owner, Owner::Workflow(_)),
        )?;
        if let Some(board) = &result {
            if let Some(picture) = board.picture {
                require(t.context.owner == Owner::Agent)?;
                check_picture(db, self.scope.space, picture)?;
                found(
                    db.prepare_cached(
                        "SELECT 1 FROM placements p JOIN cards c ON c.id=p.card
                    WHERE p.workspace=?1 AND p.removed=0 AND c.kind ->> '$.Image'=?2",
                    )?
                    .exists(params![w.to_string(), picture.to_string()])?,
                )?;
            }
            require(text(&board.summary, 8192) && board.pieces.len() <= 64)?;
            require(board.shows.len() <= 4 && board.shows.iter().all(|at| text(&at.url, 2048)))?;
            require(board.came.as_ref().is_none_or(Came::valid))?;
        }
        if let Owner::Workflow(workflow) = t.context.owner {
            let previous = detail(db, self.scope.space, workflow)?;
            let key = workflow.to_string();
            require(state != TaskState::Done || result.is_some())?;
            if let Some(board) = &mut result {
                let mut expected: std::collections::HashSet<_> =
                    previous.workflow.collects.iter().map(|p| p.id).collect();
                for piece in &mut board.pieces {
                    let prior = previous
                        .last_good
                        .as_ref()
                        .and_then(|b| b.pieces.iter().find(|p| p.id == piece.id));
                    piece.previous = prior.and_then(|old| {
                        if piece.stale
                            || (old.captured_ms == piece.captured_ms
                                && old.picture == piece.picture
                                && old.value == piece.value)
                        {
                            old.previous.clone()
                        } else {
                            old.baseline()
                        }
                    });
                    require(expected.remove(&piece.id))?;
                    if piece.stale {
                        // Only the exact last reading may be carried forward.
                        require(
                            state != TaskState::Done
                                && previous.last_good.as_ref().is_some_and(|prior| {
                                    prior.pieces.iter().any(|old| {
                                        old.id == piece.id
                                            && old.value == piece.value
                                            && old.picture == piece.picture
                                            && old.captured_ms == piece.captured_ms
                                    })
                                }),
                        )?;
                        continue;
                    }
                    require(
                        bounded(&piece.value, 8192) && (0..=self.now).contains(&piece.captured_ms),
                    )?;
                    found(contains(
                        db,
                        "SELECT 1 FROM user_resources WHERE id=?1 AND kind='media' AND body ->> '$.content.asset.kind'='image' AND trashed=0",
                        piece.picture,
                    )?)?;
                    check_picture(db, self.scope.space, piece.picture)?;
                    db.execute(
                        "INSERT OR IGNORE INTO workflow_pictures VALUES(?1,?2)",
                        params![piece.picture.to_string(), key],
                    )?;
                }
                require(state != TaskState::Done || expected.is_empty())?;
                if state.closed() {
                    // A partial board must retain every previously available piece.
                    require(previous.last_good.as_ref().is_none_or(|old| {
                        old.pieces.iter().all(|piece| !expected.contains(&piece.id))
                    }))?;
                    let mut cards = Vec::new();
                    for c in &previous.workflow.collects {
                        if board.pieces.iter().any(|p| p.id == c.id && !p.stale)
                            && !contains(
                                db,
                                "SELECT 1 FROM cards WHERE kind ->> '$.Piece'=?1",
                                c.id,
                            )?
                        {
                            cards.push((
                                Open::Reference {
                                    kind: CardKind::Piece(c.id),
                                    title: c.name.clone(),
                                },
                                None,
                            ));
                        }
                    }
                    let origin = t
                        .context
                        .cards
                        .first()
                        .copied()
                        .filter(|id| matches!(canvas::card(db, w, *id), Ok(Some(_))))
                        .map_or(Origin::Field, Origin::Card);
                    if !db.prepare_cached("SELECT 1 FROM placements JOIN cards ON id=card WHERE workspace=?1 AND kind ->> '$.WorkflowBoard'=?2")?.exists(params![w.to_string(),key])? {
                        cards.push((Open::Reference{kind:CardKind::WorkflowBoard(workflow),title:previous.workflow.name.clone()},None));
                    }
                    if !cards.is_empty() {
                        self.open(Open::Batch(cards), origin)?;
                    }
                    db.execute(
                        "UPDATE workflows SET last_good=?2 WHERE id=?1",
                        params![key, id.to_string()],
                    )?;
                }
            } else if matches!(state, TaskState::NeedsYou | TaskState::Cancelled)
                && let Some(mut board) = previous.last_good
            {
                for piece in &mut board.pieces {
                    piece.stale = true;
                }
                db.execute("UPDATE runs SET result=?2 WHERE id=(SELECT last_good FROM workflows WHERE id=?1)",params![key,json(&board)?])?;
            }
            self.changes.push(Change::Workflow(workflow));
        } else {
            require(result.as_ref().is_none_or(|b| b.pieces.is_empty()))?;
        }
        found(
            db.execute(
                "UPDATE runs SET state=?2,result=?3,finished=?4,review=?5 AND context ->> '$.aside' IS NULL,changed=?6 WHERE id=?1",
                params![
                    id.to_string(),
                    tag(state)?,
                    result.as_ref().map(json).transpose()?,
                    state.closed().then_some(self.now),
                    state == TaskState::Done,
                    self.next
                ],
            )? == 1,
        )?;
        self.changes.push(Change::Task(id));
        if state.closed() {
            db.execute(
                "UPDATE remote_work SET lease=NULL WHERE run=?1",
                [id.to_string()],
            )?;
        }
        if !more {
            self.follow(id, state, result.as_ref().map(|b| b.summary.as_str()))?;
        }
        self.touch(w)
    }
}
