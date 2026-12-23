//! The frame owns native input. GPUI supplies clipped logical rectangles
//! in front-to-back order, including client controls covering a drag area.

use std::cell::{Cell, RefCell};

use gpui::{
    Bounds, Hsla, Modifiers, MouseExitEvent, MouseUpEvent, Pixels, PlatformInput, Point, Size,
    WindowControlArea, rgb,
};
use gpui_util::ResultExt as _;
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Shell::{
            ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA,
            SHAppBarMessage,
        },
        WindowsAndMessaging::*,
    },
};

use crate::{WindowsWindowInner, window::Callbacks};

type Region = (Bounds<Pixels>, Option<WindowControlArea>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Press {
    pub(crate) button: u32,
    // Mouse capture is explicit. Touch and pen retain their contact id.
    pub(crate) pointer: Option<u32>,
}

impl Press {
    pub(crate) fn owns(self, pointer: Option<u32>) -> bool {
        self.pointer == pointer
    }
}

pub(crate) struct Caption {
    regions: RefCell<Vec<Region>>,
    geometry: Cell<(Size<Pixels>, f32)>,
    pub(crate) contrast: Cell<Option<[(Hsla, Hsla); 2]>>,
    pub(crate) pressed: Cell<Option<Press>>,
}

impl Caption {
    pub(crate) fn new() -> Self {
        Self {
            regions: RefCell::default(),
            geometry: Cell::default(),
            contrast: Cell::new(contrast()),
            pressed: Cell::default(),
        }
    }

    pub(crate) fn replace(
        &self,
        geometry: (Size<Pixels>, f32),
        regions: &mut dyn Iterator<Item = Region>,
    ) {
        let mut map = self.regions.borrow_mut();
        map.clear();
        map.extend(regions);
        self.geometry.set(geometry);
    }

    pub(crate) fn at(
        &self,
        client: POINT,
        geometry: (Size<Pixels>, f32),
    ) -> Option<WindowControlArea> {
        if self.geometry.get() != geometry {
            return None;
        }
        hit(&self.regions.borrow(), client, geometry.1)
    }
}

fn hit(regions: &[Region], point: POINT, scale: f32) -> Option<WindowControlArea> {
    // Match the physical edges of the rendered quads. Shared edges belong
    // to the right/bottom neighbour, including at fractional scales.
    // GPUI snaps ties toward zero.
    let edge = |v: Pixels| {
        let scaled = f32::from(v) * scale;
        (scaled.abs() - 0.5).ceil().copysign(scaled) as i32
    };
    regions
        .iter()
        .find(|(b, _)| {
            (edge(b.left())..edge(b.right())).contains(&point.x)
                && (edge(b.top())..edge(b.bottom())).contains(&point.y)
        })
        .and_then(|(_, area)| *area)
}

fn contrast() -> Option<[(Hsla, Hsla); 2]> {
    let mut settings = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            settings.cbSize,
            Some((&raw mut settings).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    settings.dwFlags.contains(HCF_HIGHCONTRASTON).then(|| {
        let color = |index| {
            let bgr = unsafe { GetSysColor(index) };
            Hsla::from(rgb(bgr.swap_bytes() >> 8))
        };
        [
            (color(COLOR_BTNFACE), color(COLOR_BTNTEXT)),
            (color(COLOR_HIGHLIGHT), color(COLOR_HIGHLIGHTTEXT)),
        ]
    })
}

pub(crate) fn route(
    msg: u32,
    hit: WPARAM,
    moved: impl FnOnce() -> Option<isize>,
    pressed: impl FnOnce() -> Option<isize>,
) -> Option<isize> {
    match msg {
        // A resize starts a native modal loop. Never arm GPUI's pressed
        // style for the part of a button covered by the frame.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK
            if matches!(
                hit.0 as u32,
                HTTOP
                    | HTTOPLEFT
                    | HTTOPRIGHT
                    | HTLEFT
                    | HTRIGHT
                    | HTBOTTOM
                    | HTBOTTOMLEFT
                    | HTBOTTOMRIGHT
            ) =>
        {
            None
        }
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

fn cancel(pressed: &Cell<Option<Press>>, handle: HWND, capture: Option<HWND>) -> bool {
    capture != Some(handle) && pressed.take().is_some()
}

pub(crate) fn exit_needs_retry(
    pressed: &Cell<Option<Press>>,
    handle: HWND,
    capture: Option<HWND>,
    callbacks: &Callbacks,
    pointer: impl FnOnce() -> (Point<Pixels>, Modifiers),
) -> bool {
    cancel(pressed, handle, capture) && !dispatch_exit(callbacks, None, pointer)
}

pub(crate) fn dispatch_exit(
    callbacks: &Callbacks,
    pressed: Option<Press>,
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

pub(crate) fn finish(pressed: &Cell<Option<Press>>, hit: Option<isize>) -> Option<u32> {
    pressed
        .take()
        .map(|press| press.button)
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

pub(crate) fn target(
    resize: Option<u32>,
    area: Option<WindowControlArea>,
    movable: bool,
    resizable: bool,
    minimizable: bool,
    maximized: bool,
) -> Option<u32> {
    if !maximized
        && resizable
        && let Some(edge @ (HTTOP | HTTOPLEFT | HTTOPRIGHT | HTLEFT | HTRIGHT)) = resize
    {
        return Some(edge);
    }
    match area {
        Some(area) => hit_test(area, movable, resizable, minimizable).map(|hit| hit as u32),
        None => maximized.then_some(HTCLIENT),
    }
}

impl WindowsWindowInner {
    pub(crate) fn caption_colors(&self) {
        let colors = contrast();
        if self.state.caption.contrast.replace(colors) != colors
            && let Some(mut changed) = self.state.callbacks.caption_changed.take()
        {
            changed();
            self.state.callbacks.caption_changed.set(Some(changed));
        }
    }

    pub(crate) fn caption_command(&self, button: Option<u32>) {
        if self.destroyed.get() || self.state.is_fullscreen() {
            return;
        }
        match release_action(button, self.is_minimizable, self.is_resizable, || {
            self.state.is_maximized()
        }) {
            Some(Action::Show(show)) => {
                unsafe { ShowWindowAsync(self.hwnd, show).ok().log_err() };
            }
            Some(Action::Close) => unsafe {
                PostMessageW(
                    Some(self.hwnd),
                    WM_CLOSE,
                    WPARAM::default(),
                    LPARAM::default(),
                )
                .log_err();
            },
            None => {}
        }
    }

    fn post_system_command(&self, command: u32, position: LPARAM) {
        // Use the ordinary close path, including the application's veto.
        unsafe {
            PostMessageW(
                Some(self.hwnd),
                WM_SYSCOMMAND,
                WPARAM(command as usize),
                position,
            )
        }
        .log_err();
    }

    pub(crate) fn caption_menu(&self, position: LPARAM) {
        // The drawn caption is inside the client rectangle. Tracking the
        // system menu directly bypasses the frame's command-state update.
        let menu = unsafe { GetSystemMenu(self.hwnd, false) };
        if menu.is_invalid() {
            return;
        }
        let maximized = self.state.is_maximized();
        for (command, enabled) in [
            (SC_RESTORE, maximized),
            (SC_MOVE, self.is_movable && !maximized),
            (SC_SIZE, self.is_resizable && !maximized),
            (SC_MINIMIZE, self.is_minimizable),
            (SC_MAXIMIZE, self.is_resizable && !maximized),
        ] {
            let state = if enabled { MF_ENABLED } else { MF_GRAYED };
            let _ = unsafe { EnableMenuItem(menu, command, MF_BYCOMMAND | state) };
        }
        unsafe { SetMenuDefaultItem(menu, SC_CLOSE, 0) }.log_err();
        // No caption or callback borrow may span this nested message loop.
        let command = unsafe {
            TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD,
                position.0 as i16 as i32,
                (position.0 >> 16) as i16 as i32,
                None,
                self.hwnd,
                None,
            )
        };
        if command.0 != 0 && !self.destroyed.get() {
            self.post_system_command(command.0 as u32, position);
        }
    }
}

pub(crate) fn pack(point: POINT) -> LPARAM {
    LPARAM((point.x as u16 as isize) | ((point.y as u16 as isize) << 16))
}

pub(crate) fn maximized_client(proposed: RECT) -> Option<RECT> {
    let monitor = unsafe { MonitorFromRect(&proposed, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.ok().ok()?;
    let mut work = info.rcWork;
    for edge in [ABE_TOP, ABE_RIGHT, ABE_BOTTOM, ABE_LEFT] {
        let mut bar = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            uEdge: edge,
            rc: info.rcMonitor,
            ..Default::default()
        };
        if unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) } != 0 {
            reserve_edge(&mut work, info.rcMonitor, edge);
        }
    }
    Some(work)
}

fn reserve_edge(work: &mut RECT, screen: RECT, edge: u32) {
    // Leave the shell a physical reveal strip only if the work area hasn't
    // already reserved one on this monitor.
    match edge {
        ABE_TOP if work.top == screen.top => work.top += 2,
        ABE_BOTTOM if work.bottom == screen.bottom => work.bottom -= 2,
        ABE_LEFT if work.left == screen.left => work.left += 2,
        ABE_RIGHT if work.right == screen.right => work.right -= 2,
        _ => {}
    }
}

pub(crate) fn edge(point: POINT, width: i32, height: i32, frame: i32, right: i32) -> Option<u32> {
    if !(0..width).contains(&point.x) || !(0..height - frame).contains(&point.y) {
        return None;
    }
    let top = point.y < frame;
    if point.x >= width - right {
        Some(if top { HTTOPRIGHT } else { HTRIGHT })
    } else if point.x < frame {
        Some(if top { HTTOPLEFT } else { HTLEFT })
    } else {
        top.then_some(HTTOP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::WindowControlArea as Area;
    use gpui::{point, px};

    fn mouse(button: u32) -> Press {
        Press {
            button,
            pointer: None,
        }
    }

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
            pressed.set(Some(mouse(HTCLOSE)));
            dispatch(msg, owner, false);
            assert_eq!(pressed.get(), Some(mouse(HTCLOSE)));
            dispatch(WM_CAPTURECHANGED, handle, true);
            assert_eq!(pressed.get(), Some(mouse(HTCLOSE)));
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
            pressed.set(Some(mouse(button)));
            assert_eq!(up(HTCAPTION, maximized), None);
            assert_eq!(up(button, maximized), None);
            pressed.set(Some(mouse(button)));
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
        assert!(dispatch_exit(
            &callbacks,
            Some(mouse(HTCLOSE)),
            Default::default
        ));
        assert_eq!(seen.take(), Some(Some(gpui::MouseButton::Left)));
        assert!(dispatch_exit(&callbacks, None, Default::default));
        assert_eq!(seen.take(), Some(None));
    }

    #[test]
    fn losing_capture_or_cancelling_mode_disarms_release() {
        let handle = HWND(std::ptr::dangling_mut());
        let pressed = Cell::new(None);
        for capture in [Some(HWND::default()), None] {
            pressed.set(Some(mouse(HTCLOSE)));
            assert!(!cancel(&pressed, handle, Some(handle)));
            assert!(cancel(&pressed, handle, capture));
            assert!(!cancel(&pressed, handle, capture));
            assert_eq!(finish(&pressed, Some(HTCLOSE as isize)), None);
        }
    }

    #[test]
    fn client_targets_end_at_the_painted_pixel_even_at_fractional_scale() {
        let rect = |l, r| Bounds::from_corners(point(px(l), px(0.)), point(px(r), px(40.)));
        let regions = [(rect(10., 30.), None), (rect(-20., 90.), Some(Area::Drag))];
        for (scale, left, right) in [(1., 10, 30), (1.25, 12, 37), (1.5, 15, 45)] {
            let at = |x| hit(&regions, POINT { x, y: 20 }, scale);
            assert_eq!(at(left - 1), Some(Area::Drag));
            assert_eq!(at(left), None);
            assert_eq!(at(right - 1), None);
            assert_eq!(at(right), Some(Area::Drag));
        }
    }

    #[test]
    fn first_hit_uses_the_supplied_point_at_the_current_scale() {
        let rect = |x, y, r, b| Bounds::from_corners(point(px(x), px(y)), point(px(r), px(b)));
        let regions = [
            (rect(33., 21., 35., 27.), None),
            (rect(13., 17., 44., 41.), Some(Area::Max)),
            (rect(44., 17., 73., 41.), Some(Area::Close)),
            (rect(4., 9., 81., 64.), Some(Area::Drag)),
        ];
        let at = |x, y, scale| hit(&regions, POINT { x, y }, scale);
        assert_eq!(at(43, 24, 1.), Some(Area::Max));
        assert_eq!(at(44, 24, 1.), Some(Area::Close));
        assert_eq!(at(44, 24, 1.25), Some(Area::Max));
        assert_eq!(at(55, 24, 1.25), Some(Area::Close));
        assert_eq!(at(19, 30, 1.5), Some(Area::Max));
        assert_eq!(at(34, 24, 1.), None);
        assert_eq!(at(43, 41, 1.), Some(Area::Drag));
        assert_eq!(at(81, 41, 1.), None);
        assert_eq!(at(-1, 21, 1.), None);
    }

    #[test]
    fn nested_release_cancels_before_capture_loss_and_the_next_press_still_works() {
        let handle = HWND(std::ptr::dangling_mut());
        let pressed = Cell::new(Some(mouse(HTCLOSE)));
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

        pressed.set(Some(mouse(HTCLOSE)));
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
                pressed.set(Some(mouse(button)));
                assert_eq!(finish(&pressed, hit), None);
                assert_eq!(finish(&pressed, over), None);
            }
            pressed.set(Some(mouse(button)));
            assert_eq!(finish(&pressed, over), Some(button));
            assert_eq!(finish(&pressed, over), None);
        }
    }

    #[test]
    fn restored_resize_band_wins_over_each_caption_button() {
        for (area, button) in [
            (Area::Close, HTCLOSE),
            (Area::Max, HTMAXBUTTON),
            (Area::Min, HTMINBUTTON),
        ] {
            for edge in [HTTOP, HTTOPLEFT, HTTOPRIGHT, HTLEFT, HTRIGHT] {
                let at = |maximized| target(Some(edge), Some(area), true, true, true, maximized);
                assert_eq!(at(false), Some(edge));
                assert_eq!(at(true), Some(button));
                assert_eq!(
                    route(
                        WM_NCLBUTTONDOWN,
                        WPARAM(edge as usize),
                        || unreachable!(),
                        || unreachable!()
                    ),
                    None
                );
            }
        }
    }

    #[test]
    fn other_areas_keep_the_resize_band() {
        for (area, movable, minimizable) in [
            (None, true, true),
            (Some(Area::Drag), true, true),
            (Some(Area::Min), false, false),
        ] {
            assert_eq!(
                target(Some(HTTOP), area, movable, true, minimizable, false),
                Some(HTTOP)
            );
        }
    }

    #[test]
    fn restore_keeps_the_snap_target_and_a_maximized_frame_has_no_resize_fallback() {
        for maximized in [false, true] {
            for (area, result) in [
                (Area::Min, HTMINBUTTON),
                (Area::Max, HTMAXBUTTON),
                (Area::Close, HTCLOSE),
                (Area::Drag, HTCAPTION),
            ] {
                assert_eq!(
                    target(None, Some(area), true, true, true, maximized),
                    Some(result)
                );
            }
        }
        assert_eq!(target(None, None, true, true, true, false), None);
        assert_eq!(target(None, None, true, true, true, true), Some(HTCLIENT));
        assert_eq!(
            target(None, Some(Area::Max), false, false, true, false),
            Some(HTNOWHERE)
        );
        assert_eq!(
            target(None, Some(Area::Min), true, true, false, false),
            Some(HTCAPTION)
        );
    }

    #[test]
    fn frame_covers_the_top_of_the_buttons_and_stops_at_the_client() {
        let at = |x, y| edge(POINT { x, y }, 800, 600, 10, 9);
        assert_eq!(at(737, 0), Some(HTTOP));
        assert_eq!(at(790, 9), Some(HTTOP));
        assert_eq!(at(791, 9), Some(HTTOPRIGHT));
        assert_eq!(at(799, 18), Some(HTRIGHT));
        assert_eq!(at(790, 10), None);
        assert_eq!(at(799, 599), None);
        assert_eq!(at(800, 0), None);
    }

    #[test]
    fn every_release_consumes_the_press_even_after_leaving_or_cancelling() {
        let pressed = Cell::new(None);
        for button in [HTMINBUTTON, HTMAXBUTTON, HTCLOSE] {
            let contact = Press {
                button,
                pointer: Some(7),
            };
            pressed.set(Some(contact));
            assert!(!contact.owns(None));
            assert!(!contact.owns(Some(8)));
            assert!(contact.owns(Some(7)));
            assert_eq!(finish(&pressed, Some(button as isize)), Some(button));
            assert_eq!(finish(&pressed, Some(button as isize)), None);
            pressed.set(Some(contact));
            assert_eq!(finish(&pressed, None), None);
            assert_eq!(finish(&pressed, Some(button as isize)), None);
        }
        pressed.set(Some(Press {
            button: HTMAXBUTTON,
            pointer: Some(7),
        }));
        assert_eq!(finish(&pressed, Some(HTCLOSE as isize)), None);
        assert_eq!(finish(&pressed, Some(HTMAXBUTTON as isize)), None);
    }

    #[test]
    fn auto_hide_preserves_existing_work_area_on_a_negative_origin_display() {
        let screen = RECT {
            left: -1920,
            top: -60,
            right: 0,
            bottom: 1020,
        };
        let mut work = RECT {
            bottom: 980,
            ..screen
        };
        for edge in [ABE_TOP, ABE_LEFT, ABE_RIGHT, ABE_BOTTOM, ABE_TOP] {
            reserve_edge(&mut work, screen, edge);
        }
        assert_eq!(
            (work.left, work.top, work.right, work.bottom),
            (-1918, -58, -2, 980)
        );
    }
}
