//! Window authority is resolved before any work leaves the foreground thread.
use crate::door::Product;
use std::sync::{Arc, Mutex};
use tokio::{
    sync::{mpsc, oneshot, watch, OwnedSemaphorePermit, Semaphore},
    task::JoinHandle,
};
use zephium_core::ids::ItemId;
use zephium_core::ports::engine::Partition;
use zephium_engine::WebviewEngine;
use zephium_product::{Query, ResourceId, Scope, Step, TaskState, View, Workflow, WorkflowDetail};
use zephium_workflows::{Browser, Draft, Recording};
pub use zephium_workflows::{
    Clock, Decision, Error, Follow, Outcome, Pause, PickChange, Picker, Preview, Reason, Value,
};

type Result<T> = std::result::Result<T, Error>;

pub enum Progress {
    Step {
        run: ResourceId,
        index: usize,
        step: Step,
    },
    Waiting(Pause),
    Finished(Outcome),
    Stopped(Outcome),
    Failed {
        why: Error,
        outcome: Option<Outcome>,
    },
}

pub struct Run {
    cancel: watch::Sender<bool>,
    pub events: mpsc::Receiver<Progress>,
}
impl Run {
    pub fn cancellation(&self) -> watch::Sender<bool> {
        self.cancel.clone()
    }
    pub fn stop(&self) {
        self.cancel.send_replace(true);
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        self.stop()
    }
}

pub(super) struct Jobs {
    pub(super) actions: std::sync::OnceLock<Arc<crate::door::Native>>,
    pub(super) settings: crate::owner::Feed<crate::settings::Settings>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
    pub(super) unsaved: std::sync::atomic::AtomicBool,
    /// How the sites met the runs of this profile.
    pub(super) sites: super::runs::Sites,
    /// Who works for the person now, and how they are told something.
    pub(super) at_work: super::runs::AtWork,
    playback: Arc<tokio::sync::Mutex<()>>,
    pub(super) stopping: watch::Sender<bool>,
}
impl Jobs {
    pub(super) fn new(settings: crate::owner::Feed<crate::settings::Settings>) -> Self {
        Self {
            settings,
            actions: Default::default(),
            tasks: Default::default(),
            unsaved: Default::default(),
            sites: Default::default(),
            at_work: Default::default(),
            playback: Default::default(),
            stopping: Default::default(),
        }
    }
    pub(super) fn enabled(&self, agent: bool) -> bool {
        use zephium_core::preferences::Preference;
        let settings = self.settings.borrow();
        settings.value.enabled(Preference::Work)
            && (!agent || settings.value.enabled(Preference::Agents))
    }
    /// Programs from outside have their own switch, whatever our agent's says.
    pub(super) fn guests(&self) -> bool {
        use zephium_core::preferences::Preference;
        self.enabled(false) && self.settings.borrow().value.enabled(Preference::Outside)
    }
    pub(super) fn until_disabled(
        &self,
        agent: bool,
    ) -> impl Future<Output = ()> + Send + 'static + use<> {
        use zephium_core::preferences::Preference;
        let mut settings = self.settings.clone();
        let initial = settings.borrow().value.clone();
        let mut stopping = self.stopping.subscribe();
        async move {
            tokio::select! {
                _=stopping.wait_for(|b|*b)=>{},
                _=settings.wait_for(|s|!s.value.enabled(Preference::Work) || (agent && (!s.value.enabled(Preference::Agents)
                    || s.value.values.get(&Preference::AgentRules)!=initial.values.get(&Preference::AgentRules)
                    || s.value.values.get(&Preference::AnswerModel)!=initial.values.get(&Preference::AnswerModel))))=>{},
            }
        }
    }
    pub(super) fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) -> Result<()> {
        let mut jobs = self.tasks.try_lock().map_err(|_| Error::Unavailable)?;
        if *self.stopping.borrow() || !self.enabled(false) {
            return Err(Error::Unavailable);
        }
        jobs.retain(|t| !t.is_finished());
        if jobs.len() >= 8 {
            return Err(Error::Capacity);
        }
        jobs.push(tokio::spawn(task));
        Ok(())
    }
    pub(super) async fn shutdown(&self) -> bool {
        self.stopping.send_replace(true);
        let Ok(tasks) = self.tasks.lock().map(|mut v| std::mem::take(&mut *v)) else {
            return false;
        };
        let mut clean = true;
        for task in tasks {
            clean &= task.await.is_ok();
        }
        clean && !self.unsaved.load(std::sync::atomic::Ordering::Acquire)
    }
}

#[derive(Clone)]
pub(super) struct OpenPage {
    pub source: zephium_product::CardId,
    pub item: ItemId,
    pub visible: watch::Receiver<bool>,
    pub picker: Arc<Semaphore>,
}

#[derive(Clone)]
pub struct Workflows {
    pub(super) scope: Scope,
    store: Product,
    browser: Browser,
    page: Option<OpenPage>,
    pub(super) jobs: Arc<Jobs>,
}

impl Workflows {
    pub(super) fn new(
        partition: Partition,
        store: Product,
        jobs: Arc<Jobs>,
        engine: Arc<WebviewEngine>,
        scope: Scope,
        page: Option<OpenPage>,
    ) -> Result<Self> {
        if scope.profile != partition.profile() || scope.workspace.is_none() {
            return Err(Error::InvalidScope);
        }
        Ok(Self {
            scope,
            store,
            browser: Browser::new(engine, partition)?
                .with_actions(jobs.actions.get().ok_or(Error::Unavailable)?.clone()),
            page,
            jobs,
        })
    }
    pub async fn list(&self) -> Result<Vec<Workflow>> {
        match self.store.read(self.scope, Query::Workflows).await? {
            View::Workflows(v) => Ok(v),
            _ => Err(Error::Unavailable),
        }
    }
    pub async fn detail(&self, id: ResourceId) -> Result<WorkflowDetail> {
        match self.store.read(self.scope, Query::Workflow(id)).await? {
            View::Workflow(v) => Ok(v),
            _ => Err(Error::WorkflowNotFound),
        }
    }
    fn acquire(&self) -> Result<(ItemId, watch::Receiver<bool>, OwnedSemaphorePermit)> {
        let page = self.page.as_ref().ok_or(Error::InvalidScope)?;
        if !matches!(page.visible.has_changed(), Ok(false)) || !*page.visible.borrow() {
            return Err(Error::InvalidScope);
        }
        let lease = page
            .picker
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::Conflict)?;
        Ok((page.item, page.visible.clone(), lease))
    }

    /// The caller can start interacting as soon as this resolves.
    pub async fn record(&self) -> Result<Recorder> {
        let (item, mut visible, lease) = self.acquire()?;
        let mut recording = Recording::new(
            self.browser.clone(),
            "Recording".into(),
            "/recording".into(),
        );
        let (tx, mut rx) = mpsc::channel(1);
        let (updates, steps) = watch::channel(Vec::new());
        let (started, ready) = oneshot::channel();
        let (finish, done) = oneshot::channel();
        let shutdown = self.jobs.until_disabled(false);
        self.jobs.spawn(async move {
            let session = async {
                recording.choose(item).await?;
                let mut paused=false;
                started.send(()).map_err(|_| Error::Unavailable)?;
                loop {
                    let text=recording.sentences();
                    updates.send_if_modified(|old|if *old==text{false}else{*old=text;true});
                    tokio::select! {
                        biased;
                        msg = rx.recv() => match msg {
                            None => return Err(Reason::Cancelled.into()),
                            Some(Command::Stop) => {
                                if !paused {recording.choose(item).await?;}
                                return recording.finish().await;
                            }
                            Some(Command::Pause(value,reply))=>{
                                if paused!=value {
                                    if value {recording.pause(item).await?;}else{recording.choose(item).await?;}
                                    paused=value;
                                }
                                let _=reply.send(());
                            }
                            Some(Command::Review(name,picker,mut reply))=>{
                                if paused{let _=reply.send(Err(Error::InvalidScope));continue}
                                recording.choose(item).await?;
                                tokio::select! {
                                    _=reply.closed()=>{},
                                    result=recording.pick_review(item,name,picker)=>{let _=reply.send(result);}
                                }
                            }
                            Some(Command::Pick(name, mut reply)) => {
                                if paused{let _=reply.send(Err(Error::InvalidScope));continue}
                                recording.choose(item).await?;
                                tokio::select! {
                                    _ = reply.closed() => {},
                                    result = recording.pick(item,name) => { let _ = reply.send(result); }
                                }
                            }
                        },
                        _ = tokio::time::sleep(std::time::Duration::from_millis(200)), if !paused => {
                            match recording.choose(item).await {
                                Ok(()) | Err(Error::Step { why: Reason::DocumentUnavailable, .. }
                                    | Error::Refused(Reason::DocumentChanged | Reason::DocumentUnavailable)) => {},
                                Err(e) => return Err(e)
                            }
                        }
                    }
                }
            };
            let result = tokio::select! {
                biased;
                _=shutdown=>Err(Reason::Cancelled.into()),
                _=visible.changed()=>Err(Reason::DocumentChanged.into()),
                r=session=>r,
            };
            drop(lease);
            let _ = finish.send(result);
        })?;
        if ready.await.is_err() {
            return Err(done
                .await
                .ok()
                .and_then(Result::err)
                .unwrap_or(Error::Unavailable));
        }
        Ok(Recorder {
            steps,
            owner: self.clone(),
            tx,
            done,
        })
    }

    pub async fn pick_review(
        &self,
        name: String,
        picker: Picker,
        again: Option<(Workflow, ResourceId)>,
    ) -> Result<Recorded> {
        let (item, mut visible, _lease) = self.acquire()?;
        let shutdown = self.jobs.until_disabled(false);
        let grab = tokio::select! {
            biased;
            _=shutdown=>return Err(Reason::Cancelled.into()),
            _=visible.changed()=>return Err(Reason::DocumentChanged.into()),
            result=async{let d=self.browser.chosen(item).await?;self.browser.pick_review(&d,picker).await}=>result?,
        };
        let draft = match again {
            None => {
                let mut draft = Draft::empty(self.scope.profile);
                draft.collect(name, grab)?;
                draft
            }
            Some((workflow, id)) => {
                if self.detail(workflow.id).await?.workflow != workflow {
                    return Err(Error::Conflict);
                }
                let mut draft = Draft::edit(self.scope.profile, workflow);
                draft.repoint(id, grab)?;
                draft
            }
        };
        Ok(Recorded {
            owner: self.clone(),
            draft,
        })
    }
    /// A standalone pick is a one-read workflow, with no recorded interactions.
    pub async fn pick(&self, name: String) -> Result<Recorded> {
        let (item, mut visible, _lease) = self.acquire()?;
        let shutdown = self.jobs.until_disabled(false);
        let grab = tokio::select! {
            biased;
            _=shutdown=>return Err(Reason::Cancelled.into()),
            _=visible.changed()=>return Err(Reason::DocumentChanged.into()),
            result=async {let d=self.browser.chosen(item).await?; self.browser.pick(&d).await}=>result?,
        };
        let mut draft = Draft::empty(self.scope.profile);
        draft.collect(name, grab)?;
        Ok(Recorded {
            owner: self.clone(),
            draft,
        })
    }
    pub fn refresh(&self, id: ResourceId, piece: ResourceId) -> Result<Run> {
        self.start(id, Some(piece), None)
    }
    pub(super) fn run_reviewed(&self, workflow: Workflow) -> Result<Run> {
        self.start(workflow.id, None, Some(workflow))
    }
    fn start(
        &self,
        id: ResourceId,
        piece: Option<ResourceId>,
        expected: Option<Workflow>,
    ) -> Result<Run> {
        let lease = self
            .jobs
            .playback
            .clone()
            .try_lock_owned()
            .map_err(|_| Error::Capacity)?;
        // At most one step and one pause per step, plus the terminal event.
        let (tx, events) = mpsc::channel(257);
        let (pauses, mut waiting) = mpsc::channel(1);
        let (cancel, stop) = watch::channel(false);
        let report = tx.clone();
        let runner = self
            .store
            .runner(self.scope, self.browser.clone(), pauses)?
            .on_step(move |run, index, step| {
                let _ = report.try_send(Progress::Step {
                    run,
                    index,
                    step: step.clone(),
                });
            });
        let product = self.store.clone();
        let scope = self.scope;
        let shutdown = self.jobs.until_disabled(false);
        let halt = cancel.clone();
        self.jobs.spawn(async move {
            let _lease = lease;
            let job = async {
                match piece {
                    Some(p) => runner.refresh(id, p, stop).await,
                    None => runner.run_checked(id, expected.as_ref(), &[], stop).await,
                }
            };
            tokio::pin!(job, shutdown);
            let result = loop {
                tokio::select! {
                    biased;
                    _=&mut shutdown=>{halt.send_replace(true);break job.await},
                    result=&mut job=>break result,
                    Some(pause)=waiting.recv()=>{
                        let question=match &pause.step{
                            Step::Ask{name,..}|Step::Instruction(name)=>name.clone(),
                            Step::Action{description,..}=>format!("Allow {description}?"),
                            _=>"Continue the workflow?".into(),
                        };
                        if question.len()<=512 && !question.contains("://") && !zephium_agents::contains_recognized_secret(&question){
                            let _=product.report(scope,zephium_product::Drive::Report(pause.run,zephium_product::WorkState::NeedsYou,question)).await;
                        }
                        let _=tx.try_send(Progress::Waiting(pause));
                    }
                }
            };
            if result.is_err() && let Some(token)=product.assignment(){
                let _=product.report(scope,zephium_product::Drive::Failed(token,"The workflow could not start".into())).await;
            }
            let event = match result {
                Err(why) => Progress::Failed { why, outcome: None },
                Ok(outcome) if !outcome.failures.is_empty() => Progress::Failed {
                    why: outcome.failures[0],
                    outcome: Some(outcome),
                },
                Ok(outcome)
                    if outcome.state == TaskState::Done
                        || piece.is_some_and(|p| !outcome.repoint.contains(&p)) =>
                {
                    Progress::Finished(outcome)
                }
                Ok(outcome) => Progress::Stopped(outcome),
            };
            let _ = tx.try_send(event);
        })?;
        Ok(Run { cancel, events })
    }
}
enum Command {
    Pause(bool, oneshot::Sender<()>),
    Review(String, Picker, oneshot::Sender<Result<ResourceId>>),
    Pick(String, oneshot::Sender<Result<ResourceId>>),
    Stop,
}
pub struct Recorder {
    pub steps: watch::Receiver<Vec<String>>,
    owner: Workflows,
    tx: mpsc::Sender<Command>,
    done: oneshot::Receiver<Result<Draft>>,
}
impl Recorder {
    pub async fn pause(&self, value: bool) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Command::Pause(value, tx))
            .await
            .map_err(|_| Error::Unavailable)?;
        rx.await.map_err(|_| Error::Unavailable)
    }
    pub async fn pick_review(&self, name: String, picker: Picker) -> Result<ResourceId> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Command::Review(name, picker, tx))
            .await
            .map_err(|_| Error::Unavailable)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
    pub async fn pick(&mut self, name: String) -> Result<ResourceId> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Command::Pick(name, tx))
            .await
            .map_err(|_| Error::Unavailable)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
    pub async fn stop(self) -> Result<Recorded> {
        let _ = self.tx.send(Command::Stop).await;
        Ok(Recorded {
            owner: self.owner,
            draft: self.done.await.map_err(|_| Error::Unavailable)??,
        })
    }
}
#[derive(Clone)]
pub struct Recorded {
    owner: Workflows,
    draft: Draft,
}
pub type ReviewEdit = (usize, String, Option<bool>);
impl Recorded {
    pub fn sentences(&self) -> Vec<String> {
        self.draft.sentences()
    }
    pub fn review(
        &mut self,
        edits: Vec<ReviewEdit>,
        schedule: Option<zephium_product::Schedule>,
    ) -> Result<()> {
        let labels = self.sentences();
        let mut order: Vec<_> = (0..labels.len()).collect();
        let mut count = 0;
        for (to, (id, text, collect)) in edits
            .into_iter()
            .filter(|(_, _, keep)| *keep != Some(false))
            .enumerate()
        {
            count += 1;
            let from = order
                .iter()
                .position(|v| *v == id)
                .filter(|i| *i >= to)
                .ok_or(Error::InvalidWorkflow)?;
            if collect.is_some() != matches!(self.workflow().steps[from], Step::Read(_)) {
                return Err(Error::InvalidWorkflow);
            }
            self.draft.reorder(from, to)?;
            let index = order.remove(from);
            order.insert(to, index);
            if labels[id] != text {
                self.draft.rename(to, text)?
            }
        }
        for i in (count..order.len()).rev() {
            self.draft.remove(i)?;
        }
        self.draft.schedule(schedule);
        Ok(())
    }
    pub fn workflow(&self) -> &Workflow {
        self.draft.workflow()
    }
    pub async fn save(
        mut self,
        name: String,
        command: String,
    ) -> Result<(ResourceId, Option<Outcome>)> {
        self.draft.name(name, command)?;
        let id = self.draft.workflow().id;
        let w = self.owner;
        let mut runner = w.store.runner(w.scope, w.browser, mpsc::channel(1).0)?;
        if let Some(page) = w.page {
            runner = runner.from_card(page.source);
        }
        let (tx, rx) = oneshot::channel();
        w.jobs.spawn(async move {
            let result = async {
                let base = w.store.snapshot(w.scope).await?.revision;
                runner.save(base, self.draft).await
            }
            .await;
            let _ = tx.send(result);
        })?;
        Ok((id, rx.await.map_err(|_| Error::Unavailable)??))
    }
}
