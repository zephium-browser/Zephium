//! Everything the app can do, as the launcher finds it: by the names it has in
//! Settings and by the words a person would really type. What is on or off
//! shows that, and is changed where it stands.

use std::sync::Arc;

use zephium_core::blocker::BlockerSite;
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_core::product::SpaceId;
use zephium_core::search::SearchEngine;
use zephium_find::{Named, Thing, What};
use zephium_host::history::HistoryAsk;
use zephium_host::settings::Settings;
use zephium_host::sites::SiteAsk;
use zephium_ui::recipe::Light;
use zephium_ui::sign::Sign;

use crate::shell::places::keys::KNOWN;
use crate::shell::places::settings::themes;
pub use crate::shell::places::SettingsGroup as Group;

/// How things stand, for commands that show it.
#[derive(Clone)]
pub struct Here {
    pub settings: Arc<Settings>,
    /// Ads and trackers are blocked, but for these sites.
    pub blocking: bool,
    pub paused: Arc<[BlockerSite]>,
    pub space: Option<SpaceId>,
    /// The address of the page in front of the last window.
    pub page: Option<String>,
    /// The note that is open in the last window.
    pub note: Option<(zephium_core::product::ResourceId, String)>,
    /// The minutes that are left of a focus round, and whether it rests.
    pub focus: Option<(i64, bool)>,
}

/// How a command stands now.
#[derive(Clone, Debug, PartialEq)]
pub enum Stand {
    /// It is only done.
    None,
    On(bool),
    /// One of several, by its name.
    Is(String),
    /// A round that runs, with its minutes.
    Left(i64, bool),
}

/// What a command comes down to.
#[derive(Clone)]
pub enum Change {
    Set(Vec<(P, V)>),
    Site(SiteAsk),
    /// Takes the history since then, in seconds before now.
    Clear(i64),
    /// Brings back what was taken last.
    Restore,
    Focus(Round),
    /// A command of a window, by its name in the keymap.
    Window(&'static str),
    Settings(Group),
    Computer(fn() -> bool),
    Pane(&'static str),
    /// Shows what was copied.
    Copied,
    /// Throws all of that away.
    ClearCopied,
    /// A command of the windows has no keys of its own any more.
    NoKeys(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    Start,
    /// It rests, or goes on.
    Rest,
    End,
}

#[derive(Clone, Copy)]
enum Does {
    Look(Light),
    /// Settings that are on or off together.
    Switch(&'static [P]),
    /// One of several values.
    Value(P),
    Map,
    Sidebar,
    Block,
    BlockHere,
    Focus,
    FocusEnd,
    Clear(i64),
    Settings(Group),
    Computer(fn() -> bool),
    Copied,
    ClearCopied,
    /// A place of the launcher.
    NewTask,
}

struct Own {
    id: &'static str,
    name: &'static str,
    sign: Sign,
    does: Does,
    also: &'static [&'static str],
}

const fn own(
    id: &'static str,
    name: &'static str,
    sign: Sign,
    does: Does,
    also: &'static [&'static str],
) -> Own {
    Own {
        id,
        name,
        sign,
        does,
        also,
    }
}

const HOUR: i64 = 3600;

const OWN: &[Own] = &[
    own(
        "block.here",
        "Block ads on this page",
        Sign::Shield,
        Does::BlockHere,
        &[
            "ad blocker here",
            "blocker on this page",
            "ads on this site",
            "allow ads here",
        ],
    ),
    own(
        "block.all",
        "Block ads and trackers",
        Sign::Shield,
        Does::Block,
        &[
            "ad blocker",
            "adblock",
            "tracker blocking",
            "adverts",
            "blocking",
        ],
    ),
    own(
        "look.dark",
        "Dark mode",
        Sign::Moon,
        Does::Look(Light::Dark),
        &["night mode", "dark theme", "dark appearance", "black"],
    ),
    own(
        "look.light",
        "Light mode",
        Sign::Today,
        Does::Look(Light::Light),
        &[
            "day mode",
            "light theme",
            "light appearance",
            "bright",
            "white",
        ],
    ),
    own(
        "look.system",
        "Look like the system",
        Sign::Monitor,
        Does::Look(Light::System),
        &["automatic appearance", "system theme", "auto dark mode"],
    ),
    own(
        "focus",
        "Focus",
        Sign::Clock,
        Does::Focus,
        &[
            "focus round",
            "pomodoro",
            "deep work",
            "concentrate",
            "timer",
            "do not disturb",
            "pause focus",
        ],
    ),
    own(
        "focus.end",
        "End the focus round",
        Sign::Stop,
        Does::FocusEnd,
        &["stop focus", "stop the timer", "finish focus"],
    ),
    own(
        "clear.hour",
        "Clear the last hour",
        Sign::Delete,
        Does::Clear(HOUR),
        &[
            "delete history",
            "clear history",
            "forget the last hour",
            "erase history",
            "remove history",
        ],
    ),
    own(
        "clear.day",
        "Clear the last day",
        Sign::Delete,
        Does::Clear(24 * HOUR),
        &[
            "clear today",
            "delete history of today",
            "forget today",
            "clear history",
        ],
    ),
    own(
        "copied",
        "Clipboard",
        Sign::Copy,
        Does::Copied,
        &[
            "clipboard history",
            "what i copied",
            "copied",
            "paste",
            "copy history",
        ],
    ),
    own(
        "copied.clear",
        "Clear the clipboard history",
        Sign::Delete,
        Does::ClearCopied,
        &["delete what i copied", "forget what i copied"],
    ),
    own(
        "task.new",
        "New task",
        Sign::Task,
        Does::NewTask,
        &["add a task", "new to do", "create task"],
    ),
    own(
        "agent",
        "Let the agent work",
        Sign::Agent,
        Does::Switch(&[P::Agents, P::Work]),
        &["assistant", "ai"],
    ),
    own(
        "engine",
        "Search engine",
        Sign::Page,
        Does::Value(P::Engine),
        &[
            "search with",
            "default search",
            "google",
            "duckduckgo",
            "bing",
        ],
    ),
    own(
        "map",
        "Show results on a map",
        Sign::Canvas,
        Does::Map,
        &["results open as", "search map", "results as a list"],
    ),
    own(
        "suggest.web",
        "Suggest searches",
        Sign::Search,
        Does::Switch(&[P::Suggestions]),
        &["search suggestions", "autocomplete"],
    ),
    own(
        "suggest.history",
        "Suggest from your history",
        Sign::Clock,
        Does::Switch(&[P::History]),
        &["history suggestions"],
    ),
    own(
        "rates",
        "Keep exchange rates fresh",
        Sign::Money,
        Does::Switch(&[P::CurrencyRates]),
        &["currency rates", "currencies"],
    ),
    own(
        "motion",
        "Less movement",
        Sign::Wind,
        Does::Switch(&[P::Motion]),
        &["reduce motion", "animations"],
    ),
    own(
        "sidebar.shown",
        "Show the sidebar",
        Sign::Sidebar,
        Does::Sidebar,
        &["hide the sidebar", "side bar"],
    ),
    own(
        "zoom",
        "Page size",
        Sign::Unfold,
        Does::Value(P::Zoom),
        &["zoom", "default zoom", "text size"],
    ),
    own(
        "spelling",
        "Check spelling",
        Sign::Rename,
        Does::Switch(&[P::Spelling]),
        &["spell check", "spellchecker", "typos"],
    ),
    own(
        "open.switch",
        "Switch to an open page",
        Sign::Open,
        Does::Switch(&[P::SwitchOpen]),
        &["reuse open pages", "no duplicate pages"],
    ),
    own(
        "pip",
        "Picture in picture",
        Sign::Pip,
        Does::Switch(&[P::Pip]),
        &["pip", "small video", "floating video"],
    ),
    own(
        "sleep",
        "Let unused pages sleep",
        Sign::CloudMoon,
        Does::Switch(&[P::Sleep]),
        &["save memory", "tab sleep", "suspend pages"],
    ),
    own(
        "sleep.after",
        "Unused pages sleep after",
        Sign::Clock,
        Does::Value(P::After),
        &["sleep time", "tab sleep time"],
    ),
    own(
        "passwords.offer",
        "Offer to save passwords",
        Sign::Key,
        Does::Switch(&[P::KeepPasswords]),
        &["password saving", "remember passwords"],
    ),
    own(
        "speak",
        "Speak answers",
        Sign::Speak,
        Does::Switch(&[P::SpeakAnswers]),
        &["read answers aloud", "voice answers"],
    ),
    own(
        "updates",
        "Look for updates",
        Sign::Rocket,
        Does::Switch(&[P::Updates]),
        &["automatic updates", "auto update"],
    ),
    own(
        "settings.look",
        "Look settings",
        Sign::Palette,
        Does::Settings(Group::Look),
        &["themes", "appearance", "colours", "colors", "accent"],
    ),
    own(
        "settings.keys",
        "Shortcut settings",
        Sign::Keyboard,
        Does::Settings(Group::Keys),
        &["keyboard shortcuts", "hotkeys", "keys"],
    ),
    own(
        "settings.search",
        "Search settings",
        Sign::Search,
        Does::Settings(Group::Search),
        &["search keys", "site search"],
    ),
    own(
        "settings.sites",
        "Site settings",
        Sign::Page,
        Does::Settings(Group::Sites),
        &[
            "permissions",
            "camera access",
            "microphone access",
            "location access",
        ],
    ),
    own(
        "settings.privacy",
        "Privacy settings",
        Sign::Shield,
        Does::Settings(Group::Privacy),
        &[
            "clear cookies",
            "delete cookies",
            "clear cache",
            "browsing data",
        ],
    ),
    own(
        "settings.passwords",
        "Password settings",
        Sign::Key,
        Does::Settings(Group::Passwords),
        &["passwords", "logins", "saved passwords"],
    ),
    own(
        "settings.extensions",
        "Extension settings",
        Sign::Extensions,
        Does::Settings(Group::Extensions),
        &["extensions", "add-ons", "plugins"],
    ),
    own(
        "settings.agent",
        "Agent settings",
        Sign::Agent,
        Does::Settings(Group::Agent),
        &["models", "assistant settings"],
    ),
    own(
        "settings.connections",
        "Connection settings",
        Sign::Link,
        Does::Settings(Group::Connections),
        &["integrations", "connected apps"],
    ),
    own(
        "settings.account",
        "Account settings",
        Sign::Person,
        Does::Settings(Group::Account),
        &["profiles", "sign in", "sync"],
    ),
    own(
        "settings.about",
        "About Zephium",
        Sign::Info,
        Does::Settings(Group::About),
        &["version", "check for updates"],
    ),
    own(
        "computer.lock",
        "Lock the screen",
        Sign::Lock,
        Does::Computer(crate::outside::lock),
        &["lock computer", "lock mac", "lock"],
    ),
    own(
        "computer.sleep",
        "Put the computer to sleep",
        Sign::Moon,
        Does::Computer(crate::outside::sleep),
        &["sleep", "suspend", "standby"],
    ),
    own(
        "computer.dark",
        "Turn the display off",
        Sign::Monitor,
        Does::Computer(crate::outside::display_off),
        &["screen off", "sleep display", "display off"],
    ),
];

/// What a window's own command is called where no window is seen, and what
/// else people say for it. The rest keep the names they have in Settings.
type Said = (&'static str, &'static str, Sign, &'static [&'static str]);
const SAID: &[Said] = &[
    (
        "tab.new",
        "New page",
        Sign::Add,
        &["new tab", "new card", "open a page"],
    ),
    (
        "tab.reopen",
        "Reopen closed page",
        Sign::Reload,
        &["undo close", "reopen tab", "restore page"],
    ),
    ("tab.next", "", Sign::Next, &["next tab"]),
    ("tab.previous", "", Sign::Previous, &["previous tab"]),
    ("nav.back", "Go back", Sign::Back, &["previous page"]),
    ("nav.forward", "Go forward", Sign::Forward, &[]),
    ("nav.reload", "Reload the page", Sign::Reload, &["refresh"]),
    (
        "nav.hardReload",
        "",
        Sign::Reload,
        &["hard refresh", "clear the page’s cache"],
    ),
    ("nav.stop", "", Sign::Close, &[]),
    ("nav.home", "", Sign::Home, &["home page"]),
    (
        "find.show",
        "",
        Sign::Search,
        &["search in page", "find words"],
    ),
    (
        "page.reader",
        "Read without distractions",
        Sign::Book,
        &["reader mode", "reading view"],
    ),
    (
        "page.captureTask",
        "Make a task of the page",
        Sign::Task,
        &["capture a task"],
    ),
    (
        "page.clipNote",
        "",
        Sign::Note,
        &["clip to notes", "save quote"],
    ),
    (
        "note.picture",
        "",
        Sign::Picture,
        &["screenshot to notes", "clip page"],
    ),
    (
        "split.choose",
        "",
        Sign::Split,
        &["split view", "side by side"],
    ),
    (
        "page.copyLink",
        "Copy the page’s link",
        Sign::Link,
        &["copy address", "copy url"],
    ),
    (
        "page.save",
        "Save the page",
        Sign::Download,
        &["download page"],
    ),
    (
        "page.print",
        "Print the page",
        Sign::Print,
        &["save as pdf"],
    ),
    ("page.viewSource", "", Sign::Code, &["html", "source code"]),
    (
        "page.devtools",
        "",
        Sign::Code,
        &["developer tools", "devtools", "console"],
    ),
    (
        "bookmark.add",
        "",
        Sign::Bookmark,
        &["add bookmark", "save bookmark", "favourite", "favorite"],
    ),
    (
        "window.fullscreen",
        "",
        Sign::Whole,
        &["fullscreen", "enter full screen"],
    ),
    (
        "window.newPrivate",
        "",
        Sign::Private,
        &[
            "incognito",
            "private browsing",
            "inprivate",
            "secret window",
        ],
    ),
    (
        "zoom.in",
        "Make the page larger",
        Sign::Add,
        &["zoom in", "larger"],
    ),
    (
        "zoom.out",
        "Make the page smaller",
        Sign::Minus,
        &["zoom out", "smaller"],
    ),
    (
        "zoom.reset",
        "Usual page size",
        Sign::Unfold,
        &["reset zoom", "actual size"],
    ),
    ("tool.notes", "", Sign::Note, &["my notes", "notebook"]),
    ("note.new", "", Sign::Note, &["write a note", "create note"]),
    (
        "tool.tasks",
        "",
        Sign::Task,
        &["to do", "todo", "reminders"],
    ),
    (
        "tool.time",
        "",
        Sign::Clock,
        &["calendar", "schedule", "screen time"],
    ),
    (
        "tool.ai",
        "",
        Sign::Agent,
        &["agent", "assistant", "chat", "ai"],
    ),
    (
        "tool.history",
        "",
        Sign::Clock,
        &["visited pages", "where i was"],
    ),
    (
        "tool.bookmarks",
        "",
        Sign::Bookmark,
        &["favourites", "favorites", "saved pages"],
    ),
    ("tool.downloads", "", Sign::Download, &["downloaded files"]),
    (
        "browser.settings",
        "Zephium settings",
        Sign::Settings,
        &["settings", "preferences", "options"],
    ),
];

/// Only with a page in front do these mean anything.
pub fn needs_page(id: &str) -> bool {
    [
        "page.",
        "find.",
        "nav.",
        "zoom.",
        "split.",
        "bookmark.",
        "note.picture",
    ]
    .iter()
    .any(|kind| id.starts_with(kind))
        && id != "nav.home"
}

fn site(url: &str) -> Option<BlockerSite> {
    BlockerSite::from_url(url)
}

fn on(here: &Here, all: &[P]) -> bool {
    all.iter().all(|p| here.settings.enabled(*p))
}

fn text(here: &Here, p: P) -> String {
    match here.settings.value(p) {
        V::Text(text) => text,
        V::Number(n) => n.to_string(),
        V::Switch(on) => on.to_string(),
    }
}

fn look(here: &Here) -> Light {
    themes::appearance(&here.settings, here.space)
}

/// What one of several values is called.
fn called(p: P, value: &str) -> String {
    match p {
        P::Engine => SearchEngine::from_id(value)
            .map_or("", SearchEngine::name)
            .to_owned(),
        P::Zoom => format!("{value}%"),
        P::After => format!("{value} minutes"),
        _ => value.to_owned(),
    }
}

fn values(here: &Here, p: P) -> Vec<String> {
    match p {
        P::Engine => {
            let own = !text(here, P::CustomSearch).is_empty();
            let mut all = vec!["google", "duckduckgo", "bing", "brave"];
            all.extend(own.then_some("custom"));
            all.into_iter().map(Into::into).collect()
        }
        P::Zoom => zephium_core::zoom::DEFAULTS.map(|n| n.to_string()).to_vec(),
        P::After => [5, 15, 30, 60].map(|n: u8| n.to_string()).to_vec(),
        _ => Vec::new(),
    }
}

fn find(id: &str) -> Option<&'static Own> {
    OWN.iter().find(|own| own.id == id)
}

/// The commands there are now. One that would do nothing isn't offered.
pub fn commands(here: &Here) -> Named {
    let page = here.page.as_deref().and_then(crate::media::site);
    let mut all = Vec::with_capacity(OWN.len() + SAID.len() + 40);
    for own in OWN {
        let detail = match own.does {
            Does::BlockHere if !here.blocking => continue,
            Does::BlockHere => match here.page.as_deref().and_then(site).and(page.clone()) {
                Some(site) => site,
                None => continue,
            },
            Does::FocusEnd if here.focus.is_none() => continue,
            Does::Focus if !here.settings.enabled(P::Time) => continue,
            Does::Clear(_) => "History".to_owned(),
            Does::Focus => "A round without distractions".to_owned(),
            Does::Copied => "What you copied before".to_owned(),
            _ => String::new(),
        };
        let turns = matches!(stand(own.id, here), Stand::On(_)) || matches!(own.does, Does::Focus);
        let thing = Thing::new(What::Command(own.id), own.name, 20.);
        let thing = thing.detail(detail).turns(turns);
        all.push(own.also.iter().fold(thing, |thing, name| thing.also(name)));
    }
    for (id, name, _, also) in SAID {
        let Some(known) = KNOWN.iter().find(|k| k.id == *id) else {
            continue;
        };
        // What the person put away isn't offered.
        let part = match *id {
            "tool.notes" => Some(P::Notes),
            "tool.tasks" => Some(P::Tasks),
            "tool.time" => Some(P::Time),
            "tool.ai" => Some(P::Agents),
            _ => None,
        };
        if part.is_some_and(|part| !here.settings.enabled(part)) {
            continue;
        }
        let detail = if matches!(*id, "tool.notes" | "tool.tasks" | "tool.time") {
            // The computer has something of that name too.
            "Yours, in Zephium".to_owned()
        } else if !needs_page(id) {
            String::new()
        } else if let Some(page) = &page {
            page.clone()
        } else {
            continue;
        };
        let name = match (*id, name.is_empty()) {
            ("tool.ai", _) => crate::shell::creature::ask(),
            (_, true) => known.name.into(),
            _ => (*name).into(),
        };
        let thing = Thing::new(What::Command(known.id), name, 20.).detail(detail);
        all.push(also.iter().fold(thing, |thing, name| thing.also(name)));
    }
    let place = if cfg!(windows) {
        "Windows settings"
    } else {
        "System Settings"
    };
    for pane in zephium_system::panes() {
        // Below what Zephium does itself under the same name.
        let thing = Thing::new(What::Command(pane.id), pane.name, 12.).detail(place);
        all.push(pane.also.iter().fold(thing, |thing, name| thing.also(name)));
    }
    Named(all)
}

pub fn sign(id: &str) -> Sign {
    if let Some(own) = find(id) {
        return own.sign;
    }
    let said = SAID.iter().find(|said| said.0 == id);
    said.map_or(Sign::Settings, |said| said.2)
}

pub fn stand(id: &str, here: &Here) -> Stand {
    let Some(own) = find(id) else {
        return Stand::None;
    };
    match own.does {
        Does::Look(light) => Stand::On(look(here) == light),
        Does::Switch(all) => Stand::On(on(here, all)),
        Does::Value(p) => Stand::Is(called(p, &text(here, p))),
        Does::Map => Stand::On(text(here, P::Map) == "on"),
        Does::Sidebar => Stand::On(text(here, P::Sidebar) != "hidden"),
        Does::Block => Stand::On(here.blocking),
        Does::BlockHere => {
            let site = here.page.as_deref().and_then(site);
            Stand::On(here.blocking && site.is_some_and(|site| !here.paused.contains(&site)))
        }
        Does::Focus => match here.focus {
            Some((minutes, rests)) => Stand::Left(minutes, rests),
            None => Stand::None,
        },
        Does::FocusEnd
        | Does::Clear(_)
        | Does::Settings(_)
        | Does::Computer(_)
        | Does::Copied
        | Does::NewTask
        | Does::ClearCopied => Stand::None,
    }
}

/// The values one can choose from, each with its name and whether it is so.
pub fn choices(id: &str, here: &Here) -> Vec<(String, String, bool)> {
    let p = match find(id).map(|own| own.does) {
        Some(Does::Value(p)) => p,
        // It can't be brought back, so it is asked once.
        Some(Does::ClearCopied) => {
            let leave = ("no".to_owned(), "Leave it".to_owned(), false);
            let clear = (
                "yes".to_owned(),
                "Clear all of it for good".to_owned(),
                false,
            );
            return vec![leave, clear];
        }
        _ => return Vec::new(),
    };
    let now = text(here, p);
    let all = values(here, p).into_iter();
    all.map(|value| {
        let name = called(p, &value);
        let is = value == now;
        (value, name, is)
    })
    .collect()
}

pub fn choose(id: &str, value: &str) -> Option<Change> {
    if matches!(find(id)?.does, Does::ClearCopied) {
        return (value == "yes").then_some(Change::ClearCopied);
    }
    let Some(Does::Value(p)) = find(id).map(|own| own.does) else {
        return None;
    };
    Some(Change::Set(vec![(p, p.decode(value)?)]))
}

/// What a command does, turned the way the words say or to the other side.
/// Nothing for one that is chosen from several.
pub fn change(id: &str, want: Option<bool>, here: &Here) -> Option<Change> {
    let Some(own) = find(id) else {
        if let Some(known) = KNOWN.iter().find(|k| k.id == id) {
            return Some(Change::Window(known.id));
        }
        let pane = zephium_system::panes().iter().find(|pane| pane.id == id)?;
        return Some(Change::Pane(pane.id));
    };
    let turned = match stand(id, here) {
        Stand::On(now) => want.unwrap_or(!now),
        _ => want.unwrap_or(true),
    };
    let word = |p, on: &str, off: &str| {
        let value = if turned { on } else { off };
        Change::Set(vec![(p, V::Text(value.into()))])
    };
    Some(match own.does {
        Does::Look(light) => {
            let light = match (turned, light) {
                (true, light) => light,
                (false, Light::Light) => Light::Dark,
                (false, _) => Light::Light,
            };
            let raw = themes::with_appearance(&here.settings, here.space, light)?;
            Change::Set(vec![(P::Styles, V::Text(raw))])
        }
        Does::Switch(all) => {
            let set = all.iter().map(|p| (*p, V::Switch(turned)));
            Change::Set(set.collect())
        }
        Does::Value(_) | Does::ClearCopied => return None,
        Does::Copied => Change::Copied,
        Does::NewTask => Change::Window(own.id),
        Does::Map => word(P::Map, "on", "off"),
        Does::Sidebar => word(P::Sidebar, "default", "hidden"),
        Does::Block => Change::Site(SiteAsk::Blocking(turned)),
        Does::BlockHere => {
            let site = here.page.as_deref().and_then(site)?;
            Change::Site(if turned {
                SiteAsk::Resume(site)
            } else {
                SiteAsk::Pause(site)
            })
        }
        Does::Focus => Change::Focus(match (here.focus, want) {
            (None, _) => Round::Start,
            (Some(_), Some(false)) => Round::End,
            // One that runs is only held: ending it can't be taken back.
            (Some((_, rests)), Some(true)) if !rests => return None,
            _ => Round::Rest,
        }),
        Does::FocusEnd => Change::Focus(Round::End),
        Does::Clear(seconds) => Change::Clear(seconds),
        Does::Settings(group) => Change::Settings(group),
        Does::Computer(does) => Change::Computer(does),
    })
}

/// The id of a command that is there, as it is kept with a key.
pub fn known(id: &str) -> Option<&'static str> {
    let own = find(id).map(|own| own.id);
    let own = own.or_else(|| KNOWN.iter().find(|k| k.id == id).map(|k| k.id));
    own.or_else(|| {
        let mut panes = zephium_system::panes().iter();
        panes.find(|pane| pane.id == id).map(|pane| pane.id)
    })
}

/// Whether it can be done with one press from anywhere. The others are only
/// seen in the launcher, take a choice or throw something away.
pub fn at_once(id: &str) -> bool {
    use Does::{Block, Clear, ClearCopied, Map, Switch, Value};
    let does = find(id).map(|own| own.does);
    !matches!(
        does,
        Some(Switch(_) | Value(_) | Map | Clear(_) | ClearCopied | Block)
    )
}

/// Whether it has keys of its own.
fn has_keys(id: &str) -> bool {
    KNOWN.iter().any(|k| k.id == id)
}

/// What Return does with one that only is done.
pub fn verb(id: &str) -> &'static str {
    match find(id).map(|own| own.does) {
        Some(Does::Settings(_) | Does::Copied | Does::NewTask) => "Open",
        Some(Does::Clear(_)) => "Clear",
        Some(Does::ClearCopied) => "Clear…",
        Some(Does::Focus) => "Start",
        Some(Does::FocusEnd) => "End it",
        None if !has_keys(id) => "Open",
        None if ["tool.", "browser.", "window.new"]
            .iter()
            .any(|s| id.starts_with(s)) =>
        {
            "Open"
        }
        _ => "Do it",
    }
}

/// The part of history that a clearing takes.
pub fn cleared(seconds: i64) -> HistoryAsk {
    let now = jiff::Timestamp::now().as_second();
    HistoryAsk::Range {
        start: (now - seconds).max(0),
        end: now + 60,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_find::words::turned;

    fn here() -> Here {
        Here {
            settings: Arc::default(),
            blocking: true,
            paused: Arc::new([]),
            space: None,
            page: Some("https://news.example/today".into()),
            note: None,
            focus: None,
        }
    }

    /// Every one leads somewhere, under one name each, and a switch goes to
    /// the side that was asked for.
    #[test]
    fn commands_do_what_they_say() {
        let mut here = here();
        let all = commands(&here);
        let mut ids: Vec<_> = Vec::new();
        for thing in &all.0 {
            let What::Command(id) = thing.what else {
                panic!("not a command");
            };
            assert!(!ids.contains(&id), "{id} is there twice");
            ids.push(id);
            assert!(
                change(id, None, &here).is_some() || !choices(id, &here).is_empty(),
                "{id}"
            );
        }
        for (id, _, _, _) in SAID {
            assert!(KNOWN.iter().any(|k| k.id == *id), "{id}");
        }
        assert!(matches!(
            turned("turn off blocking"),
            Some((false, "blocking"))
        ));
        let ask = change("block.here", Some(false), &here);
        assert!(matches!(ask, Some(Change::Site(SiteAsk::Pause(_)))));
        let Some(Change::Set(set)) = change("look.dark", None, &here) else {
            panic!("dark sets nothing");
        };
        let mut dark = (*here.settings).clone();
        dark.values.extend(set);
        here.settings = Arc::new(dark);
        assert_eq!(stand("look.dark", &here), Stand::On(true));
        // Without a page, nothing that needs one is offered.
        here.page = None;
        let all = commands(&here);
        assert!(!all.0.iter().any(|t| t.what == What::Command("page.print")));
        assert!(!all.0.iter().any(|t| t.what == What::Command("block.here")));
    }
}
