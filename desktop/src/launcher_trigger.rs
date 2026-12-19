//! What opens the launcher from anywhere: a global shortcut anyone can
//! record, and on macOS an opt-in double tap of a modifier. Every good
//! two-key combination is already claimed by some other tool, so the choice
//! belongs to the person, and the settings page reports whether it holds.
use std::str::FromStr;
use std::sync::Mutex;
use std::time::Duration;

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
    shortcut: String,
    registered: Option<Shortcut>,
    recording: bool,
    double_tap: DoubleTap,
    /// Identifies the pending retry, so a change to the shortcut or a
    /// recording session retires it instead of letting it take one back.
    retry: u64,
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

fn register(app: &AppHandle, shortcut: &Shortcut) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(*shortcut, |app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                let _ = crate::execute_command(app, "launcher.toggle");
            }
        })
        .map_err(|error| error.to_string())
}

fn unregister(app: &AppHandle, shortcut: &Shortcut) {
    let _ = app.global_shortcut().unregister(*shortcut);
}

/// A global shortcut is one system-wide resource. A second Zephium instance,
/// started from another data directory, can hold it first, so keep trying
/// while this instance runs and take it back once that one exits.
const RETRY_FIRST: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(60);

fn schedule_retry(app: &AppHandle) {
    let Some(trigger) = app.try_state::<Trigger>() else {
        return;
    };
    let generation = {
        let mut state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.registered.is_some()
            || state.recording
            || Shortcut::from_str(&state.shortcut).is_err()
        {
            return;
        }
        state.retry = state.retry.wrapping_add(1);
        state.retry
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut delay = RETRY_FIRST;
        loop {
            tokio::time::sleep(delay).await;
            let retry_app = app.clone();
            if app
                .run_on_main_thread(move || reconcile(&retry_app, generation))
                .is_err()
            {
                return;
            }
            let Some(trigger) = app.try_state::<Trigger>() else {
                return;
            };
            let waiting = {
                let state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
                state.retry == generation
                    && state.registered.is_none()
                    && !state.recording
                    && Shortcut::from_str(&state.shortcut).is_ok()
            };
            if !waiting {
                return;
            }
            delay = (delay * 2).min(RETRY_MAX);
        }
    });
}

/// Runs on the main thread, so a shortcut the person just changed or released
/// for recording is never taken back by an older retry.
fn reconcile(app: &AppHandle, generation: u64) {
    let Some(trigger) = app.try_state::<Trigger>() else {
        return;
    };
    let shortcut = {
        let state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.retry != generation || state.registered.is_some() || state.recording {
            return;
        }
        Shortcut::from_str(&state.shortcut).ok()
    };
    let Some(shortcut) = shortcut else { return };
    if register(app, &shortcut).is_err() {
        return;
    }
    let mut state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
    if state.retry == generation && state.registered.is_none() && !state.recording {
        state.registered = Some(shortcut);
        drop(state);
        crate::write_diagnostic(format_args!("launcher: shortcut reclaimed"));
    } else if state.registered.map(|registered| registered.id()) != Some(shortcut.id()) {
        // A newer choice settled while this registration ran; it does not
        // belong to the person anymore.
        drop(state);
        unregister(app, &shortcut);
    }
}

fn setting(key: &str) -> Option<String> {
    crate::APP_STORE
        .get()
        .and_then(|store| store.app_setting(key))
        .filter(|value| !value.is_empty())
}

fn persist(key: &str, value: &str) {
    if let Some(store) = crate::APP_STORE.get() {
        store.set_app_setting(key.into(), value.into());
    }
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
    let registered = parsed.filter(|parsed| {
        let registered = register(app, parsed);
        if let Err(error) = &registered {
            crate::write_diagnostic(format_args!("launcher: shortcut unavailable: {error}"));
        }
        registered.is_ok()
    });
    let double_tap = match setting(DOUBLE_TAP_KEY).as_deref() {
        Some("command") => DoubleTap::Command,
        Some("option") => DoubleTap::Option,
        _ => DoubleTap::Off,
    };
    if let Some(trigger) = app.try_state::<Trigger>() {
        let mut state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
        state.shortcut = shortcut;
        state.registered = registered;
        state.double_tap = double_tap;
    }
    schedule_retry(app);
    #[cfg(target_os = "macos")]
    double_tap::apply(app, double_tap);
}

pub fn snapshot(app: &AppHandle) -> LauncherTrigger {
    let (shortcut, registered, double_tap) = app.try_state::<Trigger>().map_or_else(
        || (DEFAULT.to_owned(), false, DoubleTap::Off),
        |trigger| {
            let state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
            (
                state.shortcut.clone(),
                state.registered.is_some() || state.recording,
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
        registered,
        editable: cfg!(not(target_os = "linux")),
        double_tap,
        double_tap_supported: cfg!(target_os = "macos"),
        accessibility,
    }
}

pub fn set_shortcut(app: &AppHandle, accelerator: &str) -> TriggerChange {
    let rejected = |reason| TriggerChange::Rejected {
        reason,
        trigger: snapshot(app),
    };
    if cfg!(target_os = "linux") {
        return rejected(Rejection::Unsupported);
    }
    let shortcut = match validate(accelerator) {
        Ok(shortcut) => shortcut,
        Err(reason) => return rejected(reason),
    };
    let Some(trigger) = app.try_state::<Trigger>() else {
        return rejected(Rejection::Unavailable);
    };
    let previous = {
        let mut state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
        state.recording = false;
        state.retry = state.retry.wrapping_add(1);
        state.registered.take()
    };
    if let Some(previous) = &previous {
        unregister(app, previous);
    }
    if register(app, &shortcut).is_err() {
        // Put back what worked rather than leave the launcher unreachable.
        let restored = previous.filter(|previous| register(app, previous).is_ok());
        trigger
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .registered = restored;
        schedule_retry(app);
        return rejected(Rejection::Unavailable);
    }
    {
        let mut state = trigger.0.lock().unwrap_or_else(|e| e.into_inner());
        state.shortcut = accelerator.to_owned();
        state.registered = Some(shortcut);
    }
    persist(SHORTCUT_KEY, accelerator);
    TriggerChange::Applied {
        trigger: snapshot(app),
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
    state.retry = state.retry.wrapping_add(1);
    let current = state.registered.take();
    let shortcut = state.shortcut.clone();
    drop(state);
    if active {
        if let Some(current) = &current {
            unregister(app, current);
        }
        trigger
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .registered = current;
        return;
    }
    let restored = Shortcut::from_str(&shortcut)
        .ok()
        .filter(|shortcut| register(app, shortcut).is_ok());
    trigger
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .registered = restored;
    schedule_retry(app);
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
