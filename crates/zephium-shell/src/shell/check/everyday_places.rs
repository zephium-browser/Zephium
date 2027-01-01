//! Follow the actual button bounds and dispatch keys through the focused input.
use super::*;
use places::{listed::Of, Panel};
use zephium_core::product::TaskState;

impl<H: Capture> Check<'_, H> {
    async fn place_control(&mut self, panel: Panel) -> Result<()> {
        self.update(|s, _, cx| {
            s.places.control.set(None);
            // Opened again it would leave the report it shows.
            if s.places.open != Some(panel) {
                s.show_panel(Some(panel), cx);
            }
            cx.notify();
        })?;
        self.pause(300).await;
        let center = self
            .update(|s, _, _| s.places.control.take())?
            .context("missing place control")?;
        self.click(center).await
    }

    pub(super) async fn everyday_places(&mut self) -> Result<()> {
        self.update(|s, _, cx| s.split_panel(Panel::Tasks, cx))?;
        self.update(|s, _, cx| s.show_panel(Some(Panel::Notes), cx))?;
        self.pause(500).await;
        self.update(|s, w, cx| s.start_note("", w, cx))?;
        ensure!(
            self.wait("blank notebook", |s| s.places.shows_text(""))
                .await?
        );
        self.key("/")?;
        self.key("q")?;
        self.key("enter")?;
        self.key("a")?;
        ensure!(
            self.wait("slash quote", |s| s.places.shows_text("> a"))
                .await?
        );
        self.key(key!("z"))?;
        ensure!(
            self.wait("undo note text", |s| s.places.shows_text("> "))
                .await?
        );
        self.key(if cfg!(windows) {
            "ctrl-y"
        } else {
            "cmd-shift-z"
        })?;
        ensure!(
            self.wait("redo note text", |s| s.places.shows_text("> a"))
                .await?
        );
        self.key(if cfg!(windows) {
            "ctrl-alt-2"
        } else {
            "cmd-alt-2"
        })?;
        ensure!(
            self.wait("heading shortcut", |s| s.places.shows_text("## a"))
                .await?
        );
        self.picture("places-notes", None).await?;
        let note = "# Coastal journal\nA walking guide to the northern shore.\n\n## In the field\n- Photograph the pier at low tide\n- Mark the path to the lighthouse\n\n> Follow the old steps down to the sea.\n\n## Next edition";
        self.update(|s, w, cx| s.write_paragraph(note, w, cx))?;
        ensure!(
            self.wait("formatted note", |s| s.places.shows_text(note))
                .await?
        );
        self.picture("places-writing", None).await?;

        self.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
        self.pause(300).await;
        self.update(|s, w, cx| s.write_in_place("Review sketches today", w, cx))?;
        self.key("enter")?;
        let state = |s: &Shell| {
            s.store
                .state
                .attention
                .tasks
                .values()
                .find(|(t, _)| t.title == "Review sketches")
                .map(|(t, _)| t.state)
        };
        ensure!(
            self.wait("saved board task", |s| state(s).is_some())
                .await?
        );
        self.pause(500).await;
        let board = self
            .update(|s, _, _| s.places.control.take())?
            .context("missing board button")?;
        self.click(board).await?;
        ensure!(
            self.wait("board opened", |s| s.places.board_ready())
                .await?
        );
        self.key("down")?;
        self.key("right")?;
        ensure!(
            self.wait("moved to active", |s| state(s) == Some(TaskState::Running))
                .await?
        );
        self.picture("places-board", None).await?;

        self.update(|s, w, cx| s.write_in_place("Send proofs today", w, cx))?;
        self.key("enter")?;
        ensure!(
            self.wait("second board task", |s| s
                .store
                .state
                .attention
                .tasks
                .values()
                .any(|(t, _)| t.title == "Send proofs"))
                .await?
        );
        let list = self
            .update(|s, _, _| s.places.control.take())?
            .context("missing task list button")?;
        self.click(list).await?;
        ensure!(
            self.wait("two tasks today", |s| s.places.first_pair().is_some())
                .await?
        );
        let [first, next] = self
            .update(|s, _, _| s.places.first_pair())?
            .context("missing tasks")?;
        // Tasks change places within a group: both are being done for this.
        let doing = |s: &Shell| {
            let tasks = s.store.state.attention.tasks.values();
            tasks.filter(|(t, _)| t.state == TaskState::Running).count()
        };
        let to = zephium_core::product::TaskChange::MoveTo;
        self.update(|s, _, cx| s.drop_task(next, to(TaskState::Running), cx))?;
        ensure!(self.wait("two being done", |s| doing(s) == 2).await?);
        self.pause(300).await;
        // Whichever it stood on before, this is the last one.
        self.key("down")?;
        self.key("down")?;
        self.key(if cfg!(windows) {
            "ctrl-alt-up"
        } else {
            "cmd-alt-up"
        })?;
        ensure!(
            self.wait("reordered by keyboard", |s| s.places.first_pair()
                == Some([next, first]))
                .await?
        );
        self.picture("places-order", None).await?;
        self.update(|s, _, cx| s.drop_task(next, to(TaskState::Ready), cx))?;
        ensure!(self.wait("one being done", |s| doing(s) == 1).await?);
        ensure!(
            self.wait("matching task count", |s| s.task_count().as_deref()
                == Some("2"))
                .await?
        );
        self.place_control(Panel::Tasks).await?;
        ensure!(
            self.wait("two on board", |s| s.places.board_counts()
                == Some([1, 1, 0, 0]))
                .await?
        );
        for (i, title) in [
            "Confirm print run",
            "Choose cover photograph",
            "Update the route map",
            "Check tide tables",
            "Write captions",
            "Book the studio",
        ]
        .into_iter()
        .enumerate()
        {
            self.update(|s, w, cx| s.write_in_place(&format!("{title} today"), w, cx))?;
            self.key("enter")?;
            ensure!(
                self.wait("added to board", |s| s
                    .places
                    .board_counts()
                    .is_some_and(|counts| counts.iter().sum::<usize>() == i + 3))
                    .await?
            );
        }
        for (title, state, counts) in [
            ("Choose cover photograph", TaskState::Running, [6, 2, 0, 0]),
            ("Confirm print run", TaskState::Waiting, [5, 2, 1, 0]),
            ("Book the studio", TaskState::Waiting, [4, 2, 2, 0]),
        ] {
            let id = self
                .update(|s, _, _| {
                    s.store
                        .state
                        .attention
                        .tasks
                        .values()
                        .find(|(t, _)| t.title == title)
                        .map(|(t, _)| t.id)
                })?
                .context("missing board task")?;
            self.update(|s, _, cx| {
                s.drop_task(id, zephium_core::product::TaskChange::MoveTo(state), cx)
            })?;
            ensure!(
                self.wait("board columns", |s| s.places.board_counts() == Some(counts))
                    .await?
            );
        }
        self.picture("places-eight", None).await?;
        self.update(|s, _, cx| s.record_time(true, cx))?;
        ensure!(
            self.wait("recording enabled", Shell::recording_time)
                .await?
        );
        self.pause(450).await;
        self.update(|s, _, cx| {
            s.show_panel(Some(Panel::Time), cx);
            s.show_time_spent(true, cx);
        })?;
        ensure!(
            self.wait("time recorded today", Shell::recorded_today)
                .await?
        );
        self.picture("places-recorded", None).await?;
        self.update(|s, _, cx| s.record_time(false, cx))?;
        ensure!(
            self.wait("recording disabled", |s| !s.recording_time())
                .await?
        );
        self.place_control(Panel::Time).await?;
        ensure!(
            self.wait("earlier time report", |s| s.places.earlier_report())
                .await?
        );
        self.picture("places-time", None).await?;
        self.update(|s, _, cx| s.show_panel(Some(Panel::Bookmarks), cx))?;
        self.pause(300).await;
        self.update(|s, w, cx| {
            s.prompt_address(Of::Bookmarks, w, cx);
            s.write_in_place("https://reading.example/", w, cx)
        })?;
        self.key("enter")?;
        ensure!(
            self.wait("saved typed bookmark", |s| s
                .kept_pages()
                .iter()
                .any(|b| b.url.as_deref() == Some("https://reading.example/")))
                .await?
        );
        self.picture("places-bookmarks", None).await?;
        self.key("escape")?;
        Ok(())
    }

    /// A bookmark goes and comes back: first one whose page was opened and is
    /// closed, then one of a page that stood nowhere but there.
    pub(super) async fn kept_goes(&mut self) -> Result<()> {
        self.host()?.borrow_mut().hold_active();
        let opened = format!("{}long", self.url);
        let page = self.enter(&opened).await?;
        self.pause(3000).await;
        self.back().await?;
        for (url, page) in [(opened, Some(page)), (format!("{}never", self.url), None)] {
            let is_kept = |s: &Shell| s.kept_page(&url).is_some();
            let add = zephium_host::bookmarks::BookmarkAsk::Add {
                parent: None,
                title: "A long walk".into(),
                url: url.clone(),
            };
            self.update(|s, _, cx| {
                s.browse(zephium_host::contract::Ask::Bookmarks(add), cx);
            })?;
            ensure!(self.wait("kept", is_kept).await?);
            if let Some(page) = page {
                self.update(|s, _, _| s.enqueue(m::Ask::Remove(vec![page])))?;
                ensure!(
                    self.wait("its page closed", |s| s.card(page).is_none())
                        .await?
                );
            }
            self.update(|s, _, cx| {
                if let Some(node) = s.kept_page(&url) {
                    s.let_kept_go(node, cx);
                }
            })?;
            ensure!(self.wait("removed", |s| !is_kept(s)).await?);
            self.pause(1500).await;
            self.picture("kept-removed", None).await?;
            record("the app goes on", true);
            self.update(|s, w, cx| s.press_said(w, cx))?;
            ensure!(self.wait("brought back", is_kept).await?);
        }
        Ok(())
    }
}
