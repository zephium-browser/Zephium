#[cfg(target_os = "macos")]
#[path = "../src/platform/macos/referrer.rs"]
mod referrer;
// The sites and what they are asked for are the same on Windows, whose own
// test sits beside the fence it proves.
#[cfg(target_os = "macos")]
#[path = "anonymous_site/mod.rs"]
mod site;

fn main() {
    #[cfg(target_os = "macos")]
    {
        const NAME: &str = "native_anonymous_pages_never_send_an_address_or_refuse";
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
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSBackingStoreType, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSDate, NSRect, NSRunLoop, NSSize, NSString, NSURLRequest, NSURL};
    use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
    use std::{
        cell::Cell,
        collections::BTreeSet,
        path::Path,
        rc::Rc,
        time::{Duration, Instant},
    };

    use super::site::{leaks, leave, listen, required, silent, Log, MEDIA, PARTS, REFUSED, WALK};

    pub(super) fn test() {
        let mtm = MainThreadMarker::new().unwrap();
        let _app = NSApplication::sharedApplication(mtm);
        let directory = tempfile::tempdir().unwrap();
        a_rule_that_cannot_be_compiled_never_settles_ready(mtm, directory.path());
        // Positive control: an ordinary view must actually send the address.
        let seen = exercise(mtm, None);
        exercise(mtm, Some((directory.path(), &seen)));
        // The second page finds the rule already compiled.
        exercise(mtm, Some((directory.path(), &seen)));
    }

    fn a_rule_that_cannot_be_compiled_never_settles_ready(mtm: MainThreadMarker, root: &Path) {
        let file = root.join("file");
        std::fs::write(&file, "").unwrap();
        // SAFETY: main-thread WebKit construction.
        let config = unsafe { WKWebViewConfiguration::new(mtm) };
        let told = Rc::new(Cell::new(None));
        let tell = told.clone();
        let silence = super::referrer::silence(&config, &file.join("rules"), move |settled| {
            tell.set(Some(settled));
        });
        if let Some(silence) = silence {
            wait("the refused rule", || told.get().is_some());
            assert_eq!(told.get(), Some(false));
            assert!(!silence.ready());
        }
    }

    fn turn() {
        objc2::rc::autoreleasepool(|_| {
            NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01))
        });
    }

    fn wait(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "no sign of {what}");
            turn();
        }
    }

    /// Walks one view through three pages on two sites and returns what it
    /// asked for. `anonymous` holds the rule directory and what the ordinary
    /// view asked for.
    fn exercise(
        mtm: MainThreadMarker,
        anonymous: Option<(&Path, &BTreeSet<String>)>,
    ) -> BTreeSet<String> {
        let log = Log::default();
        let ports = listen(&log);
        // SAFETY: all WebKit objects stay on the main thread.
        let config = unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
            config
        };
        if let Some((rules, _)) = anonymous {
            let told = Rc::new(Cell::new(None));
            let tell = told.clone();
            let silence = super::referrer::silence(&config, rules, move |settled| {
                tell.set(Some(settled));
            })
            .expect("this WebKit cannot hide the referrer, so no agent page opens on it");
            wait("the rule", || told.get().is_some());
            assert_eq!(told.get(), Some(true));
            assert!(silence.ready());
        }
        let frame = NSRect::new(Default::default(), NSSize::new(480., 320.));
        // SAFETY: as above.
        let view = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config)
        };
        let window = shelf(mtm, frame, &view);
        let start = NSString::from_str(&format!("http://127.0.0.1:{}/start", ports[0]));
        // SAFETY: as above.
        unsafe {
            view.loadRequest(&NSURLRequest::requestWithURL(
                &NSURL::URLWithString(&start).unwrap(),
            ))
        };

        let requested = |path: &str| log.lock().unwrap().iter().any(|r| r.path == path);
        for (policy, next) in WALK {
            let mut wanted = required(policy, PARTS);
            match anonymous {
                None => wanted.extend(required(policy, REFUSED)),
                Some((_, seen)) => {
                    wanted.extend(
                        required(policy, MEDIA)
                            .into_iter()
                            .filter(|path| seen.contains(path)),
                    );
                }
            }
            let mut missing = wanted;
            let what = format!("the {policy} page's parts");
            // A busy machine takes its time: only a page that stands still is lost.
            let mut deadline = Instant::now() + Duration::from_secs(30);
            while !missing.is_empty() {
                assert!(
                    Instant::now() < deadline,
                    "no sign of {what}, anonymous {}: {missing:?}",
                    anonymous.is_some()
                );
                turn();
                let before = missing.len();
                missing.retain(|path| !requested(path));
                if missing.len() < before {
                    deadline = Instant::now() + Duration::from_secs(30);
                }
            }
            if anonymous.is_none() {
                let until = Instant::now() + Duration::from_secs(5);
                let media = required(policy, MEDIA);
                while Instant::now() < until && !media.iter().all(|path| requested(path)) {
                    turn();
                }
            }
            run(&view, &leave(next));
        }
        let arrivals = || {
            let log = log.lock().unwrap();
            log.iter().filter(|r| r.path == "/arrived").count()
        };
        wait("the last page", || arrivals() == 1);
        run(&view, "location.reload()");
        wait("the last page again", || arrivals() == 2);
        drop(view);
        window.setContentView(None);

        if anonymous.is_some() {
            assert_eq!(leaks(&log), Vec::<String>::new());
        } else {
            assert_eq!(
                silent(&log),
                Vec::<String>::new(),
                "missing positive control"
            );
        }
        let log = log.lock().unwrap();
        if anonymous.is_some() {
            for request in log.iter() {
                let kind = request.path.split('/').nth(4).unwrap_or_default();
                assert!(!REFUSED.contains(&kind), "{} was requested", request.path);
            }
        }
        log.iter().map(|r| r.path.clone()).collect()
    }

    /// A window that is never shown: WebKit plays media only inside one.
    fn shelf(mtm: MainThreadMarker, frame: NSRect, view: &WKWebView) -> Retained<NSWindow> {
        // SAFETY: an ordinary window, kept by its owner when closed.
        unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                true,
            );
            window.setReleasedWhenClosed(false);
            window.setContentView(Some(view));
            window
        }
    }

    fn run(view: &WKWebView, script: &str) {
        // SAFETY: main-thread WebKit access.
        unsafe { view.evaluateJavaScript_completionHandler(&NSString::from_str(script), None) };
    }
}
