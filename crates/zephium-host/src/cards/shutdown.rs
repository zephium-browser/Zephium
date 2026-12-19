use std::{
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

pub const SHUTDOWN_WORK: Duration = Duration::from_secs(8);
const PROCESS_EXIT: Duration = Duration::from_secs(20);
pub(crate) const MAX_SHUTDOWN: Duration = SHUTDOWN_WORK.saturating_add(PROCESS_EXIT);

#[derive(Clone, Copy)]
pub enum ShutdownStep {
    Windows,
    Pages,
    Jobs,
    Protection,
    EngineProcesses,
    Store,
}

impl ShutdownStep {
    pub fn label(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Pages => "pages",
            Self::Jobs => "jobs",
            Self::Protection => "protection",
            Self::EngineProcesses => "engine processes",
            Self::Store => "store",
        }
    }
}

// Only a Windows app quit installs a watch. The worker changes the clock
// directly, even if the UI thread is blocked and can't poll its future.
#[derive(Clone, Default)]
pub struct ShutdownProgress(Option<Arc<Watch>>);

struct Watch {
    steps: Mutex<ShutdownSteps>,
    watchdog: Condvar,
    engine: tokio::sync::Notify,
}

struct ShutdownSteps {
    current: ShutdownStep,
    failed: Option<ShutdownStep>,
    waiting_since: Option<Instant>,
    waited: Duration,
}

impl ShutdownSteps {
    fn deadline(&self, original: Instant) -> Instant {
        // Give the worker two seconds to report a failed 20 s wait. Never
        // exceed eight seconds of app work plus one process-group wait.
        match self.waiting_since {
            Some(start) => {
                (start + PROCESS_EXIT + Duration::from_secs(2)).min(original + PROCESS_EXIT)
            }
            None => original + self.waited,
        }
    }
}

impl ShutdownProgress {
    pub fn watch() -> Self {
        if !cfg!(windows) {
            return Self::default();
        }
        Self(Some(Arc::new(Watch {
            steps: Mutex::new(ShutdownSteps {
                current: ShutdownStep::Windows,
                failed: None,
                waiting_since: None,
                waited: Duration::ZERO,
            }),
            watchdog: Condvar::new(),
            engine: tokio::sync::Notify::new(),
        })))
    }

    pub fn enter(&self, step: ShutdownStep) {
        if let Some(state) = &self.0 {
            state.steps.lock().unwrap().current = step;
        }
    }

    pub fn check(&self, clean: bool) -> bool {
        if !clean && let Some(state) = &self.0 {
            let mut steps = state.steps.lock().unwrap();
            let current = steps.current;
            steps.failed.get_or_insert(current);
        }
        clean
    }

    pub fn steps(&self) -> Option<(ShutdownStep, Option<ShutdownStep>)> {
        let steps = self.0.as_ref()?.steps.lock().unwrap();
        Some((steps.current, steps.failed))
    }

    pub fn deadline(&self, original: Instant) -> Instant {
        self.0.as_ref().map_or(original, |watch| {
            watch.steps.lock().unwrap().deadline(original)
        })
    }

    pub fn wait_for_timeout(&self, original: Instant) {
        let Some(watch) = &self.0 else {
            std::thread::sleep(original.saturating_duration_since(Instant::now()));
            return;
        };
        let mut steps = watch.steps.lock().unwrap();
        loop {
            let remaining = steps
                .deadline(original)
                .saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return;
            }
            steps = watch.watchdog.wait_timeout(steps, remaining).unwrap().0;
        }
    }

    pub(super) fn process_wait(&self, original: Instant, waiting: bool) {
        let Some(watch) = &self.0 else { return };
        let mut steps = watch.steps.lock().unwrap();
        let now = tokio::time::Instant::now().into_std();
        if waiting && now < original {
            steps.waiting_since = Some(now);
        } else if let Some(start) = steps.waiting_since.take() {
            steps.waited = now.saturating_duration_since(start).min(PROCESS_EXIT);
        }
        drop(steps);
        watch.watchdog.notify_one();
        watch.engine.notify_one();
    }

    pub(super) async fn stop_engine(
        &self,
        original: Instant,
        work: impl Future<Output = bool>,
    ) -> bool {
        let Some(watch) = &self.0 else {
            return tokio::time::timeout_at(original.into(), work)
                .await
                .unwrap_or(false);
        };
        self.enter(ShutdownStep::EngineProcesses);
        tokio::pin!(work);
        loop {
            let deadline = self.deadline(original);
            tokio::select! {
                result = &mut work => return result && tokio::time::Instant::now().into_std() < self.deadline(original),
                _ = watch.engine.notified() => (),
                _ = tokio::time::sleep_until(deadline.into()) => {
                    if tokio::time::Instant::now().into_std() >= self.deadline(original) {
                        return false;
                    }
                }
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use tokio::time::{sleep, Instant as Clock};

    #[tokio::test(start_paused = true)]
    async fn dispatch_and_cleanup_share_eight_seconds_even_around_a_slow_runtime() {
        let progress = ShutdownProgress::watch();
        let start = Clock::now();
        let deadline = start.into_std() + SHUTDOWN_WORK;
        let engine = async {
            sleep(Duration::from_secs(3)).await;
            progress.process_wait(deadline, true);
            sleep(Duration::from_secs(10)).await;
            progress.process_wait(deadline, false);
            std::future::pending::<bool>().await
        };
        assert!(!progress.stop_engine(deadline, engine).await);
        assert_eq!(start.elapsed().as_secs(), 18);
        assert_eq!(
            progress
                .deadline(deadline)
                .duration_since(start.into_std())
                .as_secs(),
            18
        );

        let progress = ShutdownProgress::watch();
        let start = Clock::now();
        let deadline = start.into_std() + SHUTDOWN_WORK;
        assert!(!progress.stop_engine(deadline, std::future::pending()).await);
        assert_eq!(start.elapsed().as_secs(), 8);
        progress.process_wait(deadline, true);
        assert_eq!(progress.deadline(deadline), deadline);
    }

    #[tokio::test(start_paused = true)]
    async fn missing_exit_proof_cannot_outlive_the_outer_bound() {
        let progress = ShutdownProgress::watch();
        let start = Clock::now();
        let deadline = start.into_std() + SHUTDOWN_WORK;
        let engine = async {
            progress.process_wait(deadline, true);
            std::future::pending::<bool>().await
        };
        assert!(!progress.stop_engine(deadline, engine).await);
        assert_eq!(start.elapsed().as_secs(), 22);
        assert!(start.elapsed() < MAX_SHUTDOWN);
    }
}
