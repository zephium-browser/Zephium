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
        handle.update(cx, |_, window, cx| {
            window.dispatch_action(Box::new(actions::CloseWindow), cx);
        })
    }
}

/// Puts a window somewhere, as dragging and resizing it does.
pub(super) fn place(handle: AnyWindowHandle, at: [f64; 4], cx: &mut AsyncApp) -> Result<()> {
    let [x, y, w, h] = at;
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let window = native(handle, cx)?;
        // SAFETY: as above.
        unsafe {
            let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
            let _: () = objc2::msg_send![&*window, setFrame: frame, display: true];
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        let _ = (x, y);
        handle.update(cx, |_, window, _| {
            window.resize(gpui::size(gpui::px(w as f32), gpui::px(h as f32)));
        })
    }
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
            let reply: Option<Retained<AnyObject>> = msg_send![
                &*event,
                sendEventWithOptions: 1usize,
                timeout: 5f64,
                error: &mut error
            ];
            if reply.is_none() {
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
        CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
        CFRelease(timer);
    }
}

#[cfg(windows)]
pub(super) fn quit() {
    // The end of a session is sent by the system alone.
}
