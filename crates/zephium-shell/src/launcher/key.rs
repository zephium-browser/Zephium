//! One registration for the desktop, owned by the UI thread.
#[cfg(target_os = "macos")]
use global_hotkey::hotkey::{Code, Modifiers};
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, Global};

#[derive(Default)]
struct Launcher {
    manager: Option<GlobalHotKeyManager>,
    current: Option<HotKey>,
    /// Space with another key, which no other program hears meanwhile.
    #[cfg(target_os = "macos")]
    alone: Option<zephium_system::SpaceKey>,
    refused: Option<String>,
}
impl Global for Launcher {}

impl Launcher {
    fn take(&mut self, key: HotKey) -> bool {
        let Some(manager) = &self.manager else {
            return false;
        };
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

pub fn install(cx: &mut App, open: impl Fn(&mut App) + 'static) {
    cx.set_global(Launcher::default());
    let (send, events) = async_channel::bounded(1);
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = send.try_send(event.id);
        }
    }));
    cx.spawn(async move |cx| {
        while let Ok(id) = events.recv().await {
            cx.update(|cx| {
                if cx
                    .global::<Launcher>()
                    .current
                    .is_some_and(|k| k.id() == id)
                {
                    open(cx);
                }
            });
        }
    })
    .detach();
}

pub(crate) fn refused(cx: &App) -> bool {
    cx.try_global::<Launcher>()
        .is_some_and(|state| state.refused.is_some())
}

/// Tries keys again that couldn't be had before.
pub(crate) fn again(keys: &str, cx: &mut App) -> bool {
    if cx.try_global::<Launcher>().is_some() {
        cx.global_mut::<Launcher>().refused = None;
    }
    bind(Some(keys), cx)
}

/// Takes these keys, or gives back the ones it had. Only ever what the person
/// chose: nothing is taken by itself.
pub(crate) fn bind(keys: Option<&str>, cx: &mut App) -> bool {
    if cx.try_global::<Launcher>().is_none() {
        return true;
    }
    let state = cx.global_mut::<Launcher>();
    let want = keys.and_then(|k| k.parse::<HotKey>().ok());
    if keys.is_some() && state.refused.as_deref() == keys {
        return true;
    }
    if want == state.current && keys.is_some() == want.is_some() {
        state.refused = None;
        return true;
    }
    let old = state.current.take();
    #[cfg(target_os = "macos")]
    let old = old.filter(|_| state.alone.take().is_none());
    if let (Some(old), Some(manager)) = (old, &state.manager) {
        let _ = manager.unregister(old);
    }
    state.refused = None;
    let Some(keys) = keys else { return true };
    if state.manager.is_none() {
        state.manager = GlobalHotKeyManager::new().ok();
    }
    if let Some(k) = want
        && state.take(k)
    {
        state.current = Some(k);
        true
    } else {
        state.refused = Some(keys.to_owned());
        false
    }
}
