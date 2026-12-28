//! An Escape a page had no use for leaves the page.
//!
//! WebKit hands such a key back as `cancelOperation:`, never as a key press.
//! A page that used it without refusing it, by shutting a dialog say, gets the
//! same, so the page is asked too, from a world its own scripts cannot reach.

use std::cell::Cell;
use std::panic::AssertUnwindSafe;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{define_class, msg_send, MainThreadOnly};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindow};
use objc2_foundation::{
    MainThreadMarker, NSError, NSObjectProtocol, NSPoint, NSProcessInfo, NSString,
};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebView,
};

const NAME: &str = "zephiumEscape";
const SCRIPT: &str = include_str!("../escape.js");
/// The virtual key of Escape.
const ESCAPE: u16 = 0x35;

thread_local! {
    /// Whether the page used the press that is being handled now.
    static USED: Cell<bool> = const { Cell::new(false) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZephiumEscapeHandler"]
    struct Handler;
    unsafe impl NSObjectProtocol for Handler {}
    unsafe impl WKScriptMessageHandler for Handler {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn receive(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: WebKit supplies a live message on the main thread.
            let body = unsafe { message.body() };
            if let Ok(word) = body.downcast::<NSString>() {
                USED.set(word.to_string() == "used");
            }
        }
    }
);

/// Lets the page say what it did with Escape.
pub(crate) fn install(page: &WKWebView) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let name = NSString::from_str(NAME);
    // SAFETY: a live view, on the thread it belongs to.
    let (world, controller) = unsafe {
        (
            WKContentWorld::worldWithName(&name, mtm),
            page.configuration().userContentController(),
        )
    };
    let handler = Handler::alloc(mtm).set_ivars(());
    // SAFETY: freshly allocated, and it has no state.
    let handler: Retained<Handler> = unsafe { msg_send![super(handler), init] };
    let source = NSString::from_str(&format!(
        "({SCRIPT})((word) => window.webkit.messageHandlers.{NAME}.postMessage(word));"
    ));
    // A popup shares its opener's controller, which has both already. WebKit
    // refuses the second handler, and the script is then not added again.
    let _ = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
        controller.addScriptMessageHandler_contentWorld_name(
            ProtocolObject::from_ref(&*handler),
            &world,
            &name,
        );
        controller.addUserScript(
            &WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &source,
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
                &world,
            ),
        );
    }));
}

/// A press came back to the stage of a page. Unless the page used it, the
/// window hears it as any other Escape.
pub(super) fn came_back(stage: &NSView) {
    let Some(window) = stage.window() else {
        return;
    };
    let held = window
        .firstResponder()
        .and_then(|held| held.downcast::<NSView>().ok())
        .filter(|held| held.isDescendantOf(stage));
    let Some((mtm, page)) = MainThreadMarker::new().zip(held.and_then(page_of)) else {
        return;
    };
    // Older systems hand the key back before the page's word about it has
    // arrived. Whatever the page said earlier is here once it answers this.
    let answered = RcBlock::new(move |_: *mut AnyObject, _: *mut NSError| {
        if !USED.replace(false) {
            press(&window);
        }
    });
    // SAFETY: a live view and a block that copies what it needs, both on the
    // main thread, where WebKit also calls it.
    unsafe {
        let world = WKContentWorld::worldWithName(&NSString::from_str(NAME), mtm);
        page.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            &NSString::from_str("0"),
            None,
            &world,
            Some(&answered),
        );
    }
}

/// The page a view of it belongs to.
fn page_of(mut view: Retained<NSView>) -> Option<Retained<WKWebView>> {
    loop {
        view = match view.downcast::<WKWebView>() {
            Ok(page) => return Some(page),
            // SAFETY: the view above it, on the main thread.
            Err(view) => unsafe { view.superview() }?,
        };
    }
}

fn press(window: &NSWindow) {
    let text = NSString::from_str("\u{1b}");
    let press = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::ZERO,
            NSEventModifierFlags::empty(),
            NSProcessInfo::processInfo().systemUptime(),
            window.windowNumber(),
            None,
            &text,
            &text,
            false,
            ESCAPE,
        );
    if let Some(press) = press {
        // Straight to the window: the page has had its turn.
        window.keyDown(&press);
    }
}
