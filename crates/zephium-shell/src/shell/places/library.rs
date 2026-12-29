//! What history, downloads and bookmarks have in common: they are found by
//! the words a person remembers, by a day and by a site, and what is found in
//! one can be looked for in the others.

use std::future::Future;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement,
    RenderImage, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_core::tasks::Date;
use zephium_host::contract::Ask;
use zephium_host::downloads::files::Face;
use zephium_ui::parts::place;
use zephium_ui::parts::{
    Button, ButtonKind, ButtonSize, Chip, Fold, Lead, Month, MonthDay, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::planner::{planner_month, week_letters};
use super::words::{past, say_month, say_past, span};
use super::{act, hands::At, week_start, Panel};
use crate::media::Cache;
use crate::model::{CardId, Intent, Open, Origin};
use crate::shell::Shell;

/// Pictures of pages and files, as long as one of the three is open.
const ROOM: usize = 48 << 20;
/// A small picture of a page, on its folder.
const SMALL: u32 = 200;
/// So little further down a page still shows its top.
const TOP: i32 = 64;

/// What stands for a page or a file.
#[derive(Clone)]
pub(in crate::shell) enum Seen {
    Coming,
    None,
    /// The file is no longer where it was saved.
    Gone,
    Picture(Arc<RenderImage>),
    Icon(Arc<RenderImage>),
}

impl Seen {
    fn image(&self) -> Option<&Arc<RenderImage>> {
        match self {
            Self::Picture(image) | Self::Icon(image) => Some(image),
            _ => None,
        }
    }
    pub fn picture(&self) -> Option<Arc<RenderImage>> {
        self.image().cloned()
    }
}

type Key = (SharedString, bool);

#[derive(Default)]
pub(super) struct Library {
    pub site: Option<SharedString>,
    /// Picked in the month.
    pub days: Option<(Date, Date)>,
    pub month: Option<Date>,
    /// The words in which a day was found and is not to be.
    pub literal: Option<String>,
    /// The last read failed. It is asked again only by the person.
    pub failed: bool,
    pub all_closed: bool,
    /// The page that was opened from here last.
    opened: Option<CardId>,
    /// How many stand beside each other, when it is not a list.
    pub across: usize,
    seen: Cache<Key, Seen, ROOM>,
}

/// What is looked for, as it was understood.
#[derive(Clone, Default)]
pub(super) struct Looked {
    pub words: String,
    pub days: Option<(Date, Date)>,
    pub site: Option<SharedString>,
}

impl Looked {
    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && self.days.is_none() && self.site.is_none()
    }
    pub fn span(&self) -> Option<(i64, i64)> {
        self.days.and_then(|(first, last)| span(first, last))
    }
    pub fn of_site(&self, site: &str) -> bool {
        self.site
            .as_ref()
            .is_none_or(|of| zephium_core::time::site_covers(of, site))
    }
    /// Every one of the words is in one of these.
    pub fn in_words(&self, of: &[&str]) -> bool {
        let of: Vec<_> = of.iter().map(|text| text.to_lowercase()).collect();
        let words = self.words.to_lowercase();
        words
            .split_whitespace()
            .all(|word| of.iter().any(|text| text.contains(word)))
    }
}

pub(super) fn placeholder(panel: Panel) -> &'static str {
    match panel {
        Panel::Downloads => "Find a download",
        Panel::Bookmarks => "Find a bookmark",
        _ => "Find a page you were on",
    }
}

fn name(panel: Panel) -> &'static str {
    match panel {
        Panel::Downloads => "Downloads",
        Panel::Bookmarks => "Bookmarks",
        _ => "History",
    }
}

fn release(cx: &mut App) -> impl FnMut(Seen) + '_ {
    |old| {
        if let Some(image) = old.image() {
            cx.drop_image(image.clone(), None);
        }
    }
}

#[cfg(test)]
impl Shell {
    /// A file as the system would show it.
    pub(in crate::shell) fn pretend_face(&mut self, id: &str, image: RenderImage, icon: bool) {
        let image = Arc::new(image);
        let seen = if icon {
            Seen::Icon(image)
        } else {
            Seen::Picture(image)
        };
        let key = (SharedString::from(id.to_owned()), false);
        let library = &mut self.everyday.library;
        library.seen.insert(key, seen, 0, drop);
    }

    pub(in crate::shell) fn pretend_filter(&mut self, site: &str, month: bool) {
        let today = self.today();
        let library = &mut self.everyday.library;
        library.site = Some(SharedString::from(site.to_owned())).filter(|site| !site.is_empty());
        library.month = month.then_some(today);
    }

    pub(in crate::shell) fn skip_start(&mut self) {
        self.everyday.start = None;
    }

    pub(in crate::shell) fn run_to_end(&mut self, cx: &mut Context<Self>) -> usize {
        let rows = self.everyday.lines.borrow().len();
        let last = rows.saturating_sub(1);
        self.places
            .hands
            .middle
            .list
            .scroll_to_item(last, gpui::ScrollStrategy::Top);
        cx.notify();
        rows
    }

    /// How long all that was read takes to be put in lines again.
    pub(in crate::shell) fn time_lines(&mut self) -> (usize, std::time::Duration) {
        let began = std::time::Instant::now();
        let rows = self.everyday.lines.get_mut().again();
        (rows, began.elapsed())
    }
}

impl Shell {
    /// What the line and the choices under it say together.
    pub(super) fn looked_for(&self, line: &str) -> Looked {
        let library = &self.everyday.library;
        let mut looked = Looked {
            words: line.to_owned(),
            days: library.days,
            site: library.site.clone(),
        };
        if self.places.open != Some(Panel::Bookmarks)
            && looked.days.is_none()
            && library.literal.as_deref() != Some(line)
            && let Some((rest, first, last)) = past(line, self.today(), week_start())
        {
            looked.words = rest;
            looked.days = Some((first, last));
        }
        looked
    }

    pub(super) fn leave_library(&mut self, cx: &mut Context<Self>) {
        let mut old = std::mem::take(&mut self.everyday.library);
        old.seen.drain().for_each(release(cx));
    }

    /// Out of a choice that narrows the list, before out of the place.
    pub(super) fn library_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let empty = self
            .places
            .hands
            .middle
            .line
            .as_ref()
            .is_none_or(|(line, _)| line.read(cx).value().is_empty());
        let library = &mut self.everyday.library;
        library.month.take().is_some()
            || empty && (library.days.take().is_some() | library.site.take().is_some())
    }

    pub(super) fn only_site(&mut self, site: Option<SharedString>, cx: &mut Context<Self>) {
        self.everyday.library.site = site;
        self.everyday.at = None;
        cx.notify();
    }

    /// Looks for the same in another of the three.
    fn look_in(&mut self, panel: Panel, w: &mut Window, cx: &mut Context<Self>) {
        let words = self.places.hands.middle.line.as_ref();
        let words = words.map(|(line, _)| line.read(cx).value().to_string());
        let library = &mut self.everyday.library;
        let (site, days) = (library.site.take(), library.days.take());
        self.show_panel(Some(panel), cx);
        self.everyday.library.site = site;
        self.everyday.library.days = days;
        self.line(At::Middle, placeholder(panel), Self::open_at_cursor, w, cx);
        self.write_in_place(&words.unwrap_or_default(), w, cx);
        self.stay_in_place(cx);
    }

    /// The end of what was found: the same words, elsewhere.
    pub(super) fn elsewhere(&self, cx: &Context<Self>) -> AnyElement {
        let others = [Panel::History, Panel::Bookmarks, Panel::Downloads];
        let others = others.into_iter().filter(|p| Some(*p) != self.places.open);
        div()
            .flex()
            .items_center()
            .h(place::row())
            .pl(space::s8())
            .gap(space::s2())
            .step(text::small())
            .text_color(cx.look().ink.tertiary)
            .child(div().pr(space::s2()).child("Look in"))
            .children(others.map(|panel| {
                Button::new(("look-in", panel as usize), name(panel))
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| s.look_in(panel, w, cx)))
            }))
            .into_any_element()
    }

    /// Said where the rest would be, until it is asked for again.
    pub(super) fn not_read(
        &self,
        words: &'static str,
        again: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(place::row())
            .pl(space::s8())
            .step(text::body())
            .text_color(cx.look().ink.secondary)
            .child(div().min_w_0().one_line().child(words))
            .child(
                Button::new("read-again", "Try again")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, _, cx| {
                        s.everyday.library.failed = false;
                        again(s, cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// What the three have above their lists.
    pub(super) fn library_head(
        &self,
        title: Option<AnyElement>,
        tools: Vec<AnyElement>,
        line: AnyElement,
        chips: Vec<AnyElement>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let panel = self.places.open.unwrap_or(Panel::History);
        let dated = panel != Panel::Bookmarks;
        let title = title.unwrap_or_else(|| self.library_title(panel, cx));
        let bar = place::toolbar()
            .gap(space::s4())
            .pl(space::s8())
            .child(title)
            .child(div().flex_1())
            .children(tools);
        div()
            .flex()
            .flex_col()
            .child(bar)
            .when(dated, |el| el.child(self.pick_past(cx)))
            .child(div().py(space::s4()).child(line))
            // Pictures need more air under the field than lines do.
            .when(!dated && chips.is_empty(), |el| el.pb(space::s8()))
            .when(!chips.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(space::s6())
                        .py(space::s4())
                        .children(chips),
                )
            })
            .into_any_element()
    }

    /// Its name, which unfolds the days where things have one.
    fn library_title(&self, panel: Panel, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let open = self.everyday.library.month.is_some();
        let title = div()
            .id("place-name")
            .flex()
            .min_w_0()
            .items_center()
            .gap(space::s6())
            .step(text::heading())
            .text_color(look.ink.primary)
            .child(div().one_line().child(self.tr(name(panel))));
        if panel == Panel::Bookmarks {
            let title = title.role(gpui::Role::Heading);
            return title.aria_label(name(panel)).into_any_element();
        }
        title
            .role(gpui::Role::Button)
            .aria_label(format!("{}. Pick a day", name(panel)))
            .aria_expanded(open)
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .cursor_pointer()
            .child(
                Glyph::new(if open { Sign::Up } else { Sign::Down })
                    .size(size::icon_s())
                    .color(look.ink.tertiary),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                let today = s.today();
                let library = &mut s.everyday.library;
                library.month = match library.month {
                    Some(_) => None,
                    None => Some(library.days.map_or(today, |(first, _)| first)),
                };
                cx.notify();
            }))
            .into_any_element()
    }

    fn pick_past(&self, cx: &Context<Self>) -> AnyElement {
        let library = &self.everyday.library;
        let today = self.today();
        let shown = library.month.unwrap_or(today);
        let first = shown.add_days(1 - i32::from(shown.day())).unwrap_or(shown);
        let chosen = library.days;
        let day = |day: Date| MonthDay {
            key: day.epoch_days(),
            number: day.day(),
            inside: day.month() == shown.month() && day <= today,
            past: false,
            today: day == today,
            chosen: chosen.is_some_and(|(first, last)| (first..=last).contains(&day)),
            taken: false,
        };
        let (turn, pick) = (cx.weak_entity(), cx.weak_entity());
        let month = Month::new(
            "past-days",
            say_month(first),
            week_letters(),
            planner_month(shown).into_iter().map(day).collect(),
            move |by, _, cx| {
                let _ = turn.update(cx, |s, cx| {
                    let to = first.add_months(by, 1).filter(|to| *to <= today);
                    s.everyday.library.month = to.or(Some(first));
                    cx.notify();
                });
            },
            move |key, _, cx| {
                let _ = pick.update(cx, |s, cx| {
                    let day = today.add_days(key - today.epoch_days());
                    let Some(day) = day.filter(|day| *day <= today) else {
                        return;
                    };
                    let library = &mut s.everyday.library;
                    let again = library.days == Some((day, day));
                    library.days = (!again).then_some((day, day));
                    library.month = None;
                    s.everyday.at = None;
                    cx.notify();
                });
            },
        );
        let month = div().flex().child(month).into_any_element();
        let open = library.month.is_some();
        Fold::new("past-month", open, Month::height(), vec![month]).into_any_element()
    }

    /// The day and the site that are looked for, each with a way out of it.
    pub(super) fn library_chips(
        &self,
        line: &str,
        looked: &Looked,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let mut chips = Vec::new();
        if let Some((first, last)) = looked.days {
            let line = line.to_owned();
            chips.push(
                Chip::new("past-day", say_past(first, last, self.today()))
                    .sign(Sign::Calendar)
                    .on(true)
                    .removable()
                    .on_press(act(cx, move |s, _, cx| {
                        let library = &mut s.everyday.library;
                        // A day that was written becomes a word again.
                        if library.days.take().is_none() {
                            library.literal = Some(line.clone());
                        }
                        s.everyday.at = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if let Some(site) = &looked.site {
            chips.push(
                self.site_chip("only-site", site, site.clone(), cx)
                    .on(true)
                    .removable()
                    .on_press(act(cx, |s, _, cx| s.only_site(None, cx)))
                    .into_any_element(),
            );
        }
        chips
    }

    fn site_chip(
        &self,
        id: &'static str,
        site: &SharedString,
        name: impl Into<SharedString>,
        cx: &Context<Self>,
    ) -> Chip {
        let look = cx.look();
        let lead = self.site_lead(&format!("https://{site}/"), site);
        let chip = Chip::new(id, name);
        match lead {
            Lead::Picture(_) => chip.picture(lead.draw(look.ink.secondary, &look)),
            _ => chip,
        }
    }

    /// A site whose name was begun, to have only what is of it.
    pub(super) fn site_offer<'a>(
        &self,
        looked: &Looked,
        found: impl Iterator<Item = &'a str>,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let word = looked.words.to_lowercase();
        if looked.site.is_some() || word.len() < 2 || word.contains(' ') {
            return None;
        }
        let begins = |site: &String| {
            site.split('.')
                .any(|part| part.len() > 2 && part.starts_with(&word))
                || site.starts_with(&word)
        };
        let site = found.filter_map(crate::media::site).find(begins)?;
        let site = SharedString::from(site);
        let name = format!("Only {site}");
        let chip = self.site_chip("offer-site", &site, name, cx).flat();
        Some(
            chip.on_press(act(cx, move |s, w, cx| {
                s.clear_line(At::Middle, w, cx);
                s.only_site(Some(site.clone()), cx);
            }))
            .into_any_element(),
        )
    }

    /// What is known of the picture. It is read when it is first drawn.
    fn seen_as<F>(
        &mut self,
        key: Key,
        read: impl FnOnce(&Self) -> F,
        cx: &mut Context<Self>,
    ) -> Seen
    where
        F: Future<Output = Seen> + Send + 'static,
    {
        if let Some(seen) = self.everyday.library.seen.get(&key) {
            return seen.clone();
        }
        let panel = self.places.open;
        let read = read(self);
        let seen = &mut self.everyday.library.seen;
        seen.insert(key.clone(), Seen::Coming, 0, release(cx));
        cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.places.open != panel {
                    return;
                }
                let bytes = found.image().map_or(0, |image| {
                    let size = image.size(0);
                    size.width.0 as usize * size.height.0 as usize * 4
                });
                let seen = &mut this.everyday.library.seen;
                seen.insert(key, found, bytes, release(cx));
                cx.notify();
            });
        })
        .detach();
        Seen::Coming
    }

    /// The picture of a page they have, as it was last seen, `small` where
    /// several lie together.
    pub(in crate::shell) fn kept_picture(
        &mut self,
        url: &str,
        small: bool,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let address = url.to_owned();
        let read = move |s: &Self| {
            let read = s.store.link.page_picture(address);
            async move {
                let Some(mut image) = read.await else {
                    return Seen::None;
                };
                // The top of it, in the shape of a tile.
                let (wide, high) = image.dimensions();
                let high = high.min(wide * 5 / 8).max(1);
                image = image::imageops::crop_imm(&image, 0, 0, wide, high).to_image();
                if small {
                    let high = high * SMALL / wide.max(1);
                    image = image::imageops::thumbnail(&image, SMALL, high.max(1));
                }
                Seen::Picture(Arc::new(crate::media::render(image)))
            }
        };
        self.seen_as((SharedString::from(url.to_owned()), small), read, cx)
            .picture()
    }

    pub(in crate::shell) fn file_face(
        &mut self,
        id: &SharedString,
        cx: &mut Context<Self>,
    ) -> Seen {
        let file = id.to_string();
        let read = move |s: &Self| {
            let read = s.store.link.face_of(file);
            async move {
                let drawn = |image: Arc<image::RgbaImage>| {
                    let image = Arc::try_unwrap(image).unwrap_or_else(|image| (*image).clone());
                    Arc::new(crate::media::render(image))
                };
                match read.await {
                    Face::Picture(image) => Seen::Picture(drawn(image)),
                    Face::Icon(image) => Seen::Icon(drawn(image)),
                    Face::Unknown => Seen::None,
                    Face::Gone => Seen::Gone,
                }
            }
        };
        self.seen_as((id.clone(), false), read, cx)
    }

    pub(in crate::shell) fn forget_site_pictures(&mut self, site: String, cx: &mut Context<Self>) {
        self.everyday.library.seen.retain(
            |(url, _)| {
                !crate::media::site(url)
                    .is_some_and(|host| zephium_core::time::site_covers(&site, &host))
            },
            release(cx),
        );
        let forget = self.store.link.forget_site_pictures(site);
        cx.background_executor().spawn(forget).detach();
    }

    /// A page of the workspace was drawn, and this is its picture.
    pub(in crate::shell) fn picture_kept(
        &self,
        id: CardId,
        bytes: impl AsRef<[u8]> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let canvas = &self.store.state.canvas;
        if self.store.link.private || canvas.bindings.anonymous.contains(&id) {
            return;
        }
        let page = self.store.state.pages.cards.get(&id);
        let page = page.filter(|page| !page.loading && !page.failed && !page.url.is_empty());
        let Some(url) = page.map(|page| page.url.clone()) else {
            return;
        };
        let key = SharedString::from(url.clone());
        let before = self.store.link.page_picture(url.clone());
        let kept = self
            .store
            .link
            .keep_page_picture(url, move || crate::media::pixels(bytes.as_ref(), 960));
        // Not one of a site's own question, nor one that may be. The next is
        // taken when they leave the page, which is after they have answered it.
        let clear = self.pages.borrow().clear_at(id);
        cx.spawn(async move |this, cx| {
            let Some(clear) = clear else { return };
            let Some(down) = clear.await.ok().flatten() else {
                return;
            };
            let _ = this.update(cx, |this, _| {
                this.board.borrow_mut().media.set_clear(id, true);
            });
            // One knows a page by its top. Further down it is only kept as
            // long as there is nothing better.
            if down > TOP && before.await.is_some() {
                return;
            }
            if kept.await {
                let _ = this.update(cx, |this, cx| {
                    for small in [false, true] {
                        let seen = &mut this.everyday.library.seen;
                        if let Some(old) = seen.remove(&(key.clone(), small)) {
                            release(cx)(old);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Goes to the page where it is open already, or opens it where the
    /// person was in it last. Pages looked at one after the other from the
    /// same list take one place.
    pub(super) fn visit_address(
        &mut self,
        url: String,
        title: String,
        new: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !zephium_core::product::valid_url(&url) {
            return self.notice("This address can’t be opened", cx);
        }
        let pages = &self.store.state.pages.cards;
        let open = self
            .cards()
            .iter()
            .map(|card| card.id)
            .find(|id| pages.get(id).is_some_and(|page| page.url == url));
        if let Some(card) = open.filter(|_| !new) {
            self.touch(card);
            return self.open_card(card, w, cx);
        }
        let position = self.store.link.position_of(url.clone());
        cx.spawn_in(w, async move |this, cx| {
            let at = position.await;
            let _ = this.update_in(cx, |this, w, cx| {
                if this.store.link.sealed() {
                    return;
                }
                let front = this.front_card();
                let last = this.everyday.library.opened;
                if let Some(id) = last.filter(|id| !new && front == Some(*id))
                    && this.pages.borrow_mut().navigate(id, &url)
                {
                    if let Some(at) = at {
                        this.pages.borrow().return_to(id, url, at);
                    }
                    this.show_panel(None, cx);
                    this.return_focus(w, cx);
                    return;
                }
                let page = Intent::Open {
                    content: Open::Page {
                        url: url.clone(),
                        title,
                    },
                    origin: Origin::Field,
                };
                this.then(Ask::Edit(page), move |this, done, w, cx| {
                    let Some(card) = done.and_then(|done| done.card) else {
                        return this.notice("Couldn’t open this page. Try again.", cx);
                    };
                    if let Some(at) = at {
                        this.pages.borrow().return_to(card, url, at);
                    }
                    this.everyday.library.opened = Some(card);
                    this.touch(card);
                    this.open_card(card, w, cx);
                });
            });
        })
        .detach();
    }
}
