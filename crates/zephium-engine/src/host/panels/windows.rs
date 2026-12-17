use super::*;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, ScriptDialogOpeningEventHandler};
use windows_core::{PCWSTR, PWSTR};

pub(in crate::host) fn install(view: &ICoreWebView2, panels: Panels) -> windows_core::Result<()> {
    let handler = ScriptDialogOpeningEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let Some(panel) = read(&args) else {
            return Ok(());
        };
        // SAFETY: native event and deferral live on the owning STA. Complete
        // exactly once, including refusal, stale navigation and shutdown.
        let deferred = unsafe { args.GetDeferral()? };
        panels.ask(Some(panel), move |reply| unsafe {
            match reply {
                Reply::Accept => {
                    let _ = args.Accept();
                }
                Reply::Text(text) => {
                    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
                    if args.SetResultText(PCWSTR(text.as_ptr())).is_ok() {
                        let _ = args.Accept();
                    }
                }
                Reply::Cancel => {}
            }
            let _ = deferred.Complete();
        });
        Ok(())
    }));
    unsafe { view.add_ScriptDialogOpening(&handler, &mut 0) }
}

fn read(args: &ICoreWebView2ScriptDialogOpeningEventArgs) -> Option<Panel> {
    fn text(
        get: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>,
        limit: usize,
    ) -> Option<String> {
        let mut raw = PWSTR::null();
        let ok = get(&mut raw);
        let value = crate::platform::imp::take_pwstr_bounded(raw, limit, limit * 2);
        ok.ok()?;
        value
    }
    // SAFETY: the getters write owned CoTaskMem strings, released by text.
    unsafe {
        let url = url::Url::parse(&text(|p| args.Uri(p), 8192)?).ok()?;
        let origin = PageOrigin::from_url(&url).ok()?;
        let mut kind = Default::default();
        args.Kind(&mut kind).ok()?;
        let kind = match kind {
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT => Dialog::Alert,
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => Dialog::Confirm,
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => {
                Dialog::Prompt(text(|p| args.DefaultText(p), 2048)?)
            }
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => Dialog::BeforeLeave,
            _ => return None,
        };
        let message = text(|p| args.Message(p), 2048)?
            .chars()
            .take(1024)
            .collect();
        Some(Panel::Dialog {
            origin,
            message,
            kind,
        })
    }
}
