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
    fn destination(&self, id: ItemId) -> Option<&Weak<dyn WebView2CompositionHost>>;
}

#[derive(Default)]
pub(super) struct Composed {
    #[cfg(target_os = "windows")]
    pages: std::collections::HashMap<ItemId, Weak<dyn WebView2CompositionHost>>,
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
