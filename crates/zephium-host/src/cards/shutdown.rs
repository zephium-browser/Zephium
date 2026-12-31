use std::{
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

pub const SHUTDOWN_WORK: Duration = Duration::from_secs(8);
const PROCESS_EXIT: Duration = Duration::from_secs(20);
pub(crate) const MAX_SHUTDOWN: Duration = SHUTDOWN_WORK.saturating_add(PROCESS_EXIT);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShutdownStep {
    Windows,
    Pending,
    Pages,
    Writers,
    Record,
    Jobs,
    Migration,
    History,
    Services,
    Zoom,
    Erasure,
    Controllers,
    EngineProcesses,
    Handles,
    Cleanup,
    Downloads,
    Product,
    Protection,
    Store,
    Marker,
    Updates,
    Diagnostics,
    Temporary,
    Release,
    Listener,
    Recovery,
}

impl ShutdownStep {
    pub(crate) const ALL: &[Self] = &[
        Self::Windows,
        Self::Pending,
        Self::Pages,
        Self::Writers,
        Self::Record,
        Self::Jobs,
        Self::Migration,
        Self::History,
        Self::Services,
        Self::Zoom,
        Self::Erasure,
        Self::Controllers,
        Self::EngineProcesses,
        Self::Handles,
        Self::Cleanup,
        Self::Downloads,
        Self::Product,
        Self::Protection,
        Self::Store,
        Self::Marker,
        Self::Updates,
        Self::Diagnostics,
        Self::Temporary,
        Self::Release,
        Self::Listener,
        Self::Recovery,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Pending => "pending",
            Self::Pages => "pages",
            Self::Writers => "writers",
            Self::Record => "record",
            Self::Jobs => "jobs",
            Self::Migration => "migration",
            Self::History => "history",
            Self::Services => "services",
            Self::Zoom => "zoom",
            Self::Erasure => "erasure",
            Self::Controllers => "controllers",
            Self::EngineProcesses => "engine processes",
            Self::Handles => "handles",
            Self::Cleanup => "cleanup",
            Self::Downloads => "downloads",
            Self::Product => "product",
            Self::Protection => "protection",
            Self::Store => "store",
            Self::Marker => "marker",
            Self::Updates => "updates",
            Self::Diagnostics => "diagnostics",
            Self::Temporary => "temporary",
            Self::Release => "release",
            Self::Listener => "listener",
            Self::Recovery => "copying unsaved text",
        }
    }
}

// On Windows the engine worker changes the clock
// directly, even if the UI thread is blocked and can't poll its future.
#[derive(Clone, Default)]
pub struct ShutdownProgress(Option<Arc<Watch>>);

struct Watch {
    steps: Mutex<ShutdownSteps>,
    watchdog: Condvar,
    engine: tokio::sync::Notify,
}

struct ShutdownSteps {
    started: Instant,
    entered: Instant,
    elapsed: [Duration; ShutdownStep::ALL.len()],
    reported: bool,
    current: ShutdownStep,
    failed: Option<ShutdownStep>,
    waiting_since: Option<Instant>,
    waited: Duration,
    #[cfg(all(windows, feature = "pages-check"))]
    processes: ProcessTimes,
}

#[cfg(all(windows, feature = "pages-check"))]
#[derive(Default)]
struct ProcessTimes {
    current: Option<(&'static str, Instant)>,
    elapsed: std::collections::BTreeMap<&'static str, (Duration, usize)>,
}

#[cfg(all(windows, feature = "pages-check"))]
impl ProcessTimes {
    fn finish(&mut self, now: Instant) {
        if let Some((step, start)) = self.current.take() {
            self.elapsed.entry(step).or_default().0 += now.saturating_duration_since(start);
        }
    }

    fn waiting(&mut self, step: &'static str, left: usize, now: Instant) {
        self.finish(now);
        self.elapsed.entry(step).or_default().1 = left;
        self.current = Some((step, now));
    }
}

impl ShutdownSteps {
    fn enter(&mut self, step: ShutdownStep, now: Instant) {
        #[cfg(all(windows, feature = "pages-check"))]
        self.processes.finish(now);
        self.elapsed[self.current as usize] += now.saturating_duration_since(self.entered);
        self.entered = now;
        self.current = step;
    }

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
        let started = Instant::now();
        Self(Some(Arc::new(Watch {
            steps: Mutex::new(ShutdownSteps {
                started,
                entered: started,
                elapsed: [Duration::ZERO; ShutdownStep::ALL.len()],
                reported: false,
                current: ShutdownStep::Windows,
                failed: None,
                waiting_since: None,
                waited: Duration::ZERO,
                #[cfg(all(windows, feature = "pages-check"))]
                processes: ProcessTimes::default(),
            }),
            watchdog: Condvar::new(),
            engine: tokio::sync::Notify::new(),
        })))
    }

    pub fn enter(&self, step: ShutdownStep) {
        if let Some(state) = &self.0 {
            state.steps.lock().unwrap().enter(step, Instant::now());
        }
    }

    // A watchdog and the normal drain may race. Snapshot the active step
    // too, and never hold the clock lock across formatting or file I/O.
    pub(crate) fn take_timing(&self, clean: bool, checking: bool) -> Option<String> {
        use std::fmt::Write;
        let mut steps = self.0.as_ref()?.steps.lock().unwrap();
        let now = Instant::now();
        let total = now.duration_since(steps.started);
        if steps.reported || (clean && !checking && total <= Duration::from_secs(5)) {
            return None;
        }
        steps.reported = true;
        let current = steps.current;
        steps.enter(current, now);
        let elapsed = steps.elapsed;
        #[cfg(all(windows, feature = "pages-check"))]
        let processes = std::mem::take(&mut steps.processes.elapsed);
        drop(steps);
        let mut line = format!("Browser shutdown total {}ms", total.as_millis());
        for &step in ShutdownStep::ALL {
            write!(
                line,
                " {} {}ms",
                step.label(),
                elapsed[step as usize].as_millis()
            )
            .unwrap();
        }
        #[cfg(all(windows, feature = "pages-check"))]
        if checking {
            for (step, (time, left)) in processes {
                write!(line, " [{step} {}ms last pending {left}]", time.as_millis()).unwrap();
            }
        }
        Some(line)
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

    pub(super) fn milestone(
        &self,
        original: Instant,
        milestone: zephium_engine::ShutdownMilestone,
    ) {
        use zephium_engine::ShutdownMilestone;
        let Some(watch) = &self.0 else { return };
        let mut steps = watch.steps.lock().unwrap();
        // A late worker must not reassign storage time or extend a timed-out drain.
        let (step, clean) = match (steps.current, milestone) {
            #[cfg(all(windows, feature = "pages-check"))]
            (ShutdownStep::EngineProcesses, ShutdownMilestone::Waiting { step, left }) => {
                steps.processes.waiting(step, left, Instant::now());
                return;
            }
            (ShutdownStep::Controllers, ShutdownMilestone::Processes) => {
                let now = tokio::time::Instant::now().into_std();
                if now >= original {
                    return;
                }
                steps.waiting_since = Some(now);
                (ShutdownStep::EngineProcesses, true)
            }
            (ShutdownStep::EngineProcesses, ShutdownMilestone::Handles) => {
                (ShutdownStep::Handles, true)
            }
            (
                ShutdownStep::EngineProcesses | ShutdownStep::Handles,
                ShutdownMilestone::Exited { clean },
            ) => {
                if let Some(start) = steps.waiting_since.take() {
                    let now = tokio::time::Instant::now().into_std();
                    steps.waited = now.saturating_duration_since(start).min(PROCESS_EXIT);
                }
                (ShutdownStep::Cleanup, clean)
            }
            (ShutdownStep::Cleanup, ShutdownMilestone::Cleaned { clean }) => {
                (ShutdownStep::Downloads, clean)
            }
            _ => return,
        };
        if !clean {
            let current = steps.current;
            steps.failed.get_or_insert(current);
        }
        steps.enter(step, Instant::now());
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
        self.enter(ShutdownStep::Controllers);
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{sleep, Instant as Clock};

    #[cfg(all(windows, feature = "pages-check"))]
    #[test]
    fn a_live_process_wait_is_counted_once_without_moving_the_deadline() {
        use zephium_engine::ShutdownMilestone::*;
        let progress = ShutdownProgress::watch();
        let original = Instant::now() + SHUTDOWN_WORK;
        progress.enter(ShutdownStep::Controllers);
        progress.milestone(original, Processes);
        let deadline = progress.deadline(original);
        let step = "child process exit";
        for left in [3, 1] {
            progress.milestone(original, Waiting { step, left });
        }
        assert_eq!(progress.deadline(original), deadline);
        let line = progress.take_timing(false, true).unwrap();
        assert_eq!(line.matches(step).count(), 1);
        assert!(line.contains("ms last pending 1]"));
        assert!(progress.take_timing(false, true).is_none());
    }

    #[test]
    fn slow_quit_counts_repeated_steps_and_the_live_step_once() {
        let progress = ShutdownProgress::watch();
        {
            let mut steps = progress.0.as_ref().unwrap().steps.lock().unwrap();
            let start = Instant::now() - Duration::from_secs(6);
            steps.started = start;
            steps.entered = start;
            steps.enter(ShutdownStep::Store, start + Duration::from_millis(100));
            steps.enter(ShutdownStep::Windows, start + Duration::from_millis(300));
            steps.enter(ShutdownStep::Store, start + Duration::from_millis(500));
        }
        let line = progress.take_timing(true, false).unwrap();
        assert!(line.contains(" windows 300ms "));
        let store = line
            .split_once(" store ")
            .unwrap()
            .1
            .split_once("ms")
            .unwrap()
            .0;
        assert!(store.parse::<u64>().unwrap() >= 5700);
        assert!(progress.take_timing(false, true).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn failed_handle_wait_is_distinct_from_cleanup_and_keeps_the_same_deadline() {
        use zephium_engine::ShutdownMilestone::*;
        let progress = ShutdownProgress::watch();
        let original = Clock::now().into_std() + SHUTDOWN_WORK;
        let engine = async {
            progress.milestone(original, Processes);
            sleep(Duration::from_secs(2)).await;
            progress.milestone(original, Handles);
            sleep(Duration::from_secs(1)).await;
            progress.milestone(original, Exited { clean: false });
            false
        };
        assert!(!progress.stop_engine(original, engine).await);
        progress.enter(ShutdownStep::Store);
        progress.milestone(original, Cleaned { clean: true });
        assert!(matches!(
            progress.steps(),
            Some((ShutdownStep::Store, Some(ShutdownStep::Handles)))
        ));
        assert_eq!(
            progress.deadline(original),
            original + Duration::from_secs(3)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn dispatch_and_cleanup_share_eight_seconds_even_around_a_slow_runtime() {
        let progress = ShutdownProgress::watch();
        let start = Clock::now();
        let deadline = start.into_std() + SHUTDOWN_WORK;
        let engine = async {
            sleep(Duration::from_secs(3)).await;
            progress.milestone(deadline, zephium_engine::ShutdownMilestone::Processes);
            sleep(Duration::from_secs(10)).await;
            progress.milestone(
                deadline,
                zephium_engine::ShutdownMilestone::Exited { clean: true },
            );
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
        progress.milestone(deadline, zephium_engine::ShutdownMilestone::Processes);
        assert_eq!(progress.deadline(deadline), deadline);
    }

    #[tokio::test(start_paused = true)]
    async fn missing_exit_proof_cannot_outlive_the_outer_bound() {
        let progress = ShutdownProgress::watch();
        let start = Clock::now();
        let deadline = start.into_std() + SHUTDOWN_WORK;
        let engine = async {
            progress.milestone(deadline, zephium_engine::ShutdownMilestone::Processes);
            std::future::pending::<bool>().await
        };
        assert!(!progress.stop_engine(deadline, engine).await);
        assert_eq!(start.elapsed().as_secs(), 22);
        assert!(start.elapsed() < MAX_SHUTDOWN);
    }
}
