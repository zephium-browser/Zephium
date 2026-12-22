//! The frame owns native input. GPUI supplies clipped logical rectangles
//! in front-to-back order, including client controls covering a drag area.

use std::cell::{Cell, RefCell};

use gpui::{Bounds, CaptionState, Hsla, Pixels, WindowControlArea as Area, rgb};
use gpui_util::ResultExt as _;
use windows::Win32::{
    Foundation::{LPARAM, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Input::{KeyboardAndMouse::*, Pointer::*},
        Shell::{
            ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA,
            SHAppBarMessage,
        },
        WindowsAndMessaging::*,
    },
};

use crate::WindowsWindowInner;

type Region = (Bounds<Pixels>, Option<Area>);

pub(crate) struct Caption {
    regions: RefCell<Vec<Region>>,
    pub(crate) state: Cell<CaptionState>,
    pointer: Cell<Option<u32>>,
}

impl Caption {
    pub(crate) fn new() -> Self {
        Self {
            regions: RefCell::default(),
            state: Cell::new(CaptionState {
                contrast: contrast(),
                ..Default::default()
            }),
            pointer: Cell::default(),
        }
    }

    pub(crate) fn replace(&self, regions: &mut dyn Iterator<Item = Region>) {
        let mut map = self.regions.borrow_mut();
        map.clear();
        map.extend(regions);
    }

    pub(crate) fn at(&self, client: POINT, scale: f32) -> Option<Area> {
        hit(&self.regions.borrow(), client, scale)
    }
}

fn hit(regions: &[Region], point: POINT, scale: f32) -> Option<Area> {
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

pub(crate) fn target(
    area: Option<Area>,
    movable: bool,
    resizable: bool,
    minimizable: bool,
    maximized: bool,
) -> Option<u32> {
    match area {
        Some(Area::Close) => Some(HTCLOSE),
        Some(Area::Max) if resizable => Some(HTMAXBUTTON),
        Some(Area::Min) if minimizable => Some(HTMINBUTTON),
        Some(Area::Drag) if !movable => None,
        Some(_) if movable => Some(HTCAPTION),
        Some(_) => Some(HTNOWHERE),
        None if maximized => Some(HTCLIENT),
        None => None,
    }
}

fn button(hit: u32) -> Option<Area> {
    match hit {
        HTMINBUTTON => Some(Area::Min),
        HTMAXBUTTON => Some(Area::Max),
        HTCLOSE => Some(Area::Close),
        _ => None,
    }
}

fn release(state: &mut CaptionState, over: Option<Area>) -> Option<Area> {
    state.hot = over;
    state
        .pressed
        .take()
        .filter(|pressed| Some(*pressed) == over)
}

impl WindowsWindowInner {
    fn feedback(&self, change: impl FnOnce(&mut CaptionState)) {
        let cell = &self.state.caption.state;
        let mut state = cell.get();
        change(&mut state);
        if cell.replace(state) != state
            && let Some(mut changed) = self.state.callbacks.caption_changed.take()
        {
            changed();
            self.state.callbacks.caption_changed.set(Some(changed));
        }
    }

    pub(crate) fn caption_colors(&self) {
        let colors = contrast();
        self.feedback(|state| state.contrast = colors);
    }

    pub(crate) fn caption_command(&self, area: Area) {
        let command = match area {
            Area::Min if self.is_minimizable => SC_MINIMIZE,
            Area::Max if self.is_resizable && self.state.is_maximized() => SC_RESTORE,
            Area::Max if self.is_resizable => SC_MAXIMIZE,
            Area::Close => SC_CLOSE,
            _ => return,
        };
        self.post_system_command(command, LPARAM(0));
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

    fn caption_menu(&self, position: LPARAM) {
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

    fn finish_caption(&self, over: Option<Area>, cancel: bool) {
        let mut state = self.state.caption.state.get();
        let pointer = self.state.caption.pointer.take();
        let command = release(&mut state, over);
        if cancel || pointer.is_some() {
            state.hot = None;
        }
        let was_pressed = self.state.caption.state.get().pressed.is_some();
        self.feedback(|current| *current = state);
        // ReleaseCapture synchronously reports WM_CAPTURECHANGED.
        if was_pressed && pointer.is_none() && unsafe { GetCapture() } == self.hwnd {
            unsafe { ReleaseCapture() }.log_err();
        }
        if !cancel && let Some(area) = command {
            self.caption_command(area);
        }
    }

    /// A captured mouse moves and releases in client coordinates. A pointer
    /// keeps its id even when implicit capture changes NC to client messages.
    pub(crate) fn caption_message(&self, msg: u32, w: WPARAM, l: LPARAM) -> bool {
        let caption = &self.state.caption;
        let held = caption.state.get().pressed.is_some();
        let pointer = caption.pointer.get();
        let id = w.0 as u16 as u32;
        let over = |screen| {
            self.handle_hit_test_msg(self.hwnd, screen)
                .and_then(|hit| button(hit as u32))
        };
        match msg {
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => self.caption_colors(),
            WM_CANCELMODE | WM_DPICHANGED | WM_DESTROY => self.finish_caption(None, true),
            WM_ACTIVATE if id == 0 => self.finish_caption(None, true),
            WM_CAPTURECHANGED if held && pointer.is_none() => self.finish_caption(None, true),
            WM_POINTERCAPTURECHANGED if pointer == Some(id) => self.finish_caption(None, true),
            WM_NCMOUSELEAVE | WM_MOUSEMOVE if !held => self.feedback(|s| s.hot = None),
            WM_NCMOUSEMOVE if pointer.is_none() => self.feedback(|s| s.hot = button(id)),
            // Keep the release non-client. A press-and-hold can also arrive
            // directly as a context request. Leave child and keyboard menus alone.
            WM_NCRBUTTONDOWN if id == HTCAPTION => return true,
            WM_NCRBUTTONUP | WM_CONTEXTMENU
                if !held
                    && ((msg == WM_NCRBUTTONUP && id == HTCAPTION)
                        || (msg == WM_CONTEXTMENU
                            && w.0 == self.hwnd.0 as usize
                            && l.0 as u32 != u32::MAX))
                    && self.handle_hit_test_msg(self.hwnd, l) == Some(HTCAPTION as isize) =>
            {
                self.caption_menu(l);
                return true;
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if button(id).is_some() => {
                if !held && over(l) == button(id) {
                    unsafe { SetCapture(self.hwnd) };
                    if unsafe { GetCapture() } == self.hwnd {
                        self.feedback(|s| {
                            s.hot = button(id);
                            s.pressed = s.hot;
                        });
                    }
                }
                return true;
            }
            WM_NCLBUTTONUP if held || button(id).is_some() => {
                if held && pointer.is_none() {
                    self.finish_caption(over(l).filter(|area| Some(*area) == button(id)), false);
                }
                return true;
            }
            WM_MOUSEMOVE | WM_LBUTTONUP if held && pointer.is_none() => {
                let mut point = POINT {
                    x: l.0 as i16 as i32,
                    y: (l.0 >> 16) as i16 as i32,
                };
                let hit = unsafe { ClientToScreen(self.hwnd, &mut point) }
                    .as_bool()
                    .then(|| over(pack(point)))
                    .flatten();
                if msg == WM_LBUTTONUP {
                    self.finish_caption(hit, false);
                } else {
                    self.feedback(|s| s.hot = hit);
                }
                return true;
            }
            WM_NCPOINTERDOWN | WM_POINTERDOWN => {
                let Some(area) = over(l) else { return false };
                let mut info = POINTER_INFO::default();
                if unsafe { GetPointerInfo(id, &mut info) }.is_err()
                    || !matches!(info.pointerType, PT_TOUCH | PT_PEN)
                {
                    return false;
                }
                if !held
                    && info.pointerFlags.contains(POINTER_FLAG_PRIMARY)
                    && !info.pointerFlags.contains(POINTER_FLAG_CANCELED)
                {
                    caption.pointer.set(Some(id));
                    self.feedback(|s| {
                        s.hot = Some(area);
                        s.pressed = s.hot;
                    });
                }
                return true;
            }
            WM_POINTERUPDATE | WM_NCPOINTERUPDATE | WM_POINTERUP | WM_NCPOINTERUP
                if pointer == Some(id) =>
            {
                let mut info = POINTER_INFO::default();
                if unsafe { GetPointerInfo(id, &mut info) }.is_err()
                    || info.pointerFlags.contains(POINTER_FLAG_CANCELED)
                {
                    self.finish_caption(None, true);
                } else if matches!(msg, WM_POINTERUP | WM_NCPOINTERUP) {
                    self.finish_caption(over(l), false);
                } else {
                    self.feedback(|s| s.hot = over(l));
                }
                return true;
            }
            _ => {}
        }
        false
    }
}

fn pack(point: POINT) -> LPARAM {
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
    use gpui::{point, px};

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
    fn restore_keeps_the_snap_target_and_a_maximized_frame_has_no_resize_fallback() {
        for maximized in [false, true] {
            for (area, result) in [
                (Area::Min, HTMINBUTTON),
                (Area::Max, HTMAXBUTTON),
                (Area::Close, HTCLOSE),
                (Area::Drag, HTCAPTION),
            ] {
                assert_eq!(
                    target(Some(area), true, true, true, maximized),
                    Some(result)
                );
            }
        }
        assert_eq!(target(None, true, true, true, false), None);
        assert_eq!(target(None, true, true, true, true), Some(HTCLIENT));
        assert_eq!(
            target(Some(Area::Max), false, false, true, false),
            Some(HTNOWHERE)
        );
        assert_eq!(
            target(Some(Area::Min), true, true, false, false),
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
        let mut state = CaptionState::default();
        for button in [Area::Min, Area::Max, Area::Close] {
            state.pressed = Some(button);
            assert_eq!(release(&mut state, Some(button)), Some(button));
            assert_eq!(release(&mut state, Some(button)), None);
            state.pressed = Some(button);
            assert_eq!(release(&mut state, None), None);
            assert_eq!(release(&mut state, Some(button)), None);
        }
        state.pressed = Some(Area::Max);
        assert_eq!(release(&mut state, Some(Area::Close)), None);
        assert_eq!(release(&mut state, Some(Area::Max)), None);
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
