mod projection;
use super::*;
use crate::moments;
pub(super) use projection::rows;
use zephium_core::product as p;

pub(super) struct Worker {
    private: bool,
    service: Product,
    sidebar: SpaceId,
    slot: u8,
    cameras: BTreeMap<WorkspaceId, Camera>,
    fronts: BTreeMap<WorkspaceId, CardId>,
}
struct State {
    revision: Revision,
    places: Arc<Places>,
    canvas: Arc<CanvasView>,
    attention: Arc<Attention>,
}
struct Publisher {
    services: services::Services,
    runs: Feed<RunsView>,
    places: watch::Sender<Arc<Places>>,
    canvas: watch::Sender<Arc<CanvasView>>,
    attention: watch::Sender<Arc<Attention>>,
}
impl Publisher {
    fn new(state: &State, queue: &Queue, profile: &Profile) -> (Self, Feeds) {
        let places = watch::channel(state.places.clone());
        let canvas = watch::channel(state.canvas.clone());
        let attention = watch::channel(state.attention.clone());
        let feeds = Feeds {
            settings: profile.settings.feed(),
            levels: profile.zoom.feed(),
            lists: profile.lists.subscribe(),
            sites: profile.controls.feed(),
            looks: profile.looks.feed(),
            extensions: profile.extensions.feed(),
            downloads: profile.downloads.feed(),
            credentials: profile.credentials.feed(),
            passwords: profile.passwords.feed(),
            updates: profile.updates.feed.clone(),
            prompts: queue.prompts.subscribe(),
            history: profile.history.feed(),
            bookmarks: profile.bookmarks.feed(),
            profiles: profile.profiles.feed(),
            bringing: profile.migration.feed(),
            memory: profile.memory.feed(),

            runs: queue.runs.subscribe(),
            searches: profile.searches.feed(),
            app_sound: profile.app_views.subscribe(),
            pages: queue.pages.subscribe(),
            places: places.1,
            canvas: canvas.1,
            attention: attention.1,
            pending: queue.pending(),
        };
        (
            Self {
                services: services::Services::new(profile, feeds.clone()),
                runs: queue.runs.subscribe(),
                places: places.0,
                canvas: canvas.0,
                attention: attention.0,
            },
            feeds,
        )
    }
    fn restore(&self, state: &mut State, queue: &Queue) {
        state.places = self.places.borrow().clone();
        state.canvas = self.canvas.borrow().clone();
        state.attention = self.attention.borrow().clone();
        state.revision = queue.revision();
    }
    fn publish(&self, state: &State, queue: &Queue) {
        queue.publish(state.revision, || self.replace(state, queue));
    }
    fn replace(&self, state: &State, queue: &Queue) {
        fn replace<T>(tx: &watch::Sender<Arc<T>>, value: &Arc<T>) {
            if !Arc::ptr_eq(&tx.borrow(), value) {
                tx.send_replace(value.clone());
            }
        }
        replace(&self.places, &state.places);
        if self.canvas.borrow().scope != state.canvas.scope {
            queue.prompts.send_replace(Arc::default());
            queue.pages.send_replace(Arc::default());
            queue.locate(state.canvas.scope, false);
            let mut scoped = self.runs.borrow().scoped(state.canvas.scope);
            scoped
                .waiting
                .retain(|(key, _)| queue.receives(key.scope()));
            queue.runs.send_replace(Arc::new(scoped));
        }
        replace(&self.canvas, &state.canvas);
        replace(&self.attention, &state.attention);
    }
}
impl Window {
    pub async fn connect(profile: &Profile) -> Result<(Self, Writer)> {
        Self::restore(profile, None, None, None).await
    }
    pub async fn restore(
        profile: &Profile,
        requested: Option<u8>,
        scope: Option<Scope>,
        camera: Option<Camera>,
    ) -> Result<(Self, Writer)> {
        use std::sync::atomic::Ordering;
        let old = profile
            .slots
            .try_update(Ordering::AcqRel, Ordering::Acquire, |bits| {
                let slot = requested.unwrap_or(bits.trailing_ones() as u8);
                (slot < 32 && bits & (1 << slot) == 0).then(|| bits | (1 << slot))
            })
            .map_err(|_| Error::Unavailable)?;
        let slot = Slot(
            requested.unwrap_or(old.trailing_ones() as u8),
            profile.slots.clone(),
        );
        let desired = scope.filter(|s| s.profile == profile.id());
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
            let given = if !welcomes(profile) && !profile.private {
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
        let resume = desired
            .filter(|s| snap.spaces.iter().any(|v| v.id == s.space))
            .and_then(|s| s.workspace.map(|w| (s.space, w)))
            .or(service.resume().await?);
        scope.space = resume
            .map(|r| r.0)
            .unwrap_or(snap.spaces.first().ok_or(Error::Missing)?.id);
        let today = service
            .submit(scope, snap.revision, p::Intent::Today)
            .await?;
        let menu = service.snapshot(scope).await?;
        let mut revision = menu.revision;
        let shown: Vec<_> = profile
            .windows
            .borrow()
            .iter()
            .filter(|(_, s)| s.profile == scope.profile)
            .filter_map(|(_, s)| s.workspace)
            .collect();
        scope.workspace = if desired.is_none() && !shown.is_empty() {
            let free = today.workspace.filter(|w| !shown.contains(w));
            if free.is_none() {
                let made = service
                    .submit(scope, revision, Intent::CreateWorkspace(String::new()))
                    .await?;
                revision = made.revision;
                made.workspace
            } else {
                free
            }
        } else {
            resume
                .map(|r| r.1)
                .filter(|id| menu.active.iter().any(|w| w.id == *id))
                .or(today.workspace)
        };
        let drafts = service.field_drafts(slot.0, scope.profile).await?;

        let mut worker = Worker {
            private: profile.private,
            slot: slot.0,
            fronts: Default::default(),
            cameras: scope
                .workspace
                .zip(
                    camera
                        .filter(Camera::is_valid)
                        .filter(|_| Some(scope) == desired),
                )
                .into_iter()
                .collect(),
            service: service.clone(),
            sidebar: scope.space,
        };
        let state = worker.enter(scope, revision, None).await?;
        let mut queue = Queue::new(state.revision);
        queue.windows = profile.windows.clone();
        queue.locate(state.canvas.scope, true);
        let (mut publisher, feeds) = Publisher::new(&state, &queue, profile);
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
        if new && welcomes(profile) {
            // It stays new until the first start was gone through or skipped,
            // also over a restart.
            let _ = profile.settings.ask(SettingChange::Set(
                zephium_core::preferences::Preference::FirstStart,
                zephium_core::preferences::PreferenceValue::Text("pending".into()),
            ));
        }
        Ok((
            Self {
                sealed: false,
                slot: slot.0,
                private: profile.private,
                runs: profile.runs.clone(),
                searches: Arc::downgrade(&profile.searches),
                app_views: profile.app_views.clone(),
                temporary: profile.temporary(),
                export_store: Arc::downgrade(&profile.store),
                aside: super::library::Aside::here(),
                downloaded: Arc::downgrade(&profile.downloads),
                credentials: Arc::downgrade(&profile.credentials),
                passwords: profile.passwords.line(),
                looks: (profile.looks.line(), profile.looks.feed()),
                system: profile.system.clone(),
                issued,
                service,
                media: Arc::new(profile.media()),
                queue: queue.clone(),
                feeds,
                drafts,
            },
            Writer {
                recovery: (!profile.private).then(|| profile.product()),
                queue,
                task,
                _slot: slot,
            },
        ))
    }
}

impl Worker {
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
        *state = self
            .enter(scope, op.revision, state.canvas.scope.workspace)
            .await?;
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
            earlier: None,
            #[cfg(feature = "measure")]
            timing: None,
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
                Target::File(path) if crate::documents::pdf(&path) => {
                    Ask::Document(path, (0, 0), None)
                }
                Target::File(path) => {
                    let (name, bytes) = tokio::task::spawn_blocking(move || read_file(&path))
                        .await
                        .map_err(|_| Error::Unavailable)?
                        .map_err(|_| Error::Invalid)?;
                    Ask::Media(name, bytes, (0, 0), None)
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
            Ask::Visible(ids) => {
                if scope != state.canvas.scope {
                    return Err(Error::Conflict);
                }
                self.visible(state, ids).await?;
            }
            Ask::AsItWas(at) => {
                let (tell, told) = tokio::sync::oneshot::channel();
                let look = CanvasEdit::AsItWas(
                    at,
                    Box::new(move |was| {
                        let _ = tell.send(was);
                    }),
                );
                self.service.edit(scope, state.revision, look).await?;
                let was = told.await.map_err(|_| Error::Unavailable)?;
                done.earlier = Some(Box::new(was));
            }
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
                    // A preview draws only the card faces. Bound each of the five
                    // cached previews without mistaking a large workspace for an empty one.
                    let mut left = 2usize << 20;
                    let count = canvas
                        .cards
                        .iter()
                        .take_while(|c| {
                            let cost = size_of_val(*c) + c.title.capacity();
                            if cost > left {
                                return false;
                            }
                            left -= cost;
                            true
                        })
                        .count();
                    canvas.cards.truncate(count.max(1));
                    canvas.cards.shrink_to_fit();
                    // Where its pages lead, for one that begins with them.
                    let shown: std::collections::HashSet<_> =
                        canvas.cards.iter().map(|c| c.id).collect();
                    canvas.pages.retain(|id, page| {
                        let cost = size_of_val(&*page) + page.url.capacity();
                        let keep = shown.contains(id) && cost <= left;
                        left -= if keep { cost } else { 0 };
                        keep
                    });
                    canvas.outline.clear();
                    canvas.groups = Vec::new();
                    canvas.connections = Vec::new();
                    canvas.removed_since_open = Vec::new();
                    canvas.tasks_changed_since_open = Vec::new();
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
            Ask::Watch(ask) => {
                let op = self.service.change_watch(scope, ask).await?;
                *committed = true;
                if self.patch(state, op).await.is_err() {
                    *state = self.load(state.canvas.scope).await?;
                }
            }
            Ask::Remember(text) => {
                let op = self.service.remember(scope, text).await?;
                *committed = true;
                if self.patch(state, op).await.is_err() {
                    *state = self.load(state.canvas.scope).await?;
                }
            }
            Ask::Draft(place, body) => {
                self.service
                    .save_draft(self.slot, scope.profile, place, body)
                    .await?
            }
            Ask::Edit(Intent::Camera(camera)) if self.slot != 0 => {
                if !camera.is_valid() {
                    return Err(Error::Invalid);
                }
                let workspace = scope.workspace.ok_or(Error::Missing)?;
                self.cameras.insert(workspace, camera);
                if scope == state.canvas.scope {
                    Arc::make_mut(&mut state.canvas).workspace.camera = camera;
                }
            }
            Ask::Edit(Intent::SetOpen(card, open))
                if self.slot != 0 && state.canvas.app(card).is_none() =>
            {
                let workspace = scope.workspace.ok_or(Error::Missing)?;
                if open {
                    self.fronts.insert(workspace, card);
                } else if self.fronts.get(&workspace) == Some(&card) {
                    self.fronts.remove(&workspace);
                }
                if scope == state.canvas.scope {
                    let front = self.fronts.get(&workspace);
                    let canvas = Arc::make_mut(&mut state.canvas);
                    for row in Arc::make_mut(&mut canvas.cards) {
                        let shown = front == Some(&row.id);
                        if row.open != shown {
                            Arc::make_mut(row).open = shown;
                        }
                    }
                }
            }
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
                *state = self
                    .enter(scope, state.revision, state.canvas.scope.workspace)
                    .await?;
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
                scope.space = space;
                scope.workspace = op.workspace;
                *state = self
                    .enter(scope, op.revision, state.canvas.scope.workspace)
                    .await?;
                done.workspace = state.canvas.scope.workspace;
            }
            Ask::Today(space) => {
                if space != self.sidebar {
                    scope.space = space;
                    scope.workspace = None;
                    let today = self
                        .service
                        .submit(scope, state.revision, Intent::Today)
                        .await?;
                    let menu = self.service.snapshot(scope).await?;
                    scope.workspace = menu
                        .home
                        .workspace
                        .filter(|id| menu.active.iter().any(|w| w.id == *id))
                        .or(today.workspace);
                    *state = self
                        .enter(scope, menu.revision, state.canvas.scope.workspace)
                        .await?;
                } else {
                    self.switch(state, space, Intent::Today, committed).await?;
                }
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
                        | Ask::Undo
                        | Ask::Redo
                        | Ask::GoBackTo(_)
                        | Ask::TakeBackRun(_)
                        | Ask::BringBack(_)
                        | Ask::RemoveWorkspace(_)
                        | Ask::RestoreWorkspace(_)
                        | Ask::DropInto(..)
                        | Ask::TakeIn(..)
                        | Ask::Edit(Intent::Move { .. } | Intent::Gather { .. })
                );
                let edit = match ask {
                    Ask::Edit(Intent::Open {
                        origin: Origin::Field,
                        content: Open::Page { url, title },
                    }) if self.slot == 0 => CanvasEdit::OpenAddress { url, title },
                    Ask::OrderSpace(id, to) => CanvasEdit::OrderSpace(id, to),
                    Ask::RemoveSpace(id) => {
                        if id == self.sidebar {
                            return Err(Error::Conflict);
                        }
                        scope.space = id;
                        scope.workspace = None;
                        CanvasEdit::Intent(Intent::RemoveSpace)
                    }
                    Ask::RestoreSpace(id, rev) => {
                        if state
                            .places
                            .removed_space
                            .as_ref()
                            .is_none_or(|(s, r, _)| (*s, *r) != (id, rev))
                        {
                            return Err(Error::Conflict);
                        }
                        scope.space = id;
                        scope.workspace = None;
                        CanvasEdit::RestoreSpace(rev)
                    }
                    Ask::App(action) => CanvasEdit::App(action),
                    Ask::KeepAnswer(id, value) => CanvasEdit::KeepAnswer(id, value),
                    Ask::DropInto(cards, target) => CanvasEdit::Intent(Intent::Move {
                        cards,
                        to: Destination::Existing(target.id),
                    }),
                    Ask::ReorderRows(ids, after) => CanvasEdit::ReorderRows(ids, after),
                    Ask::RenameRow(id, name) => CanvasEdit::RenameRow(id, name),
                    Ask::ReorderRow { card, after } => CanvasEdit::ReorderRow { card, after },
                    Ask::SidebarScroll(scroll) => CanvasEdit::SidebarScroll(scroll),
                    Ask::Edit(Intent::Open {
                        origin: Origin::App(id),
                        content: Open::Page { .. },
                    }) => CanvasEdit::App(AppAction::Show(id)),
                    Ask::Edit(Intent::SetOpen(id, open))
                        if let Some(page) = state.canvas.app(id) =>
                    {
                        CanvasEdit::App(if open {
                            AppAction::Show(page.app)
                        } else {
                            AppAction::Hide(page.app)
                        })
                    }
                    Ask::Remove(ref ids)
                        if let [id] = ids.as_slice()
                            && let Some(page) = state.canvas.app(*id) =>
                    {
                        CanvasEdit::App(AppAction::Close(page.app))
                    }
                    Ask::Edit(Intent::Open {
                        origin: Origin::Card(parent),
                        content: Open::Page { url, title },
                    }) if state.canvas.app(parent).is_some_and(|p| p.open) => {
                        CanvasEdit::Intent(Intent::Open {
                            origin: Origin::Field,
                            content: Open::Page { url, title },
                        })
                    }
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
                        space.look = s.look;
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
                            plan: Default::default(),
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
                    Ask::Planner(_, edit) => CanvasEdit::Planner(edit),
                    Ask::Edit(intent) => CanvasEdit::Intent(intent),
                    Ask::DropText(text, bounds, from) => CanvasEdit::DropText(text, bounds, from),
                    Ask::Paper(text) => CanvasEdit::Paper(text),
                    Ask::KeepNote(answer, text) => CanvasEdit::KeepNote(answer, text),
                    Ask::Compare(cards, on) => CanvasEdit::Compare(cards, on),
                    Ask::Note {
                        note: Some(id),
                        text,
                    } => CanvasEdit::TypedNote(id, text.to_string()),
                    Ask::Note { note, text } => CanvasEdit::Note {
                        note,
                        text: text.to_string(),
                    },
                    Ask::Background(url) => CanvasEdit::Intent(Intent::Open {
                        origin: Origin::Field,
                        content: Open::Page {
                            url,
                            title: String::new(),
                        },
                    }),
                    Ask::Reopen(id, revision) => CanvasEdit::Reopen(id, revision),
                    Ask::Remove(ids) if self.private => CanvasEdit::RemovePrivate(ids),
                    Ask::Remove(ids) => CanvasEdit::Remove(ids),
                    Ask::Undo => CanvasEdit::Undo,
                    Ask::Redo => CanvasEdit::Redo,
                    Ask::GoBackTo(at) => CanvasEdit::GoBackTo(at),
                    Ask::TakeBackRun(run) => CanvasEdit::TakeBackRun(run),
                    Ask::Used(card) => CanvasEdit::Used(card),
                    Ask::BringBack(ids) => CanvasEdit::BringBack(ids),
                    Ask::Place(moves) => CanvasEdit::Place(moves),
                    Ask::Grow(id, size) => CanvasEdit::Grow(id, size),
                    Ask::TakeIn(cards, name) => CanvasEdit::TakeIn(cards, name),
                    Ask::Visit(card, changed) => CanvasEdit::Visit { card, changed },
                    Ask::Document(path, center, replace) => {
                        let read = tokio::task::spawn_blocking(move || {
                            let document = crate::documents::remember(path)?;
                            if replace.is_some() {
                                crate::documents::resolve(Arc::new(document.clone())).ok()?;
                            }
                            Some(document)
                        });
                        let document =
                            tokio::time::timeout(std::time::Duration::from_secs(15), read)
                                .await
                                .map_err(|_| Error::Unavailable)?
                                .map_err(|_| Error::Unavailable)?
                                .ok_or(Error::Invalid)?;
                        CanvasEdit::Document(document, center, replace)
                    }
                    Ask::Media(name, bytes, center, from) => CanvasEdit::Media {
                        name,
                        bytes,
                        center,
                        from,
                    },
                    Ask::Reorder { workspace, to } => CanvasEdit::Reorder { workspace, to },
                    Ask::RemoveWorkspace(w) | Ask::RestoreWorkspace(w) => {
                        scope.workspace = Some(w);
                        CanvasEdit::Intent(if matches!(ask, Ask::RemoveWorkspace(_)) {
                            Intent::RemoveWorkspace
                        } else {
                            Intent::UndoRemoveWorkspace
                        })
                    }
                    Ask::Set(_)
                    | Ask::ResetSiteZoom(_)
                    | Ask::Site(_)
                    | Ask::Look(_)
                    | Ask::Extension(_)
                    | Ask::Download(_)
                    | Ask::CheckUpdates
                    | Ask::History(_)
                    | Ask::Bookmarks(_)
                    | Ask::Profiles(_)
                    | Ask::Bring(_)
                    | Ask::Memory(_)
                    | Ask::Run(_)
                    | Ask::External(_)
                    | Ask::Decide { .. }
                    | Ask::Watch(_)
                    | Ask::Remember(_)
                    | Ask::Draft(..)
                    | Ask::Position(..)
                    | Ask::Visible(_)
                    | Ask::Peek(_)
                    | Ask::AsItWas(_)
                    | Ask::Enter(_)
                    | Ask::NewSpace(_)
                    | Ask::Today(_) => return Err(Error::Invalid),
                };
                let making = matches!(edit, CanvasEdit::App(AppAction::Make(_)));
                let takes_back = matches!(edit, CanvasEdit::Undo);
                let showing = match &edit {
                    CanvasEdit::App(AppAction::Show(id) | AppAction::Home(id)) => Some(*id),
                    _ => None,
                };
                let report = self
                    .service
                    .edit_report(scope, base.unwrap_or(state.revision), edit)
                    .await?;
                #[cfg(feature = "measure")]
                {
                    done.timing = report.timing;
                }
                let op = report.operation;
                *committed = true;
                done.workspace = op.workspace.or(scope.workspace);
                done.card = op.changes.iter().find_map(|c| {
                    if let Change::Card(_, id) = c {
                        Some(*id)
                    } else {
                        None
                    }
                });
                // What made the workspace in front was taken back, so there is
                // none any more.
                let here = scope.workspace.map(Change::Workspace);
                let is_unmade = takes_back
                    && here.is_some_and(|here| op.changes.contains(&here))
                    && self.load(scope).await.is_err();
                if is_unmade {
                    self.switch(state, scope.space, Intent::Today, committed)
                        .await?;
                    done.workspace = state.canvas.scope.workspace;
                } else if self.patch(state, op).await.is_err()
                    || (menu && self.menu(state).await.is_err())
                {
                    // Recover a missed projection without replaying a committed edit.
                    *state = self.load(state.canvas.scope).await?;
                }
                if making {
                    done.card = state.canvas.front();
                }
                if let Some(app) = showing {
                    done.card = state
                        .canvas
                        .app_pages
                        .iter()
                        .find(|p| p.app == app && p.open)
                        .map(|p| p.view);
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
            Ask::Media(name, bytes, center, from) => {
                Ask::Media(std::mem::take(name), std::mem::take(bytes), *center, *from)
            }
            other => other.clone(),
        };
        // Only reuse a normal page in this workspace. Opening an address
        // must never expose an unvisited search result or another space.
        let reuse = match &ask {
            Ask::Edit(Intent::Open {
                origin: Origin::Field,
                content: Open::Page { url, .. },
            }) if state.canvas.scope == cmd.scope
                && tx
                    .services
                    .feeds
                    .settings
                    .borrow()
                    .value
                    .enabled(zephium_core::preferences::Preference::SwitchOpen) =>
            {
                state
                    .canvas
                    .cards
                    .iter()
                    .find(|c| {
                        matches!(c.kind, CardKind::Page(_))
                            && !state.canvas.bindings.anonymous.contains(&c.id)
                            && state.canvas.addresses.get(&c.id) == Some(url)
                    })
                    .map(|c| c.id)
            }
            _ => None,
        };
        let ask = reuse.map_or(ask, |id| Ask::Edit(Intent::SetOpen(id, true)));
        let outcome = match self
            .execute(state, cmd.scope, cmd.base, ask, &mut committed)
            .await
        {
            Ok(mut done) => {
                done.card = reuse.or(done.card);
                Outcome::Done(done)
            }
            Err(error) => {
                self.sidebar = previous;
                if !committed
                    && retryable
                    && (matches!(error, Error::Capacity | Error::Unavailable)
                        || error == Error::Conflict
                            && cmd.base.is_none()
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
        queue.complete_with(cmd, outcome, || {
            tx.replace(state, queue);
            Some(state.revision)
        });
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
                self.0.retire();
                self.0.disconnect()
            }
        }
        let _connected = Connected(queue.clone());
        let mut midnight = moments::midnight_ms();
        let mut clock = moments::clock();
        let mut windows = queue.windows.subscribe();
        let mut runs = book.views.subscribe();
        runs.mark_changed();
        let mut commands = tokio::task::JoinSet::new();
        let mut last_edit: Option<oneshot::Receiver<()>> = None;
        let mut changes = tx.services.feeds.clone();
        let mut pending = tokio::task::JoinSet::new();
        let mut closing = false;
        loop {
            if closing && commands.is_empty() && pending.is_empty() {
                break;
            }
            tokio::select! {
                Some(reply)=pending.join_next()=>{
                    let Ok((cmd,outcome))=reply else {return false;};
                    queue.finish_run(cmd,outcome);
                    continue;
                }
                Ok(())=changes.app_sound.changed()=>{queue.signal();continue;}
                Ok(())=changes.searches.changed()=>{queue.signal();continue;}
                Ok(())=changes.settings.changed()=>{queue.signal();continue;}
                Ok(())=changes.levels.changed()=>{queue.signal();continue;}
                Ok(())=changes.lists.changed()=>{queue.signal();continue;}
                Ok(())=changes.sites.changed()=>{queue.signal();continue;}
                Ok(())=changes.looks.changed()=>{queue.signal();continue;}
                Ok(())=changes.extensions.changed()=>{queue.signal();continue;}
                Ok(())=changes.downloads.changed()=>{queue.signal();continue;}
                Ok(())=changes.credentials.changed()=>{queue.signal();continue;}
                Ok(())=changes.passwords.changed()=>{queue.signal();continue;}
                Ok(())=changes.updates.changed()=>{queue.signal();continue;}
                Ok(())=changes.history.changed()=>{queue.signal();continue;}
                Ok(())=changes.bookmarks.changed()=>{queue.signal();continue;}
                Ok(())=changes.profiles.changed()=>{queue.signal();continue;}
                Ok(())=changes.bringing.changed()=>{queue.signal();continue;}
                Ok(())=changes.memory.changed()=>{queue.signal();continue;}
                next = queue.next(), if !closing => {
                    let Some(entry) = next else {
                        closing = true;
                        continue;
                    };
                    if pending.len() >= 32 && services::Services::owns(&entry.ask) {
                        queue.complete(entry, Outcome::Refused(Refusal::Busy));
                        continue;
                    }
                    if let Some(result)=tx.services.submit(&entry.ask) {
                        queue.start_run(&entry.ask);
                        pending.spawn(services::settle(entry,result,state.revision));
                        continue;
                    }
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
                            matches!(ask, RunAsk::Adjust(..)).then(|| {
                                let (tx, rx) = oneshot::channel();
                                (last_edit.replace(rx), tx)
                            });
                        queue.start_run(&entry.ask);
                        commands.spawn(async move {
                            let _turn = if let Some((before, release)) = edit {
                                if let Some(before) = before {
                                    let _ = before.await;
                                }
                                Some(release)
                            } else {
                                None
                            };
                            // An answer goes to where it was asked.
                            let scope = match &ask {
                                RunAsk::Reply(key, _) => key.scope(),
                                _ => entry.scope,
                            };
                            let result = book.apply(scope, entry.base,ask).await;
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
                            earlier: None,
                            #[cfg(feature = "measure")]
                            timing: None,
                        }),
                        Err(why) => Outcome::Refused(why),
                    };
                    queue.finish_run(entry, outcome);
                    continue;
                }
                Ok(()) = windows.changed() => {
                    queue.project_runs(state.canvas.scope, &runs.borrow());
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
                _ = async {
                    tokio::select! {
                        _ = moments::until(midnight) => {}
                        _ = clock.changed() => {}
                    }
                } => {
                    midnight = moments::now_ms() + 60_000;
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
                    midnight = moments::midnight_ms();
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
        let saved = self
            .service
            .edit(state.canvas.scope, state.revision, CanvasEdit::Leave)
            .await;
        saved.is_ok() && queue.clean()
    }
}
/// A development copy begins at once, as one that is thrown away: the first
/// start looks for other browsers on this computer before anybody asks.
fn welcomes(profile: &Profile) -> bool {
    !profile.temporary() && (cfg!(test) || !crate::launch::development())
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
            private: profile.private,
            slot: 0,
            fronts: Default::default(),
            cameras: Default::default(),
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
        let (tx, feeds) = Publisher::new(&state, &queue, &profile);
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

#[cfg(test)]
#[tokio::test]
#[ignore = "windowless workspace load measurement"]
async fn workspace_open_cost() {
    let (dir, _temp) = crate::ProfileDirectory::throwaway().unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let (link, writer) = Window::connect(&profile).await.unwrap();
    let scope = link.current().canvas.scope;
    assert!(writer.finish().await);
    let mut worker = Worker {
        private: profile.private,
        slot: 0,
        fronts: Default::default(),
        cameras: Default::default(),
        service: profile.product(),
        sidebar: scope.space,
    };
    let mut previous = 0;
    for count in [10, 100, 1000] {
        let rev = worker.service.snapshot(scope).await.unwrap().revision;
        worker
            .service
            .submit(
                scope,
                rev,
                Intent::Open {
                    origin: Origin::Field,
                    content: Open::Batch(
                        (previous..count)
                            .map(|i| {
                                (
                                    Open::Page {
                                        url: format!("https://example.org/{i}"),
                                        title: format!("Sample {i}"),
                                    },
                                    None,
                                )
                            })
                            .collect(),
                    ),
                },
            )
            .await
            .unwrap();
        previous = count;
        let mut times = Vec::new();
        for _ in 0..11 {
            let start = std::time::Instant::now();
            let state = worker.load(scope).await.unwrap();
            times.push(start.elapsed());
            assert_eq!(state.canvas.positions.len(), count);
        }
        times.sort();
        eprintln!("{count} pages, median {:?}", times[5]);
    }
    drop(worker);
    assert!(profile.close().await);
}
