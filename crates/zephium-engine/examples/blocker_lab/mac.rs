use super::common::*;
use block2::{DynBlock, RcBlock};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{
    define_class, msg_send, sel, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBitmapImageFileType, NSBitmapImageRep, NSImage,
};
use objc2_foundation::{
    NSDate, NSDictionary, NSError, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRunLoop, NSSize,
    NSString, NSURLRequest, NSURL,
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
}
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Gate]
    struct Delegate;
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
            let top = view.url().unwrap_or_default();
            let parent = frame
                .as_ref()
                .filter(|f| !unsafe { f.isMainFrame() })
                .map(|_| top.as_str());
            let ok = frame.is_some()
                && address
                    .is_some_and(|s| admit(&s.to_string(), parent, self.ivars().policy.as_deref()));
            if !ok {
                self.ivars()
                    .refused
                    .set(self.ivars().refused.get().saturating_add(1));
            }
            done.call((if ok {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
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

fn native(mtm: MainThreadMarker, dir: &Path, rules: &ContentRules) -> Retained<WKContentRuleList> {
    let ContentRulesPayload::Declarative { encoded, .. } = rules.payload() else {
        panic!("missing rules")
    };
    let text = NSString::from_str(&encoded.load().unwrap());
    let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(dir.to_str().unwrap()), true);
    let store = unsafe { WKContentRuleListStore::storeWithURL(Some(&url), mtm) }.unwrap();
    let start = Instant::now();
    let list = wait(60, |done| {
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
    list
}

impl Page for WKWebView {
    fn pump(&self, ms: u64) {
        spin(ms)
    }
    fn url(&self) -> Option<String> {
        unsafe { self.URL() }?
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
            unsafe { self.evaluateJavaScript_completionHandler(&script, Some(&block)) };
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
                let config = WKSnapshotConfiguration::new(self.mtm());
                config.setAfterScreenUpdates(false);
                self.takeSnapshotWithConfiguration_completionHandler(Some(&config), &block);
            }
        })
        .unwrap_or(false)
    }
}

pub fn run() {
    let run = Run::new();
    if std::env::var_os("LAB_COMPILE_ONLY").is_some() {
        return;
    }
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let scratch = tempfile::tempdir().unwrap();
    let list = run.rules.as_ref().map(|r| native(mtm, scratch.path(), r));
    let store = unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) };
    let runtime = Runtime::new(mtm, &store, None, Rc::new(Closed));
    let script = PageScript::new(runtime.controller(), true);
    if let Some(rules) = &run.rules {
        let path = scratch.path().join("script");
        PageScript::write(
            &path,
            &rules.cosmetics().unwrap().scriptlet_program().unwrap(),
        )
        .unwrap();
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
                for source in [STYLE, OBSERVE] {
                    let init = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                        WKUserScript::alloc(mtm),
                        &NSString::from_str(source),
                        WKUserScriptInjectionTime::AtDocumentStart,
                        true,
                    );
                    content.addUserScript(&init);
                }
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
            let tab = n as u64 + 1;
            runtime.publish(
                &[WindowSnapshot {
                    id: 1,
                    tabs: vec![TabSnapshot {
                        id: tab,
                        title: String::new(),
                        url: Some(address.into()),
                        loading: true,
                        pinned: false,
                    }],
                    active: Some(tab),
                    frame: (0., 0., 1280., 900.),
                }],
                Some(1),
            );
            runtime.bind_view(tab, Some(&view));
            if n == 0 {
                control(&run, &*view, |address| {
                    let url = NSURL::URLWithString(&NSString::from_str(address)).unwrap();
                    unsafe { view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
                });
            }
            let url = NSURL::URLWithString(&NSString::from_str(address)).unwrap();
            checkpoint(&format!("START {id}"));
            unsafe { view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
            measure(&run, &*view, id);
            println!("REFUSED {id} {}", delegate.ivars().refused.get());
            unsafe { view.stopLoading() };
            runtime.bind_view(tab, None);
            runtime.publish(&[], None);
        });
    }
}
