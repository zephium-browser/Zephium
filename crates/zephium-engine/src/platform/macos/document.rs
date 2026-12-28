//! WebKit consumes chunks on its main queue. Only one chunk can be in
//! flight. The task identity is removed before completion or cancellation.
use crate::host::permits::EventPermit;
use dispatch2::MainThreadBound;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
    AnyThread, DefinedClass, MainThreadOnly, Message,
};
use objc2_foundation::{NSData, NSError, NSString, NSURLResponse};
use objc2_web_kit::{WKURLSchemeHandler, WKURLSchemeTask, WKWebView, WKWebViewConfiguration};
use std::{cell::Cell, os::unix::fs::FileExt};

type Task = ProtocolObject<dyn WKURLSchemeTask>;
struct State {
    permit: EventPermit,
    active: Cell<*const Task>,
}
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars=State]
    struct DocumentHandler;
    unsafe impl NSObjectProtocol for DocumentHandler {}
    unsafe impl WKURLSchemeHandler for DocumentHandler {
        #[unsafe(method(webView:startURLSchemeTask:))]
        unsafe fn start_task(&self, _view: &WKWebView, task: &Task) {
            if self.start(task).is_none() {
                fail(task)
            }
        }
        #[unsafe(method(webView:stopURLSchemeTask:))]
        unsafe fn stop_task(&self, _view: &WKWebView, task: &Task) {
            if self.current(task) {
                self.ivars().active.set(std::ptr::null())
            }
        }
    }
);

fn fail(task: &Task) {
    // SAFETY: called only for a live task, on WebKit's queue.
    unsafe {
        task.didFailWithError(&NSError::errorWithDomain_code_userInfo(
            &NSString::from_str("NSURLErrorDomain"),
            -1100,
            None,
        ))
    }
}

impl DocumentHandler {
    fn current(&self, task: &Task) -> bool {
        std::ptr::eq(self.ivars().active.get(), task)
    }
    fn start(&self, task: &Task) -> Option<()> {
        let state = self.ivars();
        // SAFETY: the request belongs to this task during the start callback.
        let request = unsafe { task.request() };
        let url = request.URL()?;
        let target = url.absoluteString()?.to_string();
        let doc = state.permit.document.clone()?;
        if !state.active.get().is_null()
            || !state.permit.allows_navigation(&target)
            || request.HTTPMethod()?.to_string() != "GET"
        {
            return None;
        }
        let response = NSURLResponse::initWithURL_MIMEType_expectedContentLength_textEncodingName(
            NSURLResponse::alloc(),
            &url,
            Some(&NSString::from_str("application/pdf")),
            doc.len.try_into().ok()?,
            None,
        );
        state.active.set(task);
        // SAFETY: first response to an admitted task, before any bytes.
        unsafe { task.didReceiveResponse(&response) };
        if !self.current(task) {
            return Some(());
        }
        let owner = MainThreadBound::new((self.retain(), task.retain()), self.mtm());
        let started = std::thread::Builder::new()
            .name("pdf-read".into())
            .spawn(move || {
                let mut offset = 0;
                let mut buf = vec![0; 128 * 1024];
                loop {
                    let count = (doc.len - offset).min(buf.len() as u64) as usize;
                    let read = doc.file.read_at(&mut buf[..count], offset);
                    let more = owner.get_on_main(|(handler, task)| {
                        if !handler.current(task) {
                            return false;
                        }
                        let state = handler.ivars();
                        if state.permit.active_token().is_none() {
                            state.active.set(std::ptr::null());
                            fail(task);
                            return false;
                        }
                        // SAFETY: only WebKit's main queue touches the retained task.
                        // A reentrant stop must suppress even the final didFinish.
                        if let Ok(n @ 1..) = read {
                            unsafe { task.didReceiveData(&NSData::with_bytes(&buf[..n])) };
                            offset += n as u64;
                            if !handler.current(task) {
                                return false;
                            }
                            if offset < doc.len {
                                return true;
                            }
                            state.active.set(std::ptr::null());
                            unsafe { task.didFinish() };
                        } else {
                            state.active.set(std::ptr::null());
                            fail(task);
                        }
                        false
                    });
                    if !more {
                        break;
                    }
                }
            });
        if started.is_err() {
            state.active.set(std::ptr::null());
            return None;
        }
        Some(())
    }
}

pub(crate) fn install(config: &WKWebViewConfiguration, permit: EventPermit) {
    let handler = DocumentHandler::alloc(config.mtm()).set_ivars(State {
        permit,
        active: Cell::new(std::ptr::null()),
    });
    // SAFETY: the fresh per-view configuration has no handler for our scheme.
    unsafe {
        let handler: Retained<DocumentHandler> = msg_send![super(handler), init];
        config
            .defaultWebpagePreferences()
            .setAllowsContentJavaScript(false);
        config.setURLSchemeHandler_forURLScheme(
            Some(ProtocolObject::from_ref(&*handler)),
            &NSString::from_str("zephium-pdf"),
        );
    }
}
