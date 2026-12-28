//! Keep prompt ownership in the actor until the main thread answers.
//! The mailbox carries only a wake. If it is full, Tick still sees the result.

use super::*;
use zephium_core::ports::engine::NativeDecisionCompletion;

#[derive(Default)]
struct Reply {
    applied: Option<bool>,
    wake: Option<CallbackHandle>,
}

pub(super) struct NativeAnswer(Arc<Mutex<Reply>>);

impl NativeAnswer {
    pub(super) fn submit(
        queue: Option<&CommandQueue>,
        send: impl FnOnce(NativeDecisionCompletion),
    ) -> Self {
        let reply = Arc::new(Mutex::new(Reply::default()));
        let target = reply.clone();
        send(NativeDecisionCompletion::new(move |applied| {
            let wake = {
                let mut reply = target.lock().unwrap_or_else(|e| e.into_inner());
                reply.applied = Some(applied);
                reply.wake.take()
            };
            if let Some(wake) = wake {
                let _ = wake.dispatch(Command::NativeAnswerReady);
            }
        }));
        // A synchronous refusal already has a result. The caller checks after
        // arming the wake so a concurrent callback cannot be missed.
        reply.lock().unwrap_or_else(|e| e.into_inner()).wake = queue.map(|queue| CallbackHandle {
            queue: Arc::downgrade(&queue.inner),
        });
        Self(reply)
    }

    pub(super) fn applied(&self) -> Option<bool> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).applied
    }
}

impl Shell {
    pub(super) fn finish_native_answers(&mut self, shutdown: bool) {
        self.finish_auth_answers(shutdown);
        self.finish_page_permission_answer(shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_a_native_task_reports_failure_even_if_its_wake_is_lost() {
        let queue = CommandQueue::new();
        let mut task = None;
        let reply = NativeAnswer::submit(Some(&queue), |done| task = Some(done));
        assert_eq!(reply.applied(), None);
        drop(task);
        assert!(matches!(queue.try_recv(), Some(Command::NativeAnswerReady)));
        assert_eq!(reply.applied(), Some(false));
    }
}
