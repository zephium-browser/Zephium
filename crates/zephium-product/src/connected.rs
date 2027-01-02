//! What a program from outside does here, once the person let it in. Its rights
//! are checked again at every step, with the state of the workspace as it is
//! then. Nothing it read ever adds to them.
use super::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use zephium_control::{
    catalog::{self, Action},
    ports::{Access, ActionHost, Caller, Execution},
    reply::{line, Item, Reply},
    wire::Error as Refusal,
};
use zephium_core::{resources::ResourceContent, work::context::WorkContextTabV1};

mod arrange;
mod found;
mod look;
mod names;
mod pages;
mod show;
#[cfg(test)]
mod tests;
mod visit;
mod work;
use names::{pick, short};
pub use pages::{written, written_out};
use workspace::Key;

type Told<T> = Result<T, Refusal>;
fn refusal(e: Error) -> Refusal {
    match e {
        Error::Missing => Refusal::NotFound,
        Error::Invalid => Refusal::Invalid,
        Error::Conflict => Refusal::Conflict,
        Error::Unavailable => Refusal::Unavailable,
        Error::Capacity => Refusal::TooLarge,
    }
}

#[derive(Clone, Debug)]
pub struct Grant {
    pub client: String,
    pub space: SpaceId,
    /// It may add and change, not only look.
    pub change: bool,
    /// Every page the person has open. Only a session they start themselves
    /// gets this; a connection asks for each site.
    pub pages: bool,
    pub workflows: Vec<ResourceId>,
    /// Sites it may read as the person.
    pub sites: Vec<String>,
}

struct LiveGrant {
    commands: Arc<tokio::sync::Mutex<()>>,
    grant: Grant,
    cancel: watch::Sender<bool>,
}
impl Drop for LiveGrant {
    fn drop(&mut self) {
        self.cancel.send_replace(true);
    }
}

type Grants = BTreeMap<(String, SpaceId), LiveGrant>;

/// Run through the native Runner with no pre-approved steps. Cancel and drain
/// on either grant loss. The caller receives a queued receipt, never success.
pub struct WorkflowRequest {
    scope: Scope,
    workflow: Workflow,
    cancel: watch::Receiver<bool>,
    access: Access,
    product: ProductService,
}

impl WorkflowRequest {
    pub fn workflow(&self) -> &Workflow {
        &self.workflow
    }

    /// The host runs Runner::run(id, &[], cancel) for this scope. Never pass
    /// approvals from another run. A withdrawn grant must still settle the run.
    pub async fn drive<T, F: Future<Output = T>>(
        mut self,
        run: impl FnOnce(Scope, ResourceId, watch::Receiver<bool>) -> F,
    ) -> Told<T> {
        let id = self.workflow.id;
        let View::Workflow(current) = self
            .product
            .read(self.scope, Query::Workflow(id))
            .await
            .map_err(refusal)?
        else {
            return Err(Refusal::NotFound);
        };
        if current.workflow != self.workflow {
            return Err(Refusal::Conflict);
        }
        let working = self
            .access
            .borrow_and_update()
            .as_ref()
            .is_some_and(|c| c.work);
        if *self.cancel.borrow() || !working {
            return Err(Refusal::Scope);
        }
        let (stop, cancel) = watch::channel(false);
        let work = run(self.scope, id, cancel);
        tokio::pin!(work);
        tokio::select! {
            biased;
            _=self.cancel.changed()=>{},
            _=self.access.changed()=>{},
            result=&mut work=>return Ok(result),
        }
        stop.send_replace(true);
        work.await;
        Err(Refusal::Scope)
    }
}

/// What only the profile's own window can do. The same code reads, searches
/// and presses here as for Zephium's own agent.
#[async_trait::async_trait]
pub trait Web: Send + Sync {
    /// The workspace the person has in front.
    fn front(&self) -> Option<Scope>;
    /// Shows the work to the person and hears what they ask of it.
    fn begin(
        &self,
        key: Key,
        client: ResourceId,
        by: &str,
        words: &str,
    ) -> Result<workspace::Commands, Error>;
    fn tell(&self, run: ResourceId, event: workspace::Event);
    /// What was asked of it last is done, and nothing else was asked since.
    fn rest(&self, run: ResourceId);
    fn end(&self, run: ResourceId, state: TaskState);
    /// The address as it would be opened, unless it is private, local or
    /// something the person keeps agents from.
    fn address(&self, url: &str) -> Option<String>;
    /// Searches as the person's own engine does and keeps the results.
    async fn search(&self, key: Key, card: &Card) -> workspace::Result<zephium_search::Subject>;
    /// A public page's words, without the person's session.
    async fn words(&self, key: Key, url: String) -> workspace::Result<workspace::Found>;
    /// Looks in open sources for what the parts it puts up show.
    async fn know(
        &self,
        key: Key,
        wants: Vec<workspace::blocks::Want>,
    ) -> Vec<workspace::blocks::Got>;
    /// Brings a page it opened into view, without holding up the work.
    fn show(&self, key: Key, card: CardId);
    /// What a page shows on screen, and what can be pressed there.
    async fn read(
        &self,
        key: Key,
        card: &Card,
        mode: workspace::ReadMode,
    ) -> workspace::Result<workspace::Reading>;
    fn decide(&self, key: Key, effect: workspace::Effect) -> authority::Decision;
    fn bind_value(
        &self,
        key: Key,
        action: &mut workspace::Action,
        value: Option<String>,
    ) -> workspace::Result<()>;
    async fn press(
        &self,
        key: Key,
        card: CardId,
        changed: Revision,
        action: workspace::Action,
        approved: bool,
    ) -> workspace::Result<()>;
    /// The words of an answer on the canvas.
    async fn answer(&self, scope: Scope, card: CardId) -> Result<String, Error>;
    /// The person let this program read a site as them, until they take it back.
    async fn question(&self, key: Key, words: String) -> workspace::Result<String>;
    fn site_allowed(&self, client: &str, site: &str);
}

#[derive(Clone)]
pub struct WorkspaceControl {
    admit: fn(authority::Caller, &authority::Ask) -> authority::Decision,
    web: Option<Arc<dyn Web>>,
    profile: ProfileId,
    product: ProductService,
    grants: Arc<Mutex<Grants>>,
    visits: Arc<visit::Visits>,
    changes: watch::Sender<u64>,
    workflows: mpsc::Sender<WorkflowRequest>,
    stops: broadcast::Sender<outside::Session>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Right {
    Look,
    Change,
}

/// Where a command works, with everything needed to check it again.
#[derive(Clone)]
struct Place {
    control: WorkspaceControl,
    execution: Execution,
    caller: Caller,
    scope: Scope,
    revoked: watch::Receiver<bool>,
    commands: Arc<tokio::sync::Mutex<()>>,
}
impl Place {
    /// One step on the product's own thread, under the rights as they are now.
    /// A refusal undoes what the step had begun.
    async fn step<T: Send + 'static>(
        &self,
        right: Right,
        f: impl FnOnce(&mut Worker) -> Told<T> + Send + 'static,
    ) -> Told<T> {
        let at = self.clone();
        let refused = Arc::new(Mutex::new(None));
        let told = refused.clone();
        let done = self
            .control
            .product
            .on_worker(move |w| {
                let result = at.execution.step(|caller| {
                    at.control.admitted(caller, at.scope.space, right)?;
                    if *at.revoked.borrow() {
                        return Err(Refusal::Scope);
                    }
                    f(w)
                });
                result.map_err(|e| {
                    if let Ok(mut told) = told.lock() {
                        *told = Some(e);
                    }
                    Error::Invalid
                })
            })
            .await;
        let refused = refused.lock().map_err(|_| Refusal::Unavailable)?.take();
        done.map_err(|e| refused.unwrap_or_else(|| refusal(e)))
    }
    /// Whether it may still be told what was found meanwhile.
    fn still(&self, right: Right) -> Told<()> {
        if *self.revoked.borrow() {
            return Err(Refusal::Scope);
        }
        self.execution
            .step(|caller| self.control.admitted(caller, self.scope.space, right))
    }
    fn grant(&self) -> Told<Grant> {
        let grants = self
            .control
            .grants
            .lock()
            .map_err(|_| Refusal::Unavailable)?;
        grants
            .get(&(self.caller.client.clone(), self.scope.space))
            .filter(|_| !*self.revoked.borrow())
            .map(|g| g.grant.clone())
            .ok_or(Refusal::Scope)
    }
}

impl WorkspaceControl {
    pub(super) fn profile(&self) -> ProfileId {
        self.profile
    }
    pub fn new(
        profile: ProfileId,
        product: ProductService,
        admit: fn(authority::Caller, &authority::Ask) -> authority::Decision,
    ) -> (Self, mpsc::Receiver<WorkflowRequest>) {
        let (workflows, rx) = mpsc::channel(16);
        (
            Self {
                admit,
                web: None,
                profile,
                product,
                grants: Default::default(),
                visits: Default::default(),
                changes: watch::channel(0).0,
                workflows,
                stops: broadcast::channel(16).0,
            },
            rx,
        )
    }

    pub fn with_web(mut self, web: Arc<dyn Web>) -> Self {
        self.web = Some(web);
        self
    }
    fn web(&self) -> Told<&Arc<dyn Web>> {
        self.web.as_ref().ok_or(Refusal::Unavailable)
    }
    /// Sessions the person stopped from where they saw them work.
    pub fn stops(&self) -> broadcast::Receiver<outside::Session> {
        self.stops.subscribe()
    }

    /// The trusted profile owner supplies the exact client ID it registered.
    pub async fn grant(&self, grant: Grant) -> Told<()> {
        if ResourceId::parse(&grant.client).is_none()
            || grant.workflows.len() > 64
            || grant.sites.len() > 256
        {
            return Err(Refusal::Invalid);
        }
        let scope = Scope {
            profile: self.profile,
            space: grant.space,
            workspace: None,
        };
        let snapshot = self.product.snapshot(scope).await.map_err(refusal)?;
        if !snapshot.spaces.iter().any(|s| s.id == scope.space) {
            return Err(Refusal::NotFound);
        }
        let mut grants = self.grants.lock().map_err(|_| Refusal::Unavailable)?;
        let key = (grant.client.clone(), grant.space);
        if grants.len() >= 1024 && !grants.contains_key(&key) {
            return Err(Refusal::Busy);
        }
        let cancel = watch::channel(false).0;
        grants.insert(
            key,
            LiveGrant {
                grant,
                cancel,
                commands: Default::default(),
            },
        );
        self.notify_access();
        Ok(())
    }

    pub fn notify_access(&self) {
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }
    pub fn grant_changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }
    pub fn grants(&self) -> Told<Vec<Grant>> {
        let grants = self.grants.lock().map_err(|_| Refusal::Unavailable)?;
        Ok(grants.values().map(|g| g.grant.clone()).collect())
    }
    pub fn revoke(&self, client: &str, space: SpaceId) -> Told<()> {
        self.disconnect(client, space)?;
        let client = ResourceId::parse(client).ok_or(Refusal::Invalid)?;
        let profile = self.profile;
        // The grant is already gone. Close its suspended runs on the same
        // writer that might still be finishing an admitted question.
        self.product
            .send(Request::Job(Box::new(move |state| {
                let _ = state.transact(true, |w| {
                    for (workspace, run) in w.store.questions_for(client, space)? {
                        let scope = Scope {
                            profile,
                            space,
                            workspace: Some(workspace),
                        };
                        w.apply(
                            scope,
                            w.store.current_revision()?,
                            Intent::SetRun {
                                run,
                                state: TaskState::Cancelled,
                                result: None,
                            },
                        )?;
                    }
                    Ok(())
                });
            })))
            .map_err(refusal)
    }

    /// Transport shutdown only. A durable grant can reconnect on startup.
    pub fn disconnect(&self, client: &str, space: SpaceId) -> Told<()> {
        self.grants
            .lock()
            .map_err(|_| Refusal::Unavailable)?
            .remove(&(client.into(), space));
        self.notify_access();
        Ok(())
    }

    fn admitted(&self, caller: &Caller, space: SpaceId, right: Right) -> Told<()> {
        if caller.profile.id != self.profile.to_string() {
            return Err(Refusal::ProfileClosed);
        }
        if caller
            .space
            .as_ref()
            .is_none_or(|s| *s != space.to_string())
        {
            return Err(Refusal::Bound);
        }
        let grants = self.grants.lock().map_err(|_| Refusal::Unavailable)?;
        let g = &grants
            .get(&(caller.client.clone(), space))
            .ok_or(Refusal::Scope)?
            .grant;
        let ask = match right {
            Right::Look => authority::Ask::Read(space),
            Right::Change => authority::Ask::Change(space),
        };
        self.permits(g, &caller.client, &ask)
    }
    fn permits(&self, g: &Grant, client: &str, ask: &authority::Ask) -> Told<()> {
        let grant = authority::Grant {
            client: &g.client,
            space: g.space,
            pages: g.pages,
            change: g.change,
            workflows: &g.workflows,
        };
        let caller = authority::Caller::Outside {
            client,
            grant: Some(grant),
        };
        match (self.admit)(caller, ask) {
            authority::Decision::Allowed => Ok(()),
            _ => Err(Refusal::Scope),
        }
    }

    /// The workspace a command means: the one it names, the one the program
    /// works in, or the one the person has in front.
    async fn place(&self, execution: &Execution, wanted: Option<&str>, make: bool) -> Told<Place> {
        let caller = execution
            .access()
            .borrow()
            .clone()
            .ok_or(Refusal::Unauthorized)?;
        let space = caller
            .space
            .as_deref()
            .and_then(SpaceId::parse)
            .ok_or(Refusal::Bound)?;
        let (revoked, commands) = {
            let grants = self.grants.lock().map_err(|_| Refusal::Unavailable)?;
            let grant = grants
                .get(&(caller.client.clone(), space))
                .ok_or(Refusal::Scope)?;
            (grant.cancel.subscribe(), grant.commands.clone())
        };
        let mut place = Place {
            control: self.clone(),
            execution: execution.clone(),
            scope: Scope {
                profile: self.profile,
                space,
                workspace: None,
            },
            caller,
            revoked,
            commands,
        };
        let home = self.visits.home(&place.caller.client);
        let front = self
            .web
            .as_ref()
            .and_then(|w| w.front())
            .filter(|f| f.space == space && f.profile == self.profile)
            .and_then(|f| f.workspace);
        let session = place.caller.session.as_deref().and_then(ResourceId::parse);
        let wanted = wanted.map(str::to_owned);
        let scope = place.scope;
        let right = if make { Right::Change } else { Right::Look };
        let found = place
            .step(right, move |w| {
                let snapshot = w.snapshot(scope).map_err(refusal)?;
                if !snapshot.spaces.iter().any(|s| s.id == space) {
                    return Err(Refusal::NotFound);
                }
                let active = || snapshot.active.iter().filter(|v| v.space == space);
                let named = match &wanted {
                    Some(name) => Some(named(active(), name)?),
                    None => None,
                };
                if let Some(run) = session {
                    // It was started for one workspace and stays there.
                    let own = w.records.sessions.get(&run).ok_or(Refusal::NotFound)?;
                    if own.session.scope.space != space
                        || own.session.scope.profile != scope.profile
                    {
                        return Err(Refusal::Bound);
                    }
                    let own = own.session.scope.workspace;
                    if named.is_some() && named != own {
                        return Err(Refusal::Bound);
                    }
                    return Ok(own);
                }
                let lives = |id: &WorkspaceId| active().any(|v| v.id == *id);
                let last = || active().max_by_key(|v| v.opened_ms).map(|v| v.id);
                let found = named
                    .or(home.filter(lives))
                    .or(front.filter(lives))
                    .or_else(last);
                if found.is_some() || !make {
                    return Ok(found);
                }
                let op = w
                    .apply(scope, snapshot.revision, Intent::Today)
                    .map_err(refusal)?;
                Ok(op.workspace)
            })
            .await?;
        place.scope.workspace = Some(found.ok_or_else(|| {
            Refusal::say("There is no workspace yet. The person has not opened one.")
        })?);
        Ok(place)
    }
}

fn named<'a>(active: impl Iterator<Item = &'a Workspace>, name: &str) -> Told<WorkspaceId> {
    let active: Vec<_> = active.collect();
    let ids: Vec<_> = active.iter().map(|v| v.id.to_string()).collect();
    let mut same = active
        .iter()
        .filter(|v| look::called(v).trim().eq_ignore_ascii_case(name.trim()));
    match (same.next(), same.next()) {
        (Some(one), None) => return Ok(one.id),
        (Some(_), Some(_)) => {
            return Err(Refusal::say(
                "More than one workspace has that name. Use the id that look at workspaces shows.",
            ))
        }
        _ => {}
    }
    pick(name, &ids)?
        .and_then(|id| WorkspaceId::parse(id))
        .ok_or_else(|| {
            Refusal::say("No workspace here is called that. look at workspaces shows them.")
        })
}

/// A card by its short name: here, or else in another workspace of the space.
fn find(w: &Worker, scope: Scope, id: &str) -> Told<(Scope, Card)> {
    find_card(w, scope, id, false)
}
fn find_card(w: &Worker, scope: Scope, id: &str, bound: bool) -> Told<(Scope, Card)> {
    let of = |workspace| Scope {
        workspace: Some(workspace),
        ..scope
    };
    let within = |scope| -> Told<Option<Card>> {
        let canvas = w.snapshot(scope).map_err(refusal)?.canvas;
        let mut cards = canvas.map_or_else(Vec::new, |c| c.cards);
        let ids: Vec<_> = cards.iter().map(|c| c.id.to_string()).collect();
        let at = pick(id, &ids)?.and_then(|id| ids.iter().position(|o| o == id));
        Ok(at.map(|at| cards.swap_remove(at)))
    };
    if let Some(card) = within(scope)? {
        return Ok((scope, card));
    }
    if bound {
        return Err(Refusal::NotFound);
    }
    let active = w.snapshot(scope).map_err(refusal)?.active;
    for other in active.iter().filter(|v| v.space == scope.space).take(64) {
        if Some(other.id) != scope.workspace
            && let Some(card) = within(of(other.id))?
        {
            return Ok((of(other.id), card));
        }
    }
    Err(Refusal::NotFound)
}
/// The short name of a card among all cards of its workspace.
fn card_name(w: &Worker, scope: Scope, card: CardId) -> Told<String> {
    let canvas = w.snapshot(scope).map_err(refusal)?.canvas;
    let ids: Vec<_> = canvas
        .iter()
        .flat_map(|c| &c.cards)
        .map(|c| c.id.to_string())
        .collect();
    Ok(short(&card.to_string(), &ids))
}

/// Words that go out: never a key or a password someone left in them.
fn open_words(text: &str) -> String {
    if safe(text, 4096) {
        text.into()
    } else {
        String::new()
    }
}

#[async_trait::async_trait]
impl ActionHost for WorkspaceControl {
    async fn execute(&self, execution: Execution, action: Action) -> Told<Reply> {
        let place = {
            let make = !action.name().only_reads();
            self.place(&execution, action.workspace(), make).await?
        };
        // One list of controls and one search result slot per visitor. Never
        // let another call replace either underneath a decision.
        let mut revoked = place.revoked.clone();
        let _turn = if matches!(action, Action::Look(_)) {
            None
        } else {
            Some(
                place
                    .commands
                    .clone()
                    .try_lock_owned()
                    .map_err(|_| Refusal::Busy)?,
            )
        };
        let work = async {
            match action {
                Action::Look(p) => self.look(place, p).await,
                Action::Read(p) => self.read(place, p).await,
                Action::Search(p) => self.search(place, p).await,
                Action::Open(p) => self.open(place, p).await,
                Action::Use(p) => self.press(place, p).await,
                Action::Show(p) => self.show(place, p).await,
                Action::Put(p) => self.put(place, p).await,
                Action::Arrange(p) => self.arrange(place, p).await,
                Action::Plan(_) => self.plan(place).await,
                Action::Take(p) => self.take_offered(place, p).await,
                Action::Report(p) => self.report_work(place, p).await,
                Action::Collect(p) => self.collect(place, p).await,
                Action::Task(p) => self.task(place, p).await,
                Action::Time(_) => self.time(place).await,
                Action::Ask(p) => self.question(place, p).await,
                Action::Run(p) => self.run(place, p).await,
            }
        };
        let result = tokio::select! {
            biased;
            _ = revoked.wait_for(|cut| *cut) => Err(Refusal::Scope),
            result = work => result,
        };
        if *revoked.borrow() {
            Err(Refusal::Scope)
        } else {
            result
        }
    }
}

/// The same line on the live card and after reopening its workspace.
pub fn work_summary(pages: usize, notes: usize, answer: bool, live: bool) -> String {
    let count = |n: usize, one: &str| {
        if n == 1 {
            format!("one {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    let mut parts = vec![];
    if pages > 0 {
        parts.push(format!("read {}", count(pages, "page")))
    }
    if notes > 0 {
        parts.push(format!("wrote {}", count(notes, "note")))
    }
    if answer {
        parts.push("left an answer".into())
    }
    let mut summary = parts.join(", ");
    if summary.is_empty() {
        return if live {
            "Waiting for its next step"
        } else {
            "Finished work"
        }
        .into();
    }
    summary[..1].make_ascii_uppercase();
    summary
}
