use super::*;
use m::{After, Job, Update};

impl Shell {
    pub fn external(&mut self, target: zephium_host::launch::Target, cx: &mut Context<Self>) {
        if self.store.product().is_none_or(|p| {
            p.send(self.scope, Job::External(target), After::External)
                .is_err()
        }) {
            self.notice("Couldn’t open this item. Try again.", cx);
        }
    }

    pub fn search_source(&self) -> Option<zephium_host::cards::WorkspaceSearch> {
        let (scope, rev) = self.store.product()?.scope();
        Some(self.pages.borrow().search()?.workspace(scope, rev))
    }

    pub fn subject(&self, id: CardId) -> Option<zephium_host::cards::SearchView<'_>> {
        let (card, subject) = self.store.product()?.subject(id)?;
        let Bounds {
            x,
            y,
            width,
            height,
        } = self.card(id)?.bounds;
        zephium_host::cards::SearchView::at(
            card,
            subject?,
            zephium_host::product::Bounds {
                x,
                y,
                width,
                height,
            },
        )
    }

    pub fn piece(&self, card: CardId) -> Option<&zephium_core::product::Piece> {
        self.store.product()?.piece(card)
    }

    pub fn runs(&self) -> Option<crate::pages::runs::Runs> {
        self.pages.borrow().runs()
    }
    pub fn run_cards(
        &self,
    ) -> Option<&std::collections::BTreeMap<CardId, zephium_core::product::Card>> {
        Some(&self.store.product()?.state.run_cards)
    }
    pub fn workflows(&self) -> Option<crate::pages::workflows::Workflows> {
        let (scope, _) = self.store.product()?.scope();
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
    pub fn pull_questions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompts = self.pages.borrow().questions();
        let gone: Vec<_> = self
            .tickets
            .iter()
            .filter(|(_, _, t)| !prompts.iter().any(|p| p.ticket == *t))
            .map(|(card, id, _)| (*card, *id))
            .collect();
        for (card, id) in gone {
            self.tickets.retain(|(_, i, _)| *i != id);
            self.withdraw(card, id, cx);
        }
        for prompt in prompts {
            if self.tickets.iter().any(|(_, _, t)| *t == prompt.ticket) {
                continue;
            }
            let card = prompt.card;
            let (site, question) = plain(prompt.question);
            self.question_serial += 1;
            let id = self.question_serial;
            self.tickets.push((card, id, prompt.ticket));
            self.ask(card, id, site, question, window, cx);
        }
    }

    /// Hands an answered sheet back to the page that asked.
    /// False when the sheet was not a live page's.
    pub(super) fn settle(
        &mut self,
        id: u64,
        question: &ask::Question,
        answer: &ask::Answer,
    ) -> Option<bool> {
        use crate::pages::Answer as To;
        let i = self.tickets.iter().position(|(_, n, _)| *n == id)?;
        let (_, _, ticket) = self.tickets.remove(i);
        let answer = match answer {
            ask::Answer::Proceed if matches!(question, ask::Question::Stuck) => To::EndProcess,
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
        Some(self.pages.borrow_mut().answer(ticket, answer))
    }

    pub fn save_camera(&self, cx: &gpui::App) {
        let Some(product) = self.store.product() else {
            return;
        };
        let canvas = self.canvas.read(cx);
        if canvas.entered().is_some() {
            return;
        }
        let camera = canvas.camera();
        let value = m::Camera {
            x: camera.center.x.round() as i32,
            y: camera.center.y.round() as i32,
            zoom_milli: (camera.zoom() * 1000.).round().clamp(1., 65535.) as u16,
        };
        if self
            .snap
            .canvas
            .as_ref()
            .is_some_and(|c| c.workspace.camera != value)
            && product
                .send(self.scope, Job::Edit(Intent::Camera(value)), After::Sync)
                .is_err()
        {
            eprintln!("Camera save refused");
        }
    }

    pub(super) fn listen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(product) = self.store.product_mut() else {
            return;
        };
        self.field.restore(std::mem::take(&mut product.drafts));
        self.pages
            .borrow()
            .bind_cards(product.state.bindings.clone());
        self.pages.borrow_mut().bind_positions(product);
        let changes = product.updates.clone();
        self.updates = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(update) = changes.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.committed(update, window, cx))
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(product) = this.store.product() {
                    product.saves().disconnected();
                    cx.notify();
                }
            });
        }));
        self.restore_open(window, cx);
    }

    fn restore_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self
            .cards()
            .iter()
            .filter(|c| c.open)
            .max_by_key(|c| c.changed)
            .map(|c| c.id)
        {
            self.enter_card(id, window, cx);
        }
    }

    pub(super) fn enqueue(&self, scope: Scope, job: Job, after: After) {
        let child = match &after {
            After::Page(_, Some(child)) => Some(*child),
            _ => None,
        };
        if let Some(product) = self.store.product()
            && let Err(error) = product.send(scope, job, after)
        {
            if let Some(child) = child {
                self.pages.borrow_mut().reject(child)
            }
            eprintln!("Workspace change refused ({error:?})");
        }
    }

    fn committed(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        let Some(product) = self.store.product_mut() else {
            return;
        };
        let (after, card, reveal) = match update {
            Update::Saving => {
                cx.notify();
                return;
            }
            Update::Peek(snap) => {
                product.peek(Some(snap));
                cx.notify();
                return;
            }
            Update::PeekFailed => {
                product.peek(None);
                return;
            }
            Update::Failed(e, after) => {
                if let After::Page(_, Some(child)) = after {
                    self.pages.borrow_mut().reject(child)
                }
                self.connected.open_task = None;
                self.notice("The workspace change could not be saved", cx);
                eprintln!("Workspace change failed ({e:?})");
                return;
            }
            Update::Committed(state, after, card) => {
                if state.snapshot.revision < self.snap.revision {
                    return;
                }
                let live: std::collections::HashSet<_> = state
                    .snapshot
                    .canvas
                    .iter()
                    .flat_map(|canvas| canvas.cards.iter().map(|card| card.id))
                    .collect();
                for old in self.snap.canvas.iter().flat_map(|c| &c.cards) {
                    if product.piece(old.id).map(|p| p.picture)
                        != state.pieces.get(&old.id).map(|p| p.picture)
                    {
                        self.board.borrow_mut().media.forget(old.id, cx);
                        self.decoding.remove(&old.id);
                    }
                    if self.scope != state.scope
                        || !live.contains(&old.id)
                        || product.state.bindings.anonymous.contains(&old.id)
                            != state.bindings.anonymous.contains(&old.id)
                    {
                        self.pages.borrow_mut().close(old.id);
                        self.info.remove(&old.id);
                        self.board.borrow_mut().media.forget(old.id, cx);
                        self.decoding.remove(&old.id);
                    }
                }
                let switched = self.scope != state.scope;
                self.scope = state.scope;
                let reveal = if matches!(after, After::Sync) && product.state.native == state.native
                {
                    state
                        .bindings
                        .anonymous
                        .difference(&product.state.bindings.anonymous)
                        .copied()
                        .max()
                } else {
                    None
                };
                self.pages.borrow().bind_cards(state.bindings.clone());
                product.state = *state;
                self.pages.borrow_mut().bind_positions(product);
                if switched {
                    self.disconnect_workspace(window, cx);
                }
                (after, card, reveal)
            }
        };
        let entered = self.place.card();
        self.sync(window, cx);
        self.project_work(window, cx);
        if let Some(id) = reveal
            && let Some((card, _)) = self.surroundings(id)
        {
            if let Some(open) = entered {
                self.pages.borrow_mut().blur(open, &self.focus, window, cx);
            }
            self.waiting = None;
            self.place = Place::Canvas;
            self.board.borrow_mut().open = None;
            self.top.set(0., true);
            let area = self.area();
            self.canvas.update(cx, |canvas, cx| {
                let to = camera::fit(card.expand(Point::new(24., 24.)), area, 1., 2.5);
                if canvas.entered().is_some() {
                    canvas.back_to(to, cx)
                } else {
                    canvas.glide(to, cx)
                }
            });
        }
        if entered.is_some_and(|id| self.card(id).is_none()) {
            self.waiting = None;
            self.place = Place::Canvas;
            self.board.borrow_mut().open = None;
            self.top.set(0., true);
            self.frame_cards(window, cx);
            self.focus_canvas(window, cx);
        }
        let after = if let After::Sent(place, text, inner) = after {
            self.accepted_creation(place, &text, window, cx);
            *inner
        } else {
            after
        };
        match after {
            After::Sent(..) => (),
            After::External => {
                if let Some(id) = card {
                    self.touch(id);
                    self.open_card(id, window, cx);
                }
            }
            After::Switch | After::Space | After::Workspace => {
                self.frame_cards(window, cx);
                self.restore_open(window, cx);
                // A new space is named at once; a new workspace takes its
                // name from what is put in it.
                if matches!(after, After::Space) {
                    self.rename_space(window, cx)
                }
            }
            After::Result(search, found, keep) => {
                if let Some(id) = card
                    && self.current_search(search)
                {
                    self.pulled.insert(found, id);
                    self.link_search(cx);
                    if !keep {
                        self.open_result_page(id, window, cx)
                    }
                }
            }
            After::Page(origin, child) => {
                let Some(id) = card else { return };
                self.touch(id);
                if let Some(child) = child {
                    let adopted = self.pages.borrow_mut().adopt(child, id);
                    if child.0 == 0 || (adopted && self.pages.borrow().foreground(id)) {
                        self.open_card(id, window, cx)
                    }
                } else if matches!(origin, Origin::App(_)) || self.place != Place::Canvas {
                    self.open_card(id, window, cx)
                } else {
                    self.bring_into_view(id, cx);
                    // The next address may already be on its way.
                    if !self.field.focused(window, cx) {
                        self.focus_canvas(window, cx);
                    }
                }
            }
            After::Visit(id) => {
                if self
                    .store
                    .product()
                    .is_some_and(|p| !p.state.bindings.anonymous.contains(&id))
                {
                    self.enter_card(id, window, cx);
                }
            }
            After::Note => {
                if let Some(id) = card {
                    self.open_card(id, window, cx);
                }
            }
            After::Undo | After::Media | After::Sync => {}
        }
    }

    pub(super) fn load_picture(
        &mut self,
        id: CardId,
        bytes: std::sync::Arc<[u8]>,
        cx: &mut Context<Self>,
    ) {
        if self.board.borrow().media.picture(id).is_some() || self.decoding.contains_key(&id) {
            return;
        }
        let task = cx
            .background_executor()
            .spawn(async move { media::decode(&bytes, 1600) });
        self.decoding.insert(
            id,
            cx.spawn(async move |this, cx| {
                let picture = task.await;
                let _ = this.update(cx, |this, cx| {
                    this.decoding.remove(&id);
                    if let Some(picture) = picture
                        && this.card(id).is_some()
                    {
                        this.board.borrow_mut().media.set_picture(
                            id,
                            std::sync::Arc::new(picture),
                            cx,
                        );
                        this.project_pieces(cx);
                        cx.notify()
                    }
                });
            }),
        );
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
    match question {
        From::Permission(r) => (
            site(&r.origin),
            ask::Question::Access(match r.kind {
                Asked::CameraAndMicrophone => ask::Access::CameraAndMicrophone,
                Asked::Single(Kind::Camera) => ask::Access::Camera,
                Asked::Single(Kind::Microphone) => ask::Access::Microphone,
                Asked::Single(Kind::Geolocation) => ask::Access::Location,
                Asked::Single(Kind::Notifications) => ask::Access::Notifications,
                Asked::Single(Kind::ClipboardRead) => ask::Access::Clipboard,
            }),
        ),
        From::Download(r) => (
            site(&r.site),
            ask::Question::Download {
                name: r.filename,
                size: None,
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
