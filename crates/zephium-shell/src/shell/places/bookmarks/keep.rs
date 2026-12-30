//! Keeping a page: one key, a word about where it went, its own picture, and
//! whether it is still there a year later.

use std::rc::Rc;
use std::time::Duration;

use futures_util::StreamExt as _;
use gpui::Context;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::contract::{Ask, Window as Link};
use zephium_ui::sign::Sign;

use super::super::everyday::Run;
use super::super::Panel;
use super::Stand;
use crate::model::CardId;
use crate::shell::{Place, Shell};

/// A page is asked for again after so long.
const AGAIN: i64 = 14 * 86_400;
/// So many are asked at once, each at another site.
const AT_ONCE: usize = 4;
const MOST: u32 = 2000;

impl Shell {
    /// The page in front, as it can be kept.
    pub(super) fn page_here(&self) -> Option<(String, String)> {
        if self.store.link.private || self.own_page().is_some() || self.places.open.is_some() {
            return None;
        }
        let id = self.front_card()?;
        let url = self.page_url(id)?;
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return None;
        }
        Some((url, self.card(id)?.title.clone()))
    }

    /// Keeps the page in front, or says where it is kept already.
    pub(in crate::shell) fn keep_page(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            return self.notice("A private window keeps no bookmarks.", cx);
        }
        if self.own_page().is_some() {
            return self.notice("An extension’s page can’t be a bookmark.", cx);
        }
        let open = self
            .front_card()
            .and_then(|id| Some((self.page_url(id)?, self.card(id)?.title.clone())));
        let Some((url, title)) = open else {
            // What the person is on in a search is a page too.
            if self.place == Place::Canvas && self.search.update(cx, |l, cx| l.bookmark(cx)) {
                return;
            }
            return self.notice("Open a page first, then bookmark it.", cx);
        };
        let card = self.front_card();
        let kept = self.kept_list();
        let was = kept.and_then(|v| v.current.clone());
        let was = was.is_some_and(|(of, id)| of == url && id.is_some());
        let address = url.clone();
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Add {
                parent: None,
                title,
                url,
            }),
            move |this, done, cx| {
                if let Err(words) = done {
                    return this.notice(words, cx);
                }
                let id = this.kept_list().and_then(|v| v.added);
                if let Some(card) = card {
                    this.pages.borrow().capture(card);
                    this.fetch_picture(card, address.clone(), cx);
                }
                this.browse_then(
                    Ask::Bookmarks(BookmarkAsk::Current(address)),
                    move |this, _, cx| this.say_kept(id, was, cx),
                    cx,
                );
            },
            cx,
        );
    }

    /// Says where it is, and offers to put it elsewhere or take it away.
    fn say_kept(&mut self, id: Option<i64>, was: bool, cx: &mut Context<Self>) {
        let within = self.kept_list().map(|v| v.current_in.clone());
        let within = within.filter(|name| !name.is_empty());
        let words = match (within, was) {
            (Some(name), _) => format!("Kept in {name}"),
            (None, true) => "Already in your bookmarks".into(),
            (None, false) => "Kept in your bookmarks".into(),
        };
        self.everyday.kept.just = id;
        // In sight there, it needs no words.
        if self.card_shows(Panel::Bookmarks) && self.everyday.kept.stand == Stand::Front {
            return cx.notify();
        }
        let show: Run = Rc::new(move |this: &mut Shell, w, cx| {
            this.unsay(cx);
            this.stand_at(Stand::Front, w, cx);
            this.bring(Panel::Bookmarks, cx);
        });
        self.say(Sign::Bookmark, words, Some(("Show", show)), cx);
    }

    /// The picture the page names as its own. Its address is read off the
    /// open page, and it is asked for without anything of the person.
    fn fetch_picture(&mut self, card: CardId, url: String, cx: &mut Context<Self>) {
        if self.store.state.canvas.bindings.anonymous.contains(&card) {
            return;
        }
        let (item, reader) = {
            let pages = self.pages.borrow();
            (pages.item(card), pages.search_pictures())
        };
        let (Some(item), Some(host), Some(reader)) = (item, self.search_source(), reader) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let picture = match host.own_picture(item, url.clone()).await {
                Some(named) => Link::own_picture(reader, named).await,
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                let address = url.clone();
                this.browse_then(
                    Ask::Bookmarks(BookmarkAsk::Pictured { url, picture }),
                    move |this, _, cx| this.forget_picture_of(&address, cx),
                    cx,
                );
            });
        })
        .detach();
    }

    /// Asks each kept page whether it is still there, a few at a time.
    pub(super) fn check_pages(&mut self, cx: &mut Context<Self>) {
        let kept = &self.everyday.kept;
        if kept.checking.is_some() || self.store.link.private {
            return;
        }
        let Some(check) = self.pages.borrow().page_check() else {
            return self.notice("Couldn’t check your pages. Try again.", cx);
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let pages = self.store.link.unchecked_pages(now - AGAIN, MOST);
        self.everyday.kept.checking = Some(cx.spawn(async move |this, cx| {
            let pages = pages.await;
            let all = pages.len() as u32;
            let mut asked = 0;
            let mut answers = futures_util::stream::iter(pages)
                .map(|(id, url)| {
                    let check = check.clone();
                    async move { (id, check.is_there(url).await) }
                })
                .buffer_unordered(AT_ONCE);
            let mut some = Vec::new();
            loop {
                let next = answers.next().await;
                let last = next.is_none();
                if let Some((id, there)) = next {
                    asked += 1;
                    some.extend(there.map(|there| (id, there)));
                }
                if some.len() < 16 && !last {
                    continue;
                }
                let pages = std::mem::take(&mut some);
                let so_far = (!last).then_some((asked, all));
                let told = this.update(cx, |this, cx| {
                    this.keep(BookmarkAsk::Checked { pages, so_far }, cx);
                });
                if told.is_err() || last {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(1) / 20)
                    .await;
            }
            let _ = this.update(cx, |this, cx| {
                this.everyday.kept.checking = None;
                let gone = this.kept_list().map_or(0, |v| v.offline.len());
                let words = match (all, gone) {
                    (0, 0) => "All your pages were checked lately".to_owned(),
                    (_, 0) => "All your pages are still online".into(),
                    (_, 1) => "1 page is no longer online".into(),
                    (_, n) => format!("{n} pages are no longer online"),
                };
                let show: Option<(&'static str, Run)> = (gone > 0).then(|| {
                    let show: Run = Rc::new(|this: &mut Shell, w, cx| {
                        this.unsay(cx);
                        this.stand_at(Stand::Offline, w, cx);
                        this.bring(Panel::Bookmarks, cx);
                    });
                    ("Show", show)
                });
                this.say(Sign::Bookmark, words, show, cx);
            });
        }));
        self.notice("Checking your pages. This can take a while.", cx);
    }
}
