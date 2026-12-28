//! The keys that are heard over every app, owned by the UI thread: one for
//! the launcher and one for what was copied.
use std::collections::HashMap;

#[cfg(target_os = "macos")]
use global_hotkey::hotkey::{Code, Modifiers};
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, Global};

/// What is known of a key. The system doesn't say when another program has it
/// too, so only a press that arrives proves that it works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Waiting,
    Proven,
    Refused,
}

#[derive(Default)]
struct Held {
    current: Option<HotKey>,
    /// Space with another key, which is taken in a way of its own.
    #[cfg(target_os = "macos")]
    alone: Option<zephium_system::SpaceKey>,
    refused: Option<String>,
    proven: bool,
}

#[derive(Default)]
struct Keys {
    manager: Option<GlobalHotKeyManager>,
    held: HashMap<&'static str, Held>,
}
impl Global for Keys {}

impl Held {
    fn take(&mut self, key: HotKey, manager: &GlobalHotKeyManager) -> bool {
        #[cfg(target_os = "macos")]
        if key.key == Code::Space {
            let mods = key.mods;
            let held = [
                mods.intersects(Modifiers::SUPER | Modifiers::META),
                mods.contains(Modifiers::SHIFT),
                mods.contains(Modifiers::ALT),
                mods.contains(Modifiers::CONTROL),
            ];
            self.alone = zephium_system::SpaceKey::take(held, key.id());
            return self.alone.is_some();
        }
        manager.register(key).is_ok()
    }
}

/// `open` hears which of the commands was pressed.
pub fn install(cx: &mut App, open: impl Fn(&'static str, &mut App) + 'static) {
    cx.set_global(Keys::default());
    let (send, events) = async_channel::bounded(1);
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = send.try_send(event.id);
        }
    }));
    cx.spawn(async move |cx| {
        while let Ok(id) = events.recv().await {
            cx.update(|cx| {
                let mut held = cx.global_mut::<Keys>().held.iter_mut();
                let pressed = held.find(|(_, held)| held.current.is_some_and(|k| k.id() == id));
                let Some((command, held)) = pressed else {
                    return;
                };
                let command = *command;
                if !std::mem::replace(&mut held.proven, true) {
                    cx.refresh_windows();
                }
                open(command, cx);
            });
        }
    })
    .detach();
}

/// Nothing where no key is taken, as in every run that only tries things.
pub(crate) fn stands(command: &str, cx: &App) -> Option<Stands> {
    let held = cx.try_global::<Keys>()?.held.get(command)?;
    if held.refused.is_some() {
        return Some(Stands::Refused);
    }
    held.current?;
    Some(if held.proven {
        Stands::Proven
    } else {
        Stands::Waiting
    })
}

/// Tries keys again that couldn't be had before.
pub(crate) fn again(command: &'static str, keys: &str, cx: &mut App) -> bool {
    if cx.try_global::<Keys>().is_some()
        && let Some(held) = cx.global_mut::<Keys>().held.get_mut(command)
    {
        held.refused = None;
    }
    bind(command, Some(keys), cx)
}

/// Takes these keys, or gives back the ones it had. Only ever what the person
/// chose: nothing is taken by itself.
pub(crate) fn bind(command: &'static str, keys: Option<&str>, cx: &mut App) -> bool {
    if cx.try_global::<Keys>().is_none() {
        return true;
    }
    let Keys { manager, held } = cx.global_mut::<Keys>();
    let held = held.entry(command).or_default();
    let want = keys.and_then(|k| k.parse::<HotKey>().ok());
    if keys.is_some() && held.refused.as_deref() == keys {
        return true;
    }
    if want == held.current && keys.is_some() == want.is_some() {
        held.refused = None;
        return true;
    }
    let old = held.current.take();
    #[cfg(target_os = "macos")]
    let old = old.filter(|_| held.alone.take().is_none());
    if let (Some(old), Some(manager)) = (old, &manager) {
        let _ = manager.unregister(old);
    }
    held.refused = None;
    held.proven = false;
    let Some(keys) = keys else { return true };
    if manager.is_none() {
        *manager = GlobalHotKeyManager::new().ok();
    }
    if let (Some(want), Some(manager)) = (want, &manager)
        && held.take(want, manager)
    {
        held.current = Some(want);
        true
    } else {
        held.refused = Some(keys.to_owned());
        false
    }
}

/// Lets a picture show a key as it would stand. No key is taken for it.
#[cfg(test)]
pub(crate) fn pretend(command: &'static str, stands: Stands, cx: &mut App) {
    let held = Held {
        current: zephium_core::commands::LAUNCHER_KEYS.parse().ok(),
        #[cfg(target_os = "macos")]
        alone: None,
        refused: (stands == Stands::Refused).then(|| "Alt+Space".to_owned()),
        proven: stands == Stands::Proven,
    };
    cx.default_global::<Keys>().held.insert(command, held);
}
