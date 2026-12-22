//! Settings as a place. Each one is a sentence about what happens as it
//! stands, and changing it changes that at once. A setting that would do
//! nothing here is not shown.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_core::search::SearchEngine;
use zephium_host::contract::Ask;
use zephium_host::settings::SettingChange;
use zephium_host::updates::Status as Update;
use zephium_ui::parts::place::{Empty, GroupHead, PlaceHead};
use zephium_ui::parts::{
    Badge, Body, Button, ButtonKind, ButtonSize, Chip, KeyPlate, ListRow, Menu, MenuButton,
    MenuItem, Opens, Scene, SceneCard, SearchField, SettingRow, Switch, TextField, Tone, Turning,
    Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

mod account;
mod agent;
mod auth;
mod browser;
mod controls;
mod destinations;
mod languages;
mod permissions;
mod themes;
use super::keys::{pressed, shown, KNOWN};
use super::{act, Panel};
use crate::shell::Shell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Group {
    #[default]
    General,
    Account,
    Connections,
    Languages,
    Look,
    Profiles,
    Passwords,
    Search,
    Privacy,
    Agent,
    Extensions,
    Keys,
    About,
}

impl Group {
    const ALL: [Self; 13] = [
        Self::General,
        Self::Account,
        Self::Look,
        Self::Profiles,
        Self::Passwords,
        Self::Search,
        Self::Privacy,
        Self::Agent,
        Self::Connections,
        Self::Languages,
        Self::Extensions,
        Self::Keys,
        Self::About,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Account => "Account",
            Self::Connections => "Connections",
            Self::Languages => "Languages",
            Self::Look => "Look",
            Self::Profiles => "Profiles",
            Self::Passwords => "Passwords",
            Self::Search => "Search",
            Self::Privacy => "Privacy",
            Self::Agent => "Agent",
            Self::Extensions => "Extensions",
            Self::Keys => "Shortcuts",
            Self::About => "About",
        }
    }
    fn sign(self) -> Sign {
        match self {
            Self::General => Sign::Tune,
            Self::Account => Sign::Person,
            Self::Connections => Sign::Link,
            Self::Languages => Sign::Comment,
            Self::Look => Sign::Moon,
            Self::Profiles => Sign::Person,
            Self::Passwords => Sign::Key,
            Self::Search => Sign::Search,
            Self::Privacy => Sign::Shield,
            Self::Agent => Sign::Agent,
            Self::Extensions => Sign::Canvas,
            Self::Keys => Sign::Keyboard,
            Self::About => Sign::Info,
        }
    }
}

/// Keys just pressed that another command has.
struct Clash {
    command: &'static str,
    keys: String,
    owner: &'static str,
    with: &'static str,
}

#[derive(Default)]
pub(in crate::shell) struct Place {
    group: Group,
    expanded: bool,
    controls: controls::Controls,
    account: account::State,
    auth: Option<auth::Form>,
    agent: agent::State,
    clearing_memory: bool,
    adjusting: bool,
    naming: bool,
    custom: bool,
    preview: Option<zephium_ui::recipe::Library>,
    edit_generation: u64,
    saving_startup: Option<gpui::EntityId>,
    inspected: Option<zephium_core::permissions::PageOrigin>,
    editing: Option<String>,
    transfer: Option<gpui::Task<()>>,
    find: Option<Entity<InputState>>,
    /// The command that gets the next keys pressed.
    listens: Option<(&'static str, gpui::Subscription)>,
    clash: Option<Clash>,
    key_save: Option<zephium_core::ids::ResourceId>,
    /// Why the last keys pressed can't be used.
    refused: Option<(&'static str, &'static str)>,
    /// Addresses being typed, kept until Return.
    typed: std::collections::BTreeMap<&'static str, (Entity<InputState>, gpui::Subscription)>,
    system: System,
    pub(super) owned: super::settings_owned::Owned,
}

/// What the system says, asked for when the place opens.
#[derive(Default)]
struct System {
    default: Option<zephium_host::default_browser::DefaultBrowserStatus>,
    login: zephium_host::login_item::LoginItemStatus,
    asking: bool,
}

impl Place {
    pub(super) fn turn(&mut self) {
        self.find = None;
        self.expanded = false;
        self.adjusting = false;
        self.naming = false;
        self.custom = false;
        self.controls = Default::default();
        self.inspected = None;
        self.transfer = None;
        self.listens = None;
        self.clash = None;
        self.key_save = None;
        self.refused = None;
        self.saving_startup = None;
        self.typed.clear();
        self.editing = None;
    }
}

/// A setting, and the words it is found by.
struct Item {
    group: Group,
    words: String,
    el: AnyElement,
}

const ZOOMS: [u16; 11] = zephium_core::zoom::DEFAULTS;

impl Shell {
    fn value(&self, what: P) -> Option<V> {
        let view = self.everyday.view.as_ref()?;
        view.settings.value.values.get(&what).cloned()
    }

    pub(super) fn is_on(&self, what: P, otherwise: bool) -> bool {
        match self.value(what) {
            Some(V::Switch(on)) => on,
            _ => otherwise,
        }
    }

    pub(super) fn word(&self, what: P, otherwise: &str) -> String {
        match self.value(what) {
            Some(V::Text(word)) => word,
            _ => otherwise.to_owned(),
        }
    }

    /// Puts what was set into effect in the window.
    pub(in crate::shell) fn settings_changed(&mut self, cx: &mut Context<Self>) {
        let reduce = self.is_on(P::Motion, false);
        if reduce != zephium_ui::theme::prefers_reduced_motion(cx) {
            zephium_ui::theme::set_reduce_motion(reduce, cx);
            let look = zephium_ui::look::ActiveLook::look(&**cx);
            self.set_look(look, cx);
        }
        self.wear_theme(cx);
        self.follow_keys(cx);
    }

    /// Opens settings at one of their groups.
    pub fn show_settings(&mut self, group: Group, cx: &mut Context<Self>) {
        self.show_panel(Some(Panel::Settings), cx);
        self.everyday.settings.group = group;
        self.everyday.settings.expanded = false;
        self.places.scroll = Default::default();
        self.turned_to(group, cx);
        cx.notify();
    }

    pub(super) fn leave_account(&mut self) {
        self.everyday.settings.account.leave();
    }
    pub(super) fn show_about(&mut self, cx: &mut Context<Self>) {
        self.show_settings(Group::About, cx);
    }

    pub(super) fn leave_setting(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let place = &mut self.everyday.settings;
        if let Some(find) = &place.find
            && !find.read(cx).value().is_empty()
        {
            find.clone()
                .update(cx, |input, cx| input.set_value("", window, cx));
            return true;
        }
        if std::mem::take(&mut place.naming)
            || place.inspected.take().is_some()
            || place.editing.take().is_some()
        {
            cx.notify();
            return true;
        }
        self.settings_escape(cx)
    }

    pub(super) fn settings_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let place = &mut self.everyday.settings;
        place.key_save = None;
        let left = place.refused.take().is_some()
            || place.clash.take().is_some()
            || place.listens.take().is_some()
            || std::mem::take(&mut place.adjusting);
        if left {
            cx.notify();
        }
        left
    }

    /// Reads what only the system knows. Never in a window that is thrown
    /// away: it changes nothing on this computer.
    pub(super) fn ask_system(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            return;
        }
        cx.spawn(async move |this, cx| {
            let (default, login) = tokio::join!(
                zephium_host::default_browser::default_browser_status(|| true),
                zephium_host::login_item::login_item_status(|| true),
            );
            let _ = this.update(cx, |this, cx| {
                let system = &mut this.everyday.settings.system;
                if system.default != default || system.login != login {
                    system.default = default;
                    system.login = login;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn make_default(&mut self, cx: &mut Context<Self>) {
        self.everyday.settings.system.asking = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let asked = tokio::spawn(zephium_host::default_browser::default_browser_request(
                || true,
            ));
            let status = asked.await.ok().flatten();
            let _ = this.update(cx, |this, cx| {
                let system = &mut this.everyday.settings.system;
                system.asking = false;
                if status.is_some() {
                    system.default = status;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_at_login(&mut self, on: bool, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let status = zephium_host::login_item::login_item_set(|| true, on).await;
            let _ = this.update(cx, |this, cx| {
                this.everyday.settings.system.login = status;
                cx.notify();
            });
        })
        .detach();
    }

    // The settings themselves -----------------------------------------------

    pub(super) fn switch(
        &self,
        what: P,
        name: &'static str,
        on: bool,
        about: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let shell = cx.weak_entity();
        SettingRow::new(("set", what as usize), self.tr(name))
            .about(about.to_owned())
            .control(
                Switch::new(("switch", what as usize), self.tr(name), on).on_change(
                    move |on, _, cx| {
                        let _ = shell.update(cx, |this, cx| this.set(what, V::Switch(on), cx));
                    },
                ),
            )
            .into_any_element()
    }

    fn voice_rows(&self, cx: &Context<Self>) -> Vec<(String, AnyElement)> {
        let tag = self.word(P::VoiceLanguage, "system");
        let mut rows = Vec::new();
        let mut languages: Vec<_> = zephium_core::preferences::LANGUAGES
            .iter()
            .map(|&code| {
                let name = match code {
                    "system" => "System language",
                    "ar" => "Arabic",
                    "bg" => "Bulgarian",
                    "bn" => "Bengali",
                    "ca" => "Catalan",
                    "cs" => "Czech",
                    "da" => "Danish",
                    "de" => "German",
                    "el" => "Greek",
                    "en" => "English",
                    "es" => "Spanish",
                    "es-419" => "Spanish (Latin America)",
                    "et" => "Estonian",
                    "fa" => "Persian",
                    "fi" => "Finnish",
                    "fil" => "Filipino",
                    "fr" => "French",
                    "he" => "Hebrew",
                    "hi" => "Hindi",
                    "hr" => "Croatian",
                    "hu" => "Hungarian",
                    "id" => "Indonesian",
                    "it" => "Italian",
                    "ja" => "Japanese",
                    "ko" => "Korean",
                    "lt" => "Lithuanian",
                    "lv" => "Latvian",
                    "ms" => "Malay",
                    "nb" => "Norwegian",
                    "nl" => "Dutch",
                    "pl" => "Polish",
                    "pt-BR" => "Portuguese (Brazil)",
                    "pt-PT" => "Portuguese (Portugal)",
                    "ro" => "Romanian",
                    "ru" => "Russian",
                    "sk" => "Slovak",
                    "sl" => "Slovenian",
                    "sr" => "Serbian",
                    "sv" => "Swedish",
                    "sw" => "Swahili",
                    "ta" => "Tamil",
                    "te" => "Telugu",
                    "th" => "Thai",
                    "tr" => "Turkish",
                    "uk" => "Ukrainian",
                    "vi" => "Vietnamese",
                    "zh-CN" => "Chinese (Simplified)",
                    "zh-TW" => "Chinese (Traditional)",
                    other => other,
                };
                (SharedString::from(name), V::Text(code.into()))
            })
            .collect();
        languages[1..].sort_by(|a, b| a.0.cmp(&b.0));
        let selected = V::Text(tag);
        let chosen = languages
            .iter()
            .position(|(_, value)| *value == selected)
            .unwrap_or_default();
        let shortcut = self.keys_of("work.dictate").map_or_else(
            || "Choose a key in Shortcuts.".to_owned(),
            |keys| format!("Hold {keys} to speak, or tap to start and tap again to finish."),
        );
        rows.push((
            "voice speech language dictate".into(),
            self.choice(
                P::VoiceLanguage,
                "Voice language",
                shortcut,
                languages,
                chosen,
                cx,
            ),
        ));
        rows.push((
            "voice spoken answers read aloud".into(),
            self.switch(
                P::SpeakAnswers,
                "Speak answers",
                self.is_on(P::SpeakAnswers, false),
                "Only when you ask by voice. Press any key to stop.",
                cx,
            ),
        ));
        rows
    }

    fn choice(
        &self,
        what: P,
        name: &'static str,
        about: String,
        options: Vec<(SharedString, V)>,
        chosen: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let now = options.get(chosen).map(|o| o.0.clone()).unwrap_or_default();
        let mut items: Vec<_> = options
            .iter()
            .cloned()
            .enumerate()
            .map(|(n, (name, value))| {
                let item =
                    MenuItem::new(("option", (what as usize) * 100 + n), name)
                        .on_press(act(cx, move |this, _, cx| {
                            this.set(what, value.clone(), cx)
                        }));
                if n == chosen {
                    item.ticked()
                } else {
                    item
                }
            })
            .collect();
        // A flyout cannot scroll. Keep the system choice in reach and
        // split the rest into short alphabetical submenus.
        if what == P::VoiceLanguage && items.len() > 10 {
            let mut rest = items.split_off(1).into_iter();
            for (n, group) in options[1..].chunks(8).enumerate() {
                let name = format!("{} – {}", group[0].0, group[group.len() - 1].0);
                let menu = Menu::new(("voice-languages", n), size::menu_wide())
                    .group(rest.by_ref().take(group.len()).collect());
                let item = MenuItem::new(("voice-range", n), name).opens(menu);
                items.push(if chosen > 0 && (chosen - 1) / 8 == n {
                    item.ticked()
                } else {
                    item
                });
            }
        }
        if self
            .value(what)
            .is_some_and(|v| v != what.spec().default_value())
            || what == P::After && chosen != 1
        {
            items.push(
                MenuItem::new(("reset-choice", what as usize), self.tr("Reset to default"))
                    .on_press(act(cx, move |this, _, cx| {
                        this.set(what, what.spec().default_value(), cx)
                    })),
            );
        }
        let menu = Menu::new(("options", what as usize), size::kept() * 1.7).group(items);
        SettingRow::new(("set", what as usize), self.tr(name))
            .about(about)
            .control(
                Opens::new(
                    ("choose", what as usize),
                    move |open, press| {
                        MenuButton::new(("choice", what as usize), now)
                            .open(open)
                            .on_press(move |window, cx| press(window, cx))
                    },
                    Body::Menu(menu),
                )
                .anchor(gpui::Anchor::TopRight),
            )
            .into_any_element()
    }

    /// A line something is typed into; Return or leaving it keeps it.
    pub(super) fn typed(
        &mut self,
        what: &'static str,
        placeholder: &'static str,
        start: String,
        keep: impl Fn(&mut Self, String, &mut Context<Self>) -> bool + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some((input, _)) = self.everyday.settings.typed.get(what) {
            return input.clone();
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(start)
        });
        let sub = cx.subscribe_in(&input, window, move |this, input, e: &InputEvent, w, cx| {
            if !matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur)
                || this
                    .everyday
                    .settings
                    .typed
                    .get(what)
                    .is_none_or(|(current, _)| current.entity_id() != input.entity_id())
            {
                return;
            }
            let words = input.read(cx).value().trim().to_owned();
            if keep(this, words, cx) {
                input.update(cx, |input, cx| input.set_value("", w, cx));
            }
        });
        self.everyday
            .settings
            .typed
            .insert(what, (input.clone(), sub));
        input
    }

    /// Search shows the matching controls directly. Otherwise stop building
    /// the group here until its less common settings are requested.
    fn show_more(
        &self,
        rows: &mut Vec<(String, AnyElement)>,
        title: &'static str,
        cx: &Context<Self>,
    ) -> bool {
        if self
            .everyday
            .settings
            .find
            .as_ref()
            .is_some_and(|input| !input.read(cx).value().trim().is_empty())
        {
            return true;
        }
        let expanded = self.everyday.settings.expanded;
        let row = ListRow::new("more-settings", if expanded { "Show less" } else { title })
            .lead(
                Glyph::new(if expanded { Sign::Up } else { Sign::Down })
                    .size(size::icon_m())
                    .color(cx.look().ink.secondary),
            )
            .on_press(act(cx, move |this, _, cx| {
                this.everyday.settings.expanded = !expanded;
                cx.notify();
            }));
        rows.push((String::new(), row.into_any_element()));
        expanded
    }

    fn general(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(String, AnyElement)> {
        let mut rows = Vec::new();
        let system = &self.everyday.settings.system;
        let default = system.default;
        let mine = default.is_some_and(|d| d.is_default);
        let can = default.is_some_and(|d| d.can_request);
        let row = SettingRow::new("default-browser", "Default browser").about(if mine {
            "Links in your other apps open in Zephium."
        } else if can {
            "Links in your other apps open in another browser."
        } else {
            "Zephium can be your default browser once it is installed."
        });
        let row = if mine {
            row.control(Badge::new("Yes", Tone::Good).dot())
        } else if can {
            let asking = system.asking.then_some(Turning::Going);
            row.control(
                Button::new("make-default", "Make default")
                    .busy(asking)
                    .on_press(act(cx, |this, _, cx| this.make_default(cx))),
            )
        } else {
            row
        };
        rows.push(("default browser links open".into(), row.into_any_element()));

        let login = system.login;
        if login.supported {
            let shell = cx.weak_entity();
            let mut row = SettingRow::new("at-login", "Open when you log in").about(
                if login.needs_approval {
                    "Allow Zephium in the system’s login items first."
                } else {
                    "Zephium opens by itself when you log in to this computer."
                },
            );
            row = if login.needs_approval {
                row.control(
                    Button::new("login-allow", "Open system settings").on_press(|_, _| {
                        zephium_host::login_item::login_item_open_settings(|| true);
                    }),
                )
            } else {
                row.control(
                    Switch::new("login-switch", "Open when you log in", login.enabled).on_change(
                        move |on, _, cx| {
                            let _ = shell.update(cx, |this, cx| this.open_at_login(on, cx));
                        },
                    ),
                )
            };
            rows.push((
                "open when you log in startup start".into(),
                row.into_any_element(),
            ));
        }

        rows.extend(self.startup_rows(window, cx));
        let zoom = match self.value(P::Zoom) {
            Some(V::Number(n)) => n,
            _ => 100,
        };
        let mut zooms = ZOOMS.to_vec();
        if !zooms.contains(&zoom) {
            zooms.push(zoom);
            zooms.sort_unstable();
        }
        let chosen = zooms.iter().position(|z| *z == zoom).unwrap_or(0);
        rows.push((
            "page size zoom larger smaller".into(),
            self.choice(
                P::Zoom,
                "Page size",
                format!("Pages open at {zoom}%, except where you zoomed a site yourself."),
                zooms
                    .iter()
                    .map(|z| (format!("{z}%").into(), V::Number(*z)))
                    .collect(),
                chosen,
                cx,
            ),
        ));

        if !self.show_more(&mut rows, "Downloads, sleeping pages and more", cx) {
            return rows;
        }
        rows.push((
            "tabs switch to open existing duplicate pages reuse".into(),
            self.switch(
                P::SwitchOpen,
                "Switch to an open page",
                self.is_on(P::SwitchOpen, false),
                "Reuse a page in this workspace when you open the same address.",
                cx,
            ),
        ));
        let pip = self.is_on(P::Pip, false);
        rows.push((
            "keep videos in view picture in picture video small window".into(),
            self.switch(
                P::Pip,
                "Keep videos in view",
                pip,
                "A playing video goes on in a small window when you leave its page.",
                cx,
            ),
        ));

        rows.extend(self.saving_rows(cx));

        let sleep = self.is_on(P::Sleep, true);
        let memory = self.word(P::Memory, "balanced");
        let after = match self.value(P::After) {
            Some(V::Number(n)) => n,
            _ => match memory.as_str() {
                "save-memory" => 5,
                "keep-ready" => 60,
                _ => 15,
            },
        };
        rows.push((
            "put inactive tabs pages to sleep memory battery".into(),
            self.switch(
                P::Sleep,
                "Let unused pages sleep",
                sleep,
                "Sleeping pages reload when you return to them.",
                cx,
            ),
        ));
        if sleep {
            let times = [5, 15, 30, 60];
            rows.push((
                "sleep after minutes time performance".into(),
                self.choice(
                    P::After,
                    "Sleep after",
                    "Calls and playing videos stay awake.".into(),
                    times
                        .into_iter()
                        .map(|m| (format!("{m} minutes").into(), V::Number(m)))
                        .collect(),
                    times.iter().position(|v| *v == after).unwrap_or(1),
                    cx,
                ),
            ));
            rows.push((
                "sites pages never sleep awake exceptions".into(),
                self.awake(window, cx),
            ));
        }
        rows.extend(self.more_general(cx));
        rows
    }

    /// The site somebody wrote, or a word about what a site looks like.
    pub(super) fn written_site(&mut self, words: &str, cx: &mut Context<Self>) -> Option<String> {
        let site = crate::media::site(words)
            .or_else(|| crate::media::site(&format!("https://{words}")))
            .filter(|s| s.contains('.'));
        if site.is_none() {
            self.notice("Write a site like example.com.", cx);
        }
        site
    }

    fn awake(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sites = self.word(P::Exceptions, "");
        let sites: Vec<String> = sites.lines().map(str::to_owned).collect();
        let input = self.typed(
            "exceptions",
            "example.com",
            String::new(),
            |this, words, cx| {
                if words.is_empty() {
                    return false;
                }
                let Some(site) = this.written_site(&words, cx) else {
                    return false;
                };
                let now = this.word(P::Exceptions, "");
                if !now.lines().any(|s| s == site) {
                    let all = now.lines().chain([site.as_str()]);
                    let all = all.collect::<Vec<_>>().join("\n");
                    this.set(P::Exceptions, V::Text(all), cx);
                }
                true
            },
            window,
            cx,
        );
        let chips = sites.iter().enumerate().map(|(n, site)| {
            let (gone, all) = (site.clone(), sites.clone());
            Chip::new(("awake", n), site.clone())
                .removable()
                .on_press(act(cx, move |this, _, cx| {
                    let left: Vec<_> = all.iter().filter(|s| **s != gone).cloned().collect();
                    this.set(P::Exceptions, V::Text(left.join("\n")), cx);
                }))
        });
        let row = SettingRow::new("awake", "Sites that never rest")
            .about("For a site that has to keep working behind the others, like a call or music.")
            .control(TextField::new(&input, "Add a site", size::kept() * 1.7));
        if sites.is_empty() {
            return row.into_any_element();
        }
        row.under(div().flex().flex_wrap().gap(space::s6()).children(chips))
            .into_any_element()
    }

    fn confirm_setting(
        &mut self,
        window: &mut Window,
        message: String,
        run: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.confirm_change(window, message, "Remove", run, cx)
    }
    fn confirm_change(
        &mut self,
        window: &mut Window,
        message: String,
        action: &'static str,
        run: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let choice = window.prompt(
            gpui::PromptLevel::Warning,
            &message,
            None,
            &["Cancel", action],
            cx,
        );
        let revision = self.store.state.settings.revision;
        self.everyday.settings.transfer = Some(cx.spawn(async move |this, cx| {
            if choice.await == Ok(1) {
                let _ = this.update(cx, |this, cx| {
                    if this.store.state.settings.revision == revision {
                        run(this, cx);
                    } else {
                        this.notice("Settings changed. Try again.", cx);
                    }
                });
            }
        }));
    }

    fn search_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(String, AnyElement)> {
        let mut engines = vec![
            SearchEngine::DuckDuckGo,
            SearchEngine::Google,
            SearchEngine::Bing,
            SearchEngine::Brave,
        ];
        if !self.word(P::CustomSearch, "").is_empty() {
            engines.push(SearchEngine::Custom);
        }
        let now = SearchEngine::from_id(&self.word(P::Engine, "")).unwrap_or_default();
        let chosen = engines.iter().position(|e| *e == now).unwrap_or(0);
        let suggests = self.is_on(P::Suggestions, true);
        let visited = self.is_on(P::History, true);
        let mut rows = vec![
            (
                "search with engine google duckduckgo bing brave".into(),
                self.choice(
                    P::Engine,
                    "Search with",
                    format!("What you search for in the field goes to {}.", now.name()),
                    engines
                        .iter()
                        .map(|e| (e.name().into(), V::Text(e.id().into())))
                        .collect(),
                    chosen,
                    cx,
                ),
            ),
            (
                "suggest while you type suggestions autocomplete".into(),
                self.switch(
                    P::Suggestions,
                    "Suggest while you type",
                    suggests,
                    &format!(
                        "{} gets what you type, letter by letter, and offers the rest of it.",
                        now.name()
                    ),
                    cx,
                ),
            ),
            (
                "offer pages you were on history visited".into(),
                self.switch(
                    P::History,
                    "Offer pages you were on",
                    visited,
                    "The field finds pages from your history, which stays on this computer.",
                    cx,
                ),
            ),
        ];
        if now == SearchEngine::Custom {
            rows.remove(1);
        } else {
            rows.push((
                "web results search map canvas direct page".into(),
                self.choice(
                    P::Map,
                    "Open search results",
                    "Choose where you see web results.".into(),
                    vec![
                        ("On the canvas".into(), V::Text("on".into())),
                        ("On the site".into(), V::Text("off".into())),
                    ],
                    usize::from(self.word(P::Map, "on") == "off"),
                    cx,
                ),
            ));
        }
        if !self.show_more(&mut rows, "Search shortcuts and custom search", cx) {
            return rows;
        }
        rows.extend(self.destination_rows(window, cx));
        rows
    }

    fn privacy_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(String, AnyElement)> {
        let mut rows = self.blocking_rows(window, cx);
        rows.push(self.protection_lists(cx));
        rows.extend(self.given_row(cx));
        if !self.show_more(&mut rows, "History, site data and connection", cx) {
            return rows;
        }
        let history = SettingRow::new("history-kept", "Pages you were on")
            .about("They are kept on this computer only, so you can find them again.")
            .control(
                div()
                    .flex()
                    .gap(space::s8())
                    .child(
                        Button::new("see-history", "Look through")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, |this, _, cx| {
                                this.show_panel(Some(Panel::History), cx)
                            })),
                    )
                    .child(self.clear_menu(cx)),
            );
        rows.push((
            "pages you were on clear history delete".into(),
            history.into_any_element(),
        ));

        rows.extend(self.permission_rows(window, cx));
        rows.extend(self.site_data_rows(window, cx));
        let proxy = self.word(P::Proxy, "system");
        let options = [
            ("system", "Like the system"),
            ("http", "HTTP proxy"),
            ("socks5", "SOCKS5 proxy"),
        ];
        let address = self.word(P::ProxyAddress, "");
        let chosen = options.iter().position(|o| o.0 == proxy).unwrap_or(0);
        let about = match (chosen, address.is_empty()) {
            (0, _) => "Enter an address below before choosing a proxy.".to_owned(),
            (_, true) => "Write the proxy’s address to use it.".to_owned(),
            (_, false) => format!("Every page goes through {address}."),
        };
        rows.push((
            "connection proxy network vpn".into(),
            self.choice(
                P::Proxy,
                "Connection",
                about,
                options
                    .iter()
                    .map(|(id, name)| ((*name).into(), V::Text((*id).into())))
                    .collect(),
                chosen,
                cx,
            ),
        ));
        {
            let input = self.typed(
                "proxy",
                "host:port",
                address,
                |this, words, cx| {
                    if words.is_empty() && this.word(P::Proxy, "system") != "system" {
                        this.notice("Switch to the system connection first.", cx);
                        return false;
                    }
                    if this.word(P::ProxyAddress, "") != words {
                        this.set(P::ProxyAddress, V::Text(words), cx);
                    }
                    false
                },
                window,
                cx,
            );
            rows.push((
                "proxy address".into(),
                SettingRow::new("proxy-address", "Proxy address")
                    .about("Use a host and port, like 127.0.0.1:8080.")
                    .control(TextField::new(&input, "Proxy address", size::kept() * 1.7))
                    .into_any_element(),
            ));
        }
        rows
    }

    // Keys --------------------------------------------------------------------

    fn listen_for_keys(
        &mut self,
        command: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_escape(cx);
        self.focus_place(window, cx);
        let shell = cx.weak_entity();
        let sub = cx.intercept_keystrokes(move |e, _, cx| {
            let k = e.keystroke.clone();
            let took = shell.update(cx, |this, cx| this.take_keys(command, &k, cx));
            if took.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        self.everyday.settings.listens = Some((command, sub));
        cx.notify();
    }

    fn take_keys(
        &mut self,
        command: &'static str,
        k: &gpui::Keystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.places.open != Some(Panel::Settings) {
            self.everyday.settings.listens = None;
            return false;
        }
        let bare = !k.modifiers.modified();
        match k.key.as_str() {
            "escape" if bare => {
                self.everyday.settings.listens = None;
            }
            "backspace" | "delete" if bare => {
                self.everyday.settings.listens = None;
                self.bind(command, None, None, cx);
            }
            _ => {
                let Some(keys) = pressed(k) else {
                    return true;
                };
                self.everyday.settings.listens = None;
                self.use_keys(command, keys, cx);
            }
        }
        cx.notify();
        true
    }

    fn use_keys(&mut self, command: &'static str, keys: String, cx: &mut Context<Self>) {
        use zephium_core::accelerator::{Accelerator, Platform};
        if Accelerator::parse(&keys, Platform::CURRENT)
            .is_none_or(|a| a.bindable(Platform::CURRENT).is_err())
        {
            self.everyday.settings.refused = Some((
                command,
                if cfg!(target_os = "macos") {
                    "These keys belong to the system or to writing. Add ⌘ or ⌃ to them."
                } else {
                    "These keys belong to the system or to writing. Add Ctrl to them."
                },
            ));
            return;
        }
        self.bind(command, Some(keys), None, cx);
    }

    fn key_clash(&self, command: &'static str, keys: &str) -> Option<Clash> {
        use zephium_core::commands;
        let map = &self.everyday.view.as_ref()?.settings.value.keymap;
        let other = map.iter().find(|e| {
            e.customizable && e.id != command && e.accelerator.as_deref() == Some(keys)
        })?;
        let owner = commands::get(&other.id)?;
        let action = commands::runs_as(owner.id);
        let with = KNOWN
            .iter()
            .find(|k| k.id == action)
            .map_or(owner.title, |k| k.name);
        Some(Clash {
            command,
            keys: keys.into(),
            owner: owner.id,
            with,
        })
    }

    fn bind(
        &mut self,
        command: &'static str,
        keys: Option<String>,
        mut replace: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        self.settings_escape(cx);
        if replace.is_none()
            && let Some(clash) = keys.as_deref().and_then(|k| self.key_clash(command, k))
        {
            let runs = zephium_core::commands::runs_as(clash.owner);
            if KNOWN.iter().any(|k| k.id == runs) {
                self.everyday.settings.clash = Some(clash);
                cx.notify();
                return;
            }
            // A command that does nothing here gives its keys up unasked.
            replace = Some(clash.owner);
        }
        let ticket = zephium_core::ids::ResourceId::generate();
        self.everyday.settings.key_save = Some(ticket);
        let profile = self.store.scope().0.profile;
        self.browse_then(
            Ask::Set(SettingChange::Bind {
                command: command.into(),
                accelerator: keys.clone(),
                replace,
            }),
            move |this, done, _| {
                if this.everyday.settings.key_save != Some(ticket)
                    || this.store.scope().0.profile != profile
                {
                    return;
                }
                this.everyday.settings.key_save = None;
                if let Err(words) = done {
                    if let Some(clash) = keys.as_deref().and_then(|k| this.key_clash(command, k))
                        && Some(clash.owner) != replace
                    {
                        this.everyday.settings.clash = Some(clash);
                    } else {
                        this.everyday.settings.refused = Some((command, words));
                    }
                }
            },
            cx,
        );
    }

    fn key_rows(&mut self, cx: &mut Context<Self>) -> Vec<(String, AnyElement)> {
        let keymap = self
            .everyday
            .view
            .as_ref()
            .map(|v| v.settings.value.keymap.clone())
            .unwrap_or_default();
        let place = &self.everyday.settings;
        let mut rows = Vec::new();
        for (n, known) in KNOWN.iter().enumerate() {
            let id = known.id;
            let entry = keymap.iter().find(|e| e.id == id);
            let keys = entry.and_then(|e| e.accelerator.as_deref().map(shown));
            let listening = place.listens.as_ref().is_some_and(|(l, _)| *l == id);
            let clash = place.clash.as_ref().filter(|c| c.command == id);
            let plate = match clash {
                Some(clash) => KeyPlate::new(("keys", n), known.name, Some(shown(&clash.keys))),
                None => KeyPlate::new(("keys", n), known.name, keys.clone()),
            }
            .listening(listening)
            .on_press(act(cx, move |this, window, cx| {
                if this.everyday.settings.listens.is_some() {
                    this.settings_escape(cx);
                } else {
                    this.listen_for_keys(id, window, cx)
                }
            }));
            let customized = entry.is_some_and(|e| e.customized);
            let control = div()
                .flex()
                .items_center()
                .gap(space::s4())
                .when(customized && clash.is_none() && !listening, |el| {
                    let default = entry.and_then(|e| e.default_accelerator.clone());
                    el.child(
                        Button::icon(("reset-keys", n), Sign::Reload, "Use the usual keys")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, _, cx| {
                                this.bind(id, default.clone(), None, cx)
                            })),
                    )
                })
                .when_some(clash, |el, clash| {
                    let keys = clash.keys.clone();
                    let owner = clash.owner;
                    el.child(
                        Button::new(("keep-keys", n), "Leave it")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, |this, _, cx| {
                                this.settings_escape(cx);
                            })),
                    )
                    .child(
                        Button::new(("take-keys", n), "Use it here")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, _, cx| {
                                this.bind(id, Some(keys.clone()), Some(owner), cx);
                            })),
                    )
                })
                .child(plate);
            let mut row = SettingRow::new(("command", n), known.name).control(control);
            if let Some(clash) = clash {
                row = row.about(format!(
                    "{} is assigned to “{}”.",
                    shown(&clash.keys),
                    clash.with
                ));
            } else if listening {
                row = row.about("Escape leaves it as it is. Delete takes the keys away.");
            } else if id == "launcher.toggle" {
                row = row.about(
                    "While Zephium is running. Press Delete while recording to turn it off.",
                );
            }
            row = row.error(
                place
                    .refused
                    .filter(|(refused, _)| *refused == id)
                    .map(|(_, why)| why)
                    .or_else(|| {
                        (id == "launcher.toggle" && crate::launcher::refused(cx))
                            .then_some("The system refused this shortcut. Choose another.")
                    }),
            );
            rows.push((
                format!(
                    "{} shortcut keyboard {} {}",
                    known.name,
                    known.group,
                    keys.unwrap_or_default()
                ),
                row.into_any_element(),
            ));
        }
        if keymap.iter().any(|entry| entry.customized) {
            let reset = Button::new("reset-all-keys", "Restore defaults…").on_press(act(
                cx,
                |this, w, cx| {
                    this.confirm_setting(
                        w,
                        "Remove all your custom keyboard shortcuts?".into(),
                        |this, cx| {
                            this.settings_escape(cx);
                            this.browse(Ask::Set(SettingChange::ResetKeys), cx);
                        },
                        cx,
                    );
                },
            ));
            rows.push((
                "restore reset all keyboard shortcuts defaults".into(),
                SettingRow::new("all-keys", "Custom shortcuts")
                    .control(reset)
                    .into_any_element(),
            ));
        }
        rows
    }

    // About -------------------------------------------------------------------

    /// None where this copy doesn't update itself.
    fn update_state(&self) -> Option<Update> {
        let view = self.everyday.view.as_ref()?;
        Some(*view.updates).filter(|s| *s != Update::Unavailable)
    }

    /// What the updater says, as a sentence and the one thing to do.
    pub(super) fn update_words(&self) -> (&'static str, Option<&'static str>) {
        match self.update_state() {
            None | Some(Update::Unavailable) => ("This copy doesn’t update itself.", None),
            Some(Update::Idle) if !self.is_on(P::Updates, true) => {
                ("You look for newer versions yourself.", Some("Look now"))
            }
            Some(Update::Idle | Update::Checking) => ("Looking for a newer version…", None),
            Some(Update::Available) => ("A newer version is coming in.", None),
            Some(Update::Current) => ("You have the newest version.", Some("Check again")),
            Some(Update::Ready) => ("A newer version is ready.", Some("Quit and update")),
            Some(Update::Failed) => (
                "The newest version couldn’t be checked. Look at your connection.",
                Some("Try again"),
            ),
        }
    }

    pub(super) fn update_pressed(&mut self, cx: &mut Context<Self>) {
        match self.update_state() {
            // A clean quit puts the new version in place.
            Some(Update::Ready) => crate::request_quit(cx),
            Some(Update::Idle | Update::Current | Update::Failed) => {
                self.browse(Ask::CheckUpdates, cx);
            }
            _ => {}
        }
    }

    fn about_rows(&mut self, cx: &mut Context<Self>) -> Vec<(String, AnyElement)> {
        let look = cx.look();
        let (words, action) = self.update_words();
        let update = self.update_state();
        let turns = action.is_none() && update.is_some();
        let mut version =
            SettingRow::new("version", concat!("Zephium ", env!("CARGO_PKG_VERSION"))).about(words);
        if turns {
            version = version.control(zephium_ui::parts::RunMark::new(
                zephium_ui::parts::RunState::Working(Turning::Going),
            ));
        } else if let Some(action) = action {
            version = version.control(
                Button::new("update", action)
                    .kind(if action == "Quit and update" {
                        ButtonKind::Main
                    } else {
                        ButtonKind::Usual
                    })
                    .on_press(act(cx, |this, _, cx| this.update_pressed(cx))),
            );
        }
        let mut rows = vec![("version update new".into(), version.into_any_element())];
        if update.is_some() {
            rows.push((
                "look for updates by itself automatic".into(),
                self.switch(
                    P::Updates,
                    "Look for updates",
                    self.is_on(P::Updates, true),
                    "Zephium looks for a newer version each time it opens, and puts it in place \
                     when you quit.",
                    cx,
                ),
            ));
        }
        rows.push(self.diagnostics_row(cx));
        if !self.show_more(&mut rows, "Credits and licences", cx) {
            return rows;
        }
        rows.push(self.licences_row(cx));
        let credit = |n: usize, name: &'static str, about: &'static str, url: &'static str| {
            (
                "credits licence license open source thanks".to_owned(),
                SettingRow::new(("credit", n), name)
                    .about(about)
                    .control(
                        Button::icon(("credit-open", n), Sign::Link, format!("Open {name}"))
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, window, cx| {
                                this.open_from_place(url.into(), name.into(), window, cx)
                            })),
                    )
                    .into_any_element(),
            )
        };
        rows.push((
            "credits licence license".into(),
            div()
                .px(space::s12())
                .pt(space::s16())
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child("Zephium is built on the work of others. Thank you.")
                .into_any_element(),
        ));
        rows.push(credit(
            0,
            "Icons by 480 Design",
            "Solar, linear style, with changes. Creative Commons Attribution 4.0.",
            "https://creativecommons.org/licenses/by/4.0/",
        ));
        rows.push(credit(
            1,
            "Geist by Vercel",
            "The typeface of Zephium. SIL Open Font License 1.1.",
            "https://openfontlicense.org/",
        ));
        rows.push(credit(
            2,
            "GPUI by Zed Industries",
            "Draws every part of this window. Apache License 2.0.",
            "https://www.gpui.rs/",
        ));
        rows.push(credit(
            3,
            "Filter lists by EasyList and uBlock Origin",
            "What blocks ads and trackers. Creative Commons BY-SA 3.0 and GPL 3.0.",
            "https://easylist.to/",
        ));
        rows
    }

    fn items(
        &mut self,
        only: Option<Group>,
        columns: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Item> {
        let mut items = Vec::new();
        for group in Group::ALL {
            if only.is_some_and(|only| only != group) {
                continue;
            }
            if self.store.link.private
                && matches!(group, Group::Account | Group::Agent | Group::Connections)
            {
                continue;
            }
            let rows = match group {
                Group::Account => self.account_rows(cx),
                Group::Languages => self.language_rows(cx),
                Group::Connections => self.connection_rows(window, cx),
                Group::General => self.general(window, cx),
                Group::Look => self.look_rows(columns, window, cx),
                Group::Profiles => self.profile_rows(cx),
                Group::Passwords
                    if only.is_none() && self.everyday.settings.group != Group::Passwords =>
                {
                    let row = SettingRow::new("manage-passwords", "Saved passwords").control(
                        Button::new("open-passwords", "Manage").on_press(act(cx, |this, w, cx| {
                            this.turn_group(Group::Passwords, w, cx)
                        })),
                    );
                    vec![
                        self.passkeys(cx),
                        (
                            "saved passwords sign in save fill never".to_owned(),
                            row.into_any_element(),
                        ),
                    ]
                }
                Group::Passwords => {
                    let mut rows = self.password_rows(cx);
                    rows.insert(0, self.passkeys(cx));
                    rows
                }
                Group::Search => self.search_rows(window, cx),
                Group::Privacy => self.privacy_rows(window, cx),
                Group::Agent => self.access_rows(only.is_some(), window, cx),
                Group::Extensions => self.extension_rows(window, cx),
                Group::Keys => self.key_rows(cx),
                Group::About => self.about_rows(cx),
            };
            items.extend(
                rows.into_iter()
                    .map(|(words, el)| Item { group, words, el }),
            );
        }
        items
    }

    pub(super) fn render_settings(
        &mut self,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wide = size::place().min(room);
        let find_hint = self.tr("Find a setting");
        let find = match &self.everyday.settings.find {
            Some(find) => find.clone(),
            None => {
                let find = cx.new(|cx| InputState::new(window, cx).placeholder(find_hint));
                cx.subscribe(&find, |this, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.places.scroll = Default::default();
                        cx.notify();
                    }
                })
                .detach();
                self.everyday.settings.find = Some(find.clone());
                find
            }
        };
        let words = find
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(128)
            .collect::<String>()
            .to_lowercase();
        let group = self.everyday.settings.group;
        let adjusting =
            words.is_empty() && group == Group::Look && self.everyday.settings.adjusting;
        let side = size::kept() * 2.6;
        let beside = adjusting && room >= wide + side + space::s24();
        let narrow = wide < size::place() * 0.7;
        let rail_width = size::kept() * 1.35;
        let content_width = wide
            - if narrow {
                Pixels::ZERO
            } else {
                rail_width + space::s24()
            };
        let columns =
            ((content_width - space::s12()) / (size::kept() + space::s24() + space::s12())) as u16;
        let columns = columns.clamp(1, 3);
        let wide = if beside {
            wide + side + space::s24()
        } else {
            wide
        };
        let body = if adjusting && !beside {
            self.adjustments(window, cx)
        } else if words.is_empty() {
            let rows = self.items(Some(group), columns, window, cx);
            let mut page = div().flex().flex_col().gap(space::s16()).pt(space::s4());
            let mut under = "";
            for (n, item) in rows.into_iter().enumerate() {
                if group == Group::Keys && n < KNOWN.len() && KNOWN[n].group != under {
                    under = KNOWN[n].group;
                    page = page.child(GroupHead::new(("key-group", n), under, 0));
                }
                page = page.child(item.el);
            }
            page
        } else {
            self.found_settings(columns, &words, window, cx)
        };
        let look = cx.look();
        let groups_for_window = Group::ALL.into_iter().filter(|g| {
            !self.store.link.private
                || !matches!(g, Group::Account | Group::Agent | Group::Connections)
        });
        let rail = groups_for_window.clone().map(|g| {
            ListRow::new(("group", g as usize), self.tr(g.name()))
                .lead(
                    Glyph::new(g.sign())
                        .size(size::icon_m())
                        .color(look.ink.secondary),
                )
                .chosen(g == group && words.is_empty())
                .on_press(act(cx, move |this, window, cx| {
                    this.turn_group(g, window, cx)
                }))
        });
        let head = PlaceHead::new(self.tr("Settings")).end(SearchField::field(
            &find,
            find_hint,
            "",
            size::kept() * 1.8,
        ));
        let groups = if narrow {
            let items = groups_for_window
                .map(|g| {
                    let item = MenuItem::new(("group-item", g as usize), self.tr(g.name()))
                        .sign(g.sign())
                        .on_press(act(cx, move |this, window, cx| {
                            this.turn_group(g, window, cx)
                        }));
                    if g == group {
                        item.ticked()
                    } else {
                        item
                    }
                })
                .collect();
            let title = self.tr(group.name());
            let menu = Menu::new("groups-menu", size::kept() * 1.7).group(items);
            div()
                .id("settings-rail-narrow")
                .px(space::s12())
                .child(Opens::new(
                    "groups-open",
                    move |open, press| {
                        MenuButton::new("groups", title)
                            .sign(group.sign())
                            .open(open)
                            .on_press(move |window, cx| press(window, cx))
                    },
                    Body::Menu(menu),
                ))
        } else {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .id("settings-rail")
                .overflow_y_scroll()
                .min_h_0()
                .gap(space::s2())
                .w(rail_width)
                .children(rail)
        };
        let sure = self
            .render_sure(cx)
            .or_else(|| self.render_profile_sheet(cx));
        let said = self.render_said(cx);
        let content = div()
            .id("settings-page")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.places.scroll)
            .child(body.pb(space::s32() * 2.));
        self.place_frame("settings", cx)
            .gap(space::s24())
            .child(div().flex_none().w(wide).mx_auto().child(head))
            .child(
                div()
                    .flex()
                    .when(narrow, |el| el.flex_col().gap(space::s12()))
                    .when(!narrow, |el| el.gap(space::s24()))
                    .flex_1()
                    .min_h_0()
                    .w(wide)
                    .mx_auto()
                    .child(groups)
                    .child(content)
                    .when(beside, |el| {
                        el.child(
                            div()
                                .id("theme-editor")
                                .w(side)
                                .flex_none()
                                .h_full()
                                .overflow_y_scroll()
                                .child(self.adjustments(window, cx).pb(space::s32())),
                        )
                    }),
            )
            .children(said)
            .children(sure)
            .into_any_element()
    }

    fn turn_group(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_escape(cx);
        self.everyday.settings.group = group;
        self.everyday.settings.expanded = false;
        self.places.scroll = Default::default();
        self.turned_to(group, cx);
        if let Some(find) = self.everyday.settings.find.clone() {
            find.update(cx, |find, cx| find.set_value("", window, cx));
        }
        cx.notify();
    }

    fn turned_to(&mut self, group: Group, cx: &mut Context<Self>) {
        self.everyday.passwords.leave();
        self.everyday.settings.account.leave();
        if group == Group::Account && !self.store.link.private {
            self.read_account(zephium_host::settings::account::Request::Read, cx);
        }
        if group == Group::Agent && !self.store.link.private && self.everyday.settings.agent.open {
            self.read_skills(None, cx);
        }
        if group == Group::Passwords {
            self.read_passwords(cx);
        }
    }

    /// Settings with these words anywhere, under the groups they belong to.
    fn found_settings(
        &mut self,
        columns: u16,
        words: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut page = div().flex().flex_col().gap(space::s16()).pt(space::s4());
        let mut under = None;
        let items = self.items(None, columns, window, cx);
        let mut rows = Vec::new();
        for item in items {
            let text = format!(
                "{} {} {}",
                item.words,
                item.group.name(),
                self.tr(item.group.name())
            )
            .to_lowercase();
            if words.split_whitespace().take(12).all(|w| text.contains(w)) {
                rows.push(item);
            }
        }
        if rows.is_empty() {
            return page.child(Empty::new(
                "No setting like that",
                "Try another word for it, like “dark” or “memory”.",
            ));
        }
        for item in rows {
            if under != Some(item.group) {
                under = Some(item.group);
                page = page.child(GroupHead::new(
                    ("found-group", item.group as usize),
                    self.tr(item.group.name()),
                    0,
                ));
            }
            page = page.child(item.el);
        }
        page
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// Looks for a setting, as from the keyboard.
    pub fn find_setting(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = self.everyday.settings.find.clone() {
            find.update(cx, |find, cx| {
                find.set_value(words.to_owned(), window, cx);
            });
            cx.notify();
        }
    }
    /// Starts changing the keys of a command, as a press on them does.
    pub fn change_keys(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(known) = KNOWN.iter().find(|k| k.id == command) {
            self.listen_for_keys(known.id, window, cx);
        }
    }
}

#[test]
fn replacing_an_alternate_rechecks_who_has_the_keys() -> anyhow::Result<()> {
    crate::shell::bench::run(|b| {
        let (alternate, action) = if cfg!(target_os = "macos") {
            ("tab.next.alt", "Next page")
        } else {
            ("nav.reload.alt", "Reload")
        };
        b.update(|s, _, cx| s.show_settings(Group::Keys, cx))?;
        b.settle(|_| true, |s| s.everyday.view.is_some())?;
        let keys = b.update(|s, _, cx| {
            let map = s.store.link.latest();
            let keys = map
                .settings
                .value
                .keymap
                .iter()
                .find(|e| e.id == alternate)
                .unwrap()
                .accelerator
                .clone()
                .unwrap();
            s.use_keys("tab.new", keys.clone(), cx);
            let clash = s.everyday.settings.clash.as_ref().unwrap();
            assert_eq!(clash.owner, alternate);
            assert_eq!(clash.with, action);
            s.browse(
                Ask::Set(SettingChange::Bind {
                    command: "find.show".into(),
                    accelerator: Some(keys.clone()),
                    replace: Some(alternate),
                }),
                cx,
            );
            keys
        })?;
        b.settle(
            |_| true,
            |s| {
                s.key_clash("tab.new", &keys)
                    .is_some_and(|c| c.owner == "find.show")
            },
        )?;
        b.update(|s, _, cx| {
            s.bind("tab.new", Some(keys.clone()), Some(alternate), cx);
        })?;
        b.settle(|_| true, |s| s.everyday.settings.key_save.is_none())?;
        b.read(|s| {
            let draft = s.everyday.settings.clash.as_ref().unwrap();
            assert_eq!(draft.owner, "find.show");
            assert_eq!(draft.command, "tab.new");
            assert_eq!(draft.keys, keys);
            assert_eq!(s.key_clash("tab.new", &keys).unwrap().owner, "find.show");
        });
        Ok(())
    })
}

#[test]
fn a_command_that_does_nothing_here_gives_up_its_keys_unasked() -> anyhow::Result<()> {
    crate::shell::bench::run(|b| {
        b.update(|s, _, cx| s.show_settings(Group::Keys, cx))?;
        b.settle(|_| true, |s| s.everyday.view.is_some())?;
        let (idle, keys) = b.update(|s, _, cx| {
            let map = s.store.link.latest();
            let (idle, keys) = map
                .settings
                .value
                .keymap
                .iter()
                .find_map(|e| {
                    let runs = zephium_core::commands::runs_as(&e.id);
                    let here = KNOWN.iter().any(|k| k.id == runs);
                    let keys = e.accelerator.clone()?;
                    (e.customizable && !here).then(|| (e.id.clone(), keys))
                })
                .unwrap();
            s.bind("tab.new", Some(keys.clone()), None, cx);
            assert!(s.everyday.settings.clash.is_none());
            (idle, keys)
        })?;
        b.settle(
            |_| true,
            |s| {
                let map = s.store.link.latest();
                let of = |id: &str| {
                    let entry = map.settings.value.keymap.iter().find(|e| e.id == id);
                    entry.and_then(|e| e.accelerator.clone())
                };
                of("tab.new").as_ref() == Some(&keys) && of(&idle).is_none()
            },
        )?;
        Ok(())
    })
}
