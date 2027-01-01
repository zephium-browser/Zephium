//! The clock the whole program reads, moved to the day the month is set on.
//!
//! On a Mac the program's own `clock_gettime` answers for the wall clock, so
//! that every part of it, and every part written later, sees the same moment.
//! Monotonic clocks are left alone. Elsewhere the clock cannot be moved, and
//! the month is laid around the real day instead.

/// Tuesday, 29 December 2026, 10:40, where the computer is.
const DAY: (i16, i8, i8, i8, i8) = (2026, 12, 29, 10, 40);

/// The moment the month ends at, in milliseconds since 1970.
pub fn end() -> i64 {
    static END: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *END.get_or_init(|| {
        let (year, month, day, hour, minute) = DAY;
        jiff::civil::date(year, month, day)
            .at(hour, minute, 0, 0)
            .to_zoned(jiff::tz::TimeZone::system())
            .ok()
            .filter(|_| cfg!(target_os = "macos"))
            .map_or_else(
                || jiff::Timestamp::now().as_millisecond(),
                |z| z.timestamp().as_millisecond(),
            )
    })
}

/// How long after that the window opens, in milliseconds: `ZEPHIUM_AFTER` is
/// in hours.
pub fn after() -> i64 {
    let hours = std::env::var("ZEPHIUM_AFTER").ok();
    hours.and_then(|h| h.parse::<i64>().ok()).unwrap_or(0) * 3_600_000
}

/// From now on it is this moment, and time goes on from there.
pub fn set(ms: i64) {
    #[cfg(target_os = "macos")]
    moved::set(ms);
    #[cfg(not(target_os = "macos"))]
    let _ = ms;
}

#[cfg(target_os = "macos")]
mod moved {
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::OnceLock;

    static BY_NS: AtomicI64 = AtomicI64::new(0);

    #[repr(C)]
    pub struct Spec {
        seconds: i64,
        nanos: i64,
    }
    #[repr(C)]
    pub struct Val {
        seconds: i64,
        micros: i32,
    }
    type ClockGettime = unsafe extern "C" fn(u32, *mut Spec) -> c_int;
    const REALTIME: u32 = 0;

    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    fn system() -> ClockGettime {
        static SYSTEM: OnceLock<ClockGettime> = OnceLock::new();
        *SYSTEM.get_or_init(|| {
            // RTLD_NEXT: the one this definition stands in front of.
            let next = -1isize as *mut c_void;
            let found = unsafe { dlsym(next, c"clock_gettime".as_ptr()) };
            assert!(!found.is_null(), "no system clock");
            unsafe { std::mem::transmute::<*mut c_void, ClockGettime>(found) }
        })
    }

    fn real_ns() -> i64 {
        let mut at = Spec {
            seconds: 0,
            nanos: 0,
        };
        unsafe { system()(REALTIME, &mut at) };
        at.seconds * 1_000_000_000 + at.nanos
    }

    pub fn set(ms: i64) {
        BY_NS.store(ms * 1_000_000 - real_ns(), Ordering::SeqCst);
    }

    /// # Safety
    /// As the system's: `out` points at a `timespec`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn clock_gettime(id: u32, out: *mut Spec) -> c_int {
        let done = unsafe { system()(id, out) };
        if done == 0 && id == REALTIME {
            let out = unsafe { &mut *out };
            let ns = out.seconds * 1_000_000_000 + out.nanos + BY_NS.load(Ordering::SeqCst);
            out.seconds = ns.div_euclid(1_000_000_000);
            out.nanos = ns.rem_euclid(1_000_000_000);
        }
        done
    }

    /// The database's own `now` reads this one.
    ///
    /// # Safety
    /// As the system's: `out` points at a `timeval`, and no zone is asked for.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn gettimeofday(out: *mut Val, _zone: *mut c_void) -> c_int {
        if !out.is_null() {
            let ns = real_ns() + BY_NS.load(Ordering::SeqCst);
            let out = unsafe { &mut *out };
            out.seconds = ns.div_euclid(1_000_000_000);
            out.micros = (ns.rem_euclid(1_000_000_000) / 1000) as i32;
        }
        0
    }
}
