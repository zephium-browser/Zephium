//! The card over a page that plays: each way it comes, stays and goes, by
//! pointer and by keys, and how evenly it moves.
use super::*;
use crate::shell::tools::{card, Tool};
use gpui::{point, Pixels, Point};
use places::Panel;
use zephium_ui::tokens::{size, space};

impl<H: Capture> Check<'_, H> {
    pub(super) fn point_at(&mut self, at: Point<Pixels>) -> Result<()> {
        self.cx
            .update(|w, cx| {
                w.dispatch_event(PicturePointer::movement(at, false), cx);
            })
            .map(|_| ())
    }

    /// Where a tool of the line stands, counted from the top.
    pub(super) fn tool_at(&self, n: f32) -> Result<Point<Pixels>> {
        let top = size::rim() + size::field_bar();
        let down = size::tool() / 2. + size::tool_step() * n;
        Ok(point(size::tools() / 2., top + down))
    }

    async fn gone(&self, label: &str) -> Result<()> {
        ensure!(self.wait(label, |s| !s.card_out()).await?);
        Ok(())
    }

    /// When the screen next takes a picture of the window.
    pub(super) async fn next_frame(&mut self) -> Result<Instant> {
        let (tell, heard) = tokio::sync::oneshot::channel();
        self.cx.update(|w, _| {
            w.on_next_frame(move |_, _| {
                let _ = tell.send(Instant::now());
            })
        })?;
        tokio::time::timeout(Duration::from_secs(5), heard)
            .await
            .context("the window is not on screen")?
            .context("no frame")
    }

    /// How far apart the frames come until everything stands still.
    async fn glide(&mut self, gaps: &mut Vec<f64>) -> Result<()> {
        let mut last = self.next_frame().await?;
        while self.shell.read_with(self.cx, |s, _| {
            s.tools.out.moving() || s.tools.kept.moving()
        })? {
            let now = self.next_frame().await?;
            gaps.push((now - last).as_secs_f64() * 1000.);
            last = now;
        }
        Ok(())
    }

    /// Turns the card one way and the other, and says how far apart the
    /// frames came while it moved.
    async fn moves(
        &mut self,
        label: &str,
        turn: impl Fn(&mut Shell, bool, &mut Context<Shell>),
    ) -> Result<()> {
        let mut gaps = Vec::new();
        let mut held = Vec::new();
        for n in 0..12 {
            self.next_frame().await?;
            self.update(|s, _, cx| turn(s, n % 2 == 0, cx))?;
            let before = gaps.len();
            self.glide(&mut gaps).await?;
            let long = |(i, gap): (usize, &f64)| (*gap > 25.).then_some((n, i));
            held.extend(gaps[before..].iter().enumerate().filter_map(long));
            self.pause(150).await;
        }
        gaps.sort_by(f64::total_cmp);
        ensure!(!gaps.is_empty(), "it didn't move");
        let (n, median) = (gaps.len(), gaps[gaps.len() / 2]);
        let late = gaps.iter().filter(|gap| **gap > median * 1.5).count();
        println!(
            "SEEN {label}, {n} frames, median {median:.1} p95 {:.1} worst {:.1} ms, {late} late {held:?}",
            gaps[n * 95 / 100],
            gaps[n - 1]
        );
        Ok(())
    }

    /// Moving the page a little asks it how evenly it played since last time.
    async fn played(&mut self, id: CardId, scroll: i32, label: &str) -> Result<()> {
        let before = self
            .shell
            .read_with(self.cx, |s, _| s.page_state(id).map(|p| p.title.clone()))?;
        let at = PagePosition {
            scroll,
            zoom_percent: 100,
        };
        self.host()?.borrow().move_page(id, at)?;
        let told = self
            .wait(label, |s| {
                s.page_state(id).map(|p| p.title.clone()) != before
            })
            .await?;
        ensure!(told);
        let title = self
            .shell
            .read_with(self.cx, |s, _| s.page_state(id).map(|p| p.title.clone()))?;
        println!("SEEN {label}, {}", title.unwrap_or_default());
        Ok(())
    }

    pub(super) async fn card(&mut self) -> Result<()> {
        let page = self.enter(&format!("{}playing", self.url)).await?;
        let whole = self.cx.update(|w, _| w.viewport_size())?;
        let over_page = point(whole.width * 0.7, whole.height / 2.);
        let on_card = self
            .update(|s, _, _| card(whole, s.tools.width()))?
            .center();
        self.point_at(over_page)?;

        // Kept, it is hidden by its key, and the page takes its room.
        let mut first = Vec::new();
        self.next_frame().await?;
        self.key(key!("shift-s"))?;
        self.glide(&mut first).await?;
        println!("SEEN the first way in, frames {first:.1?} ms");
        ensure!(
            self.wait("hidden by key", |s| !s.keeps_card() && !s.card_out())
                .await?
        );
        let line = self.tool_at(0.)?;
        let pointer = |position| {
            Some(PicturePointer {
                position,
                pressed: false,
            })
        };
        self.picture_with("card-hidden", Some(page), None, pointer(over_page))
            .await?;

        // The pointer brings it, holds it and lets it go, over a page.
        self.point_at(line)?;
        ensure!(self.wait("comes for the pointer", Shell::card_over).await?);
        first.clear();
        self.glide(&mut first).await?;
        println!("SEEN the first way out, frames {first:.1?} ms");
        self.point_at(on_card)?;
        self.pause(1500).await;
        let stays = self.shell.read_with(self.cx, |s, _| s.card_over())?;
        ensure!(record("stays under the pointer", stays));
        self.picture_with("card-over-page", Some(page), None, pointer(on_card))
            .await?;
        self.point_at(on_card)?;
        self.pause(200).await;
        self.point_at(over_page)?;
        self.gone("goes with the pointer").await?;

        // A press on a tool, and words in its line. The page gets none.
        let tasks = self.tool_at(1.)?;
        self.point_at(tasks)?;
        self.click(tasks).await?;
        ensure!(
            self.wait("tool by a press", |s| s.card_over()
                && s.card_shows(Panel::Tasks))
                .await?
        );
        // It has to be on screen before a press can reach it.
        self.pause(300).await;
        let field = self.update(|s, _, _| card(whole, s.tools.width()))?;
        let field = point(
            field.center().x,
            field.top() + space::s4() + size::table_row() + space::s24(),
        );
        self.point_at(field)?;
        self.click(field).await?;
        self.pause(100).await;
        for key in ["t", "e", "a"] {
            self.key(key)?;
        }
        let words = self.update(|s, _, cx| s.line_at_hand(cx))?;
        ensure!(record("words in the card", words.as_deref() == Some("tea")));
        self.point_at(over_page)?;
        self.pause(1500).await;
        let held = self.shell.read_with(self.cx, |s, _| s.card_over())?;
        ensure!(record("words hold it", held));
        self.picture_with("card-writing", Some(page), None, pointer(over_page))
            .await?;
        self.key("escape")?;
        self.gone("goes by escape").await?;
        self.pause(100).await;
        let back = self.update(|s, w, cx| s.pages.borrow().has_keyboard(page, w, cx))?;
        ensure!(record("the page has the keyboard again", back));

        // Its key brings it too, and takes it away.
        self.key(key!("shift-e"))?;
        ensure!(
            self.wait("tool by key", |s| s.card_over()
                && s.card_shows(Panel::Notes))
                .await?
        );
        self.pause(1500).await;
        let waits = self.shell.read_with(self.cx, |s, _| s.card_over())?;
        ensure!(record("by key it waits for the pointer", waits));
        self.picture("card-notes", Some(page)).await?;
        self.key(key!("shift-e"))?;
        self.gone("goes by its key").await?;

        // Kept and hidden by the button in the corner, and by its key.
        let corner = self.update(|s, w, _| s.corner_middle(w))?;
        self.point_at(line)?;
        ensure!(self.wait("comes again", Shell::card_over).await?);
        self.point_at(corner)?;
        self.click(corner).await?;
        ensure!(
            self.wait("kept by the button", |s| s.keeps_card() && !s.card_over())
                .await?
        );
        self.click(corner).await?;
        self.point_at(over_page)?;
        self.gone("hidden by the button").await?;
        self.key(key!("shift-s"))?;
        ensure!(
            self.wait("kept by key", |s| s.keeps_card() && !s.card_over())
                .await?
        );

        // Each tool whole in the middle, with its list in the card.
        for (tool, panel, name) in [
            (Tool::Notes, Panel::Notes, "card-whole-notes"),
            (Tool::Time, Panel::Time, "card-whole-time"),
            (Tool::Tasks, Panel::Tasks, "card-whole"),
        ] {
            self.update(|s, _, cx| {
                s.turn_card_to(tool, cx);
                s.split_panel(panel, cx);
            })?;
            ensure!(self.wait(name, |s| s.lists_in_card(panel)).await?);
            self.picture(name, None).await?;
        }
        for _ in 0..8 {
            if self
                .shell
                .read_with(self.cx, |s, _| s.places.open.is_none())?
            {
                break;
            }
            self.key("escape")?;
            self.pause(100).await;
        }
        ensure!(
            self.wait("back over the page", |s| s.places.open.is_none())
                .await?
        );
        self.update(|s, _, cx| s.turn_card_to(Tool::Home, cx))?;
        self.picture("card-kept", Some(page)).await?;

        // How it moves over the page, and as the page makes room for it.
        self.point_at(over_page)?;
        self.played(page, 40, "page before").await?;
        self.moves("keeping and hiding", |s, on, cx| s.keep_card(!on, cx))
            .await?;
        self.played(page, 80, "page while it makes room").await?;
        self.update(|s, _, cx| s.keep_card(false, cx))?;
        self.pause(600).await;
        self.played(page, 120, "page at rest").await?;
        self.moves("coming and going", |s, on, cx| {
            if on {
                s.turn_card_to(Tool::Home, cx);
            } else {
                s.go_in(cx);
            }
        })
        .await?;
        self.played(page, 160, "page under the card").await?;
        self.update(|s, _, cx| s.keep_card(true, cx))?;
        Ok(())
    }
}
