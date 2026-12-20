//! Markdown owns the body. The product transaction protects placements and
//! publishes the same revision change as an edit from another canvas.
use super::*;
use zephium_core::{
    notes::{NoteCall, NoteResponse},
    resources::{ResourceContent, ResourceRecord},
};
use zephium_notes::Library;

pub enum Book {
    Call(NoteCall),
    /// Flatten a shared rope only once the writer can take this save.
    Draft(Box<dyn FnOnce() -> NoteCall + Send>),
    File(String, String),
    Place(ResourceId),
}

fn migrate(lib: &mut Library, r: ResourceRecord, now: i64) -> Result<(), Error> {
    if let ResourceContent::Note { document } = r.draft.content {
        let at = r.updated_at.parse::<u64>().unwrap_or_default();
        let modified = std::time::UNIX_EPOCH
            .checked_add(std::time::Duration::from_millis(at))
            .ok_or(Error::Invalid)?;
        lib.import(
            &r.id,
            &document.plain_text(),
            r.draft.pinned,
            false,
            modified,
            now,
        )
        .map_err(|_| Error::Unavailable)?;
    }
    Ok(())
}
impl State {
    fn books(&mut self, profile: ProfileId) -> Result<&mut Library, Error> {
        let (root, id) = self
            .root
            .as_ref()
            .filter(|(_, id)| *id == profile)
            .ok_or(Error::Missing)?;
        if self.library.is_none() {
            let mut lib = Library::open(root, &id.to_string()).map_err(|_| Error::Unavailable)?;
            lib.reconcile(self.now).map_err(|_| Error::Unavailable)?;
            self.store
                .canvas_notes(|r| migrate(&mut lib, r, self.now))?;
            self.library = Some(lib);
        }
        self.library.as_mut().ok_or(Error::Unavailable)
    }

    pub(super) fn submit_window(
        &mut self,
        scope: Scope,
        base: Revision,
        edit: CanvasEdit,
    ) -> Result<Operation, Error> {
        let now = self.now;
        let new = matches!(
            edit,
            CanvasEdit::Note { note: None, .. }
                | CanvasEdit::DropText(..)
                | CanvasEdit::KeepNote(..)
        );
        if self.root.is_some()
            && let CanvasEdit::Note {
                note: Some(id),
                text,
            } = &edit
        {
            let key = id.to_string();
            let (rev, previous_size) = self
                .books(scope.profile)?
                .indexed_revision(&key)
                .ok_or(Error::Missing)?;
            let call = NoteCall::Write {
                request_id: ResourceId::generate().to_string(),
                id: key,
                base_revision: rev,
                markdown: text.clone(),
                settle: true,
            };
            if !call.validate() {
                return Err(Error::Invalid);
            }
            // Keep the small card's input budget. A document already larger
            // than that on disk has only its title and placement in the store.
            let edit = if previous_size > 64 * 1024 && text.len() > 64 * 1024 {
                if !self.store.note_placed(scope, *id)? {
                    return Err(Error::Missing);
                }
                let title = text
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("Note")
                    .trim_start_matches('#')
                    .trim()
                    .chars()
                    .take(100)
                    .collect();
                CanvasEdit::FileNote(*id, title, false)
            } else {
                edit
            };
            let mut lib = self.library.take().ok_or(Error::Unavailable)?;
            let result = self.transact(true, |w| {
                let op = w.submit(scope, base, edit)?;
                match lib.call(call, now).0 {
                    NoteResponse::Applied { .. } => Ok(op),
                    NoteResponse::Conflict { .. } => Err(Error::Conflict),
                    _ => Err(Error::Unavailable),
                }
            });
            self.library = Some(lib);
            return result;
        }
        let op = self.transact(true, |w| w.submit(scope, base, edit))?;
        if new && self.root.is_some() {
            for c in &op.changes {
                if let Change::Resource(id) = c
                    && let Ok(View::Resource(r)) =
                        self.store.read(scope, self.day, Query::Resource(*id))
                    && let Ok(lib) = self.books(scope.profile)
                    && migrate(lib, *r, now).is_err()
                {
                    // A canvas creation is already durable. Retry from that record on next access.
                    self.library = None;
                }
            }
        }
        Ok(op)
    }

    fn book(&mut self, scope: Scope, request: Book) -> Result<NoteResponse, Error> {
        let now = self.now;
        let lib = self.books(scope.profile)?;
        let (pin, reply) = match request {
            Book::Draft(build) => return self.book(scope, Book::Call(build())),
            Book::File(id, folder) => {
                return lib.file_in(&id, &folder).map_err(|_| Error::Unavailable)
            }
            Book::Place(id) => (true, lib.call(NoteCall::Get { id: id.to_string() }, now).0),
            Book::Call(call) => {
                if !call.validate()
                    || !matches!(
                        call,
                        NoteCall::List { .. }
                            | NoteCall::Create { .. }
                            | NoteCall::SetPinned { .. }
                            | NoteCall::Get { .. }
                            | NoteCall::Write { .. }
                    )
                {
                    return Err(Error::Invalid);
                }
                let write = matches!(call, NoteCall::Write { .. });
                let reply = lib.call(call, now).0;
                if !write {
                    return Ok(reply);
                }
                (false, reply)
            }
        };
        let summary = match &reply {
            NoteResponse::Record { record } => &record.summary,
            NoteResponse::Applied { summary, .. } => summary,
            _ => return Ok(reply),
        };
        let id = ResourceId::parse(&summary.id).ok_or(Error::Invalid)?;
        let title = summary.title.chars().take(100).collect();
        self.transact(true, |w| {
            let base = w.store.current_revision()?;
            w.edit(scope, base, CanvasEdit::FileNote(id, title, pin))
        })?;
        Ok(reply)
    }
}
impl ProductService {
    pub fn book(
        &self,
        scope: Scope,
        call: Book,
    ) -> impl Future<Output = Result<NoteResponse, Error>> + Send + use<> {
        let (send, recv) = oneshot::channel();
        let queued = self.send(Request::Job(Box::new(move |s| {
            let _ = send.send(s.book(scope, call));
        })));
        async move {
            queued?;
            recv.await.map_err(|_| Error::Unavailable)?
        }
    }
}
