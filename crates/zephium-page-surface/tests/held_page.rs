//! A page laid out at one size and drawn at another, on a real WebKit view in a
//! window that is never shown: a press lands on what is drawn under it.
#[cfg(target_os = "macos")]
#[path = "../src/macos/hold.rs"]
mod hold;

fn main() {
    #[cfg(target_os = "macos")]
    {
        const NAME: &str = "native_a_press_lands_where_a_page_held_small_is_drawn";
        let args: Vec<_> = std::env::args().skip(1).collect();
        if args.iter().any(|a| a == "--ignored") {
            return;
        }
        if args.iter().any(|a| a == "--list") {
            println!("{NAME}: test");
            return;
        }
        if args
            .iter()
            .any(|a| !a.starts_with('-') && a != "terse" && !NAME.contains(a))
        {
            return;
        }
        objc2::rc::autoreleasepool(|_| mac::test());
        println!("test {NAME} ... ok");
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::{msg_send, rc::Retained, MainThreadMarker, MainThreadOnly as _};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent,
        NSEventModifierFlags, NSEventType, NSView, NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{
        NSDate, NSPoint, NSProcessInfo, NSRect, NSRunLoop, NSSize, NSString, NSURL,
    };
    use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
    use std::time::{Duration, Instant};

    use super::hold;

    /// Says which square of four by four was pressed, and how wide it is.
    const PAGE: &str = "<!doctype html><body style='margin:0;height:100vh'><script>\
        onload = () => document.title = 'ready';\
        onclick = e => document.title = [Math.floor(e.clientX * 4 / innerWidth),\
            Math.floor(e.clientY * 4 / innerHeight), innerWidth].join(' ')\
        </script>";

    fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    pub(super) fn test() {
        let mtm = MainThreadMarker::new().unwrap();
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        // Where it is seen and how large it is laid out: made small, made large,
        // and hanging from the top of what holds it.
        for (seen, laid) in [
            (rect(0., 0., 400., 300.), NSSize::new(800., 600.)),
            (rect(0., 0., 400., 300.), NSSize::new(320., 240.)),
            (rect(10., 50., 400., 250.), NSSize::new(640., 400.)),
        ] {
            // SAFETY: NSWindow's designated initializer on the main thread.
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    rect(0., 0., 500., 400.),
                    NSWindowStyleMask::Titled,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            // SAFETY: the window is owned here and never closed by AppKit.
            unsafe { window.setReleasedWhenClosed(false) };
            let content = NSView::initWithFrame(NSView::alloc(mtm), rect(0., 0., 500., 400.));
            window.setContentView(Some(&content));
            let root = NSView::initWithFrame(NSView::alloc(mtm), rect(40., 30., 420., 300.));
            root.setWantsLayer(true);
            content.addSubview(&root);
            let holder = hold::holder(mtm);
            let scaler = NSView::new(mtm);
            holder.addSubview(&scaler);
            root.addSubview(&holder);
            hold::hold(&holder, &scaler, seen, laid);
            // SAFETY: main-thread WebKit construction with a store of its own.
            let page = unsafe {
                let config = WKWebViewConfiguration::new(mtm);
                config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
                WKWebView::initWithFrame_configuration(
                    WKWebView::alloc(mtm),
                    scaler.bounds(),
                    &config,
                )
            };
            scaler.addSubview(&page);
            let html = NSString::from_str(PAGE);
            let none: Option<&NSURL> = None;
            // SAFETY: a fixed local document with no address of its own.
            let _: Option<Retained<objc2::runtime::AnyObject>> =
                unsafe { msg_send![&*page, loadHTMLString: &*html, baseURL: none] };
            wait("the page", || title(&page) == "ready");
            pause(Duration::from_millis(300));

            // Six tenths along and seven down of what is seen.
            let at = NSPoint::new(
                40. + seen.origin.x + 0.6 * seen.size.width,
                30. + seen.origin.y + 0.3 * seen.size.height,
            );
            let hit = content.hitTest(at).expect("nothing under the point");
            assert!(hit.isDescendantOf(&page), "the page is not under the point");
            for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
                let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                    kind,
                    at,
                    NSEventModifierFlags::empty(),
                    NSProcessInfo::processInfo().systemUptime(),
                    window.windowNumber(),
                    None,
                    1,
                    1,
                    1.,
                )
                .unwrap();
                if kind == NSEventType::LeftMouseDown {
                    hit.mouseDown(&event);
                } else {
                    hit.mouseUp(&event);
                }
            }
            wait("the press", || title(&page) != "ready");
            assert_eq!(
                title(&page),
                format!("2 2 {}", laid.width as u32),
                "seen {seen:?}, laid {laid:?}"
            );
            root.removeFromSuperview();
            window.close();
        }
    }

    fn title(page: &WKWebView) -> String {
        // SAFETY: a read of a live view on the main thread.
        let title = unsafe { page.title() };
        title.map(|title| title.to_string()).unwrap_or_default()
    }

    fn turn() {
        objc2::rc::autoreleasepool(|_| {
            NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01))
        });
    }

    fn pause(time: Duration) {
        let until = Instant::now() + time;
        while Instant::now() < until {
            turn();
        }
    }

    fn wait(what: &str, done: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < until, "waited too long for {what}");
            turn();
        }
    }
}
