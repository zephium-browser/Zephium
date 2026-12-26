use super::*;
use crate::navigation_epoch::NavigationEpochTracker;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{ICoreWebView2Notification, ICoreWebView2_24},
    NotificationCloseRequestedEventHandler, NotificationReceivedEventHandler,
};
use windows::core::{Interface, PWSTR};
use wry::WebViewExtWindows;

struct Live {
    native: ICoreWebView2Notification,
    serial: u64,
    epoch: NavigationEpoch,
    close: i64,
}

// Dispatch may refuse the task or drop it during shutdown. In both cases
// WebView2 still owns a deferral and expects a terminal report.
struct Pending {
    native: Option<ICoreWebView2Notification>,
    deferred: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Deferral,
}

impl Drop for Pending {
    fn drop(&mut self) {
        // SAFETY: dispatch and its queue retire on the controller apartment.
        unsafe {
            if let Some(native) = self.native.take() {
                let _ = native.ReportClosed();
            }
            let _ = self.deferred.Complete();
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        // SAFETY: the registration belongs to this notification in this apartment.
        unsafe {
            let _ = self.native.remove_CloseRequested(self.close);
            let _ = self.native.ReportClosed();
        }
    }
}

pub(in crate::host) struct Slot {
    view: ICoreWebView2_24,
    registration: i64,
    current: RefCell<Option<Live>>,
}

fn string(get: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> Option<String> {
    let mut value = PWSTR::null();
    let result = get(&mut value);
    let text = crate::platform::imp::take_pwstr_bounded(value, 4096, 16384);
    result.ok()?;
    text
}

impl Slot {
    pub(in crate::host) fn install(
        view: &wry::WebView,
        item: Rc<Cell<ItemId>>,
        navigation: NavigationEpochTracker,
    ) -> Option<Self> {
        // SAFETY: installation and every event run in the controller's apartment.
        let view: ICoreWebView2_24 = unsafe { view.controller().CoreWebView2() }
            .ok()?
            .cast()
            .ok()?;
        let mut registration = 0;
        let handler = NotificationReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            // SAFETY: these getters borrow live event arguments. Suppress the
            // runtime toast even if our origin or navigation check fails.
            unsafe {
                args.SetHandled(true)?;
                let native = args.Notification()?;
                let origin = string(|s| args.SenderOrigin(s))
                    .and_then(|s| url::Url::parse(&s).ok())
                    .and_then(|url| PageOrigin::from_url(&url).ok());
                let (Some(epoch), Some(origin)) = (navigation.current_committed(), origin) else {
                    return native.ReportClosed();
                };
                let id = item.get();
                let title = string(|s| native.Title(s)).unwrap_or_default();
                let body = string(|s| native.Body(s)).unwrap_or_default();
                let Ok(deferred) = args.GetDeferral() else {
                    return native.ReportClosed();
                };
                let mut pending = Pending {
                    native: Some(native),
                    deferred,
                };
                super::super::try_with(move |host| {
                    if let Some(native) = pending.native.take() {
                        host.win_notice(id, epoch, origin, native, title, body);
                    }
                });
            }
            Ok(())
        }));
        // SAFETY: the view retains the handler until Drop removes this token.
        unsafe { view.add_NotificationReceived(&handler, &mut registration) }.ok()?;
        Some(Self {
            view,
            registration,
            current: RefCell::default(),
        })
    }

    pub(super) fn answer(
        &self,
        view: &wry::WebView,
        nav: &NavigationEpochTracker,
        serial: u64,
        click: bool,
    ) {
        if self
            .current
            .borrow()
            .as_ref()
            .is_some_and(|entry| entry.serial == serial)
        {
            let live = self.current.take();
            if let Some(entry) = live
                && click
                && nav.is_current(entry.epoch)
            {
                // The shell requests the click before the restored window's
                // first layout can wake this controller. Resume only the
                // pressed document, then recheck after native message pumping.
                crate::platform::imp::resume(view);
                if !nav.is_current(entry.epoch) {
                    return;
                }
                // SAFETY: the retained notification is still on its original thread.
                let _ = unsafe { entry.native.ReportClicked() };
            }
        }
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        // SAFETY: remove precisely the callback registered on this controller.
        let _ = unsafe { self.view.remove_NotificationReceived(self.registration) };
    }
}

impl EngineHost {
    fn win_notice(
        &self,
        id: ItemId,
        epoch: NavigationEpoch,
        origin: PageOrigin,
        native: ICoreWebView2Notification,
        title: String,
        body: String,
    ) {
        let slot = self
            .views
            .get(&id)
            .and_then(|view| view.notices.as_ref())
            .filter(|_| self.notice_origin(id, epoch).as_ref() == Some(&origin));
        let serial = sequence();
        let closed = NotificationCloseRequestedEventHandler::create(Box::new(move |_, _| {
            super::super::try_with(move |host| {
                host.answer_notice(id, serial, false);
                host.emit_notice(id, epoch, serial, None);
            });
            Ok(())
        }));
        let mut close = 0;
        // SAFETY: the controller apartment owns this notification and its event token.
        unsafe {
            if let Some(slot) = slot
                && native.add_CloseRequested(&closed, &mut close).is_ok()
            {
                let live = Live {
                    native,
                    serial,
                    epoch,
                    close,
                };
                if live.native.ReportShown().is_ok() {
                    slot.current.replace(Some(live));
                    self.emit_notice(id, epoch, serial, Some((origin, title, body)));
                }
            } else {
                let _ = native.ReportClosed();
            }
        }
    }
}
