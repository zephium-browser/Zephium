use super::{say, CLOCK, MEMORY, SUPPLY, ZONE_KEPT};
use std::time::{Duration, Instant};
use windows::{
    core::w,
    Win32::{
        Foundation::*,
        NetworkManagement::IpHelper::NotifyNetworkConnectivityHintChange,
        Networking::WinSock::NL_NETWORK_CONNECTIVITY_HINT,
        System::{LibraryLoader::GetModuleHandleW, Memory::*, Power::*},
        UI::WindowsAndMessaging::*,
    },
};

thread_local! {
    static ZONE: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// Broadcasts reach only top-level windows, so one that is never shown waits
/// for them on its own thread, together with the low-memory object.
pub(super) fn listen() {
    let started = std::thread::Builder::new()
        .name("zephium-moments".into())
        .stack_size(128 * 1024)
        .spawn(|| {
            if let Err(error) = wait() {
                eprintln!("moments: the system is not heard: {error}");
            }
        });
    if let Err(error) = started {
        eprintln!("moments: the system is not heard: {error}");
    }
}

fn wait() -> windows::core::Result<()> {
    // SAFETY: the window, its class and the handles belong to this thread and
    // last as long as it. The callbacks only touch process-wide signals.
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("ZephiumMoments");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(heard),
            hInstance: module,
            lpszClassName: class,
            ..Default::default()
        });
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module),
            None,
        )?;
        // A computer that rests with its screen off reports this way only.
        let _ = RegisterSuspendResumeNotification(HANDLE(window.0), DEVICE_NOTIFY_WINDOW_HANDLE);
        let mut network = HANDLE::default();
        let _ = NotifyNetworkConnectivityHintChange(Some(online), None, false, &mut network);
        let low = windows::core::Owned::new(CreateMemoryResourceNotification(
            LowMemoryResourceNotification,
        )?);
        let mut short = false;
        loop {
            // The object stays set while memory is short, so its end is looked for.
            let timeout = [
                short.then_some(Duration::from_secs(5)),
                ZONE.get()
                    .map(|at| at.saturating_duration_since(Instant::now())),
            ]
            .into_iter()
            .flatten()
            .min()
            .map_or(u32::MAX, |d| d.as_millis() as u32 + 1);
            let handles = [*low];
            let waited = MsgWaitForMultipleObjectsEx(
                (!short).then_some(&handles[..]),
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if waited == WAIT_FAILED {
                return Err(windows::core::Error::from_win32());
            }
            // A successful wait is itself the observation. A fresh query can
            // already say normal. Only query for recovery, on the same handle.
            let now_short = if short {
                let mut still_low = Default::default();
                QueryMemoryResourceNotification(*low, &mut still_low).is_err()
                    || still_low.as_bool()
            } else {
                waited == WAIT_OBJECT_0
            };
            if now_short != short {
                short = now_short;
                MEMORY.send_modify(|(warnings, active)| {
                    if short {
                        *warnings = warnings.wrapping_add(1);
                    }
                    *active = short;
                });
            }
            if ZONE.get().is_some_and(|at| at <= Instant::now()) {
                ZONE.set(None);
                say(&CLOCK);
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return Ok(());
                }
                DispatchMessageW(&message);
            }
        }
    }
}

unsafe extern "system" fn heard(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMECHANGE => {
            ZONE.set(Some(Instant::now() + ZONE_KEPT));
            say(&CLOCK);
        }
        WM_POWERBROADCAST => {
            if matches!(w.0 as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) {
                say(&CLOCK);
            }
            say(&SUPPLY);
        }
        _ => {}
    }
    // SAFETY: the values come straight from the system for this window.
    unsafe { DefWindowProcW(window, message, w, l) }
}

unsafe extern "system" fn online(_: *const core::ffi::c_void, _: NL_NETWORK_CONNECTIVITY_HINT) {
    say(&SUPPLY)
}
