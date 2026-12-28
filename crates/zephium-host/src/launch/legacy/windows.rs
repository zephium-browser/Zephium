use super::*;
use std::cell::OnceCell;
use windows::{
    core::w,
    Win32::{
        Foundation::{
            CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_CLASS_ALREADY_EXISTS, HWND,
            LPARAM, LRESULT, WPARAM,
        },
        System::{
            DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW,
        },
        UI::WindowsAndMessaging::*,
    },
};

thread_local! { static SEND: OnceCell<Sender<Request>> = const { OnceCell::new() }; }

unsafe extern "system" fn receive(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // The title is part of 1.0's lookup. Keep it fixed once published.
    if msg == WM_CLOSE || (msg == WM_SETTEXT && SEND.with(|slot| slot.get().is_some())) {
        return LRESULT(0);
    }
    if msg != WM_COPYDATA {
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    }
    // SAFETY: WM_COPYDATA is marshalled by the OS for this call only.
    let Some(frame) = (unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() }) else {
        return LRESULT(0);
    };
    if frame.dwData != 1542 || frame.cbData as usize > LIMIT || frame.lpData.is_null() {
        return LRESULT(0);
    }
    let bytes =
        unsafe { std::slice::from_raw_parts(frame.lpData.cast::<u8>(), frame.cbData as usize) };
    if let Some(request) = decode(bytes, true) {
        SEND.with(|slot| {
            if let Some(send) = slot.get() {
                let _ = send.try_send(request);
            }
        });
    }
    LRESULT(1)
}

pub(super) fn claim(send: Sender<Request>) -> Result<(), Failure> {
    let (ready, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("legacy-launch".into())
        .spawn(move || {
            let owned = match create() {
                Ok(pair) => pair,
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            SEND.with(|slot| {
                let _ = slot.set(send);
            });
            // SAFETY: the hidden window and the pump belong to this thread.
            unsafe {
                if ready.send(Ok(())).is_ok() {
                    let mut msg = MSG::default();
                    loop {
                        match GetMessageW(&mut msg, None, 0, 0).0 {
                            0 => continue, // WM_QUIT is not a launch command.
                            -1 => std::thread::sleep(std::time::Duration::from_millis(250)),
                            _ => {
                                DispatchMessageW(&msg);
                            }
                        }
                    }
                }
                let _ = CloseHandle(owned.1);
                let _ = DestroyWindow(owned.0);
            }
        })?;
    rx.recv_timeout(std::time::Duration::from_secs(3))
        .unwrap_or(Err(Failure::Unavailable))
}

fn create() -> Result<(HWND, windows::Win32::Foundation::HANDLE), Failure> {
    let class = w!("app.zephium-sic");
    let title = w!("app.zephium-siw");
    // SAFETY: static class names and procedure. Publish the discoverable
    // top-level window *before* the mutex, so later launches find both.
    unsafe {
        let occupied = FindWindowW(class, title).is_ok();
        let module = GetModuleHandleW(None)
            .map_err(|_| Failure::Unavailable)?
            .into();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(receive),
            hInstance: module,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Failure::Unavailable);
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            title,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module),
            None,
        )
        .map_err(|_| Failure::Unavailable)?;
        let mutex = CreateMutexW(None, false, w!("app.zephium-sim"));
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        if let Ok(handle) = mutex {
            if !exists && !occupied && FindWindowW(class, title) == Ok(hwnd) {
                return Ok((hwnd, handle));
            }
            let _ = CloseHandle(handle);
        }
        let _ = DestroyWindow(hwnd);
        Err(if exists {
            Failure::Running
        } else {
            Failure::Unavailable
        })
    }
}
