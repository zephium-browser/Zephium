//! Taking bookmarks or history out of the browser as a file. The shell reads
//! the focused profile and formats the file; this asks where to put it.

use super::*;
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
    caller: &Client,
    kind: ExportKindView,
    path: std::path::PathBuf,
) -> ExportOutcomeView {
    let app = caller.clone();

    if !caller.current() {
        return ExportOutcomeView::Failed;
    }
    let Ok(_permit) = ADMISSION.try_acquire() else {
        return ExportOutcomeView::Failed;
    };
    let target = target(kind);
    let (send, receive) = tokio::sync::oneshot::channel();
    let shell = app.services.shell.clone();
    if !shell.dispatch(Command::Export {
        kind: target.kind,
        done: zephium_app::ExportCompletion::new(move |reply| {
            let _ = send.send(reply);
        }),
    }) {
        return ExportOutcomeView::Failed;
    }
    let text = match tokio::time::timeout(READ_DEADLINE, receive).await {
        Ok(Ok(Ok(text))) => text,
        Ok(Ok(Err(ExportRefusal::Private))) => return ExportOutcomeView::Private,
        _ => return ExportOutcomeView::Failed,
    };
    if !caller.current() {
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
