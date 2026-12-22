//! Uses the physical qualifier's hidden parent, STA pump and the engine's
//! real filter registration. No remote debugger or page messaging.
use super::*;
use crate::platform::windows::{attest_environment, tab_preview, take_pwstr_bounded};
use std::path::Path;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Profile7, ICoreWebView2_13, ICoreWebView2_8,
};
use webview2_com::{NavigationStartingEventHandler, ProfileAddBrowserExtensionCompletedHandler};
use windows_core::HSTRING;

#[path = "common.rs"]
mod common;
use common::{admit, Page, Run, LITE, OBSERVE, REJECT, STYLE};

struct Browser(WebView);
impl Page for Browser {
    fn pump(&self, ms: u64) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            pump()
        }
    }
    fn eval(&self, expression: &str) -> Value {
        let script = format!(
            "(()=>{{const v=({expression});return JSON.stringify(v)?.length<=131072?v:null}})()"
        );
        evaluate(&self.0, &script)
    }
    fn url(&self) -> Option<String> {
        self.0.url().ok()
    }
    fn rejected(&self) -> bool {
        self.eval("!!window.__labRejected") == true
    }
    fn picture(&self, path: &Path) -> bool {
        let (tx, rx) = mpsc::channel();
        tab_preview::capture(
            &self.0,
            true,
            Box::new(move |png| {
                let _ = tx.send(png);
            }),
        );
        let mut answer = None;
        until(
            || {
                answer = rx.try_recv().ok();
                answer.is_some()
            },
            6,
        );
        answer
            .flatten()
            .is_some_and(|png| std::fs::write(path, png).is_ok())
    }
}

fn install(browser: &Browser, package: &Path) {
    let (tx, rx) = mpsc::channel();
    let handler =
        ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |status, item| {
            status?;
            let mut id = PWSTR::null();
            unsafe {
                item.unwrap().Id(&mut id)?;
            }
            let _ = tx.send(take_pwstr_bounded(id, 64, 64));
            Ok(())
        }));
    unsafe {
        let profile: ICoreWebView2Profile7 = browser
            .0
            .webview()
            .cast::<ICoreWebView2_13>()
            .unwrap()
            .Profile()
            .unwrap()
            .cast()
            .unwrap();
        profile
            .AddBrowserExtension(&HSTRING::from(package.to_str().unwrap()), &handler)
            .unwrap();
    }
    let mut id = None;
    until(
        || {
            id = rx.try_recv().ok();
            id.is_some()
        },
        30,
    );
    assert_eq!(id.flatten().as_deref(), Some(LITE));
    browser.pump(2500);
}

#[test]
#[ignore = "Disposable public-page measurement, only through cargo xtask blocker-lab"]
fn blocker_comparison() {
    assert!(
        zephium_core::webview2::first_present_environment_override(
            |key| std::env::var_os(key).is_some()
        )
        .is_none()
    );
    let run = Run::new();
    if run.mode == "prepare" {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let profile = scratch.path().join("store");
    std::fs::create_dir(&profile).unwrap();
    let mut context = wry::WebContext::new(Some(profile.clone()));
    let host = Host::new();
    let top = crate::platform::top_document::TopDocument::default();
    let committed = top.clone();
    let rules = run.rules.clone();
    let refused = Rc::new(Cell::new(0u32));
    let refused_main = refused.clone();
    let mut builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(true)
        .with_focused(false)
        .with_devtools(false)
        .with_autoplay(true)
        .with_profile_name("ProtectionLab")
        .with_bounds(wry::Rect {
            position: wry::dpi::LogicalPosition::new(0, 0).into(),
            size: wry::dpi::LogicalSize::new(1280, 900).into(),
        })
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_download_policy(wry::DownloadPolicy::DenyWithoutMetadata)
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_navigation_handler(move |address| {
            let ok = admit(&address, None, rules.as_deref());
            if !ok {
                refused_main.set(refused_main.get().saturating_add(1))
            }
            ok
        })
        .with_navigation_event_handler(move |event| {
            if event.phase == wry::NavigationEventPhase::Committed {
                committed.committed(&event.url);
            }
        })
        .with_initialization_script_for_main_only(STYLE, true)
        .with_initialization_script_for_main_only(OBSERVE, true)
        .with_initialization_script_for_main_only(REJECT, false);
    if let Some(policy) = &run.rules {
        builder = builder.with_initialization_script(
            policy
                .cosmetics()
                .unwrap()
                .scriptlet_program()
                .unwrap()
                .as_ref(),
        );
    }
    let gate =
        move |env: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment,
              core: &ICoreWebView2| {
            attest_environment(env, &profile)?;
            let mut name = PWSTR::null();
            unsafe {
                core.cast::<ICoreWebView2_13>()?
                    .Profile()?
                    .ProfileName(&mut name)?;
            }
            if take_pwstr_bounded(name, 64, 64).as_deref() != Some("ProtectionLab") {
                return Err(E_INVALIDARG.into());
            }
            Ok(())
        };
    builder = if run.mode == "lite" {
        builder.with_browser_extension_startup_gate(gate)
    } else {
        builder.with_controller_initialization_hook(gate)
    };
    let browser = Browser(builder.build_as_child(&host).unwrap());
    let core = browser.0.webview();
    let frames = refused.clone();
    let parent = top.clone();
    let rules = run.rules.clone();
    let guard = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            unsafe {
                args.SetCancel(true)?;
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                if take_pwstr_bounded(uri, 32768, 32768).is_some_and(|s| {
                    admit(
                        &s,
                        Some(parent.current().as_deref().unwrap_or("")),
                        rules.as_deref(),
                    )
                }) {
                    args.SetCancel(false)?;
                } else {
                    frames.set(frames.get().saturating_add(1))
                }
            }
        }
        Ok(())
    }));
    let mut token = 0;
    unsafe {
        core.add_FrameNavigationStarting(&guard, &mut token)
            .unwrap();
        core.cast::<ICoreWebView2_8>()
            .unwrap()
            .SetIsMuted(true)
            .unwrap();
        core.Settings()
            .unwrap()
            .SetAreDefaultScriptDialogsEnabled(false)
            .unwrap();
    }
    let pause = crate::platform::content_pause::ContentPause::default();
    let health = crate::platform::content_protection::ViewProtection::default();
    let registration = run.rules.as_ref().map(|rules| {
        install_scoped_on_view(&browser.0, &prepare(rules).unwrap(), &pause, &health, &top).unwrap()
    });
    if run.mode == "lite" {
        install(&browser, &run.extension(scratch.path()));
    }
    common::control(&run, &browser, |address| {
        browser.0.load_url(address).unwrap()
    });
    for (id, address) in run.visits() {
        refused.set(0);
        common::checkpoint(&format!("START {id}"));
        browser.0.load_url(address).unwrap();
        common::measure(&run, &browser, &id);
        println!("REFUSED {id} {} 0", refused.get());
        browser.0.load_url("about:blank").unwrap();
        until(
            || {
                browser.url().as_deref() == Some("about:blank")
                    && browser.eval("location.href==='about:blank'") == true
            },
            5,
        );
    }
    if let Some(active) = registration {
        active.retire().unwrap();
    }
    unsafe {
        core.remove_FrameNavigationStarting(token).unwrap();
    }
}
