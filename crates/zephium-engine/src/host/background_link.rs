//! A background tab is a shell action, independent of WebView2's foreground open.

use super::{page_open::windows_context_foreground, permits::EventPermit};
use crate::navigation_epoch::{NavigationActivity, NavigationEpochTracker};
use std::{cell::Cell, rc::Rc, sync::atomic::Ordering};
use webview2_com::{
    CoTaskMemPWSTR, CustomItemSelectedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2ContextMenuRequestedEventArgs, ICoreWebView2Controller,
        ICoreWebView2Environment9, ICoreWebView2_2, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
    },
};
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use wry::WebViewExtWindows;
use zephium_core::{ids::ItemId, navigation, ports::engine::EngineEvent};

/// The view owns the lifetime, while only the native menu owns the link.
/// Replacing the menu, even with one that has no links, retires the action.
#[derive(Default)]
pub(super) struct LinkMenu(Cell<Option<Rc<()>>>);

pub(super) struct Link {
    after: u32,
    label: fn() -> String,
    activity: NavigationActivity,
}

impl LinkMenu {
    pub(super) fn begin(
        &self,
        args: &ICoreWebView2ContextMenuRequestedEventArgs,
        tracker: &NavigationEpochTracker,
        label: Option<fn() -> String>,
    ) -> Option<Link> {
        self.0.set(None);
        let label = label?;
        let activity = tracker.activity_snapshot()?;
        // SAFETY: this runs inside ContextMenuRequested on the controller's UI
        // thread. The request keeps the target and collection alive. Both out
        // parameters point to initialized stack values for the call.
        let (items, count) = unsafe {
            let target = args.ContextMenuTarget().ok()?;
            let mut link = BOOL::default();
            target.HasLinkUri(&mut link).ok()?;
            if !link.as_bool() {
                return None;
            }
            let items = args.MenuItems().ok()?;
            let mut count = 0;
            items.Count(&mut count).ok()?;
            (items, count)
        };
        if count > 64 {
            return None;
        }
        for index in 0..count {
            // Read the original command before filtering or relabeling it.
            // SAFETY: the live collection supplied this range. Name returns a
            // CoTaskMem string and IsEnabled writes one BOOL before returning.
            let enabled = unsafe {
                let item = items.GetValueAtIndex(index).ok()?;
                let name = read_string(128, |value| item.Name(value))?;
                if !matches!(name.as_str(), "openLinkInNewWindow" | "openLinkInNewTab") {
                    continue;
                }
                let mut enabled = BOOL::default();
                item.IsEnabled(&mut enabled).ok()?;
                enabled
            };
            if !enabled.as_bool() {
                return None;
            }
            return Some(Link {
                after: index + 1,
                label,
                activity,
            });
        }
        None
    }

    fn selection(&self, url: String) -> impl Fn() -> Option<String> + 'static {
        let menu = Rc::new(());
        let shown = Rc::downgrade(&menu);
        self.0.set(Some(menu));
        let target = Cell::new(Some(url));
        move || {
            shown.upgrade()?;
            target.take()
        }
    }

    pub(super) fn insert(
        &self,
        link: Link,
        id: ItemId,
        permit: &EventPermit,
        tracker: &NavigationEpochTracker,
        controller: &ICoreWebView2Controller,
        args: &ICoreWebView2ContextMenuRequestedEventArgs,
    ) -> Option<()> {
        let (epoch, page) = tracker.committed_snapshot()?;
        navigation::external_target(&page)?;
        let activity = link.activity;
        if !tracker.matches_activity(activity) {
            return None;
        }
        // SAFETY: the request is still in its UI-thread callback. LinkUri
        // returns a CoTaskMem string copied before the target is released.
        let raw = unsafe {
            let target = args.ContextMenuTarget().ok()?;
            read_string(navigation::MAX_URL_BYTES, |value| target.LinkUri(value))?
        };
        let url = navigation::external_target(&raw)?;
        let label = HSTRING::from((link.label)());
        // SAFETY: the host lends the controller for this callback. Query the
        // versioned interfaces on its apartment and keep the label alive for
        // the synchronous call. The icon stream is optional.
        let command = unsafe {
            let core = controller
                .CoreWebView2()
                .ok()?
                .cast::<ICoreWebView2_2>()
                .ok()?;
            let environment = core
                .Environment()
                .ok()?
                .cast::<ICoreWebView2Environment9>()
                .ok()?;
            environment
                .CreateContextMenuItem(&label, None, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND)
                .ok()?
        };
        let permit = permit.clone();
        let take = self.selection(url.into());
        let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
            let Some(url) = take() else { return Ok(()) };
            let permit = permit.clone();
            let _ = super::try_with(move |host| {
                let Some(view) = host.views.get(&id) else {
                    return;
                };
                if view.event_permit.same_generation(&permit)
                    && view.navigation.matches_activity(activity)
                    && view.navigation.current_committed() == Some(epoch)
                    && view.download_surface_intent.load(Ordering::Acquire)
                    && windows_context_foreground(
                        &permit,
                        &view.presentation_permit,
                        &view.view.controller(),
                    )
                {
                    permit.emit(
                        &host.sink,
                        EngineEvent::BackgroundTabRequested {
                            id,
                            navigation: epoch.presentation_id(),
                            url,
                        },
                    );
                }
            });
            Ok(())
        }));
        let mut token = 0;
        let mut count = 0;
        // SAFETY: still on the same apartment. The token and count are live
        // writable outputs. Registration retains the handler and the menu
        // retains the item. The handler holds neither interface.
        unsafe {
            command.add_CustomItemSelected(&handler, &mut token).ok()?;
            let items = args.MenuItems().ok()?;
            items.Count(&mut count).ok()?;
            items
                .InsertValueAtIndex(link.after.min(count), &command)
                .ok()
        }
    }
}

/// # Safety
/// The getter must leave its output null or transfer a CoTaskMem allocation
/// even on error. A non-null success must be NUL-terminated UTF-16.
unsafe fn read_string(
    limit: usize,
    read: impl FnOnce(&mut PWSTR) -> windows::core::Result<()>,
) -> Option<String> {
    let mut raw = PWSTR::null();
    let result = read(&mut raw);
    let _owned = CoTaskMemPWSTR::from(raw);
    result.ok()?;
    if raw.is_null() {
        return None;
    }
    // SAFETY: a successful WebView2 string getter returns a NUL-terminated
    // allocation. Bound the scan and keep the allocation alive through decoding.
    unsafe {
        let len = (0..=limit).find(|offset| *raw.0.add(*offset) == 0)?;
        String::from_utf16(std::slice::from_raw_parts(raw.0, len)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_menu_text_must_fit_the_limit_in_utf16_units() {
        // SAFETY: each fixture returns null or transfers an owned, terminated
        // allocation. The malformed fixture changes only the first code unit.
        unsafe {
            let read = |limit| {
                read_string(limit, |value| {
                    *value = CoTaskMemPWSTR::from("a🦊").take();
                    Ok(())
                })
            };
            assert_eq!(read(3).as_deref(), Some("a🦊"));
            assert_eq!(read(2), None);
            assert_eq!(read_string(1, |_| Ok(())), None);
            assert_eq!(
                read_string(1, |value| {
                    *value = CoTaskMemPWSTR::from("a").take();
                    assert!(!value.is_null());
                    *value.0 = 0xd800;
                    Ok(())
                }),
                None
            );
        }
    }

    #[test]
    fn only_the_current_native_menu_can_open_its_link_once() {
        let menu = LinkMenu::default();
        let first = menu.selection("https://example.test/one".into());
        let second = menu.selection("https://example.test/two".into());
        assert_eq!(first(), None);
        assert_eq!(second().as_deref(), Some("https://example.test/two"));
        assert_eq!(second(), None);
        let last = menu.selection("https://example.test/last".into());
        drop(menu);
        assert_eq!(last(), None);
    }
}
