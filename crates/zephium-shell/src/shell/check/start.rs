//! The start of a workspace after a day of real reading: what was read is at
//! hand, and what is taken stands on its canvas.
use super::*;

/// What is asked for in the field, and the pages that are opened from it.
const ASKED: [(&str, &[&str]); 2] = [
    (
        "Tokyo in January",
        &[
            "https://en.wikipedia.org/wiki/Nezu_Museum",
            "https://en.wikipedia.org/wiki/Yanaka,_Tait%C5%8D",
            "https://en.wikivoyage.org/wiki/Tokyo",
        ],
    ),
    (
        "How a window is drawn",
        &[
            "https://github.com/zed-industries/zed",
            "https://doc.rust-lang.org/book/",
        ],
    ),
];
const ALONE: &str = "https://en.wikipedia.org/wiki/The_Great_Wave_off_Kanagawa";
const ELSEWHERE: (&str, &str) = (
    "Film about Zephium",
    "https://en.wikipedia.org/wiki/Zoetrope",
);

impl<H: Capture> Check<'_, H> {
    /// Opens a page and looks at it for as long as it takes to come.
    async fn read_page(&mut self, url: &str, origin: Origin) -> Result<CardId> {
        let before: Vec<CardId> = self
            .shell
            .read_with(self.cx, |s, _| s.cards().iter().map(|c| c.id).collect())?;
        let there = |s: &Shell| {
            let mut cards = s.cards().iter().map(|c| c.id);
            cards.find(|id| !before.contains(id))
        };
        let address = url.to_owned();
        self.update(|s, _, _| s.open_page(address, origin))?;
        ensure!(self.wait("page there", |s| there(s).is_some()).await?);
        let id = self.shell.read_with(self.cx, |s, _| there(s))?;
        let id = id.context("missing page")?;
        ensure!(self.open(id).await?);
        self.within_seconds("page read", 20, |s| {
            s.page_state(id)
                .is_some_and(|p| !p.loading && !p.url.is_empty())
        })
        .await?;
        self.pause(1500).await;
        self.back().await?;
        self.pause(500).await;
        Ok(id)
    }

    async fn enter_day(&mut self) -> Result<()> {
        let day = self.update(|s, w, cx| {
            let mut rows = s.store.state.places.active.iter();
            let day = rows.find(|row| row.day.is_some()).map(|row| row.id);
            if let Some(id) = day.filter(|id| Some(*id) != s.workspace()) {
                s.switch_workspace(id, w, cx);
            }
            day
        })?;
        ensure!(self.wait("Today", |s| s.workspace() == day).await?);
        Ok(())
    }

    pub(super) async fn start(&mut self) -> Result<()> {
        self.fresh().await?;
        self.pause(600).await;
        self.three("start-0-first").await?;

        self.enter_day().await?;
        self.read_page(ALONE, Origin::Field).await?;
        for (words, pages) in ASKED {
            let before = self.update(|s, _, _| s.cards().len())?;
            // Kept as a question without asking anybody: a real engine first
            // wants an answer about cookies, which is the person's to give.
            self.update(|s, _, _| {
                s.enqueue(m::Ask::Edit(Intent::Open {
                    content: Open::Search(words.into()),
                    origin: Origin::Field,
                }));
            })?;
            ensure!(self.wait("asked", |s| s.cards().len() > before).await?);
            let search = self.update(|s, _, _| {
                let mut cards = s.cards().iter();
                let found = cards.find(|c| {
                    matches!(c.kind, CardKind::Search(_)) && c.title.eq_ignore_ascii_case(words)
                });
                found.map(|c| c.id)
            })?;
            let search = search.context("missing search")?;
            for page in pages {
                self.read_page(page, Origin::Search(search)).await?;
            }
        }

        let (name, page) = ELSEWHERE;
        self.fresh().await?;
        self.update(|s, w, cx| s.submit(Intent::RenameWorkspace(name.into()), w, cx))?;
        self.read_page(page, Origin::Field).await?;
        self.update(|s, _, _| {
            s.new_note(
                "# What the film shows\n\nOne evening, one question, and how it grows into a place you come back to. No voice over it.".into(),
            )
        })?;
        self.wait("note there", |s| s.cards().len() == 2).await?;
        self.pause(800).await;

        self.fresh().await?;
        self.pause(1500).await;
        self.three("start-1-day").await?;
        self.key("down")?;
        self.picture("start-2-walked", None).await?;
        self.key("enter")?;
        record(
            "taken in",
            self.wait("pages put in", |s| !s.cards().is_empty()).await?,
        );
        self.pause(1500).await;
        self.picture("start-3-taken", None).await
    }

    async fn three(&mut self, when: &str) -> Result<()> {
        for (n, name) in [(1, "piles"), (2, "laid"), (3, "edge")] {
            self.update(|s, _, cx| {
                s.blank.idea = n;
                cx.notify();
            })?;
            self.pause(400).await;
            self.picture(&format!("{when}-{name}"), None).await?;
        }
        Ok(())
    }
}
