use super::*;

pub(super) async fn monitor(tx: async_channel::Sender<Event>, routes: Arc<Routes>) {
    let mut last = std::time::SystemTime::now();
    let mut previous = MemoryPressure::Normal;
    loop {
        let now = std::time::SystemTime::now();
        if !now
            .duration_since(last)
            .is_ok_and(|gap| gap <= Duration::from_secs(8))
        {
            // Every open profile looks again at what it watches.
            if let Ok(resumes) = routes.resumes.lock() {
                for resume in resumes.iter().filter_map(Weak::upgrade) {
                    resume.notify_one();
                }
            }
        }
        last = now;
        if let Some(level) = sample()
            && level != previous
        {
            emit(&tx, Event::Pressure(level));
            previous = level;
        }
        emit(&tx, Event::Expire);
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[cfg(target_os = "macos")]
fn sample() -> Option<MemoryPressure> {
    let mut level: libc::c_int = 0;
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

#[cfg(windows)]
fn sample() -> Option<MemoryPressure> {
    use windows::Win32::{Foundation::CloseHandle, System::Memory::*};
    // SAFETY: query this locally owned handle synchronously, then release it.
    unsafe {
        let handle = CreateMemoryResourceNotification(LowMemoryResourceNotification).ok()?;
        let mut low = Default::default();
        let result = QueryMemoryResourceNotification(handle, &mut low);
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(if low.as_bool() {
            MemoryPressure::Warning
        } else {
            MemoryPressure::Normal
        })
    }
}
