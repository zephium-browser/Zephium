//! A bounded visual handoff, independent of navigation/security admission.
//! The native cover never changes website styles.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use std::panic::AssertUnwindSafe;

use dispatch2::MainThreadBound;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::AnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSImageCompressionFactor};
use objc2_core_graphics::CGImage;
use objc2_foundation::{
    MainThreadMarker, NSData, NSDictionary, NSError, NSNumber, NSSize, NSString,
};
use objc2_web_kit::{WKContentWorld, WKSnapshotConfiguration};
use wry::WebViewExtMacOS;
use zephium_core::ids::ItemId;

use super::{ContentPolicyTimeout, ContentStage};

/// Longer than this no side of a cover is.
const MAX_SIDE: usize = 480;

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);
// Animation frames fire on a blank canvas; the cover holds until the page
// has painted content (or the bound passes) so no empty white frame shows.
// The bound covers most sites' first paint after commit: lifting sooner
// shows the engine's empty white page, which reads as a flash.
const MAX_COVER_TIME: Duration = Duration::from_millis(1200);
const FIRST_FRAME: &str = "await new Promise(resolve => { const settle = () => requestAnimationFrame(() => resolve()); try { if (performance.getEntriesByName('first-contentful-paint').length) return settle(); const observer = new PerformanceObserver(list => { if (list.getEntriesByName('first-contentful-paint').length) { observer.disconnect(); settle(); } }); observer.observe({type: 'paint', buffered: true}); } catch (_) { requestAnimationFrame(settle); } }); return true;";
const MAX_SNAPSHOT_BYTES: usize = 2 * 1024 * 1024;
const SNAPSHOT_QUALITY: f64 = 0.7;

/// The last frame of a page, JPEG-compressed and downsampled for sleeping tabs.
/// Volatile: never written to disk or IPC, and painted only over the same
/// page while it reloads or repaints, at the size it was taken.
pub(crate) struct PageSnapshot {
    data: Retained<NSData>,
    size: NSSize,
    scale: f64,
}

impl PageSnapshot {
    pub(crate) fn bytes(&self) -> usize {
        self.data.len()
    }

    /// A frame drawn at another size or backing scale would scale or crop
    /// the page.
    pub(crate) fn fits(&self, size: NSSize, scale: Option<f64>) -> bool {
        same_frame((self.size, self.scale), size, scale)
    }

    /// Returns false when no completion will be delivered.
    pub(crate) fn capture(view: &wry::WebView, done: impl FnOnce(Option<Self>) + 'static) -> bool {
        Self::capture_at(&view.webview(), true, done)
    }

    /// As `capture`, for a page the caller holds as its WebKit view.
    pub(crate) fn capture_page(
        page: &objc2_web_kit::WKWebView,
        done: impl FnOnce(Option<Self>) + 'static,
    ) -> bool {
        Self::capture_at(page, false, done)
    }

    fn capture_at(
        page: &objc2_web_kit::WKWebView,
        bounded: bool,
        done: impl FnOnce(Option<Self>) + 'static,
    ) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        let bounds = page.bounds();
        if !(bounds.size.width >= 2.0 && bounds.size.height >= 2.0) {
            return false;
        }
        let size = bounds.size;
        // SAFETY: main-thread WebKit object creation and configuration. With
        // no snapshot width, WebKit draws the rect at the backing scale.
        let configuration = unsafe { WKSnapshotConfiguration::new(mtm) };
        unsafe {
            configuration.setRect(bounds);
            configuration.setAfterScreenUpdates(false);
        }
        let mut capture_scale = None;
        if bounded {
            let scale = page.window().map_or(1.0, |w| w.backingScaleFactor());
            let Some(width) = super::tab_preview::snapshot_width(size, scale, MAX_SIDE) else {
                return false;
            };
            unsafe { configuration.setSnapshotWidth(Some(&NSNumber::new_f64(width))) };
            capture_scale = Some(scale);
        }
        let pending = RefCell::new(Some(done));
        let callback = block2::RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
            let Some(done) = pending.borrow_mut().take() else {
                return;
            };
            let snapshot = (!image.is_null() && error.is_null())
                .then(|| {
                    objc2::exception::catch(AssertUnwindSafe(|| {
                        // SAFETY: WebKit keeps a non-null image valid for the callback.
                        encode(unsafe { &*image }, size, capture_scale)
                    }))
                    .ok()
                    .flatten()
                })
                .flatten();
            done(snapshot);
        });
        // SAFETY: WebKit copies the block and replies once on the main thread.
        objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            page.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &callback);
        }))
        .is_ok()
    }

    pub(crate) fn image(&self) -> Option<Retained<CGImage>> {
        let rep = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &self.data)?;
        rep.CGImage()
    }
}

/// Equal only when the frame would land on the same device pixels.
fn same_frame(taken: (NSSize, f64), size: NSSize, scale: Option<f64>) -> bool {
    let pixels =
        |size: NSSize, scale: f64| ((size.width * scale).round(), (size.height * scale).round());
    scale.is_some_and(|scale| {
        (taken.1 - scale).abs() < 0.01 && pixels(taken.0, taken.1) == pixels(size, scale)
    })
}

fn encode(image: &NSImage, size: NSSize, capture_scale: Option<f64>) -> Option<PageSnapshot> {
    // SAFETY: AppKit accepts a null proposed rectangle; nothing is retained.
    let cg =
        unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    if capture_scale.is_some()
        && CGImage::width(Some(&cg)).max(CGImage::height(Some(&cg))) > MAX_SIDE
    {
        return None;
    }
    let scale = capture_scale.unwrap_or_else(|| CGImage::width(Some(&cg)) as f64 / size.width);
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg);
    let quality = NSNumber::new_f64(SNAPSHOT_QUALITY);
    // SAFETY: the key is an immutable AppKit constant.
    let properties = NSDictionary::from_slices(
        &[unsafe { NSImageCompressionFactor }],
        &[&*quality as &AnyObject],
    );
    let data = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::JPEG, &properties)
    }?;
    (!data.is_empty()
        && data.len()
            <= if capture_scale.is_some() {
                80 * 1024
            } else {
                MAX_SNAPSHOT_BYTES
            })
    .then_some(PageSnapshot { data, size, scale })
}

pub(super) fn draw_restore(
    view: &objc2_app_kit::NSView,
    restore: &zephium_core::ports::engine::TabRestoreCover,
) {
    use objc2::MainThreadOnly;
    use objc2_app_kit::{
        NSAutoresizingMaskOptions as Mask, NSColor, NSImageScaling, NSImageView, NSTextField,
    };
    use objc2_core_foundation::CFData;
    use objc2_core_graphics::{
        CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImageAlphaInfo,
    };
    use objc2_foundation::{NSPoint, NSRect};
    let mtm = view.mtm();
    let bounds = view.bounds();
    if let Some(image) = restore
        .preview
        .as_ref()
        .and_then(|bytes| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes)))
    {
        let picture = NSImageView::initWithFrame(NSImageView::alloc(mtm), bounds);
        picture.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        picture.setImage(Some(&image));
        picture.setAutoresizingMask(Mask::ViewWidthSizable | Mask::ViewHeightSizable);
        view.addSubview(&picture);
        return;
    }
    let cx = bounds.size.width / 2.0;
    let cy = bounds.size.height / 2.0;
    let centered =
        Mask::ViewMinXMargin | Mask::ViewMaxXMargin | Mask::ViewMinYMargin | Mask::ViewMaxYMargin;
    let icon = restore
        .favicon
        .as_deref()
        .and_then(zephium_core::icon::validated_rgba32)
        .and_then(|bytes| {
            let provider = CGDataProvider::with_cf_data(Some(&CFData::from_bytes(bytes)))?;
            let space = CGColorSpace::new_device_rgb()?;
            unsafe {
                CGImage::new(
                    32,
                    32,
                    8,
                    32,
                    128,
                    Some(&space),
                    CGBitmapInfo(CGImageAlphaInfo::Last.0),
                    Some(&provider),
                    std::ptr::null(),
                    false,
                    CGColorRenderingIntent::RenderingIntentDefault,
                )
            }
        });
    let has_icon = icon.is_some();
    if let Some(cg) = icon {
        let size = NSSize::new(32.0, 32.0);
        let image = NSImage::initWithCGImage_size(NSImage::alloc(), &cg, size);
        let mark = NSImageView::initWithFrame(
            NSImageView::alloc(mtm),
            NSRect::new(NSPoint::new(cx - 16.0, cy - 5.0), size),
        );
        mark.setImage(Some(&image));
        mark.setAutoresizingMask(centered);
        view.addSubview(&mark);
    }
    let label = NSTextField::labelWithString(&NSString::from_str(&restore.title), mtm);
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
    label.sizeToFit();
    let mut size = label.frame().size;
    size.width = size.width.min((bounds.size.width - 32.0).max(0.0));
    let y = if has_icon {
        cy - 12.0 - size.height
    } else {
        cy - size.height / 2.0
    };
    label.setFrame(NSRect::new(NSPoint::new(cx - size.width / 2.0, y), size));
    label.setAutoresizingMask(centered);
    view.addSubview(&label);
}

struct State {
    id: ItemId,
    token: u64,
    stages: Vec<Weak<ContentStage>>,
    finished: Cell<bool>,
    timeout: RefCell<Option<ContentPolicyTimeout>>,
}

impl State {
    fn finish(&self) {
        if self.finished.replace(true) {
            return;
        }
        self.timeout.borrow_mut().take();
        for stage in &self.stages {
            if let Some(stage) = stage.load() {
                stage.uncover(self.id, self.token);
            }
        }
    }
}

/// Lives with the exact native view. Closing/replacing it cancels the handoff.
pub(crate) struct PaintCover(Rc<State>);

impl PaintCover {
    pub(crate) fn begin(
        id: ItemId,
        view: &wry::WebView,
        stages: impl Iterator<Item = Retained<ContentStage>>,
        snapshot: Option<PageSnapshot>,
        restore: Option<&zephium_core::ports::engine::TabRestoreCover>,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let token = NEXT_TOKEN
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .ok()?;
        let stages: Vec<_> = stages
            .filter(|stage| stage.cover(id, token, snapshot.as_ref(), restore))
            .map(|stage| Weak::from_retained(&stage))
            .collect();
        if stages.is_empty() {
            return None;
        }
        let state = Rc::new(State {
            id,
            token,
            stages,
            finished: Cell::new(false),
            timeout: RefCell::new(None),
        });
        let waking = restore.is_some() || snapshot.is_some();
        if !waking {
            let timeout_state = MainThreadBound::new(state.clone(), mtm);
            let Some(timeout) = super::schedule_presentation_timeout(MAX_COVER_TIME, move || {
                if let Some(mtm) = MainThreadMarker::new() {
                    timeout_state.get(mtm).finish();
                }
            }) else {
                state.finish();
                return None;
            };
            *state.timeout.borrow_mut() = Some(timeout);
        }
        let completed = Rc::downgrade(&state);
        let callback = block2::RcBlock::new(move |_: *mut AnyObject, _: *mut NSError| {
            // A renderer answer is only a hint to remove an inert cover. It
            // grants no visibility, IPC, navigation or native input authority.
            if let Some(state) = completed.upgrade() {
                state.finish();
            }
        });
        let page = view.webview();
        // SAFETY: the view and world are retained on WebKit's main thread;
        // WebKit copies the completion block. The script returns a primitive,
        // its paint observer disconnects after the handoff.
        // It runs in the page's own world: a named world would build a second
        // realm in every document for its lifetime, and a page that delays or
        // forges this hint only moves the bounded cover's removal.
        unsafe {
            let world = WKContentWorld::pageWorld(mtm);
            page.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(if waking {
                    concat!("return await ", include_str!("../restore_paint.js"))
                } else {
                    FIRST_FRAME
                }),
                None,
                None,
                &world,
                Some(&callback),
            );
        }
        Some(Self(state))
    }
}

impl Drop for PaintCover {
    fn drop(&mut self) {
        self.0.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_capture_is_bounded_in_backing_pixels_on_retina_and_portrait_displays() {
        for (size, scale) in [
            (NSSize::new(1920., 1080.), 2.),
            (NSSize::new(1080., 1920.), 2.),
            (NSSize::new(320., 240.), 1.),
        ] {
            let width =
                super::super::tab_preview::snapshot_width(size, scale, MAX_SIDE).unwrap() * scale;
            let height = (width * size.height / size.width).ceil();
            assert!(width.max(height) <= 480.);
            println!(
                "restore on {}×{} at {scale}x: {width}×{height}, {} RGBA bytes",
                size.width,
                size.height,
                width * height * 4.
            );
        }
        assert!(super::super::tab_preview::snapshot_width(
            NSSize::new(f64::NAN, 480.),
            2.,
            MAX_SIDE
        )
        .is_none());
    }

    #[test]
    fn a_frame_fits_only_the_size_and_scale_it_was_taken_at() {
        let size = NSSize::new(1280.0, 800.0);
        let taken = (size, 2.0);
        assert!(same_frame(taken, NSSize::new(1280.2, 799.8), Some(2.0)));
        assert!(!same_frame(taken, NSSize::new(1280.5, 800.0), Some(2.0)));
        assert!(!same_frame(taken, NSSize::new(1000.0, 800.0), Some(2.0)));
        assert!(!same_frame(taken, NSSize::new(1280.0, 760.0), Some(2.0)));
        assert!(!same_frame(taken, NSSize::new(640.0, 400.0), Some(2.0)));
        assert!(!same_frame(taken, size, Some(1.0)));
        assert!(!same_frame((size, 1.0), size, Some(2.0)));
        assert!(!same_frame(taken, size, None));
    }
}
