//! One refresh for all windows, even while the icon is hidden.

use ::windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::{Diagnostics::Debug::ReadProcessMemory, Threading::GetCurrentProcess},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{WM_NCDESTROY, WM_SETTINGCHANGE},
    },
};
use async_channel::{Receiver, Sender};
use std::sync::LazyLock;

static CHANGES: LazyLock<(Sender<()>, Receiver<()>)> = LazyLock::new(changes);

fn changes() -> (Sender<()>, Receiver<()>) {
    async_channel::bounded(1)
}

pub(super) fn watch(cx: &mut gpui::App) -> gpui::Task<()> {
    zephium_shell::read_region();
    cx.spawn(async move |_| {
        while CHANGES.1.recv().await.is_ok() {
            zephium_shell::read_region();
        }
    })
}

pub(super) fn changed(area: LPARAM) {
    if area.0 == 0 {
        return;
    }
    let mut name = [0u16; 5];
    // SAFETY: copy only "intl" and its end. An unreadable address fails.
    let read = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            area.0 as _,
            name.as_mut_ptr().cast(),
            std::mem::size_of_val(&name),
            None,
        )
    };
    if read.is_ok() {
        queue(name, &CHANGES.0);
    }
}

fn queue(name: [u16; 5], send: &Sender<()>) {
    if name.into_iter().eq("intl".encode_utf16().chain([0])) {
        let _ = send.try_send(());
    }
}

#[test]
fn only_one_regional_change_waits_for_the_window() {
    let (send, changes) = changes();
    queue((*b"intlX").map(u16::from), &send);
    assert!(changes.is_empty());
    let intl = (*b"intl\0").map(u16::from);
    queue(intl, &send);
    queue(intl, &send);
    assert_eq!(changes.try_recv(), Ok(()));
    assert!(changes.is_empty());
    queue(intl, &send);
    assert_eq!(changes.try_recv(), Ok(()));
}

/// Without the notification window, listen on each workspace.
pub(super) fn listen(hwnd: isize) {
    // SAFETY: the workspace belongs to this thread. No data is borrowed.
    if !unsafe { SetWindowSubclass(HWND(hwnd as _), Some(messages), 1, 0) }.as_bool() {
        eprintln!("Couldn’t watch for changes of region.");
    }
}

unsafe extern "system" fn messages(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_SETTINGCHANGE {
        changed(l);
    }
    // SAFETY: remove this subclass on its last call and pass every message on.
    unsafe {
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(messages), id);
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}
