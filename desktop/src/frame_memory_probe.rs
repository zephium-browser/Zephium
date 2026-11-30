//! Local measurement of the bundled Home QA frame, driven over inherited pipes.
use std::io::{Read, Write};

use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyObject, Sel},
    sel, MainThreadMarker,
};
use objc2_foundation::{NSError, NSString};
use objc2_web_kit::{WKContentWorld, WKWebView};
use tauri::{Manager, WebviewWindow};

const SCENARIO: &str = include_str!("../../scripts/qualification/frame-memory/scenario.js");
const HEAP: &str = include_str!("../../scripts/qualification/frame-memory/heap.js");

fn enabled(identity: &str, window: &str, requested: Option<&str>) -> bool {
    identity == "app.zephium.home-qa" && window == "main" && requested == Some("1")
}

pub(crate) fn start(window: &WebviewWindow) {
    if !enabled(
        &window.app_handle().config().identifier,
        window.label(),
        std::env::var("ZEPHIUM_FRAME_MEMORY").ok().as_deref(),
    ) {
        return;
    }
    let window = window.clone();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut command = [0];
        while input.read_exact(&mut command).is_ok() {
            if !window
                .url()
                .is_ok_and(|url| url.as_str() == "tauri://localhost/browser.html")
            {
                reply(0, "null");
                continue;
            }
            if command[0] == 0
                && window
                    .set_size(tauri::LogicalSize::new(1440., 900.))
                    .is_err()
            {
                reply(0, "null");
                continue;
            }
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            let step = command[0];
            if window
                .with_webview(move |platform| {
                    // Tauri lends the main window's live WKWebView on the main thread.
                    let view: &WKWebView = unsafe { &*platform.inner().cast() };
                    let has_pid: bool =
                        unsafe { msg_send![view, respondsToSelector: sel!(_webProcessIdentifier)] };
                    if !has_pid {
                        return;
                    }
                    let pid: i32 = unsafe { msg_send![view, _webProcessIdentifier] };
                    let Some(mtm) = MainThreadMarker::new() else {
                        return;
                    };
                    if step == 254 {
                        let Some(inspector) = inspector_for(view, sel!(connect)) else {
                            return;
                        };
                        let _: () = unsafe { msg_send![&*inspector, connect] };
                        let _ = send.send((pid, "true".into()));
                        return;
                    }
                    let inspection: Option<Retained<WKWebView>>;
                    let (target, script) = match step {
                        255 => {
                            let Some(inspector) = inspector_for(view, sel!(inspectorWebView))
                            else {
                                return;
                            };
                            inspection = unsafe { msg_send![&*inspector, inspectorWebView] };
                            let Some(target) = inspection.as_deref() else {
                                return;
                            };
                            (target, HEAP.to_owned())
                        }
                        0..=53 => (view, format!("const step = {step};\n{SCENARIO}")),
                        _ => return,
                    };
                    let done =
                        block2::RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
                            let text = unsafe { value.as_ref() }
                                .and_then(|item| item.downcast_ref::<NSString>());
                            let _ = send.send((pid, payload(text, error.is_null())));
                        });
                    unsafe {
                        target
                            .callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                                &NSString::from_str(&script),
                                None,
                                None,
                                &WKContentWorld::pageWorld(mtm),
                                Some(&done),
                            );
                    }
                })
                .is_err()
            {
                break;
            }
            let Ok((pid, result)) = receive.recv_timeout(std::time::Duration::from_secs(125))
            else {
                reply(0, "null");
                continue;
            };
            reply(pid, &result);
        }
        window.app_handle().exit(0);
    });
}

fn inspector_for(view: &WKWebView, action: Sel) -> Option<Retained<AnyObject>> {
    let available: bool = unsafe { msg_send![view, respondsToSelector: sel!(_inspector)] };
    if !available {
        return None;
    }
    let inspector: Option<Retained<AnyObject>> = unsafe { msg_send![view, _inspector] };
    inspector.filter(|object| unsafe { msg_send![&**object, respondsToSelector: action] })
}

fn payload(value: Option<&NSString>, success: bool) -> String {
    value
        .filter(|text| success && text.length() <= 4096)
        .map_or_else(|| "null".into(), ToString::to_string)
}

fn reply(pid: i32, value: &str) {
    let _ = writeln!(std::io::stdout().lock(), "FRAME_MEMORY {pid} {value}");
}

#[cfg(test)]
mod tests {
    use super::{enabled, payload};
    use objc2_foundation::NSString;

    #[test]
    fn only_a_bounded_success_is_returned_over_the_probe_pipe() {
        let limit = "x".repeat(4096);
        let text = NSString::from_str(&limit);
        assert_eq!(payload(Some(&text), true), limit);
        assert_eq!(payload(Some(&text), false), "null");
        assert_eq!(payload(None, true), "null");
        let oversized = NSString::from_str(&(limit + "x"));
        assert_eq!(payload(Some(&oversized), true), "null");
    }

    #[test]
    fn only_the_opted_in_home_qa_main_window_reads_probe_commands() {
        let qa = "app.zephium.home-qa";
        assert!(enabled(qa, "main", Some("1")));
        for (identity, label, request) in [
            ("app.zephium", "main", Some("1")),
            (qa, "main", None),
            (qa, "main", Some("true")),
            (qa, "panel", Some("1")),
        ] {
            assert!(!enabled(identity, label, request));
        }
    }
}
