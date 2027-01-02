use objc2_app_kit::NSImage;
use objc2_core_foundation::CFString;
use objc2_core_graphics::{CGDataConsumer, CGDataConsumerCallbacks, CGImage};
use objc2_foundation::{MainThreadMarker, NSDictionary, NSError, NSNumber};
use objc2_web_kit::WKSnapshotConfiguration;
use std::{cell::RefCell, ffi::c_void, panic::AssertUnwindSafe, ptr::NonNull};
use wry::WebViewExtMacOS;

/// The store takes no more for a picture of a page.
const LIMIT: usize = 128 * 1024;
/// A page stands this wide on a canvas that is seen at its own size.
const MAX_SIDE: usize = 1024;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C-unwind" {
    fn CGImageDestinationCreateWithDataConsumer(
        consumer: Option<&CGDataConsumer>,
        kind: Option<&CFString>,
        count: usize,
        options: *const c_void,
    ) -> *mut c_void;
    fn CGImageDestinationAddImage(
        destination: *mut c_void,
        image: Option<&CGImage>,
        properties: *const c_void,
    );
    fn CGImageDestinationFinalize(destination: *mut c_void) -> bool;
    static kCGImageDestinationLossyCompressionQuality: &'static CFString;
    static kCGImageDestinationOptimizeColorForSharing: &'static CFString;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C-unwind" {
    fn CFRelease(value: *mut c_void);
}

struct Sink {
    bytes: RefCell<Vec<u8>>,
    limit: usize,
}

struct Destination(NonNull<c_void>);
impl Drop for Destination {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0.as_ptr()) };
    }
}

unsafe extern "C-unwind" fn write(
    info: *mut c_void,
    buffer: NonNull<c_void>,
    count: usize,
) -> usize {
    std::panic::catch_unwind(AssertUnwindSafe(|| {
        // ImageIO invokes this synchronously while encode owns the sink.
        let sink = unsafe { &*(info.cast::<Sink>()) };
        let limit = sink.limit;
        let mut sink = sink.bytes.borrow_mut();
        if count > limit.saturating_sub(sink.len()) {
            return 0;
        }
        let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), count) };
        sink.extend_from_slice(bytes);
        count
    }))
    .unwrap_or(0)
}

fn encode(cg: &CGImage) -> Option<Vec<u8>> {
    if CGImage::width(Some(cg)) == 0
        || CGImage::height(Some(cg)) == 0
        || CGImage::width(Some(cg)).max(CGImage::height(Some(cg))) > MAX_SIDE
    {
        return None;
    }
    [0.8, 0.6, 0.35]
        .into_iter()
        .find_map(|quality| encode_image(cg, Some(quality)))
}

fn encode_image(cg: &CGImage, quality: Option<f64>) -> Option<Vec<u8>> {
    let sink = Sink {
        bytes: RefCell::new(Vec::new()),
        limit: if quality.is_some() {
            LIMIT
        } else {
            8 * 1024 * 1024
        },
    };
    let callbacks = CGDataConsumerCallbacks {
        putBytes: Some(write),
        releaseConsumer: None,
    };
    let consumer =
        unsafe { CGDataConsumer::new(std::ptr::from_ref(&sink).cast_mut().cast(), &callbacks) }?;
    let kind = if quality.is_some() {
        CFString::from_static_str("public.jpeg")
    } else {
        CFString::from_static_str("public.png")
    };
    let destination = Destination(NonNull::new(unsafe {
        CGImageDestinationCreateWithDataConsumer(Some(&consumer), Some(&kind), 1, std::ptr::null())
    })?);
    let quality = NSNumber::new_f64(quality.unwrap_or(1.));
    let [quality_key, colour_key] = unsafe {
        [
            kCGImageDestinationLossyCompressionQuality,
            kCGImageDestinationOptimizeColorForSharing,
        ]
    }
    .map(|key| unsafe { &*std::ptr::from_ref(key).cast::<objc2_foundation::NSString>() });
    // WebKit can answer in the display's own colours. Readers of these bytes
    // take them as sRGB, so a P3 picture would look washed out.
    let properties = NSDictionary::from_slices(
        &[quality_key, colour_key],
        &[&*quality, &*NSNumber::new_bool(true)],
    );
    unsafe {
        CGImageDestinationAddImage(
            destination.0.as_ptr(),
            Some(cg),
            std::ptr::from_ref(&*properties).cast(),
        );
    }
    let finalized = unsafe { CGImageDestinationFinalize(destination.0.as_ptr()) };
    drop(destination);
    drop(consumer);
    let bytes = sink.bytes.into_inner();
    (finalized && !bytes.is_empty()).then_some(bytes)
}

/// So wide that no side has more than `most` pixels.
pub(super) fn snapshot_width(
    size: objc2_foundation::NSSize,
    scale: f64,
    most: usize,
) -> Option<f64> {
    if ![size.width, size.height, scale]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0)
    {
        return None;
    }
    // WebKit rounds the snapshot's dimensions to backing pixels.
    let side = (most - 2) as f64;
    let fit = (side / (size.width.max(size.height) * scale)).min(1.0);
    let pixels = (size.width * scale * fit).floor();
    if pixels < 1.0 {
        return None;
    }
    Some(pixels / scale)
}

pub(crate) fn capture_results(
    view: &wry::WebView,
    region: crate::ResultsRegion,
    done: Box<dyn FnOnce(Option<crate::ResultsFrame>) + Send>,
) {
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    let Some(mtm) = MainThreadMarker::new() else {
        return done(None);
    };
    let page = view.webview();
    let bounds = page.bounds();
    let scale = page.window().map_or(1., |w| w.backingScaleFactor());
    let ratio = bounds.size.width / f64::from(region.viewport[0]);
    if !(0.1..=10.).contains(&ratio)
        || !(1.0..=4.0).contains(&scale)
        || (bounds.size.height - f64::from(region.viewport[1]) * ratio).abs() > 1.
    {
        return done(None);
    }
    let rect = NSRect::new(
        NSPoint::new(f64::from(region.x) * ratio, f64::from(region.y) * ratio),
        NSSize::new(
            f64::from(region.width) * ratio,
            f64::from(region.height) * ratio,
        ),
    );
    let width = NSNumber::new_f64(f64::from(region.width) * region.scale() / scale);
    let configuration = unsafe { WKSnapshotConfiguration::new(mtm) };
    unsafe {
        configuration.setRect(rect);
        configuration.setSnapshotWidth(Some(&width));
        // The script has forced layout and hit-tested the cleaned images.
        // A hidden view may never present another update.
        configuration.setAfterScreenUpdates(false);
    }
    snapshot(&page, &configuration, done, results_pixels);
}

// Avoid a PNG round trip for a frame that never leaves memory.
fn results_pixels(cg: &CGImage) -> Option<crate::ResultsFrame> {
    use objc2_core_graphics::{
        kCGColorSpaceSRGB, CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo,
        CGImageByteOrderInfo,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    let (w, h) = (CGImage::width(Some(cg)), CGImage::height(Some(cg)));
    if w.max(h) > 2400 || w * h > crate::ResultsRegion::MAX_PIXELS as usize || w.min(h) == 0 {
        return None;
    }
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let mut pixels = vec![255; w * h * 4];
    // The opaque destination stays allocated until the context is released.
    let context = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0,
        )
    }?;
    CGContext::draw_image(
        Some(&context),
        NSRect::new(NSPoint::new(0., 0.), NSSize::new(w as f64, h as f64)),
        Some(cg),
    );
    drop(context);
    Some(crate::ResultsFrame::Rgba {
        width: w as u32,
        height: h as u32,
        pixels,
    })
}

pub(crate) fn capture(
    view: &wry::WebView,
    timing: crate::TabPreviewTiming,
    screen: bool,
    done: Box<dyn FnOnce(Option<Vec<u8>>) + Send>,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        done(None);
        return;
    };
    let page = view.webview();
    if timing != crate::TabPreviewTiming::Background
        && (page.window().is_none() || page.isHiddenOrHasHiddenAncestor())
    {
        done(None);
        return;
    }
    let bounds = page.bounds();
    let scale = page
        .window()
        .map(|window| window.backingScaleFactor())
        .unwrap_or(1.0);
    if screen {
        let size = bounds.size;
        if !(1.0..=16_000_000.).contains(&(size.width * size.height * scale * scale)) {
            return done(None);
        }
        let configuration = unsafe { WKSnapshotConfiguration::new(mtm) };
        // With no width override the snapshot uses the backing scale.
        unsafe {
            configuration.setRect(bounds);
            configuration.setAfterScreenUpdates(false);
        }
        return snapshot(&page, &configuration, done, |cg| encode_image(cg, None));
    }
    let Some(width) = snapshot_width(bounds.size, scale, MAX_SIDE) else {
        done(None);
        return;
    };
    let width = NSNumber::new_f64(width);
    let configuration = unsafe { WKSnapshotConfiguration::new(mtm) };
    unsafe {
        configuration.setRect(bounds);
        configuration.setSnapshotWidth(Some(&width));
        // A departing view may be hidden before its next presentation.
        configuration.setAfterScreenUpdates(timing == crate::TabPreviewTiming::AfterLayout);
    }
    snapshot(&page, &configuration, done, encode);
}

#[cfg(feature = "agentic-browser")]
pub(crate) fn capture_piece(
    view: &wry::WebView,
    clip: crate::workflow::Clip,
    done: Box<dyn FnOnce(Option<Vec<u8>>) + Send>,
) {
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    let Some(mtm) = MainThreadMarker::new() else {
        return done(None);
    };
    let page = view.webview();
    let bounds = page.bounds();
    let ratio = bounds.size.width / clip.viewport;
    let scale = page.window().map_or(1., |w| w.backingScaleFactor());
    let rect = NSRect::new(
        NSPoint::new(clip.x * ratio, clip.y * ratio),
        NSSize::new(clip.width * ratio, clip.height * ratio),
    );
    if !(0.1..=10.).contains(&ratio)
        || rect.origin.y + rect.size.height > bounds.size.height + 0.5
        || rect.size.width * rect.size.height * scale * scale > 16_000_000.
    {
        return done(None);
    }
    // SAFETY: the retained view and configuration stay on the main thread.
    let configuration = unsafe { WKSnapshotConfiguration::new(mtm) };
    unsafe {
        configuration.setRect(rect);
        configuration.setAfterScreenUpdates(false);
    }
    snapshot(&page, &configuration, done, |cg| encode_image(cg, None));
}

#[cfg(all(debug_assertions, feature = "check-app"))]
pub(crate) fn capture_popup(page: &objc2_web_kit::WKWebView, done: crate::TabPreviewCompletion) {
    let Some(mtm) = MainThreadMarker::new() else {
        return done(None);
    };
    let bounds = page.bounds();
    let Some(window) = page.window() else {
        return done(None);
    };
    let scale = window.backingScaleFactor();
    if !(1.0..=4_000_000.).contains(&(bounds.size.width * bounds.size.height * scale * scale)) {
        return done(None);
    }
    let configuration = unsafe { WKSnapshotConfiguration::new(mtm) };
    unsafe {
        configuration.setRect(bounds);
        configuration.setAfterScreenUpdates(false);
    }
    snapshot(page, &configuration, done, |cg| encode_image(cg, None));
}

fn snapshot<T: Send + 'static>(
    page: &objc2_web_kit::WKWebView,
    configuration: &WKSnapshotConfiguration,
    done: Box<dyn FnOnce(Option<T>) + Send>,
    encoder: fn(&CGImage) -> Option<T>,
) {
    let pending = std::rc::Rc::new(RefCell::new(Some(done)));
    let completed = pending.clone();
    let callback = block2::RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
        let Some(done) = completed.borrow_mut().take() else {
            return;
        };
        let cg = if image.is_null() || !error.is_null() {
            None
        } else {
            objc2::exception::catch(AssertUnwindSafe(|| unsafe {
                (&*image).CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None)
            }))
            .ok()
            .flatten()
        };
        dispatch2::DispatchQueue::global_queue(dispatch2::GlobalQueueIdentifier::QualityOfService(
            dispatch2::DispatchQoS::Utility,
        ))
        .exec_async(move || {
            let bytes =
                std::panic::catch_unwind(AssertUnwindSafe(|| cg.as_deref().and_then(encoder)))
                    .ok()
                    .flatten();
            done(bytes);
        });
    });
    if objc2::exception::catch(AssertUnwindSafe(|| unsafe {
        page.takeSnapshotWithConfiguration_completionHandler(Some(configuration), &callback);
    }))
    .is_err()
        && let Some(done) = pending.borrow_mut().take()
    {
        done(None);
    }
}

#[cfg(all(test, feature = "agentic-browser"))]
mod tests {
    use super::*;
    use objc2_core_graphics::{
        kCGColorSpaceDisplayP3, CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider,
        CGImageAlphaInfo,
    };

    #[test]
    fn a_picture_in_the_displays_colours_is_kept_in_srgb() {
        // sRGB 23, 76, 66 as a P3 display shows it.
        let pixels: Vec<u8> = [38, 75, 67, 255].repeat(64 * 64);
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceDisplayP3 })).unwrap();
        let image = unsafe {
            let data = CGDataProvider::with_data(
                std::ptr::null_mut(),
                pixels.as_ptr().cast(),
                pixels.len(),
                None,
            );
            CGImage::new(
                64,
                64,
                8,
                32,
                64 * 4,
                Some(&space),
                CGBitmapInfo(CGImageAlphaInfo::NoneSkipLast.0),
                data.as_deref(),
                std::ptr::null(),
                false,
                CGColorRenderingIntent::RenderingIntentDefault,
            )
        }
        .unwrap();
        let crate::ResultsFrame::Rgba { pixels: frame, .. } = results_pixels(&image).unwrap()
        else {
            panic!("expected an in-memory frame");
        };
        assert!(frame[..4]
            .iter()
            .zip([23, 76, 66, 255])
            .all(|(a, b)| a.abs_diff(b) <= 3));
        for bytes in [encode(&image), encode_image(&image, None)] {
            let kept = image::load_from_memory(&bytes.unwrap())
                .unwrap()
                .into_rgb8();
            let got = kept.get_pixel(32, 32).0;
            assert!(
                got.iter()
                    .zip([23, 76, 66])
                    .all(|(a, b)| a.abs_diff(b) <= 3),
                "{got:?}"
            );
        }
    }
}
