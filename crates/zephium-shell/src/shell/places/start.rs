//! The first minutes with Zephium: bring what you have, keep the sites you
//! live in, try the field. Any of it can be skipped. The first of the three
//! also stands alone, to bring things over later.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::preferences::{Preference, PreferenceValue};
use zephium_host::bookmarks::{BookmarkAsk, Browser};
use zephium_host::contract::BrowserAsk;
use zephium_host::history::HistoryAsk;
use zephium_host::migration::{MigrationAsk, MigrationState};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::{
    AppIcon, AppTile, Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Opens,
    Progress, RunMark, RunState, TextField, Turning, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _};

use super::act;
use crate::model::{Ask, Intent, ResourceId};
use crate::shell::side::drag_area;
use crate::shell::Shell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Bring,
    Apps,
    Try,
}

/// How far one browser's things have come.
#[derive(Clone, Debug)]
enum Bringing {
    Bookmarks,
    History { bookmarks: u32 },
    Done { bookmarks: u32, visits: u32 },
    Failed(&'static str),
}

#[derive(Default)]
pub(in crate::shell) struct Start {
    step: Step,
    /// Only bringing things over, from the menu.
    alone: bool,
    /// Which of a browser's profiles is taken.
    profiles: HashMap<Browser, usize>,
    brought: Vec<(Browser, Bringing)>,
    /// Sites to offer, with their address: pinned elsewhere, or seen often.
    offers: Vec<(SharedString, String)>,
    site: Option<(Entity<InputState>, gpui::Subscription)>,
}

fn many(n: usize, one: &str, more: &str) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{grouped} {}", if n == 1 { one } else { more })
}

impl Shell {
    /// A profile nobody has used begins here, also after it was left halfway.
    pub(super) fn start_if_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pending = self.everyday.view.as_ref().is_some_and(|v| {
            v.settings.value.values.get(&Preference::FirstStart)
                == Some(&PreferenceValue::Text("pending".into()))
        });
        if pending && self.everyday.start.is_none() {
            self.show_start(Step::Bring, window, cx);
        }
    }

    pub fn show_start(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.begin_start(
            Start {
                step,
                ..Default::default()
            },
            cx,
        );
        self.focus_place(window, cx);
    }

    /// Brings things over any time later.
    pub(super) fn show_bringing(&mut self, cx: &mut Context<Self>) {
        self.show_panel(None, cx);
        self.begin_start(
            Start {
                alone: true,
                ..Default::default()
            },
            cx,
        );
    }

    fn begin_start(&mut self, start: Start, cx: &mut Context<Self>) {
        self.everyday.start = Some(start);
        // Not finding another browser is an answer, not a fault.
        self.browse_then(
            BrowserAsk::Bookmarks(BookmarkAsk::Discover),
            |_, _, _| {},
            cx,
        );
        self.browse_then(BrowserAsk::Bring(MigrationAsk::Check), |_, _, _| {}, cx);
        cx.notify();
    }

    fn end_start(&mut self, field: bool, window: &mut Window, cx: &mut Context<Self>) {
        let alone = self.everyday.start.take().is_none_or(|s| s.alone);
        if !alone {
            self.set(
                Preference::FirstStart,
                PreferenceValue::Text("done".into()),
                cx,
            );
        }
        if field {
            self.new_field(window, cx);
        } else {
            self.return_focus(window, cx);
        }
        cx.notify();
    }

    /// True when Escape left it. The first start itself is skipped on purpose,
    /// not by a key.
    pub(in crate::shell) fn start_escape(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match &self.everyday.start {
            Some(start) if start.alone => {
                self.end_start(false, window, cx);
                true
            }
            Some(_) => true,
            None => false,
        }
    }

    pub(in crate::shell) fn starting(&self) -> bool {
        self.everyday.start.is_some()
    }

    pub fn turn_start(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(start) = &mut self.everyday.start {
            start.step = step;
        }
        self.focus_place(window, cx);
        cx.notify();
    }

    // Bringing ------------------------------------------------------------------

    fn brought(&mut self, browser: Browser, now: Bringing, cx: &mut Context<Self>) {
        if let Some(start) = &mut self.everyday.start {
            match start.brought.iter_mut().find(|(b, _)| *b == browser) {
                Some((_, was)) => *was = now,
                None => start.brought.push((browser, now)),
            }
        }
        cx.notify();
    }

    /// Bookmarks first, then the pages, each counted as it arrives.
    pub fn bring_from(&mut self, browser: Browser, profile: String, cx: &mut Context<Self>) {
        self.brought(browser, Bringing::Bookmarks, cx);
        let next = profile.clone();
        self.browse_then(
            BrowserAsk::Bookmarks(BookmarkAsk::Browser { browser, profile }),
            move |this, done, cx| {
                let view = this
                    .everyday
                    .view
                    .as_ref()
                    .map(|v| v.bookmarks.value.clone());
                let bookmarks = match (done, &view) {
                    (Ok(()), Some(list)) => list.imported.map_or(0, |(n, _)| n),
                    // A browser may have pages but no bookmarks.
                    _ => 0,
                };
                if let Some(list) = view {
                    this.offer(list.pinned.iter().map(|e| (e.title.clone(), e.url.clone())));
                }
                this.brought(browser, Bringing::History { bookmarks }, cx);
                this.browse_then(
                    BrowserAsk::History(HistoryAsk::Browser {
                        browser,
                        profile: next,
                    }),
                    move |this, read, cx| {
                        let visits = this
                            .everyday
                            .view
                            .as_ref()
                            .and_then(|v| v.history.value.imported)
                            .unwrap_or(0);
                        let now = match (done, read) {
                            (Err(why), Err(_)) => Bringing::Failed(why),
                            (_, Err(_)) => Bringing::Done {
                                bookmarks,
                                visits: 0,
                            },
                            _ => Bringing::Done { bookmarks, visits },
                        };
                        this.brought(browser, now, cx);
                        this.offer_often_seen(cx);
                    },
                    cx,
                );
            },
            cx,
        );
    }

    fn offer(&mut self, sites: impl Iterator<Item = (String, String)>) {
        let Some(start) = &mut self.everyday.start else {
            return;
        };
        for (title, url) in sites {
            let Some(site) = crate::media::site(&url) else {
                continue;
            };
            let known = |url: &str| crate::media::site(url).as_deref() == Some(site.as_str());
            if start.offers.len() >= 12 || start.offers.iter().any(|(_, u)| known(u)) {
                continue;
            }
            let name =
                crate::media::site_name(&url).unwrap_or_else(|| title.chars().take(24).collect());
            start.offers.push((name.into(), url));
        }
    }

    /// The sites among the last pages that came over, most seen first.
    fn offer_often_seen(&mut self, cx: &mut Context<Self>) {
        self.browse_then(
            BrowserAsk::History(HistoryAsk::Search(String::new())),
            |this, _, cx| {
                let Some(view) = this.everyday.view.as_ref() else {
                    return;
                };
                let mut seen: Vec<(String, usize)> = Vec::new();
                for visit in view.history.value.visits.iter() {
                    let Some(site) = crate::media::site(&visit.url) else {
                        continue;
                    };
                    let origin = format!("https://{site}");
                    match seen.iter_mut().find(|(o, _)| *o == origin) {
                        Some((_, n)) => *n += 1,
                        None => seen.push((origin, 1)),
                    }
                }
                seen.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
                this.offer(
                    seen.into_iter()
                        .filter(|(_, n)| *n > 1)
                        .take(8)
                        .map(|(origin, _)| (String::new(), format!("{origin}/"))),
                );
                cx.notify();
            },
            cx,
        );
    }

    fn bring_file(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Bring".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let _ = this.update(cx, |this, cx| {
                this.browse_then(
                    BrowserAsk::Bookmarks(BookmarkAsk::Html(path)),
                    |this, done, cx| match done {
                        Ok(()) => {
                            let n = this
                                .everyday
                                .view
                                .as_ref()
                                .and_then(|v| v.bookmarks.value.imported)
                                .map_or(0, |(n, _)| n);
                            let words = many(n as usize, "bookmark", "bookmarks");
                            this.say(Sign::Bookmark, format!("Brought {words}"), None, cx);
                        }
                        Err(words) => this.notice(words, cx),
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    /// One place things come from.
    fn source_row(
        &self,
        id: usize,
        name: &'static str,
        about: String,
        end: Vec<AnyElement>,
        under: Option<AnyElement>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        div()
            .id(("source", id))
            .role(gpui::Role::Group)
            .aria_label(format!("{name}. {about}"))
            .flex()
            .flex_col()
            .justify_center()
            .gap(space::s8())
            .min_h(size::table_row() + space::s16())
            .px(space::s16())
            .py(space::s8())
            .bg(look.tone.raised)
            .lit(radius::card(), look.edge(Relief::Level, Reach::Panel))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s12())
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(size::control_l())
                            .rounded(radius::groove())
                            .bg(look.fill.quiet)
                            .step(text::title())
                            .text_color(look.ink.primary)
                            .child(name.chars().next().unwrap_or('?').to_string()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .step(text::label())
                                    .text_color(look.ink.primary)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .step(text::small())
                                    .text_color(look.ink.tertiary)
                                    .child(about),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(space::s8())
                            .children(end),
                    ),
            )
            .children(under)
            .into_any_element()
    }

    /// Everything from the version before, as its owner tells it.
    fn before_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let view = self.everyday.view.as_ref()?;
        let ask = |id: &'static str, name: &'static str, ask: MigrationAsk| {
            Button::new(id, name)
                .on_press(act(cx, move |this, _, cx| {
                    this.browse(BrowserAsk::Bring(ask), cx)
                }))
                .into_any_element()
        };
        let tick = || {
            Glyph::new(Sign::Tick)
                .size(size::icon_m())
                .color(cx.look().status.good.text)
                .into_any_element()
        };
        let mut under = None;
        let (about, end) = match view.bringing.as_ref() {
            MigrationState::Absent => return None,
            MigrationState::Available | MigrationState::NotNow => (
                "Spaces, pages, notes, bookmarks, history and settings".to_owned(),
                vec![ask("bring-before", "Bring", MigrationAsk::Bring)],
            ),
            MigrationState::Open { message, action } => (
                (*message).to_owned(),
                vec![ask("bring-before", action, MigrationAsk::Bring)],
            ),
            MigrationState::Failed { message, action } => (
                (*message).to_owned(),
                vec![ask("bring-before", action, MigrationAsk::Bring)],
            ),
            MigrationState::Bringing {
                can_cancel,
                part,
                completed,
                total,
            } => {
                let total = total.filter(|t| *t > 0);
                under = Some(match total {
                    Some(total) => {
                        Progress::new(*completed as f32 / total as f32).into_any_element()
                    }
                    None => Progress::new(0.).into_any_element(),
                });
                let end = if *can_cancel {
                    vec![ask("stop-before", "Stop", MigrationAsk::Cancel)]
                } else {
                    Vec::new()
                };
                (part.label().to_owned(), end)
            }
            MigrationState::Done(n) => (
                [
                    many(n.pages, "page", "pages"),
                    many(n.bookmarks, "bookmark", "bookmarks"),
                    many(n.visits, "visit", "visits"),
                ]
                .join(" · "),
                vec![tick()],
            ),
        };
        Some(self.source_row(999, "Zephium 1.0", about, end, under, cx))
    }

    fn bring_step(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let sources = self
            .everyday
            .view
            .as_ref()
            .map(|v| v.bookmarks.value.sources.clone())
            .unwrap_or_default();
        let Some(start) = &self.everyday.start else {
            return div().into_any_element();
        };
        let mut rows: Vec<AnyElement> = self.before_row(cx).into_iter().collect();
        for (n, source) in sources.iter().enumerate() {
            let browser = source.browser;
            let name = browser.name();
            if source.needs_permission {
                rows.push(
                    self.source_row(
                        n,
                        name,
                        "The system keeps its files closed until you allow Zephium to read them."
                            .into(),
                        vec![Button::new(("allow", n), "Open system settings")
                            .size(ButtonSize::Small)
                            .on_press(|_, cx| {
                                cx.open_url(
                                    "x-apple.systempreferences:com.apple.preference.security\
                                 ?Privacy_AllFiles",
                                )
                            })
                            .into_any_element()],
                        None,
                        cx,
                    ),
                );
                continue;
            }
            let at = start.profiles.get(&browser).copied().unwrap_or(0);
            let Some(profile) = source.profiles.get(at) else {
                continue;
            };
            let state = start.brought.iter().find(|(b, _)| *b == browser);
            let mut end = Vec::new();
            let busy = matches!(
                state,
                Some((_, Bringing::Bookmarks | Bringing::History { .. }))
            );
            let about = match state.map(|(_, s)| s) {
                None => match (profile.bookmarks, profile.history) {
                    (true, true) => "Bookmarks and history".to_owned(),
                    (true, false) => "Bookmarks".to_owned(),
                    _ => "History".to_owned(),
                },
                Some(Bringing::Bookmarks) => "Reading its bookmarks…".into(),
                Some(Bringing::History { bookmarks }) => format!(
                    "{} · reading its history…",
                    many(*bookmarks as usize, "bookmark", "bookmarks")
                ),
                Some(Bringing::Done { bookmarks, visits }) => format!(
                    "{} · {}",
                    many(*bookmarks as usize, "bookmark", "bookmarks"),
                    many(*visits as usize, "visit", "visits")
                ),
                Some(Bringing::Failed(why)) => (*why).to_owned(),
            };
            if source.profiles.len() > 1 && !busy {
                let items = source
                    .profiles
                    .iter()
                    .enumerate()
                    .map(|(p, profile)| {
                        let item =
                            MenuItem::new(("their-profile", n * 100 + p), profile.name.clone())
                                .on_press(act(cx, move |this, _, cx| {
                                    if let Some(start) = &mut this.everyday.start {
                                        start.profiles.insert(browser, p);
                                        start.brought.retain(|(b, _)| *b != browser);
                                    }
                                    cx.notify();
                                }));
                        if p == at {
                            item.ticked()
                        } else {
                            item
                        }
                    })
                    .collect();
                let menu = Menu::new(("their-profiles", n), size::kept() * 1.6).group(items);
                let chosen = profile.name.clone();
                end.push(
                    Opens::new(
                        ("their-profile-open", n),
                        move |open, press| {
                            MenuButton::new(("their-profile-button", n), chosen)
                                .kind(ButtonKind::Bare)
                                .open(open)
                                .on_press(move |window, cx| press(window, cx))
                        },
                        Body::Menu(menu),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .into_any_element(),
                );
            }
            match state.map(|(_, s)| s) {
                Some(Bringing::Done { .. }) => end.push(
                    Glyph::new(Sign::Tick)
                        .size(size::icon_m())
                        .color(look.status.good.text)
                        .into_any_element(),
                ),
                Some(Bringing::Bookmarks | Bringing::History { .. }) => {
                    end.push(RunMark::new(RunState::Working(Turning::Going)).into_any_element())
                }
                other => {
                    let again = other.is_some();
                    let profile = profile.id.clone();
                    end.push(
                        Button::new(("bring", n), if again { "Try again" } else { "Bring" })
                            .on_press(act(cx, move |this, _, cx| {
                                this.bring_from(browser, profile.clone(), cx)
                            }))
                            .into_any_element(),
                    );
                }
            }
            rows.push(self.source_row(n, name, about, end, None, cx));
        }
        let none = rows.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .children(rows)
            .when(none, |el| {
                el.child(
                    div()
                        .step(text::reading())
                        .text_color(look.ink.secondary)
                        .child("No other browser was found on this computer."),
                )
            })
            .child(
                div().flex().pt(space::s4()).child(
                    Button::new("bring-file", "Choose a bookmarks file…")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .sign(Sign::File)
                        .on_press(act(cx, |this, _, cx| this.bring_file(cx))),
                ),
            )
            .into_any_element()
    }

    // Apps ----------------------------------------------------------------------

    fn add_app(&mut self, title: String, url: String, cx: &mut Context<Self>) {
        let apps = &self.store.state.places.apps;
        let order = apps.iter().map(|a| a.order).max().unwrap_or(0) + 1;
        self.enqueue(Ask::Edit(Intent::SaveApp(zephium_core::product::App {
            id: ResourceId::generate(),
            title,
            url,
            order,
        })));
        cx.notify();
    }

    fn apps_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let input = match self.everyday.start.as_ref().and_then(|s| s.site.as_ref()) {
            Some((input, _)) => input.clone(),
            None => {
                let input =
                    cx.new(|cx| InputState::new(window, cx).placeholder("Add a site, like a.com"));
                let sub = cx.subscribe_in(&input, window, |this, input, e: &InputEvent, w, cx| {
                    if !matches!(e, InputEvent::PressEnter { .. }) {
                        return;
                    }
                    let words = input.read(cx).value().trim().to_owned();
                    let url = if words.contains("://") {
                        words
                    } else {
                        format!("https://{words}/")
                    };
                    let Some(site) = crate::media::site(&url).filter(|s| s.contains('.')) else {
                        return this.notice("Write a site like example.com.", cx);
                    };
                    let name = crate::media::site_name(&url).unwrap_or(site);
                    this.add_app(name, url, cx);
                    input.update(cx, |input, cx| input.set_value("", w, cx));
                });
                if let Some(start) = &mut self.everyday.start {
                    start.site = Some((input.clone(), sub));
                }
                input
            }
        };
        let apps = self.store.state.places.apps.clone();
        let has = |url: &str| {
            let site = crate::media::site(url);
            apps.iter().find(|a| crate::media::site(&a.url) == site)
        };
        let offers = self
            .everyday
            .start
            .as_ref()
            .map(|s| s.offers.clone())
            .unwrap_or_default();
        // What is there already comes first, then what could be.
        let mut tiles: Vec<(SharedString, String, Option<ResourceId>)> = apps
            .iter()
            .map(|a| (a.title.clone().into(), a.url.clone(), Some(a.id)))
            .collect();
        tiles.extend(
            offers
                .into_iter()
                .filter(|(_, url)| has(url).is_none())
                .map(|(name, url)| (name, url, None)),
        );
        let tiles = tiles.into_iter().enumerate().map(|(n, (name, url, app))| {
            let icon = match crate::media::site(&url)
                .and_then(|site| self.board.borrow().media.site_icon(&site))
            {
                Some(icon) => AppIcon::drawn(icon),
                None => AppIcon::Letter(name.clone()),
            };
            let on = app.is_some();
            let title = name.to_string();
            div()
                .id(("app-choice", n))
                .flex()
                .flex_col()
                .items_center()
                .gap(space::s6())
                .w(size::kept() * 0.75)
                .child(
                    AppTile::new(("app", n), icon)
                        .name(if on {
                            format!("Remove {name}")
                        } else {
                            format!("Add {name}")
                        })
                        .width(size::table_row() + space::s8())
                        .open(on)
                        .on_press(act(cx, move |this, _, cx| match app {
                            Some(id) => {
                                if let Some(app) =
                                    this.store.state.places.apps.iter().find(|a| a.id == id)
                                {
                                    // It stays on offer, to take again.
                                    let back = (app.title.clone().into(), app.url.clone());
                                    if let Some(start) = &mut this.everyday.start {
                                        start.offers.push(back);
                                    }
                                }
                                this.enqueue(Ask::Edit(Intent::RemoveApp(id)));
                                cx.notify();
                            }
                            None => this.add_app(title.clone(), url.clone(), cx),
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s4())
                        .max_w_full()
                        .step(text::small())
                        .text_color(if on {
                            look.ink.primary
                        } else {
                            look.ink.tertiary
                        })
                        .child(div().min_w_0().one_line().child(name))
                        .when(on, |el| {
                            el.child(
                                Glyph::new(Sign::Tick)
                                    .size(size::key_sign())
                                    .color(look.ink.secondary),
                            )
                        }),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(space::s24())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(space::s8())
                    .gap_y(space::s16())
                    .children(tiles),
            )
            .child(TextField::new(&input, "Add a site", size::kept() * 2.2))
            .into_any_element()
    }

    // The field -------------------------------------------------------------------

    fn try_words(&mut self, words: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.end_start(true, window, cx);
        self.write_in_field(words, window, cx);
    }

    fn try_step(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let tries = [
            (
                Sign::Page,
                "wikipedia.org",
                "An address opens as a page on your canvas",
            ),
            (
                Sign::Search,
                "quiet hotels in Lisbon",
                "A few words are searched for, and you keep what you like",
            ),
            (
                Sign::Agent,
                "Find the cheapest train from Lisbon to Porto on Friday",
                "A request is done for you, step by step, where you can see it",
            ),
        ];
        let rows = tries
            .into_iter()
            .enumerate()
            .map(|(n, (sign, words, what))| {
                div()
                    .id(("try-row", n))
                    .role(gpui::Role::Button)
                    .aria_label(format!("{words}. {what}"))
                    .flex()
                    .items_center()
                    .gap(space::s16())
                    .min_h(size::table_row() + space::s16())
                    .px(space::s16())
                    .bg(look.tone.raised)
                    .hover(|el| el.bg(look.tone.overlay))
                    .lit(radius::card(), look.edge(Relief::Level, Reach::Panel))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.try_words(words, window, cx)),
                    )
                    .child(
                        Glyph::new(sign)
                            .size(size::icon_l())
                            .color(look.ink.secondary),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .one_line()
                                    .step(text::reading())
                                    .text_color(look.ink.primary)
                                    .child(words),
                            )
                            .child(
                                div()
                                    .step(text::small())
                                    .text_color(look.ink.tertiary)
                                    .child(what),
                            ),
                    )
                    .child(
                        Glyph::new(Sign::Next)
                            .size(size::icon_s())
                            .color(look.ink.tertiary),
                    )
            });
        div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .children(rows)
            .into_any_element()
    }

    /// Over the whole window until it is done or skipped.
    pub(in crate::shell) fn render_start(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let start = self.everyday.start.as_ref()?;
        let (step, alone) = (start.step, start.alone);
        let busy = start
            .brought
            .iter()
            .any(|(_, s)| matches!(s, Bringing::Bookmarks | Bringing::History { .. }));
        let some = start
            .brought
            .iter()
            .any(|(_, s)| matches!(s, Bringing::Done { .. }));
        let look = cx.look();
        let (name, about, body) = match step {
            Step::Bring => (
                if alone {
                    "Bring from another browser"
                } else {
                    "Bring what you have"
                },
                "Your bookmarks and the pages you were on, from any browser on this computer. It \
                 is copied, and nothing changes there.",
                self.bring_step(cx),
            ),
            Step::Apps => (
                "Keep the sites you live in",
                "They stay at the side, one press away, and tell you when something is new.",
                self.apps_step(window, cx),
            ),
            Step::Try => (
                "One field for everything",
                "Type where you want to go, what you look for, or what you want done.",
                self.try_step(cx),
            ),
        };
        let at = match step {
            Step::Bring => 0,
            Step::Apps => 1,
            Step::Try => 2,
        };
        let marks = (!alone).then(|| {
            div()
                .id("start-steps")
                .role(gpui::Role::Group)
                .aria_label(format!("Step {} of 3", at + 1))
                .flex()
                .gap(space::s6())
                .children((0..3).map(|n| {
                    div()
                        .h(size::dot())
                        .w(if n == at { space::s16() } else { size::dot() })
                        .rounded(size::dot() / 2.)
                        .bg(if n == at {
                            look.ink.primary
                        } else {
                            look.ink.faint
                        })
                }))
        });
        let on = match (alone, step) {
            (true, _) => "Done",
            (_, Step::Bring) if !some => "Continue without",
            (_, Step::Try) => "Start",
            _ => "Continue",
        };
        let mut next = Button::new("start-on", on)
            .kind(ButtonKind::Main)
            .size(ButtonSize::Large)
            .on_press(act(cx, move |this, window, cx| match (alone, step) {
                (true, _) => this.end_start(false, window, cx),
                (_, Step::Bring) => this.turn_start(Step::Apps, window, cx),
                (_, Step::Apps) => this.turn_start(Step::Try, window, cx),
                (_, Step::Try) => this.end_start(true, window, cx),
            }));
        if busy {
            next = next.busy(Some(Turning::Going));
        }
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .child(div().flex_1().children(marks))
            .when(!alone && step != Step::Try, |el| {
                el.child(
                    Button::new("start-skip", "Skip all")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Large)
                        .on_press(act(cx, |this, window, cx| {
                            this.end_start(false, window, cx)
                        })),
                )
            })
            .when(!alone && at > 0, |el| {
                el.child(
                    Button::new("start-back", "Back")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Large)
                        .on_press(act(cx, move |this, window, cx| {
                            let back = if step == Step::Try {
                                Step::Apps
                            } else {
                                Step::Bring
                            };
                            this.turn_start(back, window, cx)
                        })),
                )
            })
            .child(next);
        let focus = self
            .places
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let chrome = self.chrome;
        let said = self.render_said(cx);
        Some(
            div()
                .id("start")
                .key_context("Start")
                .track_focus(&focus)
                .absolute()
                .inset_0()
                .occlude()
                .bg(look.tone.well)
                .text_color(look.ink.primary)
                .flex()
                .flex_col()
                .items_center()
                .child(drag_area(
                    div()
                        .id("start-band")
                        .flex_none()
                        .w_full()
                        .h(size::sidebar_top()),
                    chrome,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .w(size::ask() * 1.4)
                        .max_w(gpui::relative(0.88))
                        // A little above the middle, the same for every step.
                        .pt((window.viewport_size().height * 0.12).max(space::s32()))
                        .pb(space::s32())
                        .gap(space::s24())
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .gap(space::s8())
                                .child(
                                    div()
                                        .id("start-name")
                                        .role(gpui::Role::Heading)
                                        .aria_label(name)
                                        .step(text::heading())
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .step(text::reading())
                                        .text_color(look.ink.secondary)
                                        .child(about),
                                ),
                        )
                        .child(
                            div()
                                .id("start-body")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(body),
                        )
                        .child(foot),
                )
                .children(said)
                .into_any_element(),
        )
    }
}
