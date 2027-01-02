//! A writing ticket is never replaced. A retry yields to newer typing.
use super::*;
use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard},
};
use tokio::sync::Notify;

pub(super) struct Command {
    pub scope: Scope,
    pub base: Option<Revision>,
    pub ask: Ask,
    pub clear: Option<FieldPlace>,
    pending: Pending,
    reply: oneshot::Sender<Outcome>,
}
#[derive(Default)]
struct State {
    serial: u64,
    revision: Revision,
    edits: VecDeque<Command>,
    writing: Option<Pending>,
    running: Vec<Pending>,
    rejected: Vec<(Scope, Pending, Ask)>,
    failures: u32,
    refused: bool,
    draining: bool,
    settings: usize,
    last_note: Option<(ResourceId, Revision)>,
    closed: bool,
}
#[derive(Clone)]
pub(super) struct Queue {
    pub id: zephium_core::ids::WindowId,
    pub windows: watch::Sender<Vec<(zephium_core::ids::WindowId, Scope)>>,
    pub runs: watch::Sender<Arc<RunsView>>,
    pub prompts: watch::Sender<Arc<Prompts>>,
    pub pages: watch::Sender<Arc<PagesView>>,
    state: Arc<Mutex<State>>,
    wake: Arc<Notify>,
    pub changed: watch::Sender<u64>,
    pending: watch::Sender<Arc<PendingView>>,
}
impl Ask {
    fn target(&self, scope: Scope) -> Target {
        match self {
            ask if services::Services::owns(ask) => Target::Profile,
            Self::Draft(place, _) => Target::Draft(*place),
            Self::Position(id, ..) => Target::Page(*id),
            Self::Note { note: Some(id), .. } => Target::Note(*id),
            Self::Place(moves) => Target::Cards(moves.iter().map(|m| m.0).collect()),
            Self::TakeIn(cards, _) => Target::Cards(cards.iter().map(|c| c.1).collect()),
            Self::Visit(id, _)
            | Self::Grow(id, _)
            | Self::Edit(Intent::PageChanged { card: id, .. } | Intent::SetOpen(id, _)) => {
                Target::Cards(Arc::new([*id]))
            }
            Self::Remove(ids)
            | Self::Edit(Intent::Move { cards: ids, .. } | Intent::Split { cards: ids, .. }) => {
                Target::Cards(ids.as_slice().into())
            }
            Self::Edit(Intent::SaveSpace(s)) => Target::Space(s.id),
            Self::Edit(Intent::Camera(_)) => {
                scope.workspace.map_or(Target::Profile, Target::Camera)
            }
            Self::Enter(w)
            | Self::Peek(w)
            | Self::Reorder { workspace: w, .. }
            | Self::RemoveWorkspace(w)
            | Self::RestoreWorkspace(w) => Target::Workspace(*w),
            Self::Today(s) => Target::Space(*s),
            _ => scope.workspace.map_or(Target::Profile, Target::Workspace),
        }
    }
    pub(super) fn replaceable(&self) -> bool {
        matches!(
            self,
            Self::Draft(..)
                | Self::Position(..)
                | Self::Place(_)
                | Self::Grow(..)
                | Self::Note { note: Some(_), .. }
                | Self::Edit(Intent::Camera(_) | Intent::PageChanged { .. })
        )
    }
    pub(super) fn retryable(&self) -> bool {
        self.replaceable()
            || matches!(
                self,
                Self::Planner(..)
                    | Self::Note { .. }
                    | Self::KeepNote(..)
                    | Self::Compare(..)
                    | Self::Remove(_)
                    | Self::Undo
                    | Self::Redo
                    | Self::GoBackTo(_)
                    | Self::TakeBackRun(_)
                    | Self::TakeIn(..)
                    | Self::BringBack(_)
                    | Self::Reorder { .. }
                    | Self::RemoveWorkspace(_)
                    | Self::RestoreWorkspace(_)
                    | Self::NewSpace(_)
                    | Self::External(_)
                    | Self::Decide { .. }
                    | Self::Watch(_)
                    | Self::Remember(_)
                    | Self::Edit(
                        Intent::Open {
                            origin: Origin::Field,
                            ..
                        } | Intent::RenameWorkspace(_)
                            | Intent::SaveSpace(_)
                            | Intent::CreateWorkspace(_)
                            | Intent::Move { .. }
                            | Intent::Split { .. }
                            | Intent::SetOpen(..)
                            | Intent::SaveTask(_)
                            | Intent::Complete(_)
                            | Intent::Reviewed(_)
                    )
            )
    }
    fn written(&self) -> bool {
        matches!(
            self,
            Self::Note { note: Some(_), .. }
                | Self::Draft(..)
                | Self::Edit(Intent::RenameWorkspace(_) | Intent::SaveSpace(_))
        )
    }
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Draft(a, _), Self::Draft(b, _)) => a == b,
            (Self::Position(a, url, _), Self::Position(b, other, _)) => a == b && url == other,
            (Self::Place(a), Self::Place(b)) => a.iter().map(|v| v.0).eq(b.iter().map(|v| v.0)),
            (Self::Grow(a, _), Self::Grow(b, _)) => a == b,
            (Self::Note { note: Some(a), .. }, Self::Note { note: Some(b), .. }) => a == b,
            (Self::Edit(a), Self::Edit(b)) => match (a, b) {
                (Intent::PageChanged { card: a, .. }, Intent::PageChanged { card: b, .. }) => {
                    a == b
                }
                (Intent::Camera(_), Intent::Camera(_))
                | (Intent::RenameWorkspace(_), Intent::RenameWorkspace(_)) => true,
                (Intent::SaveSpace(a), Intent::SaveSpace(b)) => a.id == b.id,
                _ => false,
            },
            _ => false,
        }
    }
}
impl Queue {
    pub fn new(revision: Revision) -> Self {
        Self {
            id: crate::door::window_id(),
            windows: watch::channel(Vec::new()).0,
            state: Arc::new(Mutex::new(State {
                revision,
                ..Default::default()
            })),
            runs: watch::channel(Arc::default()).0,
            prompts: watch::channel(Arc::default()).0,
            pages: watch::channel(Arc::default()).0,
            wake: Default::default(),
            changed: watch::channel(0).0,
            pending: watch::channel(Arc::new(PendingView {
                revision,
                ..Default::default()
            }))
            .0,
        }
    }
    pub fn pending(&self) -> Feed<PendingView> {
        self.pending.subscribe()
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn revision(&self) -> Revision {
        self.lock().revision
    }
    pub(super) fn publish_prompts(
        &self,
        canvas: &Feed<CanvasView>,
        mut entries: Vec<crate::cards::Prompt>,
    ) {
        let _guard = self.lock();
        let current = canvas.borrow();
        entries.retain(|p| current.bindings.pages.contains(&p.card));
        self.prompts.send_modify(|old| {
            *old = Arc::new(Prompts {
                revision: old.revision.wrapping_add(1),
                entries,
            })
        });
        self.signal();
    }
    pub(super) fn publish_pages(
        &self,
        canvas: &Feed<CanvasView>,
        scope: Scope,
        cards: std::collections::HashMap<CardId, Arc<PageState>>,
    ) {
        let _guard = self.lock();
        if canvas.borrow().scope != scope {
            return;
        }
        if self.pages.send_if_modified(|old| {
            if old.cards == cards {
                return false;
            }
            *old = Arc::new(PagesView {
                revision: old.revision.wrapping_add(1),
                cards,
            });
            true
        }) {
            self.signal();
        }
    }
    pub fn frame(&self, feeds: &Feeds) -> Arc<Frame> {
        self.frame_with(feeds, || {})
    }
    pub fn frame_with(&self, feeds: &Feeds, poll: impl FnOnce()) -> Arc<Frame> {
        let q = self.lock();
        poll();
        Arc::new(Frame {
            window: self.id,
            settings: feeds.settings.borrow().clone(),
            levels: feeds.levels.borrow().clone(),
            lists: feeds.lists.borrow().clone(),
            sites: feeds.sites.borrow().clone(),
            looks: feeds.looks.borrow().clone(),
            extensions: feeds.extensions.borrow().clone(),
            downloads: feeds.downloads.borrow().clone(),
            credentials: feeds.credentials.borrow().clone(),
            passwords: feeds.passwords.borrow().clone(),
            updates: feeds.updates.borrow().clone(),
            prompts: feeds.prompts.borrow().clone(),
            history: feeds.history.borrow().clone(),
            bookmarks: feeds.bookmarks.borrow().clone(),
            profiles: feeds.profiles.borrow().clone(),
            bringing: feeds.bringing.borrow().clone(),
            memory: feeds.memory.borrow().clone(),

            runs: feeds.runs.borrow().clone(),
            pages: feeds.pages.borrow().clone(),
            revision: q.revision,
            places: feeds.places.borrow().clone(),
            canvas: feeds.canvas.borrow().clone(),
            attention: feeds.attention.borrow().clone(),
            pending: feeds.pending.borrow().clone(),
        })
    }
    pub fn publish(&self, revision: Revision, f: impl FnOnce()) {
        let mut q = self.lock();
        f();
        q.revision = revision;
        self.signal();
    }
    pub(super) fn signal(&self) {
        self.changed.send_modify(|n| *n = n.wrapping_add(1));
    }
    fn update(&self, q: &State) {
        let warning = if q.refused || !q.rejected.is_empty() {
            Some("Some changes couldn’t be saved")
        } else if q.failures > 0 {
            Some("Changes aren’t saved yet. Retrying…")
        } else {
            None
        };
        let entries = q
            .writing
            .iter()
            .chain(q.running.iter())
            .chain(q.edits.iter().map(|e| &e.pending))
            .chain(q.rejected.iter().map(|e| &e.1))
            .cloned()
            .collect();
        let value = PendingView {
            revision: q.revision,
            entries,
            warning,
        };
        self.pending.send_if_modified(|old| {
            if **old == value {
                false
            } else {
                *old = Arc::new(value);
                true
            }
        });
        self.signal();
    }
    pub fn text(&self, scope: Scope, id: ResourceId) -> Option<ropey::Rope> {
        let q = self.lock();
        q.edits
            .iter()
            .rev()
            .map(|e| (e.scope, &e.ask))
            .chain(q.rejected.iter().map(|e| (e.0, &e.2)))
            .find_map(|(s, a)| match a {
                Ask::Note {
                    note: Some(n),
                    text,
                } if *n == id && s == scope => Some(text.clone()),
                _ => None,
            })
    }
    pub(super) fn begin_drain(&self) {
        self.lock().draining = true;
        self.wake.notify_one();
    }

    pub(super) fn failed_save(&self) {
        let mut q = self.lock();
        q.refused = true;
        self.update(&q);
    }

    /// Only the close operation can submit continuations now. Check the
    /// original scope and the current grant again for each one.
    async fn save_final(&self, feeds: &Feeds, scope: Scope, ask: Ask) -> Result<Done> {
        let frame = self.frame(feeds);
        if frame.canvas.scope != scope || !crate::door::window(self.id, &frame, &ask, None) {
            return Err(Error::Missing);
        }
        let base = match &ask {
            Ask::Planner(revision, _) => Some(*revision),
            _ => None,
        };
        let request = self.push(scope, base, ask, None, true);
        match request.settled.await {
            Ok(Outcome::Done(done)) => Ok(done),
            _ => Err(Error::Unavailable),
        }
    }

    pub(super) async fn finish_edits(
        &self,
        feeds: &Feeds,
        scope: Scope,
        requests: Vec<Asked>,
        mut tasks: FinalTasks,
    ) -> Result<Option<(Scope, CardId)>> {
        let mut created = None;
        let mut visiting = None;
        let mut last_plan = Revision::default();
        let mut failed = false;
        for request in requests {
            let starting = tasks
                .starting
                .take_if(|(ticket, _)| *ticket == request.ticket);
            if request.on_close.is_none() && starting.is_none() {
                continue;
            }
            let done = match request.settled.await {
                Ok(Outcome::Done(done)) => done,
                // The queue already holds the newer value for this same key.
                Ok(Outcome::Refused(Refusal::Superseded)) => continue,
                _ => {
                    failed = true;
                    continue;
                }
            };
            if let Some((_, task)) = starting {
                if let Some(key) = done.run.filter(|key| key.scope() == scope) {
                    tasks
                        .waiting
                        .push((done.revision, PlannerEdit::LinkRun(task, key.run)));
                } else {
                    failed = true;
                }
            }
            match request.on_close {
                Some(OnClose::Plan) => last_plan = done.revision,
                Some(OnClose::Visit(id)) => visiting = Some((done.workspace, id)),
                Some(OnClose::Create) => match done.card {
                    Some(id) => created = Some((done.workspace, id)),
                    None => failed = true,
                },
                _ => {}
            }
        }
        for (base, edit) in tasks.waiting {
            let ask = Ask::Planner(base.max(last_plan), edit);
            match self.save_final(feeds, scope, ask).await {
                Ok(done) => last_plan = done.revision,
                Err(_) => failed = true,
            }
        }
        // A visit can be the follow-up to an earlier launch whose creation
        // the shell already consumed. The newest unconsumed launch wins.
        let mut saved = None;
        if let Some((workspace, id)) = created.or(visiting) {
            let frame = self.frame(feeds);
            let scope = frame.canvas.scope;
            if scope.workspace != workspace || !frame.canvas.addresses.contains_key(&id) {
                return Err(Error::Missing);
            }
            // Match open_card: an external launch starts anonymous. Only a
            // foreground request is permission to visit it in this profile.
            if !frame.canvas.documents.contains_key(&id)
                && frame.canvas.bindings.anonymous.contains(&id)
            {
                let changed = *frame.canvas.bindings.cards.get(&id).ok_or(Error::Missing)?;
                self.save_final(feeds, scope, Ask::Visit(id, changed))
                    .await?;
            }
            self.save_final(feeds, scope, Ask::Edit(Intent::SetOpen(id, true)))
                .await?;
            saved = Some((scope, id));
        }
        if failed || tasks.starting.is_some() {
            Err(Error::Unavailable)
        } else {
            Ok(saved)
        }
    }

    pub(super) fn refuse_after_seal(&self) -> Asked {
        let mut q = self.lock();
        q.serial += 1;
        q.refused = true;
        let (reply, settled) = oneshot::channel();
        let _ = reply.send(Outcome::Failed(Error::Unavailable));
        self.update(&q);
        Asked {
            ticket: Ticket(q.serial),
            settled,
            on_close: None,
        }
    }

    pub fn push(
        &self,
        scope: Scope,
        base: Option<Revision>,
        ask: Ask,
        clear: Option<FieldPlace>,
        allowed: bool,
    ) -> Asked {
        let (reply, settled) = oneshot::channel();
        let mut q = self.lock();
        q.serial += 1;
        let ticket = Ticket(q.serial);
        let on_close = match &ask {
            Ask::External(crate::launch::Target::Page(_))
            | Ask::App(AppAction::Show(_) | AppAction::Home(_))
            | Ask::Edit(Intent::Open {
                origin: Origin::Field,
                content: Open::Page { .. } | Open::Extension { .. },
            }) => Some(OnClose::Create),
            Ask::External(_)
            | Ask::Draft(..)
            | Ask::Note { .. }
            | Ask::Paper(_)
            | Ask::Set(_)
            | Ask::Remove(_)
            | Ask::Place(_)
            | Ask::Grow(..)
            | Ask::SidebarScroll(_)
            | Ask::AddTask { .. }
            | Ask::Run(
                RunAsk::Adjust(..) | RunAsk::Hand(..) | RunAsk::Road(..) | RunAsk::Keep(_),
            ) => Some(OnClose::Save),
            Ask::Planner(..) => Some(OnClose::Plan),
            Ask::Visit(id, _) | Ask::Reopen(id, _) => Some(OnClose::Visit(*id)),
            Ask::Edit(Intent::SetOpen(id, open)) => Some(OnClose::State(*id, *open)),
            Ask::Edit(_) => Some(OnClose::Save),
            _ => None,
        };
        let asked = Asked {
            ticket,
            settled,
            on_close,
        };
        if !allowed || q.closed {
            if q.closed || q.draining {
                q.refused = true;
            }
            let outcome = if !allowed {
                Outcome::Refused(Refusal::Scope)
            } else {
                Outcome::Failed(Error::Unavailable)
            };
            let _ = reply.send(outcome);
            self.update(&q);
            return asked;
        }
        // A receipt can beat the next frame and the next keystroke.
        let base = match (&ask, q.last_note) {
            (Ask::Note { note: Some(id), .. }, Some((prior, revision))) if prior == *id => {
                base.map(|v| v.max(revision))
            }
            _ => base,
        };
        q.rejected.retain(|(s, _, a)| *s != scope || !ask.same(a));
        if ask.replaceable()
            && let Some(i) = q
                .edits
                .iter()
                .enumerate()
                .rev()
                .take_while(|(_, e)| e.scope == scope && e.ask.replaceable())
                .find_map(|(i, e)| ask.same(&e.ask).then_some(i))
            && let Some(old) = q.edits.remove(i)
        {
            let _ = old.reply.send(Outcome::Refused(Refusal::Superseded));
        }
        let count = q.edits.len() + q.rejected.len();
        if count >= MAX_SELECTION + MAX_FIELD_DRAFTS
            || count >= MAX_SELECTION && !ask.written()
            || q.edits.len() >= 256 && !ask.retryable()
        {
            q.refused |= !matches!(ask, Ask::Peek(_));
            let _ = reply.send(Outcome::Refused(Refusal::Busy));
        } else {
            let pending = Pending {
                ticket,
                target: ask.target(scope),
                state: PendingState::Queued,
            };
            q.edits.push_back(Command {
                scope,
                base,
                ask,
                clear,
                pending,
                reply,
            });
            self.wake.notify_one();
        }
        self.update(&q);
        asked
    }
    pub async fn next(&self) -> Option<Command> {
        loop {
            {
                let mut q = self.lock();
                if let Some(mut cmd) = q.edits.pop_front() {
                    cmd.pending.state = PendingState::Writing;
                    q.writing = Some(cmd.pending.clone());
                    self.update(&q);
                    return Some(cmd);
                }
                if q.closed {
                    return None;
                }
            }
            self.wake.notified().await;
        }
    }
    pub fn retry(&self, mut cmd: Command, error: Error) -> Option<Command> {
        let mut q = self.lock();
        q.failures = q.failures.saturating_add(1);
        if cmd.ask.replaceable()
            && q.edits
                .iter()
                .take_while(|e| e.scope == cmd.scope && e.ask.replaceable())
                .any(|e| e.ask.same(&cmd.ask))
        {
            q.writing = None;
            q.failures = 0;
            let _ = cmd.reply.send(Outcome::Refused(Refusal::Superseded));
        } else if (error == Error::Conflict && q.failures > 3) || (q.draining && q.failures > 2) {
            return Some(cmd);
        } else {
            q.writing = None;
            cmd.pending.state = PendingState::Failed(error);
            q.edits.push_front(cmd);
        }
        self.update(&q);
        None
    }
    pub fn start_run(&self, ask: &Ask) {
        let mut q = self.lock();
        if let Some(p) = q.writing.take() {
            q.settings += usize::from(matches!(ask, Ask::Set(_)));
            q.running.push(p);
            if q.draining {
                self.signal();
            }
        }
    }
    pub fn finish_run(&self, cmd: Command, outcome: Outcome) {
        let mut q = self.lock();
        if matches!(cmd.ask, Ask::Set(_)) {
            q.settings -= 1;
            q.refused |= q.draining && !matches!(outcome, Outcome::Done(_));
        }
        q.running.retain(|p| p.ticket != cmd.pending.ticket);
        let _ = cmd.reply.send(outcome);
        self.update(&q);
    }
    pub fn complete(&self, cmd: Command, outcome: Outcome) {
        self.complete_with(cmd, outcome, || None);
    }
    pub fn complete_with(
        &self,
        cmd: Command,
        outcome: Outcome,
        publish: impl FnOnce() -> Option<Revision>,
    ) {
        let mut q = self.lock();
        if let Some(revision) = publish() {
            q.revision = revision;
        }
        q.writing = None;
        q.failures = 0;
        if let Outcome::Done(done) = &outcome {
            if let Ask::Note { note: Some(id), .. } = cmd.ask {
                q.last_note = Some((id, done.revision));
            }
            // Ordered renames in this queue build on each other. A different
            // writer's intervening change still conflicts at the store.
            if cmd.base.is_some() {
                for next in &mut q.edits {
                    if next.scope == cmd.scope && next.ask.same(&cmd.ask) {
                        next.base = Some(done.revision);
                    }
                }
            }
            if let Some(place) = cmd.clear {
                q.serial += 1;
                let pending = Pending {
                    ticket: Ticket(q.serial),
                    target: Target::Draft(place),
                    state: PendingState::Queued,
                };
                q.edits.push_front(Command {
                    scope: cmd.scope,
                    base: None,
                    ask: Ask::Draft(place, String::new()),
                    clear: None,
                    pending,
                    reply: oneshot::channel().0,
                });
            }
        } else {
            let gone = matches!(outcome, Outcome::Failed(Error::Missing));
            if !gone && cmd.ask.written() {
                if !q
                    .edits
                    .iter()
                    .any(|e| e.scope == cmd.scope && e.ask.same(&cmd.ask))
                {
                    let error = match &outcome {
                        Outcome::Failed(e) => *e,
                        Outcome::Refused(Refusal::Stale) => Error::Conflict,
                        _ => Error::Invalid,
                    };
                    q.rejected.push((
                        cmd.scope,
                        Pending {
                            state: PendingState::Failed(error),
                            ..cmd.pending
                        },
                        cmd.ask,
                    ));
                }
            } else {
                // That something was seen which has nothing to show any more
                // is no edit that is lost.
                let asks_nothing = matches!(cmd.ask, Ask::Peek(_) | Ask::Edit(Intent::Reviewed(_)));
                q.refused |= q.draining && !asks_nothing;
            }
        }
        self.update(&q);
        let _ = cmd.reply.send(outcome);
        self.signal();
    }
    pub fn retry_refresh(&self) -> bool {
        let mut q = self.lock();
        if q.draining {
            return false;
        }
        q.failures = q.failures.saturating_add(1);
        self.update(&q);
        true
    }
    pub fn refreshed(&self) {
        let mut q = self.lock();
        q.failures = 0;
        self.update(&q);
    }
    pub async fn pause(&self) {
        let n = self.lock().failures;
        if n > 0 {
            tokio::select! {
                _=tokio::time::sleep(Duration::from_millis(100<<n.min(5)))=>{},
                _=self.wake.notified()=>{},
            }
        }
    }
    pub fn rejected_notes(&self) -> Vec<(Scope, ropey::Rope)> {
        self.lock()
            .rejected
            .iter()
            .filter_map(|(scope, _, ask)| match ask {
                Ask::Note { text, .. } => Some((*scope, text.clone())),
                _ => None,
            })
            .collect()
    }
    pub async fn save(&self) -> bool {
        let mut changed = self.changed.subscribe();
        self.begin_drain();
        loop {
            {
                let q = self.lock();
                if q.closed || (q.edits.is_empty() && q.writing.is_none() && q.settings == 0) {
                    return !q.refused && q.rejected.is_empty() && !q.closed;
                }
            }
            if changed.changed().await.is_err() {
                return false;
            }
        }
    }
    pub fn close(&self) {
        let mut q = self.lock();
        q.draining = true;
        q.closed = true;
        q.failures = 0;
        self.wake.notify_one();
    }
    pub fn disconnect(&self) {
        let mut q = self.lock();
        if q.closed && q.edits.is_empty() && q.writing.is_none() {
            return;
        }
        q.closed = true;
        q.refused = true;
        q.writing = None;
        for cmd in q.edits.drain(..) {
            let _ = cmd.reply.send(Outcome::Failed(Error::Unavailable));
        }
        self.update(&q);
    }
    pub fn clean(&self) -> bool {
        let q = self.lock();
        !q.refused
            && q.running.is_empty()
            && q.rejected.is_empty()
            && q.edits.is_empty()
            && q.writing.is_none()
    }
}

impl Queue {
    pub fn locate(&self, scope: Scope, focused: bool) {
        self.windows.send_if_modified(|windows| {
            if let Some(i) = windows.iter().position(|(id, _)| *id == self.id) {
                if !focused || i + 1 == windows.len() {
                    if windows[i].1 == scope {
                        return false;
                    }
                    windows[i].1 = scope;
                    return true;
                }
                windows.remove(i);
            }
            windows.push((self.id, scope));
            true
        });
    }
    pub fn retire(&self) {
        self.windows.send_if_modified(|windows| {
            let before = windows.len();
            windows.retain(|(id, _)| *id != self.id);
            before != windows.len()
        });
    }
    pub fn receives(&self, scope: Scope) -> bool {
        let windows = self.windows.borrow();
        windows
            .iter()
            .rev()
            .find(|(_, s)| *s == scope)
            .or_else(|| windows.last())
            .is_none_or(|(id, _)| *id == self.id)
    }
    pub fn project_runs(&self, scope: Scope, runs: &RunsView) {
        let mut entries = runs.scoped(scope);
        entries
            .waiting
            .retain(|(key, _)| self.receives(key.scope()));
        if self.runs.send_if_modified(|old| {
            let same = match (&old.workflow, &entries.workflow) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            if same
                && old.active == entries.active
                && old.waiting == entries.waiting
                && old.entries.len() == entries.entries.len()
                && old
                    .entries
                    .iter()
                    .all(|(id, r)| entries.entries.get(id).is_some_and(|n| Arc::ptr_eq(r, n)))
            {
                return false;
            }
            *old = Arc::new(entries);
            true
        }) {
            self.signal();
        }
    }
}
