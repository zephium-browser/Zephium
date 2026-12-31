//! The page a piece of work makes: it stands beside its words as soon as
//! there is something to see, and shows every change by itself.

use std::path::PathBuf;
use std::time::SystemTime;

use super::section::{GAP, LEAST};
use super::*;
use crate::model::{Bounds, Origin};

pub(in crate::shell) struct Made {
    /// The page as it is shown, and the file it is.
    page: Option<CardId>,
    file: Option<PathBuf>,
    /// How that file was when it was last shown.
    shown: SystemTime,
    opening: Option<Task<()>>,
    again: Option<Task<()>>,
    /// The person took it away, so it stays away.
    away: bool,
}

impl Default for Made {
    fn default() -> Self {
        Self {
            page: None,
            file: None,
            shown: SystemTime::now(),
            opening: None,
            again: None,
            away: false,
        }
    }
}

impl Made {
    /// Another one goes on with it. It shows the page from its own folder once
    /// it has changed something.
    pub(super) fn goes_over(&mut self) {
        (self.page, self.opening, self.again) = (None, None, None);
    }
}

fn html(path: &str) -> bool {
    let path = path.to_lowercase();
    path.ends_with(".html") || path.ends_with(".htm")
}

impl Shell {
    /// The page this one made before, if it still lies here.
    fn made_before(&self, card: CardId) -> Option<CardId> {
        let own = self
            .cards()
            .iter()
            .filter(|c| c.origin == Origin::Agent(card));
        let mut here = own.filter(|c| {
            let url = self.store.address(c.id);
            url.is_some_and(zephium_host::cards::outside::made_here)
        });
        here.next().map(|c| c.id)
    }

    /// Shows the page it makes, or shows it anew. `back` is for one that is
    /// only seen again: nothing opens then that was not there.
    pub(super) fn look_made(&mut self, card: CardId, back: bool, cx: &mut Context<Self>) {
        let layer = self.session_layer.read(cx);
        let Some(work) = layer.work(card) else { return };
        let files = work.files();
        let before = self.made_before(card);
        let Some(live) = self.working.live.get_mut(&card) else {
            return;
        };
        // One that serves its page shows every change by itself.
        if live.served.is_some() {
            return;
        }
        let made = &mut live.made;
        if let Some(page) = made.page {
            if before.is_none() {
                made.away = true;
                made.page = None;
                return;
            }
            made.shown = SystemTime::now();
            made.again = Some(cx.spawn(async move |this, cx| {
                // Several files are often written one right after the other.
                let settles = Duration::from_secs(1) / 3;
                cx.background_executor().timer(settles).await;
                let _ = this.update(cx, |s, cx| {
                    s.pages.borrow_mut().reload(page);
                    s.canvas.update(cx, |_, cx| cx.notify());
                });
            }));
            return;
        }
        if made.away || made.opening.is_some() || back && before.is_none() {
            return;
        }
        // The first page of a site is its beginning.
        let pages = files.iter().filter(|f| html(&f.path));
        let index = |p: &str| {
            p.rsplit('/')
                .next()
                .is_some_and(|n| n.starts_with("index."))
        };
        let first = pages.min_by_key(|f| (!index(&f.path), f.path.matches('/').count()));
        let first = first.map(|f| PathBuf::from(f.path.as_ref()));
        let Some(file) = made.file.clone().or(first) else {
            return;
        };
        self.open_made(card, file, before.is_some(), cx);
    }

    /// The same where a command wrote the page, which tells of no file.
    pub(super) fn look_written(&mut self, card: CardId, cx: &mut Context<Self>) {
        let Some(live) = self.working.live.get(&card) else {
            return;
        };
        let (Some(root), made) = (live.folder.clone(), &live.made) else {
            return;
        };
        if made.away || made.opening.is_some() || live.served.is_some() {
            return;
        }
        let file = made.file.clone().unwrap_or_else(|| "index.html".into());
        let (path, shown) = (root.join(&file), made.shown);
        cx.spawn(async move |this, cx| {
            let look = async move { path.metadata().and_then(|m| m.modified()).ok() };
            let written = cx.background_executor().spawn(look).await;
            let Some(written) = written.filter(|at| *at > shown) else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                let before = s.made_before(card).is_some();
                let Some(live) = s.working.live.get_mut(&card) else {
                    return;
                };
                live.made.shown = written;
                match live.made.page {
                    Some(_) => s.look_made(card, false, cx),
                    None => s.open_made(card, file, before, cx),
                }
            });
        })
        .detach();
    }

    /// Whether this is the page a piece of work just made.
    pub(super) fn makes(&self, page: &crate::model::Card) -> bool {
        let by = page.origin.parent();
        let live = by.and_then(|card| self.working.live.get(&card));
        live.is_some_and(|l| l.made.opening.is_some() || l.made.page == Some(page.id))
    }

    fn open_made(&mut self, card: CardId, file: PathBuf, before: bool, cx: &mut Context<Self>) {
        let (Some(outside), Some(live)) = (
            self.connected.outside.clone(),
            self.working.live.get_mut(&card),
        ) else {
            return;
        };
        let key = live.key;
        live.made.file = Some(file.clone());
        live.made.shown = SystemTime::now();
        live.made.opening = Some(cx.spawn(async move |this, cx| {
            let opened = outside.open_made(key, file).await;
            let _ = this.update(cx, |s, cx| {
                let page = opened.ok().flatten();
                if let Some(live) = s.working.live.get_mut(&card) {
                    live.made.opening = None;
                    live.made.page = page;
                }
                if let Some(page) = page {
                    s.made_opened(card, page, before, cx);
                }
            });
        }));
    }

    /// Its page is there. It lies at the right of the words, as large as they
    /// and what it did are together.
    pub(super) fn made_opened(
        &mut self,
        card: CardId,
        page: CardId,
        before: bool,
        cx: &mut Context<Self>,
    ) {
        self.touch(page);
        self.session_layer
            .update(cx, |l, cx| l.change(card, |w| w.page = Some(page), cx));
        self.tell_beside(cx);
        cx.notify();
        // One that lay here before lies where the person put it.
        if before {
            return;
        }
        // The canvas hears of a new card a moment later.
        cx.spawn(async move |this, cx| {
            for _ in 0..40 {
                match this.update(cx, |s, cx| s.place_made(card, page, cx)) {
                    Ok(false) => {}
                    _ => return,
                }
                cx.background_executor()
                    .timer(zephium_ui::tokens::motion::warm())
                    .await;
            }
        })
        .detach();
    }

    /// It was moved, or made larger or smaller. That alone is no place
    /// somebody chose: it still stands in its row, and that makes room.
    pub(in crate::shell) fn session_moved(
        &mut self,
        card: CardId,
        was: Rect,
        at: Rect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(known) = self.run_cards().get(&card) else {
            return;
        };
        let bounds = Bounds::from_rect(at);
        if was.origin == at.origin && self.put_by_hand(known).is_none() {
            self.grow_card(card, bounds, window, cx);
            return;
        }
        let mut moves = vec![(card, bounds)];
        // The page at its side came along.
        let work = self.session_layer.read(cx).work(card);
        let page = work.filter(|w| w.beside).and_then(|w| w.page);
        if let Some(page) = page.and_then(|p| self.card(p)) {
            let by = Point::new(at.end().x - was.end().x, at.origin.y - was.origin.y);
            let to = page.bounds.rect().translated(by);
            moves.push((page.id, Bounds::from_rect(to)));
        }
        self.enqueue(crate::model::Ask::Place(moves));
    }

    fn place_made(&mut self, card: CardId, page: CardId, cx: &mut Context<Self>) -> bool {
        let at = self.session_layer.read(cx).bounds(card);
        let (Some(_), Some(_)) = (at, self.card(page)) else {
            return false;
        };
        if self
            .working
            .live
            .get(&card)
            .is_some_and(|l| l.served == Some(page))
        {
            self.visit_served(page);
        }
        self.settle_rows(cx);
        let with = self.card(page).map(|c| c.bounds.rect());
        self.show_with(card, with, cx);
        true
    }

    /// Whether its page lies right beside it, or on a part of it, and what
    /// leads to it.
    pub(in crate::shell) fn tell_beside(&mut self, cx: &mut Context<Self>) {
        let layer = self.session_layer.read(cx);
        let beside: Vec<_> = layer
            .works
            .iter()
            .filter_map(|w| {
                let at = layer.whole_room(w.card)?;
                let page = w.page.and_then(|p| self.card(p)).map(|c| c.bounds.rect());
                let near = Rect::new(at.end().x, at.origin.y, GAP * 2., at.size.y);
                let over = page.filter(|p| p.overlaps(at) && p.origin.x > at.origin.x);
                let narrow = over.map(|p| (p.origin.x - GAP - at.origin.x).max(LEAST.0));
                let there = narrow.is_some() || page.is_some_and(|p| p.overlaps(near));
                ((there, narrow) != (w.beside, w.narrow)).then_some((w.card, there, narrow))
            })
            .collect();
        self.session_layer.update(cx, |l, cx| {
            for (card, there, narrow) in beside {
                l.change(card, |w| (w.beside, w.narrow) = (there, narrow), cx);
            }
            l.tell_ends(cx);
        });
        let lines = self.connections();
        self.canvas.update(cx, |c, cx| c.lines(lines, cx));
    }
}
