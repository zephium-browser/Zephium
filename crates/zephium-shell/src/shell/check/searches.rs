//! Real searches, one after another, as a person sees them: looking, what
//! arrives, a look, a page opened and left, and the fold of the last search.
use super::*;
use crate::shell::field::Pick;

impl<H: Capture> Check<'_, H> {
    /// One picture of this moment, in the colours the window has.
    async fn moment(&mut self, name: &str) -> Result<()> {
        let now = self.update(|_, _, cx| cx.look().appearance)?;
        self.capture(name, now, None, None, None).await
    }

    pub(super) async fn until(
        &mut self,
        seconds: u64,
        done: impl Fn(&Shell, &gpui::App) -> bool,
    ) -> bool {
        let start = Instant::now();
        loop {
            match self.update(|s, _, cx| done(s, cx)) {
                Ok(false) if start.elapsed() < Duration::from_secs(seconds) => self.pause(40).await,
                Ok(done) => return done,
                Err(_) => return false,
            }
        }
    }

    /// Takes a picture by hand and lets go of it beside the map, where it
    /// stays as a card.
    async fn carry_out(&mut self, n: usize) -> Result<()> {
        let Some((from, source)) = self.update(|s, _, cx| s.search.read(cx).a_picture(cx))? else {
            return Ok(());
        };
        let before = self.update(|s, _, _| s.kept().count())?;
        let at = |x: f32, y: f32| gpui::point(gpui::px(x), gpui::px(y));
        let (from, near) = (at(from.x, from.y), at(from.x + 9., from.y + 9.));
        // A narrow portrait can start less than a drag's length from the sidebar.
        let left = self.update(|s, _, cx| s.canvas.read(cx).viewport().origin.x)?;
        let to = at(
            (f32::from(from.x) - 120.).max(left + 24.),
            f32::from(from.y) + 40.,
        );
        let (button, modifiers) = (MouseButton::Left, Default::default());
        let moved = |position| {
            PlatformInput::MouseMove(gpui::MouseMoveEvent {
                position,
                pressed_button: Some(button),
                modifiers,
            })
        };
        let events = [
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: from,
                click_count: 1,
                modifiers,
                first_mouse: false,
            }),
            moved(near),
            moved(to),
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position: to,
                click_count: 1,
                modifiers,
            }),
        ];
        self.before_press().await?;
        for event in events {
            self.cx.update(|w, cx| w.dispatch_event(event, cx))?;
            self.pause(80).await;
        }
        let kept = self
            .until(12, |s, _| {
                s.kept().count() > before
                    && s.kept()
                        .any(|(_, id)| s.store.address(id) == Some(source.as_str()))
            })
            .await;
        record(&format!("search {n} picture carried out"), kept);
        let covers = self.update(|s, _, cx| {
            let taken = s.search.read(cx).taken();
            let cards: Vec<CardId> = s.kept().map(|(_, id)| id).collect();
            let cards = cards.iter().filter_map(|id| s.card(*id));
            let mut places = cards.map(|c| c.bounds.rect());
            places.any(|r| taken.iter().any(|t| t.overlaps(r)))
        })?;
        record(&format!("search {n} kept card covers nothing"), !covers);
        self.pause(600).await;
        self.picture(&format!("real-{n}-d2-kept"), None).await
    }

    pub(super) async fn searches(&mut self, asked: &str) -> Result<()> {
        self.fresh().await?;
        let save = std::env::var("ZEPHIUM_CHECK_SAVE_SEARCHES").as_deref() == Ok("1");
        for (i, words) in asked.split('|').enumerate() {
            let n = i + 1;
            let name = |what: &str| format!("real-{n}-{what}");
            self.host()?.borrow_mut().hold_active();
            let start = Instant::now();
            if save {
                zephium_search::capture::begin_outline(words);
                // A known site or an open card can own Return. Choose the
                // actual search row without following a suggested address.
                ensure!(self.update(|s, w, cx| {
                    s.new_field(w, cx);
                    s.type_in_field(words, w, cx);
                    let Some(index) = s.field.rows.iter().position(
                        |row| matches!(&row.pick, Pick::Search { words: q, .. } if q == words),
                    ) else {
                        return false;
                    };
                    s.field.highlight = index;
                    s.accept_field(w, cx);
                    true
                })?);
            } else {
                self.submit(words, |p| matches!(p, Pick::Search { .. }))?;
            }
            self.moment(&name("a-looking")).await?;
            let found = self
                .until(30, |s, cx| s.search.read(cx).first_results.is_some())
                .await;
            record(&format!("search {n} found"), found);
            if let Some(first) = self.update(|s, _, cx| s.search.read(cx).first_results)? {
                println!(
                    "SEARCH_MS {n} first {}",
                    first.duration_since(start).as_millis()
                );
            }
            self.moment(&name("b-first")).await?;
            self.pause(900).await;
            self.moment(&name("c-arriving")).await?;
            let done = self
                .until(40, |s, cx| {
                    let layer = s.search.read(cx);
                    s.map_ended() && !layer.reading() && layer.finished_map.is_some()
                })
                .await;
            record(&format!("search {n} complete"), done);
            if done && let Some(end) = self.update(|s, _, cx| s.search.read(cx).finished_map)? {
                println!(
                    "SEARCH_MS {n} complete {}",
                    end.duration_since(start).as_millis()
                );
            }
            for (name, kind) in [
                ("pictures", zephium_search::Kind::Image),
                ("videos", zephium_search::Kind::Video),
            ] {
                let (ready, (found, drawn)) = self.update(|s, _, cx| {
                    let layer = s.search.read(cx);
                    let ready = s.tab_ready(kind).or_else(|| {
                        let subject = layer.subject()?;
                        (subject.request().parts == [kind]).then_some(layer.first_results)?
                    });
                    (ready, layer.media_counts(kind))
                })?;
                let ready = ready.map_or_else(
                    || "unavailable".to_owned(),
                    |t| t.duration_since(start).as_millis().to_string(),
                );
                println!("SEARCH_MEDIA {n} {name} found {found} drawn {drawn} ready_ms {ready}");
            }
            record(
                &format!("search {n} stays off the sidebar"),
                self.update(|s, w, cx| {
                    let model = s.sidebar_model(w, cx);
                    s.search.read(cx).card().is_some_and(|id| {
                        model.row(side::card_key(id)).is_none()
                            && model.chosen() == s.workspace().map(side::workspace_key)
                    })
                })?,
            );
            self.picture(&name("d-map"), None).await?;

            if save {
                let subject = self.update(|s, _, cx| s.search.read(cx).subject().cloned())?;
                let path = self.out.join(format!("real-{n}-results.json"));
                let outline = zephium_search::capture::take_outline();
                let failed = self.out.join(format!("real-{n}-outline.txt"));
                let query = words.to_owned();
                let saved = tokio::task::spawn_blocking(move || -> Result<bool> {
                    use std::io::Write;
                    let Some(bytes) =
                        subject.and_then(|s| zephium_search::capture::save(&s, &query))
                    else {
                        if let Some(outline) = outline {
                            std::fs::File::create_new(failed)?.write_all(outline.as_bytes())?;
                        }
                        return Ok(false);
                    };
                    std::fs::File::create_new(path)?.write_all(&bytes)?;
                    Ok(true)
                })
                .await??;
                record(&format!("search {n} recorded"), saved);
                continue;
            }
            let position =
                |p: zephium_canvas::model::Point| gpui::point(gpui::px(p.x), gpui::px(p.y));
            if let Some(point) = self.update(|s, _, cx| s.search.read(cx).check_target(true, cx))? {
                self.click(position(point)).await?;
                self.pause(600).await;
                self.picture(&name("d-expanded"), None).await?;
                self.key("escape")?;
                self.pause(600).await;
            }
            self.carry_out(n).await?;
            if let Some(point) =
                self.update(|s, _, cx| s.search.read(cx).check_target(false, cx))?
            {
                self.click(position(point)).await?;
                let live = self
                    .until(12, |s, _| {
                        s.place == Place::Canvas
                            && s.board
                                .borrow()
                                .in_use
                                .is_some_and(|id| s.pages.borrow().presented(id))
                    })
                    .await;
                record(&format!("search {n} live beside source"), live);
                self.pause(700).await;
                self.picture(&name("d-live"), None).await?;
                self.update(|s, w, cx| s.use_here(None, w, cx))?;
                self.pause(600).await;
            }

            let map = self.update(|s, _, cx| s.search.read(cx).focus())?;
            self.cx.update(|w, cx| map.focus(w, cx))?;
            for key in ["right", "right", "down", "space"] {
                self.key(key)?;
                self.pause(160).await;
            }
            self.picture(&name("e-look"), None).await?;
            self.key("escape")?;
            let closed = self.until(2, |s, cx| !s.search.read(cx).peeking()).await;
            record(&format!("search {n} look closed"), closed);
            self.key("escape")?;
            self.cx.update(|w, cx| map.focus(w, cx))?;
            // Open the subject, or the first page answering a question.
            self.key("enter")?;
            let opened = self
                .until(
                    15,
                    |s, _| matches!(s.place, Place::Open(id) if s.pages.borrow().presented(id)),
                )
                .await;
            record(&format!("search {n} page opened"), opened);
            if opened {
                self.pause(1500).await;
                self.picture(&name("f-page"), None).await?;
                self.back().await?;
            }
            self.pause(700).await;
            self.picture(&name("g-back"), None).await?;
        }
        if save {
            return Ok(());
        }
        self.update(|s, _, cx| s.show_all(cx))?;
        self.pause(900).await;
        self.picture("real-timeline", None).await?;
        for agent in [false, true] {
            self.update(|s, w, cx| {
                s.new_field(w, cx);
                s.field.agent = Some(agent);
                s.suggest(cx);
            })?;
            self.pause(500).await;
            self.picture(
                if agent {
                    "real-field-agent"
                } else {
                    "real-field-search"
                },
                None,
            )
            .await?;
        }
        self.key("escape")?;
        // Return to the first search from the day.
        let first = self.update(|s, _, cx| {
            let first = s.cards().iter().find(|c| s.subject(c.id).is_some())?.id;
            s.go_to(first, cx);
            Some(first)
        })?;
        let again = self
            .until(15, |s, cx| {
                let layer = s.search.read(cx);
                layer.card() == first && !layer.reading()
            })
            .await;
        record("search reopened", again);
        self.pause(2500).await;
        self.picture("real-again", None).await?;
        Ok(())
    }
}
