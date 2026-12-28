//! Two windows of one profile, and a live page carried between them.
use super::*;
use zephium_canvas::model::Rect;

/// Where the page's own controls stand.
const LINK: f64 = 144.;
pub(super) const WORDS: f64 = 224.;
const ASK: f64 = 304.;

impl Walk<'_> {
    pub(super) async fn first(&mut self, port: u16) -> Result<()> {
        #[cfg(not(windows))]
        self.front(0).await?;
        // WebView2 fixes the route when it creates the first environment.
        self.configure_proxy(0).await?;
        let two = self.two().await;
        scene("two windows", two);
        let private = self.private().await;
        scene("private window", private);
        let other = self.profiles(port).await;
        scene("another profile", other);
        let owner = self.at(0).update(|s, _, _| s.store.scope().0.profile)?;
        let named = (1..self.eyes.len()).find(|&n| {
            self.at(n)
                .update(|s, _, _| !s.store.link.private && s.store.scope().0.profile != owner)
                .unwrap_or(false)
        });
        self.leave(named.context("no named window for restore")?)
            .await
    }

    pub(super) async fn two(&mut self) -> Result<()> {
        self.at(0).fresh().await?;
        #[cfg(windows)]
        scene("canvas band", self.at(0).check_band("canvas").await);
        let page = format!("{}state", self.url);
        let page = self.at(0).enter(&page).await?;
        #[cfg(windows)]
        scene("page band", self.at(0).check_band("page").await);
        #[cfg(windows)]
        self.find_keys(page).await?;
        self.at(0).back().await?;
        self.at(0).update(|s, _, _| s.new_note("Bread".into()))?;
        let cards = |s: &Shell| s.cards().len() == 2;
        ensure!(self.at(0).wait("note", cards).await?);
        self.at(0).picture("30-first-window", None).await?;
        let shared = self.at(0).update(|s, _, _| s.workspace())?;
        let shared = shared.context("missing workspace")?;

        self.at(0).key(key!("n"))?;
        self.arrive("second window").await?;
        self.front(1).await?;
        let (first, second) = (self.frame(0)?, self.frame(1)?);
        let apart = |i: usize| (second[i] - first[i]).abs();
        observed(
            "second window beside the first",
            apart(0) >= 20. && apart(1) >= 20. && apart(0) <= 60. && apart(1) <= 60.,
            (first, second),
        );
        self.at(1).picture("30-second-window", None).await?;
        let own = self.at(1).update(|s, _, _| s.workspace())?;
        let original = self.at(0).update(|s, _, _| s.workspace())?;
        observed(
            "own workspace",
            own.is_some() && own != Some(shared) && original == Some(shared),
            (shared, original, own),
        );

        // The same workspace in both, each looked at in its own way.
        self.at(1)
            .update(|s, w, cx| s.enter_workspace(shared, w, cx))?;
        let same = |s: &Shell| s.workspace() == Some(shared) && s.cards().len() == 2;
        ensure!(self.at(1).wait("same workspace in both", same).await?);
        #[cfg(windows)]
        if part().as_deref() == Some("resume") {
            self.minimise_first().await?;
            let (note, bounds) = self.edit_shared_note()?;
            let appearance = |s: &Shell| s.store.state.settings.value.value(Preference::Appearance);
            let before = self.at(0).update(|s, _, _| appearance(s))?;
            let next = if before == PreferenceValue::Text("dark".into()) {
                "light"
            } else {
                "dark"
            };
            self.set(1, Preference::Appearance, next).await?;
            self.at(1)
                .update(|s, _, _| s.new_note("Coastal path".into()))?;
            let created = |s: &Shell| {
                s.cards()
                    .iter()
                    .find(|c| c.id != note && matches!(c.kind, CardKind::Note(_)))
                    .map(|c| c.id)
            };
            ensure!(
                self.at(1)
                    .wait("new note saved", |s| created(s).is_some())
                    .await?
            );
            let added = self
                .at(1)
                .update(|s, _, _| created(s))?
                .context("no new note")?;
            ensure!(
                self.at(1)
                    .wait("move saved", |s| s
                        .card(note)
                        .is_some_and(|c| c.bounds == bounds && !s.store.unsaved(c)))
                    .await?
            );
            ensure!(record(
                "minimised during edits",
                system::iconic(self.eyes[0].handle, self.cx)?
            ));
            self.front(0).await?;
            ensure!(!system::iconic(self.eyes[0].handle, self.cx)?);
            ensure!(
                self.at(0)
                    .wait("moved card on return", |s| s
                        .card(note)
                        .is_some_and(|c| c.bounds == bounds))
                    .await?
            );
            ensure!(
                self.at(0)
                    .wait("setting on return", |s| appearance(s)
                        == PreferenceValue::Text(next.into()))
                    .await?
            );
            ensure!(
                self.at(0)
                    .wait("new card on return", |s| created(s) == Some(added))
                    .await?
            );
            self.reads("new note on return", 0, added, "Coastal path")
                .await?;
            return self
                .reads("note on return", 0, note, "Bread and figs")
                .await;
        }
        self.pause(800).await;
        // Both drafts are for the same workspace and field.
        for (window, text) in [(0, "flights to Porto"), (1, "train to Graz")] {
            self.at(window).update(|s, w, cx| {
                draft(s, text, w, cx);
            })?;
            self.pause(300).await;
        }
        let one = self.at(0).update(|s, _, cx| words(s, cx))?;
        let other = self.at(1).update(|s, _, cx| words(s, cx))?;
        observed(
            "own words in the field",
            one == "flights to Porto" && other == "train to Graz",
            (one.len(), other.len()),
        );
        for window in [0, 1] {
            self.at(window).update(|s, w, cx| {
                draft(s, "", w, cx);
                s.command(Command::Escape, w, cx);
            })?;
        }

        let camera = |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
            let c = s.canvas.read(cx).camera();
            (c.center, c.zoom())
        };
        let before = self.at(0).update(camera)?;
        self.at(1).update(|s, _, cx| {
            let (origin, size) = (Point::new(4000., 3000.), Point::new(900., 600.));
            s.look_at(Rect { origin, size }, cx);
        })?;
        self.pause(900).await;
        let (stayed, went) = (self.at(0).update(camera)?, self.at(1).update(camera)?);
        observed(
            "own view of it",
            stayed == before && went != before,
            (before, stayed, went),
        );

        // An edit in one is there in the other.
        let (note, bounds) = self.edit_shared_note()?;
        let moved = |s: &Shell| s.card(note).is_some_and(|c| c.bounds == bounds);
        for n in [0, 1] {
            self.at(n).wait("moved card in both", moved).await?;
        }
        self.reads("note in both", 0, note, "Bread and figs")
            .await?;
        self.carried(page, shared).await
    }

    fn edit_shared_note(&mut self) -> Result<(CardId, Bounds)> {
        let note = self.at(1).update(|s, _, _| {
            let note = s.cards().iter().find_map(|c| match c.kind {
                crate::model::CardKind::Note(note) => Some((c.id, note, c.bounds)),
                _ => None,
            });
            if let Some((card, note, mut bounds)) = note {
                bounds.x += 320;
                s.enqueue(Ask::Place(vec![(card, bounds)]));
                let text = "Bread and figs".into();
                s.enqueue(Ask::Note {
                    note: Some(note),
                    text,
                });
                return Some((card, bounds));
            }
            None
        })?;
        note.context("missing note")
    }

    /// What the note's card says in this window.
    pub(super) async fn reads(
        &mut self,
        label: &str,
        window: usize,
        note: CardId,
        text: &str,
    ) -> Result<()> {
        let start = Instant::now();
        loop {
            let says = self.at(window).update(|s, _, cx| {
                let note = s.notes.get(&note)?;
                let state = note.0.read(cx).state.clone();
                Some(state.read(cx).text().to_string())
            })?;
            if says.as_deref() == Some(text) || start.elapsed() > Duration::from_secs(6) {
                observed(label, says.as_deref() == Some(text), says.map(|s| s.len()));
                return Ok(());
            }
            self.pause(50).await;
        }
    }

    async fn title(&mut self, window: usize, page: CardId) -> Result<String> {
        self.pause(250).await;
        self.at(window).update(move |s, _, _| title(s, page))
    }

    pub(super) fn letter(&mut self, window: usize, page: CardId, letter: char) -> Result<()> {
        let host = self.at(window).host()?;
        let sent = host.borrow().letter(page, letter)?;
        sent();
        Ok(())
    }

    async fn move_live(
        &mut self,
        page: CardId,
        shared: WorkspaceId,
        from: usize,
        to: usize,
    ) -> Result<()> {
        let _covered = self.cover(from, to).await?;
        let there = self.at(to).update(|s, _, _| s.workspace())?;
        ensure!(there == Some(shared));
        ensure!(self.at(to).open(page).await?);
        let left = |s: &Shell| s.place == Place::Canvas && !s.pages.borrow().exists(page);
        self.at(from).wait("page left the other", left).await?;
        Ok(())
    }

    async fn carried(&mut self, page: CardId, shared: WorkspaceId) -> Result<()> {
        self.front(0).await?;
        ensure!(self.at(0).open(page).await?);
        self.at(0).press_page(page, LINK).await?;
        let part = |s: &Shell| {
            said(&title(s, page), "part") == "two"
                && s.page_state(page).is_some_and(|p| p.back && !p.loading)
                && s.pages.borrow().presented(page)
        };
        ensure!(self.at(0).wait("second page in its history", part).await?);
        let to = PagePosition {
            scroll: 900,
            zoom_percent: 100,
        };
        self.at(0).host()?.borrow().move_page(page, to)?;
        let scrolled = |s: &Shell| said(&title(s, page), "at") == "900";
        ensure!(self.at(0).wait("scrolled before move", scrolled).await?);
        self.at(0).press_page(page, WORDS).await?;
        let caret = |s: &Shell| said(&title(s, page), "caret") == "1";
        if !self.at(0).wait("form has the caret", caret).await? {
            let state = self.title(0, page).await?;
            let downs = said(&state, "downs").parse::<u32>().ok();
            println!("SEEN press DOM downs={downs:?}");
        }
        // A keyboard failure must not prevent the independent scroll readings.
        let typed = "por".chars().try_for_each(|ch| self.letter(0, page, ch));
        scene("typing before move", typed);
        let filled = |s: &Shell| said(&title(s, page), "words") == "por";
        if !self.at(0).wait("words in the form", filled).await? {
            let state = self.title(0, page).await?;
            let counts = ["caret", "keys", "edits"].map(|k| said(&state, k).parse::<u32>().ok());
            let dom = self.told("form").await?;
            println!(
                "SEEN title caret, keys, edits {counts:?}, page downs, keys, edits, matched {dom}"
            );
        }
        let before = self.title(0, page).await?;

        for (from, to) in [(0, 1), (1, 0)] {
            self.move_live(page, shared, from, to).await?;
            // The transferred host carries a cached title. Require a fresh input
            // event from the document in its new window before comparing it.
            let (letter, expected) = if to == 1 {
                ('t', "port")
            } else {
                ('o', "porto")
            };
            // No second click to put the caret back after the move.
            scene("typing after move", self.letter(to, page, letter));
            let changed = |s: &Shell| said(&title(s, page), "words") == expected;
            self.at(to).wait("form edited after move", changed).await?;
            let after = self.title(to, page).await?;
            for (what, was) in [
                ("born", said(&before, "born")),
                ("at", "900".into()),
                ("words", expected.into()),
                ("answers", "0".into()),
            ] {
                let is = said(&after, what);
                let found = if what == "at" {
                    is.parse::<i32>().ok()
                } else {
                    None
                };
                observed(
                    &format!("kept {what} {to}"),
                    !was.is_empty() && was == is,
                    (found, is.len(), is == was),
                );
            }
            let at = self.at(to).host()?.borrow().position(page)?;
            let at = tokio::time::timeout(Duration::from_secs(3), at).await??;
            observed(
                "live scroll after move",
                at.is_some_and(|p| p.scroll == 900),
                at,
            );
            let back = move |s: &Shell| s.page_state(page).is_some_and(|p| p.back);
            self.at(to).wait("kept history", back).await?;
        }
        self.letter(0, page, 's')?;
        let kept = |s: &Shell| said(&title(s, page), "words") == "portos";
        self.at(0).wait("kept the keyboard", kept).await?;

        // A permission sheet must own the keyboard. Carry it on a separate
        // round trip so the check never types through a security question.
        self.at(0).press_page(page, ASK).await?;
        let asks = |s: &Shell| {
            s.asking.iter().any(|q| {
                q.card == page
                    && matches!(
                        q.question,
                        Question::Access(Access::Location) | Question::LocationOff
                    )
            })
        };
        if !self.at(0).wait("page asks", asks).await? {
            let state = self.title(0, page).await?;
            let counts = ["downs", "answers"].map(|k| said(&state, k).parse::<u32>().ok());
            let dom = self.told("form").await?;
            println!("SEEN press DOM downs and answers {counts:?}, page downs, keys, edits, matched {dom}");
            anyhow::bail!("no permission question");
        }
        self.at(0).picture("30-page-asks", Some(page)).await?;
        #[cfg(windows)]
        {
            // Distinguish an early native answer from a cancellation when
            // the controller changes parent. Never log the form or its URL.
            let state = self.at(0).update(|s, _, _| title(s, page))?;
            let answers = said(&state, "answers").parse::<u32>().ok();
            observed("location waits before move", answers == Some(0), answers);
        }
        for (from, to) in [(0, 1), (1, 0)] {
            self.move_live(page, shared, from, to).await?;
            self.at(to).wait("asks where it is", asks).await?;
            let quiet = self.at(from).update(move |s, _, _| !asks(s))?;
            observed("no longer asks where it was", quiet, from);
            let current = self.title(to, page).await?;
            let same = ["born", "at", "words", "answers"].map(|key| said(&current, key));
            observed(
                "form and question intact",
                same[0] == said(&before, "born")
                    && same[1] == "900"
                    && same[2] == "portos"
                    && same[3] == "0",
                same.map(|v| v.len()),
            );
        }
        self.at(0).update(|s, _, cx| s.answer(Answer::Deny, cx))?;
        let once = |s: &Shell| said(&title(s, page), "answers") == "1" && !asks(s);
        self.at(0).wait("answered", once).await?;
        self.pause(800).await;
        let title = self.title(0, page).await?;
        let count = said(&title, "answers").parse::<u32>().ok();
        observed("answered once", count == Some(1), count);
        self.at(0).host()?.borrow_mut().back(page);
        let first = |s: &Shell| {
            said(&super::title(s, page), "part") == "one"
                && s.page_state(page).is_some_and(|p| p.forward)
        };
        self.at(0).wait("back in its history", first).await?;
        self.at(0).back().await
    }
}
