//! Serve the main document to this controller alone. No virtual directory,
//! file origin, listener, or data shared through the browser cache.
use crate::host::permits::EventPermit;
use std::{
    cell::{Cell, OnceCell},
    ffi::c_void,
    os::windows::fs::FileExt,
    rc::Rc,
    sync::Mutex,
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::{
    Foundation::*,
    System::{Com::*, SystemInformation::GetTickCount64},
};
use windows_core::{w, Interface, Result, HRESULT, HSTRING, PCWSTR, PWSTR};
use wry::WebViewExtWindows;
use zephium_core::ids::ItemId;

// Fetch metadata can be added after WebResourceRequested. Mark only the
// host's initial GET. Even a frame requesting the identical URL must not
// inherit access when the destination is missing.
struct FirstRequest {
    marker: String,
    pending: Cell<bool>,
}

impl FirstRequest {
    fn new() -> Self {
        Self {
            marker: ItemId::generate().to_string(),
            pending: Cell::new(true),
        }
    }

    fn headers(&self) -> String {
        format!("X-Zephium-Document: {}\r\n", self.marker)
    }

    fn admits(&self, destination: Option<&str>, marker: Option<&str>) -> bool {
        let first = self.pending.replace(false);
        match destination {
            Some(value) => value == "document",
            None => first && marker == Some(self.marker.as_str()),
        }
    }
}

fn header(headers: &ICoreWebView2HttpRequestHeaders, name: PCWSTR) -> Result<Option<String>> {
    let mut present = Default::default();
    let mut value = PWSTR::null();
    // SAFETY: live callback headers, static names and initialized out parameters.
    unsafe {
        headers.Contains(name, &mut present)?;
        if !present.as_bool() {
            return Ok(None);
        }
        headers.GetHeader(name, &mut value)?;
    }
    // A malformed or oversized field must never count as absent.
    super::take_pwstr_bounded(value, 32, 32)
        .map(Some)
        .ok_or_else(|| E_INVALIDARG.into())
}

pub(crate) fn link_target(pressed: bool, visible: bool, target: Option<&str>) -> Option<url::Url> {
    if !pressed || !visible {
        return None;
    }
    let url = zephium_core::navigation::external_target(target?)?;
    let host = url.host_str()?.trim_end_matches('.');
    (!zephium_core::certificates::is_local_host(host) && !host.ends_with(".invalid")).then_some(url)
}

pub(crate) fn open(
    view: &wry::WebView,
    url: &str,
    permit: EventPermit,
    link: impl Fn(Option<u64>, Option<&str>) + 'static,
) -> Result<()> {
    if permit.document.is_none() || !permit.allows_navigation(url) {
        return Err(E_ACCESSDENIED.into());
    }
    let core = view.webview();
    let env = view.environment();
    let first = FirstRequest::new();
    // SAFETY: all registration and event operations are on the owning STA.
    unsafe {
        core.Settings()?.SetIsScriptEnabled(false)?;
        let initial = env
            .cast::<ICoreWebView2Environment2>()?
            .CreateWebResourceRequest(
                &HSTRING::from(url),
                w!("GET"),
                None,
                &HSTRING::from(first.headers()),
            )?;
        let policy = permit.clone();
        // A cancelled link can complete before the document. Only the
        // original navigation's successful response opens the input gate.
        let initial_id = Rc::new(OnceCell::new());
        let started = initial_id.clone();
        let loaded = Rc::new(Cell::new(None));
        let finished = loaded.clone();
        let completed =
            webview2_com::NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let mut id = 0;
                let mut ok = Default::default();
                let mut status = 0;
                if let Some(args) = args
                    && args.NavigationId(&mut id).is_ok()
                    && initial_id.get() == Some(&id)
                    && args.IsSuccess(&mut ok).is_ok()
                    && ok.as_bool()
                    && args
                        .cast::<ICoreWebView2NavigationCompletedEventArgs2>()
                        .and_then(|a| a.HttpStatusCode(&mut status))
                        .is_ok()
                    && status == 200
                {
                    finished.set(Some(GetTickCount64()));
                }
                Ok(())
            }));
        core.add_NavigationCompleted(&completed, &mut 0)?;
        let link = Rc::new(move |target: Option<&str>| link(loaded.get(), target));
        // Spend the same press on the first native request, even if its
        // metadata is missing or it can never open a page.
        let frame = link.clone();
        core.add_FrameNavigationStarting(
            &webview2_com::NavigationStartingEventHandler::create(Box::new(move |_, _| {
                frame(None);
                Ok(())
            })),
            &mut 0,
        )?;
        let launch = link.clone();
        core.cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &webview2_com::LaunchingExternalUriSchemeEventHandler::create(Box::new(
                    move |_, _| {
                        launch(None);
                        Ok(())
                    },
                )),
                &mut 0,
            )?;
        let popup = link.clone();
        let new_window =
            webview2_com::NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    popup(None);
                    return Ok(());
                };
                let handled = args.SetHandled(true);
                let mut value = PWSTR::null();
                let mut user = Default::default();
                let direct = handled.is_ok()
                    && args.IsUserInitiated(&mut user).is_ok()
                    && user.as_bool()
                    && args.Uri(&mut value).is_ok();
                let target = super::take_pwstr_bounded(value, 8192, 8192);
                popup(target.as_deref().filter(|_| direct));
                handled
            }));
        core.add_NewWindowRequested(&new_window, &mut 0)?;
        let navigation =
            webview2_com::NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    link(None);
                    return Ok(());
                };
                let mut value = PWSTR::null();
                let read = args.Uri(&mut value);
                let target = super::take_pwstr_bounded(value, 8192, 8192);
                let mut redirect = Default::default();
                let direct =
                    read.is_ok() && args.IsRedirected(&mut redirect).is_ok() && !redirect.as_bool();
                if direct
                    && target
                        .as_deref()
                        .is_some_and(|url| policy.allows_navigation(url))
                {
                    link(None);
                    let mut id = 0;
                    if args.NavigationId(&mut id).is_ok() {
                        let _ = started.set(id);
                    }
                    return Ok(());
                }
                // The PDF viewer reports even a clicked link as automatic.
                let cancelled = args.SetCancel(true);
                link(target.as_deref().filter(|_| direct && cancelled.is_ok()));
                cancelled
            }));
        core.add_NavigationStarting(&navigation, &mut 0)?;
        let refused = env.CreateWebResourceResponse(
            None,
            403,
            w!("Denied"),
            w!("Cache-Control: no-store\r\nContent-Length: 0"),
        )?;
        core.cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        let handler =
            webview2_com::WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                args.SetResponse(&refused)?;
                let mut context = Default::default();
                args.ResourceContext(&mut context)?;
                if context != COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                    return Ok(());
                }
                let request = args.Request()?;
                let mut value = PWSTR::null();
                request.Uri(&mut value)?;
                let Some(url) = super::take_pwstr_bounded(value, 256, 256) else {
                    return Ok(());
                };
                if !permit.allows_navigation(&url) {
                    return Ok(());
                }
                request.Method(&mut value)?;
                if super::take_pwstr_bounded(value, 16, 16).as_deref() != Some("GET") {
                    return Ok(());
                }
                let mut source = Default::default();
                args.cast::<ICoreWebView2WebResourceRequestedEventArgs2>()?
                    .RequestedSourceKind(&mut source)?;
                if source != COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT {
                    return Ok(());
                }
                let headers = request.Headers()?;
                let destination = header(&headers, w!("Sec-Fetch-Dest"))?;
                let marker = header(&headers, w!("X-Zephium-Document"))?;
                if !first.admits(destination.as_deref(), marker.as_deref()) {
                    return Ok(());
                }
                let Some(doc) = permit.document.clone() else {
                    return Ok(());
                };
                let headers = HSTRING::from(format!(
                    "Content-Type: application/pdf\r\nContent-Disposition: inline\r\n\
                     Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
                     X-Content-Type-Options: nosniff\r\nContent-Length: {}",
                    doc.len
                ));
                let stream: IStream = Reader {
                    doc,
                    permit: permit.clone(),
                    position: Mutex::new(0),
                }
                .into();
                let response = env.CreateWebResourceResponse(&stream, 200, w!("OK"), &headers)?;
                args.SetResponse(&response)
            }));
        core.add_WebResourceRequested(&handler, &mut 0)?;
        core.cast::<ICoreWebView2_2>()?
            .NavigateWithWebResourceRequest(&initial)
    }
}

#[test]
fn only_a_presented_press_can_open_a_web_target() {
    for web in ["http://example.org/", "https://example.org/"] {
        assert!(link_target(true, true, Some(web)).is_some());
        assert!(link_target(false, true, Some(web)).is_none());
        assert!(link_target(true, false, Some(web)).is_none());
    }
    for refused in [
        "file:///private",
        "javascript:void(0)",
        "http://localhost/",
        "https://127.0.0.1/",
        "https://[::1]/",
        "https://asset.localhost/",
        "https://viewer.invalid/document.pdf",
        "custom:open",
        "about:blank",
    ] {
        assert!(link_target(true, true, Some(refused)).is_none());
    }
    assert!(link_target(true, true, None).is_none());
}

#[test]
fn missing_destination_requires_the_original_viewers_first_get() {
    let first = FirstRequest::new();
    let other = FirstRequest::new();
    // At interception only the headers on the supplied GET may be present.
    let headers = first.headers();
    let marker = headers.trim_end().strip_prefix("X-Zephium-Document: ");
    assert!(first.admits(None, marker));
    assert!(!first.admits(None, marker));
    assert!(!other.admits(None, marker));
    assert!(!FirstRequest::new().admits(None, None));
    for destination in ["iframe", "frame", "empty", ""] {
        let request = FirstRequest::new();
        assert!(!request.admits(Some(destination), Some(&request.marker)));
    }
    let explicit = FirstRequest::new();
    assert!(explicit.admits(Some("document"), None));
    assert!(!explicit.admits(None, Some(&explicit.marker)));
}

#[windows_core::implement(IStream)]
struct Reader {
    doc: crate::Document,
    permit: EventPermit,
    position: Mutex<u64>,
}

impl ISequentialStream_Impl for Reader_Impl {
    fn Read(&self, ptr: *mut c_void, count: u32, read: *mut u32) -> HRESULT {
        // SAFETY: COM supplies optional count storage and count writable bytes.
        if !read.is_null() {
            unsafe { read.write(0) }
        }
        if ptr.is_null() {
            return STG_E_INVALIDPOINTER;
        }
        let Ok(mut pos) = self.position.lock() else {
            return E_FAIL;
        };
        let mut copied = 0;
        let mut buf = vec![0; (count as usize).min(128 * 1024)];
        while copied < count && *pos < self.doc.len {
            if self.permit.active_token().is_none() {
                return E_ABORT;
            }
            let n = (self.doc.len - *pos)
                .min((count - copied) as u64)
                .min(buf.len() as u64) as usize;
            let Ok(size @ 1..) = self.doc.file.seek_read(&mut buf[..n], *pos) else {
                return E_FAIL;
            };
            // SAFETY: copied + size is bounded by the supplied destination count.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    buf.as_ptr(),
                    ptr.cast::<u8>().add(copied as usize),
                    size,
                )
            }
            copied += size as u32;
            *pos += size as u64;
        }
        if !read.is_null() {
            unsafe { read.write(copied) }
        }
        if copied == count {
            S_OK
        } else {
            S_FALSE
        }
    }
    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Reader_Impl {
    fn Seek(&self, delta: i64, origin: STREAM_SEEK, out: *mut u64) -> Result<()> {
        let mut pos = self
            .position
            .lock()
            .map_err(|_| windows_core::Error::from_hresult(E_FAIL))?;
        let base = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *pos,
            STREAM_SEEK_END => self.doc.len,
            _ => return Err(E_INVALIDARG.into()),
        };
        *pos = base.checked_add_signed(delta).ok_or(E_INVALIDARG)?;
        // SAFETY: optional position storage belongs to the caller.
        if !out.is_null() {
            unsafe { out.write(*pos) }
        }
        Ok(())
    }
    fn Stat(&self, out: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if out.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: COM supplies space for one STATSTG.
        unsafe {
            out.write(STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: self.doc.len,
                grfMode: STGM_READ,
                ..Default::default()
            })
        }
        Ok(())
    }
    fn Clone(&self) -> Result<IStream> {
        Err(E_NOTIMPL.into())
    }
    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn CopyTo(
        &self,
        _: windows_core::Ref<'_, IStream>,
        _: u64,
        _: *mut u64,
        _: *mut u64,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
