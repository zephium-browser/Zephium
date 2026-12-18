use super::projection::{figures, found};
use super::*;
use search::Mode;
use std::sync::Arc;

use zephium_search::{Kind, Mode as M, Request, Subject};

#[derive(Default)]
pub(in crate::shell) struct Map {
    task: Option<Task<()>>,
    landing: Option<Subscription>,
    keep: HashMap<u64, Task<()>>,
    current: Option<(p::CardId, Arc<Subject>)>,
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
                && canvas.read(cx).entered() == Some(page)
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
    pub(in crate::shell) fn current_search(&self, id: p::CardId) -> bool {
        self.connected
            .map
            .current
            .as_ref()
            .is_some_and(|(current, _)| *current == id)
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
        self.search.update(cx, |l, _| l.reader(reader));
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
    fn fill_map(&mut self, id: p::CardId, s: Arc<Subject>, cx: &mut Context<Self>) {
        let about = s.entity().map(|e| search::About {
            name: e.name.clone().into(),
            kind: e.kind.clone().into(),
            text: e.text.clone().unwrap_or_default().into(),
            figures: figures(e.facts.iter()),
            picture: None,
        });
        let rows = found(&s);
        self.search.update(cx, |l, cx| {
            if let Some(a) = about {
                l.about(a, cx)
            }
            l.sync(s.clone(), rows, cx);
        });
        let source = self.local(id);
        self.pulled = self
            .cards()
            .iter()
            .filter_map(|c| {
                if !matches!(c.origin,Origin::Card(parent) if Some(parent)==source) {
                    return None;
                }
                let Content::Page { url } = self.store.content(c.kind)? else {
                    return None;
                };
                let index = s.hits().iter().position(|h| {
                    h.first.item.url.as_str() == url
                        || (h.first.item.kind == Kind::Image
                            && h.first
                                .item
                                .picture
                                .as_ref()
                                .is_some_and(|p| p.url.as_str() == url))
                })?;
                Some((index as u64 + 1, c.id))
            })
            .collect();
        self.link_search(cx);
        self.connected.map.current = Some((id, s));
    }
    pub(super) fn restore_map(&mut self, cx: &mut Context<Self>) {
        if self.connected.map.task.is_some() {
            return;
        }
        if let Some((card, _)) = &self.connected.map.current {
            if self.local(*card).is_some() {
                return;
            }
            self.connected.map.current = None;
            self.search.update(cx, |l, cx| l.clear(cx));
        }
        let Some(product) = self.store.product() else {
            return;
        };
        let Some((id, subject)) = self.cards().iter().rev().find_map(|c| {
            let (id, subject) = product.subject(c.id)?;
            Some((id, subject?.clone()))
        }) else {
            return;
        };
        let mode = match subject.request().mode {
            M::Everything if subject.request().parts == [Kind::Image] => Mode::Pictures,
            M::Everything => Mode::Everything,
            M::Research => Mode::Research,
            M::Shopping => Mode::Shopping,
            M::People => Mode::People,
            M::Companies => Mode::Companies,
            M::Finance => Mode::Finance,
        };
        self.begin_search(
            search::Search {
                query: subject.request().query.clone().into(),
                mode,
                about: None,
            },
            cx,
        );
        self.fill_map(id, Arc::new(subject), cx);

        self.search.update(cx, |l, cx| l.done(cx));
    }
    pub(in crate::shell) fn choose_result(
        &mut self,
        e: &search::Chosen,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((id, s)) = &self.connected.map.current else {
            return;
        };
        let Some(hit) = s.hits().get((e.id as usize).wrapping_sub(1)) else {
            return;
        };
        let item = &hit.first.item;
        if item.url.as_str() != e.url {
            return;
        }
        let image = e.keep && item.kind == Kind::Image && item.picture.is_some();
        let target = if image {
            item.picture
                .as_ref()
                .map(|p| p.url.as_str())
                .unwrap_or(&e.url)
        } else {
            &e.url
        };
        if let Some(page) = self
            .cards()
            .iter()
            .find(|c| {
                matches!(c.origin,Origin::Card(source) if Some(source)==self.local(*id))
                    && matches!(self.store.content(c.kind),Some(Content::Page{url}) if url==target)
            })
            .map(|c| c.id)
        {
            if !e.keep {
                self.open_result_page(page, w, cx)
            }
            return;
        }
        let (Some(slot), Some(area)) = (
            self.search.read(cx).slot_of(e.id),
            self.search.read(cx).bounds(),
        ) else {
            return;
        };
        let mut bounds = Rect::new(slot.origin.x, area.origin.y - 490., 480., 394.);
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
        let b = Bounds::from_rect(bounds);
        let pos = p::Bounds {
            x: b.x,
            y: b.y,
            width: b.width,
            height: b.height,
        };
        if image
            && item.keep == zephium_search::Keep::Always
            && let Some(pic) = item.picture.clone()
        {
            if self.connected.map.keep.contains_key(&e.id) {
                return;
            }
            let Some(reader) = self.pages.borrow().search_pictures() else {
                self.notice("Couldn’t load the picture", cx);
                return;
            };
            let card = *id;
            let item = item.clone();
            let found = e.id;
            let task = cx.spawn(async move |this, cx| {
                let edit = reader
                    .fetch(&pic)
                    .await
                    .and_then(|image| image.keep(card, &item));
                let _ = this.update(cx, |s, cx| {
                    s.connected.map.keep.remove(&found);
                    if !s.current_search(card) {
                        return;
                    }
                    if let Ok(p::Intent::Open { content, origin }) = edit {
                        s.enqueue(
                            s.scope,
                            m::Job::Native(p::Intent::Open {
                                content: p::Open::Batch(vec![(content, Some(pos))]),
                                origin,
                            }),
                            m::After::Result(card, found, true),
                        );
                    } else {
                        s.notice("Couldn’t keep the picture", cx);
                    }
                });
            });
            self.connected.map.keep.insert(found, task);
            return;
        }
        let edit = if image {
            s.image_link(*id, &item.id, pos)
        } else {
            s.keep(*id, &[(&item.id, Some(pos))])
        };
        if let Ok(edit) = edit {
            self.enqueue(
                self.scope,
                m::Job::Native(edit),
                m::After::Result(*id, e.id, e.keep),
            )
        }
    }
}
