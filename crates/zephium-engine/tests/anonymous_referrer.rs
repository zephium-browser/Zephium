#[cfg(target_os = "macos")]
#[path = "../src/platform/macos/referrer.rs"]
mod referrer;

fn main() {
    #[cfg(target_os = "macos")]
    {
        const NAME: &str = "installed_webkit_supports_the_anonymous_referrer_override_or_refuses";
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
    use objc2::MainThreadOnly;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{
        MainThreadMarker, NSDate, NSRect, NSRunLoop, NSSize, NSString, NSURLRequest, NSURL,
    };
    use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
    use std::{
        collections::HashSet,
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };

    pub(super) fn test() {
        let mtm = MainThreadMarker::new().unwrap();
        let _app = NSApplication::sharedApplication(mtm);
        // Positive control: an ordinary view must actually send the header.
        exercise(mtm, false);
        exercise(mtm, true);
    }

    fn exercise(mtm: MainThreadMarker, anonymous: bool) {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        server.set_nonblocking(true).unwrap();
        let start = NSString::from_str(&format!("http://{}/start", server.local_addr().unwrap()));
        let request = NSURLRequest::requestWithURL(&NSURL::URLWithString(&start).unwrap());
        // SAFETY: all WebKit objects stay on the main thread in this autorelease pool.
        let view = unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
            let prefs = config.defaultWebpagePreferences();
            let Some(config) = super::referrer::configure(config, anonymous) else {
                assert!(anonymous);
                use objc2::{runtime::NSObjectProtocol, sel};
                assert!(!prefs.respondsToSelector(sel!(setOverrideReferrer:)));
                assert!(!prefs.respondsToSelector(sel!(_setOverrideReferrerForAllRequests:)));
                assert_eq!(
                    server.accept().unwrap_err().kind(),
                    std::io::ErrorKind::WouldBlock
                );
                return;
            };
            let view = WKWebView::initWithFrame_configuration(
                WKWebView::alloc(mtm),
                NSRect::new(Default::default(), NSSize::new(480., 320.)),
                &config,
            );
            view.loadRequest(&request).unwrap();
            view
        };
        let mut pending = HashSet::from(["/start", "/jump", "/page", "/image", "/pixel", "/fetch"]);
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut control = HashSet::new();
        while !pending.is_empty() {
            assert!(
                Instant::now() < deadline,
                "missing loopback requests: {pending:?}"
            );
            objc2::rc::autoreleasepool(|_| {
                NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01))
            });
            let (mut stream, _) = match server.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => panic!("{e}"),
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut buf = [0; 16384];
            let mut n = 0;
            while !buf[..n].windows(4).any(|s| s == b"\r\n\r\n") {
                let read = stream.read(&mut buf[n..]).unwrap();
                assert!(read > 0);
                n += read;
            }
            let headers = std::str::from_utf8(&buf[..n]).unwrap();
            let path = headers.split_ascii_whitespace().nth(1).unwrap();
            for (key, value) in headers.lines().filter_map(|line| line.split_once(':')) {
                if key.eq_ignore_ascii_case("referer") {
                    assert!(!anonymous, "anonymous request sent a Referer header");
                    assert!(!value.trim().is_empty(), "empty positive control");
                    control.insert(path.to_owned());
                }
            }
            pending.remove(path);
            let (status, body) = match path {
                "/start" => ("200 OK", "<script>location.replace('/jump')</script>"),
                "/jump" => ("302 Found\r\nLocation: /page", ""),
                "/page" => (
                    "200 OK",
                    r#"<img referrerpolicy="unsafe-url" src="/image"><script>fetch('/fetch',{referrerPolicy:'unsafe-url'})</script>"#,
                ),
                "/image" => ("302 Found\r\nLocation: /pixel", ""),
                _ => ("200 OK", ""),
            };
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nReferrer-Policy: unsafe-url\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
        drop(view);
        if !anonymous {
            for path in ["/jump", "/page", "/image", "/pixel", "/fetch"] {
                assert!(
                    control.contains(path),
                    "missing positive control for {path}"
                );
            }
        }
    }
}
