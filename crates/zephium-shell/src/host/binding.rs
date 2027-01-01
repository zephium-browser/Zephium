use super::*;
use std::{sync::Arc, time::Duration};
use zephium_host::contract::{
    Ask, Asked, Attention, CanvasView, Done, Frame, Outcome, PendingView, Places, Refusal, Ticket,
};

type Resume = Box<dyn FnOnce(&mut Shell, Option<Done>, &mut Window, &mut Context<Shell>)>;
pub(crate) struct Waiting {
    pub(super) asked: Asked,
    resume: Option<Resume>,
    quiet: bool,
}

pub(super) struct Models {
    places: Entity<Arc<Places>>,
    canvas: Entity<Arc<CanvasView>>,
    attention: Entity<Arc<Attention>>,
    pending: Entity<Arc<PendingView>>,
    pages: Entity<Arc<zephium_host::contract::PagesView>>,
    runs: Entity<Arc<zephium_host::contract::RunsView>>,
    pub(super) settings: Entity<Arc<zephium_host::owner::State<zephium_host::settings::Settings>>>,
    pub(super) sites: Entity<Arc<zephium_host::owner::State<zephium_host::sites::SiteState>>>,
    pub(super) extensions:
        Entity<Arc<zephium_host::owner::State<zephium_host::extensions::Extensions>>>,
    pub(super) downloads:
        Entity<Arc<zephium_host::owner::State<zephium_host::downloads::Downloads>>>,
    pub(super) updates: Entity<Arc<zephium_host::updates::Status>>,
    pub(super) credentials: Entity<Arc<zephium_host::credentials::Credentials>>,
    pub(super) prompts: Entity<Arc<zephium_host::contract::Prompts>>,
}
impl Models {
    pub(super) fn new(frame: &Frame, cx: &mut Context<Shell>) -> Self {
        Self {
            places: cx.new(|_| frame.places.clone()),
            canvas: cx.new(|_| frame.canvas.clone()),
            attention: cx.new(|_| frame.attention.clone()),
            pending: cx.new(|_| frame.pending.clone()),
            pages: cx.new(|_| frame.pages.clone()),
            runs: cx.new(|_| frame.runs.clone()),
            settings: cx.new(|_| frame.settings.clone()),
            sites: cx.new(|_| frame.sites.clone()),
            extensions: cx.new(|_| frame.extensions.clone()),
            downloads: cx.new(|_| frame.downloads.clone()),
            updates: cx.new(|_| frame.updates.clone()),
            credentials: cx.new(|_| frame.credentials.clone()),
            prompts: cx.new(|_| frame.prompts.clone()),
        }
    }
}
fn apply<T: 'static>(model: &Entity<Arc<T>>, value: &Arc<T>, cx: &mut Context<Shell>) -> bool {
    if Arc::ptr_eq(model.read(cx), value) {
        return false;
    }
    model.update(cx, |v, cx| {
        *v = value.clone();
        cx.notify()
    });
    true
}

impl Shell {
    /// Tells `news` of what this window redraws for, and of what its runs
    /// take in, their streamed words too.
    pub fn over_hear(
        shell: &Entity<Self>,
        news: impl Fn(&mut gpui::App) + 'static,
        cx: &mut gpui::App,
    ) -> gpui::Subscription {
        let news = std::rc::Rc::new(news);
        let runs = shell.read(cx).models.runs.clone();
        let also = news.clone();
        gpui::Subscription::join(
            gpui::App::observe(cx, shell, move |_, cx| news(cx)),
            gpui::App::observe(cx, &runs, move |_, cx| also(cx)),
        )
    }

    pub(super) fn shortcut(&self, id: &str) -> gpui::SharedString {
        self.keys_of(id).unwrap_or_default()
    }

    /// The profile this window belongs to, once there is more than one.
    pub(crate) fn profile_name(&self) -> Option<String> {
        let profiles = &self.store.state.profiles.value.profiles;
        let mine = self.store.scope().0.profile;
        let mine = profiles.iter().find(|p| p.id == mine);
        mine.filter(|_| profiles.len() > 1).map(|p| p.name.clone())
    }

    /// What tells this window from the others in the system's lists.
    pub(crate) fn window_title(&self) -> String {
        let name = if self.store.link.private {
            "Private window".to_owned()
        } else {
            let here = (&self.store.state.canvas.workspace).into();
            let here = self.name_of(&here).to_string();
            match self.profile_name() {
                Some(profile) => format!("{here} — {profile}"),
                None => here,
            }
        };
        if cfg!(target_os = "windows") {
            format!("{name} — Zephium")
        } else {
            name
        }
    }

    pub fn search_source(&self) -> Option<zephium_host::cards::WorkspaceSearch> {
        let (scope, rev) = self.store.scope();
        Some(self.pages.borrow().search()?.workspace(scope, rev))
    }

    pub fn subject(&self, id: CardId) -> Option<zephium_host::cards::SearchView<'_>> {
        self.store.state.canvas.search(id)
    }

    pub fn piece(&self, card: CardId) -> Option<&zephium_core::product::Piece> {
        self.store.piece(card)
    }

    pub fn runs(&self) -> Option<crate::pages::runs::Runs> {
        self.pages.borrow().runs()
    }
    pub fn run_cards(&self) -> &indexmap::IndexMap<CardId, zephium_core::product::Card> {
        &self.store.state.canvas.run_cards
    }
    pub fn workflows(&self) -> Option<crate::pages::workflows::Workflows> {
        let (scope, _) = self.store.scope();
        let card = self
            .place
            .card()
            .filter(|id| self.pages.borrow().exists(*id));
        self.pages.borrow().workflows(scope, card)
    }

    pub fn downloads(
        &self,
        call: zephium_core::downloads::DownloadCall,
        done: zephium_core::downloads::DownloadCompletion,
    ) -> bool {
        self.pages.borrow().downloads(call, done)
    }

    /// Shows what the live pages ask now, and drops what they no longer ask.
    fn show_prompts(
        &mut self,
        old: &Frame,
        frame: &Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for prior in &old.prompts.entries {
            if !frame
                .prompts
                .entries
                .iter()
                .any(|p| p.ticket == prior.ticket)
            {
                self.withdraw(prior.card, prior.ticket.id(), cx);
            }
        }
        for prompt in &frame.prompts.entries {
            if old
                .prompts
                .entries
                .iter()
                .any(|p| p.ticket == prompt.ticket)
            {
                continue;
            }
            let (site, question) = plain(prompt.question.clone());
            self.ask(prompt.card, prompt.ticket.id(), site, question, window, cx);
        }
    }

    /// Hands an answered sheet back to the page that asked.
    /// False when the sheet was not a live page's.
    pub(super) fn settle(
        &mut self,
        card: CardId,
        id: u64,
        question: &ask::Question,
        answer: &ask::Answer,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        use crate::pages::Answer as To;
        if self.password_chosen(card, id, answer, cx).is_some() {
            return Some(true);
        }
        let ticket = self
            .store
            .state
            .prompts
            .entries
            .iter()
            .find(|p| p.card == card && p.ticket.id() == id)?
            .ticket;
        let answer = match answer {
            ask::Answer::Proceed if matches!(question, ask::Question::Stuck) => To::EndProcess,
            ask::Answer::Deny if matches!(question, ask::Question::Keep { .. }) => To::Never,
            ask::Answer::Always | ask::Answer::Never => {
                let allow = matches!(answer, ask::Answer::Always);
                let asked =
                    self.pages
                        .borrow_mut()
                        .remember_permission(&self.store.link, ticket, allow);
                let Some(asked) = asked else {
                    // A private window keeps nothing, but holds to it while
                    // it is open.
                    let file = matches!(question, ask::Question::Download { .. });
                    return Some(
                        file && !allow
                            && self
                                .pages
                                .borrow_mut()
                                .answer(&self.store.link, ticket, To::Never),
                    );
                };
                self.track(
                    asked,
                    false,
                    Some(Box::new(move |s, done, _, cx| {
                        if done.is_none() {
                            s.notice(
                                if allow {
                                    "Allowed this time. Couldn’t save the permission."
                                } else {
                                    "Blocked this time. Couldn’t save the decision."
                                },
                                cx,
                            )
                        }
                    })),
                );
                return Some(true);
            }
            ask::Answer::Allow
            | ask::Answer::Proceed
            | ask::Answer::Save
            | ask::Answer::Open
            | ask::Answer::Choose => To::AllowOnce,
            ask::Answer::Deny
            | ask::Answer::Back
            | ask::Answer::Cancel
            | ask::Answer::Account(_) => To::Deny,
            ask::Answer::Text(text) => To::Text(text.clone()),
            ask::Answer::Credentials { name, password } => {
                zephium_core::http_auth::HttpCredentials::new(name.clone(), password.0.clone())
                    .map_or(To::Deny, To::SignIn)
            }
        };
        Some(
            self.pages
                .borrow_mut()
                .answer(&self.store.link, ticket, answer),
        )
    }

    pub(crate) fn page_moved(&mut self, id: CardId, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.sealed() {
            return;
        }
        if self.place.card() == Some(id) && !self.pages.borrow().exists(id) {
            self.go_back(window, cx);
        }
        self.canvas.update(cx, |_, cx| cx.notify());
        cx.notify();
    }
    /// The look and the keys are the app's: they follow the window in front.
    pub fn activated(&mut self, cx: &mut Context<Self>) {
        self.settings_changed(cx);
        self.read_people(cx);
    }
    pub fn window_state(&self) -> (u8, zephium_core::product::Scope, m::Camera, Option<CardId>) {
        let canvas = &self.store.state.canvas;
        let camera = self
            .store
            .camera
            .get()
            .filter(|(w, ..)| *w == canvas.workspace.id)
            .map_or(canvas.workspace.camera, |(_, _, c)| c);
        (
            self.store.link.slot(),
            canvas.scope,
            camera,
            self.place
                .card()
                .filter(|_| !matches!(self.place, Place::Closing(_))),
        )
    }
    pub fn save_camera(&self, cx: &gpui::App) {
        let product = &self.store;
        let canvas = self.canvas.read(cx);
        // On its way somewhere, that is where they are to find it again.
        let camera = canvas.heading();
        let value = m::Camera {
            x: camera.center.x.round() as i32,
            y: camera.center.y.round() as i32,
            zoom_milli: (camera.zoom() * 1000.).round().clamp(1., 65535.) as u16,
            at: self.landmark(camera),
        };

        let view = &product.state.canvas;
        let workspace = view.workspace.id;
        let previous = product
            .camera
            .get()
            .filter(|(w, ..)| *w == workspace)
            .map_or(view.workspace.camera, |(_, _, c)| c);
        if previous != value {
            let ticket = self.enqueue(Ask::Edit(Intent::Camera(value)));
            product.camera.set(Some((workspace, ticket, value)));
        }
    }
    pub(super) fn listen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let product = &mut self.store;
        self.field.restore(std::mem::take(&mut product.link.drafts));
        self.pages
            .borrow_mut()
            .bind(&product.link, cx.weak_entity());
        let mut changes = product.link.changes();
        changes.mark_changed();
        // The first frame is drawn as the person set things.
        let frame = self.store.state.clone();
        self.browser_changed(&frame, window, cx);
        self.updates = Some(cx.spawn_in(window, async move |this, cx| {
            // The watch channel coalesces bursts. Applying a projection and
            // settling its receipts must never depend on the display link.
            while changes.changed().await.is_ok() {
                if this
                    .update_in(cx, |s, w, cx| s.take_answers(w, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
        self.take_orders(window, cx);
        let startup = if self.store.launching && !self.store.link.private {
            self.store.state.settings.value.value(Preference::Startup)
        } else {
            Preference::Startup.spec().default_value()
        };
        if matches!(&startup,PreferenceValue::Text(v) if v=="pages") {
            if let PreferenceValue::Text(words) = self
                .store
                .state
                .settings
                .value
                .value(Preference::StartupPages)
            {
                for url in zephium_core::preferences::startup_pages(&words) {
                    self.open_page(url, Origin::Field);
                }
            }
        } else if matches!(&startup,PreferenceValue::Text(v) if v=="continue") {
            if let Some(front) = self.store.restore.take() {
                if let Some(id) = front {
                    self.show_page(id, window, cx);
                }
            } else {
                self.restore_open(window, cx);
            }
        }
        self.restore_scroll();
        self.ask_visible(cx);
    }
    fn restore_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.store.state.canvas.front() {
            self.show_page(id, window, cx);
        }
    }

    pub(super) fn enqueue(&self, ask: Ask) -> Ticket {
        let quiet = matches!(
            ask,
            Ask::Visible(_)
                | Ask::Position(..)
                | Ask::Draft(..)
                | Ask::Edit(Intent::PageChanged { .. })
        );
        self.track(self.store.link.ask(ask), quiet, None)
    }
    pub(super) fn group(&self, cards: Vec<CardId>) {
        self.enqueue(Ask::Edit(Intent::Split {
            cards,
            name: "Group".into(),
        }));
    }
    pub(super) fn then(
        &self,
        ask: Ask,
        resume: impl FnOnce(&mut Self, Option<Done>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.track(self.store.link.ask(ask), false, Some(Box::new(resume)));
    }
    pub(super) fn then_page(
        &self,
        ask: Ask,
        foreground: bool,
        resume: impl FnOnce(&mut Self, Option<Done>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.store.link.sealed() {
            return;
        }
        let asked = self.store.link.ask(ask).open_in_front(foreground);
        self.track(asked, false, Some(Box::new(resume)));
    }
    pub(super) fn track(&self, asked: Asked, quiet: bool, resume: Option<Resume>) -> Ticket {
        let ticket = asked.ticket;
        if !quiet {
            self.connected.agent.latest.set(Some(ticket));
        }
        self.waiting_edits.borrow_mut().push(Waiting {
            asked,
            resume,
            quiet,
        });
        ticket
    }
    pub(super) fn preview(&self, w: WorkspaceId) -> Option<&zephium_core::product::Canvas> {
        if let Some(preview) = self.store.previews.get(&w) {
            return preview.as_deref();
        }
        if !self.store.link.sealed() && self.store.requested.get().is_none() {
            self.store.requested.set(Some(w));
            let revision = self.store.state.revision;
            let asked = self.store.link.ask(Ask::Peek(w));
            self.track(
                asked,
                true,
                Some(Box::new(move |this, done, _, cx| {
                    this.store.requested.set(None);
                    if this.store.state.revision == revision {
                        let previews = &mut this.store.previews;
                        let value = done.and_then(|d| d.preview).filter(|c| !c.cards.is_empty());
                        // Three Continue tiles, plus pinned and hovered workspaces.
                        if value.is_some()
                            && previews.values().flatten().count() >= 5
                            && let Some(i) = previews.values().position(Option::is_some)
                        {
                            previews.shift_remove_index(i);
                        }
                        // Cap empty lookups too.
                        if previews.len()
                            * size_of::<(WorkspaceId, Option<Box<zephium_core::product::Canvas>>)>()
                            >= 64 << 10
                        {
                            previews.shift_remove_index(0);
                        }
                        previews.insert(w, value);
                    }
                    cx.notify()
                })),
            );
        }
        None
    }

    #[cfg(debug_assertions)]
    pub fn take_news(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_answers(window, cx);
    }

    /// Stop the producers before yielding to the writer. In particular a
    /// queued Arrived, a late engine reply or a receipt callback cannot open a
    /// second page after the last window record has been taken.
    pub fn seal_pages(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl Future<
        Output = std::result::Result<Option<(zephium_core::product::Scope, CardId)>, m::Error>,
    > + use<> {
        self.cancel_voice(cx);
        let waiting = self.finish_tasks(cx);
        let starting = self.starting_task();
        self.updates.take();
        self.orders.take();
        self._subs.clear();
        self.details_at_rest.take();
        self.captures.clear();
        self.decoding.clear();
        self.reads.clear();
        let pending = std::mem::take(self.waiting_edits.get_mut());
        // Include transitions that never reached Arrived. Even an arrived
        // page can differ from the last queued change if it was selected
        // again before a previous selection reached the projection.
        let mut front = self.store.state.canvas.front();
        for (id, open) in pending.iter().filter_map(|w| w.asked.open_change()) {
            if open {
                front = Some(id);
            } else if front == Some(id) {
                front = None;
            }
        }
        let transition = match self.place {
            Place::Open(id) | Place::Opening(id) if front != Some(id) => Some((id, true)),
            Place::Closing(id) => Some((id, false)),
            _ => None,
        }
        .map(|(id, open)| self.store.link.ask(Ask::Edit(Intent::SetOpen(id, open))));
        // Closing the last card defers its removal until the return trip
        // ends. The animation will no longer deliver that request.
        let removal = self
            .remove_after
            .take()
            .filter(|id| self.place == Place::Closing(*id))
            .map(|id| self.store.link.ask(Ask::Remove(vec![id])));
        let valid = waiting.is_some();
        let tasks = zephium_host::contract::FinalTasks {
            waiting: waiting.unwrap_or_default(),
            starting,
        };
        let saving = self.store.link.finish_open(
            pending
                .into_iter()
                .map(|w| w.asked)
                .chain(transition)
                .chain(removal)
                .collect(),
            tasks,
        );
        async move {
            let selection = saving.await?;
            if !valid {
                return Err(m::Error::Unavailable);
            }
            Ok(selection)
        }
    }

    pub fn take_answers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.sealed() {
            return;
        }
        let old = self.store.state.clone();
        let mut ready = Vec::new();
        let frame = self.store.link.advance_with(|| {
            self.waiting_edits.get_mut().retain_mut(|e| {
                let outcome = match e.asked.settled.try_recv() {
                    Ok(outcome) => outcome,
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty) => return true,
                    Err(_) => Outcome::Failed(m::Error::Unavailable),
                };
                ready.push((e.asked.ticket, outcome, e.quiet, e.resume.take()));
                false
            });
        });
        self.browser_changed(&frame, window, cx);
        let places = apply(&self.models.places, &frame.places, cx);
        let canvas = apply(&self.models.canvas, &frame.canvas, cx);
        let attention = apply(&self.models.attention, &frame.attention, cx);
        let pending = apply(&self.models.pending, &frame.pending, cx);
        apply(&self.models.settings, &frame.settings, cx);
        apply(&self.models.sites, &frame.sites, cx);
        apply(&self.models.extensions, &frame.extensions, cx);
        apply(&self.models.downloads, &frame.downloads, cx);
        apply(&self.models.updates, &frame.updates, cx);
        apply(&self.models.credentials, &frame.credentials, cx);
        let mut rollback = false;
        for (ticket, outcome, _, _) in &ready {
            let count = self.store.placing.len();
            self.store.placing.retain(|_, (t, _)| t != ticket);
            rollback |= self.store.placing.len() != count;
            if let Some((workspace, t, _)) = self.store.camera.get()
                && t == *ticket
            {
                self.store.camera.set(None);
                // A late refusal must not reset an open page or its return view.
                if workspace == frame.canvas.workspace.id
                    && self.place == Place::Canvas
                    && !matches!(outcome, Outcome::Done(_))
                {
                    self.restore_camera(frame.canvas.workspace.camera, cx);
                }
            }
        }
        if old.revision != frame.revision || old.canvas.scope != frame.canvas.scope {
            self.store.previews.clear();
        }
        self.store.state = frame.clone();
        if !Arc::ptr_eq(&old.settings, &frame.settings) {
            let before = &old.settings.value;
            let now = &frame.settings.value;
            if before.value(Preference::Tools) != now.value(Preference::Tools) {
                self.read_pins(&now.value(Preference::Tools), cx);
            }
            if before.value(Preference::Coders) != now.value(Preference::Coders) {
                self.read_coders();
            }
            if before.value(Preference::Width) != now.value(Preference::Width) {
                self.read_width(&now.value(Preference::Width), cx);
            }
            if before.value(Preference::Sidebar) != now.value(Preference::Sidebar) {
                self.follow_kept(cx);
            }
        }
        let placed = !self.store.placing.is_empty() || !self.store.seats.is_empty();
        if placed && !canvas && !rollback {
            Arc::make_mut(&mut self.store.state).canvas = old.canvas.clone();
        } else {
            self.store.show_placing();
        }
        if apply(&self.models.prompts, &frame.prompts, cx) {
            self.show_prompts(&old, &frame, window, cx);
        }
        if apply(&self.models.pages, &frame.pages, cx) {
            self.pages.borrow_mut().drawn = frame.pages.clone();
            self.prune_stops();
            self.captures
                .retain(|id, _| frame.pages.cards.contains_key(id));
            self.decoding
                .retain(|id, _| frame.pages.cards.contains_key(id));
            self.follow_history(&old);
            let pages = frame.pages.cards.iter();
            let halted = pages.filter_map(|(id, page)| Some((*id, self.halted(*id, page)?)));
            let halted = halted.collect();
            let mut board = self.board.borrow_mut();
            board.halted = halted;
            board.loading.clear();
            board.devices.clear();
            board.crashed.clear();
            for (&id, page) in &frame.pages.cards {
                if old
                    .pages
                    .cards
                    .get(&id)
                    .is_some_and(|before| before.url != page.url)
                {
                    board.media.forget(id, cx);
                    board.reveals.remove(&id);
                    board.stood.remove(&id);
                }
                if page.capture.is_capturing() {
                    board
                        .devices
                        .insert(id, super::capture::signs(page.capture));
                }
                if page.loading {
                    board.loading.insert(id);
                    board.stood.remove(&id);
                }
                if page.gone {
                    if !page.failed {
                        board.crashed.insert(id);
                    }
                    board.reveals.remove(&id);
                    board.stood.remove(&id);
                }
            }
            drop(board);
            for (&id, page) in &frame.pages.cards {
                if !page.loading
                    && !page.gone
                    && !page.failed
                    && old
                        .pages
                        .cards
                        .get(&id)
                        .is_none_or(|p| p.loading || p.navigation != page.navigation)
                {
                    self.picture_soon(id, Duration::from_millis(600), cx);
                }
            }
            self.canvas.update(cx, |_, cx| cx.notify());
            cx.notify();
        }
        if canvas || rollback {
            self.canvas_changed(&old.canvas, window, cx);
            self.comes_to_stand(cx);
        }
        let runs = apply(&self.models.runs, &frame.runs, cx);
        if places
            || attention
            || old.canvas.scope != frame.canvas.scope
            || !Arc::ptr_eq(&old.canvas.run_cards, &frame.canvas.run_cards)
            || !Arc::ptr_eq(&old.canvas.boards, &frame.canvas.boards)
            || !Arc::ptr_eq(&old.canvas.pieces, &frame.canvas.pieces)
            || !Arc::ptr_eq(&old.canvas.searches, &frame.canvas.searches)
        {
            self.project_work(window, cx);
        } else if runs {
            self.project_runs(window, cx);
        }
        // The launcher, the bell and the side read any run, also one this
        // window does not show. Streamed words redraw only the run in view.
        let told = runs && frame.runs.differs_besides_words(&old.runs);
        if self.sound_changed() || places || pending || attention || told {
            cx.notify()
        }
        self.hear(&old, window, cx);
        for (ticket, outcome, quiet, resume) in ready {
            self.run_settled(ticket, &outcome, window, cx);
            let done = match outcome {
                Outcome::Done(done) => Some(done),
                Outcome::Refused(Refusal::Superseded) => continue,
                Outcome::Refused(_) | Outcome::Failed(_) => {
                    if !quiet {
                        self.connected.open_task = None;
                        self.notice("The workspace change could not be saved", cx);
                    }
                    None
                }
            };
            if let Some(resume) = resume {
                resume(self, done, window, cx)
            }
        }
        if places {
            self.begin_day(window, cx);
        }
    }

    fn restore_camera(&self, kept: m::Camera, cx: &mut Context<Self>) {
        let camera = crate::shell::coming::camera_of(kept);
        self.canvas.update(cx, |v, cx| v.set_camera(camera, cx));
    }
    fn canvas_changed(&mut self, old: &CanvasView, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.store.state.canvas;
        let switched = old.scope != state.scope;
        if !Arc::ptr_eq(&old.bindings, &state.bindings) {
            for id in old.bindings.pages.iter() {
                if switched
                    || !state.bindings.pages.contains(id)
                    || old.bindings.anonymous.contains(id) != state.bindings.anonymous.contains(id)
                    || old.documents.get(id) != state.documents.get(id)
                {
                    if !switched {
                        self.board.borrow_mut().media.forget(*id, cx);
                    }
                    self.captures.remove(id);
                    self.decoding.remove(id);
                    self.reads.remove(id);
                }
            }
        }
        if !Arc::ptr_eq(&old.bindings, &state.bindings)
            || !Arc::ptr_eq(&old.positions, &state.positions)
            || !Arc::ptr_eq(&old.documents, &state.documents)
        {
            self.pages
                .borrow_mut()
                .bind(&self.store.link, cx.weak_entity());
        }
        let reveal =
            (!switched && self.place == Place::Canvas && !state.bindings.anonymous.is_empty())
                .then(|| {
                    state
                        .cards
                        .iter()
                        .rev()
                        .find(|c| {
                            state.bindings.anonymous.contains(&c.id)
                                && !old.bindings.anonymous.contains(&c.id)
                        })
                        .map(|c| c.id)
                })
                .flatten();
        if switched {
            self.board.borrow_mut().media.leave(
                |id| self.visible.contains(id) || state.bindings.cards.contains_key(id),
                cx,
            );
            self.place = Place::Canvas;
            self.remove_after = None;
            self.drop_sides();
            self.board.borrow_mut().open = None;
            self.top.set(0., true);
            self.disconnect_workspace(window, cx);
        }
        let entered = self.place.card();
        self.sync(Some(old), window, cx);
        if switched {
            self.details_at_rest = None;
            self.details.clear();
            self.visible.clear();
            self.ask_visible(cx);
            self.frame_cards(cx);
            self.restore_open(window, cx);
            if old.scope.space != self.store.state.canvas.scope.space {
                self.restore_scroll();
            }
        }
        if let Some(id) = reveal
            && let Some(card) = self.card(id).cloned()
            && !self.opened_at_work(&card, cx)
        {
            let (rect, of_run) = (card.bounds.rect(), self.is_run_card(&card));
            if self.read_for_answer(&card) {
                // It is read where the question stands, and the view stays.
            } else if of_run {
                self.follow_card(rect, cx);
            } else {
                let to = camera::fit(rect.expand(Point::new(24., 24.)), self.area(), 0.3, 1.);
                self.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
            }
        }
        if entered.is_some_and(|id| self.card(id).is_none()) {
            self.place = Place::Canvas;
            self.board.borrow_mut().open = None;
            self.top.set(0., true);
            self.frame_cards(cx);
            self.focus_canvas(window, cx);
        }
    }
    pub(super) fn switched(
        &mut self,
        done: Option<Done>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if done.is_none() {
            self.restore_open(window, cx);
        } else if self.place == Place::Canvas {
            self.come_in(cx);
        }
        self.settles(window, cx);
    }
    pub(super) fn result_saved(
        &mut self,
        search: CardId,
        wish: search::Wish,
        done: Option<Done>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let card = done.and_then(|d| d.card);
        // Whoever has gone on to another search is not called back.
        if let Some(id) = card
            && (self.current_search(search) || self.search.read(cx).has(search))
        {
            self.link_search(cx);
            self.show_result(id, wish, window, cx);
        }
    }
    pub(super) fn page_saved(
        &mut self,
        origin: Origin,
        child: Option<Child>,
        done: Option<Done>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = done
            .and_then(|d| d.card)
            .filter(|id| self.card(*id).is_some())
        else {
            if let Some(child) = child {
                self.pages.borrow_mut().reject(child)
            }
            return;
        };
        self.touch(id);
        if let Some(child) = child {
            let adopted = self.pages.borrow_mut().adopt(child, id);
            if child.0 == 0 || (adopted && self.pages.borrow().foreground(id)) {
                self.open_card(id, window, cx)
            }
        } else if origin == Origin::Field {
            self.came_open = Some(id);
            self.show_page(id, window, cx)
        } else if self.place == Place::Canvas {
            self.bring_into_view(id, cx);
        } else {
            self.open_card(id, window, cx);
        }
    }
    pub(super) fn note_saved(
        &mut self,
        done: Option<Done>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = done.and_then(|d| d.card) {
            self.focus_note = Some(id);
            self.open_card(id, window, cx)
        }
    }
}

/// A page's question in the words of the interface.
fn plain(question: crate::pages::Question) -> (String, ask::Question) {
    use crate::pages::{Dialog, Panel, Question as From};
    use zephium_core::certificates::CertificateProblem as Problem;
    use zephium_core::permissions::{
        PagePermissionKind as Kind, PagePermissionRequestKind as Asked,
    };
    let site = |origin: &zephium_core::permissions::PageOrigin| host(origin.as_ref());
    let access = |kind| {
        ask::Question::Access(match kind {
            Asked::CameraAndMicrophone => ask::Access::CameraAndMicrophone,
            Asked::Single(Kind::Camera) => ask::Access::Camera,
            Asked::Single(Kind::Microphone) => ask::Access::Microphone,
            Asked::Single(Kind::Geolocation) => ask::Access::Location,
            Asked::Single(Kind::Notifications) => ask::Access::Notifications,
            Asked::Single(Kind::ClipboardRead) => ask::Access::Clipboard,
        })
    };
    match question {
        From::Permission(r) if r.blocked_by_system => (site(&r.origin), ask::Question::LocationOff),
        From::Permission(r) => (site(&r.origin), access(r.kind)),
        From::Download(r) => (
            site(&r.site),
            ask::Question::Download {
                name: r.filename,
                size: None,
                why: if r.another {
                    ask::Why::Another
                } else if r.unclicked {
                    ask::Why::ByItself
                } else {
                    ask::Why::Unsure
                },
            },
        ),
        From::Certificate {
            url,
            problem,
            can_continue,
        } => (
            url.host_str().unwrap_or_default().to_owned(),
            ask::Question::Certificate {
                problem: match problem {
                    Problem::Expired => "Its certificate has expired.",
                    Problem::Untrusted => "Its certificate is from an unknown issuer.",
                    Problem::NameMismatch => "Its certificate belongs to another site.",
                    Problem::Revoked => "Its certificate was withdrawn.",
                    Problem::Other => "Its certificate could not be checked.",
                }
                .into(),
                can_continue,
            },
        ),
        #[cfg(windows)]
        From::Panel(Panel::Device { origin, kind, .. }) => (site(&origin), access(kind)),
        #[cfg(windows)]
        From::Panel(Panel::Location { origin }) => {
            (site(&origin), ask::Question::Access(ask::Access::Location))
        }
        #[cfg(windows)]
        From::Panel(Panel::Notifications { origin }) => (
            site(&origin),
            ask::Question::Access(ask::Access::Notifications),
        ),
        From::Panel(Panel::Files {
            origin, multiple, ..
        }) => (
            site(&origin),
            ask::Question::Files {
                multiple,
                kinds: vec![],
            },
        ),
        From::Panel(Panel::Dialog {
            origin,
            message,
            kind,
        }) => (
            site(&origin),
            match kind {
                Dialog::Prompt(default) => ask::Question::Prompt {
                    text: message,
                    default,
                },
                Dialog::Alert | Dialog::Confirm | Dialog::BeforeLeave => ask::Question::Dialog {
                    text: message,
                    confirm: matches!(kind, Dialog::Confirm),
                    leaving: matches!(kind, Dialog::BeforeLeave),
                },
            },
        ),
        From::Unresponsive => (String::new(), ask::Question::Stuck),
        From::KeepPassword { site, name, change } => {
            (site.name().to_owned(), ask::Question::Keep { name, change })
        }
        From::SignIn(p) => (
            p.host,
            ask::Question::Credentials {
                proxy: p.proxy,
                insecure: p.insecure,
                retry: p.retry,
            },
        ),
    }
}
fn host(origin: &str) -> String {
    origin
        .split_once("://")
        .map_or(origin, |(_, host)| host)
        .to_owned()
}

#[cfg(windows)]
#[test]
fn a_paired_frame_request_names_the_requesting_site_and_both_devices() {
    use zephium_core::permissions::{PageOrigin, PagePermissionRequestKind};
    let panel = crate::pages::Panel::Device {
        origin: PageOrigin::parse_exact("http://127.0.0.1:8000").unwrap(),
        kind: PagePermissionRequestKind::CameraAndMicrophone,
        require_prompt: false,
    };
    let (site, question) = plain(crate::pages::Question::Panel(panel));
    assert_eq!(site, "127.0.0.1:8000");
    assert_eq!(
        question,
        ask::Question::Access(ask::Access::CameraAndMicrophone)
    );
}
