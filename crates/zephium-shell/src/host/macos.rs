use objc2::ClassType;
use objc2_foundation::{ns_string, NSBundle, NSProcessInfo, NSString};
use objc2_web_kit::WKWebView;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn enforce_runtime_security_floor(
) -> Result<zephium_core::runtime_security::RuntimeSecurityAdvisories, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());

    let reported_os = NSProcessInfo::processInfo().operatingSystemVersion();
    let major = u32::try_from(reported_os.majorVersion)
        .map_err(|_| "NSProcessInfo reported an invalid macOS major version".to_string())?;
    let minor = u32::try_from(reported_os.minorVersion)
        .map_err(|_| "NSProcessInfo reported an invalid macOS minor version".to_string())?;
    let patch = u32::try_from(reported_os.patchVersion)
        .map_err(|_| "NSProcessInfo reported an invalid macOS patch version".to_string())?;
    let operating_system = format!("{major}.{minor}.{patch}");

    // Safari is a protected system application at this canonical path on all
    // admitted macOS lines. Do not resolve an arbitrary third-party bundle
    // with the same identifier from Launch Services.
    let safari = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))
        .ok_or_else(|| "cannot open the system Safari bundle".to_string())?;
    require_bundle_identifier(&safari, "com.apple.Safari", "Safari")?;
    let safari_version = bundle_string(&safari, ns_string!("CFBundleShortVersionString"))?;
    let safari_build = bundle_string(&safari, ns_string!("CFBundleVersion"))?;

    // `bundleForClass` identifies the framework actually supplying WKWebView,
    // unlike locating a possibly unloaded bundle by identifier.
    // SAFETY: `WKWebView::class()` is a live Objective-C class from the linked
    // WebKit framework, exactly as required by `bundleForClass:`.
    let webkit = unsafe { NSBundle::bundleForClass(WKWebView::class()) };
    require_bundle_identifier(&webkit, "com.apple.WebKit", "WKWebView")?;
    let webkit_build = bundle_string(&webkit, ns_string!("CFBundleVersion"))?;

    zephium_core::macos::assess_runtime(
        &operating_system,
        &safari_version,
        &safari_build,
        &webkit_build,
        now,
    )
    .map_err(|error| {
        format!(
            "Zephium needs macOS Sonoma 14 or later with Safari 26 or later. This Mac has macOS {operating_system} with Safari {safari_version}.\n\nOpen System Settings > General > Software Update, install the available updates, then open Zephium again.\n\nDetails: {error}"
        )
    })
}

fn require_bundle_identifier(
    bundle: &NSBundle,
    expected: &str,
    description: &str,
) -> Result<(), String> {
    let identifier = bundle
        .bundleIdentifier()
        .ok_or_else(|| format!("{description} bundle has no identifier"))?;
    if identifier.to_string() != expected {
        return Err(format!(
            "{description} bundle has unexpected identifier {identifier:?}"
        ));
    }
    Ok(())
}

fn bundle_string(bundle: &NSBundle, key: &NSString) -> Result<String, String> {
    let info = bundle
        .infoDictionary()
        .ok_or_else(|| "bundle has no information dictionary".to_string())?;
    let value = info
        .objectForKey(key)
        .ok_or_else(|| format!("bundle information dictionary has no {key}"))?;
    let value = value
        .downcast::<NSString>()
        .map_err(|_| format!("bundle information dictionary {key} is not a string"))?;
    Ok(value.to_string())
}

thread_local! {
    static QUIT: std::cell::RefCell<Option<async_channel::Sender<()>>> = const { std::cell::RefCell::new(None) };
    static DEFERRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// GPUI only observes applicationWillTerminate, so the writer is given its
/// time here. The Dock and a log out ask by Apple event, and AppKit keeps the
/// event loop alive until they are answered. Our own quit comes from a block
/// on the main queue, which nothing can run on until that block returns: it is
/// called off, and asked for again once everything is kept.
pub fn defer_quit(tx: async_channel::Sender<()>) -> anyhow::Result<()> {
    use objc2::{
        class, ffi, msg_send,
        runtime::{AnyObject, MethodImplementation, Sel},
        sel,
    };
    extern "C-unwind" fn should_terminate(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        QUIT.with(|slot| {
            if let Some(tx) = slot.borrow().as_ref()
                && !tx.is_closed()
            {
                let outside = asked_by_event();
                DEFERRED.set(outside);
                let views = zephium_host::cards::ViewConstruction::current();
                if zephium_host::documents::PdfInput::any_edited() {
                    let _ = tx.try_send(());
                } else {
                    let _ = views.accept_quit(|| tx.try_send(()));
                }
                if outside {
                    2 // NSTerminateLater
                } else {
                    0 // NSTerminateCancel
                }
            } else {
                1
            }
        })
    }
    // SAFETY: installed once on GPUI's main-thread application delegate.
    // The delegate method takes NSApplication* and returns NSUInteger.
    unsafe {
        let app: &AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: &AnyObject = msg_send![app, delegate];
        let handler =
            should_terminate as extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize;
        anyhow::ensure!(
            ffi::class_addMethod(
                std::ptr::from_ref(delegate.class()).cast_mut(),
                sel!(applicationShouldTerminate:),
                handler.__imp(),
                c"Q@:@".as_ptr()
            )
            .as_bool(),
            "quit delegate"
        );
    }
    QUIT.with(|slot| slot.replace(Some(tx)));
    Ok(())
}

fn asked_by_event() -> bool {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    // SAFETY: main-thread reads of the shared manager and its current event.
    unsafe {
        let events: Retained<AnyObject> =
            msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let event: Option<Retained<AnyObject>> = msg_send![&*events, currentAppleEvent];
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if zephium_shell::check::windows::asked()
            && let Some(event) = event.as_ref()
        {
            let class: u32 = msg_send![&**event, eventClass];
            let id: u32 = msg_send![&**event, eventID];
            if class.to_be_bytes() == *b"aevt" && id.to_be_bytes() == *b"quit" {
                println!("PASS system quit received");
            }
        }
        event.is_some()
    }
}

pub fn cancel_quit() {
    use objc2::{class, msg_send, runtime::AnyObject};
    if DEFERRED.replace(false) {
        // SAFETY: main-thread reply to the outstanding NSTerminateLater.
        unsafe {
            let app: &AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app,replyToApplicationShouldTerminate:false];
        }
    }
}

pub fn finish_quit(cx: &mut gpui::AsyncApp) {
    use objc2::{class, msg_send, runtime::AnyObject};
    QUIT.with(|slot| slot.take());
    if DEFERRED.replace(false) {
        // SAFETY: main-thread reply to the outstanding NSTerminateLater.
        unsafe {
            let app: &AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app,replyToApplicationShouldTerminate:true];
        }
    } else {
        cx.update(|cx| cx.quit())
    }
}

/// Keep the content view alive for the final native scroll sample.
pub fn hide_on_close(window: &gpui::Window) {
    use objc2::{msg_send, runtime::AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return;
    };
    // SAFETY: GPUI owns this NSView and its window for this main-thread callback.
    unsafe {
        let view = raw.ns_view.cast::<AnyObject>().as_ref();
        let native: Option<&AnyObject> = msg_send![view, window];
        if let Some(native) = native {
            let _: () = msg_send![native,orderOut:std::ptr::null::<AnyObject>()];
        }
    }
}

pub fn rescue_question(message: &str, discard: bool) -> bool {
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication};
    let Some(main) = objc2::MainThreadMarker::new() else {
        return false;
    };
    let app = NSApplication::sharedApplication(main);
    app.unhide(None);
    app.activate();
    let alert = NSAlert::new(main);
    alert.setMessageText(ns_string!("Zephium couldn’t save your note"));
    alert.setInformativeText(&NSString::from_str(message));
    alert.addButtonWithTitle(if discard {
        ns_string!("Keep trying")
    } else {
        ns_string!("Copy text")
    });
    alert.addButtonWithTitle(if discard {
        ns_string!("Discard text")
    } else {
        ns_string!("Don’t copy")
    });
    alert.runModal() == NSAlertFirstButtonReturn
}
