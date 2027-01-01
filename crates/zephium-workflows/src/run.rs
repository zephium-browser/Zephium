use crate::*;
use futures_util::{stream, StreamExt};
use tokio::sync::{mpsc, oneshot, watch};
use zephium_product::ProductService;

/// Minted only by the trusted host after the person reviews the whole step.
pub struct Approval {
    scope: Scope,
    definition: Workflow,
    index: usize,
}
impl Approval {
    pub fn exact(scope: Scope, workflow: &Workflow, index: usize) -> Result<Self, Error> {
        if !matches!(workflow.steps.get(index), Some(Step::Action { .. })) {
            return Err(Error::InvalidApproval);
        }
        Ok(Self {
            scope,
            definition: workflow.clone(),
            index,
        })
    }
    fn covers(&self, scope: Scope, w: &Workflow, index: usize) -> bool {
        self.scope == scope && self.definition == *w && self.index == index
    }
}
pub enum Decision {
    AllowOnce,
    HandledByPerson,
    Cancel,
}
pub struct Pause {
    pub run: ResourceId,
    pub index: usize,
    pub step: Step,
    pub reply: oneshot::Sender<Decision>,
}
pub struct Outcome {
    pub run: ResourceId,
    pub state: TaskState,
    pub board: ResultBoard,
    pub repoint: Vec<ResourceId>,
    pub failures: Vec<Error>,
}

type Progress = std::sync::Arc<dyn Fn(ResourceId, usize, &Step) + Send + Sync>;

#[derive(Clone)]
pub struct Runner {
    pub(crate) scope: Scope,
    pub(crate) store: ProductService,
    pub(crate) browser: Browser,
    progress: Option<Progress>,
    source: Option<CardId>,
    pauses: mpsc::Sender<Pause>,
}

impl Runner {
    pub fn new(
        scope: Scope,
        store: ProductService,
        browser: Browser,
        pauses: mpsc::Sender<Pause>,
    ) -> Result<Self, Error> {
        if scope.workspace.is_none() || scope.profile != browser.profile() {
            return Err(Error::InvalidScope);
        }
        Ok(Self {
            scope,
            store,
            browser,
            progress: None,
            source: None,
            pauses,
        })
    }

    pub fn from_card(mut self, id: CardId) -> Self {
        self.source = Some(id);
        self
    }
    pub fn on_step(
        mut self,
        progress: impl Fn(ResourceId, usize, &Step) + Send + Sync + 'static,
    ) -> Self {
        self.progress = Some(std::sync::Arc::new(progress));
        self
    }

    /// Re-read only this collection. A refresh never replays neighbouring actions.
    pub async fn refresh(
        &self,
        id: ResourceId,
        piece: ResourceId,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<Outcome, Error> {
        let base = self.store.snapshot(self.scope).await?.revision;
        let View::Workflow(detail) = self.store.read(self.scope, Query::Workflow(id)).await? else {
            return Err(Error::WorkflowNotFound);
        };
        let w = &detail.workflow;
        let c = w
            .collects
            .iter()
            .find(|c| c.id == piece)
            .ok_or(Error::CollectionNotFound)?;
        let index = w
            .steps
            .iter()
            .position(|s| matches!(s, Step::Read(at) if *at == c.at))
            .ok_or(Error::StepNotFound)?;
        let mut j = Journal::begin(&self.store, self.scope, id, base, Some(w), None).await?;
        for old in &mut j.board.pieces {
            if old.id == piece {
                old.stale = true;
            }
        }
        let place = Place {
            index,
            url: c.at.url.clone(),
            reads: vec![(index, c.at.clone())],
        };
        let result = self.read_places(&mut j, vec![place], &mut cancel).await;
        let outcome = j.finish(!matches!(result, Ok(false))).await?;
        result.map(|_| outcome)
    }

    /// The initial picks become the first board without replaying any actions.
    pub async fn save(&self, base: Revision, mut draft: Draft) -> Result<Option<Outcome>, Error> {
        if self.scope.profile != draft.profile {
            return Err(Reason::ProfileMismatch.into());
        }
        sanitize(&mut draft.workflow)?;
        let id = draft.workflow.id;
        let receipt = self
            .store
            .submit(
                self.scope,
                base,
                Intent::SaveWorkflow(draft.workflow.clone()),
            )
            .await?;
        if draft.captures.is_empty() {
            return Ok(None);
        }
        let mut journal = Journal::begin(
            &self.store,
            self.scope,
            id,
            receipt.revision,
            Some(&draft.workflow),
            self.source,
        )
        .await?;
        for (id, grab) in draft.captures {
            if let Err(e) = journal.put(id, grab).await {
                journal.finish(true).await?;
                return Err(e);
            }
        }
        Ok(Some(journal.finish(false).await?))
    }

    /// Await through cancellation so every admitted write settles.
    pub async fn run(
        &self,
        id: ResourceId,
        approvals: &[Approval],
        cancel: watch::Receiver<bool>,
    ) -> Result<Outcome, Error> {
        self.run_checked(id, None, approvals, cancel).await
    }

    pub async fn run_checked(
        &self,
        id: ResourceId,
        expected: Option<&Workflow>,
        approvals: &[Approval],
        mut cancel: watch::Receiver<bool>,
    ) -> Result<Outcome, Error> {
        let base = self.store.snapshot(self.scope).await?.revision;
        let mut journal = Journal::begin(&self.store, self.scope, id, base, expected, None).await?;
        for piece in &mut journal.board.pieces {
            piece.stale = true;
        }
        let result = self.execute(&mut journal, approvals, &mut cancel).await;
        let outcome = journal.finish(!matches!(result, Ok(false))).await?;
        result.map(|_| outcome)
    }

    async fn execute(
        &self,
        j: &mut Journal<'_>,
        approvals: &[Approval],
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<bool, Error> {
        let w = j.workflow.clone();
        let mut failed = false;
        let mut places: Vec<Place> = vec![];
        for (index, step) in w.steps.iter().enumerate() {
            match step {
                Step::Visit(url) | Step::Open { url, .. } => places.push(Place {
                    index,
                    url: url.clone(),
                    reads: vec![],
                }),
                Step::Read(at) => {
                    if places.last().is_none_or(|p| p.url != at.url) {
                        places.push(Place {
                            index,
                            url: at.url.clone(),
                            reads: vec![],
                        })
                    }
                    if let Some(p) = places.last_mut() {
                        p.reads.push((index, at.clone()));
                    }
                }
                Step::Action { .. } | Step::Instruction(_) | Step::Ask { .. } => {
                    failed |= self
                        .read_places(j, std::mem::take(&mut places), cancel)
                        .await?;
                    if *cancel.borrow() {
                        return Ok(true);
                    }
                    if let Some(report) = &self.progress {
                        report(j.run, index, step);
                    }
                    let shown = self.browser.pin(self.scope, w.id, step);
                    let decision = j.decision(index, approvals, &self.pauses, cancel).await?;
                    match (decision, step) {
                        (Decision::Cancel, _) => return Ok(true),
                        (Decision::HandledByPerson, _) => {}
                        (Decision::AllowOnce, Step::Action { at, .. }) => {
                            let page = shown.ok_or(Error::Step {
                                index,
                                why: Reason::Invisible,
                            })?;
                            self.browser
                                .press(page, at, cancel)
                                .await
                                .map_err(|e| e.at(index))?;
                        }
                        _ => return Err(Error::InvalidApproval),
                    }
                }
            }
        }
        failed |= self.read_places(j, places, cancel).await?;
        Ok(failed)
    }

    async fn read_places(
        &self,
        j: &mut Journal<'_>,
        places: Vec<Place>,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<bool, Error> {
        let browser = self.browser.clone();
        let workflow = std::sync::Arc::new(j.workflow.clone());
        let progress = self.progress.clone();
        let run = j.run;
        let report = move |index: usize| {
            if let Some(report) = &progress {
                report(run, index, &workflow.steps[index]);
            }
        };
        let reads = stream::iter(places)
            .map(move |place| place.read(browser.clone(), report.clone()))
            .flatten_unordered(4);
        tokio::pin!(reads);
        let mut failed = false;
        while let Some((index, result)) = tokio::select! {
            biased;
            _ = cancel.wait_for(|b| *b) => return Ok(true),
            item = reads.next() => item,
        } {
            let error = match result {
                Ok(grab) => {
                    let Some(c) = j.workflow.collects.iter().find(|c| c.at == grab.at) else {
                        return Err(Error::Step {
                            index,
                            why: Reason::InvalidTarget,
                        });
                    };
                    match j.put(c.id, grab).await {
                        Ok(()) => continue,
                        Err(Error::StoreRejected | Error::Capacity) => Reason::SaveFailed.into(),
                        Err(e) => return Err(e),
                    }
                }
                Err(e) => e,
            };
            j.failures.push(error.at(index));
            failed = true;
        }
        Ok(failed)
    }
}
struct Place {
    index: usize,
    url: String,
    reads: Vec<(usize, PagePlace)>,
}
impl Place {
    fn read(
        self,
        browser: Browser,
        report: impl Fn(usize) + Send + 'static,
    ) -> stream::BoxStream<'static, (usize, Result<Grab, Error>)> {
        stream::once(async move {
            report(self.index);
            let first = self.index;
            let page = browser.visit(&self.url).await;
            match page {
                Err(e) => stream::iter([(self.index, Err(e))]).boxed(),
                Ok(page) => stream::unfold(
                    (self.reads.into_iter(), page, browser, report),
                    move |(mut reads, page, browser, report)| async move {
                        let (index, at) = reads.next()?;
                        if index != first {
                            report(index);
                        }
                        let grab = browser.reread(&page, &at).await;
                        Some(((index, grab), (reads, page, browser, report)))
                    },
                )
                .boxed(),
            }
        })
        .flatten()
        .boxed()
    }
}

struct Journal<'a> {
    store: &'a ProductService,
    scope: Scope,
    run: ResourceId,
    revision: Revision,
    workflow: Workflow,
    board: ResultBoard,
    failures: Vec<Error>,
}
impl<'a> Journal<'a> {
    async fn begin(
        store: &'a ProductService,
        scope: Scope,
        id: ResourceId,
        base: Revision,
        expected: Option<&Workflow>,
        source: Option<CardId>,
    ) -> Result<Self, Error> {
        let View::Workflow(detail) = store.read(scope, Query::Workflow(id)).await? else {
            return Err(Error::WorkflowNotFound);
        };
        let workflow = detail.workflow;
        if !workflow.valid() || expected.is_some_and(|w| *w != workflow) {
            return Err(Error::Conflict);
        }
        let mut board = detail.last_good.unwrap_or(ResultBoard {
            shows: vec![],
            came: None,
            picture: None,
            summary: String::new(),
            pieces: vec![],
        });
        board
            .pieces
            .retain(|p| workflow.collects.iter().any(|c| c.id == p.id));
        if expected.is_none() {
            for p in &mut board.pieces {
                p.stale = true;
            }
        }
        board.summary = workflow.name.clone();
        let op = store
            .submit(
                scope,
                base,
                Intent::StartRun {
                    owner: Owner::Workflow(id),
                    title: workflow.name.clone(),
                    cards: source.into_iter().collect(),
                },
            )
            .await?;
        let run = op
            .changes
            .iter()
            .find_map(|c| {
                if let Change::Task(id) = c {
                    Some(*id)
                } else {
                    None
                }
            })
            .ok_or(Error::Unavailable)?;
        Ok(Self {
            store,
            scope,
            run,
            revision: op.revision,
            workflow,
            failures: Vec::new(),
            board,
        })
    }
    async fn decision(
        &mut self,
        index: usize,
        approvals: &[Approval],
        pauses: &mpsc::Sender<Pause>,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Decision, Error> {
        use zephium_product::{
            authority::{self, Ask, Caller, Decision as Admission},
            workspace::Effect,
        };
        let approved = approvals
            .iter()
            .any(|a| a.covers(self.scope, &self.workflow, index));
        let id = self.workflow.id;
        match authority::admit(
            Caller::Workflow(id),
            &Ask::Step {
                workflow: id,
                effect: Effect::Irreversible,
                approved,
            },
        ) {
            Admission::Allowed => return Ok(Decision::AllowOnce),
            Admission::Refused(_) => return Err(Error::InvalidApproval),
            Admission::NeedsYou(_) => {}
        }
        let step = self
            .workflow
            .steps
            .get(index)
            .ok_or(Error::StepNotFound)?
            .clone();
        self.publish(TaskState::NeedsYou).await?;
        let (reply, rx) = oneshot::channel();
        let decision = tokio::select! {
            biased;
            _ = cancel.wait_for(|b| *b) => Decision::Cancel,
            answer = async {
                pauses.send(Pause { run: self.run, index, step, reply }).await.ok()?;
                tokio::time::timeout(std::time::Duration::from_secs(120),rx).await.ok()?.ok()
            } => answer.unwrap_or(Decision::Cancel),
        };
        if !matches!(decision, Decision::Cancel) {
            self.publish(TaskState::Running).await?;
        }
        Ok(decision)
    }
    async fn put(&mut self, id: ResourceId, grab: Grab) -> Result<(), Error> {
        if !self
            .workflow
            .collects
            .iter()
            .any(|c| c.id == id && c.at == grab.at)
        {
            return Err(Reason::InvalidTarget.into());
        }
        let op = self
            .store
            .submit(
                self.scope,
                self.revision,
                Intent::ImportMedia {
                    name: "piece.png".into(),
                    bytes: grab.png,
                },
            )
            .await?;
        let picture = op
            .changes
            .iter()
            .find_map(|c| {
                if let Change::Resource(id) = c {
                    Some(*id)
                } else {
                    None
                }
            })
            .ok_or(Error::Unavailable)?;
        self.revision = op.revision;
        let piece = Piece {
            previous: self
                .board
                .pieces
                .iter()
                .find(|p| p.id == id)
                .and_then(Piece::baseline),
            id,
            picture,
            value: grab.display,
            captured_ms: grab.captured_ms,
            stale: false,
        };
        self.board.pieces.retain(|p| p.id != id);
        self.board.pieces.push(piece);
        self.board
            .pieces
            .sort_by_key(|p| self.workflow.collects.iter().position(|c| c.id == p.id));
        self.publish(TaskState::Running).await
    }
    async fn publish(&mut self, state: TaskState) -> Result<(), Error> {
        self.revision = self
            .store
            .submit(
                self.scope,
                self.revision,
                Intent::SetRun {
                    run: self.run,
                    state,
                    result: Some(self.board.clone()),
                },
            )
            .await?
            .revision;
        Ok(())
    }
    async fn finish(mut self, cancelled: bool) -> Result<Outcome, Error> {
        let repoint: Vec<_> = self
            .workflow
            .collects
            .iter()
            .filter(|c| !self.board.pieces.iter().any(|p| p.id == c.id && !p.stale))
            .map(|c| c.id)
            .collect();
        let state = if !repoint.is_empty() {
            self.board.summary = "Point at the missing or changed parts again.".into();
            TaskState::Cancelled
        } else if cancelled {
            self.board.summary = "Stopped before the workflow finished.".into();
            TaskState::Cancelled
        } else {
            self.board.summary = brought(&self.workflow, &self.board.pieces);
            TaskState::Done
        };
        if let Err(error) = self.publish(state).await {
            // Card capacity can reject the final board. Release the active
            // run without replacing its last good readings.
            let _ = self
                .store
                .submit(
                    self.scope,
                    self.revision,
                    Intent::SetRun {
                        run: self.run,
                        state: TaskState::Cancelled,
                        result: None,
                    },
                )
                .await;
            return Err(error);
        }
        Ok(Outcome {
            run: self.run,
            state,
            board: self.board,
            repoint,
            failures: self.failures,
        })
    }
}

/// What came out of a finished workflow: "Pears: $50; Apples: $70".
fn brought(workflow: &Workflow, pieces: &[Piece]) -> String {
    const SAID: usize = 3;
    let said: Vec<String> = workflow
        .collects
        .iter()
        .filter_map(|c| {
            let piece = pieces.iter().find(|p| p.id == c.id && !p.stale)?;
            let line = piece.value.lines().map(str::trim).find(|l| !l.is_empty())?;
            let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            // A long reading says its first sentence.
            let line = match line.find(". ") {
                Some(end) if line.len() > 120 => line[..end].to_owned(),
                _ => line,
            };
            let mut end = line.len().min(240);
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            let line = &line[..end];
            Some(if line.to_lowercase().starts_with(&c.name.to_lowercase()) {
                line.to_owned()
            } else {
                format!("{}: {line}", c.name)
            })
        })
        .collect();
    let more = said.len().saturating_sub(SAID);
    let first = said.iter().take(SAID).cloned().collect::<Vec<_>>();
    match more {
        _ if said.is_empty() => format!("Completed {}", workflow.name),
        0 => first.join("; "),
        more => format!("{}; and {more} more", first.join("; ")),
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
