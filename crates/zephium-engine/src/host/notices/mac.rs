use super::*;
use crate::navigation_epoch::NavigationEpochTracker;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass as _, MainThreadOnly};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSString};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebView,
};
use std::cell::Cell;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;
use zephium_core::permissions::{
    PagePermissionKind, PagePermissionRequest, PagePermissionRequestId, PagePermissionRequestKind,
};

const NAME: &str = "zephiumNotice";
struct Binding {
    page: Weak<WKWebView>,
    world: Retained<WKContentWorld>,
    item: Rc<Cell<ItemId>>,
    navigation: NavigationEpochTracker,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind=MainThreadOnly]
    #[name = "ZephiumNoticeHandler"]
    #[ivars=Binding]
    struct Handler;
    unsafe impl NSObjectProtocol for Handler {}
    unsafe impl WKScriptMessageHandler for Handler {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn receive(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| self.ivars().receive(message)));
        }
    }
);

impl Binding {
    fn receive(&self, message: &WKScriptMessage) -> Option<()> {
        let page = self.page.load()?;
        // SAFETY: WebKit supplies a live message and frame on the main thread.
        let (origin, body) = unsafe {
            if !message.frameInfo().isMainFrame()
                || Retained::as_ptr(&message.webView()?) != Retained::as_ptr(&page)
                || Retained::as_ptr(&message.world()) != Retained::as_ptr(&self.world)
            {
                return None;
            }
            let origin = message.frameInfo().securityOrigin();
            let port = u16::try_from(origin.port()).ok()?;
            (
                PageOrigin::from_native_components(
                    &origin.protocol().to_string(),
                    &origin.host().to_string(),
                    (port != 0).then_some(port),
                )
                .ok()?,
                message.body().downcast::<NSString>().ok()?,
            )
        };
        if body.length() > 4096 {
            return None;
        }
        let data: Vec<serde_json::Value> = serde_json::from_str(&body.to_string()).ok()?;
        let epoch = self.navigation.current()?;
        let id = self.item.get();
        super::super::try_with(move |host| host.mac_notice(id, epoch, origin, data));
        Some(())
    }
}

pub(in crate::host) struct Slot {
    controller: Retained<WKUserContentController>,
    handler: Retained<Handler>,
    pending: Cell<Option<(PagePermissionRequestId, NavigationEpoch)>>,
    granted: Cell<Option<NavigationEpoch>>,
    current: Cell<Option<(u64, u32, NavigationEpoch)>>,
}

fn tell(view: &wry::WebView, id: u32, kind: &'static str) {
    let _ = view.evaluate_script(&format!("window.__zephiumNoticeResult?.({id},'{kind}')"));
}

impl Slot {
    pub(in crate::host) fn install(
        view: &wry::WebView,
        item: Rc<Cell<ItemId>>,
        navigation: NavigationEpochTracker,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let page = crate::platform::imp::native_webview(view);
        // SAFETY: all objects belong to this live main-thread WebKit view.
        let (world, controller) = unsafe {
            (
                WKContentWorld::worldWithName(&NSString::from_str(NAME), mtm),
                page.configuration().userContentController(),
            )
        };
        let handler = Handler::alloc(mtm).set_ivars(Binding {
            page: Weak::from(&*page),
            world: world.clone(),
            item,
            navigation,
        });
        // SAFETY: freshly allocated with initialized ivars. Both static scripts are main-frame only.
        let handler: Retained<Handler> = unsafe { msg_send![super(handler), init] };
        objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            controller.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*handler),
                &world,
                &NSString::from_str(NAME),
            );
            for (source, world) in [
                (include_str!("relay.js"), world),
                (include_str!("page.js"), WKContentWorld::pageWorld(mtm)),
            ] {
                controller.addUserScript(
                    &WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                        WKUserScript::alloc(mtm),
                        &NSString::from_str(source),
                        WKUserScriptInjectionTime::AtDocumentStart,
                        true,
                        &world,
                    ),
                );
            }
        }))
        .ok()?;
        Some(Self {
            controller,
            handler,
            pending: Cell::default(),
            granted: Cell::default(),
            current: Cell::default(),
        })
    }

    pub(in crate::host) fn resolve(
        &self,
        view: &wry::WebView,
        nav: &NavigationEpochTracker,
        id: PagePermissionRequestId,
        response: wry::PermissionResponse,
    ) -> bool {
        let Some((request, epoch)) = self.pending.get() else {
            return false;
        };
        if id != request {
            return false;
        }
        self.pending.take();
        if nav.is_current(epoch) {
            let yes = matches!(response, wry::PermissionResponse::Allow);
            self.granted.set(yes.then_some(epoch));
            tell(view, 0, if yes { "granted" } else { "denied" });
        }
        true
    }

    pub(super) fn answer(
        &self,
        view: &wry::WebView,
        nav: &NavigationEpochTracker,
        serial: u64,
        click: bool,
    ) {
        if let Some((s, local, epoch)) = self.current.get()
            && s == serial
        {
            self.current.take();
            if nav.is_current(epoch) {
                if click {
                    tell(view, local, "click");
                }
                tell(view, local, "close");
            }
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        // SAFETY: paired with the registration above on the same thread.
        unsafe {
            self.controller
                .removeScriptMessageHandlerForName_contentWorld(
                    &NSString::from_str(NAME),
                    &self.handler.ivars().world,
                );
        }
    }
}

impl EngineHost {
    pub(crate) fn saved_notice_permission(
        &self,
        id: ItemId,
        navigation: zephium_core::ports::engine::NavigationPresentationId,
        origin: PageOrigin,
        allow: bool,
    ) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let Some(slot) = &view.notices else { return };
        let Some(epoch) = view.navigation.committed_epoch_for_presentation(navigation) else {
            return;
        };
        if self.notice_origin(id, epoch).as_ref() == Some(&origin) && slot.pending.get().is_none() {
            slot.granted.set(allow.then_some(epoch));
            tell(&view.view, 0, if allow { "granted" } else { "denied" });
        }
    }

    fn mac_notice(
        &mut self,
        id: ItemId,
        epoch: NavigationEpoch,
        origin: PageOrigin,
        data: Vec<serde_json::Value>,
    ) {
        if self.notice_origin(id, epoch).as_ref() != Some(&origin) {
            return;
        }
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let Some(slot) = &view.notices else { return };
        let kind = data.first().and_then(|v| v.as_str());
        if kind == Some("ask") && data.len() == 1 {
            let Some(partition) = self.partitions.get(&id) else {
                return;
            };
            let Some(request) = PagePermissionRequestId::new(u64::MAX - sequence()) else {
                return;
            };
            if slot.pending.get().is_some() {
                return;
            }
            slot.pending.set(Some((request, epoch)));
            self.admit_page_permission_request(
                partition.profile(),
                id,
                view.event_permit.clone(),
                view.navigation.clone(),
                epoch,
                PagePermissionRequest {
                    id: request,
                    origin,
                    kind: PagePermissionRequestKind::Single(PagePermissionKind::Notifications),
                    blocked_by_system: false,
                },
            );
            return;
        }
        if slot.granted.get() != Some(epoch) {
            return;
        }
        let Some(local) = data
            .get(1)
            .and_then(|v| v.as_u64())
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n != 0)
        else {
            return;
        };
        match (kind, data.as_slice()) {
            (
                Some("show"),
                [_, _, serde_json::Value::String(title), serde_json::Value::String(body)],
            ) => {
                let serial = sequence();
                slot.current.set(Some((serial, local, epoch)));
                self.emit_notice(
                    id,
                    epoch,
                    serial,
                    Some((origin, title.clone(), body.clone())),
                );
                tell(&view.view, local, "show");
            }
            (Some("close"), [_, _]) => {
                if let Some((serial, n, owner)) = slot.current.get()
                    && n == local
                    && owner == epoch
                {
                    slot.current.take();
                    self.emit_notice(id, epoch, serial, None);
                }
            }
            _ => {}
        }
    }
}
