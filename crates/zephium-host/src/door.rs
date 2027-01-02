//! Admission and native actions for one profile.
pub(crate) mod presentation;
mod product;
use crate::{
    cards::Profile,
    contract::{Ask, Frame, RunAsk},
};
pub(crate) use product::Product;
use zephium_core::{ids::WindowId, product::*};
use zephium_product::authority::{self, Caller, Decision};

impl Profile {
    pub(crate) fn admit(caller: Caller<'_>, ask: &authority::Ask) -> Decision {
        authority::admit(caller, ask)
    }
}

pub(crate) fn window_id() -> WindowId {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn window(id: WindowId, frame: &Frame, ask: &Ask, clear: Option<FieldPlace>) -> bool {
    if !clear.is_none_or(|place| {
        frame.field(place)
            && matches!(
                ask,
                Ask::Background(_)
                    | Ask::Note { note: None, .. }
                    | Ask::Edit(Intent::Open {
                        origin: Origin::Field,
                        ..
                    })
            )
    }) {
        return false;
    }

    let c = &frame.canvas;
    let has = |id: &CardId| c.bindings.cards.contains_key(id);
    let active = |id: &WorkspaceId| frame.places.active.iter().any(|w| w.id == *id);
    let past = |id: &WorkspaceId| frame.places.days.iter().any(|day| day.workspace == *id);
    let in_scope = match ask {
        Ask::Planner(rev, edit) => {
            *rev <= frame.revision
                && match edit {
                    PlannerEdit::Add(tasks, _) => tasks.iter().all(|t| {
                        t.context
                            .workspace
                            .is_none_or(|id| Some(id) == c.scope.workspace)
                            && t.context.cards.iter().all(has)
                            && t.context.watch.is_none()
                    }),
                    PlannerEdit::Change(_, TaskChange::Workspace(id)) => active(id),
                    _ => true,
                }
        }
        Ask::DropInto(cards, target) => {
            target.window == id
                && frame.places.spaces.iter().any(|s| s.id == target.space)
                && !cards.is_empty()
                && cards.len() <= zephium_core::product::MAX_SELECTION
                && cards.iter().all(has)
        }
        Ask::SidebarScroll(_) => true,
        Ask::DropText(text, bounds, from) => {
            !text.trim().is_empty()
                && text.len() <= 65536
                && bounds.valid()
                && from.as_ref().is_none_or(has)
        }
        Ask::Visible(ids) => ids.len() <= 128 && ids.iter().all(has),
        Ask::ReorderRows(ids, after) => {
            !ids.is_empty()
                && ids.len() <= zephium_core::product::MAX_SELECTION
                && ids.iter().all(|id| c.outline.contains(id))
                && after.is_none_or(|id| c.outline.contains(&id) && !ids.contains(&id))
        }
        Ask::RenameRow(id, name) => {
            c.outline.contains(id) && has(id) && zephium_core::product::bounded(name, 1024)
        }
        Ask::ReorderRow { card, after } => {
            c.outline.contains(card) && after.is_none_or(|id| c.outline.contains(&id))
        }
        Ask::Compare(cards, _) => cards
            .iter()
            .all(|id| has(id) && c.searches.contains_key(id)),
        Ask::KeepNote(id, _) if c.searches.contains_key(id) => has(id),
        Ask::KeepAnswer(id, _) | Ask::KeepNote(id, _) => c
            .run_cards
            .get(id)
            .is_some_and(|c| matches!(c.kind, CardKind::Answer(_))),
        Ask::App(action) => {
            let tile = |id: &ResourceId| frame.places.apps.iter().any(|a| a.id == *id);
            match action {
                AppAction::Make(id) => {
                    has(id) && c.bindings.pages.contains(id) && !c.bindings.anonymous.contains(id)
                }
                AppAction::Keep(id, w, bounds) => {
                    tile(id) && active(w) && bounds.is_none_or(Bounds::valid)
                }
                AppAction::Show(id)
                | AppAction::Home(id)
                | AppAction::Hide(id)
                | AppAction::Close(id)
                | AppAction::Reorder(id, _)
                | AppAction::Mute(id, _)
                | AppAction::Remove(id) => tile(id),
            }
        }
        Ask::Watch(ask) => crate::watching::permitted(frame, ask),
        Ask::Set(_)
        | Ask::ResetSiteZoom(_)
        | Ask::Site(_)
        | Ask::Look(_)
        | Ask::Extension(_)
        | Ask::Download(_)
        | Ask::CheckUpdates => true,
        Ask::History(_) | Ask::Bookmarks(_) | Ask::Bring(_) => true,
        // Only the import itself hands over profiles.
        Ask::Profiles(ask) => !matches!(ask, crate::profiles::ProfileAsk::Publish(_)),
        Ask::Memory(crate::memory::MemoryAsk::Read(scope)) => *scope == c.scope,
        Ask::Memory(_) => true,
        Ask::Run(RunAsk::Workflow(crate::cards::schedules::WorkflowAsk::Start(w))) => {
            frame.attention.workflows.get(&w.id) == Some(w.as_ref())
        }
        Ask::Run(RunAsk::Start(request)) => {
            request
                .selected
                .iter()
                .all(|s| c.bindings.cards.get(&s.card) == Some(&s.changed))
                && request
                    .workflows
                    .iter()
                    .all(|id| frame.attention.workflows.contains_key(id))
        }
        // The talk may have moved on to another workspace since.
        Ask::Run(RunAsk::Keep(said)) => said.scope.profile == c.scope.profile,
        Ask::Run(RunAsk::Answer(card, url, _)) => {
            c.bindings.pages.contains(card) && page_reader::public_target(url)
        }
        // What a run asked them can be answered from wherever they are.
        Ask::Run(RunAsk::Reply(k, reply))
            if (frame.attention.asked.get(&k.run))
                .is_some_and(|(key, asks)| key == k && reply.to.as_ref() == Some(asks)) =>
        {
            true
        }
        Ask::Run(cmd) => cmd.key().is_none_or(|k| {
            k.scope() == c.scope
                && c.run_cards
                    .values()
                    .any(|v| v.kind == CardKind::AgentSession(k.run))
                // What is said in the chat is no work and stands in no list of it.
                && (c.talks.contains(&k.run)
                    || frame.attention.tasks.get(&k.run).is_some_and(|(t, _)| {
                        t.run
                            && matches!(t.context.owner, Owner::Agent | Owner::OutsideAgent(_))
                            && t.context.workspace == c.scope.workspace
                    }))
        }),
        Ask::Edit(Intent::Open {
            origin: Origin::Card(id),
            content: Open::Page { .. },
        }) if c.app(*id).is_some_and(|p| p.open) => true,
        Ask::Edit(intent) => {
            return Profile::admit(
                Caller::Person(id),
                &authority::Ask::Edit {
                    issued: frame.window,
                    intent,
                    facts: &authority::WindowFacts {
                        space: frame.places.space,
                        apps: &frame.places.apps,
                        cards: &c.bindings.cards,
                        pages: &c.bindings.pages,
                        space_shown: &|id| frame.places.spaces.iter().any(|s| s.id == id),
                        active: &|id| active(&id),
                        search: &|id| {
                            matches!(c.card(id).map(|v| &v.kind), Some(CardKind::Search(_)))
                        },
                        known: &|id| frame.attention.facts.contains_key(&id),
                        task: &|id| frame.attention.tasks.get(&id).map(|(task, _)| task),
                    },
                },
            ) == Decision::Allowed
        }
        Ask::AddTask { answer, .. } => c
            .run_cards
            .get(answer)
            .is_some_and(|c| matches!(c.kind, CardKind::Answer(_))),
        Ask::Decide { suggestion, .. } => frame.attention.suggestions.contains_key(suggestion),
        Ask::Draft(place, _) => frame.field(*place),
        Ask::Note { note, .. } => {
            note.is_none_or(|id| c.cards.iter().any(|v| v.kind == CardKind::Note(id)))
        }
        Ask::Position(page, ..) => c.positions.values().any(|v| v.0 == *page),
        Ask::Place(moves) => moves.len() <= MAX_SELECTION && moves.iter().all(|(id, _)| has(id)),
        Ask::Grow(id, _) => has(id),
        // Only from workspaces this window shows in its own space.
        Ask::TakeIn(cards, name) => {
            !cards.is_empty()
                && cards.len() <= MAX_SELECTION
                && zephium_core::product::text(name, 1024)
                && cards.iter().all(|(from, _)| {
                    *from != c.workspace.id
                        && frame.places.active.iter().any(|w| {
                            w.id == *from
                                && w.space == frame.places.space
                                && w.space == c.scope.space
                        })
                })
        }
        Ask::Background(url) => zephium_core::navigation::is_allowed_str(url),
        Ask::Reopen(id, rev) => c.closed.iter().any(|p| (p.card, p.revision) == (*id, *rev)),
        Ask::BringBack(cards) => cards.len() <= MAX_SELECTION,
        Ask::Remove(cards) => {
            cards.len() <= MAX_SELECTION
                && (cards.iter().all(has)
                    || matches!(cards.as_slice(),[id] if c.app(*id).is_some_and(|p|p.open)))
        }
        Ask::Visit(id, changed) => {
            c.bindings.anonymous.contains(id) && c.bindings.cards.get(id) == Some(changed)
        }
        Ask::Enter(w) => {
            active(w)
                || past(w)
                || frame
                    .attention
                    .tasks
                    .values()
                    .any(|(_, ws)| ws.as_ref().is_some_and(|(id, _)| id == w))
        }
        Ask::Peek(w) => active(w) || past(w),
        Ask::Reorder { workspace: w, .. } | Ask::RemoveWorkspace(w) => active(w),
        Ask::RestoreWorkspace(w) => frame.places.removed_workspace == Some(*w),
        Ask::OrderSpace(id, to) => *id == frame.places.space && *to < frame.places.spaces.len(),
        Ask::RemoveSpace(id) => {
            *id != frame.places.space && frame.places.spaces.iter().any(|s| s.id == *id)
        }
        Ask::RestoreSpace(id, rev) => frame
            .places
            .removed_space
            .as_ref()
            .is_some_and(|(s, r, _)| s == id && r == rev),
        Ask::Today(s) => frame.places.spaces.iter().any(|space| space.id == *s),
        Ask::Document(_, _, replace) => {
            replace.is_none_or(|id| frame.canvas.documents.contains_key(&id))
        }
        Ask::Paper(words) => words.len() <= zephium_core::product::MAX_CANVAS_NOTE,
        Ask::Remember(_)
        | Ask::Undo
        | Ask::Redo
        | Ask::GoBackTo(_)
        | Ask::AsItWas(_)
        | Ask::Used(_)
        | Ask::TakeBackRun(_)
        | Ask::External(_)
        | Ask::NewSpace(_) => true,
        Ask::Media(.., from) => from.as_ref().is_none_or(has),
    };
    window_scope(id, frame.window, in_scope)
}

pub(crate) fn window_scope(id: WindowId, issued: WindowId, in_scope: bool) -> bool {
    Profile::admit(
        Caller::Person(id),
        &authority::Ask::Window { issued, in_scope },
    ) == Decision::Allowed
}
impl Frame {
    fn field(&self, place: FieldPlace) -> bool {
        place.workspace == self.canvas.workspace.id
            && place
                .page
                .is_none_or(|id| self.canvas.bindings.pages.contains(&id))
    }
}

/// Seed data is available only in the throwaway gallery and app check.
#[derive(Clone)]
pub struct Fixture(pub(crate) Product);
impl Fixture {
    pub async fn edit(
        &self,
        scope: Scope,
        revision: Revision,
        edit: zephium_product::CanvasEdit,
    ) -> Result<Operation, Error> {
        self.0.edit(scope, revision, edit).await
    }
    pub async fn snapshot(&self, scope: Scope) -> Result<Snapshot, Error> {
        self.0.snapshot(scope).await
    }
    /// What a page looked like when they were on it.
    pub async fn seen(&self, url: String, at: i64, picture: Vec<u8>) -> Result<(), Error> {
        self.0.keep_picture(url, at, picture).await.map(|_| ())
    }
    /// Asks an agent whose answer is known, and waits for it.
    #[cfg(all(debug_assertions, feature = "life-check"))]
    pub async fn asks(&self, scope: Scope, asked: crate::life::Question) -> anyhow::Result<()> {
        crate::life::ask(&self.0, scope, asked).await
    }
    pub async fn propose(
        &self,
        scope: Scope,
        proposal: zephium_product::Proposal,
    ) -> Result<ResourceId, Error> {
        self.0.propose(scope, proposal).await
    }
}

use presentation::{Page, Presentation};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, watch};
use zephium_agentic::SemanticActionProposal;
use zephium_engine::{
    page_reader::{self, PageActFailure, PageRead},
    PageActions, WebviewEngine,
};
use zephium_product::workspace::{Effect, Error as RunError, Key};

use zephium_core::work::runtime::WorkConfirmCategoryV1 as Category;
use zephium_page_assist::{
    actions::Verb,
    steps::{self, StepEffect, StepRequest},
};

pub(crate) fn plan(
    anonymous: bool,
    item: zephium_core::ids::ItemId,
    epoch: u64,
    step: &StepRequest,
) -> Result<(steps::PlannedStep, Effect), RunError> {
    let read = page_reader::planned_read(item, step.read)
        .filter(|r| r.epoch() == epoch)
        .ok_or(RunError::Stale)?;
    let target = match step.target {
        Some(id) => Some(read.reference(id).ok_or(RunError::Invalid)?),
        None => None,
    };
    let plan = steps::plan_for(read.observation(), read.frame(), target, step, anonymous)
        .map_err(|_| RunError::Invalid)?;
    // Only a signed-out page can offer uncommitted changes without a question.
    let effect = match plan.resolved.effect {
        StepEffect::Read | StepEffect::Draft if anonymous => Effect::Local,
        StepEffect::Read if step.verb == Verb::Scroll => Effect::Local,
        StepEffect::Commit(Category::Communication)
            if plan
                .resolved
                .label
                .split(|c: char| !c.is_alphabetic())
                .any(|word| {
                    word.eq_ignore_ascii_case("publish") || word.eq_ignore_ascii_case("post")
                }) =>
        {
            Effect::Publish
        }
        StepEffect::Commit(Category::Communication) => Effect::Send,
        StepEffect::Commit(Category::Destructive) => Effect::Delete,
        StepEffect::Commit(Category::Purchase) => Effect::Pay,
        _ => Effect::Irreversible,
    };
    Ok((plan, effect))
}
pub(crate) struct Native {
    pages: Presentation,
    actions: PageActions,
}
pub(crate) struct Offered {
    pub key: Key,
    pub card: CardId,
    pub changed: Option<Revision>,
    pub page: Page,
    /// The address a person or the model was shown. None where the document
    /// that was just read is enough: a page may give itself another address
    /// than its card has, and its cookies are refused all the same.
    pub url: Option<String>,
    pub issued: Instant,
    pub effect: Effect,
    pub approved: bool,
    pub cancel: watch::Receiver<bool>,
}

impl Native {
    pub(crate) fn for_profile(&self, pages: Presentation) -> Self {
        Self {
            pages,
            actions: self.actions.clone(),
        }
    }
    pub(crate) fn new(engine: &mut WebviewEngine, pages: Presentation) -> Self {
        Self {
            actions: engine.page_actions(),
            pages,
        }
    }

    pub(crate) async fn agent(
        &self,
        offer: Offered,
        read: &PageRead,
        proposal: SemanticActionProposal,
    ) -> Result<(), RunError> {
        let Offered {
            key,
            card,
            changed,
            page,
            url,
            issued,
            effect,
            approved,
            cancel,
        } = offer;
        if Profile::admit(
            Caller::Agent(key),
            &authority::Ask::Act {
                owner: key.run,
                effect,
                approved,
            },
        ) != Decision::Allowed
        {
            return Err(RunError::Invalid);
        }
        let pages = self.pages.clone();
        let valid = move || {
            !*cancel.borrow()
                && cancel.has_changed().is_ok()
                && pages.current(
                    key.scope(),
                    card,
                    changed,
                    page,
                    issued.elapsed(),
                    match &url {
                        Some(url) => page_reader::matches_document(page.item, page.epoch, url),
                        None => page_reader::same_document(page.item, page.epoch),
                    },
                )
        };
        if read.epoch() != page.epoch || !valid() || !read.guard_action(valid) {
            return Err(RunError::Stale);
        }
        self.act(page, read, proposal).await
    }

    /// A plain refusal of cookies on a page that a run opened for itself, that
    /// nobody sees and that is gone once it was read. Nothing else is pressed
    /// there, and nothing any more once `there` is dropped.
    pub(crate) async fn unseen(
        &self,
        key: Key,
        tab: zephium_core::ids::ItemId,
        there: watch::Receiver<bool>,
        read: &PageRead,
        refusal: steps::PlannedStep,
    ) -> Result<(), RunError> {
        let harmless = matches!(refusal.resolved.effect, StepEffect::Read);
        let allowed = Profile::admit(
            Caller::Agent(key),
            &authority::Ask::Act {
                owner: key.run,
                effect: Effect::Local,
                approved: false,
            },
        ) == Decision::Allowed;
        let epoch = read.epoch();
        let valid = move || there.has_changed().is_ok() && page_reader::same_document(tab, epoch);
        if !harmless || !allowed {
            return Err(RunError::Invalid);
        }
        if !valid() || !read.guard_action(valid) {
            return Err(RunError::Stale);
        }
        let page = Page {
            item: tab,
            epoch,
            serial: 0,
            anonymous: true,
        };
        self.act(page, read, refusal.proposal).await
    }

    /// What the person pressed for themselves, on the page before them. It
    /// only ever drafts.
    pub(crate) async fn person(
        &self,
        scope: Scope,
        card: CardId,
        page: Page,
        url: String,
        read: &PageRead,
        proposal: SemanticActionProposal,
    ) -> Result<(), RunError> {
        let (pages, issued) = (self.pages.clone(), Instant::now());
        let valid = move || {
            pages.current(
                scope,
                card,
                None,
                page,
                issued.elapsed(),
                page_reader::matches_document(page.item, page.epoch, &url),
            )
        };
        if read.epoch() != page.epoch || !valid() || !read.guard_action(valid) {
            return Err(RunError::Missing);
        }
        self.act(page, read, proposal).await
    }

    async fn act(
        &self,
        page: Page,
        read: &PageRead,
        proposal: SemanticActionProposal,
    ) -> Result<(), RunError> {
        let (tx, rx) = oneshot::channel();
        self.actions
            .page_act(page.item, page.epoch, read.id(), proposal, move |r| {
                let _ = tx.send(r);
            });
        match tokio::time::timeout(Duration::from_secs(12), rx).await {
            Ok(Ok(Ok(()))) => Ok(()),
            Ok(Ok(Err(PageActFailure::Refused | PageActFailure::Unsuitable))) => {
                Err(RunError::Invalid)
            }
            _ => Err(RunError::Unknown),
        }
    }
}

use zephium_workflows::{Error as FlowError, Reason, Shown};

impl zephium_workflows::Actions for Native {
    fn pin(&self, scope: Scope, workflow: ResourceId, at: &PagePlace) -> Option<Shown> {
        let (card, changed, page) = {
            let state = self.pages.0.lock().ok()?;
            if !state.active || state.window.scope != Some(scope) {
                return None;
            }
            let mut matching = state.shown.iter().filter(|(_, p)| {
                !p.anonymous && page_reader::matches_document(p.item, p.epoch, &at.url)
            });
            let (&card, &page) = matching.next()?;
            if matching.next().is_some() {
                return None;
            }
            (card, *state.window.cards.get(&card)?, page)
        };
        let pages = self.pages.clone();
        let issued = Instant::now();
        let url = at.url.clone();
        Some(Shown {
            workflow,
            item: page.item,
            epoch: page.epoch,
            valid: Box::new(move || {
                pages.current(
                    scope,
                    card,
                    Some(changed),
                    page,
                    issued.elapsed(),
                    page_reader::matches_document(page.item, page.epoch, &url),
                )
            }),
        })
    }

    fn press(
        &self,
        shown: Shown,
        read: u64,
        passage: u16,
        cancel: watch::Receiver<bool>,
        done: oneshot::Sender<Result<(), FlowError>>,
    ) {
        let step = StepRequest {
            verb: Verb::Click,
            read,
            target: Some(passage),
            direction: None,
            value: None,
        };
        let Ok((plan, effect)) = plan(false, shown.item, shown.epoch, &step) else {
            let _ = done.send(Err(Reason::ButtonChanged.into()));
            return;
        };
        let proposal = plan.proposal;
        // The workflow driver only transfers the pinned page on AllowOnce.
        let valid = move || {
            Profile::admit(
                Caller::Workflow(shown.workflow),
                &authority::Ask::Step {
                    workflow: shown.workflow,
                    effect,
                    approved: true,
                },
            ) == Decision::Allowed
                && !*cancel.borrow()
                && cancel.has_changed().is_ok()
                && (shown.valid)()
        };
        if !valid()
            || !page_reader::planned_read(shown.item, read)
                .is_some_and(|p| p.epoch() == shown.epoch && p.guard_action(valid))
        {
            let _ = done.send(Err(Reason::DocumentChanged.into()));
            return;
        }
        self.actions
            .page_act(shown.item, shown.epoch, read, proposal, move |result| {
                let _ = done.send(match result {
                    Ok(())
                        if matches!(
                            effect,
                            Effect::Send | Effect::Pay | Effect::Delete | Effect::Publish
                        ) =>
                    {
                        Err(FlowError::IncompleteReceipt)
                    }
                    Ok(()) => Ok(()),
                    Err(PageActFailure::Refused | PageActFailure::Unsuitable) => {
                        Err(Reason::ButtonChanged.into())
                    }
                    _ => Err(FlowError::IncompleteReceipt),
                });
            });
    }
}
