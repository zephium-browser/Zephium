use super::*;
use crate::press::Down;
use gpui::{DispatchEventResult, MouseButton, NavigationDirection, PlatformInput, ScrollDelta};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};

/// A cutout gets capture but deliberately skips GPUI bubbling. On entry,
/// ask for one frame so GPUI's release_unhovered runs even for cached views.
/// Never replay the move or change propagation. The composition dispatcher
/// still owns delivery, capture and the matching native leave.
pub(super) fn observe_entry(window: &mut Window, hitbox: gpui::Hitbox, mut inside: bool) {
    let view = window.current_view();
    window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, window, cx| {
        if phase != gpui::DispatchPhase::Capture || e.pressed_button.is_some() {
            return;
        }
        let over = hitbox.is_hovered(window);
        if over && !inside && window.captured_hitbox().is_none() {
            cx.notify(view);
        }
        inside = over;
    });
}

pub(super) fn mouse(weak: &Weak<Page>, event: &PlatformInput) -> DispatchEventResult {
    let handled = weak.upgrade().is_some_and(|page| {
        let native = page.pdf_button(event);
        let at = page.button_time(event);
        page.route(event, true, native, at).unwrap_or(false)
    });
    DispatchEventResult {
        propagate: !handled,
        default_prevented: handled,
    }
}

/// The wheel distance Windows reported, from the lines it was turned into.
fn wheel(lines: f32, per_notch: u32) -> f32 {
    lines / per_notch.max(1) as f32 * 120.
}

/// How many lines or characters one notch of the wheel moves.
fn per_notch(setting: SYSTEM_PARAMETERS_INFO_ACTION) -> u32 {
    let mut count = 3u32;
    let read = unsafe {
        SystemParametersInfoW(
            setting,
            0,
            Some(std::ptr::from_mut(&mut count).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if read.is_ok() {
        count
    } else {
        3
    }
}

fn button(button: MouseButton, down: bool, double: bool) -> (u32, u32, u32) {
    let (base, mask, data) = match button {
        MouseButton::Left => (WM_LBUTTONDOWN, 1, 0),
        MouseButton::Right => (WM_RBUTTONDOWN, 2, 0),
        MouseButton::Middle => (WM_MBUTTONDOWN, 16, 0),
        MouseButton::Navigate(NavigationDirection::Back) => (WM_XBUTTONDOWN, 32, 1),
        MouseButton::Navigate(NavigationDirection::Forward) => (WM_XBUTTONDOWN, 64, 2),
    };
    (
        base + if !down {
            1
        } else if double {
            2
        } else {
            0
        },
        mask,
        data,
    )
}

impl Page {
    pub(super) fn cursor(&self) {
        if let Some(binding) = self.live() {
            let mut cursor = HCURSOR::default();
            unsafe {
                if binding.visual.Cursor(&mut cursor).is_ok() {
                    SetCursor(Some(cursor));
                }
            }
        }
    }

    pub(super) fn route(
        self: &Rc<Self>,
        event: &PlatformInput,
        focus: bool,
        native: Option<pdf::Button>,
        at: Option<u64>,
    ) -> Result<bool> {
        let Some(binding) = self.live() else {
            return Ok(false);
        };
        let Some((_, dpi)) = self.geometry.get() else {
            return Ok(false);
        };
        let (pos, mods) = match event {
            PlatformInput::MouseDown(e) => (e.position, e.modifiers),
            PlatformInput::MouseUp(e) => (e.position, e.modifiers),
            PlatformInput::MouseMove(e) => (e.position, e.modifiers),
            PlatformInput::MouseExited(e) => (e.position, e.modifiers),
            PlatformInput::Scroll(e) => (e.position, e.modifiers),
            _ => return Ok(false),
        };
        let client = POINT {
            x: (f32::from(pos.x) as f64 * dpi).round() as i32,
            y: (f32::from(pos.y) as f64 * dpi).round() as i32,
        };
        let Some(local) = self.local(client) else {
            return Ok(false);
        };
        let generation = self.generation.get();
        let send = |kind: u32, data: u32| {
            if self.generation.get() != generation {
                return Ok(());
            }
            let mask =
                self.buttons.get() | (u32::from(mods.control) << 3) | (u32::from(mods.shift) << 2);
            unsafe {
                binding.visual.SendMouseInput(
                    COREWEBVIEW2_MOUSE_EVENT_KIND(kind as i32),
                    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(mask as i32),
                    data,
                    local,
                )
            }
        };
        let leave = matches!(event, PlatformInput::MouseExited(_));
        if leave || (self.buttons.get() == 0 && !self.hit(client)) {
            self.pdf_press.clear();
            self.press.leave_mouse();
            if self.hover.replace(false) {
                send(COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE.0 as u32, 0)?;
            }
            return Ok(leave);
        }
        self.hover.set(true);
        match event {
            PlatformInput::MouseDown(e) => {
                let (kind, mask, data) = button(e.button, true, e.click_count == 2);
                if focus {
                    self.enter(&binding, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
                    if self.generation.get() != generation {
                        return Ok(true);
                    }
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                }
                self.buttons.set(self.buttons.get() | mask);
                super::drag::held(Some(self.item));
                self.pdf_press
                    .down(native.filter(|_| self.pdf_hit(&binding, client)), client);
                self.press
                    .down(at.map(|at| Down::click(at, client.x, client.y)));
                if let Err(error) = send(kind, data) {
                    self.pdf_press.clear();
                    self.press.leave_mouse();
                    return Err(error.into());
                }
            }
            PlatformInput::MouseUp(e) => {
                let (kind, mask, data) = button(e.button, false, false);
                // GPUI releases capture before dispatching up. The matching
                // down on this page and the current hit test survive that.
                self.pdf_press
                    .up(native.filter(|_| self.pdf_hit(&binding, client)), client);
                // Let go outside, it is no click. The page hears of the
                // release within `send` and may answer at once.
                self.press
                    .up(at.filter(|_| self.hit(client)), client.x, client.y);
                self.buttons.set(self.buttons.get() & !mask);
                super::drag::held(None);
                let result = send(kind, data);
                if result.is_err() {
                    self.pdf_press.clear();
                    self.press.clear();
                }
                if self.buttons.get() == 0 && unsafe { GetCapture() } == self.hwnd {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                result?;
            }
            PlatformInput::MouseMove(e) => {
                if e.pressed_button.is_none() {
                    super::drag::held(None);
                }
                self.pdf_press.moved(client);
                self.press.moved(client.x, client.y);
                send(WM_MOUSEMOVE, 0)?;
                #[cfg(feature = "measure-overlay")]
                self.moves_sent.set(self.moves_sent.get().wrapping_add(1));
                self.cursor();
            }
            PlatformInput::Scroll(e) => {
                self.pdf_press.clear();
                // Lines already carry the person's wheel setting, which the
                // page applies itself.
                let (x, y) = match e.delta {
                    ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                    ScrollDelta::Lines(p) => (
                        wheel(p.x, per_notch(SPI_GETWHEELSCROLLCHARS)),
                        wheel(p.y, per_notch(SPI_GETWHEELSCROLLLINES)),
                    ),
                    ScrollDelta::Pages(p) => (wheel(p.x, 1), wheel(p.y, 1)),
                };
                for (kind, amount) in [(WM_MOUSEWHEEL, y), (WM_MOUSEHWHEEL, -x)] {
                    if amount != 0. {
                        send(kind, amount.round() as i32 as u32)?;
                    }
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::wheel;
    use gpui::{
        canvas, div, point, prelude::*, px, DispatchPhase, HitboxBehavior, MouseMoveEvent,
        TestAppContext, VisualTestContext, Window,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    #[derive(Clone, Default)]
    struct Crossing {
        hover: Rc<RefCell<Vec<bool>>>,
        moves: Rc<Cell<usize>>,
    }

    impl Render for Crossing {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let hover = self.hover.clone();
            let moves = self.moves.clone();
            div()
                .size_full()
                .child(
                    canvas(
                        |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::BlockMouse),
                        move |_, hit, w, _| {
                            super::observe_entry(w, hit.clone(), moves.get() > 0);
                            // Stand in for a cutout: delivery after capture, no bubble.
                            w.on_mouse_event(move |_: &MouseMoveEvent, phase, w, cx| {
                                if phase == DispatchPhase::Capture && hit.is_hovered(w) {
                                    moves.set(moves.get() + 1);
                                    cx.stop_propagation();
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_full(),
                )
                .child(
                    div()
                        .id("card")
                        .absolute()
                        .left(px(20.))
                        .size(px(80.))
                        .occlude()
                        .on_hover(move |over, _, _| hover.borrow_mut().push(*over)),
                )
        }
    }

    #[gpui::test]
    fn one_native_move_releases_gpui_hover_without_replay(cx: &mut TestAppContext) {
        let state = Crossing::default();
        let window = cx.add_window(|_, _| state.clone());
        let mut view = VisualTestContext::from_window(window.into(), cx);
        view.update(|w, _| w.refresh());
        view.run_until_parked();
        view.simulate_mouse_move(point(px(50.), px(40.)), None, Default::default());
        assert_eq!(*state.hover.borrow(), [true]);
        assert_eq!(state.moves.get(), 0);
        view.simulate_mouse_move(point(px(140.), px(40.)), None, Default::default());
        view.run_until_parked();
        assert_eq!(*state.hover.borrow(), [true, false]);
        assert_eq!(state.moves.get(), 1);
    }

    #[test]
    fn a_page_scrolls_as_far_as_the_wheel_turned() {
        for lines in [1, 3, 7] {
            for turned in [120., -120., -13., 1.] {
                let reported = turned / 120. * lines as f32;
                assert_eq!(wheel(reported, lines).round(), turned);
            }
        }
        assert_eq!(wheel(0., 0), 0.);
    }
}
