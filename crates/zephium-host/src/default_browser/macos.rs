//! LaunchServices owns the default browser. Asking changes nothing by itself:
//! macOS shows its own confirmation, and the answer is read back afterwards.

use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{ns_string, NSBundle, NSError, NSURL};

/// The running bundle, or None outside an installed `.app` (a development
/// binary cannot be registered with LaunchServices).
fn own_bundle() -> Option<Retained<NSURL>> {
    let url = NSBundle::mainBundle().bundleURL();
    url.path()
        .is_some_and(|path| path.to_string().ends_with(".app"))
        .then_some(url)
}

fn same_file(a: &NSURL, b: &NSURL) -> bool {
    let canonical = |url: &NSURL| {
        url.URLByResolvingSymlinksInPath()
            .and_then(|url| url.path())
    };
    match (canonical(a), canonical(b)) {
        (Some(a), Some(b)) => a.to_string() == b.to_string(),
        _ => false,
    }
}

pub fn can_request() -> bool {
    own_bundle().is_some()
}

pub fn is_default() -> bool {
    let Some(own) = own_bundle() else {
        return false;
    };
    let workspace = NSWorkspace::sharedWorkspace();
    ["http://example.com", "https://example.com"]
        .iter()
        .all(|probe| {
            NSURL::URLWithString(&objc2_foundation::NSString::from_str(probe))
                .and_then(|probe| workspace.URLForApplicationToOpenURL(&probe))
                .is_some_and(|handler| same_file(&handler, &own))
        })
}

/// Asks for both web schemes. `done` runs once macOS has its answer, on a
/// thread of its choosing; it runs exactly once even when nothing was asked.
pub fn request(done: Box<dyn FnOnce() + Send>) {
    let Some(own) = own_bundle() else {
        done();
        return;
    };
    let workspace = NSWorkspace::sharedWorkspace();
    let done = Arc::new(Mutex::new(Some(done)));
    let https_done = Arc::clone(&done);
    let https_own = own.clone();
    let https = RcBlock::new(move |_error: *mut NSError| finish(&https_done));
    // http carries the consent prompt and makes Zephium the default web
    // browser; https is set after it so both schemes agree.
    let http = RcBlock::new(move |error: *mut NSError| {
        after_http(error.is_null(), &done, || {
            NSWorkspace::sharedWorkspace()
                .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                    &https_own,
                    ns_string!("https"),
                    Some(&https),
                );
        });
    });
    workspace.setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
        &own,
        ns_string!("http"),
        Some(&http),
    );
}

type Completion = Mutex<Option<Box<dyn FnOnce() + Send>>>;

/// A refused http request ends the asking: going on to https would put the
/// prompt the person just declined in front of them a second time.
fn after_http(accepted: bool, done: &Completion, request_https: impl FnOnce()) {
    if accepted {
        request_https();
    } else {
        finish(done);
    }
}

fn finish(done: &Completion) {
    let callback = done.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(callback) = callback {
        callback();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn refusing_http_finishes_without_asking_for_https() {
        let (tx, rx) = mpsc::channel();
        let done: Completion = Mutex::new(Some(Box::new(move || tx.send(()).unwrap())));
        after_http(false, &done, || panic!("asked again after a refusal"));
        rx.try_recv().unwrap();
        finish(&done);
        assert!(rx.try_recv().is_err());
    }
}
