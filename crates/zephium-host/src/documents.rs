//! A local page shows one file the person chose, never a directory or a path
//! supplied by content.
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use zephium_core::product::LocalPdf;

pub use zephium_engine::PdfInput;

pub fn pdf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
}

fn local(path: &Path) -> bool {
    pdf(path)
        && path.to_str().is_some_and(
            |s| matches!(crate::launch::target(s),Some(crate::launch::Target::File(p)) if p==path),
        )
}

pub(crate) fn remember(path: PathBuf) -> Option<LocalPdf> {
    if !local(&path) {
        return None;
    }
    // Follow the choice once. Reopening the card never follows a new leaf link.
    let path = match path.canonicalize() {
        Ok(real) => real,
        Err(_) if !path.is_symlink() => path,
        Err(_) => return None,
    };
    #[cfg(windows)]
    let path = PathBuf::from(
        path.to_str()?
            .strip_prefix(r"\\?\")
            .unwrap_or(path.to_str()?),
    );
    if !local(&path) {
        return None;
    }
    #[cfg(target_os = "macos")]
    let bookmark = objc2::rc::autoreleasepool(|_| {
        use base64::Engine;
        use objc2_foundation::{NSString, NSURLBookmarkCreationOptions as Options, NSURL};
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
        let data = url
            .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
                Options::WithoutImplicitSecurityScope,
                None,
                None,
            )
            .ok()?;
        (data.len() <= 16384)
            .then(|| base64::engine::general_purpose::STANDARD.encode(data.to_vec()))
    });
    #[cfg(not(target_os = "macos"))]
    let bookmark = None;
    Some(LocalPdf { path, bookmark })
}

#[cfg(target_os = "macos")]
fn moved(document: &LocalPdf) -> Option<PathBuf> {
    use base64::Engine;
    use objc2_foundation::{NSData, NSURLBookmarkResolutionOptions as Options, NSURL};
    objc2::rc::autoreleasepool(|_| {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(document.bookmark.as_ref()?)
            .ok()?;
        // SAFETY: no stale flag is requested. Resolution may neither mount nor ask.
        let url = unsafe {
            NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
                &NSData::with_bytes(&bytes),
                Options::WithoutUI
                    | Options::WithoutMounting
                    | Options::WithoutImplicitStartAccessing,
                None,
                std::ptr::null_mut(),
            )
            .ok()?
        };
        let path = PathBuf::from(url.path()?.to_string());
        (url.isFileURL() && local(&path)).then_some(path)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Missing,
    Offline,
    Unreadable,
    Invalid,
}

#[derive(Clone)]
pub struct Opened {
    pub(crate) source: Arc<LocalPdf>,
    pub(crate) file: Arc<File>,
    pub(crate) len: u64,
    modified: Option<std::time::SystemTime>,
    pub path: PathBuf,
}
impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Opened PDF")
    }
}

fn unavailable(path: &Path, e: io::Error) -> Problem {
    #[cfg(target_os = "macos")]
    let volume = path
        .strip_prefix("/Volumes")
        .ok()
        .and_then(|p| p.components().next())
        .map(|part| Path::new("/Volumes").join(part));
    #[cfg(windows)]
    let volume = path.ancestors().last().map(Path::to_owned);
    if volume.is_some_and(|p| !p.is_dir()) {
        Problem::Offline
    } else if e.kind() == io::ErrorKind::NotFound {
        Problem::Missing
    } else {
        Problem::Unreadable
    }
}

pub fn resolve(source: Arc<LocalPdf>) -> Result<Opened, Problem> {
    if !local(&source.path) {
        return Err(Problem::Invalid);
    }
    let path = source.path.clone();
    #[cfg(target_os = "macos")]
    let path = if matches!(path.try_exists(), Ok(false)) {
        moved(&source).unwrap_or(path)
    } else {
        path
    };
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000);
    }
    #[cfg(windows)]
    if path.is_symlink() {
        return Err(Problem::Invalid);
    }
    let file = options.open(&path).map_err(|e| unavailable(&path, e))?;
    let meta = file.metadata().map_err(|_| Problem::Unreadable)?;
    if !meta.is_file() {
        return Err(Problem::Invalid);
    }
    let mut header = [0; 1024];
    let count = meta.len().min(header.len() as u64) as usize;
    (&file)
        .read_exact(&mut header[..count])
        .map_err(|_| Problem::Unreadable)?;
    if !header[..count].windows(5).any(|s| s == b"%PDF-") {
        return Err(Problem::Invalid);
    }
    Ok(Opened {
        source,
        file: Arc::new(file),
        len: meta.len(),
        modified: meta.modified().ok(),
        path,
    })
}

impl Opened {
    /// Copy the file the viewer was given, even after a rename. Never replace an existing file.
    pub fn copy_to(&self, path: &Path) -> io::Result<()> {
        if !local(path) {
            return Err(io::Error::other("Choose a PDF name"));
        }
        let mut out =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let mut offset = 0;
        let mut buf = vec![0; 128 * 1024];
        let before = self.file.metadata()?;
        if before.len() != self.len || Some(before.modified()?) != self.modified {
            return Err(io::Error::other("File changed"));
        }
        while offset < self.len {
            let size = (self.len - offset).min(buf.len() as u64) as usize;
            #[cfg(unix)]
            let n = std::os::unix::fs::FileExt::read_at(&*self.file, &mut buf[..size], offset)?;
            #[cfg(windows)]
            let n =
                std::os::windows::fs::FileExt::seek_read(&*self.file, &mut buf[..size], offset)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            out.write_all(&buf[..n])?;
            offset += n as u64;
        }
        let after = self.file.metadata()?;
        if after.len() != self.len || before.modified()? != after.modified()? {
            return Err(io::Error::other("File changed"));
        }
        #[cfg(target_os = "macos")]
        preserve_quarantine(&self.file, out.as_file())?;
        #[cfg(windows)]
        preserve_zone(self, out.path())?;
        out.as_file().sync_all()?;
        out.persist_noclobber(path)?;
        Ok(())
    }
}

#[cfg(windows)]
fn zone(path: &Path) -> PathBuf {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    stream.into()
}

#[cfg(windows)]
fn preserve_zone(source: &Opened, target: &Path) -> io::Result<()> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION},
    };
    fn identity(file: &File) -> io::Result<(u32, u32, u32)> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the file outlives the query and the buffer is writable.
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }?;
        Ok((
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ))
    }
    // Hold the name against replacement while reading its alternate stream.
    let pinned = OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(&source.path)?;
    if identity(&pinned)? != identity(&source.file)? {
        return Err(io::Error::other("File changed"));
    }
    let input = match File::open(zone(&source.path)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(zone(target))?;
    const LIMIT: u64 = 64 * 1024;
    if io::copy(&mut input.take(LIMIT + 1), &mut output)? > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    output.sync_all()
}

#[cfg(target_os = "macos")]
fn preserve_quarantine(source: &File, target: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let key = c"com.apple.quarantine";
    let mut mark = [0u8; 4096];
    // SAFETY: both descriptors stay open, and the attribute can only fill
    // the supplied bounded slice. Refuse an unreadable or oversized mark.
    let size = unsafe {
        libc::fgetxattr(
            source.as_raw_fd(),
            key.as_ptr(),
            mark.as_mut_ptr().cast(),
            mark.len(),
            0,
            0,
        )
    };
    if size < 0 {
        let error = io::Error::last_os_error();
        if matches!(error.raw_os_error(), Some(libc::ENOATTR | libc::ENOTSUP)) {
            return Ok(());
        }
        return Err(error);
    }
    // SAFETY: size is the number of bytes returned by fgetxattr.
    if unsafe {
        libc::fsetxattr(
            target.as_raw_fd(),
            key.as_ptr(),
            mark.as_ptr().cast(),
            size as usize,
            0,
            0,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn web_pdf(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.path().to_ascii_lowercase().ends_with(".pdf"))
}

/// What the viewer is given: a file it will find a document in. WebKit draws
/// nothing at all for one it can't read, and says nothing.
pub(crate) fn for_viewer(source: Arc<LocalPdf>) -> Result<Opened, Problem> {
    let opened = resolve(source)?;
    #[cfg(target_os = "macos")]
    readable(&opened)?;
    Ok(opened)
}

/// A locked file is the viewer's to ask about.
#[cfg(target_os = "macos")]
fn readable(opened: &Opened) -> Result<(), Problem> {
    use objc2_core_foundation::CFURL;
    use objc2_core_graphics::CGPDFDocument as Pdf;
    use std::os::unix::fs::FileExt;
    let found = CFURL::from_file_path(&opened.path)
        .and_then(|url| Pdf::with_url(Some(&url)))
        .is_some_and(|pdf| !Pdf::is_unlocked(Some(&pdf)) || Pdf::number_of_pages(Some(&pdf)) > 0);
    if found {
        return Ok(());
    }
    // One that can't be read to its end just now is not a broken one.
    match opened
        .file
        .read_exact_at(&mut [0], opened.len.saturating_sub(1))
    {
        Ok(()) => Err(Problem::Invalid),
        Err(_) => Err(Problem::Unreadable),
    }
}

pub fn cover(source: Arc<LocalPdf>, side: u32) -> Option<image::RgbaImage> {
    let file = resolve(source).ok()?;
    match crate::downloads::files::draw(&file.path, side.clamp(1, 1600))? {
        crate::downloads::files::Face::Picture(image) => Some(Arc::unwrap_or_clone(image)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn documents_never_replace_files_or_publish_partial_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.PDF");
        let copy = dir.path().join("saved.pdf");
        std::fs::write(&path, b"%PDF-1.7\noriginal\n%%EOF").unwrap();
        let source = Arc::new(remember(path.clone()).unwrap());
        let file = resolve(source.clone()).unwrap();
        assert!(file.copy_to(&path).is_err());
        file.copy_to(&copy).unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), b"%PDF-1.7\noriginal\n%%EOF");
        std::fs::write(&path, b"%PDF-1.7\nchanged content\n%%EOF").unwrap();
        let partial = dir.path().join("incomplete.pdf");
        assert!(file.copy_to(&partial).is_err());
        assert!(!partial.exists());
        assert!(resolve(source.clone()).unwrap().len > file.len);
        #[cfg(unix)]
        {
            std::fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(&copy, &path).unwrap();
            let linked = Arc::new(remember(path.clone()).unwrap());
            std::fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink("elsewhere", &path).unwrap();
            assert_eq!(resolve(linked).unwrap().path, copy.canonicalize().unwrap());
            assert!(resolve(source).is_err());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn documents_follow_a_renamed_file_without_a_directory_grant() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.pdf");
        std::fs::write(&path, b"%PDF-1.7\n%%EOF").unwrap();
        let source = Arc::new(remember(path.clone()).unwrap());
        let next = dir.path().join("renamed.pdf");
        std::fs::rename(&path, &next).unwrap();
        let file = resolve(source).unwrap();
        assert_eq!(
            file.path.canonicalize().unwrap(),
            next.canonicalize().unwrap()
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn documents_copy_the_original_quarantine_mark() {
        use std::os::fd::AsRawFd;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.pdf");
        std::fs::write(&path, b"%PDF-").unwrap();
        let file = resolve(Arc::new(remember(path).unwrap())).unwrap();
        let key = c"com.apple.quarantine";
        let mark = b"0081;65000000;Zephium;";
        let target = dir.path().join("saved.pdf");
        // SAFETY: descriptors and bounded attribute buffers live through each call.
        unsafe {
            assert_eq!(
                libc::fsetxattr(
                    file.file.as_raw_fd(),
                    key.as_ptr(),
                    mark.as_ptr().cast(),
                    mark.len(),
                    0,
                    0
                ),
                0
            );
            file.copy_to(&target).unwrap();
            let saved = File::open(target).unwrap();
            let mut buf = [0u8; 64];
            assert_eq!(
                libc::fgetxattr(
                    saved.as_raw_fd(),
                    key.as_ptr(),
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                    0,
                    0
                ),
                mark.len() as isize
            );
            assert_eq!(&buf[..mark.len()], mark);
        }
    }

    #[cfg(windows)]
    #[test]
    fn documents_copy_the_exact_zone_only_when_present() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.pdf");
        std::fs::write(&path, b"%PDF-").unwrap();
        let source = Arc::new(remember(path.clone()).unwrap());
        let local = dir.path().join("local.pdf");
        resolve(source.clone()).unwrap().copy_to(&local).unwrap();
        assert!(!zone(&local).exists());
        let mark = b"[ZoneTransfer]\r\nZoneId=2\r\nReferrerUrl=https://example.invalid/\r\n";
        std::fs::write(zone(&path), mark).unwrap();
        let saved = dir.path().join("saved.pdf");
        resolve(source).unwrap().copy_to(&saved).unwrap();
        assert_eq!(std::fs::read(zone(&saved)).unwrap(), mark);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn documents_the_viewer_cannot_read_are_said_to_be_broken() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.pdf");
        let open = |content: &[u8]| {
            std::fs::write(&path, content).unwrap();
            for_viewer(Arc::new(remember(path.clone()).unwrap())).map(|_| ())
        };
        // The system rebuilds the table this one lacks.
        let objects = b"%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
            2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj\n\
            3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 9 9]>>endobj\n";
        let mut whole = objects.to_vec();
        whole.extend_from_slice(b"trailer<</Root 1 0 R>>\n%%EOF");
        assert_eq!(open(&whole), Ok(()));
        assert_eq!(open(b"%PDF-1.7\n1 0 obj\n<<"), Err(Problem::Invalid));
    }

    #[test]
    fn documents_reject_disguised_content_and_wrong_endings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.pdf");
        let mut bytes = vec![0; 1019];
        bytes.extend_from_slice(b"%PDF-");
        std::fs::write(&path, &bytes).unwrap();
        let doc = Arc::new(remember(path.clone()).unwrap());
        assert!(resolve(doc.clone()).is_ok());
        bytes.insert(0, 0);
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(resolve(doc.clone()).unwrap_err(), Problem::Invalid);
        for good in [b"%PDF-X.X".as_slice(), b"%PDF-1.7 truncated"] {
            std::fs::write(&path, good).unwrap();
            assert!(resolve(doc.clone()).is_ok());
        }
        for bad in [&b""[..], b"<html>file</html>"] {
            std::fs::write(&path, bad).unwrap();
            assert_eq!(
                resolve(Arc::new(remember(path.clone()).unwrap())).unwrap_err(),
                Problem::Invalid
            );
        }
        let other = path.with_extension("html");
        std::fs::write(&other, b"%PDF-1.7").unwrap();
        assert!(remember(other).is_none());
    }
}
