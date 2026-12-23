use crate::Failure;
use std::{
    ffi::{CString, OsStr, OsString},
    io,
    os::{
        fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
        unix::{ffi::OsStrExt, process::ExitStatusExt},
    },
    path::Path,
    process::ExitStatus,
};
use tokio::net::unix::pipe::{Receiver, Sender};

unsafe extern "C" {
    fn posix_spawn_file_actions_addchdir_np(
        actions: *mut libc::posix_spawn_file_actions_t,
        path: *const libc::c_char,
    ) -> libc::c_int;
}
struct Attributes(libc::posix_spawnattr_t);
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            libc::posix_spawnattr_destroy(&mut self.0);
        }
    }
}
struct Actions(libc::posix_spawn_file_actions_t);
impl Drop for Actions {
    fn drop(&mut self) {
        unsafe {
            libc::posix_spawn_file_actions_destroy(&mut self.0);
        }
    }
}
fn checked(code: i32) -> Result<(), Failure> {
    if code == 0 {
        Ok(())
    } else {
        Err(Failure::Spawn)
    }
}
fn string(value: &OsStr) -> Result<CString, Failure> {
    CString::new(value.as_bytes()).map_err(|_| Failure::Spawn)
}
fn above_stdio(fd: impl AsRawFd) -> Result<OwnedFd, Failure> {
    let copy = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) };
    if copy < 0 {
        return Err(Failure::Spawn);
    }
    Ok(unsafe { OwnedFd::from_raw_fd(copy) })
}
fn pipe() -> Result<(Receiver, OwnedFd), Failure> {
    let (read, write) = io::pipe().map_err(|_| Failure::Spawn)?;
    let writer = above_stdio(write)?;
    let reader = unsafe { OwnedFd::from_raw_fd(read.into_raw_fd()) };
    Ok((
        Receiver::from_owned_fd(reader).map_err(|_| Failure::Spawn)?,
        writer,
    ))
}

type Disclaim = unsafe extern "C" fn(*mut libc::posix_spawnattr_t, u32) -> i32;
fn disclaim() -> Option<Disclaim> {
    let ptr = unsafe {
        libc::dlsym(
            libc::RTLD_DEFAULT,
            c"responsibility_spawnattrs_setdisclaim".as_ptr(),
        )
    };
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute::<*mut libc::c_void, Disclaim>(ptr) })
    }
}
pub fn responsibility_disclaimed() -> bool {
    disclaim().is_some()
}

fn watch_exit(pid: i32) -> io::Result<OwnedFd> {
    let fd = unsafe { libc::kqueue() };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let queue = unsafe { OwnedFd::from_raw_fd(fd) };
    let change = libc::kevent {
        ident: pid as _,
        filter: libc::EVFILT_PROC,
        flags: libc::EV_ADD | libc::EV_ONESHOT,
        fflags: libc::NOTE_EXIT | libc::NOTE_EXITSTATUS,
        data: 0,
        udata: std::ptr::null_mut(),
    };
    if unsafe { libc::kevent(fd, &change, 1, std::ptr::null_mut(), 0, std::ptr::null()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(queue)
}

fn wait_exit(queue: OwnedFd) -> io::Result<ExitStatus> {
    loop {
        let mut event = std::mem::MaybeUninit::uninit();
        if unsafe {
            libc::kevent(
                queue.as_raw_fd(),
                std::ptr::null(),
                0,
                event.as_mut_ptr(),
                1,
                std::ptr::null(),
            )
        } == 1
        {
            let event = unsafe { event.assume_init() };
            if event.flags & libc::EV_ERROR != 0 {
                return Err(io::Error::from_raw_os_error(event.data as i32));
            }
            return Ok(ExitStatus::from_raw(event.data as i32));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(super) struct Tree {
    pid: i32,
    life: std::sync::Arc<()>,
    record: Option<std::path::PathBuf>,
    release: Option<std::sync::mpsc::Sender<()>>,
    reaped: tokio::sync::oneshot::Receiver<()>,
    /// Watches over the others and only ends with them.
    reader: Option<i32>,
    exited: tokio::sync::oneshot::Receiver<io::Result<ExitStatus>>,
}
// A suspended agent starts in its own group. Join a reader to that group
// before resuming the leader. Its pipe has one writer, held by this process.
// On abrupt exit EOF kills only that group, even if the leader exited first.
// The script is constant, with no inherited environment or user input.
fn watch_owner(pid: i32) -> io::Result<std::process::Child> {
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
    };
    Command::new("/bin/sh")
        .env_clear()
        .current_dir("/")
        .args(["-c", "read -r unused || kill -KILL 0"])
        .process_group(pid)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

impl Tree {
    pub(super) fn terminal(
        mut child: Box<dyn portable_pty::Child + Send + Sync>,
    ) -> Result<Self, Failure> {
        let Some(pid) = child
            .process_id()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|p| *p > 1 && unsafe { libc::getpgid(*p) } == *p)
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::Spawn);
        };
        // The group guard now owns the wait. Keep the leader unreaped until
        // the final signal, exactly as for an agent process.
        let mut tree = Self::new(pid, None)?;
        if let Some(path) = super::groups::helper_record() {
            super::groups::record(&path, pid).map_err(|_| Failure::Spawn)?;
            tree.record = Some(path);
            super::groups::register_helper(pid).map_err(|_| Failure::Spawn)?;
        }
        Ok(tree)
    }

    pub(super) fn listeners(&self) -> super::Listeners {
        super::Listeners {
            group: self.pid,
            life: std::sync::Arc::downgrade(&self.life),
        }
    }
    fn new(pid: i32, log: Option<crate::diagnostics::SessionLog>) -> Result<Self, Failure> {
        let (tx, exited) = tokio::sync::oneshot::channel();
        let (release, released) = std::sync::mpsc::channel();
        let (done, reaped) = tokio::sync::oneshot::channel();
        // Register while suspended. NOTE_EXIT ignores job-control stops and leaves
        // the leader unreaped until the group has received its final signal.
        let mut reader_pid = None;
        let worker = watch_exit(pid).and_then(|queue| {
            let reader = if log.is_some() {
                let child = watch_owner(pid)?;
                reader_pid = Some(child.id() as i32);
                Some(child)
            } else {
                None
            };
            std::thread::Builder::new()
                .name("agent-exit".into())
                .spawn(move || {
                    let result = wait_exit(queue);
                    if let (Some(log), Ok(status)) = (log, &result) {
                        log.exit(*status);
                    }
                    let _ = tx.send(result);
                    let _ = released.recv();
                    if let Some(mut reader) = reader {
                        let _ = reader.wait();
                    }
                    reap(pid);
                    let _ = done.send(());
                })
        });
        if worker.is_err() {
            unsafe { libc::kill(-pid, libc::SIGKILL) };
            if let Some(id) = reader_pid {
                reap(id);
            }
            reap(pid);
            return Err(Failure::Spawn);
        }
        Ok(Self {
            pid,
            life: Default::default(),
            record: None,
            exited,
            release: Some(release),
            reaped,
            reader: reader_pid,
        })
    }
    pub(super) async fn exited(&mut self) -> Result<ExitStatus, Failure> {
        (&mut self.exited)
            .await
            .map_err(|_| Failure::Spawn)?
            .map_err(|_| Failure::Spawn)
    }
    pub(super) async fn stop(mut self) {
        self.over().await;
        unsafe { libc::kill(-self.pid, libc::SIGTERM) };
        self.over().await;
        self.kill_group();
        let _ = (&mut self.reaped).await;
    }
    /// Until nothing of the group runs any more, or its time is up. The
    /// first of it is not reaped before `release`, so the number stays ours.
    async fn over(&self) {
        let _ = tokio::time::timeout(super::GRACE, async {
            while self.release.is_some() && super::groups::runs(self.pid, self.reader) {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await;
    }
    fn kill_group(&mut self) {
        if let Some(release) = self.release.take() {
            unsafe { libc::kill(-self.pid, libc::SIGKILL) };
            if let Some(path) = self.record.take() {
                let _ = std::fs::remove_file(path);
            }
            super::groups::forget_helper(self.pid);
            drop(release);
        }
    }
}
impl Drop for Tree {
    fn drop(&mut self) {
        self.kill_group()
    }
}
fn reap(pid: i32) {
    while unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) } < 0
        && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
    {}
}
pub(super) fn spawn(spec: &super::Command) -> Result<super::Pipes, Failure> {
    spawn_program(
        &spec.cwd,
        &spec.program,
        &spec.args,
        &spec.env,
        spec.group_record.as_deref(),
        spec.log,
    )
}
pub(super) fn spawn_program(
    cwd: &Path,
    program: &Path,
    arguments: &[OsString],
    environment: &[(OsString, OsString)],
    record: Option<&Path>,
    log: Option<crate::diagnostics::SessionLog>,
) -> Result<super::Pipes, Failure> {
    let helper = record
        .is_none()
        .then(super::groups::helper_record)
        .flatten();
    let record = record.or(helper.as_deref());
    let executable = string(program.as_os_str())?;
    let cwd = string(cwd.as_os_str())?;
    let argv: Vec<CString> = std::iter::once(Ok(executable.clone()))
        .chain(arguments.iter().map(|arg| string(arg)))
        .collect::<Result<_, _>>()?;
    let environment: Vec<CString> = environment
        .iter()
        .map(|(name, value)| {
            let mut pair = name.clone();
            pair.push("=");
            pair.push(value);
            string(&pair)
        })
        .collect::<Result<_, _>>()?;
    let mut argv: Vec<_> = argv.iter().map(|arg| arg.as_ptr().cast_mut()).collect();
    argv.push(std::ptr::null_mut());
    let mut envp: Vec<_> = environment
        .iter()
        .map(|value| value.as_ptr().cast_mut())
        .collect();
    envp.push(std::ptr::null_mut());
    let (stdout, out) = pipe()?;
    let (stderr, err) = pipe()?;
    let (read, write) = io::pipe().map_err(|_| Failure::Spawn)?;
    let input = above_stdio(read)?;
    let stdin = Sender::from_owned_fd(write.into()).map_err(|_| Failure::Spawn)?;
    let mut raw = std::ptr::null_mut();
    checked(unsafe { libc::posix_spawnattr_init(&mut raw) })?;
    let mut attributes = Attributes(raw);
    if let Some(set) = disclaim() {
        checked(unsafe { set(&mut attributes.0, 1) })?;
    }
    let mut raw = std::ptr::null_mut();
    checked(unsafe { libc::posix_spawn_file_actions_init(&mut raw) })?;
    let mut actions = Actions(raw);
    let flags = libc::POSIX_SPAWN_CLOEXEC_DEFAULT
        | libc::POSIX_SPAWN_SETPGROUP
        | libc::POSIX_SPAWN_SETSIGMASK
        | libc::POSIX_SPAWN_SETSIGDEF
        | libc::POSIX_SPAWN_START_SUSPENDED;
    checked(unsafe { libc::posix_spawnattr_setflags(&mut attributes.0, flags as i16) })?;
    checked(unsafe { libc::posix_spawnattr_setpgroup(&mut attributes.0, 0) })?;
    let mut empty = unsafe { std::mem::zeroed::<libc::sigset_t>() };
    checked(unsafe { libc::sigemptyset(&mut empty) })?;
    checked(unsafe { libc::posix_spawnattr_setsigmask(&mut attributes.0, &empty) })?;
    for signal in [
        libc::SIGPIPE,
        libc::SIGINT,
        libc::SIGTERM,
        libc::SIGHUP,
        libc::SIGQUIT,
        libc::SIGCHLD,
    ] {
        checked(unsafe { libc::sigaddset(&mut empty, signal) })?;
    }
    checked(unsafe { libc::posix_spawnattr_setsigdefault(&mut attributes.0, &empty) })?;
    for (source, target) in [
        (input.as_raw_fd(), 0),
        (out.as_raw_fd(), 1),
        (err.as_raw_fd(), 2),
    ] {
        checked(unsafe { libc::posix_spawn_file_actions_adddup2(&mut actions.0, source, target) })?;
    }
    for descriptor in [input.as_raw_fd(), out.as_raw_fd(), err.as_raw_fd()] {
        checked(unsafe { libc::posix_spawn_file_actions_addclose(&mut actions.0, descriptor) })?;
    }
    checked(unsafe { posix_spawn_file_actions_addchdir_np(&mut actions.0, cwd.as_ptr()) })?;
    let mut pid = 0;
    // Input buffers live through the synchronous call. CLOEXEC_DEFAULT is a
    // required Darwin primitive, never replaced by racy parent-FD enumeration.
    checked(unsafe {
        libc::posix_spawn(
            &mut pid,
            executable.as_ptr(),
            &actions.0,
            &attributes.0,
            argv.as_ptr(),
            envp.as_ptr(),
        )
    })?;
    if pid <= 0 {
        return Err(Failure::Spawn);
    }
    let mut tree = Tree::new(pid, log)?;
    if let Some(path) = record {
        super::groups::record(path, pid).map_err(|_| Failure::Spawn)?;
        tree.record = Some(path.to_owned());
        if helper.is_some() {
            super::groups::register_helper(pid).map_err(|_| Failure::Spawn)?;
        }
    }
    if unsafe { libc::kill(pid, libc::SIGCONT) } != 0 {
        return Err(Failure::Spawn);
    }
    Ok(super::Pipes {
        tree,
        input: Box::new(stdin),
        output: Box::new(stdout),
        error: Box::new(stderr),
    })
}
