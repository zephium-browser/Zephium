//! Native picture and sleep events on one view.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::Instant;

thread_local! {
    static START: Instant = Instant::now();
}

fn now() -> u64 {
    START.with(|start| start.elapsed().as_millis() as u64)
}

type Event = (u64, u64, &'static str, &'static str);

#[derive(Default)]
pub(crate) struct Trace {
    events: RefCell<VecDeque<Event>>,
    serial: Cell<u64>,
    asleep: Cell<bool>,
    pending: Cell<Option<(u64, &'static str, bool)>>,
}

impl Trace {
    fn push(&self, event: Event) {
        let mut events = self.events.borrow_mut();
        if events.len() == 64 {
            events.pop_front();
        }
        events.push_back(event);
    }

    // Mark long waits without waking a sleeping page.
    fn check(&self) {
        if let Some((start, kind, false)) = self.pending.get()
            && now() >= start + 2000
        {
            self.pending.set(Some((start, kind, true)));
            self.push((start + 2000, self.serial.get(), "CapturePreview", "timeout"));
        }
    }

    #[cfg(feature = "agentic-browser")]
    pub(super) fn begin(&self, kind: &'static str) {
        self.serial.set(self.serial.get() + 1);
        let start = now();
        self.pending.set(Some((start, kind, false)));
        self.push((start, self.serial.get(), "CapturePreview", kind));
    }

    #[cfg(feature = "agentic-browser")]
    pub(super) fn end(&self, ok: bool) {
        self.check();
        self.pending.set(None);
        let state = if ok { "end" } else { "error" };
        self.push((now(), self.serial.get(), "CapturePreview", state));
    }

    pub(crate) fn write(&self, name: &'static str) {
        if self.asleep.get() {
            self.push((now(), 0, name, "suspended"));
        }
    }

    pub(super) fn visible(&self, visible: bool) {
        if visible {
            self.asleep.set(false);
        }
        self.check();
        self.push((
            now(),
            0,
            "IsVisible",
            if visible { "true" } else { "false" },
        ));
    }

    pub(crate) fn suspend(&self, answer: Option<bool>) {
        self.check();
        if answer == Some(true) {
            self.asleep.set(true);
        }
        let state = match answer {
            Some(true) => "true",
            Some(false) => "false",
            None => "error",
        };
        self.push((now(), 0, "TrySuspend", state));
    }

    pub(crate) fn outstanding(&self) -> Option<(&'static str, u64)> {
        let (start, kind, _) = self.pending.get()?;
        Some((kind.trim_start_matches("begin-"), now() - start))
    }

    pub(crate) fn snapshot(&self) -> Vec<Event> {
        self.check();
        self.events.borrow().iter().copied().collect()
    }
}
