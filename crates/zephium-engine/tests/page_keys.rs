//! A page that keeps an encryption key in a store that keeps nothing is
//! answered by its host. Nothing here looks at the Keychain: every page is
//! also told to take no key from anywhere else, so a host that is not asked
//! fails the test instead of letting WebKit fall back to it.

#[cfg(target_os = "macos")]
#[path = "../src/platform/macos/page_keys.rs"]
mod page_keys;

fn main() {
    #[cfg(target_os = "macos")]
    {
        const NAME: &str = "native_pages_that_keep_nothing_get_a_key_of_their_own";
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
    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker};
    use objc2::{MainThreadOnly, Message};
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use objc2_foundation::{
        NSData, NSDate, NSObjectProtocol, NSRect, NSRunLoop, NSSize, NSString, NSURLRequest, NSURL,
    };
    use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
    use std::cell::{Cell, RefCell};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    const COMMON: &str = r#"
const open = () => new Promise((ok, no) => {
  const r = indexedDB.open('keys', 1);
  r.onupgradeneeded = () => r.result.createObjectStore('k');
  r.onsuccess = () => ok(r.result);
  r.onerror = () => no(r.error);
});
const op = async (mode, act) => {
  const db = await open();
  return new Promise((ok, no) => {
    const t = db.transaction('k', mode);
    const r = act(t.objectStore('k'));
    t.oncomplete = () => ok(r.result);
    t.onabort = t.onerror = () => no(t.error || r.error);
  });
};
const keep = async (name, text) => {
  const key = await crypto.subtle.generateKey({name: 'AES-GCM', length: 256}, false, ['encrypt', 'decrypt']);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const data = await crypto.subtle.encrypt({name: 'AES-GCM', iv}, key, new TextEncoder().encode(text));
  await op('readwrite', s => s.put({key, iv, data}, name));
};
const take = async name => {
  const found = await op('readonly', s => s.get(name));
  if (!found) return 'nothing';
  const {key, iv, data} = found;
  return new TextDecoder().decode(await crypto.subtle.decrypt({name: 'AES-GCM', iv}, key, data));
};
"#;

    const WORKER: &str = r#"
onmessage = e => e.waitUntil((async () => {
  try {
    const read = await take('page');
    await keep('worker', 'from the worker');
    e.source.postMessage(read + ', ' + await take('worker'));
  } catch (error) {
    e.source.postMessage('failed: ' + error);
  }
})());
"#;

    define_class!(
        // SAFETY: an NSObject subclass that records what the host hands out.
        #[unsafe(super(NSObject))]
        #[name = "ZephiumPageKeysHeard"]
        #[ivars = (Retained<AnyObject>, Rc<RefCell<Vec<Vec<u8>>>>)]
        struct Heard;

        impl Heard {
            #[unsafe(method(webCryptoMasterKey:))]
            fn master_key(&self, done: &DynBlock<dyn Fn(*mut NSData)>) {
                let (host, answers) = self.ivars();
                let answers = answers.clone();
                let done = done.copy();
                let heard = RcBlock::new(move |key: *mut NSData| {
                    // SAFETY: the host passes a live object or nothing.
                    let bytes = unsafe { key.as_ref() }.map(NSData::to_vec);
                    answers.borrow_mut().push(bytes.unwrap_or_default());
                    done.call((key,));
                });
                // SAFETY: the host implements this selector with this block.
                let _: () = unsafe { msg_send![&**host, webCryptoMasterKey: &*heard] };
            }
        }

        unsafe impl NSObjectProtocol for Heard {}
    );

    define_class!(
        // SAFETY: an NSObject subclass; it has no key, which stops WebKit
        // from going on to one of its own.
        #[unsafe(super(NSObject))]
        #[name = "ZephiumPageKeysNet"]
        #[ivars = Cell<usize>]
        struct Net;

        impl Net {
            #[unsafe(method_id(_webCryptoMasterKeyForWebView:))]
            fn none(&self, _view: &AnyObject) -> Option<Retained<NSData>> {
                self.ivars().set(self.ivars().get() + 1);
                None
            }
        }

        unsafe impl NSObjectProtocol for Net {}
    );

    struct Session {
        store: Retained<WKWebsiteDataStore>,
        answers: Rc<RefCell<Vec<Vec<u8>>>>,
        _heard: Retained<Heard>,
    }

    impl Session {
        fn new(mtm: MainThreadMarker) -> Self {
            // SAFETY: main-thread WebKit construction.
            let store = unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) };
            super::page_keys::answer(&store).unwrap();
            // SAFETY: the getter of the delegate just set.
            let host: Option<Retained<AnyObject>> = unsafe { msg_send![&*store, _delegate] };
            let host = host.expect("the store keeps no host, so no page may load");
            let answers = Rc::new(RefCell::new(Vec::new()));
            let heard = Heard::alloc().set_ivars((host, answers.clone()));
            // SAFETY: NSObject's designated initializer.
            let heard: Retained<Heard> = unsafe { msg_send![super(heard), init] };
            // SAFETY: the store holds it weakly; this session keeps it.
            let _: () = unsafe { msg_send![&*store, set_delegate: &*heard] };
            Self {
                store,
                answers,
                _heard: heard,
            }
        }

        /// Loads the local page in a fresh view with no window and runs
        /// `script` there, returning what it resolves to.
        fn page(&self, mtm: MainThreadMarker, port: u16, script: &str) -> String {
            let net = Net::alloc().set_ivars(Cell::new(0));
            // SAFETY: NSObject's designated initializer.
            let net: Retained<Net> = unsafe { msg_send![super(net), init] };
            assert!(net.respondsToSelector(sel!(_webCryptoMasterKeyForWebView:)));
            // SAFETY: main-thread WebKit construction and calls; the view
            // holds its delegate weakly and `net` outlives it.
            let view = unsafe {
                let config = WKWebViewConfiguration::new(mtm);
                config.setWebsiteDataStore(&self.store);
                let frame = NSRect::new(Default::default(), NSSize::new(320., 240.));
                let view =
                    WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config);
                let _: () = msg_send![&*view, setNavigationDelegate: &*net];
                let url = NSString::from_str(&format!("http://127.0.0.1:{port}/"));
                view.loadRequest(&NSURLRequest::requestWithURL(
                    &NSURL::URLWithString(&url).unwrap(),
                ));
                view
            };
            wait("the page", || title(&view) == "ready");
            let run = NSString::from_str(&format!(
                "(async () => {{ {script} }})().then(said => document.title = said, \
                 error => document.title = 'failed: ' + error)"
            ));
            // SAFETY: as above.
            unsafe { view.evaluateJavaScript_completionHandler(&run, None) };
            wait("the script", || title(&view) != "ready");
            assert_eq!(net.ivars().get(), 0, "the store's host was passed over");
            title(&view)
        }
    }

    fn title(view: &Retained<WKWebView>) -> String {
        // SAFETY: main-thread WebKit access.
        unsafe { view.retain().title() }.map_or_else(String::new, |title| title.to_string())
    }

    fn wait(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "no sign of {what}");
            objc2::rc::autoreleasepool(|_| {
                NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01))
            });
        }
    }

    fn serve() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                std::thread::spawn(move || {
                    let mut request = [0; 4096];
                    let read = stream.read(&mut request).unwrap_or(0);
                    let (kind, body) = if request[..read].starts_with(b"GET /worker.js") {
                        ("text/javascript", format!("{COMMON}{WORKER}"))
                    } else {
                        (
                            "text/html",
                            format!("<title>ready</title><script>{COMMON}</script>"),
                        )
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
                         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        port
    }

    pub(super) fn test() {
        let mtm = MainThreadMarker::new().unwrap();
        NSApplication::sharedApplication(mtm)
            .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        let port = serve();

        let first = Session::new(mtm);
        let kept = first.page(mtm, port, "await keep('page', 'kept'); return 'stored'");
        assert_eq!(kept, "stored");
        let asked = first.answers.borrow().len();
        assert!(asked > 0, "the host was not asked");
        assert_eq!(first.page(mtm, port, "return take('page')"), "kept");
        assert!(first.answers.borrow().len() > asked);

        // A service worker belongs to no page and only the store can answer it,
        // which is why it runs once the store is known to be asked.
        let asked = first.answers.borrow().len();
        let said = first.page(
            mtm,
            port,
            "await navigator.serviceWorker.register('/worker.js'); \
             const worker = (await navigator.serviceWorker.ready).active; \
             return new Promise(ok => { \
             navigator.serviceWorker.onmessage = e => ok(e.data); worker.postMessage(0); })",
        );
        assert_eq!(said, "kept, from the worker");
        assert!(first.answers.borrow().len() > asked);

        let next = Session::new(mtm);
        assert_eq!(next.page(mtm, port, "return take('page')"), "nothing");
        let own = next.page(
            mtm,
            port,
            "await keep('page', 'again'); return take('page')",
        );
        assert_eq!(own, "again");

        let one = first.answers.borrow();
        let other = next.answers.borrow();
        assert!(one.iter().all(|key| key.len() == 16 && *key == one[0]));
        assert!(!other.is_empty());
        assert!(other.iter().all(|key| key.len() == 16 && *key == other[0]));
        assert_ne!(one[0], other[0]);
    }
}
