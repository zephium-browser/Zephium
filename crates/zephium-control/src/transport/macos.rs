use super::*;
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    mem::{size_of, MaybeUninit},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
    },
};
use tokio::net::{UnixListener, UnixStream};
fn uid() -> u32 {
    unsafe { libc::geteuid() }
}
fn choose_address(temp: &Path, id: Identity, user: u32) -> PathBuf {
    let p = temp.join(id.identifier()).join("control.sock");
    if p.as_os_str().as_bytes().len() < 104 {
        p
    } else {
        let dir = PathBuf::from(format!("/tmp/zephium-{user}"));
        let short = dir.join(format!("{}.sock", id.identifier()));
        if short.as_os_str().as_bytes().len() < 104 {
            short
        } else {
            use sha2::{Digest, Sha256};
            dir.join(format!(
                "_{:x}.sock",
                Sha256::digest(id.identifier().as_bytes())
            ))
        }
    }
}
pub fn address(id: Identity) -> io::Result<PathBuf> {
    let mut buf = [0u8; libc::PATH_MAX as usize];
    let n = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    if n < 2 || n > buf.len() {
        return Err(untrusted());
    }
    Ok(choose_address(
        Path::new(OsStr::from_bytes(&buf[..n - 1])),
        id,
        uid(),
    ))
}
fn mode(meta: &fs::Metadata, owner: u32, want: u32) -> io::Result<()> {
    if meta.uid() != owner || meta.mode() & 0o7777 != want {
        Err(untrusted())
    } else {
        Ok(())
    }
}
pub(crate) fn directory(path: &Path, create: bool) -> io::Result<()> {
    if create {
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            r => r?,
        }
    }
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() {
        return Err(untrusted());
    }
    mode(&m, uid(), 0o700)
}
pub(crate) fn file(path: &Path, create: bool) -> io::Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(create)
        .create_new(create)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = f.metadata()?;
    if !m.is_file() || m.nlink() != 1 {
        return Err(untrusted());
    }
    mode(&m, uid(), 0o600)?;
    Ok(f)
}
pub(super) fn parent_name(pid: u32) -> Option<String> {
    let mut info = MaybeUninit::<libc::proc_bsdshortinfo>::zeroed();
    let size = size_of::<libc::proc_bsdshortinfo>() as i32;
    let read = unsafe {
        libc::proc_pidinfo(
            pid.try_into().ok()?,
            libc::PROC_PIDT_SHORTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if read != size {
        return None;
    }
    let parent: i32 = unsafe { info.assume_init() }.pbsi_ppid.try_into().ok()?;
    let mut name = [0u8; 256];
    let len = unsafe { libc::proc_name(parent, name.as_mut_ptr().cast(), name.len() as u32) };
    if len <= 0 {
        return None;
    }
    std::str::from_utf8(name.split(|byte| *byte == 0).next()?)
        .ok()
        .map(str::to_owned)
}

fn peer(stream: &UnixStream, expected: Option<&Discovery>) -> io::Result<u32> {
    // T must be the kernel ABI type for opt.
    unsafe fn option<T>(s: &UnixStream, opt: i32) -> io::Result<T> {
        let mut value = MaybeUninit::<T>::zeroed();
        let mut len = size_of::<T>() as libc::socklen_t;
        if unsafe {
            libc::getsockopt(
                s.as_raw_fd(),
                libc::SOL_LOCAL,
                opt,
                value.as_mut_ptr().cast(),
                &mut len,
            )
        } != 0
            || len as usize != size_of::<T>()
        {
            return Err(untrusted());
        }
        Ok(unsafe { value.assume_init() })
    }
    let cred: libc::xucred = unsafe { option(stream, libc::LOCAL_PEERCRED) }?;
    let pid: i32 = unsafe { option(stream, libc::LOCAL_PEERPID) }?;
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let image = if expected.is_some() {
        let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        if len <= 0 || len as usize >= buf.len() {
            return Err(untrusted());
        }
        Some(Path::new(OsStr::from_bytes(&buf[..len as usize])))
    } else {
        None
    };
    verify_peer(
        cred.cr_version == libc::XUCRED_VERSION && cred.cr_uid == uid(),
        pid.try_into().map_err(|_| untrusted())?,
        image,
        expected,
    )
}
pub struct Listener {
    socket: UnixListener,
    path: PathBuf,
    _lock: File,
}
impl Listener {
    pub async fn bind(id: Identity) -> io::Result<Self> {
        Self::bind_at(address(id)?).await
    }
    pub(crate) async fn bind_at(path: PathBuf) -> io::Result<Self> {
        let dir = path.parent().ok_or_else(untrusted)?;
        directory(dir, true)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path.with_extension("lock"))?;
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        match fs::symlink_metadata(&path) {
            Ok(m) => {
                if !m.file_type().is_socket() || m.uid() != uid() {
                    return Err(untrusted());
                }
                match UnixStream::connect(&path).await {
                    Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                        fs::remove_file(&path)?
                    }
                    Err(e) => return Err(e),
                    Ok(_) => return Err(io::ErrorKind::AddrInUse.into()),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let socket = UnixListener::bind(&path)?;
        let listener = Self {
            socket,
            path,
            _lock: lock,
        };
        fs::set_permissions(&listener.path, fs::Permissions::from_mode(0o600))?;
        Ok(listener)
    }
    pub fn endpoint(&self) -> &Path {
        &self.path
    }
    pub async fn accept(&mut self) -> io::Result<(BoxStream, u32)> {
        let (stream, _) = self.socket.accept().await?;
        let pid = peer(&stream, None)?;
        Ok((Box::new(stream), pid))
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
pub(super) async fn connect(d: &Discovery) -> io::Result<BoxStream> {
    directory(d.endpoint.parent().ok_or_else(untrusted)?, false)?;
    let m = fs::symlink_metadata(&d.endpoint)?;
    if !m.file_type().is_socket() {
        return Err(untrusted());
    }
    mode(&m, uid(), 0o600)?;
    let s = UnixStream::connect(&d.endpoint).await?;
    peer(&s, Some(d))?;
    Ok(Box::new(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    #[test]
    fn directory_owner_modes_symlinks_and_fallback() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("endpoint");
        directory(&dir, true).unwrap();
        let m = fs::metadata(&dir).unwrap();
        assert!(mode(&m, uid().wrapping_add(1), 0o700).is_err());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(directory(&dir, false).is_err());
        let link = temp.path().join("link");
        symlink(dir, &link).unwrap();
        assert!(directory(&link, true).is_err());
        assert_eq!(
            choose_address(Path::new(&"x".repeat(105)), Identity::DEV, 42),
            Path::new("/tmp/zephium-42/app.zephium.two-dev.sock")
        );
    }
    #[test]
    fn long_custom_identities_have_distinct_bounded_socket_paths() {
        let long = "q".repeat(240);
        let address = |suffix| {
            choose_address(
                Path::new("/tmp"),
                Identity::parse(&format!("{long}.{suffix}")).unwrap(),
                42,
            )
        };
        assert_ne!(address("a"), address("b"));
        assert!(address("a").as_os_str().len() < 104);
    }
    #[tokio::test]
    async fn verifies_live_peers_and_reclaims_only_owned_dead_sockets() {
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let dir = temp.path().join("endpoint");
        directory(&dir, true).unwrap();
        let path = dir.join("control.sock");
        fs::write(&path, b"keep me").unwrap();
        assert!(Listener::bind_at(path.clone()).await.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"keep me");
        fs::remove_file(&path).unwrap();
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        let mut listener = Listener::bind_at(path.clone()).await.unwrap();
        assert!(Listener::bind_at(path.clone()).await.is_err());
        let d = Discovery {
            protocol: crate::wire::PROTOCOL,
            endpoint: path.clone(),
            pid: std::process::id(),
            exe: std::env::current_exe().unwrap().canonicalize().unwrap(),
            app_version: "1".into(),
            profiles: vec![],
        };
        let (client, server) = tokio::join!(connect(&d), listener.accept());
        assert!(client.is_ok());
        assert_eq!(server.unwrap().1, d.pid);
        let mut wrong = d;
        wrong.exe = PathBuf::from("/bin/sh");
        let (client, _) = tokio::join!(connect(&wrong), listener.accept());
        assert!(client.is_err());
        drop(listener);
        assert!(!path.exists());
    }
}

#[cfg(test)]
#[tokio::test]
async fn kernel_credentials_on_connected_socket_pair() {
    let (a, b) = UnixStream::pair().unwrap();
    let d = Discovery {
        protocol: crate::wire::PROTOCOL,
        endpoint: PathBuf::new(),
        pid: std::process::id(),
        exe: std::env::current_exe().unwrap().canonicalize().unwrap(),
        app_version: "test".into(),
        profiles: vec![],
    };
    assert_eq!(peer(&a, None).unwrap(), d.pid);
    assert_eq!(peer(&b, Some(&d)).unwrap(), d.pid);
    let mut other = d;
    other.exe = PathBuf::from("/bin/sh");
    assert!(peer(&b, Some(&other)).is_err());
}
