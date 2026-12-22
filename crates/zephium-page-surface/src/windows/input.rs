use super::*;
use gpui::{DispatchEventResult, MouseButton, NavigationDirection, PlatformInput, ScrollDelta};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};

pub(super) fn mouse(weak: &Weak<Page>, event: &PlatformInput) -> DispatchEventResult {
    let handled = weak
        .upgrade()
        .is_some_and(|page| page.route(event).unwrap_or(false));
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

    fn route(&self, event: &PlatformInput) -> Result<bool> {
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
            if self.hover.replace(false) {
                send(COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE.0 as u32, 0)?;
            }
            return Ok(leave);
        }
        self.hover.set(true);
        match event {
            PlatformInput::MouseDown(e) => {
                let (kind, mask, data) = button(e.button, true, e.click_count == 2);
                self.enter(&binding, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
                if self.generation.get() != generation {
                    return Ok(true);
                }
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.buttons.set(self.buttons.get() | mask);
                send(kind, data)?;
            }
            PlatformInput::MouseUp(e) => {
                let (kind, mask, data) = button(e.button, false, false);
                self.buttons.set(self.buttons.get() & !mask);
                let result = send(kind, data);
                if self.buttons.get() == 0 && unsafe { GetCapture() } == self.hwnd {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                result?;
            }
            PlatformInput::MouseMove(_) => {
                send(WM_MOUSEMOVE, 0)?;
                #[cfg(feature = "measure-overlay")]
                self.moves_sent.set(self.moves_sent.get().wrapping_add(1));
                self.cursor();
            }
            PlatformInput::Scroll(e) => {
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
