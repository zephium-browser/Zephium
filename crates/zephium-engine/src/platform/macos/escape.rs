//! An Escape a page had no use for leaves the page.
//!
//! WebKit hands such a key back as `cancelOperation:`, never as a key press.
//! A page that used it without refusing it, by shutting a dialog say, gets the
//! same, so the page is asked too, from a world its own scripts cannot reach.

use std::cell::Cell;
use std::panic::AssertUnwindSafe;

use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{define_class, msg_send, MainThreadOnly};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSView};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSPoint, NSProcessInfo, NSString};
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
    if USED.replace(false) {
        return;
    }
    let Some(window) = stage.window() else {
        return;
    };
    let from_page = window
        .firstResponder()
        .and_then(|held| held.downcast::<NSView>().ok())
        .is_some_and(|held| held.isDescendantOf(stage));
    let Some(mtm) = MainThreadMarker::new().filter(|_| from_page) else {
        return;
    };
    let window = MainThreadBound::new(window, mtm);
    // WebKit is still in the middle of the press.
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let window = window.get(mtm);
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
    });
}
