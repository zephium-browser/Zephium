//! A nested message pump can dispatch quit while the STA is building a view.
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

thread_local! {
    static VIEWS: Arc<ViewConstruction> = Arc::default();
}

#[derive(Default)]
pub struct ViewConstruction {
    state: Mutex<State>,
    finished: Condvar,
}

#[derive(Default)]
struct State {
    stopping: bool,
    active: bool,
}

impl State {
    fn stop(&mut self) -> bool {
        !std::mem::replace(&mut self.stopping, true) && self.active
    }
}

pub(crate) struct Building(Arc<ViewConstruction>);

impl ViewConstruction {
    pub fn current() -> Arc<Self> {
        VIEWS.with(Arc::clone)
    }

    pub(crate) fn begin() -> Option<Building> {
        let views = Self::current();
        let mut state = views.state.lock().unwrap();
        if state.stopping || state.active {
            return None;
        }
        state.active = true;
        drop(state);
        Some(Building(views))
    }

    pub fn stopping(&self) -> bool {
        self.state.lock().unwrap().stopping
    }

    pub fn busy(&self) -> bool {
        self.state.lock().unwrap().active
    }

    /// Returns true on the first refusal if a build is still in progress.
    pub fn stop(&self) -> bool {
        self.state.lock().unwrap().stop()
    }

    /// A listener accepts quit on another thread. Make publication and
    /// refusal of the next native construction one admission decision.
    pub fn accept_quit<E>(&self, publish: impl FnOnce() -> Result<(), E>) -> Result<(), E> {
        let mut state = self.state.lock().unwrap();
        publish()?;
        state.stop();
        Ok(())
    }

    /// Called off the STA so construction can finish pumping callbacks.
    pub fn wait(&self, timeout: Duration) -> bool {
        let (state, _) = self
            .finished
            .wait_timeout_while(self.state.lock().unwrap(), timeout, |state| state.active)
            .unwrap();
        !state.active
    }
}

impl Drop for Building {
    fn drop(&mut self) {
        self.0.state.lock().unwrap().active = false;
        self.0.finished.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quit_during_construction_keeps_the_parent_until_failure_unwinds() {
        let views = ViewConstruction::current();
        let build = ViewConstruction::begin().unwrap();
        let listener = views.clone();
        std::thread::spawn(move || {
            assert!(listener.stop());
            assert!(!listener.wait(Duration::ZERO));
        })
        .join()
        .unwrap();
        assert!(!views.stop());
        drop(build);
        assert!(views.wait(Duration::ZERO));
        assert!(ViewConstruction::begin().is_none());
    }

    #[test]
    fn denied_quit_leaves_admission_open() {
        let views = ViewConstruction::current();
        assert_eq!(views.accept_quit(|| Err("full")), Err("full"));
        assert!(ViewConstruction::begin().is_some());
    }

    #[test]
    fn queued_request_cannot_start_after_quit() {
        let queued = ViewConstruction::begin;
        let views = ViewConstruction::current();
        assert!(queued().is_some());
        assert!(!views.stop());
        assert!(queued().is_none());
        assert!(!views.busy());
    }
}
