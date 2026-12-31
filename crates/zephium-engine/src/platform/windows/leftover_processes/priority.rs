//! A short-lived scheduling change, never evidence of exit. Only the wait
//! worker owns this guard. The original process handles stay query/wait only.
use super::super::{BrowserProcessShutdownObligation, WindowlessWait};
use super::{
    created, image_is, open_exact, own_browser, parent_id, raw, BrowserProcessRecord, Opened,
    ShutdownChildren, BROWSER_IMAGE,
};
use std::collections::{HashMap, HashSet};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, FILETIME, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{
    GetPriorityClass, GetProcessId, GetProcessIdOfThread, GetThreadPriority, GetThreadTimes,
    OpenThread, SetPriorityClass, SetThreadPriority, WaitForMultipleObjects, WaitForSingleObject,
    BELOW_NORMAL_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
    PROCESS_CREATION_FLAGS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
    THREAD_PRIORITY, THREAD_PRIORITY_NORMAL, THREAD_QUERY_LIMITED_INFORMATION,
    THREAD_SET_LIMITED_INFORMATION,
};

const LOOKS_MS: [u64; 4] = [0, 250, 1_000, 3_000];
const MAX_THREADS: usize = 8192;

pub(in super::super) struct DrainPriority {
    start: Instant,
    deadline: Instant,
    windowless: Option<WindowlessWait>,
    next: usize,
    // Keep rejected ids too. A later snapshot never retries a refusal.
    owners: HashMap<u32, Option<u64>>,
    seen: HashSet<u32>,
    classes: Vec<(OwnedHandle, PROCESS_CREATION_FLAGS)>,
    threads: Vec<(OwnedHandle, THREAD_PRIORITY)>,
    refused: usize,
    ended: bool,
}

impl DrainPriority {
    pub(in super::super) fn new(
        start: Instant,
        deadline: Instant,
        windowless: Option<WindowlessWait>,
    ) -> Self {
        Self {
            start,
            deadline,
            windowless,
            next: 0,
            owners: HashMap::new(),
            seen: HashSet::new(),
            classes: Vec::new(),
            threads: Vec::new(),
            refused: 0,
            ended: false,
        }
    }

    pub(in super::super) fn disable(&mut self) {
        self.next = LOOKS_MS.len();
    }

    fn cancelled(&self) -> bool {
        self.windowless
            .as_ref()
            .is_some_and(WindowlessWait::cancelled)
    }

    pub(in super::super) fn next_look(&self) -> Instant {
        LOOKS_MS.get(self.next).map_or(self.deadline, |ms| {
            (self.start + Duration::from_millis(*ms)).min(self.deadline)
        })
    }

    fn due(&mut self, now: Instant) -> bool {
        if now >= self.deadline || now < self.next_look() || self.cancelled() {
            return false;
        }
        // Coalesce missed slots under load. Never catch up with back-to-back scans.
        self.next = LOOKS_MS
            .partition_point(|ms| Duration::from_millis(*ms) <= now.duration_since(self.start));
        true
    }

    pub(in super::super) fn refresh(
        &mut self,
        groups: &[BrowserProcessShutdownObligation],
        watches: &[ShutdownChildren],
    ) {
        if !self.due(Instant::now()) {
            return;
        }
        for (group, children) in groups.iter().zip(watches) {
            let browser = &group.process;
            let Some(start) = self.owner(browser.id, &browser.handle, None) else {
                continue;
            };
            for (&id, handle) in &children.held {
                self.owner(id, handle, Some((browser.id, start)));
            }
        }
        if self.owners.values().any(Option::is_some) {
            self.scan();
        }
    }

    fn owner(&mut self, id: u32, held: &OwnedHandle, browser: Option<(u32, u64)>) -> Option<u64> {
        if self.cancelled() || Instant::now() >= self.deadline {
            return None;
        }
        if let Some(start) = self.owners.get(&id) {
            return *start;
        }
        self.owners.insert(id, None);
        // A snapshot parent, a wait-only fallback or a stale id is insufficient.
        // SAFETY: held is the original live kernel handle, never a borrowed id.
        if unsafe { GetProcessId(raw(held)) } != id {
            self.refused += 1;
            return None;
        }
        let Some(start) = created(held) else {
            self.refused += 1;
            return None;
        };
        let ours = match browser {
            None => own_browser(held),
            Some((parent, since)) => {
                start >= since && parent_id(held) == Some(parent) && image_is(held, BROWSER_IMAGE)
            }
        };
        if !ours {
            return None;
        }
        self.owners.insert(id, Some(start));
        self.lift_class(BrowserProcessRecord { id, created: start }, held);
        Some(start)
    }

    fn lift_class(&mut self, record: BrowserProcessRecord, held: &OwnedHandle) {
        let before = class(held);
        if before.0 == 0 {
            self.refused += 1;
            return;
        }
        if !matches!(before, IDLE_PRIORITY_CLASS | BELOW_NORMAL_PRIORITY_CLASS) {
            return;
        }
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION;
        let Opened::Live(handle, _) = open_exact(record, access) else {
            self.refused += 1;
            return;
        };
        // Re-read on the separate setter handle. Never overwrite a promotion.
        let before = class(&handle);
        if matches!(before, IDLE_PRIORITY_CLASS | BELOW_NORMAL_PRIORITY_CLASS) {
            if self.cancelled() || Instant::now() >= self.deadline {
                return;
            }
            if set_class(&handle, NORMAL_PRIORITY_CLASS) {
                self.classes.push((handle, before));
            } else {
                self.refused += 1;
            }
        } else if before.0 == 0 {
            self.refused += 1;
        }
    }

    fn scan(&mut self) {
        // The snapshot has no creation times. Reject threads born after this
        // lower bound on snapshot time, even if the same owner reused a tid.
        // SAFETY: the clock takes no arguments.
        let cutoff = ticks(unsafe { GetSystemTimePreciseAsFileTime() });
        // SAFETY: the snapshot transfers a fresh handle on success.
        let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }) else {
            self.disable();
            return;
        };
        // SAFETY: this is the only owner of the returned snapshot.
        let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        // SAFETY: entry is sized and writable for this live snapshot.
        let mut result = unsafe { Thread32First(raw(&snapshot), &mut entry) };
        while result.is_ok() && self.seen.len() < MAX_THREADS {
            if entry.dwSize as usize >= size_of::<THREADENTRY32>()
                && let Some(&Some(start)) = self.owners.get(&entry.th32OwnerProcessID)
            {
                if self.cancelled() || Instant::now() >= self.deadline {
                    return;
                }
                self.lift_thread(&entry, start, cutoff, open_thread);
            }
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            // SAFETY: reset the size before advancing the same live snapshot.
            result = unsafe { Thread32Next(raw(&snapshot), &mut entry) };
        }
        if result.is_err_and(|error| error.code() != ERROR_NO_MORE_FILES.to_hresult()) {
            self.disable();
        }
    }

    fn lift_thread(
        &mut self,
        entry: &THREADENTRY32,
        start: u64,
        cutoff: u64,
        open: impl FnOnce(u32) -> Option<OwnedHandle>,
    ) {
        // Eight is the base of a normal thread in the normal process class.
        if entry.tpBasePri >= 8 || !self.seen.insert(entry.th32ThreadID) {
            return;
        }
        let Some(handle) = open(entry.th32ThreadID) else {
            self.refused += 1;
            return;
        };
        // SAFETY: handle has limited query access and is retained through the write.
        if unsafe { GetProcessIdOfThread(raw(&handle)) } != entry.th32OwnerProcessID
            || !thread_created(&handle).is_some_and(|born| (start..=cutoff).contains(&born))
        {
            self.refused += 1;
            return;
        }
        let before = priority(&handle);
        if before.0 == i32::MAX {
            self.refused += 1;
        } else if before.0 < THREAD_PRIORITY_NORMAL.0 {
            if self.cancelled() || Instant::now() >= self.deadline {
                return;
            }
            if set_priority(&handle, THREAD_PRIORITY_NORMAL) {
                self.threads.push((handle, before));
            } else {
                self.refused += 1;
            }
        }
    }

    // Only a timeout at an intermediate wake is resumable. WAIT_FAILED
    // and every other unexpected result still fail the original wait.
    pub(in super::super) fn wait(
        &mut self,
        groups: &[BrowserProcessShutdownObligation],
        watches: &[ShutdownChildren],
    ) -> bool {
        for (group, children) in groups.iter().zip(watches) {
            for held in std::iter::once(group.process.handle.as_ref()).chain(children.held.values())
            {
                loop {
                    if self.cancelled() {
                        return false;
                    }
                    self.refresh(groups, watches);
                    let now = Instant::now();
                    let until = self.next_look();
                    let ms = until
                        .saturating_duration_since(now)
                        .as_nanos()
                        .div_ceil(1_000_000)
                        .min(u128::from(u32::MAX - 1)) as u32;
                    let result = if let Some(stop) = &self.windowless {
                        // SAFETY: both objects stay held. Only index zero is exit.
                        unsafe { WaitForMultipleObjects(&[raw(held), raw(&stop.0)], false, ms) }
                    } else {
                        // SAFETY: the original retained SYNCHRONIZE handle.
                        unsafe { WaitForSingleObject(raw(held), ms) }
                    };
                    match result {
                        WAIT_OBJECT_0 => break,
                        WAIT_TIMEOUT if until < self.deadline => continue,
                        _ => return false,
                    }
                }
            }
        }
        self.ended = true;
        true
    }
}

impl Drop for DrainPriority {
    fn drop(&mut self) {
        if !self.ended {
            for (handle, before) in &self.threads {
                if priority(handle) == THREAD_PRIORITY_NORMAL {
                    set_priority(handle, *before);
                }
            }
            for (handle, before) in &self.classes {
                if class(handle) == NORMAL_PRIORITY_CLASS {
                    set_class(handle, *before);
                }
            }
        }
        if !self.threads.is_empty() || !self.classes.is_empty() || self.refused != 0 {
            use std::io::Write;
            let _ = writeln!(
                std::io::stderr().lock(),
                "shutdown: lifted {} threads and {} processes, {} left as they were, {} ms",
                self.threads.len(),
                self.classes.len(),
                self.refused,
                self.start.elapsed().as_millis()
            );
        }
    }
}

fn class(handle: &OwnedHandle) -> PROCESS_CREATION_FLAGS {
    // SAFETY: retained process handle with limited query access.
    PROCESS_CREATION_FLAGS(unsafe { GetPriorityClass(raw(handle)) })
}

fn set_class(handle: &OwnedHandle, value: PROCESS_CREATION_FLAGS) -> bool {
    // SAFETY: the separate handle was opened with PROCESS_SET_INFORMATION.
    unsafe { SetPriorityClass(raw(handle), value) }.is_ok()
}

fn open_thread(id: u32) -> Option<OwnedHandle> {
    let access = THREAD_QUERY_LIMITED_INFORMATION | THREAD_SET_LIMITED_INFORMATION;
    // SAFETY: OpenThread returns an owned handle on success.
    let handle = unsafe { OpenThread(access, false, id) }.ok()?;
    // SAFETY: transfer that handle to its sole owner.
    Some(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

fn thread_created(handle: &OwnedHandle) -> Option<u64> {
    let mut born = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: limited query access and four writable FILETIMEs.
    unsafe { GetThreadTimes(raw(handle), &mut born, &mut exit, &mut kernel, &mut user) }.ok()?;
    Some(ticks(born)).filter(|&value| value != 0)
}

fn priority(handle: &OwnedHandle) -> THREAD_PRIORITY {
    // SAFETY: retained thread handle with limited query access.
    THREAD_PRIORITY(unsafe { GetThreadPriority(raw(handle)) })
}

fn set_priority(handle: &OwnedHandle, value: THREAD_PRIORITY) -> bool {
    // SAFETY: retained thread handle with limited set access.
    unsafe { SetThreadPriority(raw(handle), value) }.is_ok()
}

#[cfg(test)]
mod tests;
