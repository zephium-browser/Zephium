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

#[cfg(target_os = "macos")]
pub(super) trait ChromeLayer {
    fn mount(&self, parent: &objc2_app_kit::NSView, stage: &crate::platform::imp::ContentStage);
}

#[derive(Default)]
pub(super) struct Composed {
    #[cfg(target_os = "windows")]
    pages: std::collections::HashMap<ItemId, Rc<Destination>>,
}

#[cfg(target_os = "macos")]
impl ChromeLayer for Composed {
    fn mount(&self, parent: &objc2_app_kit::NSView, stage: &crate::platform::imp::ContentStage) {
        parent.addSubview(stage);
    }
}

#[cfg(target_os = "windows")]
impl Composed {
    /// Follow reparenting, but never a replacement destination with the same item id.
    pub(super) fn pdf_press(&self, id: ItemId) -> impl Fn(Option<u64>) -> bool + use<> {
        let place = self.pages.get(&id).map(Rc::downgrade);
        move |loaded_at| {
            let Some(place) = place.as_ref().and_then(Weak::upgrade) else {
                return false;
            };
            matches!(place.page(), Drawn::By(page) if page.take_pdf_press(loaded_at) && place.presented.get())
        }
    }

    /// What was pressed in the page drawn here, handed out once. Follows it
    /// to another window; what was pressed in the one before stays there.
    pub(super) fn press(&self, id: ItemId) -> impl Fn() -> super::downloads::Heard + use<> {
        use super::downloads::Heard;
        let place = self.pages.get(&id).map(Rc::downgrade);
        move || match place.as_ref().and_then(Weak::upgrade).map(|p| p.page()) {
            Some(Drawn::By(page)) => page.take_press().map_or(Heard::Nothing, Heard::Press),
            // A window of its own hears the devices without us.
            _ => Heard::Unknown,
        }
    }

    /// Whether a window draws this one, or will.
    pub(super) fn places(&self, id: ItemId) -> bool {
        self.pages.contains_key(&id)
    }

    /// The place a new view starts in. Only pages drawn in the window's own
    /// content open others that are.
    pub(super) fn host(
        &mut self,
        id: ItemId,
        opened: bool,
    ) -> Result<Option<Rc<dyn WebView2CompositionHost>>, ()> {
        if let Some(place) = self.pages.get(&id) {
            return match place.page() {
                Drawn::Gone => Err(()),
                _ => Ok(Some(place.clone())),
            };
        }
        let drawn = |place: &Rc<Destination>| matches!(place.page(), Drawn::By(_));
        if !opened || !self.pages.values().any(drawn) {
            return Ok(None);
        }
        let place = Rc::new(Destination::default());
        self.pages.insert(id, place.clone());
        Ok(Some(place))
    }
}

#[cfg(target_os = "windows")]
impl EngineHost {
    pub(crate) fn attach_visual(&mut self, id: ItemId, page: Rc<dyn crate::PageVisual>) -> bool {
        let views = &self.views;
        self.chrome.pages.retain(|item, place| {
            views.contains_key(item)
                || match place.page() {
                    Drawn::By(_) => true,
                    // Its view, or the making of one, holds it too.
                    Drawn::Waiting => Rc::strong_count(place) > 1,
                    Drawn::Gone => false,
                }
        });
        if let Some(place) = self.chrome.pages.get(&id).cloned() {
            return place.give(page).is_ok();
        }
        if self.views.contains_key(&id) {
            return false;
        }
        let place = Destination::default();
        place.page.replace(Some(Rc::downgrade(&page)));
        self.chrome.pages.insert(id, Rc::new(place));
        true
    }
}

#[cfg(target_os = "windows")]
struct Binding {
    environment: ICoreWebView2Environment,
    controller: ICoreWebView2Controller,
    detach: Option<Box<dyn FnOnce()>>,
}

/// Where a view is drawn. The view keeps one for as long as it lives, while
/// what draws it changes when the page crosses to another window. A page that
/// a page opened is made inside the opener's request, before any window can
/// know of it, and waits here until one has a card for it.
#[cfg(target_os = "windows")]
#[derive(Default)]
struct Destination {
    /// Nothing while it waits.
    page: RefCell<Option<Weak<dyn crate::PageVisual>>>,
    binding: RefCell<Option<Binding>>,
    presented: Cell<bool>,
}

#[cfg(target_os = "windows")]
enum Drawn {
    Waiting,
    By(Rc<dyn crate::PageVisual>),
    Gone,
}

/// No borrow is held across the page's own calls: they may come back here.
#[cfg(target_os = "windows")]
impl Destination {
    fn page(&self) -> Drawn {
        match self.page.borrow().as_ref().map(Weak::upgrade) {
            None => Drawn::Waiting,
            Some(Some(page)) => Drawn::By(page),
            Some(None) => Drawn::Gone,
        }
    }

    fn give(&self, page: Rc<dyn crate::PageVisual>) -> windows_core::Result<()> {
        let binding = self.binding.take();
        if let Some(mut binding) = binding {
            if let Some(detach) = binding.detach.take() {
                detach();
            }
            let attached = page
                .clone()
                .attach(&binding.environment, &binding.controller);
            // The view stays known when this fails, so it can be given again.
            let failed = attached.as_ref().err().cloned();
            binding.detach = attached.ok();
            self.binding.replace(Some(binding));
            if let Some(failed) = failed {
                return Err(failed);
            }
        }
        let previous = self.page.replace(Some(Rc::downgrade(&page)));
        // Only a popup awaiting its first visual can already be presented.
        // Reparenting hides the controller. Its new stage must reveal it and
        // trigger the pending keyboard handoff, even if the old one was visible.
        if previous.is_some() {
            self.presented.set(false);
        } else if self.presented.get() {
            page.set_presented(true)?;
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
impl WebView2CompositionHost for Destination {
    fn set_presented(&self, visible: bool) -> windows_core::Result<()> {
        self.presented.set(visible);
        match self.page() {
            Drawn::By(page) => page.set_presented(visible),
            Drawn::Gone if visible => Err(windows::Win32::Foundation::E_UNEXPECTED.into()),
            _ => Ok(()),
        }
    }

    fn attach(
        self: Rc<Self>,
        environment: &ICoreWebView2Environment,
        controller: &ICoreWebView2Controller,
    ) -> windows_core::Result<Box<dyn FnOnce()>> {
        let detach = match self.page() {
            Drawn::By(page) => Some(page.attach(environment, controller)?),
            Drawn::Waiting => None,
            Drawn::Gone => return Err(windows::Win32::Foundation::E_UNEXPECTED.into()),
        };
        self.binding.replace(Some(Binding {
            environment: environment.clone(),
            controller: controller.clone(),
            detach,
        }));
        // The view's own teardown keeps this alive until it runs.
        Ok(Box::new(move || {
            let binding = self.binding.take();
            if let Some(detach) = binding.and_then(|b| b.detach) {
                detach()
            }
        }))
    }
}

#[cfg(windows)]
#[test]
fn presentation_waits_for_the_new_stage_on_each_move() {
    #[derive(Default)]
    struct Visual(Cell<bool>);

    impl crate::PageVisual for Visual {
        fn take_pdf_press(&self, _: Option<u64>) -> bool {
            false
        }
        fn take_press(&self) -> Option<crate::PagePress> {
            None
        }
    }

    impl WebView2CompositionHost for Visual {
        fn set_presented(&self, visible: bool) -> windows_core::Result<()> {
            self.0.set(visible);
            Ok(())
        }

        fn attach(
            self: Rc<Self>,
            _: &ICoreWebView2Environment,
            _: &ICoreWebView2Controller,
        ) -> windows_core::Result<Box<dyn FnOnce()>> {
            unreachable!("no controller needed for stage notifications")
        }
    }

    let target = Destination::default();
    // A popup can have its first placement before the shell adopts it.
    target.set_presented(true).unwrap();
    let first = Rc::new(Visual::default());
    target.give(first.clone()).unwrap();
    assert!(first.0.get());
    drop(first);
    for _ in 0..2 {
        let next = Rc::new(Visual::default());
        target.give(next.clone()).unwrap();
        assert!(!next.0.get(), "old stage revealed the moved page");
        target.set_presented(false).unwrap();
        target.set_presented(true).unwrap();
        assert!(next.0.get());
    }
}
