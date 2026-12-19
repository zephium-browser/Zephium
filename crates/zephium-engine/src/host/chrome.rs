//! GPUI owns order, clipping and overlay hit testing. The engine mounts
//! pages only into explicit destinations supplied by the window.
#[cfg(target_os = "windows")]
use super::EngineHost;
#[cfg(target_os = "windows")]
use {
    std::{
        cell::{Cell, RefCell},
        rc::{Rc, Weak},
    },
    webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Controller, ICoreWebView2Environment,
    },
    wry::WebView2CompositionHost,
    zephium_core::ids::ItemId,
};

pub(super) trait ChromeLayer {
    #[cfg(target_os = "macos")]
    fn mount(&self, parent: &objc2_app_kit::NSView, stage: &crate::platform::imp::ContentStage);

    #[cfg(target_os = "windows")]
    fn destination(&self, id: ItemId) -> Option<&Weak<dyn WebView2CompositionHost>>;
}

#[derive(Default)]
pub(super) struct Composed {
    #[cfg(target_os = "windows")]
    pages: std::collections::HashMap<ItemId, Weak<dyn WebView2CompositionHost>>,
    #[cfg(target_os = "windows")]
    waiting: std::collections::HashMap<ItemId, Weak<Waiting>>,
}

/// Holds the place of a page that a page opened. Its view is made inside the
/// opener's request, before the window can know of it, and gets its visual
/// once the window has a card for it.
#[cfg(target_os = "windows")]
#[derive(Default)]
struct Waiting {
    native: RefCell<Option<(ICoreWebView2Environment, ICoreWebView2Controller)>>,
    page: RefCell<Option<Weak<dyn WebView2CompositionHost>>>,
    detach: RefCell<Option<Box<dyn FnOnce()>>>,
    presented: Cell<bool>,
}

#[cfg(target_os = "windows")]
impl Waiting {
    fn page(&self) -> Option<Rc<dyn WebView2CompositionHost>> {
        self.page.borrow().as_ref().and_then(Weak::upgrade)
    }

    /// No borrow is held across the page's own calls: they may come back here.
    fn give(&self, page: Rc<dyn WebView2CompositionHost>) -> bool {
        if self.page().is_some() {
            return false;
        }
        let Some((environment, controller)) = self.native.borrow().clone() else {
            return false;
        };
        let Ok(detach) = page.clone().attach(&environment, &controller) else {
            return false;
        };
        self.detach.replace(Some(detach));
        self.page.replace(Some(Rc::downgrade(&page)));
        !self.presented.get() || page.set_presented(true).is_ok()
    }
}

#[cfg(target_os = "windows")]
impl WebView2CompositionHost for Waiting {
    fn set_presented(&self, visible: bool) -> windows_core::Result<()> {
        self.presented.set(visible);
        self.page()
            .map_or(Ok(()), |page| page.set_presented(visible))
    }

    fn attach(
        self: Rc<Self>,
        environment: &ICoreWebView2Environment,
        controller: &ICoreWebView2Controller,
    ) -> windows_core::Result<Box<dyn FnOnce()>> {
        self.native
            .replace(Some((environment.clone(), controller.clone())));
        // The view's own teardown keeps this alive until it runs.
        Ok(Box::new(move || {
            self.native.take();
            let detach = self.detach.take();
            if self.page().is_some()
                && let Some(detach) = detach
            {
                detach();
            }
        }))
    }
}

#[cfg(target_os = "windows")]
impl Composed {
    /// The visual host a new view starts with. Only pages drawn in the
    /// window's own content open others that are.
    pub(super) fn host(
        &mut self,
        id: ItemId,
        opened: bool,
    ) -> Result<Option<Rc<dyn WebView2CompositionHost>>, ()> {
        if let Some(page) = self.pages.get(&id) {
            return page.upgrade().map(Some).ok_or(());
        }
        if !opened || !self.pages.values().any(|page| page.strong_count() > 0) {
            return Ok(None);
        }
        let waiting = Rc::new(Waiting::default());
        self.waiting.retain(|_, waiting| waiting.strong_count() > 0);
        self.waiting.insert(id, Rc::downgrade(&waiting));
        Ok(Some(waiting))
    }
}

impl ChromeLayer for Composed {
    #[cfg(target_os = "macos")]
    fn mount(&self, parent: &objc2_app_kit::NSView, stage: &crate::platform::imp::ContentStage) {
        parent.addSubview(stage);
    }

    #[cfg(target_os = "windows")]
    fn destination(&self, id: ItemId) -> Option<&Weak<dyn WebView2CompositionHost>> {
        self.pages.get(&id)
    }
}

#[cfg(target_os = "windows")]
impl EngineHost {
    pub(crate) fn attach_visual(
        &mut self,
        id: ItemId,
        page: Rc<dyn WebView2CompositionHost>,
    ) -> bool {
        if let Some(waiting) = self.chrome.waiting.get(&id).and_then(Weak::upgrade) {
            let given = waiting.give(page.clone());
            if given {
                self.chrome.pages.insert(id, Rc::downgrade(&page));
            }
            return given;
        }
        if self.views.contains_key(&id)
            || self
                .chrome
                .destination(id)
                .and_then(Weak::upgrade)
                .is_some()
        {
            return false;
        }
        self.chrome.pages.retain(|_, page| page.strong_count() > 0);
        self.chrome.pages.insert(id, Rc::downgrade(&page));
        true
    }
}
