//! Markdown owns the body. The product transaction protects placements and
//! publishes the same revision change as an edit from another canvas.
use super::*;
use zephium_core::{
    notes::{NoteCall, NoteResponse},
    resources::{ResourceContent, ResourceRecord},
};
use zephium_notes::Library;

use notify::Watcher;
use std::path::PathBuf;

/// All notebooks on the profile share a single native watch. The writer
/// owns it so stopping the platform watcher never blocks a window.
pub(super) struct FolderWatch {
    _watcher: notify::RecommendedWatcher,
    events: broadcast::Sender<Vec<PathBuf>>,
    version: u64,
}
impl FolderWatch {
    pub(super) fn idle(&self) -> bool {
        self.events.receiver_count() == 0
    }
    fn start(root: &std::path::Path) -> Result<Self, Error> {
        let (events, _) = broadcast::channel(16);
        let tx = events.clone();
        let mut watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let paths = match e {
                Ok(e) if e.kind.is_access() => return,
                Ok(e) if !e.need_rescan() && e.paths.len() <= 64 => e.paths,
                _ => vec![],
            };
            let _ = tx.send(paths);
        })
        .map_err(|_| Error::Unavailable)?;
        watcher
            .watch(root, notify::RecursiveMode::Recursive)
            .map_err(|_| Error::Unavailable)?;
        Ok(Self {
            _watcher: watcher,
            events,
            version: 0,
        })
    }
}
pub struct NoteWatch {
    events: broadcast::Receiver<Vec<PathBuf>>,
    paths: Vec<PathBuf>,
    seen: u64,
}
impl NoteWatch {
    /// How long to let an editor finish a burst of file replacements.
    pub async fn wait(&mut self) -> Option<std::time::Duration> {
        self.paths = match self.events.recv().await {
            Ok(paths) => paths,
            Err(broadcast::error::RecvError::Lagged(_)) => vec![],
            Err(_) => return None,
        };
        Some(zephium_notes::WATCH_SETTLE)
    }
    pub fn refresh(&mut self) -> (Book, oneshot::Receiver<u64>) {
        let mut paths = std::mem::take(&mut self.paths);
        while paths.len() < 256 {
            match self.events.try_recv() {
                Ok(more) if !more.is_empty() && !paths.is_empty() => paths.extend(more),
                Err(broadcast::error::TryRecvError::Empty) => break,
                _ => {
                    paths.clear();
                    break;
                }
            }
        }
        let (tx, rx) = oneshot::channel();
        (Book::Refresh(paths, tx), rx)
    }
    pub fn changed(&mut self, version: u64) -> bool {
        std::mem::replace(&mut self.seen, version) != version
    }
}
pub enum Book {
    Watch(oneshot::Sender<NoteWatch>),
    Refresh(Vec<PathBuf>, oneshot::Sender<u64>),
    Locate(String, oneshot::Sender<PathBuf>),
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
        by: Author,
    ) -> Result<Operation, Error> {
        let now = self.now;
        let new = matches!(
            edit,
            CanvasEdit::Note { note: None, .. }
                | CanvasEdit::Paper(_)
                | CanvasEdit::DropText(..)
                | CanvasEdit::KeepNote(..)
        );
        if self.root.is_some()
            && let CanvasEdit::Note {
                note: Some(id),
                text,
            }
            | CanvasEdit::TypedNote(id, text) = &edit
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
                    .unwrap_or("Note");
                let title = zephium_core::notes::name(title).chars().take(100).collect();
                CanvasEdit::FileNote(*id, title, false)
            } else {
                edit
            };
            let mut lib = self.library.take().ok_or(Error::Unavailable)?;
            let result = self.transact(true, |w| {
                w.store.set_by(by);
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
        let op = self.transact(true, |w| {
            w.store.set_by(by);
            w.submit(scope, base, edit)
        })?;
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

    /// What a program from outside wrote on a canvas is a note as any other,
    /// and gets its file with the first who asks for it.
    fn file_asked(&mut self, scope: Scope, request: &Book) -> Result<(), Error> {
        let id = match request {
            Book::Place(id) => *id,
            Book::Call(NoteCall::Get { id }) => ResourceId::parse(id).ok_or(Error::Invalid)?,
            _ => return Ok(()),
        };
        let filed = self.books(scope.profile)?.indexed_revision(&id.to_string());
        if filed.is_none()
            && let Ok(View::Resource(r)) = self.store.read(scope, self.day, Query::Resource(id))
        {
            let now = self.now;
            migrate(self.books(scope.profile)?, *r, now)?;
        }
        Ok(())
    }

    fn book(&mut self, scope: Scope, request: Book) -> Result<NoteResponse, Error> {
        let now = self.now;
        self.file_asked(scope, &request)?;
        let lib = self.books(scope.profile)?;
        let (pin, reply) = match request {
            Book::Watch(send) => {
                let watch = if let Some(watch) = &self.folder_watch {
                    NoteWatch {
                        events: watch.events.subscribe(),
                        seen: watch.version,
                        paths: vec![],
                    }
                } else {
                    let lib = self.books(scope.profile)?;
                    // Subscribe before the scan so a concurrent edit isn't lost.
                    let folder = FolderWatch::start(lib.root());
                    let events = folder.as_ref().map(|f| f.events.subscribe());
                    lib.reconcile(now).map_err(|_| Error::Unavailable)?;
                    let events = events.map_err(|_| Error::Unavailable)?;
                    self.folder_watch = Some(folder?);
                    NoteWatch {
                        events,
                        seen: 0,
                        paths: vec![],
                    }
                };
                let _ = send.send(watch);
                return Ok(NoteResponse::Done);
            }
            Book::Refresh(paths, send) => {
                let changed = (paths.is_empty() || lib.stale(&paths))
                    && !lib
                        .reconcile(now)
                        .map_err(|_| Error::Unavailable)?
                        .is_empty();
                let watch = self.folder_watch.as_mut().ok_or(Error::Unavailable)?;
                if changed {
                    watch.version = watch.version.wrapping_add(1);
                }
                let _ = send.send(watch.version);
                return Ok(NoteResponse::Done);
            }
            Book::Locate(id, send) => {
                let path = lib.absolute(&id).ok_or(Error::Missing)?;
                let _ = send.send(path);
                return Ok(NoteResponse::Done);
            }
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
                            | NoteCall::Trash { .. }
                            | NoteCall::Restore { .. }
                            | NoteCall::Backlinks { .. }
                            | NoteCall::OfTask { .. }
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

/// Build a fresh index from staged Markdown. No database or cached text from
/// the old notebook becomes authoritative in the new profile.
pub fn index_import(
    root: &std::path::Path,
    old_index: &std::path::Path,
    profile: ProfileId,
    now: i64,
    visit: impl FnMut(ResourceId, String, bool, bool) -> bool,
) -> Result<bool, Error> {
    let mut lib = Library::open(root, &profile.to_string()).map_err(|_| Error::Unavailable)?;
    lib.import_folder(old_index, now, visit)
        .map_err(|_| Error::Unavailable)
}
