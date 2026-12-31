//! Additional profile rows for the product store. Live permissions never travel
//! with these records. All decisions and observations run on the product worker.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// The source of what a person said themselves.
pub const TOLD: &str = "You said it";

pub(super) fn safe(value: &str, max: usize) -> bool {
    bounded(value, max)
        && !zephium_agents::contains_recognized_secret(value)
        && !value.contains("zph1_")
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ReadingSource {
    Page {
        card: CardId,
        changed: Revision,
    },
    Piece {
        workflow: ResourceId,
        collection: ResourceId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Check {
    pub task: ResourceId,
    pub watch: Watch,
    pub source: ReadingSource,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Evidence {
    pub check: Check,
    pub value: Observation,
    pub captured_ms: i64,
    pub picture: Option<ResourceId>,
    pub display: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Learning {
    pub text: String,
    pub source: String,
    pub by: Owner,
    pub applies: AppliesTo,
    pub links: Vec<ResourceId>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Proposal {
    Plan(Vec<PlanStep>),
    Learn(Learning),
    Check(Check),
    Watch(watching::Start),
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    #[serde(default)]
    pub created_ms: i64,
    pub id: ResourceId,
    pub scope: Scope,
    pub proposal: Proposal,
    pub revision: Revision,
    pub client: Option<String>,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct PageDetails {
    pub links: Vec<ResourceId>,
    pub corrected_ms: Option<i64>,
}

pub struct KnowledgePage {
    pub page: Knowledge,
    pub details: PageDetails,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Skill {
    pub name: String,
    pub instructions: String,
    pub applies: AppliesTo,
}

/// What the person does with a skill.
pub enum SkillEdit {
    /// A new one, or `was` as it is from now on.
    Keep {
        was: Option<String>,
        name: String,
        hint: String,
        body: String,
    },
    /// Theirs goes. One of ours that they had changed is as it was again.
    Remove(String),
}

pub struct Library {
    pub skills: Vec<Skill>,
    pub workflows: Vec<Workflow>,
    pub knowledge: Vec<KnowledgePage>,
}

#[derive(Default)]
pub struct TaskDetails {
    pub order: i64,
    pub check: Option<Check>,
    pub accepted_ms: i64,
    pub evidence: Vec<Evidence>,
    pub watching: Option<watching::Watching>,
}

/// Profile-local durable details. Permissions live only in WorkspaceControl.
/// Keys are existing resource IDs. No copy of a task, run or knowledge body.
pub struct Records {
    pub profile: ProfileId,
    pub tasks: BTreeMap<ResourceId, TaskDetails>,
    pub proposals: BTreeMap<ResourceId, Pending>,
    pub pages: BTreeMap<ResourceId, PageDetails>,
    pub skills: Vec<Skill>,
    pub sessions: BTreeMap<ResourceId, outside::SessionRecord>,
    pub knowledge_changes: Vec<(AppliesTo, Revision)>,
    pub workflow_changes: BTreeMap<ResourceId, Revision>,
    pub outside_owners: BTreeMap<ResourceId, ResourceId>,
}

impl Records {
    pub fn new(profile: ProfileId) -> Self {
        Self {
            profile,
            tasks: BTreeMap::new(),
            proposals: BTreeMap::new(),
            pages: BTreeMap::new(),
            skills: Vec::new(),
            sessions: BTreeMap::new(),
            knowledge_changes: Vec::new(),
            workflow_changes: BTreeMap::new(),
            outside_owners: BTreeMap::new(),
        }
    }

    pub(super) fn project(&self, view: &mut View) {
        let owner = |id, current: &mut Owner| {
            if *current == Owner::Agent
                && let Some(agent) = self.outside_owners.get(&id)
            {
                *current = Owner::OutsideAgent(*agent);
            }
        };
        match view {
            View::NeedsMe(items) => {
                let decisions = self.proposals.keys().copied().map(Attention::Decision);
                items.splice(0..0, decisions);
            }
            View::Task(t) => owner(t.id, &mut t.context.owner),
            View::WindowTasks(rows) => {
                for row in rows {
                    owner(row.task.id, &mut row.task.context.owner)
                }
            }
            View::Tasks(tasks) => {
                for t in tasks {
                    owner(t.id, &mut t.context.owner)
                }
            }
            View::Knowledge(pages) => {
                for p in pages {
                    owner(p.id, &mut p.learned_by)
                }
            }
            _ => {}
        }
    }
}

// Conditions use integer thresholds. Floor a verified decimal without
// rounding through a float. Never infer units or separators from a new price.
fn below_value(display: &str, quote: &str) -> Option<i64> {
    let price = display.strip_prefix('$');
    if price.is_some() != quote.starts_with('$') {
        return None;
    }
    let number = price.unwrap_or(display);
    let (whole, part) = match number.split_once('.') {
        Some((whole, part))
            if !part.is_empty()
                && part.len() <= if price.is_some() { 2 } else { 6 }
                && part.bytes().all(|c| c.is_ascii_digit()) =>
        {
            (whole, part)
        }
        Some(_) => return None,
        None => (number, ""),
    };
    let integer = whole.parse::<i64>().ok()?;
    integer.checked_sub(i64::from(
        whole.starts_with('-') && part.bytes().any(|b| b != b'0'),
    ))
}

impl Worker<'_> {
    pub(super) fn card(&self, scope: Scope, id: CardId) -> Result<Card, Error> {
        match self.read(scope, Query::Card(id))? {
            View::Card(Some(card)) => Ok(card),
            _ => Err(Error::Missing),
        }
    }

    pub(super) fn task(&self, scope: Scope, id: ResourceId) -> Result<Task, Error> {
        let View::Task(t) = self.read(scope, Query::Task(id))? else {
            return Err(Error::Missing);
        };
        if t.context.workspace != scope.workspace {
            return Err(Error::Missing);
        }
        if scope.workspace.is_none() {
            let View::Resource(r) = self.read(scope, Query::Resource(id))? else {
                return Err(Error::Missing);
            };
            if !matches!(r.draft.content, zephium_core::resources::ResourceContent::Task{area,..} if area.is_none_or(|space|space==scope.space))
            {
                return Err(Error::Missing);
            }
        }
        Ok(*t)
    }

    pub(super) fn validate_check(&self, scope: Scope, check: &Check) -> Result<Task, Error> {
        let task = self.task(scope, check.task)?;
        let at = &check.watch.at;
        if !self.watches_allowed
            || task.run
            || task.state.closed()
            || !watching::valid_place(&check.watch)
        {
            return Err(Error::Invalid);
        }
        match check.source {
            ReadingSource::Page { card, changed } => {
                let current = self.card(scope, card)?;
                let CardKind::Page(page) = current.kind else {
                    return Err(Error::Invalid);
                };
                if current.changed != changed
                    || !matches!(self.read(scope,Query::Page(page))?,View::Page{url,..} if url==at.url)
                {
                    return Err(Error::Conflict);
                }
            }
            ReadingSource::Piece {
                workflow,
                collection,
            } => {
                let View::Workflow(w) = self.read(scope, Query::Workflow(workflow))? else {
                    return Err(Error::Missing);
                };
                if !w
                    .workflow
                    .collects
                    .iter()
                    .any(|c| c.id == collection && c.at == *at)
                {
                    return Err(Error::Conflict);
                }
            }
        }
        Ok(task)
    }

    fn validate_learning(&self, scope: Scope, learning: &Learning) -> Result<(), Error> {
        if !learning.applies.includes(scope)
            || !safe(&learning.text, 1120)
            || !safe(&learning.source, 8192)
            || learning.links.len() > 16
            || learning.links.iter().collect::<BTreeSet<_>>().len() != learning.links.len()
        {
            return Err(Error::Invalid);
        }
        let View::Knowledge(pages) = self.read(scope, Query::Knowledge)? else {
            return Err(Error::Missing);
        };
        if !learning.links.iter().all(|id| {
            pages
                .iter()
                .any(|p| p.id == *id && p.applies.includes(scope))
        }) {
            return Err(Error::Missing);
        }
        Ok(())
    }

    pub(super) fn propose(
        &mut self,
        scope: Scope,
        proposal: Proposal,
        client: Option<String>,
    ) -> Result<ResourceId, Error> {
        if self.records.proposals.len() >= 256 {
            return Err(Error::Capacity);
        }
        let snapshot = self.snapshot(scope)?;
        if !snapshot.spaces.iter().any(|s| s.id == scope.space) {
            return Err(Error::Missing);
        }
        match &proposal {
            Proposal::Plan(steps) => {
                if scope.workspace.is_none()
                    || client.is_some()
                    || !valid_plan(steps)
                    || steps.iter().any(|s| {
                        !safe(&s.title, 1024)
                            || matches!(s.assignment.doer, Doer::Coding { .. } | Doer::Offered(_))
                    })
                {
                    return Err(Error::Invalid);
                }
            }
            Proposal::Learn(l) => self.validate_learning(scope, l)?,
            Proposal::Watch(start) => {
                self.prepare_watch(scope, start)?;
            }
            Proposal::Check(check) => {
                self.validate_check(scope, check)?;
            }
        }
        // A newer plan for a workspace takes the place of one never started.
        if matches!(proposal, Proposal::Plan(_)) {
            let older = |p: &Pending| p.scope == scope && matches!(p.proposal, Proposal::Plan(_));
            self.records.proposals.retain(|_, p| !older(p));
        }
        let id = ResourceId::generate();
        *self.suggested = true;
        self.records.proposals.insert(
            id,
            Pending {
                created_ms: self.now,
                id,
                scope,
                proposal,
                client,
                revision: snapshot.revision,
            },
        );
        Ok(id)
    }

    fn decide(
        &mut self,
        scope: Scope,
        id: ResourceId,
        allow: bool,
    ) -> Result<Option<Operation>, Error> {
        let pending = self
            .records
            .proposals
            .get(&id)
            .filter(|p| p.scope == scope)
            .ok_or(Error::Missing)?
            .clone();
        *self.suggested = true;
        if scope.workspace.is_some() {
            self.store.record_fact(
                scope,
                WorkFact {
                    doer: None,
                    source: Proof::Decision(id),
                    at_ms: self.now,
                    state: if allow {
                        WorkState::Done
                    } else {
                        WorkState::Cancelled
                    },
                    line: match (&pending.proposal, allow) {
                        (Proposal::Plan(_), true) => "Accepted the plan",
                        (Proposal::Plan(_), false) => "Declined the plan",
                        (Proposal::Learn(_), true) => "Saved a memory",
                        (Proposal::Learn(_), false) => "Declined a memory",
                        (_, true) => "Started watching",
                        (_, false) => "Declined a watch",
                    }
                    .into(),
                },
            )?;
        }
        if !allow {
            self.records.proposals.remove(&id);
            return Ok(None);
        }
        let op = match pending.proposal {
            Proposal::Plan(steps) => self.edit(
                scope,
                pending.revision,
                CanvasEdit::Planner(PlannerEdit::Accept(steps)),
            )?,
            Proposal::Watch(start) => self.start_watch(scope, start, pending.revision)?,
            Proposal::Learn(l) => {
                self.validate_learning(scope, &l)?;
                let client = if pending.client.is_some()
                    && let Owner::OutsideAgent(agent) = l.by
                {
                    Some(agent)
                } else {
                    None
                };
                let op = self.apply(
                    scope,
                    pending.revision,
                    Intent::Learn {
                        text: l.text,
                        source: l.source,
                        learned_by: if client.is_some() { Owner::Agent } else { l.by },
                        applies: l.applies,
                    },
                )?;
                let Some(Change::Learned(key)) = op.changes.first() else {
                    return Err(Error::Unavailable);
                };
                if let Some(agent) = client {
                    self.records.outside_owners.insert(*key, agent);
                }
                self.records.pages.insert(
                    *key,
                    PageDetails {
                        links: l.links,
                        corrected_ms: None,
                    },
                );
                op
            }
            Proposal::Check(check) => {
                let mut task = self.validate_check(scope, &check)?;
                task.context.watch = Some(check.watch.clone());
                let op = self.apply(scope, pending.revision, Intent::SaveTask(Box::new(task)))?;
                let details = self.records.tasks.entry(check.task).or_default();
                details.watching = Some(watching::Watching::new(
                    scope,
                    check.task,
                    watching::Target::Place(check.watch.clone()),
                    watching::HOURLY,
                    self.now,
                ));
                details.check = Some(check);
                details.accepted_ms = self.now;
                op
            }
        };
        self.records.proposals.remove(&id);
        Ok(Some(op))
    }

    pub(super) fn submit(
        &mut self,
        scope: Scope,
        base: Revision,
        edit: CanvasEdit,
    ) -> Result<Operation, Error> {
        match edit {
            CanvasEdit::Planner(PlannerEdit::Approve(id, steps)) => {
                let pending = self
                    .records
                    .proposals
                    .get_mut(&id)
                    .filter(|p| p.scope == scope && matches!(p.proposal, Proposal::Plan(_)))
                    .ok_or(Error::Missing)?;
                pending.proposal = Proposal::Plan(steps);
                self.decide(scope, id, true)?.ok_or(Error::Invalid)
            }
            CanvasEdit::Intent(Intent::SetRun {
                state: TaskState::Done,
                ..
            }) => {
                let op = self.edit(scope, base, edit)?;
                if let Some(id) = op.changes.iter().find_map(|c| match c {
                    Change::Workflow(id) => Some(*id),
                    _ => None,
                }) {
                    let checks = self.records.tasks.values()
                        .filter(|row| !row.watching.as_ref().is_some_and(|w|w.paused))
                        .filter_map(|row|row.check.as_ref())
                        .filter(|c| matches!(c.source, ReadingSource::Piece{workflow,..} if workflow==id))
                        .cloned()
                        .collect::<Vec<_>>();
                    let mut revision = op.revision;
                    for check in checks {
                        // Each matching task has its own receipt. A stale check
                        // cannot roll back a successfully committed board.
                        if let Ok(Some(done)) = self.observe(scope, revision, check, None) {
                            revision = done.revision;
                        }
                    }
                }
                Ok(op)
            }
            CanvasEdit::Intent(Intent::Observe { task, at, value }) => {
                let check = self
                    .records
                    .tasks
                    .get(&task)
                    .and_then(|d| d.check.clone())
                    .ok_or(Error::Missing)?;
                if !check.watch.satisfied(&at, &value) {
                    return Err(Error::Conflict);
                }
                let reading =
                    matches!(check.source, ReadingSource::Page { .. }).then_some((value, self.now));
                self.observe(scope, base, check, reading)?
                    .ok_or(Error::Conflict)
            }
            CanvasEdit::Intent(Intent::Learn { .. }) => Err(Error::Invalid),
            CanvasEdit::Intent(Intent::SaveTask(ref task)) if task.context.watch.is_some() => {
                if task.context.watch != self.task(scope, task.id)?.context.watch {
                    return Err(Error::Invalid);
                }
                self.edit(scope, base, edit)
            }
            _ => self.edit(scope, base, edit),
        }
    }

    fn observe(
        &mut self,
        scope: Scope,
        base: Revision,
        check: Check,
        reading: Option<(Observation, i64)>,
    ) -> Result<Option<Operation>, Error> {
        let task = self.validate_check(scope, &check)?;
        let details = self.records.tasks.get(&check.task).ok_or(Error::Missing)?;
        if details.check.as_ref() != Some(&check)
            || details.watching.as_ref().is_some_and(|w| w.paused)
            || task.context.watch.as_ref() != Some(&check.watch)
        {
            return Err(Error::Conflict);
        }
        let (value, captured_ms, picture, display) = match (&check.source, reading) {
            (ReadingSource::Page { .. }, Some((value, ms))) => (value, ms, None, None),
            (
                ReadingSource::Piece {
                    collection,
                    workflow,
                },
                None,
            ) => {
                let View::Workflow(detail) = self.read(scope, Query::Workflow(*workflow))? else {
                    return Err(Error::Missing);
                };
                let piece = detail
                    .last_good
                    .and_then(|board| {
                        board
                            .pieces
                            .into_iter()
                            .find(|p| p.id == *collection && !p.stale)
                    })
                    .ok_or(Error::Missing)?;
                if !safe(&piece.value, 4096) {
                    return Err(Error::Invalid);
                }
                let value = match check.watch.condition {
                    Condition::Appeared => Observation::Present,
                    Condition::Below(_) => Observation::Number(
                        below_value(&piece.value, &check.watch.at.quote).ok_or(Error::Invalid)?,
                    ),
                    Condition::TextEquals(_) => Observation::Text(piece.value.clone()),
                };
                (
                    value,
                    piece.captured_ms,
                    Some(piece.picture),
                    Some(piece.value),
                )
            }
            _ => return Err(Error::Invalid),
        };
        if captured_ms <= details.accepted_ms
            || captured_ms > self.now
            || details
                .evidence
                .last()
                .is_some_and(|e| captured_ms <= e.captured_ms)
        {
            return Err(Error::Conflict);
        }
        if !check.watch.satisfied(&check.watch.at, &value) {
            return Ok(None);
        }
        if task.repeat.is_some() && task.due.is_some_and(|d| d > self.day) {
            return Ok(None);
        }
        let evidence = Evidence {
            check,
            value,
            captured_ms,
            picture,
            display,
        };
        self.record_evidence(scope, base, evidence).map(Some)
    }

    pub(super) fn record_evidence(
        &mut self,
        scope: Scope,
        base: Revision,
        evidence: Evidence,
    ) -> Result<Operation, Error> {
        let task = evidence.check.task;
        let op = self.apply(
            scope,
            base,
            Intent::Observe {
                task,
                at: evidence.check.watch.at.clone(),
                value: evidence.value.clone(),
            },
        )?;
        let rows = &mut self.records.tasks.entry(task).or_default().evidence;
        if rows.len() >= 100 {
            rows.remove(0);
        }
        rows.push(evidence);
        Ok(op)
    }

    pub(super) fn library(&self, scope: Scope, query: &str) -> Result<Library, Error> {
        if !text(query, 1024) {
            return Err(Error::Invalid);
        }
        let snapshot = self.snapshot(scope)?;
        if !snapshot.spaces.iter().any(|s| s.id == scope.space) {
            return Err(Error::Missing);
        }
        let View::Knowledge(mut pages) = self.read(scope, Query::Knowledge)? else {
            return Err(Error::Missing);
        };
        pages.retain(|p| p.applies.includes(scope) && safe(&p.text, 1120) && safe(&p.source, 8192));
        let ids: BTreeSet<_> = pages.iter().map(|p| p.id).collect();
        let lower = query.to_lowercase();
        let terms: Vec<_> = lower.split_whitespace().take(12).collect();
        pages.sort_by_cached_key(|p| {
            let body = p.text.to_lowercase();
            let hits = terms.iter().filter(|term| body.contains(**term)).count();
            let specificity = match p.applies {
                AppliesTo::Workspace(_) => 2,
                AppliesTo::Space(_) => 1,
                _ => 0,
            };
            std::cmp::Reverse((hits, specificity, p.learned_ms))
        });
        let knowledge = pages
            .into_iter()
            .take(8)
            .map(|page| {
                let mut details = self
                    .records
                    .pages
                    .get(&page.id)
                    .cloned()
                    .unwrap_or_default();
                details.links.retain(|id| ids.contains(id));
                KnowledgePage { page, details }
            })
            .collect();
        let View::Workflows(workflows) = self.read(scope, Query::Workflows)? else {
            return Err(Error::Missing);
        };
        let skills = self
            .records
            .skills
            .iter()
            .filter(|s| s.applies.includes(scope))
            .cloned()
            .collect();
        Ok(Library {
            skills,
            workflows,
            knowledge,
        })
    }
}

impl Worker<'_> {
    fn edit_skill(&mut self, scope: Scope, edit: SkillEdit) -> Result<(), Error> {
        let spaces = self.snapshot(scope)?.spaces;
        if scope.profile != self.records.profile || !spaces.iter().any(|s| s.id == scope.space) {
            return Err(Error::Invalid);
        }
        let skills = &mut self.records.skills;
        let place = |skills: &[Skill], name: &str| {
            let mut all = skills.iter();
            all.position(|s| s.name == name && s.applies.includes(scope))
        };
        match edit {
            SkillEdit::Remove(name) => {
                skills.remove(place(skills, &name).ok_or(Error::Missing)?);
            }
            SkillEdit::Keep {
                was,
                name,
                hint,
                body,
            } => {
                let instructions = format!("{hint}\n{body}");
                let taken = workspace::describe(skills)
                    .iter()
                    .any(|s| s.name.eq_ignore_ascii_case(&name) && was.as_ref() != Some(&s.name));
                if taken
                    || !safe(&name, 128)
                    || name.chars().any(char::is_control)
                    || !safe(&hint, 256)
                    || hint.chars().any(char::is_control)
                    || !safe(&body, 4096)
                    || !safe(&instructions, 4096)
                {
                    return Err(Error::Invalid);
                }
                let there = was.and_then(|was| place(skills, &was));
                match there {
                    Some(at) => (skills[at].name, skills[at].instructions) = (name, instructions),
                    None if skills.len() >= 32 => return Err(Error::Invalid),
                    // One of ours that is changed is kept as theirs from then on.
                    None => skills.push(Skill {
                        name,
                        instructions,
                        applies: AppliesTo::Space(scope.space),
                    }),
                }
            }
        }
        Ok(())
    }
}

impl ProductService {
    pub async fn save_task(
        &self,
        scope: Scope,
        base: Revision,
        task: Task,
        order: i64,
    ) -> Result<Operation, Error> {
        self.on_worker(move |w| {
            let id = task.id;
            if task.context.workspace != scope.workspace || task.run || task.review {
                return Err(Error::Invalid);
            }
            let old = match w.read(scope, Query::Task(id)) {
                Ok(_) => Some(w.task(scope, id)?),
                Err(Error::Missing) => None,
                _ => return Err(Error::Unavailable),
            };
            if task.context.watch.is_some()
                && old.as_ref().and_then(|t| t.context.watch.as_ref())
                    != task.context.watch.as_ref()
            {
                return Err(Error::Invalid);
            }
            let watching = task.context.watch.is_some();
            let op = w.apply(scope, base, Intent::SaveTask(Box::new(task)))?;
            let details = w.records.tasks.entry(id).or_default();
            details.order = order;
            if !watching && details.check.is_some() {
                details.watching = None;
                details.check = None;
            }
            Ok(op)
        })
        .await
    }

    pub async fn ordered_tasks(&self, scope: Scope) -> Result<Vec<(i64, Task)>, Error> {
        self.on_worker(move |w| {
            let mut rows = Vec::new();
            let mut after = None;
            loop {
                let View::Tasks(tasks) = w.read(scope, Query::Tasks { after })? else {
                    return Err(Error::Unavailable);
                };
                let last = tasks.len() < 100;
                after = tasks.last().map(|t| t.id);
                for t in tasks {
                    if t.context.workspace == scope.workspace
                        && (scope.workspace.is_some() || w.task(scope, t.id).is_ok())
                    {
                        rows.push((w.records.tasks.get(&t.id).map_or(0, |r| r.order), t));
                    }
                }
                if last {
                    break;
                }
                if rows.len() > 4096 {
                    return Err(Error::Capacity);
                }
            }
            rows.sort_by_key(|(order, t)| (*order, t.id));
            Ok(rows)
        })
        .await
    }

    pub async fn propose(&self, scope: Scope, proposal: Proposal) -> Result<ResourceId, Error> {
        self.on_worker(move |w| w.propose(scope, proposal, None))
            .await
    }

    pub async fn proposals(&self, scope: Scope) -> Result<Vec<Pending>, Error> {
        self.on_worker(move |w| {
            if let Some(id) = scope.workspace {
                w.read(scope, Query::Workspace(id))?;
            } else {
                w.snapshot(scope)?;
            }
            Ok(w.records
                .proposals
                .values()
                .filter(|p| p.scope == scope)
                .cloned()
                .collect())
        })
        .await
    }

    /// What waits for the person anywhere in their space, not only in the
    /// workspace they look at. Each is decided in the scope it came from.
    pub async fn proposals_in_space(&self, scope: Scope) -> Result<Vec<Pending>, Error> {
        self.on_worker(move |w| {
            if let Some(id) = scope.workspace {
                w.read(scope, Query::Workspace(id))?;
            } else {
                w.snapshot(scope)?;
            }
            Ok(w.records
                .proposals
                .values()
                .filter(|p| p.scope.profile == scope.profile && p.scope.space == scope.space)
                .cloned()
                .collect())
        })
        .await
    }

    /// Something a person says about themselves. It meets the checks a
    /// suggestion meets, and needs no second answer.
    pub async fn remember(&self, scope: Scope, text: String) -> Result<Operation, Error> {
        self.on_worker(move |w| {
            let id = w.propose(
                scope,
                Proposal::Learn(Learning {
                    text,
                    source: TOLD.into(),
                    by: Owner::Person,
                    applies: AppliesTo::Profile,
                    links: vec![],
                }),
                None,
            )?;
            w.decide(scope, id, true)?.ok_or(Error::Unavailable)
        })
        .await
    }

    pub async fn decide(
        &self,
        scope: Scope,
        id: ResourceId,
        allow: bool,
    ) -> Result<Option<Operation>, Error> {
        self.on_worker(move |w| w.decide(scope, id, allow)).await
    }

    /// The page owner revalidates the live document before returning the reading.
    /// None asks the store for the last successful, non-stale piece.
    pub async fn observe(
        &self,
        scope: Scope,
        check: Check,
        reading: Option<(Observation, i64)>,
    ) -> Result<Option<Operation>, Error> {
        self.on_worker(move |w| w.observe(scope, w.snapshot(scope)?.revision, check, reading))
            .await
    }

    pub async fn evidence(&self, scope: Scope, id: ResourceId) -> Result<Vec<Evidence>, Error> {
        self.on_worker(move |w| {
            w.task(scope, id)?;
            Ok(w.records
                .tasks
                .get(&id)
                .map(|r| r.evidence.clone())
                .unwrap_or_default())
        })
        .await
    }

    pub async fn library(&self, scope: Scope, query: String) -> Result<Library, Error> {
        self.on_worker(move |w| w.library(scope, &query)).await
    }

    /// On the writer, so that another window or a different space cannot lose
    /// a skill.
    pub async fn edit_skill(&self, scope: Scope, edit: SkillEdit) -> Result<(), Error> {
        self.on_worker(move |w| w.edit_skill(scope, edit)).await
    }

    pub async fn set_skills(&self, scope: Scope, skills: Vec<Skill>) -> Result<(), Error> {
        self.on_worker(move |w| {
            if scope.profile != w.records.profile
                || skills.len() > 32
                || skills
                    .iter()
                    .any(|s| !safe(&s.name, 128) || !safe(&s.instructions, 4096))
            {
                return Err(Error::Invalid);
            }
            w.records.skills = skills;
            Ok(())
        })
        .await
    }
}

impl Library {
    pub(crate) fn context(&self) -> serde_json::Value {
        let mut budget = 6144;
        let skills = self
            .skills
            .iter()
            .filter_map(|s| {
                let bytes = s.name.len() + s.instructions.len();
                if bytes > budget {
                    return None;
                }
                budget -= bytes;
                Some(serde_json::json!({"name":s.name,"instructions":s.instructions}))
            })
            .collect::<Vec<_>>();
        serde_json::json!({
            "knowledge":self.knowledge.iter().map(|k|&k.page.text).collect::<Vec<_>>(),
            "skills":skills,
            "workflows":self.workflows.iter().take(32).map(|w|&w.command).collect::<Vec<_>>()
        })
    }
}
