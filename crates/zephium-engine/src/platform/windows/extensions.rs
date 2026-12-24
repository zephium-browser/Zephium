//! Small, apartment-bound WebView2 extension operations. No extension API emulation.
use std::cell::Cell;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    take_pwstr, BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    CallDevToolsProtocolMethodCompletedHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler,
};
use windows::core::{Interface, HSTRING, PWSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, PostQuitMessage, TranslateMessage,
    MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, WM_QUIT,
};

pub(crate) type Result<T> = std::result::Result<T, String>;

const TIMED_OUT: &str = "Native extension operation timed out.";

// A DevTools call that repeatedly timed out means the browser process is not
// answering (an extension's prompt, for one). Every further call would hold
// this UI thread for the whole deadline again, so they are refused for a while.
// One timeout during startup can be a transient busy renderer; only a
// consecutive timeout proves the process is hung.
const CDP_PAUSE: Duration = Duration::from_secs(30);
const CDP_TIMEOUTS_BEFORE_PAUSE: u32 = 2;

thread_local! {
    static CDP_PAUSED_UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
    static CDP_TIMEOUT_STREAK: Cell<u32> = const { Cell::new(0) };
}

// WebView2 completion callbacks run on this STA. The engine's dispatch owner
// defers reentrant host work; the deadline never authorizes a late operation.
fn wait<T>(rx: mpsc::Receiver<windows::core::Result<T>>) -> Result<T> {
    wait_within(rx, Duration::from_secs(5))
}

fn wait_within<T>(rx: mpsc::Receiver<windows::core::Result<T>>, budget: Duration) -> Result<T> {
    wait_using(rx, budget, |remaining| {
        // SAFETY: waits on this thread's own queue with no handles.
        unsafe {
            MsgWaitForMultipleObjectsEx(
                None,
                remaining.as_millis().min(u128::from(u32::MAX)) as u32,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    })
}

/// Pumps this thread's messages until `rx` answers, sleeping in `wait`
/// between batches; the pump itself may deliver the answer.
fn wait_using<T>(
    rx: mpsc::Receiver<windows::core::Result<T>>,
    budget: Duration,
    mut wait: impl FnMut(Duration),
) -> Result<T> {
    let deadline = Instant::now() + budget;
    let settled = |rx: &mpsc::Receiver<windows::core::Result<T>>| match rx.try_recv() {
        Ok(result) => Some(result.map_err(|e| e.to_string())),
        Err(mpsc::TryRecvError::Disconnected) => {
            Some(Err("Native extension callback was lost.".into()))
        }
        Err(mpsc::TryRecvError::Empty) => None,
    };
    loop {
        if let Some(result) = settled(&rx) {
            return result;
        }
        if Instant::now() >= deadline {
            return Err(TIMED_OUT.into());
        }
        // SAFETY: local message storage and the controller's owning UI thread.
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    PostQuitMessage(message.wParam.0 as i32);
                    // A completion the pump already ran stands; shutdown
                    // does not undo an operation that finished.
                    return settled(&rx)
                        .unwrap_or_else(|| Err("The browser is shutting down.".into()));
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
                if Instant::now() >= deadline {
                    break;
                }
            }
        }
        // The pump may just have run the completion, and an empty queue would
        // not wake the wait below until the deadline.
        if let Some(result) = settled(&rx) {
            return result;
        }
        // The completion arrives as a message to this thread: sleep until
        // one does instead of checking a thousand times a second.
        wait(deadline.saturating_duration_since(Instant::now()));
    }
}

pub(crate) fn profile(core: &ICoreWebView2) -> windows::core::Result<ICoreWebView2Profile7> {
    // SAFETY: all COM objects are confined to their owning apartment.
    unsafe { core.cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}

pub(crate) fn extension_id(item: &ICoreWebView2BrowserExtension) -> windows::core::Result<String> {
    let mut id = PWSTR::null();
    // SAFETY: valid output storage; take_pwstr releases COM's allocation.
    unsafe {
        item.Id(&mut id)?;
    }
    Ok(take_pwstr(id))
}

pub(crate) fn list(profile: &ICoreWebView2Profile7) -> Result<Vec<ICoreWebView2BrowserExtension>> {
    let (tx, rx) = mpsc::channel();
    let handler =
        ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |status, list| {
            let result = (|| {
                status?;
                let list = list.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
                let mut count = 0;
                // SAFETY: list owns its entries; bound the native inventory before allocation.
                unsafe {
                    list.Count(&mut count)?;
                    if count > 64 {
                        return Err(E_FAIL.into());
                    }
                    (0..count)
                        .map(|index| list.GetValueAtIndex(index))
                        .collect()
                }
            })();
            let _ = tx.send(result);
            Ok(())
        }));
    // SAFETY: WebView2 retains the completion handler.
    unsafe { profile.GetBrowserExtensions(&handler) }.map_err(|e| e.to_string())?;
    wait(rx)
}

pub(crate) fn enable(item: &ICoreWebView2BrowserExtension, enabled: bool) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let late_item = item.clone();
    let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(move |status| {
        if tx.send(status).is_err() && enabled {
            let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(|_| Ok(())));
            // SAFETY: a timed-out enable has no live owner; revoke it on this STA.
            let _ = unsafe { late_item.Enable(false, &handler) };
        }
        Ok(())
    }));
    // SAFETY: retained native extension on its apartment.
    unsafe { item.Enable(enabled, &handler) }.map_err(|e| e.to_string())?;
    wait(rx)
}

pub(crate) fn remove(item: &ICoreWebView2BrowserExtension) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |status| {
        let _ = tx.send(status);
        Ok(())
    }));
    // SAFETY: retained native extension on its apartment.
    unsafe { item.Remove(&handler) }.map_err(|e| e.to_string())?;
    wait(rx)
}

pub(crate) fn add(
    profile: &ICoreWebView2Profile7,
    root: &std::path::Path,
) -> Result<ICoreWebView2BrowserExtension> {
    let (tx, rx) = mpsc::channel();
    let handler =
        ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |status, item| {
            let result =
                status.and_then(|()| item.ok_or_else(|| windows::core::Error::from(E_FAIL)));
            if let Err(mpsc::SendError(Ok(item))) = tx.send(result) {
                // A late successful install must not execute after the owner gave up.
                let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(|_| Ok(())));
                // SAFETY: late callback still runs on the owning apartment.
                let _ = unsafe { item.Enable(false, &handler) };
            }
            Ok(())
        }));
    // SAFETY: the immutable package remains on disk while installed.
    unsafe {
        profile.AddBrowserExtension(&HSTRING::from(root.to_string_lossy().as_ref()), &handler)
    }
    .map_err(|e| e.to_string())?;
    wait(rx)
}

pub(crate) fn cdp(core: &ICoreWebView2, method: &str, parameters: Value) -> Result<Value> {
    if CDP_PAUSED_UNTIL
        .get()
        .is_some_and(|until| Instant::now() < until)
    {
        return Err("The browser process is not answering.".into());
    }
    let (tx, rx) = mpsc::channel();
    let handler =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, result| {
            let _ = tx.send(status.map(|()| result));
            Ok(())
        }));
    // SAFETY: host-selected fixed methods only; no page-provided CDP dispatcher.
    unsafe {
        core.CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(parameters.to_string()),
            &handler,
        )
    }
    .map_err(|e| e.to_string())?;
    let reply = match wait_within(rx, Duration::from_secs(2)) {
        Ok(reply) => {
            CDP_PAUSED_UNTIL.set(None);
            CDP_TIMEOUT_STREAK.set(0);
            reply
        }
        Err(error) => {
            if error == TIMED_OUT {
                let streak = CDP_TIMEOUT_STREAK.get().saturating_add(1);
                CDP_TIMEOUT_STREAK.set(streak);
                if streak >= CDP_TIMEOUTS_BEFORE_PAUSE {
                    CDP_PAUSED_UNTIL.set(Some(Instant::now() + CDP_PAUSE));
                }
            }
            return Err(error);
        }
    };
    serde_json::from_str(&reply).map_err(|e| e.to_string())
}

pub(crate) fn window_id(core: &ICoreWebView2) -> Result<i64> {
    cdp(core, "Browser.getWindowForTarget", json!({}))?["windowId"]
        .as_i64()
        .ok_or_else(|| "Native tab identity is unavailable.".into())
}

pub(crate) fn is_runtime_component(id: &str) -> bool {
    matches!(
        id,
        "dgiklkfkllikcanfonkcabmbdfmgleag" | "mhjfbmdgcfjbbpaeojofohoefgiehjai"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, PostMessageW, RegisterClassW, HWND_MESSAGE,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WNDCLASSW,
    };

    thread_local! {
        static COMPLETION: Cell<Option<mpsc::Sender<windows::core::Result<u32>>>> =
            const { Cell::new(None) };
    }

    unsafe extern "system" fn deliver(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_APP {
            if let Some(sender) = COMPLETION.take() {
                let _ = sender.send(Ok(7));
            }
            return LRESULT(0);
        }
        // SAFETY: forwards this window's own message unchanged.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    /// A message-only window whose `WM_APP` sends the completion, as
    /// WebView2 delivers one through this thread's queue.
    fn deliver_window() -> HWND {
        // SAFETY: a message-only window owned and destroyed by this thread.
        unsafe {
            let instance = GetModuleHandleW(None).unwrap();
            let class = WNDCLASSW {
                lpfnWndProc: Some(deliver),
                hInstance: instance.into(),
                lpszClassName: w!("ZephiumExtensionWaitTest"),
                ..Default::default()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("ZephiumExtensionWaitTest"),
                None,
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance.into()),
                None,
            )
            .unwrap()
        }
    }

    #[test]
    fn a_completion_the_pump_delivers_answers_without_waiting() {
        let (sender, receiver) = mpsc::channel();
        COMPLETION.set(Some(sender));
        let window = deliver_window();
        // SAFETY: the window is live on this thread.
        unsafe { PostMessageW(Some(window), WM_APP, WPARAM(0), LPARAM(0)).unwrap() };

        let mut waits = 0;
        let answer = wait_using(receiver, Duration::from_secs(5), |_| waits += 1);
        // SAFETY: destroys the window this test created.
        unsafe { DestroyWindow(window).unwrap() };

        assert_eq!(answer, Ok(7));
        assert_eq!(waits, 0, "the loop slept after the answer had arrived");
    }

    #[test]
    fn a_completion_delivered_before_shutdown_still_answers() {
        let (sender, receiver) = mpsc::channel();
        COMPLETION.set(Some(sender));
        let window = deliver_window();
        // SAFETY: the window is live on this thread; the quit message is
        // taken back off the queue below.
        unsafe {
            PostMessageW(Some(window), WM_APP, WPARAM(0), LPARAM(0)).unwrap();
            PostQuitMessage(0);
        }

        let answer = wait_using(receiver, Duration::from_secs(5), |_| {});
        // SAFETY: drains the quit the loop posted again, then destroys the
        // window this test created.
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {}
            DestroyWindow(window).unwrap();
        }

        assert_eq!(answer, Ok(7));
    }
}
