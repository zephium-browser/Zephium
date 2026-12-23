//! Runs list-update work below the priority of the pages being browsed.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

thread_local! {
    static STOP: std::cell::RefCell<Option<Arc<AtomicBool>>> = const { std::cell::RefCell::new(None) };
    #[cfg(windows)]
    static BACKGROUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn with_stop<T>(stop: Option<Arc<AtomicBool>>, work: impl FnOnce() -> T) -> T {
    struct Restore(Option<Arc<AtomicBool>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            STOP.replace(self.0.take());
        }
    }
    let _restore = Restore(STOP.replace(stop));
    work()
}

#[cfg(feature = "runtime")]
pub(crate) fn current_stop() -> Option<Arc<AtomicBool>> {
    STOP.with_borrow(Clone::clone)
}

/// Only a speculative list update may lower the helper process it starts.
#[cfg(windows)]
pub fn preparing_catalog() -> bool {
    BACKGROUND.get()
}

/// Whether this compile should abandon its rebuildable work.
pub fn preparation_cancelled() -> bool {
    if STOP.with_borrow(|stop| stop.as_ref().is_some_and(|s| s.load(Ordering::SeqCst))) {
        return true;
    }
    PARENT_GONE.load(Ordering::Acquire)
}

static PARENT_GONE: AtomicBool = AtomicBool::new(false);

/// A dedicated helper reads no more data after its framed input. EOF (or
/// unexpected input) cancels the worker without polling on each rule.
pub fn watch_compile_parent() {
    // Reject a missing, closed or non-pipe handle before starting any work.
    // After this point a single reader observes the pipe for both decoders.
    #[cfg(windows)]
    if pipe_cancelled(&std::io::stdin()) {
        PARENT_GONE.store(true, Ordering::Release);
        return;
    }
    watch_pipe(std::io::stdin, &PARENT_GONE);
}

fn watch_pipe<R: std::io::Read>(
    input: impl FnOnce() -> R + Send + 'static,
    gone: &'static AtomicBool,
) {
    if std::thread::Builder::new()
        .spawn(move || {
            let _ = input().read(&mut [0]);
            gone.store(true, Ordering::Release);
        })
        .is_err()
    {
        gone.store(true, Ordering::Release);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn pipe_cancelled(input: &impl std::os::windows::io::AsRawHandle) -> bool {
    use windows::Win32::{Foundation::HANDLE, System::Pipes::PeekNamedPipe};
    // SAFETY: the caller holds the read end and the available count
    // is a writable local. No payload bytes are requested.
    let mut extra = 0;
    unsafe {
        PeekNamedPipe(
            HANDLE(input.as_raw_handle()),
            None,
            0,
            None,
            Some(&mut extra),
            None,
        )
    }
    .is_err()
        || extra != 0
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn promote(worker: &std::thread::JoinHandle<()>) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        System::Threading::{SetThreadPriority, THREAD_PRIORITY_NORMAL},
    };
    // SAFETY: the join handle owns the thread, even if it has already exited.
    let _ = unsafe { SetThreadPriority(HANDLE(worker.as_raw_handle()), THREAD_PRIORITY_NORMAL) };
}

/// Runs `work` at background priority on the calling thread, then restores the
/// thread's own priority, also when `work` unwinds. The compiler thread is
/// shared with the profile compiles that hold first pages, so it must never
/// stay lowered.
pub(crate) fn in_background<T>(
    #[cfg(windows)] lowering: &AtomicBool,
    work: impl FnOnce() -> T,
) -> T {
    #[cfg(windows)]
    BACKGROUND.set(true);
    // Pair this transition with shutdown's final promotion. It must see
    // either a worker entering SetThreadPriority or one that saw stop.
    #[cfg(windows)]
    lowering.store(true, Ordering::SeqCst);
    let _restore = Lowered::begin();
    #[cfg(windows)]
    lowering.store(false, Ordering::SeqCst);
    work()
}

struct Lowered {
    #[cfg(target_os = "macos")]
    previous: Option<u32>,
    #[cfg(target_os = "windows")]
    lowered: bool,
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod qos {
    pub(super) const UTILITY: u32 = 0x11;
    pub(super) const DEFAULT: u32 = 0x15;
    const UNSPECIFIED: u32 = 0x00;

    unsafe extern "C" {
        fn pthread_self() -> usize;
        fn pthread_get_qos_class_np(thread: usize, qos: *mut u32, relative: *mut i32) -> i32;
        fn pthread_set_qos_class_self_np(qos: u32, relative: i32) -> i32;
    }

    pub(super) fn current() -> Option<u32> {
        let (mut class, mut relative) = (UNSPECIFIED, 0);
        // SAFETY: both out-pointers are valid locals for the call.
        let status =
            unsafe { pthread_get_qos_class_np(pthread_self(), &raw mut class, &raw mut relative) };
        (status == 0).then_some(if class == UNSPECIFIED { DEFAULT } else { class })
    }

    pub(super) fn set(class: u32) -> bool {
        // SAFETY: plain value arguments; the call only affects this thread.
        unsafe { pthread_set_qos_class_self_np(class, 0) == 0 }
    }
}

impl Lowered {
    #[cfg(target_os = "macos")]
    fn begin() -> Self {
        let previous = qos::current().filter(|_| qos::set(qos::UTILITY));
        Self { previous }
    }

    #[cfg(target_os = "windows")]
    #[allow(unsafe_code)]
    fn begin() -> Self {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // Background mode can only be ended by the starved thread itself.
        // Ordinary relative priority can be restored through the join handle.
        let lowered = !preparation_cancelled()
            && unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) }
                .is_ok();
        Self { lowered }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn begin() -> Self {
        Self {}
    }
}

impl Drop for Lowered {
    #[cfg(target_os = "macos")]
    fn drop(&mut self) {
        if let Some(previous) = self.previous {
            let _ = qos::set(previous);
        }
    }

    #[cfg(target_os = "windows")]
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_NORMAL,
        };
        if self.lowered {
            // SAFETY: the pseudo-handle names the calling thread.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL) };
        }
        BACKGROUND.set(false);
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn drop(&mut self) {}
}

#[cfg(all(test, windows))]
#[test]
fn closing_the_compile_pipe_cancels_without_another_write() {
    let (reader, writer) = std::io::pipe().unwrap();
    assert!(!pipe_cancelled(&reader));
    drop(writer);
    assert!(pipe_cancelled(&reader));
}

#[cfg(all(test, windows))]
#[test]
fn parent_watcher_stops_on_eof_or_unexpected_input() {
    use std::io::Write;
    static EOF: AtomicBool = AtomicBool::new(false);
    static EXTRA: AtomicBool = AtomicBool::new(false);
    for (gone, extra) in [(&EOF, false), (&EXTRA, true)] {
        let (reader, mut writer) = std::io::pipe().unwrap();
        watch_pipe(move || reader, gone);
        assert!(!gone.load(Ordering::Acquire));
        if extra {
            writer.write_all(b"!").unwrap();
        } else {
            drop(writer);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !gone.load(Ordering::Acquire) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_thread_gets_its_priority_back_even_when_the_work_panics() {
        std::thread::spawn(|| {
            assert!(qos::set(0x19));
            assert_eq!(in_background(qos::current), Some(qos::UTILITY));
            assert_eq!(qos::current(), Some(0x19));
            let unwound = std::panic::catch_unwind(|| in_background(|| panic!("compile")));
            assert!(unwound.is_err());
            assert_eq!(qos::current(), Some(0x19));
        })
        .join()
        .unwrap();
    }
}
