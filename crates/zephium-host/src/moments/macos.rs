use super::{say, Signal, CLOCK, MEMORY, SUPPLY, ZONE_KEPT};
use std::ffi::{c_char, c_int, c_void, CStr};
use zephium_core::ports::engine::MemoryPressure;

type Queue = *mut c_void;
type Source = *mut c_void;
unsafe extern "C" {
    static _dispatch_source_type_memorypressure: c_void;
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> Queue;
    fn dispatch_source_create(
        kind: *const c_void,
        handle: usize,
        mask: usize,
        queue: Queue,
    ) -> Source;
    fn dispatch_source_set_event_handler_f(source: Source, handler: extern "C" fn(*mut c_void));
    fn dispatch_resume(object: *mut c_void);
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_after_f(
        when: u64,
        queue: Queue,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
    fn notify_register_dispatch(
        name: *const c_char,
        token: *mut c_int,
        queue: Queue,
        handler: &block2::Block<dyn Fn(c_int)>,
    ) -> u32;
}

extern "C" fn memory(_: *mut c_void) {
    say(&MEMORY)
}
extern "C" fn clock(_: *mut c_void) {
    say(&CLOCK)
}

fn watch(name: &CStr, signal: &'static Signal, zone: bool) {
    // SAFETY: a global queue always exists.
    let queue = unsafe { dispatch_get_global_queue(0, 0) };
    let handler = block2::RcBlock::new(move |_: c_int| {
        say(signal);
        if zone {
            // SAFETY: a plain function without context on a global queue.
            unsafe {
                dispatch_after_f(
                    dispatch_time(0, ZONE_KEPT.as_nanos() as i64),
                    dispatch_get_global_queue(0, 0),
                    std::ptr::null_mut(),
                    clock,
                );
            }
        }
    });
    let mut token = 0;
    // SAFETY: the name is terminated and the block is copied by the call.
    let status = unsafe { notify_register_dispatch(name.as_ptr(), &mut token, queue, &handler) };
    if status != 0 {
        eprintln!("moments: {name:?} is not reported: {status}");
    }
}

// Everything here lasts as long as the app, so nothing is ever released.
pub(super) fn listen() {
    // SAFETY: a global queue always exists.
    let queue = unsafe { dispatch_get_global_queue(0, 0) };
    // SAFETY: the system's own source type takes no handle. The handler uses no
    // context and only touches a process-wide signal.
    unsafe {
        const NORMAL_WARN_CRITICAL: usize = 1 | 2 | 4;
        let source = dispatch_source_create(
            &raw const _dispatch_source_type_memorypressure,
            0,
            NORMAL_WARN_CRITICAL,
            queue,
        );
        if !source.is_null() {
            dispatch_source_set_event_handler_f(source, memory);
            dispatch_resume(source);
        }
    }
    watch(c"com.apple.system.timezone", &CLOCK, true);
    watch(c"com.apple.system.clock_set", &CLOCK, false);
    watch(c"com.apple.system.powersources.source", &SUPPLY, false);
    watch(c"com.apple.system.config.network_change", &SUPPLY, false);

    let woke = block2::RcBlock::new(|_: std::ptr::NonNull<objc2_foundation::NSNotification>| {
        say(&CLOCK);
        say(&SUPPLY);
    });
    let center = objc2_app_kit::NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the name is the system's and the block only touches a
    // process-wide signal from whichever thread posts.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(objc2_app_kit::NSWorkspaceDidWakeNotification),
            None,
            None,
            &woke,
        )
    };
    std::mem::forget(observer);
}

pub(crate) fn pressure() -> Option<MemoryPressure> {
    let mut level: c_int = 0;
    let mut len = size_of_val(&level);
    // SAFETY: the kernel writes at most len bytes into level. No new value.
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut level).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || len != size_of_val(&level) {
        return None;
    }
    match level {
        1 => Some(MemoryPressure::Normal),
        2 => Some(MemoryPressure::Warning),
        4 => Some(MemoryPressure::Critical),
        _ => None,
    }
}

#[cfg(test)]
#[tokio::test]
async fn a_reported_change_ends_a_wait() {
    unsafe extern "C" {
        fn notify_post(name: *const c_char) -> u32;
    }
    static HEARD: Signal = std::sync::LazyLock::new(|| tokio::sync::watch::Sender::new(0));
    // A name of this test alone. Nobody else is told anything.
    let name = std::ffi::CString::new(format!("zephium.test.{}", std::process::id())).unwrap();
    let mut heard = HEARD.subscribe();
    watch(&name, &HEARD, false);
    // SAFETY: a terminated name.
    assert_eq!(unsafe { notify_post(name.as_ptr()) }, 0);
    tokio::time::timeout(std::time::Duration::from_secs(5), heard.changed())
        .await
        .unwrap()
        .unwrap();
}
