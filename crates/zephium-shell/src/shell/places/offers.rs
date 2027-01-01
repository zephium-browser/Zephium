//! What an empty place could hold: pages the person came back to of their own
//! accord, places they live in, and what they work on today. Nothing here is
//! kept before they say so.

use std::sync::Arc;

use gpui::{
    div, AnyElement, Context, IntoElement, ParentElement as _, Pixels, RenderImage, Styled as _,
};
use zephium_core::bookmarks::ImportNode;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::contract::Ask;
use zephium_host::history::{CameBack, HistoryAsk};
use zephium_ui::parts::folder::{self, Folder};
use zephium_ui::parts::offer::{Offer, OfferTile};
use zephium_ui::parts::place::Empty;
use zephium_ui::parts::{AppIcon, Button, ListRow, Typed as _};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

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

/// Another browser here, with its icon where the system has one.
type Known = (&'static str, Option<Arc<RenderImage>>);

/// "From Chrome and Safari".
fn from(browsers: &[Known]) -> String {
    let names: Vec<&str> = browsers.iter().map(|(name, _)| *name).collect();
    match names.split_last() {
        Some((last, [])) => format!("From {last}"),
        Some((last, rest)) => format!("From {} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

impl Shell {
    /// What they opened on several days of the last week and have not kept.
    pub(in crate::shell) fn came_back(&mut self, cx: &mut Context<Self>) -> Arc<[CameBack]> {
        if self.store.link.private {
            return Arc::default();
        }
        #[cfg(test)]
        if !self.everyday.pretends_back.is_empty() {
            return self.everyday.pretends_back.clone().into();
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

    /// Bookmarks, before there are any: what they came back to lately, or
    /// else what they have in the browser they used before.
    pub(super) fn first_bookmarks(&mut self, width: Pixels, cx: &mut Context<Self>) -> Empty {
        let wide = width.min(size::ask());
        let mut pages = self.unkept(cx);
        pages.truncate(folder::OUT);
        if pages.len() >= 2 {
            return self.week_offer(pages, wide, cx);
        }
        let how = match self.keys_of("bookmark.add") {
            Some(keys) => format!("{keys} keeps the page you are on."),
            None => String::new(),
        };
        let browsers = self.browsers(cx);
        if browsers.is_empty() {
            return Empty::new("Pages you keep are here", how);
        }
        let marks = browsers.iter().filter_map(|(_, mark)| mark.clone());
        let folder = Folder::new(
            "first-import",
            wide,
            "Import your bookmarks",
            from(&browsers),
        )
        .pages(marks.collect())
        .on_press(act(cx, |s, _, cx| s.show_bringing(cx)));
        Empty::new("Pages you keep are here", how).offers(vec![folder.into_any_element()])
    }

    /// A collection of what they came back to, which is there once they say so.
    fn week_offer(&mut self, pages: Vec<CameBack>, wide: Pixels, cx: &mut Context<Self>) -> Empty {
        let look = cx.look();
        let papers = pages
            .iter()
            .filter_map(|page| self.looks_out(&page.url, cx));
        let papers = papers.collect();
        let rows = pages.iter().enumerate().map(|(n, page)| {
            let site = crate::media::site(&page.url).unwrap_or_default();
            let lead = self.site_lead(&page.url, &page.title);
            let (url, title) = (page.url.clone(), page.title.clone());
            // The name has the room before the site.
            let site = div()
                .max_w(size::card() * 0.4)
                .one_line()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child(site);
            ListRow::new(("came-back", n), page.title.clone())
                .lead(lead.draw(look.ink.secondary, &look))
                .end(site)
                .on_press(act(cx, move |s, w, cx| {
                    s.open_from_place(url.clone(), title.clone(), w, cx)
                }))
                .into_any_element()
        });
        let rows: Vec<_> = rows.collect();
        let (kept, again) = (pages.clone(), pages);
        let count = format!("{} pages", kept.len());
        let folder = Folder::new("this-week", wide, "This week", count)
            .pages(papers)
            .on_press(act(cx, move |s, _, cx| s.keep_week(again.clone(), cx)));
        let keep = act(cx, move |s, _, cx| s.keep_week(kept.clone(), cx));
        Empty::new("You came back to these this week", "").offers(vec![
            folder.into_any_element(),
            div()
                .flex()
                .flex_col()
                .pt(space::s8())
                .children(rows)
                .into_any_element(),
            div()
                .flex()
                .px(space::s8())
                .pt(space::s8())
                .child(Button::new("keep-week", "Keep them").on_press(keep))
                .into_any_element(),
        ])
    }

    /// The other browsers on this computer with their icons. It is asked once,
    /// and only for whom there is still something to import.
    fn browsers(&mut self, cx: &mut Context<Self>) -> Vec<Known> {
        if self.store.link.private {
            return Vec::new();
        }
        // A development copy that is lived in looks only when it's asked to.
        if self.store.link.persistent() && zephium_host::launch::development() {
            return Vec::new();
        }
        // Scenes and checks never look into this computer.
        if !std::mem::replace(&mut self.everyday.asked_browsers, true) && !cfg!(test) {
            self.browse_then(
                Ask::Bookmarks(BookmarkAsk::Discover),
                |s, _, cx| s.read_app_icons(cx),
                cx,
            );
        }
        let known = self.everyday.browsers.iter();
        let mut known: Vec<Known> = known
            .map(|(browser, mark)| (browser.name(), mark.clone()))
            .collect();
        known.sort_by_key(|(name, _)| *name);
        known.truncate(folder::OUT);
        known
    }

    fn import_offer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let browsers = self.browsers(cx);
        let marks = browsers.iter().filter_map(|(_, mark)| mark.clone());
        let about = match browsers.is_empty() {
            true if self.keeps_no_passwords() => "Bookmarks and history".into(),
            true => "Bookmarks, history and passwords".into(),
            false => from(&browsers),
        };
        Offer::new("offer-import", "Import from another browser", about, "")
            .marks(marks.collect())
            .raised()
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
    /// they are at today, or on the first day what they had before.
    pub(in crate::shell) fn offered_places(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let places = &self.store.state.places;
        if self.store.link.private || places.active.iter().any(|row| row.day.is_none()) {
            return Vec::new();
        }
        let first = places.days.is_empty();
        let largest = self.is_today().then(|| self.largest_subject()).flatten();
        if let Some((name, cards)) = largest {
            let about = format!("{} pages today", cards.len());
            let called = name.to_string();
            let offer = Offer::new("offer-subject", name, about, "Make it a workspace")
                .raised()
                .on_press(act(cx, move |s, w, cx| {
                    s.subject_to_workspace(called.clone(), cards.clone(), w, cx)
                }));
            return vec![offer.into_any_element()];
        }
        match first {
            true => vec![self.import_offer(cx)],
            false => Vec::new(),
        }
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

#[cfg(all(test, feature = "life-check"))]
impl Shell {
    /// Two other browsers with icons drawn here: a picture never looks into
    /// this computer.
    pub(in crate::shell) fn picture_browsers(&mut self, cx: &mut Context<Self>) {
        use zephium_host::bookmarks::Browser;
        let icon = |inner: [u8; 3], outer: [u8; 3]| {
            let side = 96u32;
            let pixels = image::RgbaImage::from_fn(side, side, |x, y| {
                let at = |n: u32| n as f32 + 0.5 - side as f32 / 2.;
                let away = at(x).hypot(at(y));
                let [r, g, b] = if away < 17. {
                    inner
                } else if away < 22. {
                    [250; 3]
                } else {
                    outer
                };
                image::Rgba([b, g, r, ((46. - away).clamp(0., 1.) * 255.) as u8])
            });
            Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
        };
        self.everyday.browsers = [
            (Browser::Chrome, icon([66, 133, 244], [52, 168, 83])),
            (Browser::Safari, icon([230, 72, 60], [40, 150, 240])),
        ]
        .into();
        cx.notify();
    }
}
