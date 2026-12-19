use super::*;
use zephium_core::product as p;

pub(super) struct Worker {
    service: Product,
    sidebar: SpaceId,
}
struct State {
    revision: Revision,
    places: Arc<Places>,
    canvas: Arc<CanvasView>,
    attention: Arc<Attention>,
}
struct Publisher {
    runs: Feed<RunsView>,
    places: watch::Sender<Arc<Places>>,
    canvas: watch::Sender<Arc<CanvasView>>,
    attention: watch::Sender<Arc<Attention>>,
}
impl Publisher {
    fn new(state: &State, queue: &Queue) -> (Self, Feeds) {
        let places = watch::channel(state.places.clone());
        let canvas = watch::channel(state.canvas.clone());
        let attention = watch::channel(state.attention.clone());
        (
            Self {
                runs: queue.runs.subscribe(),
                places: places.0,
                canvas: canvas.0,
                attention: attention.0,
            },
            Feeds {
                runs: queue.runs.subscribe(),
                pages: queue.pages.subscribe(),
                places: places.1,
                canvas: canvas.1,
                attention: attention.1,
                pending: queue.pending(),
            },
        )
    }
    fn restore(&self, state: &mut State, queue: &Queue) {
        state.places = self.places.borrow().clone();
        state.canvas = self.canvas.borrow().clone();
        state.attention = self.attention.borrow().clone();
        state.revision = queue.revision();
    }
    fn publish(&self, state: &State, queue: &Queue) {
        fn replace<T>(tx: &watch::Sender<Arc<T>>, value: &Arc<T>) {
            if !Arc::ptr_eq(&tx.borrow(), value) {
                tx.send_replace(value.clone());
            }
        }
        queue.publish(state.revision, || {
            replace(&self.places, &state.places);
            if self.canvas.borrow().scope != state.canvas.scope {
                queue.pages.send_replace(Arc::default());
                let scoped = self.runs.borrow().scoped(state.canvas.scope);
                queue.runs.send_replace(Arc::new(scoped));
            }
            replace(&self.canvas, &state.canvas);
            replace(&self.attention, &state.attention);
        });
    }
}
impl Window {
    pub async fn connect(profile: &Profile) -> Result<(Self, Writer)> {
        let service = profile.product();
        let events = service.subscribe();
        let suggestions = service.suggestions();
        let mut scope = p::Scope {
            profile: profile.id(),
            space: p::SpaceId::generate(),
            workspace: None,
        };
        let mut snap = service.snapshot(scope).await?;
        let new = snap.spaces.is_empty();
        if new {
            let op = service
                .submit(
                    scope,
                    snap.revision,
                    p::Intent::SaveSpace(p::Space {
                        id: scope.space,
                        name: "Personal".into(),
                        order: 0,
                        look: Default::default(),
                        context: String::new(),
                    }),
                )
                .await?;
            let mut rev = op.revision;
            // Where a first start comes, the person chooses them there.
            let given = if profile.temporary() {
                &DEFAULT_APPS[..]
            } else {
                &[]
            };
            for (order, (title, url)) in given.iter().enumerate() {
                rev = service
                    .submit(
                        scope,
                        rev,
                        p::Intent::SaveApp(p::App {
                            id: p::ResourceId::generate(),
                            title: title.to_string(),
                            url: url.to_string(),
                            order: order as i32,
                        }),
                    )
                    .await?
                    .revision;
            }
            snap = service.snapshot(scope).await?;
        }
        let resume = service.resume().await?;
        scope.space = resume
            .map(|r| r.0)
            .unwrap_or(snap.spaces.first().ok_or(Error::Missing)?.id);
        let today = service
            .submit(scope, snap.revision, p::Intent::Today)
            .await?;
        let menu = service.snapshot(scope).await?;
        scope.workspace = resume
            .map(|r| r.1)
            .filter(|id| menu.active.iter().any(|w| w.id == *id))
            .or(today.workspace);
        let drafts = service.field_drafts(scope.profile).await?;

        let mut worker = Worker {
            service: service.clone(),
            sidebar: scope.space,
        };
        let state = worker.enter(scope, menu.revision).await?;
        let queue = Queue::new(state.revision);
        let (mut publisher, feeds) = Publisher::new(&state, &queue);
        publisher.runs = profile.runs.views.subscribe();
        queue.project_runs(state.canvas.scope, &publisher.runs.borrow());
        let issued = queue.frame(&feeds);
        let task = tokio::spawn(worker.run(
            state,
            queue.clone(),
            publisher,
            events,
            suggestions,
            profile.runs.clone(),
        ));
        let browser = super::Browser::connect(profile, &queue.changed);
        if new && !browser.private {
            browser.begin();
        }
        Ok((
            Self {
                browser,
                runs: profile.runs.clone(),
                issued,
                service,
                media: Arc::new(profile.media()),
                queue: queue.clone(),
                feeds,
                drafts,
            },
            Writer { queue, task },
        ))
    }
}

impl Worker {
    async fn enter(&mut self, mut scope: p::Scope, rev: i64) -> Result<State> {
        let Some(w) = scope.workspace else {
            return Err(Error::Missing);
        };
        let View::Workspace(ws) = self
            .service
            .read(
                p::Scope {
                    workspace: None,
                    ..scope
                },
                Query::Workspace(w),
            )
            .await?
        else {
            return Err(Error::Missing);
        };
        scope.space = ws.space;
        self.service
            .edit(
                scope,
                rev,
                CanvasEdit::Enter {
                    sidebar: self.sidebar,
                },
            )
            .await?;
        self.load(scope).await
    }
    fn date_piece(card: &mut Card, reading: &p::Piece) {
        let (_, month, day) = civil(reading.captured_ms.div_euclid(86_400_000));
        let stale = if reading.stale {
            " · Last available"
        } else {
            ""
        };
        let month = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ][(month as usize + 11) % 12];
        card.title = format!("{} · {day} {month}{stale}", card.title);
    }

    async fn load(&mut self, scope: p::Scope) -> Result<State> {
        let mut snap = self.service.snapshot(scope).await?;
        if self.sidebar != scope.space {
            let menu = self
                .service
                .snapshot(p::Scope {
                    space: self.sidebar,
                    workspace: None,
                    ..scope
                })
                .await?;
            snap.active = menu.active;
            snap.removed_workspace = menu.removed_workspace;
        }

        let raw = snap.canvas.take().ok_or(Error::Missing)?;
        let revision = snap.revision;
        let places = Places {
            revision,
            space: self.sidebar,
            spaces: snap.spaces,
            apps: snap.apps,
            active: snap.active.iter().map(WorkspaceRow::from).collect(),
            removed_workspace: snap.removed_workspace,
        };
        let mut canvas = CanvasView {
            scope,
            revision,
            workspace: raw.workspace,
            groups: Arc::new(raw.groups),
            connections: Arc::new(raw.connections),
            cards: Default::default(),
            positions: Default::default(),
            addresses: Default::default(),
            files: Default::default(),
            bindings: Arc::new(runs::Window {
                scope: Some(scope),
                ..Default::default()
            }),
            run_cards: Default::default(),
            boards: Default::default(),
            pieces: Default::default(),
            searches: Default::default(),
            search_places: Default::default(),
        };
        let mut cards = Vec::with_capacity(raw.cards.len());
        for mut c in raw.cards {
            if self.details(&mut canvas, &mut c).await? {
                cards.push(Arc::new(c));
            }
        }
        canvas.cards = cards.into();
        self.anonymous(&mut canvas).await?;
        let attention = self.attention(scope, revision).await?;
        Ok(State {
            revision,
            places: Arc::new(places),
            canvas: Arc::new(canvas),
            attention: Arc::new(attention),
        })
    }

    async fn attention(&self, scope: Scope, revision: Revision) -> Result<Attention> {
        let mut state = Attention {
            revision,
            ..Default::default()
        };
        let mut after = None;
        let mut workspaces = BTreeMap::new();
        loop {
            let View::Tasks(tasks) = self.service.read(scope, Query::Tasks { after }).await? else {
                return Err(Error::Unavailable);
            };
            let more = tasks.len() == 100;
            for t in tasks {
                after = Some(t.id);
                let workspace = if let Some(id) = t.context.workspace {
                    if !workspaces.contains_key(&id)
                        && let Ok(View::Workspace(w)) = self
                            .service
                            .read(
                                p::Scope {
                                    workspace: None,
                                    ..scope
                                },
                                Query::Workspace(id),
                            )
                            .await
                    {
                        workspaces.insert(
                            id,
                            (
                                id,
                                if w.day.is_some() && w.name.is_empty() {
                                    "Today".into()
                                } else {
                                    w.name
                                },
                            ),
                        );
                    }
                    workspaces.get(&id).cloned()
                } else {
                    None
                };
                state.tasks.insert(t.id, (t, workspace));
            }
            if !more || state.tasks.len() >= 1000 {
                break;
            }
        }
        let View::Knowledge(facts) = self.service.read(scope, Query::Knowledge).await? else {
            return Err(Error::Unavailable);
        };
        for f in facts {
            let workspace = match f.applies {
                p::AppliesTo::Space(s) if s != scope.space => continue,
                p::AppliesTo::Workspace(id) if Some(id) != scope.workspace => continue,
                p::AppliesTo::Workspace(id) => Some(id),
                _ => None,
            };
            state.facts.insert(f.id, (f, workspace));
        }
        let View::Workflows(flows) = self.service.read(scope, Query::Workflows).await? else {
            return Err(Error::Unavailable);
        };
        state.workflows = flows.into_iter().map(|w| (w.id, w)).collect();
        state.suggestions = self.suggestions(scope).await?;

        Ok(state)
    }
    async fn suggestions(&self, scope: Scope) -> Result<IndexMap<ResourceId, Suggestion>> {
        let rows = self.service.proposals_in_space(scope).await?;
        Ok(rows.into_iter().map(|s| (s.id, s)).collect())
    }
    async fn suggest(&self, state: &mut State) -> Result<()> {
        let next = self.suggestions(state.canvas.scope).await?;
        if next != state.attention.suggestions {
            Arc::make_mut(&mut state.attention).suggestions = next;
        }
        Ok(())
    }
    async fn anonymous(&mut self, state: &mut CanvasView) -> Result<()> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.service
            .edit(
                state.scope,
                0,
                CanvasEdit::AnonymousPages(Box::new(move |ids| {
                    let _ = tx.send(ids);
                })),
            )
            .await?;
        Arc::make_mut(&mut state.bindings).anonymous = rx
            .await
            .map_err(|_| Error::Unavailable)?
            .into_iter()
            .collect();
        Ok(())
    }

    async fn details(&self, v: &mut CanvasView, c: &mut Card) -> Result<bool> {
        let scope = v.scope;
        let card = c.id;
        let bindings = Arc::make_mut(&mut v.bindings);
        bindings.cards.insert(card, c.changed);
        if matches!(
            c.kind,
            CardKind::AgentSession(_) | CardKind::Answer(_) | CardKind::WorkflowBoard(_)
        ) || (matches!(c.kind, CardKind::Search(_)) && matches!(c.origin, Origin::Agent(_)))
        {
            Arc::make_mut(&mut v.run_cards).insert(card, c.clone());
        }
        match c.kind {
            CardKind::Page(id) => {
                bindings.pages.insert(card);
                let View::Page {
                    url, scroll, zoom, ..
                } = self.service.read(scope, Query::Page(id)).await?
                else {
                    return Err(Error::Missing);
                };
                let position = (
                    id,
                    PagePosition {
                        scroll: scroll.clamp(0, i32::MAX as i64) as i32,
                        zoom_percent: zephium_core::zoom::percent(zoom),
                    },
                );
                if v.positions.get(&card) != Some(&position) {
                    Arc::make_mut(&mut v.positions).insert(card, position);
                }
                if v.addresses.get(&card) != Some(&url) {
                    Arc::make_mut(&mut v.addresses).insert(card, url);
                }
            }
            CardKind::Piece(id) => match self.service.read(scope, Query::Piece(id)).await {
                Ok(View::Piece(reading)) => {
                    Self::date_piece(c, &reading);
                    if v.pieces.get(&card) != Some(&reading) {
                        Arc::make_mut(&mut v.pieces).insert(card, reading);
                    }
                }
                Err(Error::Missing) => {}
                _ => return Err(Error::Unavailable),
            },
            CardKind::File(id) => {
                let View::Resource(record) = self.service.read(scope, Query::Resource(id)).await?
                else {
                    return Err(Error::Missing);
                };
                if let ResourceContent::Media { asset } = record.draft.content
                    && v.files.get(&card) != Some(&asset.bytes.into())
                {
                    Arc::make_mut(&mut v.files).insert(card, asset.bytes.into());
                }
            }
            CardKind::Search(id) => {
                let View::Search { query, results } =
                    self.service.read(scope, Query::Search(id)).await?
                else {
                    return Err(Error::Missing);
                };
                let subject = results
                    .and_then(|body| zephium_search::Subject::restore(&query, &body).ok())
                    .map(Arc::new);
                if let Some(subject) = subject {
                    Arc::make_mut(&mut v.search_places).entry(c.id).or_default();
                    Arc::make_mut(&mut v.searches).insert(c.id, subject);
                } else {
                    Arc::make_mut(&mut v.search_places).remove(&c.id);
                    Arc::make_mut(&mut v.searches).remove(&c.id);
                }
            }
            CardKind::WorkflowBoard(id) => {
                if let View::Workflow(detail) =
                    self.service.read(scope, Query::Workflow(id)).await?
                    && let Some(board) = detail.last_good
                {
                    Arc::make_mut(&mut v.boards).insert(card, board);
                }
                return Ok(false);
            }
            CardKind::Note(_) | CardKind::Image(_) => {}
            CardKind::Answer(_)
            | CardKind::Table(_)
            | CardKind::AgentSession(_)
            | CardKind::Objective(_)
            | CardKind::Artifact { .. } => return Ok(false),
        }
        Ok(true)
    }
    async fn patch(&mut self, state: &mut State, op: Operation) -> Result<()> {
        if op.revision <= state.revision {
            return Ok(());
        }
        let scope = state.canvas.scope;
        if op.revision != state.revision + 1 {
            *state = self.load(scope).await?;
            return Ok(());
        }
        let mut menu = false;
        let mut attention = false;
        let mut changes = op.changes;
        let mut refresh = Vec::new();
        for change in &changes {
            if let Change::Workflow(id) = change {
                let v = &state.canvas;
                for card in v
                    .run_cards
                    .values()
                    .filter(|c| c.kind == CardKind::WorkflowBoard(*id))
                {
                    refresh.push(Change::Card(v.workspace.id, card.id));
                }
                if !v.pieces.is_empty()
                    && let View::Workflow(detail) =
                        self.service.read(scope, Query::Workflow(*id)).await?
                {
                    for (card, piece) in v.pieces.iter() {
                        if detail.workflow.collects.iter().any(|c| c.id == piece.id) {
                            refresh.push(Change::Card(v.workspace.id, *card));
                        }
                    }
                }
            }
        }
        changes.extend(refresh);
        for change in changes {
            match change {
                Change::Task(_)
                | Change::Knowledge(_)
                | Change::Learned(_)
                | Change::Workflow(_) => attention = true,
                Change::Resource(_) => {}
                Change::Space(_) | Change::App(_) => menu = true,
                Change::Groups(w) => {
                    if Some(w) == scope.workspace {
                        let raw = self
                            .service
                            .snapshot(scope)
                            .await?
                            .canvas
                            .ok_or(Error::Missing)?;
                        let v = Arc::make_mut(&mut state.canvas);
                        if *v.groups != raw.groups {
                            v.groups = Arc::new(raw.groups)
                        }
                        if *v.connections != raw.connections {
                            v.connections = Arc::new(raw.connections)
                        }
                        let mut cards = Vec::new();
                        let old: BTreeMap<_, _> =
                            v.cards.iter().map(|c| (c.id, c.clone())).collect();
                        for mut card in raw.cards {
                            if let Some(c) = old.get(&card.id)
                                && c.changed == card.changed
                                && c.group == card.group
                            {
                                cards.push(c.clone());
                            } else if self.details(v, &mut card).await? {
                                cards.push(Arc::new(card))
                            }
                        }
                        v.cards = cards.into();
                        v.revision = op.revision;
                    }
                }
                Change::Card(w, id) => {
                    if Some(w) != scope.workspace {
                        continue;
                    }
                    let View::Card(card) = self.service.read(scope, Query::Card(id)).await? else {
                        return Err(Error::Unavailable);
                    };
                    let v = Arc::make_mut(&mut state.canvas);
                    v.revision = op.revision;
                    let index = v.cards.iter().position(|c| c.id == id);
                    if let Some(mut c) = card {
                        if matches!(c.kind, CardKind::Page(_))
                            && (!v.bindings.cards.contains_key(&id)
                                || v.bindings.anonymous.contains(&id))
                        {
                            self.anonymous(v).await?;
                        }
                        if !self.details(v, &mut c).await? {
                            continue;
                        }
                        if v.pieces.contains_key(&id)
                            && index.is_some_and(|i| v.cards[i].changed == c.changed)
                        {
                            c.changed = op.revision;
                        }
                        if !v.groups.iter().any(|g| g.id == c.group) {
                            Arc::make_mut(&mut v.groups).push(Group {
                                id: c.group,
                                name: String::new(),
                            });
                        }
                        if let Some(i) = index {
                            Arc::make_mut(&mut v.cards)[i] = Arc::new(c);
                        } else {
                            let mut cards = v.cards.to_vec();
                            cards.push(Arc::new(c));
                            v.cards = cards.into();
                        }
                    } else {
                        let bindings = Arc::make_mut(&mut v.bindings);
                        bindings.cards.remove(&id);
                        bindings.pages.remove(&id);
                        bindings.anonymous.remove(&id);
                        if v.positions.contains_key(&id) {
                            Arc::make_mut(&mut v.positions).remove(&id);
                        }
                        if v.addresses.contains_key(&id) {
                            Arc::make_mut(&mut v.addresses).remove(&id);
                        }
                        if v.files.contains_key(&id) {
                            Arc::make_mut(&mut v.files).remove(&id);
                        }
                        if v.searches.contains_key(&id) {
                            Arc::make_mut(&mut v.search_places).remove(&id);
                            Arc::make_mut(&mut v.searches).remove(&id);
                        }
                        if v.pieces.contains_key(&id) {
                            Arc::make_mut(&mut v.pieces).shift_remove(&id);
                        }
                        if v.run_cards.contains_key(&id) {
                            Arc::make_mut(&mut v.run_cards).shift_remove(&id);
                        }
                        if v.boards.contains_key(&id) {
                            Arc::make_mut(&mut v.boards).shift_remove(&id);
                        }
                        if index.is_some() {
                            v.cards = v.cards.iter().filter(|c| c.id != id).cloned().collect();
                        }
                    }
                }
                Change::Workspace(id) => {
                    if Some(id) == scope.workspace {
                        let View::Workspace(ws) =
                            self.service.read(scope, Query::Workspace(id)).await?
                        else {
                            return Err(Error::Missing);
                        };
                        if let Some(i) = state.places.active.iter().position(|w| w.id == id)
                            && state.places.active[i].name != ws.name
                        {
                            let places = Arc::make_mut(&mut state.places);
                            places.active[i] = WorkspaceRow::from(&ws);
                            places.revision = op.revision;
                        }
                        if state.canvas.workspace != ws {
                            let v = Arc::make_mut(&mut state.canvas);
                            v.workspace = ws;
                            v.revision = op.revision;
                        }
                    } else {
                        menu = true
                    }
                }
            }
        }
        if attention {
            let mut next = self.attention(scope, op.revision).await?;
            next.revision = state.attention.revision;
            if next != *state.attention {
                next.revision = op.revision;
                state.attention = Arc::new(next);
            }
        }
        if menu {
            self.menu(state).await?
        }
        state.revision = op.revision;
        Ok(())
    }
    async fn menu(&self, state: &mut State) -> Result<()> {
        let snap = self
            .service
            .snapshot(Scope {
                workspace: None,
                space: self.sidebar,
                ..state.canvas.scope
            })
            .await?;
        let mut next = Places {
            revision: state.places.revision,
            space: self.sidebar,
            spaces: snap.spaces,
            active: snap.active.iter().map(WorkspaceRow::from).collect(),
            removed_workspace: snap.removed_workspace,
            apps: snap.apps,
        };
        if *state.places != next {
            next.revision = snap.revision;
            state.places = Arc::new(next);
        }
        Ok(())
    }
    async fn switch(
        &mut self,
        state: &mut State,
        space: SpaceId,
        intent: Intent,
        committed: &mut bool,
    ) -> Result<()> {
        let mut scope = Scope {
            space,
            workspace: None,
            ..state.canvas.scope
        };
        let creates = matches!(intent, Intent::CreateWorkspace(_));
        let op = self.service.submit(scope, state.revision, intent).await?;
        *committed |= creates;
        scope.workspace = op.workspace;
        self.sidebar = space;
        *state = self.enter(scope, op.revision).await?;
        Ok(())
    }

    async fn execute(
        &mut self,
        state: &mut State,
        mut scope: Scope,
        base: Option<Revision>,
        ask: Ask,
        committed: &mut bool,
    ) -> Result<Done> {
        let mut done = Done {
            run: None,
            card: None,
            workspace: scope.workspace,
            revision: state.revision,
            preview: None,
        };
        let ask = if let Ask::External(target) = ask {
            use crate::launch::{read_file, Target};
            let open = match target {
                Target::Page(url) => Ask::Edit(Intent::Open {
                    content: Open::Page {
                        title: url.host_str().unwrap_or_default().into(),
                        url: url.into(),
                    },
                    origin: Origin::External,
                }),
                Target::File(path) => {
                    let (name, bytes) = tokio::task::spawn_blocking(move || read_file(&path))
                        .await
                        .map_err(|_| Error::Unavailable)?
                        .map_err(|_| Error::Invalid)?;
                    Ask::Media(name, bytes, (0, 0))
                }
            };
            self.switch(state, self.sidebar, Intent::Today, committed)
                .await?;
            scope = state.canvas.scope;
            done.workspace = scope.workspace;
            open
        } else {
            ask
        };
        match ask {
            Ask::Peek(w) => {
                let ws = state
                    .places
                    .active
                    .iter()
                    .find(|ws| ws.id == w)
                    .ok_or(Error::Missing)?;
                let snap = self
                    .service
                    .snapshot(Scope {
                        space: ws.space,
                        workspace: Some(w),
                        ..scope
                    })
                    .await?;
                if snap.revision > state.revision {
                    *state = self.load(state.canvas.scope).await?;
                }
                done.preview = snap.canvas.map(|mut canvas| {
                    canvas.cards.retain(|c| {
                        matches!(
                            c.kind,
                            CardKind::Page(_)
                                | CardKind::Note(_)
                                | CardKind::Search(_)
                                | CardKind::File(_)
                                | CardKind::Image(_)
                                | CardKind::Piece(_)
                        )
                    });
                    Box::new(canvas)
                });
                done.workspace = Some(w);
                done.revision = snap.revision;
                return Ok(done);
            }
            Ask::Decide { suggestion, keep } => {
                // It is answered where it was asked, not where the person is.
                let asked = state
                    .attention
                    .suggestions
                    .get(&suggestion)
                    .ok_or(Error::Missing)?
                    .scope;
                let op = self.service.decide(asked, suggestion, keep).await?;
                *committed = true;
                match op {
                    Some(op) => {
                        if self.patch(state, op).await.is_err() {
                            *state = self.load(state.canvas.scope).await?;
                        }
                    }
                    None => self.suggest(state).await?,
                }
            }
            Ask::Remember(text) => {
                let op = self.service.remember(scope, text).await?;
                *committed = true;
                if self.patch(state, op).await.is_err() {
                    *state = self.load(state.canvas.scope).await?;
                }
            }
            Ask::Draft(place, body) => self.service.save_draft(scope.profile, place, body).await?,
            Ask::Position(page, url, at) => {
                if self
                    .service
                    .save_position(scope.profile, page, url, at)
                    .await?
                    && scope == state.canvas.scope
                    && state
                        .canvas
                        .positions
                        .values()
                        .any(|(id, saved)| *id == page && *saved != at)
                {
                    let v = Arc::make_mut(&mut state.canvas);
                    for (id, saved) in Arc::make_mut(&mut v.positions).values_mut() {
                        if *id == page {
                            *saved = at
                        }
                    }
                }
            }
            Ask::Enter(w) => {
                scope.workspace = Some(w);
                *state = self.enter(scope, state.revision).await?;
                done.workspace = Some(w);
            }
            Ask::NewSpace(name) => {
                let space = SpaceId::generate();
                let op = self
                    .service
                    .submit(
                        Scope {
                            space,
                            workspace: None,
                            ..scope
                        },
                        state.revision,
                        Intent::SaveSpace(Space {
                            id: space,
                            name,
                            order: state.places.spaces.len() as i32,
                            look: Default::default(),
                            context: String::new(),
                        }),
                    )
                    .await?;
                *committed = true;
                state.revision = op.revision;
                self.switch(state, space, Intent::Today, committed).await?;
                done.workspace = state.canvas.scope.workspace;
            }
            Ask::Today(space) => {
                self.switch(state, space, Intent::Today, committed).await?;
                done.workspace = state.canvas.scope.workspace;
            }
            Ask::Edit(intent @ Intent::CreateWorkspace(_)) => {
                self.switch(state, scope.space, intent, committed).await?;
                done.workspace = state.canvas.scope.workspace;
            }
            ask => {
                let menu = matches!(
                    ask,
                    Ask::Reorder { .. }
                        | Ask::RemoveWorkspace(_)
                        | Ask::RestoreWorkspace(_)
                        | Ask::Edit(Intent::Move { .. })
                );
                let edit = match ask {
                    Ask::Edit(Intent::Open {
                        origin: Origin::Card(parent),
                        content: Open::Page { url, title },
                    }) => CanvasEdit::BrowseChild { parent, url, title },
                    Ask::Edit(Intent::SaveSpace(s)) => {
                        let mut space = state
                            .places
                            .spaces
                            .iter()
                            .find(|v| v.id == s.id)
                            .cloned()
                            .ok_or(Error::Missing)?;
                        space.name = s.name;
                        scope.space = s.id;
                        scope.workspace = None;
                        CanvasEdit::Intent(Intent::SaveSpace(space))
                    }
                    Ask::AddTask { answer, title } => {
                        CanvasEdit::Intent(Intent::SaveTask(Box::new(Task {
                            id: ResourceId::generate(),
                            title,
                            notes: String::new(),
                            due: None,
                            due_time: None,
                            deadline: None,
                            repeat: None,
                            project: None,
                            state: TaskState::Ready,
                            run: false,
                            review: false,
                            context: TaskContext {
                                owner: Owner::Person,
                                workspace: scope.workspace,
                                cards: vec![answer],
                                source: None,
                                watch: None,
                            },
                        })))
                    }
                    Ask::Edit(intent) => CanvasEdit::Intent(intent),
                    Ask::Note { note, text } => CanvasEdit::Note {
                        note,
                        text: text.to_string(),
                    },
                    Ask::Remove(ids) => CanvasEdit::Remove(ids),
                    Ask::Undo => CanvasEdit::Undo,
                    Ask::Place(moves) => CanvasEdit::Place(moves),
                    Ask::Visit(card, changed) => CanvasEdit::Visit { card, changed },
                    Ask::Media(name, bytes, center) => CanvasEdit::Media {
                        name,
                        bytes,
                        center,
                    },
                    Ask::Reorder { workspace, to } => {
                        scope.workspace = None;
                        CanvasEdit::Reorder { workspace, to }
                    }
                    Ask::RemoveWorkspace(w) | Ask::RestoreWorkspace(w) => {
                        scope.workspace = Some(w);
                        CanvasEdit::Intent(if matches!(ask, Ask::RemoveWorkspace(_)) {
                            Intent::RemoveWorkspace
                        } else {
                            Intent::UndoRemoveWorkspace
                        })
                    }
                    Ask::Run(_)
                    | Ask::External(_)
                    | Ask::Decide { .. }
                    | Ask::Remember(_)
                    | Ask::Draft(..)
                    | Ask::Position(..)
                    | Ask::Peek(_)
                    | Ask::Enter(_)
                    | Ask::NewSpace(_)
                    | Ask::Today(_) => return Err(Error::Invalid),
                };
                let op = self
                    .service
                    .edit(scope, base.unwrap_or(state.revision), edit)
                    .await?;
                *committed = true;
                done.card = op.changes.iter().find_map(|c| {
                    if let Change::Card(_, id) = c {
                        Some(*id)
                    } else {
                        None
                    }
                });
                // Recover a missed projection without replaying a committed edit.
                if self.patch(state, op).await.is_err() || (menu && self.menu(state).await.is_err())
                {
                    *state = self.load(state.canvas.scope).await?;
                }
            }
        }
        done.revision = state.revision;
        Ok(done)
    }

    async fn process(
        &mut self,
        state: &mut State,
        queue: &Queue,
        mut cmd: Command,
        tx: &Publisher,
    ) {
        let previous = self.sidebar;
        let mut committed = false;
        let retryable = cmd.ask.retryable();
        // One-shot payloads can be large. Move them, never duplicate them.
        let ask = match &mut cmd.ask {
            Ask::Media(name, bytes, center) => {
                Ask::Media(std::mem::take(name), std::mem::take(bytes), *center)
            }
            other => other.clone(),
        };
        let outcome = match self
            .execute(state, cmd.scope, cmd.base, ask, &mut committed)
            .await
        {
            Ok(done) => Outcome::Done(done),
            Err(error) => {
                self.sidebar = previous;
                if !committed
                    && retryable
                    && (matches!(error, Error::Capacity | Error::Unavailable)
                        || error == Error::Conflict
                            && (cmd.ask.replaceable() || matches!(cmd.ask, Ask::External(_))))
                {
                    if error == Error::Conflict
                        && let Ok(current) = self.load(state.canvas.scope).await
                    {
                        *state = current;
                        tx.publish(state, queue);
                    }
                    match queue.retry(cmd, error) {
                        Some(last) => cmd = last,
                        None => {
                            queue.pause().await;
                            return;
                        }
                    }
                }
                if committed || error == Error::Conflict {
                    match self.load(state.canvas.scope).await {
                        Ok(recovered) => *state = recovered,
                        Err(_) => tx.restore(state, queue),
                    }
                }
                match error {
                    Error::Invalid => Outcome::Refused(Refusal::Invalid),
                    Error::Conflict => Outcome::Refused(Refusal::Stale),
                    _ => Outcome::Failed(error),
                }
            }
        };
        tx.publish(state, queue);
        queue.complete(cmd, outcome);
    }
    async fn consume(
        &mut self,
        event: std::result::Result<Operation, broadcast::error::RecvError>,
        state: &mut State,
        queue: &Queue,
        tx: &Publisher,
    ) -> bool {
        let reload = match event {
            Ok(op) if op.revision <= state.revision => return true,
            Ok(op) => self.patch(state, op).await.is_err(),
            Err(broadcast::error::RecvError::Closed) => return false,
            Err(broadcast::error::RecvError::Lagged(_)) => true,
        };
        if reload {
            loop {
                match self.load(state.canvas.scope).await {
                    Ok(recovered) => {
                        *state = recovered;
                        queue.refreshed();
                        break;
                    }
                    Err(Error::Unavailable | Error::Capacity) => {
                        // At shutdown drain edits even if refreshing the view is busy.
                        if !queue.retry_refresh() {
                            tx.restore(state, queue);
                            return true;
                        }
                        queue.pause().await;
                    }
                    Err(_) => return false,
                }
            }
        }
        true
    }
    async fn run(
        mut self,
        mut state: State,
        queue: Queue,
        tx: Publisher,
        mut events: broadcast::Receiver<Operation>,
        mut suggestions: watch::Receiver<u64>,
        book: Arc<runs::Book>,
    ) -> bool {
        // A stopped subscription must settle every queued ticket, even on cancellation.
        struct Connected(Queue);
        impl Drop for Connected {
            fn drop(&mut self) {
                self.0.disconnect()
            }
        }
        let _connected = Connected(queue.clone());
        let mut midnight = tokio::time::interval(Duration::from_secs(60));
        midnight.tick().await;
        let mut runs = book.views.subscribe();
        runs.mark_changed();
        let mut commands = tokio::task::JoinSet::new();
        let mut last_edit: Option<oneshot::Receiver<()>> = None;
        let mut closing = false;
        loop {
            if closing && commands.is_empty() {
                break;
            }
            tokio::select! {
                next = queue.next(), if !closing => {
                    let Some(entry) = next else {
                        closing = true;
                        continue;
                    };
                    if let Ask::Run(ask) = &entry.ask {
                        if commands.len() >= 16 {
                            queue.complete(entry, Outcome::Refused(Refusal::Busy));
                            continue;
                        }
                        let ask = ask.clone();
                        let book = book.clone();
                        // Preserve the order of answer edits while controls such as Stop
                        // remain available during model work.
                        let edit =
                            matches!(ask, RunAsk::Adjust(..) | RunAsk::Rewrite(..)).then(|| {
                                let (tx, rx) = oneshot::channel();
                                (last_edit.replace(rx), tx)
                            });
                        queue.start_run();
                        commands.spawn(async move {
                            let _turn = if let Some((before, release)) = edit {
                                if let Some(before) = before {
                                    let _ = before.await;
                                }
                                Some(release)
                            } else {
                                None
                            };
                            let result = book.apply(entry.scope, entry.base,ask).await;
                            (entry, result)
                        });
                        continue;
                    }
                    self.process(&mut state, &queue, entry, &tx).await;
                    continue;
                }
                Some(result) = commands.join_next() => {
                    let Ok((entry, result)) = result else {
                        return false;
                    };
                    // The product broadcasts before replying to a writer. Drain
                    // that prefix before settling, including a new run's card.
                    let before = state.revision;
                    for _ in 0..events.len() {
                        use broadcast::error::{RecvError, TryRecvError};
                        let event = match events.try_recv() {
                            Ok(op) => Ok(op),
                            Err(TryRecvError::Lagged(n)) => Err(RecvError::Lagged(n)),
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Closed) => return false,
                        };
                        if !self.consume(event, &mut state, &queue, &tx).await {
                            return false;
                        }
                    }
                    if state.revision != before {
                        tx.publish(&state, &queue)
                    }
                    queue.project_runs(state.canvas.scope, &runs.borrow_and_update());
                    let outcome = match result {
                        Ok(run) => Outcome::Done(Done {
                            run,
                            card: None,
                            workspace: entry.scope.workspace,
                            revision: state.revision,
                            preview: None,
                        }),
                        Err(why) => Outcome::Refused(why),
                    };
                    queue.finish_run(entry, outcome);
                    continue;
                }
                Ok(()) = runs.changed() => {
                    queue.project_runs(state.canvas.scope, &runs.borrow_and_update());
                    continue;
                }
                event = events.recv() => {
                    // A local edit has already published its own broadcast.
                    if matches!(&event, Ok(op) if op.revision <= state.revision) {
                        continue;
                    }
                    if !self.consume(event, &mut state, &queue, &tx).await {
                        return false;
                    }
                }
                asked = suggestions.changed() => {
                    if asked.is_err() { return false }
                    // Missed ones are read again with the next change.
                    let _ = self.suggest(&mut state).await;
                }
                _ = midnight.tick() => {
                    let scope = Scope {
                        space: self.sidebar,
                        workspace: None,
                        ..state.canvas.scope
                    };
                    let Ok(today) = self
                        .service
                        .submit(scope, state.revision, Intent::Today)
                        .await
                    else {
                        continue;
                    };
                    if state.places.active.first().map(|w| w.id) == today.workspace {
                        continue;
                    }
                    if self.menu(&mut state).await.is_err() {
                        continue;
                    }
                }
            }
            tx.publish(&state, &queue);
        }
        queue.clean()
    }
}
pub(crate) const DEFAULT_APPS: [(&str, &str); 4] = [
    ("YouTube", "https://www.youtube.com/"),
    ("GitHub", "https://github.com/"),
    ("Wikipedia", "https://www.wikipedia.org/"),
    ("Gmail", "https://mail.google.com/"),
];
/// Days since 1970-01-01 to a calendar date.
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Only the moved card needs a durable row. Pad the projection rather than
/// changing the store's 4,096-placement limit for the larger measurement.
#[cfg(test)]
#[tokio::test]
async fn one_move_cost() {
    use std::time::Instant;
    for count in [500, 5000] {
        let (dir, _temp) = crate::ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut link, writer) = Window::connect(&profile).await.unwrap();
        let Outcome::Done(done) = link
            .ask(Ask::Note {
                note: None,
                text: "A sample note".into(),
            })
            .settled
            .await
            .unwrap()
        else {
            panic!()
        };
        let id = done.card.unwrap();
        let scope = link.advance().canvas.scope;
        assert!(writer.finish().await);
        let mut worker = Worker {
            service: profile.product(),
            sidebar: scope.space,
        };
        let mut state = worker.load(scope).await.unwrap();
        let v = Arc::make_mut(&mut state.canvas);
        let first = v.cards[0].clone();
        let mut cards = v.cards.to_vec();
        for i in 1..count {
            let mut c = (*first).clone();
            c.id = CardId::generate();
            c.bounds.x = i % 100 * 400;
            c.bounds.y = i / 100 * 300;
            Arc::make_mut(&mut v.bindings).cards.insert(c.id, c.changed);
            cards.push(Arc::new(c));
        }
        v.cards = cards.into();
        let queue = Queue::new(state.revision);
        let (tx, feeds) = Publisher::new(&state, &queue);
        link.feeds = feeds;
        link.queue = queue.clone();
        link.advance();
        let mut times = Vec::new();
        for x in 1..=21 {
            let start = Instant::now();
            let ask = link.ask(Ask::Place(vec![(id, Bounds { x, ..first.bounds })]));
            let cmd = queue.next().await.unwrap();
            worker.process(&mut state, &queue, cmd, &tx).await;
            assert!(matches!(ask.settled.await, Ok(Outcome::Done(_))));
            times.push(start.elapsed());
            let frame = link.advance();
            assert_eq!(frame.canvas.cards.len(), count as usize);
            assert_eq!(frame.canvas.card(id).unwrap().bounds.x, x);
        }
        times.sort();
        eprintln!("{count} cards, median ask to publication {:?}", times[10]);
        drop(worker);
        assert!(profile.close().await);
    }
}
