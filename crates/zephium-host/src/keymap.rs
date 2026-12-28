use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
#[cfg(not(target_os = "windows"))]
use std::sync::Arc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock, RwLock,
};
use zephium_core::accelerator::{Accelerator, AcceleratorError, Platform};
use zephium_core::commands::{self, Group, KeymapError, ResolvedCommand};
use zephium_core::ports::engine::Shortcut;
use zephium_core::ports::store::Store;
use zephium_store::SqliteStore;

const MAX_COMMAND_ID_BYTES: usize = 128;

const SETTING: &str = "keymap";
const FEATURES: [&str; 5] = ["ai", "work", "notes", "tasks", "time"];
const MAX_ACCELERATOR_BYTES: usize = 64;
/// Work keys that belong to a page opened from a desk map, not to the pane.
const MAP_PAGE_KEYS: [&str; 1] = ["desk.returnToMoment"];
/// Keys the desk alone answers, never matched over a page.
const DESK_KEYS: [&str; 1] = ["desk.overview"];

type EngineTable = Box<dyn Fn(Vec<Shortcut>) + Send + Sync>;

/// The commands a window does. A page hands only their keys over and keeps
/// all others for itself.
pub const IN_USE: &[&str] = &[
    "work.dictate",
    "tab.new",
    "url.focus",
    "tab.close",
    "nav.back",
    "nav.forward",
    "nav.reload",
    "nav.home",
    "find.show",
    "find.next",
    "find.previous",
    "page.reader",
    "page.captureTask",
    "page.clipNote",
    "note.picture",
    "split.choose",
    "page.copyLink",
    "page.save",
    "page.print",
    "page.viewSource",
    "bookmark.add",
    "tab.reopen",
    "tab.next",
    "tab.previous",
    "nav.hardReload",
    "nav.stop",
    "page.devtools",
    "window.fullscreen",
    "tool.notes",
    "note.new",
    "tool.tasks",
    "tool.time",
    "tool.ai",
    "launcher.toggle",
    "launcher.clipboard",
    "tool.history",
    "tool.bookmarks",
    "tool.downloads",
    "browser.settings",
    "zoom.in",
    "zoom.out",
    "zoom.reset",
    "sidebar.toggleCompact",
    "tab.recent.next",
    "tab.recent.previous",
    "window.newPrivate",
    "space.previous",
    "space.next",
    "space.select.1",
    "space.select.2",
    "space.select.3",
    "space.select.4",
    "space.select.5",
    "space.select.6",
    "space.select.7",
    "space.select.8",
    "space.select.9",
    "tab.select.1",
    "tab.select.2",
    "tab.select.3",
    "tab.select.4",
    "tab.select.5",
    "tab.select.6",
    "tab.select.7",
    "tab.select.8",
    "tab.select.last",
];

#[derive(Default)]
pub struct Keymap {
    prefix: String,
    overrides: RwLock<HashMap<String, String>>,
    work_pane_shown: AtomicBool,
    /// A page opened from a desk map is in front: Escape returns to its moment.
    map_page_shown: AtomicBool,
    /// Only the presence of a valid page belongs in the rail menu. The shell owns its URL.
    home_configured: AtomicBool,
    /// Feature switches as stored, in `FEATURES` order; a feature off takes
    /// its keys and menu items away.
    off: [AtomicBool; FEATURES.len()],
    /// Keyboard settings is recording a shortcut: window-level handlers stand
    /// aside so the keys reach the recorder instead of running commands.
    recording: AtomicBool,
    engine: OnceLock<EngineTable>,
    /// Read by the GTK key handlers of the main and launcher windows.
    #[cfg(target_os = "linux")]
    window_table: Arc<RwLock<Vec<Shortcut>>>,
    #[cfg(target_os = "linux")]
    linux_launcher: OnceLock<Option<linux_shortcut::LinuxLauncherShortcut>>,
    /// Keyboard-only commands, read by the macOS key monitor. Everything else
    /// on macOS is a menu key equivalent.
    #[cfg(target_os = "macos")]
    key_table: Arc<RwLock<Vec<(Accelerator, &'static str)>>>,
}

impl Keymap {
    pub fn load(store: &SqliteStore) -> Self {
        Self::scoped(store, String::new())
    }
    pub(crate) fn scoped(store: &SqliteStore, prefix: String) -> Self {
        let keymap = Self {
            prefix,
            ..Default::default()
        };
        keymap.reload(store);
        keymap
    }

    pub(crate) fn reload(&self, store: &SqliteStore) {
        if let Some(home) = store.app_setting(&format!("{}tabs.home", self.prefix)) {
            self.follow_preference("tabs.home", &home);
        }
        for (flag, feature) in self.off.iter().zip(FEATURES) {
            let key = format!("{feature}.enabled");
            flag.store(
                store
                    .app_setting(&format!("{}{key}", self.prefix))
                    .as_deref()
                    == Some("false"),
                Ordering::Release,
            );
        }
        let stored = store
            .app_setting(&format!("{}{SETTING}", self.prefix))
            .and_then(|text| serde_json::from_str::<HashMap<String, String>>(&text).ok())
            .unwrap_or_default();
        *write(&self.overrides) = stored
            .into_iter()
            .filter(|(id, value)| {
                commands::get(id).is_some_and(|spec| spec.customizable())
                    && value.len() <= MAX_ACCELERATOR_BYTES
            })
            .take(commands::MAX_OVERRIDES)
            .collect();
        self.refresh_tables();
    }

    pub fn overrides(&self) -> HashMap<String, String> {
        read(&self.overrides).clone()
    }

    pub fn resolved(&self) -> Vec<ResolvedCommand> {
        commands::resolve(&read(&self.overrides))
    }

    /// The engine applies its table on its own thread; installing it pushes
    /// the current table immediately.
    pub fn attach_engine(&self, apply: EngineTable) {
        apply(self.engine_table());
        let _ = self.engine.set(apply);
    }

    /// Commands a page-level key table may fire. The launcher is global and
    /// registered on its own; pane keys exist only while its native page is shown, so
    /// a bare Escape never leaves an ordinary page.
    fn engine_table(&self) -> Vec<Shortcut> {
        if self.recording.load(Ordering::Acquire) {
            return vec![];
        }
        let pane = self.work_pane_shown.load(Ordering::Acquire);
        let map_page = !pane && self.map_page_shown.load(Ordering::Acquire);
        self.resolved()
            .iter()
            .filter(|command| {
                command.group != Group::Global && IN_USE.contains(&commands::runs_as(command.id))
            })
            .filter(|command| {
                command.group != Group::Work
                    || if MAP_PAGE_KEYS.contains(&command.id) {
                        map_page
                    } else {
                        pane
                    }
            })
            // Desk keys belong to the desk; on a page they stay the page's.
            .filter(|command| !DESK_KEYS.contains(&command.id))
            .filter(|command| self.offers(command.id))
            .filter_map(|command| shortcut(command.id, command.accelerator.as_deref()?))
            .collect()
    }

    #[cfg(target_os = "linux")]
    pub fn window_table(
        &self,
        launcher: Option<linux_shortcut::LinuxLauncherShortcut>,
    ) -> Arc<RwLock<Vec<Shortcut>>> {
        let _ = self.linux_launcher.set(launcher);
        self.refresh_tables();
        self.window_table.clone()
    }

    #[cfg(target_os = "macos")]
    pub fn key_table(&self) -> Arc<RwLock<Vec<(Accelerator, &'static str)>>> {
        self.key_table.clone()
    }

    pub(crate) fn refresh_tables(&self) {
        if let Some(apply) = self.engine.get() {
            apply(self.engine_table());
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let recording = self.recording.load(Ordering::Acquire);
        #[cfg(target_os = "linux")]
        {
            let mut table = if recording {
                Vec::new()
            } else {
                self.engine_table()
            };
            if let Some(Some(launcher)) = self.linux_launcher.get().filter(|_| !recording) {
                table.push(launcher.focused_shortcut());
            }
            *write(&self.window_table) = table;
        }
        #[cfg(target_os = "macos")]
        {
            *write(&self.key_table) = self
                .resolved()
                .iter()
                .filter(|_| !recording)
                .filter(|command| {
                    // Tab cycling also has a menu item, but the menu only sees
                    // the key after the focused page has, and a page keystroke
                    // hides the pointer until the mouse moves.
                    command.group == Group::Keys
                        || matches!(command.id, "tab.recent.next" | "tab.recent.previous")
                })
                .filter(|command| self.offers(command.id))
                .filter_map(|command| {
                    let accelerator = command.accelerator.as_deref()?;
                    Some((Accelerator::parse(accelerator, Platform::Mac)?, command.id))
                })
                .collect();
        }
    }

    #[cfg(target_os = "macos")]
    pub fn work_pane_shown(&self) -> bool {
        self.work_pane_shown.load(Ordering::Acquire)
    }

    #[cfg(target_os = "macos")]
    pub fn map_page_shown(&self) -> bool {
        self.map_page_shown.load(Ordering::Acquire)
    }

    fn feature_on(&self, feature: &str) -> bool {
        FEATURES
            .iter()
            .position(|known| *known == feature)
            .is_none_or(|index| !self.off[index].load(Ordering::Acquire))
    }

    pub fn ai_enabled(&self) -> bool {
        self.feature_on("ai")
    }

    /// Whether a command's feature is on, so it is matched, listed and run.
    pub fn offers(&self, command: &str) -> bool {
        commands::feature_of(command).is_none_or(|feature| self.feature_on(feature))
    }

    pub fn has_home_page(&self) -> bool {
        self.home_configured.load(Ordering::Acquire)
    }

    /// Returns whether the menu bar and shortcut tables need rebuilding.
    pub fn follow_preference(&self, key: &str, value: &str) -> bool {
        if key == "tabs.home" {
            // The rail builds its own menu on demand, without waiting on the store.
            self.home_configured.store(
                zephium_core::preferences::home_page(value).is_some(),
                Ordering::Release,
            );
            return false;
        }
        let Some(index) = key
            .strip_suffix(".enabled")
            .and_then(|feature| FEATURES.iter().position(|known| *known == feature))
        else {
            return false;
        };
        let changed =
            self.off[index].swap(value == "false", Ordering::AcqRel) != (value == "false");
        if changed {
            self.refresh_tables();
        }
        changed
    }

    fn set_recording(&self, recording: bool) {
        if self.recording.swap(recording, Ordering::AcqRel) != recording {
            self.refresh_tables();
        }
    }

    pub fn set_work_pane_shown(&self, shown: bool) {
        if self.work_pane_shown.swap(shown, Ordering::AcqRel) == shown {
            return;
        }
        self.refresh_tables();
    }

    pub fn set_map_page_shown(&self, shown: bool) {
        if self.map_page_shown.swap(shown, Ordering::AcqRel) == shown {
            return;
        }
        self.refresh_tables();
    }
    // Queue under the same lock as the edit so concurrent writes stay in order.
    // Acceptance lets the session use the new keys. It does not confirm a disk write.
    fn try_update(
        &self,
        change: impl FnOnce(&mut HashMap<String, String>),
        enqueue: impl FnOnce(String) -> bool,
    ) -> bool {
        let mut overrides = write(&self.overrides);
        let mut next = overrides.clone();
        change(&mut next);
        if next.len() > commands::MAX_OVERRIDES {
            return false;
        }
        let snapshot: BTreeMap<_, _> = next.iter().collect();
        if !serde_json::to_string(&snapshot).is_ok_and(enqueue) {
            return false;
        }
        *overrides = next;
        true
    }

    fn update(
        &self,
        store: &SqliteStore,
        change: impl FnOnce(&mut HashMap<String, String>),
    ) -> bool {
        if !self.try_update(change, |text| {
            store.set_app_setting(format!("{}{SETTING}", self.prefix), text.clone())
                && store.flush()
                && store.app_setting(&format!("{}{SETTING}", self.prefix)) == Some(text)
        }) {
            eprintln!("keymap: change was not queued");
            return false;
        }
        self.refresh_tables();

        true
    }
}
fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A page-level key for platforms that match virtual keys. The system key is
/// never part of one; on macOS these tables are unused.
pub fn shortcut(id: &str, accelerator: &str) -> Option<Shortcut> {
    let parsed = Accelerator::parse(accelerator, Platform::CURRENT)?;
    if parsed.meta {
        return None;
    }
    Some(Shortcut {
        id: id.to_owned(),
        ctrl: parsed.ctrl,
        shift: parsed.shift,
        alt: parsed.alt,
        key: parsed.key.virtual_key(),
    })
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KeymapGroup {
    App,
    File,
    Edit,
    View,
    History,
    Bookmarks,
    Window,
    Help,
    Keys,
    Global,
    Work,
}

impl From<Group> for KeymapGroup {
    fn from(group: Group) -> Self {
        match group {
            Group::App => Self::App,
            Group::File => Self::File,
            Group::Edit => Self::Edit,
            Group::View => Self::View,
            Group::History => Self::History,
            Group::Bookmarks => Self::Bookmarks,
            Group::Window => Self::Window,
            Group::Help => Self::Help,
            Group::Keys => Self::Keys,
            Group::Global => Self::Global,
            Group::Work => Self::Work,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct KeymapEntry {
    pub id: String,
    pub title: String,
    pub group: KeymapGroup,
    /// Canonical text for this platform, or null when unbound.
    pub accelerator: Option<String>,
    pub default_accelerator: Option<String>,
    pub customizable: bool,
    pub customized: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeymapOutcome {
    Applied,
    Stale,
    /// Already bound to `command`; nothing changed.
    Conflict {
        command: String,
    },
    Invalid,
    /// Needs Command or Control, or would type text.
    Unbindable,
    /// Owned by the system or by text editing.
    Reserved,
    Fixed,
    Unavailable,
}

pub fn keymap_entries(keymap: &Keymap, current: impl Fn() -> bool) -> Vec<KeymapEntry> {
    if !current() {
        return Vec::new();
    }

    keymap
        .resolved()
        .into_iter()
        .map(|command| {
            let spec = commands::get(command.id);
            KeymapEntry {
                id: command.id.to_owned(),
                title: command.title.to_owned(),
                group: command.group.into(),
                default_accelerator: spec
                    .and_then(|spec| spec.default_accelerator())
                    .and_then(|text| Accelerator::parse(text, Platform::CURRENT))
                    .map(|parsed| parsed.format(Platform::CURRENT)),
                customizable: spec.is_some_and(|spec| spec.customizable()),
                accelerator: command.accelerator,
                customized: command.customized,
            }
        })
        .collect()
}

/// Binds `id` to `accelerator`, or unbinds it when null. A conflict is
/// reported, never resolved silently: the person decides what loses its key,
/// and `replace` takes it from the other command in the same change.
pub fn keymap_bind(
    store: &SqliteStore,
    keymap: &Keymap,
    current: impl Fn() -> bool,
    id: String,
    accelerator: Option<String>,
    replace: Option<&str>,
) -> KeymapOutcome {
    if !current()
        || id.len() > MAX_COMMAND_ID_BYTES
        || accelerator
            .as_deref()
            .is_some_and(|text| text.len() > MAX_ACCELERATOR_BYTES)
    {
        return KeymapOutcome::Invalid;
    }

    let resolved = keymap.resolved();
    let mut result = commands::validate_binding(&resolved, &id, accelerator.as_deref());
    if replace.is_some() && result.is_ok() {
        return KeymapOutcome::Stale;
    }
    let mut displaced = None;
    if let Err(KeymapError::Conflict(other)) = result
        && replace == Some(other)
        && commands::get(other).is_some_and(|spec| spec.customizable())
    {
        let freed: Vec<_> = resolved
            .into_iter()
            .map(|mut command| {
                if command.id == other {
                    command.accelerator = None;
                }
                command
            })
            .collect();
        displaced = Some(other);
        result = commands::validate_binding(&freed, &id, accelerator.as_deref());
    }
    match result {
        Ok(canonical) => {
            let default = commands::get(&id)
                .and_then(|spec| spec.default_accelerator())
                .and_then(|text| Accelerator::parse(text, Platform::CURRENT))
                .map(|parsed| parsed.format(Platform::CURRENT));
            let applied = keymap.update(store, |overrides| {
                if let Some(other) = displaced {
                    overrides.insert(other.to_owned(), String::new());
                }
                // Choosing the default again is a reset, so a later change to
                // the default reaches this person too.
                if canonical == default {
                    overrides.remove(&id);
                } else {
                    overrides.insert(id.clone(), canonical.unwrap_or_default());
                }
            });
            if applied {
                KeymapOutcome::Applied
            } else {
                KeymapOutcome::Unavailable
            }
        }
        Err(KeymapError::Conflict(command))
            if commands::get(command).is_some_and(|spec| !spec.customizable()) =>
        {
            KeymapOutcome::Fixed
        }
        Err(KeymapError::Conflict(command)) => KeymapOutcome::Conflict {
            command: command.to_owned(),
        },
        Err(KeymapError::UnknownCommand) => KeymapOutcome::Invalid,
        Err(KeymapError::Fixed) => KeymapOutcome::Fixed,
        Err(KeymapError::Accelerator(AcceleratorError::Invalid)) => KeymapOutcome::Invalid,
        Err(KeymapError::Accelerator(AcceleratorError::Unbindable)) => KeymapOutcome::Unbindable,
        Err(KeymapError::Accelerator(AcceleratorError::Reserved)) => KeymapOutcome::Reserved,
    }
}

/// Starts or ends recording in Keyboard settings. Chrome ends it on every exit
/// path: a recorded key, Escape, losing focus, and leaving the page.
pub fn keymap_record(keymap: &Keymap, current: impl Fn() -> bool, active: bool) -> bool {
    if !current() {
        return false;
    }

    keymap.set_recording(active);
    true
}

/// Restores one command's default, or every default when `id` is null.
pub fn keymap_reset(
    store: &SqliteStore,
    keymap: &Keymap,
    current: impl Fn() -> bool,
    id: Option<String>,
) -> KeymapOutcome {
    if let Some(id) = id {
        let default = commands::get(&id)
            .and_then(|spec| spec.default_accelerator())
            .map(str::to_owned);
        return keymap_bind(store, keymap, current, id, default, None);
    }
    if current() && keymap.update(store, HashMap::clear) {
        KeymapOutcome::Applied
    } else {
        KeymapOutcome::Unavailable
    }
}
