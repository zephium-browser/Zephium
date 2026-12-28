//! A page's own Escape, on a real WebKit view in a window that is never shown:
//! the window hears it when the page had no use for it, and not otherwise.
#[cfg(target_os = "macos")]
#[path = "../src/platform/macos/escape.rs"]
mod escape;

fn main() {
    #[cfg(target_os = "macos")]
    {
        const NAME: &str = "native_an_escape_a_page_had_no_use_for_reaches_the_window";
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
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{define_class, msg_send, DefinedClass as _, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent,
        NSEventModifierFlags, NSEventType, NSView, NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{
        NSDate, NSError, NSPoint, NSProcessInfo, NSRect, NSRunLoop, NSSize, NSString,
    };
    use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use super::escape;

    define_class!(
        /// Where a page lies. It is handed the key a page left, as the engine's
        /// stage is.
        #[unsafe(super(NSView))]
        #[thread_kind = MainThreadOnly]
        #[name = "ZephiumEscapeTestStage"]
        struct Stage;
        impl Stage {
            #[unsafe(method(cancelOperation:))]
            fn cancel_operation(&self, _sender: Option<&AnyObject>) {
                escape::came_back(self);
            }
        }
    );

    define_class!(
        /// A window that counts the Escapes it is left with.
        #[unsafe(super(NSWindow))]
        #[thread_kind = MainThreadOnly]
        #[name = "ZephiumEscapeTestWindow"]
        #[ivars = Cell<usize>]
        struct Heard;
        impl Heard {
            #[unsafe(method(keyDown:))]
            fn key_down(&self, event: &NSEvent) {
                if event.keyCode() == 53 {
                    self.ivars().set(self.ivars().get() + 1);
                }
            }
        }
    );

    /// What a page does with the key, and the Escapes the window should be left
    /// with after each of two presses.
    const PAGES: &[(&str, &str, [usize; 2])] = &[
        ("nothing listens", "<p>Words</p>", [1, 2]),
        (
            "refused",
            "<script>onkeydown = e => e.preventDefault()</script>",
            [0, 0],
        ),
        (
            "a dialog shuts, refused by nobody",
            "<dialog id=d>Sure?</dialog><script>d.showModal()</script>",
            [0, 1],
        ),
        (
            "a menu of the page shuts",
            "<div id=m>Menu</div><script>onkeydown = () => document.getElementById('m')?.remove()</script>",
            [0, 1],
        ),
        (
            "a frame holds the keyboard and does nothing",
            "<iframe srcdoc='<input autofocus>'></iframe>",
            [1, 2],
        ),
    ];

    pub(super) fn test() {
        let mtm = MainThreadMarker::new().unwrap();
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        let mut wrong = Vec::new();
        for (what, body, expected) in PAGES {
            let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(400., 300.));
            let window = Heard::alloc(mtm).set_ivars(Cell::new(0));
            // SAFETY: NSWindow's designated initializer on the main thread.
            let window: Retained<Heard> = unsafe {
                msg_send![
                    super(window),
                    initWithContentRect: frame,
                    styleMask: NSWindowStyleMask::Titled,
                    backing: NSBackingStoreType::Buffered,
                    defer: false
                ]
            };
            // SAFETY: the window is owned here and never closed by AppKit.
            unsafe { window.setReleasedWhenClosed(false) };
            let stage: Retained<Stage> =
                unsafe { msg_send![Stage::alloc(mtm), initWithFrame: frame] };
            window.setContentView(Some(&stage));
            // SAFETY: main-thread WebKit construction with a store of its own.
            let page = unsafe {
                let config = WKWebViewConfiguration::new(mtm);
                config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
                WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config)
            };
            stage.addSubview(&page);
            escape::install(&page);
            let html = NSString::from_str(&format!(
                "<!doctype html><body><script>addEventListener('keydown', () => \
                 window.got = (window.got || 0) + 1, true)</script>{body}"
            ));
            // SAFETY: a fixed local document with no address of its own.
            unsafe { page.loadHTMLString_baseURL(&html, None) };
            wait(what, || !unsafe { page.isLoading() });
            pause(Duration::from_millis(300));
            assert!(window.makeFirstResponder(Some(&page)), "{what}");
            for (press, expected) in expected.iter().enumerate() {
                strike(&window);
                pause(Duration::from_millis(700));
                let heard = window.ivars().get();
                if heard != *expected {
                    let press = press + 1;
                    wrong.push(format!("{what}, press {press}: {heard}, not {expected}"));
                }
            }
            // A key that never reached the page would prove nothing.
            if !what.starts_with("a frame") {
                assert_eq!(ask(&page, "window.got"), "2", "{what}");
            }
            stage.removeFromSuperview();
            window.close();
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        println!("test native_an_escape_a_page_had_no_use_for_reaches_the_window ... ok");
    }

    fn strike(window: &NSWindow) {
        let text = NSString::from_str("\u{1b}");
        for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind,
                NSPoint::ZERO,
                NSEventModifierFlags::empty(),
                NSProcessInfo::processInfo().systemUptime(),
                window.windowNumber(),
                None,
                &text,
                &text,
                false,
                53,
            )
            .unwrap();
            window.sendEvent(&event);
        }
    }

    fn ask(page: &WKWebView, script: &str) -> String {
        let answer = Rc::new(RefCell::new(None));
        let tell = answer.clone();
        let told = RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
            // SAFETY: WebKit hands a live object or nothing to its handler.
            let said = unsafe { value.as_ref() };
            let said: Option<Retained<NSString>> =
                said.map(|said| unsafe { msg_send![said, description] });
            *tell.borrow_mut() = Some(said.map(|s| s.to_string()).unwrap_or_default());
        });
        // SAFETY: a fixed expression, answered on this thread.
        unsafe {
            page.evaluateJavaScript_completionHandler(&NSString::from_str(script), Some(&told))
        };
        wait(script, || answer.borrow().is_some());
        answer.take().unwrap_or_default()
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
            assert!(Instant::now() < until, "timed out on {what}");
            turn();
        }
    }
}
