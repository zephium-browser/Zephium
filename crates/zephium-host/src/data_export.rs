//! Export bookmarks or history for the window that opened the file picker.

use serde::{Deserialize, Serialize};
use zephium_core::export::{ExportKind, ExportRefusal};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExportKindView {
    Bookmarks,
    History,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExportOutcomeView {
    Saved,
    /// The person closed the save dialog.
    Cancelled,
    /// A private window keeps no bookmarks or history.
    Private,
    Failed,
}

/// A history export reads every visit, so one runs at a time.
static ADMISSION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
const READ_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

pub struct Target {
    pub kind: ExportKind,
    pub name: &'static str,
    pub filter: &'static str,
    pub extension: &'static str,
}

pub fn target(kind: ExportKindView) -> Target {
    match kind {
        ExportKindView::Bookmarks => Target {
            kind: ExportKind::Bookmarks,
            name: "Zephium bookmarks.html",
            filter: "HTML",
            extension: "html",
        },
        ExportKindView::History => Target {
            kind: ExportKind::History,
            name: "Zephium history.csv",
            filter: "CSV",
            extension: "csv",
        },
    }
}

pub async fn export_browser_data(
    current: impl Fn() -> bool,
    kind: ExportKindView,
    path: std::path::PathBuf,
    read: impl AsyncFnOnce(ExportKind) -> Result<String, ExportRefusal>,
) -> ExportOutcomeView {
    if !current() {
        return ExportOutcomeView::Failed;
    }
    let Ok(_permit) = ADMISSION.try_acquire() else {
        return ExportOutcomeView::Failed;
    };
    let target = target(kind);
    let text = match tokio::time::timeout(READ_DEADLINE, read(target.kind)).await {
        Ok(Ok(text)) => text,
        Ok(Err(ExportRefusal::Private)) => return ExportOutcomeView::Private,
        _ => return ExportOutcomeView::Failed,
    };
    if !current() {
        return ExportOutcomeView::Failed;
    }
    match tokio::task::spawn_blocking(move || write_export(&path, text.as_bytes())).await {
        Ok(Ok(())) => ExportOutcomeView::Saved,
        _ => ExportOutcomeView::Failed,
    }
}

pub(crate) fn write_export(
    path: &std::path::Path,
    mut bytes: impl std::io::Read,
) -> std::io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("missing export directory"))?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(&mut bytes, &mut file)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Captured from the requesting window, never from whichever profile is
/// active when the picker closes.
pub struct Source {
    pub(crate) store: std::sync::Weak<zephium_store::SqliteStore>,
    pub(crate) profile: zephium_core::ids::ProfileId,
    pub(crate) window: zephium_core::ids::WindowId,
    pub(crate) windows: tokio::sync::watch::Receiver<
        Vec<(zephium_core::ids::WindowId, zephium_core::product::Scope)>,
    >,
}

impl Source {
    fn current(&self) -> bool {
        self.windows
            .borrow()
            .iter()
            .any(|(id, scope)| *id == self.window && scope.profile == self.profile)
    }

    pub async fn save(self, kind: ExportKindView, path: std::path::PathBuf) -> ExportOutcomeView {
        use zephium_core::{
            bookmarks::{BookmarkReply, BookmarkRequest},
            export::bookmarks_html,
            ports::store::Store,
        };
        if !self.current() {
            return ExportOutcomeView::Failed;
        }
        if kind == ExportKindView::Bookmarks {
            let store = self.store.clone();
            let id = self.profile;
            return export_browser_data(
                || self.current(),
                kind,
                path,
                async move |_| {
                    tokio::task::spawn_blocking(move || {
                        let store = store.upgrade().ok_or(ExportRefusal::Unavailable)?;
                        match store.bookmarks(id, BookmarkRequest::All) {
                            BookmarkReply::Nodes(nodes) => Ok(bookmarks_html(&nodes)),
                            _ => Err(ExportRefusal::Unavailable),
                        }
                    })
                    .await
                    .map_err(|_| ExportRefusal::Unavailable)?
                },
            )
            .await;
        }
        let Ok(permit) = ADMISSION.try_acquire() else {
            return ExportOutcomeView::Failed;
        };
        let reader = History {
            source: self,
            deadline: std::time::Instant::now() + READ_DEADLINE,
            bytes: std::io::Cursor::new(zephium_core::export::HISTORY_CSV_HEADER.to_owned()),
            before: None,
            count: 0,
        };
        match tokio::task::spawn_blocking(move || {
            let _permit = permit;
            write_export(&path, reader)
        })
        .await
        {
            Ok(Ok(())) => ExportOutcomeView::Saved,
            _ => ExportOutcomeView::Failed,
        }
    }
}

/// Keep only the current page of the CSV in memory. An interrupted read
/// leaves the original destination intact.
struct History {
    source: Source,
    bytes: std::io::Cursor<String>,
    deadline: std::time::Instant,
    before: Option<i64>,
    count: usize,
}
impl std::io::Read for History {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use zephium_core::{
            export::{push_history_rows, MAX_EXPORT_VISITS},
            ports::store::Store,
        };
        let stopped = || std::io::Error::other("History export stopped");
        if !self.source.current() || std::time::Instant::now() >= self.deadline {
            return Err(stopped());
        }
        let n = self.bytes.read(buf)?;
        if n > 0 || buf.is_empty() {
            return Ok(n);
        }
        let store = self.source.store.upgrade().ok_or_else(stopped)?;
        let visits = store
            .history_page_checked(self.source.profile, "", None, self.before, 128)
            .map_err(|_| stopped())?;
        let Some(last) = visits.last() else {
            return Ok(0);
        };
        self.count += visits.len();
        if self.count > MAX_EXPORT_VISITS || self.before.is_some_and(|id| last.id >= id) {
            return Err(stopped());
        }
        self.before = Some(last.id);
        self.bytes.set_position(0);
        self.bytes.get_mut().clear();
        push_history_rows(&visits, self.bytes.get_mut());
        self.bytes.read(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Read};

    #[test]
    fn failed_export_write_preserves_the_original() {
        struct Failed;
        impl Read for Failed {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("injected failure"))
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.html");
        std::fs::write(&path, b"original").unwrap();
        let bytes = (&b"partial"[..]).chain(Failed);
        assert!(write_export(&path, bytes).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        write_export(&path, &b"replacement"[..]).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
    }
}
