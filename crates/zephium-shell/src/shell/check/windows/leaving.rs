//! Leaving with everything open, and finding it all again.
use super::*;
use serde::{Deserialize, Serialize};
use zephium_canvas::model::Rect;

/// What a window held when the app was left.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Stood {
    profile: String,
    workspace: String,
    front: Option<String>,
    camera: [i64; 3],
    frame: [i64; 4],
    words: String,
    cards: Vec<String>,
}

impl Walk<'_> {
    fn stood(&mut self, window: usize) -> Result<Stood> {
        let frame = self.frame(window)?.map(|v| v.round() as i64);
        self.at(window).update(|s, w, cx| {
            let (_, scope, camera, front) = s.window_state();
            s.new_field(w, cx);
            let words = words(s, cx);
            s.command(Command::Escape, w, cx);
            let mut cards: Vec<_> = s.cards().iter().map(|c| c.title.clone()).collect();
            cards.sort();
            Stood {
                profile: scope.profile.to_string(),
                workspace: scope.workspace.map(|w| w.to_string()).unwrap_or_default(),
                front: front.and_then(|id| Some(s.page_state(id)?.url.clone())),
                camera: [camera.x.into(), camera.y.into(), camera.zoom_milli.into()],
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
    pub(super) async fn leave(&mut self) -> Result<()> {
        let other = self.eyes.len() - 1;
        // A page in front in one, an empty view far away in another.
        self.at(1).fresh().await?;
        let long = format!("{}long", self.url);
        self.front(1).await?;
        let page = self.at(1).enter(&long).await?;
        let to = PagePosition {
            scroll: 1600,
            zoom_percent: 100,
        };
        self.at(1).host()?.borrow().move_page(page, to)?;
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
        self.at(0).key("cmd-shift-n")?;
        let hidden = self.arrive("private window while leaving").await?;
        self.at(hidden)
            .enter("http://walk.check.test/cookie")
            .await?;
        let mut stood = vec![];
        for n in [0, 1, other] {
            stood.push(self.stood(n)?);
        }
        // Typed and left at once.
        for (n, text) in [(0, "hotels in Porto"), (other, "weather in Graz")] {
            self.at(n).update(|s, w, cx| {
                s.new_field(w, cx);
                s.type_in_field(text, w, cx);
            })?;
        }
        stood[0].words = "hotels in Porto".into();
        stood[2].words = "weather in Graz".into();
        stood[2].cards = vec!["Boots, map, tea, knife".into()];
        self.at(other).update(|s, _, _| {
            if let Some(crate::model::CardKind::Note(note)) =
                s.cards().first().map(|c| c.kind.clone())
            {
                let text = "Boots, map, tea, knife".into();
                s.enqueue(Ask::Note {
                    note: Some(note),
                    text,
                });
            }
        })?;
        std::fs::write(self.out.join("stood.json"), serde_json::to_vec(&stood)?)?;
        record("windows before leaving", true);
        // The menu's own way out.
        self.cx.update(|cx| cx.dispatch_action(&actions::Quit));
        Ok(())
    }

    async fn restored(&mut self) -> Result<Vec<Stood>> {
        for label in ["second window again", "third window again"] {
            self.arrive(label).await?;
        }
        self.pause(2500).await;
        let none = OPENED.with_borrow(Vec::len) == 3;
        record("private window stays gone", none);
        let mut now = vec![];
        for n in 0..3 {
            now.push(self.stood(n)?);
        }
        Ok(now)
    }

    pub(super) async fn second(&mut self) -> Result<()> {
        let now = self.restored().await?;
        let stood: Vec<Stood> =
            serde_json::from_slice(&std::fs::read(self.out.join("stood.json"))?)?;
        for (n, was) in stood.iter().enumerate() {
            let is = now
                .iter()
                .find(|s| s.profile == was.profile && s.workspace == was.workspace);
            let Some(is) = is else {
                record(&format!("window {n} back"), false);
                continue;
            };
            let same = [
                ("page", is.front == was.front),
                ("view", is.camera == was.camera),
                ("place", is.frame == was.frame),
                ("words", is.words == was.words),
                ("cards", is.cards == was.cards),
            ];
            for (what, same) in same {
                if !same {
                    println!("SEEN was {was:?} is {is:?}");
                }
                record(&format!("window {n} {what}"), same);
            }
        }
        // It was left in order, so nothing says otherwise.
        let mut quiet = true;
        for n in 0..3 {
            quiet &= self.at(n).update(|s, _, _| s.notices.quiet())?;
            let name = format!("33-restored-{n}");
            self.at(n).picture(&name, None).await?;
        }
        record("no word of a crash", quiet);
        let read = (0..3).find_map(|n| {
            let found = self.at(n).update(|s, _, _| {
                let id = s.place.card()?;
                s.page_state(id)?.url.ends_with("/long").then_some(id)
            });
            Some((n, found.ok()??))
        });
        if let Some((n, page)) = read {
            let at = self.at(n).host()?.borrow().position(page)?;
            let at = tokio::time::timeout(Duration::from_secs(5), at).await??;
            record(
                "page where it was read",
                at.is_some_and(|p| (p.scroll - 1600).abs() < 8),
            );
        } else {
            record("page where it was read", false);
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
        record("run stands still until asked", waits == 1);

        // Started again, the app only opens a window; with an address, it
        // opens there.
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
        self.told("started").await?;
        record("windows before the system leaves", true);
        system::quit();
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
        record("on the screen that is left", inside);
        places.sort_unstable();
        places.dedup();
        record("none hides another", places.len() == 4);

        // Closed one after the other; what was typed in the last is kept.
        for n in [3, 2, 1] {
            self.front(n).await?;
            if n == 2 {
                self.cx
                    .update(|cx| cx.dispatch_action(&actions::CloseWindow));
            } else {
                system::close(self.eyes[n].handle, self.cx)?;
            }
            self.gone(n, "window closed").await?;
        }
        self.at(0).fresh().await?;
        self.at(0).update(|s, w, cx| {
            s.new_field(w, cx);
            s.type_in_field("ferry times", w, cx);
        })?;
        system::close(self.eyes[0].handle, self.cx)?;
        if cfg!(windows) {
            // There the last window takes the app with it.
            return Ok(());
        }
        self.gone(0, "last window closed").await?;
        self.pause(500).await;
        self.ask_harness("start");
        let again = self.arrive("window after none").await?;
        self.at(again).picture("34-after-none", None).await?;
        let words = self.stood(again)?.words;
        record("words of the closed window", words == "ferry times");
        record("windows walked", true);
        self.cx.update(|cx| cx.quit());
        Ok(())
    }
}
