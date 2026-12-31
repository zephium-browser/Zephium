use super::*;
use tokio::sync::watch;
use zephium_core::product::{CardId, ResourceId};
use zephium_search::{Error, Result};

const MAX_ACTIVE: usize = 2;
const RECENT: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchState {
    Queued,
    Starting,
    Running(CardId),
    Finished(CardId),
    Failed(Error),
    Stopped,
}

#[derive(Clone)]
pub struct SearchProgress {
    pub id: ResourceId,
    pub scope: Scope,
    pub state: SearchState,
    pub request: Arc<Request>,
    pub card: Option<CardId>,
    pub subject: Option<Arc<Subject>>,
}

pub type SearchFeed = watch::Receiver<Arc<Vec<SearchProgress>>>;
pub type SearchTicket = watch::Receiver<SearchProgress>;

struct Job {
    ticket: SearchTicket,
    stop: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
struct Jobs {
    closed: bool,
    active: HashMap<ResourceId, Job>,
}

pub(crate) struct Searches {
    pub(super) rates: tokio::sync::Mutex<Option<(u64, Option<zephium_search::Rates>)>>,
    slots: Arc<tokio::sync::Semaphore>,
    jobs: Mutex<Jobs>,
    feed: watch::Sender<Arc<Vec<SearchProgress>>>,
}

impl Default for Searches {
    fn default() -> Self {
        Self {
            rates: Default::default(),
            slots: Arc::new(tokio::sync::Semaphore::new(MAX_ACTIVE)),
            jobs: Default::default(),
            feed: Default::default(),
        }
    }
}
impl Searches {
    pub(crate) fn ticket(&self, id: ResourceId) -> Option<SearchTicket> {
        Some(self.jobs.lock().ok()?.active.get(&id)?.ticket.clone())
    }
    pub(crate) fn feed(&self) -> SearchFeed {
        self.feed.subscribe()
    }

    pub(crate) fn stop(&self, id: ResourceId) -> bool {
        let Ok(mut jobs) = self.jobs.lock() else {
            return false;
        };
        let Some(job) = jobs.active.get_mut(&id) else {
            return false;
        };
        job.stop.take().is_some_and(|stop| stop.send(()).is_ok())
    }

    pub(crate) async fn shutdown(&self) {
        let jobs = {
            let mut jobs = self
                .jobs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            jobs.closed = true;
            std::mem::take(&mut jobs.active)
        };
        for (_, job) in jobs {
            job.task.abort();
            let _ = job.task.await;
        }
        self.feed.send_replace(Arc::default());
    }

    fn publish(&self, mut row: SearchProgress) {
        self.feed.send_modify(|rows| {
            let rows = Arc::make_mut(rows);
            rows.retain(|v| v.id != row.id);
            if !matches!(
                row.state,
                SearchState::Queued | SearchState::Starting | SearchState::Running(_)
            ) {
                // Finished maps live in the store, not in a second profile cache.
                row.subject = None;
            }
            rows.push(row);
            if rows.len() > RECENT
                && let Some(i) = rows.iter().position(|v| {
                    !matches!(
                        v.state,
                        SearchState::Queued | SearchState::Starting | SearchState::Running(_)
                    )
                })
            {
                rows.remove(i);
            }
        });
    }

    pub(super) fn start<F, Fut>(
        self: &Arc<Self>,
        product: Product,
        scope: Scope,
        revision: i64,
        request: Request,
        read: F,
    ) -> Result<SearchTicket>
    where
        F: FnOnce(Request, Box<dyn FnMut(&Subject) + Send>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Subject>> + Send + 'static,
    {
        request.check()?;
        let mut jobs = self.jobs.lock().map_err(|_| Error::Unavailable)?;
        if jobs.closed {
            return Err(Error::Unavailable);
        }
        if jobs.active.len() >= RECENT {
            return Err(Error::Limit);
        }
        let id = ResourceId::generate();
        let slots = self.slots.clone();
        let permit = slots.clone().try_acquire_owned().ok();
        let row = SearchProgress {
            id,
            scope,
            state: if permit.is_some() {
                SearchState::Starting
            } else {
                SearchState::Queued
            },
            request: Arc::new(request.clone()),
            card: None,
            subject: None,
        };
        let (updates, ticket) = watch::channel(row.clone());
        self.publish(row);
        let owner = Arc::downgrade(self);
        let (stop, mut cancel) = oneshot::channel();
        let finish = owner.clone();
        let task = tokio::spawn(async move {
            let publish = move |state, card: Option<CardId>, subject: Option<Arc<Subject>>| {
                updates.send_modify(|v| {
                    v.state = state;
                    if card.is_some() {
                        v.card = card;
                    }
                    if subject.is_some() {
                        v.subject = subject;
                    }
                });
                if let Some(owner) = owner.upgrade() {
                    owner.publish(updates.borrow().clone());
                }
            };
            let run = async {
                let _permit = match permit {
                    Some(permit) => permit,
                    None => tokio::select! {
                        biased;
                        _=&mut cancel=>return Ok(SearchState::Stopped),
                        slot=slots.acquire_owned()=>{
                            publish(SearchState::Starting,None,None);
                            slot.map_err(|_|Error::Unavailable)?
                        }
                    },
                };
                let op = product
                    .submit(
                        scope,
                        revision,
                        Intent::Open {
                            origin: Origin::Field,
                            content: Open::Search(request.query.clone()),
                        },
                    )
                    .await
                    .map_err(|_| Error::Unavailable)?;
                let card = op
                    .changes
                    .iter()
                    .find_map(|c| match c {
                        Change::Card(_, id) => Some(*id),
                        _ => None,
                    })
                    .ok_or(Error::Unavailable)?;
                let running = publish.clone();
                running(SearchState::Running(card), Some(card), None);
                let update = Box::new(move |s: &Subject| {
                    // Only pictures of its page can still come after this.
                    let is_whole = !s.awaits().is_empty();
                    if s.engine().is_none() || s.hits().is_empty() || is_whole {
                        running(
                            SearchState::Running(card),
                            Some(card),
                            Some(Arc::new(s.clone())),
                        );
                    }
                });
                let subject = tokio::select! {
                    biased;
                    _=&mut cancel=>return Ok(SearchState::Stopped),
                    result=tokio::time::timeout(Duration::from_secs(90),read(request,update))=>result.map_err(|_|Error::Unavailable)??,
                };
                let Intent::SearchFinished { results, .. } = subject.archive(card)? else {
                    return Err(Error::Unavailable);
                };
                let title = subject.display_name();
                publish(
                    SearchState::Running(card),
                    Some(card),
                    Some(Arc::new(subject)),
                );
                product
                    .edit(
                        scope,
                        op.revision,
                        zephium_product::CanvasEdit::FinishSearch {
                            card,
                            opened: op.revision,
                            title,
                            results,
                        },
                    )
                    .await
                    .map_err(|_| Error::Unavailable)?;
                Ok::<_, Error>(SearchState::Finished(card))
            };
            let state = run.await.unwrap_or_else(SearchState::Failed);
            if let Some(owner) = finish.upgrade()
                && let Ok(mut jobs) = owner.jobs.lock()
                && jobs.active.remove(&id).is_some()
            {
                publish(state, None, None);
            }
        });
        jobs.active.insert(
            id,
            Job {
                ticket: ticket.clone(),
                stop: Some(stop),
                task,
            },
        );
        Ok(ticket)
    }
}
