use super::*;
use block2::Block;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObject, ProtocolObject, Sel},
    DefinedClass, MainThreadOnly,
};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSString};
use objc2_web_kit::{WKFrameInfo, WKUIDelegate, WKWebView};

pub struct State {
    original: Retained<ProtocolObject<dyn WKUIDelegate>>,
    panels: Panels,
}

// Forward all non-dialog selectors to the original delegate, including
// popup adoption, file selection, media and permission callbacks.
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZephiumCardUIDelegate"]
    #[ivars = State]
    pub struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    impl Delegate {
        #[unsafe(method(respondsToSelector:))]
        fn responds(&self, selector:Sel)->Bool {
            let own:Bool=unsafe{msg_send![super(self), respondsToSelector:selector]};
            Bool::new(own.as_bool() || self.ivars().original.respondsToSelector(selector))
        }
        #[unsafe(method(forwardingTargetForSelector:))]
        fn forward(&self,_selector:Sel)->*const AnyObject {
            Retained::as_ptr(&self.ivars().original).cast()
        }
    }

    unsafe impl WKUIDelegate for Delegate {
        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(&self,view:&WKWebView,message:&NSString,frame:&WKFrameInfo,done:&Block<dyn Fn()>) {
            let done=done.copy();
            self.ivars().panels.ask(panel(view,frame,message,Some(Dialog::Alert)),move |_|done.call(()));
        }
        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(&self,view:&WKWebView,message:&NSString,frame:&WKFrameInfo,done:&Block<dyn Fn(Bool)>) {
            let done=done.copy();
            self.ivars().panels.ask(panel(view,frame,message,Some(Dialog::Confirm)),move |reply|done.call((Bool::new(matches!(reply,Reply::Accept)),)));
        }
        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompt(&self,view:&WKWebView,message:&NSString,initial:Option<&NSString>,frame:&WKFrameInfo,done:&Block<dyn Fn(*mut NSString)>) {
            let done=done.copy();
            let kind=initial.map_or_else(||Some(String::new()),bounded).map(Dialog::Prompt);
            self.ivars().panels.ask(panel(view,frame,message,kind),move |reply|{
                let text=match reply {Reply::Text(text)=>Some(NSString::from_str(&text)),_=>None};
                done.call((text.as_ref().map_or(std::ptr::null_mut(),|s|Retained::as_ptr(s).cast_mut()),))
            });
        }
    }
);

fn bounded(s: &NSString) -> Option<String> {
    (s.length() <= 2048)
        .then(|| s.to_string())
        .filter(|s| s.len() <= 4096)
}

fn panel(
    view: &WKWebView,
    frame: &WKFrameInfo,
    message: &NSString,
    kind: Option<Dialog>,
) -> Option<Panel> {
    let window = view.window()?;
    if view.isHiddenOrHasHiddenAncestor()
        || !window.isKeyWindow()
        || !window.isVisible()
        || window.attachedSheet().is_some()
    {
        return None;
    }
    // SAFETY: this is the initiating frame WebKit supplied on the UI thread.
    let origin = unsafe {
        let source = frame.securityOrigin();
        let port = u16::try_from(source.port()).ok()?;
        PageOrigin::from_native_components(
            &bounded(&source.protocol())?,
            &bounded(&source.host())?,
            (port != 0).then_some(port),
        )
        .ok()?
    };
    Some(Panel::Dialog {
        origin,
        message: bounded(message)?.chars().take(1024).collect(),
        kind: kind?,
    })
}

impl Delegate {
    pub(in crate::host) fn install(view: &wry::WebView, panels: Panels) -> Option<Retained<Self>> {
        use wry::WebViewExtMacOS;
        let view = view.webview();
        let mtm = MainThreadMarker::new()?;
        // SAFETY: WebKit's weak delegate is retained by ObservedView and
        // its original delegate is retained for forwarding until teardown.
        unsafe {
            let original = view.UIDelegate()?;
            let this = Self::alloc(mtm).set_ivars(State { original, panels });
            let this: Retained<Self> = msg_send![super(this), init];
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*this)));
            Some(this)
        }
    }
}
