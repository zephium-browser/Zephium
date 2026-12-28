//! A private close while two different workspaces have fresh edits.
use super::*;
use zephium_page_surface::erasure_check::{fault, Fault};

const TEXT: &str = "Bread, figs and tea";

#[derive(serde::Serialize, serde::Deserialize)]
struct Edits {
    note: CardId,
    moved: CardId,
    bounds: Bounds,
}

impl Walk<'_> {
    pub(super) async fn erasure(&mut self, part: &str) -> Result<()> {
        ensure!(self
            .at(0)
            .update(|s, _, _| s.store.link.temporary && !s.store.link.private)?);
        if part != "erase" {
            if let Ok(expected) = std::env::var("ZEPHIUM_CHECK_EDITS") {
                ensure!(expected.len() <= 512);
                self.arrive("second restored window").await?;
                self.check_edits(&serde_json::from_str(&expected)?).await?;
            }
            return Ok(());
        }
        let fault = fault().context("missing erasure case")?;
        self.front(0).await?;
        self.at(0).fresh().await?;
        self.at(0).update(|s, _, _| s.new_note("Bread".into()))?;
        ensure!(
            self.at(0)
                .wait("first note", |s| s.cards().len() == 1)
                .await?
        );
        self.at(0).key(key!("n"))?;
        self.arrive("second normal window").await?;
        self.front(1).await?;
        ensure!(self.at(1).update(|s, _, _| !s.store.link.private)?);
        self.at(1).fresh().await?;
        self.at(1).update(|s, _, _| s.new_note("Map".into()))?;
        ensure!(
            self.at(1)
                .wait("second card", |s| s.cards().len() == 1)
                .await?
        );
        self.at(1).key(key!("shift-n"))?;
        let n = self.arrive("private window").await?;
        self.front(n).await?;
        ensure!(self.at(n).update(|s, _, _| s.store.link.private)?);
        let mark = std::env::var("ZEPHIUM_CHECK_MARK")?;
        ensure!(
            mark.len() == 29
                && mark.starts_with("quiet")
                && mark[5..].bytes().all(|b| b.is_ascii_hexdigit())
        );
        let url = format!("{}{mark}", self.url);
        let page = self.at(n).enter(&url).await?;
        ensure!(
            self.at(n)
                .wait("private local page", |s| title(s, page) == mark)
                .await?
        );

        let note = self
            .at(0)
            .update(|s, _, _| {
                let card = s.cards().first()?;
                let CardKind::Note(note) = card.kind else {
                    return None;
                };
                s.enqueue(Ask::Note {
                    note: Some(note),
                    text: TEXT.into(),
                });
                Some(card.id)
            })?
            .context("missing note")?;
        let (moved, bounds) = self
            .at(1)
            .update(|s, _, _| {
                let card = s.cards().first()?;
                let mut bounds = card.bounds;
                bounds.x += 240;
                s.enqueue(Ask::Place(vec![(card.id, bounds)]));
                Some((card.id, bounds))
            })?
            .context("missing card")?;
        let edits = Edits {
            note,
            moved,
            bounds,
        };
        println!("ERASE edits {}", serde_json::to_string(&edits)?);
        // The parent times WM_CLOSE, disappearance and process exit on one
        // clock, even if the foreground executor stops making progress.
        let (hwnd, _) = system::native(self.eyes[n].handle, self.cx)?;
        println!("ERASE close {hwnd}");
        let start = Instant::now();
        if !matches!(fault, Fault::EventMissing | Fault::Hang) {
            self.pause(12_000).await;
            anyhow::bail!("watchdog did not stop the check");
        }
        self.gone(n, "private closed").await?;
        ensure!(start.elapsed() < Duration::from_secs(8));
        while start.elapsed() < Duration::from_secs(11) {
            self.pause(50).await;
        }
        self.check_edits(&edits).await
    }

    async fn check_edits(&mut self, edits: &Edits) -> Result<()> {
        let mut note = false;
        let mut moved = false;
        for n in 0..2 {
            self.front(n).await?;
            ensure!(self.at(n).update(|s, _, _| !s.store.link.private)?);
            let (id, bounds) = self
                .at(n)
                .update(|s, _, _| s.cards().first().map(|c| (c.id, c.bounds)))?
                .context("empty workspace")?;
            if id == edits.note {
                self.reads("fresh note intact", n, id, TEXT).await?;
                note = true;
            } else if id == edits.moved {
                moved = bounds == edits.bounds;
            }
        }
        ensure!(record("both normal windows intact", note && moved));
        Ok(())
    }
}
