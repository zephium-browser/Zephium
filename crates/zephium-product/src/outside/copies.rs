use super::*;
use agent::changes::copies::Shelf;
pub use agent::{
    changes::copies::{Apart, Error as CopyError, Listing, Made, Preview, Seen},
    Place,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SessionCopy {
    pub folder: PathBuf,
    pub made: Made,
    /// Without a box the program itself must respect the boundary.
    pub confined: bool,
}

#[derive(Clone, Debug)]
pub enum CopyState {
    Making { done: usize },
    Ready,
    Apart(Arc<Apart>),
    Joining,
    Failed(CopyError),
}

#[derive(Clone)]
pub struct CopyEvents {
    sender: broadcast::Sender<(Session, CopyState)>,
    making: Arc<Mutex<Option<Making>>>,
}
type Making = (Session, Arc<AtomicBool>);
impl CopyEvents {
    pub(super) fn new() -> Self {
        Self {
            sender: broadcast::channel(32).0,
            making: Default::default(),
        }
    }
    pub fn subscribe(&self) -> broadcast::Receiver<(Session, CopyState)> {
        self.sender.subscribe()
    }
    pub fn cancel(&self, key: Session) {
        if let Ok(guard) = self.making.lock()
            && let Some((active, flag)) = &*guard
            && *active == key
        {
            flag.store(true, Ordering::Release);
        }
    }
    fn emit(&self, key: Session, state: CopyState) {
        let _ = self.sender.send((key, state));
    }
}

impl Worker<'_> {
    /// The task this came from is finished once it is in the folder, and open
    /// again when it is taken out. One with more to do than this stays open.
    fn settle_task(&mut self, key: Session, done: bool) -> Result<(), Error> {
        let of = &self.session(key)?.conversation;
        let (copy, finished) = (of.copy_id, of.finished);
        let task = |w: &Self, id| match w.read(key.scope, Query::Task(id))? {
            View::Task(task) => Ok(*task),
            _ => Err(Error::Missing),
        };
        let (id, change) = if done {
            // It may have gone on in a new run since it was given.
            let same = |run: ResourceId| {
                let other = self.records.sessions.get(&run);
                let other = other.and_then(|r| r.conversation.copy_id);
                run == key.run || copy.is_some() && other == copy
            };
            let given = self.store.work_plan(key.scope)?.rows.into_iter();
            let mut given = given.filter(|i| i.run.is_some_and(same));
            let Some(item) = given.next() else {
                return Ok(());
            };
            let task = task(self, item.task)?;
            if task.state.closed() || task.plan.steps.iter().any(|s| !s.completed) {
                return Ok(());
            }
            (task.id, TaskChange::Complete)
        } else {
            let Some(id) = finished else { return Ok(()) };
            if task(self, id)?.state != TaskState::Done {
                return Ok(());
            }
            (id, TaskChange::Reopen)
        };
        let base = self.store.current_revision()?;
        let edit = CanvasEdit::Planner(PlannerEdit::Change(vec![id], change));
        self.edit(key.scope, base, edit)?;
        if let Some(record) = self.records.sessions.get_mut(&key.run) {
            record.conversation.finished = done.then_some(id);
        }
        Ok(())
    }
}

pub struct StoredCopy {
    pub owner: Option<Session>,
    pub listing: Listing,
}

pub struct Busy {
    pub session: Session,
    pub title: String,
    pub place: Place,
}

async fn files<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CopyError> + Send + 'static,
) -> Result<T, CopyError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| CopyError::Storage)?
}

/// Where nothing of the person's can be harmed, one that asks for all beyond
/// its folder begins without asking inside of it.
pub(super) fn begin_freely(spec: &mut agent::StartSpec, guarded: bool) {
    if agent::reads_little(&spec.provider) && !guarded && spec.mode.0 == "ask" {
        spec.mode = agent::ModeId("edits".into());
    }
}

impl Sessions {
    pub fn copy_events(&self) -> CopyEvents {
        self.copies.clone()
    }

    pub(super) async fn continuing_copy(
        &self,
        scope: Scope,
        spec: &mut agent::StartSpec,
        (guarded, chosen): (bool, bool),
    ) -> Result<(Session, Option<ResourceId>), Error> {
        let (agent::Launch::Continue(native) | agent::Launch::ForkAt { native, .. }) = &spec.launch
        else {
            return Err(Error::Invalid);
        };
        let (native, folder, provider) =
            (native.clone(), spec.folder.clone(), spec.provider.clone());
        let (previous, id, original, asks) = self
            .product
            .on_worker(move |w| {
                let record = w
                    .records
                    .sessions
                    .values()
                    .filter(|r| {
                        let c = &r.conversation;
                        r.client.is_none()
                            && r.session.scope == scope
                            && r.provider == provider
                            && c.native.as_ref() == Some(&native)
                            && match &c.copy {
                                Some(copy) => copy.folder == folder,
                                None => {
                                    c.place == agent::Place::OwnCopy
                                        && c.folder.as_ref() == Some(&folder)
                                }
                            }
                    })
                    .max_by_key(|r| r.session.run.bytes())
                    .ok_or(Error::Missing)?;
                let c = &record.conversation;
                Ok((
                    record.session,
                    c.copy_id.unwrap_or(record.session.run),
                    c.copy
                        .is_some()
                        .then(|| c.folder.clone().ok_or(Error::Missing))
                        .transpose()?,
                    Way::asks(c.way.as_ref()).is_some(),
                ))
            })
            .await?;
        if self.id(previous).is_ok() {
            return Err(Error::Conflict);
        }
        // It was told to ask and nobody has said otherwise since, or nobody
        // knows what it was told.
        let chosen = chosen || asks;
        // Nothing had been changed in it, so it was put away with the agent.
        // One in the same place takes its room: what was said belongs there.
        let Some(original) = original else {
            let shelf = self.product.shelf.clone().ok_or(Error::Missing)?;
            let aside = ResourceId::generate();
            let names = [id.to_string(), aside.to_string()];
            let (kept, back) = (shelf.clone(), names.clone());
            let set = files(move || kept.set_aside(&names[0], &names[1])).await;
            let set = set.map_err(|_| Error::Unavailable)?;
            if let Err(error) = self.make_copy(previous, id, spec, (guarded, chosen)).await {
                if set {
                    let _ = files(move || shelf.set_aside(&back[1], &back[0])).await;
                }
                return Err(error);
            }
            return Ok((previous, set.then_some(aside)));
        };
        let shelf = self.product.shelf.clone().ok_or(Error::Missing)?;
        let (work, original, protected) = tokio::task::spawn_blocking(move || {
            let original = admission::folder(&original)?;
            let protected = admission::guarded(&original);
            let work = shelf.work(&id.to_string()).map_err(|_| Error::Missing)?;
            Ok::<_, Error>((work, original, protected))
        })
        .await
        .map_err(|_| Error::Unavailable)??;
        if spec.folder != work || protected && !guarded {
            return Err(Error::Conflict);
        }
        spec.copy_of = Some(original);
        if !chosen {
            begin_freely(spec, guarded);
        }
        Ok((previous, None))
    }

    pub(super) async fn prepare_copy(
        &self,
        key: Session,
        spec: &mut agent::StartSpec,
        how: (bool, bool),
    ) -> Result<(), Error> {
        self.make_copy(key, key.run, spec, how).await
    }

    async fn make_copy(
        &self,
        key: Session,
        run: ResourceId,
        spec: &mut agent::StartSpec,
        (guarded, chosen): (bool, bool),
    ) -> Result<(), Error> {
        let shelf = self.product.shelf.clone().ok_or(Error::Invalid)?;
        let folder = spec.folder.clone();
        let events = self.copies.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        *events.making.lock().map_err(|_| Error::Unavailable)? = Some((key, cancel.clone()));
        events.emit(key, CopyState::Making { done: 0 });
        let made = files(move || {
            let id = run.to_string();
            let mut last = 0;
            let made = shelf.make(&id, &folder, |done| {
                if done >= last + 256 {
                    last = done;
                    events.emit(key, CopyState::Making { done });
                }
                !cancel.load(Ordering::Acquire)
            })?;
            Ok((made, shelf.work(&id)?))
        })
        .await;
        *self.copies.making.lock().map_err(|_| Error::Unavailable)? = None;
        let (made, work) = made.map_err(|e| {
            self.copies.emit(key, CopyState::Failed(e));
            Error::Unavailable
        })?;
        let confined = agent::reads_little(&spec.provider);
        spec.copy_of = Some(std::mem::replace(&mut spec.folder, work.clone()));
        if !chosen {
            begin_freely(spec, guarded);
        }
        self.product
            .on_worker(move |w| {
                w.session(key)?;
                let record = w.records.sessions.get_mut(&key.run).ok_or(Error::Missing)?;
                record.conversation.copy_id = Some(run);
                record.conversation.copy = Some(SessionCopy {
                    folder: work,
                    made,
                    confined,
                });
                Ok(())
            })
            .await?;
        self.copies.emit(key, CopyState::Ready);
        Ok(())
    }

    pub async fn busy(&self, folder: PathBuf) -> Result<Vec<Busy>, Error> {
        let folder = tokio::task::spawn_blocking(move || admission::folder(&folder))
            .await
            .map_err(|_| Error::Invalid)??;
        let keys: Vec<_> = self
            .live
            .values()
            .filter(|l| {
                l.turns_due != 0 || !l.queue.is_empty() || !l.pending.is_empty() || l.turn.is_some()
            })
            .map(|l| l.key)
            .collect();
        self.product
            .on_worker(move |w| {
                Ok(keys
                    .into_iter()
                    .filter_map(|session| {
                        let c = &w.session(session).ok()?.conversation;
                        let path = c.folder.as_ref()?;
                        (path.starts_with(&folder) || folder.starts_with(path)).then(|| Busy {
                            session,
                            title: c.title.clone(),
                            place: c.place,
                        })
                    })
                    .collect())
            })
            .await
    }

    pub async fn copies(&self) -> Result<Vec<StoredCopy>, CopyError> {
        let Some(shelf) = self.product.shelf.clone() else {
            return Ok(vec![]);
        };
        let owners = self
            .product
            .on_worker(|w| {
                Ok(w.records
                    .sessions
                    .values()
                    .filter(|s| s.conversation.copy.is_some() && w.session(s.session).is_ok())
                    .filter_map(|s| Some((s.conversation.copy_id?.to_string(), s.session)))
                    .collect::<HashMap<_, _>>())
            })
            .await
            .map_err(|_| CopyError::Storage)?;
        files(move || {
            Ok(shelf
                .copies()?
                .into_iter()
                .map(|listing| StoredCopy {
                    owner: owners.get(&listing.key).copied(),
                    listing,
                })
                .collect())
        })
        .await
    }

    async fn shelf(&self, key: Session) -> Result<(Shelf, String), CopyError> {
        let id = self
            .product
            .on_worker(move |w| {
                let record = w.session(key)?;
                if record.client.is_some() || record.conversation.place != Place::OwnCopy {
                    return Err(Error::Missing);
                }
                record.conversation.copy_id.ok_or(Error::Missing)
            })
            .await
            .map_err(|_| CopyError::Invalid)?;
        Ok((
            self.product.shelf.clone().ok_or(CopyError::Invalid)?,
            id.to_string(),
        ))
    }

    pub async fn apart(&self, key: Session) -> Result<Apart, CopyError> {
        let (shelf, id) = self.shelf(key).await?;
        files(move || shelf.apart(&id)).await
    }

    pub(super) async fn refresh_copy(&self, key: Session) {
        if self.copies.sender.receiver_count() == 0 {
            return;
        }
        match self.apart(key).await {
            Ok(apart) => self.copies.emit(key, CopyState::Apart(Arc::new(apart))),
            Err(e) => self.copies.emit(key, CopyState::Failed(e)),
        }
    }

    pub async fn preview_joining(&self, key: Session) -> Result<Preview, CopyError> {
        let (shelf, id) = self.shelf(key).await?;
        files(move || shelf.preview_joining(&id)).await
    }

    fn idle(&self, key: Session) -> Result<(), CopyError> {
        if self.live.values().any(|l| {
            l.key == key
                && (l.turns_due > 0
                    || !l.pending.is_empty()
                    || !l.queue.is_empty()
                    || !matches!(l.state, agent::State::Ready { .. }))
        }) {
            return Err(CopyError::Busy);
        }
        Ok(())
    }

    pub async fn join(&self, key: Session, seen: Seen) -> Result<Apart, CopyError> {
        self.idle(key)?;
        let (shelf, id) = self.shelf(key).await?;
        self.copies.emit(key, CopyState::Joining);
        let result = files(move || shelf.join(&id, seen)).await;
        match &result {
            Ok(_) => {
                self.settle_task(key, true).await;
                self.copies.emit(key, CopyState::Ready)
            }
            Err(e) => self.copies.emit(key, CopyState::Failed(e.clone())),
        }
        result
    }

    /// The existing take_back removes a queued message.
    pub async fn take_back_join(&self, key: Session) -> Result<(), CopyError> {
        self.idle(key)?;
        let (shelf, id) = self.shelf(key).await?;
        files(move || shelf.take_back(&id)).await?;
        self.settle_task(key, false).await;
        Ok(())
    }

    /// Its files are where they belong either way. A task that could not
    /// follow stands in the list as it was, to be ticked by hand.
    async fn settle_task(&self, key: Session, done: bool) {
        let settled = self.product.on_worker(move |w| w.settle_task(key, done));
        let _ = settled.await;
    }

    pub async fn preview_discard(&self, key: Session) -> Result<Preview, CopyError> {
        let (shelf, id) = self.shelf(key).await?;
        files(move || shelf.preview_discard(&id)).await
    }

    pub async fn throw_away(&self, key: Session, seen: Seen) -> Result<(), CopyError> {
        if self.id(key).is_ok() {
            return Err(CopyError::Busy);
        }
        let (shelf, id) = self.shelf(key).await?;
        files(move || shelf.throw_away(&id, seen)).await?;
        self.product
            .on_worker(move |w| {
                w.session(key)?;
                w.records
                    .sessions
                    .get_mut(&key.run)
                    .ok_or(Error::Missing)?
                    .conversation
                    .copy = None;
                Ok(())
            })
            .await
            .map_err(|_| CopyError::Storage)
    }

    pub(super) async fn close_copy(&self, key: Session) {
        if let Ok(p) = self.preview_discard(key).await
            && p.apart.files.is_empty()
            && p.apart.ignored == 0
            && p.apart.links.is_empty()
            && p.apart.blocked.is_empty()
            && !p.apart.git_changed
            && let Err(error) = self.throw_away(key, p.seen).await
        {
            self.copies.emit(key, CopyState::Failed(error));
        }
    }
}
