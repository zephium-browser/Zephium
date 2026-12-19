use super::semantic_screenshot::{BoundedCaptureStream, SharedCaptureStream};
use crate::platform::preview_image;
use std::{cell::RefCell, rc::Rc};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
};
use windows::Win32::System::Com::IStream;
use wry::WebViewExtWindows;

type Completion = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;

pub(crate) fn capture_background(view: &wry::WebView, scroll_y: i32, done: Completion) {
    background(view, [0, scroll_y], [960, 640], 0.5, 80 * 1024, 65, done);
}

pub(crate) fn capture_results(
    view: &wry::WebView,
    region: crate::ResultsRegion,
    done: Box<dyn FnOnce(Option<crate::ResultsFrame>) + Send>,
) {
    background(
        view,
        [region.x as i32, region.y as i32],
        [region.width, region.height],
        region.scale(),
        2 << 20,
        92,
        Box::new(move |bytes| done(bytes.map(crate::ResultsFrame::Jpeg))),
    );
}

fn background(
    view: &wry::WebView,
    [x, y]: [i32; 2],
    [width, height]: [u32; 2],
    pixels_per_point: f64,
    limit: usize,
    quality: u32,
    done: Completion,
) {
    use base64::Engine;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller3;
    use windows_core::{Interface, HSTRING};
    let side = (pixels_per_point * f64::from(width.max(height))).ceil() as u32;
    let controller = view.controller();
    let mut dpi = 1.0;
    let mut zoom = 1.0;
    let scale = controller
        .cast::<ICoreWebView2Controller3>()
        .ok()
        .and_then(|v| {
            unsafe {
                v.RasterizationScale(&mut dpi).ok()?;
                controller.ZoomFactor(&mut zoom).ok()?;
            }
            let scale = pixels_per_point / (dpi * zoom);
            (scale.is_finite() && scale > 0.0).then_some(scale)
        });
    let Some(scale) = scale else {
        done(None);
        return;
    };
    let pending = Rc::new(RefCell::new(Some(done)));
    let callback = pending.clone();
    let handler = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
        move |status, response| {
            if let Some(done) = callback.borrow_mut().take() {
                let frame = status.ok().and_then(|_| {
                    if response.len() > limit * 4 / 3 + 4096 {
                        return None;
                    }
                    let frame: serde_json::Value = serde_json::from_str(&response).ok()?;
                    let bytes = base64::engine::general_purpose::STANDARD
                        .decode(frame.get("data")?.as_str()?)
                        .ok()?;
                    if bytes.len() > limit {
                        return None;
                    }
                    let reader = image::ImageReader::with_format(
                        std::io::Cursor::new(&bytes),
                        image::ImageFormat::Jpeg,
                    );
                    let (w, h) = reader.into_dimensions().ok()?;
                    ((1..=side).contains(&w) && (1..=side).contains(&h)).then_some(bytes)
                });
                done(frame);
            }
            Ok(())
        },
    ));
    // Capture a compositor clip without showing the background controller.
    let params = serde_json::json!({"format":"jpeg","quality":quality,"fromSurface":true,
        "captureBeyondViewport":true,"clip":{"x":x,"y":y,"width":width,"height":height,"scale":scale}})
    .to_string();
    if unsafe {
        view.webview().CallDevToolsProtocolMethod(
            &HSTRING::from("Page.captureScreenshot"),
            &HSTRING::from(params.as_str()),
            &handler,
        )
    }
    .is_err()
        && let Some(done) = pending.borrow_mut().take()
    {
        done(None);
    }
}

pub(crate) fn capture(view: &wry::WebView, done: Completion) {
    let mut bounds = windows::Win32::Foundation::RECT::default();
    let valid = unsafe { view.controller().Bounds(&mut bounds) }.is_ok();
    let dimensions = (
        bounds
            .right
            .checked_sub(bounds.left)
            .and_then(|v| u32::try_from(v).ok()),
        bounds
            .bottom
            .checked_sub(bounds.top)
            .and_then(|v| u32::try_from(v).ok()),
    );
    let (Some(width), Some(height)) = dimensions else {
        done(None);
        return;
    };
    if !valid || !preview_image::input_dimensions(width, height) {
        done(None);
        return;
    }
    let shared = Rc::new(SharedCaptureStream::new(preview_image::RAW_BYTES));
    let stream: IStream = BoundedCaptureStream {
        shared: shared.clone(),
    }
    .into();
    let pending = Rc::new(RefCell::new(Some((done, shared, stream.clone()))));
    let callback = pending.clone();
    let handler = webview2_com::CapturePreviewCompletedHandler::create(Box::new(move |result| {
        let Some((done, shared, _stream)) = callback.borrow_mut().take() else {
            return Ok(());
        };
        if result.is_err() || shared.failure.get().is_some() {
            done(None);
            return Ok(());
        }
        let bytes = shared.buffer.borrow_mut().take_bytes();
        let completion = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
        let worker_completion = completion.clone();
        if std::thread::Builder::new()
            .name("tab-preview".into())
            .spawn(move || {
                unsafe {
                    windows::Win32::System::Threading::SetThreadPriority(
                        windows::Win32::System::Threading::GetCurrentThread(),
                        windows::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL,
                    )
                    .ok();
                }
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    preview_image::thumbnail(bytes)
                }))
                .ok()
                .flatten();
                if let Some(done) = worker_completion
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                {
                    done(result);
                }
            })
            .is_err()
            && let Some(done) = completion.lock().unwrap_or_else(|e| e.into_inner()).take()
        {
            done(None);
        }
        Ok(())
    }));
    let mut visible = windows_core::BOOL::default();
    if (unsafe { view.controller().IsVisible(&mut visible) }.is_err()
        || !visible.as_bool()
        || unsafe {
            view.webview().CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
                &stream,
                &handler,
            )
        }
        .is_err())
        && let Some((done, _, _)) = pending.borrow_mut().take()
    {
        done(None);
    }
}

/// Lets a page with no place on screen paint until this is dropped. Its
/// window stays hidden, so nothing appears.
struct PaintsHidden(ICoreWebView2Controller);

impl PaintsHidden {
    fn new(controller: ICoreWebView2Controller) -> Option<Self> {
        // SAFETY: the controller belongs to this apartment and is alive.
        unsafe { controller.SetIsVisible(true) }.ok()?;
        Some(Self(controller))
    }
}

impl Drop for PaintsHidden {
    fn drop(&mut self) {
        // SAFETY: as above; a closed controller only answers with an error.
        let _ = unsafe { self.0.SetIsVisible(false) };
    }
}

/// `background` is for a page the stage never shows. WebView2 paints no frame
/// for one, so a picture of it would never be answered.
pub(crate) fn capture_piece(
    view: &wry::WebView,
    clip: crate::workflow::Clip,
    background: bool,
    done: Completion,
) {
    use base64::Engine;
    use windows_core::HSTRING;
    let params=serde_json::json!({"format":"png","fromSurface":true,"captureBeyondViewport":true,
        "clip":{"x":clip.x+clip.scroll_x,"y":clip.y+clip.scroll_y,"width":clip.width,"height":clip.height,"scale":1}}).to_string();
    let painting = if background {
        let Some(painting) = PaintsHidden::new(view.controller()) else {
            done(None);
            return;
        };
        Some(painting)
    } else {
        None
    };
    let pending = Rc::new(RefCell::new(Some((done, painting))));
    let callback = pending.clone();
    let handler = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
        move |status, response| {
            if let Some((done, painting)) = callback.borrow_mut().take() {
                drop(painting);
                if status.is_err() || response.len() > 12 * 1024 * 1024 {
                    done(None);
                } else {
                    let _ = std::thread::Builder::new()
                        .name("workflow-png".into())
                        .spawn(move || {
                            let bytes = serde_json::from_str::<serde_json::Value>(&response)
                                .ok()
                                .and_then(|v| {
                                    base64::engine::general_purpose::STANDARD
                                        .decode(v.get("data")?.as_str()?)
                                        .ok()
                                })
                                .filter(|b| b.len() <= 8 * 1024 * 1024);
                            done(bytes);
                        });
                }
            }
            Ok(())
        },
    ));
    // SAFETY: WebView2 owns the STA callback. The method is fixed and its clip validated.
    if unsafe {
        view.webview().CallDevToolsProtocolMethod(
            &HSTRING::from("Page.captureScreenshot"),
            &HSTRING::from(params.as_str()),
            &handler,
        )
    }
    .is_err()
        && let Some((done, _)) = pending.borrow_mut().take()
    {
        done(None);
    }
}
