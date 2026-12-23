//! Follow the actual button bounds and dispatch keys through the focused input.
use super::*;
use places::Panel;
use zephium_core::product::TaskState;
use zephium_ui::tokens::space;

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

    fn forget_papers(&mut self) -> Result<()> {
        self.update(|s, _, cx| {
            for paper in &s.places.papers {
                paper.set(None);
            }
            s.places.row.set(None);
            cx.notify();
        })
    }

    /// Where these papers lie now.
    async fn papers<const N: usize>(
        &mut self,
        these: [usize; N],
    ) -> Result<[gpui::Point<gpui::Pixels>; N]> {
        self.pause(500).await;
        self.forget_papers()?;
        self.pause(300).await;
        let at = self.update(|s, _, _| these.map(|n| s.places.papers[n].get()))?;
        let mut found = [gpui::Point::default(); N];
        for (n, at) in these.into_iter().zip(at).enumerate() {
            found[n] =
                at.1.with_context(|| format!("paper {} is not there", at.0))?;
        }
        Ok(found)
    }

    fn day_of(&mut self, title: &'static str) -> Result<Option<zephium_core::tasks::Date>> {
        self.update(|s, _, _| {
            let tasks = s.store.state.attention.tasks.values();
            let mut tasks = tasks.filter(|(t, _)| t.title == title);
            tasks.next().and_then(|(t, _)| t.due)
        })
    }

    /// Every paper of a place with nothing in it, as a person presses it. What
    /// is on the clipboard is somebody's own, so "Paste" is left alone.
    async fn first_papers(&mut self) -> Result<()> {
        let whole = self.update(|_, w, _| w.viewport_size())?;
        let narrow = gpui::size(whole.width * 0.6, whole.height * 0.7);
        for (n, size) in [whole, narrow].into_iter().enumerate() {
            self.update(|_, window, _| window.resize(size))?;
            self.update(|s, _, cx| s.show_panel(Some(Panel::Notes), cx))?;
            let [write, _, day] = self.papers([0, 1, 2]).await?;
            self.picture(&format!("first-notes-{n}"), None).await?;
            self.click(write).await?;
            let open = self.wait("blank note", |s| s.places.shows_text("")).await?;
            record("a paper begins a note", open);
            self.update(|s, w, cx| s.show_all_notes(w, cx))?;
            if n == 1 {
                // The note left blank is nothing, so the papers are back.
                let [_, day] = self.papers([0, 2]).await?;
                self.click(day).await?;
            } else {
                self.update(|s, _, cx| s.show_panel(None, cx))?;
                let _ = day;
            }
        }
        let written = |s: &Shell| s.places.notes_kept();
        record(
            "a paper begins the day's note",
            self.wait("the day's note", |s| written(s) == 1).await?,
        );
        self.picture("first-notes-day", None).await?;

        self.update(|_, w, _| w.resize(whole))?;
        self.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
        let [next, _, _, any] = self.papers([0, 1, 2, 3]).await?;
        self.picture("first-tasks", None).await?;
        self.click(next).await?;
        for key in ["f", "r", "a", "m", "e", "s"] {
            self.key(key)?;
        }
        self.key("enter")?;
        ensure!(
            self.wait("a task for tomorrow", |s| s
                .store
                .state
                .attention
                .tasks
                .values()
                .any(|(t, _)| t.title == "frames"))
                .await?
        );
        let tomorrow = self.day_of("frames")?;
        record("a leaf begins a task for its day", tomorrow.is_some());

        self.update(|s, w, cx| s.write_in_place("Captions today", w, cx))?;
        self.key("enter")?;
        let [_, after] = self.papers([0, 1]).await?;
        self.picture("first-tasks-one", None).await?;
        let row = self
            .update(|s, _, _| s.places.row.get())?
            .context("the task is not there")?;
        let half = gpui::point((row.x + after.x) / 2., (row.y + after.y) / 2.);
        let today = self.day_of("Captions")?;
        let mut film = vec![];
        let seen = (!without_camera()).then_some(&mut film);
        let near = row + gpui::point(space::s8(), space::s8());
        self.drag_seen(&[row, near, half, after, after], seen)
            .await?;
        // Beside the pictures, which come in pairs.
        let out = self.out.join("drag");
        std::fs::create_dir_all(&out)?;
        for (n, image) in film.into_iter().enumerate() {
            image.save(out.join(format!("{n}.png")))?;
        }
        self.pause(600).await;
        let moved = self.day_of("Captions")?;
        record(
            "a task let go on a leaf is moved to its day",
            moved.is_some() && moved != today && moved != tomorrow,
        );
        self.picture("first-tasks-moved", None).await?;

        let [next, _] = self.papers([0, 1]).await?;
        self.click(next).await?;
        let upcoming = self
            .wait("the days ahead", |s| s.places.lists_upcoming())
            .await?;
        record("a leaf that holds something opens the days ahead", upcoming);
        self.update(|s, w, cx| s.show_today(w, cx))?;
        self.click(any).await?;
        let any = self
            .wait("without a day", |s| s.places.lists_anytime())
            .await?;
        record("the last leaf opens what has no day", any);

        // In the card, beside a page's room.
        self.update(|s, w, cx| s.show_today(w, cx))?;
        self.update(|s, _, cx| s.split_panel(Panel::Tasks, cx))?;
        let [next, after] = self.papers([0, 1]).await?;
        self.picture("first-tasks-card", None).await?;
        ensure!(next.x < after.x, "two leaves lie beside each other");
        self.click(after).await?;
        let upcoming = self
            .wait("the days ahead", |s| s.places.lists_upcoming())
            .await?;
        record("a leaf in the card opens the days ahead", upcoming);
        Ok(())
    }

    pub(super) async fn everyday_places(&mut self) -> Result<()> {
        self.first_papers().await?;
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
        self.key("down")?;
        self.key(if cfg!(windows) {
            "ctrl-alt-down"
        } else {
            "cmd-alt-down"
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
        self.place_control(Panel::Bookmarks).await?;
        self.update(|s, w, cx| s.write_in_place("https://reading.example/", w, cx))?;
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
}
