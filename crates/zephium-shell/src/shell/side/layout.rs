use super::*;
use gpui::{Render, StatefulInteractiveElement as _};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_host::contract::SettingChange;
use zephium_ui::tokens::{space, ActiveLook as _, Depth};

pub(in crate::shell) struct SideLayer(pub(super) gpui::WeakEntity<Shell>);

impl Render for SideLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Ok(well) = self.0.read_with(cx, |s, _| s.well()) else {
            return div().into_any_element();
        };
        self.0
            .update(cx, |s, cx| s.render_sidebar(well, window, cx))
            .unwrap_or_else(|_| div().into_any_element())
    }
}

impl Shell {
    pub(in crate::shell) fn narrow_side(&self) -> bool {
        matches!(self.store.state.settings.value.values.get(&P::Sidebar),Some(V::Text(mode)) if mode=="compact")
    }

    pub(super) fn side_icons_only(&self) -> bool {
        self.narrow_side()
            && self.side.renaming.is_none()
            && !(self.side.floating && self.sidebar.target() == 0.)
    }

    pub(in crate::shell) fn side_width(&self) -> Pixels {
        if self.side_icons_only() {
            return size::control_l() + space::s12() * 2.;
        }
        if let Some(width) = self.side.resize.or(self.side.pending_width) {
            return width;
        }
        match self.store.state.settings.value.values.get(&P::Width) {
            Some(V::Number(n)) => px(f32::from(*n)),
            _ => size::sidebar(),
        }
    }

    pub(super) fn edge_sensor(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("side-edge")
            .child(zephium_ui::parts::covers("sidebar-edge", window, cx))
            .absolute()
            .left_0()
            .top_0()
            .h_full()
            .w(space::s4())
            .on_mouse_move(cx.listener(|s, _, _, cx| {
                s.side.floating = true;
                cx.notify();
            }))
            .into_any_element()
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
        let look = cx.look();
        slot.occlude()
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .on_mouse_move(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .on_hover(cx.listener(|s, over, w, cx| {
                // A menu can cover the sidebar button that just opened it.
                if !over
                    && s.side.floating
                    && s.side.renaming.is_none()
                    && s.side.drag.is_none()
                    && !(s.side.focus.contains_focused(w, cx)
                        && w.context_stack().iter().any(|c| c.contains("Flyout")))
                {
                    s.side.floating = false;
                    cx.notify();
                }
            }))
    }

    pub(super) fn set_width(&mut self, width: Pixels) {
        let width = width.round();
        self.side.pending_width = Some(width);
        let asked = self.store.link.ask(m::Ask::Set(SettingChange::Set(
            P::Width,
            V::Number(f32::from(width) as u16),
        )));
        self.track(
            asked,
            false,
            Some(Box::new(move |s, _, _, cx| {
                if s.side.pending_width == Some(width) {
                    s.side.pending_width = None;
                    cx.notify();
                }
            })),
        );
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
