//! A real browser import from the temporary profile made by check-app.py.
use super::*;
use zephium_host::bookmarks::{BookmarkAsk, Browser};
use zephium_host::contract::Ask;
use zephium_host::history::HistoryAsk;

const BROWSER: Browser = Browser::Chrome;
const PROFILE: &str = "Default";
const URL: &str = "https://field-notes.example/";

impl<H: Capture> Check<'_, H> {
    async fn saved_bookmark(&mut self, label: &str) -> Result<i64> {
        let before = self.update(|s, _, cx| {
            let before = s.store.link.latest().bookmarks.revision;
            s.browse(
                Ask::Bookmarks(BookmarkAsk::Search("Field notes".into())),
                cx,
            );
            before
        })?;
        let read = |s: &Shell| {
            let frame = s.store.link.latest();
            let list = &frame.bookmarks;
            let [entry] = list.value.rows.as_ref() else {
                return None;
            };
            (list.revision > before
                && list.value.query == "Field notes"
                && entry.url.as_deref() == Some(URL))
            .then_some(entry.id)
        };
        ensure!(
            self.within_seconds(label, 30, |s| read(s).is_some())
                .await?
        );
        self.shell
            .read_with(self.cx, |s, _| read(s))?
            .context("missing saved bookmark")
    }

    pub(super) async fn import_browser(&mut self) -> Result<()> {
        self.update(|s, _, cx| s.show_bringing(cx))?;
        ensure!(
            self.within_seconds("sample browser found", 30, |s| {
                s.everyday.view.as_ref().is_some_and(|v| {
                    v.bookmarks.value.sources.iter().any(|source| {
                        source.browser == BROWSER
                            && !source.needs_permission
                            && source
                                .profiles
                                .iter()
                                .any(|p| p.id == PROFILE && p.bookmarks && p.history)
                    })
                })
            })
            .await?
        );
        self.update(|s, _, cx| s.bring_from(BROWSER, PROFILE.into(), cx))?;
        ensure!(
            self.within_seconds("history refused after one bookmark", 45, |s| {
                s.checked_import(BROWSER, PROFILE)
                    .is_some_and(|(summary, retry)| {
                        summary.starts_with("1 bookmark added · History could not be confirmed.")
                            && retry == Some("Retry history")
                    })
            })
            .await?
        );
        self.picture("import-partial", None).await?;
        let saved = self.saved_bookmark("first bookmark saved").await?;
        // Only the supervisor writes to the synthetic source. The app reads it.
        let ready = self.out.join("history-ready");
        ensure!(self.wait("history repaired", |_| ready.is_file()).await?);
        self.update(|s, _, cx| s.bring_from(BROWSER, PROFILE.into(), cx))?;
        ensure!(
            self.within_seconds("history imported on retry", 45, |s| {
                s.checked_import(BROWSER, PROFILE)
                    .is_some_and(|(summary, retry)| {
                        summary == "1 bookmark added · 1 visit added" && retry.is_none()
                    })
            })
            .await?
        );
        // A closed history page does not load visits when the import completes.
        let before = self.update(|s, _, cx| {
            let before = s.store.link.latest().history.revision;
            s.browse(Ask::History(HistoryAsk::Find(Default::default())), cx);
            before
        })?;
        ensure!(
            self.within_seconds("saved visit read", 30, |s| {
                let frame = s.store.link.latest();
                frame.history.revision > before
                    && frame.history.value.visits.iter().any(|v| v.url == URL)
            })
            .await?
        );
        let after = self.saved_bookmark("bookmark read after retry").await?;
        ensure!(record("same bookmark retained", saved == after));
        self.picture("import-retried", None).await
    }
}
