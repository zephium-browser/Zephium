//! Two loopback sites that ask for full addresses in every way they can, and
//! write down what they were sent. Both systems walk a page through them.
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::Duration,
};

/// How a page walks on: by the policy its site speaks, to the next one.
pub(crate) const WALK: [(&str, &str); 3] = [
    ("header", "a:/go/cross/meta/page"),
    ("meta", "form:/go/cross/attribute/page"),
    ("attribute", "a:/go/same/header/last"),
];

/// Starts both sites and returns their ports.
pub(crate) fn listen(log: &Log) -> [u16; 2] {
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
    ports
}

/// The script that leaves a page for the next one.
pub(crate) fn leave(next: &str) -> String {
    let (kind, url) = next.split_once(':').unwrap();
    format!(
        "{{let e=document.createElement('{kind}');e.referrerPolicy='unsafe-url';\
         e.href=e.action='{url}';e.method='post';document.body.append(e);\
         e.submit?e.submit():e.click()}}"
    )
}

/// What an anonymous page gave away, if anything.
pub(crate) fn leaks(log: &Log) -> Vec<String> {
    let mut found = Vec::new();
    for request in log.lock().unwrap().iter() {
        let Request {
            path,
            addresses,
            origin,
        } = request;
        if !addresses.is_empty() {
            found.push(format!("{path} was sent {addresses:?}"));
        }
        // A site's name is all the cross-site checks may carry.
        if let Some(origin) = origin
            && origin != "null"
            && origin.matches('/').count() != 2
        {
            found.push(format!("{path} was sent the origin {origin}"));
        }
        if path.starts_with("/saw") && !path.ends_with('?') {
            found.push(format!("a page could read {path}"));
        }
    }
    found
}

/// Parts an ordinary page was expected to name itself to, and did not.
pub(crate) fn silent(log: &Log) -> Vec<String> {
    let log = log.lock().unwrap();
    POLICIES
        .iter()
        .flat_map(|p| [PARTS, REFUSED, CHROMIUM].map(|parts| required(p, parts)))
        .flatten()
        .filter(|path| {
            !log.iter()
                .any(|r| r.path == *path && !r.addresses.is_empty())
        })
        .collect()
}

/// Every way a page asks for a part that an anonymous page keeps.
pub(crate) const PARTS: &[&str] = &[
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

/// Parts a system loads only where it can play them.
pub(crate) const MEDIA: &[&str] = &["video", "audio", "playlist"];

/// Parts an anonymous page may have to go without.
pub(crate) const REFUSED: &[&str] = &["ping", "report", "shared", "service"];

/// How a site asks for full addresses to be sent.
/// Ways to ask that only Chromium has.
pub(crate) const CHROMIUM: &[&str] = if cfg!(target_os = "windows") {
    &["prefetch", "modulepreload", "later"]
} else {
    &[]
};

pub(crate) const POLICIES: [&str; 3] = ["header", "meta", "attribute"];

pub(crate) struct Request {
    pub(crate) path: String,
    /// What names a page: header lines other than Host and Origin, and bodies.
    pub(crate) addresses: Vec<String>,
    pub(crate) origin: Option<String>,
}

pub(crate) type Log = Arc<Mutex<Vec<Request>>>;

/// The addresses each part must ask for: the redirect, where it leads on
/// the same site and on the other one, and what the answer asks for.
pub(crate) fn required(policy: &str, parts: &[&str]) -> Vec<String> {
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
        "xhr" => {
            format!("<script>{{let x=new XMLHttpRequest;x.open('GET','{url}');x.send()}}</script>")
        }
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
        "prefetch" => format!("<link rel=prefetch {attribute} href='{url}'>"),
        "modulepreload" => format!("<link rel=modulepreload {attribute} href='{url}'>"),
        "later" => {
            format!("<script>try{{fetchLater('{url}',{{activateAfter:0}})}}catch{{}}</script>")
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
        for kind in PARTS.iter().chain(REFUSED).chain(CHROMIUM) {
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
    // A browser also opens connections ahead of need, and may never use them.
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
    let (text, sent) = text.split_once("\r\n\r\n").unwrap();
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
    // A report names the page it is about in what it says.
    if sent.contains("127.0.0.1") {
        addresses.push(format!("body: {sent}"));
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
                    body =
                        format!("fetch('{inner}',{{mode:'no-cors',referrerPolicy:'unsafe-url'}})");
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
