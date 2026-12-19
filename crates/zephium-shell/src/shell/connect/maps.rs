use super::*;
use search::{Mode, Search};
use std::sync::Arc;

use zephium_search::{Kind, Mode as M, Request, Subject};

#[derive(Default)]
pub(in crate::shell) struct Map {
    task: Option<Task<()>>,
    landing: Option<Subscription>,
    keep: HashMap<u64, Task<()>>,
    current: Option<p::CardId>,
}

/// What was searched for to find `subject`.
pub(in crate::shell) fn asked(subject: &Subject) -> Search {
    let request = subject.request();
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
    pub(in crate::shell) fn open_result_page(
        &mut self,
        page: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let home = self.canvas.read(cx).camera();
        // A result opens outside the map. Redirect the ordinary card landing
        // before the first closing frame, only for this visit.
        self.connected.map.landing = Some(cx.observe(&self.canvas, move |this, canvas, cx| {
            if this.place == Place::Closing(page)
                && canvas.read(cx).entered() == Some(crate::shell::canvas_id(page))
                && canvas.read(cx).travelling()
            {
                this.connected.map.landing = None;
                canvas.update(cx, |canvas, cx| canvas.back_to(home, cx));
            } else if this.place.card().is_some_and(|id| id != page) {
                this.connected.map.landing = None;
            }
        }));
        self.open_card(page, window, cx);
    }
    /// Whether the search in front has come to its end.
    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn map_ended(&self) -> bool {
        let map = &self.connected.map;
        map.task.is_none() && map.current.is_some()
    }
    pub(in crate::shell) fn current_search(&self, id: p::CardId) -> bool {
        self.connected.map.current == Some(id)
    }
    pub(super) fn search_map(
        &mut self,
        asked: &SearchAsked,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connected.map = Map::default();
        self.pulled.clear();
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
        if asked.mode == Mode::Pictures {
            request.parts = vec![Kind::Image]
        }
        let reader = self.pages.borrow().search_pictures();
        self.search.update(cx, |l, _| l.set_reader(reader));
        self.connected.map.task = Some(cx.spawn_in(w, async move |this, cx| {
            let (tx, mut rx) = tokio::sync::watch::channel(None);
            // The join set aborts the request when the owner leaves the workspace.
            let mut work = tokio::task::JoinSet::new();
            work.spawn(async move {
                host.run(request, move |view| {
                    tx.send_replace(Some((view.card, Arc::new(view.subject.clone()))));
                }).await
            });
            let result = loop {
                tokio::select! {
                    r = work.join_next() => break r.and_then(Result::ok).unwrap_or(Err(zephium_search::Error::Unavailable)),
                    Ok(()) = rx.changed() => {
                        let update = rx.borrow_and_update().clone();
                        if let Some((id, s)) = update
                            && this.update(cx, |this, cx| this.fill_map(id, s, cx)).is_err()
                        {
                            return;
                        }
                    }
                }
            };
            let _ = this.update(cx, |this, cx| {
                if let Some((id, s)) = rx.borrow_and_update().clone() {
                    this.fill_map(id, s, cx)
                }
                this.search.update(cx, |l, cx| l.finish(result.err(), cx));
                this.connected.map.task = None;
            });
        }));
    }
    fn fill_map(&mut self, id: p::CardId, subject: Arc<Subject>, cx: &mut Context<Self>) {
        self.search
            .update(cx, |l, cx| l.fill(Some(id), subject, cx));
        self.connected.map.current = Some(id);
        self.link_search(cx);
    }
    /// An earlier search was opened on the map again.
    pub(in crate::shell) fn map_reopened(
        &mut self,
        card: Option<p::CardId>,
        cx: &mut Context<Self>,
    ) {
        self.connected.map.task = None;
        self.connected.map.current = card;
        // Each search reads within its own bounds, so an opened one does not
        // go on with what the last one left.
        let reader = self.pages.borrow().search_pictures();
        self.search.update(cx, |l, _| l.set_reader(reader));
        self.adopt_kept(cx);
    }
    /// Ties the cards kept from the current search to what they came from.
    /// Between two runs of the app only the address still connects them.
    fn adopt_kept(&mut self, cx: &mut Context<Self>) {
        self.pulled.clear();
        if let Some(id) = self.connected.map.current {
            let layer = self.search.read(cx);
            let kept: HashMap<u64, CardId> = self
                .cards()
                .iter()
                .filter(|c| c.origin.parent() == Some(id))
                .filter_map(|c| Some((layer.keys_of(self.store.address(c.id)?)?, c.id)))
                .collect();
            self.pulled = kept;
        }
        self.link_search(cx);
    }
    pub(super) fn restore_map(&mut self, cx: &mut Context<Self>) {
        if self.connected.map.task.is_some() {
            return;
        }
        if let Some(card) = self.connected.map.current {
            if self.store.state.canvas.bindings.cards.contains_key(&card) {
                return;
            }
            self.connected.map.current = None;
            self.search.update(cx, |l, cx| l.clear(cx));
        }
        let searches: Vec<_> = self
            .cards()
            .iter()
            .filter_map(|c| {
                self.store.subject(c.id)?;
                let subject = self.store.state.canvas.searches.get(&c.id)?.clone();
                Some((c.id, asked(&subject), subject))
            })
            .collect();
        let Some((card, ..)) = searches.last() else {
            return;
        };
        self.connected.map.current = Some(*card);
        let reader = self.pages.borrow().search_pictures();
        let origin = self.map_origin(cx);
        let narrow = self.map_narrow();
        self.search.update(cx, |l, cx| {
            l.set_reader(reader);
            l.restore(searches, origin, narrow, cx);
        });
        self.adopt_kept(cx);
        self.frame_map(cx);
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
        if let Some(page) = self.pulled.get(&e.key).copied()
            && self.card(page).is_some()
        {
            if !e.keep {
                self.open_result_page(page, w, cx)
            }
            return;
        }
        let layer = self.search.read(cx);
        let (Some(slot), Some(area)) = (layer.slot_of(e.key), layer.bounds()) else {
            return;
        };
        // Over the map and the row of earlier searches, out of its view.
        let over = zephium_canvas::model::search::PAST_REACH + 540.;
        let mut bounds = Rect::new(slot.origin.x, area.origin.y - over, 480., 394.);
        if let Some(point) = e.drop_at {
            bounds = Rect::new(point.x - 240., point.y - 197., 480., 394.);
        }
        while e.drop_at.is_none()
            && self
                .cards()
                .iter()
                .any(|c| bounds.overlaps(c.bounds.rect()))
        {
            bounds = bounds.translated(Point::new(0., -430.))
        }
        let pos = Bounds::from_rect(bounds);
        let subject = layer.subject().cloned();
        let picture = e.picture.as_ref().zip(subject.as_ref());
        if let Some((item_id, subject)) = picture
            && let Some(hit) = subject.find(item_id)
            && let Some(pic) = hit.first.item.picture.clone()
        {
            if hit.first.item.keep != zephium_search::Keep::Always {
                // These pixels may not be stored, so their address is kept.
                if let Ok(edit) = subject.image_link(id, item_id, pos) {
                    self.save_result(id, e.key, e.keep, edit);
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
                let edit = reader
                    .fetch(&pic)
                    .await
                    .and_then(|image| image.keep(id, &item));
                let _ = this.update(cx, |s, cx| {
                    s.connected.map.keep.remove(&key);
                    if !s.current_search(id) {
                        return;
                    }
                    if let Ok(p::Intent::Open { content, origin }) = edit {
                        let content = p::Open::Batch(vec![(content, Some(pos))]);
                        s.save_result(id, key, true, p::Intent::Open { content, origin });
                    } else {
                        s.notice("Couldn’t keep the picture", cx);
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
        let edit = p::Intent::Open {
            content: p::Open::Batch(vec![(page, Some(pos))]),
            origin: p::Origin::Search(id),
        };
        self.save_result(id, e.key, e.keep, edit);
    }

    /// Makes a card of something on the map, and opens it unless it is only
    /// kept.
    fn save_result(&mut self, search: p::CardId, key: u64, keep: bool, edit: p::Intent) {
        self.then(m::Ask::Edit(edit), move |this, done, w, cx| {
            this.result_saved(search, key, keep, done, w, cx)
        });
    }
}
