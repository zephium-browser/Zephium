//! The launch pipe is waiting, before the application has a message loop.
use ::windows::{
    core::{w, HSTRING},
    Win32::{
        Foundation::{
            COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WAIT_OBJECT_0, WPARAM,
        },
        Graphics::Gdi::*,
        System::{Registry::*, Threading::*},
        UI::{
            Accessibility::NotifyWinEvent,
            HiDpi::*,
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use zephium_ui::tokens::{space, Look, Mode};

const MESSAGE: &str = "Zephium is still closing";

struct Stop(Arc<OwnedHandle>);

impl Drop for Stop {
    fn drop(&mut self) {
        // SAFETY: the thread and this guard share the event until both finish.
        unsafe {
            let _ = SetEvent(HANDLE(self.0.as_raw_handle()));
        }
    }
}

/// Completes only on a user close. Failure to display must never lose a link.
pub(super) async fn show() {
    // SAFETY: a new unnamed event transfers one owned handle.
    let Ok(event) = (unsafe { CreateEventW(None, true, false, None) }) else {
        return std::future::pending().await;
    };
    let event = Arc::new(unsafe { OwnedHandle::from_raw_handle(event.0) });
    let _stop = Stop(event.clone());
    let (closed, receive) = tokio::sync::oneshot::channel();
    let thread = std::thread::Builder::new().spawn(move || {
        if run(HANDLE(event.as_raw_handle())) {
            let _ = closed.send(());
        }
    });
    if thread.is_err() || receive.await.is_err() {
        std::future::pending().await
    }
}

fn run(stop: HANDLE) -> bool {
    // SAFETY: this thread alone creates, pumps and destroys the popup and font.
    // STATIC exposes its real window text to accessibility clients.
    unsafe {
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mut monitor).as_bool()
        {
            return false;
        }
        let text = HSTRING::from(MESSAGE);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            &text,
            WS_POPUP,
            at.x,
            at.y,
            1,
            1,
            None,
            None,
            None,
            None,
        ) else {
            return false;
        };
        let dpi = GetDpiForWindow(hwnd);
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        let font = if SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            metrics.cbSize,
            Some((&raw mut metrics).cast()),
            0,
            dpi,
        )
        .is_ok()
        {
            CreateFontIndirectW(&metrics.lfMessageFont)
        } else {
            HFONT::default()
        };
        let dc = GetDC(Some(hwnd));
        let old = SelectObject(dc, font.into());
        let mut extent = SIZE::default();
        let measured = GetTextExtentPoint32W(dc, &text, &mut extent);
        let _ = SelectObject(dc, old);
        ReleaseDC(Some(hwnd), dc);
        let scale = |p: gpui::Pixels| {
            (f32::from(p) * dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32).round() as i32
        };
        let width = extent.cx + 2 * scale(space::s32());
        let height = extent.cy + 2 * scale(space::s24());
        let area = monitor.rcWork;
        let mut closed = false;
        if measured.as_bool()
            && SetWindowSubclass(hwnd, Some(paint), 1, font.0 as usize).as_bool()
            && WaitForSingleObject(stop, 0) != WAIT_OBJECT_0
            && SetWindowPos(
                hwnd,
                // It never takes the keyboard, so nothing else would bring it out
                // from behind the program that asked for Zephium.
                Some(HWND_TOPMOST),
                (area.left + area.right - width) / 2,
                (area.top + area.bottom - height) / 2,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_ok()
        {
            NotifyWinEvent(EVENT_SYSTEM_ALERT, hwnd, OBJID_CLIENT.0, 0);
            let mut msg = MSG::default();
            while MsgWaitForMultipleObjectsEx(
                Some(&[stop]),
                INFINITE,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
            .0 == WAIT_OBJECT_0.0 + 1
            {
                if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = DispatchMessageW(&msg);
                }
                if !IsWindow(Some(hwnd)).as_bool() {
                    closed = true;
                    break;
                }
            }
        }
        if !closed {
            let _ = DestroyWindow(hwnd);
        }
        let _ = DeleteObject(font.into());
        closed
    }
}

fn colour(value: gpui::Hsla) -> COLORREF {
    let c = value.to_rgb();
    let byte = |v: f32| (v * 255.).round() as u32;
    COLORREF(byte(c.r) | byte(c.g) << 8 | byte(c.b) << 16)
}

unsafe extern "system" fn paint(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    font: usize,
) -> LRESULT {
    // SAFETY: the subclass only lives on this thread while the font is owned.
    unsafe {
        match msg {
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SETTINGCHANGE | WM_THEMECHANGED => {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_PAINT => {
                let mut light = 1u32;
                let mut bytes = size_of::<u32>() as u32;
                let _ = RegGetValueW(
                    HKEY_CURRENT_USER,
                    w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                    w!("AppsUseLightTheme"),
                    RRF_RT_REG_DWORD,
                    None,
                    Some((&raw mut light).cast()),
                    Some(&mut bytes),
                );
                let look = Look::new(if light == 0 { Mode::Dark } else { Mode::Light });
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut bounds = RECT::default();
                let _ = GetClientRect(hwnd, &mut bounds);
                let brush = HBRUSH(GetStockObject(DC_BRUSH).0);
                let _ = SetDCBrushColor(dc, colour(look.tone.overlay));
                FillRect(dc, &bounds, brush);
                let _ = SetDCBrushColor(dc, colour(look.tone.overlay.blend(look.ink.faint)));
                FrameRect(dc, &bounds, brush);
                let old = SelectObject(dc, HGDIOBJ(font as _));
                SetBkMode(dc, TRANSPARENT);
                let _ = SetTextColor(dc, colour(look.tone.overlay.blend(look.ink.primary)));
                let mut text = [0; MESSAGE.len() + 1];
                let len = GetWindowTextW(hwnd, &mut text) as usize;
                DrawTextW(
                    dc,
                    &mut text[..len],
                    &mut bounds,
                    DT_SINGLELINE | DT_CENTER | DT_VCENTER,
                );
                let _ = SelectObject(dc, old);
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}
