//! Add explicit shell actions to the admitted WebView2 page menu.

use super::{page_open::windows_context_foreground, permits::EventPermit};
use crate::navigation_epoch::{NavigationActivity, NavigationEpochTracker};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
    sync::atomic::Ordering,
};
use webview2_com::{
    CoTaskMemPWSTR, CustomItemSelectedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2ContextMenuRequestedEventArgs, ICoreWebView2Controller,
        ICoreWebView2Environment9, ICoreWebView2_2, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
    },
};
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use wry::WebViewExtWindows;
use zephium_core::{
    ids::ItemId,
    navigation,
    ports::engine::{EngineEvent, PageMenuAction, MAX_MENU_SELECTION_BYTES},
};

#[derive(Clone, Copy)]
pub(crate) struct Labels {
    pub(crate) background: fn() -> String,
    pub(crate) search: fn() -> String,
}

/// The view owns the lifetime. Only the native menu owns the link or text.
#[derive(Default)]
pub(super) struct PageMenu(Cell<Option<Rc<Cell<bool>>>>);

pub(super) struct Offer {
    after_link: Option<u32>,
    selected: bool,
    labels: Labels,
    activity: NavigationActivity,
}

struct Entry {
    after: u32,
    label: fn() -> String,
    action: PageMenuAction,
}

fn enabled_after(args: &ICoreWebView2ContextMenuRequestedEventArgs, names: &[&str]) -> Option<u32> {
    // SAFETY: this runs inside ContextMenuRequested on the controller's UI
    // thread. The request keeps the collection alive and Count writes a u32.
    let (items, count) = unsafe {
        let items = args.MenuItems().ok()?;
        let mut count = 0;
        items.Count(&mut count).ok()?;
        (items, count)
    };
    if count > 64 {
        return None;
    }
    for index in 0..count {
        // SAFETY: the live collection supplied this range. Name returns a
        // CoTaskMem string and IsEnabled writes one BOOL before returning.
        let enabled = unsafe {
            let item = items.GetValueAtIndex(index).ok()?;
            let name = read_string(128, |value| item.Name(value))?;
            if !names.contains(&name.as_str()) {
                continue;
            }
            let mut enabled = BOOL::default();
            item.IsEnabled(&mut enabled).ok()?;
            enabled
        };
        return enabled.as_bool().then_some(index + 1);
    }
    None
}

impl Offer {
    fn entries(self, args: &ICoreWebView2ContextMenuRequestedEventArgs) -> Option<Vec<Entry>> {
        let mut entries = Vec::with_capacity(2);
        if let Some(after) = self.after_link {
            // SAFETY: the live request's LinkUri returns an owned CoTaskMem string.
            let raw = unsafe {
                let target = args.ContextMenuTarget().ok()?;
                read_string(navigation::MAX_URL_BYTES, |value| target.LinkUri(value))
            };
            if let Some(url) = raw.as_deref().and_then(navigation::external_target) {
                entries.push(Entry {
                    after,
                    label: self.labels.background,
                    action: PageMenuAction::OpenLinkInBackground(url.into()),
                });
            }
        }
        if self.selected {
            // A disabled or filtered Copy must never cause a selection read.
            if let Some(after) = enabled_after(args, &["copy"]) {
                // SAFETY: SelectionText has the same lifetime and allocator as LinkUri.
                let text = unsafe {
                    let target = args.ContextMenuTarget().ok()?;
                    read_string(MAX_MENU_SELECTION_BYTES, |value| {
                        target.SelectionText(value)
                    })
                };
                if let Some(action) = text.and_then(search_selection) {
                    entries.push(Entry {
                        after,
                        label: self.labels.search,
                        action,
                    });
                }
            }
        }
        Some(entries)
    }
}

impl PageMenu {
    pub(super) fn begin(
        &self,
        args: &ICoreWebView2ContextMenuRequestedEventArgs,
        tracker: &NavigationEpochTracker,
        labels: Option<Labels>,
    ) -> Option<Offer> {
        // Even a refused or empty menu retires the previous commands.
        self.0.set(None);
        let labels = labels?;
        let activity = tracker.activity_snapshot()?;
        // SAFETY: the live request lends its target on the UI thread. Each
        // getter writes an initialized BOOL. Do not fetch any text here.
        let (link, selected) = unsafe {
            let target = args.ContextMenuTarget().ok()?;
            let mut link = BOOL::default();
            let mut selected = BOOL::default();
            let mut editable = BOOL::default();
            (
                target.HasLinkUri(&mut link).is_ok() && link.as_bool(),
                target.HasSelection(&mut selected).is_ok()
                    && selected.as_bool()
                    && target.IsEditable(&mut editable).is_ok()
                    && !editable.as_bool(),
            )
        };
        // Preserve the position before the native foreground item is relabeled.
        let after_link = if link {
            enabled_after(args, &["openLinkInNewWindow", "openLinkInNewTab"])
        } else {
            None
        };
        (after_link.is_some() || selected).then_some(Offer {
            after_link,
            selected,
            labels,
            activity,
        })
    }

    fn show(&self) -> Weak<Cell<bool>> {
        let menu = Rc::new(Cell::new(true));
        let shown = Rc::downgrade(&menu);
        self.0.set(Some(menu));
        shown
    }

    pub(super) fn insert(
        &self,
        offer: Offer,
        id: ItemId,
        permit: &EventPermit,
        tracker: &NavigationEpochTracker,
        controller: &ICoreWebView2Controller,
        args: &ICoreWebView2ContextMenuRequestedEventArgs,
    ) -> Option<()> {
        let (epoch, page) = tracker.committed_snapshot()?;
        navigation::external_target(&page)?;
        let activity = offer.activity;
        if !tracker.matches_activity(activity) {
            return None;
        }
        let mut entries = offer.entries(args)?;
        if entries.is_empty() {
            return None;
        }
        // Insert from the end so a selected link can have both commands.
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.after));
        // SAFETY: the host lends the controller for this callback. Query
        // versioned interfaces on its apartment without retaining the view.
        let environment = unsafe {
            controller
                .CoreWebView2()
                .ok()?
                .cast::<ICoreWebView2_2>()
                .ok()?
                .Environment()
                .ok()?
                .cast::<ICoreWebView2Environment9>()
                .ok()?
        };
        let shown = self.show();
        for entry in entries {
            let permit = permit.clone();
            let _ = entry.install(&environment, args, shown.clone(), move |action| {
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
                            EngineEvent::PageMenuRequested {
                                id,
                                navigation: epoch.presentation_id(),
                                action,
                            },
                        );
                    }
                });
            });
        }
        Some(())
    }
}

fn search_selection(text: String) -> Option<PageMenuAction> {
    if text.len() > MAX_MENU_SELECTION_BYTES {
        return None;
    }
    navigation::search_query(&text)?;
    Some(PageMenuAction::SearchSelection(text))
}

fn selection(
    shown: Weak<Cell<bool>>,
    action: PageMenuAction,
) -> impl Fn() -> Option<PageMenuAction> {
    let target = Cell::new(Some(action));
    move || {
        if !shown.upgrade()?.replace(false) {
            return None;
        }
        target.take()
    }
}

impl Entry {
    fn install(
        self,
        environment: &ICoreWebView2Environment9,
        args: &ICoreWebView2ContextMenuRequestedEventArgs,
        shown: Weak<Cell<bool>>,
        dispatch: impl Fn(PageMenuAction) + 'static,
    ) -> Option<()> {
        let label = HSTRING::from((self.label)());
        // SAFETY: the label lives for the synchronous UI-thread call. The icon
        // stream is optional and the request retains its environment.
        let command = unsafe {
            environment
                .CreateContextMenuItem(&label, None, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND)
                .ok()?
        };
        let take = selection(shown, self.action);
        let handler = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
            if let Some(action) = take() {
                dispatch(action);
            }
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
                .InsertValueAtIndex(self.after.min(count), &command)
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
    fn only_one_command_from_the_current_menu_can_run() {
        let menu = PageMenu::default();
        let link = PageMenuAction::OpenLinkInBackground("https://example.test/one".into());
        let search = PageMenuAction::SearchSelection("two".into());
        let first = selection(menu.show(), link.clone());
        let shown = menu.show();
        let second = selection(shown.clone(), search.clone());
        let sibling = selection(shown, link.clone());
        assert_eq!(first(), None);
        assert_eq!(second(), Some(search));
        assert_eq!(second(), None);
        assert_eq!(sibling(), None);
        let last = selection(menu.show(), link);
        drop(menu);
        assert_eq!(last(), None);
    }

    #[test]
    fn only_bounded_searchable_selections_are_offered() {
        assert_eq!(search_selection("  ".into()), None);
        assert_eq!(search_selection("file:///local".into()), None);
        let exact = "é".repeat(MAX_MENU_SELECTION_BYTES / 2);
        assert!(search_selection(exact.clone()).is_some());
        assert_eq!(search_selection(exact + "x"), None);
    }
}
