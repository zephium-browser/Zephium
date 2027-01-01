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
        let again = match std::env::var("ZEPHIUM_CHECK_STAGE")?.as_str() {
            "first" => false,
            "again" => true,
            _ => return self.stays_open().await,
        };
        if again {
            let note = self.update(|s, _, _| {
                let mut cards = s.cards().iter();
                let note = cards.find(|c| matches!(c.kind, CardKind::Note(_)))?;
                Some(s.store.link.content(note.id))
            })?;
            let read = note.context("no note")?.await;
            let kept = matches!(read, Ok(Content::Note(text)) if &*text == NOTE);
            ensure!(record("workspace and note there", kept));
        } else {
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
        }
        // The page keeps a cookie and a key of its own, and says what it found.
        let id = self.enter(&self.url.clone()).await?;
        let says = if again { "Opened again" } else { "Locked away" };
        ensure!(
            self.within_seconds("page opens what it locked away", 30, |s| {
                s.page_state(id).is_some_and(|p| p.title == says)
            })
            .await?
        );
        Ok(())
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
