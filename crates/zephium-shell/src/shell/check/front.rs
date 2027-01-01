//! A page open in front: its tools, reading it, and two side by side.
use super::*;
use zephium_host::page_tools::{PageAsk, Reading};

impl<H: Capture> Check<'_, H> {
    /// A page opened as an address typed in the field opens, and in front.
    pub(super) async fn enter(&mut self, url: &str) -> Result<CardId> {
        let before: Vec<CardId> = self
            .shell
            .read_with(self.cx, |s, _| s.cards().iter().map(|c| c.id).collect())?;
        let url = url.to_owned();
        self.update(move |s, _, cx| {
            s.open_page(url, Origin::Field);
            cx.notify();
        })?;
        let there = |s: &Shell| {
            let mut cards = s.cards().iter().map(|c| c.id);
            cards.find(|id| !before.contains(id))
        };
        ensure!(self.wait("front card", |s| there(s).is_some()).await?);
        let id = self.shell.read_with(self.cx, |s, _| there(s))?;
        let id = id.context("missing card")?;
        if self
            .shell
            .read_with(self.cx, |s, _| s.place.card() == Some(id))?
        {
            ensure!(self.wait_open(id).await?);
        } else {
            ensure!(self.open(id).await?);
        }
        self.wait("front loaded", |s| {
            s.page_state(id)
                .is_some_and(|p| !p.loading && !p.url.is_empty())
        })
        .await?;
        Ok(id)
    }

    /// Escape puts the tool away and leaves the page where it is.
    async fn put_away(&mut self, page: CardId, label: &str) -> Result<()> {
        self.update(|s, w, cx| s.command(Command::Escape, w, cx))?;
        let stayed = self
            .shell
            .read_with(self.cx, |s, _| s.place == Place::Open(page))?;
        ensure!(record(label, stayed));
        // The page is told, and says so in its own time.
        ensure!(
            self.wait("tool gone", |s| s.front.tools.reading.is_none())
                .await?
        );
        Ok(())
    }

    pub(super) async fn front(&mut self) -> Result<()> {
        let before = self.update(|s, _, _| s.cards().iter().map(|c| c.id).collect::<Vec<_>>())?;
        let walked = self.walk_front(false).await;
        self.back().await?;
        // Their addresses are open now, so the field would go to them instead
        // of opening them again. What comes next opens them anew.
        self.update(move |s, w, cx| {
            let made = s.cards().iter().map(|c| c.id);
            let made = made.filter(|id| !before.contains(id)).collect();
            s.remove(made, w, cx);
        })?;
        self.pause(400).await;
        self.update(|s, _, _| s.recall())?;
        let urls = ["long", "workflow"].map(|page| format!("{}{page}", self.url));
        self.wait("pages put away", |s| {
            let Some(view) = &s.everyday.view else {
                return false;
            };
            let open = |url: &String| {
                let known = view.memory.value.pages.at(url);
                known.is_some_and(|page| !page.open.is_empty())
            };
            !urls.iter().any(open)
        })
        .await?;
        walked
    }

    pub(super) async fn walk_front(&mut self, press_only: bool) -> Result<()> {
        let (home, long) = (self.url.clone(), format!("{}long", self.url));
        let first = self.enter(&home).await?;
        #[cfg(windows)]
        self.fullscreen(first).await?;
        let second = self.enter(&long).await?;
        let held = self.update(|s, w, cx| s.pages.borrow().has_keyboard(second, w, cx))?;
        // Nobody types in a window that nobody sees.
        if !std::env::args().any(|flag| flag == "--check-unseen") {
            record("new page has the keyboard before a press", held);
        }
        self.picture("20-front", Some(second)).await?;

        self.update(|s, w, cx| s.find_in_page("Mile", w, cx))?;
        self.wait("find counted", |s| {
            s.front.tools.matches.is_some_and(|(many, _)| many == 40)
        })
        .await?;
        self.picture("21-find", Some(second)).await?;
        self.put_away(second, "find closed alone").await?;

        self.update(|s, _, cx| s.ask_page(PageAsk::Zoom(125), cx))?;
        self.wait("page larger", |s| s.front.tools.zoom == Some(125))
            .await?;
        self.picture("22-larger", Some(second)).await?;
        self.update(|s, _, cx| s.ask_page(PageAsk::ResetZoom, cx))?;

        self.update(|s, _, cx| s.read_source(cx))?;
        self.wait("source", |s| {
            matches!(s.front.tools.reading, Some(Reading::Source { .. }))
        })
        .await?;
        self.picture("23-source", None).await?;
        self.put_away(second, "source closed alone").await?;

        self.beside(first, second, press_only).await?;
        if press_only {
            return Ok(());
        }

        // The check's throwaway profile keeps the reader to the page made for it.
        let walks = self.enter(&format!("{}workflow", self.url)).await?;
        self.update(|s, _, cx| s.ask_page(PageAsk::Reader, cx))?;
        self.wait("reader", |s| {
            matches!(s.front.tools.reading, Some(Reading::Reader(_)))
        })
        .await?;
        self.picture("25-reader", None).await?;
        self.put_away(walks, "reader closed alone").await?;

        // One address of the open web, when the person running this names it.
        if let Ok(site) = std::env::var("ZEPHIUM_CHECK_SITE") {
            let article = self.enter(&site).await?;
            self.pause(2500).await;
            self.picture("26-site", None).await?;
            self.update(|s, w, cx| s.open_both(article, second, w, cx))?;
            self.pause(2500).await;
            self.picture("27-site-beside", None).await?;
        }
        Ok(())
    }

    pub(super) async fn press_page(&mut self, page: CardId, y: f64) -> Result<()> {
        let host = self.host()?;
        self.update(|s, _, cx| {
            let board = s.board.borrow();
            println!(
                "SEEN press y={y} front={} beside={} moving={} travelling={}",
                s.front_card() == Some(page),
                board.beside.is_some(),
                board.first_laid.is_some(),
                s.canvas.read(cx).travelling()
            );
        })?;
        let start = Instant::now();
        let mut waiting = false;
        loop {
            let event = host.borrow().press(page, None, y)?;
            if let Some(send) = event {
                if waiting {
                    println!(
                        "SEEN press cover left after {} ms",
                        start.elapsed().as_millis()
                    );
                }
                self.send_press(send).await?;
                break;
            }
            if !waiting {
                println!("SEEN press waiting for navigation cover");
                waiting = true;
            }
            ensure!(
                start.elapsed() < Duration::from_secs(3),
                "navigation cover still present"
            );
            self.pause(35).await;
        }
        Ok(())
    }

    #[cfg(windows)]
    async fn fullscreen(&mut self, id: CardId) -> Result<()> {
        let before = self.update(|s, w, _| (s.place, s.tools.kept.goal(), w.is_fullscreen()))?;
        // A loaded page can still be on its way to the screen, and takes no
        // press until it is there.
        let since = std::time::Instant::now();
        loop {
            let pressed = self.host()?.borrow().press(id, Some(&self.url), 464.);
            if let Ok(Some(send)) = pressed {
                self.send_press(send).await?;
                break;
            }
            if since.elapsed() > Duration::from_secs(2) {
                pressed?;
                anyhow::bail!("fullscreen page did not paint");
            }
            self.pause(20).await;
        }
        // The page measures its own viewport after the window changes size.
        ensure!(
            self.wait("page fills the screen", |s| {
                s.screen.card() == Some(id)
                    && s.page_state(id).is_some_and(|p| p.title == "Full walk")
            })
            .await?
        );
        record(
            "window fills the screen",
            self.update(|_, w, _| w.is_fullscreen())?,
        );
        self.update(|s, w, cx| s.command(Command::Escape, w, cx))?;
        ensure!(
            self.wait("page gives the screen back", |s| {
                s.screen.card().is_none()
                    && s.page_state(id)
                        .is_some_and(|p| !p.fills_screen && p.title == "Field notes")
            })
            .await?
        );
        let after = self.update(|s, w, _| (s.place, s.tools.kept.goal(), w.is_fullscreen()))?;
        record("same page and sidebar and window", before == after);
        Ok(())
    }

    #[cfg(windows)]
    async fn press_side(&mut self, id: CardId) -> Result<()> {
        let position = self.shell.read_with(self.cx, |s, _| {
            let well = s.well();
            let sides = s.sides(well.size.width.into(), well.size.height.into());
            let (_, room) = sides.iter().find(|(card, _)| *card == id)?;
            // Stay above the links and buttons on the local page.
            Some(well.origin + gpui::point(room.center().x, room.top() + head::bar()))
        })?;
        self.click(position.context("missing page beside")?).await
    }

    async fn beside(&mut self, first: CardId, second: CardId, press_only: bool) -> Result<()> {
        self.update(|s, w, cx| s.command(Command::SideBySide, w, cx))?;
        let both = |s: &Shell| {
            let pages = s.pages.borrow();
            let beside = s.front.beside.as_ref().map(|b| b.card);
            beside == Some(first) && pages.presented(first) && pages.presented(second)
        };
        self.wait("two pages", both).await?;
        self.wait("second page in use", |s| s.front_card() == Some(first))
            .await?;
        // A page that has just come back has no picture yet.
        self.pause(1200).await;
        self.picture("24-beside", Some(first)).await?;
        // The last page opened is on the left. The first is now on the right.
        #[cfg(windows)]
        self.press_side(second).await?;
        #[cfg(target_os = "macos")]
        self.press_page(second, 420.).await?;
        record("press in the second page", true);
        self.wait("a press moves the field", |s| {
            s.front_card() == Some(second) && s.field_side() == -1.
        })
        .await?;
        if press_only {
            return Ok(());
        }
        self.pause(600).await;
        self.picture("24-beside-pressed", Some(second)).await?;
        #[cfg(windows)]
        self.press_side(first).await?;
        #[cfg(target_os = "macos")]
        self.press_page(first, 80.).await?;
        self.wait("the field comes back", |s| s.field_side() == 1.)
            .await?;
        // Closing the one in use leaves the other in front, alone.
        self.update(|s, w, cx| s.command(Command::SideBySide, w, cx))?;
        self.wait("one page again", |s| {
            s.front.beside.is_none() && s.place == Place::Open(second)
        })
        .await?;
        Ok(())
    }
}
