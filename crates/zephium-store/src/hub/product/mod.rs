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
mod migrate;
mod records;
pub use records::{ProductEdit, RecordRows, RecordTable};
mod tasks;
#[cfg(test)]
mod tests;
mod window;
mod workflows;
pub use window::CanvasEdit;

pub struct ProductStore {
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
        if !filesystem::regular_file_exists(&path).map_err(error)? {
            migrate::create(&path, profile, source, progress).map_err(error)?;
        }
        let check = filesystem::read_only(&path).map_err(error)?;
        crate::migrations::verify_product(&check).map_err(error)?;
        revision(&check, profile).map_err(error)?;
        drop(check);
        let db = filesystem::open_database(&path).map_err(error)?;
        filesystem::configure(&db).map_err(error)?;
        crate::migrations::verify_product(&db).map_err(error)?;
        revision(&db, profile).map_err(error)?;
        Self::upgrade(db, profile, root, Some(lock))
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
        Self::upgrade(db, profile, root, None)
    }

    fn upgrade(
        mut db: Connection,
        profile: ProfileId,
        root: &Path,
        lock: Option<std::fs::File>,
    ) -> std::result::Result<Self, Error> {
        if db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(error)?
            == 56
        {
            let tx = db.transaction().map_err(error)?;
            tx.execute_batch(include_str!("edits.sql")).map_err(error)?;
            crate::migrations::verify_product(&tx).map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(error)?
            == 57
        {
            let tx = db.transaction().map_err(error)?;
            tx.execute_batch(include_str!("window.sql"))
                .map_err(error)?;
            crate::migrations::verify_product(&tx).map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(error)?
            == 58
        {
            let tx = db.transaction().map_err(error)?;
            tx.execute_batch(include_str!("workflow_spaces.sql"))
                .map_err(error)?;
            crate::migrations::verify_product(&tx).map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(error)?
            == 59
        {
            let tx = db.transaction().map_err(error)?;
            tx.execute_batch(include_str!("checkpoints.sql"))
                .map_err(error)?;
            crate::migrations::verify_product(&tx).map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(error)?
            == 60
        {
            let tx = db.transaction().map_err(error)?;
            tx.execute_batch(include_str!("records.sql"))
                .map_err(error)?;
            crate::migrations::verify_product(&tx).map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(error)?
            == 61
        {
            let tx = db.transaction().map_err(error)?;
            tx.execute_batch(include_str!("drafts.sql"))
                .map_err(error)?;
            crate::migrations::verify_product(&tx).map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(error)?
            == 62
        {
            let tx = db.transaction().map_err(error)?;
            tx.execute_batch(include_str!("today.sql")).map_err(error)?;
            crate::migrations::verify_product(&tx).map_err(error)?;
            tx.commit().map_err(error)?;
        }
        if db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(error)?
            == 63
        {
            let tx = db.transaction().map_err(error)?;
            tx.execute_batch(include_str!("windows.sql"))
                .map_err(error)?;
            crate::migrations::verify_product(&tx).map_err(error)?;
            tx.commit().map_err(error)?;
        }
        Ok(Self {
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
        self.edit_with_records(|tx| tx.edit(scope, expected, today, now, intent))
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
            Query::Field => canvas::field(db).map(View::Field),
            Query::Workspace(id)=>canvas::workspace(db,id,None).map(View::Workspace),
            Query::Card(id)=>scope.workspace.ok_or(DbError::InvalidQuery).and_then(|w|canvas::card(db,w,id)).map(View::Card),
            Query::Snapshot => canvas::snapshot(db, scope, today).map(View::Snapshot),
            Query::FindWorkspaces(q) => canvas::find(db, &q).map(View::Workspaces),
            Query::Page(id) => db.query_row(
                "SELECT url,title,zoom,scroll FROM pages WHERE id=?1",
                [id.to_string()],
                |r| {
                    let url: String = r.get(0)?;
                    require(valid_url(&url))?;
                    Ok(View::Page {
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
            Query::Piece(id) => db.query_row(
                "SELECT j.value FROM workflows w
                 JOIN runs r ON r.workflow=w.id AND (r.id=w.last_good OR r.state IN ('running','needs_you','waiting')),
                 json_each(r.result,'$.pieces') j
                 WHERE w.space=?2 AND j.value ->> '$.id'=?1 AND EXISTS (
                    SELECT 1 FROM json_each(w.definition,'$.collects') c WHERE c.value ->> '$.id'=?1
                 )
                 ORDER BY r.id=w.last_good LIMIT 1",
                params![id.to_string(),scope.space.to_string()], |r|decode(r.get_ref(0)?.as_str()?).map(View::Piece)),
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
        if !(0..=current).contains(&expected)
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
            workspace: None,
            changes: vec![],
        };
        let metadata = intent.metadata(scope);
        edit.record_window_edit(intent).map_err(error)?;
        edits::record(tx, next, metadata, &edit.changes).map_err(error)?;
        let workspace = edit.workspace;
        let changes = edit.changes;
        let revision = if changes.is_empty() {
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
        let id = ResourceId::generate();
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
            } => self.start_run(owner, title, cards),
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
