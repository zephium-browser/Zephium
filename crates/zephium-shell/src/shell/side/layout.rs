use super::*;
use gpui::{Render, StatefulInteractiveElement as _};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_host::contract::SettingChange;
use zephium_ui::tokens::space;
#[cfg(not(windows))]
use zephium_ui::tokens::{ActiveLook as _, Depth};

pub(in crate::shell) struct SideLayer(pub(super) gpui::WeakEntity<Shell>);

impl Render for SideLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Ok(well) = self.0.read_with(cx, |s, _| s.well()) else {
            return div().into_any_element();
        };
        self.0
            .update(cx, |s, cx| {
                #[cfg(all(windows, feature = "measure-overlay"))]
                if let Some(card) = crate::shell::measure::overlay::fixture(s, window, cx) {
                    return card;
                }
                s.render_sidebar(well, window, cx)
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}

impl Shell {
    pub(in crate::shell) fn narrow_side(&self) -> bool {
        matches!(self.store.state.settings.value.values.get(&P::Sidebar),Some(V::Text(mode)) if mode=="compact")
    }

    pub(super) fn side_icons_only(&self) -> bool {
        #[cfg(windows)]
        if self.side.slide.value() > 0. && self.sidebar.target() == 0. {
            return false;
        }
        self.narrow_side()
            && self.side.renaming.is_none()
            && !(self.side.floating && self.sidebar.target() == 0.)
    }

    pub(in crate::shell) fn side_width(&self) -> Pixels {
        if self.side_icons_only() {
            return size::control_l() + space::s12() * 2.;
        }
        if let Some(width) = self.side.resize {
            return width;
        }
        match self.store.state.settings.value.values.get(&P::Width) {
            Some(V::Number(n)) => px(f32::from(*n)),
            _ => size::sidebar(),
        }
    }

    pub(in crate::shell) fn edge_sensor(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id("side-edge")
            .child(zephium_ui::parts::covers("sidebar-edge", window, cx))
            .absolute()
            .left_0()
            .top_0()
            .h_full()
            .w(space::s4())
            .on_mouse_move(cx.listener(|s, _, _window, cx| {
                #[cfg(windows)]
                if let Some(id) = s.open_page_id()
                    && s.pages.borrow().has_keyboard(id, _window, cx)
                    && _window.is_window_active()
                {
                    s.side.return_page = Some(id);
                    s.pages.borrow_mut().blur(id, &s.side.focus, _window, cx);
                }
                s.side.floating = true;
                cx.notify();
            }))
            .into_any_element()
    }

    #[cfg(windows)]
    pub(in crate::shell) fn side_slide(
        &mut self,
        open: bool,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<zephium_page_surface::EdgeSlide> {
        if self.sidebar.target() != 0. {
            self.side.slide.jump(0.);
            self.side.return_page = None;
            return None;
        }
        let reduce = self.reduce();
        let spring = &mut self.side.slide;
        let slide = zephium_page_surface::EdgeSlide::from_left(window, width, open, |target| {
            spring.set(target, reduce);
            let moving = spring.step(cx.background_executor().now());
            (spring.value(), moving)
        });
        // A click, a new page or another control taking focus supersedes
        // the loan. Never queue a focus request for a page that has gone.
        if slide.is_none()
            && let Some(id) = self.side.return_page.take()
            && self.side.focus.is_focused(window)
            && window.is_window_active()
            && self.open_page_id() == Some(id)
            && self.pages.borrow().presented(id)
        {
            self.pages.borrow_mut().focus(id, window, cx);
        }
        slide
    }

    pub(super) fn side_surface(
        &self,
        slot: Stateful<Div>,
        floating: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        if !floating {
            return slot;
        }
        #[cfg(not(windows))]
        let slot = {
            let look = cx.look();
            slot.bg(look.tone.overlay)
                .shadow(look.shadow(Depth::Overlay))
        };
        slot.occlude()
            .on_mouse_move(cx.listener(|_s, _, _, cx| {
                #[cfg(windows)]
                if !_s.side.floating && _s.side.slide.moving() {
                    _s.side.floating = true;
                    cx.notify();
                }
                cx.stop_propagation();
            }))
            .on_hover(cx.listener(|s, over, _, cx| {
                if !over && s.side.floating && s.side.renaming.is_none() && s.side.drag.is_none() {
                    s.side.floating = false;
                    cx.notify();
                }
            }))
    }

    pub(super) fn set_width(&self, width: Pixels) {
        self.enqueue(m::Ask::Set(SettingChange::Set(
            P::Width,
            V::Number(f32::from(width).round() as u16),
        )));
    }

    pub(super) fn grip(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .id("sidebar-resize")
            .absolute()
            .right_0()
            .top_0()
            .h_full()
            .w(space::s6())
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count >= 2 {
                        s.side.resize = None;
                        s.set_width(size::sidebar());
                    } else {
                        s.side.resize = Some(s.side_width());
                    }
                    cx.notify();
                }),
            )
    }
}

// Bounds of the width preference, in logical points.
pub(super) const MIN_WIDTH: f32 = 180.;
pub(super) const MAX_WIDTH: f32 = 460.;
