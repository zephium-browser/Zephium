//! The start of a workspace after a day of real reading: what was read is at
//! hand, and what is taken stands on its canvas.
use super::*;

/// What is read: a page, and those that are opened from it.
const READ: [(&str, &[&str]); 2] = [
    (
        "https://en.wikivoyage.org/wiki/Tokyo",
        &[
            "https://en.wikipedia.org/wiki/Yanaka,_Tait%C5%8D",
            "https://en.wikipedia.org/wiki/Nezu_Museum",
        ],
    ),
    (
        "https://doc.rust-lang.org/book/",
        &["https://github.com/rust-lang/rustlings"],
    ),
];
const ALONE: &str = "https://en.wikipedia.org/wiki/The_Great_Wave_off_Kanagawa";
type Document = Option<zephium_core::ports::engine::NavigationPresentationId>;

fn is_page(card: &crate::model::Card) -> bool {
    matches!(card.kind, crate::model::CardKind::Page(_))
}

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
        self.picture("start-0-first", None).await?;
        self.note_rises().await?;

        self.enter_day().await?;
        self.read_page(ALONE, Origin::Field).await?;
        for (first, others) in READ {
            let first = self.read_page(first, Origin::Field).await?;
            for page in others {
                self.read_page(page, Origin::Card(first)).await?;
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

        // What is alive is known where it lies.
        let mut live = self.live_pages()?;
        self.enter_day().await?;
        self.pause(800).await;
        live.extend(self.live_pages()?);
        self.fresh().await?;
        self.pause(1500).await;
        self.picture("start-1-day", None).await?;
        self.key("down")?;
        self.picture("start-2-walked", None).await?;
        self.key("enter")?;
        let pages = |s: &Shell| s.cards().iter().filter(|c| is_page(c)).count();
        record(
            "taken in",
            self.wait("pages put in", |s| pages(s) > 1).await?,
        );
        self.pause(1500).await;
        self.picture("start-3-taken", None).await?;
        record("taken pages live on", self.lives_on(&live)?);
        self.update(|s, w, cx| s.undo(w, cx))?;
        let empty = self.wait("empty again", |s| {
            s.cards().is_empty() && s.store.state.canvas.workspace.name.is_empty()
        });
        record("one undo empties it", empty.await?);
        self.enter_day().await?;
        self.pause(800).await;
        record("undone pages live on", self.lives_on(&live)?);
        self.field_waits().await?;
        self.second_window().await
    }

    /// In a new workspace the keyboard is in the closed field.
    async fn field_waits(&mut self) -> Result<()> {
        let before = self.update(|s, _, _| s.workspace())?;
        self.update(Shell::create_workspace)?;
        ensure!(self.wait("one more", |s| s.workspace() != before).await?);
        self.pause(800).await;
        let waits = self.update(|s, w, cx| s.field.focused(w, cx) && !s.field.open)?;
        record("the field waits for words", waits);

        // Whoever types on while the workspace is still being made loses
        // nothing.
        self.enter_day().await?;
        self.pause(400).await;
        let day = self.update(|s, _, _| s.workspace())?;
        self.update(Shell::create_workspace)?;
        for key in ["t", "i", "d", "e", "s"] {
            self.key(key)?;
            self.pause(12).await;
        }
        ensure!(
            self.wait("workspace there", |s| s.workspace() != day)
                .await?
        );
        self.pause(600).await;
        let words = self.update(|s, _, cx| s.field.text(cx).to_string())?;
        record("fast words all arrive", words == "tides");
        self.update(|s, w, cx| s.escape(w, cx))
    }

    /// A blank paper becomes a note. The way there is kept as it was drawn.
    async fn note_rises(&mut self) -> Result<()> {
        self.update(|_, _, cx| {
            zephium_ui::theme::install(Appearance::Dark, cx);
            cx.refresh_windows();
        })?;
        self.pause(400).await;
        self.key("down")?;
        self.pause(300).await;
        self.key("enter")?;
        let since = Instant::now();
        let mut film = vec![];
        while !without_camera() && since.elapsed().as_millis() < 900 {
            let image = self.cx.update(|w, _| w.render_to_image())??;
            film.push((since.elapsed().as_millis(), image));
            self.pause(8).await;
        }
        record(
            "a paper becomes a note",
            self.wait("note there", |s| s.cards().len() == 1).await?,
        );
        // Beside the pictures, which come in pairs.
        let out = self.out.join("rise");
        std::fs::create_dir_all(&out)?;
        tokio::task::spawn_blocking(move || -> Result<()> {
            for (at, image) in film {
                image.save(out.join(format!("{at:04}.png")))?;
            }
            Ok(())
        })
        .await??;
        for key in ["t", "i", "d", "e", "s"] {
            self.key(key)?;
        }
        self.pause(600).await;
        let written = self.update(|s, w, cx| {
            let mut notes = s.notes.values();
            notes.any(|note| note.0.read(cx).is_written(w, cx))
        })?;
        record("the note is written in", written);
        self.picture("start-0-note", None).await
    }

    /// The pages that are alive in this window, each with its document.
    fn live_pages(&mut self) -> Result<Vec<(CardId, Document)>> {
        self.update(|s, _, _| {
            let pages = &s.store.state.pages.cards;
            let live = pages.iter().map(|(id, page)| (*id, page.navigation));
            live.filter(|(_, document)| document.is_some()).collect()
        })
    }

    /// Whether what was alive before and lies here still shows the very same
    /// document.
    fn lives_on(&mut self, before: &[(CardId, Document)]) -> Result<bool> {
        let here: Vec<CardId> = self.update(|s, _, _| s.cards().iter().map(|c| c.id).collect())?;
        let now = self.live_pages()?;
        let known: Vec<_> = before.iter().filter(|(id, _)| here.contains(id)).collect();
        println!("SEEN alive before {} here {}", before.len(), known.len());
        Ok(!known.is_empty() && known.iter().all(|page| now.contains(page)))
    }

    /// The first window shows the day; the second takes pages out of it and
    /// goes on with the very same documents.
    async fn second_window(&mut self) -> Result<()> {
        self.enter_day().await?;
        self.pause(800).await;
        let live = self.live_pages()?;
        let before = self.windows();
        self.update(|_, w, cx| w.dispatch_action(Box::new(crate::actions::NewWindow), cx))?;
        let opened = self.arrives("second window", before).await?;
        let mut cx = opened.0.update(self.cx, |_, w, cx| w.to_async(cx))?;
        let mut other = self.within(&opened, &mut cx).await?;
        other.fresh().await?;
        other.pause(1500).await;
        other.picture("start-4-second", None).await?;
        other.key("down")?;
        other.key("enter")?;
        let taken = other.wait("taken there", |s| !s.cards().is_empty()).await?;
        record("second window takes in", taken);
        let cards: Vec<CardId> =
            other.update(|s, _, _| s.cards().iter().map(|c| c.id).collect())?;
        let known = live.iter().find(|(old, _)| cards.contains(old));
        let page = known.context("no live page came along")?;
        let id = page.0;
        let left = self.wait("page left", |s| s.card(id).is_none()).await?;
        record("the day let it go", left);
        ensure!(other.open(id).await?);
        record("same document there", other.live_pages()?.contains(page));
        other.back().await?;
        other.update(|s, w, cx| s.undo(w, cx))?;
        let empty = other.wait("empty", |s| s.cards().is_empty()).await?;
        record("undone in the second window", empty);
        let back = self.wait("page back", |s| s.card(id).is_some()).await?;
        record("back in the first window", back);
        Ok(())
    }
}
