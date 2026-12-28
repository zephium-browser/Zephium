//! Save Page As: the page as a web archive, or its source as HTML, written
//! where the person chooses. The file is named by what they type; an `.html`
//! name saves the source, anything else the archive.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSSavePanel};
use objc2_foundation::{MainThreadMarker, NSArray, NSCopying, NSData, NSError, NSString};
use objc2_web_kit::WKWebView;

const ARCHIVE: &str = "webarchive";
const SOURCE: &str = "html";
/// An archive holds every image and script of the page; refuse one that would
/// not fit in memory twice over.
const MAX_ARCHIVE_BYTES: usize = 512 * 1024 * 1024;

/// A file name from a page title: one line, nothing a file system rejects.
fn file_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches('.');
    let stem: String = trimmed.chars().take(80).collect();
    if stem.is_empty() {
        "Untitled".into()
    } else {
        stem
    }
}

/// Which file a name asks for, once the panel has settled it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Archive,
    Source,
}

fn format_of(path: &std::path::Path, has_source: bool) -> Format {
    let source = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "html" | "htm"));
    if source && has_source {
        Format::Source
    } else {
        Format::Archive
    }
}

struct Archive(Retained<NSData>);
// SAFETY: constructed only with an immutable Foundation copy. NSData is
// thread-safe, but the generic binding also covers NSMutableData.
unsafe impl Send for Archive {}
impl Archive {
    fn resolve(self) -> (Self, bool) {
        objc2::rc::autoreleasepool(|_| {
            let needle = NSData::with_bytes(b"%PDF-");
            let found = self.0.rangeOfData_options_range(
                &needle,
                objc2_foundation::NSDataSearchOptions::empty(),
                objc2_foundation::NSRange::new(0, self.0.len()),
            );
            if found.length != 0
                && let Some(data) = original_pdf(&self.0)
            {
                return (Self(data), true);
            }
            (self, false)
        })
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: immutable WebKit archive or decoded immutable main resource.
        unsafe { self.0.as_bytes_unchecked() }
    }
    fn data(&self) -> &NSData {
        &self.0
    }
}

/// Only the main response counts. An iframe or another archived resource
/// cannot make its bytes the person's saved document.
fn original_pdf(archive: &NSData) -> Option<Retained<NSData>> {
    use objc2_foundation::{NSDictionary, NSPropertyListReadOptions, NSPropertyListSerialization};
    // SAFETY: immutable decoding, no format out-parameter.
    let list = unsafe {
        NSPropertyListSerialization::propertyListWithData_options_format_error(
            archive,
            NSPropertyListReadOptions::Immutable,
            std::ptr::null_mut(),
        )
        .ok()?
    };
    let main = list
        .downcast_ref::<NSDictionary>()?
        .objectForKey(&NSString::from_str("WebMainResource"))?;
    let main = main.downcast_ref::<NSDictionary>()?;
    let mime = main.objectForKey(&NSString::from_str("WebResourceMIMEType"))?;
    if !mime
        .downcast_ref::<NSString>()?
        .to_string()
        .eq_ignore_ascii_case("application/pdf")
    {
        return None;
    }
    let bytes = main
        .objectForKey(&NSString::from_str("WebResourceData"))?
        .downcast::<NSData>()
        .ok()?;
    // SAFETY: immutable property list, retained for the entire read.
    (unsafe { bytes.as_bytes_unchecked() })[..bytes.len().min(1024)]
        .windows(5)
        .any(|s| s == b"%PDF-")
        .then_some(bytes)
}

/// Starts saving `page`. `false` means no panel could be shown. The archive
/// is made first and the panel follows, so a name is only asked for when
/// there is something to write. `source` is the page's HTML if it has been
/// read by the time the archive is ready.
pub(crate) fn save_page(
    page: Retained<WKWebView>,
    source: Arc<Mutex<Option<String>>>,
    valid: impl Fn() -> bool + 'static,
) -> bool {
    let Some(window) = page.window() else {
        return false;
    };
    if !window.isKeyWindow() || window.attachedSheet().is_some() {
        return false;
    }
    let stem = file_stem(
        &unsafe { page.title() }
            .map(|title| title.to_string())
            .unwrap_or_default(),
    );
    let origin = unsafe { page.URL().and_then(|url| url.absoluteString()) }
        .map(|url| url.to_string())
        .unwrap_or_else(|| "about:blank".into());
    let host = page.clone();
    let valid = std::rc::Rc::new(valid);
    let archived = RcBlock::new(move |data: *mut NSData, _error: *mut NSError| {
        // SAFETY: WebKit passes an autoreleased NSData or null, on the main thread.
        let Some(data) = (unsafe { Retained::retain(data) }) else {
            return;
        };
        if data.len() > MAX_ARCHIVE_BYTES {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let owner = dispatch2::MainThreadBound::new((host.clone(), valid.clone()), mtm);
        let source = source.clone();
        let data = Archive(data.copy());
        let origin = origin.clone();
        let stem = stem.clone();
        let _ = std::thread::Builder::new()
            .name("page-resource".into())
            .spawn(move || {
                let (data, pdf) = data.resolve();
                owner.get_on_main(move |(host, valid)| {
                    let Some(mtm) = MainThreadMarker::new() else {
                        return;
                    };
                    let Some(window) = host.window() else { return };
                    if !valid() || !window.isKeyWindow() || window.attachedSheet().is_some() {
                        return;
                    }
                    let extension = if pdf { "pdf" } else { ARCHIVE };
                    let data = data.data().copy();
                    let source = Arc::new(if pdf {
                        None
                    } else {
                        source.lock().ok().and_then(|mut source| source.take())
                    });
                    let panel = NSSavePanel::savePanel(mtm);
                    panel.setNameFieldStringValue(&NSString::from_str(&format!(
                        "{stem}.{extension}"
                    )));
                    panel.setCanCreateDirectories(true);
                    panel.setExtensionHidden(false);
                    let kinds: Vec<Retained<NSString>> = [extension]
                        .into_iter()
                        .chain(source.is_some().then_some(SOURCE))
                        .map(NSString::from_str)
                        .collect();
                    #[allow(deprecated)]
                    panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&kinds)));
                    let chosen = panel.clone();
                    let source = source.clone();
                    let origin = origin.clone();
                    let done = RcBlock::new(move |result: NSModalResponse| {
                        let path = (result == NSModalResponseOK)
                            .then(|| chosen.URL())
                            .flatten()
                            .and_then(|url| url.path())
                            .map(|path| PathBuf::from(path.to_string()));
                        chosen.orderOut(None);
                        let Some(path) = path else {
                            return;
                        };
                        let data = Archive(data.copy());
                        let source = source.clone();
                        let origin = origin.clone();
                        // Writing can be large; the main thread has a page to draw.
                        let _ =
                            std::thread::Builder::new()
                                .name("save-page".into())
                                .spawn(move || {
                                    let bytes = match (
                                        format_of(&path, source.is_some()),
                                        source.as_deref(),
                                    ) {
                                        (Format::Source, Some(html)) => html.as_bytes(),
                                        _ => data.bytes(),
                                    };
                                    if let Err(error) = write_page(&path, bytes, &origin) {
                                        eprintln!(
                                            "engine: could not save the page: {}",
                                            error.kind()
                                        );
                                    }
                                });
                    });
                    panel.beginSheetModalForWindow_completionHandler(&window, &done);
                });
            });
    });
    unsafe { page.createWebArchiveDataWithCompletionHandler(&archived) };
    true
}

fn write_page(
    path: &std::path::Path,
    mut bytes: impl std::io::Read,
    origin: &str,
) -> std::io::Result<()> {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let path = path.as_path();
    let permissions = match std::fs::metadata(path) {
        Ok(metadata) => Some(metadata.permissions()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("missing page directory"))?;
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("missing page name"))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let mut partial_name = std::ffi::OsString::from(".");
    partial_name.push(name);
    partial_name.push(format!(".{}-{stamp}.partial", std::process::id()));
    let partial = parent.join(partial_name);
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)?;
        std::io::copy(&mut bytes, &mut file)?;
        crate::host::download_files::quarantine(&partial, origin)
            .map_err(|_| std::io::Error::other("page quarantine failed"))?;
        crate::host::download_files::verify_quarantine(&file)
            .map_err(|_| std::io::Error::other("page quarantine verification failed"))?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        file.sync_all()?;
        std::fs::rename(&partial, path)?;
        std::fs::File::open(parent)?.sync_all()
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn documents_save_only_an_original_main_pdf() {
        objc2::rc::autoreleasepool(|_| {
            let archive = |mime: &str| {
                NSData::with_bytes(format!(r#"<plist version="1.0"><dict><key>WebMainResource</key><dict><key>WebResourceMIMEType</key><string>{mime}</string><key>WebResourceData</key><data>JVBERi0xLjcK</data></dict></dict></plist>"#).as_bytes())
            };
            assert_eq!(
                original_pdf(&archive("application/pdf")).unwrap().to_vec(),
                b"%PDF-1.7\n"
            );
            assert!(original_pdf(&archive("text/html")).is_none());
            assert!(original_pdf(&NSData::with_bytes(b"%PDF-1.7")).is_none());
        });
    }

    #[test]
    fn failed_page_write_preserves_the_original() {
        use std::io::{self, Read};
        struct Failed;
        impl Read for Failed {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("injected failure"))
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.html");
        std::fs::write(&path, b"original").unwrap();
        let bytes = (&b"partial"[..]).chain(Failed);
        assert!(write_page(&path, bytes, "https://example.com/").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        write_page(&path, &b"replacement"[..], "https://example.com/").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
    }

    #[test]
    fn replacing_a_page_preserves_destination_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.html");
        std::fs::write(&path, b"original").unwrap();
        for mode in [0o640, 0o440] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            write_page(&path, &b"replacement"[..], "https://example.com/").unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                mode
            );
        }
    }

    #[test]
    fn saving_through_a_symlink_replaces_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target.html");
        let link = dir.path().join("page.html");
        std::fs::write(&target, b"original").unwrap();
        std::os::unix::fs::symlink("target.html", &link).unwrap();
        write_page(&link, &b"replacement"[..], "https://example.com/").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"replacement");
        assert_eq!(std::fs::read_link(&link).unwrap(), Path::new("target.html"));
    }

    #[test]
    fn saving_reports_failure_to_open_the_parent_for_sync_after_rename() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.html");
        // Search and write allow the rename, but no read permission prevents
        // opening the directory for the final durability barrier.
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o300)).unwrap();
        let result = write_page(&path, &b"replacement"[..], "https://example.com/");
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
        assert_eq!(
            result.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn saved_pages_carry_quarantine() {
        use std::os::fd::AsRawFd;
        let dir = tempfile::tempdir().unwrap();
        for name in ["page.html", "page.webarchive"] {
            let path = dir.path().join(name);
            write_page(&path, &b"saved page"[..], "https://example.com/").unwrap();
            let file = std::fs::File::open(path).unwrap();
            let size = unsafe {
                libc::fgetxattr(
                    file.as_raw_fd(),
                    c"com.apple.quarantine".as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                )
            };
            assert!(size > 0, "saved page has no quarantine");
        }
    }

    #[test]
    fn a_title_becomes_one_plain_file_name() {
        assert_eq!(
            file_stem("Docs: the \"guide\" / part 1?"),
            "Docs the guide part 1"
        );
        assert_eq!(file_stem("  ..hidden.. \n"), "hidden");
        assert_eq!(file_stem(""), "Untitled");
        assert_eq!(file_stem("///"), "Untitled");
        assert_eq!(file_stem(&"w".repeat(300)).chars().count(), 80);
        assert_eq!(file_stem("日本語のページ"), "日本語のページ");
    }

    #[test]
    fn the_extension_chosen_decides_between_the_archive_and_the_source() {
        let archive = |name: &str, has_source| format_of(Path::new(name), has_source);
        assert_eq!(archive("/tmp/page.webarchive", true), Format::Archive);
        assert_eq!(archive("/tmp/page.html", true), Format::Source);
        assert_eq!(archive("/tmp/page.HTM", true), Format::Source);
        // Without a source to write, any name saves the archive.
        assert_eq!(archive("/tmp/page.html", false), Format::Archive);
        assert_eq!(archive("/tmp/page", true), Format::Archive);
    }
}
