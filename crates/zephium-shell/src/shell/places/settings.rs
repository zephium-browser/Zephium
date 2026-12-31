//! Settings as a place. Each one is a sentence about what happens as it
//! stands, and changing it changes that at once. A setting that would do
//! nothing here is not shown.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement, Pixels, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_core::search::SearchEngine;
use zephium_host::contract::Ask;
use zephium_host::settings::SettingChange;
use zephium_host::updates::Status as Update;

use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::place::{Empty, PlaceHead};
use zephium_ui::parts::{
    Avatar, Badge, Body, Button, ButtonKind, ButtonSize, Chip, KeyPlate, ListRow, Menu, MenuButton,
    MenuItem, Opens, PictureTile, Scene, SceneCard, SearchField, SettingRow, Switch, TextBlock,
    TextField, Tone, Turning, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{line, motion, radius, size, space, text, ActiveLook as _, Look};

mod about;
mod account;
mod agent;
mod auth;
mod browser;
mod character;
mod clipboard;
mod controls;
mod destinations;
mod everywhere;
mod general;
mod languages;
mod launcher;
mod making;
mod permissions;
mod services;
mod shortcuts;
mod sites;
pub(in crate::shell) mod themes;
pub(super) use destinations::custom as own_search;

use super::hands::At;
use super::keys::{pressed, shown, KNOWN};
use super::settings_owned::Row;
use super::{act, Panel};
use crate::shell::Shell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Group {
    #[default]
    General,
    /// The person: the account and the profiles.
    Account,
    Look,
    Keys,
    Search,
    Sites,
    Privacy,
    Passwords,
    Extensions,
    Agent,
    Connections,
    About,
}

impl Group {
    /// As the index lists them, in groups of what is looked for together.
    const INDEX: [&'static [Self]; 5] = [
        &[Self::Account],
        &[Self::General, Self::Look, Self::Keys],
        &[
            Self::Search,
            Self::Sites,
            Self::Privacy,
            Self::Passwords,
            Self::Extensions,
        ],
        &[Self::Agent, Self::Connections],
        &[Self::About],
    ];
    fn all() -> impl Iterator<Item = Self> {
        Self::INDEX.into_iter().flatten().copied()
    }
    fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Account => "Account",
            Self::Connections => "Connections",
            Self::Look => "Look",
            Self::Passwords => "Passwords",
            Self::Search => "Search",
            Self::Sites => "Sites",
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
            Self::Look => Sign::Moon,
            Self::Passwords => Sign::Key,
            Self::Search => Sign::Search,
            Self::Sites => Sign::Page,
            Self::Privacy => Sign::Shield,
            Self::Agent => Sign::Agent,
            Self::Extensions => Sign::Canvas,
            Self::Keys => Sign::Keyboard,
            Self::About => Sign::Info,
        }
    }
}

/// Settings that belong together: a few rows on one panel, under what they
/// have in common.
struct Part {
    title: &'static str,
    rows: Vec<Row>,
    stands: Stands,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    Panel,
    /// Many short rows, like the keys.
    Close,
    /// What is on it is a picture of its own and needs no panel.
    Bare,
}

impl Part {
    fn new(title: &'static str, rows: Vec<Row>) -> Self {
        Self {
            title,
            rows,
            stands: Stands::Panel,
        }
    }
    fn close(mut self) -> Self {
        self.stands = Stands::Close;
        self
    }
    fn bare(mut self) -> Self {
        self.stands = Stands::Bare;
        self
    }
}

/// One panel with its rows, a hairline between them.
fn panel(rows: impl IntoIterator<Item = AnyElement>, stands: Stands, cx: &App) -> gpui::Div {
    let look = cx.look();
    if stands == Stands::Bare {
        return div().flex().flex_col().gap(space::s12()).children(rows);
    }
    let air = if stands == Stands::Close {
        space::s6()
    } else {
        space::s12() - space::s2()
    };
    div()
        .flex()
        .flex_col()
        .flex_none()
        .bg(look.tone.raised)
        .lit(radius::card(), look.edge(Relief::Level, Reach::Panel))
        .children(rows.into_iter().enumerate().map(|(n, row)| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .when(n > 0, |el| {
                    el.child(div().h(line::edge()).mx(space::s12()).bg(look.guide))
                })
                .child(div().py(air).child(row))
        }))
}

/// A row the eye is led to: it comes into view and lights up once.
fn land(row: AnyElement, anchor: gpui::ScrollAnchor, look: &Look) -> AnyElement {
    use gpui::{Animation, AnimationExt as _};
    let light = look.fill.hover;
    let still = look.reduce_motion;
    let wash = div()
        .absolute()
        .inset_0()
        .my(-space::s6())
        .mx(space::s4())
        .rounded(radius::groove());
    div()
        .relative()
        .flex()
        .flex_col()
        .child(
            div()
                .id("landed")
                .absolute()
                .left_0()
                .top(-space::s32())
                .size(line::edge())
                .anchor_scroll(Some(anchor)),
        )
        .child(wash.with_animation(
            "landed-light",
            Animation::new(motion::fresh()),
            move |el, part| {
                // Held for a moment, then gone.
                let left = if still { 1. } else { (1. - part) * 2. };
                el.bg(light.opacity(left.clamp(0., 1.)))
            },
        ))
        .child(row)
        .into_any_element()
}

/// Where a search came down: its row is brought into view and lights up once.
struct Landed {
    words: String,
    anchor: gpui::ScrollAnchor,
    seen: bool,
}

/// What scrolls away goes under the name of its page, not off an edge.
fn veil(look: &Look) -> gpui::Div {
    let ground = look.tone.well;
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(space::s16())
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(ground, 0.),
            gpui::linear_color_stop(ground.opacity(0.), 1.),
        ))
}

/// A value that opens the few it can be.
fn choice(
    id: impl Into<gpui::ElementId>,
    now: &'static str,
    of: Vec<(
        &'static str,
        bool,
        impl Fn(&mut Window, &mut gpui::App) + 'static,
    )>,
) -> AnyElement {
    let id = id.into();
    let part = |name: &'static str| gpui::ElementId::from((id.clone(), name));
    let items = of.into_iter().map(|(word, chosen, press)| {
        let item = MenuItem::new(part(word), word).on_press(press);
        if chosen {
            item.ticked()
        } else {
            item
        }
    });
    let menu = Menu::new(part("menu"), size::kept() * 1.7).group(items.collect());
    let value = part("value");
    Opens::new(
        part("open"),
        move |open, press| {
            MenuButton::new(value.clone(), now)
                .open(open)
                .on_press(move |w, cx| press(w, cx))
        },
        Body::Menu(menu),
    )
    .anchor(gpui::Anchor::TopRight)
    .into_any_element()
}

/// How wide the index is, and the page beside it.
fn index_width() -> Pixels {
    size::kept() * 1.5
}
fn page_width() -> Pixels {
    size::kept() * 5.
}

/// Keys just pressed that another command has.
struct Clash {
    command: &'static str,
    keys: String,
    owner: &'static str,
    with: SharedString,
    /// They open this from every app.
    own: Option<String>,
}

#[derive(Default)]
pub(in crate::shell) struct Place {
    group: Group,
    /// Pages to start with are being chosen, and there are none yet.
    choosing: bool,
    /// A search engine of one's own was chosen that has no address yet.
    own_engine: bool,
    /// A kind of proxy was chosen that still needs its address.
    proxying: Option<&'static str>,
    controls: controls::Controls,
    account: account::State,
    services: services::State,
    auth: Option<auth::Form>,
    agent: agent::State,
    clearing_memory: bool,
    naming: bool,
    /// Any colour at all is being chosen as the accent.
    own_accent: bool,
    preview: Option<zephium_ui::recipe::Library>,
    edit_generation: u64,
    saving_startup: Option<gpui::EntityId>,
    sites: sites::State,
    /// Zephium's own mark, for About.
    mark: Option<Option<std::sync::Arc<gpui::RenderImage>>>,
    editing: Option<String>,
    transfer: Option<gpui::Task<()>>,
    pub(super) find: Option<Entity<InputState>>,
    /// The search has the keys because the page opened, not by a choice.
    offered: bool,
    /// The character on the page of the agent, while that page is open.
    creature: Option<Entity<crate::shell::creature::Creature>>,
    /// It slept because the agent was off.
    slept: bool,
    /// The first panel of what was found, for the keyboard to go into.
    found: Option<gpui::FocusHandle>,
    /// The setting a search led to, by its words, until something else is
    /// turned to.
    landed: Option<Landed>,
    /// The command that gets the next keys pressed.
    listens: Option<(&'static str, gpui::Subscription)>,
    clash: Option<Clash>,
    /// What the next key pressed opens from every app.
    gives: Option<everywhere::Gives>,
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
        self.offered = false;
        self.creature = None;
        self.found = None;
        self.choosing = false;
        self.proxying = None;
        self.own_engine = false;
        self.naming = false;
        self.own_accent = false;
        self.controls = Default::default();
        self.sites = Default::default();
        self.transfer = None;
        self.listens = None;
        self.landed = None;
        self.clash = None;
        self.gives = None;
        self.key_save = None;
        self.refused = None;
        self.saving_startup = None;
        self.typed.clear();
        self.editing = None;
    }

    /// What was being written there is let go.
    pub(super) fn forget(&mut self, what: &str) {
        self.typed.remove(what);
    }
}

const ZOOMS: [u16; 11] = zephium_core::zoom::DEFAULTS;

impl Shell {
    fn value(&self, what: P) -> Option<V> {
        let view = self.everyday.view.as_ref()?;
        view.settings.value.values.get(&what).cloned()
    }

    pub(in crate::shell) fn is_on(&self, what: P, otherwise: bool) -> bool {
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
        let name = self.word(P::CharacterName, "");
        if crate::shell::creature::choose(&self.word(P::Character, ""), name) {
            self.answer_layer.update(cx, |_, cx| cx.notify());
        }
        self.wear_theme(cx);
        self.follow_keys(cx);
    }

    /// Which group of the settings was opened last.
    pub(in crate::shell) fn settings_group(&self) -> Group {
        self.everyday.settings.group
    }

    /// Opens settings at one of their groups.
    pub fn show_settings(&mut self, group: Group, cx: &mut Context<Self>) {
        self.show_panel(Some(Panel::Settings), cx);
        self.everyday.settings.group = group;
        self.places.hands.middle.scroll = Default::default();
        self.turned_to(group, cx);
        cx.notify();
    }

    pub(super) fn leave_account(&mut self) {
        self.everyday.settings.gives = None;
        self.everyday.settings.account.leave();
        self.everyday.settings.services.leave();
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
        if std::mem::take(&mut place.naming) || place.sites.fold() || place.editing.take().is_some()
        {
            cx.notify();
            return true;
        }
        self.settings_escape(cx)
    }

    pub(super) fn settings_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let place = &mut self.everyday.settings;
        place.key_save = None;
        let left = self.everyday.passwords.files.cancel()
            || place.refused.take().is_some()
            || place.gives.take().is_some()
            || place.clash.take().is_some()
            || place.listens.take().is_some();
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
        let row = SettingRow::new(("set", what as usize), self.tr(name));
        let row = if about.is_empty() {
            row
        } else {
            row.about(about.to_owned())
        };
        row.control(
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
            || "Set a voice shortcut in Shortcuts.".to_owned(),
            |keys| format!("Hold {keys} to talk, or tap to start and stop."),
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
        let menu = Menu::new(("options", what as usize), size::kept() * 1.7).group(items);
        let row = SettingRow::new(("set", what as usize), self.tr(name));
        let row = if about.is_empty() {
            row
        } else {
            row.about(about)
        };
        row.control(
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
        let profile = self.store.scope().0.profile;
        self.everyday.settings.transfer = Some(cx.spawn(async move |this, cx| {
            if choice.await == Ok(1) {
                let _ = this.update(cx, |this, cx| {
                    // What was agreed to is done to the profile it was asked
                    // about, or not at all.
                    if this.store.state.settings.revision == revision
                        && this.store.scope().0.profile == profile
                    {
                        run(this, cx);
                    } else {
                        this.notice("Settings changed. Try again.", cx);
                    }
                });
            }
        }));
    }

    fn group_parts(
        &mut self,
        group: Group,
        columns: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Part> {
        match group {
            Group::Account => {
                let mut parts = self.account_parts(cx);
                parts.insert(1, Part::new("Profiles", self.profile_rows(cx)));
                parts
            }
            Group::General => self.general_parts(window, cx),
            Group::Look => self.look_parts(columns, window, cx),
            Group::Keys => self.key_parts(window, cx),
            Group::Search => self.search_parts(window, cx),
            Group::Privacy => self.privacy_parts(window, cx),
            Group::Sites => self.site_parts(window, cx),
            Group::Passwords => self.password_parts(cx),
            Group::Extensions => vec![Part::new("", self.extension_rows(cx))],
            Group::Agent => self.agent_parts(window, cx),
            Group::Connections => self.connection_parts(cx),
            Group::About => self.about_parts(cx),
        }
    }

    /// Every part of one page, one under the other.
    fn settings_page(
        &mut self,
        parts: Vec<Part>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let look = cx.look();
        let landed = self.everyday.settings.landed.as_mut().map(|landed| {
            if !std::mem::replace(&mut landed.seen, true) {
                landed.anchor.scroll_to(window, cx);
            }
            (landed.words.clone(), landed.anchor.clone())
        });
        let parts = parts.into_iter().filter(|part| !part.rows.is_empty());
        div()
            .flex()
            .flex_col()
            .gap(space::s24())
            .children(parts.map(|part| {
                let title = (!part.title.is_empty()).then(|| {
                    div()
                        .id(SharedString::from(format!("part-{}", part.title)))
                        .role(Role::Heading)
                        .px(space::s12())
                        .step(text::label())
                        .text_color(look.ink.secondary)
                        .child(self.tr(part.title))
                });
                let rows = part.rows.into_iter().map(|(words, row)| match &landed {
                    Some((here, anchor)) if *here == words => land(row, anchor.clone(), &look),
                    _ => row,
                });
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(space::s8())
                    .children(title)
                    .child(panel(rows, part.stands, cx))
            }))
    }

    pub(super) fn render_settings(
        &mut self,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let find_hint = self.tr("Find a setting");
        let find = match &self.everyday.settings.find {
            Some(find) => find.clone(),
            None => {
                let find = cx.new(|cx| InputState::new(window, cx).placeholder(find_hint));
                cx.subscribe_in(
                    &find,
                    window,
                    |this, field, event: &InputEvent, window, cx| {
                        match event {
                            InputEvent::Change => {
                                this.everyday.settings.offered &= field.read(cx).value().is_empty();
                                this.places.hands.middle.scroll = Default::default();
                                cx.notify();
                            }
                            // On to the control of what was found first.
                            InputEvent::PressEnter { .. } => {
                                if let Some(found) = this.everyday.settings.found.clone() {
                                    found.focus(window, cx);
                                    window.focus_next(cx);
                                }
                            }
                            InputEvent::Blur => this.everyday.settings.offered = false,
                            InputEvent::Focus => {}
                        }
                    },
                )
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
        if words.is_empty() {
            self.everyday.settings.found = None;
        }
        let group = self.everyday.settings.group;
        let gap = space::s32();
        let narrow = room < index_width() + gap + page_width() * 0.8;
        let page = if narrow {
            page_width().min(room)
        } else {
            page_width().min(room - index_width() - gap)
        };
        let wide = if narrow {
            page
        } else {
            index_width() + gap + page
        };
        let columns = ((page + space::s12()) / (size::kept() * 1.4 + space::s12())) as u16;
        let columns = columns.clamp(1, 4);
        let title = if words.is_empty() {
            self.tr(group.name())
        } else {
            self.tr("Settings")
        };
        let content = if group == Group::Passwords
            && words.is_empty()
            && let Some(list) = self.password_list(page, window, cx)
        {
            list
        } else {
            let body = if words.is_empty() {
                let parts = self.group_parts(group, columns, window, cx);
                self.settings_page(parts, window, cx)
            } else {
                self.found_settings(columns, &words, window, cx)
            };
            div()
                .id("settings-page")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.places.hands.middle.scroll)
                .child(body.pt(space::s16()).pb(space::s32() * 2.))
                .into_any_element()
        };
        let index = if narrow {
            self.settings_menu(group, &find, find_hint, cx)
        } else {
            self.settings_index(group, words.is_empty(), &find, find_hint, cx)
        };
        let sure = self
            .render_sure(wide, cx)
            .or_else(|| self.render_profile_sheet(cx));
        let said = self.render_said(gpui::px(0.), cx);
        self.place_frame(At::Middle, "settings", cx)
            .child(
                div()
                    .flex()
                    .when(narrow, |el| el.flex_col().gap(space::s12()))
                    .when(!narrow, |el| el.gap(gap))
                    .flex_1()
                    .min_h_0()
                    .w(wide)
                    .mx_auto()
                    .child(index)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .when(!narrow || !words.is_empty(), |el| {
                                el.child(PlaceHead::new(title))
                            })
                            .child(
                                div()
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h_0()
                                    .child(content)
                                    .child(veil(&cx.look())),
                            ),
                    ),
            )
            .children(said)
            .children(sure)
            .into_any_element()
    }

    /// Where to look, beside the page: the field, then every page.
    fn settings_index(
        &self,
        group: Group,
        settled: bool,
        find: &Entity<InputState>,
        hint: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (name, face) = self.whose();
        let clusters = Group::INDEX.into_iter().map(|cluster| {
            div()
                .flex()
                .flex_col()
                .gap(space::s2())
                .children(cluster.iter().map(|&g| {
                    let row = if g == Group::Account {
                        ListRow::new(("group", g as usize), name.clone()).lead(
                            // As wide as the signs, so every name starts in
                            // the same line.
                            div().w(size::icon_m()).child(
                                div().mx(-space::s2()).child(
                                    Avatar::new(name.clone())
                                        .face(face.clone())
                                        .size(size::icon_l()),
                                ),
                            ),
                        )
                    } else {
                        ListRow::new(("group", g as usize), self.tr(g.name())).lead(
                            Glyph::new(g.sign())
                                .size(size::icon_m())
                                .color(cx.look().ink.secondary),
                        )
                    };
                    row.chosen(g == group && settled)
                        .on_press(act(cx, move |this, window, cx| {
                            this.turn_group(g, window, cx)
                        }))
                }))
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(index_width())
            .min_h_0()
            .gap(space::s16())
            .child(
                SearchField::field(find, hint, "", index_width())
                    .quiet(self.everyday.settings.offered),
            )
            .child(
                div()
                    .id("settings-rail")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(space::s12())
                    .children(clusters),
            )
            .into_any_element()
    }

    /// The same in one line, where there is no room beside the page.
    fn settings_menu(
        &self,
        group: Group,
        find: &Entity<InputState>,
        hint: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut menu = Menu::new("groups-menu", size::kept() * 1.7);
        for cluster in Group::INDEX {
            let items = cluster.iter().map(|&g| {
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
            });
            menu = menu.group(items.collect());
        }
        let title = self.tr(group.name());
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(space::s12())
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
            .child(
                SearchField::field(find, hint, "", size::kept() * 1.7)
                    .quiet(self.everyday.settings.offered),
            )
            .into_any_element()
    }

    /// The keys are for finding a setting until something else is pressed.
    pub(super) fn focus_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = self.everyday.settings.find.clone() {
            self.everyday.settings.offered = true;
            find.update(cx, |find, cx| find.focus(window, cx));
        }
    }

    pub(super) fn turn_group(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_escape(cx);
        self.everyday.settings.group = group;
        self.everyday.settings.landed = None;
        self.places.hands.middle.scroll = Default::default();
        self.turned_to(group, cx);
        if let Some(find) = self.everyday.settings.find.clone() {
            find.update(cx, |find, cx| find.set_value("", window, cx));
        }
        cx.notify();
    }

    pub(super) fn password_header(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let parts = self.password_parts(cx);
        self.settings_page(parts, window, cx)
            .w_full()
            .pt(space::s16())
            .pb(space::s24())
            .into_any_element()
    }

    fn password_parts(&mut self, cx: &mut Context<Self>) -> Vec<Part> {
        let [mut rows, kept] = self.password_rows(cx);
        rows.push(self.passkeys(cx));
        vec![Part::new("", rows), Part::new("Saved passwords", kept)]
    }

    /// Turns to a page, at one of its settings.
    fn land_on(
        &mut self,
        group: Group,
        words: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.turn_group(group, window, cx);
        self.everyday.settings.landed = words.map(|words| Landed {
            words,
            anchor: gpui::ScrollAnchor::for_handle(self.places.hands.middle.scroll.clone()),
            seen: false,
        });
    }

    /// What a page needs to know, it asks for when it is turned to.
    fn turned_to(&mut self, group: Group, cx: &mut Context<Self>) {
        use zephium_host::settings::account::Request;
        self.everyday.passwords.leave();
        self.leave_account();
        match group {
            Group::Account => self.read_account(Request::Read, cx),
            Group::Agent => {
                self.read_account(Request::Models, cx);
                self.read_skills(None, cx);
            }
            Group::Passwords => {
                self.read_passwords(cx);
                self.read_passkeys();
            }
            Group::Connections => {
                self.read_provider(cx);
                self.read_services(cx);
            }
            Group::Keys => crate::launcher::look_after(cx),
            _ => {}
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
        let mut page = div().flex().flex_col().gap(space::s24());
        let mut any = false;
        let into = cx.focus_handle();
        self.everyday.settings.found = None;
        for group in Group::all() {
            let name = self.tr(group.name());
            let mut found = Vec::new();
            let mut first = None;
            for part in self.group_parts(group, columns, window, cx) {
                let around = format!("{} {name} {}", group.name(), part.title);
                found.extend(part.rows.into_iter().filter_map(|(about, row)| {
                    let text = format!("{about} {around}").to_lowercase();
                    let fits = words.split_whitespace().take(12).all(|w| text.contains(w));
                    if fits && first.is_none() {
                        first = Some(about.clone());
                    }
                    fits.then_some(row)
                }));
            }
            if found.is_empty() {
                continue;
            }
            let panel = panel(found, Stands::Panel, cx);
            let panel = if std::mem::replace(&mut any, true) {
                panel.into_any_element()
            } else {
                self.everyday.settings.found = Some(into.clone());
                panel.track_focus(&into).into_any_element()
            };
            let head = Button::new(("found-group", group as usize), name)
                .sign(group.sign())
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(act(cx, move |this, window, cx| {
                    this.land_on(group, first.clone(), window, cx)
                }));
            page = page.child(
                div()
                    // Sites and Agent both show "The agent can read". Keep each
                    // group's row and control IDs local when search joins them.
                    .id(("settings-results", group as usize))
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(space::s6())
                    .child(div().flex().px(space::s4()).child(head))
                    .child(panel),
            );
        }
        if !any {
            page = page.child(Empty::new(
                "No setting like that",
                "Try another word for it, like “dark” or “memory”.",
            ));
        }
        page
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// Turns to a page at the setting found by exactly these words.
    pub fn land_setting(
        &mut self,
        group: Group,
        words: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.land_on(group, Some(words.to_owned()), window, cx)
    }

    /// Looks for a setting, as from the keyboard.
    pub fn find_setting(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = self.everyday.settings.find.clone() {
            find.update(cx, |find, cx| {
                find.set_value(words.to_owned(), window, cx);
            });
            cx.notify();
        }
    }
}

#[test]
fn shortcut_page_and_search_keep_both_site_controls_accessible() -> anyhow::Result<()> {
    use crate::shell::{bench, Chrome};

    for chrome in [Chrome::Mac, Chrome::Windows] {
        bench::run_window(bench::Stage::default(), chrome, false, |b| {
            b.cx.simulate_accessibility_activation(b.window);
            b.update(|s, _, cx| s.show_settings(Group::Keys, cx))?;
            b.settle(|_| true, |s| s.everyday.view.is_some())?;
            let query = "launcher";
            let prefixes = (0..=query.len()).map(|end| &query[..end]);
            let singles = "abcdefghijklmnopqrstuvwxyz0123456789";
            for words in prefixes.chain((0..singles.len()).map(|i| &singles[i..i + 1])) {
                if !words.is_empty() {
                    b.update(|s, w, cx| s.find_setting(words, w, cx))?;
                }
                b.cx.run_until_parked();
                let tree = b.cx.update_window(b.window, |_, w, cx| {
                    w.simulate_next_frame(cx);
                    w.refresh();
                    w.draw(cx).clear(cx);
                    w.debug_a11y_tree_json()
                        .expect("settings accessibility tree")
                })?;
                let tree: serde_json::Value = serde_json::from_str(&tree)?;
                let nodes = tree["nodes"].as_object().unwrap();
                let mut ids = std::collections::HashSet::new();
                for node in nodes.values() {
                    let id = node["accesskit_id"].as_str().unwrap();
                    assert!(ids.insert(id), "duplicate {id} for {words:?} on {chrome:?}");
                }
                let rows = |name: &str| {
                    nodes
                        .values()
                        .filter(|n| n["aria"]["role"] == "Group" && n["aria"]["label"] == name)
                        .count()
                };
                if query.starts_with(words) {
                    assert_eq!(rows("Launcher"), 1, "{words:?} on {chrome:?}");
                }
                if words == "l" {
                    assert_eq!(rows("The agent can read"), 2);
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}
