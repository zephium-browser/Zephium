//! What an empty place could hold: pages the person came back to of their own
//! accord, places they live in, and what they work on today. Nothing here is
//! kept before they say so.

use std::sync::Arc;

use gpui::{div, AnyElement, Context, IntoElement, ParentElement as _, Styled as _};
use zephium_core::bookmarks::ImportNode;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::contract::Ask;
use zephium_host::history::{CameBack, HistoryAsk};
use zephium_ui::parts::folder::{self, Folder};
use zephium_ui::parts::offer::{Offer, OfferTile};
use zephium_ui::parts::place::Empty;
use zephium_ui::parts::{AppIcon, Button};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, ActiveLook as _};

use super::act;
use super::start::KNOWN;
use crate::model::{self as m, CardId, Destination, Intent};
use crate::shell::Shell;

/// How far back "this week" goes.
const WEEK: i32 = 7;
/// A place is pinned for someone who is there more often than this.
const LIVED_IN: u32 = 3;
/// So many tiles make one line.
const LINE: usize = 4;

fn folder_wide(room: gpui::Pixels) -> gpui::Pixels {
    folder::two(room.min(size::card())).1 * 1.3
}

impl Shell {
    /// What they opened on several days of the last week and have not kept.
    pub(in crate::shell) fn came_back(&mut self, cx: &mut Context<Self>) -> Arc<[CameBack]> {
        if self.store.link.private {
            return Arc::default();
        }
        let since = self
            .today()
            .add_days(-WEEK)
            .and_then(|day| super::words::span(day, day))
            .map_or(0, |(start, _)| start);
        if self.everyday.asked_back != Some(since) {
            self.everyday.asked_back = Some(since);
            self.browse_then(
                Ask::History(HistoryAsk::CameBack(since)),
                |_, _, cx| cx.notify(),
                cx,
            );
        }
        let known = self.everyday.view.as_ref();
        let known = known.map(|view| &view.history.value.came_back);
        known.map(|(_, pages)| pages.clone()).unwrap_or_default()
    }

    /// The same without what is pinned, since they have that at hand.
    fn unkept(&mut self, cx: &mut Context<Self>) -> Vec<CameBack> {
        let pages = self.came_back(cx);
        let apps = self.store.state.places.apps.iter();
        let pinned: Vec<_> = apps
            .filter_map(|app| crate::media::site(&app.url))
            .collect();
        let front = |url: &str| url::Url::parse(url).is_ok_and(|url| url.path() == "/");
        let pages = pages.iter().filter(|page| {
            let site = crate::media::site(&page.url);
            !front(&page.url) && !site.is_some_and(|site| pinned.contains(&site))
        });
        pages.cloned().collect()
    }

    /// Bookmarks, before there are any: a collection in dashes with the pages
    /// they came back to in it, and one press that keeps it.
    pub(super) fn first_bookmarks(&mut self, width: gpui::Pixels, cx: &mut Context<Self>) -> Empty {
        let mut pages = self.unkept(cx);
        pages.truncate(folder::OUT);
        let bring = self.bring_offer(cx);
        if pages.len() < 2 {
            let how = match self.keys_of("bookmark.add") {
                Some(keys) => format!("Press {keys} on a page you want to come back to."),
                None => "Keep a page you want to come back to.".into(),
            };
            let new = Folder::none_yet("first-collection", folder_wide(width), "New collection")
                .on_press(act(cx, |s, w, cx| s.new_collection(None, w, cx)));
            return Empty::new("No bookmarks yet", how).offers(vec![new.into_any_element(), bring]);
        }
        let many = match pages.len() {
            2 => "these two pages",
            _ => "these three pages",
        };
        let papers = pages
            .iter()
            .filter_map(|page| self.looks_out(&page.url, cx));
        let papers = papers.collect();
        let (kept, again) = (pages.clone(), pages.clone());
        let keep = act(cx, move |s, _, cx| s.keep_week(kept.clone(), cx));
        let folder = Folder::new(
            "this-week",
            folder_wide(width),
            "This week",
            format!("{} pages", pages.len()),
        )
        .pages(papers)
        .on_press(act(cx, move |s, _, cx| s.keep_week(again.clone(), cx)));
        Empty::new(
            format!("You came back to {many}"),
            "Keep them, and they are here tomorrow.",
        )
        .offers(vec![
            folder.into_any_element(),
            div()
                .flex()
                .px(space::s8())
                .pt(space::s4())
                .pb(space::s12())
                .child(Button::new("keep-week", "Keep them").on_press(keep))
                .into_any_element(),
            bring,
        ])
    }

    /// What another browser has, as long as it could still be brought.
    pub(super) fn bring_offer(&self, cx: &Context<Self>) -> AnyElement {
        Offer::new(
            "offer-bring",
            "Bring what you have",
            "From the browser you used before",
            "",
        )
        .lead(
            Glyph::new(Sign::Download)
                .size(size::icon_m())
                .color(cx.look().ink.secondary),
        )
        .on_press(act(cx, |s, _, cx| s.show_bringing(cx)))
        .into_any_element()
    }

    fn keep_week(&mut self, pages: Vec<CameBack>, cx: &mut Context<Self>) {
        let nodes = pages.into_iter().map(|page| ImportNode::Link {
            title: page.title,
            url: page.url,
        });
        let ask = BookmarkAsk::Links {
            folder: "This week".into(),
            nodes: nodes.collect(),
        };
        self.browse(Ask::Bookmarks(ask), cx);
    }

    /// Places that could stand beside the pinned ones, until a line of them
    /// is full: where they are every day, and before anybody knows that, what
    /// most people live in.
    pub(in crate::shell) fn offered_apps(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pinned = self.store.state.places.apps.len();
        if self.store.link.private || pinned >= LINE {
            return Vec::new();
        }
        let lived = self.came_back(cx);
        let lived = lived.iter().filter(|page| page.days >= LIVED_IN);
        let mut sites: Vec<(String, String)> = Vec::new();
        let known = KNOWN.iter().filter(|_| pinned == 0);
        let known = known.map(|(name, url)| ((*name).to_owned(), (*url).to_owned()));
        let own = lived.filter_map(|page| {
            let mut url = url::Url::parse(&page.url).ok()?;
            let name = crate::media::site_name(&page.url)?;
            url.set_path("/");
            url.set_query(None);
            url.set_fragment(None);
            Some((name, url.to_string()))
        });
        for (name, url) in own.chain(known) {
            let site = crate::media::site(&url);
            let apps = &self.store.state.places.apps;
            let there = apps.iter().any(|app| crate::media::site(&app.url) == site)
                || sites.iter().any(|(_, url)| crate::media::site(url) == site);
            if !there && sites.len() + pinned < LINE {
                sites.push((name, url));
            }
        }
        let tiles = sites.into_iter().enumerate().map(|(n, (name, url))| {
            let site = crate::media::site(&url).unwrap_or_default();
            let icon = self.board.borrow().site_icon(&site);
            let icon = icon.map_or(AppIcon::Letter(name.clone().into()), AppIcon::drawn);
            OfferTile::new(("offered-app", n), icon, format!("Pin {name}"))
                .width(gpui::relative(1.))
                .on_press(act(cx, move |s, _, cx| {
                    s.add_app(name.clone(), url.clone(), cx)
                }))
                .into_any_element()
        });
        tiles.collect()
    }

    /// What could stand in Home while there is no workspace: one for what
    /// they are at today, or else a place to begin one.
    pub(in crate::shell) fn offered_places(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let places = &self.store.state.places;
        if self.store.link.private || places.active.iter().any(|row| row.day.is_none()) {
            return Vec::new();
        }
        let look = cx.look();
        let sign = |sign| {
            Glyph::new(sign)
                .size(size::icon_m())
                .color(look.ink.secondary)
        };
        let mut out = Vec::new();
        let largest = self.is_today().then(|| self.largest_subject()).flatten();
        match largest {
            Some((name, cards)) => {
                let about = format!("{} pages today. Give it its own workspace.", cards.len());
                let called = name.to_string();
                out.push(
                    Offer::new("offer-subject", name, about, "")
                        .lead(sign(Sign::Canvas))
                        .on_press(act(cx, move |s, w, cx| {
                            s.subject_to_workspace(called.clone(), cards.clone(), w, cx)
                        }))
                        .into_any_element(),
                );
            }
            None => out.push(
                Offer::new(
                    "offer-workspace",
                    "New workspace",
                    "For a trip, a purchase or a project",
                    "",
                )
                .lead(sign(Sign::Add))
                .on_press(act(cx, |s, w, cx| s.create_workspace(w, cx)))
                .into_any_element(),
            ),
        }
        if places.days.is_empty() {
            out.push(self.bring_offer(cx));
        }
        out
    }

    fn subject_to_workspace(
        &mut self,
        name: String,
        cards: Vec<CardId>,
        _: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let space = self.store.state.places.space;
        let to = Destination::New { space, name };
        self.enqueue(m::Ask::Edit(Intent::Move { cards, to }));
        cx.notify();
    }
}
