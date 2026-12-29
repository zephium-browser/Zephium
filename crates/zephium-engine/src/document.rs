//! An individual viewer request. A navigation can't open a file: the only one
//! a view may show is the one the person chose, under its own exact address.
use std::{fs::File, path::Path, sync::Arc};
use zephium_core::{geometry::Rect, ids::ItemId, ports::engine::Partition};

#[derive(Clone)]
pub struct Document {
    pub(crate) url: String,
    #[cfg(windows)]
    pub(crate) file: Arc<File>,
    #[cfg(windows)]
    pub(crate) len: u64,
    #[cfg(target_os = "macos")]
    _shown: Arc<Shown>,
}

impl Document {
    /// Windows answers a synthetic address from the open `file`. WebKit reads
    /// `path` itself, so that a large file is mapped and not held in memory.
    pub fn new(file: Arc<File>, len: u64, path: &Path) -> Self {
        #[cfg(target_os = "macos")]
        {
            let _ = (file, len);
            let url = crate::platform::imp::document::address(path);
            let _shown = Arc::new(Shown::new(url.clone()));
            Self { url, _shown }
        }
        #[cfg(windows)]
        {
            let _ = path;
            let name = ItemId::generate().to_string().to_ascii_lowercase();
            let url = format!("https://{name}.invalid/document.pdf");
            Self { url, file, len }
        }
    }
    pub fn url(&self) -> &str {
        &self.url
    }
}

/// The addresses of the files live viewers show.
#[cfg(target_os = "macos")]
static SHOWN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[cfg(target_os = "macos")]
struct Shown(String);

#[cfg(target_os = "macos")]
impl Shown {
    fn new(url: String) -> Self {
        shown().push(url.clone());
        Self(url)
    }
}

#[cfg(target_os = "macos")]
impl Drop for Shown {
    fn drop(&mut self) {
        let mut all = shown();
        if let Some(at) = all.iter().position(|url| *url == self.0) {
            all.swap_remove(at);
        }
    }
}

#[cfg(target_os = "macos")]
fn shown() -> std::sync::MutexGuard<'static, Vec<String>> {
    SHOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn observed(target: &str) -> bool {
    #[cfg(target_os = "macos")]
    if target.starts_with("file:") {
        return shown().iter().any(|url| url == target);
    }
    zephium_core::navigation::is_browser_target_str(target)
}

/// A place on this computer that shows a page from a folder. What is shown
/// from there never leaves it, wherever the page itself would go.
pub struct Local(String);

static LOCAL: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

impl Local {
    /// `base` ends in a slash and is known to nobody else.
    pub fn new(base: String) -> Self {
        local().push(base.clone());
        Self(base)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// The place `url` belongs to, while it is there.
    pub fn of(url: &str) -> Option<String> {
        local().iter().find(|base| url.starts_with(*base)).cloned()
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        local().retain(|base| *base != self.0);
    }
}

fn local() -> std::sync::MutexGuard<'static, Vec<String>> {
    LOCAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl crate::WebviewEngine {
    pub fn open_document(
        &self,
        id: ItemId,
        partition: Partition,
        document: Document,
        bounds: Rect,
    ) -> bool {
        if !matches!(partition, Partition::Ephemeral(_)) {
            return false;
        }
        self.queue_view(id, partition, move |h, active| {
            let url = document.url.clone();
            h.create_bound_view(id, partition, &url, bounds, active, Some(document));
        })
    }
}

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

static EDITED: AtomicUsize = AtomicUsize::new(0);
static REVISION: AtomicU64 = AtomicU64::new(1);

/// One committed viewer. Surface callbacks hold weak handles only. No text
/// leaves the native input event, even when the file is password protected.
#[derive(Default)]
pub struct PdfInput(AtomicU64);

impl PdfInput {
    pub fn edit(&self) {
        let revision = REVISION.fetch_add(1, Ordering::Relaxed);
        if self.0.swap(revision, Ordering::Relaxed) == 0 {
            EDITED.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn revision(&self) -> Option<u64> {
        std::num::NonZeroU64::new(self.0.load(Ordering::Relaxed)).map(Into::into)
    }

    pub fn any_edited() -> bool {
        EDITED.load(Ordering::Relaxed) != 0
    }
}

impl Drop for PdfInput {
    fn drop(&mut self) {
        if *self.0.get_mut() != 0 {
            EDITED.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

#[test]
fn documents_leave_approval_expires_on_another_edit_or_reload() {
    let viewer = Arc::new(PdfInput::default());
    let observer = Arc::downgrade(&viewer);
    assert!(viewer.revision().is_none());
    viewer.edit();
    let approval = viewer.revision().unwrap();
    viewer.edit();
    assert_ne!(viewer.revision(), Some(approval));
    drop(viewer);
    let next = PdfInput::default();
    assert!(observer.upgrade().is_none() && next.revision().is_none());
    next.edit();
    assert_ne!(next.revision(), Some(approval));
}

#[test]
fn a_place_on_this_computer_is_known_only_while_it_is_there() {
    let place = Local::new("http://127.0.0.1:4100/key/".into());
    let page = "http://127.0.0.1:4100/key/index.html";
    assert_eq!(Local::of(page).as_deref(), Some(place.as_str()));
    for other in [
        "http://127.0.0.1:4100/other/",
        "http://127.0.0.1:41000/key/",
        "https://example.com/?http://127.0.0.1:4100/key/",
    ] {
        assert!(Local::of(other).is_none());
    }
    drop(place);
    assert!(Local::of(page).is_none());
}
