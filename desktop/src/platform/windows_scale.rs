//! The main frame lays out the sidebar in WebView2 CSS pixels. Its
//! rasterization scale can include text scaling as well as monitor DPI.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::WebviewWindow;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, ICoreWebView2Controller3,
};
use webview2_com::{RasterizationScaleChangedEventHandler, ZoomFactorChangedEventHandler};
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, IsIconic};
use zephium_app::{CallbackHandle, Command};
use zephium_core::geometry::Size;
use zephium_engine::{set_window_chrome_scale, window_chrome_scale};

pub fn frame_scale_factor(window: &WebviewWindow) -> Option<f64> {
    window_chrome_scale(window.hwnd().ok()?.0 as isize)
}

pub fn content_size(window: &WebviewWindow) -> Option<Size> {
    let scale = frame_scale_factor(window)?;
    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
    Some(Size::new(size.width, size.height))
}

pub(super) fn frame_scale(owner: HWND, dpi: u32) -> f64 {
    window_chrome_scale(owner.0 as isize).unwrap_or(f64::from(dpi) / 96.0)
}

fn pixels_per_css_pixel(raster: f64, zoom: f64) -> Option<f64> {
    let scale = raster * zoom;
    (raster > 0.0 && zoom > 0.0 && scale.is_finite() && scale > 0.0).then_some(scale)
}

fn read_scale(controller: &ICoreWebView2Controller) -> Option<f64> {
    let raster = controller.cast::<ICoreWebView2Controller3>().ok()?;
    let (mut scale, mut zoom) = (0.0, 0.0);
    // SAFETY: the live frame controller is read on its owning UI thread.
    unsafe {
        raster.RasterizationScale(&mut scale).ok()?;
        controller.ZoomFactor(&mut zoom).ok()?;
    }
    pixels_per_css_pixel(scale, zoom)
}

pub fn watch_window_scale(window: &WebviewWindow, shell: CallbackHandle) {
    let Ok(owner) = window.hwnd() else {
        return;
    };
    let parent = owner.0 as isize;
    let live = Arc::new(AtomicBool::new(true));
    let lifetime = live.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            lifetime.store(false, Ordering::Release);
            set_window_chrome_scale(parent, None);
        }
    });
    let _ = window.with_webview(move |webview| {
        let _ = observe(&webview.controller(), move |source| {
            let scale = read_scale(source);
            if !live.load(Ordering::Acquire) || !set_window_chrome_scale(parent, scale) {
                return;
            }
            let owner = HWND(parent as *mut _);
            let mut client = RECT::default();
            // SAFETY: this UI-thread callback only reads the live owner's client area.
            let scale = unsafe {
                if IsIconic(owner).as_bool() || GetClientRect(owner, &mut client).is_err() {
                    return;
                }
                frame_scale(owner, GetDpiForWindow(owner).max(96))
            };
            if client.right > 0 && client.bottom > 0 {
                super::caption::scale_changed(owner);
                super::sidebar_edge::refresh(owner);
                shell.dispatch(Command::SetWindowSize(Size::new(
                    f64::from(client.right) / scale,
                    f64::from(client.bottom) / scale,
                )));
            }
        });
    });
}

// Keep the monitor DPI fallback unless both changes can be observed.
// The controller owns its listeners. They hold no controller or window.
fn observe(
    controller: &ICoreWebView2Controller,
    refresh: impl Fn(&ICoreWebView2Controller) + Clone + 'static,
) -> windows::core::Result<()> {
    let raster = controller.cast::<ICoreWebView2Controller3>()?;
    let on_scale = refresh.clone();
    let on_zoom = refresh.clone();
    let mut token = 0;
    // SAFETY: Tauri supplies this window's controller on the UI thread.
    unsafe {
        raster.add_RasterizationScaleChanged(
            &RasterizationScaleChangedEventHandler::create(Box::new(move |source, _| {
                if let Some(source) = source {
                    on_scale(&source);
                }
                Ok(())
            })),
            &mut token,
        )?;
        let mut zoom_token = 0;
        if let Err(error) = controller.add_ZoomFactorChanged(
            &ZoomFactorChangedEventHandler::create(Box::new(move |source, _| {
                if let Some(source) = source {
                    on_zoom(&source);
                }
                Ok(())
            })),
            &mut zoom_token,
        ) {
            let _ = raster.remove_RasterizationScaleChanged(token);
            return Err(error);
        }
    }
    refresh(controller);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_frame_metrics_fall_back_to_the_current_monitor() {
        let owner = HWND(709_isize as *mut _);
        assert_eq!(frame_scale(owner, 144), 1.5);
        set_window_chrome_scale(owner.0 as isize, Some(1.875));
        assert_eq!(frame_scale(owner, 144), 1.875);
        set_window_chrome_scale(owner.0 as isize, None);
        assert_eq!(frame_scale(owner, 120), 1.25);
    }

    #[test]
    fn scale_tracks_the_frame_even_when_dpi_is_unchanged() {
        assert_eq!(pixels_per_css_pixel(1.0, 1.0), Some(1.0));
        assert_eq!(pixels_per_css_pixel(1.25, 1.0), Some(1.25));
        assert_eq!(pixels_per_css_pixel(1.0, 1.25), Some(1.25));
        assert_eq!(pixels_per_css_pixel(1.5, 1.25), Some(1.875));
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MAX] {
            assert_eq!(pixels_per_css_pixel(bad, 2.0), None);
            assert_eq!(pixels_per_css_pixel(2.0, bad), None);
        }
    }
}
