#[path = "../../src/platform/macos/page_keys.rs"]
mod page_keys;

use super::common::*;
use block2::{DynBlock, RcBlock};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{
    define_class, msg_send, sel, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapImageFileType,
    NSBitmapImageRep, NSImage, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{
    ns_string, NSActivityOptions, NSDate, NSDictionary, NSError, NSNumber, NSObject,
    NSObjectProtocol, NSPoint, NSProcessInfo, NSRect, NSRunLoop, NSSize, NSString, NSURLRequest,
    NSURL,
};
use objc2_web_kit::*;
use serde_json::Value;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zephium_core::blocker::{ContentRules, ContentRulesPayload};

use zephium_webext_macos::{
    compat, ExtensionSpec, Grants, Host, LogLevel, PageScript, Runtime, TabRequest, TabRequestDone,
    TabSnapshot, WindowSnapshot,
};

struct Closed;
impl Host for Closed {
    fn log(&self, _: &str, _: LogLevel, _: &str) {}
    fn tab_request(&self, _: TabRequest, done: TabRequestDone) {
        done(Err("closed".into()))
    }
    fn start_auth_flow(&self, _: &str, _: &str, done: Box<dyn FnOnce(Result<String, String>)>) {
        done(Err("closed".into()))
    }
    fn open_options(&self, _: &str, _: &str) {}
    fn present_popup(&self, _: &str, _: &WKWebExtensionAction) -> bool {
        false
    }
}

struct Gate {
    policy: Option<Arc<ContentRules>>,
    refused: Cell<u32>,
    rejected: Cell<bool>,
    crashed: Cell<bool>,
}
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Gate]
    struct Delegate;
    impl Delegate {
        // Not in the public protocol, so declared on the class itself.
        #[unsafe(method(_webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:))]
        unsafe fn location(
            &self,
            _view: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            done.call((WKPermissionDecision::Deny,));
        }
    }
    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        unsafe fn policy(
            &self,
            view: &WKWebView,
            action: &WKNavigationAction,
            done: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let address = unsafe { action.request() }
                .URL()
                .and_then(|u| u.absoluteString());
            let frame = unsafe { action.targetFrame() };
            let top = unsafe { view.URL() }
                .and_then(|u| u.absoluteString())
                .map(|u| u.to_string())
                .unwrap_or_default();
            let parent = frame
                .as_ref()
                .filter(|f| !unsafe { f.isMainFrame() })
                .map(|_| top.as_str());
            let address = address.map(|s| s.to_string()).unwrap_or_default();
            let ok = frame.is_some() && admit(&address, parent, self.ivars().policy.as_deref());
            if !ok {
                // The host alone, kept in the run's error log for review.
                let host = url::Url::parse(&address).ok();
                eprintln!(
                    "refused {} {}",
                    if parent.is_some() { "frame" } else { "page" },
                    host.as_ref().and_then(url::Url::host_str).unwrap_or("-")
                );
                self.ivars()
                    .refused
                    .set(self.ivars().refused.get().saturating_add(1));
            }
            // Allow, without trying an app link: no other app may be opened.
            done.call((if ok {
                WKNavigationActionPolicy(WKNavigationActionPolicy::Allow.0 + 2)
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }
        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        unsafe fn terminated(&self, _view: &WKWebView) {
            self.ivars().crashed.set(true);
        }
    }
    unsafe impl WKScriptMessageHandlerWithReply for Delegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:replyHandler:))]
        unsafe fn pressed(
            &self,
            _controller: &WKUserContentController,
            _message: &WKScriptMessage,
            reply: &DynBlock<dyn Fn(*mut AnyObject, *mut NSString)>,
        ) {
            self.ivars().rejected.set(true);
            reply.call((std::ptr::null_mut(), std::ptr::null_mut()));
        }
    }
    unsafe impl WKUIDelegate for Delegate {
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        unsafe fn media(
            &self,
            _view: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _kind: WKMediaCaptureType,
            done: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            done.call((WKPermissionDecision::Deny,));
        }
    }
);

fn spin(ms: u64) {
    autoreleasepool(|_| {
        NSRunLoop::mainRunLoop()
            .runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(ms as f64 / 1000.))
    })
}

fn wait<T>(seconds: u64, start: impl FnOnce(Rc<Cell<Option<T>>>)) -> Option<T> {
    let done = Rc::new(Cell::new(None));
    start(done.clone());
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        if let Some(value) = done.take() {
            return Some(value);
        }
        spin(5);
    }
    None
}

fn rule_store(mtm: MainThreadMarker, dir: &Path) -> Retained<WKContentRuleListStore> {
    let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(dir.to_str().unwrap()), true);
    unsafe { WKContentRuleListStore::storeWithURL(Some(&url), mtm) }.unwrap()
}

fn prepare(mtm: MainThreadMarker, dir: &Path, rules: &ContentRules) {
    let ContentRulesPayload::Declarative { encoded, .. } = rules.payload() else {
        panic!("missing rules")
    };
    let text = NSString::from_str(&encoded.load().unwrap());
    println!("RECORD {}", text.length());
    let native = dir.join("native");
    std::fs::create_dir(&native).unwrap();
    let store = rule_store(mtm, &native);
    let start = Instant::now();
    wait(120, |done| {
        let block = RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
            done.set(Some(unsafe { Retained::retain(list) }));
        });
        unsafe {
            store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                Some(&NSString::from_str("seed")),
                Some(&text),
                Some(&block),
            )
        };
    })
    .flatten()
    .expect("native rules");
    println!("NATIVE {}", start.elapsed().as_millis());
    PageScript::write(
        &dir.join("script"),
        &rules.cosmetics().unwrap().scriptlet_program().unwrap(),
    )
    .unwrap();
}

fn look_up(mtm: MainThreadMarker, dir: &Path) -> Retained<WKContentRuleList> {
    let store = rule_store(mtm, &dir.join("native"));
    wait(60, |done| {
        let block = RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
            done.set(Some(unsafe { Retained::retain(list) }));
        });
        unsafe {
            store.lookUpContentRuleListForIdentifier_completionHandler(
                Some(&NSString::from_str("seed")),
                Some(&block),
            )
        };
    })
    .flatten()
    .expect("prepared native rules")
}

struct Tab {
    view: Retained<WKWebView>,
    delegate: Retained<Delegate>,
}

impl Page for Tab {
    fn pump(&self, ms: u64) {
        spin(ms)
    }
    fn rejected(&self) -> bool {
        self.delegate.ivars().rejected.get()
    }
    fn url(&self) -> Option<String> {
        unsafe { self.view.URL() }?
            .absoluteString()
            .map(|s| s.to_string())
    }
    fn eval(&self, expression: &str) -> Value {
        let script = NSString::from_str(&format!(
            "(()=>{{const s=JSON.stringify(({expression}));return s?.length<=131072?s:null}})()"
        ));
        wait(2, |done| {
            let block = RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
                let result = unsafe { value.as_ref() }
                    .and_then(|obj| obj.downcast_ref::<NSString>())
                    .filter(|s| s.length() <= 131072)
                    .and_then(|s| serde_json::from_str(&s.to_string()).ok());
                done.set(Some(result));
            });
            // A measurement must not count as the person's gesture: that
            // would let a page play, open windows or take the clipboard.
            let quiet = sel!(_evaluateJavaScriptWithoutUserGesture:completionHandler:);
            assert!(self.view.respondsToSelector(quiet));
            let _: () = unsafe {
                msg_send![&*self.view,
                    _evaluateJavaScriptWithoutUserGesture: &*script,
                    completionHandler: &*block]
            };
        })
        .flatten()
        .unwrap_or(Value::Null)
    }
    fn picture(&self, path: &Path) -> bool {
        let path = path.to_owned();
        wait(4, |done| {
            let block = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
                let png = unsafe { image.as_ref() }
                    .and_then(|image| unsafe {
                        image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None)
                    })
                    .map(|cg| NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg))
                    .and_then(|bitmap| unsafe {
                        bitmap.representationUsingType_properties(
                            NSBitmapImageFileType::PNG,
                            &NSDictionary::new(),
                        )
                    });
                done.set(Some(
                    png.is_some_and(|p| std::fs::write(&path, p.to_vec()).is_ok()),
                ));
            });
            unsafe {
                let config = WKSnapshotConfiguration::new(self.view.mtm());
                config.setAfterScreenUpdates(false);
                config.setSnapshotWidth(Some(&NSNumber::new_f64(640.)));
                self.view
                    .takeSnapshotWithConfiguration_completionHandler(Some(&config), &block);
            }
        })
        .unwrap_or(false)
    }
}

pub fn run() {
    let run = Run::new();
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    if run.mode == "prepare" {
        prepare(mtm, &run.prepared, run.rules.as_ref().unwrap());
        return;
    }
    let _awake = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        ns_string!("measurement"),
    );
    // Pages must believe they are seen. Their window is ordered in, but far
    // off every screen, fully transparent, behind all others, and can neither
    // be clicked nor take the keyboard.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(-30000., -30000.), NSSize::new(1280., 900.)),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setAlphaValue(0.);
    window.setIgnoresMouseEvents(true);
    window.setHasShadow(false);
    window.setExcludedFromWindowsMenu(true);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::Transient | NSWindowCollectionBehavior::IgnoresCycle,
    );
    window.orderBack(None);
    let scratch = tempfile::tempdir().unwrap();
    let list = (run.mode == "on").then(|| look_up(mtm, &run.prepared));
    let store = unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) };
    page_keys::answer(&store).unwrap();
    let runtime = Runtime::new(mtm, &store, None, Rc::new(Closed));
    let script = PageScript::new(runtime.controller(), true);
    if let Some(rules) = &run.rules {
        let path = run.prepared.join("script");
        assert!(PageScript::holds(
            &path,
            &rules.cosmetics().unwrap().scriptlet_program().unwrap()
        ));
        assert_eq!(
            wait(15, |done| {
                script.set(Some(&path), move |r| done.set(Some(r.is_ok())));
            }),
            Some(true)
        );
    }
    if run.mode == "lite" {
        let root = run.extension(scratch.path());
        zephium_webext::prepare::prepare(
            &root,
            &zephium_webext::prepare::CompatLayer::new(compat::SCRIPT.to_owned())
                .with_permissions(&["nativeMessaging", "activeTab"]),
        )
        .unwrap();
        let spec = ExtensionSpec {
            id: LITE.into(),
            root,
            grants: Grants::Requested,
            external_native_messaging: false,
            native_messaging_grantable: false,
            inspectable: false,
            verify_background_start: true,
        };
        assert_eq!(
            wait(45, |done| runtime
                .load(spec, move |r| done.set(Some(r.is_ok())))),
            Some(true)
        );
        unsafe {
            runtime
                .context(LITE)
                .unwrap()
                .setHasAccessToPrivateData(true)
        };
        assert_eq!(
            wait(30, |done| runtime
                .start_background(LITE, move |r| done.set(Some(r.is_ok())))),
            Some(true)
        );
        spin(2500);
    }
    for (n, (id, address)) in run.visits().enumerate() {
        autoreleasepool(|_| {
            let delegate = Delegate::alloc(mtm).set_ivars(Gate {
                policy: run.rules.clone(),
                refused: Cell::new(0),
                rejected: Cell::new(false),
                crashed: Cell::new(false),
            });
            let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
            let config = unsafe { WKWebViewConfiguration::new(mtm) };
            runtime.configure(&config);
            let view = unsafe {
                config.setWebsiteDataStore(&store);
                config.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::None);
                let content = config.userContentController();
                if let Some(list) = &list {
                    content.addContentRuleList(list);
                }
                for source in run.observers() {
                    let init = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                        WKUserScript::alloc(mtm),
                        &NSString::from_str(source),
                        WKUserScriptInjectionTime::AtDocumentStart,
                        true,
                    );
                    content.addUserScript(&init);
                }
                let apart = WKContentWorld::worldWithName(ns_string!("lab"), mtm);
                content.addScriptMessageHandlerWithReply_contentWorld_name(
                    ProtocolObject::from_ref(&*delegate),
                    &apart,
                    ns_string!("labConsent"),
                );
                content.addUserScript(
                    &WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                        WKUserScript::alloc(mtm),
                        &NSString::from_str(REJECT),
                        WKUserScriptInjectionTime::AtDocumentEnd,
                        false,
                        &apart,
                    ),
                );
                let view = WKWebView::initWithFrame_configuration(
                    WKWebView::alloc(mtm),
                    NSRect::new(NSPoint::default(), NSSize::new(1280., 900.)),
                    &config,
                );
                assert!(view.respondsToSelector(sel!(_setPageMuted:)));
                let _: () = msg_send![&*view,_setPageMuted:1usize];
                view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                if view.respondsToSelector(sel!(_setWindowOcclusionDetectionEnabled:)) {
                    let _: () = msg_send![&*view,_setWindowOcclusionDetectionEnabled:false];
                }
                view
            };
            window.contentView().unwrap().addSubview(&view);
            let number = n as u64 + 1;
            runtime.publish(
                &[WindowSnapshot {
                    id: 1,
                    tabs: vec![TabSnapshot {
                        id: number,
                        title: String::new(),
                        url: Some(address.into()),
                        loading: true,
                        pinned: false,
                    }],
                    active: Some(number),
                    frame: (0., 0., 1280., 900.),
                }],
                Some(1),
            );
            runtime.bind_view(number, Some(&view));
            let tab = Tab { view, delegate };
            let open = |address: &str| {
                let url = NSURL::URLWithString(&NSString::from_str(address)).unwrap();
                unsafe { tab.view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
            };
            if n == 0 {
                control(&run, &tab, open);
                tab.delegate.ivars().rejected.set(false);
            }
            checkpoint(&format!("START {id}"));
            eprintln!("VISIT {id}");
            open(address);
            measure(&run, &tab, &id);
            println!(
                "REFUSED {id} {} {}",
                tab.delegate.ivars().refused.get(),
                u8::from(tab.delegate.ivars().crashed.get())
            );
            unsafe { tab.view.stopLoading() };
            tab.view.removeFromSuperview();
            runtime.bind_view(number, None);
            runtime.publish(&[], None);
        });
    }
}
