//! Keeps the screen on for as long as somebody reads from it with full hands.
//! The system's own setting holds again as soon as this is dropped.

#[cfg(target_os = "macos")]
mod system {
    use objc2::{rc::Retained, runtime::ProtocolObject};
    use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

    pub struct Held(Retained<ProtocolObject<dyn NSObjectProtocol>>);

    pub fn hold(why: &str) -> Option<Held> {
        let options = NSActivityOptions::IdleDisplaySleepDisabled;
        let why = NSString::from_str(why);
        let info = NSProcessInfo::processInfo();
        Some(Held(info.beginActivityWithOptions_reason(options, &why)))
    }

    impl Drop for Held {
        fn drop(&mut self) {
            // SAFETY: this is the activity that `hold` began, ended once.
            unsafe { NSProcessInfo::processInfo().endActivity(&self.0) }
        }
    }
}

#[cfg(target_os = "windows")]
mod system {
    use windows::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };

    /// It belongs to the thread that asked for it.
    pub struct Held(std::marker::PhantomData<*const ()>);

    pub fn hold(_: &str) -> Option<Held> {
        // SAFETY: the call takes flags only and changes this thread's request.
        let was = unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED)
        };
        (was.0 != 0).then_some(Held(std::marker::PhantomData))
    }

    impl Drop for Held {
        fn drop(&mut self) {
            // SAFETY: as above. It takes back what `hold` asked for.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        }
    }
}

/// The screen stays on until this is dropped.
pub struct Awake {
    _held: system::Held,
}

impl Awake {
    /// `why` is what the system names as the reason. None where it refuses.
    pub fn hold(why: &str) -> Option<Self> {
        system::hold(why).map(|_held| Self { _held })
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_system_takes_it_and_gives_it_back() {
        let held = Awake::hold("Reading steps");
        assert!(held.is_some());
        drop(held);
    }
}
