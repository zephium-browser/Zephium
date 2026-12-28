//! An individual viewer request. The synthetic origin is fresh for every
//! native generation. Neither its name nor a navigation can open a file.
use std::{fs::File, sync::Arc};
use zephium_core::{geometry::Rect, ids::ItemId, ports::engine::Partition};

#[derive(Clone)]
pub struct Document {
    pub(crate) url: String,
    pub(crate) file: Arc<File>,
    pub(crate) len: u64,
}

impl Document {
    pub fn new(file: Arc<File>, len: u64) -> Self {
        let name = ItemId::generate().to_string().to_ascii_lowercase();
        #[cfg(target_os = "macos")]
        let url = format!("zephium-pdf://{name}/document.pdf");
        #[cfg(windows)]
        let url = format!("https://{name}.invalid/document.pdf");
        Self { url, file, len }
    }
    pub fn url(&self) -> &str {
        &self.url
    }
}

pub(crate) fn observed(target: &str) -> bool {
    #[cfg(target_os = "macos")]
    if let Some(name) = target
        .strip_prefix("zephium-pdf://")
        .and_then(|s| s.strip_suffix("/document.pdf"))
    {
        return name.len() == 26
            && name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    }
    zephium_core::navigation::is_browser_target_str(target)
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
