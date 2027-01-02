use super::super::resources;
use super::steps::Also;
use super::*;
use zephium_core::resources::{DocumentNode, NoteDocument, ResourceContent, ResourceDraft};

/// Window edits share the product transaction, revision and change feed.
pub enum CanvasEdit {
    Document(LocalPdf, (i32, i32), Option<CardId>),
    FileNote(ResourceId, String, bool),
    Planner(PlannerEdit),
    Drive(Drive),
    Intent(Intent),
    App(AppAction),
    SidebarScroll(u32),
    /// Words or an address, and the page here they were taken out of.
    DropText(String, Bounds, Option<CardId>),
    ReorderRows(Vec<CardId>, Option<CardId>),
    RenameRow(CardId, String),
    ReorderRow {
        card: CardId,
        after: Option<CardId>,
    },
    KeepAnswer(CardId, bool),
    KeepNote(CardId, String),
    /// Two searches stand beside each other, as these are from the left.
    Compare([CardId; 2], bool),
    SuggestName(String),
    OpenAddress {
        url: String,
        title: String,
    },
    /// Only the first result for the exact opening operation. A placement may have moved.
    FinishSearch {
        card: CardId,
        opened: Revision,
        /// What the search is called now that it is known what it found.
        title: String,
        results: String,
    },
    ClaimWorkflow {
        workflow: Workflow,
        day: Date,
        minute: u16,
    },

    /// A child the window opened with its own browsing session.
    BrowseChild {
        parent: CardId,
        url: String,
        title: String,
    },
    /// Only a person opening this exact revision may switch partitions.
    Visit {
        card: CardId,
        changed: Revision,
    },
    AnonymousPages(Box<dyn FnOnce(Vec<CardId>) + Send>),
    LoadRun {
        run: ResourceId,
        reply: Box<dyn FnOnce(Vec<u8>) + Send>,
    },
    SaveRun {
        run: ResourceId,
        previous: u64,
        bytes: Vec<u8>,
    },
    RestoreSpace(Revision),
    OrderSpace(SpaceId, usize),
    Reopen(CardId, Revision),
    Remove(Vec<CardId>),
    RemovePrivate(Vec<CardId>),
    Grow(CardId, (u16, u16)),
    Place(Vec<(CardId, Bounds)>),
    /// Pages of other workspaces of this space move here, in one step. A
    /// workspace without a name takes this one.
    TakeIn(Vec<(WorkspaceId, CardId)>, String),
    Undo,
    Redo,
    BringBack(Vec<CardId>),
    /// The canvas becomes what it was at this time, as one step.
    GoBackTo(i64),
    /// How it was then, or when they left it last, without changing anything.
    AsItWas(Option<i64>, AsItWas),
    /// Somebody opened the row this card is in.
    Used(CardId),
    /// What a run did here, where it still is as the run left it.
    TakeBackRun(ResourceId),
    Leave,
    Enter {
        leaving: Option<WorkspaceId>,
        sidebar: SpaceId,
    },
    Note {
        note: Option<ResourceId>,
        text: String,
    },
    /// Direct typing in a note already open on the canvas.
    TypedNote(ResourceId, String),
    /// A new note as large as a page.
    Paper(String),
    /// A note an agent put there, originating from that agent's card.
    NoteBy(CardId, String),
    /// One agent goes on where another stopped: what lies here because of the
    /// first is the second's from now on.
    GoesOn {
        from: CardId,
        to: CardId,
    },
    Reorder {
        workspace: WorkspaceId,
        to: usize,
    },
    Media {
        name: String,
        bytes: Vec<u8>,
        center: (i32, i32),
        from: Option<CardId>,
    },
}

impl CanvasEdit {
    pub(super) fn metadata(&self, scope: Scope) -> Option<String> {
        match self {
            Self::Intent(intent) => edits::metadata(scope, intent),
            Self::TypedNote(id, _) | Self::FileNote(id, ..) | Self::Note { note: Some(id), .. } => {
                Some(format!("note:{id}"))
            }
            Self::Reorder { .. } => Some(format!("order:{}", scope.space)),
            _ => None,
        }
    }

    pub(super) fn conflicts(&self, db: &Connection, scope: Scope, base: Revision) -> Result<bool> {
        if matches!(
            self,
            Self::Drive(_)
                | Self::Leave
                | Self::LoadRun { .. }
                | Self::SaveRun { .. }
                | Self::AnonymousPages(_)
                | Self::AsItWas(..)
                | Self::Used(_)
        ) {
            return Ok(false);
        }
        if let Self::Planner(edit) = self {
            return super::planner::conflicts(db, scope, base, edit);
        }
        if let Self::Intent(intent) = self {
            return edits::conflicts(db, scope, base, intent);
        }
        // Conversion appends a new tile and removes this exact placement.
        // Saving the camera behind it does not change the page being dragged.
        if let Self::App(AppAction::Make(id)) = self {
            return edits::conflicts(db, scope, base, &Intent::Remove(*id));
        }
        if matches!(
            self,
            Self::OrderSpace(..)
                | Self::RestoreSpace(_)
                | Self::Undo
                | Self::Redo
                | Self::GoBackTo(_)
                | Self::TakeBackRun(_)
                | Self::TakeIn(..)
                | Self::BringBack(_)
                | Self::App(_)
                | Self::ReorderRows(..)
                | Self::RenameRow(..)
                | Self::ReorderRow { .. }
                | Self::KeepAnswer(..)
                | Self::SuggestName(_)
                | Self::ClaimWorkflow { .. }
        ) {
            return Ok(true);
        }
        if let Self::Place(moves) = self {
            limit(moves.len() <= MAX_SELECTION)?;
            for &(card, bounds) in moves {
                if edits::conflicts(
                    db,
                    scope,
                    base,
                    &Intent::Place {
                        card,
                        bounds,
                        by: PlacedBy::Person,
                    },
                )? {
                    return Ok(true);
                }
            }
        }
        if let Self::Remove(ids) | Self::RemovePrivate(ids) = self {
            limit(ids.len() <= MAX_SELECTION)?;
            for id in ids {
                if edits::conflicts(db, scope, base, &Intent::Remove(*id))? {
                    return Ok(true);
                }
            }
        }
        if edits::conflicts(db, scope, base, &Intent::Enter)? {
            return Ok(true);
        }
        // Typing can supersede an automatic change but never another editor.
        let key = match self {
            Self::TypedNote(..) => self.metadata(scope).map(|key| format!("typing:{key}")),
            _ => self.metadata(scope),
        };
        match key {
            Some(key) => db
                .prepare_cached("SELECT 1 FROM edit_revisions WHERE key=?1 AND changed>?2")?
                .exists(params![key, base]),
            None => Ok(false),
        }
    }
}

/// What was closed here last, as it was closed.
pub(super) fn closed(db: &Connection, w: WorkspaceId) -> Result<Vec<ClosedPage>> {
    db.prepare_cached(
        "SELECT c.id,s.revision,substr(coalesce(nullif(c.title,''),nullif(p.title,''),p.url),1,256),p.url,s.at/1000
         FROM placements a JOIN steps s ON s.workspace=a.workspace AND s.revision=a.changed
         JOIN step_changes x ON x.step=s.id AND x.thing=a.card AND x.field='removed' AND x.after=1
         JOIN cards c ON c.id=a.card JOIN pages p ON p.id=(c.kind ->> '$.Page')
         WHERE a.workspace=?1 AND a.removed=1 AND p.anonymous=0
         ORDER BY s.revision DESC,a.ordinal DESC,c.id LIMIT 32",
    )?
    .query_map([w.to_string()], |r| {
        Ok(ClosedPage {
            card: parse(r.get(0)?)?,
            revision: r.get(1)?,
            title: r.get(2)?,
            url: r.get(3)?,
            at: Some(r.get(4)?).filter(|at| *at > 0),
        })
    })?
    .collect()
}

/// Who is told how the canvas was.
pub type AsItWas = Box<dyn FnOnce(Earlier) + Send>;

impl ProductStore {
    pub fn resume(&self) -> std::result::Result<Option<(SpaceId, WorkspaceId)>, Error> {
        self.db.query_row("SELECT last_space,last_workspace FROM product JOIN live_workspaces ON id=last_workspace
            WHERE archived=0 AND space_id=last_space AND EXISTS (SELECT 1 FROM spaces WHERE id=last_space AND removed=0)",[],
            |r| Ok((parse(r.get(0)?)?,parse(r.get(1)?)?))).optional().map_err(error)
    }
}

impl Edit<'_> {
    fn take_in(
        &mut self,
        w: WorkspaceId,
        cards: Vec<(WorkspaceId, CardId)>,
        name: String,
    ) -> Result<()> {
        let db = self.db;
        let space = self.scope.space;
        require(!cards.is_empty() && text(&name, 1024))?;
        limit(cards.len() <= MAX_SELECTION)?;
        let mut from: Vec<(WorkspaceId, Vec<CardId>)> = Vec::new();
        for &(src, id) in &cards {
            canvas::workspace(db, src, Some(space))?;
            // One opened by an agent is still the agent's to look at.
            found(
                db.prepare_cached(
                    "SELECT 1 FROM placements p JOIN cards c ON c.id=p.card
                    JOIN pages a ON a.id=c.kind ->> '$.Page'
                    WHERE p.workspace=?1 AND p.card=?2 AND p.removed=0 AND a.anonymous=0",
                )?
                .exists(params![src.to_string(), id.to_string()])?,
            )?;
            match from.iter_mut().find(|(at, _)| *at == src) {
                Some((_, ids)) => ids.push(id),
                None => from.push((src, vec![id])),
            }
        }
        if !name.trim().is_empty() {
            home::suggest(db, w, &name)?;
        }
        let corner = canvas::corner(db, w, GroupId::generate())?;
        let mut rows = canvas::Rows::new(corner, cards.len());
        for (src, ids) in &from {
            self.scope.workspace = Some(*src);
            self.move_cards(ids.clone(), Destination::Existing(w))?;
        }
        self.scope.workspace = Some(w);
        // They lie beside each other, and each can be moved alone.
        for (_, id) in cards {
            let group = GroupId::generate();
            canvas::group(db, w, group, "")?;
            db.execute(
                "UPDATE placements SET grouping=?3,bounds=?4 WHERE workspace=?1 AND card=?2",
                params![
                    w.to_string(),
                    id.to_string(),
                    group.to_string(),
                    json(&rows.next(canvas::PAGE))?
                ],
            )?;
        }
        self.changes.push(Change::Groups(w));
        self.touch(w)
    }

    fn leave(&mut self, id: WorkspaceId) -> Result<()> {
        if self.db.execute(
            "UPDATE workspaces SET last_visit_ms=?2 WHERE id=?1 AND removed=0",
            params![id.to_string(), self.now],
        )? != 0
        {
            self.changes.push(Change::Visit(id, self.now));
        }
        Ok(())
    }

    pub(super) fn window(&mut self, edit: CanvasEdit) -> Result<()> {
        if let CanvasEdit::Intent(intent) = edit {
            return self.apply(intent);
        }
        let db = self.db;
        let space = self.scope.space;
        if let CanvasEdit::RestoreSpace(rev) = edit {
            found(
                rev > 0
                    && db
                        .prepare_cached("SELECT 1 FROM spaces WHERE id=?1 AND removed=?2")?
                        .exists(params![space.to_string(), rev])?,
            )?;
            return self.apply(Intent::UndoRemoveSpace);
        }
        found(contains(
            db,
            "SELECT 1 FROM spaces WHERE id=?1 AND removed=0",
            space,
        )?)?;
        if let CanvasEdit::Reorder { workspace, to } = edit {
            if let Some(owner) = self.scope.workspace {
                canvas::workspace(db, owner, Some(space))?;
            }
            let mut list=db.prepare_cached("SELECT id FROM live_workspaces WHERE space_id=?1 AND day IS NULL AND archived=0 ORDER BY sort_order,id")?
                .query_map([space.to_string()],|r| parse(r.get(0)?))?.collect::<Result<Vec<WorkspaceId>>>()?;
            let at = list
                .iter()
                .position(|id| *id == workspace)
                .ok_or(DbError::QueryReturnedNoRows)?;
            if let Some(owner) = self.scope.workspace
                && to.saturating_sub(1) != at
            {
                self.remember(owner, Some(&Also::WorkspaceOrder(workspace, at + 1)))?;
            }
            list.remove(at);
            // The shell counts Today's pinned row.
            list.insert(to.saturating_sub(1).min(list.len()), workspace);
            let mut update = db.prepare_cached(
                "UPDATE workspaces SET sort_order=?2 WHERE id=?1 AND sort_order<>?2",
            )?;
            for (i, id) in list.into_iter().enumerate() {
                if update.execute(params![id.to_string(), i + 1])? > 0 {
                    self.changes.push(Change::Workspace(id));
                }
            }
            return Ok(());
        }
        let w = self.current()?;
        let current = canvas::workspace(db, w, Some(space))?;
        let private = matches!(edit, CanvasEdit::RemovePrivate(_));
        match edit {
            CanvasEdit::RestoreSpace(_) => Err(DbError::InvalidQuery),
            CanvasEdit::OrderSpace(id, to) => {
                require(space == id)?;
                let mut ids = db
                    .prepare_cached("SELECT id FROM spaces WHERE removed=0 ORDER BY position,id")?
                    .query_map([], |r| parse(r.get(0)?))?
                    .collect::<Result<Vec<SpaceId>>>()?;
                require(to < ids.len())?;
                ids.retain(|v| *v != id);
                ids.insert(to, id);
                for (n, item) in ids.into_iter().enumerate() {
                    if db.execute(
                        "UPDATE spaces SET position=?1 WHERE id=?2 AND position<>?1",
                        params![n, item.to_string()],
                    )? > 0
                    {
                        self.changes.push(Change::Space(item));
                    }
                }
                Ok(())
            }
            CanvasEdit::OpenAddress { url, title } => {
                self.open(Open::Page { url, title }, Origin::Field)?;
                let Some(Change::Card(_, id)) = self.changes.first().copied() else {
                    return Err(DbError::InvalidQuery);
                };
                self.clear_front(w, id)?;
                found(db.execute("UPDATE placements SET opened=1 WHERE workspace=?1 AND card=?2 AND removed=0",params![w.to_string(),id.to_string()])?==1)?;
                Ok(())
            }
            CanvasEdit::Drive(action) => self.drive(action),
            CanvasEdit::Planner(action) => self.plan(action),
            CanvasEdit::App(action) => {
                if let AppAction::Reorder(id, to) = action {
                    let at = db
                        .prepare_cached("SELECT count(*) FROM apps WHERE (position,id)<(SELECT position,id FROM apps WHERE id=?1)")?
                        .query_row([id.to_string()], |r| r.get(0))?;
                    if at != to {
                        self.remember(w, Some(&Also::AppOrder(id, at)))?;
                    }
                }
                self.app(w, action)
            }
            CanvasEdit::KeepAnswer(card, kept) => self.keep_answer(w, card, kept),
            CanvasEdit::ReorderRows(ids, after) => self.reorder_rows(w, &ids, after),
            CanvasEdit::RenameRow(id, name) => {
                require(bounded(&name, 1024))?;
                found(home::outline(db, w)?.contains(&id))?;
                db.execute(
                    "UPDATE cards SET title=?2 WHERE id=?1",
                    params![id.to_string(), name],
                )?;
                self.refresh(id)?;
                home::name(db, w)
            }
            CanvasEdit::ReorderRow { card, after } => self.reorder_rows(w, &[card], after),
            CanvasEdit::SidebarScroll(scroll) => {
                db.execute(
                    "INSERT INTO space_home(space,workspace,scroll) VALUES(?1,?2,?3)
                    ON CONFLICT(space) DO UPDATE SET scroll=excluded.scroll",
                    params![space.to_string(), w.to_string(), scroll],
                )?;
                self.changes.push(Change::Space(space));
                Ok(())
            }
            CanvasEdit::FinishSearch {
                card,
                opened,
                title,
                results,
            } => {
                require(bounded(&title, 2048))?;
                let body = zephium_core::work::desk::DeskSearchBody::new(results)
                    .map_err(|_| DbError::InvalidQuery)?;
                let kind: CardKind = db.query_row(
                    "SELECT c.kind FROM cards c JOIN opened_cards o ON c.id=o.card
                    WHERE o.revision=?1 AND o.workspace=?2 AND c.id=?3 AND c.origin=?4
                    AND EXISTS(SELECT 1 FROM placements p WHERE p.card=c.id AND p.removed=0)",
                    params![
                        opened,
                        w.to_string(),
                        card.to_string(),
                        json(&Origin::Field)?
                    ],
                    |r| decode(r.get_ref(0)?.as_str()?),
                )?;
                let CardKind::Search(search) = kind else {
                    return Err(DbError::InvalidQuery);
                };
                found(
                    db.execute(
                        "UPDATE searches SET results=?2 WHERE results IS NULL AND id=?1",
                        params![search.to_string(), body.as_str()],
                    )? == 1,
                )?;
                let query: String = db.query_row(
                    "SELECT query FROM searches WHERE id=?1",
                    [search.to_string()],
                    |r| r.get(0),
                )?;
                // What had to be asked a second time is called the same, and
                // so is what was named after the bare words meanwhile.
                db.execute(
                    "UPDATE cards SET title=?2 WHERE id=?1 OR title=?3
                    AND kind ->> '$.Search' IS NOT NULL AND id IN (
                        SELECT card FROM placements WHERE workspace=?4 AND removed=0)",
                    params![card.to_string(), title, query, w.to_string()],
                )?;
                db.execute(
                    "UPDATE workspaces SET name=?2 WHERE id=?1 AND name=?3",
                    params![w.to_string(), title, query],
                )?;
                self.refresh(card)
            }
            CanvasEdit::SuggestName(label) => {
                require(bounded(&label, 1024))?;
                home::suggest(db, w, &label)?;
                if current.name.is_empty()
                    && !canvas::workspace(db, w, Some(space))?.name.is_empty()
                {
                    self.touch(w)?;
                }
                Ok(())
            }
            CanvasEdit::ClaimWorkflow {
                workflow,
                day,
                minute,
            } => {
                let key = workflow.id.to_string();
                let schedule = workflow.schedule.as_ref().ok_or(DbError::InvalidQuery)?;
                require(
                    workflow.valid()
                        && day <= self.today
                        && minute == u16::from(schedule.hour) * 60 + u16::from(schedule.minute)
                        && (schedule.weekdays.is_empty()
                            || schedule.weekdays.contains(&(day.weekday() + 1))),
                )?;
                found(workflows::detail(db, space, workflow.id)?.workflow == workflow)?;
                if db.execute(
                    "INSERT INTO workflow_occurrences VALUES(?1,?2,?3)
                    ON CONFLICT(workflow) DO UPDATE SET day=excluded.day,minute=excluded.minute
                    WHERE (day,minute)<(excluded.day,excluded.minute)",
                    params![key, day.to_string(), minute],
                )? == 1
                {
                    self.changes.push(Change::Workflow(workflow.id));
                }
                Ok(())
            }
            CanvasEdit::Visit { card, changed } => {
                let item = canvas::card(db, w, card)?.ok_or(DbError::QueryReturnedNoRows)?;
                let CardKind::Page(page) = item.kind else {
                    return Err(DbError::InvalidQuery);
                };
                require(item.changed == changed)?;
                found(
                    db.execute(
                        "UPDATE pages SET anonymous=0 WHERE id=?1 AND anonymous=1",
                        [page.to_string()],
                    )? == 1,
                )?;
                self.refresh(card)
            }
            CanvasEdit::AnonymousPages(reply) => {
                let ids = db.prepare_cached("SELECT c.id FROM placements p JOIN cards c ON c.id=p.card JOIN pages a ON a.id=c.kind ->> '$.Page' WHERE p.workspace=?1 AND p.removed=0 AND a.anonymous=1")?
                  .query_map([w.to_string()], |r| parse(r.get(0)?))?.collect::<Result<Vec<CardId>>>()?;
                reply(ids);
                Ok(())
            }
            CanvasEdit::LoadRun { run, reply } => {
                check_run(db, self.scope, run)?;
                let bytes = db.query_row(
                    "SELECT body FROM run_checkpoints WHERE run=?1 AND space=?2 AND workspace=?3",
                    params![run.to_string(), space.to_string(), w.to_string()],
                    |r| r.get(0),
                )?;
                reply(bytes);
                Ok(())
            }
            CanvasEdit::BrowseChild { parent, url, title } => {
                // A document is never visited, so it stays anonymous; the engine
                // reports only a person's click on one of its web links.
                found(db.prepare_cached("SELECT 1 FROM cards c JOIN pages p ON p.id=c.kind ->> '$.Page' WHERE c.id=?1 AND (p.anonymous=0 OR p.local_pdf IS NOT NULL)")?.exists([parent.to_string()])?)?;
                self.open(Open::Page { url, title }, Origin::Card(parent))?;
                let Some(Change::Card(_, id)) = self.changes.first() else {
                    return Err(DbError::InvalidQuery);
                };
                found(db.execute("UPDATE pages SET anonymous=0 WHERE id=(SELECT kind ->> '$.Page' FROM cards WHERE id=?1)",[id.to_string()])?==1)?;
                db.execute(
                    "UPDATE placements SET kept=1 WHERE workspace=?1 AND card=?2",
                    params![w.to_string(), id.to_string()],
                )?;
                home::name(db, w)
            }
            CanvasEdit::Reopen(id, revision) => {
                found(
                    closed(db, w)?
                        .iter()
                        .any(|page| (page.card, page.revision) == (id, revision)),
                )?;
                db.execute(
                    "UPDATE placements SET opened=0 WHERE workspace=?1 AND card=?2",
                    params![w.to_string(), id.to_string()],
                )?;
                self.bring_back(w, &[id])
            }
            CanvasEdit::Remove(ids) | CanvasEdit::RemovePrivate(ids) => {
                require(!ids.is_empty())?;
                limit(ids.len() <= MAX_SELECTION)?;
                let mut pages = Vec::new();
                for &id in &ids {
                    let card = canvas::card(db, w, id)?;
                    if private && card.is_some_and(|c| matches!(c.kind, CardKind::Page(_))) {
                        pages.push(id);
                    }
                }
                for id in ids {
                    self.apply(Intent::Remove(id))?;
                }
                steps::forget(db, &pages).map(|_| ())
            }
            CanvasEdit::Place(moves) => {
                require(!moves.is_empty())?;
                limit(moves.len() <= MAX_SELECTION)?;
                for (card, bounds) in moves {
                    self.apply(Intent::Place {
                        card,
                        bounds,
                        by: PlacedBy::Person,
                    })?;
                }
                Ok(())
            }
            // Wherever it is by now.
            CanvasEdit::Grow(card, (width, height)) => {
                let old = canvas::card(db, w, card)?.ok_or(DbError::QueryReturnedNoRows)?;
                let (width, height) = match old.kind {
                    // A table is as large as it was measured.
                    CardKind::Note(_) if width > NOTE_WIDEST => (width, height),
                    // Only taller: written in, it takes the room it needs.
                    CardKind::Note(_) => (old.bounds.width, height.max(old.bounds.height)),
                    CardKind::AgentSession(_) => (width, height),
                    _ => return require(false),
                };
                let bounds = Bounds {
                    width,
                    height,
                    ..old.bounds
                };
                require(bounds.valid())?;
                db.execute(
                    "UPDATE placements SET bounds=?3,changed=?4 WHERE workspace=?1 AND card=?2",
                    params![w.to_string(), card.to_string(), json(&bounds)?, self.next],
                )?;
                self.changes.push(Change::Card(w, card));
                self.touch(w)
            }
            CanvasEdit::TakeIn(cards, name) => self.take_in(w, cards, name),
            CanvasEdit::Undo => self.undo(w),
            CanvasEdit::Redo => self.redo(w),
            CanvasEdit::GoBackTo(at) => self.go_back_to(w, at),
            CanvasEdit::TakeBackRun(run) => self.take_back_run(w, run),
            CanvasEdit::AsItWas(at, tell) => {
                tell(steps::as_it_was(self, w, at)?);
                Ok(())
            }
            CanvasEdit::Used(card) => self.looks_at(w, card),
            CanvasEdit::BringBack(ids) => self.bring_back(w, &ids),
            CanvasEdit::Leave => self.leave(w),
            CanvasEdit::Enter { sidebar, leaving } => {
                if let Some(previous) = leaving.filter(|id| *id != w) {
                    self.leave(previous)?;
                }
                require(sidebar == space)?;
                db.execute(
                    "INSERT INTO space_home(space,workspace) VALUES(?1,?2)
                    ON CONFLICT(space) DO UPDATE SET workspace=excluded.workspace,
                    app=CASE WHEN workspace=excluded.workspace THEN app END",
                    params![space.to_string(), w.to_string()],
                )?;
                found(contains(
                    db,
                    "SELECT 1 FROM spaces WHERE id=?1 AND removed=0",
                    sidebar,
                )?)?;
                self.apply(Intent::Enter)?;
                db.execute(
                    "UPDATE product SET last_workspace=?1,last_space=?2",
                    params![w.to_string(), sidebar.to_string()],
                )?;
                Ok(())
            }
            CanvasEdit::FileNote(id, title, pin) => {
                require(bounded(&title, 1024))?;
                if !contains(db, "SELECT 1 FROM user_resources WHERE id=?1", id)? {
                    if !pin {
                        return Ok(());
                    }
                    let document = DocumentNode {
                        kind: "doc".into(),
                        content: vec![DocumentNode {
                            kind: "paragraph".into(),
                            content: vec![],
                            text: None,
                            attrs: None,
                            marks: vec![],
                        }],
                        text: None,
                        attrs: None,
                        marks: vec![],
                    };
                    self.resource_with_id(
                        id,
                        ResourceDraft {
                            title: title.clone(),
                            content: ResourceContent::Note {
                                document: NoteDocument {
                                    version: 1,
                                    document,
                                },
                            },
                            related: vec![],
                            pinned: false,
                        },
                    )?;
                }
                found(contains(
                    db,
                    "SELECT 1 FROM user_resources WHERE id=?1 AND kind='note' AND trashed=0",
                    id,
                )?)?;
                let cards = db
                    .prepare_cached(
                        "UPDATE cards SET title=?2 WHERE kind ->> '$.Note'=?1 RETURNING id",
                    )?
                    .query_map(params![id.to_string(), title], |r| parse(r.get(0)?))?
                    .collect::<Result<Vec<CardId>>>()?;
                for card in cards {
                    self.refresh(card)?;
                }
                if pin {
                    self.open(
                        Open::Reference {
                            kind: CardKind::Note(id),
                            title,
                        },
                        Origin::Field,
                    )?;
                }
                Ok(())
            }
            CanvasEdit::TypedNote(id, text) => self.note(w, Some(id), text, None, Origin::Field),
            CanvasEdit::Note { note, text } => self.note(w, note, text, None, Origin::Field),
            CanvasEdit::Paper(text) => {
                self.note_sized(w, None, text, None, Origin::Field, Some(DOCUMENT))
            }
            CanvasEdit::NoteBy(agent, text) => self.note(w, None, text, None, Origin::Agent(agent)),
            CanvasEdit::GoesOn { from, to } => {
                for card in [from, to] {
                    let card = canvas::card(self.db, w, card)?;
                    require(card.is_some_and(|c| matches!(c.kind, CardKind::AgentSession(_))))?;
                }
                let made: Vec<CardId> = self
                    .db
                    .prepare(
                        "UPDATE cards SET origin=?1 WHERE origin=?2 AND id IN
                        (SELECT card FROM placements WHERE workspace=?3) RETURNING id",
                    )?
                    .query_map(
                        params![
                            json(&Origin::Agent(to))?,
                            json(&Origin::Agent(from))?,
                            w.to_string()
                        ],
                        |r| parse(r.get(0)?),
                    )?
                    .collect::<rusqlite::Result<_>>()?;
                made.into_iter().try_for_each(|card| self.refresh(card))
            }
            // A search may have changed since it was seen: that it found more
            // is no reason to take the two apart again.
            CanvasEdit::Compare([from, to], on) => {
                for card in [from, to] {
                    let card = canvas::card(self.db, w, card)?;
                    require(card.is_some_and(|c| matches!(c.kind, CardKind::Search(_))))?;
                }
                let edit = match on {
                    true => "INSERT OR IGNORE INTO connections VALUES(?1,?2)",
                    false => "DELETE FROM connections WHERE source=?1 AND target=?2",
                };
                self.db
                    .execute(edit, params![from.to_string(), to.to_string()])?;
                self.refresh(from)
            }
            CanvasEdit::KeepNote(answer, text) => {
                require(
                    canvas::card(self.db, w, answer)?.is_some_and(|c| {
                        matches!(c.kind, CardKind::Answer(_) | CardKind::Search(_))
                    }),
                )?;
                // Two presses before the first save returns keep just one note.
                if self.db.query_row("SELECT EXISTS(SELECT 1 FROM placements p JOIN cards c ON p.card=c.id
                    WHERE p.workspace=?1 AND p.removed=0 AND c.kind ->> '$.Note' IS NOT NULL AND c.origin=?2)",
                    params![w.to_string(),json(&Origin::Card(answer))?], |r|r.get::<_,bool>(0))? {
                    return Ok(());
                }
                self.note(w, None, text, None, Origin::Card(answer))
            }
            CanvasEdit::DropText(text, bounds, from) => {
                require(bounds.valid() && !text.trim().is_empty())?;
                let origin = self.taken_from(w, from)?.unwrap_or(Origin::Field);
                if valid_url(text.trim()) {
                    self.open(
                        Open::Batch(vec![(
                            Open::Page {
                                url: text.trim().into(),
                                title: String::new(),
                            },
                            Some(bounds),
                        )]),
                        origin,
                    )?;
                    // Who takes a link out of a page means to go there.
                    db.execute(
                        "UPDATE pages SET anonymous=0 WHERE id IN
                         (SELECT kind ->> '$.Page' FROM cards JOIN placements ON card=id
                          WHERE workspace=?1 AND placements.changed=?2)",
                        params![w.to_string(), self.next],
                    )?;
                    // So it is one of their pages, as one they pressed is.
                    db.execute(
                        "UPDATE placements SET kept=1 WHERE workspace=?1 AND changed=?2
                         AND card IN (SELECT id FROM cards WHERE kind ->> '$.Page' IS NOT NULL)",
                        params![w.to_string(), self.next],
                    )?;
                    home::name(db, w)
                } else {
                    self.note(w, None, text, Some(bounds), origin)
                }
            }
            CanvasEdit::Document(document, (x, y), replace) => {
                let name = document
                    .path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or(DbError::InvalidQuery)?;
                require(document.path.is_absolute() && bounded(name, 4096))?;
                let id = if let Some(id) = replace {
                    require(canvas::card(db, w, id)?.is_some())?;
                    id
                } else {
                    let (width, height) = canvas::PAGE;
                    let bounds = Bounds {
                        x: x.saturating_sub(i32::from(width) / 2),
                        y: y.saturating_sub(i32::from(height) / 2),
                        width,
                        height,
                    };
                    self.open(
                        Open::Batch(vec![(
                            Open::Page {
                                url: "about:blank".into(),
                                title: name.into(),
                            },
                            Some(bounds),
                        )]),
                        Origin::External,
                    )?;
                    self.changes
                        .iter()
                        .find_map(|change| match change {
                            Change::Card(_, id) => Some(*id),
                            _ => None,
                        })
                        .ok_or(DbError::InvalidQuery)?
                };
                found(db.execute("UPDATE pages SET local_pdf=?2,title=?3 WHERE id=(SELECT kind ->> '$.Page' FROM cards WHERE id=?1) AND (local_pdf IS NOT NULL OR ?4)",params![id.to_string(),json(&document)?,name,replace.is_none()])?==1)?;
                if replace.is_some() {
                    db.execute(
                        "UPDATE cards SET title=?2 WHERE id=?1",
                        params![id.to_string(), name],
                    )?;
                    self.refresh(id)?;
                }
                Ok(())
            }
            CanvasEdit::Media {
                name,
                bytes,
                center: (x, y),
                from,
            } => {
                let origin = self.taken_from(w, from)?.unwrap_or(Origin::External);
                self.apply(Intent::ImportMedia { name, bytes })?;
                let Some(Change::Resource(id)) = self.changes.first().copied() else {
                    return Err(DbError::InvalidQuery);
                };
                let record =
                    resources::get(db, &id.to_string())?.ok_or(DbError::QueryReturnedNoRows)?;
                let ResourceContent::Media { asset } = record.draft.content else {
                    return Err(DbError::InvalidQuery);
                };
                let (kind, width, height) = match (asset.width, asset.height) {
                    (Some(a), Some(b)) if a > 0 => {
                        let (width, height) = picture_size(a, b);
                        (CardKind::Image(id), width, height)
                    }
                    _ => (CardKind::File(id), FILE.0, FILE.1),
                };
                let bounds = Bounds {
                    x: x.saturating_sub(i32::from(width) / 2),
                    y: y.saturating_sub(i32::from(height) / 2),
                    width,
                    height,
                };
                self.open(
                    Open::Batch(vec![(
                        Open::Reference {
                            kind,
                            title: record.draft.title,
                        },
                        Some(bounds),
                    )]),
                    origin,
                )
            }
            _ => Err(DbError::InvalidQuery),
        }
    }

    /// The page something was taken out of, where it still stands here.
    fn taken_from(&self, w: WorkspaceId, from: Option<CardId>) -> Result<Option<Origin>> {
        let Some(from) = from else { return Ok(None) };
        let card = canvas::card(self.db, w, from)?;
        let is_page = card.is_some_and(|card| matches!(card.kind, CardKind::Page(_)));
        Ok(is_page.then_some(Origin::Card(from)))
    }

    fn note(
        &mut self,
        w: WorkspaceId,
        id: Option<ResourceId>,
        body: String,
        at: Option<Bounds>,
        origin: Origin,
    ) -> Result<()> {
        self.note_sized(w, id, body, at, origin, None)
    }

    fn note_sized(
        &mut self,
        w: WorkspaceId,
        id: Option<ResourceId>,
        body: String,
        at: Option<Bounds>,
        origin: Origin,
        size: Option<(u16, u16)>,
    ) -> Result<()> {
        require(text(&body, MAX_CANVAS_NOTE))?;
        let title = body
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("Note");
        let title = zephium_core::notes::name(title)
            .trim_start_matches('#')
            .chars()
            .take(100)
            .collect::<String>();
        // One with only the sign of a heading is not written yet.
        let title = if title.is_empty() {
            "Note".into()
        } else if title.starts_with('|') {
            "Table".into()
        } else {
            title
        };
        let size = size.unwrap_or_else(|| note_size(&body));
        let is_table = size.0 > NOTE_WIDEST;
        let node = |kind: &str, content, text| DocumentNode {
            kind: kind.into(),
            content,
            text,
            attrs: None,
            marks: vec![],
        };
        let paragraph = node(
            "paragraph",
            if body.is_empty() {
                vec![]
            } else {
                vec![node("text", vec![], Some(body))]
            },
            None,
        );
        let content = ResourceContent::Note {
            document: NoteDocument {
                version: 1,
                document: node("doc", vec![paragraph], None),
            },
        };
        let Some(id) = id else {
            let note = self.create_resource(ResourceDraft {
                title: title.clone(),
                content,
                related: vec![],
                pinned: false,
            })?;
            let item = Open::Reference {
                kind: CardKind::Note(note),
                title,
            };
            return self.open_sized(Open::Batch(vec![(item, at)]), origin, size);
        };
        let key = id.to_string();
        let db = self.db;
        let cards=db.prepare_cached("SELECT c.id FROM cards c JOIN placements p ON c.id=p.card WHERE p.workspace=?1 AND p.removed=0 AND c.kind ->> '$.Note'=?2")?
            .query_map(params![w.to_string(),key],|r|parse(r.get(0)?))?.collect::<Result<Vec<CardId>>>()?;
        found(!cards.is_empty())?;
        let old = resources::get(db, &key)?
            .filter(|r| !r.trashed && matches!(r.draft.content, ResourceContent::Note { .. }))
            .ok_or(DbError::QueryReturnedNoRows)?;
        let revision = old
            .revision
            .parse::<i64>()
            .ok()
            .and_then(|v| v.checked_add(1))
            .ok_or(DbError::InvalidQuery)?;
        let write = resources::Write {
            log_created: false,
            id: key,
            revision,
            created: old.created_at.parse().map_err(|_| DbError::InvalidQuery)?,
            now: self.now,
            trashed: false,
            draft: ResourceDraft {
                title: title.clone(),
                content,
                ..old.draft
            },
        };
        resources::save_record(db, self.scope.profile, true, write)?
            .map_err(|_| DbError::InvalidQuery)?;
        self.changes.push(Change::Resource(id));
        for card in cards {
            // Keep a person's placement intact, including a deliberate resize.
            // A document stays as large as it is, and so does the measured
            // width of a table.
            db.execute(
                "UPDATE placements SET bounds=json_set(bounds,'$.height',?3,
                    '$.width',CASE WHEN (bounds ->> '$.width'>?5)=?6
                        THEN bounds ->> '$.width' ELSE ?4 END)
                WHERE workspace=?1 AND card=?2 AND personal=0 AND removed=0
                    AND (?6 OR bounds ->> '$.width'<>?7)",
                params![
                    w.to_string(),
                    card.to_string(),
                    size.1,
                    size.0,
                    NOTE_WIDEST,
                    is_table,
                    DOCUMENT.0
                ],
            )?;
            db.execute(
                "UPDATE cards SET title=?2 WHERE id=?1",
                params![card.to_string(), title],
            )?;
            self.refresh(card)?;
        }
        home::name(db, w)
    }
}

fn check_run(db: &Connection, scope: Scope, run: ResourceId) -> Result<()> {
    let w = scope.workspace.ok_or(DbError::InvalidQuery)?;
    canvas::workspace(db, w, Some(scope.space))?;
    let task = tasks::scoped(db, scope.space, run)?;
    found(task.run && task.context.owner == Owner::Agent && task.context.workspace == Some(w))
}

pub(super) fn save_run(
    db: &Connection,
    scope: Scope,
    run: ResourceId,
    previous: u64,
    bytes: Vec<u8>,
) -> std::result::Result<(), Error> {
    check_run(db, scope, run).map_err(error)?;
    let w = scope.workspace.ok_or(Error::Invalid)?;
    let next = previous
        .checked_add(1)
        .filter(|n| *n <= i64::MAX as u64)
        .ok_or(Error::Capacity)?;
    if bytes.is_empty() || bytes.len() > 512 * 1024 {
        return Err(Error::Invalid);
    }
    #[derive(serde::Deserialize)]
    struct Header {
        generation: u64,
        key: Key,
    }
    #[derive(serde::Deserialize)]
    struct Key {
        profile: ProfileId,
        space: SpaceId,
        workspace: WorkspaceId,
        run: ResourceId,
    }
    let Header { generation, key } = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
    if generation != next
        || key.profile != scope.profile
        || key.space != scope.space
        || key.workspace != w
        || key.run != run
    {
        return Err(Error::Invalid);
    }
    let sql = if previous == 0 {
        "INSERT INTO run_checkpoints(run,space,workspace,generation,body) VALUES(?1,?2,?3,?4,?5)"
    } else {
        "UPDATE run_checkpoints SET generation=?4,body=?5 WHERE run=?1 AND space=?2 AND workspace=?3 AND generation=?4-1"
    };
    if db
        .execute(
            sql,
            params![
                run.to_string(),
                scope.space.to_string(),
                w.to_string(),
                next,
                bytes
            ],
        )
        .map_err(error)?
        != 1
    {
        return Err(Error::Conflict);
    }
    Ok(())
}

impl ProductEdit<'_> {
    // Session state does not advance the canvas revision or invalidate an edit.
    pub fn field_drafts(
        &self,
        slot: u8,
        profile: ProfileId,
    ) -> std::result::Result<Vec<(FieldPlace, String)>, Error> {
        if profile != self.profile {
            return Err(Error::Missing);
        }
        let mut stmt = self
            .tx
            .prepare("SELECT workspace,page,body FROM field_drafts WHERE slot=?2 ORDER BY rowid DESC LIMIT ?1")
            .map_err(error)?;
        stmt.query_map([MAX_FIELD_DRAFTS as i64, i64::from(slot)], |r| {
            let page: String = r.get(1)?;
            let body: String = r.get(2)?;
            require(text(&body, MAX_FIELD_BYTES))?;
            Ok((
                FieldPlace {
                    workspace: parse(r.get(0)?)?,
                    page: if page.is_empty() {
                        None
                    } else {
                        Some(parse(page)?)
                    },
                },
                body,
            ))
        })
        .map_err(error)?
        .collect::<Result<Vec<_>>>()
        .map_err(error)
    }

    pub fn save_draft(
        &self,
        slot: u8,
        profile: ProfileId,
        place: FieldPlace,
        body: &str,
    ) -> std::result::Result<(), Error> {
        if profile != self.profile {
            return Err(Error::Missing);
        }
        if !text(body, MAX_FIELD_BYTES) {
            return Err(Error::Invalid);
        }
        let w = place.workspace.to_string();
        let card = place.page.map(|id| id.to_string()).unwrap_or_default();
        if body.is_empty() {
            self.tx
                .execute(
                    "DELETE FROM field_drafts WHERE workspace=?1 AND page=?2 AND slot=?3",
                    params![w, card, slot],
                )
                .map_err(error)?;
        } else {
            if place.page.is_some()
                && !self
                    .tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM placements WHERE workspace=?1 AND card=?2)",
                        params![w, card],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(error)?
            {
                return Err(Error::Missing);
            }
            self.tx
                .execute(
                    "INSERT OR REPLACE INTO field_drafts(workspace,page,body,slot) VALUES(?1,?2,?3,?4)",
                    params![w, card, body,slot],
                )
                .map_err(error)?;
            self.tx
                .execute(
                    "DELETE FROM field_drafts WHERE rowid IN
                     (SELECT rowid FROM field_drafts WHERE slot=?2 ORDER BY rowid DESC LIMIT -1 OFFSET ?1)",
                    [MAX_FIELD_DRAFTS as i64,i64::from(slot)],
                )
                .map_err(error)?;
        }
        Ok(())
    }

    pub fn save_position(
        &self,
        profile: ProfileId,
        page: ItemId,
        url: &str,
        position: PagePosition,
    ) -> std::result::Result<bool, Error> {
        if profile != self.profile {
            return Err(Error::Missing);
        }
        if position.scroll < 0
            || !zephium_core::zoom::valid_percent(position.zoom_percent)
            || !valid_page(url)
        {
            return Err(Error::Invalid);
        }
        // A late sample for an older document must never move its successor.
        self.tx
            .execute(
                "UPDATE pages SET scroll=?3,zoom=?4 WHERE id=?1 AND url=?2",
                params![
                    page.to_string(),
                    url,
                    position.scroll,
                    zephium_core::zoom::scale(position.zoom_percent)
                ],
            )
            .map(|changed| changed != 0)
            .map_err(error)
    }
}
