//! Serve the main document to this controller alone. No virtual directory,
//! file origin, listener, or data shared through the browser cache.
use crate::host::permits::EventPermit;
use std::{ffi::c_void, os::windows::fs::FileExt, sync::Mutex};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::{Foundation::*, System::Com::*};
use windows_core::{w, Interface, Result, HRESULT, HSTRING, PWSTR};
use wry::WebViewExtWindows;

pub(crate) fn install(
    view: &wry::WebView,
    permit: EventPermit,
    link: impl Fn(String) + 'static,
) -> Result<()> {
    let core = view.webview();
    let env = view.environment();
    // SAFETY: all registration and event operations are on the owning STA.
    unsafe {
        core.Settings()?.SetIsScriptEnabled(false)?;
        let policy = permit.clone();
        let navigation =
            webview2_com::NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut value = PWSTR::null();
                args.Uri(&mut value)?;
                let target = super::take_pwstr_bounded(value, 8192, 8192);
                if target
                    .as_ref()
                    .is_some_and(|url| policy.allows_navigation(url))
                {
                    return Ok(());
                }
                args.SetCancel(true)?;
                let mut user = Default::default();
                let mut redirect = Default::default();
                args.IsUserInitiated(&mut user)?;
                args.IsRedirected(&mut redirect)?;
                if user.as_bool()
                    && !redirect.as_bool()
                    && let Some(url) = target
                {
                    link(url)
                }
                Ok(())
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
        let handler = webview2_com::WebResourceRequestedEventHandler::create(Box::new(
            move |_, args| {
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
                request
                    .Headers()?
                    .GetHeader(w!("Sec-Fetch-Dest"), &mut value)?;
                if super::take_pwstr_bounded(value, 32, 32).as_deref() != Some("document") {
                    return Ok(());
                }
                let Some(doc) = permit.document.clone() else {
                    return Ok(());
                };
                let headers=HSTRING::from(format!("Content-Type: application/pdf\r\nContent-Disposition: inline\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}",doc.len));
                let stream: IStream = Reader {
                    doc,
                    permit: permit.clone(),
                    position: Mutex::new(0),
                }
                .into();
                let response = env.CreateWebResourceResponse(&stream, 200, w!("OK"), &headers)?;
                args.SetResponse(&response)
            },
        ));
        core.add_WebResourceRequested(&handler, &mut 0)
    }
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
