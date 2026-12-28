//! Commands as data: one registry feeds native menus, the palette, the
//! launcher, the keymap and Keyboard settings. Execution stays in the shell.

use std::collections::HashMap;

use crate::accelerator::{Accelerator, AcceleratorError, Platform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    App,
    File,
    Edit,
    View,
    History,
    Bookmarks,
    Window,
    Help,
    /// Keyboard only: never in a menu or the launcher, listed in Keyboard
    /// settings.
    Keys,
    /// Not placed in any menu; bound to a system-wide shortcut.
    Global,
    /// Work pane bindings: menu-hosted so page keystrokes reach them, enabled
    /// only while the pane is shown.
    Work,
}

/// Default keys per platform. Conventions differ (Show All History is
/// Command-Y on macOS but Ctrl+Y is Redo on Windows), so each side is
/// declared rather than derived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    pub mac: Option<&'static str>,
    pub other: Option<&'static str>,
}

impl Keys {
    pub const NONE: Keys = Keys {
        mac: None,
        other: None,
    };

    const fn same(keys: &'static str) -> Keys {
        Keys {
            mac: Some(keys),
            other: Some(keys),
        }
    }

    pub const fn on(self, platform: Platform) -> Option<&'static str> {
        match platform {
            Platform::Mac => self.mac,
            Platform::Other => self.other,
        }
    }
}

pub struct CommandSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub keys: Keys,
    pub group: Group,
    /// The command this one is another key for. It runs that command and is
    /// listed beside it in Keyboard settings.
    pub alternate_of: Option<&'static str>,
}

impl CommandSpec {
    pub fn default_accelerator(&self) -> Option<&'static str> {
        self.keys.on(Platform::CURRENT)
    }

    /// Work bindings are fixed to the pane.
    pub fn customizable(&self) -> bool {
        self.group != Group::Work
    }
}

const fn command(id: &'static str, title: &'static str, keys: Keys, group: Group) -> CommandSpec {
    CommandSpec {
        id,
        title,
        keys,
        group,
        alternate_of: None,
    }
}

const fn alternate(
    id: &'static str,
    title: &'static str,
    keys: Keys,
    of: &'static str,
) -> CommandSpec {
    CommandSpec {
        id,
        title,
        keys,
        group: Group::Keys,
        alternate_of: Some(of),
    }
}

const fn other_only(keys: &'static str) -> Keys {
    Keys {
        mac: None,
        other: Some(keys),
    }
}

const fn mac_only(keys: &'static str) -> Keys {
    Keys {
        mac: Some(keys),
        other: None,
    }
}

const fn split(mac: &'static str, other: &'static str) -> Keys {
    Keys {
        mac: Some(mac),
        other: Some(other),
    }
}

pub const REGISTRY: &[CommandSpec] = &[
    command(
        "browser.settings",
        "Settings…",
        Keys::same("CmdOrCtrl+,"),
        Group::App,
    ),
    command("tab.new", "New Tab", Keys::same("CmdOrCtrl+T"), Group::File),
    command(
        "window.newPrivate",
        "New Private Window",
        Keys::same("CmdOrCtrl+Shift+N"),
        Group::File,
    ),
    // Opens the launcher for a page of its own in a mini window.
    command(
        "window.newMini",
        "New Mini Window",
        Keys::same("CmdOrCtrl+Shift+M"),
        Group::File,
    ),
    // Keys a mini window answers while it is in front. Elsewhere they do
    // nothing, so they stay out of the menus.
    command(
        "mini.openInMain",
        "Open Mini Window in Zephium",
        Keys::same("CmdOrCtrl+O"),
        Group::Keys,
    ),
    command(
        "mini.keepOnTop",
        "Keep Mini Window on Top",
        Keys::NONE,
        Group::Keys,
    ),
    command(
        "window.closePrivate",
        "Close Private Window",
        Keys::NONE,
        Group::File,
    ),
    // The private window is a session the one window shows beside the regular
    // one. Toggling starts it when there is none, so the key is never dead;
    // the other two name a side, for the Window menu's checked entries.
    command(
        "window.togglePrivate",
        "Toggle Private Window",
        Keys::same("CmdOrCtrl+Shift+P"),
        Group::Window,
    ),
    command(
        "window.showRegular",
        "Regular Window",
        Keys::NONE,
        Group::Window,
    ),
    command(
        "window.showPrivate",
        "Private Window",
        Keys::NONE,
        Group::Window,
    ),
    // Ctrl+Alt is AltGr on many Windows and Linux layouts, so only macOS
    // gets a default here.
    command(
        "note.new",
        "New Note",
        Keys::same("CmdOrCtrl+Shift+D"),
        Group::File,
    ),
    command(
        "page.captureTask",
        "Capture a task",
        Keys::NONE,
        Group::Window,
    ),
    command(
        "page.clipNote",
        "Save a passage to Notes",
        Keys::NONE,
        Group::Window,
    ),
    command("desk.new", "New desk", Keys::NONE, Group::File),
    command(
        "desk.agent.start",
        "New Agent Session…",
        Keys::same("CmdOrCtrl+Shift+A"),
        Group::File,
    ),
    command(
        "desk.switch",
        "Desks",
        split("CmdOrCtrl+Shift+O", "Ctrl+Shift+L"),
        Group::File,
    ),
    command("split.choose", "Split View…", Keys::NONE, Group::File),
    command(
        "page.save",
        "Save Page As…",
        Keys::same("CmdOrCtrl+S"),
        Group::File,
    ),
    command(
        "page.reader",
        "Reader",
        split("CmdOrCtrl+Alt+R", "Ctrl+Shift+Y"),
        Group::View,
    ),
    command(
        "page.print",
        "Print…",
        Keys::same("CmdOrCtrl+P"),
        Group::File,
    ),
    command(
        "tab.close",
        "Close Tab",
        Keys::same("CmdOrCtrl+W"),
        Group::File,
    ),
    command("find.show", "Find…", Keys::same("CmdOrCtrl+F"), Group::Edit),
    command(
        "find.next",
        "Find Next",
        Keys::same("CmdOrCtrl+G"),
        Group::Edit,
    ),
    command(
        "find.previous",
        "Find Previous",
        Keys::same("CmdOrCtrl+Shift+G"),
        Group::Edit,
    ),
    command(
        "page.copyLink",
        "Copy Link",
        Keys::same("CmdOrCtrl+Shift+C"),
        Group::Edit,
    ),
    command(
        "page.spread",
        "Spread This Page",
        split("CmdOrCtrl+Shift+F", "Ctrl+Shift+U"),
        Group::View,
    ),
    command(
        "page.autofillPassword",
        "AutoFill Password…",
        Keys::NONE,
        Group::Edit,
    ),
    command(
        "sidebar.toggleCompact",
        "Toggle Sidebar",
        Keys::same("CmdOrCtrl+Shift+S"),
        Group::View,
    ),
    alternate(
        "sidebar.toggle.alt",
        "Toggle Sidebar (Alternate)",
        Keys::same("CmdOrCtrl+\\"),
        "sidebar.toggleCompact",
    ),
    command(
        "nav.reload",
        "Reload Page",
        Keys::same("CmdOrCtrl+R"),
        Group::View,
    ),
    alternate(
        "nav.reload.alt",
        "Reload Page (Alternate)",
        other_only("F5"),
        "nav.reload",
    ),
    command(
        "nav.hardReload",
        "Hard Reload",
        Keys::same("CmdOrCtrl+Shift+R"),
        Group::View,
    ),
    alternate(
        "nav.hardReload.alt",
        "Hard Reload (Alternate)",
        other_only("Ctrl+F5"),
        "nav.hardReload",
    ),
    alternate(
        "nav.hardReload.alt2",
        "Hard Reload (Second Alternate)",
        other_only("Shift+F5"),
        "nav.hardReload",
    ),
    command(
        "nav.stop",
        "Stop Loading",
        Keys::same("CmdOrCtrl+."),
        Group::View,
    ),
    command(
        "page.viewSource",
        "View Page Source",
        Keys::same("CmdOrCtrl+U"),
        Group::View,
    ),
    command(
        "page.devtools",
        "Developer Tools",
        split("CmdOrCtrl+Alt+I", "Ctrl+Shift+I"),
        Group::View,
    ),
    alternate(
        "page.devtools.alt",
        "Developer Tools (Alternate)",
        other_only("F12"),
        "page.devtools",
    ),
    // macOS has its own full screen key, and F11 there shows the desktop.
    command(
        "window.fullscreen",
        "Full Screen",
        other_only("F11"),
        Group::Keys,
    ),
    command(
        "url.focus",
        "Open Location",
        Keys::same("CmdOrCtrl+L"),
        Group::View,
    ),
    alternate(
        "url.focus.alt",
        "Open Location (Alternate)",
        other_only("Alt+D"),
        "url.focus",
    ),
    command("zoom.in", "Zoom In", Keys::same("CmdOrCtrl+="), Group::View),
    command(
        "zoom.out",
        "Zoom Out",
        Keys::same("CmdOrCtrl+-"),
        Group::View,
    ),
    command(
        "zoom.reset",
        "Actual Size",
        Keys::same("CmdOrCtrl+0"),
        Group::View,
    ),
    command(
        "desk.fit",
        "Fit to Content",
        Keys::same("CmdOrCtrl+Shift+0"),
        Group::View,
    ),
    // On the desk, Back and Forward step between moments; these name the
    // steps for the menu and the launcher.
    command(
        "desk.previousMoment",
        "Previous Moment",
        Keys::NONE,
        Group::View,
    ),
    command("desk.nextMoment", "Next Moment", Keys::NONE, Group::View),
    command(
        "desk.overview",
        "Desk Overview",
        Keys::same("CmdOrCtrl+Up"),
        Group::View,
    ),
    command(
        "nav.back",
        "Back",
        Keys::same("CmdOrCtrl+["),
        Group::History,
    ),
    command(
        "nav.forward",
        "Forward",
        Keys::same("CmdOrCtrl+]"),
        Group::History,
    ),
    command(
        "nav.home",
        "Home Page",
        split("CmdOrCtrl+Shift+H", "Alt+Home"),
        Group::History,
    ),
    // Alt+Arrow is text editing on macOS, where Command+[ and ] go back.
    alternate(
        "nav.back.alt",
        "Back (Alternate)",
        other_only("Alt+Left"),
        "nav.back",
    ),
    alternate(
        "nav.forward.alt",
        "Forward (Alternate)",
        other_only("Alt+Right"),
        "nav.forward",
    ),
    command(
        "tab.reopen",
        "Reopen Closed Tab",
        Keys::same("CmdOrCtrl+Shift+T"),
        Group::History,
    ),
    command(
        "browser.history",
        "Show All History",
        split("CmdOrCtrl+Shift+Y", "Ctrl+Shift+H"),
        Group::History,
    ),
    command(
        "bookmark.add",
        "Bookmark This Page",
        Keys::same("CmdOrCtrl+D"),
        Group::Bookmarks,
    ),
    command(
        "tool.bookmarks",
        "Show Bookmarks",
        split("CmdOrCtrl+Shift+B", "Ctrl+Shift+O"),
        Group::Bookmarks,
    ),
    command(
        "tab.next",
        "Next Tab",
        Keys::same("Ctrl+PageDown"),
        Group::Window,
    ),
    command(
        "tab.previous",
        "Previous Tab",
        Keys::same("Ctrl+PageUp"),
        Group::Window,
    ),
    command(
        "tab.recent.next",
        "Next Recent Tab",
        Keys::same("Ctrl+Tab"),
        Group::Keys,
    ),
    command(
        "tab.recent.previous",
        "Previous Recent Tab",
        Keys::same("Ctrl+Shift+Tab"),
        Group::Keys,
    ),
    alternate(
        "tab.next.alt",
        "Next Tab (Alternate)",
        mac_only("CmdOrCtrl+Shift+]"),
        "tab.next",
    ),
    alternate(
        "tab.previous.alt",
        "Previous Tab (Alternate)",
        mac_only("CmdOrCtrl+Shift+["),
        "tab.previous",
    ),
    // The same walk down the sidebar, on the arrows that point
    // along it. Ctrl+Alt stays clear of text: only letters and digits are
    // AltGr's.
    command(
        "tab.above",
        "Select Tab Above",
        Keys::same("CmdOrCtrl+Alt+Up"),
        Group::Window,
    ),
    command(
        "tab.below",
        "Select Tab Below",
        Keys::same("CmdOrCtrl+Alt+Down"),
        Group::Window,
    ),
    // The tool panels, each on Shift and its own letter, as Bookmarks is.
    // Never Alt on Windows: Ctrl+Alt is AltGr on many layouts. History takes
    // the browser's own key; its full page moves to Shift.
    command(
        "note.picture",
        "Save page picture to Notes",
        split("CmdOrCtrl+Alt+Shift+E", "Ctrl+Shift+J"),
        Group::Window,
    ),
    command(
        "tool.notes",
        "Notes",
        split("CmdOrCtrl+Shift+E", "Ctrl+Shift+E"),
        Group::Window,
    ),
    command(
        "tool.ai",
        "Ask Zephium",
        Keys::same("CmdOrCtrl+E"),
        Group::Window,
    ),
    command(
        "tool.tasks",
        "Tasks",
        split("CmdOrCtrl+Shift+K", "Ctrl+Shift+K"),
        Group::Window,
    ),
    command(
        "tool.inbox",
        "Inbox",
        split("CmdOrCtrl+Shift+I", "Ctrl+Shift+X"),
        Group::Window,
    ),
    command(
        "tool.time",
        "Time",
        split("CmdOrCtrl+Shift+U", "Ctrl+Shift+F"),
        Group::Window,
    ),
    command(
        "tool.history",
        "History",
        split("CmdOrCtrl+Y", "Ctrl+H"),
        Group::Window,
    ),
    command(
        "tool.downloads",
        "Downloads",
        split("CmdOrCtrl+Shift+J", "Ctrl+J"),
        Group::Window,
    ),
    command("browser.tasks", "Show All Tasks", Keys::NONE, Group::Window),
    command("browser.notes", "Show All Notes", Keys::NONE, Group::Window),
    command("browser.time", "Show Time", Keys::NONE, Group::Window),
    command(
        "settings.shortcuts",
        "Keyboard Shortcuts",
        Keys::NONE,
        Group::Help,
    ),
    command(
        "settings.clearData",
        "Clear Browsing Data…",
        split("CmdOrCtrl+Shift+Backspace", "Ctrl+Shift+Delete"),
        Group::Keys,
    ),
    command(
        "tab.select.1",
        "Select Tab 1",
        Keys::same("CmdOrCtrl+1"),
        Group::Keys,
    ),
    command(
        "tab.select.2",
        "Select Tab 2",
        Keys::same("CmdOrCtrl+2"),
        Group::Keys,
    ),
    command(
        "tab.select.3",
        "Select Tab 3",
        Keys::same("CmdOrCtrl+3"),
        Group::Keys,
    ),
    command(
        "tab.select.4",
        "Select Tab 4",
        Keys::same("CmdOrCtrl+4"),
        Group::Keys,
    ),
    command(
        "tab.select.5",
        "Select Tab 5",
        Keys::same("CmdOrCtrl+5"),
        Group::Keys,
    ),
    command(
        "tab.select.6",
        "Select Tab 6",
        Keys::same("CmdOrCtrl+6"),
        Group::Keys,
    ),
    command(
        "tab.select.7",
        "Select Tab 7",
        Keys::same("CmdOrCtrl+7"),
        Group::Keys,
    ),
    command(
        "tab.select.8",
        "Select Tab 8",
        Keys::same("CmdOrCtrl+8"),
        Group::Keys,
    ),
    command(
        "tab.select.last",
        "Select Last Tab",
        Keys::same("CmdOrCtrl+9"),
        Group::Keys,
    ),
    command(
        "space.select.1",
        "Switch to Space 1",
        split("Ctrl+1", "Ctrl+Shift+1"),
        Group::Keys,
    ),
    command(
        "space.select.2",
        "Switch to Space 2",
        split("Ctrl+2", "Ctrl+Shift+2"),
        Group::Keys,
    ),
    command(
        "space.select.3",
        "Switch to Space 3",
        split("Ctrl+3", "Ctrl+Shift+3"),
        Group::Keys,
    ),
    command(
        "space.select.4",
        "Switch to Space 4",
        split("Ctrl+4", "Ctrl+Shift+4"),
        Group::Keys,
    ),
    command(
        "space.select.5",
        "Switch to Space 5",
        split("Ctrl+5", "Ctrl+Shift+5"),
        Group::Keys,
    ),
    command(
        "space.select.6",
        "Switch to Space 6",
        split("Ctrl+6", "Ctrl+Shift+6"),
        Group::Keys,
    ),
    command(
        "space.select.7",
        "Switch to Space 7",
        split("Ctrl+7", "Ctrl+Shift+7"),
        Group::Keys,
    ),
    command(
        "space.select.8",
        "Switch to Space 8",
        split("Ctrl+8", "Ctrl+Shift+8"),
        Group::Keys,
    ),
    command(
        "space.select.9",
        "Switch to Space 9",
        split("Ctrl+9", "Ctrl+Shift+9"),
        Group::Keys,
    ),
    // Windows has no free digit chord beside its tab and area keys; the
    // person can give these one in Keyboard settings.
    command(
        "desk.select.1",
        "Switch to Desk 1",
        mac_only("Ctrl+Alt+1"),
        Group::Keys,
    ),
    command(
        "desk.select.2",
        "Switch to Desk 2",
        mac_only("Ctrl+Alt+2"),
        Group::Keys,
    ),
    command(
        "desk.select.3",
        "Switch to Desk 3",
        mac_only("Ctrl+Alt+3"),
        Group::Keys,
    ),
    command(
        "desk.select.4",
        "Switch to Desk 4",
        mac_only("Ctrl+Alt+4"),
        Group::Keys,
    ),
    command(
        "desk.select.5",
        "Switch to Desk 5",
        mac_only("Ctrl+Alt+5"),
        Group::Keys,
    ),
    command(
        "desk.select.6",
        "Switch to Desk 6",
        mac_only("Ctrl+Alt+6"),
        Group::Keys,
    ),
    command(
        "desk.select.7",
        "Switch to Desk 7",
        mac_only("Ctrl+Alt+7"),
        Group::Keys,
    ),
    command(
        "desk.select.8",
        "Switch to Desk 8",
        mac_only("Ctrl+Alt+8"),
        Group::Keys,
    ),
    command(
        "desk.select.9",
        "Switch to Desk 9",
        mac_only("Ctrl+Alt+9"),
        Group::Keys,
    ),
    command(
        "space.next",
        "Next Space",
        Keys::same("CmdOrCtrl+Alt+Right"),
        Group::Keys,
    ),
    command(
        "space.previous",
        "Previous Space",
        Keys::same("CmdOrCtrl+Alt+Left"),
        Group::Keys,
    ),
    command(
        "profile.next",
        "Next Profile",
        // Ctrl+P prints on Windows, so the other platform gets a function key.
        split("Ctrl+Cmd+P", "F9"),
        Group::Keys,
    ),
    command(
        "profile.previous",
        "Previous Profile",
        split("Ctrl+Cmd+Shift+P", "Shift+F9"),
        Group::Keys,
    ),
    command(
        "work.pane.close",
        "Close Pane",
        Keys::same("Escape"),
        Group::Work,
    ),
    command(
        "work.pane.openInBrowse",
        "Open Pane as Tab",
        Keys::same("CmdOrCtrl+Shift+Return"),
        Group::Work,
    ),
    // A page opened from a desk map goes back to its moment.
    command(
        "desk.returnToMoment",
        "Back to Moment",
        Keys::same("Escape"),
        Group::Work,
    ),
    // Talk from the current card or dictate in the focused editor.
    command(
        "work.dictate",
        "Voice",
        Keys::same("CmdOrCtrl+Shift+Space"),
        Group::Keys,
    ),
    command(
        "launcher.toggle",
        "Toggle Launcher",
        Keys::NONE,
        Group::Global,
    ),
    command(
        "launcher.clipboard",
        "Open the clipboard history",
        Keys::NONE,
        Group::Global,
    ),
    command(
        "capture.task",
        "Capture a task from anywhere",
        Keys::NONE,
        Group::Global,
    ),
    command(
        "theme.system",
        "Appearance: System",
        Keys::NONE,
        Group::Global,
    ),
    command(
        "theme.light",
        "Appearance: Light",
        Keys::NONE,
        Group::Global,
    ),
    command("theme.dark", "Appearance: Dark", Keys::NONE, Group::Global),
];

/// Commands only macOS carries out. WebView2 offers saved passwords itself
/// as a field takes focus, so Windows has nothing to open.
const MAC_ONLY: &[&str] = &["page.autofillPassword"];

/// Overrides one person may hold. Bounded so a stored keymap can never grow
/// past the registry it describes.
pub const MAX_OVERRIDES: usize = REGISTRY.len();

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedCommand {
    pub id: &'static str,
    pub title: &'static str,
    /// Canonical text for this platform, or None when unbound.
    pub accelerator: Option<String>,
    pub group: Group,
    pub customized: bool,
}

pub fn get(id: &str) -> Option<&'static CommandSpec> {
    REGISTRY.iter().find(|c| c.id == id)
}

/// The command that runs for `id`: itself, or the one it is another key for.
pub fn runs_as(id: &str) -> &str {
    get(id).and_then(|c| c.alternate_of).unwrap_or(id)
}

/// Applies keymap overrides onto the defaults. An override with an empty
/// string removes the shortcut; unknown ids, fixed commands and overrides
/// that no longer validate fall back to the default.
/// The feature switch a command belongs to (`ai`, `work`, `notes`, `tasks`,
/// `time`), so a command whose feature is off is neither offered nor run.
/// Mirrored by `commandOffered` in the frame's preferences domain.
pub fn feature_of(id: &str) -> Option<&'static str> {
    match id {
        // Dictation runs on this device and stays free with AI off.
        "tool.ai" => Some("ai"),
        "tool.notes" | "browser.notes" | "note.new" => Some("notes"),
        "desk.agent.start" => Some("ai"),
        "tool.tasks" | "browser.tasks" | "tool.inbox" | "capture.task" => Some("tasks"),
        "tool.time" | "browser.time" | "settings.focus" => Some("time"),
        id if id.starts_with("focus.") => Some("time"),
        _ => None,
    }
}

pub fn resolve(overrides: &HashMap<String, String>) -> Vec<ResolvedCommand> {
    resolve_on(overrides, Platform::CURRENT)
}

fn resolve_on(overrides: &HashMap<String, String>, platform: Platform) -> Vec<ResolvedCommand> {
    REGISTRY
        .iter()
        .filter(|c| platform == Platform::Mac || !MAC_ONLY.contains(&c.id))
        .map(|c| {
            let canonical =
                |text: &str| Accelerator::parse(text, platform).map(|a| a.format(platform));
            let custom =
                overrides
                    .get(c.id)
                    .filter(|_| c.customizable())
                    .and_then(|text| match text.as_str() {
                        "" => Some(None),
                        text => Accelerator::parse(text, platform)
                            .filter(|a| takes(c.id, a, platform).is_ok())
                            .map(|a| Some(a.format(platform))),
                    });
            ResolvedCommand {
                id: c.id,
                title: c.title,
                accelerator: match &custom {
                    Some(chosen) => chosen.clone(),
                    None => c.keys.on(platform).and_then(canonical),
                },
                group: c.group,
                customized: custom.is_some(),
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeymapError {
    UnknownCommand,
    Fixed,
    Accelerator(AcceleratorError),
    /// Already bound to another command, named here.
    Conflict(&'static str),
}

/// Checks a new binding for `id` against the resolved keymap. `None` unbinds.
/// Returns the canonical text to store.
pub fn validate_binding(
    resolved: &[ResolvedCommand],
    id: &str,
    accelerator: Option<&str>,
) -> Result<Option<String>, KeymapError> {
    validate_binding_on(resolved, id, accelerator, Platform::CURRENT)
}

/// The first command that is heard over every app, and the key suggested for it.
/// Nothing of the app has the key by itself.
pub const LAUNCHER: &str = "launcher.toggle";
pub const LAUNCHER_KEYS: &str = "Alt+Space";
/// The same launcher, with what was copied in it.
pub const CLIPBOARD: &str = "launcher.clipboard";

/// Whether this command can have these keys. Alt with Space writes a space
/// nobody means to write, so it is free for the one command that is heard
/// everywhere, though not for one of a window.
pub fn takes(id: &str, keys: &Accelerator, platform: Platform) -> Result<(), AcceleratorError> {
    if id == LAUNCHER && Accelerator::parse(LAUNCHER_KEYS, platform).as_ref() == Some(keys) {
        return Ok(());
    }
    keys.bindable(platform)
}

fn validate_binding_on(
    resolved: &[ResolvedCommand],
    id: &str,
    accelerator: Option<&str>,
    platform: Platform,
) -> Result<Option<String>, KeymapError> {
    let spec = get(id).ok_or(KeymapError::UnknownCommand)?;
    if !spec.customizable() {
        return Err(KeymapError::Fixed);
    }
    let Some(text) = accelerator else {
        return Ok(None);
    };
    let parsed = Accelerator::parse(text, platform)
        .ok_or(KeymapError::Accelerator(AcceleratorError::Invalid))?;
    takes(id, &parsed, platform).map_err(KeymapError::Accelerator)?;
    let canonical = parsed.format(platform);
    if let Some(other) = resolved
        .iter()
        .find(|c| c.id != id && c.accelerator.as_deref() == Some(canonical.as_str()))
    {
        return Err(KeymapError::Conflict(other.id));
    }
    Ok(Some(canonical))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATFORMS: [Platform; 2] = [Platform::Mac, Platform::Other];

    #[test]
    fn every_customizable_command_fits_in_the_override_bound() {
        let customizable = REGISTRY
            .iter()
            .filter(|command| command.customizable())
            .count();
        assert!(
            customizable <= MAX_OVERRIDES,
            "{customizable} customizable commands exceed the {MAX_OVERRIDES} stored overrides"
        );
    }

    #[test]
    fn ids_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for c in REGISTRY {
            assert!(seen.insert(c.id), "duplicate command id {}", c.id);
        }
    }

    #[test]
    fn defaults_parse_and_never_collide_on_either_platform() {
        for platform in PLATFORMS {
            let mut seen = HashMap::new();
            for c in REGISTRY {
                let Some(text) = c.keys.on(platform) else {
                    continue;
                };
                let parsed = Accelerator::parse(text, platform)
                    .unwrap_or_else(|| panic!("{} default {text} parses", c.id));
                // Work pane keys are bare on purpose and enabled only while
                // the pane is shown; every other default meets the user rule.
                if c.group != Group::Work {
                    assert_eq!(
                        parsed.bindable(platform),
                        Ok(()),
                        "{} default {text} on {platform:?}",
                        c.id
                    );
                }
                if let Some(other) = seen.insert(parsed, c.id) {
                    // A Work pane and a page opened from a desk map are never
                    // in front together, so each has Escape to itself.
                    if [other, c.id] != ["work.pane.close", "desk.returnToMoment"] {
                        panic!("{} and {} share {text} on {platform:?}", other, c.id);
                    }
                }
            }
        }
    }

    #[test]
    fn autofill_password_is_offered_only_on_macos() {
        let offered = |platform| {
            resolve_on(&HashMap::new(), platform)
                .iter()
                .any(|c| c.id == "page.autofillPassword")
        };
        assert!(offered(Platform::Mac));
        assert!(!offered(Platform::Other));
    }

    #[test]
    fn overrides_replace_and_remove_shortcuts() {
        let mut overrides = HashMap::new();
        overrides.insert("tab.new".into(), "CmdOrCtrl+N".into());
        overrides.insert("tab.close".into(), "".into());
        overrides.insert("bogus.id".into(), "CmdOrCtrl+X".into());

        let resolved = resolve_on(&overrides, Platform::Mac);
        let find = |id: &str| resolved.iter().find(|c| c.id == id).unwrap();
        assert_eq!(find("tab.new").accelerator.as_deref(), Some("Cmd+N"));
        assert!(find("tab.new").customized);
        assert_eq!(find("tab.close").accelerator, None);
        assert!(find("tab.close").customized);
        assert_eq!(find("nav.reload").accelerator.as_deref(), Some("Cmd+R"));
        assert!(!find("nav.reload").customized);
        assert!(!resolved.iter().any(|c| c.id == "bogus.id"));
    }

    #[test]
    fn stale_or_forbidden_overrides_fall_back_to_the_default() {
        let mut overrides = HashMap::new();
        overrides.insert("tab.new".into(), "Cmd+Q".into());
        overrides.insert("nav.reload".into(), "Hyper+R".into());
        overrides.insert("work.pane.close".into(), "Cmd+K".into());
        let resolved = resolve_on(&overrides, Platform::Mac);
        let find = |id: &str| resolved.iter().find(|c| c.id == id).unwrap();
        assert_eq!(find("tab.new").accelerator.as_deref(), Some("Cmd+T"));
        assert_eq!(find("nav.reload").accelerator.as_deref(), Some("Cmd+R"));
        assert_eq!(
            find("work.pane.close").accelerator.as_deref(),
            Some("Escape")
        );
    }

    #[test]
    fn a_binding_names_the_command_it_would_steal_from() {
        let resolved = resolve_on(&HashMap::new(), Platform::Other);
        assert_eq!(
            validate_binding_on(&resolved, "tab.new", Some("Ctrl+W"), Platform::Other),
            Err(KeymapError::Conflict("tab.close"))
        );
        assert_eq!(
            validate_binding_on(&resolved, "tab.new", Some("CmdOrCtrl+T"), Platform::Other),
            Ok(Some("Ctrl+T".into()))
        );
        assert_eq!(
            validate_binding_on(&resolved, "tab.new", Some("Ctrl+V"), Platform::Other),
            Err(KeymapError::Accelerator(AcceleratorError::Reserved))
        );
        assert_eq!(
            validate_binding_on(&resolved, "work.pane.close", None, Platform::Other),
            Err(KeymapError::Fixed)
        );
        assert_eq!(
            validate_binding_on(&resolved, "nope", None, Platform::Other),
            Err(KeymapError::UnknownCommand)
        );
        assert_eq!(
            validate_binding_on(&resolved, "tab.new", None, Platform::Other),
            Ok(None)
        );
    }

    #[test]
    fn history_follows_each_platform_convention() {
        // The platform's history key opens the quick panel; the full page is
        // the same key with Shift.
        let history = get("tool.history").expect("history panel command");
        assert_eq!(history.keys.on(Platform::Mac), Some("CmdOrCtrl+Y"));
        assert_eq!(history.keys.on(Platform::Other), Some("Ctrl+H"));
        let page = get("browser.history").expect("history page command");
        assert_eq!(page.keys.on(Platform::Mac), Some("CmdOrCtrl+Shift+Y"));
        assert_eq!(page.keys.on(Platform::Other), Some("Ctrl+Shift+H"));
    }

    #[test]
    fn ask_panel_takes_the_bare_e_and_stays_rebindable() {
        let ask = get("tool.ai").expect("ask command");
        assert_eq!(ask.keys.on(Platform::Mac), Some("CmdOrCtrl+E"));
        assert_eq!(ask.keys.on(Platform::Other), Some("CmdOrCtrl+E"));
        assert!(ask.customizable());
    }

    #[test]
    fn the_private_window_keys_sit_beside_new_private_and_leave_the_system_cycle_alone() {
        let new = get("window.newPrivate").expect("new private command");
        assert_eq!(new.keys, Keys::same("CmdOrCtrl+Shift+N"));
        let toggle = get("window.togglePrivate").expect("toggle command");
        assert_eq!(toggle.keys, Keys::same("CmdOrCtrl+Shift+P"));
        assert!(toggle.customizable());
        for id in ["window.showRegular", "window.showPrivate"] {
            let side = get(id).expect("side command");
            assert_eq!(side.keys, Keys::NONE, "{id}");
            assert_eq!(side.group, Group::Window, "{id}");
        }
        // Command-` and Command-Shift-` cycle the Mac's windows.
        for command in REGISTRY {
            for platform in PLATFORMS {
                let keys = command.keys.on(platform).unwrap_or_default();
                assert!(!keys.contains('`'), "{} takes {keys}", command.id);
            }
        }
    }

    fn bound_to(platform: Platform) -> HashMap<String, &'static str> {
        resolve_on(&HashMap::new(), platform)
            .into_iter()
            .filter_map(|c| Some((c.accelerator?, c.id)))
            .collect()
    }

    #[test]
    fn recent_and_sidebar_walks_have_distinct_defaults_on_both_platforms() {
        for platform in [Platform::Mac, Platform::Other] {
            let keys = bound_to(platform);
            assert_eq!(keys.get("Ctrl+Tab").copied(), Some("tab.recent.next"));
            assert_eq!(
                keys.get("Ctrl+Shift+Tab").copied(),
                Some("tab.recent.previous")
            );
            assert_eq!(keys.get("Ctrl+PageDown").copied(), Some("tab.next"));
            assert_eq!(keys.get("Ctrl+PageUp").copied(), Some("tab.previous"));
        }
    }

    #[test]
    fn windows_and_linux_answer_chromes_keys() {
        let keys = bound_to(Platform::Other);
        for (text, id) in [
            ("F5", "nav.reload.alt"),
            ("Ctrl+R", "nav.reload"),
            ("Ctrl+Shift+R", "nav.hardReload"),
            ("Ctrl+F5", "nav.hardReload.alt"),
            ("Shift+F5", "nav.hardReload.alt2"),
            ("F11", "window.fullscreen"),
            ("F12", "page.devtools.alt"),
            ("Ctrl+Shift+I", "page.devtools"),
            ("Alt+Left", "nav.back.alt"),
            ("Alt+Right", "nav.forward.alt"),
            ("Alt+Home", "nav.home"),
            ("Alt+D", "url.focus.alt"),
            ("Ctrl+PageUp", "tab.previous"),
            ("Ctrl+PageDown", "tab.next"),
            ("Ctrl+Shift+Delete", "settings.clearData"),
            ("Ctrl+H", "tool.history"),
            ("Ctrl+J", "tool.downloads"),
        ] {
            assert_eq!(keys.get(text).copied(), Some(id), "{text}");
            assert_eq!(
                runs_as(id),
                id.trim_end_matches(".alt").trim_end_matches(".alt2")
            );
        }
    }

    #[test]
    fn macos_adds_only_the_keys_it_does_not_already_hold() {
        let keys = bound_to(Platform::Mac);
        assert_eq!(keys.get("Cmd+Shift+R").copied(), Some("nav.hardReload"));
        assert_eq!(keys.get("Cmd+Shift+H").copied(), Some("nav.home"));
        assert_eq!(keys.get("Cmd+Shift+]").copied(), Some("tab.next.alt"));
        assert_eq!(keys.get("Cmd+Shift+[").copied(), Some("tab.previous.alt"));
        assert_eq!(
            keys.get("Cmd+Shift+Backspace").copied(),
            Some("settings.clearData")
        );
        // Function keys and Option+Arrow belong to the system and to text.
        for id in [
            "nav.reload.alt",
            "nav.hardReload.alt",
            "nav.hardReload.alt2",
            "window.fullscreen",
            "page.devtools.alt",
            "nav.back.alt",
            "nav.forward.alt",
            "url.focus.alt",
        ] {
            assert_eq!(get(id).expect(id).keys.mac, None, "{id}");
        }
        // Command-Option-Arrow already switches spaces.
        assert_eq!(keys.get("Cmd+Option+Right").copied(), Some("space.next"));
    }

    #[test]
    fn an_alternate_runs_its_command_and_stays_rebindable() {
        for command in REGISTRY.iter().filter(|c| c.alternate_of.is_some()) {
            let of = command.alternate_of.unwrap();
            let target = get(of).unwrap_or_else(|| panic!("{} names {of}", command.id));
            assert_eq!(target.alternate_of, None, "{} chains", command.id);
            assert_eq!(command.group, Group::Keys, "{}", command.id);
            assert!(command.customizable(), "{}", command.id);
            assert_eq!(runs_as(command.id), of);
        }
        assert_eq!(runs_as("tab.new"), "tab.new");
        assert_eq!(runs_as("nope"), "nope");
    }

    #[test]
    fn a_second_key_cannot_take_one_another_command_holds() {
        let resolved = resolve_on(&HashMap::new(), Platform::Other);
        let bind = |id, text| validate_binding_on(&resolved, id, Some(text), Platform::Other);
        assert_eq!(
            bind("tab.new", "F5"),
            Err(KeymapError::Conflict("nav.reload.alt"))
        );
        assert_eq!(
            bind("tab.new", "Alt+Left"),
            Err(KeymapError::Conflict("nav.back.alt"))
        );
        assert_eq!(
            bind("nav.reload", "Ctrl+Shift+R"),
            Err(KeymapError::Conflict("nav.hardReload"))
        );
        assert!(bind("nav.back.alt", "Alt+Up").is_err());
        assert_eq!(
            bind("nav.back.alt", "Alt+Home"),
            Err(KeymapError::Conflict("nav.home"))
        );
        let mut overrides = HashMap::new();
        overrides.insert("nav.back.alt".into(), "".into());
        let resolved = resolve_on(&overrides, Platform::Other);
        assert_eq!(
            validate_binding_on(&resolved, "tab.new", Some("Alt+Left"), Platform::Other),
            Ok(Some("Alt+Left".into()))
        );
    }

    #[test]
    fn new_agent_session_has_one_shortcut_on_each_supported_platform() {
        for platform in [Platform::Mac, Platform::Other] {
            let entries = resolve_on(&HashMap::new(), platform);
            let start = entries
                .iter()
                .find(|entry| entry.id == "desk.agent.start")
                .unwrap();
            assert_eq!(start.title, "New Agent Session…");
            assert!(start.accelerator.is_some());
            assert_eq!(
                entries
                    .iter()
                    .filter(|entry| entry.accelerator == start.accelerator)
                    .count(),
                1
            );
        }
        assert_eq!(feature_of("desk.agent.start"), Some("ai"));
    }

    #[test]
    fn the_sidebar_toggle_is_a_registered_view_command() {
        // The id predates hiding the sidebar; shortcuts people saved name it.
        let command = get("sidebar.toggleCompact").expect("sidebar toggle command");
        assert_eq!(command.title, "Toggle Sidebar");
        assert_eq!(command.group, Group::View);
    }

    #[test]
    fn split_selection_is_a_registered_ui_command_without_an_accelerator() {
        let command = get("split.choose").expect("split selection command");
        assert_eq!(command.title, "Split View…");
        assert_eq!(command.keys, Keys::NONE);
        assert_eq!(command.group, Group::File);
    }

    #[test]
    fn every_feature_command_names_its_switch() {
        assert_eq!(feature_of("work.dictate"), None);
        assert_eq!(feature_of("tool.ai"), Some("ai"));
        assert_eq!(feature_of("work.pane.close"), None);
        assert_eq!(feature_of("browser.work"), None);
        for id in ["tool.notes", "browser.notes", "note.new"] {
            assert_eq!(feature_of(id), Some("notes"));
        }
        for id in ["tool.tasks", "browser.tasks", "tool.inbox", "capture.task"] {
            assert_eq!(feature_of(id), Some("tasks"));
        }
        for id in ["tool.time", "browser.time"] {
            assert_eq!(feature_of(id), Some("time"));
        }
        assert_eq!(feature_of("tab.new"), None);
        assert_eq!(feature_of("tool.bookmarks"), None);
    }

    #[test]
    fn inbox_has_platform_keys_and_global_capture_is_unbound() {
        let inbox = get("tool.inbox").unwrap();
        assert_eq!(inbox.keys.on(Platform::Mac), Some("CmdOrCtrl+Shift+I"));
        assert_eq!(inbox.keys.on(Platform::Other), Some("Ctrl+Shift+X"));
        let capture = get("capture.task").unwrap();
        assert_eq!(capture.group, Group::Global);
        assert_eq!(capture.keys, Keys::NONE);
    }
}
