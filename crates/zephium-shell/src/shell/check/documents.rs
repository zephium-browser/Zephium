//! Only the generated local fixtures. Never send input to a locked document.
use super::*;
use zephium_host::documents::Problem;

#[derive(Clone, Copy)]
struct Ticket {
    left: f64,
    top: f64,
    unit: f64,
}

impl Ticket {
    // The top band in the fixture is 360 by 80 PDF points.
    fn locate(bytes: &[u8], changed: bool) -> Option<Self> {
        let image = media::pixels(bytes, 1280)?;
        let (width, height) = image.dimensions();
        let mut left = width;
        let mut right = 0;
        let mut top = height;
        let mut count = 0;
        for (x, y, p) in image.enumerate_pixels() {
            let [r, g, b, _] = p.0;
            let inside = if changed {
                (130..180).contains(&r) && (25..70).contains(&g) && b < 50
            } else {
                (12..43).contains(&r)
                    && (40..72).contains(&g)
                    && (46..82).contains(&b)
                    && g > r + 12
            };
            if inside {
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                count += 1;
            }
        }
        let span = right.checked_sub(left)?;
        if span < width / 5 || count < span * span / 10 {
            return None;
        }
        let scale = 1. / f64::from(width);
        Some(Self {
            left: f64::from(left) * scale,
            top: f64::from(top) * scale,
            unit: f64::from(span) * scale / 360.,
        })
    }

    fn point(self, width: f64, x: f64, y: f64) -> (f64, f64) {
        (
            width * (self.left + (x - 30.) * self.unit),
            width * (self.top + (580. - y) * self.unit),
        )
    }
}

/// Whether the page says its file can't be opened.
fn damaged(s: &Shell, page: CardId) -> bool {
    s.page_state(page)
        .is_some_and(|p| p.failed && p.document_error == Some(Problem::Invalid))
}

impl<H: Capture> Check<'_, H> {
    async fn pdf_open(&mut self, path: PathBuf) -> Result<CardId> {
        let old = self.update(|s, _, _| s.open_page_id())?;
        self.update(|s, _, _| s.open_document(path, (0, 0)))?;
        ensure!(
            self.wait("document opened", |s| s.open_page_id() != old
                && s.open_page_id().is_some_and(|id| s.local_pdf(id)))
                .await?
        );
        self.update(|s, _, _| s.open_page_id())?
            .context("missing document")
    }

    async fn ticket(&mut self, id: CardId, changed: bool) -> Result<Option<Ticket>> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(12) {
            let frame = self
                .host()?
                .borrow()
                .previews(None)
                .ok()
                .and_then(|frames| frames.into_iter().find(|f| f.id == id));
            if let Some(frame) = frame
                && let Ok(Ok(Some(bytes))) =
                    tokio::time::timeout(Duration::from_secs(2), frame.receive).await
                && let Some(ticket) =
                    tokio::task::spawn_blocking(move || Ticket::locate(&bytes, changed)).await?
                && self.update(|s, _, _| {
                    s.page_state(id)
                        .is_some_and(|p| p.navigation == Some(frame.navigation))
                        && s.place == Place::Open(id)
                })?
            {
                return Ok(Some(ticket));
            }
            self.pause(40).await;
        }
        Ok(None)
    }

    async fn pdf_click(&mut self, id: CardId, ticket: Ticket, x: f64, y: f64) -> Result<()> {
        let width = self
            .update(|s, w, _| {
                s.opening_page(w)
                    .filter(|(card, _)| *card == id)
                    .map(|(_, b)| f64::from(f32::from(b.size.width)))
            })?
            .context("missing page")?;
        let (x, y) = ticket.point(width, x, y);
        self.host()?.borrow().click_at(id, x, y)?;
        self.pause(220).await;
        Ok(())
    }

    async fn pdf_close(&mut self, id: CardId) -> Result<()> {
        self.update(|s, w, cx| s.remove(vec![id], w, cx))?;
        ensure!(
            self.wait("closed without question", |s| s.card(id).is_none()
                && s.asking.is_empty())
                .await?
        );
        Ok(())
    }

    pub(super) async fn documents(&mut self) -> Result<()> {
        let root = std::env::temp_dir().join("cases");
        let ticket = root.join("Ticket.pdf");
        self.update(|s, w, cx| {
            s.set_travel(Duration::ZERO, cx);
            w.activate_window();
        })?;
        self.host()?.borrow_mut().hold_active();
        if std::env::var("ZEPHIUM_DOCUMENT_STAGE").as_deref() == Ok("restart") {
            let id = self
                .update(|s, _, _| {
                    s.store
                        .state
                        .canvas
                        .documents
                        .iter()
                        .find_map(|(&id, doc)| (doc.path == ticket).then_some(id))
                })?
                .context("missing restored ticket")?;
            self.update(|s, w, cx| {
                if s.open_page_id() != Some(id) {
                    s.open(id, w, cx)
                }
            })?;
            record(
                "restart first page",
                self.ticket(id, false).await?.is_some(),
            );
            self.wait("restart zoom", |s| {
                s.page_zoom() > 100 && s.edited_pdfs().is_empty()
            })
            .await?;
            self.picture("documents-restart", Some(id)).await?;
            return self.pdf_close(id).await;
        }
        println!("PDF baseline");
        self.pause(500).await;
        let start = Instant::now();
        let big = self.pdf_open(root.join("Manual.PDF")).await?;
        let visible = self.ticket(big, false).await?.is_some();
        let ms = start.elapsed().as_millis();
        println!("PDF large {ms} ms");
        record("large first page", visible);
        record("large within two seconds", visible && ms <= 2000);
        self.pause(1000).await;
        println!("PDF loaded");
        self.picture("documents-manual", Some(big)).await?;
        // Leave the renderer alive for the process sampler on slow PCs.
        #[cfg(windows)]
        self.pause(5000).await;
        self.pdf_close(big).await?;

        let start = Instant::now();
        let id = self.pdf_open(ticket.clone()).await?;
        let first = self.ticket(id, false).await?;
        println!("PDF small {} ms", start.elapsed().as_millis());
        record("small first page", first.is_some());
        self.picture("documents-ticket", Some(id)).await?;
        self.update(|s, w, cx| s.find_in_page("conditions", w, cx))?;
        self.wait("count", |s| matches!(s.front.tools.matches, Some((2, _))))
            .await?;
        let active = self.update(|s, _, cx| {
            let active = s.front.tools.matches;
            s.find_next(true, cx);
            active
        })?;
        self.pause(450).await;
        let moved = self.update(|s, _, _| {
            s.front
                .tools
                .matches
                .is_some_and(|m| m.0 == 2 && m.1.is_some() && Some(m) != active)
        })?;
        // A viewer that reports only the count must actually reveal page two.
        record("next match", moved || self.pdf_second_page(id).await?);
        self.update(|s, w, cx| {
            s.end_find(w, cx);
            s.zoom_keys(Some(true), cx);
        })?;
        self.wait("zoom", |s| {
            s.page_zoom() > 100 && s.edited_pdfs().is_empty()
        })
        .await?;
        let left = self.update(|s, _, _| s.page_zoom())?;
        // As a person leaves it: the whole card is what they come back to.
        self.back().await?;
        self.pause(300).await;
        record(
            "card whole after leaving",
            self.update(|s, _, cx| {
                let camera = s.canvas.read(cx).camera();
                s.card(id)
                    .is_some_and(|c| camera::shows(camera, c.bounds.rect(), s.area()))
            })?,
        );
        self.wait("cover ready", |s| {
            s.board.borrow().media.picture(id).is_some()
        })
        .await?;
        self.picture("documents-card", None).await?;
        self.update(|s, _, _| {
            if let Some(main) = &s.pages.borrow().main {
                main.borrow_mut().rest_documents(true)
            }
        })?;
        self.wait("rested", |s| !s.pages.borrow().retains_page(id))
            .await?;
        self.open(id).await?;
        let drawn = self.ticket(id, false).await?.is_some();
        // The bar follows once the viewer has taken the size.
        let said = self
            .wait("returned zoom", |s| s.page_zoom() == left)
            .await?;
        record("returned", drawn && said);
        self.update(|s, _, cx| s.zoom_keys(None, cx))?;
        self.wait("actual size", |s| s.page_zoom() == 100).await?;

        let file = self
            .update(|s, _, _| {
                s.pages
                    .borrow()
                    .main
                    .as_ref()?
                    .borrow()
                    .document(id)
                    .cloned()
            })?
            .context("missing open file")?;
        let dir = tokio::task::spawn_blocking(move || -> std::io::Result<_> {
            let dir = tempfile::tempdir()?;
            let copy = dir.path().join("Copy.pdf");
            file.copy_to(&copy)?;
            let same = std::fs::read(&copy)? == std::fs::read(&ticket)?;
            Ok((dir, copy, same))
        })
        .await??;
        record("copy", dir.2);
        let copy = self.pdf_open(dir.1.clone()).await?;
        let _ = self.ticket(copy, false).await?;
        let (dest, change) = (dir.1.clone(), root.join("Changed.pdf"));
        tokio::task::spawn_blocking(move || std::fs::copy(change, dest)).await??;
        self.update(|s, w, cx| s.reload_page(copy, false, w, cx))?;
        record(
            "changed on reload",
            self.ticket(copy, true).await?.is_some()
                && self.update(|s, _, _| s.asking.is_empty())?,
        );
        self.pdf_close(copy).await?;

        self.pdf_cut(root.join("Manual.PDF"), dir.0.path().join("Cut.pdf"))
            .await?;

        for (name, label) in [
            ("Scan.pdf", "scan"),
            ("Broken.pdf", "broken"),
            ("Locked.pdf", "locked"),
            ("Wrong.pdf", "disguised file"),
        ] {
            let page = self.pdf_open(root.join(name)).await?;
            let shown = |s: &Shell| s.pages.borrow().presented(page);
            match label {
                "broken" => self.pdf_refused(page, label).await?,
                "disguised file" => {
                    self.wait(label, |s| damaged(s, page)).await?;
                }
                _ => {
                    self.wait(label, shown).await?;
                }
            }
            if matches!(label, "scan" | "locked") {
                // Past both looks and the system's answer.
                self.pause(4000).await;
                let failed = self.update(|s, _, _| s.page_state(page).is_some_and(|p| p.failed))?;
                record(&format!("{label} not called broken"), !failed);
            }
            self.picture(&format!("documents-{}", label.replace(' ', "-")), None)
                .await?;
            self.pdf_close(page).await?;
        }
        let before = self.update(|s, w, cx| {
            let before = s.cards().iter().map(|c| c.id).collect::<Vec<_>>();
            s.drop_files_at(vec![root.join("Wrong.txt")], Point::new(0., 0.), w, cx);
            before
        })?;
        self.wait("wrong ending", |s| {
            s.cards().iter().any(|c| {
                !before.contains(&c.id) && matches!(c.kind, CardKind::File(_)) && !s.local_pdf(c.id)
            })
        })
        .await?;
        self.open(id).await?;
        if let Some(band) = self.ticket(id, false).await? {
            let n = self.update(|s, _, _| s.cards().len())?;
            self.pdf_click(id, band, 300., 405.).await?;
            self.pdf_click(id, band, 300., 480.).await?;
            record(
                "only deliberate link",
                self.update(|s, _, _| {
                    s.cards().len() == n && s.asking.is_empty() && s.pages.borrow().presented(id)
                })?,
            );
            self.pdf_click(id, band, 100., 406.).await?;
            let link = format!("{}link", self.url);
            self.wait("ordinary link", |s| {
                s.cards().len() == n + 1
                    && s.cards()
                        .iter()
                        .any(|c| !s.local_pdf(c.id) && s.store.address(c.id) == Some(link.as_str()))
            })
            .await?;
            self.open(id).await?;
            self.pdf_click(id, band, 110., 446.).await?;
            ensure!(
                self.wait("form has keyboard", |s| {
                    s.pages.borrow().native_keyboard(id)
                })
                .await?
            );
            let send = self.update(|s, _, _| s.pages.borrow().letter(id, 'a'))??;
            send();
            ensure!(
                self.wait("input reached document", |s| s
                    .edited_pdfs()
                    .iter()
                    .any(|e| e.0 == id))
                    .await?
            );
            self.update(|s, w, cx| s.leave_card(true, w, cx))?;
            self.pause(200).await;
            record(
                "written document stays awake",
                self.update(|s, _, _| {
                    let pages = s.pages.borrow();
                    if let Some(main) = &pages.main {
                        main.borrow_mut().rest_documents(true)
                    }
                    pages.retains_page(id) && !s.edited_pdfs().is_empty()
                })?,
            );
            self.open(id).await?;
            self.update(|s, w, cx| s.remove(vec![id], w, cx))?;
            ensure!(
                self.wait("question after typing", |s| s
                    .asking
                    .iter()
                    .any(|a| a.card == id && a.pdf.is_some()))
                    .await?
            );
            self.picture("documents-after-typing", None).await?;
            self.update(|s, _, cx| s.answer(Answer::Cancel, cx))?;
            self.update(|s, w, cx| s.reload_page(id, false, w, cx))?;
            self.update(|s, _, cx| s.answer(Answer::Proceed, cx))?;
            self.wait("reload clears edits", |s| {
                s.edited_pdfs().is_empty() && s.pages.borrow().presented(id)
            })
            .await?;
            self.update(|s, _, cx| s.zoom_keys(Some(true), cx))?;
            self.wait("zoom before restart", |s| s.page_zoom() > 100)
                .await?;
            self.pause(450).await;
        }
        Ok(())
    }

    /// A damaged file gets our sentence. The other viewer has words of its own
    /// for one, so there it is only noted whose are shown.
    async fn pdf_refused(&mut self, page: CardId, label: &str) -> Result<()> {
        if !cfg!(windows) {
            self.within_seconds(label, 20, |s| damaged(s, page)).await?;
            return Ok(());
        }
        self.wait(label, |s| {
            damaged(s, page) || s.pages.borrow().presented(page)
        })
        .await?;
        self.pause(4000).await;
        let by = if self.update(|s, _, _| damaged(s, page))? {
            "us"
        } else {
            "viewer"
        };
        println!("PDF {label} told by {by}");
        Ok(())
    }

    /// The file is cut short under an open page. No page is lost over it, and
    /// loading it again says what became of it.
    async fn pdf_cut(&mut self, from: PathBuf, cut: PathBuf) -> Result<()> {
        let other = self.enter(&format!("{}long", self.url)).await?;
        let to = cut.clone();
        tokio::task::spawn_blocking(move || std::fs::copy(from, to)).await??;
        let page = self.pdf_open(cut.clone()).await?;
        let _ = self.ticket(page, false).await?;
        std::fs::OpenOptions::new()
            .write(true)
            .open(&cut)?
            .set_len(100)?;
        // Makes the viewer draw again, down to the page it had not shown.
        self.update(|s, w, cx| {
            s.zoom_keys(Some(true), cx);
            s.find_in_page("conditions", w, cx);
        })?;
        self.wait("count after cut", |s| {
            matches!(s.front.tools.matches, Some((2, _)))
        })
        .await?;
        self.update(|s, _, cx| s.find_next(true, cx))?;
        self.pause(1500).await;
        self.picture("documents-cut", None).await?;
        let kept = self.update(|s, _, _| {
            let crashed = s.board.borrow().crashed.clone();
            s.pages.borrow().retains_page(other)
                && !crashed.contains(&other)
                // A page that stopped says so itself and offers to load again.
                && (crashed.contains(&page) || s.pages.borrow().presented(page))
        })?;
        record("cut file loses no page", kept);
        self.update(|s, w, cx| {
            s.end_find(w, cx);
            s.zoom_keys(None, cx);
            s.reload_page(page, false, w, cx);
        })?;
        self.pdf_refused(page, "cut file told on reload").await?;
        self.pdf_close(page).await?;
        self.pdf_close(other).await
    }

    async fn pdf_second_page(&self, id: CardId) -> Result<bool> {
        let frame = self
            .host()?
            .borrow()
            .previews(None)
            .ok()
            .and_then(|v| v.into_iter().find(|f| f.id == id));
        let Some(frame) = frame else { return Ok(false) };
        let Ok(Ok(Some(bytes))) = tokio::time::timeout(Duration::from_secs(2), frame.receive).await
        else {
            return Ok(false);
        };
        Ok(tokio::task::spawn_blocking(move || Ticket::locate(&bytes, true).is_some()).await?)
    }
}
