//! Leaving with everything open, and finding it all again.
use super::*;
use serde::{Deserialize, Serialize};
use zephium_canvas::model::Rect;

const FINAL: &str = "Boots, map, tea, knife";

/// What a window held when the app was left.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Stood {
    slot: u8,
    profile: String,
    workspace: String,
    front: Option<String>,
    camera: [i64; 3],
    frame: [i64; 4],
    words: String,
    cards: Vec<String>,
}

impl Stood {
    fn summary(&self) -> (&str, &Option<String>, [i64; 3], [i64; 4], usize, usize) {
        (
            &self.workspace,
            &self.front,
            self.camera,
            self.frame,
            self.words.len(),
            self.cards.len(),
        )
    }
}

fn view(s: &Shell, cx: &gpui::App) -> [i64; 3] {
    let c = s.canvas.read(cx).camera();
    [c.center.x, c.center.y, c.zoom() * 1000.].map(|v| v.round() as i64)
}

impl Walk<'_> {
    fn stood(&mut self, window: usize) -> Result<Stood> {
        let frame = self.frame(window)?.map(|v| v.round() as i64);
        self.at(window).update(|s, w, cx| {
            let (slot, scope, saved, front) = s.window_state();
            let camera = if front.is_some() {
                [saved.x.into(), saved.y.into(), saved.zoom_milli.into()]
            } else {
                view(s, cx)
            };
            s.new_field(w, cx);
            let words = words(s, cx);
            s.field_escape(w, cx);
            if s.field.open {
                s.field_escape(w, cx);
            }
            let mut cards: Vec<_> = s.cards().iter().map(|c| c.id.to_string()).collect();
            cards.sort();
            Stood {
                slot,
                profile: scope.profile.to_string(),
                workspace: scope.workspace.map(|w| w.to_string()).unwrap_or_default(),
                front: front.map(|id| id.to_string()),
                camera,
                frame,
                words,
                cards,
            }
        })
    }

    fn ask_harness(&self, what: &str) {
        println!("HARNESS {what}");
    }

    /// The last of the first part: three windows of two profiles and a
    /// private one, a run that waits, and an edit made just before leaving.
    pub(super) async fn leave(&mut self, other: usize) -> Result<()> {
        ensure!(
            other > 1 && self.at(1).update(|s, _, _| !s.store.link.private)?,
            "missing second ordinary window"
        );
        // A page in front in one, an empty view far away in another.
        self.front(1).await?;
        self.at(1).fresh().await?;
        let long = format!("{}long", self.url);
        let page = self.at(1).enter(&long).await?;
        let to = PagePosition {
            scroll: 1600,
            zoom_percent: 100,
        };
        self.at(1).host()?.borrow().move_page(page, to)?;
        self.front(other).await?;
        self.at(other).fresh().await?;
        self.at(other)
            .update(|s, _, _| s.new_note("Boots, map, tea".into()))?;
        let note = |s: &Shell| s.cards().len() == 1;
        ensure!(self.at(other).wait("note there", note).await?);
        self.at(other).update(|s, _, cx| {
            let (origin, size) = (Point::new(-500., -300.), Point::new(1800., 1200.));
            s.look_at(Rect { origin, size }, cx);
        })?;
        for (n, at) in [(0, 60.), (1, 120.), (other, 180.)] {
            let handle = self.eyes[n].handle;
            system::place(handle, [at, at, 1000. + at, 700. + at], self.cx)?;
        }
        self.pause(900).await;
        self.front(0).await?;
        self.at(0).key(key!("shift-n"))?;
        let hidden = self.arrive("private window while leaving").await?;
        ensure!(
            self.at(hidden).update(|s, _, _| s.store.link.private)?,
            "ordinary window instead of private"
        );
        self.front(hidden).await?;
        let mark = std::env::var("ZEPHIUM_CHECK_MARK")?;
        #[cfg(target_os = "macos")]
        let url = private::private_page(&mark);
        #[cfg(windows)]
        let url = format!("{}{mark}/private", self.url);
        let id = self.at(hidden).enter(&url).await?;
        ensure!(
            self.at(hidden)
                .wait("private page at quit", |s| title(s, id)
                    == "Private resources loaded")
                .await?
        );
        let mut stood = vec![];
        for n in [0, 1, other] {
            let start = Instant::now();
            while self
                .at(n)
                .update(|s, _, cx| s.canvas.read(cx).travelling())?
            {
                ensure!(
                    start.elapsed() < Duration::from_secs(8),
                    "view still moving"
                );
                self.pause(35).await;
            }
            stood.push(self.stood(n)?);
        }
        // Switching from the decision to a draft changes the free area.
        // Measure after keep_clear has followed the run at the new size.
        self.at(0).update(|s, w, cx| {
            s.new_field(w, cx);
            cx.notify();
        })?;
        let start = Instant::now();
        loop {
            let at = self.at(0).update(|s, _, cx| {
                (s.cleared == s.island.settled() && !s.canvas.read(cx).travelling())
                    .then(|| view(s, cx))
            })?;
            if let Some(at) = at {
                println!("SEEN view before field {:?} after {at:?}", stood[0].camera);
                stood[0].camera = at;
                break;
            }
            ensure!(
                start.elapsed() < Duration::from_secs(8),
                "view still following run"
            );
            self.pause(35).await;
        }
        // Typed and left at once.
        for (n, text) in [(0, "hotels in Porto"), (other, "weather in Graz")] {
            self.at(n).update(|s, w, cx| {
                draft(s, text, w, cx);
            })?;
        }
        stood[0].words = "hotels in Porto".into();
        stood[2].words = "weather in Graz".into();
        let path = self.out.join("stood.json");
        let profile = stood[2].profile.clone();
        tokio::task::spawn_blocking(move || std::fs::write(path, serde_json::to_vec(&stood)?))
            .await??;
        ensure!(
            self.at(other)
                .wait("earlier writes settled", |s| s
                    .store
                    .link
                    .latest()
                    .pending
                    .entries
                    .is_empty())
                .await?
        );
        ensure!(
            self.told(&format!("hold?profile={profile}")).await? == "held",
            "writer not held"
        );
        let ticket = self
            .at(other)
            .update(|s, _, _| {
                let crate::model::CardKind::Note(note) = s.cards().first()?.kind else {
                    return None;
                };
                Some(s.enqueue(Ask::Note {
                    note: Some(note),
                    text: FINAL.into(),
                }))
            })?
            .context("missing note to edit")?;
        // The view can have taken the writer since it was held. In either
        // order this exact edit must still be outstanding when we quit.
        let pending = |s: &Shell| {
            use zephium_host::contract::PendingState::{Queued, Writing};
            let latest = s.store.link.latest();
            let entries = &latest.pending.entries;
            entries.iter().any(|e| e.state == Writing)
                && entries
                    .iter()
                    .any(|e| e.ticket == ticket && matches!(e.state, Queued | Writing))
        };
        ensure!(
            self.at(other)
                .wait("note unfinished at quit", pending)
                .await?
        );
        record("windows before leaving", true);
        println!("QUITTING");
        self.cx.update(|cx| cx.dispatch_action(&actions::Quit));
        Ok(())
    }

    async fn restored(&mut self) -> Result<Vec<Stood>> {
        for label in ["second window again", "third window again"] {
            self.arrive(label).await?;
        }
        self.pause(2500).await;
        let count = OPENED.with_borrow(Vec::len);
        let mut private = 0;
        for n in 0..3 {
            private += usize::from(self.at(n).update(|s, _, _| s.store.link.private)?);
        }
        observed(
            "private window stays gone",
            count == 3 && private == 0,
            (count, private),
        );
        let mut now = vec![];
        for n in 0..3 {
            now.push(self.stood(n)?);
        }
        Ok(now)
    }

    pub(super) async fn second(&mut self) -> Result<()> {
        let now = self.restored().await?;
        let path = self.out.join("stood.json");
        let stood: Vec<Stood> = tokio::task::spawn_blocking(move || -> Result<_> {
            let file = std::fs::File::open(path)?;
            Ok(serde_json::from_reader(file.take(65536))?)
        })
        .await??;
        ensure!(
            stood.len() == 3
                && stood[0].profile == stood[1].profile
                && stood[0].slot != stood[1].slot
                && stood[0].profile != stood[2].profile,
            "invalid window inventory"
        );
        for (n, was) in stood.iter().enumerate() {
            let Some((index, is)) = now
                .iter()
                .enumerate()
                .find(|(_, s)| s.profile == was.profile && s.slot == was.slot)
            else {
                observed(
                    &format!("window {n} back"),
                    false,
                    now.iter().map(|s| (&s.profile, s.slot)).collect::<Vec<_>>(),
                );
                continue;
            };
            if n == 2 {
                let read = self
                    .at(index)
                    .update(|s, _, _| {
                        s.cards()
                            .first()
                            .map(|c| tokio::spawn(s.store.link.content(c.id)))
                    })?
                    .context("no restored note")?;
                let content = tokio::time::timeout(Duration::from_secs(5), read).await??;
                let text = match content {
                    Ok(zephium_host::contract::Content::Note(text)) => Some(text),
                    _ => None,
                };
                observed(
                    "final edit durable",
                    text.as_deref() == Some(FINAL),
                    text.map(|s| s.len()),
                );
            }
            let same = [
                ("workspace", is.workspace == was.workspace),
                ("page", is.front == was.front),
                ("view", is.camera == was.camera),
                ("place", is.frame == was.frame),
                ("words", is.words == was.words),
                ("cards", is.cards == was.cards),
            ];
            for (what, same) in same {
                if !same {
                    println!(
                        "SEEN window {n} {what} expected {:?} found {:?}",
                        was.summary(),
                        is.summary()
                    );
                }
                record(&format!("window {n} {what}"), same);
            }
        }
        // It was left in order, so nothing says otherwise.
        let mut quiet = true;
        for n in 0..3 {
            quiet &= self.at(n).update(|s, _, _| s.notices.quiet())?;
            // The inventory above was taken while covered. Only presenting a
            // live document and sampling its scroll need a visible window.
            self.front(n).await?;
            let name = format!("33-restored-{n}");
            self.at(n).picture(&name, None).await?;
        }
        observed("no word of a crash", quiet, !quiet);
        let read = (0..3).find_map(|n| {
            let found = self.at(n).update(|s, _, _| {
                let id = s.place.card()?;
                s.store
                    .state
                    .canvas
                    .addresses
                    .get(&id)?
                    .ends_with("/long")
                    .then_some(id)
            });
            Some((n, found.ok()??))
        });
        if let Some((n, page)) = read {
            self.front(n).await?;
            self.at(n)
                .wait("restored live page", |s| {
                    s.page_state(page)
                        .is_some_and(|p| p.url.ends_with("/long") && !p.loading)
                        && s.pages.borrow().presented(page)
                })
                .await?;
            let at = self.at(n).host()?.borrow().position(page)?;
            let at = tokio::time::timeout(Duration::from_secs(5), at).await??;
            observed(
                "page where it was read",
                at.is_some_and(|p| (p.scroll - 1600).abs() < 8),
                at,
            );
        } else {
            observed("page where it was read", false, "no long page");
        }
        let mut waits = 0;
        for n in 0..3 {
            let paused = self.at(n).update(|s, _, _| {
                matches!(
                    s.running.as_ref().map(|r| &r.view.now),
                    Some(answer::Now::Stopped(_) | answer::Now::Failed { .. })
                )
            })?;
            waits += usize::from(paused);
        }
        observed("run stands still until asked", waits == 1, waits);

        // Started again, the app only opens a window; with an address, it
        // opens there.
        self.front(0).await?;
        self.ask_harness("start");
        self.arrive("window by a second start").await?;
        self.ask_harness("address");
        let address = |s: &Shell| {
            let mut pages = s.store.state.pages.cards.values();
            pages.any(|p| p.url.ends_with("/link"))
        };
        self.at(3)
            .wait("address by a second start", address)
            .await?;
        ensure!(
            self.told("started").await? == "done",
            "secondary launch timed out"
        );
        #[cfg(target_os = "macos")]
        record("windows before the system leaves", true);
        println!("QUITTING");
        #[cfg(target_os = "macos")]
        system::quit();
        #[cfg(windows)]
        self.cx.update(|cx| cx.dispatch_action(&actions::Quit));
        Ok(())
    }

    pub(super) async fn third(&mut self) -> Result<()> {
        for label in [
            "second on this screen",
            "third on this screen",
            "fourth on this screen",
        ] {
            self.arrive(label).await?;
        }
        self.pause(800).await;
        let area = self.cx.update(|cx| {
            let b = cx.primary_display()?.visible_bounds();
            let (at, size) = (b.origin, b.size);
            Some([at.x, at.y, size.width, size.height].map(f32::from))
        });
        let area = area.context("no screen")?;
        let mut inside = true;
        let mut places = vec![];
        for n in 0..4 {
            let [x, y, w, h] = self.frame(n)?;
            inside &= x >= area[0]
                && y >= area[1]
                && x + w <= area[0] + area[2] + 1.
                && y + h <= area[1] + area[3] + 1.;
            places.push((x as i32, y as i32));
        }
        observed("on the screen that is left", inside, (&places, area));
        places.sort_unstable();
        places.dedup();
        observed("none hides another", places.len() == 4, places);

        let owner = self.at(0).update(|s, _, _| s.store.scope().0.profile)?;
        let mut others = Vec::new();
        let mut named = None;
        for n in 1..4 {
            if self.at(n).update(|s, _, _| s.store.scope().0.profile)? == owner {
                others.push(n);
            } else {
                named = Some(n);
            }
        }
        ensure!(
            others.len() == 2,
            "expected three windows of the primary profile"
        );
        let removed = self
            .remove_profile(named.context("missing named profile")?)
            .await;
        scene("profile removal", removed);

        // Close both the earlier and the later window of a pair. The middle
        // window must still hold the live document and take edits.
        let survivor = others[0];
        self.front(survivor).await?;
        self.at(survivor).fresh().await?;
        let url = format!("{}state", self.url);
        let page = self.at(survivor).enter(&url).await?;
        ensure!(
            self.at(survivor)
                .wait("live survivor", |s| !said(&title(s, page), "born")
                    .is_empty())
                .await?
        );
        let born = self
            .at(survivor)
            .update(|s, _, _| said(&title(s, page), "born"))?;
        self.at(survivor).update(|s, w, cx| {
            draft(s, "evening trains", w, cx);
        })?;
        let before = self.stood(survivor)?;
        observed(
            "draft before closing",
            before.words == "evening trains",
            before.words.len(),
        );
        for (n, key, text) in [(others[1], 'a', "a"), (0, 'b', "ab")] {
            self.front(n).await?;
            if n == 0 {
                self.cx
                    .update(|cx| cx.dispatch_action(&actions::CloseWindow));
            } else {
                system::close(self.eyes[n].handle, self.cx)?;
            }
            self.gone(n, "window closed").await?;
            self.front(survivor).await?;
            let after = self.stood(survivor)?;
            observed(
                "surviving window intact",
                after == before,
                (before.summary(), after.summary()),
            );
            self.at(survivor)
                .press_page(page, super::two::WORDS)
                .await?;
            self.pause(100).await;
            self.letter(survivor, page, key)?;
            let intact = |s: &Shell| {
                said(&title(s, page), "born") == born && said(&title(s, page), "words") == text
            };
            self.at(survivor)
                .wait("surviving page editable", intact)
                .await?;
        }
        self.at(survivor).back().await?;
        self.at(survivor).fresh().await?;
        self.at(survivor).update(|s, w, cx| {
            draft(s, "ferry times", w, cx);
        })?;
        #[cfg(windows)]
        record("windows walked", true);
        system::close(self.eyes[survivor].handle, self.cx)?;
        if cfg!(windows) {
            // There the last window takes the app with it.
            return Ok(());
        }
        self.gone(survivor, "last window closed").await?;
        self.pause(500).await;
        self.ask_harness("start");
        let again = self.arrive("window after none").await?;
        self.at(again).picture("34-after-none", None).await?;
        let words = self.stood(again)?.words;
        observed(
            "words of the closed window",
            words == "ferry times",
            words.len(),
        );
        record("windows walked", true);
        self.cx.update(|cx| cx.quit());
        Ok(())
    }
}
