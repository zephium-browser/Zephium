use super::*;
impl Worker {
    async fn closed_pages(&self, scope: Scope) -> Result<Arc<[p::ClosedPage]>> {
        if self.private {
            return Ok(Arc::default());
        }
        let View::ClosedPages(rows) = self.service.read(scope, Query::ClosedPages).await? else {
            return Err(Error::Unavailable);
        };
        Ok(rows.into())
    }
    async fn days(&self, scope: Scope) -> Result<Arc<[p::PastDay]>> {
        let scope = Scope {
            workspace: None,
            ..scope
        };
        let View::Days(days) = self.service.read(scope, Query::Days).await? else {
            return Err(Error::Unavailable);
        };
        Ok(days.into())
    }
    pub(super) async fn enter(
        &mut self,
        mut scope: p::Scope,
        rev: i64,
        leaving: Option<WorkspaceId>,
    ) -> Result<State> {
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
        self.sidebar = ws.space;
        scope.space = ws.space;
        self.service
            .edit(
                scope,
                rev,
                CanvasEdit::Enter {
                    leaving,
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
        let suffix = format!(" · {day} {month}{stale}");
        if !card.title.ends_with(&suffix) {
            card.title.push_str(&suffix);
        }
    }

    pub(super) async fn load(&mut self, scope: p::Scope) -> Result<State> {
        let mut snap = self.service.snapshot(scope).await?;
        let mut raw = snap.canvas.take().ok_or(Error::Missing)?;
        if self.slot != 0 {
            raw.workspace.camera = *self
                .cameras
                .entry(raw.workspace.id)
                .or_insert(raw.workspace.camera);
        }
        let revision = snap.revision;
        let View::Visits(visits) = self
            .service
            .read(
                Scope {
                    workspace: None,
                    ..scope
                },
                Query::Visits,
            )
            .await?
        else {
            return Err(Error::Unavailable);
        };
        let days = self.days(scope).await?;
        let places = Places {
            days,
            visits: Arc::new(visits.into_iter().collect()),
            revision,
            space: self.sidebar,
            spaces: snap.spaces,
            apps: snap.apps,
            sidebar_scroll: snap.home.sidebar_scroll,
            active: rows(&snap.active, scope.workspace),
            removed_space: snap.removed_space,
            removed_workspace: snap.removed_workspace,
        };
        let mut canvas = CanvasView {
            moved: Default::default(),
            closed: self.closed_pages(scope).await?,
            scope,
            revision,
            workspace: raw.workspace,
            groups: Arc::new(raw.groups),
            used: Arc::new(raw.used),
            connections: Arc::new(raw.connections),
            cards: Default::default(),
            outline: raw.outline.into(),
            app_pages: Default::default(),
            front_app: None,
            app_views: Default::default(),
            visible: None,
            positions: Default::default(),
            documents: Default::default(),
            addresses: Default::default(),
            files: Default::default(),
            pins: Default::default(),
            bindings: Arc::new(runs::Window {
                scope: Some(scope),
                ..Default::default()
            }),
            run_cards: Default::default(),
            talks: Arc::new(self.talks(scope).await?),
            boards: Default::default(),
            pieces: Default::default(),
            searches: Default::default(),
        };
        let mut cards = Vec::with_capacity(raw.cards.len());
        for mut c in raw.cards {
            let metadata = raw.pages.remove(&c.id);
            let visible = c.open;
            if self.details(&mut canvas, &mut c, metadata, visible).await? {
                cards.push(Arc::new(c));
            }
        }
        canvas.cards = cards.into();
        canvas.bind_apps(*snap.home);
        let attention = self.attention(scope, revision, None).await?;
        Ok(State {
            revision,
            places: Arc::new(places),
            canvas: Arc::new(canvas),
            attention: Arc::new(attention),
        })
    }

    async fn attention(
        &self,
        scope: Scope,
        revision: Revision,
        before: Option<&Attention>,
    ) -> Result<Attention> {
        let mut state = Attention {
            revision,
            ..Default::default()
        };
        let View::WindowTasks(rows) = self
            .service
            .read(
                Scope {
                    workspace: None,
                    ..scope
                },
                Query::WindowTasks,
            )
            .await?
        else {
            return Err(Error::Unavailable);
        };
        for row in rows {
            let id = row.task.id;
            if let Some(space) = row.space {
                state.spaces.insert(id, space);
            }
            if let Some(outcome) = row.outcome {
                state.outcomes.insert(id, outcome);
            }
            if let Some(past) = row.past {
                state.past.insert(id, past);
            }
            if let Some(asked) = self.asked(scope, &row.task, &state, before).await {
                state.asked.insert(id, asked);
            } else if row.task.run
                && row.task.state == p::TaskState::NeedsYou
                && let Some(wants) = self.service.wants(scope, id).await
            {
                state.wants.insert(id, wants);
            }
            if let Some(why) = row.failed {
                state.failed.insert(id, why);
            }
            state.tasks.insert(id, (row.task, row.workspace));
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
    /// What this run waits for them to say. It is read again only once the
    /// run itself changed.
    async fn asked(
        &self,
        scope: Scope,
        task: &p::Task,
        state: &Attention,
        before: Option<&Attention>,
    ) -> Option<(runs::Key, runs::Asks)> {
        use zephium_product::workspace::{self as w, Checkpoints as _};
        let own = matches!(task.context.owner, p::Owner::Agent);
        if !task.run || !own || task.state != p::TaskState::NeedsYou {
            return None;
        }
        let known = before.and_then(|b| b.tasks.get(&task.id));
        if known.is_some_and(|(known, _)| known == task) {
            return before?.asked.get(&task.id).cloned();
        }
        let space = state.spaces.get(&task.id);
        let key = runs::Key {
            profile: scope.profile,
            space: space.map_or(scope.space, |(space, _)| *space),
            workspace: task.context.workspace?,
            run: task.id,
        };
        let kept = self.service.load(key).await.ok()?;
        Some((key, w::asked(&kept)?))
    }
    async fn suggestions(&self, scope: Scope) -> Result<IndexMap<ResourceId, Suggestion>> {
        let rows = self.service.proposals_in_space(scope).await?;
        Ok(rows.into_iter().map(|s| (s.id, s)).collect())
    }
    pub(super) async fn suggest(&self, state: &mut State) -> Result<()> {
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

    async fn details(
        &self,
        v: &mut CanvasView,
        c: &mut Card,
        metadata: Option<PageMetadata>,
        visible: bool,
    ) -> Result<bool> {
        let scope = v.scope;
        let card = c.id;
        if self.slot != 0 {
            c.open = self.fronts.get(&v.workspace.id) == Some(&card);
        }
        let visible = visible && v.visible.as_ref().is_none_or(|ids| ids.contains(&card));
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
                if let Some(page) = metadata {
                    if let Some(document) = page.document {
                        Arc::make_mut(&mut v.documents).insert(card, Arc::new(document));
                    }
                    if page.anonymous {
                        bindings.anonymous.insert(card);
                    }
                    Arc::make_mut(&mut v.positions).insert(card, (id, page.position));
                    Arc::make_mut(&mut v.addresses).insert(card, page.url);
                    return Ok(true);
                }
                let View::Page {
                    url,
                    scroll,
                    zoom,
                    document,
                    ..
                } = self.service.read(scope, Query::Page(id)).await?
                else {
                    return Err(Error::Missing);
                };
                if let Some(document) = document {
                    Arc::make_mut(&mut v.documents).insert(card, Arc::new(document));
                }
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
            CardKind::WorkflowBoard(_) if !visible => return Ok(false),
            CardKind::Task(_) | CardKind::Search(_) | CardKind::File(_) | CardKind::Piece(_)
                if !visible => {}
            CardKind::Task(id) => {
                let View::TaskPin(pin) = self.service.read(scope, Query::TaskPin(id)).await? else {
                    return Err(Error::Unavailable);
                };
                if let Some(pin) = pin {
                    c.title.clone_from(&pin.title);
                    Arc::make_mut(&mut v.pins).insert(card, pin);
                } else {
                    Arc::make_mut(&mut v.pins).remove(&card);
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
                if !matches!(c.origin, Origin::Agent(_)) {
                    c.title = subject.as_ref().map_or_else(
                        || zephium_search::search_name(&query, ""),
                        |s| s.display_name(),
                    );
                }
                if let Some(subject) = subject {
                    Arc::make_mut(&mut v.searches).insert(c.id, subject);
                } else {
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
            CardKind::Note(_) | CardKind::Image(_) | CardKind::Calendar => {}
            CardKind::Answer(_)
            | CardKind::Table(_)
            | CardKind::AgentSession(_)
            | CardKind::Objective(_)
            | CardKind::Artifact { .. } => return Ok(false),
        }
        Ok(true)
    }
    async fn talks(&self, scope: Scope) -> Result<BTreeSet<ResourceId>> {
        let View::Talks(runs) = self.service.read(scope, Query::Talks).await? else {
            return Err(Error::Unavailable);
        };
        Ok(runs.into_iter().collect())
    }
    /// Cards this change touched here and in another workspace.
    async fn moved(&self, scope: Scope, changes: &[Change]) -> Result<BTreeMap<CardId, Scope>> {
        let mut moved = BTreeMap::new();
        let mut to: Option<Scope> = None;
        for change in changes {
            let &Change::Card(w, id) = change else {
                continue;
            };
            if Some(w) == scope.workspace || !changes.iter().any(|c| matches!(c, Change::Card(here, card) if *card == id && Some(*here) == scope.workspace)) {
                continue;
            }
            if to.is_none_or(|to| to.workspace != Some(w)) {
                let all = Scope {
                    workspace: None,
                    ..scope
                };
                let View::Workspace(ws) = self.service.read(all, Query::Workspace(w)).await? else {
                    return Err(Error::Unavailable);
                };
                to = Some(Scope {
                    space: ws.space,
                    workspace: Some(w),
                    ..scope
                });
            }
            moved.extend(to.map(|to| (id, to)));
        }
        Ok(moved)
    }

    pub(super) async fn patch(&mut self, state: &mut State, op: Operation) -> Result<()> {
        if op.revision <= state.revision {
            return Ok(());
        }
        let scope = state.canvas.scope;
        let moved = self.moved(scope, &op.changes).await?;
        if op.revision != state.revision + 1 {
            *state = self.load(scope).await?;
            Arc::make_mut(&mut state.canvas).moved = Arc::new(moved);
            return Ok(());
        }
        if !moved.is_empty() {
            let v = Arc::make_mut(&mut state.canvas);
            Arc::make_mut(&mut v.moved).extend(moved);
        }
        let mut menu = false;
        let mut outline = false;
        let mut attention = false;
        let mut changes = op.changes;
        let mut refresh = Vec::new();
        for change in &changes {
            if let Change::Task(id) = change {
                let v = &state.canvas;
                for (&card, pin) in v.pins.iter() {
                    if v.card(card).is_some_and(|c| c.kind == CardKind::Task(*id))
                        || pin
                            .project
                            .as_ref()
                            .is_some_and(|(project, _)| project == id)
                    {
                        refresh.push(Change::Card(v.workspace.id, card));
                    }
                }
            }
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
                    && state.attention.workflows.contains_key(id)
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
                Change::Closed => {
                    let v = Arc::make_mut(&mut state.canvas);
                    v.closed = self.closed_pages(scope).await?;
                    v.revision = op.revision;
                }
                Change::Task(_) => {
                    attention = true;
                    outline = true;
                }
                Change::Knowledge(_) | Change::Learned(_) | Change::Workflow(_) => attention = true,
                Change::Resource(_) => {}
                Change::Space(_) => {
                    menu = true;
                    attention = true;
                }
                Change::App(_) => menu = true,
                Change::Visit(w, ms) => {
                    let places = Arc::make_mut(&mut state.places);
                    Arc::make_mut(&mut places.visits).insert(w, ms);
                    places.revision = op.revision;
                }
                Change::Groups(w) => {
                    if Some(w) == scope.workspace {
                        let mut raw = self
                            .service
                            .snapshot(scope)
                            .await?
                            .canvas
                            .ok_or(Error::Missing)?;
                        let v = Arc::make_mut(&mut state.canvas);
                        v.outline = raw.outline.into();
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
                            let id = card.id;
                            if let Some(c) = old.get(&card.id)
                                && c.changed == card.changed
                                && c.group == card.group
                            {
                                cards.push(c.clone());
                            } else if self
                                .details(v, &mut card, raw.pages.remove(&id), true)
                                .await?
                            {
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
                    outline |= card.is_none() || !v.bindings.cards.contains_key(&id);
                    if let Some(mut c) = card {
                        if matches!(c.kind, CardKind::Page(_))
                            && (!v.bindings.cards.contains_key(&id)
                                || v.bindings.anonymous.contains(&id))
                        {
                            self.anonymous(v).await?;
                        }
                        if !self.details(v, &mut c, None, true).await? {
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
                        if v.documents.contains_key(&id) {
                            Arc::make_mut(&mut v.documents).remove(&id);
                        }
                        if v.positions.contains_key(&id) {
                            Arc::make_mut(&mut v.positions).remove(&id);
                        }
                        if v.addresses.contains_key(&id) {
                            Arc::make_mut(&mut v.addresses).remove(&id);
                        }
                        Arc::make_mut(&mut v.pins).remove(&id);
                        if v.files.contains_key(&id) {
                            Arc::make_mut(&mut v.files).remove(&id);
                        }
                        if v.searches.contains_key(&id) {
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
                        let View::Workspace(mut ws) =
                            self.service.read(scope, Query::Workspace(id)).await?
                        else {
                            return Err(Error::Missing);
                        };
                        if self.slot != 0 {
                            ws.camera = state.canvas.workspace.camera;
                        }
                        attention |= state.canvas.workspace.name != ws.name;
                        if let Some(i) = state.places.active.iter().position(|w| w.id == id)
                            && (state.places.active[i].name != ws.name
                                || state.places.active[i].hint != ws.hint
                                || state.places.active[i].pages != ws.pages
                                || state.places.active[i].site != ws.site
                                || state.places.active[i].opened_ms != ws.opened_ms)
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
                        attention |= state
                            .attention
                            .tasks
                            .values()
                            .any(|(_, ws)| ws.as_ref().is_some_and(|(w, _)| *w == id));
                        menu = true
                    }
                }
            }
        }
        if outline {
            Arc::make_mut(&mut state.canvas).closed = self.closed_pages(scope).await?;
            let View::Outline(rows) = self.service.read(scope, Query::Outline).await? else {
                return Err(Error::Unavailable);
            };
            if rows != state.canvas.outline.as_ref() {
                Arc::make_mut(&mut state.canvas).outline = rows.into();
            }
            let talks = self.talks(scope).await?;
            if talks != *state.canvas.talks {
                Arc::make_mut(&mut state.canvas).talks = Arc::new(talks);
            }
        }
        if attention {
            let before = state.attention.clone();
            let mut next = self.attention(scope, op.revision, Some(&before)).await?;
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
    pub(super) async fn menu(&self, state: &mut State) -> Result<()> {
        let snap = self
            .service
            .snapshot(Scope {
                workspace: None,
                space: self.sidebar,
                ..state.canvas.scope
            })
            .await?;
        // Its days stand with a space, and don't change while one is in it.
        let days = match state.places.space == self.sidebar {
            true => state.places.days.clone(),
            false => {
                self.days(Scope {
                    space: self.sidebar,
                    ..state.canvas.scope
                })
                .await?
            }
        };
        let mut next = Places {
            days,
            visits: state.places.visits.clone(),
            revision: state.places.revision,
            space: self.sidebar,
            spaces: snap.spaces,
            active: rows(&snap.active, state.canvas.scope.workspace),
            removed_space: snap.removed_space,
            removed_workspace: snap.removed_workspace,
            apps: snap.apps,
            sidebar_scroll: snap.home.sidebar_scroll,
        };
        if state.canvas.app_pages.as_ref() != snap.home.pages
            || state.canvas.front_app != snap.home.app
        {
            Arc::make_mut(&mut state.canvas).bind_apps(*snap.home);
        }
        if *state.places != next {
            next.revision = snap.revision;
            state.places = Arc::new(next);
        }
        Ok(())
    }
}

impl CanvasView {
    fn bind_apps(&mut self, home: Home) {
        let bindings = Arc::make_mut(&mut self.bindings);
        for id in self.app_views.keys() {
            bindings.pages.remove(id);
            Arc::make_mut(&mut self.positions).remove(id);
            Arc::make_mut(&mut self.addresses).remove(id);
        }
        self.front_app = home
            .app
            .filter(|_| home.workspace == Some(self.workspace.id));
        self.app_pages = home.pages.into();
        let mut views = BTreeMap::new();
        for app in self.app_pages.iter().filter(|a| a.open) {
            bindings.pages.insert(app.view);
            Arc::make_mut(&mut self.positions).insert(app.view, (app.page, app.saved.position));
            Arc::make_mut(&mut self.addresses).insert(app.view, app.saved.url.clone());
            // Only for the existing full-page lookup. Never insert into bindings.cards.
            views.insert(
                app.view,
                Card {
                    id: app.view,
                    kind: CardKind::Page(app.page),
                    title: app.title.clone(),
                    origin: Origin::App(app.app),
                    group: GroupId::from(0),
                    bounds: Bounds {
                        x: 0,
                        y: 0,
                        width: 0,
                        height: 0,
                    },
                    placed_by: PlacedBy::System,
                    open: self.front_app == Some(app.app),
                    changed: self.revision,
                },
            );
        }
        self.app_views = Arc::new(views);
    }
}

// An abandoned blank has no row. Keep its identity for a window still
// using it, delayed writes, undo and the next request for an empty workspace.
pub(in crate::contract) fn rows(
    active: &[Workspace],
    current: Option<WorkspaceId>,
) -> Vec<WorkspaceRow> {
    active
        .iter()
        .filter(|w| {
            Some(w.id) == current || w.day.is_some() || !w.name.is_empty() || w.hint.is_some()
        })
        .map(WorkspaceRow::from)
        .collect()
}

impl Worker {
    pub(super) async fn visible(&self, state: &mut State, ids: Vec<CardId>) -> Result<()> {
        let wanted: std::collections::BTreeSet<_> = ids.into_iter().collect();
        if state.canvas.visible.as_deref() == Some(&wanted) {
            return Ok(());
        }
        let v = Arc::make_mut(&mut state.canvas);
        v.visible = None;
        Arc::make_mut(&mut v.searches).retain(|id, _| wanted.contains(id));
        Arc::make_mut(&mut v.pins).retain(|id, _| wanted.contains(id));
        Arc::make_mut(&mut v.files).retain(|id, _| wanted.contains(id));
        Arc::make_mut(&mut v.pieces).retain(|id, _| wanted.contains(id));
        Arc::make_mut(&mut v.boards).retain(|id, _| wanted.contains(id));
        for &id in &wanted {
            let Some(mut c) = v.row(id).cloned() else {
                continue;
            };
            if !matches!(
                c.kind,
                CardKind::File(_)
                    | CardKind::Task(_)
                    | CardKind::Piece(_)
                    | CardKind::WorkflowBoard(_)
                    | CardKind::Search(_)
            ) || v.searches.contains_key(&id)
                || v.pins.contains_key(&id)
                || v.files.contains_key(&id)
                || v.boards.contains_key(&id)
                || v.pieces.contains_key(&id)
            {
                continue;
            }
            if self.details(v, &mut c, None, true).await?
                && let Some(i) = v.cards.iter().position(|row| row.id == id)
            {
                Arc::make_mut(&mut v.cards)[i] = Arc::new(c);
            }
        }
        v.visible = Some(Arc::new(wanted));
        Ok(())
    }
}
