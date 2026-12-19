//! GPUI owns order, clipping and overlay hit testing. The engine mounts
//! pages only into explicit destinations supplied by the window.
#[cfg(target_os = "windows")]
use super::EngineHost;
#[cfg(target_os = "windows")]
use {
    std::rc::{Rc, Weak},
    wry::WebView2CompositionHost,
    zephium_core::ids::ItemId,
};

pub(super) trait ChromeLayer {
    #[cfg(target_os = "macos")]
    fn mount(&self, parent: &objc2_app_kit::NSView, stage: &crate::platform::imp::ContentStage);

    #[cfg(target_os = "windows")]
    fn destination(&self, id: ItemId) -> Option<Rc<dyn WebView2CompositionHost>>;
}

#[derive(Default)]
pub(super) struct Composed {
    #[cfg(target_os = "windows")]
    pages: std::collections::HashMap<ItemId, Rc<Destination>>,
}

impl ChromeLayer for Composed {
    #[cfg(target_os = "macos")]
    fn mount(&self, parent: &objc2_app_kit::NSView, stage: &crate::platform::imp::ContentStage) {
        parent.addSubview(stage);
    }

    #[cfg(target_os = "windows")]
    fn destination(&self, id: ItemId) -> Option<Rc<dyn WebView2CompositionHost>> {
        self.pages
            .get(&id)
            .map(|p| p.clone() as Rc<dyn WebView2CompositionHost>)
    }
}

#[cfg(target_os = "windows")]
impl EngineHost {
    pub(crate) fn attach_visual(
        &mut self,
        id: ItemId,
        page: Rc<dyn WebView2CompositionHost>,
    ) -> bool {
        self.chrome.pages.retain(|item, route| {
            self.views.contains_key(item) || route.page.borrow().strong_count() > 0
        });
        if let Some(route) = self.chrome.pages.get(&id) {
            return route.move_to(page).is_ok();
        }
        if self.views.contains_key(&id) {
            return false;
        }
        self.chrome.pages.insert(
            id,
            Rc::new(Destination {
                page: std::cell::RefCell::new(Rc::downgrade(&page)),
                binding: Default::default(),
            }),
        );
        true
    }
}

// Wry holds a weak reference for the controller lifetime. Only the GPUI
// destination changes when a document crosses windows.
#[cfg(windows)]
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, ICoreWebView2Environment,
};
#[cfg(windows)]
struct Binding {
    env: ICoreWebView2Environment,
    controller: ICoreWebView2Controller,
    detach: Box<dyn FnOnce()>,
}
#[cfg(windows)]
struct Destination {
    page: std::cell::RefCell<Weak<dyn WebView2CompositionHost>>,
    binding: std::cell::RefCell<Option<Binding>>,
}
#[cfg(windows)]
impl Destination {
    fn move_to(&self, page: Rc<dyn WebView2CompositionHost>) -> windows_core::Result<()> {
        let mut slot = self
            .binding
            .try_borrow_mut()
            .map_err(|_| windows::Win32::Foundation::E_UNEXPECTED)?;
        if let Some(binding) = slot.as_mut() {
            (std::mem::replace(&mut binding.detach, Box::new(|| {})))();
            binding.detach = page.clone().attach(&binding.env, &binding.controller)?;
        }
        self.page.replace(Rc::downgrade(&page));
        Ok(())
    }
}
#[cfg(windows)]
impl WebView2CompositionHost for Destination {
    fn set_presented(&self, visible: bool) -> windows_core::Result<()> {
        if let Some(page) = self.page.borrow().upgrade() {
            page.set_presented(visible)
        } else if visible {
            Err(windows::Win32::Foundation::E_UNEXPECTED.into())
        } else {
            Ok(())
        }
    }
    fn attach(
        self: Rc<Self>,
        env: &ICoreWebView2Environment,
        controller: &ICoreWebView2Controller,
    ) -> windows_core::Result<Box<dyn FnOnce()>> {
        let page = self
            .page
            .borrow()
            .upgrade()
            .ok_or(windows::Win32::Foundation::E_UNEXPECTED)?;
        let detach = page.attach(env, controller)?;
        self.binding.replace(Some(Binding {
            env: env.clone(),
            controller: controller.clone(),
            detach,
        }));
        Ok(Box::new(move || {
            if let Some(binding) = self.binding.take() {
                (binding.detach)()
            }
        }))
    }
}
