//! The keys that are heard over every app, owned by the UI thread: one for
//! the launcher and one for what was copied.
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;

#[cfg(target_os = "macos")]
use global_hotkey::hotkey::{Code, Modifiers};
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, Global};

/// What is known of a key. The system doesn't say when another program has it
/// too, so only a press that arrives proves that it works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Nothing in this run listens for keys.
    Deaf,
    /// It has none.
    Without,
    Waiting,
    Proven,
    Refused,
}

/// A key that is ours until this is dropped.
type Taken = Box<dyn Any>;
/// Takes a key from the system, if it can be had.
type Take = Box<dyn Fn(HotKey) -> Option<Taken>>;

#[derive(Default)]
struct Held {
    current: Option<(HotKey, Taken)>,
    refused: Option<String>,
    proven: bool,
}

struct Keys {
    take: Take,
    held: HashMap<&'static str, Held>,
}
impl Global for Keys {}

/// One that lies with the manager, and is given back there.
struct Registered(HotKey, Rc<GlobalHotKeyManager>);
impl Drop for Registered {
    fn drop(&mut self) {
        let _ = self.1.unregister(self.0);
    }
}

/// How the system gives them away. It isn't asked before the first one.
fn of_the_system() -> Take {
    let manager = std::cell::OnceCell::new();
    Box::new(move |key| {
        // It also hears the presses of those it didn't take itself.
        let manager: &Option<Rc<GlobalHotKeyManager>> =
            manager.get_or_init(|| GlobalHotKeyManager::new().ok().map(Rc::new));
        let manager = manager.clone()?;
        // Space with another key is taken in a way of its own.
        #[cfg(target_os = "macos")]
        if key.key == Code::Space {
            let mods = key.mods;
            let held = [
                mods.intersects(Modifiers::SUPER | Modifiers::META),
                mods.contains(Modifiers::SHIFT),
                mods.contains(Modifiers::ALT),
                mods.contains(Modifiers::CONTROL),
            ];
            let taken = zephium_system::SpaceKey::take(held, key.id())?;
            return Some(Box::new(taken));
        }
        manager.register(key).ok()?;
        Some(Box::new(Registered(key, manager)))
    })
}

/// `open` hears which of the commands was pressed.
pub fn install(cx: &mut App, open: impl Fn(&'static str, &mut App) + 'static) {
    let pressed = listen(of_the_system(), cx, open);
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = pressed.try_send(event.id);
        }
    }));
}

/// The same with keys that `take` gives. What is pressed is sent to it.
fn listen(
    take: Take,
    cx: &mut App,
    open: impl Fn(&'static str, &mut App) + 'static,
) -> async_channel::Sender<u32> {
    cx.set_global(Keys {
        take,
        held: HashMap::new(),
    });
    let (send, events) = async_channel::bounded(1);
    cx.spawn(async move |cx| {
        while let Ok(id) = events.recv().await {
            cx.update(|cx| {
                let mut held = cx.global_mut::<Keys>().held.iter_mut();
                let is = |held: &Held| held.current.as_ref().is_some_and(|(k, _)| k.id() == id);
                let Some((command, held)) = held.find(|(_, held)| is(held)) else {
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
    send
}

pub(crate) fn stands(command: &str, cx: &App) -> Stands {
    let Some(keys) = cx.try_global::<Keys>() else {
        return Stands::Deaf;
    };
    match keys.held.get(command) {
        Some(held) if held.refused.is_some() => Stands::Refused,
        Some(held) if held.current.is_none() => Stands::Without,
        Some(held) if held.proven => Stands::Proven,
        Some(_) => Stands::Waiting,
        None => Stands::Without,
    }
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

/// Takes these keys, or gives back the ones it had, and says whether they are
/// heard now. Only ever what the person chose: nothing is taken by itself.
pub(crate) fn bind(command: &'static str, keys: Option<&str>, cx: &mut App) -> bool {
    if cx.try_global::<Keys>().is_none() {
        return keys.is_none();
    }
    let Keys { take, held } = cx.global_mut::<Keys>();
    let held = held.entry(command).or_default();
    let want = keys.and_then(|k| k.parse::<HotKey>().ok());
    if keys.is_some() && held.refused.as_deref() == keys {
        return false;
    }
    let current = held.current.as_ref().map(|(key, _)| *key);
    if want == current && keys.is_some() == want.is_some() {
        held.refused = None;
        return true;
    }
    // The old one is given back before another is asked for.
    *held = Held::default();
    let Some(keys) = keys else { return true };
    held.current = want.and_then(|want| Some((want, take(want)?)));
    if held.current.is_none() {
        held.refused = Some(keys.to_owned());
    }
    held.current.is_some()
}

/// Lets a test press keys. Nothing is asked of the system for it.
#[cfg(test)]
pub(crate) fn pretend<Open: Fn(&'static str, &mut App) + 'static>(
    cx: &mut App,
    open: Open,
) -> impl Fn(&str) + use<Open> {
    let pressed = listen(Box::new(|_| Some(Box::new(()))), cx, open);
    move |keys| {
        let key: HotKey = keys.parse().unwrap();
        pressed.try_send(key.id()).unwrap();
    }
}

/// Lets a picture show a key as it would stand.
#[cfg(test)]
pub(crate) fn show(command: &'static str, stands: Stands, cx: &mut App) {
    let key: HotKey = zephium_core::commands::LAUNCHER_KEYS.parse().unwrap();
    let held = Held {
        current: (stands != Stands::Without).then(|| (key, Box::new(()) as Taken)),
        refused: (stands == Stands::Refused).then(|| "Alt+Space".to_owned()),
        proven: stands == Stands::Proven,
    };
    cx.global_mut::<Keys>().held.insert(command, held);
}
