//! The notification area needs a top-level window for Explorer broadcasts.
//! Never enter GPUI from a native callback (including the menu's modal loop).
use ::windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{DataExchange::*, Registry::*},
        UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
    },
};
use std::cell::Cell;
use std::rc::Rc;

const MESSAGE: u32 = WM_APP + 1;
const KEY_SELECT: u32 = NIN_SELECT | NINF_KEY;
const ID: u32 = 1;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Open,
    Launcher,
    Quit,
    NoticeShown,
    Refresh,
    Restart,
}

struct Events {
    created: u32,
    send: async_channel::Sender<(u64, Action)>,
    changes: async_channel::Sender<()>,
    generation: Cell<u64>,
    visible: Cell<bool>,
    menu: Cell<bool>,
}

pub(super) struct Tray {
    pub(super) hwnd: HWND,
    events: Rc<Events>,
    listening: bool,
    downloads: Cell<usize>,
}

impl Tray {
    pub(super) fn new(
        send: async_channel::Sender<(u64, Action)>,
        changes: async_channel::Sender<()>,
    ) -> Option<Self> {
        // SAFETY: a hidden, unowned tool window on the UI thread. The subclass
        // owns one strong reference until WM_NCDESTROY.
        unsafe {
            let created = RegisterWindowMessageW(w!("TaskbarCreated"));
            if created == 0 {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Zephium"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .ok()?;
            let events = Rc::new(Events {
                created,
                send,
                changes,
                generation: Cell::new(0),
                visible: Cell::new(false),
                menu: Cell::new(false),
            });
            let data = Rc::into_raw(events.clone());
            if !SetWindowSubclass(hwnd, Some(callback), 1, data as usize).as_bool() {
                drop(Rc::from_raw(data));
                let _ = DestroyWindow(hwnd);
                return None;
            }
            #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
            let listening = !super::day::asked() && AddClipboardFormatListener(hwnd).is_ok();
            #[cfg(not(all(debug_assertions, feature = "check-app", feature = "measure")))]
            let listening = AddClipboardFormatListener(hwnd).is_ok();
            Some(Self {
                hwnd,
                events,
                listening,
                downloads: Cell::new(0),
            })
        }
    }

    pub(super) fn listening(&self) -> bool {
        self.listening
    }

    pub(super) fn visible(&self) -> bool {
        self.events.visible.get()
    }

    pub(super) fn current(&self, generation: u64) -> bool {
        self.events.visible.get() && self.events.generation.get() == generation
    }

    pub(super) fn hide(&self) {
        if self.events.visible.replace(false) {
            // Wake the clipboard observer so it can return to page sampling.
            let _ = self.events.changes.try_send(());
            self.events
                .generation
                .set(self.events.generation.get().wrapping_add(1));
            // SAFETY: both this window and its menu belong to this thread.
            unsafe {
                if self.events.menu.get() {
                    let _ = EndMenu();
                }
                let _ = Shell_NotifyIconW(NIM_DELETE, &data(self.hwnd));
            }
        }
    }

    pub(super) fn update_downloads(&self, count: usize) -> bool {
        if self.downloads.get() == count {
            return true;
        }
        let mut icon = data(self.hwnd);
        icon.uFlags = NIF_TIP | NIF_SHOWTIP;
        icon.szTip = wide(&tip(count));
        // SAFETY: Explorer copies the text before returning.
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &icon) }.as_bool() {
            self.downloads.set(count);
            return true;
        }
        self.show(true, count)
    }

    pub(super) fn show(&self, restart: bool, downloads: usize) -> bool {
        let mut icon = data(self.hwnd);
        icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        icon.uCallbackMessage = MESSAGE;
        icon.szTip = wide(&tip(downloads));
        let Some(mark) = mark() else { return false };
        icon.hIcon = mark;
        // SAFETY: Explorer copies the icon. Version 4 routes both keyboard
        // and pointer activation and supplies the menu anchor in screen pixels.
        unsafe {
            let mut ok = !restart
                && self.events.visible.get()
                && Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool();
            if !ok {
                ok = Shell_NotifyIconW(NIM_ADD, &icon).as_bool()
                    || Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool();
                if ok {
                    icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    ok = Shell_NotifyIconW(NIM_SETVERSION, &icon).as_bool();
                    if !ok {
                        let _ = Shell_NotifyIconW(NIM_DELETE, &icon);
                    }
                }
            }
            let _ = DestroyIcon(mark);
            self.events.visible.set(ok);
            self.downloads.set(downloads);
            ok
        }
    }

    pub(super) fn explain(&self) -> bool {
        let mut icon = data(self.hwnd);
        icon.uFlags = NIF_INFO;
        icon.dwInfoFlags = NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        icon.szInfo = wide("Zephium is still running. Press its icon here to open or quit it.");
        // SAFETY: a synchronous copy of the bounded, terminated text.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool() }
    }

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) fn check_quit(&self) {
        self.events.command(3, self.events.generation.get());
    }
}

fn tip(count: usize) -> String {
    match count {
        0 => "Zephium".into(),
        1 => "Zephium, 1 download running".into(),
        n => format!("Zephium, {n} downloads running"),
    }
}

#[test]
fn tip_returns_to_the_plain_name_after_the_last_transfer() {
    assert_eq!(tip(2), "Zephium, 2 downloads running");
    assert_eq!(tip(1), "Zephium, 1 download running");
    assert_eq!(tip(0), "Zephium");
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.hide();
        // SAFETY: the owner is !Send and the window cannot close itself.
        unsafe {
            if self.listening {
                let _ = RemoveClipboardFormatListener(self.hwnd);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ID,
        ..Default::default()
    }
}

fn wide<const N: usize>(text: &str) -> [u16; N] {
    let mut buffer = [0; N];
    for (out, unit) in buffer.iter_mut().take(N - 1).zip(text.encode_utf16()) {
        *out = unit;
    }
    buffer
}

impl Events {
    fn command(&self, id: i32, generation: u64) {
        let action = match id {
            1 => Action::Open,
            2 => Action::Launcher,
            3 => Action::Quit,
            _ => return,
        };
        let _ = self.send.try_send((generation, action));
    }
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: retain across nested calls, including a possible WM_NCDESTROY.
    let ptr = data as *const Events;
    let events = unsafe {
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    let generation = events.generation.get();
    if msg == WM_SETTINGCHANGE {
        super::region::changed(l);
    }
    match msg {
        WM_NCDESTROY => unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(callback), 1);
            drop(Rc::from_raw(ptr));
        },
        WM_CLOSE | WM_ENDSESSION => return LRESULT(0),
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_CLIPBOARDUPDATE => {
            let _ = events.changes.try_send(());
        }
        _ if !events.visible.get() => {}
        MESSAGE if (l.0 as u32 >> 16) == ID => {
            match l.0 as u16 as u32 {
                NIN_BALLOONSHOW => {
                    let _ = events.send.try_send((generation, Action::NoticeShown));
                }
                NIN_SELECT | KEY_SELECT | NIN_BALLOONUSERCLICK => events.command(1, generation),
                WM_CONTEXTMENU if !events.menu.replace(true) => {
                    let chosen = menu(hwnd, w);
                    events.menu.set(false);
                    events.command(chosen, generation);
                }
                _ => {}
            }
            return LRESULT(0);
        }
        m if m == events.created => {
            let _ = events.send.try_send((generation, Action::Restart));
        }
        WM_DPICHANGED | WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DISPLAYCHANGE => {
            let _ = events.send.try_send((generation, Action::Refresh));
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

fn menu(hwnd: HWND, anchor: WPARAM) -> i32 {
    let mut x = anchor.0 as i16 as i32;
    let mut y = (anchor.0 >> 16) as i16 as i32;
    // SAFETY: the menu is local, never attached to a window, and destroyed
    // on every path. The null post lets Explorer dismiss it on outside click.
    unsafe {
        if (x, y) == (-1, -1) {
            let id = NOTIFYICONIDENTIFIER {
                cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: ID,
                ..Default::default()
            };
            let Ok(rect) = Shell_NotifyIconGetRect(&id) else {
                return 0;
            };
            x = (rect.left + rect.right) / 2;
            y = rect.top;
        }
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        let ok = AppendMenuW(menu, MF_STRING, 1, w!("Open Zephium")).is_ok()
            && AppendMenuW(menu, MF_STRING, 2, w!("Open the launcher")).is_ok()
            && AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()).is_ok()
            && AppendMenuW(menu, MF_STRING, 3, w!("Quit Zephium")).is_ok();
        let chosen = if ok {
            let _ = SetForegroundWindow(hwnd);
            TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                x,
                y,
                None,
                hwnd,
                None,
            )
            .0
        } else {
            0
        };
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        if chosen == 0 {
            let _ = Shell_NotifyIconW(NIM_SETFOCUS, &data(hwnd));
        }
        chosen
    }
}

// Use the packaged mark, with the tile reversed on a dark taskbar. The
// taskbar follows the system colour choice independently of the app theme.
fn mark() -> Option<HICON> {
    let mut light = 1u32;
    let mut bytes = size_of::<u32>() as u32;
    // SAFETY: fixed-size DWORD read only. The notification area belongs to
    // Explorer's primary taskbar, which can move to another display.
    let side = unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut bytes),
        );
        let dpi = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null())
            .map_or_else(|_| GetDpiForSystem(), |w| GetDpiForWindow(w));
        GetSystemMetricsForDpi(SM_CXSMICON, dpi).clamp(16, 96) as u32
    };
    let mut pixels =
        image::load_from_memory(include_bytes!("../../../../packaging/icons/128x128.png"))
            .ok()?
            .resize_exact(side, side, image::imageops::FilterType::Lanczos3)
            .into_rgba8();
    for p in pixels.pixels_mut() {
        let a = p[3];
        let shade = if light == 0 { 255 - p[0] } else { p[0] };
        let v = ((u16::from(shade) * u16::from(a) + 127) / 255) as u8;
        p.0 = [v, v, v, a];
    }
    let mask = vec![0u8; (side.div_ceil(32) * 4 * side) as usize];
    // SAFETY: opaque AND mask, premultiplied BGRA, one DWORD-aligned row
    // per scanline. CreateIcon copies both buffers.
    unsafe {
        CreateIcon(
            None,
            side as i32,
            side as i32,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr(),
        )
        .ok()
    }
}
