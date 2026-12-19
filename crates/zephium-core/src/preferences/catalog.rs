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
}
macro_rules! catalog {
    ($($group:literal { $($id:ident $name:literal $kind:expr => $text:literal;)* })*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
        #[repr(usize)]
        pub enum Preference { $($($id,)*)* }

        pub static SETTINGS: &[SettingSpec] = &[$($(SettingSpec {
            key: Preference::$id,
            name: $name,
            group: $group,
            explanation: $text,
            kind: $kind,
        },)*)*];
    }
}
impl Preference {
    pub fn spec(self) -> &'static SettingSpec {
        &SETTINGS[self as usize]
    }
    pub fn decode(self, value: &str) -> Option<PreferenceValue> {
        if value.len() > 65536 || !super::value_allowed(self.spec().name, value) {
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
use ValueKind::*;
catalog! {
    "Start" {
        FirstStart "onboarding" Choice(&["pending", "done"]) => "Show the first start again.";
    }
    "Appearance" {
        Appearance "appearance" Choice(&["system", "light", "dark"]) => "Follow the system or choose light or dark windows.";
        Accent "ui.accent" Choice(&["graphite", "sky", "sage", "rose", "amber", "teal", "lavender", "orchid"]) => "Choose the colour for selected controls.";
        Material "ui.material" Choice(&["auto", "liquid_glass", "vibrancy", "acrylic", "mica", "mica_alt", "none"]) => "Choose how the window background blends with the desktop.";
        Motion "ui.reduce-motion" Switch => "Reduce movement between views.";
        Language "ui.language" Choice(super::LANGUAGES) => "Choose the language of menus and controls.";
        Density "ui.density" Choice(&["comfortable", "compact"]) => "Change the space between controls.";
        Contrast "ui.contrast" Switch => "Make edges and text easier to see.";
        Theme "ui.theme" Text => "Choose the window theme.";
        CustomTheme "ui.theme-custom" Text => "Set custom colours for the window.";
        ThemeContrast "ui.theme-contrast" Text => "Adjust the contrast of the current theme.";
        Tint "ui.window-tint" Number => "Choose how strongly the theme colours the window.";
        Font "ui.font" Choice(&["system", "rounded", "serif", "mono"]) => "Choose a font for the interface.";
        FontSize "ui.font-size" Number => "Set the size of interface text.";
        CodeFont "ui.code-font" Choice(super::CODE_FONTS) => "Choose the font for code.";
        Sidebar "sidebar.mode" Choice(&["default", "compact", "hidden"]) => "Choose how much of the sidebar to show.";
        Width "sidebar.width" Number => "Set the width of the open sidebar.";
    }
    "Search" {
        Engine "search.engine" Text => "Choose where web searches go.";
        Map "search.map" Choice(&["on", "off"]) => "Show web results on a map.";
        Shortcuts "search.shortcuts" Text => "Assign short names to search destinations.";
        CustomSearch "search.custom-url" Text => "Set the address template for a custom search.";
        Suggestions "search.suggestions" Switch => "Request web suggestions while you type.";
        History "search.history" Switch => "Include visited pages in suggestions.";
    }
    "Pages" {
        Zoom "zoom.default" Number => "Set the zoom for sites without a saved level.";
        Position "tabs.new-position" Choice(&["end", "after-current"]) => "Place new pages beside the current page or at the end.";
        External "tabs.external-position" Choice(&["new-tab", "end", "after-current", "mini"]) => "Choose where links from other applications open.";
        Close "tabs.after-close" Choice(&["next", "previous", "recent"]) => "Choose which page appears when you close one.";
        CloseButton "tabs.close-button" Choice(&["hover", "always"]) => "Show the close button always or only on hover.";
        SwitchOpen "tabs.switch-to-open" Switch => "Switch to a page that is already open.";
        Pip "tabs.automatic-pip" Switch => "Keep video in a small window when you leave a page.";
        Startup "tabs.startup" Choice(&["continue", "new-tab", "pages"]) => "Choose what opens when Zephium starts.";
        StartupPages "tabs.startup-pages" Lines => "Open these addresses at startup, one per line.";
        Home "tabs.home" Text => "Set the address opened by Go Home.";
        NewPage "tabs.new-page" Text => "Choose the address for a new page.";
        Archive "tabs.archive" Choice(&["never", "12h", "1d", "7d"]) => "Choose when to archive unused pages in Today.";
    }
    "Privacy and network" {
        Proxy "network.proxy" Choice(&["system", "http", "socks5"]) => "Use the system network settings or a proxy.";
        ProxyAddress "network.proxy-address" Text => "Enter the proxy host and port.";
        Protection "privacy.smartscreen" Switch => "Check risky pages and downloads on Windows.";
        Updates "updates.auto-check" Switch => "Check for new versions automatically.";
    }
    "Performance" {
        Sleep "performance.sleep" Switch => "Release memory held by inactive pages.";
        After "performance.after" Number => "Set how many minutes an unused page stays ready.";
        Memory "performance.memory" Choice(&["balanced", "save-memory", "keep-ready"]) => "Choose how many pages stay ready in memory.";
        Exceptions "performance.exceptions" Lines => "Keep these sites awake, one site per line.";
    }
    "Work" {
        Outside "outside.enabled" Switch => "Let outside agents ask for access.";
        Agents "ai.enabled" Switch => "Make agent assistance available.";
        Work "work.enabled" Switch => "Enable tools for work with agents.";
        Screenshots "work.screenshots" Switch => "Allow page pictures in authorised work.";
        Models "work.favourite-models" Lines => "Show favourite models first in the picker.";
        Notes "notes.enabled" Switch => "Show notes in your workspace.";
        Tasks "tasks.enabled" Switch => "Show tasks in your workspace.";
    }
    "Focus" {
        Time "time.enabled" Switch => "Show time and focus tools.";
        Track "time.track" Switch => "Record time spent on sites.";
        Retention "time.retention" Number => "Set how many days to keep time records.";
        Minutes "focus.minutes" Number => "Choose the length of a focus session in minutes.";
        Breaks "focus.breaks" Switch => "Suggest breaks between focus sessions.";
        Goal "focus.goal" Number => "Set a daily focus goal in minutes.";
        Blocked "focus.blocked" Lines => "Block these sites during focus sessions.";
    }
}
