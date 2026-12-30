//! Only the UI thread reads the settings or touches the window.

use std::cell::Cell;
use std::rc::Rc;

use async_channel::Sender;
use windows::core::{IInspectable, PWSTR};
use windows::Foundation::{EventHandler, TypedEventHandler};
use windows::System::Power::{EnergySaverStatus, PowerManager};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::RemoteDesktop::{
        WTSClientProtocolType, WTSFreeMemory, WTSQuerySessionInformationW,
        WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
        WTS_CURRENT_SESSION,
    },
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
use windows::UI::ViewManagement::UISettings;

pub(super) struct Notices {
    pub window: Rc<Popup>,
    settings: UISettings,
    effects: Option<i64>,
    power: Option<i64>,
}

pub(super) struct Popup {
    pub hwnd: HWND,
    pub alive: Cell<bool>,
    wake: Sender<()>,
}

impl Notices {
    pub fn new(hwnd: HWND, wake: Sender<()>) -> Option<Self> {
        let window = Rc::new(Popup {
            hwnd,
            alive: Cell::new(false),
            wake: wake.clone(),
        });
        let mut this = Self {
            window,
            settings: UISettings::new().ok()?,
            effects: None,
            power: None,
        };
        let changed = wake.clone();
        let effects = TypedEventHandler::<UISettings, IInspectable>::new(move |_, _| {
            let _ = changed.try_send(());
            Ok(())
        });
        this.effects = Some(this.settings.AdvancedEffectsEnabledChanged(&effects).ok()?);
        let power = EventHandler::<IInspectable>::new(move |_, _| {
            let _ = wake.try_send(());
            Ok(())
        });
        this.power = Some(PowerManager::EnergySaverStatusChanged(&power).ok()?);
        // SAFETY: the subclass owns one reference until removal on this thread.
        unsafe {
            WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).ok()?;
            let ptr = Rc::into_raw(this.window.clone());
            if !SetWindowSubclass(hwnd, Some(message), ptr as usize, 0).as_bool() {
                drop(Rc::from_raw(ptr));
                let _ = WTSUnRegisterSessionNotification(hwnd);
                return None;
            }
        }
        this.window.alive.set(true);
        Some(this)
    }

    pub fn allowed(&self, build: u32) -> bool {
        allows(
            build,
            self.settings.AdvancedEffectsEnabled().ok(),
            PowerManager::EnergySaverStatus().ok(),
            local(),
            high_contrast(),
        )
    }
}

fn allows(
    build: u32,
    effects: Option<bool>,
    saver: Option<EnergySaverStatus>,
    local: Option<bool>,
    contrast: Option<bool>,
) -> bool {
    build >= 22000
        && effects == Some(true)
        && matches!(
            saver,
            Some(EnergySaverStatus::Off | EnergySaverStatus::Disabled)
        )
        && local == Some(true)
        && contrast == Some(false)
}

fn high_contrast() -> Option<bool> {
    let mut value = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure and its size agree. No setting is written.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            value.cbSize,
            Some((&raw mut value).cast()),
            Default::default(),
        )
        .ok()?;
    }
    Some(value.dwFlags.contains(HCF_HIGHCONTRASTON))
}

fn local() -> Option<bool> {
    let mut protocol = PWSTR::null();
    let mut bytes = 0;
    // SAFETY: the session supplies a USHORT. Free every successful reply.
    unsafe {
        WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSClientProtocolType,
            &mut protocol,
            &mut bytes,
        )
        .ok()?;
        if protocol.is_null() {
            return None;
        }
        let local = (bytes as usize == size_of::<u16>()).then(|| protocol.0.read_unaligned() == 0);
        WTSFreeMemory(protocol.0.cast());
        local
    }
}

impl Popup {
    pub fn refresh(&self) {
        let _ = self.wake.try_send(());
    }

    fn detach(&self) {
        if !self.alive.replace(false) {
            return;
        }
        let ptr = std::ptr::from_ref(self);
        // SAFETY: the id is the reference lent to the subclass by new.
        unsafe {
            let _ = WTSUnRegisterSessionNotification(self.hwnd);
            if RemoveWindowSubclass(self.hwnd, Some(message), ptr as usize).as_bool() {
                drop(Rc::from_raw(ptr));
            }
        }
    }
}

unsafe extern "system" fn message(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: take a reference for this call in case removal is nested.
    unsafe {
        let ptr = id as *const Popup;
        Rc::increment_strong_count(ptr);
        let window = Rc::from_raw(ptr);
        match msg {
            WM_NCDESTROY => {
                window.wake.close();
                window.detach();
            }
            WM_WTSSESSION_CHANGE
            | WM_SETTINGCHANGE
            | WM_THEMECHANGED
            | WM_DISPLAYCHANGE
            | WM_DWMCOMPOSITIONCHANGED
            | WM_POWERBROADCAST
            | WM_DPICHANGED => {
                window.refresh();
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

impl Drop for Notices {
    fn drop(&mut self) {
        self.window.detach();
        if let Some(token) = self.power {
            let _ = PowerManager::RemoveEnergySaverStatusChanged(token);
        }
        if let Some(token) = self.effects {
            let _ = self.settings.RemoveAdvancedEffectsEnabledChanged(token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_local_session_with_effects_can_show_the_desktop() {
        let yes = Some(true);
        let no = Some(false);
        let off = Some(EnergySaverStatus::Off);
        let on = Some(EnergySaverStatus::On);
        let disabled = Some(EnergySaverStatus::Disabled);
        assert!(allows(22000, yes, off, yes, no));
        assert!(allows(22621, yes, disabled, yes, no));
        assert!(!allows(21999, yes, off, yes, no));
        for denied in [no, None] {
            assert!(!allows(22000, denied, off, yes, no));
            assert!(!allows(22000, yes, off, denied, no));
        }
        for contrast in [yes, None] {
            assert!(!allows(22000, yes, off, yes, contrast));
        }
        for saver in [on, None, Some(EnergySaverStatus(99))] {
            assert!(!allows(22000, yes, saver, yes, no));
        }
    }
}
