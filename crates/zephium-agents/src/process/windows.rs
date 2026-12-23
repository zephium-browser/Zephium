use crate::Failure;
use ::windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::{
            SetHandleInformation, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0,
        },
        Security::SECURITY_ATTRIBUTES,
        System::{
            JobObjects::{
                CreateJobObjectW, JobObjectBasicAccountingInformation,
                JobObjectExtendedLimitInformation, QueryInformationJobObject,
                SetInformationJobObject, TerminateJobObject,
                JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            },
            Pipes::CreatePipe,
            Threading::*,
        },
    },
};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    mem::{size_of, size_of_val},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::ExitStatusExt,
    },
    process::ExitStatus,
};

fn handle(h: &OwnedHandle) -> HANDLE {
    HANDLE(h.as_raw_handle())
}
fn wide(value: &OsStr) -> Result<Vec<u16>, Failure> {
    let mut result: Vec<_> = value.encode_wide().collect();
    if result.contains(&0) {
        return Err(Failure::Spawn);
    }
    result.push(0);
    Ok(result)
}

fn pipe() -> Result<(OwnedHandle, OwnedHandle), Failure> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        bInheritHandle: true.into(),
        ..Default::default()
    };
    let mut read = HANDLE::default();
    let mut write = HANDLE::default();
    // SAFETY: pointers refer to live output handles and attributes.
    unsafe {
        CreatePipe(&mut read, &mut write, Some(&attributes), 8192).map_err(|_| Failure::Spawn)?;
        Ok((
            OwnedHandle::from_raw_handle(read.0),
            OwnedHandle::from_raw_handle(write.0),
        ))
    }
}

struct Attributes {
    _storage: Vec<usize>,
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
}
impl Attributes {
    fn new(count: u32) -> Result<Self, Failure> {
        let mut bytes = 0;
        // SAFETY: the first call asks only for the required allocation size.
        unsafe {
            let _ = InitializeProcThreadAttributeList(None, count, None, &mut bytes);
        }
        if bytes == 0 || bytes > 64 * 1024 {
            return Err(Failure::Spawn);
        }
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
        // SAFETY: stable, aligned backing allocation is at least `bytes` long.
        unsafe { InitializeProcThreadAttributeList(Some(list), count, None, &mut bytes) }
            .map_err(|_| Failure::Spawn)?;
        Ok(Self {
            _storage: storage,
            list,
        })
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: initialized list remains backed by `_storage` until after drop.
        unsafe {
            DeleteProcThreadAttributeList(self.list);
        }
    }
}

fn command_line(program: &OsStr, arguments: &[OsString]) -> Result<Vec<u16>, Failure> {
    let mut line = Vec::new();
    for value in std::iter::once(program).chain(arguments.iter().map(OsString::as_os_str)) {
        if !line.is_empty() {
            line.push(b' ' as u16);
        }
        line.push(b'"' as u16);
        let mut slashes = 0;
        for unit in value.encode_wide() {
            if unit == 0 {
                return Err(Failure::Spawn);
            }
            if unit == b'\\' as u16 {
                slashes += 1;
                continue;
            }
            line.extend(std::iter::repeat_n(
                b'\\' as u16,
                if unit == b'"' as u16 {
                    slashes * 2 + 1
                } else {
                    slashes
                },
            ));
            slashes = 0;
            line.push(unit);
        }
        line.extend(std::iter::repeat_n(b'\\' as u16, slashes * 2));
        line.push(b'"' as u16);
    }
    if line.len() >= 32767 {
        return Err(Failure::Spawn);
    }
    line.push(0);
    Ok(line)
}
struct Input(tokio::net::windows::named_pipe::NamedPipeClient);
fn stdin_pipe() -> Result<(OwnedHandle, Input), Failure> {
    use ::windows::Win32::{
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
        System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
    };
    let name = format!(r"\\.\pipe\zephium-stdin-{}", uuid::Uuid::new_v4());
    let wide_name = wide(OsStr::new(&name))?;
    let server = unsafe {
        CreateNamedPipeW(
            PCWSTR(wide_name.as_ptr()),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            8192,
            0,
            None,
        )
    };
    if server.is_invalid() {
        return Err(Failure::Spawn);
    }
    let stdin = unsafe { OwnedHandle::from_raw_handle(server.0) };
    let input = tokio::net::windows::named_pipe::ClientOptions::new()
        .read(false)
        .write(true)
        .open(name)
        .map_err(|_| Failure::Spawn)?;
    unsafe { SetHandleInformation(server, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
        .map_err(|_| Failure::Spawn)?;
    Ok((stdin, Input(input)))
}
impl tokio::io::AsyncWrite for Input {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        bytes: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.0).poll_write(cx, &bytes[..bytes.len().min(16 * 1024)])
    }
    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.0).poll_flush(cx)
    }
    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.0).poll_shutdown(cx)
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        // Mio otherwise keeps an outstanding overlapped write alive after drop.
        unsafe {
            let _ = ::windows::Win32::System::IO::CancelIoEx(HANDLE(self.0.as_raw_handle()), None);
        }
    }
}
pub(super) struct Tree {
    job: std::sync::Arc<OwnedHandle>,
    exit: tokio::sync::oneshot::Receiver<Result<ExitStatus, Failure>>,
}
fn job_object() -> Result<OwnedHandle, Failure> {
    let raw_job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(|_| Failure::Spawn)?;
    let job = unsafe { OwnedHandle::from_raw_handle(raw_job.0) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        SetInformationJobObject(
            raw_job,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of_val(&limits) as u32,
        )
    }
    .map_err(|_| Failure::Spawn)?;
    Ok(job)
}
impl Tree {
    pub(super) fn terminal(
        mut child: Box<dyn portable_pty::Child + Send + Sync>,
    ) -> Result<Self, Failure> {
        use ::windows::Win32::System::JobObjects::AssignProcessToJobObject;
        let job = job_object().and_then(|job| {
            let process = child.as_raw_handle().ok_or(Failure::Spawn)?;
            unsafe { AssignProcessToJobObject(handle(&job), HANDLE(process)) }
                .map_err(|_| Failure::Spawn)?;
            Ok(job)
        });
        let Ok(job) = job else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::Spawn);
        };
        let (done, exit) = tokio::sync::oneshot::channel();
        std::thread::Builder::new()
            .name("terminal-exit".into())
            .spawn(move || {
                let _ = done.send(
                    child
                        .wait()
                        .map(|s| ExitStatus::from_raw(s.exit_code()))
                        .map_err(|_| Failure::Spawn),
                );
            })
            .map_err(|_| Failure::Spawn)?;
        Ok(Self {
            job: std::sync::Arc::new(job),
            exit,
        })
    }

    pub(super) fn listeners(&self) -> super::Listeners {
        super::Listeners {
            job: std::sync::Arc::downgrade(&self.job),
        }
    }
    pub(super) async fn exited(&mut self) -> Result<ExitStatus, Failure> {
        (&mut self.exit).await.map_err(|_| Failure::Spawn)?
    }
    pub(super) async fn stop(mut self) {
        let _ = tokio::time::timeout(super::GRACE, async {
            while running(&self.job) {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await;
        unsafe {
            let _ = TerminateJobObject(handle(&self.job), 1);
        }
        let _ = self.exited().await;
    }
}
/// Whether anything of the job still runs. If it cannot be asked, it does.
fn running(job: &OwnedHandle) -> bool {
    let mut now = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    let asked = unsafe {
        QueryInformationJobObject(
            Some(handle(job)),
            JobObjectBasicAccountingInformation,
            (&raw mut now).cast(),
            size_of_val(&now) as u32,
            None,
        )
    };
    asked.is_err() || now.ActiveProcesses > 0
}
pub(super) fn spawn(spec: &super::Command) -> Result<super::Pipes, Failure> {
    use std::path::{Component, Prefix};
    let cwd = spec
        .cwd
        .canonicalize()
        .map_err(|_| Failure::FolderMissing)?;
    if !matches!(cwd.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
        || !super::exe(&spec.program)
    {
        return Err(Failure::Spawn);
    }
    let cwd = wide(cwd.as_os_str())?;
    let program = wide(spec.program.as_os_str())?;
    let mut line = command_line(spec.program.as_os_str(), &spec.args)?;
    let mut environment = vec![];
    let mut pairs = spec.env.clone();
    pairs.sort_by_cached_key(|(k, _)| k.to_string_lossy().to_uppercase());
    for (mut key, value) in pairs {
        key.push("=");
        key.push(value);
        environment.extend(wide(&key)?);
    }
    environment.push(0u16);
    let job = job_object()?;
    let raw_job = handle(&job);
    let (stdin, input) = stdin_pipe()?;
    let (out, stdout) = pipe()?;
    let (err, stderr) = pipe()?;
    for h in [&out, &err] {
        unsafe { SetHandleInformation(handle(h), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) }
            .map_err(|_| Failure::Spawn)?;
    }
    let attrs = Attributes::new(2)?;
    let inherited = [handle(&stdin), handle(&stdout), handle(&stderr)];
    let assigned = [raw_job];
    for (key, values) in [
        (PROC_THREAD_ATTRIBUTE_HANDLE_LIST, inherited.as_slice()),
        (PROC_THREAD_ATTRIBUTE_JOB_LIST, assigned.as_slice()),
    ] {
        unsafe {
            UpdateProcThreadAttribute(
                attrs.list,
                0,
                key as usize,
                Some(values.as_ptr().cast()),
                size_of_val(values),
                None,
                None,
            )
        }
        .map_err(|_| Failure::Spawn)?;
    }
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = inherited[0];
    startup.StartupInfo.hStdOutput = inherited[1];
    startup.StartupInfo.hStdError = inherited[2];
    startup.lpAttributeList = attrs.list;
    let mut info = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            PCWSTR(program.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_SUSPENDED
                | CREATE_NO_WINDOW
                | CREATE_UNICODE_ENVIRONMENT
                | EXTENDED_STARTUPINFO_PRESENT,
            Some(environment.as_ptr().cast()),
            PCWSTR(cwd.as_ptr()),
            &startup.StartupInfo,
            &mut info,
        )
    }
    .map_err(|_| Failure::Spawn)?;
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) };
    let thread = unsafe { OwnedHandle::from_raw_handle(info.hThread.0) };
    if unsafe { ResumeThread(handle(&thread)) } != 1 {
        return Err(Failure::Spawn);
    }
    let log = spec.log;
    let (tx, exit) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("agent-exit".into())
        .spawn(move || {
            let mut code = 0;
            let res = unsafe { WaitForSingleObject(handle(&process), INFINITE) } == WAIT_OBJECT_0
                && unsafe { GetExitCodeProcess(handle(&process), &mut code) }.is_ok();
            let _ = tx.send(if res {
                let status = ExitStatus::from_raw(code);
                if let Some(log) = log {
                    log.exit(status);
                }
                Ok(status)
            } else {
                Err(Failure::Spawn)
            });
        })
        .map_err(|_| Failure::Spawn)?;
    let pipe = |h| tokio::fs::File::from_std(File::from(h));
    Ok(super::Pipes {
        tree: Tree {
            job: std::sync::Arc::new(job),
            exit,
        },
        input: Box::new(input),
        output: Box::new(pipe(out)),
        error: Box::new(pipe(err)),
    })
}
