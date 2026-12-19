#[cfg(target_os = "macos")]
#[path = "../src/platform/macos/referrer.rs"]
mod referrer;

fn main() {
    #[cfg(target_os = "macos")]
    {
        const NAME: &str = "anonymous_pages_never_send_an_address_or_refuse";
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
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        path::Path,
        rc::Rc,
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    };

    /// Every way a page asks for a part that an anonymous page keeps.
    const PARTS: &[&str] = &[
        "image",
        "svg",
        "background",
        "poster",
        "script",
        "module",
        "import",
        "style",
        "sheet",
        "font",
        "frame",
        "refresh",
        "form",
        "object",
        "embed",
        "fetch",
        "cors",
        "keepalive",
        "xhr",
        "events",
        "beacon",
        "worker",
        "worklet",
        "preload",
    ];
    /// Parts WebKit loads only where it can play them.
    const MEDIA: &[&str] = &["video", "audio", "playlist"];
    /// Parts an anonymous page goes without.
    const REFUSED: &[&str] = &["ping", "report", "shared", "service"];
    /// How a site asks for full addresses to be sent.
    const POLICIES: [&str; 3] = ["header", "meta", "attribute"];

    struct Request {
        path: String,
        /// Header lines, other than Host and Origin, that name a page.
        addresses: Vec<String>,
        origin: Option<String>,
    }
    type Log = Arc<Mutex<Vec<Request>>>;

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
        let sites = [(); 2].map(|()| TcpListener::bind(("127.0.0.1", 0)).unwrap());
        let ports = [0, 1].map(|site: usize| sites[site].local_addr().unwrap().port());
        for (site, listener) in sites.into_iter().enumerate() {
            let (log, other) = (log.clone(), ports[1 - site]);
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let log = log.clone();
                    std::thread::spawn(move || serve(stream, other, &log));
                }
            });
        }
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
        for (policy, next) in [
            ("header", "a:/go/cross/meta/page"),
            ("meta", "form:/go/cross/attribute/page"),
            ("attribute", "a:/go/same/header/last"),
        ] {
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
            let deadline = Instant::now() + Duration::from_secs(30);
            while !missing.is_empty() {
                assert!(
                    Instant::now() < deadline,
                    "no sign of {what}, anonymous {}: {missing:?}",
                    anonymous.is_some()
                );
                turn();
                missing.retain(|path| !requested(path));
            }
            if anonymous.is_none() {
                let until = Instant::now() + Duration::from_secs(5);
                let media = required(policy, MEDIA);
                while Instant::now() < until && !media.iter().all(|path| requested(path)) {
                    turn();
                }
            }
            let (kind, url) = next.split_once(':').unwrap();
            run(
                &view,
                &format!(
                    "{{let e=document.createElement('{kind}');e.referrerPolicy='unsafe-url';\
                     e.href=e.action='{url}';e.method='post';document.body.append(e);\
                     e.submit?e.submit():e.click()}}"
                ),
            );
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

        let log = log.lock().unwrap();
        if anonymous.is_some() {
            for request in log.iter() {
                let Request {
                    path,
                    addresses,
                    origin,
                } = request;
                assert!(addresses.is_empty(), "{path} was sent {addresses:?}");
                // A site's name is all the cross-site checks may carry.
                if let Some(origin) = origin {
                    assert!(
                        origin == "null" || origin.matches('/').count() == 2,
                        "{path} was sent the origin {origin}"
                    );
                }
                let kind = path.split('/').nth(4).unwrap_or_default();
                assert!(!REFUSED.contains(&kind), "{path} was requested");
                assert!(
                    !path.starts_with("/saw") || path.ends_with('?'),
                    "a page could read {path}"
                );
            }
        } else {
            for path in POLICIES
                .iter()
                .flat_map(|p| required(p, PARTS).into_iter().chain(required(p, REFUSED)))
            {
                assert!(
                    log.iter()
                        .any(|r| r.path == path && !r.addresses.is_empty()),
                    "missing positive control for {path}"
                );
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

    /// The addresses each part must ask for: the redirect, where it leads on
    /// the same site and on the other one, and what the answer asks for.
    fn required(policy: &str, parts: &[&str]) -> Vec<String> {
        let mut paths = Vec::new();
        for site in ["same", "cross"] {
            for part in parts {
                match *part {
                    // Never redirected, and only ever of the page's own site.
                    "shared" | "service" if site == "cross" => continue,
                    "shared" | "service" => {
                        paths.push(format!("/end/{site}/{policy}/{part}"));
                    }
                    "report" => {
                        paths.push(format!("/go/{site}/{policy}/{part}"));
                        continue;
                    }
                    _ => paths.push(format!("/go/{site}/{policy}/{part}")),
                }
                // A worker's script may not come from another site.
                if *part == "worker" && site == "cross" {
                    continue;
                }
                if !matches!(*part, "shared" | "service") {
                    paths.push(format!("/end/{site}/{policy}/{part}"));
                }
                if INNER.contains(part) {
                    for hop in ["go", "end"] {
                        paths.push(format!("/{hop}/{site}/{policy}/{part}-inner"));
                    }
                }
            }
        }
        paths
    }

    /// Parts whose answer asks for something itself.
    const INNER: &[&str] = &[
        "script", "module", "import", "style", "sheet", "frame", "worker", "shared", "service",
        "playlist",
    ];

    fn part(kind: &str, site: &str, policy: &str) -> String {
        let url = format!("/go/{site}/{policy}/{kind}");
        let own = format!("/end/same/{policy}/{kind}");
        let (attribute, option) = if policy == "attribute" {
            (
                "referrerpolicy=unsafe-url",
                "referrerPolicy:'unsafe-url',mode:'no-cors'",
            )
        } else {
            ("", "mode:'no-cors'")
        };
        match kind {
            "image" => format!("<img {attribute} src='{url}'>"),
            "svg" => format!("<svg><image href='{url}' width=9 height=9 /></svg>"),
            "background" => format!("<div style=\"height:9px;background:url('{url}')\"></div>"),
            "poster" => format!("<video poster='{url}'></video>"),
            "script" => format!("<script async {attribute} src='{url}'></script>"),
            "module" => format!("<script type=module {attribute} src='{url}'></script>"),
            "import" => format!("<script>import('{url}')</script>"),
            "style" => {
                format!("<link rel=stylesheet {attribute} href='{url}'><p class=style-{site}>x</p>")
            }
            "sheet" => format!("<style>@import '{url}';</style><p class=sheet-{site}>x</p>"),
            "font" => format!(
                "<style>@font-face{{font-family:{site};src:url('{url}')}}</style>\
                 <p style='font-family:{site}'>x</p>"
            ),
            "frame" => format!("<iframe {attribute} src='{url}'></iframe>"),
            "refresh" => format!("<iframe src='/frame/{policy}/refresh?{url}'></iframe>"),
            "form" => format!("<iframe src='/frame/{policy}/form?{url}'></iframe>"),
            "object" => format!("<object type='text/html' data='{url}'></object>"),
            "embed" => format!("<embed type='text/html' src='{url}'>"),
            "fetch" => format!("<script>fetch('{url}',{{{option}}})</script>"),
            "cors" => format!("<script>fetch('{url}',{{headers:{{'X-A':'1'}}}})</script>"),
            "keepalive" => {
                format!("<script>fetch('{url}',{{{option},keepalive:true}})</script>")
            }
            "xhr" => format!(
                "<script>{{let x=new XMLHttpRequest;x.open('GET','{url}');x.send()}}</script>"
            ),
            "events" => format!("<script>new EventSource('{url}')</script>"),
            "beacon" => format!("<script>navigator.sendBeacon('{url}','x')</script>"),
            "worker" => format!("<script>try{{new Worker('{url}')}}catch{{}}</script>"),
            "worklet" => format!(
                "<script>new OfflineAudioContext(1,1,44100).audioWorklet.addModule('{url}')\
                 </script>"
            ),
            "preload" => format!("<link rel=preload as=image {attribute} href='{url}'>"),
            "video" => format!("<video preload=auto src='{url}'></video>"),
            "audio" => format!("<audio preload=auto src='{url}'></audio>"),
            "playlist" => format!("<video preload=auto muted autoplay src='{url}'></video>"),
            "ping" => format!(
                "<a id=ping-{site} href='#x' ping='{url}'>x</a>\
                 <script>document.getElementById('ping-{site}').click()</script>"
            ),
            "report" => format!("<iframe src='/frame/{policy}/report?{url}'></iframe>"),
            "shared" => format!("<script>try{{new SharedWorker('{own}')}}catch{{}}</script>"),
            "service" => {
                format!("<script>navigator.serviceWorker?.register('{own}')</script>")
            }
            _ => unreachable!("{kind}"),
        }
    }

    fn page(policy: &str) -> String {
        let mut page = String::from("<!doctype html><head>");
        if policy == "meta" {
            page += "<meta name=referrer content=unsafe-url>";
        }
        page += "</head><body>";
        for site in ["same", "cross"] {
            for kind in PARTS.iter().chain(REFUSED) {
                page += &part(kind, site, policy);
            }
        }
        // Media holds a page's load back for seconds, and a frame's refresh
        // waits for that load.
        page += "<template>";
        for site in ["same", "cross"] {
            for kind in MEDIA {
                page += &part(kind, site, policy);
            }
        }
        page += "</template><script>addEventListener('load',()=>document.body.append(\
                 document.importNode(document.querySelector('template').content,true)))</script>";
        page + &format!(
            "<script>fetch('/saw/any/{policy}?'+encodeURIComponent(document.referrer))</script>"
        )
    }

    /// Whether the request's headers and body have all arrived.
    fn whole(seen: &[u8]) -> bool {
        let Some(end) = seen.windows(4).position(|w| w == b"\r\n\r\n") else {
            return false;
        };
        let length = String::from_utf8_lossy(&seen[..end])
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, value)| value.trim().parse().unwrap());
        seen.len() >= end + 4 + length
    }

    fn serve(mut stream: TcpStream, other: u16, log: &Log) {
        // WebKit also opens connections ahead of need, and may never use them.
        let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let mut seen = Vec::new();
        let mut buffer = [0; 4096];
        // Closing with a body unread would reset the connection and lose the answer.
        while !whole(&seen) {
            match stream.read(&mut buffer) {
                Ok(n) if n > 0 && seen.len() < 16384 => seen.extend_from_slice(&buffer[..n]),
                _ => return,
            }
        }
        let text = String::from_utf8_lossy(&seen);
        let text = text.split("\r\n\r\n").next().unwrap();
        let path = text.split_ascii_whitespace().nth(1).unwrap().to_owned();
        let mut origin = None;
        let mut addresses = Vec::new();
        for (key, value) in text.lines().skip(1).filter_map(|l| l.split_once(':')) {
            let value = value.trim();
            if key.eq_ignore_ascii_case("origin") {
                origin = Some(value.to_owned());
            } else if !key.eq_ignore_ascii_case("host")
                && (value.contains("127.0.0.1")
                    || (key.eq_ignore_ascii_case("referer") && !value.is_empty()))
            {
                addresses.push(format!("{key}: {value}"));
            }
        }
        let allowed = origin.clone().unwrap_or_else(|| "*".into());
        // A preflight is no request of the page's own.
        let preflight = text.starts_with("OPTIONS");
        let asks = if preflight { "preflight:" } else { "" };
        log.lock().unwrap().push(Request {
            path: format!("{asks}{path}"),
            addresses,
            origin,
        });

        let (address, query) = path.split_once('?').unwrap_or((&path, ""));
        let parts: Vec<_> = address.trim_start_matches('/').split('/').collect();
        let (mut status, mut kind, mut head) = ("200 OK", "text/html", String::new());
        let mut body = String::new();
        // `/start` speaks for the header page.
        let policy = match parts[0] {
            "frame" => parts[1],
            _ => parts.get(2).copied().unwrap_or("header"),
        };
        let meta = if policy == "meta" {
            "<meta name=referrer content=unsafe-url>"
        } else {
            ""
        };
        match parts[..] {
            ["start"] => body = "<script>location.replace('/go/same/header/page')</script>".into(),
            _ if preflight => {}
            ["go", site, _, part] => {
                // A 307 keeps the method, so these stay posts on the next hop.
                status = match part {
                    "beacon" | "form" => "307 Temporary Redirect",
                    _ => "302 Found",
                };
                let host = if site == "cross" {
                    format!("http://127.0.0.1:{other}")
                } else {
                    String::new()
                };
                head = format!("Location: {host}/end/{site}/{policy}/{part}\r\n");
            }
            ["frame", _, "refresh"] => {
                body = format!("{meta}<meta http-equiv=refresh content='0;url={query}'>");
            }
            ["frame", _, "form"] => {
                body = format!(
                    "{meta}<form method=post action='{query}'></form>\
                     <script>document.forms[0].submit()</script>"
                );
            }
            ["frame", _, "report"] => {
                head = format!("Content-Security-Policy: img-src 'none'; report-uri {query}\r\n");
                body = format!("{meta}<img src='/none'>");
            }
            ["end", site, _, part] => {
                let inner = format!("/go/{site}/{policy}/{part}-inner");
                match part {
                    "page" => body = page(policy),
                    "last" => body = "<script>fetch('/arrived')</script>".into(),
                    "style" | "sheet" => {
                        kind = "text/css";
                        body = format!(".{part}-{site}{{background:url('{inner}')}}");
                    }
                    "script" | "module" | "import" | "worker" | "shared" | "service" => {
                        kind = "text/javascript";
                        body = format!(
                            "fetch('{inner}',{{mode:'no-cors',referrerPolicy:'unsafe-url'}})"
                        );
                    }
                    "worklet" => kind = "text/javascript",
                    "frame" => body = format!("{meta}<img src='{inner}'>"),
                    "events" => kind = "text/event-stream",
                    "playlist" => {
                        kind = "application/vnd.apple.mpegurl";
                        body = format!(
                            "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4,\n{inner}\n\
                             #EXT-X-ENDLIST\n"
                        );
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if policy == "header" {
            head += "Referrer-Policy: unsafe-url\r\n";
        }
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\n{head}Cache-Control: no-store\r\n\
             Access-Control-Allow-Origin: {allowed}\r\nAccess-Control-Allow-Headers: X-A\r\n\
             Access-Control-Allow-Credentials: true\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        );
    }
}
