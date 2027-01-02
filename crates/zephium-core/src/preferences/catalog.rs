//! Settings a person can change. Internal notices and retired layout flags
//! remain readable by the legacy preference migration.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValueKind {
    Switch,
    Number,
    Choice(&'static [&'static str]),
    Text,
    Lines,
}
#[derive(Clone, PartialEq, Eq)]
pub enum PreferenceValue {
    Switch(bool),
    Number(u16),
    Text(String),
}
pub struct SettingSpec {
    pub key: Preference,
    pub name: &'static str,
    pub group: &'static str,
    pub explanation: &'static str,
    pub kind: ValueKind,
    pub available: bool,
    default: fn() -> PreferenceValue,
    validate: fn(&str) -> bool,
}
macro_rules! catalog {
    ($($group:literal { $($id:ident $name:literal $kind:expr, $default:expr $(, available=$available:expr)? $(, check=$check:expr)? => $text:literal;)* })*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
        #[repr(usize)]
        pub enum Preference { $($($id,)*)* }

        pub static SETTINGS: &[SettingSpec] = &[$($(SettingSpec {
            key: Preference::$id,
            name: $name,
            group: $group,
            explanation: $text,
            kind: $kind,
            default: || $default,
            available: catalog!(@available $($available)?),
            validate: catalog!(@validate $($check)?),
        },)*)*];
        pub const KEYS:&[&str]=&[$($($name,)*)* "ui.newtab-greeting", "ui.newtab-name", "ui.newtab-clock", "ui.newtab-clock-format", "ui.newtab-tasks", "ui.newtab-background", "ui.newtab-image", "ui.newtab-dim", "ui.newtab-wordmark", "ui.newtab-trackers", "ui.newtab-focus", "ui.tab-layout", "ui.text-size", "notice.desk-intro", "notice.seen-version", "notice.security-dismissed", "home.mode"];
    };
    (@validate) => { |_|true };
    (@validate $check:expr) => { $check };
    (@available) => { true };
    (@available $value:expr) => { $value };
}
impl SettingSpec {
    pub fn default_value(&self) -> PreferenceValue {
        (self.default)()
    }
    pub fn accepts(&self, value: &str) -> bool {
        if value.len() > 65_536 {
            return false;
        }
        let typed = match self.kind {
            Choice(choices) => choices.contains(&value),
            Switch => matches!(value, "true" | "false"),
            Number => value.parse::<u16>().is_ok_and(|n| value == n.to_string()),
            Text | Lines => true,
        };
        typed && (self.validate)(value)
    }
}
impl Preference {
    pub fn named(name: &str) -> Option<Self> {
        SETTINGS.iter().find(|s| s.name == name).map(|s| s.key)
    }

    pub fn spec(self) -> &'static SettingSpec {
        &SETTINGS[self as usize]
    }
    pub fn decode(self, value: &str) -> Option<PreferenceValue> {
        if !self.spec().accepts(value) {
            return None;
        }
        Some(match self.spec().kind {
            Switch => PreferenceValue::Switch(value.parse().ok()?),
            Number => PreferenceValue::Number(value.parse().ok()?),
            _ => PreferenceValue::Text(value.into()),
        })
    }
    pub fn encode(self, value: &PreferenceValue) -> Option<String> {
        let text = match value {
            PreferenceValue::Switch(b) => b.to_string(),
            PreferenceValue::Number(n) => n.to_string(),
            PreferenceValue::Text(t) => t.clone(),
        };
        (self.decode(&text)?.eq(value)).then_some(text)
    }
}
fn startup(value: &str) -> bool {
    let lines: Vec<&str> = value.lines().collect();
    lines.len() <= super::MAX_STARTUP_PAGES
        && !value.ends_with('\n')
        && lines.iter().enumerate().all(|(index, line)| {
            crate::navigation::web_address(line).is_some_and(|page| {
                !lines[..index]
                    .iter()
                    .any(|earlier| crate::navigation::web_address(earlier).as_ref() == Some(&page))
            })
        })
}

fn sites(value: &str) -> bool {
    let sites: Vec<&str> = value.lines().collect();
    sites.len() <= crate::time::MAX_BLOCKED_SITES
        && !value.ends_with('\n')
        && sites.iter().enumerate().all(|(index, site)| {
            crate::time::normalize_site(site).as_deref() == Some(*site)
                && !sites[..index].contains(site)
        })
}

fn models(value: &str) -> bool {
    let ids: Vec<&str> = value.lines().collect();
    ids.len() <= 64
        && !value.ends_with('\n')
        && ids.iter().enumerate().all(|(index, id)| {
            !id.is_empty()
                && id.len() <= 160
                && id.bytes().all(|byte| byte.is_ascii_graphic())
                && !ids[..index].contains(id)
        })
}

use ValueKind::*;
catalog! {
    "Start" {
        FirstStart "onboarding" Choice(&["pending", "done"]), PreferenceValue::Text("done".into()) => "Show the first start again.";
    }
    "Appearance" {
        Appearance "appearance" Choice(&["system", "light", "dark"]), PreferenceValue::Text("system".into()) => "Follow the system or choose light or dark windows.";
        Accent "ui.accent" Choice(&["graphite", "sky", "sage", "rose", "amber", "teal", "lavender", "orchid"]), PreferenceValue::Text("graphite".into()) => "Choose the colour for selected controls.";
        Material "ui.material" Choice(&["auto", "liquid_glass", "vibrancy", "acrylic", "mica", "mica_alt", "none"]), PreferenceValue::Text("auto".into()) => "Choose how the window background blends with the desktop.";
        Motion "ui.reduce-motion" Switch, PreferenceValue::Switch(false) => "Reduce movement between views.";
        PageLanguage "pages.language" Choice(super::LANGUAGES), PreferenceValue::Text("system".into()) => "Offer a preferred language to new pages.";
        Spelling "pages.spelling" Switch, PreferenceValue::Switch(true) => "Ask new pages to use system spelling.";
        Language "ui.language" Choice(super::LANGUAGES), PreferenceValue::Text("system".into()) => "Choose the language of menus and controls.";
        Density "ui.density" Choice(&["comfortable", "compact"]), PreferenceValue::Text("comfortable".into()) => "Change the space between controls.";
        Contrast "ui.contrast" Switch, PreferenceValue::Switch(false) => "Make edges and text easier to see.";
        Styles "ui.styles" Text, PreferenceValue::Text(String::new()) => "Choose themes for your spaces.";
        Theme "ui.theme" Text, PreferenceValue::Text(crate::theme::DEFAULT.into()), check=crate::theme::theme_allowed => "Choose the window theme.";
        CustomTheme "ui.theme-custom" Text, PreferenceValue::Text("".into()), check=|v|v.is_empty() || crate::theme::parse_custom(v).is_some() => "Set custom colours for the window.";
        ThemeContrast "ui.theme-contrast" Text, PreferenceValue::Text("50".into()), check=crate::theme::contrast_allowed => "Adjust the contrast of the current theme.";
        Tint "ui.window-tint" Number, PreferenceValue::Number(0), check=|v|v.parse().is_ok_and(|n:u8|n<=100) => "Choose how strongly the theme colours the window.";
        Font "ui.font" Choice(&["system", "rounded", "serif", "mono"]), PreferenceValue::Text("system".into()) => "Choose a font for the interface.";
        FontSize "ui.font-size" Number, PreferenceValue::Number(14), check=|v|matches!(v,"13"|"14"|"15") => "Set the size of interface text.";
        CodeFont "ui.code-font" Choice(super::CODE_FONTS), PreferenceValue::Text("system".into()) => "Choose the font for code.";
        Sidebar "sidebar.mode" Choice(&["default", "compact", "hidden"]), PreferenceValue::Text("default".into()) => "Choose how much of the sidebar to show.";
        SidebarRows "sidebar.rows" Lines, PreferenceValue::Text(String::new()), check=|v| v.lines().count()<=512 && v.lines().all(|l|l.split_once(' ').is_some_and(|(id,flags)|id.parse::<u128>().is_ok() && flags.parse::<u8>().is_ok_and(|n|n<24))) => "Remember folded workspaces and their symbols.";
        Tools "toolbar.tools" Lines, PreferenceValue::Text(String::new()), check=|v| v.lines().count()<=8 && v.lines().all(|l|matches!(l,"history"|"bookmarks"|"downloads"|"extensions"|"passwords")) => "Remember what stays in the toolbar.";
        Width "sidebar.width" Number, PreferenceValue::Number(280), check=|v|v.parse().is_ok_and(|n:u16|(180..=460).contains(&n)) => "Set the width of the open sidebar.";
    }
    "Voice" {
        VoiceLanguage "voice.language" Choice(super::LANGUAGES), PreferenceValue::Text("system".into()) => "Choose the language you speak.";
        SpeakAnswers "voice.answers" Switch, PreferenceValue::Switch(false) => "Read a short answer when you ask by voice.";
    }
    "Search" {
        Engine "search.engine" Text, PreferenceValue::Text(crate::search::SearchEngine::default().id().into()), check=|v|crate::search::SearchEngine::from_id(v).is_some() => "Choose where web searches go.";
        Map "search.map" Choice(&["on", "off"]), PreferenceValue::Text("on".into()) => "Show web results on a map.";
        Shortcuts "search.shortcuts" Text, PreferenceValue::Text("".into()), check=|v|crate::search::ShortcutRegistry::from_setting(v).is_some() => "Assign short names to search destinations.";
        CustomSearch "search.custom-url" Text, PreferenceValue::Text("".into()), check=|v|v.is_empty() || crate::search::valid_template(v) => "Set the address template for a custom search.";
        Suggestions "search.suggestions" Switch, PreferenceValue::Switch(true) => "Request web suggestions while you type.";
        ShortAnswers "search.short-answers" Switch, PreferenceValue::Switch(false) => "Answer a question in two sentences from the pages found.";
        CurrencyRates "search.currency-rates" Switch, PreferenceValue::Switch(true) => "Update exchange rates once a day for currency conversions.";
        History "search.history" Switch, PreferenceValue::Switch(true) => "Include visited pages in suggestions.";
    }
    "Pages" {
        Zoom "zoom.default" Number, PreferenceValue::Number(100), check=|v|v.parse().is_ok_and(|n|crate::zoom::DEFAULTS.contains(&n)) => "Set the zoom for sites without a saved level.";
        Position "tabs.new-position" Choice(&["end", "after-current"]), PreferenceValue::Text("end".into()) => "Place new pages beside the current page or at the end.";
        External "tabs.external-position" Choice(&["new-tab", "end", "after-current", "mini"]), PreferenceValue::Text("new-tab".into()) => "Choose where links from other applications open.";
        Close "tabs.after-close" Choice(&["next", "previous", "recent"]), PreferenceValue::Text("next".into()) => "Choose which page appears when you close one.";
        CloseButton "tabs.close-button" Choice(&["hover", "always"]), PreferenceValue::Text("hover".into()) => "Show the close button always or only on hover.";
        SwitchOpen "tabs.switch-to-open" Switch, PreferenceValue::Switch(false) => "Switch to a page that is already open.";
        Pip "tabs.automatic-pip" Switch, PreferenceValue::Switch(false) => "Keep video in a small window when you leave a page.";
        Startup "tabs.startup" Choice(&["continue", "new-tab", "pages"]), PreferenceValue::Text("continue".into()) => "Choose what opens when Zephium starts.";
        StartupPages "tabs.startup-pages" Lines, PreferenceValue::Text("".into()), check=startup => "Open these addresses at startup, one per line.";
        Home "tabs.home" Text, PreferenceValue::Text("".into()), check=|v|v.is_empty() || super::home_page(v).is_some() => "Set the address opened by Go Home.";
        NewPage "tabs.new-page" Text, PreferenceValue::Text("".into()), check=|v|v.is_empty() || super::new_tab_page(v).is_some() => "Choose the address for a new page.";
        Archive "tabs.archive" Choice(&["never", "12h", "1d", "7d"]), PreferenceValue::Text("never".into()) => "Choose when to archive unused pages in Today.";
    }
    "Privacy and network" {
        Proxy "network.proxy" Choice(&["system", "http", "socks5"]), PreferenceValue::Text("system".into()) => "Use the system network settings or a proxy.";
        ProxyAddress "network.proxy-address" Text, PreferenceValue::Text("".into()), check=|v|v.is_empty() || crate::proxy::parse_address(v).is_some() => "Enter the proxy host and port.";
        Protection "privacy.smartscreen" Switch, PreferenceValue::Switch(true), available=cfg!(windows) => "Check risky pages and downloads on Windows.";
        PageWords "history.page-words" Switch, PreferenceValue::Switch(true) => "Find pages in history and bookmarks by the words on them.";
        ClearOnQuit "privacy.clear-on-quit" Lines, PreferenceValue::Text(String::new()), check=|v| v.lines().count()<=4 && v.lines().all(|l|super::CLEARED.contains(&l)) => "Choose what is cleared when Zephium quits.";
        KeepPasswords "passwords.offer" Switch, PreferenceValue::Switch(true) => "Offer to save a password after you sign in to a site.";
        SystemTold "notice.system-told" Text, PreferenceValue::Text(String::new()), check=|v| v.len() <= 64 => "Remember which update of the system was mentioned.";
        Updates "updates.auto-check" Switch, PreferenceValue::Switch(true) => "Check for new versions automatically.";
    }
    "Performance" {
        Sleep "performance.sleep" Switch, PreferenceValue::Switch(true) => "Release memory held by inactive pages.";
        After "performance.after" Number, PreferenceValue::Number(15), check=|v|matches!(v,"5"|"15"|"30"|"60") => "Set how many minutes an unused page stays ready.";
        Memory "performance.memory" Choice(&["balanced", "save-memory", "keep-ready"]), PreferenceValue::Text("balanced".into()) => "Choose how many pages stay ready in memory.";
        Exceptions "performance.exceptions" Lines, PreferenceValue::Text("".into()), check=sites => "Keep these sites awake, one site per line.";
    }
    "Work" {
        Outside "outside.enabled" Switch, PreferenceValue::Switch(false) => "Let outside agents ask for access.";
        OwnSetup "outside.own-setup" Lines, PreferenceValue::Text(String::new()), check=|v| v.lines().count()<=3 && v.lines().all(|l|matches!(l,"codex"|"claude"|"gemini")) => "Start these coding agents with your own setup.";
        SessionTools "agents.workspace-tools" Switch, PreferenceValue::Switch(true) => "Let agents started on a canvas use its workspace.";
        Agents "ai.enabled" Switch, PreferenceValue::Switch(true) => "Make agent assistance available.";
        Work "work.enabled" Switch, PreferenceValue::Switch(true) => "Enable tools for work with agents.";
        Screenshots "work.screenshots" Switch, PreferenceValue::Switch(false) => "Allow page pictures in authorised work.";
        Character "agent.character" Choice(&["puff", "pip", "pip-robin", "pip-tit", "pip-finch", "pebble", "kite"]), PreferenceValue::Text("puff".into()) => "Choose who does the work.";
        CharacterName "agent.name" Text, PreferenceValue::Text(String::new()), check=|v| v.chars().count() <= 24 && v.trim() == v && !v.chars().any(char::is_control) => "Give it a name of your own.";
        AgentRules "work.agent-rules" Text, PreferenceValue::Text(String::new()) => "Choose what the agent may use.";
        AnswerModel "work.answer-model" Text, PreferenceValue::Text(String::new()), check=|v| v.is_empty() || (v.len()<=160 && v.bytes().all(|c|c.is_ascii_graphic())) => "Choose the answering model.";
        Thinking "work.thinking" Choice(&["auto","low","medium","high","xhigh","max"]), PreferenceValue::Text("auto".into()) => "Set how hard the agent thinks.";
        Models "work.favourite-models" Lines, PreferenceValue::Text("".into()), check=models => "Show favourite models first in the picker.";
        Coders "work.coders" Text, PreferenceValue::Text(String::new()), check=|v| v.len() <= 64 << 10 => "Keep how each coding agent was set last.";
        Notes "notes.enabled" Switch, PreferenceValue::Switch(true) => "Show notes in your workspace.";
        Tasks "tasks.enabled" Switch, PreferenceValue::Switch(true) => "Show tasks in your workspace.";
    }
    "Focus" {
        Time "time.enabled" Switch, PreferenceValue::Switch(true) => "Show time and focus tools.";
        Track "time.track" Switch, PreferenceValue::Switch(false) => "Record time spent on sites.";
        Retention "time.retention" Number, PreferenceValue::Number(90), check=|v|matches!(v,"30"|"90"|"365") => "Set how many days to keep time records.";
        Minutes "focus.minutes" Number, PreferenceValue::Number(25), check=|v|v.parse().is_ok_and(|n:u16|(crate::time::MIN_FOCUS_MINUTES..=crate::time::MAX_FOCUS_MINUTES).contains(&n)) => "Choose the length of a focus session in minutes.";
        Breaks "focus.breaks" Switch, PreferenceValue::Switch(false) => "Suggest breaks between focus sessions.";
        Goal "focus.goal" Number, PreferenceValue::Number(120), check=|v|matches!(v,"30"|"60"|"120"|"180"|"240"|"360") => "Set a daily focus goal in minutes.";
        Blocked "focus.blocked" Lines, PreferenceValue::Text("".into()), check=sites => "Block these sites during focus sessions.";
    }
}

#[test]
fn catalog_round_trips_and_rejects_unknown_and_malformed_settings() {
    assert!(Preference::named("unknown.setting").is_none());
    assert!(Preference::Zoom.decode("125%").is_none());
    assert!(Preference::Zoom
        .encode(&PreferenceValue::Text("125".into()))
        .is_none());
    for spec in SETTINGS {
        let value = spec.default_value();
        assert_eq!(Preference::named(spec.name), Some(spec.key));
        assert!(spec.key.encode(&value).is_some(), "{}", spec.name);
    }
}
