//! What the system does to windows and to the app, done to this app only.
use super::*;

/// The red button, or the cross.
pub(super) fn close(handle: AnyWindowHandle, cx: &mut AsyncApp) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let window = native(handle, cx)?;
        // SAFETY: a live NSWindow on the main thread, outside of any update of
        // the app, which its delegate is about to make.
        unsafe {
            let _: () = objc2::msg_send![&*window, performClose: std::ptr::null::<objc2::runtime::AnyObject>()];
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn PostMessageW(hwnd: isize, message: u32, wparam: usize, lparam: isize) -> i32;
        }
        let (hwnd, _) = native(handle, cx)?;
        // SAFETY: post WM_CLOSE only to this check window. Dispatching the
        // global shortcut here would close whichever window is in front.
        ensure!(
            unsafe { PostMessageW(hwnd, 0x0010, 0, 0) } != 0,
            "close not posted"
        );
        Ok(())
    }
}

/// An opaque sheet of this check's own right over one of its windows. Ours let
/// the material behind them through, so the system never counts a window that
/// lies under another of them as covered.
#[cfg(target_os = "macos")]
pub(super) struct Cover(objc2::rc::Retained<objc2_app_kit::NSWindow>);

#[cfg(target_os = "macos")]
impl Cover {
    pub(super) fn over(handle: AnyWindowHandle, cx: &mut AsyncApp) -> Result<Self> {
        use objc2_app_kit::{NSBackingStoreType, NSColor, NSWindow, NSWindowStyleMask};
        use objc2_foundation::NSRect;
        let under = native(handle, cx)?;
        let main = objc2::MainThreadMarker::new().context("not on the main thread")?;
        // SAFETY: a live NSWindow on the main thread, and a plain new one that
        // is kept until it has been closed.
        unsafe {
            let frame: NSRect = objc2::msg_send![&*under, frame];
            let number: isize = objc2::msg_send![&*under, windowNumber];
            let sheet = NSWindow::initWithContentRect_styleMask_backing_defer(
                main.alloc(),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            );
            sheet.setReleasedWhenClosed(false);
            sheet.setOpaque(true);
            sheet.setBackgroundColor(Some(&NSColor::blackColor()));
            sheet.setIgnoresMouseEvents(true);
            // One above the window it covers, and so below the one in front.
            let _: () = objc2::msg_send![&*sheet, orderWindow: 1isize, relativeTo: number];
            Ok(Self(sheet))
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for Cover {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// Windows may go on composing a covered window, so nothing is laid over it.
#[cfg(windows)]
pub(super) struct Cover;

/// Puts a window somewhere, as dragging and resizing it does.
pub(super) fn place(handle: AnyWindowHandle, at: [f64; 4], cx: &mut AsyncApp) -> Result<()> {
    let [x, y, w, h] = at;
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let window = native(handle, cx)?;
        // SAFETY: as above.
        unsafe {
            let screen: Option<&objc2::runtime::AnyObject> = objc2::msg_send![&*window, screen];
            let screen = screen.context("no window display")?;
            let area: NSRect = objc2::msg_send![screen, visibleFrame];
            let w = w.min(area.size.width);
            let h = h.min(area.size.height);
            let x = area.origin.x + x.min(area.size.width - w);
            let y = area.origin.y + y.min(area.size.height - h);
            let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
            let _: () = objc2::msg_send![&*window, setFrame: frame, display: true];
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MoveWindow(
                hwnd: isize,
                x: i32,
                y: i32,
                width: i32,
                height: i32,
                repaint: i32,
            ) -> i32;
        }
        let (hwnd, scale) = native(handle, cx)?;
        let area = cx
            .update(|cx| cx.primary_display().map(|d| d.visible_bounds()))
            .context("no primary display")?;
        let width = f64::from(f32::from(area.size.width));
        let height = f64::from(f32::from(area.size.height));
        let (w, h) = (w.min(width), h.min(height));
        let x = f64::from(f32::from(area.origin.x)) + x.min(width - w);
        let y = f64::from(f32::from(area.origin.y)) + y.min(height - h);
        let [x, y, w, h] = [x, y, w, h].map(|v| (v * scale).round() as i32);
        // SAFETY: the live check window on its owning thread, outside GPUI updates.
        ensure!(
            unsafe { MoveWindow(hwnd, x, y, w, h, 1) } != 0,
            "move refused"
        );
        Ok(())
    }
}

#[cfg(windows)]
pub(super) fn caption_hit(
    handle: AnyWindowHandle,
    at: gpui::Point<gpui::Pixels>,
    cx: &mut AsyncApp,
) -> Result<isize> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn ClientToScreen(hwnd: isize, point: *mut [i32; 2]) -> i32;
        fn SendMessageW(hwnd: isize, message: u32, wparam: usize, lparam: isize) -> isize;
    }
    let (hwnd, scale) = native(handle, cx)?;
    let mut xy = [at.x, at.y].map(|v| (f64::from(f32::from(v)) * scale).round() as i32);
    // SAFETY: query this check window on its own thread, outside the GPUI update.
    unsafe {
        ensure!(ClientToScreen(hwnd, &mut xy) != 0);
        let [x, y] = xy.map(|v| v as u16 as isize);
        Ok(SendMessageW(hwnd, 0x0084, 0, (y << 16) | x))
    }
}

#[cfg(windows)]
pub(in crate::shell::check) fn foreground(
    handle: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<bool> {
    check_foreground(handle, cx, false)
}

#[cfg(windows)]
pub(super) fn focus_shell(handle: AnyWindowHandle, cx: &mut AsyncApp) -> Result<()> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> isize;
        fn SetFocus(hwnd: isize) -> isize;
    }
    let (hwnd, _) = native(handle, cx)?;
    // SAFETY: take the keyboard back from the control page only in our own foreground window.
    unsafe {
        if GetForegroundWindow() == hwnd {
            SetFocus(hwnd);
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn find_letter(handle: AnyWindowHandle, cx: &mut AsyncApp, ch: char) -> Result<()> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetFocus() -> isize;
        fn GetForegroundWindow() -> isize;
        fn PostMessageW(hwnd: isize, message: u32, wparam: usize, lparam: isize) -> i32;
    }
    let (hwnd, _) = native(handle, cx)?;
    // SAFETY: send WM_CHAR only to the actual focused window of this check.
    // A changed target fails here, before any text could reach a page.
    unsafe {
        let focus = GetFocus();
        ensure!(
            focus == hwnd && GetForegroundWindow() == hwnd,
            "Find lost native focus"
        );
        ensure!(ch.is_ascii_alphabetic() && PostMessageW(focus, 0x0102, ch as usize, 1) != 0);
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn check_foreground(
    handle: AnyWindowHandle,
    cx: &mut AsyncApp,
    diagnose: bool,
) -> Result<bool> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: isize) -> i32;
    }
    let (hwnd, _) = native(handle, cx)?;
    // SAFETY: read the same foreground snapshot used to refuse the press.
    let front = unsafe { GetForegroundWindow() };
    if front != hwnd && diagnose {
        let mut pid = 0;
        // SAFETY: queries only, with a writable process id. A disappearing
        // window or an activation transition can leave no identifiable owner.
        let (target_visible, front_visible, thread) = unsafe {
            (
                IsWindowVisible(hwnd) != 0,
                IsWindowVisible(front) != 0,
                GetWindowThreadProcessId(front, &mut pid),
            )
        };
        let owner = if front == 0 {
            "none"
        } else if thread == 0 {
            "unknown"
        } else if pid != std::process::id() {
            "other process"
        } else if cx
            .update(|cx| cx.windows())
            .into_iter()
            .any(|window| native(window, cx).is_ok_and(|(other, _)| other == front))
        {
            "own sibling"
        } else {
            "own helper"
        };
        println!(
            "SEEN foreground owner={owner} visible={front_visible} target_visible={target_visible}"
        );
    }
    Ok(front == hwnd)
}

#[cfg(target_os = "macos")]
pub(in crate::shell::check) fn foreground(
    handle: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<bool> {
    use objc2::{class, msg_send, runtime::AnyObject};
    let window = native(handle, cx)?;
    // SAFETY: the retained check window and its application are on the main thread.
    unsafe {
        let app: &AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let active: bool = msg_send![app, isActive];
        let key: bool = msg_send![&*window, isKeyWindow];
        Ok(active && key)
    }
}

#[cfg(windows)]
pub(super) fn iconic(handle: AnyWindowHandle, cx: &mut AsyncApp) -> Result<bool> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsIconic(hwnd: isize) -> i32;
    }
    let (hwnd, _) = native(handle, cx)?;
    // SAFETY: query just the live window owned by the check.
    Ok(unsafe { IsIconic(hwnd) } != 0)
}

#[cfg(windows)]
pub(super) fn native(handle: AnyWindowHandle, cx: &mut AsyncApp) -> Result<(isize, f64)> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    handle.update(cx, |_, window, _| {
        let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(window)?.as_raw() else {
            anyhow::bail!("no check window")
        };
        Ok((raw.hwnd.get(), f64::from(window.scale_factor())))
    })?
}

#[cfg(target_os = "macos")]
fn native(
    handle: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<objc2::rc::Retained<objc2::runtime::AnyObject>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let window = handle.update(cx, |_, window, _| {
        let raw = HasWindowHandle::window_handle(window).ok()?.as_raw();
        let RawWindowHandle::AppKit(raw) = raw else {
            return None;
        };
        // SAFETY: GPUI owns this NSView for the duration of the update.
        unsafe {
            let view = raw.ns_view.cast::<objc2::runtime::AnyObject>().as_ref();
            objc2::msg_send![view, window]
        }
    })?;
    window.context("no native window")
}

/// Leaving as the system asks for it, from the Dock or when logging out: a
/// quit event, sent by this app to itself from its run loop. It reaches no
/// other app, so nobody is asked for a permission.
#[cfg(target_os = "macos")]
pub(super) fn quit() {
    use std::ffi::c_void;
    type Fire = extern "C" fn(*mut c_void, *mut c_void);
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopCommonModes: *const c_void;
        fn CFAbsoluteTimeGetCurrent() -> f64;
        fn CFRunLoopGetMain() -> *mut c_void;
        fn CFRunLoopAddTimer(run: *mut c_void, timer: *mut c_void, mode: *const c_void);
        fn CFRunLoopTimerCreate(
            allocator: *const c_void,
            at: f64,
            interval: f64,
            flags: usize,
            order: isize,
            fire: Fire,
            context: *mut c_void,
        ) -> *mut c_void;
        fn CFRelease(value: *const c_void);
    }
    extern "C" fn fire(_: *mut c_void, _: *mut c_void) {
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
        const fn code(name: &[u8; 4]) -> u32 {
            u32::from_be_bytes(*name)
        }
        // SAFETY: on the main thread; the event goes to the current process.
        unsafe {
            let me: Retained<AnyObject> =
                msg_send![class!(NSAppleEventDescriptor), currentProcessDescriptor];
            let event: Retained<AnyObject> = msg_send![
                class!(NSAppleEventDescriptor),
                appleEventWithEventClass: code(b"aevt"),
                eventID: code(b"quit"),
                targetDescriptor: &*me,
                returnID: -1i16,
                transactionID: 0i32
            ];
            let mut error: *mut AnyObject = std::ptr::null_mut();
            const NO_REPLY_NEVER_INTERACT: usize = 0x01 | 0x10;
            let _reply: Option<Retained<AnyObject>> = msg_send![
                &*event,
                sendEventWithOptions: NO_REPLY_NEVER_INTERACT,
                timeout: 5f64,
                error: &mut error
            ];
            // kAENoReply has no reply descriptor on success.
            if !error.is_null() {
                println!("SEEN self quit send returned an error");
                record("quit event sent", false);
            }
        }
    }
    // SAFETY: plain Core Foundation; the run loop keeps the timer.
    unsafe {
        let timer = CFRunLoopTimerCreate(
            std::ptr::null(),
            CFAbsoluteTimeGetCurrent() + 0.05,
            0.,
            0,
            0,
            fire,
            std::ptr::null_mut(),
        );
        if timer.is_null() {
            println!("SEEN self quit timer unavailable");
            record("quit event sent", false);
            return;
        }
        CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
        CFRelease(timer);
    }
}
