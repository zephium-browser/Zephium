//! One registration for the desktop, owned by the UI thread.
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, Global};

#[derive(Default)]
struct Launcher {
    manager: Option<GlobalHotKeyManager>,
    current: Option<HotKey>,
    refused: Option<String>,
}
impl Global for Launcher {}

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
    if let Some(old) = state.current.take()
        && let Some(manager) = &state.manager
    {
        let _ = manager.unregister(old);
    }
    state.refused = None;
    let Some(keys) = keys else { return true };
    if state.manager.is_none() {
        state.manager = GlobalHotKeyManager::new().ok();
    }
    if let (Some(k), Some(manager)) = (want, &state.manager)
        && manager.register(k).is_ok()
    {
        state.current = Some(k);
        true
    } else {
        state.refused = Some(keys.to_owned());
        false
    }
}
