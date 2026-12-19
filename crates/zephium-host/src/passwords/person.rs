//! Who is at the computer. Only the system knows, so only its own check makes
//! a [`Proven`]; a password is shown to nobody else.
use crate::owner::Result;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

/// The system has just checked who is here.
#[derive(Clone, Copy, Debug)]
pub struct Proven(Instant);
impl Proven {
    pub(super) fn holds(self, long: Duration) -> bool {
        self.0.elapsed() < long
    }
    fn now() -> Self {
        Self(Instant::now())
    }
}

pub trait Person: Send + Sync {
    /// Starts the system's own check. `why` ends the sentence it shows, such
    /// as "show a password". The answer is whether it was the person.
    fn check(&self, why: &'static str) -> Result<oneshot::Receiver<bool>>;
}
pub(super) async fn proven(person: &dyn Person, why: &'static str) -> Result<Proven> {
    match person.check(why)?.await {
        Ok(true) => Ok(Proven::now()),
        // They closed the system's question. There is nothing to say about it.
        _ => Err(super::UNPROVEN),
    }
}

/// The person of throwaway profiles and tests: asks nobody.
pub(super) struct MadeUpPerson(pub bool);
impl Person for MadeUpPerson {
    fn check(&self, _: &'static str) -> Result<oneshot::Receiver<bool>> {
        let (to, answer) = oneshot::channel();
        let _ = to.send(self.0);
        Ok(answer)
    }
}

/// Touch ID or the account's password on macOS, Windows Hello on Windows.
pub(super) struct SystemPerson;
impl Person for SystemPerson {
    fn check(&self, why: &'static str) -> Result<oneshot::Receiver<bool>> {
        let (to, answer) = oneshot::channel();
        zephium_engine::check_person(why, move |ok| {
            let _ = to.send(ok);
        })
        .map_err(|_| "This computer can’t check that it’s you, so passwords stay hidden.")?;
        Ok(answer)
    }
}
