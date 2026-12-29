use super::super::super::{open_browser_process, process_exit_tests::proof, WindowlessRelease};
use super::*;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_LOWEST,
};

struct Fixture {
    child: Child,
    record: BrowserProcessRecord,
    process: OwnedHandle,
    entry: THREADENTRY32,
    thread: OwnedHandle,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Fixture {
    fn new() -> Self {
        let mut child = Command::new("cmd.exe")
            .args(["/d", "/q", "/k", "echo ready"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), "ready");
        let id = child.id();
        let record = super::super::browser_process_record(id).unwrap();
        let Opened::Live(process, _) = open_exact(
            record,
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION,
        ) else {
            panic!("test child unavailable");
        };
        assert_eq!(parent_id(&process), Some(std::process::id()));
        // SAFETY: snapshot creation returns a fresh owned kernel handle.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }.unwrap();
        // SAFETY: transfer ownership exactly once.
        let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        // SAFETY: writable sized entry and the live snapshot above.
        unsafe { Thread32First(raw(&snapshot), &mut entry) }.unwrap();
        while entry.th32OwnerProcessID != id {
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            // SAFETY: reset the size for each call.
            unsafe { Thread32Next(raw(&snapshot), &mut entry) }.unwrap();
        }
        let thread = open_thread(entry.th32ThreadID).unwrap();
        Self {
            child,
            record,
            process,
            entry,
            thread,
        }
    }

    fn lower(&self) {
        assert!(set_class(&self.process, IDLE_PRIORITY_CLASS));
        assert!(set_priority(&self.thread, THREAD_PRIORITY_BELOW_NORMAL));
    }

    fn group(&self) -> BrowserProcessShutdownObligation {
        let id = self.child.id();
        BrowserProcessShutdownObligation::new(open_browser_process(id).unwrap(), proof(id)).unwrap()
    }

    fn admit(&self, guard: &mut DrainPriority) {
        // Only the image differs from the real group. Admit this exact child
        // locally without relaxing the production image check.
        let group = self.group();
        assert_eq!(created(&group.process.handle), Some(self.record.created));
        guard
            .owners
            .insert(self.child.id(), Some(self.record.created));
        guard.lift_class(self.record, &group.process.handle);
        guard.refresh(&[group], &[ShutdownChildren::default()]);
    }
}

fn guard() -> DrainPriority {
    let now = Instant::now();
    DrainPriority::new(now, now + Duration::from_secs(20), None)
}

#[test]
fn returning_window_restores_both_values_on_early_return() {
    let child = Fixture::new();
    child.lower();
    let wait = || {
        let current = WindowlessRelease::default();
        let mut drain = guard();
        drain.windowless = Some(current.wait.clone().unwrap());
        child.admit(&mut drain);
        assert_eq!(class(&child.process), NORMAL_PRIORITY_CLASS);
        assert_eq!(priority(&child.thread), THREAD_PRIORITY_NORMAL);
        assert_eq!(drain.classes.len(), 1);
        assert!(!drain.threads.is_empty());
        drop(current);
        drain.wait(&[child.group()], &[ShutdownChildren::default()])
    };
    assert!(!wait());
    assert_eq!(class(&child.process), IDLE_PRIORITY_CLASS);
    assert_eq!(priority(&child.thread), THREAD_PRIORITY_BELOW_NORMAL);
}

#[test]
fn later_changes_survive_guard_drop() {
    let child = Fixture::new();
    child.lower();
    let mut drain = guard();
    child.admit(&mut drain);
    assert_eq!(class(&child.process), NORMAL_PRIORITY_CLASS);
    assert_eq!(priority(&child.thread), THREAD_PRIORITY_NORMAL);
    assert!(set_priority(&child.thread, THREAD_PRIORITY_LOWEST));
    assert!(set_class(&child.process, BELOW_NORMAL_PRIORITY_CLASS));
    drop(drain);
    assert_eq!(class(&child.process), BELOW_NORMAL_PRIORITY_CLASS);
    assert_eq!(priority(&child.thread), THREAD_PRIORITY_LOWEST);
}

#[test]
fn normal_values_are_never_written() {
    let child = Fixture::new();
    assert!(set_class(&child.process, NORMAL_PRIORITY_CLASS));
    assert!(set_priority(&child.thread, THREAD_PRIORITY_NORMAL));
    let mut drain = guard();
    child.admit(&mut drain);
    assert!(drain.classes.is_empty());
    assert!(drain.threads.is_empty());
    assert_eq!(drain.refused, 0);
}

#[test]
fn four_looks_share_one_refusal() {
    let child = Fixture::new();
    child.lower();
    let mut entry = child.entry;
    entry.tpBasePri = 4;
    let mut drain = guard();
    let mut looks = 0;
    let mut opens = 0;
    for ms in 0..=20_000 {
        if drain.due(drain.start + Duration::from_millis(ms)) {
            looks += 1;
            drain.lift_thread(&entry, child.record.created, u64::MAX, |id| {
                assert_eq!(id, entry.th32ThreadID);
                opens += 1;
                None
            });
        }
    }
    assert_eq!((looks, opens, drain.refused), (4, 1, 1));
    assert_eq!(priority(&child.thread), THREAD_PRIORITY_BELOW_NORMAL);
}

#[test]
fn foreign_owner_and_reused_ids_never_authorize_changes() {
    let child = Fixture::new();
    child.lower();
    let mut drain = guard();
    drain.refresh(&[child.group()], &[ShutdownChildren::default()]);
    assert!(drain.owners[&child.child.id()].is_none());
    let mut stale = child.record;
    stale.created += 1;
    drain.lift_class(stale, &child.process);
    assert_eq!(class(&child.process), IDLE_PRIORITY_CLASS);
    let mut entry = child.entry;
    entry.tpBasePri = 4;
    let born = thread_created(&child.thread).unwrap();
    for (owner, start, cutoff) in [
        (std::process::id(), child.record.created, u64::MAX),
        (child.child.id(), born + 1, u64::MAX),
        (child.child.id(), child.record.created, born - 1),
    ] {
        let mut drain = guard();
        entry.th32OwnerProcessID = owner;
        drain.lift_thread(&entry, start, cutoff, open_thread);
        assert_eq!(drain.refused, 1);
        assert_eq!(priority(&child.thread), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
