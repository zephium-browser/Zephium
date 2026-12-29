//! The browser the questions open their pages in: no window on the screen,
//! nothing kept, and stores that answer for their own keys.
use super::*;
use objc2::{rc::autoreleasepool, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    ns_string, NSBundle, NSDate, NSPoint, NSProcessInfo, NSRect, NSRunLoop, NSSize, NSString,
};
use raw_window_handle::{AppKitWindowHandle, RawWindowHandle};
use std::ptr::NonNull;
use zephium_core::{
    blocker::{ContentPolicyGeneration, ContentRuleDigest, ContentRules},
    ids::ProfileId,
    ports::engine::{
        ContentRuleSettlement, Engine, EngineEvent, NativeDispatch, UserContent,
        UserContentGeneration,
    },
};
use zephium_engine::{page_reader::PageReaderPolicy, InitialUserContent};

fn floor() -> Option<zephium_core::runtime_security::RuntimeSecurityAdvisories> {
    let os = NSProcessInfo::processInfo().operatingSystemVersion();
    let version = format!(
        "{}.{}.{}",
        os.majorVersion, os.minorVersion, os.patchVersion
    );
    let browser = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))?;
    // SAFETY: this is the system browser framework's loaded class.
    let kit = unsafe { NSBundle::bundleForClass(objc2::class!(WKWebView)) };
    let info = |bundle: &NSBundle, key: &NSString| {
        let value = bundle.infoDictionary()?.objectForKey(key)?;
        Some(value.downcast::<NSString>().ok()?.to_string())
    };
    zephium_core::macos::assess_runtime(
        &version,
        &info(&browser, ns_string!("CFBundleShortVersionString"))?,
        &info(&browser, ns_string!("CFBundleVersion"))?,
        &info(&kit, ns_string!("CFBundleVersion"))?,
        jiff::Timestamp::now().as_second() as u64,
    )
    .ok()
}

/// The test that has this process to itself.
const ALONE: &str = "ASKED_ALONE";

/// Tests have no main thread, and pages need it. So a test that opens pages
/// starts this program again, which runs it before anything else.
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static FIRST: extern "C" fn() = {
    extern "C" fn first() {
        match std::env::var(ALONE).as_deref() {
            Ok("questions") => questions(),
            Ok("beside") => beside(),
            Ok("pages") => pages(),
            _ => return,
        }
        std::process::exit(0);
    }
    first
};

pub(super) fn alone(test: &str) {
    let mut again = std::process::Command::new(std::env::current_exe().unwrap());
    assert!(again.env(ALONE, test).status().unwrap().success());
}

pub(super) struct Pages {
    pub engine: Arc<WebviewEngine>,
    pub partition: Partition,
    pub native: crate::door::Native,
}

/// Gives `ask` a browser, and the browser this thread until `ask` is done.
pub(super) fn with<F: Future<Output = ()> + Send + 'static>(
    runtime: &tokio::runtime::Runtime,
    ask: impl FnOnce(Arc<Pages>) -> F,
) {
    let here = MainThreadMarker::new().unwrap();
    let _ = NSApplication::sharedApplication(here)
        .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let _enter = runtime.enter();
    let root = tempfile::tempdir().unwrap();
    // SAFETY: this is the main thread. The window outlives the browser and is
    // never shown.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(here),
            NSRect::new(NSPoint::new(0., 0.), NSSize::new(1280., 900.)),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    let view = window.contentView().unwrap();
    let handle = RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::from(&*view).cast()));
    let (tx, rx) = std::sync::mpsc::channel();
    let (settled, mut ready) = mpsc::unbounded_channel();
    let content = UserContent {
        scripts: vec![],
        styles: vec![],
    };
    let mut engine = zephium_engine::install(
        handle,
        Arc::new(move |job| tx.send(job).is_ok()),
        root.path().to_owned(),
        floor().unwrap(),
        InitialUserContent::new(UserContentGeneration::new(1).unwrap(), content),
        move |event| {
            if let EngineEvent::ContentRulesSettled {
                profile,
                settlement: ContentRuleSettlement::Applied { .. },
                ..
            } = event
            {
                let _ = settled.send(profile);
            }
        },
        |_| std::process::abort(),
    )
    .unwrap();
    let native = crate::door::Native::new(&mut engine, Default::default());
    let engine = Arc::new(engine);
    engine.set_page_reader(Some(PageReaderPolicy {
        sensitive: Arc::new(crate::cards::sensitive_page),
        human_input: Arc::new(|_| {}),
    }));
    let owner = ProfileId::generate();
    let partition = engine.public_card_partition(owner, None, None).unwrap();
    let rules = engine.install_content_rules(
        partition.profile(),
        ContentPolicyGeneration::new(1).unwrap(),
        ContentRules::allow_all(ContentRuleDigest::from_bytes([0; 32])),
    );
    assert_eq!(rules, NativeDispatch::Scheduled);
    let pages = Arc::new(Pages {
        engine: engine.clone(),
        partition,
        native,
    });
    let ask = ask(pages);
    let work = runtime.spawn(async move {
        while ready.recv().await != Some(partition.profile()) {}
        ask.await;
        engine.set_page_reader(None);
        let (done, gone) = oneshot::channel();
        engine.shutdown(Box::new(move |clean| {
            let _ = done.send(clean);
        }));
        assert_eq!(gone.await, Ok(true));
    });
    while !work.is_finished() {
        autoreleasepool(|_| {
            for job in rx.try_iter().take(128) {
                job();
            }
            NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.002));
        });
    }
    runtime.block_on(work).unwrap();
}
