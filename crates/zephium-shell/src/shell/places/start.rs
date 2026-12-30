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
use zephium_core::ids::ProfileId;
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
            Self::Bring => "Bring what you have",
            Self::Apps => "Keep the sites you live in",
            Self::Try => "One field for everything",
        }
    }
    fn about(self) -> &'static str {
        match self {
            Self::Bring => "Choose what to bring now, or come back in Settings.",
            Self::Apps => "They stay at the side, one press away.",
            Self::Try => "Write where to go, what to find, or what you want done.",
        }
    }
}

/// Sites many people live in, whose marks Zephium carries.
const KNOWN: [(&str, &str); 13] = [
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Imported {
    Absent,
    Waiting,
    Added(u32),
    Skipped(u32),
    NoCount,
    Unconfirmed(&'static str),
}

impl Imported {
    fn settled(
        done: Result<(), &'static str>,
        before: u64,
        after: u64,
        count: Option<(u32, bool)>,
    ) -> Self {
        match (done, count.filter(|_| after == before + 1)) {
            (Err(why), _) => {
                Self::Unconfirmed(why.strip_suffix(" Nothing was changed.").unwrap_or(why))
            }
            (Ok(()), Some((n, false))) => Self::Added(n),
            (Ok(()), Some((n, true))) => Self::Skipped(n),
            (Ok(()), None) => Self::NoCount,
        }
    }

    fn bookmark_words(self) -> Option<String> {
        self.words("Bookmarks", "bookmark", "bookmarks")
    }

    fn words(self, name: &str, one: &str, many_name: &str) -> Option<String> {
        Some(match self {
            Self::Absent => return None,
            Self::Waiting => format!("Reading {}…", name.to_lowercase()),
            Self::Added(n) => format!("{} added", many(n as usize, one, many_name)),
            Self::Skipped(n) => {
                format!("{} added · some skipped", many(n as usize, one, many_name))
            }
            Self::NoCount => format!("{name} processed · details unavailable"),
            Self::Unconfirmed(why) => format!("{name} could not be confirmed. {why}"),
        })
    }
}

struct Bringing {
    bookmarks: Imported,
    history: Imported,
}

impl Bringing {
    fn new(bookmarks: bool, history: bool) -> Self {
        let part = |available| {
            if available {
                Imported::Waiting
            } else {
                Imported::Absent
            }
        };
        Self {
            bookmarks: part(bookmarks),
            history: part(history),
        }
    }

    fn busy(&self) -> bool {
        self.bookmarks == Imported::Waiting || self.history == Imported::Waiting
    }

    fn saved(&self) -> bool {
        [self.bookmarks, self.history].iter().any(|part| {
            matches!(
                part,
                Imported::Added(_) | Imported::Skipped(_) | Imported::NoCount
            )
        })
    }

    fn retry_label(&self) -> Option<&'static str> {
        match (self.bookmarks, self.history) {
            (Imported::Unconfirmed(_), Imported::Unconfirmed(_)) => Some("Try again"),
            (Imported::Unconfirmed(_), _) => Some("Retry bookmarks"),
            (_, Imported::Unconfirmed(_)) => Some("Retry history"),
            _ => None,
        }
    }

    fn retry(&mut self) {
        for part in [&mut self.bookmarks, &mut self.history] {
            if matches!(part, Imported::Unconfirmed(_)) {
                *part = Imported::Waiting;
            }
        }
    }

    fn next(&self, browser: Browser, profile: &str) -> Option<Ask> {
        if self.bookmarks == Imported::Waiting {
            Some(Ask::Bookmarks(BookmarkAsk::Browser {
                browser,
                profile: profile.into(),
            }))
        } else if self.history == Imported::Waiting {
            Some(Ask::History(HistoryAsk::Browser {
                browser,
                profile: profile.into(),
            }))
        } else {
            None
        }
    }

    fn about(&self) -> String {
        if let (Imported::Unconfirmed(a), Imported::Unconfirmed(b)) = (self.bookmarks, self.history)
            && a == b
        {
            return format!("Bookmarks and history could not be confirmed. {a}");
        }
        let bookmarks = self.bookmarks.bookmark_words();
        let history = if self.bookmarks == Imported::Waiting {
            None
        } else {
            self.history.words("History", "visit", "visits")
        };
        [bookmarks, history]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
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
    profiles: HashMap<Browser, String>,
    sheet: ResourceId,
    brought: HashMap<(Browser, String), Bringing>,
    /// Sites to offer, with their address: pinned elsewhere, or seen often.
    offers: Vec<(SharedString, String)>,
    site: Option<(Entity<InputState>, gpui::Subscription)>,
    /// The line for a site that is not among them is open.
    adding: bool,
    /// The browsers' own icons, or nothing where the system has none.
    icons: HashMap<Browser, Option<Arc<RenderImage>>>,
    /// What they had in another launcher, once they want it.
    pub(super) exported: Option<super::start_launcher::Exported>,
    pub(super) greeting: super::start_mark::Greeting,
    pub(super) field: super::start_field::Trial,
}

impl Start {
    fn selected(&self, source: &zephium_host::bookmarks::Source) -> usize {
        source
            .profiles
            .iter()
            .position(|p| self.profiles.get(&source.browser) == Some(&p.id))
            .unwrap_or(0)
    }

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
            sheet: ResourceId::generate(),
            brought: HashMap::new(),
            offers: Vec::new(),
            site: None,
            adding: false,
            icons: HashMap::new(),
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

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn checked_import(
        &self,
        browser: Browser,
        id: &str,
    ) -> Option<(String, Option<&'static str>)> {
        let state = self
            .everyday
            .start
            .as_ref()?
            .brought
            .get(&(browser, id.into()))?;
        (!state.busy()).then(|| (state.about(), state.retry_label()))
    }

    fn import_sheet(&self) -> Option<(ResourceId, ProfileId)> {
        Some((
            self.everyday.start.as_ref()?.sheet,
            self.store.scope().0.profile,
        ))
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
    fn read_app_icons(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.everyday.view else {
            return;
        };
        let Some(start) = &mut self.everyday.start else {
            return;
        };
        let wanted: Vec<Browser> = view
            .bookmarks
            .value
            .sources
            .iter()
            .map(|s| s.browser)
            .filter(|b| !start.icons.contains_key(b))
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
                if let Some(start) = &mut this.everyday.start {
                    start.icons.extend(icons);
                    cx.notify();
                }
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

    pub fn bring_from(&mut self, browser: Browser, profile: String, cx: &mut Context<Self>) {
        let Some(start) = &mut self.everyday.start else {
            return;
        };
        let Some(source) = self.everyday.view.as_ref().and_then(|view| {
            view.bookmarks
                .value
                .sources
                .iter()
                .find(|s| s.browser == browser && !s.needs_permission)
        }) else {
            return;
        };
        let Some(source) = source
            .profiles
            .get(start.selected(source))
            .filter(|p| p.id == profile && (p.bookmarks || p.history))
        else {
            return;
        };
        let key = (browser, profile);
        if let Some(state) = start.brought.get_mut(&key) {
            if state.busy() || state.retry_label().is_none() {
                return;
            }
            state.retry();
        } else {
            start
                .brought
                .insert(key.clone(), Bringing::new(source.bookmarks, source.history));
        }
        self.bring_next(key, cx);
    }

    fn bring_next(&mut self, key: (Browser, String), cx: &mut Context<Self>) {
        let Some(start) = &self.everyday.start else {
            return;
        };
        let Some(ask) = start.brought.get(&key).and_then(|s| s.next(key.0, &key.1)) else {
            return;
        };
        let sheet = (start.sheet, self.store.scope().0.profile);
        let suggest_apps = !start.alone;
        let bookmarks = matches!(ask, Ask::Bookmarks(_));
        let feeds = self.store.link.feeds();
        let before = if bookmarks {
            feeds.bookmarks.borrow().revision
        } else {
            feeds.history.borrow().revision
        };
        cx.notify();
        self.browse_then(
            ask,
            move |this, done, cx| {
                if this.import_sheet() != Some(sheet) {
                    return;
                }
                let Some(state) = this
                    .everyday
                    .start
                    .as_mut()
                    .and_then(|s| s.brought.get_mut(&key))
                else {
                    return;
                };
                let Some(view) = &this.everyday.view else {
                    return;
                };
                if bookmarks {
                    let list = view.bookmarks.value.clone();
                    state.bookmarks =
                        Imported::settled(done, before, view.bookmarks.revision, list.imported);
                    if suggest_apps
                        && matches!(state.bookmarks, Imported::Added(_) | Imported::Skipped(_))
                    {
                        this.offer_sites(
                            list.pinned.iter().map(|e| (e.title.clone(), e.url.clone())),
                        );
                    }
                    this.bring_next(key, cx);
                } else {
                    state.history = Imported::settled(
                        done,
                        before,
                        view.history.revision,
                        view.history.value.imported.map(|n| (n, false)),
                    );
                    if suggest_apps && matches!(state.history, Imported::Added(_)) {
                        this.offer_often_seen(sheet, cx);
                    }
                }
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
    fn offer_often_seen(&mut self, sheet: (ResourceId, ProfileId), cx: &mut Context<Self>) {
        let before = self.store.link.feeds().history.borrow().revision;
        self.browse_then(
            Ask::History(HistoryAsk::Find(Default::default())),
            move |this, done, cx| {
                if done.is_err() || this.import_sheet() != Some(sheet) {
                    return;
                }
                let Some(view) = this.everyday.view.as_ref() else {
                    return;
                };
                if view.history.revision != before + 1 {
                    return;
                }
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

    fn bring_file(&mut self, sheet: (ResourceId, ProfileId), cx: &mut Context<Self>) {
        if self.import_sheet() != Some(sheet) {
            return;
        }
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
            let _ = this.update(cx, |this, cx| this.bring_chosen_file(sheet, path, cx));
        })
        .detach();
    }

    fn bring_chosen_file(
        &mut self,
        sheet: (ResourceId, ProfileId),
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        if self.import_sheet() != Some(sheet) {
            return;
        }
        let before = self.store.link.feeds().bookmarks.borrow().revision;
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Html(path)),
            move |this, done, cx| {
                if this.import_sheet() != Some(sheet) {
                    return;
                }
                let Some(view) = &this.everyday.view else {
                    return;
                };
                let list = &view.bookmarks;
                let result = Imported::settled(done, before, list.revision, list.value.imported);
                let sign = if matches!(result, Imported::Added(_)) {
                    Sign::Bookmark
                } else {
                    Sign::Warning
                };
                if let Some(words) = result.bookmark_words() {
                    this.say(sign, words, None, cx);
                }
            },
            cx,
        );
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
                    vec![ask("confirm-before", "Bring", MigrationAsk::Bring)]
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
                "Review your profiles before bringing them over.".to_owned(),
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
        let sheet = (start.sheet, self.store.scope().0.profile);
        let mut rows: Vec<AnyElement> = self.before_row(cx).into_iter().collect();
        for (n, source) in sources.iter().enumerate() {
            let browser = source.browser;
            let name = browser.name();
            let icon = start.icons.get(&browser).cloned().flatten();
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
            let at = start.selected(source);
            let Some(profile) = source.profiles.get(at) else {
                continue;
            };
            let state = start.brought.get(&(browser, profile.id.clone()));
            let mut end = Vec::new();
            let busy = state.is_some_and(Bringing::busy);
            let about = match state {
                None => match (profile.bookmarks, profile.history) {
                    (true, true) => "Bookmarks and history".to_owned(),
                    (true, false) => "Bookmarks".to_owned(),
                    (false, true) => "History".to_owned(),
                    (false, false) => "No bookmarks or history".to_owned(),
                },
                Some(state) => state.about(),
            };
            if source.profiles.len() > 1 && !busy {
                let items = source
                    .profiles
                    .iter()
                    .enumerate()
                    .map(|(p, profile)| {
                        let id = profile.id.clone();
                        let item =
                            MenuItem::new(("their-profile", n * 100 + p), profile.name.clone())
                                .on_press(act(cx, move |this, _, cx| {
                                    if this.import_sheet() == Some(sheet)
                                        && let Some(start) = &mut this.everyday.start
                                    {
                                        start.profiles.insert(browser, id.clone());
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
            let retry = state.and_then(Bringing::retry_label);
            match state {
                None if !profile.bookmarks && !profile.history => {}
                Some(_) if busy => end.push(crate::shell::creature::at_work(RunState::Working(
                    Turning::Going,
                ))),
                Some(s) if retry.is_none() && s.saved() => {
                    let (sign, color) =
                        if matches!(s.bookmarks, Imported::Skipped(_) | Imported::NoCount)
                            || s.history == Imported::NoCount
                        {
                            (Sign::Warning, look.status.wait.text)
                        } else {
                            (Sign::Tick, look.status.good.text)
                        };
                    end.push(
                        Glyph::new(sign)
                            .size(size::icon_m())
                            .color(color)
                            .into_any_element(),
                    );
                }
                _ => {
                    let profile = profile.id.clone();
                    end.push(
                        Button::new(("bring", n), retry.unwrap_or("Bring"))
                            .on_press(act(cx, move |this, _, cx| {
                                if this.import_sheet() == Some(sheet) {
                                    this.bring_from(browser, profile.clone(), cx);
                                }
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
                            .on_press(act(cx, move |this, _, cx| this.bring_file(sheet, cx))),
                    )
                    .children(self.exported_way(cx)),
            )
            .into_any_element()
    }

    // Apps ----------------------------------------------------------------------

    fn add_app(&mut self, title: String, url: String, cx: &mut Context<Self>) {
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
            "Bring what you have"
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
            || start.brought.values().any(Bringing::busy)
            || start.exported.as_ref().is_some_and(|e| e.is_coming());
        let some = matches!(previous, Some(MigrationState::Done(_)))
            || start.brought.values().any(Bringing::saved)
            || start.exported.as_ref().is_some_and(|e| e.is_here());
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

#[test]
fn retry_skips_the_category_already_saved() {
    let browser = Browser::Chrome;
    let mut batch = Bringing::new(true, true);
    batch.bookmarks = Imported::settled(Ok(()), 10, 11, Some((5, true)));
    batch.history = Imported::settled(Err("Close the other browser."), 17, 18, Some((99, false)));
    assert_eq!(batch.retry_label(), Some("Retry history"));
    assert_eq!(
        batch.about(),
        "5 bookmarks added · some skipped · History could not be confirmed. Close the other browser."
    );
    batch.retry();
    let Some(Ask::History(HistoryAsk::Browser { profile, .. })) = batch.next(browser, "One") else {
        panic!("expected only a history retry")
    };
    assert_eq!(profile, "One");
    batch.history = Imported::settled(Ok(()), 18, 19, Some((4, false)));
    assert_eq!(
        batch.about(),
        "5 bookmarks added · some skipped · 4 visits added"
    );
    assert!(batch.next(browser, "One").is_none());

    let mut batch = Bringing::new(true, true);
    batch.bookmarks = Imported::settled(Err("Unavailable."), 11, 11, None);
    batch.history = Imported::settled(Ok(()), 18, 19, Some((4, false)));
    assert_eq!(batch.retry_label(), Some("Retry bookmarks"));
    batch.retry();
    assert!(matches!(
        batch.next(browser, "One"),
        Some(Ask::Bookmarks(BookmarkAsk::Browser { .. }))
    ));
    batch.bookmarks = Imported::settled(Ok(()), 11, 12, Some((0, false)));
    assert!(batch.next(browser, "One").is_none());
    assert_eq!(batch.about(), "0 bookmarks added · 4 visits added");
}

#[test]
fn failed_settlement_does_not_claim_nothing_changed() {
    let batch = Bringing {
        bookmarks: Imported::Absent,
        history: Imported::settled(
            Err("Zephium is closing. Nothing was changed."),
            3,
            4,
            Some((99, false)),
        ),
    };
    assert_eq!(
        batch.about(),
        "History could not be confirmed. Zephium is closing."
    );
    assert!(!batch.saved());
    assert_eq!(batch.retry_label(), Some("Retry history"));
}

#[test]
fn absent_categories_are_never_requested() {
    let batch = Bringing::new(false, false);
    assert!(batch.next(Browser::Chrome, "One").is_none());
    assert!(!batch.saved());
    assert!(!batch.busy());
}

#[test]
fn history_alone_never_claims_another_imports_count() {
    let mut batch = Bringing::new(false, true);
    assert!(matches!(
        batch.next(Browser::Chrome, "Two"),
        Some(Ask::History(_))
    ));
    batch.history = Imported::settled(Ok(()), 3, 5, Some((45, false)));
    batch.retry();
    assert_eq!(batch.about(), "History processed · details unavailable");
    assert!(batch.next(Browser::Chrome, "Two").is_none());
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
fn a_late_bookmarks_file_cannot_follow_a_sheet_or_profile_change() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let export = |name: &str| -> std::io::Result<std::path::PathBuf> {
        let path = dir.path().join(format!("{name}.html"));
        std::fs::write(
            &path,
            format!(r#"<DL><DT><A HREF="https://{name}.example/">Field notes</A></DL>"#),
        )?;
        Ok(path)
    };
    let old = export("previous")?;
    let other = export("other")?;
    let selected = export("selected")?;
    crate::shell::bench::run(|b| {
        b.update(|s, _, cx| {
            s.everyday.start = Some(Start::new(Step::Bring, true));
            let earlier = s.import_sheet().unwrap();
            s.everyday.start = Some(Start::new(Step::Bring, true));
            let here = s.import_sheet().unwrap();
            s.bring_chosen_file(earlier, old, cx);
            s.bring_chosen_file((here.0, ProfileId::generate()), other, cx);
            s.bring_chosen_file(here, selected, cx);
            s.browse(
                Ask::Bookmarks(BookmarkAsk::Search("Field notes".into())),
                cx,
            );
        })?;
        b.settle(
            |_| true,
            |s| s.store.link.latest().bookmarks.value.query == "Field notes",
        )?;
        let view = b.read(|s| s.store.link.latest());
        let rows = &view.bookmarks.value.rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].url.as_deref(), Some("https://selected.example/"));
        Ok(())
    })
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
fn a_part_that_could_not_be_read_is_never_counted_as_done() {
    let why = "Close the other browser and try again.";
    for (has_bookmarks, has_history, marks, visits, retry) in [
        (true, true, Ok(5), Err(why), Some("Retry history")),
        (true, true, Err(why), Ok(9), Some("Retry bookmarks")),
        (false, true, Err(why), Err(why), Some("Retry history")),
        (false, true, Err(why), Ok(9), None),
        (true, false, Ok(5), Err(why), None),
    ] {
        let mut batch = Bringing::new(has_bookmarks, has_history);
        if has_bookmarks {
            batch.bookmarks =
                Imported::settled(marks.map(|_| ()), 0, 1, marks.ok().map(|n| (n, false)));
        }
        if has_history {
            batch.history =
                Imported::settled(visits.map(|_| ()), 0, 1, visits.ok().map(|n| (n, false)));
        }
        assert!(!batch.busy());
        assert_eq!(batch.retry_label(), retry);
        assert_eq!(batch.saved(), marks.is_ok() || visits.is_ok());
        assert_eq!(batch.about().contains("5 bookmarks added"), marks.is_ok());
        assert_eq!(batch.about().contains("9 visits added"), visits.is_ok());
    }
}
