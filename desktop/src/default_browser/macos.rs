//! LaunchServices owns the default browser. Asking changes nothing by itself:
//! macOS shows its own confirmation, and the answer is read back afterwards.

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

pub(crate) fn can_request() -> bool {
    own_bundle().is_some()
}

pub(crate) fn is_default() -> bool {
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
pub(crate) fn request(done: Box<dyn FnOnce() + Send>) {
    let Some(own) = own_bundle() else {
        done();
        return;
    };
    let workspace = NSWorkspace::sharedWorkspace();
    let done = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
    let https_done = std::sync::Arc::clone(&done);
    let https_own = own.clone();
    let https = RcBlock::new(move |_error: *mut NSError| finish(&https_done));
    // http carries the consent prompt and makes Zephium the default web
    // browser; https is set after it so both schemes agree.
    let http = RcBlock::new(move |error: *mut NSError| {
        if !succeeded(error) {
            finish(&done);
            return;
        }
        NSWorkspace::sharedWorkspace()
            .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                &https_own,
                ns_string!("https"),
                Some(&https),
            );
    });
    workspace.setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
        &own,
        ns_string!("http"),
        Some(&http),
    );
}

/// Whether macOS's answer to a scheme request lets the next one follow. A
/// person who keeps the current browser answers with an error, and https must
/// not be taken silently after http was refused.
fn succeeded(error: *mut NSError) -> bool {
    error.is_null()
}

/// Runs the request's answer once, whichever completion arrives first.
fn finish(done: &std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>) {
    if let Some(done) = done.lock().ok().and_then(|mut slot| slot.take()) {
        done();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_http_request_does_not_take_https() {
        assert!(succeeded(std::ptr::null_mut()));
        // Only the pointer's nullness is read, so a dangling one is never
        // dereferenced.
        assert!(!succeeded(std::ptr::NonNull::<NSError>::dangling().as_ptr()));
    }
}
