use super::*;
use std::io::{Read, Write};

pub(super) fn regular(path: &Path) -> Result<File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
        if path.canonicalize()? != path {
            return Err(Error::Unsafe(path.into()));
        }
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || link(&meta) {
        return Err(Error::Unsafe(path.into()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o6000 != 0 {
            return Err(Error::Unsafe(path.into()));
        }
    }
    Ok(file)
}

pub(super) fn link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    m.is_symlink()
}

pub(super) fn check_dir(path: &Path) -> Result<()> {
    let m = path.symlink_metadata()?;
    if !m.is_dir() || link(&m) || path.canonicalize()? != path {
        return Err(Error::Unsafe(path.into()));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn available(path: &Path) -> Result<u64> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let name = CString::new(path.as_os_str().as_bytes()).map_err(|_| Error::Invalid)?;
    let mut stat = std::mem::MaybeUninit::uninit();
    // statfs fills the result on success.
    unsafe {
        if libc::statfs(name.as_ptr(), stat.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error().into());
        }
        let stat = stat.assume_init();
        if stat.f_flags & libc::MNT_LOCAL as u32 == 0 {
            return Err(Error::Invalid);
        }
        Ok(stat.f_bavail.saturating_mul(stat.f_bsize.into()))
    }
}

#[cfg(windows)]
pub(super) fn available(path: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDiskFreeSpaceExW};
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // The string is terminated and both buffers live through the call.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(name.as_ptr()), Some(&mut free), None, None) }.map_err(
        |e| {
            // GetDiskFreeSpaceExW reports a Win32 error wrapped in an HRESULT.
            Error::storage(
                "check free space",
                io::Error::from_raw_os_error(e.code().0 & 0xffff),
            )
        },
    )?;
    Ok(free)
}

#[cfg(target_os = "macos")]
fn clone_blocks(input: &File, to: &Path) -> bool {
    use std::{
        ffi::CString,
        os::{fd::AsRawFd, unix::ffi::OsStrExt},
    };
    let Ok(name) = CString::new(to.as_os_str().as_bytes()) else {
        return false;
    };
    // The open source can't be redirected by a renamed link. The destination is private.
    unsafe { libc::fclonefileat(input.as_raw_fd(), libc::AT_FDCWD, name.as_ptr(), 0) == 0 }
}

#[cfg(windows)]
fn clone_blocks(input: &File, to: &Path) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        System::{
            Ioctl::{DUPLICATE_EXTENTS_DATA, FSCTL_DUPLICATE_EXTENTS_TO_FILE},
            IO::DeviceIoControl,
        },
    };
    let Ok(out) = File::create_new(to) else {
        return false;
    };
    let len = input.metadata().map_or(0, |m| m.len());
    let mut written = 0;
    let data = DUPLICATE_EXTENTS_DATA {
        FileHandle: HANDLE(input.as_raw_handle()),
        ByteCount: len as i64,
        ..Default::default()
    };
    // Synchronous request with two live handles. Unsupported volumes and unaligned
    // ranges refuse it without changing the source.
    let ok = len > 0
        && out.set_len(len).is_ok()
        && unsafe {
            DeviceIoControl(
                HANDLE(out.as_raw_handle()),
                FSCTL_DUPLICATE_EXTENTS_TO_FILE,
                Some((&raw const data).cast()),
                size_of_val(&data) as u32,
                None,
                0,
                Some(&mut written),
                None,
            )
            .is_ok()
        };
    drop(out);
    if !ok {
        let _ = fs::remove_file(to);
    }
    ok
}

pub(super) fn duplicate(
    from: &Path,
    to: &Path,
    omit_on_fallback: bool,
    mut tick: impl FnMut() -> Result<()>,
) -> Result<Option<bool>> {
    let mut input = regular(from)?;
    let meta = input.metadata()?;
    if clone_blocks(&input, to) {
        return Ok(Some(true));
    }
    if omit_on_fallback {
        return Ok(None);
    }
    room(available(to.parent().ok_or(Error::Invalid)?)?, meta.len())?;
    let mut out = File::create_new(to)?;
    let mut buf = [0; 65536];
    let mut left = meta.len();
    while left > 0 {
        tick()?;
        let n = buf.len().min(left as usize);
        input.read_exact(&mut buf[..n])?;
        out.write_all(&buf[..n])?;
        left -= n as u64;
    }
    out.set_permissions(meta.permissions())?;
    Ok(Some(false))
}

pub(super) fn sync_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(windows)]
    let _ = path;
    Ok(())
}

/// Resolve a destination once. On Darwin all writes are relative to the open
/// directory. Windows pins each component against rename for the operation.
pub(super) struct Parent {
    #[cfg(target_os = "macos")]
    fd: File,
    #[cfg(windows)]
    path: PathBuf,
    #[cfg(windows)]
    _pins: Vec<File>,
}

#[cfg(target_os = "macos")]
mod darwin {
    use super::*;
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::OpenOptionsExt,
        },
    };

    fn name(component: &str) -> Result<CString> {
        if component.is_empty() || component.contains('/') || matches!(component, "." | "..") {
            return Err(Error::Invalid);
        }
        CString::new(component).map_err(|_| Error::Invalid)
    }
    fn checked(code: i32) -> Result<()> {
        if code < 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    }
    impl Parent {
        pub fn open(path: &Path) -> Result<Self> {
            let fd = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY)
                .open(path)?;
            Ok(Self { fd })
        }
        pub fn allow_owner(&self) -> Result<()> {
            use std::os::unix::fs::PermissionsExt;
            let mode = self.fd.metadata()?.permissions().mode();
            self.fd
                .set_permissions(fs::Permissions::from_mode((mode & 0o777) | 0o700))?;
            Ok(())
        }
        pub fn create(&self, leaf: &str) -> Result<File> {
            let leaf = name(leaf)?;
            // A new file below the pinned parent. The returned descriptor has one owner.
            let fd = unsafe {
                libc::openat(
                    self.fd.as_raw_fd(),
                    leaf.as_ptr(),
                    libc::O_CREAT | libc::O_EXCL | libc::O_RDWR | libc::O_CLOEXEC,
                    0o600 as libc::c_int,
                )
            };
            checked(fd)?;
            Ok(unsafe { File::from_raw_fd(fd) })
        }
        pub fn mkdir(&self, leaf: &str) -> Result<()> {
            let leaf = name(leaf)?;
            // All names in this block are single, terminated components.
            checked(unsafe { libc::mkdirat(self.fd.as_raw_fd(), leaf.as_ptr(), 0o755) })?;
            self.sync()
        }
        pub fn remove(&self, leaf: &str, directory: bool) -> Result<()> {
            let leaf = name(leaf)?;
            let flags = if directory { libc::AT_REMOVEDIR } else { 0 };
            checked(unsafe { libc::unlinkat(self.fd.as_raw_fd(), leaf.as_ptr(), flags) })
        }
        pub fn publish(&self, temp: &str, dest: &str, replace: bool) -> Result<()> {
            let (temp, dest) = (name(temp)?, name(dest)?);
            let fd = self.fd.as_raw_fd();
            let flags = if replace { 0 } else { libc::RENAME_EXCL };
            checked(unsafe { libc::renameatx_np(fd, temp.as_ptr(), fd, dest.as_ptr(), flags) })
        }
        pub fn sync(&self) -> Result<()> {
            Ok(self.fd.sync_all()?)
        }
    }
}

#[cfg(windows)]
impl Parent {
    pub fn open(path: &Path) -> Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            FILE_SHARE_WRITE,
        };
        let mut pins = Vec::new();
        for here in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
            let pin = fs::OpenOptions::new()
                .access_mode(0)
                .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
                .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
                .open(here)?;
            if link(&pin.metadata()?) {
                return Err(Error::Unsafe(here.into()));
            }
            pins.push(pin);
        }
        Ok(Self {
            path: path.to_owned(),
            _pins: pins,
        })
    }
    pub fn create(&self, name: &str) -> Result<File> {
        Ok(File::create_new(self.path.join(name))?)
    }
    pub fn mkdir(&self, name: &str) -> Result<()> {
        Ok(fs::create_dir(self.path.join(name))?)
    }
    pub fn remove(&self, name: &str, directory: bool) -> Result<()> {
        if directory {
            fs::remove_dir(self.path.join(name))?
        } else {
            fs::remove_file(self.path.join(name))?
        }
        Ok(())
    }
    pub fn publish(&self, temp: &str, dest: &str, replace: bool) -> Result<()> {
        move_file(&self.path.join(temp), &self.path.join(dest), replace)
    }
    pub fn sync(&self) -> Result<()> {
        sync_dir(&self.path)
    }
}

#[cfg(windows)]
fn move_file(from: &Path, to: &Path, replace: bool) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        },
    };
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (a, b) = (wide(from), wide(to));
    let mut flags = MOVEFILE_WRITE_THROUGH;
    if replace {
        flags |= MOVEFILE_REPLACE_EXISTING;
    }
    // Both paths are terminated, live and on the same volume.
    unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), flags) }
        .map_err(|_| io::Error::last_os_error())?;
    Ok(())
}

pub(super) fn publish(from: &Path, to: &Path) -> Result<()> {
    #[cfg(windows)]
    move_file(from, to, false).map_err(|e| Error::storage("publish copy", e))?;
    #[cfg(unix)]
    fs::rename(from, to)?;
    sync_dir(to.parent().ok_or(Error::Invalid)?)
}

/// A single, atomic APFS operation. Never publish a bulk clone until its
/// contents have been checked again in the private directory.
#[cfg(target_os = "macos")]
pub(super) fn clone_dir(from: &Path, to: &Path) -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY)
        .open(from)
        .is_ok_and(|dir| clone_blocks(&dir, to))
}

/// Charge only the extents the filesystem says would be freed by removal.
/// A missing answer is different from zero (all data shared).
#[cfg(target_os = "macos")]
pub(super) fn private_bytes(file: &File) -> Option<u64> {
    use std::os::fd::AsRawFd;
    let mut attrs = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: libc::ATTR_CMNEXT_PRIVATESIZE,
    };
    // getattrlist packs its result to four bytes: length, then off_t.
    let mut result = [0u8; 12];
    let status = unsafe {
        libc::fgetattrlist(
            file.as_raw_fd(),
            (&raw mut attrs).cast(),
            result.as_mut_ptr().cast(),
            result.len(),
            libc::FSOPT_ATTR_CMN_EXTENDED,
        )
    };
    if status != 0 || u32::from_ne_bytes(result[..4].try_into().ok()?) != 12 {
        return None;
    }
    u64::try_from(i64::from_ne_bytes(result[4..].try_into().ok()?)).ok()
}

#[cfg(windows)]
pub(super) fn private_bytes(_: &File) -> Option<u64> {
    None
}

#[cfg(unix)]
pub(super) fn allocated(_: &File, meta: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    meta.blocks().checked_mul(512)
}

#[cfg(windows)]
pub(super) fn allocated(file: &File, _: &fs::Metadata) -> Option<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FileStandardInfo, GetFileInformationByHandleEx, FILE_STANDARD_INFO},
    };
    let mut info = FILE_STANDARD_INFO::default();
    // The buffer matches the requested class, and the handle is live.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileStandardInfo,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
        )
    }
    .ok()?;
    u64::try_from(info.AllocationSize).ok()
}
