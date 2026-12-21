// Modified by Longbridge for gpui-fast.
//! Keeps the caption buttons clickable at the top edge of a window with a hidden title bar.
//!
//! Upstream's `handle_hit_test_msg` answers `HTTOP`/`HTTOPRIGHT` for the whole top frame band
//! before looking at what the app reported under the pointer, so the top few pixels of the
//! close, maximize and minimize buttons resize the window instead of pressing the button
//! (longbridge/gpui-kit#4598). A caption button wins over the resize band; the rest of the top
//! edge still resizes.

use gpui::{MouseUpEvent, PlatformInput, WindowControlArea};
use std::cell::Cell;
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{HTCAPTION, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, HTNOWHERE},
};

pub(crate) fn hit_test(
    area: WindowControlArea,
    is_movable: bool,
    is_resizable: bool,
    is_minimizable: bool,
) -> Option<isize> {
    match area {
        WindowControlArea::Drag if is_movable => Some(HTCAPTION as _),
        WindowControlArea::Drag => None,
        WindowControlArea::Close => Some(HTCLOSE as _),
        WindowControlArea::Max if is_resizable => Some(HTMAXBUTTON as _),
        WindowControlArea::Max if is_movable => Some(HTCAPTION as _),
        WindowControlArea::Max => Some(HTNOWHERE as _),
        WindowControlArea::Min if is_minimizable => Some(HTMINBUTTON as _),
        WindowControlArea::Min if is_movable => Some(HTCAPTION as _),
        WindowControlArea::Min => Some(HTNOWHERE as _),
    }
}

pub(crate) fn cancel(pressed: &Cell<Option<u32>>, handle: HWND, capture: Option<HWND>) -> bool {
    capture != Some(handle) && pressed.take().is_some()
}

/// The hit-test result to return before the top resize band check, if `area` is a caption button.
pub(crate) fn before_resize_band(area: Option<isize>) -> Option<isize> {
    area.filter(|&area| {
        area == HTCLOSE as isize || area == HTMAXBUTTON as isize || area == HTMINBUTTON as isize
    })
}

pub(crate) fn dispatch_up(
    callbacks: &crate::window::Callbacks,
    event: MouseUpEvent,
    custom_press: bool,
    cancel_press: impl FnOnce(),
) -> bool {
    let Some(mut input) = callbacks.input.take() else {
        if custom_press {
            cancel_press();
        }
        return custom_press;
    };
    let handled = !input(PlatformInput::MouseUp(event)).propagate;
    callbacks.input.set(Some(input));
    handled
}

pub(crate) fn finish(pressed: &Cell<Option<u32>>, hit: Option<isize>) -> Option<u32> {
    pressed
        .take()
        .filter(|button| Some(*button as isize) == hit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    #[test]
    fn disabled_controls_drag_only_on_movable_windows() {
        use WindowControlArea::{Close, Drag, Max, Min};

        for movable in [true, false] {
            let disabled = Some(if movable { HTCAPTION } else { HTNOWHERE } as isize);
            assert_eq!(
                hit_test(Drag, movable, false, false),
                movable.then_some(HTCAPTION as isize)
            );
            assert_eq!(
                hit_test(Close, movable, false, false),
                Some(HTCLOSE as isize)
            );
            assert_eq!(
                hit_test(Max, movable, true, false),
                Some(HTMAXBUTTON as isize)
            );
            assert_eq!(hit_test(Max, movable, false, true), disabled);
            assert_eq!(
                hit_test(Min, movable, false, true),
                Some(HTMINBUTTON as isize)
            );
            assert_eq!(hit_test(Min, movable, true, false), disabled);
        }
    }

    #[test]
    fn scaled_client_points_keep_signed_offsets() {
        assert_eq!(crate::logical_point(-45., 3., 1.5), point(px(-30.), px(2.)));
        assert_eq!(
            crate::logical_point(25., -5., 1.25),
            point(px(20.), px(-4.))
        );
    }

    #[test]
    fn losing_capture_or_cancelling_mode_disarms_release() {
        let handle = HWND(std::ptr::dangling_mut());
        let pressed = Cell::new(None);
        for capture in [Some(HWND::default()), None] {
            pressed.set(Some(HTCLOSE));
            assert!(!cancel(&pressed, handle, Some(handle)));
            assert!(cancel(&pressed, handle, capture));
            assert!(!cancel(&pressed, handle, capture));
            assert_eq!(finish(&pressed, Some(HTCLOSE as isize)), None);
        }
    }

    #[test]
    fn caption_buttons_win_over_the_resize_band() {
        for button in [HTCLOSE, HTMAXBUTTON, HTMINBUTTON] {
            assert_eq!(before_resize_band(Some(button as _)), Some(button as _));
        }
    }

    #[test]
    fn nested_release_cancels_before_capture_loss_and_the_next_press_still_works() {
        let handle = HWND(std::ptr::dangling_mut());
        let pressed = Cell::new(Some(HTCLOSE));
        let callbacks = crate::window::Callbacks::default();
        callbacks.input.set(Some(Box::new(|event| {
            assert!(matches!(event, PlatformInput::MouseUp(_)));
            gpui::DispatchEventResult {
                propagate: true,
                ..Default::default()
            }
        })));
        let up = || MouseUpEvent {
            button: gpui::MouseButton::Left,
            ..Default::default()
        };
        let over = Some(HTCLOSE as isize);
        let outer = callbacks.input.take().unwrap();
        assert!(!dispatch_up(&callbacks, up(), false, || unreachable!()));
        assert!(dispatch_up(&callbacks, up(), true, || {
            assert!(cancel(&pressed, handle, None));
        }));
        assert!(!cancel(&pressed, handle, Some(HWND::default())));
        assert_eq!(finish(&pressed, over), None);
        callbacks.input.set(Some(outer));

        pressed.set(Some(HTCLOSE));
        assert!(!dispatch_up(&callbacks, up(), true, || unreachable!()));
        assert_eq!(finish(&pressed, over), Some(HTCLOSE));
        assert_eq!(finish(&pressed, over), None);
    }

    #[test]
    fn release_consumes_the_press_even_after_dragging_away_or_cancellation() {
        let pressed = Cell::new(None);
        for button in [HTMINBUTTON, HTMAXBUTTON, HTCLOSE] {
            let over = Some(button as isize);
            let other = if button == HTCLOSE {
                HTMAXBUTTON
            } else {
                HTCLOSE
            };
            for hit in [None, Some(HTCAPTION as isize), Some(other as isize)] {
                pressed.set(Some(button));
                assert_eq!(finish(&pressed, hit), None);
                assert_eq!(finish(&pressed, over), None);
            }
            pressed.set(Some(button));
            assert_eq!(finish(&pressed, over), Some(button));
            assert_eq!(finish(&pressed, over), None);
        }
    }

    #[test]
    fn other_areas_keep_the_resize_band() {
        assert_eq!(before_resize_band(None), None);
        assert_eq!(before_resize_band(Some(HTCAPTION as _)), None);
        assert_eq!(before_resize_band(Some(HTNOWHERE as _)), None);
    }
}
