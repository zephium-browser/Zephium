//! What opens the launcher from anywhere: a global shortcut anyone can
//! record, and on macOS an opt-in double tap of a modifier. Every good
//! two-key combination is already claimed by some other tool, so the choice
//! belongs to the person, and the settings page reports whether it holds.
use std::str::FromStr;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use zephium_core::ports::store::Store;

#[cfg(target_os = "macos")]
mod double_tap;

pub const DEFAULT: &str = "CmdOrCtrl+Shift+Space";
const SHORTCUT_KEY: &str = "launcher.shortcut";
const DOUBLE_TAP_KEY: &str = "launcher.double-tap";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum DoubleTap {
    #[default]
    Off,
    Command,
    Option,
}

/// Why a recorded shortcut was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    Invalid,
    /// Shift alone does not make a key global; it would type a capital.
    NeedsModifier,
    /// The system itself answers to it, such as Spotlight or input sources.
    System,
    /// Apps use it for their own commands, such as Redo.
    AppCommand,
    /// Registration failed, usually because another application holds it.
    Unavailable,
    /// This platform's shortcut is managed elsewhere.
    Unsupported,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct LauncherTrigger {
    pub shortcut: String,
    pub default_shortcut: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub capture_shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional)]
    pub capture_registered: bool,
    /// The shortcut is registered and will open the launcher.
    pub registered: bool,
    pub editable: bool,
    pub double_tap: DoubleTap,
    pub double_tap_supported: bool,
    /// Double tap needs Accessibility permission to observe modifier keys
    /// while another application is in front.
    pub accessibility: bool,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TriggerChange {
    Applied {
        trigger: LauncherTrigger,
    },
    Rejected {
        reason: Rejection,
        trigger: LauncherTrigger,
    },
}

#[derive(Default)]
pub struct Trigger(Mutex<State>);

#[derive(Default)]
struct State {
    launcher: Binding,
    capture: Binding,
    recording: bool,
    double_tap: DoubleTap,
}

#[derive(Default)]
struct Binding {
    accelerator: String,
    registered: Option<Shortcut>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Launcher,
    Capture,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::Launcher => SHORTCUT_KEY,
            Self::Capture => zephium_core::preferences::CAPTURE_SHORTCUT,
        }
    }

    fn binding(self, state: &mut State) -> &mut Binding {
        match self {
            Self::Launcher => &mut state.launcher,
            Self::Capture => &mut state.capture,
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Launcher => Self::Capture,
            Self::Capture => Self::Launcher,
        }
    }
}

/// Checks a recorded accelerator before anything is unregistered, so a bad
/// choice never costs the working one.
pub fn validate(accelerator: &str) -> Result<Shortcut, Rejection> {
    if accelerator.is_empty() || accelerator.len() > 64 {
        return Err(Rejection::Invalid);
    }
    let shortcut = Shortcut::from_str(accelerator).map_err(|_| Rejection::Invalid)?;
    let mods = shortcut.mods;
    if !mods.intersects(Modifiers::SUPER | Modifiers::CONTROL | Modifiers::ALT) {
        return Err(Rejection::NeedsModifier);
    }
    if system(mods, shortcut.key) {
        return Err(Rejection::System);
    }
    // The primary modifier with a character is how every app spells its own
    // commands: ⌘⇧Z is Redo, ⌘⇧T reopens a tab. Taking one globally breaks
    // it in every app while Zephium runs.
    let primary = if cfg!(target_os = "macos") {
        Modifiers::SUPER
    } else {
        Modifiers::CONTROL
    };
    if mods.difference(Modifiers::SHIFT) == primary && character(shortcut.key) {
        return Err(Rejection::AppCommand);
    }
    Ok(shortcut)
}

fn character(key: Code) -> bool {
    use Code::*;
    !matches!(
        key,
        Space
            | Escape
            | Tab
            | Enter
            | Backspace
            | Delete
            | ArrowUp
            | ArrowDown
            | ArrowLeft
            | ArrowRight
            | Home
            | End
            | PageUp
            | PageDown
            | F1
            | F2
            | F3
            | F4
            | F5
            | F6
            | F7
            | F8
            | F9
            | F10
            | F11
            | F12
            | F13
            | F14
            | F15
            | F16
            | F17
            | F18
            | F19
            | F20
    )
}

fn system(mods: Modifiers, key: Code) -> bool {
    let (cmd, ctrl, alt, shift) = (
        Modifiers::SUPER,
        Modifiers::CONTROL,
        Modifiers::ALT,
        Modifiers::SHIFT,
    );
    if cfg!(target_os = "macos") {
        let reserved: &[(Modifiers, Code)] = &[
            (cmd, Code::Space),               // Spotlight
            (ctrl, Code::Space),              // Previous input source
            (ctrl.union(alt), Code::Space),   // Next input source
            (ctrl.union(cmd), Code::Space),   // Emoji & Symbols
            (alt.union(cmd), Code::Space),    // Finder search
            (cmd, Code::Tab),                 // App switcher
            (cmd.union(shift), Code::Tab),    // App switcher, backwards
            (cmd, Code::Backquote),           // Window switcher
            (cmd.union(alt), Code::Escape),   // Force Quit
            (cmd.union(shift), Code::Digit3), // Screenshots
            (cmd.union(shift), Code::Digit4),
            (cmd.union(shift), Code::Digit5),
            (ctrl.union(cmd), Code::KeyQ), // Lock Screen
            (ctrl.union(cmd), Code::KeyF), // Full Screen
        ];
        reserved.iter().any(|&(m, k)| m == mods && k == key)
    } else {
        mods.contains(cmd)
            || (mods == alt && matches!(key, Code::Tab | Code::F4 | Code::Space))
            || (mods == ctrl.union(alt) && key == Code::Delete)
            || (mods == ctrl.union(shift) && key == Code::Escape)
    }
}

fn register(app: &AppHandle, shortcut: &Shortcut, kind: Kind) -> bool {
    let registered = app
        .global_shortcut()
        .on_shortcut(*shortcut, move |app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                let _ = crate::execute_command(
                    app,
                    match kind {
                        Kind::Launcher => "launcher.toggle",
                        Kind::Capture => "capture.task",
                    },
                );
            }
        });
    if let Err(error) = &registered {
        crate::write_diagnostic(format_args!("launcher: shortcut unavailable: {error}"));
    }
    registered.is_ok()
}

fn unregister(app: &AppHandle, shortcut: &Shortcut) {
    let _ = app.global_shortcut().unregister(*shortcut);
}

fn setting(key: &str) -> Option<String> {
    crate::APP_STORE
        .get()
        .and_then(|store| store.app_setting(key))
        .filter(|value| !value.is_empty())
}

fn persist(key: &str, value: &str) -> bool {
    crate::APP_STORE
        .get()
        .is_some_and(|store| store.set_app_setting(key.into(), value.into()))
}

/// Registers what was chosen last time, or the default. The keymap override
/// is honoured for a profile that set one before there was a recorder.
pub fn install(app: &AppHandle, keymap_override: Option<String>) {
    let shortcut = setting(SHORTCUT_KEY)
        .or(keymap_override)
        .unwrap_or_else(|| DEFAULT.into());
    let parsed = Shortcut::from_str(&shortcut)
        .ok()
        .or_else(|| Shortcut::from_str(DEFAULT).ok());
    let registered = parsed.filter(|parsed| register(app, parsed, Kind::Launcher));
    let capture = setting(Kind::Capture.key()).unwrap_or_default();
    let capture_registered = validate(&capture)
        .ok()
        .filter(|_| crate::overlay::capture_enabled(app))
        .filter(|key| Some(*key) != parsed && register(app, key, Kind::Capture));
    let double_tap = match setting(DOUBLE_TAP_KEY).as_deref() {
        Some("command") => DoubleTap::Command,
        Some("option") => DoubleTap::Option,
        _ => DoubleTap::Off,
    };
    if let Some(trigger) = app.try_state::<Trigger>() {
        let mut state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
        state.launcher = Binding {
            accelerator: shortcut,
            registered,
        };
        state.capture = Binding {
            accelerator: capture,
            registered: capture_registered,
        };
        state.double_tap = double_tap;
    }
    #[cfg(target_os = "macos")]
    double_tap::apply(app, double_tap);
}

pub fn snapshot(app: &AppHandle) -> LauncherTrigger {
    let (shortcut, registered, capture_shortcut, capture_registered, double_tap) =
        app.try_state::<Trigger>().map_or_else(
            || (DEFAULT.to_owned(), false, None, false, DoubleTap::Off),
            |trigger| {
                let state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
                (
                    state.launcher.accelerator.clone(),
                    state.launcher.registered.is_some(),
                    (!state.capture.accelerator.is_empty())
                        .then(|| state.capture.accelerator.clone()),
                    state.capture.registered.is_some(),
                    state.double_tap,
                )
            },
        );
    #[cfg(target_os = "macos")]
    let accessibility = {
        // Permission can be granted in System Settings at any time; the
        // settings page asks again when it is shown, which is when the
        // observers are brought in line with it.
        double_tap::apply(app, double_tap);
        double_tap::trusted()
    };
    #[cfg(not(target_os = "macos"))]
    let accessibility = false;
    LauncherTrigger {
        shortcut,
        default_shortcut: DEFAULT.into(),
        capture_shortcut,
        capture_registered,
        registered,
        editable: cfg!(not(target_os = "linux")),
        double_tap,
        double_tap_supported: cfg!(target_os = "macos"),
        accessibility,
    }
}

pub fn set_shortcut(app: &AppHandle, accelerator: &str) -> TriggerChange {
    change(app, accelerator, Kind::Launcher)
}

pub fn refresh_capture_registration(app: &AppHandle, enabled: bool) {
    let Some(trigger) = app.try_state::<Trigger>() else {
        return;
    };
    let mut state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
    if !enabled {
        if let Some(key) = state.capture.registered.take() {
            if !state.recording {
                unregister(app, &key);
            }
        }
    } else if state.capture.registered.is_none() {
        state.capture.registered = validate(&state.capture.accelerator)
            .ok()
            .filter(|key| Some(*key) != Shortcut::from_str(&state.launcher.accelerator).ok())
            .filter(|key| state.recording || register(app, key, Kind::Capture));
    }
}

pub fn set_capture_shortcut(app: &AppHandle, accelerator: &str) -> TriggerChange {
    if !crate::overlay::capture_enabled(app) {
        return TriggerChange::Rejected {
            reason: Rejection::Unavailable,
            trigger: snapshot(app),
        };
    }
    change(app, accelerator, Kind::Capture)
}

fn change(app: &AppHandle, accelerator: &str, kind: Kind) -> TriggerChange {
    let rejected = |reason| TriggerChange::Rejected {
        reason,
        trigger: snapshot(app),
    };
    if cfg!(target_os = "linux") {
        return rejected(Rejection::Unsupported);
    }
    let Some(trigger) = app.try_state::<Trigger>() else {
        return rejected(Rejection::Unavailable);
    };
    let result = trigger.0.lock().unwrap_or_else(|e| e.into_inner()).change(
        kind,
        accelerator,
        |key, kind| register(app, key, kind),
        |key| unregister(app, key),
        persist,
    );
    match result {
        Ok(()) => TriggerChange::Applied {
            trigger: snapshot(app),
        },
        Err(reason) => rejected(reason),
    }
}

impl State {
    fn change(
        &mut self,
        kind: Kind,
        accelerator: &str,
        mut register: impl FnMut(&Shortcut, Kind) -> bool,
        mut unregister: impl FnMut(&Shortcut),
        persist: impl FnOnce(&str, &str) -> bool,
    ) -> Result<(), Rejection> {
        let desired = if kind == Kind::Capture && accelerator.is_empty() {
            None
        } else {
            Some(validate(accelerator)?)
        };
        let other = kind.other();
        if desired.is_some() && desired == Shortcut::from_str(&other.binding(self).accelerator).ok()
        {
            return Err(Rejection::Unavailable);
        }
        let recording = self.recording;
        let binding = kind.binding(self);
        let old = binding.registered.filter(|_| !recording);
        let new = desired.filter(|key| Some(*key) != old);
        if new.is_some_and(|key| !register(&key, kind)) {
            return Err(Rejection::Unavailable);
        }
        if !persist(kind.key(), accelerator) {
            if let Some(key) = new {
                unregister(&key);
            }
            return Err(Rejection::Unavailable);
        }
        if let Some(key) = old.filter(|key| Some(*key) != desired) {
            unregister(&key);
        }
        binding.registered = desired;
        binding.accelerator = accelerator.to_owned();
        if recording {
            let binding = other.binding(self);
            binding.registered = binding.registered.filter(|key| register(key, other));
            self.recording = false;
        }
        Ok(())
    }
}

/// While a new shortcut is being recorded the current one must not fire, or
/// pressing it to re-record would open the launcher instead.
pub fn recording(app: &AppHandle, active: bool) {
    let Some(trigger) = app.try_state::<Trigger>() else {
        return;
    };
    let mut state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
    if state.recording == active {
        return;
    }
    state.recording = active;
    for kind in [Kind::Launcher, Kind::Capture] {
        let binding = kind.binding(&mut state);
        if active {
            if let Some(key) = binding.registered {
                unregister(app, &key);
            }
        } else {
            binding.registered = binding.registered.filter(|key| register(app, key, kind));
        }
    }
}

pub fn set_double_tap(app: &AppHandle, mode: DoubleTap) -> LauncherTrigger {
    if let Some(trigger) = app.try_state::<Trigger>() {
        trigger
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .double_tap = mode;
    }
    persist(
        DOUBLE_TAP_KEY,
        match mode {
            DoubleTap::Off => "off",
            DoubleTap::Command => "command",
            DoubleTap::Option => "option",
        },
    );
    #[cfg(target_os = "macos")]
    if mode != DoubleTap::Off && !double_tap::trusted() {
        double_tap::request();
    }
    snapshot(app)
}

pub fn open_accessibility_settings() {
    #[cfg(target_os = "macos")]
    double_tap::open_settings();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_shortcuts_need_a_real_modifier() {
        assert!(validate(DEFAULT).is_ok());
        #[cfg(target_os = "macos")]
        assert!(validate("Alt+Space").is_ok());
        #[cfg(not(target_os = "macos"))]
        assert_eq!(validate("Alt+Space"), Err(Rejection::System));
        assert!(validate("Ctrl+Alt+KeyK").is_ok());
        assert_eq!(validate("Shift+Space"), Err(Rejection::NeedsModifier));
        assert_eq!(validate("Space"), Err(Rejection::NeedsModifier));
        assert_eq!(validate("Nonsense+Key"), Err(Rejection::Invalid));
        assert_eq!(validate(""), Err(Rejection::Invalid));
    }

    #[test]
    fn app_commands_cannot_be_taken_globally() {
        // Redo, reopen tab and find in every app.
        for taken in [
            "CmdOrCtrl+Shift+KeyZ",
            "CmdOrCtrl+Shift+KeyT",
            "CmdOrCtrl+KeyF",
        ] {
            assert_eq!(validate(taken), Err(Rejection::AppCommand), "{taken}");
        }
        assert!(validate("CmdOrCtrl+Shift+F5").is_ok());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_keeps_its_own_shortcuts() {
        for taken in [
            "Cmd+Space",
            "Ctrl+Space",
            "Ctrl+Alt+Space",
            "Ctrl+Cmd+Space",
            "Alt+Cmd+Space",
        ] {
            assert_eq!(validate(taken), Err(Rejection::System), "{taken}");
        }
    }
}

#[cfg(test)]
mod capture_tests {
    use super::*;
    #[test]
    fn collision_and_failed_write_leave_the_previous_shortcut_registered() {
        let launcher = validate(DEFAULT).unwrap();
        let old = validate("Ctrl+Alt+KeyK").unwrap();
        let mut state = State {
            launcher: Binding {
                accelerator: DEFAULT.into(),
                registered: Some(launcher),
            },
            capture: Binding {
                accelerator: "Ctrl+Alt+KeyK".into(),
                registered: Some(old),
            },
            ..State::default()
        };
        let change = |_: &Shortcut, _: Kind| panic!("should not register");
        assert_eq!(
            state.change(
                Kind::Capture,
                DEFAULT,
                change,
                |_| panic!(),
                |_, _| panic!()
            ),
            Err(Rejection::Unavailable)
        );
        assert_eq!(
            state.change(
                Kind::Capture,
                "Ctrl+Alt+KeyJ",
                |_, _| false,
                |_| panic!(),
                |_, _| panic!()
            ),
            Err(Rejection::Unavailable)
        );
        let mut removed = vec![];
        assert_eq!(
            state.change(
                Kind::Capture,
                "Ctrl+Alt+KeyJ",
                |_, _| true,
                |key| removed.push(*key),
                |_, _| false
            ),
            Err(Rejection::Unavailable)
        );
        assert_eq!(removed, [validate("Ctrl+Alt+KeyJ").unwrap()]);
        assert_eq!(state.capture.registered, Some(old));
        assert_eq!(state.launcher.registered, Some(launcher));
        state
            .change(
                Kind::Capture,
                "",
                change,
                |key| assert_eq!(*key, old),
                |key, value| key == "capture.shortcut" && value.is_empty(),
            )
            .unwrap();
        assert!(state.capture.registered.is_none());
        state.recording = true;
        let mut registered = vec![];
        state
            .change(
                Kind::Capture,
                "Ctrl+Alt+KeyK",
                |key, _| {
                    registered.push(*key);
                    true
                },
                |_| panic!(),
                |_, _| true,
            )
            .unwrap();
        assert_eq!(registered, [old, launcher]);
        assert!(!state.recording);
    }
}
