//! The system's own check of who is at the computer: Touch ID, a watch, or
//! the account's password. What was typed or measured stays with the system;
//! only whether it was the person comes back.

use std::panic::AssertUnwindSafe;
use std::sync::Mutex;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSError, NSString};

#[link(name = "LocalAuthentication", kind = "framework")]
unsafe extern "C" {}

/// LAPolicyDeviceOwnerAuthentication: falls back to the password where there
/// is no Touch ID.
const OWNER: isize = 2;

/// Shows the system's question. `why` ends its sentence, "Zephium is trying
/// to …". Only ever called because the person pressed something.
pub(crate) fn check(
    why: &'static str,
    done: impl FnOnce(bool) + Send + 'static,
) -> Result<(), String> {
    let done = Mutex::new(Some(done));
    objc2::exception::catch(AssertUnwindSafe(|| {
        // SAFETY: a fresh context used on this thread only; the block is
        // copied by the framework and keeps the context until it answers.
        unsafe {
            let context: Retained<AnyObject> = msg_send![class!(LAContext), new];
            let can: Bool = msg_send![
                &*context,
                canEvaluatePolicy: OWNER,
                error: std::ptr::null_mut::<*mut NSError>()
            ];
            if !can.as_bool() {
                return Err("the system cannot check who is here".to_owned());
            }
            let held = context.clone();
            let answer = RcBlock::new(move |ok: Bool, _: *mut NSError| {
                let _ = &held;
                let done = done.lock().ok().and_then(|mut done| done.take());
                if let Some(done) = done {
                    done(ok.as_bool());
                }
            });
            let _: () = msg_send![
                &*context,
                evaluatePolicy: OWNER,
                localizedReason: &*NSString::from_str(why),
                reply: &*answer
            ];
            Ok(())
        }
    }))
    .map_err(|_| "the system's check failed to start".to_owned())?
}
