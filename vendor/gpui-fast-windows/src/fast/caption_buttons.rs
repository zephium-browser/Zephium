// Modified by Longbridge for gpui-fast.
//! Keeps the caption buttons clickable at the top edge of a window with a hidden title bar.
//!
//! Upstream's `handle_hit_test_msg` answers `HTTOP`/`HTTOPRIGHT` for the whole top frame band
//! before looking at what the app reported under the pointer, so the top few pixels of the
//! close, maximize and minimize buttons resize the window instead of pressing the button
//! (longbridge/gpui-kit#4598). A caption button wins over the resize band; the rest of the top
//! edge still resizes.

use crate::window::Callbacks;
use gpui::{
    Modifiers, MouseExitEvent, MouseUpEvent, Pixels, PlatformInput, Point, WindowControlArea,
};
use std::cell::Cell;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{
        HTCAPTION, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, HTNOWHERE, SHOW_WINDOW_CMD, SW_MAXIMIZE,
        SW_MINIMIZE, SW_NORMAL, WM_CAPTURECHANGED, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN,
        WM_NCMOUSEMOVE,
    },
};

pub(crate) fn route(
    msg: u32,
    hit: WPARAM,
    moved: impl FnOnce() -> Option<isize>,
    pressed: impl FnOnce() -> Option<isize>,
) -> Option<isize> {
    match msg {
        WM_NCLBUTTONDBLCLK if hit.0 == HTCAPTION as usize => None,
        WM_NCLBUTTONDBLCLK | WM_NCLBUTTONDOWN => pressed(),
        WM_NCMOUSEMOVE => moved().filter(|_| hit.0 != HTMAXBUTTON as usize),
        _ => None,
    }
}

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

pub(crate) fn capture_changed(
    msg: u32,
    lparam: LPARAM,
    hide_title_bar: bool,
    cancel: impl FnOnce(Option<HWND>),
) {
    if hide_title_bar {
        cancel((msg == WM_CAPTURECHANGED).then_some(HWND(lparam.0 as _)));
    }
}

fn cancel(pressed: &Cell<Option<u32>>, handle: HWND, capture: Option<HWND>) -> bool {
    capture != Some(handle) && pressed.take().is_some()
}

pub(crate) fn exit_needs_retry(
    pressed: &Cell<Option<u32>>,
    handle: HWND,
    capture: Option<HWND>,
    callbacks: &Callbacks,
    pointer: impl FnOnce() -> (Point<Pixels>, Modifiers),
) -> bool {
    cancel(pressed, handle, capture) && !dispatch_exit(callbacks, None, pointer)
}

pub(crate) fn dispatch_exit(
    callbacks: &Callbacks,
    pressed: Option<u32>,
    pointer: impl FnOnce() -> (Point<Pixels>, Modifiers),
) -> bool {
    let Some(mut input) = callbacks.input.take() else {
        return false;
    };
    let (position, modifiers) = pointer();
    input(PlatformInput::MouseExited(MouseExitEvent {
        position,
        pressed_button: pressed.map(|_| gpui::MouseButton::Left),
        modifiers,
    }));
    callbacks.input.set(Some(input));
    true
}

/// The hit-test result to return before the top resize band check, if `area` is a caption button.
pub(crate) fn before_resize_band(area: Option<isize>) -> Option<isize> {
    area.filter(|&area| {
        area == HTCLOSE as isize || area == HTMAXBUTTON as isize || area == HTMINBUTTON as isize
    })
}

pub(crate) fn dispatch_up(
    callbacks: &Callbacks,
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

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Show(SHOW_WINDOW_CMD),
    Close,
}

pub(crate) fn release_action(
    button: Option<u32>,
    minimizable: bool,
    resizable: bool,
    maximized: impl FnOnce() -> bool,
) -> Option<Action> {
    match button {
        Some(HTMINBUTTON) if minimizable => Some(Action::Show(SW_MINIMIZE)),
        Some(HTMAXBUTTON) if resizable => Some(Action::Show(if maximized() {
            SW_NORMAL
        } else {
            SW_MAXIMIZE
        })),
        Some(HTCLOSE) => Some(Action::Close),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};
    use windows::Win32::UI::WindowsAndMessaging::WM_CANCELMODE;

    #[test]
    fn native_double_click_skips_input_but_snap_hover_reaches_both_handlers() {
        let caption = WPARAM(HTCAPTION as usize);
        let max = WPARAM(HTMAXBUTTON as usize);
        let unexpected = || -> Option<isize> { unreachable!() };
        assert_eq!(
            route(WM_NCLBUTTONDBLCLK, caption, unexpected, unexpected),
            None
        );
        assert_eq!(
            route(WM_NCLBUTTONDOWN, caption, unexpected, || Some(0)),
            Some(0)
        );
        assert_eq!(
            route(WM_NCLBUTTONDBLCLK, max, unexpected, || Some(0)),
            Some(0)
        );

        let mut moves = 0;
        let mut moved = || {
            moves += 1;
            Some(0)
        };
        assert_eq!(route(WM_NCMOUSEMOVE, max, &mut moved, unexpected), None);
        assert_eq!(
            route(WM_NCMOUSEMOVE, caption, &mut moved, unexpected),
            Some(0)
        );
        assert_eq!(moves, 2);
    }

    #[test]
    fn cancelling_a_held_button_delivers_one_unpressed_exit() {
        let pressed = Cell::new(None);
        let handle = HWND(std::ptr::dangling_mut());
        let mut token = 0u8;
        let other = HWND(std::ptr::from_mut(&mut token).cast());
        let callbacks = Callbacks::default();
        let exits = std::rc::Rc::new(Cell::new(0));
        let seen = exits.clone();
        let at = point(px(21.), px(4.));
        callbacks.input.set(Some(Box::new(move |event| {
            let PlatformInput::MouseExited(exit) = event else {
                panic!("expected pointer exit")
            };
            assert_eq!(exit.position, at);
            assert_eq!(exit.pressed_button, None);
            seen.set(seen.get() + 1);
            gpui::DispatchEventResult::default()
        })));
        let dispatch = |msg, owner: HWND, hidden| {
            capture_changed(msg, LPARAM(owner.0 as isize), hidden, |capture| {
                let pointer = || (at, Modifiers::default());
                assert!(!exit_needs_retry(
                    &pressed, handle, capture, &callbacks, pointer
                ));
            });
        };
        for (msg, owner) in [
            (WM_CAPTURECHANGED, other),
            (WM_CAPTURECHANGED, HWND::default()),
            (WM_CANCELMODE, handle),
        ] {
            let before = exits.get();
            pressed.set(Some(HTCLOSE));
            dispatch(msg, owner, false);
            assert_eq!(pressed.get(), Some(HTCLOSE));
            dispatch(WM_CAPTURECHANGED, handle, true);
            assert_eq!(pressed.get(), Some(HTCLOSE));
            assert_eq!(exits.get(), before);
            dispatch(msg, owner, true);
            assert_eq!(pressed.get(), None);
            dispatch(msg, owner, true);
            assert_eq!(exits.get(), before + 1);
            let button = finish(&pressed, Some(HTCLOSE as isize));
            assert_eq!(button, None);
            assert_eq!(release_action(button, true, true, || false), None);
        }
    }

    #[test]
    fn only_a_matching_release_can_issue_a_window_command() {
        use Action::{Close, Show};
        let pressed = Cell::new(None);
        let up = |hit: u32, maximized| {
            let button = finish(&pressed, Some(hit as isize));
            release_action(button, true, true, || maximized)
        };
        for (button, maximized, expected) in [
            (HTMINBUTTON, false, Show(SW_MINIMIZE)),
            (HTMAXBUTTON, false, Show(SW_MAXIMIZE)),
            (HTMAXBUTTON, true, Show(SW_NORMAL)),
            (HTCLOSE, true, Close),
        ] {
            pressed.set(Some(button));
            assert_eq!(up(HTCAPTION, maximized), None);
            assert_eq!(up(button, maximized), None);
            pressed.set(Some(button));
            assert_eq!(up(button, maximized), Some(expected));
            assert_eq!(up(button, maximized), None);
        }
        assert_eq!(
            release_action(Some(HTMINBUTTON), false, true, || false),
            None
        );
        assert_eq!(
            release_action(Some(HTMAXBUTTON), true, false, || false),
            None
        );
    }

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
    fn leaving_with_a_caption_press_reports_the_left_button_until_release() {
        let callbacks = Callbacks::default();
        let seen = std::rc::Rc::new(Cell::new(None));
        let button = seen.clone();
        callbacks.input.set(Some(Box::new(move |event| {
            let PlatformInput::MouseExited(exit) = event else {
                panic!("expected pointer exit")
            };
            button.set(Some(exit.pressed_button));
            gpui::DispatchEventResult::default()
        })));
        assert!(dispatch_exit(&callbacks, Some(HTCLOSE), Default::default));
        assert_eq!(seen.take(), Some(Some(gpui::MouseButton::Left)));
        assert!(dispatch_exit(&callbacks, None, Default::default));
        assert_eq!(seen.take(), Some(None));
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
        let callbacks = Callbacks::default();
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
            assert!(exit_needs_retry(
                &pressed,
                handle,
                None,
                &callbacks,
                || unreachable!()
            ));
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
