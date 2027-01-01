//! The browser processes a WebView2 generation recorded, named by id and
//! creation time, so a later launch can prove them gone or end an orphan.
//! Windows reuses process ids; the creation time is what keeps a check or a
//! termination on the exact process that was recorded.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};

use windows::core::PWSTR;
use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, FILETIME, HANDLE,
    STILL_ACTIVE, WAIT_OBJECT_0,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
    WaitForSingleObject, PROCESS_ACCESS_RIGHTS, PROCESS_BASIC_INFORMATION, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use zephium_core::webview2::{
    BrowserProcessRecord, GenerationReport, LeftoverProcesses, RecordedProcessState,
};

mod priority;
pub(super) use priority::DrainPriority;

const BROWSER_IMAGE: &str = "msedgewebview2.exe";
/// How long an ended orphan and its children may take to be gone, together,
/// before their data is left alone.
const EXIT_WAIT_MS: u32 = 2_000;

pub struct WindowsLeftoverProcesses;

impl LeftoverProcesses for WindowsLeftoverProcesses {
    fn state(&self, process: BrowserProcessRecord) -> RecordedProcessState {
        match open_exact(
            process,
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
        ) {
            Opened::Live(handle, _) | Opened::Ending(handle, _) if !exited(&handle, 0) => {
                RecordedProcessState::Running
            }
            Opened::Unknown => RecordedProcessState::Indeterminate,
            // A crash can strand a renderer after its browser has exited.
            // Without the original browser, only inspect, never end children.
            _ if no_children(process) => RecordedProcessState::Gone,
            _ => RecordedProcessState::Indeterminate,
        }
    }

    fn terminate(&self, process: BrowserProcessRecord) -> bool {
        Self::terminate_group(
            process,
            Instant::now() + Duration::from_millis(EXIT_WAIT_MS.into()),
            || {},
        )
    }
}

impl WindowsLeftoverProcesses {
    pub(super) fn terminate_group(
        process: BrowserProcessRecord,
        deadline: Instant,
        forcing: impl FnOnce(),
    ) -> bool {
        let Some(waiting) = Self::request_group_end(process, deadline, forcing) else {
            return false;
        };
        let all_exited = waiting.iter().all(|handle| {
            let left = deadline.saturating_duration_since(Instant::now());
            exited(
                handle,
                u32::try_from(left.as_nanos().div_ceil(1_000_000)).unwrap_or(EXIT_WAIT_MS),
            )
        });
        // A child started after the first listing was never ended. The
        // browser is still held open, so its id names only it.
        all_exited && no_children(process)
    }

    /// The live close watchdog has a separate group proof worker. Never spend
    /// the other partition's force or save budget waiting here.
    pub(super) fn request_group_end(
        process: BrowserProcessRecord,
        deadline: Instant,
        forcing: impl FnOnce(),
    ) -> Option<Vec<OwnedHandle>> {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        let (browser, may_end) = match open_exact(process, access) {
            Opened::Live(handle, _) => (handle, true),
            Opened::Ending(handle, _) => (handle, false),
            Opened::Gone => return Some(Vec::new()),
            Opened::Unknown => return None,
        };
        // A record names a WebView2 browser; anything else is left running.
        if !image_is(&browser, BROWSER_IMAGE) {
            return None;
        }
        // Renderers, the GPU process and utilities are the browser's direct
        // children. Every child is checked before anything is ended: one this
        // launch may not end could still hold the generation's files open.
        let children = children_of(process, access)?;
        let mut waiting = Vec::new();
        let mut targets = Vec::new();
        let mut checks = Vec::new();
        for child in children {
            checks.push(match child {
                Opened::Ending(handle, _) => {
                    waiting.push(handle);
                    Child::Ending
                }
                Opened::Live(handle, start) if image_is(&handle, BROWSER_IMAGE) => {
                    targets.push((handle, start));
                    Child::Endable
                }
                Opened::Live(..) => Child::Foreign,
                Opened::Gone => Child::Gone,
                Opened::Unknown => Child::Unopenable,
            });
        }
        if !children_may_end(&checks) {
            return None;
        }
        // From here ending is not all or nothing: a process that will not
        // exit in time keeps the generation, though others may be gone.
        let mut forcing = Some(forcing);
        for (handle, start) in targets {
            if Instant::now() < deadline
                && !ending(&handle)
                && created(&handle) == Some(start)
                && parent_id(&handle) == Some(process.id)
            {
                if let Some(mark) = forcing.take() {
                    mark();
                }
                // A race into teardown can give ACCESS_DENIED or success
                // without a signal. Neither result settles this or any sibling.
                // SAFETY: the exact child was opened with PROCESS_TERMINATE.
                let _ = unsafe { TerminateProcess(raw(&handle), 1) };
            }
            waiting.push(handle);
        }
        if may_end
            && Instant::now() < deadline
            && !ending(&browser)
            && created(&browser) == Some(process.created)
        {
            if let Some(mark) = forcing {
                mark();
            }
            // SAFETY: the same verified handle carries PROCESS_TERMINATE.
            let _ = unsafe { TerminateProcess(raw(&browser), 1) };
        }
        waiting.push(browser);
        Some(waiting)
    }
}

/// What opening a process found. Only an id that names no process at all,
/// or names one created at another time, proves the process gone.
enum Opened {
    Live(OwnedHandle, u64),
    // Wait only. This handle may lack terminate rights or parent evidence.
    Ending(OwnedHandle, u64),
    Gone,
    Unknown,
}

fn open(id: u32, access: PROCESS_ACCESS_RIGHTS) -> Opened {
    // SAFETY: OpenProcess returns an owned handle or an error.
    match unsafe { OpenProcess(access, false, id) } {
        // SAFETY: the handle was just returned to this owner.
        Ok(handle) => {
            let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
            match created(&handle) {
                Some(start) if access.contains(PROCESS_TERMINATE) && ending(&handle) => {
                    Opened::Ending(handle, start)
                }
                Some(created) => Opened::Live(handle, created),
                None => Opened::Unknown,
            }
        }
        Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => Opened::Gone,
        Err(error)
            if error.code() == ERROR_ACCESS_DENIED.to_hresult()
                && access.contains(PROCESS_TERMINATE) =>
        {
            // Windows can already have revoked termination access. Only
            // accept a wait-only handle when teardown is observable.
            match open(id, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE) {
                Opened::Live(handle, start) if ending(&handle) => Opened::Ending(handle, start),
                Opened::Gone => Opened::Gone,
                _ => Opened::Unknown,
            }
        }
        Err(_) => Opened::Unknown,
    }
}

fn open_exact(process: BrowserProcessRecord, access: PROCESS_ACCESS_RIGHTS) -> Opened {
    match open(process.id, access) {
        // The id now names a later process.
        Opened::Live(_, start) | Opened::Ending(_, start) if start != process.created => {
            Opened::Gone
        }
        other => other,
    }
}

/// What checking one of an orphan's children found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Child {
    Endable,
    Ending,
    Gone,
    /// Running, but not a WebView2 process.
    Foreign,
    /// Running, or not known not to be, and could not be opened to be ended
    /// or shown to be the browser's own child.
    Unopenable,
}

fn children_may_end(children: &[Child]) -> bool {
    children
        .iter()
        .all(|child| matches!(child, Child::Endable | Child::Ending | Child::Gone))
}

/// Whether every child listed once the browser was ended is proven gone: an
/// ended process can still be listed while a handle to it is open.
fn none_left(children: &[Opened]) -> bool {
    children.iter().all(|child| match child {
        Opened::Live(handle, _) | Opened::Ending(handle, _) => exited(handle, 0),
        Opened::Gone => true,
        Opened::Unknown => false,
    })
}

/// The caller holds the original, signalled browser handle. Its PID cannot
/// be reused and it can no longer start a child after the snapshot.
pub(super) fn children_gone(id: u32, handle: &OwnedHandle) -> bool {
    let Some(created) = created(handle) else {
        return false;
    };
    no_children(BrowserProcessRecord { id, created })
}

fn no_children(process: BrowserProcessRecord) -> bool {
    children_of(
        process,
        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
    )
    .is_some_and(|children| none_left(&children))
}

/// The record for a running browser process, read from the process itself.
pub fn browser_process_record(process_id: u32) -> Option<BrowserProcessRecord> {
    // SAFETY: OpenProcess returns an owned handle or an error.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }
        .ok()
        // SAFETY: the handle was just returned to this owner.
        .map(|handle| unsafe { OwnedHandle::from_raw_handle(handle.0) })?;
    Some(BrowserProcessRecord {
        id: process_id,
        created: created(&handle)?,
    })
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

pub(super) fn created(handle: &OwnedHandle) -> Option<u64> {
    let mut created = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: a live handle with query rights and four correctly sized outputs.
    unsafe { GetProcessTimes(raw(handle), &mut created, &mut exit, &mut kernel, &mut user) }
        .ok()?;
    let value = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    (value != 0).then_some(value)
}

/// The id of the process that started this one, read from the process
/// itself.
pub(super) fn own_browser(handle: &OwnedHandle) -> bool {
    parent_id(handle) == Some(std::process::id()) && image_is(handle, BROWSER_IMAGE)
}

fn parent_id(handle: &OwnedHandle) -> Option<u32> {
    let mut info = PROCESS_BASIC_INFORMATION::default();
    let mut length = 0;
    // SAFETY: a live handle with query rights and an output of the class's size.
    let status = unsafe {
        NtQueryInformationProcess(
            raw(handle),
            ProcessBasicInformation,
            (&raw mut info).cast(),
            size_of::<PROCESS_BASIC_INFORMATION>() as u32,
            &mut length,
        )
    };
    if status.is_err() {
        return None;
    }
    u32::try_from(info.InheritedFromUniqueProcessId).ok()
}

// A hint to skip a redundant termination request, never proof of exit.
fn ending(handle: &OwnedHandle) -> bool {
    let mut code = 0;
    // SAFETY: this live handle has query rights and code is writable.
    exited(handle, 0)
        || (unsafe { GetExitCodeProcess(raw(handle), &mut code) }.is_ok()
            && code != STILL_ACTIVE.0 as u32)
}

fn exited(handle: &OwnedHandle, wait_ms: u32) -> bool {
    // SAFETY: a live handle opened with SYNCHRONIZE.
    unsafe { WaitForSingleObject(raw(handle), wait_ms) == WAIT_OBJECT_0 }
}

fn image_is(handle: &OwnedHandle, image: &str) -> bool {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer and its length describe the same writable storage.
    let named = unsafe {
        QueryFullProcessImageNameW(
            raw(handle),
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    };
    if named.is_err() {
        return false;
    }
    let path = String::from_utf16_lossy(&buffer[..length as usize]);
    path.rsplit('\\')
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case(image))
}

fn visit_processes(mut visit: impl FnMut(&PROCESSENTRY32W)) -> windows::core::Result<()> {
    // SAFETY: a process snapshot; the handle is owned below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?;
    // SAFETY: the snapshot handle was just returned to this owner.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: entry carries its size; the snapshot is live. A snapshot always
    // holds at least the system's own processes, so a first entry that cannot
    // be read means the listing failed.
    unsafe { Process32FirstW(raw(&snapshot), &mut entry) }?;
    loop {
        visit(&entry);
        // SAFETY: as above. Only the documented end of the list completes it.
        if let Err(error) = unsafe { Process32NextW(raw(&snapshot), &mut entry) } {
            return if error.code() == ERROR_NO_MORE_FILES.to_hresult() {
                Ok(())
            } else {
                Err(error)
            };
        }
    }
}

/// Wait-only evidence for rundown. Hold the objects across exit, when
/// reopening them or querying their parent can fail. Never use these handles
/// to target a process for termination.
#[derive(Default)]
pub(super) struct ShutdownChildren {
    held: std::collections::HashMap<u32, OwnedHandle>,
    complete: bool,
}

impl ShutdownChildren {
    #[cfg(feature = "check-app")]
    pub(super) fn needs_listing(&self) -> bool {
        !self.complete
    }

    #[cfg(feature = "check-app")]
    pub(super) fn remaining(&self) -> Option<usize> {
        self.complete
            .then(|| self.held.values().filter(|h| !exited(h, 0)).count())
    }

    fn observe(&mut self, pid: u32, browser_start: Option<u64>) -> bool {
        if self.held.contains_key(&pid) {
            return true;
        }
        if self.held.len() >= 4096 {
            return false;
        }
        let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        // SAFETY: each successful open transfers one handle to this owner.
        let handle = match unsafe { OpenProcess(access, false, pid) } {
            Ok(handle) => {
                let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
                // A stale parent id from before this browser generation.
                // A failed time query still leaves a usable wait handle.
                if created(&handle)
                    .zip(browser_start)
                    .is_some_and(|(child, parent)| child < parent)
                {
                    return true;
                }
                handle
            }
            Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => return true,
            Err(_) => {
                // A restricted process may still grant SYNCHRONIZE. Even a
                // reused id can only delay this wait, never authorize action.
                // SAFETY: a successful call gives us one owned wait handle.
                match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
                    Ok(handle) => unsafe { OwnedHandle::from_raw_handle(handle.0) },
                    Err(error) => return error.code() == ERROR_INVALID_PARAMETER.to_hresult(),
                }
            }
        };
        self.held.insert(pid, handle);
        true
    }

    /// Only a complete listing taken *after* the exact browser signalled
    /// closes the set. Include children born after the initial snapshot.
    pub(super) fn drained(&mut self, browser: &super::BrowserProcess) -> bool {
        if !self.complete {
            let start = created(&browser.handle);
            let mut covered = true;
            let listed = visit_processes(|entry| {
                if entry.th32ParentProcessID == browser.id && entry.th32ProcessID != browser.id {
                    covered &= self.observe(entry.th32ProcessID, start);
                }
            });
            self.complete = listed.is_ok() && covered;
        }
        self.complete && self.wait(Instant::now())
    }

    pub(super) fn wait(&self, deadline: Instant) -> bool {
        self.held.values().all(|handle| {
            let left = deadline.saturating_duration_since(Instant::now());
            exited(
                handle,
                left.as_nanos()
                    .div_ceil(1_000_000)
                    .min(u128::from(u32::MAX - 1)) as u32,
            )
        })
    }
}

/// Capture all groups before waiting on any one of them. A partial early
/// listing is useful for retaining handles but never proves absence.
pub(super) fn watch_children(
    groups: &[super::BrowserProcessShutdownObligation],
) -> Vec<ShutdownChildren> {
    let mut watches: Vec<_> = groups.iter().map(|_| ShutdownChildren::default()).collect();
    let parents: std::collections::HashMap<_, _> = groups
        .iter()
        .enumerate()
        .map(|(i, group)| (group.process.id, (i, created(&group.process.handle))))
        .collect();
    if !parents.is_empty() {
        let _ = visit_processes(|entry| {
            if entry.th32ProcessID != entry.th32ParentProcessID
                && let Some(&(i, start)) = parents.get(&entry.th32ParentProcessID)
            {
                watches[i].observe(entry.th32ProcessID, start);
            }
        });
    }
    watches
}

/// The browser's children, each opened for `access`, or None when they cannot
/// be listed. A child is only one created after the browser, so an id the
/// browser's parent slot once pointed at is never taken for it; one that does
/// not itself name the browser as its parent cannot be ended.
fn children_of(parent: BrowserProcessRecord, access: PROCESS_ACCESS_RIGHTS) -> Option<Vec<Opened>> {
    let mut children = Vec::new();
    visit_processes(|entry| {
        if entry.th32ParentProcessID == parent.id && entry.th32ProcessID != parent.id {
            match open(entry.th32ProcessID, access) {
                Opened::Live(_, created) | Opened::Ending(_, created)
                    if created < parent.created => {}
                Opened::Gone => {}
                // The parent query can fail during rundown. A signalled
                // handle cannot be targeted and needs no further proof.
                Opened::Live(handle, _) if exited(&handle, 0) => {}
                // The id may have been reused since the snapshot. The caller
                // holds the browser open, so its id still names only it.
                Opened::Live(handle, created) if parent_id(&handle) == Some(parent.id) => {
                    children.push(Opened::Live(handle, created));
                }
                Opened::Live(handle, start) if ending(&handle) => {
                    children.push(Opened::Ending(handle, start));
                }
                Opened::Live(..) => children.push(Opened::Unknown),
                opened => children.push(opened),
            }
        }
    })
    .ok()?;
    Some(children)
}

// Only for a failed first controller that exposed no process identity.
// A partial listing or any possible runtime (including another app's) vetoes absence.
pub(super) fn no_runtime_processes() -> bool {
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return false;
    };
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(raw(&snapshot), &mut entry) }.is_err() {
        return false;
    }
    for _ in 0..65_536 {
        if possible_runtime(&entry.szExeFile) {
            return false;
        }
        if let Err(error) = unsafe { Process32NextW(raw(&snapshot), &mut entry) } {
            return error.code() == ERROR_NO_MORE_FILES.to_hresult();
        }
    }
    false
}

fn possible_runtime(name: &[u16]) -> bool {
    let Some(end) = name.iter().position(|&c| c == 0) else {
        return true;
    };
    name[..end]
        .iter()
        .copied()
        .map(|unit| {
            if (u16::from(b'A')..=u16::from(b'Z')).contains(&unit) {
                unit + 32
            } else {
                unit
            }
        })
        .eq(BROWSER_IMAGE.encode_utf16())
}

#[test]
fn a_runtime_or_a_truncated_snapshot_cannot_prove_absence() {
    let image = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    assert!(possible_runtime(&image("msedgewebview2.EXE\0")));
    assert!(possible_runtime(&image("msedgeweb")));
    assert!(!possible_runtime(&image("Zephium.exe\0")));
}

/// One plain line for each thing preparing a runtime root did with what
/// earlier runs left behind.
pub fn generation_report_lines(root: &str, report: &GenerationReport) -> Vec<String> {
    let mut lines = Vec::new();
    for (count, line) in [
        (
            report.reclaimed_after_exit.len(),
            "generation(s) left by unclean quits were cleared; their browsers had exited",
        ),
        (
            report.reclaimed_after_termination.len(),
            "generation(s) were cleared after ending their orphaned browsers",
        ),
        (
            report.reclaimed_empty.len(),
            "generation(s) holding no browsing data were cleared",
        ),
        (
            report.kept_running.len(),
            "generation(s) stay until a reboot; their orphaned browsers could not be ended",
        ),
        (
            report.kept_unchecked.len(),
            "generation(s) stay until a reboot; a browser they recorded could not be checked",
        ),
    ] {
        if count > 0 {
            lines.push(format!("privacy: {count} {root} WebView2 {line}"));
        }
    }
    if let Some(overdue) = &report.overdue {
        lines.push(format!(
            "privacy: {root} WebView2 cleanup is overdue: {overdue}"
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_child_must_signal_even_if_it_disappears_from_the_listing() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut child = Command::new("cmd.exe")
            .args(["/d", "/q"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut watch = ShutdownChildren::default();
        assert!(watch.wait(Instant::now()));
        assert!(watch.observe(child.id(), None));
        assert!(!watch.wait(Instant::now()));
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"exit 0\r\n")
            .unwrap();
        assert!(child.wait().unwrap().success());
        drop(child);
        assert!(watch.wait(Instant::now()));
    }

    #[test]
    fn an_orphan_is_ended_only_when_every_child_can_be_ended_too() {
        assert!(children_may_end(&[]));
        assert!(children_may_end(&[Child::Endable, Child::Gone]));
        assert!(children_may_end(&[Child::Ending, Child::Endable]));
        assert!(!children_may_end(&[Child::Endable, Child::Foreign]));
        assert!(!children_may_end(&[Child::Gone, Child::Unopenable]));
    }

    #[test]
    fn reused_id_is_rejected_before_authorizing_termination() {
        let Opened::Live(own, _) = open(std::process::id(), PROCESS_QUERY_LIMITED_INFORMATION)
        else {
            panic!("test process unavailable");
        };
        assert!(!own_browser(&own));
        let mut record = browser_process_record(std::process::id()).unwrap();
        record.created += 1;
        assert!(matches!(
            open_exact(record, PROCESS_QUERY_LIMITED_INFORMATION),
            Opened::Gone
        ));
        // Other tests can have live children of this process. Check what
        // was authorized before the separate proof that no children remain.
        let waiting = WindowsLeftoverProcesses::request_group_end(
            record,
            Instant::now() + Duration::from_millis(EXIT_WAIT_MS.into()),
            || panic!("wrong process"),
        );
        assert!(waiting.is_some_and(|handles| handles.is_empty()));
    }

    #[test]
    fn only_an_id_naming_no_process_proves_it_gone() {
        let query = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        assert!(matches!(open(0, query), Opened::Gone));
        // The system process exists and is never ours to end.
        assert!(matches!(open(4, PROCESS_TERMINATE), Opened::Unknown));
        let system = BrowserProcessRecord { id: 4, created: 1 };
        assert!(matches!(
            open_exact(system, query),
            Opened::Gone | Opened::Unknown
        ));
    }

    #[test]
    fn a_teardown_hint_cannot_release_an_unsignalled_child() {
        let query = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        let Opened::Live(handle, start) = open(std::process::id(), query) else {
            panic!("the test process must be openable")
        };
        assert!(!none_left(&[Opened::Ending(handle, start)]));
    }

    #[test]
    fn a_child_still_running_after_the_end_keeps_the_generation() {
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let query = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        let opened = || open(child.id(), query);
        assert!(!none_left(&[opened()]));
        assert!(!none_left(&[Opened::Gone, Opened::Unknown]));
        let held = opened();
        child.kill().unwrap();
        child.wait().unwrap();
        // Ended, yet still openable while this handle is held.
        assert!(none_left(&[held, Opened::Gone]));
    }

    #[test]
    fn a_child_names_its_own_parent() {
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let Opened::Live(handle, _) = open(child.id(), PROCESS_QUERY_LIMITED_INFORMATION) else {
            panic!("a child of this process opens");
        };
        assert_eq!(parent_id(&handle), Some(std::process::id()));
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn a_recorded_process_that_is_not_webview2_is_left_running() {
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let record = browser_process_record(child.id()).unwrap();
        assert_eq!(
            WindowsLeftoverProcesses.state(record),
            RecordedProcessState::Running
        );
        assert!(!WindowsLeftoverProcesses.terminate(record));
        assert!(child.try_wait().unwrap().is_none());
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(
            WindowsLeftoverProcesses.state(record),
            RecordedProcessState::Gone
        );
    }
}
