use super::*;
use search::{reads::Prepared, Mode, Search};
use std::sync::Arc;

use zephium_host::cards::{SearchPlaces, SearchState, SearchTicket};
use zephium_search::{Kind, Mode as M, Request, Subject};

#[derive(Default)]
pub(in crate::shell) struct Map {
    task: Option<Task<()>>,
    media: Option<(Task<()>, Subscription)>,
    keep: HashMap<u64, Task<()>>,
    opening: HashMap<u64, (Rect, bool)>,
    current: Option<p::CardId>,
    // A folded card may have fallen out of the host's recent-results window.
    requested: Option<CardId>,
    folded: bool,
    #[cfg(feature = "check-app")]
    ready: HashMap<Kind, std::time::Instant>,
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
        map.task.is_none() && map.media.is_none() && map.current.is_some()
    }
    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn tab_ready(&self, kind: Kind) -> Option<std::time::Instant> {
        self.connected.map.ready.get(&kind).copied()
    }
    pub(in crate::shell) fn current_search(&self, id: p::CardId) -> bool {
        !self.connected.map.folded && self.connected.map.current == Some(id)
    }
    pub(super) fn search_map(
        &mut self,
        asked: &SearchAsked,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shortcut = self
            .pages
            .borrow()
            .search()
            .and_then(|source| source.shortcut(&asked.query));
        if let Some(url) = shortcut {
            self.open_page(url.into(), crate::model::Origin::Field);
            return;
        }
        self.connected.map = Map::default();
        self.link_search(cx);
        let Some(host) = self.search_source() else {
            self.search.update(cx, |l, cx| {
                l.finish(Some(zephium_search::Error::Unavailable), cx)
            });
            return;
        };
        let mut request = Request::new(
            &asked.query,
            match asked.mode {
                Mode::Shopping => M::Shopping,
                Mode::Research => M::Research,
                Mode::Finance => M::Finance,
                Mode::Companies => M::Companies,
                Mode::People => M::People,
                _ => M::Everything,
            },
        );
        request.depth = asked.depth;
        if asked.mode == Mode::Pictures {
            request.parts = vec![Kind::Image]
        }
        match host.start(request) {
            Ok(ticket) => {
                self.focus_run(ticket.borrow().card, cx);
                self.follow_map(ticket, host, true, w, cx)
            }
            Err(error) => self.search.update(cx, |l, cx| l.finish(Some(error), cx)),
        }
    }

    fn follow_map(
        &mut self,
        mut ticket: SearchTicket,
        host: zephium_host::cards::WorkspaceSearch,
        requested_here: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reader = self.pages.borrow().search_pictures();
        self.search.update(cx, |l, _| l.set_reader(reader));
        self.connected.map.task = Some(cx.spawn_in(w, async move |this, cx| {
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
                        .update(cx, |s, cx| s.fill_map(id, prepared, row.places, cx))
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
            let _ = this.update_in(cx, |this, w, cx| {
                let problem = result.err();
                this.search.update(cx, |l, cx| l.finish(problem, cx));
                let needs_page = match problem {
                    Some(zephium_search::Error::Wall(wall)) => {
                        matches!(
                            wall,
                            zephium_search::Wall::Unreadable | zephium_search::Wall::Consent
                        )
                    }
                    Some(_) => true,
                    None => false,
                };
                // Following a profile search never asks to navigate this window.
                if requested_here
                    && (this.store.link.private
                        || matches!(
                            problem,
                            Some(zephium_search::Error::Wall(zephium_search::Wall::Consent))
                        ))
                    && !this.field.open
                    && needs_page
                    && this.place == Place::Canvas
                    && this
                        .search
                        .read(cx)
                        .subject()
                        .is_some_and(|s| s.hits().is_empty())
                    && let Some(url) = this.search.read(cx).engine_page()
                {
                    this.open_page(
                        url.to_string(),
                        this.search
                            .read(cx)
                            .card()
                            .map_or(Origin::Field, Origin::Search),
                    );
                }
                this.connected.map.task = None;
                if let Ok(id) = result {
                    this.read_map_media(id, host, w, cx);
                }
            });
        }));
    }
    pub(in crate::shell) fn leave_map(&mut self, cx: &mut Context<Self>) {
        if self.connected.map.media.take().is_some() {
            self.search.update(cx, |l, cx| l.media_done(cx));
        }
    }

    fn read_map_media(
        &mut self,
        id: p::CardId,
        host: zephium_host::cards::WorkspaceSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut found) = self.search.read(cx).subject().cloned() else {
            return;
        };
        if found.engine().is_none()
            || !found.request().parts.is_empty()
            || found.hits().is_empty()
            || self.place != Place::Canvas
            || self.places.open.is_some()
        {
            return;
        }
        let visible = cx.observe(&self.canvas, |s, canvas, cx| {
            let canvas = canvas.read(cx);
            if !canvas.travelling()
                && s.search
                    .read(cx)
                    .bounds()
                    .is_none_or(|b| !b.overlaps(canvas.camera().visible(canvas.viewport())))
            {
                s.leave_map(cx);
            }
        });
        // Give the first page its own frame. Leaving the map drops the task
        // and its JoinSet, releasing the hidden view even during a slow load.
        self.search.update(cx, |l, _| l.media_started());
        let (drawn, wait) = tokio::sync::oneshot::channel();
        window.on_next_frame(move |_, _| {
            let _ = drawn.send(());
        });
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            if wait.await.is_err() {
                return;
            }
            let current = this.update(cx, |s, cx| {
                let canvas = s.canvas.read(cx);
                s.current_search(id)
                    && s.place == Place::Canvas
                    && s.places.open.is_none()
                    && s.search
                        .read(cx)
                        .bounds()
                        .is_some_and(|b| b.overlaps(canvas.camera().visible(canvas.viewport())))
            });
            if matches!(current, Ok(true)) {
                let mut tabs = tokio::task::JoinSet::new();
                for kind in [Kind::Image, Kind::Video] {
                    let reader = host.clone();
                    let original = found.clone();
                    tabs.spawn(async move {
                        let tab = reader.media(&original, kind).await.ok()?;
                        Some((kind, tab))
                    });
                }
                while let Some(result) = tabs.join_next().await {
                    let Ok(Some((_kind, tab))) = result else {
                        continue;
                    };
                    let previous = found.clone();
                    let Ok(Ok(prepared)) = tokio::task::spawn_blocking(move || {
                        tab.extend(&previous).map(Prepared::new)
                    })
                    .await
                    else {
                        continue;
                    };
                    found = prepared.subject.clone();
                    let _ = this.update(cx, |s, cx| {
                        if s.current_search(id) {
                            #[cfg(feature = "check-app")]
                            s.connected
                                .map
                                .ready
                                .insert(_kind, std::time::Instant::now());
                            s.search.update(cx, |l, cx| {
                                let subject = l.receive_tiles(prepared, cx);
                                l.add_media(subject, cx);
                            });
                        }
                    });
                }
            }
            let _ = this.update(cx, |s, cx| {
                if s.current_search(id) {
                    s.leave_map(cx);
                }
            });
        });
        self.connected.map.media = Some((task, visible));
    }

    fn fill_map(
        &mut self,
        id: p::CardId,
        prepared: Prepared,
        places: SearchPlaces,
        cx: &mut Context<Self>,
    ) {
        self.search.update(cx, |l, cx| {
            let subject = l.receive_tiles(prepared, cx);
            l.fill(Some(id), subject, places, cx)
        });
        self.connected.map.current = Some(id);
        self.focus_run(Some(id), cx);
        self.link_search(cx);
    }
    /// An earlier search was opened on the map again.
    pub(in crate::shell) fn map_reopened(
        &mut self,
        card: Option<p::CardId>,
        cx: &mut Context<Self>,
    ) {
        self.connected.map.task = None;
        self.leave_map(cx);
        self.connected.map.opening.clear();
        self.connected.map.keep.clear();
        self.connected.map.folded = false;
        self.connected.map.requested = None;
        self.connected.map.current = card;
        self.focus_run(card, cx);
        self.frame_map(cx);
        // Each search reads within its own bounds, so an opened one does not
        // go on with what the last one left.
        let reader = self.pages.borrow().search_pictures();
        self.search.update(cx, |l, _| l.set_reader(reader));
        self.link_search(cx);
    }
    /// The cards kept from the current search, each with what it came from.
    pub(in crate::shell) fn kept(&self) -> impl Iterator<Item = (u64, CardId)> + '_ {
        let current = self
            .connected
            .map
            .current
            .filter(|_| !self.connected.map.folded);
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
        let Some(search) = self
            .subject(id)
            .filter(|_| self.run_cards().contains_key(&id))
        else {
            return;
        };
        let saved = search::Folded::stored(id, asked(&subject), subject, search.places);
        let origin = self.map_origin(cx);
        let narrow = self.map_narrow();
        self.search
            .update(cx, |l, cx| l.open_run(saved, origin, narrow, cx));
        self.map_reopened(Some(id), cx);
        self.canvas.update(cx, |canvas, _| canvas.touch());
        self.frame_map(cx);
    }

    pub(in crate::shell) fn fold_map(&mut self, cx: &mut Context<Self>) {
        self.connected.map.requested = None;
        self.connected.map.folded = true;
        self.connected.map.keep.clear();
        self.connected.map.opening.clear();
        self.connected.map.task = None;
        self.leave_map(cx);
        if self.search.read(cx).asked().is_none() {
            return;
        }
        self.search.update(cx, |l, cx| {
            l.fold_now(cx);
            cx.notify()
        });
    }

    pub(in crate::shell) fn request_map(&mut self, id: CardId) {
        self.connected.map.requested = Some(id);
        self.ask_visible();
    }

    pub(in crate::shell) fn map_detail(&self) -> Option<CardId> {
        self.connected.map.requested.or(self
            .connected
            .map
            .current
            .filter(|_| !self.connected.map.folded))
    }

    pub(super) fn restore_map(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.connected.map.requested {
            if self.subject(id).is_some() {
                self.connected.map.requested = None;
                self.go_to(id, cx);
                return;
            }
            if self.card(id).is_some() {
                return;
            }
            self.connected.map.requested = None;
        }
        if self.connected.map.folded {
            return;
        }
        if self.connected.map.task.is_some() {
            return;
        }
        if let Some(card) = self.connected.map.current {
            if self.store.state.canvas.bindings.cards.contains_key(&card) {
                return;
            }
            self.leave_map(cx);
            self.connected.map.current = None;
            self.search.update(cx, |l, cx| l.clear(cx));
        }
        let link = &self.store.link;
        let feed = link.feeds().searches.borrow().clone();
        let running = feed
            .iter()
            .rev()
            .filter(|r| r.scope == self.store.state.canvas.scope)
            .find_map(|r| link.follow_search(r.id));
        if let Some(ticket) = running
            && let Some(host) = self.search_source()
        {
            let search = requested(&ticket.borrow().request);
            self.begin_map(search, ticket.borrow().card, cx);
            self.follow_map(ticket, host, false, window, cx);
            return;
        }
        let spine = &self.search.read(cx).spine;
        if let Some(last) = spine.rows.last()
            && let Some(id) = last
                .run
                .requests
                .last()
                .copied()
                .or_else(|| last.run.pages.last().copied())
            && self
                .store
                .state
                .canvas
                .row(id)
                .is_some_and(|c| !matches!(c.kind, CardKind::Search(_)))
            && spine.rows.iter().any(|r| !r.run.requests.is_empty())
        {
            self.focus_run(Some(id), cx);
            self.connected.map.folded = true;
            return;
        }
        let searches: Vec<_> = self
            .cards()
            .iter()
            .filter_map(|c| {
                // A run owns its searches, including in another window.
                self.store.subject(c.id)?;
                let subject = self.store.state.canvas.searches.get(&c.id)?.clone();
                let places = self.subject(c.id)?.places;
                let asked = asked(&subject);
                Some(search::Folded::stored(c.id, asked, subject, places))
            })
            .collect();
        let Some(card) = searches.last().and_then(|s| s.card) else {
            return;
        };
        self.connected.map.current = Some(card);
        let reader = self.pages.borrow().search_pictures();
        self.focus_run(Some(card), cx);
        let origin = self
            .search
            .read(cx)
            .spine
            .origin(card)
            .unwrap_or_else(|| self.map_origin(cx));
        let narrow = self.map_narrow();
        self.search.update(cx, |l, cx| {
            l.set_reader(reader);
            l.restore(searches, origin, narrow, cx);
        });
        self.link_search(cx);
        if self.search.read(cx).unseen() {
            self.frame_map(cx);
        }
    }
    pub(in crate::shell) fn choose_result(
        &mut self,
        e: &search::Chosen,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.connected.map.current else {
            return;
        };
        let kept = self.kept().find(|(key, _)| *key == e.key);
        if let Some((_, page)) = kept {
            if !e.keep {
                if e.full {
                    self.open_card(page, w, cx)
                } else {
                    self.activate_page(page, w, cx)
                }
            }
            return;
        }
        let layer = self.search.read(cx);
        let (Some(slot), Some(area)) = (layer.slot_of(e.key), layer.bounds()) else {
            return;
        };
        let pending = &mut self.connected.map.opening;
        if let Some((_, full)) = pending.get_mut(&e.key) {
            *full |= e.full;
            return;
        }
        let mut taken = layer.taken();
        taken.extend(
            self.store
                .state
                .canvas
                .cards
                .iter()
                .filter(|c| {
                    !layer.spine.hidden.contains(&c.id) && !matches!(c.kind, CardKind::Search(_))
                })
                .map(|c| c.bounds.rect()),
        );

        taken.extend(self.connected.map.opening.values().map(|(r, _)| *r));
        let bounds = if let Some(point) = e.drop_at {
            let wanted = Rect::new(point.x - 240., point.y - 197., 480., 394.);
            zephium_canvas::model::search::free_place(wanted, &taken, 16.)
        } else {
            zephium_canvas::model::search::beside(area, slot, &taken)
        };
        let pos = Bounds::from_rect(bounds);
        let subject = layer.subject().cloned();
        if e.drop_at.is_some() {
            let seen = bounds.expand(Point::new(24., 24.));
            let camera = self.canvas.read(cx).camera();
            let to = crate::shell::camera::reveal(camera, seen, self.area());
            self.canvas.update(cx, |c, cx| c.glide(to, cx));
        }
        let picture = e.picture.as_ref().zip(subject.as_ref());
        if let Some((item_id, subject)) = picture
            && let Some(hit) = subject.find(item_id)
            && let Some(pic) = hit.first.item.picture.clone()
        {
            if hit.first.item.keep != zephium_search::Keep::Always {
                // The source page outlives the captured thumbnail.
                if let Ok(link) = subject.image_link(item_id) {
                    self.save_result(id, e.key, e.keep, link, pos);
                } else {
                    self.notice("Couldn’t keep the picture", cx);
                }
                return;
            }
            if self.connected.map.keep.contains_key(&e.key) {
                return;
            }
            let Some(reader) = self.pages.borrow().search_pictures() else {
                self.notice("Couldn’t load the picture", cx);
                return;
            };
            let item = hit.first.item.clone();
            let key = e.key;
            let task = cx.spawn(async move |this, cx| {
                let picture = reader.fetch(&pic).await.and_then(|image| image.keep(&item));
                let _ = this.update(cx, |s, cx| {
                    s.connected.map.keep.remove(&key);
                    if !s.current_search(id) {
                        return;
                    }
                    match picture {
                        Ok(picture) => s.save_result(id, key, true, picture, pos),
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
        self.connected.map.opening.insert(e.key, (bounds, e.full));
        self.save_result(id, e.key, e.keep, page, pos);
    }

    /// Makes a card of something on the map, and opens it unless it is only
    /// kept. It stays tied to what it came from, wherever its page goes.
    fn save_result(
        &mut self,
        search: p::CardId,
        key: u64,
        keep: bool,
        what: p::Open,
        at: p::Bounds,
    ) {
        let edit = p::Intent::Open {
            content: p::Open::Batch(vec![(what, Some(at))]),
            origin: p::Origin::Result(search, key),
        };
        self.then(m::Ask::Edit(edit), move |this, done, w, cx| {
            if !this.current_search(search) || this.search.read(cx).card() != Some(search) {
                return;
            }
            let full = this
                .connected
                .map
                .opening
                .remove(&key)
                .is_some_and(|(_, full)| full);
            this.result_saved(search, keep, full, done, w, cx)
        });
    }
}
