//! A page open in front: its tools, reading it, and two side by side.
use super::*;
use zephium_host::page_tools::{PageAsk, Reading};

impl<H: Capture> Check<'_, H> {
    /// A page opened as an address typed in the field opens, and in front.
    async fn enter(&mut self, url: &str) -> Result<CardId> {
        let wanted = url.to_owned();
        let open = wanted.clone();
        self.update(move |s, _, cx| {
            s.open_page(open, Origin::Field);
            cx.notify();
        })?;
        let there = |s: &Shell| {
            let mut cards = s.cards().iter().map(|c| c.id);
            cards.find(|id| s.store.address(*id).is_some_and(|u| u == wanted))
        };
        ensure!(self.wait("front card", |s| there(s).is_some()).await?);
        let id = self.shell.read_with(self.cx, |s, _| there(s))?;
        let id = id.context("missing card")?;
        ensure!(self.open(id).await?);
        self.wait("front loaded", |s| {
            s.page_state(id)
                .is_some_and(|p| !p.loading && !p.url.is_empty())
        })
        .await?;
        Ok(id)
    }

    pub(super) async fn front(&mut self) -> Result<()> {
        let (home, long) = (self.url.clone(), format!("{}long", self.url));
        let first = self.enter(&home).await?;
        let second = self.enter(&long).await?;
        self.picture("20-front", Some(second)).await?;

        self.update(|s, w, cx| s.find_in_page("Mile", w, cx))?;
        self.wait("find counted", |s| {
            s.front.tools.matches.is_some_and(|(many, _)| many == 40)
        })
        .await?;
        self.picture("21-find", Some(second)).await?;
        self.update(|s, w, cx| s.command(Command::Escape, w, cx))?;
        let stayed = self
            .shell
            .read_with(self.cx, |s, _| s.place == Place::Open(second))?;
        record("find closed alone", stayed);

        self.update(|s, _, cx| s.ask_page(PageAsk::Zoom(125), cx))?;
        self.wait("page larger", |s| s.front.tools.zoom == Some(125))
            .await?;
        self.picture("22-larger", Some(second)).await?;
        self.update(|s, _, cx| s.ask_page(PageAsk::ResetZoom, cx))?;

        self.update(|s, _, cx| s.read_page(cx))?;
        self.wait("reader", |s| {
            matches!(s.front.tools.reading, Some(Reading::Reader(_)))
        })
        .await?;
        self.picture("23-reader", None).await?;
        self.update(|s, w, cx| s.command(Command::Escape, w, cx))?;
        self.update(|s, _, cx| s.read_source(cx))?;
        self.wait("source", |s| {
            matches!(s.front.tools.reading, Some(Reading::Source { .. }))
        })
        .await?;
        self.picture("24-source", None).await?;
        self.update(|s, w, cx| s.command(Command::Escape, w, cx))?;

        self.update(|s, w, cx| s.command(Command::SideBySide, w, cx))?;
        let both = |s: &Shell| {
            let pages = s.pages.borrow();
            let beside = s.front.beside.as_ref().map(|b| b.card);
            beside == Some(first) && pages.presented(first) && pages.presented(second)
        };
        self.wait("two pages", both).await?;
        self.picture("25-beside", Some(first)).await?;
        self.update(|s, w, cx| s.command(Command::SideBySide, w, cx))?;
        self.wait("one page again", |s| {
            s.front.beside.is_none() && s.place == Place::Open(second)
        })
        .await?;
        // One address of the open web, when the person running this names it.
        if let Ok(site) = std::env::var("ZEPHIUM_CHECK_SITE") {
            self.enter(&site).await?;
            self.pause(4000).await;
            self.picture("26-site", None).await?;
        }
        self.back().await
    }
}
