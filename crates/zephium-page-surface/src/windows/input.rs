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
                unsafe {
                    binding
                        .controller
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
                    if self.generation.get() != generation {
                        return Ok(true);
                    }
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
                self.cursor();
            }
            PlatformInput::Scroll(e) => {
                let delta = match e.delta {
                    ScrollDelta::Pixels(p) => p.map(f32::from),
                    ScrollDelta::Lines(p) | ScrollDelta::Pages(p) => p * 120.,
                };
                for (kind, amount) in [(WM_MOUSEWHEEL, delta.y), (WM_MOUSEHWHEEL, -delta.x)] {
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
