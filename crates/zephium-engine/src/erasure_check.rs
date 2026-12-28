//! Armed only by the desktop check after acquiring its isolated instance.
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    EventMissing,
    Hang,
    RefuseEnd,
    SaveHangs,
    SaveFails,
    LeftoverLocked,
}

static FAULT: OnceLock<Fault> = OnceLock::new();
static PRIVATE_BROWSER: OnceLock<u32> = OnceLock::new();

pub fn arm() -> bool {
    let fault = match std::env::var("ZEPHIUM_CHECK_ERASURE").as_deref() {
        Ok("event-missing") => Fault::EventMissing,
        Ok("hang") => Fault::Hang,
        Ok("refuse-end") => Fault::RefuseEnd,
        Ok("save-hangs") => Fault::SaveHangs,
        Ok("save-fails") => Fault::SaveFails,
        Ok("leftover-locked") => Fault::LeftoverLocked,
        _ => return false,
    };
    FAULT.set(fault).is_ok()
}

pub fn fault() -> Option<Fault> {
    FAULT.get().copied()
}

pub fn suspend() -> bool {
    matches!(fault(), Some(f) if f != Fault::EventMissing)
}

pub fn step(label: &'static str) {
    if fault().is_some() {
        println!("ERASE step {label}");
    }
}

pub(crate) fn recorded(pid: u32) {
    if let Some(fault) = fault() {
        if PRIVATE_BROWSER.set(pid).is_err() {
            println!("FAIL additional private browser");
        } else if fault == Fault::EventMissing {
            println!("PASS private event suppression armed");
        }
    }
}

pub(crate) fn omit_event(pid: u32) -> bool {
    fault() == Some(Fault::EventMissing) && recorded_browser(pid)
}

pub(crate) fn recorded_browser(pid: u32) -> bool {
    PRIVATE_BROWSER.get() == Some(&pid)
}
