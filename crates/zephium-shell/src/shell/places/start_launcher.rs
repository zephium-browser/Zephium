//! What a person gave to things in the launcher they used before: their short
//! words and keys, the links and texts they kept, and what was at hand. It is
//! read from the file they exported there. What comes and what can't is seen
//! before anything is taken, and what they set up here stays as it is.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use gpui::{
    div, AnyElement, AppContext as _, Context, Entity, IntoElement, ParentElement, SharedString,
    Styled, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::ids::ProfileId;
use zephium_core::preferences::Preference;
use zephium_core::search::{SearchShortcut, ShortcutRegistry};
use zephium_find::habits::{Given, Habits};
use zephium_find::What;
use zephium_host::bookmarks::{BookmarkAsk, ImportNode};
use zephium_host::clipboard::{kind_of, Kind, Stand};
use zephium_host::contract::Ask;
use zephium_host::exported::{self, Export, Keys, Leads, Part, Sealed, Wrong, NAME};
use zephium_host::memory::MemoryAsk;
use zephium_host::own_keys::{self, OwnKey};
use zephium_system::App;
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, RunState, TextField, Turning, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::everyday::told;
use super::keyboard::{held_with, shown_everywhere};
use super::settings::own_search;
use super::{act, start::many};
use crate::clips::Clips;
use crate::launcher::{self, Has, No, Stands};
use crate::shell::Shell;

/// So many names are said before the rest is counted.
const NAMED: usize = 4;
/// A word that is made for a search is no longer than this.
const WORD: usize = 12;

pub(super) struct Exported {
    stage: Stage,
    /// What can't come is seen whole.
    all: bool,
    password: Option<(Entity<InputState>, gpui::Subscription)>,
}

enum Stage {
    /// They are told what to do there first.
    Asks,
    Reads,
    Locked {
        sealed: Arc<Sealed>,
        wrong: bool,
    },
    Review(Box<Comes>),
    Brings,
    Done {
        came: Vec<String>,
        stays: Vec<String>,
    },
    Failed(&'static str),
}

impl Exported {
    pub(super) fn is_coming(&self) -> bool {
        matches!(self.stage, Stage::Brings)
    }

    pub(super) fn is_here(&self) -> bool {
        matches!(self.stage, Stage::Done { .. })
    }
}

/// What would come over, each where Zephium has a place for it.
#[derive(Clone, Debug, Default)]
struct Comes {
    given: Vec<Given>,
    keys: Vec<OwnKey>,
    at_hand: Vec<String>,
    pages: Vec<ImportNode>,
    searches: Vec<SearchShortcut>,
    pieces: Vec<(String, String, String)>,
    stays: Vec<String>,
}

/// What is here already, and may not be lost.
struct Here<'a> {
    apps: &'a [App],
    habits: &'a Habits,
    searches: &'a ShortcutRegistry,
    /// What was copied is kept here.
    keeps: bool,
    whose: Option<ProfileId>,
    /// The export is from a keyboard like this one.
    keyboard: bool,
    /// Whether this can have its keys, and why not. Another program that has
    /// them gives no reason.
    may: &'a dyn Fn(&OwnKey) -> Result<(), Option<String>>,
}

/// Why these keys stay where they are.
fn why(no: No) -> Option<String> {
    Some(match no {
        No::Never(why) => {
            let first = why.split(". ").next().unwrap_or(why);
            first.trim_end_matches('.').to_owned()
        }
        No::Has(Has::Own(name)) => format!("It opens {name} here"),
        No::Has(Has::Window(_, name)) => format!("Zephium’s windows use it for “{name}”"),
        No::Refused => return None,
    })
}

struct Plan<'a> {
    here: Here<'a>,
    comes: Comes,
    habits: Habits,
    used: HashSet<String>,
    /// Keys another program has now.
    refused: usize,
    /// Keys that lie elsewhere on this keyboard.
    strange: usize,
}

impl Plan<'_> {
    fn stays(&mut self, words: impl Into<String>) {
        self.comes.stays.push(words.into());
    }

    fn word(&mut self, word: Option<&String>, key: &str, name: &str) {
        let Some(word) = word else { return };
        let had = self.habits.word_of(key).map(str::to_owned);
        if let Some(had) = had {
            return self.stays(format!("“{word}” for {name}. It is “{had}” here"));
        }
        if let Some(other) = self.habits.given_to(word).map(|given| given.name.clone()) {
            return self.stays(format!("“{word}” for {name}. It means {other} here"));
        }
        if !self.habits.give(word, key, name) {
            return self.stays(format!("“{word}” for {name}. The word is too long"));
        }
        self.comes.given.push(Given {
            word: word.trim().to_owned(),
            key: key.to_owned(),
            name: name.to_owned(),
        });
    }

    fn keys(&mut self, keys: Option<Keys>, own: OwnKey) {
        let Some(keys) = keys else { return };
        if !self.here.keyboard {
            self.strange += 1;
            return;
        }
        let name = own.name.clone();
        let Keys::At(lies, held) = keys else {
            return self.stays(format!(
                "The shortcut for {name}. It isn’t one key with ⌘, ⌥ or ⌃"
            ));
        };
        let key = zephium_system::keyboard::name(lies);
        let Some(keys) = key.and_then(|key| held_with(key, held)) else {
            return self.stays(format!(
                "The shortcut for {name}. Zephium has no name for that key"
            ));
        };
        let said = shown_everywhere(&keys);
        let own = OwnKey { keys, ..own };
        if !self.used.insert(own.keys.clone()) {
            return self.stays(format!("{said} for {name}. It was given twice"));
        }
        match (self.here.may)(&own) {
            Ok(()) => self.comes.keys.push(own),
            Err(None) => self.refused += 1,
            Err(Some(why)) => self.stays(format!("{said} for {name}. {why}")),
        }
    }

    fn app(&mut self, app: &exported::App) {
        let name = |path: &str| {
            let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
            file.strip_suffix(".app").unwrap_or(file).to_owned()
        };
        let called = name(&app.path);
        let here = self.here.apps.iter();
        let same = |known: &&App| known.path == app.path || known.id == app.path;
        let there = here.clone().find(same).or_else(|| {
            // It may lie in another folder here.
            here.clone().find(|known| name(&known.path) == called)
        });
        let Some(there) = there.cloned() else {
            return self.stays(format!("{called}. It isn’t on this computer"));
        };
        let Some(key) = What::App(there.id).key() else {
            return;
        };
        if app.own.pinned.is_some() {
            self.comes.at_hand.push(key.clone());
        }
        self.word(app.own.word.as_ref(), &key, &there.name);
        let own = self.own(key, there.name, None);
        self.keys(app.own.keys, own);
    }

    fn own(&self, of: String, name: String, url: Option<String>) -> OwnKey {
        OwnKey {
            keys: String::new(),
            of,
            name,
            whose: self.here.whose.filter(|_| url.is_some()),
            url,
            gone: false,
        }
    }

    fn search(&mut self, link: &exported::Link, address: &str) {
        let taken = |word: &str| {
            let mut all = self.here.searches.entries().iter();
            let mut all = all.by_ref().chain(&self.comes.searches);
            all.any(|one| one.keywords.iter().any(|k| k.eq_ignore_ascii_case(word)))
        };
        let own = link.own.word.clone().filter(|word| !taken(word));
        let made = || {
            let letters = |text: &str| -> String {
                let all = text.chars().filter(char::is_ascii_alphanumeric);
                all.take(WORD).collect::<String>().to_ascii_lowercase()
            };
            let word = letters(&link.name);
            let word = if word.is_empty() { "site".into() } else { word };
            (1..100)
                .map(|n| {
                    if n == 1 {
                        word.clone()
                    } else {
                        format!("{word}{n}")
                    }
                })
                .find(|word| !taken(word))
        };
        let name: String = link.name.chars().take(40).collect();
        let search = |word: String| own_search(&name, &word, address);
        let new = own.and_then(search).or_else(|| made().and_then(search));
        let room = self.here.searches.entries().len() + self.comes.searches.len();
        let fits = room < zephium_core::search::MAX_SHORTCUTS;
        match new.filter(|_| fits) {
            Some(new) => self.comes.searches.push(new),
            None => self.stays(format!("{}. Zephium can’t search there", link.name)),
        }
        if link.own.keys.is_some() {
            self.stays(format!(
                "The shortcut for {}. A search has none here",
                link.name
            ));
        }
    }

    fn links(&mut self, links: &[exported::Link]) {
        let mut elsewhere = 0;
        for link in links {
            match &link.leads {
                Leads::Search(address) => self.search(link, address),
                Leads::Page(url) => {
                    let key = What::Page(url.clone()).key();
                    let Some(key) = key.filter(|_| url.len() <= 2048) else {
                        elsewhere += 1;
                        continue;
                    };
                    let name = if link.name.is_empty() {
                        url
                    } else {
                        &link.name
                    };
                    self.comes.pages.push(ImportNode::Link {
                        title: name.clone(),
                        url: url.clone(),
                    });
                    self.word(link.own.word.as_ref(), &key, name);
                    let own = self.own(key, name.clone(), Some(url.clone()));
                    self.keys(link.own.keys, own);
                }
                Leads::Elsewhere => elsewhere += 1,
            }
        }
        if elsewhere > 0 {
            self.stays(format!(
                "{} to a folder, into an app or with something filled in",
                many(elsewhere, "link", "links")
            ));
        }
    }

    fn texts(&mut self, texts: Vec<exported::Words>) {
        let (fills, texts): (Vec<_>, Vec<_>) = texts.into_iter().partition(|one| one.fills);
        let secret = |one: &exported::Words| kind_of(&one.text) == Kind::Secret;
        let (secrets, texts): (Vec<_>, Vec<_>) = texts.into_iter().partition(secret);
        let said = |n: usize| many(n, "snippet", "snippets");
        if !fills.is_empty() {
            self.stays(format!(
                "{} with a date or something else filled in",
                said(fills.len())
            ));
        }
        if !secrets.is_empty() {
            self.stays(format!("{} that look like a password", said(secrets.len())));
        }
        if texts.is_empty() {
            return;
        }
        if !self.here.keeps {
            return self.stays(format!(
                "{}. Turn on Clipboard in Settings, then choose the file again",
                said(texts.len())
            ));
        }
        let texts = texts.into_iter();
        self.comes.pieces = texts
            .map(|one| (one.name, one.short.unwrap_or_default(), one.text))
            .collect();
    }
}

/// What comes of it, and why the rest can't.
fn plan(export: Export, here: Here) -> Comes {
    let habits = here.habits.clone();
    let mut plan = Plan {
        here,
        comes: Comes::default(),
        habits,
        used: HashSet::new(),
        refused: 0,
        strange: 0,
    };
    for (keys, of, name) in [
        (export.opens, own_keys::LAUNCHER, "Launcher"),
        (export.copied, own_keys::CLIPBOARD, "Clipboard"),
    ] {
        let own = plan.own(of.to_owned(), name.to_owned(), None);
        plan.keys(keys, own);
    }
    for app in &export.apps {
        plan.app(app);
    }
    plan.links(&export.links);
    plan.texts(export.words);
    if plan.refused > 0 {
        let keys = many(plan.refused, "shortcut", "shortcuts");
        let them = if plan.refused == 1 { "it" } else { "them" };
        plan.stays(format!(
            "{keys} that another program has now. Quit {NAME} and choose the file again to bring {them}"
        ));
    }
    if plan.strange > 0 {
        let keys = many(plan.strange, "shortcut", "shortcuts");
        plan.stays(format!("{keys} from another kind of keyboard"));
    }
    if export.commands > 0 {
        plan.stays(format!(
            "{} for commands and extensions Zephium doesn’t have",
            many(export.commands, "word or shortcut", "words and shortcuts")
        ));
    }
    let parts: Vec<_> = export
        .stays
        .iter()
        .map(|part| match part {
            Part::Extensions => "Extensions",
            Part::Copied => "what you copied there",
            Part::Notes => "notes",
            Part::Talks => "conversations",
            Part::Windows => "window layouts",
        })
        .collect();
    if let Some((last, others)) = parts.split_last() {
        let all = if others.is_empty() {
            (*last).to_owned()
        } else {
            format!("{} and {last}", others.join(", "))
        };
        let mut letters = all.chars();
        let first = letters.next().map(|c| c.to_uppercase().to_string());
        plan.stays(format!("{}{}", first.unwrap_or_default(), letters.as_str()));
    }
    plan.comes
}

/// The first names, and how many there are besides.
fn some(names: Vec<String>) -> String {
    let more = names.len().saturating_sub(NAMED);
    let mut said = names.into_iter().take(NAMED).collect::<Vec<_>>().join(", ");
    if more > 0 {
        said.push_str(&format!(" and {more} more"));
    }
    said
}

impl Comes {
    fn is_empty(&self) -> bool {
        self.lines().is_empty()
    }

    fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = |many: String, names: Vec<String>| {
            if !names.is_empty() {
                lines.push(format!("{many}: {}", some(names)));
            }
        };
        let words = self
            .given
            .iter()
            .map(|given| format!("“{}” {}", given.word, given.name));
        line(
            many(self.given.len(), "short word", "short words"),
            words.collect(),
        );
        let keys = self.keys.iter();
        let keys = keys.map(|own| format!("{} {}", shown_everywhere(&own.keys), own.name));
        line(
            many(self.keys.len(), "shortcut", "shortcuts"),
            keys.collect(),
        );
        let searches = self
            .searches
            .iter()
            .map(|one| format!("!{} {}", one.keywords[0], one.name));
        line(
            many(self.searches.len(), "site to search", "sites to search"),
            searches.collect(),
        );
        let pages = self.pages.iter().map(|page| match page {
            ImportNode::Link { title, .. } | ImportNode::Folder { title, .. } => title.clone(),
        });
        line(
            many(self.pages.len(), "bookmark", "bookmarks"),
            pages.collect(),
        );
        let pieces = self.pieces.iter().map(|(name, ..)| name.clone());
        line(
            many(
                self.pieces.len(),
                "snippet in Clipboard",
                "snippets in Clipboard",
            ),
            pieces.collect(),
        );
        if !self.at_hand.is_empty() {
            let apps = many(self.at_hand.len(), "pinned app", "pinned apps");
            lines.push(format!("{apps}, first in the launcher"));
        }
        lines
    }
}

fn said(wrong: Wrong) -> &'static str {
    match wrong {
        Wrong::Closed => "Couldn’t open that file.",
        Wrong::Other => "That file wasn’t exported there, or it is damaged.",
        Wrong::Newer => "That file is from a newer version than Zephium can read.",
        Wrong::Password => "That isn’t the password of this file.",
    }
}

/// The apps there are, only looked for once there is something for them.
#[cfg(not(test))]
fn apps() -> Arc<[App]> {
    let mut apps = zephium_system::Apps::default();
    apps.refresh();
    apps.all().clone()
}
#[cfg(test)]
use tests::apps;

impl Shell {
    fn exported(&mut self) -> Option<&mut Exported> {
        self.everyday.start.as_mut()?.exported.as_mut()
    }

    fn turn_exported(&mut self, stage: Stage, cx: &mut Context<Self>) {
        if let Some(there) = self.exported() {
            if !matches!(stage, Stage::Locked { .. }) {
                there.password = None;
            }
            there.stage = stage;
            there.all = false;
        }
        cx.notify();
    }

    /// The way to it at the foot of the step.
    pub(super) fn exported_way(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let start = self.everyday.start.as_ref()?;
        if start.exported.is_some() {
            return None;
        }
        Some(
            Button::new("bring-exported", format!("Bring from {NAME}…"))
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .sign(Sign::Search)
                .on_press(act(cx, |this, _, cx| {
                    if let Some(start) = &mut this.everyday.start {
                        start.exported = Some(Exported {
                            stage: Stage::Asks,
                            all: false,
                            password: None,
                        });
                    }
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn choose_exported(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.open_exported(&path, window, cx));
        })
        .detach();
    }

    pub(super) fn open_exported(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.turn_exported(Stage::Reads, cx);
        let path = path.to_owned();
        let opened = cx.background_spawn(async move { exported::open(&path) });
        cx.spawn_in(window, async move |this, cx| {
            let opened = opened.await;
            let _ = this.update_in(cx, |this, window, cx| match opened {
                Ok(sealed) if sealed.is_locked() => {
                    let stage = Stage::Locked {
                        sealed: Arc::new(sealed),
                        wrong: false,
                    };
                    this.turn_exported(stage, cx);
                    this.ask_password(window, cx);
                }
                Ok(sealed) => {
                    this.read_exported(Arc::new(sealed), String::new().into(), window, cx)
                }
                Err(wrong) => this.turn_exported(Stage::Failed(said(wrong)), cx),
            });
        })
        .detach();
    }

    fn ask_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("The password you gave it")
                .masked(true)
        });
        let sub = cx.subscribe_in(&input, window, |this, _, e: &InputEvent, window, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.unlock_exported(window, cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        if let Some(there) = self.exported() {
            there.password = Some((input, sub));
        }
        cx.notify();
    }

    fn unlock_exported(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(there) = self.exported() else { return };
        let (Stage::Locked { sealed, .. }, Some((input, _))) = (&there.stage, &there.password)
        else {
            return;
        };
        let (sealed, input) = (sealed.clone(), input.clone());
        let password = input.read(cx).value();
        if password.is_empty() {
            return;
        }
        input.update(cx, |input, cx| input.set_value("", window, cx));
        self.read_exported(sealed, password, window, cx);
    }

    fn read_exported(
        &mut self,
        sealed: Arc<Sealed>,
        password: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(there) = self.exported() {
            there.stage = Stage::Reads;
        }
        cx.notify();
        let read = sealed.clone();
        let read = cx.background_spawn(async move {
            let export = read.read(&password);
            export.map(|export| (export, apps()))
        });
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| match read {
                Ok((export, apps)) => this.review_exported(export, &apps, cx),
                Err(Wrong::Password) => {
                    let wrong = true;
                    this.turn_exported(Stage::Locked { sealed, wrong }, cx);
                    this.ask_password(window, cx);
                }
                Err(wrong) => this.turn_exported(Stage::Failed(said(wrong)), cx),
            });
        })
        .detach();
    }

    fn review_exported(&mut self, export: Export, apps: &[App], cx: &mut Context<Self>) {
        let Some(view) = self.everyday.view.clone() else {
            return;
        };
        let keymap = view.settings.value.keymap.clone();
        let deaf = launcher::stands("", cx) == Stands::Deaf;
        let may = |own: &OwnKey| {
            if deaf {
                return Err(Some(
                    "This copy of Zephium doesn’t listen for shortcuts".to_owned(),
                ));
            }
            // What they gave it here stays.
            match launcher::key_of(&own.of, cx) {
                Some(had) if had != shown_everywhere(&own.keys) => {
                    Err(Some(format!("It has {had} here")))
                }
                _ => launcher::may_give(own, &keymap, cx).map_err(why),
            }
        };
        let searches = self.word(Preference::Shortcuts, "");
        let searches = ShortcutRegistry::from_setting(&searches).unwrap_or_default();
        let keeps = Clips::of(cx).is_some_and(|clips| clips.stand() == Stand::On);
        let comes = plan(
            export.clone(),
            Here {
                apps,
                habits: &view.memory.value.habits,
                searches: &searches,
                keeps,
                whose: Some(view.profiles.value.current),
                keyboard: cfg!(target_os = "macos") && export.of_a_mac,
                may: &may,
            },
        );
        self.turn_exported(Stage::Review(Box::new(comes)), cx);
    }

    /// Takes all that was seen. What fails is said with what stays.
    fn take_exported(&mut self, cx: &mut Context<Self>) {
        let Some(there) = self.exported() else { return };
        let Stage::Review(comes) = std::mem::replace(&mut there.stage, Stage::Brings) else {
            return;
        };
        cx.notify();
        let mut comes = *comes;
        let mut asks = Vec::new();
        if !comes.pages.is_empty() {
            asks.push((
                "The bookmarks",
                Ask::Bookmarks(BookmarkAsk::Links {
                    folder: NAME.into(),
                    nodes: comes.pages.clone(),
                }),
            ));
        }
        if !comes.given.is_empty() || !comes.at_hand.is_empty() {
            asks.push((
                "The short words",
                Ask::Memory(MemoryAsk::Bring {
                    given: comes.given.clone(),
                    at_hand: comes.at_hand.clone(),
                }),
            ));
        }
        cx.spawn(async move |this, cx| {
            let mut failed: Vec<String> = Vec::new();
            for (what, ask) in asks {
                let Ok(asked) = this.update(cx, |this, _| this.store.link.ask(ask)) else {
                    return;
                };
                if let Err(why) = told(asked.settled.await.ok()) {
                    failed.push(format!("{what}. {why}"));
                    match what {
                        "The bookmarks" => comes.pages.clear(),
                        _ => {
                            comes.given.clear();
                            comes.at_hand.clear();
                        }
                    }
                }
            }
            let kept = this.update(cx, |this, cx| {
                failed.extend(this.take_settings(&mut comes, cx));
                let clips = Clips::of(cx).filter(|_| !comes.pieces.is_empty())?;
                Some(clips.bring(comes.pieces.clone(), cx))
            });
            let Ok(kept) = kept else { return };
            if let Some(kept) = kept
                && kept.await.is_none()
            {
                failed.push("The snippets. The disk didn’t take them".into());
                comes.pieces.clear();
            }
            let _ = this.update(cx, |this, cx| {
                this.everyday.view = Some(this.store.link.latest());
                let came = comes.lines();
                failed.append(&mut comes.stays);
                this.turn_exported(
                    Stage::Done {
                        came,
                        stays: failed,
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    fn take_settings(&mut self, comes: &mut Comes, cx: &mut Context<Self>) -> Vec<String> {
        let mut failed = Vec::new();
        if !comes.searches.is_empty() {
            let known = ShortcutRegistry::from_setting(&self.word(Preference::Shortcuts, ""));
            let mut all = known.unwrap_or_default().entries().to_vec();
            all.extend(comes.searches.iter().cloned());
            match zephium_host::settings::search_shortcuts(&all) {
                Some(value) => self.set(Preference::Shortcuts, value, cx),
                None => {
                    failed.push("The sites to search. They couldn’t be kept".to_owned());
                    comes.searches.clear();
                }
            }
        }
        let keymap = self.everyday.view.as_ref();
        let keymap = keymap.map(|view| view.settings.value.keymap.clone());
        let keymap = keymap.unwrap_or_default();
        comes.keys.retain(|own| {
            let given = launcher::try_give(own.clone(), &keymap, cx).is_ok();
            if !given {
                failed.push(format!("{} for {}", shown_everywhere(&own.keys), own.name));
            }
            given
        });
        failed
    }

    /// It among the other places things come from.
    pub(super) fn exported_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let there = self.everyday.start.as_ref()?.exported.as_ref()?;
        let look = cx.look();
        let choose = |words: &'static str| {
            Button::new("choose-exported", words)
                .on_press(act(cx, |this, window, cx| this.choose_exported(window, cx)))
                .into_any_element()
        };
        let mut under = None;
        let (about, end) = match &there.stage {
            Stage::Asks => (
                "Export your settings there first. Then choose the file it saved.".to_owned(),
                vec![choose("Choose the file…")],
            ),
            Stage::Failed(why) => ((*why).to_owned(), vec![choose("Choose another…")]),
            Stage::Reads | Stage::Brings => {
                let about = if matches!(there.stage, Stage::Reads) {
                    "Reading the file…"
                } else {
                    "Bringing your things…"
                };
                let works = crate::shell::creature::at_work(RunState::Working(Turning::Going));
                (about.to_owned(), vec![works])
            }
            Stage::Locked { wrong, .. } => {
                let (input, _) = there.password.as_ref()?;
                let field = TextField::new(input, "Password", size::kept() * 1.6);
                let field = if *wrong {
                    field.error("That isn’t the password of this file")
                } else {
                    field
                };
                under = Some(inset().child(field).into_any_element());
                (
                    "The file is locked. Its password opens it once and isn’t kept.".to_owned(),
                    vec![Button::new("unlock-exported", "Open")
                        .kind(ButtonKind::Main)
                        .on_press(act(cx, |this, window, cx| this.unlock_exported(window, cx)))
                        .into_any_element()],
                )
            }
            Stage::Review(comes) => {
                under = self.exported_lines(&comes.lines(), &comes.stays, there.all, cx);
                if comes.is_empty() {
                    (
                        "Nothing in this file can come over.".to_owned(),
                        vec![choose("Choose another…")],
                    )
                } else {
                    (
                        "This comes over. What you set up here stays as it is.".to_owned(),
                        vec![Button::new("take-exported", "Bring")
                            .kind(ButtonKind::Main)
                            .on_press(act(cx, |this, _, cx| this.take_exported(cx)))
                            .into_any_element()],
                    )
                }
            }
            Stage::Done { came, stays } => {
                under = self.exported_lines(came, stays, there.all, cx);
                let tick = Glyph::new(Sign::Tick)
                    .size(size::icon_m())
                    .color(look.status.good.text);
                ("This came over.".to_owned(), vec![tick.into_any_element()])
            }
        };
        Some(self.source_row(998, (NAME, None, Sign::Search), about, end, under, cx))
    }

    fn exported_lines(
        &self,
        comes: &[String],
        stays: &[String],
        all: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if comes.is_empty() && stays.is_empty() {
            return None;
        }
        let look = cx.look();
        let line = |line: &String| div().w_full().child(line.clone());
        let more = (!stays.is_empty()).then(|| {
            div().ml(-size::pad_s().0).child(
                Button::new(
                    "stays-exported",
                    many(stays.len(), "thing can’t come", "things can’t come"),
                )
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .sign(if all { Sign::Up } else { Sign::Down })
                .on_press(act(cx, |this, _, cx| {
                    if let Some(there) = this.exported() {
                        there.all = !there.all;
                    }
                    cx.notify();
                })),
            )
        });
        let stays = stays.iter().filter(|_| all);
        Some(
            inset()
                .step(text::body())
                .text_color(look.ink.secondary)
                .children(comes.iter().map(line))
                .children(more)
                .children(stays.map(line))
                .into_any_element(),
        )
    }
}

/// Under the name of the place, not under its sign.
fn inset() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_start()
        .pl(size::control_l() + space::s12())
        .gap(space::s4())
}

#[cfg(test)]
#[path = "start_launcher/tests.rs"]
mod tests;
