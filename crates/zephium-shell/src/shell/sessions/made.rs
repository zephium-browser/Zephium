//! The page a piece of work makes: it stands beside its words as soon as
//! there is something to see, and shows every change by itself.

use std::path::PathBuf;
use std::time::SystemTime;

use super::section::{GAP, LEAST};
use super::*;
use crate::model::{Bounds, Origin};

pub(in crate::shell) struct Made {
    /// The page that was shown last, and the file it is.
    page: Option<CardId>,
    file: Option<PathBuf>,
    /// How that file was when it was last shown.
    shown: SystemTime,
    opening: Option<Task<()>>,
    again: Option<Task<()>>,
    /// The person took it away, so it stays away.
    away: bool,
    /// What it was last asked for, where a new page of that is shown.
    born: Option<protocol::TurnId>,
    /// It only changed a page so far. That is shown once it is done, for
    /// what it still makes comes first.
    pub(super) waits: bool,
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
            born: None,
            waits: false,
        }
    }
}

impl Made {
    /// Another one goes on with it. It shows the page from its own folder once
    /// it has changed something.
    pub(super) fn goes_over(&mut self) {
        (self.page, self.file) = (None, None);
        (self.opening, self.again) = (None, None);
    }
}

fn html(path: &str) -> bool {
    let path = path.to_lowercase();
    path.ends_with(".html") || path.ends_with(".htm")
}

/// Which of these pages is looked at: a new one before one that only changed.
/// Of new ones the beginning of a site, of the others the one that was asked
/// for by its name.
fn first<'a>(pages: &[(&'a str, bool)], asked: &str) -> Option<(&'a str, bool)> {
    let asked = asked.to_lowercase();
    let asked: Vec<_> = asked.split(|c: char| !c.is_alphanumeric()).collect();
    let rank = |(path, new): &(&str, bool)| {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let stem = name.split('.').next().unwrap_or(name).to_lowercase();
        let index = stem == "index";
        let mut parts = stem.split(|c: char| !c.is_alphanumeric());
        let named = parts.all(|part| asked.contains(&part));
        let deep = path.matches(['/', '\\']).count();
        match new {
            true => (false, !index, !named, deep),
            false => (true, !named, !index, deep),
        }
    };
    pages.iter().copied().min_by_key(rank)
}

impl Shell {
    /// The pages this one made before that still lie here, each with its
    /// file.
    fn made_before(&self, card: CardId) -> Vec<(CardId, PathBuf)> {
        let own = self.cards().iter();
        let own = own.filter(|c| c.origin == Origin::Agent(card));
        let file = |id| zephium_host::cards::outside::made_file(self.store.address(id)?);
        own.filter_map(|c| Some((c.id, file(c.id)?))).collect()
    }

    /// Shows the page it makes, or shows it anew. `back` is for one that is
    /// only seen again: nothing opens then that was not there.
    pub(super) fn look_made(&mut self, card: CardId, back: bool, cx: &mut Context<Self>) {
        let layer = self.session_layer.read(cx);
        let Some(work) = layer.work(card) else { return };
        let files = work.files();
        let turn = work.turn().cloned();
        let born = turn.as_ref().map(|turn| work.born(turn));
        let born = born.unwrap_or_default();
        let pages = files.iter().filter(|f| html(&f.path));
        let pages: Vec<_> = pages.map(|f| (&*f.path, born.contains(&f.path))).collect();
        let asked = work.asked().map(|(words, _)| words.to_owned());
        let asked = asked.unwrap_or_default();
        let goes_on = work.works();
        let before = self.made_before(card);
        let Some(live) = self.working.live.get_mut(&card) else {
            return;
        };
        // One that serves its page shows every change by itself.
        if live.served.is_some() {
            return;
        }
        let made = &mut live.made;
        // What lay here before is shown from where its folder is now.
        if back && !before.is_empty() {
            return self.show_again(card, before, cx);
        }
        made.waits = false;
        // One new page for each thing they ask, beside those that lie here.
        let known = |path: &str| before.iter().any(|(_, file)| file.as_path() == path);
        let new: Vec<_> = pages
            .iter()
            .copied()
            .filter(|(p, new)| *new && !known(p))
            .collect();
        let next = first(&new, &asked).filter(|_| {
            made.page.is_some() && !made.away && made.opening.is_none() && made.born != turn
        });
        if let Some(page) = made.page {
            if !before.iter().any(|(id, _)| *id == page) {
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
            if let Some((file, _)) = next {
                made.born = turn;
                self.open_made(card, file.into(), false, cx);
            }
            return;
        }
        if made.away || made.opening.is_some() || back {
            return;
        }
        let seen = first(&pages, &asked);
        let Some(file) = made.file.clone().or(seen.map(|(path, _)| path.into())) else {
            return;
        };
        let new = seen.is_some_and(|(path, new)| new && file.as_path() == path);
        if goes_on && !new && before.is_empty() {
            made.waits = true;
            return;
        }
        if new {
            made.born = turn;
        }
        let there = known(&file.to_string_lossy());
        self.open_made(card, file, there, cx);
    }

    /// Shows all that lay here before, and holds on to the one made last.
    fn show_again(&mut self, card: CardId, all: Vec<(CardId, PathBuf)>, cx: &mut Context<Self>) {
        let Some(outside) = self.connected.outside.clone() else {
            return;
        };
        let Some(live) = self.working.live.get_mut(&card) else {
            return;
        };
        let key = live.key;
        live.made.opening = Some(cx.spawn(async move |this, cx| {
            let mut last = None;
            for (_, file) in all {
                let page = outside.open_made(key, file.clone()).await.ok().flatten();
                last = page.map(|page| (page, file)).or(last);
            }
            let _ = this.update(cx, |s, cx| {
                let Some(live) = s.working.live.get_mut(&card) else {
                    return;
                };
                live.made.opening = None;
                if let Some((page, file)) = last {
                    (live.made.page, live.made.file) = (Some(page), Some(file));
                    live.made.shown = SystemTime::now();
                    s.made_opened(card, page, true, cx);
                }
            });
        }));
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
                let before = s.made_before(card);
                let before = before.iter().any(|(_, known)| *known == file);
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

#[cfg(test)]
mod tests {
    use super::first;

    #[test]
    fn a_new_page_is_looked_at_before_one_that_only_got_a_link() {
        let asked = "Add a second page about coffee, and list the files";
        let seen = |pages: &[(&'static str, bool)]| first(pages, asked).unwrap().0;
        assert_eq!(
            seen(&[("index.html", false), ("coffee.html", true)]),
            "coffee.html"
        );
        assert_eq!(
            seen(&[("about.html", true), ("index.html", true)]),
            "index.html"
        );
        assert_eq!(
            seen(&[("index.html", false), ("coffee.html", false)]),
            "coffee.html"
        );
        assert_eq!(
            seen(&[("a/index.html", false), ("index.html", false)]),
            "index.html"
        );
        assert!(first(&[], asked).is_none());
    }
}
