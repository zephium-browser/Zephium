//! The window's own buttons, where the program draws them.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, WindowControlArea,
};
use zephium_ui::look::platform::{CLOSE_HOVER, CLOSE_PRESSED};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, ActiveLook as _};

/// The window's own buttons, as Windows places them. The close button turns
/// the red that every window there has.
pub(super) fn captions(window: &Window, cx: &gpui::App) -> AnyElement {
    if window.is_fullscreen() {
        return div().into_any_element();
    }
    let look = cx.look();
    let button = |id: &'static str, sign: Sign, place: WindowControlArea| {
        let icon = sign.svg(size::icon_s()).text_color(look.ink.primary);
        let button = div()
            .id(id)
            .w(size::caption_button())
            .h(size::rim() + size::field_bar())
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(place);
        if place == WindowControlArea::Close {
            button
                .group(id)
                .hover(|style| style.bg(CLOSE_HOVER))
                .active(|style| style.bg(CLOSE_PRESSED))
                .child(icon.when(!look.is_dark(), |icon| {
                    icon.group_hover(id, |style| style.text_color(look.ink.on_ink))
                }))
        } else {
            button
                .hover(|style| style.bg(look.fill.quiet_hover))
                .active(|style| style.bg(look.fill.quiet_pressed))
                .child(icon)
        }
    };
    let whole = if window.is_maximized() {
        Sign::WindowRestore
    } else {
        Sign::WindowFill
    };
    div()
        .absolute()
        .top_0()
        .right_0()
        .flex()
        .occlude()
        .child(button("min", Sign::Minus, WindowControlArea::Min))
        .child(button("max", whole, WindowControlArea::Max))
        .child(button("close", Sign::Close, WindowControlArea::Close))
        .into_any_element()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use gpui::{
        point, AnyWindowHandle, AppContext as _, Context,
        MouseButton::{Left, Right},
        MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
        PlatformInput::{MouseDown, MouseExited, MouseMove, MouseUp},
        Render, TestAppContext,
    };

    struct CaptionBar;

    impl Render for CaptionBar {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(captions(window, cx))
        }
    }

    #[gpui::test]
    fn caption_buttons_use_the_query_point_without_moving_the_pointer(cx: &mut TestAppContext) {
        let handle = AnyWindowHandle::from(cx.add_window(|_, _| CaptionBar));
        let width = cx
            .update_window(handle, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.viewport_size().width
            })
            .unwrap();
        let at = |n: f32| point(width - size::caption_button() * n, size::field_bar() / 2.);
        let close = at(0.5);
        let outside = at(3.5);
        cx.update_window(handle, |_, window, cx| {
            window.simulate_mouse_move(outside, cx)
        })
        .unwrap();
        let query = |position| cx.simulate_window_control_hit_test(handle, position);
        assert_eq!(query(Some(close)), Some(WindowControlArea::Close));
        assert_eq!(query(Some(at(1.5))), Some(WindowControlArea::Max));
        assert_eq!(query(Some(at(2.5))), Some(WindowControlArea::Min));
        assert_eq!(query(None), None);
        cx.update_window(handle, |_, window, cx| {
            window.simulate_mouse_move(close, cx)
        })
        .unwrap();
        assert_eq!(
            cx.simulate_window_control_hit_test(handle, Some(outside)),
            None
        );
        assert_eq!(
            cx.simulate_window_control_hit_test(handle, None),
            Some(WindowControlArea::Close)
        );
    }

    #[gpui::test]
    fn caption_hits_wait_for_the_resized_frame(cx: &mut TestAppContext) {
        let handle = AnyWindowHandle::from(cx.add_window(|_, _| CaptionBar));
        cx.simulate_window_scale_factor_change(handle, 1.25);
        let mut viewport = cx
            .update_window(handle, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.viewport_size()
            })
            .unwrap();
        let at = point(
            viewport.width - size::caption_button() / 2.,
            size::field_bar() / 2.,
        );
        assert_eq!(
            cx.simulate_window_control_hit_test(handle, Some(at)),
            Some(WindowControlArea::Close)
        );

        viewport.width += size::caption_button();
        cx.update_window(handle, |_, window, _| window.resize(viewport))
            .unwrap();
        assert_eq!(cx.simulate_window_control_hit_test(handle, Some(at)), None);

        cx.simulate_window_resize(handle, viewport);
        cx.simulate_window_scale_factor_change(handle, 1.5);
        cx.update_window(handle, |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        assert_eq!(
            cx.simulate_window_control_hit_test(handle, Some(at)),
            Some(WindowControlArea::Max)
        );
    }

    #[gpui::test]
    fn caption_controls_leave_and_return_with_fullscreen(cx: &mut TestAppContext) {
        let handle = AnyWindowHandle::from(cx.add_window(|_, _| CaptionBar));
        for expected in [
            Some(WindowControlArea::Max),
            None,
            Some(WindowControlArea::Max),
        ] {
            cx.update_window(handle, |_, window, _| {
                if window.is_fullscreen() != expected.is_none() {
                    window.toggle_fullscreen();
                }
            })
            .unwrap();
            cx.run_until_parked();
            let at = cx
                .update_window(handle, |_, window, cx| {
                    assert_eq!(window.is_fullscreen(), expected.is_none());
                    window.refresh();
                    window.draw(cx).clear(cx);
                    point(
                        window.viewport_size().width - size::caption_button() * 1.5,
                        size::field_bar() / 2.,
                    )
                })
                .unwrap();
            assert_eq!(
                cx.simulate_window_control_hit_test(handle, Some(at)),
                expected
            );
        }
    }

    #[gpui::test]
    fn caption_buttons_paint_only_a_held_left_press_inside(cx: &mut TestAppContext) {
        let handle = AnyWindowHandle::from(cx.add_window(|_, _| CaptionBar));
        cx.update_window(handle, |_, window, cx| {
            window.draw(cx).clear(cx);
            let width = window.viewport_size().width;
            let position = point(width - size::caption_button() / 2., size::field_bar() / 2.);
            let outside = point(width - size::caption_button() * 3.5, position.y);
            let down = |button| {
                MouseDown(MouseDownEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                })
            };
            let up = |button| {
                MouseUp(MouseUpEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                })
            };
            let exit = |pressed_button| {
                MouseExited(MouseExitEvent {
                    position,
                    pressed_button,
                    ..Default::default()
                })
            };
            let moved = |position, pressed_button| {
                MouseMove(MouseMoveEvent {
                    position,
                    pressed_button,
                    ..Default::default()
                })
            };
            let mut check = |event, expected| {
                window.dispatch_event(event, cx);
                window.draw(cx).clear(cx);
                let quads = window.painted_quads();
                for color in [CLOSE_HOVER, CLOSE_PRESSED] {
                    assert_eq!(
                        quads.iter().any(|q| q.background == color.into()),
                        expected == Some(color)
                    );
                }
            };
            let hover = Some(CLOSE_HOVER);
            let pressed = Some(CLOSE_PRESSED);
            check(moved(position, None), hover);
            check(down(Right), hover);
            check(up(Right), hover);
            check(down(Left), pressed);
            check(up(Right), pressed);
            check(moved(outside, Some(Left)), None);
            check(exit(Some(Left)), None);
            check(moved(position, Some(Left)), pressed);
            check(exit(None), None);
            check(moved(position, None), hover);
            check(down(Left), pressed);
            check(up(Left), hover);
        })
        .unwrap();
    }
}
