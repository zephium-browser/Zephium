use super::semantic_screenshot::{BoundedCaptureStream, SharedCaptureStream};
use crate::platform::preview_image;
use std::{
    cell::{Cell, RefCell},
    os::windows::io::AsRawHandle,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::JoinHandle,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
};
use windows::Win32::System::Com::IStream;
use wry::WebViewExtWindows;

use windows::Win32::{
    Foundation::HANDLE,
    System::Threading::{SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL},
};

// Only the STA changes priority. A completion arriving after quit can
// neither start another thumbnail nor lower a thread we just promoted.
#[derive(Default)]
struct Previews {
    stopped: Arc<AtomicBool>,
    workers: Vec<JoinHandle<()>>,
}

thread_local! {
    static PREVIEWS: RefCell<Previews> = RefCell::default();
}

pub(crate) fn stop_previews() {
    PREVIEWS.with_borrow_mut(|previews| {
        previews.stopped.store(true, Ordering::Release);
        for worker in previews.workers.drain(..) {
            // SAFETY: the join handle owns this exact thread until dropped.
            let _ = unsafe {
                SetThreadPriority(HANDLE(worker.as_raw_handle()), THREAD_PRIORITY_NORMAL)
            };
        }
    });
}

type Completion = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;
type LocalCompletion = Box<dyn FnOnce(Option<Vec<u8>>)>;

pub(crate) fn capture_background(view: &wry::WebView, scroll_y: i32, done: Completion) {
    background(view, [0, scroll_y], [960, 640], 0.5, 80 * 1024, 65, done);
}

// The view owns the paint guard. A DevTools callback that never arrives
// must not keep the controller alive after the read closes its page.
pub(crate) struct ResultsCapture {
    pending: Cell<Option<LocalCompletion>>,
}

impl ResultsCapture {
    fn start(
        set_visible: impl Fn(bool) -> bool + 'static,
        done: LocalCompletion,
        request: impl FnOnce(LocalCompletion),
    ) -> Option<Rc<Self>> {
        let Some(painting) = PaintsHidden::new(set_visible) else {
            done(None);
            return None;
        };
        let capture = Rc::new(Self {
            pending: Cell::new(Some(Box::new(move |bytes| {
                drop(painting);
                done(bytes);
            }))),
        });
        let weak = Rc::downgrade(&capture);
        request(Box::new(move |bytes| {
            if let Some(capture) = weak.upgrade()
                && let Some(finish) = capture.pending.take()
            {
                finish(bytes);
            }
        }));
        Some(capture)
    }

    pub(crate) fn cancel(&self) {
        self.pending.take();
    }

    /// Its picture is still being taken.
    pub(crate) fn is_open(&self) -> bool {
        let pending = self.pending.take();
        let is_open = pending.is_some();
        self.pending.set(pending);
        is_open
    }
}

pub(crate) fn capture_results(
    view: &wry::WebView,
    region: crate::ResultsRegion,
    done: Box<dyn FnOnce(Option<crate::ResultsFrame>) + Send>,
) -> Option<Rc<ResultsCapture>> {
    let controller = view.controller();
    let mut visible = windows_core::BOOL::default();
    // Only the controller paints. Leave its hidden host window alone.
    if unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(view.hwnd()) }.as_bool()
        || unsafe { controller.IsVisible(&mut visible) }.is_err()
        || visible.as_bool()
    {
        done(None);
        return None;
    }
    ResultsCapture::start(
        visibility(controller),
        Box::new(move |bytes| done(bytes.map(crate::ResultsFrame::Jpeg))),
        |finish| {
            background(
                view,
                [region.x as i32, region.y as i32],
                [region.width, region.height],
                region.scale(),
                2 << 20,
                92,
                finish,
            )
        },
    )
}

fn background(
    view: &wry::WebView,
    [x, y]: [i32; 2],
    [width, height]: [u32; 2],
    pixels_per_point: f64,
    limit: usize,
    quality: u32,
    done: LocalCompletion,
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
    // Capture a compositor clip without showing the host window.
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

pub(crate) fn capture(view: &wry::WebView, screen: bool, done: Completion) {
    if PREVIEWS.with_borrow(|previews| previews.stopped.load(Ordering::Acquire)) {
        done(None);
        return;
    }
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
        let stopped = PREVIEWS.with_borrow(|previews| previews.stopped.clone());
        if result.is_err() || shared.failure.get().is_some() || stopped.load(Ordering::Acquire) {
            done(None);
            return Ok(());
        }
        let bytes = shared.buffer.borrow_mut().take_bytes();
        if screen {
            done(Some(bytes));
            return Ok(());
        }
        let completion = Arc::new(std::sync::Mutex::new(Some(done)));
        let worker_completion = completion.clone();
        if let Ok(worker) = std::thread::Builder::new()
            .name("tab-preview".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    preview_image::thumbnail(bytes, || stopped.load(Ordering::Acquire))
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
        {
            PREVIEWS.with_borrow_mut(|previews| {
                previews.workers.retain(|worker| !worker.is_finished());
                // SAFETY: the new thread's handle stays owned by the STA.
                let _ = unsafe {
                    SetThreadPriority(HANDLE(worker.as_raw_handle()), THREAD_PRIORITY_BELOW_NORMAL)
                };
                previews.workers.push(worker);
            });
        } else if let Some(done) = completion.lock().unwrap_or_else(|e| e.into_inner()).take() {
            done(None);
        }
        Ok(())
    }));
    let mut visible = windows_core::BOOL::default();
    if (unsafe { view.controller().IsVisible(&mut visible) }.is_err()
        || !visible.as_bool()
        || unsafe {
            view.webview().CapturePreview(
                if screen {
                    webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG
                } else {
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG
                },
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
struct PaintsHidden<F: Fn(bool) -> bool>(F);

fn visibility(controller: ICoreWebView2Controller) -> impl Fn(bool) -> bool {
    // SAFETY: the controller stays on this apartment. A closed one returns an error.
    move |visible| unsafe { controller.SetIsVisible(visible) }.is_ok()
}

impl<F: Fn(bool) -> bool> PaintsHidden<F> {
    fn new(set_visible: F) -> Option<Self> {
        set_visible(true).then(|| Self(set_visible))
    }
}

impl<F: Fn(bool) -> bool> Drop for PaintsHidden<F> {
    fn drop(&mut self) {
        (self.0)(false);
    }
}

/// `background` is for a page the stage never shows. WebView2 paints no frame
/// for one, so a picture of it would never be answered.
pub(crate) fn capture_piece(
    view: &wry::WebView,
    clip: crate::workflow::Clip,
    background: bool,
    #[cfg(all(debug_assertions, feature = "measure"))] last_show: &Cell<Option<&'static str>>,
    done: Completion,
) {
    use base64::Engine;
    use windows_core::HSTRING;
    let params=serde_json::json!({"format":"png","fromSurface":true,"captureBeyondViewport":true,
        "clip":{"x":clip.x+clip.scroll_x,"y":clip.y+clip.scroll_y,"width":clip.width,"height":clip.height,"scale":1}}).to_string();
    let painting = if background {
        let Some(painting) = PaintsHidden::new(visibility(view.controller())) else {
            done(None);
            return;
        };
        #[cfg(all(debug_assertions, feature = "measure"))]
        last_show.set(Some("workflow-picture"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Grid {
        visible: Cell<bool>,
        reply: Cell<Option<LocalCompletion>>,
        answers: Cell<usize>,
    }

    impl Grid {
        fn capture(self: &Rc<Self>, refuse: bool) -> Rc<ResultsCapture> {
            let controller = self.clone();
            let reader = self.clone();
            ResultsCapture::start(
                move |visible| {
                    assert_ne!(controller.visible.replace(visible), visible);
                    true
                },
                Box::new(move |bytes| {
                    assert!(!reader.visible.get());
                    assert_eq!(bytes.is_none(), refuse);
                    reader.answers.set(reader.answers.get() + 1);
                }),
                |reply| {
                    assert!(self.visible.get());
                    if refuse {
                        reply(None);
                    } else {
                        self.reply.set(Some(reply));
                    }
                },
            )
            .unwrap()
        }

        fn answer(&self) {
            self.reply.take().unwrap()(Some(vec![1]));
        }
    }

    #[test]
    fn results_hide_before_delivering_an_answer_or_an_immediate_refusal() {
        for refuse in [false, true] {
            let grid = Rc::new(Grid::default());
            let capture = grid.capture(refuse);
            if !refuse {
                grid.answer();
            }
            assert!(!grid.visible.get());
            assert_eq!(grid.answers.get(), 1);
            drop(capture);
        }
    }

    #[test]
    fn closing_a_timed_out_results_page_does_not_need_a_reply() {
        let grid = Rc::new(Grid::default());
        let page = grid.capture(false);
        assert!(grid.visible.get());
        drop(page);
        assert!(!grid.visible.get());
        grid.answer();
        assert_eq!(grid.answers.get(), 0);
    }

    #[test]
    fn a_late_results_frame_cannot_hide_a_page_taken_over_by_the_stage() {
        let grid = Rc::new(Grid::default());
        let page = grid.capture(false);
        page.cancel();
        assert!(!grid.visible.replace(true));
        grid.answer();
        drop(page);
        assert!(grid.visible.get());
        assert_eq!(grid.answers.get(), 0);
    }
}
