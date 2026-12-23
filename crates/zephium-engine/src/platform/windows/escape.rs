//! An Escape a page had no use for leaves the page.
//!
//! WebView2 never returns a key a page left, and pages may send the host
//! nothing, so the page is let have the key and then asked what it did.

use std::cell::RefCell;
use std::rc::Rc;

use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use windows_core::HSTRING;

const SCRIPT: &str = include_str!("../escape.js");
/// Waits longer than a page takes over a key it is being given.
const QUESTION: &str = r#"{"expression":"new Promise((done) => setTimeout(() => done(window.__zephiumEscapeUsed?.() === true), 60))","awaitPromise":true,"returnByValue":true}"#;

/// What every document is given before its own scripts. A frame tells the top
/// document, which alone can be asked.
pub(crate) fn script() -> String {
    format!(
        r#"(() => {{
  let used = -Infinity;
  const mark = "__zephium_escape_";
  const note = (word) => {{ used = word === "used" ? performance.now() : -Infinity; }};
  const top = window.top === window;
  if (top) {{
    addEventListener("message", (event) => {{
      if (event.data !== mark + "used" && event.data !== mark + "key") return;
      event.stopImmediatePropagation();
      note(event.data.slice(mark.length));
    }}, true);
    Object.defineProperty(window, "__zephiumEscapeUsed",
      {{ value: () => performance.now() - used < 500 }});
  }}
  ({SCRIPT})(top ? note : (word) => window.top.postMessage(mark + word, "*"));
}})();"#
    )
}

/// Runs `left` once the page has had the press and done nothing with it.
pub(super) fn ask(core: &ICoreWebView2, left: impl FnOnce() + 'static) {
    let left = Rc::new(RefCell::new(Some(left)));
    let handler =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, response| {
            let used = result.is_ok() && answered_used(&response);
            if let Some(left) = left.borrow_mut().take().filter(|_| !used) {
                left();
            }
            Ok(())
        }));
    // SAFETY: the STA-owned core and immutable argument buffers.
    let _ = unsafe {
        core.CallDevToolsProtocolMethod(
            &HSTRING::from("Runtime.evaluate"),
            &HSTRING::from(QUESTION),
            &handler,
        )
    };
}

fn answered_used(response: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(response)
        .is_ok_and(|answer| answer.pointer("/result/value") == Some(&true.into()))
}
