//! One service per ordinary profile. The host checks window authority before
//! constructing Scope. Page messages must never reach this interface directly.
mod admission;
mod books;
mod hours;
pub use books::{index_import, Book, NoteWatch};
pub use hours::Clock;
pub mod authority;
pub mod connected;
pub mod outside;
mod persistence;
mod records;
pub mod sites;
#[cfg(test)]
mod tests;
pub mod watching;
mod work;
pub use work::AnswerError;
pub mod workspace;

use persistence::Cache;
pub use records::*;
use std::path::PathBuf;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
pub use zephium_core::product::*;
use zephium_core::{profiles::ProfileKind, session::PersistedProfile};
pub use zephium_notes::{paragraph, valid_note_path, words};
pub use zephium_store::CanvasEdit;
use zephium_store::ProductStore;

type Job = Box<dyn FnOnce(&mut State) + Send>;

struct State {
    meter: hours::Meter,
    folder_watch: Option<books::FolderWatch>,
    library: Option<zephium_notes::Library>,
    root: Option<(PathBuf, ProfileId)>,
    store: ProductStore,
    records: Cache,
    changes: broadcast::Sender<Operation>,
    suggested: watch::Sender<u64>,
    watches_allowed: bool,
    day: Date,
    now: i64,
}

impl State {
    fn transact<T>(
        &mut self,
        writing: bool,
        f: impl FnOnce(&mut Worker) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut changes = vec![];
        let mut suggested = false;
        let records = &mut self.records;
        let result = self.store.with_records(writing, |store| {
            let mut worker = Worker {
                store,
                records,
                watches_allowed: self.watches_allowed,
                day: self.day,
                now: self.now,
                changes: &mut changes,
                suggested: &mut suggested,
            };
            let value = f(&mut worker)?;
            let rows = worker.records.save(&worker.store)?;
            Ok((value, rows))
        });
        let value = records.finish(result)?;
        for change in changes {
            let _ = self.changes.send(change);
        }
        if suggested {
            self.suggested.send_modify(|n| *n = n.wrapping_add(1));
        }
        Ok(value)
    }
}

struct Worker<'a> {
    store: zephium_store::ProductEdit<'a>,
    records: &'a mut Cache,
    changes: &'a mut Vec<Operation>,
    /// Whether what waits for the person's answer changed.
    suggested: &'a mut bool,
    watches_allowed: bool,
    day: Date,
    now: i64,
}

impl Worker<'_> {
    fn read(&self, scope: Scope, query: Query) -> Result<View, Error> {
        let mut view = self.store.read(scope, self.day, query)?;
        self.records.project(&mut view);
        Ok(view)
    }
    fn snapshot(&self, scope: Scope) -> Result<Snapshot, Error> {
        let View::Snapshot(snapshot) = self.read(scope, Query::Snapshot)? else {
            return Err(Error::Unavailable);
        };
        Ok(*snapshot)
    }
    fn apply(&mut self, scope: Scope, base: Revision, intent: Intent) -> Result<Operation, Error> {
        self.edit(scope, base, CanvasEdit::Intent(intent))
    }
    fn edit(&mut self, scope: Scope, base: Revision, edit: CanvasEdit) -> Result<Operation, Error> {
        let mut edit = edit;
        let audience = match &edit {
            CanvasEdit::Intent(Intent::Learn { applies, .. }) => Some(*applies),
            CanvasEdit::Intent(Intent::Correct(id, _) | Intent::Forget(id)) => {
                let View::Knowledge(pages) = self.read(scope, Query::Knowledge)? else {
                    return Err(Error::Missing);
                };
                Some(
                    pages
                        .into_iter()
                        .find(|p| p.id == *id && p.applies.includes(scope))
                        .ok_or(Error::Missing)?
                        .applies,
                )
            }
            _ => None,
        };
        let mut outside = None;
        let mut corrected = None;
        let mut forgotten = None;
        match &mut edit {
            CanvasEdit::Intent(Intent::SaveTask(t)) => {
                if let Owner::OutsideAgent(agent) = t.context.owner
                    && self.records.sessions.contains_key(&agent)
                {
                    outside = Some(agent);
                    t.context.owner = Owner::Agent;
                }
            }
            CanvasEdit::Intent(Intent::Learn { learned_by, .. }) => {
                if let Owner::OutsideAgent(agent) = *learned_by
                    && self.records.sessions.contains_key(&agent)
                {
                    outside = Some(agent);
                    *learned_by = Owner::Agent;
                }
            }
            CanvasEdit::Intent(Intent::Correct(id, _)) => corrected = Some(*id),
            CanvasEdit::Intent(Intent::Forget(id)) => forgotten = Some(*id),
            _ => {}
        }
        let saving = matches!(edit, CanvasEdit::Intent(Intent::SaveTask(_)));
        let receipt = self.store.edit(scope, base, self.day, self.now, edit)?;
        if let Some(applies) = audience {
            self.records
                .knowledge_changes
                .retain(|(a, _)| *a != applies);
            self.records
                .knowledge_changes
                .push((applies, receipt.revision));
        }
        for change in &receipt.changes {
            if let Change::Workflow(id) = change {
                self.records.workflow_changes.insert(*id, receipt.revision);
            }
            if let Change::Task(id) | Change::Learned(id) = change {
                if let Some(agent) = outside {
                    self.records.outside_owners.insert(*id, agent);
                } else if saving {
                    self.records.outside_owners.remove(id);
                }
            }
        }
        if let Some(id) = corrected {
            self.records.pages.entry(id).or_default().corrected_ms = Some(self.now);
        }
        if let Some(id) = forgotten {
            self.records.pages.remove(&id);
            self.records.outside_owners.remove(&id);
            for page in self.records.pages.values_mut() {
                page.links.retain(|other| *other != id);
            }
        }
        if !receipt.changes.is_empty() {
            self.changes.push(receipt.clone());
        }
        Ok(receipt)
    }
}

/// The writer returns the transaction boundaries with the operation that
/// produced them. Background saves and other windows cannot claim the sample.
pub struct EditReport {
    pub operation: Operation,
    #[cfg(feature = "measure")]
    pub timing: Option<zephium_store::WriteTiming>,
}

enum Request {
    Job(Job),
    Read(Scope, Query, oneshot::Sender<Result<View, Error>>),
    Apply(
        Scope,
        Revision,
        Box<CanvasEdit>,
        Author,
        oneshot::Sender<Result<EditReport, Error>>,
    ),
    Resume(oneshot::Sender<Result<Option<(SpaceId, WorkspaceId)>, Error>>),
    Close(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct ProductService {
    shelf: Option<zephium_agents::changes::copies::Shelf>,
    assignment: Option<ResourceId>,
    suggest_names: bool,
    by: Author,
    requests: mpsc::Sender<Request>,
    changes: broadcast::Sender<Operation>,
    suggested: watch::Sender<u64>,
}

impl ProductService {
    /// Whether one can work in a copy of its folder.
    pub fn makes_copies(&self) -> bool {
        self.shelf.is_some()
    }

    /// Supply the private destination and optionally the offline 1.x directory.
    /// No filesystem work happens on the caller's executor.
    pub async fn open(
        directory: PathBuf,
        profile: PersistedProfile,
        source: Option<PathBuf>,
    ) -> Result<Self, Error> {
        Self::open_profile(directory.clone(), directory, profile, source, true).await
    }

    pub async fn open_profile(
        directory: PathBuf,
        data_root: PathBuf,
        profile: PersistedProfile,
        source: Option<PathBuf>,
        watches_allowed: bool,
    ) -> Result<Self, Error> {
        if profile.kind == ProfileKind::Incognito {
            return Err(Error::Invalid);
        }
        Self::start(
            Some(data_root),
            move || ProductStore::open(&directory, profile.id, source.as_deref()),
            profile.id,
            watches_allowed,
        )
        .await
    }
    pub async fn private(directory: PathBuf, id: ProfileId) -> Result<Self, Error> {
        Self::start(
            None,
            move || ProductStore::private(&directory, id),
            id,
            false,
        )
        .await
    }
    async fn start(
        root: Option<PathBuf>,
        open: impl FnOnce() -> Result<ProductStore, Error> + Send + 'static,
        id: ProfileId,
        watches_allowed: bool,
    ) -> Result<Self, Error> {
        let (requests, mut queue) = mpsc::channel(64);
        let (changes, _) = broadcast::channel(128);
        let events = changes.clone();
        let suggested = watch::channel(0).0;
        let asks = suggested.clone();
        let (started, ready) = oneshot::channel();
        std::thread::Builder::new()
            .name("zephium-product".into())
            .spawn(move || {
                let store = match open() {
                    Ok(store) => store,
                    Err(error) => {
                        let _ = started.send(Err(error));
                        return;
                    }
                };
                let Ok(day) = jiff::Zoned::now().date().to_string().parse() else {
                    let _ = started.send(Err(Error::Unavailable));
                    return;
                };
                let records = match store
                    .read_records(id)
                    .and_then(|rows| Cache::load(id, rows))
                {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = started.send(Err(error));
                        return;
                    }
                };
                let shelf = root.as_ref().and_then(|root| {
                    let path = root.join(format!("session-copies-{id}"));
                    let shelf = zephium_agents::changes::copies::Shelf::open(&path).ok()?;
                    shelf.recover().ok()?;
                    Some(shelf)
                });
                let mut worker = State {
                    meter: Default::default(),
                    root: root.map(|p| (p, id)),
                    folder_watch: None,
                    library: None,
                    store,
                    records,
                    day,
                    now: 0,
                    changes: events,
                    watches_allowed,
                    suggested: asks,
                };
                worker.now = jiff::Timestamp::now().as_millisecond();
                loop {
                    match worker.transact(true, |w| w.recover_work(true)) {
                        Ok(true) => continue,
                        Ok(false) => break,
                        Err(e) => {
                            let _ = started.send(Err(e));
                            return;
                        }
                    }
                }
                if started.send(Ok(shelf)).is_err() {
                    return;
                }
                let mut closing = Vec::new();
                while let Some(request) = queue.blocking_recv() {
                    let now = jiff::Zoned::now();
                    let Ok(day) = now.date().to_string().parse() else {
                        break;
                    };
                    worker.day = day;
                    worker.now = now.timestamp().as_millisecond();
                    if worker
                        .folder_watch
                        .as_ref()
                        .is_some_and(books::FolderWatch::idle)
                    {
                        worker.folder_watch = None;
                    }
                    match request {
                        Request::Job(job) => job(&mut worker),
                        Request::Read(scope, query, reply) => {
                            let _ = reply.send(worker.transact(false, |w| w.read(scope, query)));
                        }
                        Request::Apply(scope, expected, intent, by, reply) => {
                            #[cfg(feature = "measure")]
                            let _ = worker.store.take_write_timing();
                            let result = worker.submit_window(scope, expected, *intent, by);
                            let _ = reply.send(result.map(|operation| EditReport {
                                operation,
                                #[cfg(feature = "measure")]
                                timing: worker.store.take_write_timing(),
                            }));
                        }
                        Request::Resume(reply) => {
                            let _ = reply.send(worker.store.resume());
                        }
                        Request::Close(reply) => {
                            queue.close();
                            // Other senders may already have admitted work behind Close.
                            closing.push(reply);
                        }
                    }
                }
                if !closing.is_empty() {
                    worker.finish_attention();
                    drop(worker);
                    for reply in closing {
                        let _ = reply.send(());
                    }
                }
            })
            .map_err(|_| Error::Unavailable)?;
        let shelf = ready.await.map_err(|_| Error::Unavailable)??;
        Ok(Self {
            shelf,
            assignment: None,
            suggest_names: false,
            by: Author::Person,
            requests,
            changes,
            suggested,
        })
    }

    /// Subscribe before reading the snapshot. Discard revisions already drawn
    /// and re-read on Lagged or a revision gap.
    pub fn subscribe(&self) -> broadcast::Receiver<Operation> {
        self.changes.subscribe()
    }

    /// Moves whenever something is suggested or answered. Suggestions change
    /// nothing in the profile, so they have no revision of their own.
    pub fn suggestions(&self) -> watch::Receiver<u64> {
        self.suggested.subscribe()
    }

    pub async fn read(&self, scope: Scope, query: Query) -> Result<View, Error> {
        let (send, recv) = oneshot::channel();
        self.send(Request::Read(scope, query, send))?;
        recv.await.map_err(|_| Error::Unavailable)?
    }

    /// Rebuild off the foreground executor after local content changes.
    pub async fn field(&self, scope: Scope) -> Result<zephium_search::Field, Error> {
        let View::Field(rows) = self.read(scope, Query::Field).await? else {
            return Err(Error::Unavailable);
        };
        tokio::task::spawn_blocking(move || zephium_search::Field::new(scope.profile, rows))
            .await
            .map_err(|_| Error::Unavailable)
    }

    /// Keep the full subject visible on rejection, including stale placement.
    pub async fn keep_results(
        &self,
        scope: Scope,
        expected: Revision,
        card: CardId,
        subject: &mut zephium_search::Subject,
        chosen: &[(&str, Option<Bounds>)],
    ) -> Result<Operation, Error> {
        let intent = subject.keep(card, chosen).map_err(|_| Error::Invalid)?;
        let receipt = self.submit(scope, expected, intent).await?;
        subject.fold(true);
        Ok(receipt)
    }

    pub async fn snapshot(&self, scope: Scope) -> Result<Snapshot, Error> {
        match self.read(scope, Query::Snapshot).await? {
            View::Snapshot(snapshot) => Ok(*snapshot),
            _ => Err(Error::Unavailable),
        }
    }

    /// The same for somebody else, who is written down with what they change.
    pub fn by(&self, by: Author) -> Self {
        Self { by, ..self.clone() }
    }

    /// Plans may suggest names. Only the person can rename a workspace.
    pub fn for_runs(&self) -> Self {
        Self {
            suggest_names: true,
            ..self.clone()
        }
    }

    /// Resolves after commit. Only overlapping edits invalidate a stale base.
    pub async fn submit(
        &self,
        scope: Scope,
        expected: Revision,
        intent: Intent,
    ) -> Result<Operation, Error> {
        let edit = match intent {
            Intent::StartRun {
                owner,
                title,
                cards,
            } if self.assignment.is_some() => CanvasEdit::Drive(Drive::Start(
                self.assignment.ok_or(Error::Invalid)?,
                owner,
                title,
                cards,
            )),
            Intent::RenameWorkspace(name) if self.suggest_names => CanvasEdit::SuggestName(name),
            other => CanvasEdit::Intent(other),
        };
        self.edit(scope, expected, edit).await
    }

    pub async fn field_drafts(
        &self,
        slot: u8,
        profile: ProfileId,
    ) -> Result<Vec<(FieldPlace, String)>, Error> {
        self.on_worker(move |w| w.store.field_drafts(slot, profile))
            .await
    }
    pub async fn save_draft(
        &self,
        slot: u8,
        profile: ProfileId,
        place: FieldPlace,
        body: String,
    ) -> Result<(), Error> {
        self.on_worker(move |w| w.store.save_draft(slot, profile, place, &body))
            .await
    }
    pub async fn save_position(
        &self,
        profile: ProfileId,
        page: ItemId,
        url: String,
        position: PagePosition,
    ) -> Result<bool, Error> {
        self.on_worker(move |w| w.store.save_position(profile, page, &url, position))
            .await
    }

    /// Forgets pages closed lately; what was taken can be put back.
    pub async fn forget_closed(&self, which: Forgotten) -> Result<Vec<ClosedStep>, Error> {
        self.on_worker(move |w| {
            let (taken, changed) = w.store.forget_closed(&which)?;
            w.store.forget_offers(Some(&which), zephium_search::about)?;
            w.changes.extend(changed);
            Ok(taken)
        })
        .await
    }
    /// Keeps of one old day only how every canvas was at its end, and says when
    /// the next one is due.
    pub async fn fold_steps(&self) -> Result<Option<i64>, Error> {
        self.on_worker(move |w| w.store.fold_steps(w.now)).await
    }
    /// The words of searches that are nowhere any more are forgotten as well.
    pub async fn forget_offers(&self) -> Result<(), Error> {
        self.on_worker(move |w| w.store.forget_offers(None, zephium_search::about))
            .await
    }
    pub async fn restore_closed(&self, steps: Vec<ClosedStep>) -> Result<(), Error> {
        self.on_worker(move |w| {
            let changed = w.store.restore_closed(steps)?;
            w.changes.extend(changed);
            Ok(())
        })
        .await
    }
    /// Where an address was left last.
    pub async fn position_of(&self, url: String) -> Result<Option<PagePosition>, Error> {
        self.on_worker(move |w| w.store.position_of(&url)).await
    }
    pub async fn picture_wanted(&self, url: String, since: i64) -> Result<bool, Error> {
        self.on_worker(move |w| w.store.picture_wanted(&url, since))
            .await
    }
    pub async fn page_held(&self, url: String) -> Result<bool, Error> {
        self.on_worker(move |w| w.store.page_held(&url)).await
    }
    pub async fn keep_picture(
        &self,
        url: String,
        seen: i64,
        body: Vec<u8>,
    ) -> Result<Vec<String>, Error> {
        self.on_worker(move |w| w.store.keep_picture(&url, seen, &body))
            .await
    }
    pub async fn heavy_pictures(&self) -> Result<Vec<(String, i64, Vec<u8>)>, Error> {
        self.on_worker(|w| w.store.heavy_pictures()).await
    }
    pub async fn lighter_picture(
        &self,
        url: String,
        seen: i64,
        body: Vec<u8>,
    ) -> Result<(), Error> {
        self.on_worker(move |w| w.store.lighter_picture(&url, seen, &body))
            .await
    }
    pub async fn kept_picture(&self, url: String) -> Result<Option<Vec<u8>>, Error> {
        self.on_worker(move |w| w.store.kept_picture(&url)).await
    }
    pub async fn asked_rows(
        &self,
        space: SpaceId,
        since: Date,
        today: Date,
    ) -> Result<Vec<AskedRow>, Error> {
        self.on_worker(move |w| w.store.asked_rows(space, since, today))
            .await
    }
    /// Whether a subject may be offered as a workspace now. It is on one day.
    pub async fn may_offer(
        &self,
        space: SpaceId,
        about: String,
        today: i64,
    ) -> Result<bool, Error> {
        self.on_worker(move |w| w.store.may_offer(space, &about, today, w.now))
            .await
    }
    pub async fn refuse_offer(&self, space: SpaceId, about: String) -> Result<(), Error> {
        self.on_worker(move |w| w.store.refuse_offer(space, &about))
            .await
    }
    /// Keeps what a search showed first.
    pub async fn keep_found(
        &self,
        card: CardId,
        seen: i64,
        pictures: Vec<FoundPicture>,
    ) -> Result<(), Error> {
        self.on_worker(move |w| w.store.keep_found(card, seen, &pictures))
            .await
    }
    pub async fn found_pictures(&self, card: CardId) -> Result<Vec<FoundPicture>, Error> {
        self.on_worker(move |w| w.store.found_pictures(card)).await
    }
    pub async fn forget_seen(&self, which: Forgotten) -> Result<(), Error> {
        self.on_worker(move |w| w.store.forget_seen(&which)).await
    }
    pub async fn forget_pictures(&self, urls: Vec<String>) -> Result<(), Error> {
        self.on_worker(move |w| w.store.forget_pictures(&urls))
            .await
    }

    /// What the clock has to say, after the one that was just dealt with.
    pub async fn take_reminders(
        &self,
        day: Date,
        minute: u16,
        heard: Option<ResourceId>,
    ) -> Result<zephium_core::product::Reminders, Error> {
        self.on_worker(move |w| w.store.take_reminders(day, minute, heard))
            .await
    }

    pub async fn resume(&self) -> Result<Option<(SpaceId, WorkspaceId)>, Error> {
        let (send, recv) = oneshot::channel();
        self.send(Request::Resume(send))?;
        recv.await.map_err(|_| Error::Unavailable)?
    }

    pub async fn edit(
        &self,
        scope: Scope,
        expected: Revision,
        intent: CanvasEdit,
    ) -> Result<Operation, Error> {
        Ok(self.edit_report(scope, expected, intent).await?.operation)
    }

    pub async fn edit_report(
        &self,
        scope: Scope,
        expected: Revision,
        intent: CanvasEdit,
    ) -> Result<EditReport, Error> {
        let (send, recv) = oneshot::channel();
        self.send(Request::Apply(
            scope,
            expected,
            Box::new(intent),
            self.by,
            send,
        ))?;
        recv.await.map_err(|_| Error::Unavailable)?
    }

    async fn on_worker<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Worker) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let (send, recv) = oneshot::channel();
        self.send(Request::Job(Box::new(move |worker| {
            if !send.is_closed() {
                let _ = send.send(worker.transact(false, f));
            }
        })))?;
        recv.await.map_err(|_| Error::Unavailable)?
    }

    fn send(&self, request: Request) -> Result<(), Error> {
        self.requests.try_send(request).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => Error::Capacity,
            mpsc::error::TrySendError::Closed(_) => Error::Unavailable,
        })
    }

    /// Drain admitted operations and release the database before profile removal.
    pub async fn close(self) -> Result<(), Error> {
        let (send, recv) = oneshot::channel();
        self.requests
            .send(Request::Close(send))
            .await
            .map_err(|_| Error::Unavailable)?;
        recv.await.map_err(|_| Error::Unavailable)
    }
}

#[cfg(test)]
mod service_tests {
    use super::*;
    #[tokio::test]
    async fn close_waits_for_work_already_admitted_by_another_window() {
        let dir = tempfile::tempdir().unwrap();
        let profile = PersistedProfile {
            id: 1.into(),
            name: "Profile".into(),
            kind: ProfileKind::Named,
        };
        let product = ProductService::open(dir.path().into(), profile, None)
            .await
            .unwrap();
        let (release, wait) = oneshot::channel();
        product
            .send(Request::Job(Box::new(move |_| {
                wait.blocking_recv().unwrap()
            })))
            .unwrap();
        let (reply, closed) = oneshot::channel();
        product.send(Request::Close(reply)).unwrap();
        let (reply, mut saved) = oneshot::channel();
        product
            .send(Request::Job(Box::new(move |_| reply.send(()).unwrap())))
            .unwrap();
        release.send(()).unwrap();
        closed.await.unwrap();
        saved.try_recv().unwrap();
    }

    #[tokio::test]
    async fn profile_isolation_in_storage_replies_and_ordered_changes() {
        let dir = tempfile::tempdir().unwrap();
        let profile = |id| PersistedProfile {
            id: ProfileId::from(id),
            name: "Profile".into(),
            kind: ProfileKind::Named,
        };
        let first = ProductService::open(dir.path().into(), profile(1), None)
            .await
            .unwrap();
        let second = ProductService::open(dir.path().into(), profile(2), None)
            .await
            .unwrap();
        let scope = Scope {
            profile: 1.into(),
            space: 3.into(),
            workspace: None,
        };
        let mut events = first.subscribe();
        let mut other = second.subscribe();
        let space = Space {
            id: scope.space,
            name: "Studio".into(),
            order: 0,
            look: Default::default(),
            context: "Private".into(),
        };
        let op = first
            .submit(scope, 0, Intent::SaveSpace(space))
            .await
            .unwrap();
        assert_eq!(events.recv().await.unwrap(), op);
        assert_eq!(second.snapshot(scope).await, Err(Error::Missing));
        assert_eq!(
            second.submit(scope, 0, Intent::Today).await,
            Err(Error::Missing)
        );
        assert_eq!(
            first.submit(scope, 0, Intent::Today).await,
            Err(Error::Conflict)
        );
        assert!(op.workspace.is_some());
        let today = first.submit(scope, 1, Intent::Today).await.unwrap();
        assert_eq!(today.workspace, op.workspace);
        assert_eq!(today.revision, op.revision);
        assert!(events.is_empty());
        let here = Scope {
            workspace: op.workspace,
            ..scope
        };
        let open = first
            .submit(
                here,
                op.revision,
                Intent::Open {
                    origin: Origin::Field,
                    content: Open::Search("orchards".into()),
                },
            )
            .await
            .unwrap();
        let card = open
            .changes
            .iter()
            .find_map(|change| match change {
                Change::Card(_, id) => Some(*id),
                _ => None,
            })
            .unwrap();
        let data = br#"event: start
data: {"search":"one","expect":["web"]}

event: items
data: {"part":"web","items":[{"kind":"web","id":"a","title":"Fruit","url":"https://fruit.example.org","site":{"name":"Fruit"},"facts":[],"keep":"session"}]}

event: done
data: {"cost":{}}

"#;
        let mut subject = zephium_search::replay(
            zephium_search::Request::new("orchards", zephium_search::Mode::Everything),
            [data.as_slice()],
            |_| {},
        )
        .unwrap();
        let pick = &[("a", None)];
        assert_eq!(
            first
                .keep_results(here, op.revision, card, &mut subject, pick)
                .await,
            Err(Error::Conflict)
        );
        assert!(!subject.folded());
        first
            .keep_results(here, open.revision, card, &mut subject, pick)
            .await
            .unwrap();
        assert!(subject.folded());
        let index = first.field(here).await.unwrap();
        assert!(matches!(
            index.understand(here.profile, "fruit.example.org").unwrap(),
            zephium_search::Action::Switch(FieldTarget::Card(..))
        ));
        assert!(matches!(second.field(here).await, Err(Error::Missing)));
        let empty = second
            .snapshot(Scope {
                profile: 2.into(),
                ..scope
            })
            .await
            .unwrap();
        assert!(empty.spaces.is_empty() && empty.active.is_empty());
        assert_eq!(other.try_recv(), Err(broadcast::error::TryRecvError::Empty));
        first.close().await.unwrap();
        second.close().await.unwrap();
    }
}
