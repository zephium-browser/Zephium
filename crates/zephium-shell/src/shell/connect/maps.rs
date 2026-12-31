use super::*;
use search::{reads::Prepared, Mode, Search};
use std::sync::Arc;

use zephium_host::cards::{SearchState, SearchTicket};
use zephium_search::{Kind, Mode as M, Request, Subject};

#[derive(Default)]
pub(in crate::shell) struct Map {
    task: Option<Task<()>>,
    keep: HashMap<u64, Task<()>>,
    current: Option<p::CardId>,
    /// A card the search itself told of. The workspace tells of it a moment
    /// later, and until then it is not gone.
    coming: Option<p::CardId>,
    /// The engine wants an answer from the person first, on its own page.
    /// Once they gave it, or come back from there, the search goes on.
    unanswered: Option<SearchAsked>,
    /// Whose page that is.
    asker: Option<String>,
    /// Looks whether they gave it.
    waits: Option<(CardId, Task<()>)>,
    /// That page with everything it found, as it was after their answer.
    answered: Option<zephium_search::ResultsPage>,
    #[cfg(windows)]
    session: Option<zephium_host::cards::SearchSession>,
    /// Pressed twice before its page was there, so it is meant whole.
    whole: Option<u64>,
    /// Reads all the pictures or videos of what was found.
    spreads: Option<Task<()>>,
}

/// Searches put beside each other or taken apart, until the workspace has
/// their cards.
pub(in crate::shell) type Tied = Vec<([p::CardId; 2], bool)>;

/// A page of the engine that is open, and what was asked there.
type OpenPage = (
    zephium_core::ids::ItemId,
    zephium_host::cards::WorkspaceSearch,
    Request,
);

/// Whether an engine shows on this page what it found for these words.
fn shows(page: &str, words: &str) -> bool {
    url::Url::parse(page).is_ok_and(|page| {
        zephium_core::search::SearchEngine::of_results_url(&page)
            .is_some_and(|engine| engine.shows_results_for(&page, words))
    })
}

fn request_of(asked: &SearchAsked) -> Request {
    let mode = match asked.mode {
        Mode::Shopping => M::Shopping,
        Mode::Research => M::Research,
        Mode::Finance => M::Finance,
        Mode::Companies => M::Companies,
        Mode::People => M::People,
        _ => M::Everything,
    };
    let mut request = Request::new(&asked.query, mode);
    request.depth = asked.depth;
    if asked.mode == Mode::Pictures {
        request.parts = vec![Kind::Image]
    }
    request
}

/// What was searched for to find `subject`.
pub(in crate::shell) fn asked(subject: &Subject) -> Search {
    requested(subject.request())
}
fn requested(request: &Request) -> Search {
    let mode = match request.mode {
        M::Everything if request.parts == [Kind::Image] => Mode::Pictures,
        M::Everything => Mode::Everything,
        M::Research => Mode::Research,
        M::Shopping => Mode::Shopping,
        M::People => Mode::People,
        M::Companies => Mode::Companies,
        M::Finance => Mode::Finance,
    };
    Search {
        query: request.query.clone().into(),
        mode,
    }
}

impl Shell {
    /// Whether the search in front has come to its end.
    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn map_ended(&self) -> bool {
        let map = &self.connected.map;
        map.task.is_none() && map.current.is_some()
    }
    pub(in crate::shell) fn current_search(&self, id: p::CardId) -> bool {
        self.connected.map.current == Some(id)
    }
    /// Whether a search still has its card here, or is about to get it.
    pub(in crate::shell) fn keeps_search(&self, id: p::CardId) -> bool {
        self.connected.map.coming == Some(id)
            || self.store.state.canvas.bindings.cards.contains_key(&id)
    }
    /// What the workspace knows is no longer on its way to it.
    pub(in crate::shell) fn search_came(&mut self) {
        let there = &self.store.state.canvas.bindings.cards;
        let coming = &mut self.connected.map.coming;
        *coming = coming.filter(|id| !there.contains_key(id));
    }
    pub(super) fn search_map(&mut self, asked: &SearchAsked, cx: &mut Context<Self>) {
        self.ask_engine(asked, true, cx);
    }
    /// The person comes back from `page`, where the engine had asked them
    /// something. This is what they were searching for, if it shows it now.
    pub(in crate::shell) fn answered_engine(&mut self, page: &str) -> Option<SearchAsked> {
        let asked = self.connected.map.unanswered.take()?;
        shows(page, &asked.query).then_some(asked)
    }
    /// What is still not answered is said on the canvas, so this never leads
    /// to the engine's page a second time.
    pub(in crate::shell) fn ask_again(&mut self, asked: &SearchAsked, cx: &mut Context<Self>) {
        let search = Search {
            query: asked.query.clone().into(),
            mode: asked.mode,
        };
        self.begin_search(search, cx);
        self.ask_engine(asked, false, cx);
    }
    fn ask_engine(&mut self, asked: &SearchAsked, may_leave: bool, cx: &mut Context<Self>) {
        let shortcut = self
            .pages
            .borrow()
            .search()
            .and_then(|source| source.shortcut(&asked.query));
        if let Some(url) = shortcut {
            self.open_page(url.into(), crate::model::Origin::Field);
            return;
        }
        let answered = self.connected.map.answered.take();
        self.connected.map = Map::default();
        self.link_search(cx);
        let Some(host) = self.search_source() else {
            self.search.update(cx, |l, cx| {
                l.finish(Some(zephium_search::Error::Unavailable), cx)
            });
            return;
        };
        let mut request = request_of(asked);
        // What costs $198 there and 1,310 zł here cannot be held against each
        // other, so both are looked for in the same country.
        if let Some(first) = self.search.read(cx).asked_beside() {
            request.country.clone_from(&first.country);
            request.language.clone_from(&first.language);
        }
        let started = match answered {
            Some(page) => host.start_from(page, request),
            None => host.start(request),
        };
        match started {
            Ok(ticket) => self.follow_map(ticket, may_leave.then(|| asked.clone()), cx),
            Err(error) => self.search.update(cx, |l, cx| l.finish(Some(error), cx)),
        }
    }

    fn follow_map(
        &mut self,
        mut ticket: SearchTicket,
        asked: Option<SearchAsked>,
        cx: &mut Context<Self>,
    ) {
        let reader = self.pages.borrow().search_pictures();
        self.search.update(cx, |l, _| l.set_reader(reader));
        let added = asked.as_ref().and_then(|asked| match asked.depth {
            zephium_search::Depth::With(extra) => Some(extra),
            _ => None,
        });
        self.connected.map.task = Some(cx.spawn(async move |this, cx| {
            let mut last = None;
            let result = loop {
                let row = ticket.borrow_and_update().clone();
                if this
                    .update(cx, |s, cx| {
                        s.search
                            .update(cx, |l, cx| l.queued(row.state == SearchState::Queued, cx))
                    })
                    .is_err()
                {
                    return;
                }
                if let (Some(id), Some(subject)) = (row.card, row.subject)
                    && !last.as_ref().is_some_and(|s| Arc::ptr_eq(s, &subject))
                {
                    last = Some(subject.clone());
                    let prepared = cx
                        .background_executor()
                        .spawn(async move { Prepared::new(subject.as_ref().clone()) })
                        .await;
                    if this
                        .update(cx, |s, cx| s.fill_map(id, prepared, cx))
                        .is_err()
                    {
                        return;
                    }
                }
                match row.state {
                    SearchState::Finished(id) => break Ok(id),
                    SearchState::Failed(e) => break Err(e),
                    SearchState::Stopped => break Err(zephium_search::Error::Refused),
                    _ => {
                        if ticket.changed().await.is_err() {
                            break Err(zephium_search::Error::Unavailable);
                        }
                    }
                }
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(extra) = added
                    && last.is_some_and(|subject| subject.lacks(extra))
                {
                    this.extra_failed(extra, cx);
                }
                let problem = result.err();
                #[cfg(windows)]
                if problem.is_some() {
                    this.connected.map.session = None;
                }
                use zephium_search::{Error, Wall};
                let needs_page = matches!(
                    problem,
                    Some(
                        Error::Wall(
                            Wall::Unreadable
                                | Wall::Consent
                                | Wall::Challenge
                                | Wall::LoginRequired
                        ) | Error::Unavailable
                            | Error::Limit
                            | Error::Protocol
                            | Error::Offline
                    )
                );
                // Following a profile search never asks to navigate this window.
                if asked.is_some()
                    && needs_page
                    && this.places.open.is_none()
                    && this.place == Place::Canvas
                    && this
                        .search
                        .read(cx)
                        .subject()
                        .is_some_and(|s| s.hits().is_empty() && s.answers().is_empty())
                    && let Some(url) = this.search.read(cx).engine_page()
                {
                    let waits = matches!(
                        problem,
                        Some(Error::Wall(
                            Wall::Consent | Wall::Challenge | Wall::LoginRequired
                        ))
                    );
                    this.leave_for_engine(url, asked.filter(|_| waits), cx);
                } else {
                    this.search.update(cx, |l, cx| l.finish(problem, cx));
                }
                this.connected.map.task = None;
            });
        }));
    }
    /// Opens the engine's own page for a search it does not answer here. It
    /// waits for the person if the engine wants something from them.
    pub(in crate::shell) fn leave_for_engine(
        &mut self,
        page: url::Url,
        waits: Option<SearchAsked>,
        cx: &mut Context<Self>,
    ) {
        if self.store.link.sealed() {
            return;
        }
        // It found nothing, so nothing of it stays on the canvas either.
        let empty = self.search.read(cx).card();
        if let Some(empty) = empty.filter(|id| self.card(*id).is_some()) {
            self.enqueue(m::Ask::Remove(vec![empty]));
        }
        self.search.update(cx, |l, cx| l.return_to_previous(cx));
        self.connected.map.current = self.search.read(cx).card();
        self.connected.map.asker = waits
            .as_ref()
            .and_then(|_| zephium_core::time::normalize_site(page.as_str()));
        self.connected.map.unanswered = waits;
        self.link_search(cx);
        self.connected.map.waits = None;
        let origin = crate::model::Origin::Field;
        let open = Open::Page {
            url: page.to_string(),
            title: String::new(),
        };
        self.then(
            m::Ask::Edit(Intent::Open {
                content: open,
                origin,
            }),
            move |this, done, window, cx| {
                let page = done.as_ref().and_then(|done| done.card);
                this.page_saved(origin, None, done, window, cx);
                if let Some(page) = page {
                    this.wait_for_answer(page, window, cx);
                }
            },
        );
    }

    /// Whether `page` is where the engine waits for the person.
    pub(in crate::shell) fn waits_on(&self, page: CardId) -> bool {
        let map = &self.connected.map;
        map.unanswered.is_some() && map.waits.as_ref().is_some_and(|(card, _)| *card == page)
    }

    /// Whether the engine still wants its answer on this address. They may
    /// have gone somewhere else in the same page.
    pub(in crate::shell) fn asks_first(&self, address: &str) -> bool {
        let map = &self.connected.map;
        let here = zephium_core::time::normalize_site(address);
        let asker = map.asker.as_deref().zip(here.as_deref());
        map.unanswered.is_some()
            && asker.is_some_and(|(asker, here)| zephium_core::time::site_covers(asker, here))
    }

    /// Nobody has to find the way back: once the engine shows what was asked
    /// for, its page gives way to the answer. Nothing is pressed there.
    fn wait_for_answer(&mut self, page: CardId, window: &mut Window, cx: &mut Context<Self>) {
        if self.connected.map.unanswered.is_none() {
            return;
        }
        #[cfg(all(windows, feature = "check-app"))]
        let mut checked = None;
        let looks = cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(crate::motion::LOOKS).await;
            let Ok(Some(look)) = this.update(cx, |this, _| {
                #[cfg(all(windows, feature = "check-app"))]
                if this.waits_on(page)
                    && let Some(item) = this.pages.borrow().item(page)
                    && checked != Some(item)
                    && let Some(host) = this.search_source()
                {
                    checked = Some(item);
                    host.check_open_store(item);
                }
                this.engine_page_now(page)
            }) else {
                return;
            };
            let Some((item, host, request)) = look else {
                continue;
            };
            let Some(found) = host.read_open(item, &request).await else {
                continue;
            };
            #[cfg(windows)]
            let session = host.hold_answer(item, &request).await;
            let gone = this.update_in(cx, |this, window, cx| {
                // Whoever looks at something else by now is not called away.
                let is_here = this.waits_on(page) && this.place.card() == Some(page);
                #[cfg(windows)]
                let is_here = is_here
                    && this.pages.borrow().owns_item(page, item)
                    && this
                        .page_url(page)
                        .is_some_and(|url| url == found.url.as_str());
                if is_here {
                    this.connected.map.answered = Some(found);
                    this.leave_card(true, window, cx);
                    #[cfg(windows)]
                    if this.connected.map.task.is_some() {
                        this.connected.map.session = session;
                    }
                }
                is_here
            });
            if gone.unwrap_or(true) {
                return;
            }
        });
        self.connected.map.waits = Some((page, looks));
        cx.notify();
    }

    /// What to read of the engine's page, where it is in front and shows
    /// results. None once nobody waits for it there.
    fn engine_page_now(&self, page: CardId) -> Option<Option<OpenPage>> {
        let asked = self.connected.map.unanswered.as_ref()?;
        let url = self.page_url(page)?;
        if self.place.card() != Some(page) || !shows(&url, &asked.query) {
            return Some(None);
        }
        let item = self.pages.borrow().item(page);
        let there = item.zip(self.search_source());
        Some(there.map(|(item, host)| (item, host, request_of(asked))))
    }
    pub(in crate::shell) fn fill_map(
        &mut self,
        id: p::CardId,
        prepared: Prepared,
        cx: &mut Context<Self>,
    ) {
        if self.connected.map.current != Some(id) {
            self.connected.map.coming = Some(id);
        }
        self.search.update(cx, |l, cx| {
            let subject = l.receive_tiles(prepared, cx);
            l.fill(Some(id), subject, cx)
        });
        self.connected.map.current = Some(id);
        self.link_search(cx);
    }
    /// An earlier search was opened again, or the open one was folded.
    pub(in crate::shell) fn map_reopened(
        &mut self,
        card: Option<p::CardId>,
        cx: &mut Context<Self>,
    ) {
        self.connected.map.task = None;
        #[cfg(windows)]
        if self.connected.map.current != card {
            self.connected.map.session = None;
        }
        self.connected.map.current = card;
        // Each search reads within its own bounds, so an opened one does not
        // go on with what the last one left.
        let reader = self.pages.borrow().search_pictures();
        self.search.update(cx, |l, _| l.set_reader(reader));
        self.link_search(cx);
    }
    /// Keeps which searches stand beside each other, once their cards are
    /// there.
    pub(in crate::shell) fn tie_searches(&mut self) {
        let there = &self.store.state.canvas.bindings.cards;
        let found = &self.store.state.canvas.searches;
        let is_there = |(pair, _): &mut ([p::CardId; 2], bool)| {
            let is_there = |card| there.contains_key(card) && found.contains_key(card);
            pair.iter().all(is_there)
        };
        let ready: Vec<_> = self.connected.tied.extract_if(.., is_there).collect();
        for (cards, on) in ready {
            self.enqueue(m::Ask::Compare(cards, on));
        }
    }
    /// The cards kept from the current search, each with what it came from.
    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn kept(&self) -> impl Iterator<Item = (u64, CardId)> + '_ {
        let current = self.connected.map.current;
        current
            .into_iter()
            .flat_map(|id| self.store.state.canvas.kept(id))
    }
    pub(super) fn open_run_map(&mut self, id: CardId, cx: &mut Context<Self>) {
        if self.current_search(id) {
            return self.show_search(cx);
        }
        let Some(subject) = self.store.state.canvas.searches.get(&id).cloned() else {
            return;
        };
        if !self.run_cards().contains_key(&id) {
            return;
        }
        let saved = search::Row::stored(id, asked(&subject), subject);
        let origin = self.column_origin(cx);
        let room = self.room();
        self.search
            .update(cx, |l, cx| l.open_run(saved, origin, room, cx));
        self.map_reopened(Some(id), cx);
        self.canvas.update(cx, |canvas, _| canvas.touch());
        self.frame_map(cx);
    }

    pub(in crate::shell) fn restore_map(&mut self, cx: &mut Context<Self>) {
        if self.connected.map.task.is_some() {
            return;
        }
        if let Some(card) = self.connected.map.current {
            if self.keeps_search(card) {
                return;
            }
            // The open search was closed. The others stay where they are.
            self.connected.map.current = None;
            #[cfg(windows)]
            {
                self.connected.map.session = None;
            }
            self.link_search(cx);
        }
        let link = &self.store.link;
        let feed = link.feeds().searches.borrow().clone();
        let running = feed
            .iter()
            .rev()
            .filter(|r| r.scope == self.store.state.canvas.scope)
            .find_map(|r| link.follow_search(r.id));
        if let Some(ticket) = running {
            let search = requested(&ticket.borrow().request);
            let card = ticket.borrow().card;
            self.connected.map.coming = card;
            self.begin_map(search, card, cx);
            self.follow_map(ticket, None, cx);
            return;
        }
        let here = self.workspace();
        let searches: Vec<_> = self
            .cards()
            .iter()
            .filter(|c| !self.search.read(cx).has(c.id))
            .filter_map(|c| {
                // A run owns its searches, including in another window.
                self.store.subject(c.id)?;
                let subject = self.store.state.canvas.searches.get(&c.id)?.clone();
                let asked = asked(&subject);
                Some(search::Row::stored(c.id, asked, subject))
            })
            .collect();
        if searches.is_empty() {
            return;
        }
        let origin = self.column_origin(cx);
        let room = self.room();
        let left = here.and_then(|here| self.connected.left_open.get(&here));
        let open = left.and_then(|left| left.among(&searches));
        let with = left.and_then(|left| left.with);
        let reader = self.pages.borrow().search_pictures();
        self.search.update(cx, |l, cx| {
            l.restore(searches, origin, room, cx);
            if let Some(card) = open {
                l.set_reader(reader);
                l.open_again(card, with, cx);
            }
        });
        if open.is_some() {
            here.and_then(|here| self.connected.left_open.remove(&here));
            self.connected.map.current = open;
        }
        self.link_search(cx);
    }

    /// The person leaves this workspace, and finds its search open when they
    /// come back.
    pub(in crate::shell) fn leave_open_search(&mut self, from: WorkspaceId, cx: &gpui::App) {
        match self.search.read(cx).left_open() {
            Some(open) => self.connected.left_open.insert(from, open),
            None => self.connected.left_open.remove(&from),
        };
    }
    pub(in crate::shell) fn choose_result(
        &mut self,
        e: &search::Chosen,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = e.of.or(self.connected.map.current) else {
            return;
        };
        let kept = self.store.state.canvas.kept(id);
        let kept = kept.into_iter().find(|(key, _)| *key == e.key);
        if let Some((_, page)) = kept {
            self.page_came(e.key, Some(page), w, cx);
            return self.show_result(page, e.wish, w, cx);
        }
        // Keep, drag and bulk keep create cards without opening them. None
        // authorizes a network visit just to discover a durable address.
        let selected = url::Url::parse(&e.url)
            .ok()
            .filter(zephium_search::is_result_redirect);
        if matches!(e.wish, search::Wish::Keep | search::Wish::Lay(_)) && selected.is_some() {
            self.notice("Open this result first to keep its page", cx);
            return;
        }
        let layer = self.search.read(cx);
        let subject = layer.subject_for(id, selected.as_ref()).cloned();
        // It lies with its search unless it was let go somewhere else.
        let mut pos = None;
        if let search::Wish::Lay(point) = e.wish {
            let wanted = Rect::new(point.x - 240., point.y - 197., 480., 394.);
            let mut taken = layer.taken();
            taken.extend(self.cards().iter().map(|c| c.bounds.rect()));
            taken.extend(self.answer_room(cx));
            let bounds = zephium_canvas::model::search::free_place(wanted, &taken, 16.);
            pos = Some(Bounds::from_rect(bounds));
            let seen = bounds.expand(Point::new(24., 24.));
            let camera = self.canvas.read(cx).camera();
            let to = crate::shell::camera::reveal(camera, seen, self.area());
            self.canvas.update(cx, |c, cx| c.glide(to, cx));
        }
        if self.connected.map.keep.contains_key(&e.key) {
            if e.wish == search::Wish::Whole {
                self.connected.map.whole = Some(e.key);
            }
            return;
        }
        if let Some(link) = selected {
            let scope = self.store.state.canvas.scope;
            if !self.store.state.canvas.bindings.cards.contains_key(&id) {
                return self.page_came(e.key, None, w, cx);
            }
            let (key, wish, title) = (e.key, e.wish, e.title.to_string());
            let (Some(host), Some(subject)) = (self.search_source(), subject) else {
                self.notice("Couldn’t open this result", cx);
                return self.page_came(key, None, w, cx);
            };
            let task = cx.spawn_in(w, async move |this, cx| {
                let destination = host.follow_result(&subject, &link).await;
                let _ = this.update_in(cx, |s, w, cx| {
                    s.connected.map.keep.remove(&key);
                    if s.store.state.canvas.scope != scope
                        || !s.store.state.canvas.bindings.cards.contains_key(&id)
                        || !s
                            .search
                            .read(cx)
                            .subject_for(id, Some(&link))
                            .is_some_and(|current| current.contains_action(&link))
                    {
                        return s.page_came(key, None, w, cx);
                    }
                    if let Some(url) = destination {
                        s.save_result(
                            id,
                            key,
                            wish,
                            p::Open::Page {
                                url: url.into(),
                                title,
                            },
                            pos,
                            cx,
                        );
                    } else {
                        s.notice("Couldn’t open this result", cx);
                        s.page_came(key, None, w, cx);
                    }
                });
            });
            self.connected.map.keep.insert(key, task);
            return;
        }
        let picture = e.picture.as_ref().zip(subject.as_ref());
        if let Some((item_id, subject)) = picture
            && let Some(hit) = subject.find(item_id)
            && let Some(pic) = hit.first.item.picture.clone()
        {
            if hit.first.item.keep != zephium_search::Keep::Always {
                // The source page outlives the captured thumbnail.
                if let Ok(link) = subject.image_link(item_id) {
                    self.save_result(id, e.key, e.wish, link, pos, cx);
                } else {
                    self.notice("Couldn’t keep the picture", cx);
                }
                return;
            }
            let Some(reader) = self.pages.borrow().search_pictures() else {
                self.notice("Couldn’t load the picture", cx);
                return;
            };
            let item = hit.first.item.clone();
            let (key, wish) = (e.key, e.wish);
            let task = cx.spawn(async move |this, cx| {
                let picture = reader.fetch(&pic).await.and_then(|image| image.keep(&item));
                let _ = this.update(cx, |s, cx| {
                    s.connected.map.keep.remove(&key);
                    if s.search.read(cx).subject_of(id).is_none() {
                        return;
                    }
                    match picture {
                        Ok(picture) => s.save_result(id, key, wish, picture, pos, cx),
                        Err(_) => s.notice("Couldn’t keep the picture", cx),
                    }
                });
            });
            self.connected.map.keep.insert(key, task);
            return;
        }
        let page = p::Open::Page {
            url: e.url.clone(),
            title: e.title.to_string(),
        };
        self.save_result(id, e.key, e.wish, page, pos, cx);
    }

    /// Reads the rest of a branch for the wall it has become.
    pub(in crate::shell) fn read_spread(&mut self, e: &search::Spread, cx: &mut Context<Self>) {
        let kind = match e.of {
            zephium_search::form::Grow::Videos => zephium_search::Kind::Video,
            _ => zephium_search::Kind::Image,
        };
        let (host, subject, ticket) = (self.search_source(), e.subject.clone(), e.ticket);
        self.connected.map.spreads = Some(cx.spawn(async move |this, cx| {
            #[cfg(all(windows, feature = "check-app"))]
            let started = std::time::Instant::now();
            let found = match host {
                Some(host) => Some(host.spread(&subject, kind).await),
                None => None,
            };
            #[cfg(all(windows, feature = "check-app"))]
            if kind == zephium_search::Kind::Image {
                let ms = started.elapsed().as_millis();
                match &found {
                    Some(Ok((spread, _))) => eprintln!(
                        "SEEN wall step=spread source=images status=ok count={} ms={ms}",
                        spread.pieces.len()
                    ),
                    Some(Err(error)) => eprintln!(
                        "SEEN wall step=spread source=images error={error:?} count=0 ms={ms}"
                    ),
                    None => {
                        eprintln!("SEEN wall step=spread source=none error=no-host count=0 ms={ms}")
                    }
                }
            }
            let found = match found.unwrap_or(Err(zephium_search::Error::Unavailable)) {
                Ok((spread, subject)) => {
                    let prepare = async move { (spread.pieces, Prepared::new(subject)) };
                    Ok(cx.background_executor().spawn(prepare).await)
                }
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |s, cx| {
                s.search
                    .update(cx, |layer, cx| layer.fill_wall(ticket, found, cx));
            });
        }));
    }

    /// Makes a card of something that was found. It stays tied to what it
    /// came from, wherever its page goes.
    pub(in crate::shell) fn save_result(
        &mut self,
        search: p::CardId,
        key: u64,
        wish: search::Wish,
        what: p::Open,
        at: Option<p::Bounds>,
        cx: &gpui::App,
    ) {
        let page = matches!(what, p::Open::Page { .. });
        if page && self.store.link.sealed() {
            return;
        }
        let front = page
            && self.current_search(search)
            && (wish == search::Wish::Whole
                || self.connected.map.whole == Some(key)
                || wish == search::Wish::Open && self.search.read(cx).is_narrow());
        let edit = p::Intent::Open {
            content: p::Open::Batch(vec![(what, at)]),
            origin: p::Origin::Result(search, key),
        };
        let asked = self.store.link.ask(m::Ask::Edit(edit)).open_in_front(front);
        self.track(
            asked,
            false,
            Some(Box::new(move |this, done, w, cx| {
                let whole = this.connected.map.whole.take_if(|k| *k == key).is_some();
                let wish = if whole { search::Wish::Whole } else { wish };
                let card = done.as_ref().and_then(|done| done.card);
                this.result_saved(search, wish, done, w, cx);
                this.page_came(key, card, w, cx);
            })),
        );
    }

    /// Shows a page that was opened from a search, the way it was asked for.
    pub(in crate::shell) fn show_result(
        &mut self,
        page: CardId,
        wish: search::Wish,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match wish {
            search::Wish::Whole => self.open_card(page, w, cx),
            // There is no room for a page beside the list.
            search::Wish::Open if self.search.read(cx).is_narrow() => self.open_card(page, w, cx),
            search::Wish::Open => {
                self.touch(page);
                self.search.update(cx, |l, cx| l.put_beside(page, cx));
                self.show_search(cx);
                // What was just opened is what the keys mean.
                self.canvas
                    .update(cx, |canvas, _| canvas.selection = Default::default());
                self.board.borrow_mut().in_use = Some(page);
                self.pages.borrow_mut().focus(page, w, cx);
            }
            search::Wish::Keep | search::Wish::Lay(_) | search::Wish::Beside => {}
        }
    }
}
