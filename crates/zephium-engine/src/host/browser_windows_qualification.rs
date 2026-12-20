//! Opt-in native boundary checks using disposable files and a loopback server.
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::num::NonZeroIsize;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::StateChangedEventHandler;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::*;
use wry::{WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

struct Host(HWND);
impl Host {
    fn new() -> Self {
        // The built-in window class needs no process-global registration.
        Self(unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                windows::core::w!("STATIC"),
                windows::core::w!("Zephium native qualification"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        })
    }
}
impl HasWindowHandle for Host {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = NonZeroIsize::new(self.0 .0 as isize).ok_or(HandleError::Unavailable)?;
        // This borrowed handle cannot outlive the owned native window.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(handle)))
        })
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}
fn until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready() {
        assert!(Instant::now() < deadline, "native boundary timed out");
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            MsgWaitForMultipleObjectsEx(None, 20, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}

#[test]
#[ignore = "requires installed WebView2; uses a disposable profile and inline pages"]
fn native_page_memory_survives_tab_switches() {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    let profile = tempfile::tempdir().unwrap();
    let host = Host::new();
    // A child view is only really visible inside a shown parent.
    unsafe {
        let _ = ShowWindow(host.0, SW_SHOWNOACTIVATE);
    }
    let mut context = wry::WebContext::new(Some(profile.path().to_owned()));
    let mut views = Vec::new();
    for _ in 0..2 {
        let loaded = Arc::new(Mutex::new(false));
        let page_loaded = loaded.clone();
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_visible(false)
            .with_focused(false)
            .with_html("<!doctype html><title>Memory fixture</title><iframe srcdoc='<p>Child frame</p>'></iframe>")
            .with_on_page_load_handler(move |event, _| {
                if matches!(event, wry::PageLoadEvent::Finished) {
                    *page_loaded.lock().unwrap() = true;
                }
            })
            .build_as_child(&host)
            .unwrap();
        until(|| *loaded.lock().unwrap());
        views.push(view);
    }
    let frames: Vec<_> = views
        .iter()
        .map(|view| crate::platform::imp::main_frame_id(view).unwrap())
        .collect();
    assert_ne!(frames[0], frames[1]);
    for turn in 0..12 {
        for (index, view) in views.iter().enumerate() {
            view.set_visible(index == turn % 2).unwrap();
        }
        let result = Rc::new(RefCell::new(None));
        let completed = result.clone();
        assert!(crate::platform::imp::sample_renderers(
            &views[0].environment(),
            move |renderers| *completed.borrow_mut() = Some(renderers),
        ));
        until(|| result.borrow().is_some());
        let renderers = result.borrow_mut().take().unwrap();
        for frame in &frames {
            assert!(
                renderers
                    .iter()
                    .any(|(bytes, pages)| *bytes > 0 && pages.contains(frame)),
                "memory sample must include both the visible and hidden page",
            );
        }
    }
}

#[test]
#[ignore = "requires installed WebView2; uses a disposable profile and loopback download"]
fn native_download_staging_and_media_capabilities() {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    let profile = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let host = Host::new();
    unsafe {
        let _ = ShowWindow(host.0, SW_SHOWNOACTIVATE);
    }
    let mut context = wry::WebContext::new(Some(profile.path().to_owned()));
    let destination = super::download_files::Destination::prepare(
        zephium_core::ids::DownloadId::generate(),
        output.path().join("fixture.txt"),
        None,
    )
    .unwrap();
    let payload = destination.payload();
    let result = Rc::new(RefCell::new(None::<Result<(), String>>));
    let callback = result.clone();
    let loaded = Arc::new(Mutex::new(false));
    let page_loaded = loaded.clone();
    let menu = Rc::new(RefCell::new(Vec::new()));
    let menu_report = menu.clone();
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(true)
        .with_focused(false)
        .with_devtools(false)
        .with_picture_in_picture_enabled(true)
        .with_native_context_menu_handler(move |_, args| {
            let items = unsafe { args.MenuItems() }.unwrap();
            let mut count = 0;
            unsafe { items.Count(&mut count) }.unwrap();
            for index in 0..count.min(64) {
                let item = unsafe { items.GetValueAtIndex(index) }.unwrap();
                let mut name = windows::core::PWSTR::null();
                unsafe { item.Name(&mut name) }.unwrap();
                if !name.is_null() {
                    let text = unsafe { name.to_string() }.unwrap();
                    unsafe {
                        windows::Win32::System::Com::CoTaskMemFree(Some(name.0.cast()));
                    }
                    if matches!(text.as_str(), "pictureInPciture" | "pictureInPicture") {
                        let mut command = 0;
                        unsafe { item.CommandId(&mut command) }.unwrap();
                        unsafe { args.SetSelectedCommandId(command) }.unwrap();
                    }
                    menu_report.borrow_mut().push(text);
                }
            }
            false
        })
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, wry::PageLoadEvent::Finished) && url.starts_with("http://127.0.0.1:")
            {
                *page_loaded.lock().unwrap() = true;
            }
        })
        .with_native_download_handler(move |_, args| {
            println!("DOWNLOAD_START");
            let outcome = (|| -> windows::core::Result<()> {
                let operation = unsafe { args.DownloadOperation()? };
                let state_result = callback.clone();
                let handler = StateChangedEventHandler::create(Box::new(move |operation, _| {
                    let Some(operation) = operation else {
                        return Ok(());
                    };
                    let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
                    unsafe {
                        operation.State(&mut state)?;
                    }
                    if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                        *state_result.borrow_mut() = Some(Ok(()));
                    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
                        unsafe {
                            operation.InterruptReason(&mut reason)?;
                        }
                        *state_result.borrow_mut() =
                            Some(Err(format!("native interrupt {}", reason.0)));
                    }
                    Ok(())
                }));
                let mut token = 0;
                unsafe {
                    operation.add_StateChanged(&handler, &mut token)?;
                    args.SetResultFilePath(&windows::core::HSTRING::from(payload.as_os_str()))?;
                    args.SetCancel(false)?;
                }
                Ok(())
            })();
            if let Err(error) = outcome {
                *callback.borrow_mut() = Some(Err(format!("destination API: {error}")));
            }
        })
        .build_as_child(&host)
        .unwrap();
    let capabilities = Arc::new(Mutex::new(None));
    let reported = capabilities.clone();
    view.evaluate_script_with_callback("JSON.stringify({video:document.pictureInPictureEnabled,request:typeof HTMLVideoElement.prototype.requestPictureInPicture,document:typeof documentPictureInPicture})", move |value| {
        *reported.lock().unwrap() = Some(value);
    }).unwrap();
    until(|| capabilities.lock().unwrap().is_some());
    println!(
        "PIP_CAPABILITIES {}",
        capabilities.lock().unwrap().as_ref().unwrap()
    );
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = format!(
        "http://127.0.0.1:{}/fixture",
        listener.local_addr().unwrap().port()
    );
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Ok((mut socket, _)) = listener.accept() {
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = [0; 4096];
                let count = socket.read(&mut request).unwrap();
                if String::from_utf8_lossy(&request[..count]).starts_with("GET / HTTP") {
                    socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 15\r\nConnection: close\r\n\r\n<!doctype html>").unwrap();
                    continue;
                }
                if !String::from_utf8_lossy(&request[..count]).starts_with("GET /fixture HTTP") {
                    socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=fixture.txt\r\nContent-Length: 8\r\nConnection: close\r\n\r\ndownload").unwrap();
                println!("DOWNLOAD_RESPONSE");
                return;
            }
            assert!(Instant::now() < deadline, "fixture received no request");
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    view.load_url(address.trim_end_matches("fixture")).unwrap();
    until(|| *loaded.lock().unwrap());
    view.evaluate_script("location.href='/fixture'").unwrap();
    until(|| result.borrow().is_some());
    server.join().unwrap();
    assert_eq!(result.borrow_mut().take().unwrap(), Ok(()));
    let (saved, receipt) = destination.finish("http://127.0.0.1", Some(8)).unwrap();
    assert_eq!(std::fs::read(&saved).unwrap(), b"download");
    super::download_files::verify_file(&saved, &receipt).unwrap();
    let pip = protocol(
        &view,
        "Runtime.evaluate",
        serde_json::json!({
            "expression": r#"(async () => {
          const c = document.createElement('canvas'); c.width=32; c.height=32;
          const paint = () => c.getContext('2d').fillRect(0,0,32,32);
          const timer = setInterval(paint, 30); paint();
          const stream = c.captureStream(30);
          const v = document.createElement('video'); v.muted=true; v.srcObject=stream;
          v.style.cssText='position:fixed;left:0;top:0;width:320px;height:240px';
          document.body.append(v);
          try {
            await v.play(); await v.requestPictureInPicture();
            const opened = document.pictureInPictureElement === v;
            await document.exitPictureInPicture();
            return opened && !document.pictureInPictureElement;
          } finally { window.stopFixtureVideo = () => { clearInterval(timer); stream.getTracks().forEach(t => t.stop()); v.remove(); }; }
        })()"#,
            "awaitPromise": true, "returnByValue": true, "userGesture": true
        }),
    );
    println!("PIP_ROUNDTRIP {pip}");
    assert_eq!(
        pip.pointer("/result/value"),
        Some(&serde_json::Value::Bool(true))
    );
    for kind in ["mousePressed", "mouseReleased"] {
        protocol(
            &view,
            "Input.dispatchMouseEvent",
            serde_json::json!({
                "type": kind, "x": 50, "y": 50, "button": "right", "clickCount": 1
            }),
        );
    }
    until(|| !menu.borrow().is_empty());
    println!("VIDEO_MENU {:?}", menu.borrow());
    assert!(menu.borrow().iter().any(|name| {
        matches!(name.as_str(), "pictureInPciture" | "pictureInPicture")
            && super::page_open::windows_menu_item_allowed(name)
    }));
    let menu_pip = protocol(
        &view,
        "Runtime.evaluate",
        serde_json::json!({
            "expression": r#"(async () => {
            const until = performance.now() + 5000;
            while (!document.pictureInPictureElement && performance.now() < until)
                await new Promise(resolve => setTimeout(resolve, 16));
            if (!document.pictureInPictureElement) return false;
            await document.exitPictureInPicture(); return true;
        })()"#,
            "awaitPromise": true, "returnByValue": true
        }),
    );
    assert_eq!(
        menu_pip.pointer("/result/value"),
        Some(&serde_json::Value::Bool(true))
    );
    view.evaluate_script("document.querySelector('video').muted=false")
        .unwrap();
    view.set_visible(false).unwrap();
    let automatic = include_str!("../platform/automatic_pip.js");
    crate::platform::imp::automatic_pip(
        &view,
        format!("({automatic})('leave',1)"),
        Rc::new(|| true),
    );
    let opened = protocol(
        &view,
        "Runtime.evaluate",
        serde_json::json!({
            "expression": "(async()=>{const end=performance.now()+5000;while(!document.pictureInPictureElement&&performance.now()<end)await new Promise(r=>setTimeout(r,30));return !!document.pictureInPictureElement})()",
            "awaitPromise":true,"returnByValue":true,
        }),
    );
    assert_eq!(
        opened.pointer("/result/value"),
        Some(&serde_json::Value::Bool(true)),
        "hidden-tab automatic PiP: {opened}"
    );
    view.set_visible(true).unwrap();
    crate::platform::imp::automatic_pip(
        &view,
        format!("({automatic})('return',2)"),
        Rc::new(|| true),
    );
    let closed = protocol(
        &view,
        "Runtime.evaluate",
        serde_json::json!({
            "expression": "(async()=>{const end=performance.now()+5000;while(document.pictureInPictureElement&&performance.now()<end)await new Promise(r=>setTimeout(r,30));return !document.pictureInPictureElement})()",
            "awaitPromise":true,"returnByValue":true,
        }),
    );
    assert_eq!(
        closed.pointer("/result/value"),
        Some(&serde_json::Value::Bool(true)),
        "automatic PiP return: {closed}"
    );
    view.evaluate_script("window.stopFixtureVideo()").unwrap();
    let mut process_id = 0;
    unsafe { view.webview().BrowserProcessId(&mut process_id) }.unwrap();
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process_id) }.unwrap();
    let _process = unsafe { OwnedHandle::from_raw_handle(process.0) };
    drop(view);
    drop(context);
    until(
        || unsafe { WaitForSingleObject(process, 0) } == windows::Win32::Foundation::WAIT_OBJECT_0,
    );
    profile.close().unwrap();
    // The native writer must not remove provenance after reporting completion
    // or while its browser process exits.
    super::download_files::verify_file(&saved, &receipt).unwrap();
    unsafe {
        windows::Win32::System::Com::CoUninitialize();
    }
}

fn protocol(view: &wry::WebView, method: &str, parameters: serde_json::Value) -> serde_json::Value {
    let result = Rc::new(RefCell::new(None));
    let reported = result.clone();
    let handler = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
        move |status, response| {
            *reported.borrow_mut() = Some(status.map(|_| response));
            Ok(())
        },
    ));
    unsafe {
        view.webview()
            .CallDevToolsProtocolMethod(
                &windows::core::HSTRING::from(method),
                &windows::core::HSTRING::from(parameters.to_string()),
                &handler,
            )
            .unwrap();
    }
    until(|| result.borrow().is_some());
    let response = result.borrow_mut().take().unwrap().unwrap();
    serde_json::from_str(&response).unwrap()
}

#[test]
#[ignore = "requires installed WebView2; uses disposable image fixtures and downloads"]
fn native_resource_save_reaches_broker_only_for_current_foreground_menu() {
    use std::cell::Cell;
    use windows::core::Interface;
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    for (link, policy, foreground, stale, expected) in [
        (false, wry::DownloadPolicy::UseHandlers, true, false, true),
        (true, wry::DownloadPolicy::UseHandlers, true, false, true),
        (false, wry::DownloadPolicy::UseHandlers, false, false, false),
        (false, wry::DownloadPolicy::UseHandlers, true, true, false),
        (
            false,
            wry::DownloadPolicy::DenyWithoutMetadata,
            true,
            false,
            false,
        ),
    ] {
        let profile = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let host = Host::new();
        unsafe {
            let _ = ShowWindow(host.0, SW_SHOWNOACTIVATE);
        }
        let destination = super::download_files::Destination::prepare(
            zephium_core::ids::DownloadId::generate(),
            output
                .path()
                .join(if link { "fixture.txt" } else { "image.png" }),
            None,
        )
        .unwrap();
        let payload = destination.payload();
        let navigation = crate::navigation_epoch::NavigationEpochTracker::new();
        navigation.begin("https://fixture.example/image").unwrap();
        let resource = Rc::new(super::page_open::ResourceSave::default());
        let menu_resource = resource.clone();
        let save_resource = resource.clone();
        let download_resource = resource.clone();
        let menu_navigation = navigation.clone();
        let save_navigation = navigation.clone();
        let download_navigation = navigation.clone();
        let loaded = Rc::new(Cell::new(false));
        let page_loaded = loaded.clone();
        let selected = Rc::new(Cell::new(false));
        let chosen = selected.clone();
        let finished = Rc::new(RefCell::new(None));
        let completed = finished.clone();
        let started = Rc::new(Cell::new(false));
        let download_started = started.clone();
        let save_decisions = Rc::new(RefCell::new(Vec::new()));
        let decisions = save_decisions.clone();
        let mut context = wry::WebContext::new(Some(profile.path().to_owned()));
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_download_policy(policy)
            .with_on_page_load_handler(move |event, _| {
                if matches!(event, wry::PageLoadEvent::Finished) { page_loaded.set(true); }
            })
            .with_html(if link {
                "<a style='display:block;width:200px;height:200px' href='data:text/plain;base64,Zml4dHVyZQ=='>Save link fixture</a>"
            } else {
                "<img style='width:200px;height:200px' src='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jD1sAAAAASUVORK5CYII='>"
            })
            .with_native_context_menu_handler(move |_, args| {
                menu_resource.menu(&menu_navigation, args, true);
                if stale { menu_navigation.begin("https://fixture.example/replaced").unwrap(); }
                let items = unsafe { args.MenuItems() }.unwrap();
                let mut count = 0;
                unsafe { items.Count(&mut count) }.unwrap();
                for index in 0..count {
                    let item = unsafe { items.GetValueAtIndex(index) }.unwrap();
                    let mut name = windows::core::PWSTR::null();
                    unsafe { item.Name(&mut name) }.unwrap();
                    let text = unsafe { name.to_string() }.unwrap();
                    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(name.0.cast())) };
                    if text == if link { "saveLinkAs" } else { "saveImageAs" } {
                        let mut command = 0;
                        unsafe { item.CommandId(&mut command).unwrap(); args.SetSelectedCommandId(command).unwrap(); }
                        chosen.set(true);
                    }
                }
                false
            })
            .with_native_resource_save_handler(move |_| {
                save_resource.authorize(&save_navigation, foreground)
            })
            .with_native_download_handler(move |_, args| {
                assert!(download_resource.take_download(&download_navigation), "Save As must request a destination picker");
                assert!(!download_resource.take_download(&download_navigation), "the picker request is consumed exactly once");
                download_started.set(true);
                let operation = unsafe { args.DownloadOperation() }.unwrap();
                let completed = completed.clone();
                let handler = StateChangedEventHandler::create(Box::new(move |operation, _| {
                    let Some(operation) = operation else { return Ok(()); };
                    let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
                    unsafe { operation.State(&mut state)?; }
                    if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                        *completed.borrow_mut() = Some(true);
                    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                        *completed.borrow_mut() = Some(false);
                    }
                    Ok(())
                }));
                let mut token = 0;
                unsafe {
                    operation.add_StateChanged(&handler, &mut token).unwrap();
                    args.SetResultFilePath(&windows::core::HSTRING::from(payload.as_os_str())).unwrap();
                    args.SetCancel(false).unwrap();
                }
            })
            .build_as_child(&host).unwrap();
        let core = view.webview().cast::<ICoreWebView2_25>().unwrap();
        let mut token = 0;
        unsafe {
            core.add_SaveAsUIShowing(
                &webview2_com::SaveAsUIShowingEventHandler::create(Box::new(move |_, args| {
                    let args = args.unwrap();
                    let mut cancelled = windows::core::BOOL::default();
                    let mut suppressed = windows::core::BOOL::default();
                    args.Cancel(&mut cancelled)?;
                    args.SuppressDefaultDialog(&mut suppressed)?;
                    decisions
                        .borrow_mut()
                        .push((cancelled.as_bool(), suppressed.as_bool()));
                    Ok(())
                })),
                &mut token,
            )
            .unwrap();
        }
        until(|| loaded.get());
        protocol(
            &view,
            "Runtime.evaluate",
            serde_json::json!({
            "expression":"new Promise(r=>{let i=document.querySelector('img');if(!i||i.complete)r(true);else i.onload=()=>r(true)})",
                "awaitPromise":true
            }),
        );
        // A Save As without a menu or an explicit browser command remains denied.
        let result = Rc::new(Cell::new(false));
        let done = result.clone();
        unsafe {
            core.ShowSaveAsUI(&webview2_com::ShowSaveAsUICompletedHandler::create(
                Box::new(move |_, _| {
                    done.set(true);
                    Ok(())
                }),
            ))
            .unwrap();
        }
        until(|| result.get());
        assert_eq!(save_decisions.borrow().as_slice(), &[(true, true)]);
        save_decisions.borrow_mut().clear();
        for kind in ["mousePressed", "mouseReleased"] {
            protocol(
                &view,
                "Input.dispatchMouseEvent",
                serde_json::json!({
                    "type":kind,"x":50,"y":50,"button":"right","clickCount":1
                }),
            );
        }
        until(|| selected.get());
        until(|| !save_decisions.borrow().is_empty());
        assert_eq!(save_decisions.borrow().as_slice(), &[(!expected, true)]);
        if expected {
            until(|| finished.borrow().is_some());
            assert_eq!(*finished.borrow(), Some(true));
            let (saved, receipt) = destination.finish("https://fixture.example", None).unwrap();
            let bytes = std::fs::read(&saved).unwrap();
            if link {
                assert_eq!(bytes, b"fixture");
            } else {
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            }
            super::download_files::verify_file(&saved, &receipt).unwrap();
        }
        assert_eq!(started.get(), expected);
    }
}

fn probe_pump_for(duration: Duration) {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            MsgWaitForMultipleObjectsEx(None, 20, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}

fn probe_eval(view: &wry::WebView, expression: &str) -> serde_json::Value {
    let response = protocol(
        view,
        "Runtime.evaluate",
        serde_json::json!({
            "expression": expression,
            "awaitPromise": true,
            "returnByValue": true,
        }),
    );
    assert!(
        response.get("exceptionDetails").is_none(),
        "probe script failed: {response}"
    );
    response
        .pointer("/result/value")
        .cloned()
        .unwrap_or(serde_json::Value::Null)
}

fn probe_view(context: &mut wry::WebContext, host: &Host, url: &str) -> wry::WebView {
    let loaded = Arc::new(Mutex::new(false));
    let page_loaded = loaded.clone();
    let view = WebViewBuilder::new_with_web_context(context)
        .with_visible(false)
        .with_focused(false)
        .with_devtools(false)
        .with_on_page_load_handler(move |event, loaded_url| {
            if matches!(event, wry::PageLoadEvent::Finished)
                && loaded_url.starts_with("http://127.0.0.1:")
            {
                *page_loaded.lock().unwrap() = true;
            }
        })
        .build_as_child(host)
        .unwrap();
    view.load_url(url).unwrap();
    until(|| *loaded.lock().unwrap());
    view
}

fn probe_write(view: &wry::WebView, value: &str) {
    let literal = serde_json::to_string(value).unwrap();
    let script = format!(
        r#"(async () => {{
            document.cookie = 'zephium_probe=' + encodeURIComponent({literal}) + '; Max-Age=3600; Path=/';
            localStorage.setItem('zephium_probe', {literal});
            await new Promise((resolve, reject) => {{
                const request = indexedDB.open('zephium_probe', 1);
                request.onupgradeneeded = () => request.result.createObjectStore('kv');
                request.onsuccess = () => {{
                    const db = request.result;
                    const tx = db.transaction('kv', 'readwrite');
                    tx.objectStore('kv').put({literal}, 'key');
                    tx.oncomplete = () => {{ db.close(); resolve(); }};
                    tx.onerror = () => reject(tx.error);
                }};
                request.onerror = () => reject(request.error);
            }});
            return true;
        }})()"#
    );
    assert_eq!(probe_eval(view, &script), serde_json::Value::Bool(true));
}

fn probe_read(view: &wry::WebView) -> (String, Option<String>, Option<String>) {
    let script = r#"(async () => {
        const cookie = document.cookie;
        const local = localStorage.getItem('zephium_probe');
        const readIdb = () => new Promise((resolve) => {
            const request = indexedDB.open('zephium_probe');
            request.onerror = () => resolve(null);
            request.onsuccess = () => {
                const db = request.result;
                try {
                    const tx = db.transaction('kv', 'readonly');
                    const get = tx.objectStore('kv').get('key');
                    get.onsuccess = () => { db.close(); resolve(get.result ?? null); };
                    get.onerror = () => { db.close(); resolve(null); };
                } catch (_) {
                    db.close();
                    resolve(null);
                }
            };
        });
        let idb = null;
        if (typeof indexedDB.databases === 'function') {
            const names = await indexedDB.databases();
            if (names.some((db) => db.name === 'zephium_probe')) {
                idb = await readIdb();
            }
        }
        return JSON.stringify({ cookie, local, idb });
    })()"#;
    let raw = probe_eval(view, script);
    let raw = raw.as_str().expect("probe read returns JSON text");
    let parsed: serde_json::Value = serde_json::from_str(raw).unwrap();
    (
        parsed["cookie"].as_str().unwrap_or_default().to_owned(),
        parsed["local"].as_str().map(str::to_owned),
        parsed["idb"].as_str().map(str::to_owned),
    )
}

fn probe_server() -> (
    String,
    Arc<std::sync::atomic::AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = format!(
        "http://127.0.0.1:{}/",
        listener.local_addr().unwrap().port()
    );
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopping = stop.clone();
    let handle = std::thread::spawn(move || {
        while !stopping.load(std::sync::atomic::Ordering::Acquire) {
            match listener.accept() {
                Ok((mut socket, _)) => {
                    let _ = socket.set_nonblocking(false);
                    let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = socket.set_write_timeout(Some(Duration::from_secs(2)));
                    let mut request = [0u8; 8192];
                    let _ = socket.read(&mut request);
                    let body = b"<!doctype html><html><head><title>Isolation probe</title></head><body>probe</body></html>";
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(head.as_bytes());
                    let _ = socket.write_all(body);
                    let _ = socket.flush();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    (address, stop, handle)
}

#[test]
#[ignore = "requires an interactive Windows desktop and installed WebView2; disposable Space isolation probe"]
fn native_space_isolation_cookies_local_storage_and_indexeddb_probe() {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    let root = tempfile::tempdir().unwrap();
    let folder_a = root.path().join("space-a");
    let folder_b = root.path().join("space-b");
    let (url, stop, server) = probe_server();
    let host = Host::new();
    unsafe {
        let _ = ShowWindow(host.0, SW_SHOWNOACTIVATE);
    }

    {
        let mut context_a = wry::WebContext::new(Some(folder_a.clone()));
        let view_a = probe_view(&mut context_a, &host, &url);
        probe_write(&view_a, "alpha");
        let (cookie, local, idb) = probe_read(&view_a);
        assert!(cookie.contains("zephium_probe=alpha"), "{cookie:?}");
        assert_eq!(local.as_deref(), Some("alpha"));
        assert_eq!(idb.as_deref(), Some("alpha"));

        let mut context_b = wry::WebContext::new(Some(folder_b.clone()));
        let view_b = probe_view(&mut context_b, &host, &url);
        let (cookie, local, idb) = probe_read(&view_b);
        assert!(
            !cookie.contains("zephium_probe="),
            "Space B must not see Space A's cookie: {cookie:?}"
        );
        assert_eq!(local, None, "Space B must not see Space A's localStorage");
        assert_eq!(idb, None, "Space B must not see Space A's IndexedDB");
        probe_write(&view_b, "beta");
        let (cookie, local, idb) = probe_read(&view_b);
        assert!(cookie.contains("zephium_probe=beta"), "{cookie:?}");
        assert_eq!(local.as_deref(), Some("beta"));
        assert_eq!(idb.as_deref(), Some("beta"));

        let (cookie, local, idb) = probe_read(&view_a);
        assert!(cookie.contains("zephium_probe=alpha"), "{cookie:?}");
        assert_eq!(local.as_deref(), Some("alpha"));
        assert_eq!(idb.as_deref(), Some("alpha"));

        drop(view_a);
        drop(context_a);
        drop(view_b);
        drop(context_b);
    }
    probe_pump_for(Duration::from_millis(800));

    {
        let mut context_a = wry::WebContext::new(Some(folder_a.clone()));
        let view_a = probe_view(&mut context_a, &host, &url);
        let (cookie, local, idb) = probe_read(&view_a);
        assert!(cookie.contains("zephium_probe=alpha"), "{cookie:?}");
        assert_eq!(local.as_deref(), Some("alpha"));
        assert_eq!(idb.as_deref(), Some("alpha"));

        let mut context_b = wry::WebContext::new(Some(folder_b.clone()));
        let view_b = probe_view(&mut context_b, &host, &url);
        let (cookie, local, idb) = probe_read(&view_b);
        assert!(cookie.contains("zephium_probe=beta"), "{cookie:?}");
        assert_eq!(local.as_deref(), Some("beta"));
        assert_eq!(idb.as_deref(), Some("beta"));

        drop(view_a);
        drop(context_a);
        drop(view_b);
        drop(context_b);
    }
    probe_pump_for(Duration::from_millis(500));
    stop.store(true, std::sync::atomic::Ordering::Release);
    let _ = server.join();
    drop(host);
    root.close().unwrap();
    unsafe {
        windows::Win32::System::Com::CoUninitialize();
    }
}

#[test]
#[ignore = "requires installed WebView2; verifies DoH Local State + manual proxy flags in a disposable profile"]
fn native_doh_local_state_and_proxy_args_probe() {
    use zephium_core::network::{
        DnsConfig, DohFallback, DohMode, NetworkConfig, NetworkProxyConfig, ProxyEndpoint,
        ProxyMode, ProxyProtocol, ValidatedBypassList,
    };

    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy_port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let saw_proxy_request = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let saw_bg = saw_proxy_request.clone();
    let stop_bg = stop.clone();
    let proxy_server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !stop_bg.load(std::sync::atomic::Ordering::Acquire) && Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.contains("proxy-probe.invalid") {
                        saw_bg.store(true, std::sync::atomic::Ordering::Release);
                    }
                    let body = "<!doctype html><title>via-proxy</title><h1>proxied</h1>";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let profile_dir = tempfile::tempdir().unwrap();
    let config = NetworkConfig {
        dns: DnsConfig {
            mode: DohMode::Preset,
            fallback: DohFallback::Secure,
            preset_id: Some("cloudflare".into()),
            nextdns_profile_id: None,
            custom_url: None,
        },
        proxy: NetworkProxyConfig {
            mode: ProxyMode::Manual,
            protocol: ProxyProtocol::Http,
            endpoint: Some(ProxyEndpoint::new("127.0.0.1", proxy_port).unwrap()),
            bypass_list: ValidatedBypassList::parse("<-loopback>").unwrap(),
            auth: None,
            remote_dns_over_socks5: false,
            pac_url: None,
        },
    };
    crate::network::sync_local_state_doh(profile_dir.path(), &config).unwrap();
    let merged_args = config.merge_webview2_arguments("--disable-features=msWebOOUI,msPdfOOUI");

    let host = Host::new();
    let loaded = Arc::new(Mutex::new(false));
    let page_loaded = loaded.clone();
    let mut context = wry::WebContext::new(Some(profile_dir.path().to_owned()));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_focused(false)
        .with_additional_browser_args(merged_args)
        .with_url("http://proxy-probe.invalid/")
        .with_on_page_load_handler(move |event, _| {
            if matches!(event, wry::PageLoadEvent::Finished) {
                *page_loaded.lock().unwrap() = true;
            }
        })
        .build_as_child(&host)
        .unwrap();

    until(|| {
        *loaded.lock().unwrap() && saw_proxy_request.load(std::sync::atomic::Ordering::Acquire)
    });
    assert!(
        saw_proxy_request.load(std::sync::atomic::Ordering::Acquire),
        "WebView2 159 must route non-bypassed traffic through --proxy-server"
    );

    drop(view);
    drop(context);
    probe_pump_for(Duration::from_millis(400));

    // Confirm EBWebView/Local State retained our DoH configuration after runtime launch.
    let local_state_bytes = std::fs::read(profile_dir.path().join("EBWebView").join("Local State"))
        .expect("EBWebView/Local State exists");
    let local_state: serde_json::Value = serde_json::from_slice(&local_state_bytes).unwrap();
    assert_eq!(local_state["dns_over_https"]["mode"], "secure");
    assert_eq!(
        local_state["dns_over_https"]["templates"],
        "https://cloudflare-dns.com/dns-query"
    );

    stop.store(true, std::sync::atomic::Ordering::Release);
    let _ = proxy_server.join();
    drop(host);
    // Retry tempdir cleanup briefly while WebView2 browser process finishes exiting.
    for _ in 0..30 {
        if std::fs::remove_dir_all(profile_dir.path()).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    unsafe {
        windows::Win32::System::Com::CoUninitialize();
    }
}

const AUTOFILL_FIXTURE: &str = r#"<!doctype html><html><head><title>Autofill probe</title>
<style>
  #modal { position: fixed; inset: 10% 15%; padding: 16px; background: #fff; }
  input { display: block; margin: 6px 0; width: 260px; height: 24px; }
</style></head><body>
<div id="modal" role="dialog" aria-modal="true">
  <form id="signup"><input id="email" type="email" placeholder="Your email" autocomplete="email"></form>
  <form id="login"><input id="user" name="username" autocomplete="username"><input id="pw" type="password" autocomplete="current-password"></form>
  <form id="card"><input id="ccname" autocomplete="cc-name"><input id="ccnum" autocomplete="cc-number"><input id="ccexp" autocomplete="cc-exp"><input id="cvv" name="cvv" autocomplete="cc-csc"></form>
</div>
<script>
  window.__events = [];
  for (const el of document.querySelectorAll("input")) {
    for (const type of ["input", "change"]) {
      el.addEventListener(type, (e) => window.__events.push(`${el.id}:${type}:${e instanceof InputEvent ? "InputEvent" : "Event"}`));
    }
  }
</script></body></html>"#;

/// Serves one fixed page on loopback until stopped.
fn fixture_server(
    body: &'static str,
) -> (
    String,
    Arc<std::sync::atomic::AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = format!(
        "http://127.0.0.1:{}/",
        listener.local_addr().unwrap().port()
    );
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopping = stop.clone();
    let handle = std::thread::spawn(move || {
        while !stopping.load(std::sync::atomic::Ordering::Acquire) {
            match listener.accept() {
                Ok((mut socket, _)) => {
                    let _ = socket.set_nonblocking(false);
                    let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut request = [0u8; 8192];
                    let _ = socket.read(&mut request);
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(head.as_bytes());
                    let _ = socket.write_all(body.as_bytes());
                    let _ = socket.flush();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    (address, stop, handle)
}

/// Focuses one fixture field and returns the field id the page script
/// queued for it, exactly as the host's drain would read it.
fn autofill_focus(view: &wry::WebView, nonce: &str, element: &str) -> String {
    let script = format!(
        r#"(() => {{
            globalThis[{nonce:?}].drain();
            document.getElementById({element:?}).focus();
            return globalThis[{nonce:?}].drain();
        }})()"#
    );
    let mut queued = String::new();
    until(|| {
        queued = probe_eval(view, &script)
            .as_str()
            .unwrap_or("[]")
            .to_owned();
        queued != "[]"
    });
    let events: Vec<serde_json::Value> = serde_json::from_str(&queued).unwrap();
    let focus = events
        .iter()
        .rev()
        .find(|event| event["kind"] == "focus")
        .expect("focusing an autofill field queues a focus event");
    focus["fieldId"].as_str().unwrap().to_owned()
}

/// Moves focus off the page field, as clicking the chrome dropdown does.
fn autofill_blur(view: &wry::WebView) {
    probe_eval(
        view,
        "document.activeElement && document.activeElement.blur(); true",
    );
}

/// Runs one fill through the production script builder, WebView2
/// `ExecuteScript` and the production result parser.
fn autofill_execute(
    view: &wry::WebView,
    nonce: &str,
    payload: &super::autofill::AutofillFillPayload,
) -> super::autofill::AutofillFillOutcome {
    let script = super::autofill::fill_script(nonce, payload);
    let result = Arc::new(Mutex::new(None));
    let reported = result.clone();
    view.evaluate_script_with_callback(script.as_str(), move |raw| {
        *reported.lock().unwrap() = Some(super::autofill::parse_fill_result(&raw));
    })
    .unwrap();
    until(|| result.lock().unwrap().is_some());
    let outcome = result.lock().unwrap().take().unwrap();
    outcome
}

fn fixture_value(view: &wry::WebView, element: &str) -> String {
    probe_eval(view, &format!("document.getElementById({element:?}).value"))
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
#[ignore = "requires an interactive Windows desktop and installed WebView2; disposable autofill probe"]
fn native_autofill_fills_a_fixed_modal_after_the_field_loses_focus() {
    use super::autofill::{AutofillFillOutcome, AutofillFillPayload, AutofillSlot};

    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    let profile = tempfile::tempdir().unwrap();
    let (address, stop, server) = fixture_server(AUTOFILL_FIXTURE);
    let host = Host::new();
    unsafe {
        let _ = ShowWindow(host.0, SW_SHOW);
    }
    let (slot, script) = AutofillSlot::new_enabled();
    let nonce = slot.probe_nonce().to_owned();
    let mut context = wry::WebContext::new(Some(profile.path().to_owned()));
    let loaded = Arc::new(Mutex::new(false));
    let page_loaded = loaded.clone();
    // Installed the way production views install it: main frame only.
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(true)
        .with_focused(true)
        .with_devtools(false)
        .with_initialization_script_for_main_only(&script, true)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, wry::PageLoadEvent::Finished) && url.starts_with("http://127.0.0.1:")
            {
                *page_loaded.lock().unwrap() = true;
            }
        })
        .build_as_child(&host)
        .unwrap();
    view.load_url(&address).unwrap();
    until(|| *loaded.lock().unwrap());
    view.focus().unwrap();

    // Email in a fixed modal, filled after the field lost focus to the dropdown.
    let email_field = autofill_focus(&view, &nonce, "email");
    autofill_blur(&view);
    let outcome = autofill_execute(
        &view,
        &nonce,
        &AutofillFillPayload::Form {
            field_id: Some(email_field.clone()),
            value: "probe@example.test".to_owned(),
        },
    );
    assert_eq!(outcome, AutofillFillOutcome::Filled);
    assert_eq!(fixture_value(&view, "email"), "probe@example.test");
    let events = probe_eval(&view, "window.__events.join(',')");
    let events = events.as_str().unwrap();
    assert!(events.contains("email:input:InputEvent"), "{events}");
    assert!(events.contains("email:change:Event"), "{events}");
    assert_eq!(
        probe_eval(&view, "document.activeElement && document.activeElement.id"),
        serde_json::json!("email"),
        "focus returns to the filled field"
    );
    // A fill restores focus without the script offering the list again.
    probe_pump_for(Duration::from_millis(200));
    let requeued = probe_eval(&view, &format!("globalThis[{nonce:?}].drain()"));
    assert!(
        !requeued.as_str().unwrap_or("[]").contains("\"focus\""),
        "a fill must not re-open suggestions: {requeued}"
    );

    // A field id the page never issued is refused, never guessed.
    let outcome = autofill_execute(
        &view,
        &nonce,
        &AutofillFillPayload::Form {
            field_id: Some("f9999".to_owned()),
            value: "x".to_owned(),
        },
    );
    assert_eq!(outcome, AutofillFillOutcome::StaleTarget);

    // Saved login: username and password together.
    let user_field = autofill_focus(&view, &nonce, "user");
    autofill_blur(&view);
    let outcome = autofill_execute(
        &view,
        &nonce,
        &AutofillFillPayload::Password {
            field_id: Some(user_field),
            username: "probe-user".to_owned(),
            password: zeroize::Zeroizing::new("probe-secret".to_owned()),
        },
    );
    assert_eq!(outcome, AutofillFillOutcome::Filled);
    assert_eq!(fixture_value(&view, "user"), "probe-user");
    assert_eq!(fixture_value(&view, "pw"), "probe-secret");

    // Saved card: name, number and expiry; the CVV stays empty.
    let card_field = autofill_focus(&view, &nonce, "ccnum");
    autofill_blur(&view);
    let outcome = autofill_execute(
        &view,
        &nonce,
        &AutofillFillPayload::Payment {
            field_id: Some(card_field),
            cardholder_name: "Probe Person".to_owned(),
            pan: zeroize::Zeroizing::new("4111111111111111".to_owned()),
            exp_month: 7,
            exp_year: 2031,
        },
    );
    assert_eq!(outcome, AutofillFillOutcome::Filled);
    assert_eq!(fixture_value(&view, "ccname"), "Probe Person");
    assert_eq!(fixture_value(&view, "ccnum"), "4111111111111111");
    assert_eq!(fixture_value(&view, "ccexp"), "07/31");
    assert_eq!(fixture_value(&view, "cvv"), "", "CVV is never filled");

    drop(view);
    drop(context);
    stop.store(true, std::sync::atomic::Ordering::Release);
    server.join().unwrap();
    drop(host);
    probe_pump_for(Duration::from_millis(300));
    drop(profile);
}
