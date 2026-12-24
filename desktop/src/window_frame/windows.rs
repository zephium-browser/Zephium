use tauri::WebviewWindow;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowRect, IsZoomed, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
    WINDOWPLACEMENT,
};

use super::{Monitor, Placement, WindowFrame, WindowMonitor, WindowRect};

fn monitor(monitor: &tauri::Monitor) -> Monitor {
    let scale = monitor.scale_factor();
    let work = monitor.work_area();
    Monitor {
        identity: WindowMonitor {
            name: monitor.name().cloned(),
            bounds: WindowRect {
                x: f64::from(monitor.position().x) / scale,
                y: f64::from(monitor.position().y) / scale,
                width: f64::from(monitor.size().width) / scale,
                height: f64::from(monitor.size().height) / scale,
            },
        },
        work: WindowRect {
            x: f64::from(work.position.x) / scale,
            y: f64::from(work.position.y) / scale,
            width: f64::from(work.size.width) / scale,
            height: f64::from(work.size.height) / scale,
        },
    }
}

pub(super) fn monitors(window: &WebviewWindow) -> Result<(Vec<Monitor>, usize, usize), String> {
    let error = |error: tauri::Error| error.to_string();
    let primary = window
        .primary_monitor()
        .map_err(error)?
        .map(|m| monitor(&m).identity);
    let current = window
        .current_monitor()
        .map_err(error)?
        .map(|m| monitor(&m).identity);
    let monitors: Vec<_> = window
        .available_monitors()
        .map_err(error)?
        .iter()
        .map(monitor)
        .collect();
    let primary = monitors
        .iter()
        .position(|m| Some(&m.identity) == primary.as_ref())
        .unwrap_or(0);
    let current = monitors
        .iter()
        .position(|m| Some(&m.identity) == current.as_ref())
        .unwrap_or(primary);
    Ok((monitors, primary, current))
}

/// The physical outer frame as x, y, width and height.
fn to_physical(rect: WindowRect, scale: f64) -> [i32; 4] {
    [rect.x, rect.y, rect.width, rect.height].map(|value| (value * scale).round() as i32)
}

fn to_logical(rect: RECT, scale: f64) -> WindowRect {
    WindowRect {
        x: f64::from(rect.left) / scale,
        y: f64::from(rect.top) / scale,
        width: (f64::from(rect.right) - f64::from(rect.left)) / scale,
        height: (f64::from(rect.bottom) - f64::from(rect.top)) / scale,
    }
}

/// The frame Restore returns to. A maximized or snapped window's own rectangle
/// is only where it stands for now; Windows keeps the size it had before in
/// `restored`. `offset` turns that from workspace to screen coordinates.
fn normal_rect(standing: RECT, restored: RECT, offset: (i32, i32), maximized: bool) -> RECT {
    let size = |rect: RECT| (rect.right - rect.left, rect.bottom - rect.top);
    if !maximized && size(standing) == size(restored) {
        return standing;
    }
    RECT {
        left: restored.left + offset.0,
        top: restored.top + offset.1,
        right: restored.right + offset.0,
        bottom: restored.bottom + offset.1,
    }
}

pub(super) fn apply(
    window: &WebviewWindow,
    plan: &Placement,
    target: &Monitor,
) -> Result<(), String> {
    let monitor = window
        .available_monitors()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|m| monitor(m).identity == target.identity)
        .ok_or("window monitor disconnected during placement")?;
    let scale = monitor.scale_factor();
    let [x, y, width, height] = to_physical(plan.bounds, scale);
    let hwnd = window.hwnd().map_err(|e| e.to_string())?;
    // Set the outer frame, including any nonclient border, without showing or
    // activating it. Maximization is deferred to the trusted first reveal.
    // SAFETY: acquire this Tauri window's HWND for this synchronous call only;
    // never retain or dereference it. SetWindowPos permits a non-owner thread
    // and validates the OS handle if destruction races. Coordinates and flags
    // are passed by value; there is no output buffer.
    let place = || unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    };
    // Arriving on a display of another DPI rescales the window during the first
    // call. The second then sets the exact saved size, and otherwise does nothing.
    place().and_then(|()| place()).map_err(|e| e.to_string())
}

pub(super) fn capture(window: &WebviewWindow) -> Option<WindowFrame> {
    if window.is_minimized().ok()? {
        return None;
    }
    let display = window.current_monitor().ok()??;
    let monitor = monitor(&display);
    let scale = display.scale_factor();
    let hwnd = window.hwnd().ok()?;
    let fullscreen = window.is_fullscreen().ok()?;
    let mut bounds = RECT::default();
    // Native state is queried directly: Tao's cached maximized flag can lag
    // WM_SIZE delivery during maximize/restore.
    // SAFETY: HWND was just acquired from Tauri and is used only during this
    // capture. IsZoomed accepts an opaque OS handle from any thread, including
    // the shutdown worker; it retains no pointer and has no output buffer.
    let maximized = unsafe { IsZoomed(hwnd).as_bool() };
    // SAFETY: use the same transient Tauri HWND; GetWindowRect may run on the
    // event thread or the shutdown worker. Its output buffer is an initialized,
    // exclusively borrowed RECT, live for the synchronous call and not retained.
    unsafe { GetWindowRect(hwnd, &mut bounds) }.ok()?;
    if !fullscreen {
        let mut placement = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        // SAFETY: use the same transient Tauri HWND on the event or shutdown
        // thread. The output buffer is an initialized, exclusively borrowed
        // WINDOWPLACEMENT with length set to its exact size; it remains live
        // throughout the synchronous call, which does not retain the pointer.
        unsafe { GetWindowPlacement(hwnd, &mut placement) }.ok()?;
        // WINDOWPLACEMENT uses workspace coordinates. Convert to screen
        // coordinates when a taskbar occupies the left or top display edge.
        let work = display.work_area();
        bounds = normal_rect(
            bounds,
            placement.rcNormalPosition,
            (
                work.position.x - display.position().x,
                work.position.y - display.position().y,
            ),
            maximized,
        );
    }
    Some(WindowFrame {
        bounds: if fullscreen {
            monitor.work
        } else {
            to_logical(bounds, scale)
        },
        monitor: monitor.identity,
        maximized: maximized || fullscreen,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn main_window_frame_snapping_keeps_the_size_from_before() {
        let before = rect(200, 100, 1400, 900);
        let snapped = rect(0, 0, 680, 1032);
        assert_eq!(normal_rect(snapped, before, (0, 0), false), before);
        let maximized = rect(-8, -8, 1928, 1040);
        assert_eq!(normal_rect(maximized, before, (0, 0), true), before);
        // A taskbar along the top shifts workspace coordinates.
        assert_eq!(
            normal_rect(maximized, before, (0, 48), true),
            rect(200, 148, 1400, 948)
        );
        // An ordinary window is saved where it really stands.
        assert_eq!(
            normal_rect(before, rect(200, 52, 1400, 852), (0, 48), false),
            before
        );
    }

    #[test]
    fn main_window_frame_survives_restarts_at_every_display_scale() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25] {
            for (width, height) in [(1200, 800), (1201, 803), (1537, 911)] {
                let mut current = rect(37, 41, 37 + width, 41 + height);
                for _ in 0..20 {
                    let [x, y, w, h] = to_physical(to_logical(current, scale), scale);
                    assert_eq!((w, h), (width, height), "at {scale}");
                    current = rect(x, y, x + w, y + h);
                }
                assert_eq!((current.left, current.top), (37, 41));
            }
        }
    }
}
