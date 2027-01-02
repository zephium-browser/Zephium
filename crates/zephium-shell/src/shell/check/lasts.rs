//! A profile that lasts, left and opened again. It lies in a home that the
//! script made, never in the person's own.
use super::*;
use zephium_host::{
    bookmarks::BookmarkAsk,
    contract::{Ask, Content},
    migration::MigrationState,
    passwords::{Lock, PasswordAsk},
};

const NOTE: &str = "The key is under the third pot";

impl<H: Capture> Check<'_, H> {
    pub(super) async fn lasts(&mut self) -> Result<()> {
        let mac = cfg!(target_os = "macos");
        let here = self.update(|s, _, _| {
            let view = s.store.link.latest();
            s.store.link.persistent()
                && s.store.link.keeps_secrets() != mac
                && (view.passwords.value.lock == Lock::Off) == mac
                && matches!(*view.bringing, MigrationState::Absent)
                && !s.starting()
        })?;
        ensure!(record("lasts without secrets or a past", here));
        if mac {
            let opened = self.update(|s, _, _| s.store.link.password(PasswordAsk::Open))?;
            let refused = matches!(opened.map_err(anyhow::Error::msg)?.await, Ok(Err(_)));
            ensure!(record("passwords off", refused));
        }
        match std::env::var("ZEPHIUM_CHECK_STAGE")?.as_str() {
            "first" => {
                self.leave().await?;
                self.page("", |title| title == "Locked away").await
            }
            "again" => {
                self.there(false).await?;
                self.page("?again", |title| title == "Opened again").await
            }
            // What a build from before this one left, with a search.
            "older" => {
                self.there(true).await?;
                self.page("plain?again", |title| title == "Opened again")
                    .await?;
                self.page("", |title| title == "Locked away").await
            }
            // Its key was locked for another one: the page hears of it, and
            // the next one works.
            "lost" => {
                let told = |title: &str| title == "No key" || title.starts_with("Failed");
                self.page("?lost", told).await?;
                self.page("plain", |title| title == "Locked away").await
            }
            _ => self.stays_open().await,
        }
    }

    /// A workspace with a note, a page and a bookmark.
    async fn leave(&mut self) -> Result<()> {
        self.fresh().await?;
        let done = self.update(|s, _, cx| {
            let add = BookmarkAsk::Add {
                parent: None,
                title: "Allotment".into(),
                url: "https://example.org/allotment".into(),
            };
            s.browse(Ask::Bookmarks(add), cx);
            s.store.link.ask(m::Ask::Note {
                note: None,
                text: NOTE.into(),
            })
        })?;
        let kept = matches!(
            done.settled.await,
            Ok(zephium_host::contract::Outcome::Done(_))
        );
        ensure!(record("note kept", kept));
        Ok(())
    }

    async fn there(&mut self, searched: bool) -> Result<()> {
        ensure!(
            self.wait("workspace opens", |s| !s.cards().is_empty())
                .await?
        );
        let note = self.update(|s, _, _| {
            let mut cards = s.cards().iter();
            let note = cards.find(|c| matches!(c.kind, CardKind::Note(_)))?;
            Some(s.store.link.content(note.id))
        })?;
        let read = note.context("no note")?.await;
        let kept = matches!(read, Ok(Content::Note(text)) if &*text == NOTE);
        ensure!(record("workspace and note there", kept));
        let page = self.url.clone();
        let kept = self.update(|s, _, _| {
            let mut cards = s.cards().iter();
            cards.any(|c| {
                s.store
                    .address(c.id)
                    .is_some_and(|at| at.starts_with(&*page))
            })
        })?;
        ensure!(record("page there", kept));
        let found = |s: &Shell| {
            s.cards().iter().any(|c| {
                s.subject(c.id).is_some_and(|v| {
                    v.subject
                        .at_address("https://lume.example.org/product0")
                        .is_some()
                })
            })
        };
        ensure!(!searched || self.wait("search there", found).await?);
        Ok(())
    }

    /// The page keeps a cookie and a key of its own, and says what it found.
    async fn page(&mut self, path: &str, says: impl Fn(&str) -> bool) -> Result<()> {
        let id = self.enter(&format!("{}{path}", self.url)).await?;
        let said = self
            .within_seconds("page says what it kept", 30, |s| {
                s.page_state(id).is_some_and(|p| says(&p.title))
            })
            .await?;
        let title = self.update(|s, _, _| s.page_state(id).map(|p| p.title.to_string()))?;
        println!("SEEN page {path:?} says {title:?}");
        ensure!(said);
        self.back().await
    }

    /// Until the script has tried to open another copy beside it.
    async fn stays_open(&mut self) -> Result<()> {
        println!("SEEN open");
        let end = self.out.join("end");
        for _ in 0..600 {
            if end.exists() {
                return Ok(());
            }
            self.pause(100).await;
        }
        anyhow::bail!("nobody ended it")
    }
}
