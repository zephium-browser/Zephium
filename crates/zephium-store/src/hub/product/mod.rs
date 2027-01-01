//! One connection per profile, owned by the application product worker.
use super::{
    filesystem,
    resources::{decode, json, parse, tag},
};
use rusqlite::{params, Connection, Error as DbError, OptionalExtension, Result, Row, Transaction};
use std::path::Path;
use zephium_core::product::*;

mod canvas;
mod edits;
mod home;
mod library;
mod migrate;
mod records;
pub use records::{ProductEdit, RecordRows, RecordTable};
mod hours;
mod planner;
mod steps;
mod tasks;
#[cfg(test)]
mod tests;
mod window;
mod work;
mod workflows;
pub use window::CanvasEdit;

/// Monotonic boundaries of one successful writer transaction.
#[cfg(feature = "measure")]
#[derive(Debug, Clone, Copy)]
pub struct WriteTiming {
    pub begin: std::time::Instant,
    pub committing: std::time::Instant,
    pub committed: std::time::Instant,
}

pub struct ProductStore {
    #[cfg(feature = "measure")]
    write_timing: Option<WriteTiming>,
    db: Connection,
    profile: ProfileId,
    media: crate::MediaStore,
    _lock: Option<std::fs::File>,
}

fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(DbError::InvalidQuery)
    }
}

fn found(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(DbError::QueryReturnedNoRows)
    }
}

fn limit(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(DbError::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
            None,
        ))
    }
}

fn error(e: DbError) -> Error {
    match e {
        DbError::InvalidQuery => Error::Invalid,
        DbError::QueryReturnedNoRows => Error::Missing,
        DbError::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::DiskFull => Error::Capacity,
        DbError::SqliteFailure(_, Some(msg))
            if msg.contains("capacity") || msg.contains("budget") =>
        {
            Error::Capacity
        }
        DbError::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => {
            Error::Conflict
        }
        _ => Error::Unavailable,
    }
}

fn contains(db: &Connection, sql: &str, id: impl ToString) -> Result<bool> {
    db.prepare_cached(sql)?.exists([id.to_string()])
}

fn revision(db: &Connection, profile: ProfileId) -> Result<Revision> {
    db.query_row(
        "SELECT revision FROM product WHERE profile=?1",
        [profile.to_string()],
        |r| r.get(0),
    )
}

impl ProductStore {
    /// The host supplies a private 2.0 data directory and, only on import, the
    /// quiescent 1.x directory. Existing 2.0 databases are never overwritten.
    pub fn open(
        root: &Path,
        profile: ProfileId,
        source: Option<&Path>,
    ) -> std::result::Result<Self, Error> {
        Self::open_with_progress(root, profile, source, std::sync::Arc::new(|| true))
    }

    pub fn open_with_progress(
        root: &Path,
        profile: ProfileId,
        source: Option<&Path>,
        progress: super::ImportProgress,
    ) -> std::result::Result<Self, Error> {
        let lock = super::store_lock::acquire_file(&root.join(format!(".product-{profile}.lock")))
            .map_err(|_| Error::Conflict)?;
        let path = root.join(format!("product-{profile}.sqlite"));
        let existing = filesystem::regular_file_exists(&path).map_err(error)?;
        if !existing {
            migrate::create(&path, profile, source, progress).map_err(error)?;
        }
        let check = filesystem::read_only(&path).map_err(error)?;
        crate::migrations::verify_product(&check).map_err(error)?;
        revision(&check, profile).map_err(error)?;
        drop(check);
        let db = filesystem::open_database(&path).map_err(error)?;
        filesystem::configure(&db).map_err(error)?;
        #[cfg(feature = "measure")]
        {
            // Validate this connection once, outside the timed path. A private
            // in-memory store takes a separate path and never reports timings.
            let mode: String = db
                .pragma_query_value(None, "journal_mode", |r| r.get(0))
                .map_err(error)?;
            let sync: i64 = db
                .pragma_query_value(None, "synchronous", |r| r.get(0))
                .map_err(error)?;
            if !mode.eq_ignore_ascii_case("wal") || sync != 2 {
                return Err(Error::Unavailable);
            }
        }
        crate::migrations::verify_product(&db).map_err(error)?;
        revision(&db, profile).map_err(error)?;
        Self::upgrade(db, profile, root, Some(lock), existing)
    }

    /// Large files only have a reference on the canvas. Check placement
    /// before allowing a card edit to reach the file.
    pub fn note_placed(&self, scope: Scope, id: ResourceId) -> std::result::Result<bool, Error> {
        let workspace = scope.workspace.ok_or(Error::Missing)?;
        self.db.query_row("SELECT EXISTS(SELECT 1 FROM cards c JOIN placements p ON c.id=p.card JOIN live_workspaces w ON w.id=p.workspace WHERE w.space_id=?1 AND p.workspace=?2 AND p.removed=0 AND c.kind ->> '$.Note'=?3)",params![scope.space.to_string(),workspace.to_string(),id.to_string()],|r|r.get(0)).map_err(error)
    }

    /// Visit one legacy resource at a time. Never materialize a library of bodies.
    pub fn canvas_notes(
        &self,
        mut visit: impl FnMut(zephium_core::resources::ResourceRecord) -> std::result::Result<(), Error>,
    ) -> std::result::Result<(), Error> {
        let mut stmt = self
            .db
            .prepare("SELECT id FROM user_resources WHERE kind='note' AND trashed=0")
            .map_err(error)?;
        let mut rows = stmt.query([]).map_err(error)?;
        while let Some(row) = rows.next().map_err(error)? {
            let id: String = row.get(0).map_err(error)?;
            if let Some(record) = super::resources::get(&self.db, &id).map_err(error)? {
                visit(record)?;
            }
        }
        Ok(())
    }

    pub fn private(root: &Path, profile: ProfileId) -> std::result::Result<Self, Error> {
        let mut db = Connection::open_in_memory().map_err(error)?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;")
            .map_err(error)?;
        let tx = db.transaction().map_err(error)?;
        crate::migrations::product_prefix(&tx).map_err(error)?;
        tx.execute_batch(include_str!("schema.sql"))
            .map_err(error)?;
        tx.execute("INSERT INTO product VALUES(?1,0)", [profile.to_string()])
            .map_err(error)?;
        tx.execute_batch(include_str!("retire.sql"))
            .map_err(error)?;
        tx.pragma_update(None, "user_version", 56).map_err(error)?;
        tx.commit().map_err(error)?;
        Self::upgrade(db, profile, root, None, false)
    }

    fn upgrade(
        mut db: Connection,
        profile: ProfileId,
        root: &Path,
        lock: Option<std::fs::File>,
        existing: bool,
    ) -> std::result::Result<Self, Error> {
        let version = db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(error)?;
        if version < crate::migrations::LATEST {
            let backup = existing
                .then(|| migrate::verified_copy(&db, root, profile))
                .transpose()
                .map_err(error)?;
            let tx = db.transaction().map_err(error)?;
            for (step, sql) in crate::migrations::PRODUCT_STEPS {
                if step > version {
                    tx.execute_batch(sql).map_err(error)?;
                }
            }
            if version < 65 {
                home::release_addresses(&tx).map_err(error)?;
            }
            migrate::verify(&tx, profile).map_err(error)?;
            tx.commit().map_err(error)?;
            drop(backup);
        }
        filesystem::opened(&db);
        Ok(Self {
            #[cfg(feature = "measure")]
            write_timing: None,
            db,
            profile,
            media: crate::MediaStore::new(root.join("media")),
            _lock: lock,
        })
    }

    pub fn read(
        &self,
        scope: Scope,
        today: Date,
        query: Query,
    ) -> std::result::Result<View, Error> {
        read(&self.db, self.profile, scope, today, query)
    }

    pub fn apply(
        &mut self,
        scope: Scope,
        expected: Revision,
        today: Date,
        now: i64,
        intent: Intent,
    ) -> std::result::Result<Operation, Error> {
        self.edit(scope, expected, today, now, CanvasEdit::Intent(intent))
    }

    pub fn edit(
        &mut self,
        scope: Scope,
        expected: Revision,
        today: Date,
        now: i64,
        intent: CanvasEdit,
    ) -> std::result::Result<Operation, Error> {
        self.with_records(true, |tx| tx.edit(scope, expected, today, now, intent))
    }
}

fn read(
    db: &Connection,
    profile: ProfileId,
    scope: Scope,
    today: Date,
    query: Query,
) -> std::result::Result<View, Error> {
    if scope.profile != profile {
        return Err(Error::Missing);
    }
    if let Some(id) = scope.workspace {
        canvas::workspace(db, id, Some(scope.space)).map_err(error)?;
    }
    match query {
            Query::ClosedPages => scope.workspace.ok_or(DbError::InvalidQuery).and_then(|w|window::closed(db,w)).map(View::ClosedPages),
            Query::Outline => scope.workspace.ok_or(DbError::InvalidQuery).and_then(|w|home::outline(db,w)).map(View::Outline),
            Query::Talks => scope.workspace.ok_or(DbError::InvalidQuery).and_then(|w|home::talks(db,w)).map(View::Talks),
            Query::Days => home::days(db, scope.space, today).map(View::Days),
            Query::Field => canvas::field(db).map(View::Field),
            Query::Workspace(id)=>canvas::workspace(db,id,None).map(View::Workspace),
            Query::Card(id)=>scope.workspace.ok_or(DbError::InvalidQuery).and_then(|w|canvas::card(db,w,id)).map(View::Card),
            Query::Snapshot => canvas::snapshot(db, scope, today).map(Box::new).map(View::Snapshot),
            Query::FindWorkspaces(q) => canvas::find(db, &q).map(View::Workspaces),
            Query::Page(id) => db.query_row(
                "SELECT url,title,zoom,scroll,local_pdf FROM pages WHERE id=?1",
                [id.to_string()],
                |r| {
                    let url: String = r.get(0)?;
                    require(valid_page(&url))?;
                    Ok(View::Page {
                        document:r.get::<_,Option<String>>(4)?.as_deref().map(decode).transpose()?,
                        url,
                        title: r.get(1)?,
                        zoom: r.get(2)?,
                        scroll: r.get(3)?,
                    })
                },
            ),
            Query::Search(id) => db.query_row(
                "SELECT query,results FROM searches WHERE id=?1",
                [id.to_string()],
                |r| {
                    Ok(View::Search {
                        query: r.get(0)?,
                        results: r.get(1)?,
                    })
                },
            ),
            Query::Resource(id) => workflows::check_picture(db,scope.space,id).and_then(|_|super::resources::get(db,&id.to_string())).and_then(|r| r.filter(|r|!r.trashed).map(Box::new).map(View::Resource).ok_or(DbError::QueryReturnedNoRows)),
            Query::RunResult(id) => db.query_row("SELECT result FROM runs WHERE id=?1 AND result IS NOT NULL AND (workflow IS NULL OR workflow IN (SELECT id FROM workflows WHERE space=?2))",params![id.to_string(),scope.space.to_string()],|r|decode(r.get_ref(0)?.as_str()?).map(View::RunResult)),
            Query::RunSays(id) => tasks::says(db, scope.space, id).map(View::RunSays),
            Query::Piece(id) => db.query_row(
                "SELECT j.value FROM workflows w
                 JOIN runs r ON r.workflow=w.id AND (r.id=w.last_good OR r.state IN ('running','needs_you','waiting')),
                 json_each(r.result,'$.pieces') j
                 WHERE w.space=?2 AND j.value ->> '$.id'=?1 AND EXISTS (
                    SELECT 1 FROM json_each(w.definition,'$.collects') c WHERE c.value ->> '$.id'=?1
                 )
                 ORDER BY r.id=w.last_good LIMIT 1",
                params![id.to_string(),scope.space.to_string()], |r|decode(r.get_ref(0)?.as_str()?).map(View::Piece)),
            Query::TaskList(list,offset,filter)=>planner::list(db,scope,today,list,offset,&filter).map(View::TaskList),
            Query::TaskPin(id)=>planner::pin(db,scope.space,id).map(View::TaskPin),
            Query::SuggestTask(minutes)=>planner::suggest(db,scope.space,today,minutes).map(View::SuggestedTask),
            Query::Calendar(day)=>planner::calendar(db,scope,day).map(View::Calendar),
            Query::TaskProjects=>planner::projects(db,scope.space).map(View::TaskProjects),
            Query::TaskCounts=>planner::counts(db,scope.space,today).map(View::TaskCounts),
            Query::TaskDetail(id)=>planner::detail(db,scope.space,id).map(Box::new).map(View::Task),
            Query::WindowTasks => tasks::window(db,scope.space).map(View::WindowTasks),
            Query::Visits => tasks::visits(db).map(View::Visits),
            Query::Tasks { after } => tasks::list(db, scope.space,after).map(View::Tasks),
            Query::Task(id) => tasks::scoped(db, scope.space,id).map(Box::new).map(View::Task),
            Query::NeedsMe => tasks::attention(db,scope.space, today).map(View::NeedsMe),
            Query::Workflows => workflows::list(db,scope.space).map(View::Workflows),
            Query::Workflow(id) => workflows::detail(db, scope.space,id).map(View::Workflow),
            Query::Knowledge => workflows::knowledge(db).map(View::Knowledge),
        }
        .map_err(error)
}

impl ProductEdit<'_> {
    pub fn current_revision(&self) -> std::result::Result<Revision, Error> {
        revision(self.tx, self.profile).map_err(error)
    }
    pub fn read(
        &self,
        scope: Scope,
        today: Date,
        query: Query,
    ) -> std::result::Result<View, Error> {
        read(self.tx, self.profile, scope, today, query)
    }

    pub fn edit(
        &self,
        scope: Scope,
        expected: Revision,
        today: Date,
        now: i64,
        intent: CanvasEdit,
    ) -> std::result::Result<Operation, Error> {
        if scope.profile != self.profile {
            return Err(Error::Missing);
        }
        // A best-effort observation may fail without losing the completed board.
        self.tx
            .execute_batch("SAVEPOINT product_edit")
            .map_err(error)?;
        let result = self.apply_edit(scope, expected, today, now, intent);
        if result.is_err() {
            self.tx
                .execute_batch("ROLLBACK TO product_edit")
                .map_err(error)?;
        }
        self.tx
            .execute_batch("RELEASE product_edit")
            .map_err(error)?;
        result
    }

    fn apply_edit(
        &self,
        scope: Scope,
        expected: Revision,
        today: Date,
        now: i64,
        intent: CanvasEdit,
    ) -> std::result::Result<Operation, Error> {
        let tx = self.tx;
        let current = revision(tx, scope.profile).map_err(error)?;
        if matches!(&intent,CanvasEdit::FinishSearch{opened,..} if *opened!=expected)
            || !(0..=current).contains(&expected)
            || (expected < current && intent.conflicts(tx, scope, expected).map_err(error)?)
        {
            return Err(Error::Conflict);
        }
        // Private run state shares the product writer, without advancing the canvas.
        let intent = match intent {
            CanvasEdit::SaveRun {
                run,
                previous,
                bytes,
            } => {
                window::save_run(tx, scope, run, previous, bytes)?;
                return Ok(Operation {
                    profile: scope.profile,
                    revision: current,
                    workspace: scope.workspace,
                    changes: vec![],
                });
            }
            other => other,
        };
        let next = current.checked_add(1).ok_or(Error::Capacity)?;
        let mut edit = Edit {
            db: tx,
            media: self.media,
            scope,
            today,
            now,
            next,
            by: self.by.get(),
            workspace: None,
            changes: vec![],
        };
        let typing = matches!(intent, CanvasEdit::TypedNote(..) | CanvasEdit::FileNote(..));
        let metadata = intent.metadata(scope);
        let scroll = matches!(intent, CanvasEdit::SidebarScroll(_));
        edit.stepwise(intent).map_err(error)?;
        edit.remember_work().map_err(error)?;
        // Scrolling changes the home projection but never edits the space's name.
        if !scroll && !edit.changes.is_empty() {
            if typing && let Some(key) = &metadata {
                tx.execute(
                    "INSERT OR REPLACE INTO edit_revisions VALUES(?1,?2)",
                    params![format!("typing:{key}"), next],
                )
                .map_err(error)?;
            }
            edits::record(tx, next, metadata, &edit.changes).map_err(error)?;
        }
        let workspace = edit.workspace;
        let changes = edit.changes;
        let revision = if changes.is_empty() {
            // The next one has this number.
            tx.execute("DELETE FROM steps WHERE revision=?1", [next])
                .map_err(error)?;
            current
        } else {
            tx.execute("UPDATE product SET revision=?1", [next])
                .map_err(error)?;
            next
        };
        Ok(Operation {
            profile: scope.profile,
            revision,
            workspace,
            changes,
        })
    }
}

struct Edit<'a> {
    media: &'a crate::MediaStore,
    db: &'a Transaction<'a>,
    scope: Scope,
    today: Date,
    now: i64,
    next: Revision,
    by: Author,
    workspace: Option<WorkspaceId>,
    changes: Vec<Change>,
}

impl Edit<'_> {
    fn current(&self) -> Result<WorkspaceId> {
        self.scope.workspace.ok_or(DbError::QueryReturnedNoRows)
    }

    fn create_resource(
        &mut self,
        draft: zephium_core::resources::ResourceDraft,
    ) -> Result<ResourceId> {
        self.resource_with_id(ResourceId::generate(), draft)
    }
    fn resource_with_id(
        &mut self,
        id: ResourceId,
        draft: zephium_core::resources::ResourceDraft,
    ) -> Result<ResourceId> {
        let write = super::resources::Write {
            log_created: false,
            id: id.to_string(),
            draft,
            revision: 1,
            created: self.now,
            now: self.now,
            trashed: false,
        };
        super::resources::save_record(self.db, self.scope.profile, true, write)?
            .map_err(|_| DbError::InvalidQuery)?;
        self.changes.push(Change::Resource(id));
        Ok(id)
    }

    fn apply(&mut self, intent: Intent) -> Result<()> {
        let db = self.db;
        if matches!(
            intent,
            Intent::RemoveSpace
                | Intent::UndoRemoveSpace
                | Intent::RemoveWorkspace
                | Intent::UndoRemoveWorkspace
        ) {
            return self.removal(intent);
        }
        if let Some(id) = self.scope.workspace {
            canvas::workspace(db, id, Some(self.scope.space))?;
        }
        if !matches!(intent, Intent::SaveSpace(_)) {
            found(contains(
                db,
                "SELECT 1 FROM spaces WHERE id=?1 AND removed=0",
                self.scope.space,
            )?)?;
        }
        match intent {
            Intent::CreateObject(draft) => {
                require(
                    draft.caller_owned()
                        && matches!(
                            draft.content,
                            zephium_core::resources::ResourceContent::Object { .. }
                        ),
                )?;
                self.create_resource(*draft).map(|_| ())
            }
            Intent::ImportMedia { name, bytes } => {
                use zephium_core::resources::{MediaOrigin, ResourceContent, ResourceDraft};
                let asset = crate::admit_media(&bytes, &name, MediaOrigin::Imported)
                    .map_err(|_| DbError::InvalidQuery)?;
                self.media
                    .put(self.scope.profile, &asset.digest, &bytes)
                    .map_err(|e| DbError::ToSqlConversionFailure(Box::new(e)))?;
                self.create_resource(ResourceDraft {
                    title: asset.name.clone(),
                    content: ResourceContent::Media { asset },
                    related: vec![],
                    pinned: false,
                })
                .map(|_| ())
            }
            Intent::SaveTask(t) => self.save_task(*t),
            Intent::Complete(id) => self.complete(id, None),
            Intent::Observe { task, at, value } => self.complete(task, Some((at, value))),
            Intent::SaveWorkflow(w) => self.save_workflow(w),
            Intent::StartRun {
                owner,
                title,
                cards,
            } => self.start_run(owner, title, cards, false),
            Intent::StartTalk { title, cards } => self.start_run(Owner::Agent, title, cards, true),
            Intent::PlaceTalk(id) => self.place_talk(id),
            Intent::SetRun { run, state, result } => self.set_run(run, state, result),
            Intent::Reviewed(id) => self.reviewed(id),
            Intent::Learn {
                text,
                source,
                learned_by,
                applies,
            } => self.learn(text, source, learned_by, applies),
            Intent::Correct(id, value) => {
                require(bounded(&value, 1120))?;
                found(
                    db.execute(
                        "UPDATE work_memories SET text=?2 WHERE id=?1",
                        params![id.to_string(), value],
                    )? == 1,
                )?;
                self.changes.push(Change::Knowledge(id));
                Ok(())
            }
            Intent::Forget(id) => {
                found(db.execute("DELETE FROM work_memories WHERE id=?1", [id.to_string()])? == 1)?;
                self.changes.push(Change::Knowledge(id));
                Ok(())
            }
            other => self.canvas(other),
        }
    }
}
