use super::*;
use search::{Face, Found, Mode, Picture};
use std::sync::Arc;
use zephium_search::{Kind, Mode as M, Request, Subject};

#[derive(Default)]
pub(in crate::shell) struct Map {
    task: Option<Task<()>>,
    pictures: Option<Task<()>>,
    current: Option<(p::CardId, Subject)>,
}

fn found(subject: &Subject) -> Vec<Found> {
    subject
        .hits()
        .iter()
        .take(120)
        .enumerate()
        .map(|(index, hit)| {
            let item = &hit.first.item;
            let title: SharedString = item.title.clone().into();
            let text: SharedString = item.text.clone().unwrap_or_default().into();
            let picture = item.picture.as_ref().map(|pic| Picture {
                image: None,
                width: pic.width.unwrap_or(320),
                height: pic.height.unwrap_or(200),
            });
            let face = match (item.kind, picture.clone()) {
                (Kind::Image, Some(picture)) => Face::Image { title, picture },
                (Kind::Video, Some(picture)) => Face::Video {
                    title,
                    picture,
                    channel: item.site.name.clone().into(),
                    length: "".into(),
                },
                (Kind::News, picture) => Face::News {
                    title,
                    picture,
                    age: item.published.clone().unwrap_or_default().into(),
                },
                (Kind::Person, picture) => Face::Person {
                    name: title,
                    role: text,
                    place: "".into(),
                    picture,
                },
                (Kind::Product | Kind::Offer, Some(picture)) if hit.price().is_some() => {
                    let price = hit
                        .price()
                        .map(|(v, _)| format!("{} {}", v.amount, v.currency))
                        .unwrap_or_default();
                    Face::Product {
                        title,
                        price: price.into(),
                        picture,
                        rating: None,
                        was: None,
                        offers: vec![],
                    }
                }
                _ => Face::Web { title, text },
            };
            let row = Found::new(
                index as u64 + 1,
                item.url.to_string(),
                item.site.name.clone(),
                None,
                face,
            );
            match item.kind {
                Kind::Discussion => row.topic(search::Topic::Discussions),
                Kind::Video => row.topic(search::Topic::Watch),
                Kind::Image => row.topic(search::Topic::Pictures),
                _ => row,
            }
        })
        .collect()
}
impl Shell {
    pub(super) fn search_map(
        &mut self,
        asked: &SearchAsked,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.search_source() else {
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
        self.connected.map = Map::default();
        self.pulled.clear();
        self.link_search(cx);
        self.connected.map.task = Some(cx.spawn_in(w, async move |this, cx| {
            let (tx, mut rx) = tokio::sync::watch::channel(None);
            let work = host.run(request, move |view| {
                tx.send_replace(Some((view.card, view.subject.clone())));
            });
            tokio::pin!(work);
            let result = loop {
                tokio::select! {
                    r = &mut work => break r,
                    Ok(()) = rx.changed() => {
                        let update = rx.borrow_and_update().clone();
                        if let Some((id,s)) = update
                            && this.update(cx, |this,cx| this.fill_map(id,s,cx)).is_err()
                        {
                            return
                        }
                    }
                }
            };
            let _ = this.update(cx, |this, cx| {
                if let Some((id, s)) = rx.borrow_and_update().clone() {
                    this.fill_map(id, s, cx)
                }
                this.search.update(cx, |l, cx| l.done(cx));
                this.connected.map.task = None;
                if result.is_err() {
                    this.notice("Search could not finish", cx)
                } else {
                    this.map_pictures(cx)
                }
            });
        }));
    }

    fn map_pictures(&mut self, cx: &mut Context<Self>) {
        let Some((card, subject)) = &self.connected.map.current else {
            return;
        };
        let Some(reader) = self.pages.borrow().search_pictures() else {
            return;
        };
        let card = *card;
        let requests: Vec<_> = subject
            .hits()
            .iter()
            .take(120)
            .enumerate()
            .filter_map(|(i, h)| Some((i as u64 + 1, h.first.item.picture.clone()?)))
            .take(32)
            .collect();
        self.connected.map.pictures = Some(cx.spawn(async move |this, cx| {
            for (id, picture) in requests {
                let Ok(fetched) = reader.fetch(&picture).await else {
                    continue;
                };
                let bytes = fetched.image().bytes;
                let Ok(Some(image)) =
                    tokio::task::spawn_blocking(move || media::decode(&bytes, 512)).await
                else {
                    continue;
                };
                if !matches!(
                    this.update(cx, |s, cx| {
                        if s.connected
                            .map
                            .current
                            .as_ref()
                            .is_none_or(|(current, _)| *current != card)
                        {
                            return false;
                        }
                        s.search
                            .update(cx, |layer, cx| layer.set_picture(id, Arc::new(image), cx));
                        true
                    }),
                    Ok(true)
                ) {
                    return;
                }
            }
        }));
    }
    fn fill_map(&mut self, id: p::CardId, s: Subject, cx: &mut Context<Self>) {
        let about = s.entity().map(|e| search::About {
            name: e.name.clone().into(),
            kind: e.kind.clone().into(),
            text: e.text.clone().unwrap_or_default().into(),
            figures: vec![],
            picture: None,
        });
        let rows = found(&s);
        self.search.update(cx, |l, cx| {
            if let Some(a) = about {
                l.about(a, cx)
            }
            l.add(rows, cx)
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
                let index = s
                    .hits()
                    .iter()
                    .position(|h| h.first.item.url.as_str() == url)?;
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
        self.fill_map(id, subject, cx);
        self.map_pictures(cx);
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
        if let Some(page) = self
            .cards()
            .iter()
            .find(|c| {
                matches!(c.origin,Origin::Card(source) if Some(source)==self.local(*id))
                    && matches!(self.store.content(c.kind),Some(Content::Page{url}) if url==e.url)
            })
            .map(|c| c.id)
        {
            if !e.keep {
                self.open_card(page, w, cx)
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
        while self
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
        if let Ok(edit) = s.keep(*id, &[(&item.id, Some(pos))]) {
            self.enqueue(
                self.scope,
                m::Job::Native(edit),
                m::After::Result(e.id, e.keep),
            )
        }
    }
}
