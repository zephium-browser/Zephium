//! Profile-owned receivers. Changing the displayed workspace only filters the projection.
use super::*;
use crate::cards::schedules::{Playback, WorkflowAsk, WorkflowView};
use crate::contract::Refusal;
use indexmap::IndexMap;
use p::TaskState;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};

#[derive(Clone)]
pub enum RunAsk {
    Workflow(WorkflowAsk),
    Start(Request),
    Continue(Key),
    Inspect(Key),
    Steer(Key, String),
    /// They answer what it asked, or change something about a finished answer.
    Reply(Key, Reply),
    Pause(Key),
    Stop(Key),
    Allow(Key, ResourceId),
    Refuse(Key, ResourceId),
    Adjust(Key, u16, i64),
    /// The person changes something in the answer themselves.
    Hand(Key, Hand),
    /// Takes back what it did in the browser itself.
    TakeBack(Key),
    /// They change the way there, or start it.
    Road(Key, Travel),
    /// Something said aloud and answered at once.
    Keep(Said),
    /// Put an answer into the page's own field, for the person to send: the
    /// page's card, its address, the words.
    Answer(CardId, String, String),
    #[cfg(debug_assertions)]
    Script(replay::Scripted, Request, Option<Key>),
}
impl RunAsk {
    pub(crate) fn key(&self) -> Option<Key> {
        match self {
            Self::Workflow(_) | Self::Start(_) | Self::Keep(_) | Self::Answer(..) => None,
            #[cfg(debug_assertions)]
            Self::Script(_, _, key) => *key,
            Self::Continue(k)
            | Self::Inspect(k)
            | Self::Steer(k, _)
            | Self::Reply(k, _)
            | Self::Pause(k)
            | Self::Stop(k)
            | Self::Allow(k, _)
            | Self::Refuse(k, _)
            | Self::Adjust(k, ..)
            | Self::Hand(k, _)
            | Self::TakeBack(k)
            | Self::Road(k, _) => Some(*k),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Fate {
    #[default]
    Found,
    Reading,
    Read,
    Failed,
}

#[derive(Clone)]
pub struct DecisionView {
    pub card: Option<CardId>,
    pub id: ResourceId,
    pub effect: Effect,
    pub target: String,
    pub preview: String,
    /// What it costs, as the page itself says it.
    pub cost: Option<String>,
    /// What the agent wants it for, in its own words.
    pub why: String,
}
/// What a program from outside said, or the person to it.
#[derive(Clone, PartialEq)]
pub struct Line {
    /// So many of its steps came before.
    pub after: usize,
    pub yours: bool,
    pub words: String,
}

#[derive(Clone)]
pub struct RunView {
    pub key: Key,
    pub words: String,
    /// What they said to it since, in its order.
    pub said: Vec<String>,
    /// It was asked beside a page, and not of what lies on the canvas.
    pub beside: bool,
    /// It was asked in the chat, and is answered there and nowhere else.
    pub aside: bool,
    /// The program from outside that works here, by the name it gave.
    pub by: Option<String>,
    pub client: Option<ResourceId>,
    /// What was said between that program and the person, in its order.
    pub told: Vec<Line>,
    pub state: TaskState,
    pub live: bool,
    /// Live, with nothing asked of it: a program from outside between two
    /// steps.
    pub rests: bool,
    pub error: Option<Error>,
    pub plan: Vec<String>,
    pub activity: Vec<Activity>,
    pub pages: Vec<String>,
    pub findings: IndexMap<String, (CardId, String, String)>,
    /// What it asked them before it began. Until they say it nothing runs.
    pub asks: Option<w::Asks>,
    /// What it did in the browser itself, as the window said it.
    pub did: Vec<w::hands::Receipt>,
    read: HashSet<String>,
    pub results: HashMap<CardId, Vec<(String, Fate)>>,
    /// Pages being read that show themselves only to a browser, and are open
    /// in one where nobody looks.
    pub opening: Vec<String>,
    /// The step of the plan each search serves, counted from 0.
    pub serves: HashMap<CardId, usize>,
    pub reading: Option<CardId>,
    pub needs_page: Option<CardId>,
    waiting: Vec<CardId>,
    pub show: Option<CardId>,
    pub permission: Option<Arc<DecisionView>>,
    /// They said yes to something on the page in view, and it is not done yet.
    pub acts: bool,
    pub answer: Option<CardId>,
    pub document: Option<Arc<Document>>,
    pub status: String,
    pub streaming: Arc<str>,
    cached_bytes: usize,
}
#[derive(Clone, Default)]
pub struct RunsView {
    pub workflow: Option<Arc<WorkflowView>>,
    pub revision: u64,
    pub entries: IndexMap<ResourceId, Arc<RunView>>,
    /// Runs anywhere in this profile that wait for a page to be shown, with it.
    pub waiting: Vec<(Key, CardId)>,
    /// Keys only. Contents are available only in the owning workspace.
    pub active: Vec<Key>,
}
/// Whether another one, or none, stands there now.
fn replaced<T>(now: &Option<Arc<T>>, before: &Option<Arc<T>>) -> bool {
    now.as_ref().map(Arc::as_ptr) != before.as_ref().map(Arc::as_ptr)
}
impl RunsView {
    /// Whether an agent goes on by itself, waiting for nobody.
    pub fn at_work(&self) -> bool {
        self.active.iter().any(|key| {
            let asks = |r: &Arc<RunView>| r.permission.is_some();
            !self.waiting.iter().any(|(k, _)| k == key)
                && !self.entries.get(&key.run).is_some_and(asks)
        })
    }
    /// Whether a run came or went, or anything differs from `before` but the
    /// words still streaming in. The order of the runs says nothing.
    pub fn differs_besides_words(&self, before: &Self) -> bool {
        let Self {
            workflow,
            revision: _,
            entries,
            waiting,
            active,
        } = self;
        replaced(workflow, &before.workflow)
            || *waiting != before.waiting
            || *active != before.active
            || entries.len() != before.entries.len()
            || entries.iter().any(|(id, row)| {
                before
                    .entries
                    .get(id)
                    .is_none_or(|was| !Arc::ptr_eq(row, was) && row.differs_besides_words(was))
            })
    }
    pub(crate) fn scoped(&self, scope: Scope) -> Self {
        // Updating a run moves it to the back of the cache, never under
        // a different Stop button while the person is choosing.
        let mut active: Vec<_> = self
            .entries
            .values()
            .filter(|r| r.live && r.key.profile == scope.profile)
            .map(|r| r.key)
            .collect();
        active.sort_by_key(|k| k.run);
        Self {
            workflow: self.workflow.as_ref().filter(|v| v.scope == scope).cloned(),
            revision: self.revision,
            entries: self
                .entries
                .iter()
                .filter(|(_, r)| r.key.scope() == scope)
                .map(|(&id, r)| (id, r.clone()))
                .collect(),
            active,
            waiting: self
                .entries
                .values()
                .rev()
                .filter(|r| r.live && r.key.profile == scope.profile)
                .filter_map(|r| Some((r.key, r.needs_page?)))
                .take(20)
                .collect(),
        }
    }
}
struct Driver {
    control: Control,
    adjustments: Adjustments,
    approval: Option<ResourceId>,
    workflow: Option<(ResourceId, workflows::Pause)>,
}
/// Who works for the person now: what each was asked, and its ear.
#[derive(Default)]
pub(in crate::cards) struct AtWork(Mutex<Vec<(Key, String, w::Control)>>);

impl AtWork {
    pub fn begins(&self, key: Key, asked: &str, control: w::Control) {
        if let Ok(mut all) = self.0.lock() {
            all.retain(|(at, ..)| *at != key);
            all.push((key, asked.to_owned(), control));
        }
    }
    pub fn ended(&self, key: Key) {
        if let Ok(mut all) = self.0.lock() {
            all.retain(|(at, ..)| *at != key);
        }
    }
    /// The others in the workspace of this one, the first begun first.
    pub fn beside(&self, key: Key) -> Vec<(ResourceId, String)> {
        let all = self.0.lock();
        let all = all.iter().flat_map(|all| all.iter());
        let beside = |at: &Key| *at != key && at.scope() == key.scope();
        all.filter(|(at, _, control)| beside(at) && !control.stopping())
            .map(|(at, asked, _)| (at.run, asked.clone()))
            .collect()
    }
    pub fn tell(&self, key: Key, run: ResourceId, words: String) -> Result<()> {
        let all = self.0.lock().map_err(|_| Error::Unavailable)?;
        let other = all
            .iter()
            .find(|(at, ..)| at.run == run && at.scope() == key.scope() && *at != key);
        other.ok_or(Error::Stale)?.2.correct(words)
    }
}

#[derive(Default)]
pub(crate) struct Book {
    pub(in crate::cards) playback: Playback,
    services: OnceLock<(Runs, Arc<AtomicBool>)>,
    /// Reads what a made-up life saved, where nothing can go on with it.
    #[cfg(all(debug_assertions, feature = "life-check"))]
    pub(crate) reads: OnceLock<Product>,
    pub views: watch::Sender<Arc<RunsView>>,
    drivers: Mutex<HashMap<ResourceId, Driver>>,
    /// What an agent they talk to may look at and change for them.
    pub hands: OnceLock<Arc<super::hands::Hands>>,
    /// Going on from where they stopped. Each does so once at a time.
    starting: Mutex<HashSet<ResourceId>>,
}
type Admission<T> = std::result::Result<T, Refusal>;
fn refusal(error: Error) -> Refusal {
    match error {
        Error::Capacity => Refusal::Busy,
        Error::Invalid => Refusal::Invalid,
        Error::Missing | Error::Stale => Refusal::Stale,
        other => Refusal::Run(other),
    }
}
impl Book {
    pub(crate) fn install(&self, mut runs: Runs, ready: Arc<AtomicBool>) {
        runs.hands = self.hands.get().cloned();
        let _ = self.services.set((runs, ready));
    }
    pub(super) fn template(&self) -> Result<Runs> {
        let (runs, ready) = self.services.get().ok_or(Error::Unavailable)?;
        if ready.load(Ordering::Acquire) {
            Ok(runs.clone())
        } else {
            Err(Error::Unavailable)
        }
    }
    /// Shows work that is driven from outside, like a run of our own.
    pub(super) fn attend(
        self: &Arc<Self>,
        runs: Runs,
        session: Session,
        client: ResourceId,
        by: String,
        words: String,
    ) -> Result<()> {
        let mut row = RunView::new(session.key, words);
        row.by = Some(by);
        row.client = Some(client);
        row.live = true;
        let driver = Driver {
            control: session.control.clone(),
            adjustments: session.adjustments(),
            approval: None,
            workflow: None,
        };
        let run = session.key.run;
        self.drivers
            .lock()
            .map_err(|_| Error::Unavailable)?
            .insert(run, driver);
        let (book, jobs) = (self.clone(), runs.jobs.clone());
        let shown = row.clone();
        let driving = jobs.spawn(async move { book.drive(runs, session, row).await });
        if driving.is_err() {
            if let Ok(mut drivers) = self.drivers.lock() {
                drivers.remove(&run);
            }
            return Err(Error::Capacity);
        }
        // The first event may already have been folded.
        self.insert(shown, true);
        Ok(())
    }
    #[cfg(debug_assertions)]
    pub(crate) fn made_up(
        self: &Arc<Self>,
        scope: Scope,
    ) -> Option<(Key, impl FnMut(Update) + use<>)> {
        let key = Key {
            profile: scope.profile,
            space: scope.space,
            workspace: scope.workspace?,
            run: ResourceId::generate(),
        };
        let mut row = RunView::new(key, String::new());
        row.live = true;
        self.publish(row.clone());
        let book = self.clone();
        Some((key, move |update| {
            row.fold(update);
            book.publish(row.clone());
        }))
    }
    fn publish(&self, row: RunView) {
        self.insert(row, false)
    }
    fn insert(&self, mut row: RunView, only_new: bool) {
        if !row.live {
            row.cached_bytes = row.payload_bytes();
        }
        self.views.send_if_modified(|old| {
            if only_new && old.entries.contains_key(&row.key.run) {
                return false;
            }
            let next = Arc::make_mut(old);
            next.revision = next.revision.wrapping_add(1);
            next.entries.shift_remove(&row.key.run);
            next.entries.insert(row.key.run, Arc::new(row));
            // Completed documents can always be read back from their checkpoint.
            let mut bytes = next.entries.values().map(|r| r.cached_bytes).sum::<usize>();
            while next.entries.len() > 16 || bytes > 16 << 20 {
                // A just-opened document must remain visible even if it alone
                // fills the cache. Evict it on the next publication.
                let Some(i) = next
                    .entries
                    .values()
                    .take(next.entries.len() - 1)
                    .position(|v| !v.live)
                else {
                    break;
                };
                bytes -= next.entries[i].cached_bytes;
                next.entries.shift_remove_index(i);
            }
            true
        });
    }
    /// A run that asked them something and rests until they answer.
    fn waits_for(&self, key: Key) -> Option<Arc<RunView>> {
        let views = self.views.borrow();
        let row = views.entries.get(&key.run)?;
        row.waits_for().map(|_| row.clone())
    }
    pub(crate) async fn apply(
        self: Arc<Self>,
        scope: Scope,
        base: Option<p::Revision>,
        ask: RunAsk,
    ) -> Admission<Option<Key>> {
        self.apply_for(scope, base, ask, None).await
    }
    pub(in crate::cards) async fn apply_for(
        self: Arc<Self>,
        scope: Scope,
        base: Option<p::Revision>,
        ask: RunAsk,
        token: Option<ResourceId>,
    ) -> Admission<Option<Key>> {
        use RunAsk::*;
        #[cfg(all(debug_assertions, feature = "life-check"))]
        if let (Inspect(k), Some(product)) = (&ask, self.reads.get()) {
            let row = crate::life::read_back(product, *k).await;
            self.insert(row.map_err(refusal)?, true);
            return Ok(Some(*k));
        }
        let (template, ready) = self.services.get().ok_or(Refusal::Busy)?;
        if scope.profile != template.partition.profile()
            || ask.key().is_some_and(|k| k.scope() != scope)
        {
            return Err(Refusal::Scope);
        }
        let mut runs = template.clone();
        runs.scope = scope;
        if let Some(token) = token {
            runs.product = runs.product.assigned(token);
        }
        scope.workspace.ok_or(Refusal::Scope)?;
        let asked = ask.key().and_then(|k| self.waits_for(k));
        let ask = match (ask, asked) {
            // Whatever they say to a question is their answer to it.
            (Steer(k, words), Some(row)) => {
                let to = row.waits_for().cloned();
                Reply(k, super::Reply { words, to })
            }
            (Stop(k) | Pause(k), Some(row)) => {
                runs.drop_question(k).await.map_err(refusal)?;
                let mut row = Arc::unwrap_or_clone(row);
                (row.asks, row.state) = (None, TaskState::Cancelled);
                self.publish(row);
                return Ok(Some(k));
            }
            (ask, _) => ask,
        };
        match ask {
            Workflow(WorkflowAsk::Start(flow)) => {
                if !ready.load(Ordering::Acquire) {
                    return Err(Refusal::Busy);
                }
                let host = workflows::Workflows::new(
                    runs.partition,
                    runs.product.clone(),
                    runs.jobs.clone(),
                    runs.engine.clone(),
                    scope,
                    None,
                )
                .map_err(|_| Refusal::Busy)?;
                return self
                    .play(host, Arc::unwrap_or_clone(flow), false)
                    .map(|()| None);
            }
            Workflow(other) => return self.playback.answer(scope, other).map(|()| None),
            Answer(card, url, words) => {
                let written = runs.answer_on(card, &url, &words).await;
                return written.map(|()| None).map_err(refusal);
            }
            Keep(said) => {
                if said.scope.profile != scope.profile {
                    return Err(Refusal::Scope);
                }
                runs.scope = said.scope;
                let key = runs.at_rest().keep(said).await.map_err(refusal)?;
                let row = RunView::saved(&runs, key).await.map_err(refusal)?;
                self.publish(row);
                return Ok(Some(key));
            }
            Start(_) | Continue(_) | Reply(..) => {}
            #[cfg(debug_assertions)]
            Script(..) => {}
            Inspect(k) => {
                if !self.views.borrow().entries.contains_key(&k.run) {
                    let row = RunView::saved(&runs, k).await.map_err(refusal)?;
                    self.insert(row, true);
                }
                return Ok(Some(k));
            }
            Adjust(k, id, n) => {
                let live = self
                    .drivers
                    .lock()
                    .map_err(|_| Refusal::Busy)?
                    .get(&k.run)
                    .map(|d| d.adjustments.clone());
                if let Some(handle) = live {
                    handle.adjust(id, n).await.map_err(refusal)?;
                } else {
                    runs.adjust(k, id, n).await.map_err(refusal)?;
                }
                self.refresh(&runs, k).await?;
                return Ok(Some(k));
            }
            Road(k, change) => {
                runs.on_road(k, change).await.map_err(refusal)?;
                self.refresh(&runs, k).await?;
                return Ok(Some(k));
            }
            TakeBack(k) => {
                let hands = self.hands.get().cloned().ok_or(Refusal::Scope)?;
                let back = hands.take_back(k, Some(k.run)).await;
                return back.map(|()| Some(k)).map_err(Refusal::Said);
            }
            Hand(k, hand) => {
                runs.by_hand(k, &hand).await.map_err(refusal)?;
                self.refresh(&runs, k).await?;
                return Ok(Some(k));
            }
            command => {
                let k = command.key().ok_or(Refusal::Invalid)?;
                let mut drivers = self.drivers.lock().map_err(|_| Refusal::Busy)?;
                let d = drivers.get_mut(&k.run).ok_or(Refusal::Stale)?;
                let result = match command {
                    Steer(_, text) => d.control.correct(text),
                    Pause(_) | Stop(_) => {
                        let result = if matches!(command, Pause(_)) {
                            d.control.pause()
                        } else {
                            d.control.stop()
                        };
                        if result.is_ok() {
                            d.approval = None;
                            d.workflow = None;
                        }
                        result
                    }
                    Allow(_, id) | Refuse(_, id) => {
                        let allow = matches!(command, Allow(..));
                        if let Some((token, _)) = &d.workflow {
                            if id != *token {
                                return Err(Refusal::Stale);
                            }
                            let (_, pause) = d.workflow.take().ok_or(Refusal::Stale)?;
                            let decision = if !allow {
                                workflows::Decision::Cancel
                            } else if matches!(pause.step, p::Step::Action { .. }) {
                                workflows::Decision::AllowOnce
                            } else {
                                workflows::Decision::HandledByPerson
                            };
                            return pause
                                .reply
                                .send(decision)
                                .map(|()| Some(k))
                                .map_err(|_| Refusal::Stale);
                        }
                        if d.approval != Some(id) {
                            return Err(Refusal::Stale);
                        }
                        d.control.decide(id, allow).map(|()| {
                            d.approval = None;
                        })
                    }
                    _ => return Err(Refusal::Invalid),
                };
                return result.map(|()| Some(k)).map_err(refusal);
            }
        }
        struct Starting<'a>(&'a Book, ResourceId);
        impl Drop for Starting<'_> {
            fn drop(&mut self) {
                if let Ok(mut busy) = self.0.starting.lock() {
                    busy.remove(&self.1);
                }
            }
        }
        let _starting = match ask.key().map(|key| key.run) {
            Some(run) => {
                let mut starting = self.starting.lock().map_err(|_| Refusal::Busy)?;
                if !starting.insert(run) {
                    return Err(Refusal::Busy);
                }
                Some(Starting(&self, run))
            }
            None => None,
        };
        if !ready.load(Ordering::Acquire)
            || self
                .views
                .borrow()
                .entries
                .values()
                .any(|r| r.live && Some(r.key) == ask.key())
        {
            return Err(Refusal::Busy);
        }

        let key = ask.key();
        let mut previous = match key {
            Some(k) => Some(RunView::saved(&runs, k).await.map_err(refusal)?),
            None => None,
        };
        if let Some(old) = &previous {
            if let Some(error) = old.error {
                return Err(refusal(error));
            }
            let open = match &ask {
                Reply(_, reply) => {
                    let asks = old.waits_for();
                    reply.to.as_ref() == asks && (asks.is_some() || old.state == TaskState::Done)
                }
                _ => !old.state.closed() && old.waits_for().is_none(),
            };
            if !open {
                return Err(Refusal::Stale);
            }
        }
        let observer = runs.clone();
        let book = self.clone();
        let jobs = runs.jobs.clone();
        let (send, recv) = oneshot::channel();
        jobs.spawn(async move {
            if let Ok((session, row)) = recv.await {
                book.drive(observer, session, row).await
            }
        })
        .map_err(|_| Refusal::Busy)?;
        let (beside, aside) = match &ask {
            Start(request) => (request.beside, request.aside),
            #[cfg(debug_assertions)]
            Script(_, request, _) => (request.beside, request.aside),
            _ => (false, false),
        };
        let (words, session) = match ask {
            Start(request) => (
                request.words.clone(),
                runs.start_request(request, base.ok_or(Refusal::Scope)?)
                    .await,
            ),
            Continue(k) => (String::new(), runs.continue_run(k, None).await),
            Reply(k, reply) => (String::new(), runs.continue_run(k, Some(reply)).await),
            #[cfg(debug_assertions)]
            Script(script, request, resume) => (
                request.words.clone(),
                script.start(runs.clone(), request, resume).await,
            ),
            _ => return Err(Refusal::Invalid),
        };
        let session = session.map_err(|e| match e {
            StartError::SignIn => Refusal::SignIn,
            StartError::NotSetUp => Refusal::NotSetUp,
            StartError::Off => Refusal::Off,
            StartError::Run(e) => refusal(e),
        })?;
        let mut row = previous
            .take()
            .unwrap_or_else(|| RunView::new(session.key, words));
        row.beside |= beside;
        row.aside |= aside;
        row.state = TaskState::Running;
        row.live = true;
        let driver = Driver {
            control: session.control.clone(),
            adjustments: session.adjustments(),
            approval: None,
            workflow: None,
        };
        self.drivers
            .lock()
            .map_err(|_| Refusal::Busy)?
            .insert(row.key.run, driver);
        let at_work = &runs.jobs.at_work;
        at_work.begins(row.key, &row.words, session.control.clone());
        self.publish(row.clone());
        let key = session.key;
        send.send((session, row)).map_err(|_| Refusal::Busy)?;
        Ok(Some(key))
    }
    /// What this run did for them was taken back.
    /// The last so many things a run did were taken back.
    pub(super) async fn undone(&self, key: Key, many: usize) {
        if let Some((runs, _)) = self.services.get() {
            // One that is at work writes that down itself.
            let _ = runs.undone(key, many).await;
        }
        self.views.send_modify(|old| {
            let v = Arc::make_mut(old);
            if let Some(row) = v.entries.get_mut(&key.run) {
                w::hands::undone(&mut Arc::make_mut(row).did, many);
                v.revision += 1;
            }
        });
    }
    async fn refresh(&self, runs: &Runs, key: Key) -> Admission<()> {
        let id = self
            .views
            .borrow()
            .entries
            .get(&key.run)
            .and_then(|r| r.answer);
        // Nobody follows it here, as work from outside that was over long ago.
        let Some(id) = id else { return Ok(()) };
        let doc = Arc::new(runs.document(id).await.map_err(refusal)?);
        self.views.send_modify(|old| {
            let v = Arc::make_mut(old);
            if let Some(row) = v.entries.get_mut(&key.run) {
                Arc::make_mut(row).document = Some(doc);
                v.revision += 1;
            }
        });
        Ok(())
    }
    async fn drive(&self, runs: Runs, mut session: Session, mut row: RunView) {
        loop {
            let update = session
                .events
                .recv()
                .await
                .unwrap_or(Update::End(Err(Error::Unavailable)));
            let progress = match &update {
                Update::End(Err(error)) => {
                    use zephium_core::work::model::WorkModelError as Model;
                    let why = match error {
                        Error::Model(Model::Network) => "The connection was lost",
                        Error::Model(Model::Unauthorized | Model::MissingKey) => {
                            "Sign in to continue"
                        }
                        Error::Model(Model::RateLimited { .. } | Model::Overloaded) => {
                            "The service is busy. Try again later."
                        }
                        Error::Model(Model::OverBudget) => "The spending limit was reached",
                        Error::Capacity => "There was no room to finish this run",
                        Error::Stale => "The workspace changed during the run",
                        Error::Missing => "A required item is no longer available",
                        _ => "The agent stopped before it could finish",
                    };
                    Some((p::WorkState::Failed, why.into()))
                }
                Update::Agent(Event::Permission(q)) => Some((
                    p::WorkState::NeedsYou,
                    format!("{}?", q.preview.chars().take(100).collect::<String>()),
                )),
                Update::Agent(Event::Step(step)) if !matches!(step, Activity::Model(_)) => {
                    Some((p::WorkState::Working, step.words().to_string()))
                }
                _ => None,
            };
            // A program from outside says itself how far it is.
            if let Some((state, line)) = progress.filter(|_| row.by.is_none())
                && !line.contains("://")
                && !zephium_agents::contains_recognized_secret(&line)
            {
                let _ = runs
                    .product
                    .report(row.key.scope(), p::Drive::Report(row.key.run, state, line))
                    .await;
            }
            let refresh = matches!(
                update,
                Update::Agent(Event::Part(..) | Event::Made) | Update::End(_)
            );
            match update {
                Update::Workflow(workflows::Progress::Waiting(q)) => {
                    let (target, preview) = match &q.step {
                        p::Step::Action { at, .. } => {
                            (at.url.clone(), format!("Press “{}”", at.quote))
                        }
                        p::Step::Ask { url, name } => (url.clone(), name.clone()),
                        p::Step::Instruction(name) => (String::new(), name.clone()),
                        _ => continue,
                    };
                    let token = ResourceId::generate();
                    if let Ok(mut drivers) = self.drivers.lock()
                        && let Some(d) = drivers.get_mut(&row.key.run)
                    {
                        if d.control.stopping() {
                            continue;
                        }
                        d.workflow = Some((token, q));
                        row.permission = Some(Arc::new(DecisionView {
                            id: token,
                            card: None,
                            effect: Effect::Irreversible,
                            target,
                            preview,
                            cost: None,
                            why: String::new(),
                        }));
                        row.state = TaskState::NeedsYou;
                    }
                }
                other => {
                    if let Update::Agent(Event::Step(Activity::Read(card, _))) = &other
                        && let Ok(View::Card(Some(item))) =
                            runs.product.read(row.key.scope(), Query::Card(*card)).await
                        && let p::CardKind::Page(page) = item.kind
                        && let Ok(View::Page { url, .. }) =
                            runs.product.read(row.key.scope(), Query::Page(page)).await
                    {
                        row.page(url);
                    }
                    if let Update::Agent(Event::Finding(card, _, _, words)) = &other {
                        runs.point_out(row.key.scope(), *card, words);
                    }
                    if let Update::Agent(Event::Permission(q)) = &other
                        && let Ok(mut drivers) = self.drivers.lock()
                        && let Some(d) = drivers.get_mut(&row.key.run)
                    {
                        if d.control.stopping() {
                            continue;
                        }
                        d.approval = Some(q.id);
                    }
                    row.fold(other)
                }
            }
            if refresh && let Some(id) = row.answer {
                match runs.document(id).await {
                    Ok(d) if d.answer.is_empty() => row.document = None,
                    Ok(d) => row.document = Some(Arc::new(d)),
                    // What stands there stays, whatever became of it since.
                    Err(e) if !row.live && row.document.is_none() => row.error = Some(e),
                    _ => {}
                }
            }
            if !row.live {
                if let Ok(mut d) = self.drivers.lock() {
                    d.remove(&row.key.run);
                }
                runs.jobs.at_work.ended(row.key);
                self.publish(row);
                return;
            }
            self.publish(row.clone());
        }
    }
}
impl RunView {
    /// What it cost so far by itself, in millionths of a dollar.
    pub fn spent(&self) -> u64 {
        let cost = |step: &Activity| match step {
            Activity::Model(usage) => u64::from(usage.cost_micro_usd),
            _ => 0,
        };
        self.activity.iter().map(cost).sum()
    }
    /// What it waits for them to say.
    pub fn waits_for(&self) -> Option<&w::Asks> {
        self.asks.as_ref().filter(|asks| !self.live && asks.waits())
    }
    /// Whether anything differs from `before` but the words still streaming
    /// in. Taken apart whole, so that a new field has to be placed here.
    pub fn differs_besides_words(&self, before: &Self) -> bool {
        let Self {
            key,
            words,
            said,
            beside,
            aside,
            by,
            client,
            told,
            state,
            live,
            rests,
            error,
            plan,
            activity,
            pages,
            findings,
            asks,
            did,
            read,
            results,
            opening,
            serves,
            reading,
            needs_page,
            waiting,
            show,
            permission,
            acts,
            answer,
            document,
            status,
            streaming: _,
            // Counted from the rest.
            cached_bytes: _,
        } = self;
        replaced(document, &before.document)
            || replaced(permission, &before.permission)
            || *key != before.key
            || *state != before.state
            || *live != before.live
            || *status != before.status
            || *rests != before.rests
            || *error != before.error
            || *words != before.words
            || *said != before.said
            || *beside != before.beside
            || *aside != before.aside
            || *by != before.by
            || *client != before.client
            || *told != before.told
            || *reading != before.reading
            || *needs_page != before.needs_page
            || *waiting != before.waiting
            || *show != before.show
            || *acts != before.acts
            || *answer != before.answer
            || *asks != before.asks
            || *did != before.did
            || *plan != before.plan
            || *activity != before.activity
            || *pages != before.pages
            || !findings.iter().eq(&before.findings)
            || *read != before.read
            || *results != before.results
            || *opening != before.opening
            || *serves != before.serves
    }
    // Charge checkpoint payload once, outside the watch lock. Count bytes
    // directly so measuring a large answer never allocates a second copy.
    fn payload_bytes(&self) -> usize {
        struct Count(usize);
        impl std::io::Write for Count {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.0 += data.len();
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut bytes = size_of::<Self>()
            + self.words.capacity()
            + self.status.capacity()
            + self.streaming.len()
            + self.permission.as_ref().map_or(0, |q| {
                size_of::<DecisionView>()
                    + q.target.capacity()
                    + q.preview.capacity()
                    + q.why.capacity()
            })
            + self
                .findings
                .iter()
                .map(|(u, (_, t, l))| {
                    u.capacity()
                        + t.capacity()
                        + l.capacity()
                        + size_of::<(CardId, String, String, String)>()
                })
                .sum::<usize>()
            + size_of_val(self.activity.as_slice())
            + self
                .pages
                .iter()
                .chain(&self.plan)
                .chain(&self.said)
                .chain(&self.read)
                .map(|s| size_of_val(s) + s.capacity())
                .sum::<usize>()
            + self
                .results
                .values()
                .flatten()
                .map(|v| size_of_val(v) + v.0.capacity())
                .sum::<usize>();
        if let Some(doc) = &self.document {
            let mut count = Count(0);
            if serde_json::to_writer(&mut count, &(&doc.answer, &doc.sources, doc.request()))
                .is_err()
            {
                return 16 << 20;
            }
            bytes += count.0;
            for out in doc.outputs.values() {
                bytes += size_of_val(out)
                    + match out {
                        Output::Static | Output::Control(..) => 0,
                        Output::Lead { values, .. } | Output::Chart(values) => {
                            size_of_val(values.as_slice())
                        }
                        Output::PreciseChart(values) => size_of_val(values.as_slice()),
                        Output::Time {
                            origin,
                            destination,
                            ..
                        } => {
                            origin.local.capacity()
                                + destination.local.capacity()
                                + origin.offset.capacity()
                                + destination.offset.capacity()
                        }
                        Output::Conversion(n) => n.capacity(),
                        Output::Figures(values) => size_of_val(values.as_slice()),
                        Output::Table(rows, _) => rows
                            .iter()
                            .flatten()
                            .map(|s| size_of_val(s) + s.capacity())
                            .sum(),
                        Output::Comparison { rows, .. } => rows
                            .iter()
                            .map(|r| {
                                size_of_val(r)
                                    + r.name.text.capacity()
                                    + r.values
                                        .iter()
                                        .map(|f| size_of_val(f) + f.text.capacity())
                                        .sum::<usize>()
                            })
                            .sum(),
                    }
            }
        }
        bytes
    }
    pub fn pages_read(&self) -> usize {
        self.read.len()
    }
    pub fn new(key: Key, words: String) -> Self {
        Self {
            key,
            words,
            said: vec![],
            beside: false,
            aside: false,
            by: None,
            client: None,
            told: vec![],
            state: TaskState::Running,
            live: false,
            rests: false,
            error: None,
            plan: vec![],
            activity: vec![],
            pages: vec![],
            findings: IndexMap::new(),
            asks: None,
            did: vec![],
            read: HashSet::new(),
            results: HashMap::new(),
            serves: HashMap::new(),
            reading: None,
            needs_page: None,
            opening: vec![],
            waiting: vec![],
            show: None,
            permission: None,
            acts: false,
            answer: None,
            document: None,
            status: "Started work".into(),
            streaming: "".into(),
            cached_bytes: 0,
        }
    }
    async fn saved(runs: &Runs, key: Key) -> Result<Self> {
        runs.check(key)?;
        let held = runs.hands.as_ref().is_some_and(|h| h.holds(key.run));
        Self::read_back(&runs.product, &runs.at_rest(), held, key).await
    }
    pub(crate) async fn read_back<H: w::Host + w::Checkpoints + 'static>(
        product: &Product,
        rest: &w::RunService<H>,
        held: bool,
        key: Key,
    ) -> Result<Self> {
        let View::Task(task) = product.read(key.scope(), Query::Task(key.run)).await? else {
            return Err(Error::Missing);
        };
        if matches!(task.context.owner, p::Owner::OutsideAgent(_)) {
            // A completed answer has a checkpoint. Other visits keep a summary.
            let mut row = Self::new(key, task.title);
            row.by = row.words.split_once(": ").map(|(by, _)| by.to_owned());
            row.state = task.state;
            if let Ok(history) = rest.history(key).await {
                row.answer = history.iter().find_map(|step| match step {
                    Activity::Answer(id) => Some(*id),
                    _ => None,
                });
                if let Some(id) = row.answer {
                    row.document = Some(Arc::new(rest.document(key.scope(), id).await?));
                }
                row.activity = history;
            }
            row.status = match product.read(key.scope(), Query::RunResult(key.run)).await {
                Ok(View::RunResult(board)) => board.summary,
                _ => row.guest_summary(),
            };
            return Ok(row);
        }
        let (plan, history) = rest.progress(key).await?;
        let mut row = Self::new(key, task.title);
        row.plan = plan;
        row.serves = rest.serves(key).await?.into_iter().collect();
        row.state = if task.state.closed() {
            task.state
        } else {
            TaskState::Waiting
        };
        row.answer = history.iter().rev().find_map(|a| match a {
            Activity::Answer(id) => Some(*id),
            _ => None,
        });
        if let Some(id) = row.answer {
            let doc = rest.document(key.scope(), id).await?;
            row.document = Some(Arc::new(doc));
        }
        let talk = rest.talk(key).await?;
        (row.words, row.said, row.did) = (talk.words, talk.said, talk.did);
        // What is not held any more, as after a restart, stays as it is.
        row.did.iter_mut().for_each(|receipt| receipt.back &= held);
        (row.beside, row.aside) = (talk.beside, talk.aside);
        row.asks = (talk.asks).filter(|asks| !(asks.waits() && task.state.closed()));
        if row.waits_for().is_some() {
            row.state = TaskState::NeedsYou;
        }
        row.error = (talk.broke)
            .filter(|_| !row.live && task.state == TaskState::Waiting)
            .map(w::Broke::error);
        for a in history {
            if let Activity::Read(_, n) = a {
                let Some(source) = row
                    .document
                    .as_ref()
                    .and_then(|d| d.sources.get(usize::from(n).wrapping_sub(1)))
                else {
                    continue;
                };
                if let Some((url, _)) = &source.page {
                    if matches!(source.kind, p::CardKind::Image(_)) || row.read.contains(url) {
                        continue;
                    }
                    let search =
                        matches!(source.kind, p::CardKind::Search(_)).then_some(source.card);
                    let url = url.clone();
                    row.page(url.clone());
                    if let Some(id) = search {
                        row.results.entry(id).or_default().push((url, Fate::Read));
                        continue;
                    }
                } else if matches!(source.kind, p::CardKind::Search(_)) {
                    continue;
                }
            }
            row.activity.push(a);
        }
        if rest.uncertain(key).await? {
            row.error = Some(Error::Unknown)
        }
        Ok(row)
    }
    fn page(&mut self, url: String) {
        if self.read.insert(url.clone()) {
            self.pages.insert(0, url);
            self.pages.truncate(8);
        }
    }
    fn guest_summary(&self) -> String {
        let pages = self
            .activity
            .iter()
            .filter(|a| matches!(a, Activity::Read(..)))
            .count();
        let notes = self
            .activity
            .iter()
            .filter(|a| matches!(a, Activity::Note(_)))
            .count();
        p::connected::work_summary(pages, notes, self.answer.is_some(), self.live)
    }
    /// Something on the page in view waits for a yes, or for being done.
    fn holds(&self) -> bool {
        self.permission.is_some() || self.acts
    }
    fn line(&mut self, words: String, yours: bool) {
        let last = self.told.last();
        let again = last.is_some_and(|l| l.yours == yours && l.words == words);
        if !again && self.told.len() < 64 {
            self.told.push(Line {
                after: self.activity.len(),
                yours,
                words,
            });
        }
    }
    fn fold(&mut self, update: Update) {
        self.rests = match &update {
            Update::Resting(still) => *still,
            // The last a program from outside is told of each of these.
            Update::Agent(Event::Step(
                Activity::Note(_) | Activity::Answer(_) | Activity::Arranged(_),
            )) => self.by.is_some(),
            _ => false,
        };
        match update {
            Update::Responding => self.status = "Working".into(),
            Update::Resting(_) => {
                if self.permission.is_none() && self.reading.is_none() {
                    self.status = self.guest_summary();
                }
            }
            // The page in question stays in view until what they decide is
            // done: a yes counts only for the page they saw.
            Update::Show(_) if self.holds() => {}
            Update::Show(id) => self.show = Some(id),
            Update::NeedsPage(card, needs) => {
                self.waiting.retain(|c| *c != card);
                if needs {
                    self.waiting.push(card);
                }
                self.needs_page = self.waiting.first().copied();
                self.state = if self.needs_page.is_some() || self.permission.is_some() {
                    TaskState::NeedsYou
                } else {
                    TaskState::Running
                };
            }
            Update::Found(id, n) => {
                if self.reading == Some(id) {
                    self.status = format!("Found {n} results")
                }
            }
            Update::Agent(Event::Finding(card, url, title, words)) => {
                // The same words again are the same page, now where it is seen.
                (self.findings).retain(|_, (_, _, said)| said.is_empty() || *said != words);
                self.findings.insert(url, (card, title, words));
            }
            Update::Agent(Event::Heard(words)) if self.by.is_some() => self.line(words, true),
            Update::Agent(Event::Heard(words)) => self.said.push(words),
            Update::Agent(Event::Did(receipt)) => self.did.push(receipt),
            Update::Agent(Event::Asks(asks)) => self.asks = Some(asks),
            Update::Agent(Event::Placed) => self.aside = false,
            Update::Agent(Event::Text(line)) if self.by.is_some() => self.line(line, false),
            Update::Agent(Event::Text(text)) => {
                if !text.is_empty() {
                    self.status = "Writing the answer".into();
                }
                self.streaming = text.into();
            }
            Update::Agent(Event::Plan(plan)) => {
                self.plan = plan;
            }
            Update::Agent(Event::Serves(search, step)) => {
                self.serves.insert(search, step);
            }
            Update::Agent(Event::Permission(q)) => {
                self.show = Some(q.card);
                self.acts = false;
                self.permission = Some(Arc::new(DecisionView {
                    id: q.id,
                    card: Some(q.card),
                    target: q.target,
                    preview: q.preview,
                    cost: q.cost,
                    why: q.why,
                    effect: q.effect,
                }));
                self.state = TaskState::NeedsYou;
            }
            Update::Agent(Event::Card(id, p::CardKind::Answer(_))) => self.answer = Some(id),
            Update::Agent(Event::Step(step)) => {
                use Activity::*;
                if let Read(card, _) = step
                    && self
                        .activity
                        .iter()
                        .any(|a| matches!(a,Read(id,_) if *id==card))
                {
                    return;
                }
                // What a program from outside leaves is what it came for.
                if let Note(card) = step
                    && self.by.is_some()
                    && !self.holds()
                {
                    self.show = Some(card);
                }
                self.activity.push(step);
                if !matches!(step, Model(_)) {
                    self.status = step.words().into()
                }
                match step {
                    Opened(c) | Search(c) | Visited(c) => self.reading = Some(c),
                    Read(..) | Declining => self.reading = None,
                    Used(..) | Refused | Uncertain => {
                        self.reading = None;
                        self.acts = false;
                    }
                    Approved | Declined | Corrected | Paused | Stopped => {
                        let asked = self.permission.take();
                        self.acts = step == Approved
                            && asked
                                .is_some_and(|q| !matches!(q.effect, Effect::Enter | Effect::Here));
                        self.state = TaskState::Running;
                    }
                    _ => {}
                }
            }
            Update::Agent(Event::Result(id, url, fetch)) => {
                self.opening.retain(|open| *open != url);
                if matches!(fetch, Fetch::Opening) {
                    self.opening.push(url.clone());
                }
                let fate = match fetch {
                    Fetch::Reading | Fetch::Opening => Fate::Reading,
                    Fetch::Read(_) => Fate::Read,
                    Fetch::Failed => Fate::Failed,
                };
                if fate == Fate::Read {
                    self.page(url.clone())
                }
                let list = self.results.entry(id).or_default();
                if let Some(hit) = list.iter_mut().find(|r| r.0 == url) {
                    hit.1 = fate
                } else if list.len() < 64 {
                    list.push((url, fate))
                }
                let reading = list.iter().filter(|r| r.1 == Fate::Reading).count();
                if reading > 0 {
                    let read = list.iter().filter(|r| r.1 == Fate::Read).count();
                    self.status = format!("Reading {reading} pages, {read} read");
                }
            }
            Update::Workflow(_) => {
                self.permission = None;
                self.state = TaskState::Running
            }
            Update::Agent(_) => {}
            Update::End(result) => {
                self.streaming = "".into();
                self.live = false;
                self.permission = None;
                self.acts = false;
                self.needs_page = None;
                self.waiting.clear();
                self.reading = None;
                self.opening.clear();
                self.show = None;
                self.error = result.err();
                self.state = result.unwrap_or(TaskState::Waiting);
                if self.by.is_some() && self.state == TaskState::Done {
                    self.status = self.guest_summary();
                }
            }
        }
    }
}

// An interrupted process owns no live driver. Keep the checkpoint intact,
// including the in-flight action fence checked again by RunService::resume.
pub(in crate::cards) async fn recover(
    service: &Product,
    profile: zephium_core::ids::ProfileId,
) -> std::result::Result<(), p::Error> {
    let mut scope = Scope {
        profile,
        space: p::SpaceId::generate(),
        workspace: None,
    };
    for space in service.snapshot(scope).await?.spaces {
        scope.space = space.id;
        let snapshot = service.snapshot(scope).await?;
        let mut revision = snapshot.revision;
        let mut after = None;
        while let View::Tasks(tasks) = service.read(scope, Query::Tasks { after }).await? {
            let Some(last) = tasks.last() else { break };
            after = Some(last.id);
            for task in tasks {
                let workspace = task.context.workspace;
                let asked = async || {
                    let workspace = workspace?;
                    let key = Key {
                        profile,
                        space: space.id,
                        workspace,
                        run: task.id,
                    };
                    let kept = w::Checkpoints::load(service, key).await.ok()?;
                    w::asked(&kept)
                };
                let state = match task.context.owner {
                    // What it asked them it still wants to know.
                    p::Owner::Agent
                        if task.state == TaskState::NeedsYou && asked().await.is_some() =>
                    {
                        continue
                    }
                    p::Owner::Agent => TaskState::Waiting,
                    // Its program is gone. It begins anew when it comes back.
                    p::Owner::OutsideAgent(_) => TaskState::Cancelled,
                    p::Owner::Person | p::Owner::Workflow(_) => continue,
                };
                if task.run
                    && matches!(task.state, TaskState::Running | TaskState::NeedsYou)
                    && let Some(ws) = task.context.workspace
                    && snapshot.active.iter().any(|w| w.id == ws)
                {
                    revision = service
                        .submit(
                            Scope {
                                workspace: Some(ws),
                                ..scope
                            },
                            revision,
                            p::Intent::SetRun {
                                run: task.id,
                                state,
                                result: None,
                            },
                        )
                        .await?
                        .revision;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod asked;
#[cfg(test)]
mod tests;
