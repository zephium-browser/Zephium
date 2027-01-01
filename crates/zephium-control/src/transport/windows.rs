use super::*;
use sha2::{Digest, Sha256};
use std::{
    ffi::{c_void, OsStr},
    fs::File,
    mem::{size_of, zeroed},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    pin::Pin,
    ptr::{null, null_mut},
    task::{Context, Poll},
};
use tokio::{
    io::ReadBuf,
    net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions},
    sync::mpsc,
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::{Pipes::*, Threading::*},
};

pub(super) fn parent_name(pid: u32) -> Option<String> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return None;
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let find = |id| {
        let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let handle = snapshot.as_raw_handle();
        let mut more = unsafe { Process32FirstW(handle, &mut entry) };
        while more != 0 {
            if entry.th32ProcessID == id {
                return Some(entry);
            }
            more = unsafe { Process32NextW(handle, &mut entry) };
        }
        None
    };
    let parent = find(find(pid)?.th32ParentProcessID)?;
    let name = parent.szExeFile.split(|unit| *unit == 0).next()?;
    String::from_utf16(name).ok()
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}
fn sid_text(sid: PSID) -> io::Result<String> {
    let mut ptr = null_mut();
    check(unsafe { ConvertSidToStringSidW(sid, &mut ptr) })?;
    let _guard = Local(ptr.cast());
    let len = (0..256)
        .find(|&n| unsafe { *ptr.add(n) == 0 })
        .ok_or_else(untrusted)?;
    String::from_utf16(unsafe { std::slice::from_raw_parts(ptr, len) }).map_err(|_| untrusted())
}
fn user(process: HANDLE) -> io::Result<String> {
    let mut token = null_mut();
    check(unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) })?;
    let _guard = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut len = 0;
    unsafe { GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len) };
    if !(size_of::<TOKEN_USER>()..=65536).contains(&(len as usize)) {
        return Err(untrusted());
    }
    let mut buf = vec![0usize; (len as usize).div_ceil(size_of::<usize>())];
    check(unsafe {
        GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len)
    })?;
    sid_text(unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid })
}
fn own_sid() -> io::Result<String> {
    user(unsafe { GetCurrentProcess() })
}
fn wide(s: &OsStr) -> io::Result<Vec<u16>> {
    let mut v: Vec<_> = s.encode_wide().collect();
    if v.contains(&0) {
        return Err(untrusted());
    }
    v.push(0);
    Ok(v)
}
fn security<T>(f: impl FnOnce(&mut SECURITY_ATTRIBUTES) -> io::Result<T>) -> io::Result<T> {
    let sid = own_sid()?;
    let sddl = wide(format!("O:{sid}D:P(A;;GA;;;{sid})").as_ref())?;
    let mut desc = null_mut();
    check(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut desc,
            null_mut(),
        )
    })?;
    let _guard = Local(desc);
    f(&mut SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: desc,
        bInheritHandle: 0,
    })
}
fn verify_file(f: &File, dir: bool) -> io::Result<()> {
    let handle = f.as_raw_handle();
    let mut info = unsafe { zeroed() };
    check(unsafe { GetFileInformationByHandle(handle, &mut info) })?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != dir
        || (!dir && info.nNumberOfLinks != 1)
    {
        return Err(untrusted());
    }
    let (mut owner, mut acl, mut sd) = (null_mut(), null_mut(), null_mut());
    if unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut sd,
        )
    } != 0
    {
        return Err(untrusted());
    }
    let _guard = Local(sd);
    let (mut control, mut revision) = (0, 0);
    check(unsafe { GetSecurityDescriptorControl(sd, &mut control, &mut revision) })?;
    if control & SE_DACL_PROTECTED == 0
        || acl.is_null()
        || owner.is_null()
        || unsafe { (*acl).AceCount } != 1
        || sid_text(owner)? != own_sid()?
    {
        return Err(untrusted());
    }
    let mut ace = null_mut();
    check(unsafe { GetAce(acl, 0, &mut ace) })?;
    let header = unsafe { &*ace.cast::<ACE_HEADER>() };
    if header.AceType != 0
        || header.AceFlags != 0
        || usize::from(header.AceSize) < size_of::<ACCESS_ALLOWED_ACE>()
    {
        return Err(untrusted());
    }
    let entry = ace.cast::<ACCESS_ALLOWED_ACE>();
    let sid = unsafe { (&raw mut (*entry).SidStart).cast() };
    if unsafe { EqualSid(owner, sid) } == 0 {
        return Err(untrusted());
    }
    Ok(())
}
fn open(path: &Path, dir: bool, create: bool) -> io::Result<File> {
    let path = wide(path.as_os_str())?;
    let open_with = |sa: *const SECURITY_ATTRIBUTES| {
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | if create { GENERIC_WRITE } else { 0 },
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                sa,
                if create { CREATE_NEW } else { OPEN_EXISTING },
                FILE_FLAG_OPEN_REPARSE_POINT | if dir { FILE_FLAG_BACKUP_SEMANTICS } else { 0 },
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { File::from_raw_handle(handle) })
    };
    let f = if create {
        security(|sa| open_with(sa))?
    } else {
        open_with(null())?
    };
    verify_file(&f, dir)?;
    Ok(f)
}
pub(crate) fn file(path: &Path, create: bool) -> io::Result<File> {
    open(path, false, create)
}
pub(crate) fn directory(path: &Path, create: bool) -> io::Result<()> {
    if create {
        let w = wide(path.as_os_str())?;
        match security(|sa| check(unsafe { CreateDirectoryW(w.as_ptr(), sa) })) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            r => r?,
        }
    }
    open(path, true, false).map(drop)
}
pub fn address(id: Identity) -> io::Result<PathBuf> {
    let hash = Sha256::digest(own_sid()?.as_bytes());
    let name = if id.identifier().len() > 200 {
        format!("_{:x}", Sha256::digest(id.identifier().as_bytes()))
    } else {
        id.identifier().to_owned()
    };
    Ok(format!(
        r"\\.\pipe\{}.control.{:02x}{:02x}{:02x}{:02x}",
        name, hash[0], hash[1], hash[2], hash[3]
    )
    .into())
}
fn peer(pipe: HANDLE, expected: Option<&Discovery>) -> io::Result<u32> {
    let mut pid = 0;
    check(unsafe {
        if expected.is_some() {
            GetNamedPipeServerProcessId(pipe, &mut pid)
        } else {
            GetNamedPipeClientProcessId(pipe, &mut pid)
        }
    })?;
    let proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc.is_null() {
        return Err(untrusted());
    }
    let _guard = unsafe { OwnedHandle::from_raw_handle(proc) };
    let image = if expected.is_some() {
        let mut buf = vec![0u16; 32768];
        let mut n = buf.len() as u32;
        check(unsafe { QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut n) })?;
        Some(PathBuf::from(std::ffi::OsString::from_wide(
            &buf[..n as usize],
        )))
    } else {
        None
    };
    verify_peer(user(proc)? == own_sid()?, pid, image.as_deref(), expected)
}
fn instance(path: &Path, first: bool) -> io::Result<NamedPipeServer> {
    security(|sa| unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .max_instances(32)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(path, (sa as *mut SECURITY_ATTRIBUTES).cast())
    })
}
pub struct Listener {
    path: PathBuf,
    waiting: Option<NamedPipeServer>,
    count: usize,
    tx: mpsc::Sender<NamedPipeServer>,
    rx: mpsc::Receiver<NamedPipeServer>,
}
impl Listener {
    pub async fn bind(id: Identity) -> io::Result<Self> {
        Self::bind_path(address(id)?)
    }
    pub(crate) fn bind_path(path: PathBuf) -> io::Result<Self> {
        let first = instance(&path, true)?;
        let (tx, rx) = mpsc::channel(32);
        Ok(Self {
            path,
            waiting: Some(first),
            count: 1,
            tx,
            rx,
        })
    }
    pub fn endpoint(&self) -> &Path {
        &self.path
    }
    /// Dropping the server cancels its overlapped accept, but the I/O driver
    /// holds the handle through completion. Only a listener we actually owned
    /// can wait for release. Never probe by creating or connecting to a pipe.
    pub async fn close(self) -> io::Result<()> {
        use std::time::Duration;
        let path = wide(self.path.as_os_str())?;
        drop(self);
        tokio::time::timeout(Duration::from_secs(5), async {
            // SAFETY: path is a live NUL-terminated pipe name.
            while unsafe { GetFileAttributesW(path.as_ptr()) } != INVALID_FILE_ATTRIBUTES {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(error)
            }
        })
        .await?
    }
    pub async fn accept(&mut self) -> io::Result<(BoxStream, u32)> {
        if self.waiting.is_none() {
            if self.count == 32 {
                drop(self.rx.recv().await.ok_or_else(untrusted)?);
                self.count -= 1;
            }
            // Keep an instance alive until the replacement owns the pipe name.
            while self.count > 1 {
                let Ok(retired) = self.rx.try_recv() else {
                    break;
                };
                drop(retired);
                self.count -= 1;
            }
            let fresh = async {
                loop {
                    match instance(&self.path, false) {
                        // An overlapped completion can briefly retain a retired kernel handle.
                        Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                        }
                        result => return result,
                    }
                }
            };
            self.waiting =
                Some(tokio::time::timeout(std::time::Duration::from_secs(5), fresh).await??);
            self.count += 1;
            while let Ok(retired) = self.rx.try_recv() {
                drop(retired);
                self.count -= 1;
            }
        }
        let waiting = self.waiting.as_ref().unwrap();
        let connected = loop {
            tokio::select! {
                retired = self.rx.recv(), if self.count > 1 => {
                    drop(retired.ok_or_else(untrusted)?);
                    self.count -= 1;
                }
                result = waiting.connect() => break result,
            }
        };
        if let Err(error) = connected {
            if error.raw_os_error() == Some(ERROR_NO_DATA as i32) {
                drop(Connection {
                    inner: self.waiting.take(),
                    tx: self.tx.clone(),
                });
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            return Err(error);
        }
        let stream = Connection {
            inner: self.waiting.take(),
            tx: self.tx.clone(),
        };
        let pid = peer(stream.pipe().as_raw_handle(), None).map_err(|_| untrusted())?;
        Ok((Box::new(stream), pid))
    }
}
struct Connection {
    inner: Option<NamedPipeServer>,
    tx: mpsc::Sender<NamedPipeServer>,
}
impl Connection {
    fn pipe(&self) -> &NamedPipeServer {
        self.inner.as_ref().unwrap()
    }
    fn pinned(&mut self) -> Pin<&mut NamedPipeServer> {
        Pin::new(self.inner.as_mut().unwrap())
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(s) = self.inner.take() {
            let _ = s.disconnect();
            let _ = self.tx.try_send(s);
        }
    }
}
impl AsyncRead for Connection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        b: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.pinned().poll_read(cx, b)
    }
}
impl AsyncWrite for Connection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        b: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.pinned().poll_write(cx, b)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.pinned().poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.pinned().poll_shutdown(cx)
    }
}
pub(super) async fn connect(d: &Discovery) -> io::Result<BoxStream> {
    let open = || {
        ClientOptions::new()
            .security_qos_flags(SECURITY_IDENTIFICATION | SECURITY_SQOS_PRESENT)
            .open(&d.endpoint)
    };
    let s = match open() {
        Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
            let name = wide(d.endpoint.as_os_str())?;
            let available = tokio::task::spawn_blocking(move || unsafe {
                WaitNamedPipeW(name.as_ptr(), 5000) != 0
            })
            .await
            .map_err(io::Error::other)?;
            if !available {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            open().map_err(|e| {
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) {
                    io::ErrorKind::WouldBlock.into()
                } else {
                    e
                }
            })?
        }
        result => result?,
    };
    peer(s.as_raw_handle(), Some(d)).map_err(|_| untrusted())?;
    Ok(Box::new(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn closing_a_pending_accept_releases_the_first_instance() {
        let path = PathBuf::from(format!(r"\\.\pipe\zephium-test-{}", ulid::Ulid::new()));
        let mut listener = Listener::bind_path(path.clone()).unwrap();
        assert!(futures_util::poll!(Box::pin(listener.accept())).is_pending());
        listener.close().await.unwrap();
        let _next = Listener::bind_path(path).unwrap();
    }

    #[tokio::test]
    async fn successor_has_fresh_input_after_partial_read() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let path = PathBuf::from(format!(r"\\.\pipe\zephium-test-{}", ulid::Ulid::new()));
        let mut listener = Listener::bind_path(path.clone()).unwrap();
        let discovery = Discovery {
            protocol: crate::wire::PROTOCOL,
            endpoint: path,
            pid: std::process::id(),
            exe: std::env::current_exe().unwrap().canonicalize().unwrap(),
            app_version: "test".into(),
            profiles: vec![],
        };
        let (accepted, client) = tokio::join!(listener.accept(), connect(&discovery));
        let (mut first, _) = accepted.unwrap();
        let mut client = client.unwrap();
        client.write_all(b"first client input").await.unwrap();
        assert_eq!(first.read_u8().await.unwrap(), b'f');
        drop(client);
        drop(first);
        let (accepted, client) = tokio::join!(listener.accept(), connect(&discovery));
        let (mut second, _) = accepted.unwrap();
        let mut client = client.unwrap();
        client.write_all(b"second").await.unwrap();
        let mut buf = [0; 6];
        second.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"second");
    }
    #[tokio::test]
    async fn local_pipe_proves_both_peers_and_exclusive_first_instance() {
        let path = PathBuf::from(format!(r"\\.\pipe\zephium-test-{}", ulid::Ulid::new()));
        let server = instance(&path, true).unwrap();
        assert!(instance(&path, true).is_err());
        let mut d = Discovery {
            protocol: crate::wire::PROTOCOL,
            endpoint: path.clone(),
            pid: std::process::id(),
            exe: std::env::current_exe().unwrap().canonicalize().unwrap(),
            app_version: "test".into(),
            profiles: vec![],
        };
        let (client, accepted) = tokio::join!(connect(&d), server.connect());
        accepted.unwrap();
        assert_eq!(peer(server.as_raw_handle(), None).unwrap(), d.pid);
        drop(client.unwrap());
        server.disconnect().unwrap();
        d.exe = PathBuf::from(r"C:\does-not-exist.exe");
        let (client, accepted) = tokio::join!(connect(&d), server.connect());
        accepted.unwrap();
        assert!(client.is_err());
    }
}
