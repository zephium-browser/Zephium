//! The first minutes with Zephium: bring what you have, keep the sites you
//! live in, try the field. Any of it can be skipped. The first of the three
//! also stands alone, to bring things over later.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement, Pixels, RenderImage, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::preferences::{Preference, PreferenceValue};
use zephium_host::bookmarks::{BookmarkAsk, Browser};
use zephium_host::contract::Ask;
use zephium_host::history::HistoryAsk;
use zephium_host::migration::{MigrationAsk, MigrationState};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::movement::{between, Spring};
use zephium_ui::parts::{
    AppIcon, AppTile, Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Opens,
    Progress, RunState, TextField, Turning, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{motion, radius, size, space, text, ActiveLook as _};

use super::act;
use crate::model::{Intent, ResourceId};
use crate::shell::side::drag_area;
use crate::shell::Shell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Bring,
    Apps,
    Try,
}

impl Step {
    const ALL: [Self; 3] = [Self::Bring, Self::Apps, Self::Try];
    fn name(self) -> &'static str {
        match self {
            Self::Bring => "Import from another browser",
            Self::Apps => "Keep the sites you live in",
            Self::Try => "One field for everything",
        }
    }
    fn about(self) -> &'static str {
        match self {
            Self::Bring => "Choose what to import now, or do it later in Settings.",
            Self::Apps => "They stay at the side, one press away.",
            Self::Try => "Write where to go, what to find, or what you want done.",
        }
    }
}

/// Sites many people live in, whose marks Zephium carries.
pub(super) const KNOWN: [(&str, &str); 13] = [
    ("YouTube", "https://www.youtube.com/"),
    ("Gmail", "https://mail.google.com/"),
    ("Calendar", "https://calendar.google.com/"),
    ("WhatsApp", "https://web.whatsapp.com/"),
    ("Spotify", "https://open.spotify.com/"),
    ("GitHub", "https://github.com/"),
    ("Slack", "https://app.slack.com/"),
    ("Notion", "https://notion.so/"),
    ("Figma", "https://www.figma.com/"),
    ("Linear", "https://linear.app/"),
    ("ChatGPT", "https://chatgpt.com/"),
    ("Claude", "https://claude.ai/"),
    ("Wikipedia", "https://www.wikipedia.org/"),
];
/// Three lines of seven, with the last place for a site of one's own.
const IN_A_LINE: usize = 7;
const OFFERED: usize = IN_A_LINE * 3 - 1;

/// How far one step stands from the next, and how much of a step's way one
/// is seen from: the old one has gone before the next one is read.
fn apart() -> Pixels {
    size::field_open() * 0.4
}
const SEEN: f32 = 0.5;

/// The room at the foot of every step.
fn foot() -> Pixels {
    size::control_l() + space::s32() * 2.5
}
fn column() -> Pixels {
    size::place() * 0.92
}

/// How far one browser's things have come.
#[derive(Clone, Debug)]
enum Bringing {
    Bookmarks {
        /// Its history, when that came over before.
        visits: Option<u32>,
    },
    History {
        bookmarks: u32,
    },
    Done {
        bookmarks: u32,
        visits: u32,
    },
    /// Its bookmarks came over and its history did not.
    Partly {
        bookmarks: u32,
        why: &'static str,
    },
    /// Its history came over and its bookmarks did not.
    Unmarked {
        visits: u32,
        why: &'static str,
    },
    Failed(&'static str),
}

/// Where bringing from a browser begins. What came over the last time is not
/// asked for again, which would bring nothing new and be counted as none.
fn begins(was: Option<&Bringing>) -> Bringing {
    match was {
        Some(Bringing::Partly { bookmarks, .. }) => Bringing::History {
            bookmarks: *bookmarks,
        },
        Some(Bringing::Unmarked { visits, .. }) => Bringing::Bookmarks {
            visits: Some(*visits),
        },
        _ => Bringing::Bookmarks { visits: None },
    }
}

/// What one browser is said to have brought. A part the profile has and that
/// could not be read is never counted as done.
fn brought_outcome(
    (has_bookmarks, has_history): (bool, bool),
    bookmarks: Result<u32, &'static str>,
    visits: Result<u32, &'static str>,
) -> Bringing {
    match (bookmarks, visits) {
        (Err(why), Ok(visits)) if has_bookmarks && has_history => {
            Bringing::Unmarked { visits, why }
        }
        (Err(why), _) if has_bookmarks => Bringing::Failed(why),
        (Ok(bookmarks), Err(why)) if has_history && has_bookmarks => {
            Bringing::Partly { bookmarks, why }
        }
        (_, Err(why)) if has_history => Bringing::Failed(why),
        (Err(why), Err(_)) => Bringing::Failed(why),
        (bookmarks, visits) => Bringing::Done {
            bookmarks: bookmarks.unwrap_or(0),
            visits: visits.unwrap_or(0),
        },
    }
}

pub(in crate::shell) struct Start {
    step: Step,
    /// Where the strip of steps stands, counted in steps. Everything that
    /// moves between them hangs on it.
    way: Spring,
    /// Only bringing things over, from the menu.
    alone: bool,
    show_left: bool,
    /// Which of a browser's profiles is taken.
    profiles: HashMap<Browser, usize>,
    brought: Vec<(Browser, Bringing)>,
    /// Sites to offer, with their address: pinned elsewhere, or seen often.
    offers: Vec<(SharedString, String)>,
    site: Option<(Entity<InputState>, gpui::Subscription)>,
    /// The line for a site that is not among them is open.
    adding: bool,
    /// What they had in another launcher, once they want it.
    pub(super) exported: Option<super::start_launcher::Exported>,
    pub(super) greeting: super::start_mark::Greeting,
    pub(super) field: super::start_field::Trial,
}

impl Start {
    pub(super) fn step(&self) -> Step {
        self.step
    }
    fn new(step: Step, alone: bool) -> Self {
        Self {
            step,
            way: Spring::at(step as usize as f32, motion::open()),
            alone,
            show_left: false,
            profiles: HashMap::new(),
            brought: Vec::new(),
            offers: Vec::new(),
            site: None,
            adding: false,
            exported: None,
            greeting: super::start_mark::Greeting::none(),
            field: Default::default(),
        }
    }
}

enum ImportStatus {
    Bring(&'static str),
    Progress(f32, bool),
    Summary {
        left: usize,
        lines: Vec<String>,
        guidance: Option<&'static str>,
    },
}

pub(super) fn many(n: usize, one: &str, more: &str) -> String {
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
        if pending && !self.everyday.dismissed_start && self.everyday.start.is_none() {
            self.show_start(Step::Bring, window, cx);
            self.greet(cx);
        }
    }

    pub fn show_start(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.begin_start(Start::new(step, false), cx);
        self.focus_place(window, cx);
    }

    /// Brings things over any time later.
    pub(in crate::shell) fn show_bringing(&mut self, cx: &mut Context<Self>) {
        self.show_panel(None, cx);
        self.begin_start(Start::new(Step::Bring, true), cx);
    }

    fn begin_start(&mut self, start: Start, cx: &mut Context<Self>) {
        self.everyday.start = Some(start);
        for (_, url) in KNOWN {
            let Some(site) = crate::media::site(url) else {
                continue;
            };
            let media = &mut self.board.borrow_mut().media;
            if media.site_icon(&site).is_none()
                && let Some(mark) = crate::media::bundled_mark(&site)
            {
                media.set_site_icon(site, Arc::new(mark), cx);
            }
        }
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("migration") {
            cx.notify();
            return;
        }
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Discover),
            |this, _, cx| this.read_app_icons(cx),
            cx,
        );
        self.browse_then(Ask::Bring(MigrationAsk::Check), |_, _, _| {}, cx);
        cx.notify();
    }

    /// Reads the icons of the browsers that were found, away from the window.
    pub(super) fn read_app_icons(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.everyday.view else {
            return;
        };
        let wanted: Vec<Browser> = view
            .bookmarks
            .value
            .sources
            .iter()
            .map(|s| s.browser)
            .filter(|b| !self.everyday.browsers.contains_key(b))
            .collect();
        let read = cx.background_executor().spawn(async move {
            let side = 96;
            let icons: Vec<_> = wanted
                .into_iter()
                .map(|browser| {
                    let png = zephium_host::bookmarks::icons::app_icon(browser);
                    let icon = png.and_then(|png| crate::media::decode(&png, side));
                    (browser, icon.map(Arc::new))
                })
                .collect();
            icons
        });
        cx.spawn(async move |this, cx| {
            let icons = read.await;
            let _ = this.update(cx, |this, cx| {
                this.everyday.browsers.extend(icons);
                cx.notify();
            });
        })
        .detach();
    }

    /// Leaves the start, into the field with these words if there are any.
    pub(super) fn end_start(
        &mut self,
        field: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let alone = self.everyday.start.take().is_none_or(|s| s.alone);
        if !alone {
            // The deferral and settings feeds can arrive in either order.
            self.everyday.dismissed_start = true;
            self.set(
                Preference::FirstStart,
                PreferenceValue::Text("done".into()),
                cx,
            );
        }
        if let Some(words) = field {
            self.new_field(window, cx);
            if !words.is_empty() {
                self.write_in_field(&words, window, cx);
            }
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
                self.end_start(None, window, cx);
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
        let reduce = self.reduce();
        if let Some(start) = &mut self.everyday.start {
            start.step = step;
            start.way.aim(step as usize as f32, motion::open(), reduce);
            start.field.turn(false, reduce);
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
        let has = self
            .everyday
            .view
            .as_ref()
            .and_then(|v| {
                let sources = &v.bookmarks.value.sources;
                sources.iter().find(|s| s.browser == browser)
            })
            .and_then(|s| s.profiles.iter().find(|p| p.id == profile))
            .map_or((true, true), |p| (p.bookmarks, p.history));
        let was = self.everyday.start.as_ref().and_then(|start| {
            let found = start.brought.iter().find(|(b, _)| *b == browser);
            found.map(|(_, was)| was)
        });
        let begins = begins(was);
        self.brought(browser, begins.clone(), cx);
        if let Bringing::History { bookmarks } = begins {
            return self.bring_history(browser, profile, has, Ok(bookmarks), cx);
        }
        // What came over the last time is not read again.
        let had = match begins {
            Bringing::Bookmarks { visits } => visits,
            _ => None,
        };
        let next = profile.clone();
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Browser { browser, profile }),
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
                    this.offer_sites(list.pinned.iter().map(|e| (e.title.clone(), e.url.clone())));
                }
                let bookmarks_read = done.map(|()| bookmarks);
                if let Some(visits) = had {
                    let now = brought_outcome(has, bookmarks_read, Ok(visits));
                    return this.brought(browser, now, cx);
                }
                this.brought(browser, Bringing::History { bookmarks }, cx);
                this.bring_history(browser, next, has, bookmarks_read, cx);
            },
            cx,
        );
    }

    fn bring_history(
        &mut self,
        browser: Browser,
        profile: String,
        has: (bool, bool),
        bookmarks: Result<u32, &'static str>,
        cx: &mut Context<Self>,
    ) {
        self.browse_then(
            Ask::History(HistoryAsk::Browser { browser, profile }),
            move |this, read, cx| {
                // A refused read leaves the last browser's count behind.
                let visits = read.map(|()| {
                    this.everyday
                        .view
                        .as_ref()
                        .and_then(|v| v.history.value.imported)
                        .unwrap_or(0)
                });
                let now = brought_outcome(has, bookmarks, visits);
                this.brought(browser, now, cx);
                this.offer_often_seen(cx);
            },
            cx,
        );
    }

    fn offer_sites(&mut self, sites: impl Iterator<Item = (String, String)>) {
        let Some(start) = &mut self.everyday.start else {
            return;
        };
        for (title, url) in sites {
            let Some(site) = crate::media::site(&url) else {
                continue;
            };
            let known = |url: &str| crate::media::site(url).as_deref() == Some(site.as_str());
            if start.offers.len() >= IN_A_LINE || start.offers.iter().any(|(_, u)| known(u)) {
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
            Ask::History(HistoryAsk::Find(Default::default())),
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
                this.offer_sites(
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
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let _ = this.update(cx, |this, cx| {
                this.browse_then(
                    Ask::Bookmarks(BookmarkAsk::Html(path)),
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
    pub(super) fn source_row(
        &self,
        id: usize,
        (name, icon, sign): (&'static str, Option<Arc<RenderImage>>, Sign),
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
            .min_h(size::table_row() + space::s24())
            .px(space::s16())
            .py(space::s8())
            .bg(look.tone.raised)
            .lit(radius::card(), look.edge(Relief::Level, Reach::Panel))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s12())
                    .child(match icon {
                        Some(icon) => img(icon)
                            .flex_none()
                            // A system draws an app's icon with air around it.
                            .size(size::table_row())
                            .m(-space::s4())
                            .into_any_element(),
                        // No app to ask.
                        None => div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(size::control_l())
                            .rounded(radius::groove())
                            .bg(look.fill.quiet)
                            .child(
                                Glyph::new(sign)
                                    .size(size::icon_l())
                                    .color(look.ink.secondary),
                            )
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .step(text::title())
                                    .text_color(look.ink.primary)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .step(text::body())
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
                .kind(if ask == MigrationAsk::Bring {
                    ButtonKind::Main
                } else {
                    ButtonKind::Usual
                })
                .on_press(act(cx, move |this, _, cx| this.browse(Ask::Bring(ask), cx)))
                .into_any_element()
        };
        let (about, next) = Self::import_status(
            &view.bringing,
            view.profiles.value.selected,
            view.profiles.value.current,
        )?;
        let mut under = None;
        let end = match next {
            ImportStatus::Bring(name) => vec![ask("bring-before", name, MigrationAsk::Review)],
            ImportStatus::Progress(progress, can_cancel) => {
                under = Some(Progress::new(progress).into_any_element());
                if can_cancel {
                    vec![ask("stop-before", "Stop", MigrationAsk::Cancel)]
                } else {
                    Vec::new()
                }
            }
            ImportStatus::Summary {
                left,
                lines,
                guidance,
            } => {
                let open = self.everyday.start.as_ref().is_some_and(|s| s.show_left);
                if let MigrationState::Review(n) | MigrationState::Done(n) = view.bringing.as_ref()
                {
                    let mut details = div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .pl(size::control_l() + space::s12())
                        .gap(space::s4())
                        .step(text::body())
                        .text_color(cx.look().ink.secondary);
                    if n.profiles > 0 && !n.fresh_sites {
                        details = details.child("You stay signed in to your sites.");
                    }
                    if left > 0 {
                        details = details.child(
                            div().ml(-size::pad_s().0).child(
                                Button::new(
                                    "left-before",
                                    many(left, "thing stays in 1.0", "things stay in 1.0"),
                                )
                                .kind(ButtonKind::Bare)
                                .size(ButtonSize::Small)
                                .sign(if open { Sign::Up } else { Sign::Down })
                                .on_press(act(
                                    cx,
                                    |this, _, cx| {
                                        if let Some(start) = this.everyday.start.as_mut() {
                                            start.show_left = !start.show_left;
                                            cx.notify();
                                        }
                                    },
                                )),
                            ),
                        );
                        if open {
                            details =
                                details.children(lines.into_iter().map(|line| div().child(line)));
                            if let Some(path) = n.folder.clone() {
                                details = details.child(
                                    div().mt(space::s8()).child(
                                        Button::new("source-before", "Show 1.0 folder")
                                            .size(ButtonSize::Small)
                                            .sign(Sign::Folder)
                                            .on_press(act(cx, move |_, _, cx| {
                                                cx.reveal_path(&path)
                                            })),
                                    ),
                                );
                            }
                        }
                    }
                    under = Some(details.children(guidance).into_any_element());
                }
                if matches!(view.bringing.as_ref(), MigrationState::Review(_)) {
                    vec![ask("confirm-before", "Import", MigrationAsk::Bring)]
                } else {
                    Vec::new()
                }
            }
        };
        let start = self.everyday.start.as_ref();
        let mine = start.and_then(|s| s.greeting.mark());
        let title = if matches!(view.bringing.as_ref(), MigrationState::Done(_)) {
            "Brought from Zephium 1.0"
        } else {
            "Zephium 1.0"
        };
        Some(self.source_row(999, (title, mine, Sign::Page), about, end, under, cx))
    }

    fn import_status(
        state: &MigrationState,
        selected: zephium_core::ids::ProfileId,
        current: zephium_core::ids::ProfileId,
    ) -> Option<(String, ImportStatus)> {
        Some(match state {
            MigrationState::Absent => return None,
            MigrationState::Available | MigrationState::NotNow => (
                "Review your profiles before importing them.".to_owned(),
                ImportStatus::Bring("Review"),
            ),
            MigrationState::Interrupted => (
                "The copy stopped. Your Zephium 1.0 data is intact.".to_owned(),
                ImportStatus::Bring("Try again"),
            ),
            MigrationState::Open { message, action }
            | MigrationState::Failed { message, action } => {
                ((*message).to_owned(), ImportStatus::Bring(action))
            }
            MigrationState::Bringing {
                can_cancel,
                part,
                completed,
                total,
            } => (
                part.label().to_owned(),
                ImportStatus::Progress(
                    total
                        .filter(|t| *t > 0)
                        .map_or(0., |t| *completed as f32 / t as f32),
                    *can_cancel,
                ),
            ),
            MigrationState::Review(n) | MigrationState::Done(n) => {
                let reviewing = matches!(state, MigrationState::Review(_));
                let summary = [
                    many(n.pages, "page", "pages"),
                    many(n.notes, "note", "notes"),
                    many(n.bookmarks, "bookmark", "bookmarks"),
                    many(n.visits, "visit", "visits"),
                ]
                .join(" · ");
                let guidance = if reviewing {
                    None
                } else if n.reopen_for_changes {
                    Some("Reopen Zephium to refresh your profiles and settings.")
                } else if selected != current {
                    Some("Open your imported profile in Settings under Profiles.")
                } else {
                    None
                };
                let mut lines = Vec::new();
                for (count, one, more) in [
                    (
                        n.skipped_notes,
                        "note from a deleted profile",
                        "notes from deleted profiles",
                    ),
                    (
                        n.deleted_attachments,
                        "attachment from a deleted profile",
                        "attachments from deleted profiles",
                    ),
                    (
                        n.hidden,
                        "hidden item in the Notes folder",
                        "hidden items in the Notes folder",
                    ),
                    (
                        n.temporary_saves,
                        "temporary note save",
                        "temporary note saves",
                    ),
                    (
                        n.unsupported_names,
                        "item with an unsupported name",
                        "items with unsupported names",
                    ),
                    (
                        n.outside_library,
                        "note copied as a file because of its name or folder depth",
                        "notes copied as files because of their names or folder depth",
                    ),
                    (
                        n.over_limit,
                        "note copied as a file beyond the 10,000-note limit",
                        "notes copied as files beyond the 10,000-note limit",
                    ),
                    (n.damaged_indexes, "set of note pins", "sets of note pins"),
                    (n.skipped_pages, "internal page", "internal pages"),
                    (n.folders, "page folder", "page folders"),
                    (n.splits, "split view", "split views"),
                    (n.skipped_downloads, "download record", "download records"),
                    (n.unfinished, "unfinished download", "unfinished downloads"),
                    (
                        n.download_preferences,
                        "download setting",
                        "download settings",
                    ),
                    (n.skipped_settings, "setting", "settings"),
                    (n.scripts, "user script", "user scripts"),
                    (
                        n.unreadable_lists,
                        "extension list we couldn’t read",
                        "extension lists we couldn’t read",
                    ),
                ] {
                    if count > 0 {
                        lines.push(many(count, one, more));
                    }
                }
                if n.extensions_to_reinstall > 0 {
                    let count = many(n.extensions_to_reinstall, "extension", "extensions");
                    lines.push(format!("Reinstall {count} in Extensions to review access."));
                }
                if n.read_only > 0 {
                    lines.push(many(
                        n.read_only,
                        "file you can only read here",
                        "files you can only read here",
                    ));
                }
                if n.rich_notes > 0 {
                    lines.push(format!(
                        "Formatting in {}",
                        many(n.rich_notes, "note", "notes")
                    ));
                }

                (
                    summary,
                    ImportStatus::Summary {
                        left: lines.len(),
                        lines,
                        guidance,
                    },
                )
            }
        })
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
            let icon = self.everyday.browsers.get(&browser).cloned().flatten();
            if source.needs_permission {
                rows.push(
                    self.source_row(
                        n,
                        (name, icon, Sign::Page),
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
                Some((_, Bringing::Bookmarks { .. } | Bringing::History { .. }))
            );
            let about = match state.map(|(_, s)| s) {
                None => match (profile.bookmarks, profile.history) {
                    (true, true) => "Bookmarks and history".to_owned(),
                    (true, false) => "Bookmarks".to_owned(),
                    _ => "History".to_owned(),
                },
                Some(Bringing::Bookmarks { .. }) => "Reading its bookmarks…".into(),
                Some(Bringing::History { bookmarks }) => format!(
                    "{} · reading its history…",
                    many(*bookmarks as usize, "bookmark", "bookmarks")
                ),
                Some(Bringing::Done { bookmarks, visits }) => format!(
                    "{} · {}",
                    many(*bookmarks as usize, "bookmark", "bookmarks"),
                    many(*visits as usize, "visit", "visits")
                ),
                Some(Bringing::Partly { bookmarks, why }) => format!(
                    "{} · history didn’t come over. {why}",
                    many(*bookmarks as usize, "bookmark", "bookmarks")
                ),
                Some(Bringing::Unmarked { visits, why }) => format!(
                    "{} · bookmarks didn’t come over. {why}",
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
                Some(Bringing::Bookmarks { .. } | Bringing::History { .. }) => end.push(
                    crate::shell::creature::at_work(RunState::Working(Turning::Going)),
                ),
                other => {
                    let again = other.is_some();
                    let profile = profile.id.clone();
                    end.push(
                        Button::new(("bring", n), if again { "Try again" } else { "Import" })
                            .on_press(act(cx, move |this, _, cx| {
                                this.bring_from(browser, profile.clone(), cx)
                            }))
                            .into_any_element(),
                    );
                }
            }
            rows.push(self.source_row(n, (name, icon, Sign::Page), about, end, None, cx));
        }
        let none = rows.is_empty();
        rows.extend(self.exported_row(cx));
        div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .children(rows)
            .when(none, |el| {
                el.child(
                    div()
                        .step(text::reading())
                        .text_center()
                        .text_color(look.ink.secondary)
                        .child("No other browser was found on this computer."),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(space::s8())
                    .pt(space::s8())
                    .child(
                        Button::new("bring-file", "Choose a bookmarks file…")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .sign(Sign::File)
                            .on_press(act(cx, |this, _, cx| this.bring_file(cx))),
                    )
                    .children(self.exported_way(cx)),
            )
            .into_any_element()
    }

    // Apps ----------------------------------------------------------------------

    pub(super) fn add_app(&mut self, title: String, url: String, cx: &mut Context<Self>) {
        let apps = &self.store.state.places.apps;
        let order = apps.iter().map(|a| a.order).max().unwrap_or(0) + 1;
        let app = zephium_core::product::App {
            id: ResourceId::generate(),
            title,
            url,
            order,
        };
        self.enqueue(Ask::Edit(Intent::SaveApp(app)));
        cx.notify();
    }

    fn turn_app(&mut self, name: String, url: String, cx: &mut Context<Self>) {
        let site = crate::media::site(&url);
        let apps = &self.store.state.places.apps;
        match apps.iter().find(|a| crate::media::site(&a.url) == site) {
            Some(app) => {
                let id = app.id;
                self.enqueue(Ask::Edit(Intent::RemoveApp(id)));
                cx.notify();
            }
            None => self.add_app(name, url, cx),
        }
    }

    /// A site that is not among those offered.
    fn add_written_app(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let words = input.read(cx).value().trim().to_owned();
        if words.is_empty() {
            return;
        }
        let url = if words.contains("://") {
            words
        } else {
            format!("https://{words}/")
        };
        let Some(site) = crate::media::site(&url).filter(|s| s.contains('.')) else {
            return self.notice("Write a site like example.com.", cx);
        };
        let name = crate::media::site_name(&url).unwrap_or(site);
        input.update(cx, |input, cx| input.set_value("", window, cx));
        if let Some(start) = &mut self.everyday.start {
            start.adding = false;
            start.offers.push((name.clone().into(), url.clone()));
        }
        self.add_app(name, url, cx);
        self.focus_place(window, cx);
    }

    fn site_input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some((input, _)) = self.everyday.start.as_ref().and_then(|s| s.site.as_ref()) {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("example.com"));
        let sub = cx.subscribe_in(&input, window, |this, input, e: &InputEvent, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.add_written_app(&input.clone(), w, cx);
            }
        });
        if let Some(start) = &mut self.everyday.start {
            start.site = Some((input.clone(), sub));
        }
        input
    }

    fn apps_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let input = self.site_input(window, cx);
        let Some(start) = &self.everyday.start else {
            return div().into_any_element();
        };
        let adding = start.adding;
        let apps = &self.store.state.places.apps;
        // Their own sites first, then the well known. A place in the grid is
        // kept, whatever is chosen.
        let mut offers: Vec<(SharedString, String)> = Vec::new();
        let own = start.offers.iter().cloned();
        let known = KNOWN.iter().map(|(n, u)| ((*n).into(), (*u).to_owned()));
        let kept = apps.iter().map(|a| (a.title.clone().into(), a.url.clone()));
        for (name, url) in own.chain(known).chain(kept) {
            let site = crate::media::site(&url);
            if offers.iter().all(|(_, u)| crate::media::site(u) != site) {
                offers.push((name, url));
            }
        }
        offers.truncate(OFFERED);
        let wide = (column() - space::s4() * 2.) / IN_A_LINE as f32;
        let place = |id: (&'static str, usize), tile: AppTile, name: SharedString, on: bool| {
            div()
                .id(id)
                .flex()
                .flex_col()
                .flex_none()
                .items_center()
                .gap(space::s8())
                .w(wide)
                .child(tile.large())
                .child(
                    div()
                        .max_w_full()
                        .px(space::s4())
                        .one_line()
                        .step(text::body())
                        .text_color(if on {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        })
                        .child(name),
                )
        };
        let tiles: Vec<_> = offers
            .into_iter()
            .enumerate()
            .map(|(n, (name, url))| {
                let site = crate::media::site(&url);
                let icon = match site
                    .as_ref()
                    .and_then(|site| self.board.borrow().media.site_icon(site))
                {
                    Some(icon) => AppIcon::drawn(icon),
                    None => AppIcon::Letter(name.clone()),
                };
                let on = apps.iter().any(|a| crate::media::site(&a.url) == site);
                let title = name.to_string();
                let tile = AppTile::new(("app", n), icon)
                    .name(name.clone())
                    .ticked(on)
                    .on_press(act(cx, move |this, _, cx| {
                        this.turn_app(title.clone(), url.clone(), cx)
                    }));
                place(("app-choice", n), tile, name, on)
            })
            .collect();
        let another = place(
            ("app-choice", OFFERED),
            AppTile::new("app-another", AppIcon::Sign(Sign::Add))
                .name("Add another site")
                .open(adding)
                .on_press(act(cx, |this, window, cx| {
                    let input = this.site_input(window, cx);
                    if let Some(start) = &mut this.everyday.start {
                        start.adding = !start.adding;
                        if start.adding {
                            input.update(cx, |input, cx| input.focus(window, cx));
                        }
                    }
                    cx.notify();
                })),
            "Another".into(),
            adding,
        );
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(space::s24())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_y(space::s24())
                    .children(tiles)
                    .child(another),
            )
            .when(adding, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s8())
                        .child(TextField::new(&input, "Site to add", size::kept() * 2.2))
                        .child(
                            Button::new("add-site", "Add")
                                .on_press(act(cx, move |this, window, cx| {
                                    this.add_written_app(&input, window, cx)
                                })),
                        ),
                )
            })
            .into_any_element()
    }

    /// One step, as far along the strip as it stands.
    fn render_step(
        &mut self,
        step: Step,
        alone: bool,
        way: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let off = step as usize as f32 - way;
        let body = match step {
            Step::Bring => self.bring_step(cx),
            Step::Apps => self.apps_step(window, cx),
            Step::Try => self.try_step(cx),
        };
        let name = if alone {
            "Import from another browser"
        } else {
            step.name()
        };
        let start = self.everyday.start.as_ref();
        let come = start.map_or(1., |s| s.greeting.come());
        let mark = (step == Step::Bring && !alone)
            .then(|| self.mark_slot())
            .flatten();
        let words = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(space::s12())
            .opacity(come)
            .child(
                div()
                    .id("start-name")
                    .role(gpui::Role::Heading)
                    .aria_label(name)
                    .step(text::display())
                    .child(name),
            )
            .child(
                div()
                    .max_w(size::ask() * 1.2)
                    .step(text::lead())
                    .text_color(look.ink.secondary)
                    .child(step.about()),
            );
        let head = div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(space::s24())
            .text_center()
            .children(mark)
            .child(words);
        let tall = window.viewport_size().height;
        div()
            .id(("start-step", step as usize))
            .absolute()
            .top(size::rim() + size::field_bar())
            .bottom(foot())
            .left(apart() * off)
            .w_full()
            // The eye's middle lies above the measured one.
            .pb(tall * 0.05)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .opacity(between(1. - off.abs(), SEEN, 1.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .max_h_full()
                    .w(column())
                    .max_w(gpui::relative(0.9))
                    .gap(space::s32() + space::s8())
                    .child(head)
                    .child(
                        div()
                            .id("start-body")
                            .min_h_0()
                            // Room for the edges and shadows of what is in it.
                            .p(space::s4())
                            .opacity(come)
                            .overflow_y_scroll()
                            .child(body),
                    ),
            )
            .into_any_element()
    }

    /// Where one is, and the way on and back. It stays where it is while the
    /// steps go by.
    fn start_foot(&self, way: f32, cx: &Context<Self>) -> Option<AnyElement> {
        let start = self.everyday.start.as_ref()?;
        let (step, alone) = (start.step, start.alone);
        let previous = self.everyday.view.as_ref().map(|v| v.bringing.as_ref());
        let busy = matches!(previous, Some(MigrationState::Bringing { .. }))
            || start
                .brought
                .iter()
                .any(|(_, s)| matches!(s, Bringing::Bookmarks { .. } | Bringing::History { .. }))
            || start.exported.as_ref().is_some_and(|e| e.is_coming());
        let some = matches!(previous, Some(MigrationState::Done(_)))
            || start.exported.as_ref().is_some_and(|e| e.is_here())
            || start.brought.iter().any(|(_, s)| {
                matches!(
                    s,
                    Bringing::Done { .. } | Bringing::Partly { .. } | Bringing::Unmarked { .. }
                )
            });
        let look = cx.look();
        let marks = (!alone).then(|| {
            div()
                .id("start-steps")
                .role(gpui::Role::Group)
                .aria_label(format!("Step {} of 3", step as usize + 1))
                .flex()
                .gap(space::s6())
                .children((0..Step::ALL.len()).map(|n| {
                    let near = (1. - (n as f32 - way).abs()).clamp(0., 1.);
                    div()
                        .h(size::dot())
                        .w(size::dot() + (space::s24() - size::dot()) * near)
                        .rounded(size::dot() / 2.)
                        .bg(look.ink.primary.opacity(0.18 + 0.82 * near))
                }))
        });
        let on = match (alone, step) {
            (true, _) => "Done",
            (_, Step::Bring) if !some => "Continue without",
            (_, Step::Try) => "Start",
            _ => "Continue",
        };
        let mut next = Button::new("start-on", on)
            .kind(
                if step == Step::Bring && matches!(previous, Some(MigrationState::Review(_))) {
                    ButtonKind::Bare
                } else {
                    ButtonKind::Main
                },
            )
            .size(ButtonSize::Large)
            .on_press(act(cx, move |this, window, cx| match (alone, step) {
                (true, _) => this.end_start(None, window, cx),
                (_, Step::Bring) => this.turn_start(Step::Apps, window, cx),
                (_, Step::Apps) => this.turn_start(Step::Try, window, cx),
                (_, Step::Try) => this.leave_for_the_field(false, window, cx),
            }));
        if busy {
            next = next.busy(Some(Turning::Going));
        }
        let back = (!alone && !busy).then(|| match step {
            Step::Bring => Button::new("start-skip", if some { "Finish" } else { "Not now" })
                .on_press(act(cx, |this, window, cx| {
                    if this.everyday.view.as_ref().is_some_and(|v| {
                        matches!(
                            v.bringing.as_ref(),
                            MigrationState::Available
                                | MigrationState::Review(_)
                                | MigrationState::Interrupted
                                | MigrationState::Open { .. }
                                | MigrationState::Failed { .. }
                        )
                    }) {
                        this.browse(Ask::Bring(MigrationAsk::NotNow), cx);
                    }
                    this.end_start(None, window, cx);
                })),
            Step::Apps => Button::new("start-back", "Back")
                .on_press(act(cx, |this, window, cx| {
                    this.turn_start(Step::Bring, window, cx)
                })),
            Step::Try => Button::new("start-back", "Back").on_press(act(cx, |this, window, cx| {
                this.turn_start(Step::Apps, window, cx)
            })),
        });
        let back = back.map(|b| b.kind(ButtonKind::Bare).size(ButtonSize::Large));
        Some(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w_full()
                .h(foot())
                .opacity(start.greeting.come())
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .w(column())
                        .max_w(gpui::relative(0.9))
                        .h(size::control_l())
                        .mt(space::s16())
                        .px(space::s4())
                        // The words of a bare button stand on the cards' edge.
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .relative()
                                .left(-space::s12())
                                .children(back),
                        )
                        .children(marks)
                        .child(div().flex().flex_1().justify_end().child(next)),
                )
                .into_any_element(),
        )
    }

    /// Over the whole window until it is done or skipped.
    pub(in crate::shell) fn render_start(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let now = cx.background_executor().now();
        let start = self.everyday.start.as_mut()?;
        let moving = start.way.step(now) | start.field.step(now) | start.greeting.step(now);
        if moving {
            window.request_animation_frame();
        }
        let (alone, way) = (start.alone, start.way.value());
        let look = cx.look();
        let mut steps = Vec::new();
        for step in Step::ALL {
            if (step as usize as f32 - way).abs() < 1. - SEEN {
                steps.push(self.render_step(step, alone, way, window, cx));
            }
        }
        let line = self.greeting_line(window, cx);
        let foot = self.start_foot(way, cx);
        let field = self.trial_field(way - 1., window, cx);
        let focus = self
            .places
            .hands
            .middle
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let chrome = self.chrome;
        let said = self.render_said(gpui::px(0.), cx);
        Some(
            div()
                .id("start")
                .role(gpui::Role::Region)
                .aria_label("Getting started")
                .key_context("Start")
                .track_focus(&focus)
                .absolute()
                .inset_0()
                .occlude()
                .overflow_hidden()
                .bg(look.tone.well)
                .text_color(look.ink.primary)
                .capture_key_down(cx.listener(|this, _, _, cx| {
                    if this.greeted(cx) {
                        cx.stop_propagation();
                    }
                }))
                .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                    if this.greeted(cx) {
                        cx.stop_propagation();
                    }
                }))
                .on_key_down(cx.listener(Self::trial_key))
                .children(steps)
                .children(line)
                .children(foot)
                .child(drag_area(
                    div()
                        .id("start-band")
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(size::rim() + size::field_bar()),
                    chrome,
                ))
                .children(field)
                .children(said)
                .into_any_element(),
        )
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// The start as a new person sees it open.
    pub fn open_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_start(Step::Bring, window, cx);
        self.greet(cx);
    }
    /// Chooses the first few well-known sites, as presses on them do.
    pub fn keep_known(&mut self, sites: usize, cx: &mut Context<Self>) {
        for (name, url) in KNOWN.iter().take(sites) {
            self.turn_app((*name).into(), (*url).into(), cx);
        }
    }
}

#[cfg(test)]
impl Shell {
    pub(in crate::shell) fn stage_upgrade(
        &mut self,
        state: MigrationState,
        open: bool,
        cx: &mut Context<Self>,
    ) {
        let mut view = self.store.link.latest();
        Arc::make_mut(&mut view).bringing = Arc::new(state);
        self.everyday.view = Some(view);
        let mut start = Start::new(Step::Bring, false);
        start.show_left = open;
        self.everyday.start = Some(start);
        cx.notify();
    }

    /// A step without asking this computer for its browsers.
    pub(in crate::shell) fn stage_start(&mut self, step: Step, cx: &mut Context<Self>) {
        self.everyday.start = Some(Start::new(step, false));
        cx.notify();
    }
}

#[test]
fn first_start_navigation_stays_in_the_window_and_waits_for_the_copy() -> anyhow::Result<()> {
    use gpui::{point, MouseDownEvent, MouseUpEvent, PlatformInput};
    use zephium_host::migration::MigrationPart;

    crate::shell::bench::run(|b| {
        let mut press = |step, state, next: bool| -> anyhow::Result<Option<Step>> {
            b.update(|s, _, cx| {
                let mut view = s.store.link.latest();
                Arc::make_mut(&mut view).bringing = Arc::new(state);
                s.everyday.view = Some(view);
                s.everyday.start = Some(Start::new(step, false));
                cx.notify();
            })?;
            b.cx.update_window(b.window, |_, w, cx| {
                w.draw(cx).clear(cx);
                let window = w.viewport_size();
                let left = (window.width - column()) / 2.;
                let inset = left + space::s24();
                let position = point(
                    if next { window.width - inset } else { inset },
                    window.height - foot() + space::s16() + size::control_l() / 2.,
                );
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
            })?;
            Ok(b.read(|s| s.everyday.start.as_ref().map(Start::step)))
        };
        let copying = MigrationState::Bringing {
            part: MigrationPart::CopyBytes,
            completed: 1,
            total: Some(2),
            can_cancel: true,
        };
        assert_eq!(
            press(Step::Bring, copying.clone(), false)?,
            Some(Step::Bring)
        );
        assert_eq!(press(Step::Bring, copying, true)?, Some(Step::Bring));
        assert_eq!(
            press(Step::Bring, MigrationState::Interrupted, true)?,
            Some(Step::Apps)
        );
        assert_eq!(
            press(Step::Apps, MigrationState::Done(Default::default()), false)?,
            Some(Step::Bring)
        );
        assert_eq!(press(Step::Bring, MigrationState::Available, false)?, None);
        // A late first-start snapshot must not send the person back into setup.
        b.update(|s, w, cx| {
            let mut frame = s.store.link.latest();
            let view = Arc::make_mut(&mut frame);
            let mut values = (*view.settings.value).clone();
            values.values.insert(
                Preference::FirstStart,
                PreferenceValue::Text("pending".into()),
            );
            view.settings = Arc::new(zephium_host::owner::State {
                revision: view.settings.revision,
                value: Arc::new(values),
                error: None,
            });
            view.bringing = Arc::new(MigrationState::NotNow);
            s.everyday.view = Some(frame);
            s.start_if_new(w, cx);
            assert!(!s.starting());
        })?;
        Ok(())
    })
}

#[test]
fn first_start_guidance_distinguishes_retry_from_a_completed_copy() {
    use zephium_core::ids::ProfileId;
    use zephium_host::migration::Migration;
    let current = ProfileId::generate();
    let other = ProfileId::generate();
    let (about, next) = Shell::import_status(&MigrationState::Interrupted, other, current).unwrap();
    assert!(matches!(next, ImportStatus::Bring("Try again")));
    assert!(about.contains("intact"));
    let report = Migration {
        pages: 1,
        notes: 0,
        bookmarks: 3,
        visits: 100_000,
        ..Default::default()
    };
    let (about, status) =
        Shell::import_status(&MigrationState::Review(report.clone()), other, current).unwrap();
    assert_eq!(about, "1 page · 0 notes · 3 bookmarks · 100,000 visits");
    assert!(matches!(
        status,
        ImportStatus::Summary {
            left: 0,
            guidance: None,
            ..
        }
    ));
    let state = MigrationState::Done(Migration {
        skipped_notes: 2,
        extensions_to_reinstall: 1,
        profiles: 1,
        ..report
    });
    let (
        _,
        ImportStatus::Summary {
            left,
            lines,
            guidance,
        },
    ) = Shell::import_status(&state, other, current).unwrap()
    else {
        panic!("a completed copy must not offer another import")
    };
    assert_eq!(left, 2);
    assert_eq!(lines[0], "2 notes from deleted profiles");
    assert!(lines[1].contains("Reinstall 1 extension"));
    assert!(!lines.iter().any(|s| s.contains("sign in again")));
    assert!(guidance.unwrap().contains("Profiles"));
    let stale = MigrationState::Done(Migration {
        reopen_for_changes: true,
        ..Default::default()
    });
    let (
        _,
        ImportStatus::Summary {
            guidance: Some(message),
            ..
        },
    ) = Shell::import_status(&stale, other, current).unwrap()
    else {
        panic!("a stale view must say how to refresh it")
    };
    assert!(message.contains("Reopen"));
}

#[test]
fn trying_again_asks_only_for_what_did_not_come_over() {
    let why = "Close the other browser and try again.";
    let partly = brought_outcome((true, true), Ok(5), Err(why));
    assert!(matches!(
        begins(Some(&partly)),
        Bringing::History { bookmarks: 5 }
    ));
    let unmarked = brought_outcome((true, true), Err(why), Ok(9));
    assert!(matches!(
        begins(Some(&unmarked)),
        Bringing::Bookmarks { visits: Some(9) }
    ));
    for was in [None, Some(&Bringing::Failed(why))] {
        assert!(matches!(begins(was), Bringing::Bookmarks { visits: None }));
    }
}

#[test]
fn a_part_that_could_not_be_read_is_never_counted_as_done() {
    let why = "Close the other browser and try again.";
    assert!(matches!(
        brought_outcome((true, true), Ok(5), Err(why)),
        Bringing::Partly { bookmarks: 5, .. }
    ));
    assert!(matches!(
        brought_outcome((true, true), Err(why), Ok(9)),
        Bringing::Unmarked { visits: 9, .. }
    ));
    assert!(matches!(
        brought_outcome((false, true), Err(why), Err(why)),
        Bringing::Failed(_)
    ));
    // A browser may have pages but no bookmarks, or the other way round.
    assert!(matches!(
        brought_outcome((false, true), Err(why), Ok(9)),
        Bringing::Done {
            bookmarks: 0,
            visits: 9
        }
    ));
    assert!(matches!(
        brought_outcome((true, false), Ok(5), Err(why)),
        Bringing::Done {
            bookmarks: 5,
            visits: 0
        }
    ));
}
