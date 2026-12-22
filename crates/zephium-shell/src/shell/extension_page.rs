//! Extension documents have their own native guest. They are never cards.
use super::Shell;
use gpui::{
    div, point, px, size as area, AnyElement, Bounds, Context, IntoElement, ParentElement, Styled,
    Window,
};
use std::{cell::RefCell, rc::Rc};
use zephium_core::{extensions::ExtensionBrowserRequestId, ids::ExtensionInstallId};
use zephium_host::contract::{MainThread, PageHandle};
use zephium_page_surface::{PageSurface, Placement, Round, Surface};
use zephium_ui::{
    parts::Button,
    sign::Sign,
    tokens::{size, space, ActiveLook as _},
};

pub(super) enum Source {
    Request(ExtensionBrowserRequestId),
    #[cfg(windows)]
    Options(ExtensionInstallId, String),
}
pub(super) struct Guest {
    pub handle: PageHandle,
    surface: Surface,
    main: Rc<RefCell<MainThread>>,
    focus: bool,
}
impl Guest {
    pub(super) fn yield_to_access(
        &mut self,
        focus: &gpui::FocusHandle,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        self.surface.blur(focus, window, cx);
        self.focus = true;
    }
}
impl Drop for Guest {
    fn drop(&mut self) {
        let _ = self.surface.hide();
        self.main.borrow_mut().retire_guest(&self.handle);
    }
}
impl Shell {
    pub(super) fn open_options(
        &mut self,
        id: ExtensionInstallId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "macos")]
        {
            let _ = window;
            self.extend(zephium_host::extensions::ExtensionAsk::Options(id), cx);
        }
        #[cfg(windows)]
        if let Some(e) = self
            .store
            .link
            .latest()
            .extensions
            .value
            .installed
            .iter()
            .find(|e| e.install == id && e.enabled)
        {
            self.open_guest(Source::Options(id, e.id.clone()), window, cx)
        }
    }
    pub(super) fn open_guest(
        &mut self,
        source: Source,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(main) = self.pages.borrow().main.clone() else {
            return;
        };
        let handle = main.borrow_mut().extension_guest();
        let guest = handle.and_then(|handle| {
            let Ok(surface) =
                Surface::attach(handle.engine.clone(), handle.stage, handle.item, window, cx)
            else {
                main.borrow_mut().retire_guest(&handle);
                return None;
            };
            Some(Guest {
                handle,
                surface,
                main: main.clone(),
                focus: true,
            })
        });
        let handle = guest.as_ref().map(|g| &g.handle);
        let admitted = match source {
            Source::Request(request) => main.borrow().answer_guest(request, handle),
            #[cfg(windows)]
            Source::Options(install, id) => handle.is_some_and(|h| {
                main.borrow().open_guest_options(
                    h,
                    install,
                    &id,
                    crate::pages::rect(Bounds::new(Default::default(), window.viewport_size())),
                )
            }),
        };
        if admitted && guest.is_some() {
            self.guest = guest;
            cx.notify();
        } else {
            self.notice("Couldn’t open this extension page.", cx)
        }
    }
    pub(super) fn close_guest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.guest = None;
        self.tell_put_away(cx);
        self.focus.focus(window, cx);
        cx.notify();
    }
    pub(super) fn render_guest(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<AnyElement>> {
        self.guest.as_ref()?;
        let media = self.media_buttons(cx);
        let close = Button::icon("close-extension-page", Sign::Close, "Close extension page")
            .on_press(self.on_shell(cx, |this, w, cx| this.close_guest(w, cx)));
        let asking = self.has_consent();
        let guest = self.guest.as_mut()?;
        let size = window.viewport_size();
        let bar = size::field_bar();
        let bounds = crate::pages::rect(Bounds::new(
            point(px(0.), bar),
            area(size.width, size.height - bar),
        ));
        let placement = Placement {
            bounds,
            laid: None,
            clip: bounds,
            within: None,
            radius: 0.,
            round: Round::All,
            scale: 1.,
            order: 0,
            under: None,
            room: None,
        };
        if guest
            .surface
            .place(placement, window)
            .and_then(|_| guest.surface.show())
            .is_err()
        {
            self.close_guest(window, cx);
            self.notice("Couldn’t show this extension page.", cx);
            return None;
        }
        // Keep the extension document and its Close button visible. Native
        // input must not pass through the access sheet to the document.
        guest.surface.overlays(if asking {
            std::slice::from_ref(&bounds)
        } else {
            &[]
        });
        if !asking && std::mem::take(&mut guest.focus) {
            guest.surface.focus(window, cx)
        }
        let page = guest.surface.element().map(|(_, el)| el);
        let mut pages = self.pages.borrow_mut();
        pages.begin_place(Vec::new(), window, cx);
        pages.placed();
        pages.end_frame(window, cx);
        let header = div()
            .flex()
            .h(bar)
            .w_full()
            .items_center()
            .justify_center()
            .gap(space::s8())
            .child("Extension")
            .children(media)
            .child(close);
        Some(vec![div()
            .absolute()
            .inset_0()
            .bg(cx.look().tone.well)
            .text_color(cx.look().ink.primary)
            .child(header)
            .children(page)
            .into_any_element()])
    }
}
