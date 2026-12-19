//! A picture of what a page shows, to lie over it while it is laid out anew.

use std::{cell::RefCell, panic::AssertUnwindSafe, time::Duration};

use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use objc2::{msg_send, rc::Retained, runtime::AnyObject};
use objc2_app_kit::NSImage;
use objc2_core_graphics::CGImage;
use objc2_foundation::{MainThreadMarker, NSError};
use objc2_web_kit::{WKSnapshotConfiguration, WKWebView};

/// How long a page has to present where WebKit can't say that it did.
const UNKNOWN: Duration = Duration::from_millis(100);

pub struct Still(MainThreadBound<Retained<CGImage>>);

impl Still {
    /// What a layer takes as its contents. Nothing off the main thread.
    pub fn contents(&self) -> Option<&AnyObject> {
        let image: &CGImage = self.0.get(MainThreadMarker::new()?);
        // SAFETY: a CGImage is a Core Foundation object, and those are objects.
        Some(unsafe { &*std::ptr::from_ref(image).cast::<AnyObject>() })
    }

    /// How many points of the screen it is wide and high.
    pub fn size(&self) -> (f64, f64) {
        let image = MainThreadMarker::new().map(|mtm| &**self.0.get(mtm));
        (CGImage::width(image) as f64, CGImage::height(image) as f64)
    }
}

pub(crate) fn take(page: &WKWebView, done: Box<dyn FnOnce(Option<Still>) + Send>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return done(None);
    };
    // SAFETY: WebKit objects are made and set up on the main thread. With no
    // width given, WebKit draws the page at the window's own resolution.
    let configuration = unsafe { WKSnapshotConfiguration::new(mtm) };
    unsafe {
        configuration.setRect(page.bounds());
        configuration.setAfterScreenUpdates(false);
    }
    let pending = RefCell::new(Some(done));
    let answer = block2::RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
        let Some(done) = pending.borrow_mut().take() else {
            return;
        };
        let image = (!image.is_null() && error.is_null())
            .then(|| {
                objc2::exception::catch(AssertUnwindSafe(|| {
                    // SAFETY: the image lives as long as this call, and AppKit
                    // takes no rectangle for the whole of it.
                    unsafe {
                        (*image).CGImageForProposedRect_context_hints(
                            std::ptr::null_mut(),
                            None,
                            None,
                        )
                    }
                }))
                .ok()
                .flatten()
            })
            .flatten();
        done(image.map(|image| Still(MainThreadBound::new(image, mtm))));
    });
    // SAFETY: WebKit copies the block and answers once on the main thread.
    let _ = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
        page.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &answer);
    }));
}

/// Calls `done` once the page has presented everything asked of it so far.
pub(crate) fn after_presented(page: &WKWebView, done: Box<dyn FnOnce() + Send>) {
    // SAFETY: a main-thread call to a view that is alive. The private call is
    // made only where it exists; WebKit copies the block and runs it once.
    let answers: bool = unsafe {
        msg_send![page, respondsToSelector: objc2::sel!(_doAfterNextPresentationUpdate:)]
    };
    if answers {
        let pending = RefCell::new(Some(done));
        let block = block2::RcBlock::new(move || {
            if let Some(done) = pending.borrow_mut().take() {
                done();
            }
        });
        let _: () = unsafe { msg_send![page, _doAfterNextPresentationUpdate: &*block] };
    } else if let Ok(when) = DispatchTime::try_from(UNKNOWN) {
        let _ = DispatchQueue::main().after(when, done);
    }
}
