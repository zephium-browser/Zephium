use super::*;
use crate::pages::runs::{
    replay::{self, Scripted},
    Activity, Output,
};
use answer::{AnswerIntent, Now, RunIntent};
use field::Pick;
use flow::FlowIntent;
use places::{Panel, PlaceIntent};
use zephium_canvas::model;
use zephium_host::cards::runs as core;
use zephium_host::product as p;

/// A place on the canvas that no card of the check is near.
const AWAY: f32 = 40_000.;

/// A window beside another one.
const NARROW: f32 = 820.;

impl<H: Capture> Check<'_, H> {
    pub(super) async fn fresh(&mut self) -> Result<()> {
        let previous = self.update(|s, _, _| s.workspace())?;
        // A blank workspace is already fresh. Leave it before testing creation.
        if self.update(|s, _, _| {
            let ws = &s.store.state.canvas.workspace;
            ws.day.is_none() && ws.name.is_empty() && ws.hint.is_none()
        })? {
            self.update(|s, w, cx| {
                if let Some(today) = s
                    .store
                    .state
                    .places
                    .active
                    .iter()
                    .find(|row| row.day.is_some())
                {
                    s.switch_workspace(today.id, w, cx);
                }
            })?;
            ensure!(
                self.wait("left blank workspace", |s| s.workspace() != previous)
                    .await?
            );
        }
        let previous = self.update(|s, _, _| s.workspace())?;
        self.update(Shell::create_workspace)?;
        ensure!(
            self.wait("fresh workspace", |s| s.workspace().is_some()
                && s.workspace() != previous
                && s.cards().is_empty())
                .await?
        );
        self.update(|s, w, cx| s.escape(w, cx))
    }
    /// Asks the agent, as a person does who turned the switch to it.
    pub(super) fn ask(&mut self, words: &str) -> Result<()> {
        self.update(|s, w, cx| {
            s.new_field(w, cx);
            s.turn_agent(true, w, cx);
        })?;
        self.submit(words, |p| matches!(p, Pick::Agent(_)))
    }
    pub(super) fn submit(&mut self, text: &str, accept: impl FnOnce(&Pick) -> bool) -> Result<()> {
        ensure!(self.update(|s, w, cx| {
            s.new_field(w, cx);
            s.type_in_field(text, w, cx);
            if !s
                .field
                .rows
                .get(s.field.highlight)
                .is_some_and(|r| accept(&r.pick))
            {
                return false;
            }
            s.accept_field(w, cx);
            true
        })?);
        Ok(())
    }
    pub(super) fn flow(&mut self, intent: FlowIntent) -> Result<()> {
        self.update(|s, _, cx| s.flow_intent(intent, cx))
    }
    pub(super) fn run_button(&mut self, make: impl FnOnce(u64) -> RunIntent) -> Result<()> {
        self.update(|s, w, cx| {
            let id = s.running.as_ref().context("missing run")?.view.id;
            s.run_intent(make(id), w, cx);
            Ok(())
        })?
    }
    /// The island while the agent works, at rest and opened into the run.
    async fn working_island(&mut self) -> Result<()> {
        let back = self.update(|s, w, cx| {
            if s.place != Place::Canvas {
                s.go_back(w, cx);
            }
            s.focus_canvas(w, cx);
            let run = s.running.as_mut()?;
            let was = std::mem::replace(
                &mut run.view.now,
                Now::Working("Comparing the A7C II and A7 III on price and resolution".into()),
            );
            Some(was)
        })?;
        let Some(was) = back else {
            record("working island", false);
            return Ok(());
        };
        self.wait("canvas for the island", |s| s.place == Place::Canvas)
            .await?;
        self.picture("23-island-working", None).await?;
        self.update(|s, _, cx| {
            s.capsule.open = true;
            cx.notify();
        })?;
        self.picture("23-island-run", None).await?;
        self.update(|s, _, cx| {
            s.capsule.open = false;
            if let Some(run) = s.running.as_mut() {
                run.view.now = was;
            }
            cx.notify();
        })
    }

    fn check_answer(&mut self) -> Result<()> {
        let clear = self.update(|s, _, cx| {
            let layer = s.answer_layer.read(cx);
            let (_, at) = layer.doc.as_ref()?;
            let sheet = layer.measured.as_ref()?.get()?;
            let scale = s.canvas.read(cx).camera().zoom();
            let layers = s.searches.iter();
            let layers = layers.filter_map(|s| s.layer.read(cx).bounds());
            let mut occupied: Vec<_> = layers.collect();
            occupied.extend(
                s.cards()
                    .iter()
                    .filter(|c| s.laid(c) && s.store.subject(c.id).is_none())
                    // A search of a run is words on the sheet, not a card.
                    .filter(|c| {
                        let of_run = s.run_cards().get(&c.id);
                        !of_run.is_some_and(|c| matches!(c.kind, p::CardKind::Search(_)))
                    })
                    .map(|c| c.bounds.rect()),
            );
            let sheet = Rect::new(
                at.x,
                at.y,
                f32::from(sheet.size.width) / scale,
                f32::from(sheet.size.height) / scale,
            );
            Some(sheet.valid() && !occupied.iter().any(|other| sheet.overlaps(*other)))
        })?;
        ensure!(record("answer covers nothing", clear == Some(true)));
        Ok(())
    }

    /// Says what the run did, for a check that did not go as it should.
    async fn history(&mut self) -> Result<()> {
        let run = self.update(|s, _, _| Some((s.runs()?, s.connected.agent.key?)))?;
        if let Some((runs, key)) = run
            && let Ok(log) = runs.history(key).await
        {
            for step in log {
                println!("HISTORY {}", step.words());
            }
        }
        Ok(())
    }

    /// The second camera page posts to the local site from its own timer.
    /// Sample across separate seconds so a request in flight cannot pass.
    async fn agent_on_today(&mut self, today: WorkspaceId, script: &Scripted) -> Result<()> {
        let (key, page) = self
            .update(|s, _, _| {
                let run = s.connected.agent.projected.as_ref()?;
                Some((run.key, run.needs_page.or(run.show)?))
            })?
            .context("missing agent page")?;
        let camera = format!("{}a7-iii", self.url);
        ensure!(
            self.wait("agent page presented", |s| {
                s.board.borrow().needed == Some(page)
                    && s.pages.borrow().presented(page)
                    && s.store
                        .address(page)
                        .is_some_and(|url| core::page_url(url) == camera)
            })
            .await?
        );
        self.update(|s, w, cx| s.switch_workspace(today, w, cx))?;
        ensure!(
            self.wait("Today during run", |s| s.workspace() == Some(today)
                && s.is_today())
                .await?
        );
        let marker = self.out.join("agent-tick");
        let tick = || std::fs::metadata(&marker).and_then(|m| m.modified()).ok();
        self.pause(600).await;
        let mut last = tick();
        let mut running = true;
        for _ in 0..3 {
            self.pause(1100).await;
            let now = tick();
            running &= last.is_some()
                && now > last
                && self.shell.read_with(self.cx, |s, _| {
                    s.is_today()
                        && s.store.state.runs.active.contains(&key)
                        && s.board.borrow().needed == Some(page)
                        && s.pages.borrow().presented(page)
                })?;
            last = now;
        }
        record("agent page runs on Today", running);

        // Stop belongs to the run's workspace. Leave again with the page out
        // of view, so a visible card cannot keep it up after the run stops.
        self.update(|s, w, cx| s.switch_workspace(key.workspace, w, cx))?;
        ensure!(
            self.wait("back at running agent", |s| s.connected.agent.key
                == Some(key)
                && s.connected.agent.live)
                .await?
        );
        self.run_button(RunIntent::Stop)?;
        ensure!(
            self.wait("agent paused", |s| {
                matches!(
                    s.running.as_ref().map(|r| &r.view.now),
                    Some(Now::Stopped(_))
                ) && !s.store.state.runs.active.contains(&key)
                    && s.board.borrow().needed.is_none()
            })
            .await?
        );
        self.picture("23-island-paused", None).await?;
        self.update(|s, w, cx| s.switch_workspace(today, w, cx))?;
        ensure!(
            self.wait("Today after stop", |s| s.workspace() == Some(today))
                .await?
        );
        // A switch briefly hides every page. Check after the new frame settles.
        self.pause(1100).await;
        record(
            "agent page released on Today",
            self.shell.read_with(self.cx, |s, _| {
                s.is_today()
                    && s.board.borrow().needed.is_none()
                    && !s.pages.borrow().presented(page)
            })?,
        );
        self.update(|s, w, cx| s.switch_workspace(key.workspace, w, cx))?;
        ensure!(
            self.wait("back at paused agent", |s| s.connected.agent.key
                == Some(key)
                && matches!(
                    s.running.as_ref().map(|r| &r.view.now),
                    Some(Now::Stopped(_))
                ))
            .await?
        );
        // Changing workspaces clears the field's scripted client too.
        self.update(|s, _, _| s.connected.agent.script = Some(script.clone()))
    }

    /// The sixth scripted call stays pending until the run is paused.
    pub(super) async fn pending_agent(&mut self, port: u16, journey: bool) -> Result<Scripted> {
        let words = "Compare the A7C II and A7 III for cropping at a body budget of 2400 USD?";
        if journey && std::env::var_os("ZEPHIUM_MODEL_ORIGIN").is_none() {
            self.ask(words)?;
            ensure!(
                self.wait("not set up", |s| matches!(
                    s.running.as_ref().map(|r| &r.view.now),
                    Some(Now::NotSetUp)
                ))
                .await?
            );
            self.picture("11-setup", None).await?;
            self.run_button(RunIntent::Dismiss)?;
        }
        let script = Scripted::local(port).ok().context("local script")?;
        self.update(|s, _, _| s.connected.agent.script = Some(script.clone()))?;
        self.ask(words)?;
        // The sheet names the site, never its address.
        let site = media::site_name(&self.url).context("check site")?;
        for (calls, choice) in [
            (2, FlowIntent::DoItMyself as fn(u64) -> FlowIntent),
            (5, FlowIntent::AllowOnce),
        ] {
            let asks = self
                .wait("host permission", |s| {
                    script.calls() == calls
                        && s.flow.stop.as_ref().is_some_and(|q| {
                            q.site.as_ref() == site
                                && q.target.is_none()
                                && q.kind == flow::Consequence::Irreversible
                                && q.step.contains("Compare body")
                        })
                })
                .await?;
            if !asks {
                println!("SEEN {} of {calls} turns", script.calls());
                self.history().await?;
                anyhow::bail!("no permission asked");
            }
            if journey && calls == 2 {
                self.picture("12-permission", None).await?;
                // The run goes on while the person looks somewhere else.
                self.update(|s, _, cx| {
                    let (origin, size) =
                        (model::Point::new(AWAY, AWAY), model::Point::new(800., 600.));
                    s.look_at(model::Rect { origin, size }, cx);
                })?;
            }
            self.update(|s, _, cx| s.flow_intent(choice(s.flow_serial()), cx))?;
        }
        ensure!(
            self.wait("model waiting", |s| script.calls() == 6
                && s.flow.stop.is_none())
                .await?
        );
        Ok(script)
    }

    pub(super) async fn agent(&mut self, port: u16, today: WorkspaceId) -> Result<()> {
        self.fresh().await?;
        let script = self.pending_agent(port, true).await?;
        self.working_island().await?;
        self.agent_on_today(today, &script).await?;
        self.run_button(RunIntent::Continue)?;
        ensure!(
            self.wait("answer complete", |s| {
                let a = &s.connected.agent;
                a.done
                    && a.load.is_none()
                    && a.document
                        .as_ref()
                        .is_some_and(|d| replay::is(d, replay::LEFT))
            })
            .await?
        );
        ensure!(
            self.wait("workspace named from the question", |s| {
                s.store.state.canvas.workspace.name == "A7C II, A7 III"
            })
            .await?
        );
        ensure!(
            self.wait("finished answer says what it came to", |s| {
                let Some(key) = s.connected.agent.key else {
                    return false;
                };
                s.store
                    .state
                    .attention
                    .outcomes
                    .get(&key.run)
                    .is_some_and(|o| o.line.contains("A7C II") && !o.line.contains(['#', '*']))
            })
            .await?
        );
        self.answer_shown("finished answer in sight", "13-agent")
            .await?;
        self.check_answer()?;
        let (runs, key, id) = self
            .update(|s, _, cx| {
                let a = &s.connected.agent;
                let id = a.answer?;
                let result = (s.runs()?, a.key?, id);
                s.answer_layer.update(cx, |_, cx| {
                    cx.emit(AnswerIntent::Hand(id, replay::budget(1600)));
                });
                Some(result)
            })?
            .context("missing answer")?;
        ensure!(
            self.wait("adjustment settled", |s| {
                let a = &s.connected.agent;
                a.edit.is_none()
                    && a.load.is_none()
                    && a.document
                        .as_ref()
                        .is_some_and(|d| replay::is(d, replay::LEFT_LESS))
            })
            .await?
        );
        let doc = runs.document(id).await.ok().context("answer")?;
        record("budget changed", replay::is(&doc, replay::LEFT_LESS));
        self.picture("14-budget", None).await?;
        let log = runs.history(key).await.ok().context("history")?;
        record("agent refused", log.contains(&Activity::Declined));
        record(
            "agent allowed",
            log.contains(&Activity::Approved)
                && log
                    .iter()
                    .filter(|e| matches!(e, Activity::Used(..)))
                    .count()
                    == 1,
        );
        record(
            "agent replay",
            script.calls() == 8
                && log.contains(&Activity::Paused)
                && log.contains(&Activity::Continued),
        );
        self.asked_again(id, &script).await
    }

    /// Someone who asked and touched nothing sees the whole width of the
    /// answer without asking for it: at its full size, or a little smaller
    /// where all of it is seen for that, down to its last row. It is smaller
    /// still, as far as its smallest words can be read, only where its
    /// columns, or the question beside it, are wider than the canvas. What was
    /// asked is seen before it, or named over it.
    async fn answer_shown(&mut self, name: &str, picture: &str) -> Result<()> {
        self.pause(1200).await;
        // Also where it is not as it should be: that is to be looked at.
        self.picture(picture, None).await?;
        let (shown, how) = self.update(|s, _, cx| {
            let canvas = s.canvas.read(cx);
            let (camera, area) = (canvas.camera(), s.area());
            let at = s.answer_bounds(cx).map(|r| camera.project(r, area.view));
            let zoom = camera.zoom();
            let layer = s.answer_layer.read(cx);
            // The line for asking on may wait under the bar.
            let foot = layer.asks_on() * zoom;
            let whole = at.is_some_and(|at| {
                at.origin.y >= area.free.origin.y - 1.
                    && at.end().y - foot <= area.free.end().y + 1.
            });
            let beside = layer.before_it().map(|r| camera.project(r, area.view));
            let from = beside.into_iter().chain(at).map(|r| r.origin.x);
            let from = from.fold(f32::MAX, f32::min);
            let across = at.is_some_and(|at| {
                from >= area.free.origin.x - 1. && at.end().x <= area.free.end().x + 1.
            });
            // What is drawn larger can be read from further off.
            let seen = at.map_or(0., |at| (area.free.end().x - at.origin.x) / zoom);
            let least = match (layer.is_made(), across) {
                (true, _) => layer.reads_from(seen),
                (_, true) => crate::shell::answer::READS,
                (_, false) => crate::shell::rest::LEAST,
            };
            // What was asked for is not cut through, wherever the rest stands.
            let main = at
                .is_none_or(|at| at.origin.x + layer.main_wide() * zoom <= area.free.end().x + 1.);
            let near = zoom >= 0.99 || whole && zoom >= least;
            // What they asked is there as well, or its name over the row.
            let named = s.begun_before(camera, cx);
            let named = across && beside.is_some() || named.iter().any(|row| row.seen > 0.99);
            let shown = s.answer_in_sight(cx) && main && near && named;
            let (free, touched) = (area.free, canvas.touched());
            let how =
                format!("zoom {zoom} at {at:?} in {free:?}, asked seen {named}, touched {touched}");
            (shown, how)
        })?;
        ensure!(record(name, shown), "{name}: {how}");
        Ok(())
    }

    /// Asks on for the changed budget: the new answer joins the first.
    async fn asked_again(&mut self, first: CardId, script: &Scripted) -> Result<()> {
        let calls = script.calls();
        self.update(|s, _, cx| {
            s.answer_layer.update(cx, |_, cx| {
                cx.emit(AnswerIntent::Further {
                    card: first,
                    words: "The same for body budget $1,600".into(),
                    typed: true,
                });
            });
        })?;
        let came = self
            .wait("answer for the new budget", |s| {
                let a = &s.connected.agent;
                a.done
                    && a.load.is_none()
                    && a.answer.is_some_and(|id| id != first)
                    && a.document.as_ref().is_some_and(|d| {
                        d.answer.blocks().iter().any(|b| {
                            matches!(&b.part, core::Part::Written {
                                section: core::Section::Title { text },
                            } if text == replay::ANEW)
                        })
                    })
            })
            .await?;
        let joined = self.update(|s, _, cx| {
            let before = s.answer_layer.read(cx).history.last()?;
            Some(before.read(cx).doc.as_ref()?.0.card)
        })?;
        self.answer_shown("new answer in sight", "15-again").await?;
        ensure!(record(
            "asked again for the new budget",
            came && joined == Some(first) && script.calls() == calls + 1,
        ));
        Ok(())
    }
    /// A real question through the local service, pictured at every stage.
    /// `n` numbers the pictures; the second question follows the first. A
    /// `short` one ends with its answer, seen near and from afar.
    /// Asks it in the field, once whatever ran before has settled.
    async fn put_to_agent(&mut self, words: &str, picture: &str) -> Result<()> {
        // The last run closes its journal after its answer is shown.
        for _ in 0..250 {
            if self
                .update(|s, _, _| !s.connected.agent.live && s.connected.agent.start.is_none())?
            {
                break;
            }
            self.pause(80).await;
        }
        self.fresh().await?;
        // Questions are asked in the window in front; a new canvas gets its
        // run host a moment after it opens.
        for _ in 0..250 {
            self.host()?.borrow_mut().hold_active();
            if self.update(|s, _, _| s.runs().is_some())? {
                break;
            }
            self.pause(80).await;
        }
        self.update(|s, w, cx| {
            s.connected.agent.script = None;
            s.new_field(w, cx);
            // Asked, whatever the field would guess.
            s.field.agent = Some(true);
            s.type_in_field(words, w, cx);
            s.field.highlight = s
                .field
                .rows
                .iter()
                .position(|r| matches!(&r.pick,Pick::Agent(q) if q==words))
                .context("missing agent choice")?;
            Ok::<_, anyhow::Error>(())
        })??;
        self.picture(picture, None).await?;
        // The rows may have settled while the picture was taken.
        self.update(|s, w, cx| {
            s.field.highlight = s
                .field
                .rows
                .iter()
                .position(|r| matches!(&r.pick,Pick::Agent(q) if q==words))
                .context("missing agent choice")?;
            s.accept_field(w, cx);
            Ok::<_, anyhow::Error>(())
        })??;
        Ok(())
    }

    /// One real question from beginning to end, looked at all the way: while
    /// it reads, its answer, and the way there once that is started. What
    /// stands behind ">>" is said to it while it works, and what stands behind
    /// "<<" is the reply to what the answer asks at its end. What stands behind
    /// "++" they ask once they have the answer.
    pub(super) async fn asked(&mut self, words: &str, n: usize) -> Result<()> {
        let (words, reply) = match words.split_once(" << ") {
            Some((words, reply)) => (words, Some(reply)),
            None => (words, None),
        };
        let (words, on) = match words.split_once(" ++ ") {
            Some((words, on)) => (words, Some(on)),
            None => (words, None),
        };
        let (words, said) = match words.split_once(" >> ") {
            Some((words, said)) => (words, Some(said)),
            None => (words, None),
        };
        let name = |what: &str| format!("asked-{n}-{what}");
        self.put_to_agent(words, &name("question")).await?;
        self.answered(n, "at", said).await?;
        self.pause(900).await;
        self.picture(&name("answer"), None).await?;
        self.lower(n, "answer").await?;
        self.spent(n).await?;
        self.recorded(n)?;
        // Something they ask once they have looked at it.
        if let Some(words) = on {
            self.update(|s, _, cx| {
                let card = s.connected.agent.answer.context("no answer")?;
                s.answer_layer.update(cx, |_, cx| {
                    let (words, typed) = (words.to_owned(), true);
                    cx.emit(AnswerIntent::Further { card, words, typed });
                });
                Ok::<_, anyhow::Error>(())
            })??;
            self.answered(n, "on", None).await?;
            self.pause(900).await;
            self.picture(&name("further"), None).await?;
            self.lower(n, "further").await?;
            self.spent(n).await?;
            self.recorded(n + 20)?;
        }
        if let Some(words) = reply {
            self.update(|s, _, cx| {
                let card = s.connected.agent.answer.context("no answer")?;
                s.answer_layer.update(cx, |layer, cx| {
                    let layer = layer.doc.as_ref().is_some_and(|(doc, _)| doc.asks_back());
                    let (words, typed) = (words.to_owned(), true);
                    cx.emit(AnswerIntent::Further { card, words, typed });
                    layer.then_some(()).context("it asks nothing back")
                })
            })??;
            self.answered(n, "again", None).await?;
            self.pause(900).await;
            self.picture(&name("changed"), None).await?;
            self.lower(n, "changed").await?;
            self.spent(n).await?;
            self.recorded(n + 50)?;
        }
        let whole = self.cx.update(|w, _| w.viewport_size())?;
        let small = gpui::size(gpui::px(NARROW), whole.height);
        self.update(|_, w, _| w.resize(small))?;
        self.pause(1200).await;
        self.update(|s, _, cx| {
            s.come_to(crate::shell::rest::Asked::Answer, None, cx);
        })?;
        self.pause(900).await;
        self.picture(&name("narrow"), None).await?;
        self.lower(n, "narrow").await?;
        self.update(|_, w, _| w.resize(whole))?;
        self.pause(900).await;
        self.begins(n).await
    }

    /// Looks on until the answer is there.
    async fn answered(&mut self, n: usize, what: &str, mut said: Option<&str>) -> Result<()> {
        const EACH: Duration = Duration::from_secs(2);
        const SAID: Duration = Duration::from_secs(9);
        let started = Instant::now();
        let mut looks = 0;
        loop {
            self.host()?.borrow_mut().hold_active();
            let (done, over) = self.update(|s, _, _| {
                let a = &s.connected.agent;
                let done = a.done && a.load.is_none() && a.document.is_some();
                (done, !a.live && a.start.is_none() && !a.done)
            })?;
            if done {
                break;
            }
            println!("STEP {n} look {}", started.elapsed().as_millis());
            if let Some(text) = said.take_if(|_| started.elapsed() > SAID) {
                self.update(|s, w, cx| {
                    let run = s.running.as_ref().map(|r| r.view.id);
                    let run = run.context("nothing works that could be told")?;
                    let text = text.to_owned();
                    s.run_intent(RunIntent::Say { run, text }, w, cx);
                    Ok::<_, anyhow::Error>(())
                })??;
                println!("STEP {n} said {}", started.elapsed().as_millis());
            }
            let name = format!("asked-{n}-{what}-{looks:02}");
            self.picture(&name, None).await?;
            looks += 1;
            if over || started.elapsed() > Duration::from_secs(400) {
                self.spent(n).await?;
                anyhow::bail!("the run ended without an answer");
            }
            self.pause(EACH.as_millis() as u64).await;
        }
        println!("STEP {n} answer {}", started.elapsed().as_millis());
        Ok(())
    }

    /// All it takes to draw the run again without asking anything.
    fn recorded(&mut self, n: usize) -> Result<()> {
        use p::Doer;
        let to = self.out.join(format!("recorded-{n}"));
        std::fs::create_dir_all(&to)?;
        let (files, looks) = self.update(|s, _, cx| {
            let layer = s.answer_layer.read(cx);
            let doc = s.connected.agent.document.clone();
            let (doc, asked) = (doc.context("no answer")?, layer.question.as_ref());
            let asked = asked.context("no question")?;
            let of = |url: &str| {
                let same = |s: &core::Source| s.page.as_ref().is_some_and(|p| p.0 == url);
                doc.sources.iter().position(same).map(|i| i + 1)
            };
            let pages: Vec<_> = asked
                .hits
                .iter()
                .filter_map(|hit| {
                    let page = of(&hit.url)?;
                    Some(serde_json::json!({
                        "page": page, "thread": hit.thread,
                        "found": hit.found.as_ref(), "says": hit.says.as_ref(),
                    }))
                })
                .collect();
            let road: Vec<_> = doc
                .road
                .iter()
                .flat_map(|road| &road.legs)
                .map(|leg| {
                    let by = match &leg.step.assignment.doer {
                        Doer::Person => "you",
                        Doer::Coding { .. } => "codex",
                        _ => "zephium",
                    };
                    serde_json::json!({
                        "title": leg.step.title, "by": by, "at": "todo", "makes": leg.makes,
                    })
                })
                .collect();
            let threads: Vec<&str> = asked.threads.iter().map(AsRef::as_ref).collect();
            let run = serde_json::json!({ "threads": threads, "pages": pages, "road": road });
            let files = [
                ("asked.txt", asked.words.to_string()),
                (
                    "answer.json",
                    serde_json::to_string_pretty(doc.answer.blocks())?,
                ),
                ("pages.json", serde_json::to_string_pretty(&doc.sources)?),
                ("run.json", serde_json::to_string_pretty(&run)?),
                (
                    "made.json",
                    zephium_host::cards::runs::saved::drawn(&doc).to_string(),
                ),
            ];
            let look = |(i, s): (usize, &core::Source)| {
                let (url, _) = s.page.as_ref()?;
                Some((i + 1, layer.look_now(url)?))
            };
            let looks: Vec<_> = doc.sources.iter().enumerate().filter_map(look).collect();
            Ok::<_, anyhow::Error>((files, looks))
        })??;
        for (name, held) in files {
            std::fs::write(to.join(name), held)?;
        }
        for (i, picture) in looks {
            let size = picture.size(0);
            let mut bytes = picture.as_bytes(0).unwrap_or_default().to_vec();
            for px in bytes.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            let (wide, high) = (size.width.0 as u32, size.height.0 as u32);
            if let Some(image) = image::RgbaImage::from_raw(wide, high, bytes) {
                image.save_with_format(to.join(format!("{i}.img")), image::ImageFormat::Png)?;
            }
        }
        Ok(())
    }

    /// What stands further down, a window at a time.
    async fn lower(&mut self, n: usize, what: &str) -> Result<()> {
        for i in 1..5 {
            let more = self.update(|s, _, cx| {
                let Some(answer) = s.answer_bounds(cx) else {
                    return false;
                };
                s.canvas.update(cx, |c, cx| {
                    let (camera, view) = (c.camera(), c.viewport().size);
                    let (at, high) = (camera.center, view.y / camera.zoom());
                    let below = at.y + high / 2. < answer.origin.y + answer.size.y;
                    if below {
                        let to = model::Point::new(at.x, at.y + high * 0.75);
                        c.glide(Camera::new(to, camera.zoom()), cx);
                    }
                    below
                })
            })?;
            if !more {
                break;
            }
            self.pause(900).await;
            self.picture(&format!("asked-{n}-{what}-{i}"), None).await?;
        }
        Ok(())
    }

    /// Starts what it proposed. Work on code stays with the person here.
    async fn begins(&mut self, n: usize) -> Result<()> {
        use p::Doer;
        let begun = self.update(|s, _, _| {
            let doc = s.connected.agent.document.as_ref()?;
            let road = doc.road.as_ref()?;
            let code = road.legs.iter().enumerate().filter(|(_, leg)| leg.code);
            let theirs: Vec<usize> = code.map(|(i, _)| i).collect();
            for leg in &road.legs {
                println!(
                    "SEEN step {} for {:?}",
                    leg.step.title, leg.step.assignment.doer
                );
            }
            s.on_the_way((!theirs.is_empty()).then_some((theirs, Doer::Person)), true);
            Some(())
        })?;
        if begun.is_none() {
            println!("SEEN no way there was proposed");
            return Ok(());
        }
        let begun = self
            .wait("the way begun", |s| {
                let doc = s.connected.agent.document.as_ref();
                doc.and_then(|doc| doc.road.as_ref())
                    .is_some_and(|road| !road.tasks.is_empty())
            })
            .await?;
        ensure!(record("the way begun", begun));
        self.picture(&format!("asked-{n}-begun"), None).await?;
        self.pause(20_000).await;
        self.picture(&format!("asked-{n}-later"), None).await?;
        self.lower(n, "later").await
    }

    /// What it did, and what it came to in money.
    pub(super) async fn spent(&mut self, n: usize) -> Result<()> {
        use zephium_host::cards::runs::Activity;
        let run = self.update(|s, _, _| Some((s.runs()?, s.connected.agent.key?)))?;
        if let Some((runs, key)) = run
            && let Ok(log) = runs.history(key).await
        {
            let cost = log.iter().fold(0u64, |sum, step| match step {
                Activity::Model(usage) => sum + u64::from(usage.cost_micro_usd),
                _ => sum,
            });
            println!("SEEN question {n} cost {} cents", cost as f64 / 10_000.);
            for step in log {
                println!("SEEN {}", step.words());
            }
        }
        Ok(())
    }

    pub(super) async fn live_agent(&mut self, words: &str, n: u8) -> Result<()> {
        let name = |i: u8, what: &str| format!("{}-{what}", n + i);
        self.put_to_agent(words, &name(0, "question")).await?;
        let started = Instant::now();
        let mut plan = false;
        let mut page = false;
        let mut read = false;
        loop {
            self.host()?.borrow_mut().hold_active();
            let (planned, reading, finished, done, ended) = self.update(|s, _, _| {
                let a = &s.connected.agent;
                let board = s.board.borrow();
                let marked = |state| {
                    s.cards().iter().any(|c| {
                        matches!(c.kind, CardKind::Page(_))
                            && board
                                .runs
                                .get(&c.id)
                                .is_some_and(|(mark, _)| *mark == state)
                            && (state == flow::RunState::Working
                                || s.pages.borrow().presented(c.id))
                    })
                };
                let fates = |fate| {
                    a.projected
                        .as_ref()
                        .is_some_and(|v| v.results.values().flatten().any(|r| r.1 == fate))
                };
                (
                    a.projected.as_ref().is_some_and(|v| !v.plan.is_empty()),
                    marked(flow::RunState::Working) || fates(answer::Fate::Reading),
                    marked(flow::RunState::Done) || fates(answer::Fate::Read),
                    a.done && a.load.is_none() && a.document.is_some(),
                    !a.live && a.start.is_none() && !a.done,
                )
            })?;
            if planned && !plan {
                println!("STEP {n} plan {}", started.elapsed().as_millis());
                self.picture(&name(1, "plan"), None).await?;
                plan = true;
            } else if reading && !page {
                println!("STEP {n} reading {}", started.elapsed().as_millis());
                self.picture(&name(2, "reading"), None).await?;
                page = true;
            } else if finished && !read {
                println!("STEP {n} read {}", started.elapsed().as_millis());
                read = true;
            } else if done {
                println!("STEP {n} answer {}", started.elapsed().as_millis());
                break;
            }
            if ended || started.elapsed() > Duration::from_secs(280) {
                self.picture(&name(5, "interrupted"), None).await?;
                self.history().await?;
                anyhow::bail!("run ended");
            }
            self.pause(80).await;
        }
        // The view glides to the finished answer.
        self.pause(900).await;
        self.picture(&name(4, "answer"), None).await?;
        self.check_answer()?;
        let folded = self.update(|s, _, cx| {
            let map = s.search.read(cx);
            let work = s.answer_layer.read(cx);
            use zephium_host::cards::runs::Activity;
            work.question.is_some()
                && s.connected.agent.projected.as_ref().is_some_and(|row| {
                    row.activity.iter().all(|step| match step {
                        Activity::Search(id) => map.card() != Some(*id),
                        _ => true,
                    })
                })
        })?;
        ensure!(record("run search folded", folded));
        let written = self.update(|s, _, cx| {
            s.answer_layer
                .read(cx)
                .doc
                .as_ref()
                .is_some_and(|(doc, _)| doc.blocks.iter().any(answer::Block::written))
        })?;
        ensure!(record("live agent", (page || read) && written));
        // The whole run at once: question, what was read, the answer.
        self.update(|s, _, cx| {
            let answer = s.answer_bounds(cx);
            let run = s
                .run_cards()
                .values()
                .filter(|c| !matches!(c.kind, p::CardKind::Answer(_)))
                .map(|c| {
                    let b = c.bounds;
                    Rect::new(b.x as f32, b.y as f32, b.width.into(), b.height.into())
                })
                .reduce(join)
                .into_iter()
                .chain(answer)
                .reduce(join);
            if let Some(all) = run {
                s.look_near(all, 0.1, cx)
            }
        })?;
        self.pause(900).await;
        self.picture(&name(4, "whole"), None).await?;
        let control = self.update(|s, _, _| {
            let d = s.connected.agent.document.as_ref()?;
            let control = d.answer.blocks().iter().find_map(|b| match &b.part {
                crate::pages::runs::Part::Control { input, .. } => {
                    let Output::Control(now, _) = d.outputs.get(&b.id)? else {
                        return None;
                    };
                    let next = match input {
                        core::Input::Choice(labels) => (now + 1) % labels.len().max(1) as i64,
                        core::Input::Number { min, max } | core::Input::Range { min, max, .. } => {
                            (now - (now - min) * 2 / 5).clamp(*min, *max)
                        }
                    };
                    (next != *now).then_some((b.id, next))
                }
                _ => None,
            })?;
            Some((control.0, control.1, d.outputs.clone()))
        })?;
        // An answer without a choice to make has nothing to adjust.
        let Some((block, value, before)) = control else {
            println!("STEP {n} no control");
            return Ok(());
        };
        self.update(|s, _, cx| {
            s.answer_layer
                .update(cx, |l, cx| l.set_control(block, value, cx))
        })?;
        ensure!(
            self.wait("live adjustment", |s| {
                let a = &s.connected.agent;
                a.edit.is_none()
                    && a.load.is_none()
                    && a.document.as_ref().is_some_and(|d| d.outputs != before)
            })
            .await?
        );
        self.update(|s, _, cx| {
            if let Some(rect) = s.answer_bounds(cx) {
                s.look_near(rect, 0.3, cx)
            }
        })?;
        self.pause(900).await;
        self.picture(&name(5, "adjusted"), None).await
    }
    pub(super) async fn workflow(&mut self) -> Result<()> {
        self.fresh().await?;
        let url = format!("{}workflow", self.url);
        self.submit(&url, |p| matches!(p,Pick::Go(u) if u==&url))?;
        ensure!(
            self.wait("workflow page", |s| s.cards().iter().any(|c| s
                .store
                .state
                .pages
                .cards
                .get(&c.id)
                .is_some_and(|i| i.url == url && !i.failed && !i.loading)
                && s.pages.borrow().presented(c.id)))
                .await?
        );
        let page = self
            .update(|s, _, _| s.cards().first().map(|c| c.id))?
            .context("missing page")?;
        ensure!(self.open(page).await?);
        // Wait for paint without sending a click.
        let start = std::time::Instant::now();
        let send = loop {
            if let Some(send) = self.host()?.borrow().press(page, Some(&url), 280.)? {
                break send;
            }
            ensure!(
                start.elapsed() < std::time::Duration::from_secs(3),
                "the page did not paint"
            );
            self.pause(20).await;
        };
        println!(
            "SEEN page takes input after {} ms",
            start.elapsed().as_millis()
        );
        #[cfg(windows)]
        self.send_press(send).await?;
        #[cfg(target_os = "macos")]
        {
            drop(send);
            self.click_page(page, &url, 280.).await?;
        }
        ensure!(
            self.wait("download permission", |s| s.asking.iter().any(|a| a.card
                == page
                && matches!(a.question, Question::Download { .. })))
                .await?
        );
        self.picture("15-download", Some(page)).await?;
        let ticket = self
            .update(|s, _, _| {
                s.asking
                    .iter()
                    .find(|a| a.card == page && matches!(a.question, Question::Download { .. }))
                    .map(|a| a.id)
            })?
            .context("download")?;
        ensure!(self.press(ticket, 1).await?);
        ensure!(
            self.wait("download refused", |s| s
                .store
                .state
                .prompts
                .entries
                .is_empty()
                && s.downloads
                    .iter()
                    .any(|d| matches!(d.got, downloads::Got::Stopped)))
                .await?
        );
        self.flow(FlowIntent::Record)?;
        ensure!(
            self.wait("recording", |s| s.flow.recorder.is_some())
                .await?
        );
        for paused in [true, false] {
            self.flow(FlowIntent::PauseRecording(paused))?;
            ensure!(
                self.wait("recording pause", |s| s
                    .flow
                    .recorder
                    .as_ref()
                    .is_some_and(|v| v.paused == paused))
                    .await?
            );
        }
        self.flow(FlowIntent::Grab)?;
        ensure!(
            self.wait("picker ready", |s| s.connected.workflow.pointing)
                .await?
        );
        self.click_page(page, &url, 100.).await?;
        ensure!(
            self.wait("grab preview", |s| s
                .flow
                .grab
                .as_ref()
                .is_some_and(|v| v.preview.contains("Coastal walks")))
                .await?
        );
        self.picture("16-grab", Some(page)).await?;
        self.flow(FlowIntent::Keep)?;
        ensure!(
            self.wait("piece captured", |s| s.flow.grab.is_none()
                && s.flow.recorder.as_ref().is_some_and(|r| r.steps.len() >= 2))
                .await?
        );
        self.flow(FlowIntent::FinishRecording)?;
        ensure!(
            self.wait("workflow review", |s| s.flow.review.is_some())
                .await?
        );
        self.picture("17-review", None).await?;
        self.update(|s, _, cx| s.save_review(cx))?;
        ensure!(
            self.wait("workflow saved", |s| s.flow.review.is_none()
                && !s.flow.workflows.is_empty()
                && s.connected.workflow.rect.is_some()
                && s.store.state.canvas.pieces.keys().any(|id| s
                    .card(*id)
                    .is_some_and(|c| c.origin == Origin::Card(page))))
                .await?
        );
        let count = |s: &Shell| {
            let p = &s.store;
            p.state
                .attention
                .tasks
                .values()
                .filter(|(t, _)| {
                    matches!(t.context.owner, p::Owner::Workflow(_))
                        && t.state == p::TaskState::Done
                })
                .count()
        };
        let before = self.update(|s, _, _| count(s))?;
        let command = self
            .update(|s, _, _| s.flow.workflows.first().map(|w| w.command.to_string()))?
            .context("workflow")?;
        self.submit(&command, |p| matches!(p, Pick::Workflow(_)))?;
        ensure!(
            self.wait("workflow run", |s| count(s) > before
                && s.running.is_none()
                && {
                    let canvas = &s.store.state.canvas;
                    let on_board = canvas.boards.values().flat_map(|b| &b.pieces);
                    let mut read = canvas.pieces.values().chain(on_board);
                    read.any(|v| !v.stale && v.value.contains("Coastal walks"))
                })
            .await?
        );
        self.picture("18-board", None).await
    }
    /// A page keeps its place while its workspace is away, and says so when
    /// it has stopped.
    pub(super) async fn pages(&mut self) -> Result<()> {
        self.fresh().await?;
        let home = self.update(|s, _, _| s.workspace())?.context("workspace")?;
        let url = format!("{}long", self.url);
        self.submit(&url, |p| matches!(p,Pick::Go(u) if u==&url))?;
        let there = |s: &Shell| {
            s.cards()
                .iter()
                .find(|c| {
                    s.pages.borrow().presented(c.id)
                        && s.store
                            .state
                            .pages
                            .cards
                            .get(&c.id)
                            .is_some_and(|i| i.url == url && !i.failed && !i.loading)
                })
                .map(|c| c.id)
        };
        ensure!(self.wait("long page", |s| there(s).is_some()).await?);
        let page = self.update(|s, _, _| there(s))?.context("missing page")?;
        ensure!(self.open(page).await?);
        let at = PagePosition {
            scroll: 900,
            zoom_percent: 125,
        };
        self.host()?.borrow().move_page(page, at)?;
        ensure!(record("page moved", self.reaches(page, at).await?));
        self.picture("28-place-before", Some(page)).await?;
        self.update(Shell::create_workspace)?;
        // The profile keeps the page alive, but this workspace cannot reach it.
        ensure!(
            self.wait("page put away", |s| s.workspace() != Some(home)
                && !s.pages.borrow().exists(page))
                .await?
        );
        self.update(|s, w, cx| {
            s.escape(w, cx);
            s.switch_workspace(home, w, cx);
        })?;
        ensure!(
            self.wait("page back", |s| s.workspace() == Some(home)
                && there(s) == Some(page))
                .await?
        );
        record("page place kept", self.reaches(page, at).await?);
        if self
            .shell
            .read_with(self.cx, |s, _| s.place != Place::Open(page))?
        {
            ensure!(self.open(page).await?);
        }
        self.picture("28-place-after", Some(page)).await?;

        self.host()?.borrow().end_page(page)?;
        let stopped =
            |s: &Shell| s.board.borrow().crashed.contains(&page) && !s.pages.borrow().exists(page);
        ensure!(self.wait("page stopped", stopped).await?);
        self.picture("28-page-stopped", None).await?;
        // It stays stopped until the person asks for it again.
        record(
            "page stays stopped",
            self.shell.read_with(self.cx, |s, _| stopped(s))?,
        );
        self.back().await?;
        self.picture("28-card-stopped", None).await?;
        self.update(|s, w, cx| s.open(page, w, cx))?;
        self.wait("stopped page open", |s| s.place == Place::Open(page))
            .await?;
        self.update(|s, w, cx| s.command(Command::Reload, w, cx))?;
        ensure!(
            self.wait("page reloaded", |s| there(s) == Some(page)
                && !s.board.borrow().crashed.contains(&page))
                .await?
        );
        // The stopped view is gone, so this place comes from what was saved.
        record("page place restored", self.reaches(page, at).await?);
        self.picture("28-page-reloaded", Some(page)).await?;
        self.back().await
    }
    /// Waits for a page to stand at `to`, give or take a pixel of rounding.
    pub(super) async fn reaches(&mut self, page: CardId, to: PagePosition) -> Result<bool> {
        for _ in 0..60 {
            let read = self.host()?.borrow().position(page)?;
            if let Ok(Ok(Some(at))) = tokio::time::timeout(Duration::from_secs(3), read).await
                && at.zoom_percent == to.zoom_percent
                && at.scroll.abs_diff(to.scroll) <= 1
            {
                return Ok(true);
            }
            self.pause(80).await;
        }
        Ok(false)
    }
    pub(super) async fn places(&mut self) -> Result<()> {
        ensure!(self.wait("tasks", |s| s.has_places().0).await?);
        self.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
        // Written as a person does, done, and brought back.
        self.update(|s, w, cx| {
            let task = super::super::places::words::read("Dry the boots tomorrow", s.today());
            s.place_intent(PlaceIntent::Write { task, agent: false }, w, cx)
        })?;
        let boots = |s: &Shell| {
            s.store
                .state
                .attention
                .tasks
                .values()
                .find(|(t, _)| t.title == "Dry the boots")
                .map(|(t, _)| (t.id, t.state))
        };
        ensure!(self.wait("task written", |s| boots(s).is_some()).await?);
        self.picture("19-tasks", None).await?;
        let (id, _) = self.update(|s, _, _| boots(s))?.context("task")?;
        self.update(|s, w, cx| s.place_intent(PlaceIntent::Complete(id), w, cx))?;
        ensure!(
            self.wait("task done", |s| boots(s)
                .is_some_and(|(_, state)| state == p::TaskState::Done))
                .await?
        );
        let scope = self.update(|s, _, _| s.store.scope().0)?;
        // A fact is proposed first and known only once it is accepted.
        let product = self.host()?.borrow().product()?;
        let proposal = product
            .propose(
                scope,
                p::Proposal::Learn(p::Learning {
                    text: "Prefer coastal walks".into(),
                    source: "Field notes".into(),
                    by: p::Owner::Agent,
                    applies: p::AppliesTo::Workspace(scope.workspace.context("workspace")?),
                    links: vec![],
                }),
            )
            .await
            .ok()
            .context("proposal")?;
        ensure!(
            self.wait("suggestion shown", |s| s
                .store
                .state
                .attention
                .suggestions
                .contains_key(&proposal))
                .await?
        );
        ensure!(record(
            "proposal waits",
            !self.update(|s, _, _| s.has_places().1)?
        ));
        self.update(|s, _, cx| s.show_bell(cx))?;
        self.picture("20-needs", None).await?;
        self.update(|s, w, cx| {
            let keep = PlaceIntent::Decide {
                suggestion: proposal,
                keep: true,
            };
            s.place_intent(keep, w, cx)
        })?;
        ensure!(self.wait("knowledge", |s| s.has_places().1).await?);
        let id = self
            .update(|s, _, cx| {
                s.show_panel(Some(Panel::Knows), cx);
                s.store
                    .state
                    .attention
                    .facts
                    .iter()
                    .find_map(|(&k, (f, _))| (f.text == "Prefer coastal walks").then_some(k))
            })?
            .context("fact")?;
        self.picture("20-knowledge", None).await?;
        self.update(|s, w, cx| {
            s.place_intent(
                PlaceIntent::Correct {
                    fact: id,
                    text: "Prefer short walks".into(),
                },
                w,
                cx,
            )
        })?;
        ensure!(
            self.wait("knowledge corrected", |s| s
                .store
                .state
                .attention
                .facts
                .get(&id)
                .is_some_and(|(f, _)| f.text == "Prefer short walks"))
                .await?
        );
        self.update(|s, w, cx| s.place_intent(PlaceIntent::Forget(id), w, cx))?;
        ensure!(
            self.wait("knowledge forgotten", |s| !s.has_places().1
                && !s.store.state.attention.facts.contains_key(&id))
                .await?
        );
        self.update(|s, _, cx| s.show_panel(None, cx))
    }
    pub(super) async fn map(&mut self) -> Result<()> {
        self.fresh().await?;
        let url = format!("{}long", self.url);
        let page = self.enter(&url).await?;
        ensure!(record(
            "sidebar shows the page",
            self.update(|s, w, cx| s.sidebar_model(w, cx).chosen() == Some(side::card_key(page)))?
        ));
        self.back().await?;
        ensure!(record(
            "sidebar shows the canvas",
            self.update(|s, w, cx| s.sidebar_model(w, cx).chosen()
                == s.workspace().map(side::workspace_key))?
        ));
        self.submit("Lume", |p| matches!(p, Pick::Search { .. }))?;
        let (source, away) = self.update(|s, _, _| {
            let here = s.workspace();
            (
                here,
                s.store
                    .state
                    .places
                    .active
                    .iter()
                    .find(|w| Some(w.id) != here)
                    .map(|w| w.id),
            )
        })?;
        let source = source.context("missing workspace")?;
        let away = away.context("missing other workspace")?;
        ensure!(
            self.wait("profile accepted search", |s| s
                .store
                .link
                .feeds()
                .searches
                .borrow()
                .iter()
                .any(
                    |r| r.scope.workspace == Some(source) && r.request.query == "Lume"
                ))
            .await?
        );
        self.update(|s, w, cx| s.switch_workspace(away, w, cx))?;
        ensure!(
            self.wait("leave search", |s| s.workspace() == Some(away))
                .await?
        );
        // It may end while nobody looks, or only once they are back.
        let ended = self.update(|s, _, _| {
            let rows = s.store.link.feeds().searches.borrow();
            let here = |r: &&zephium_host::cards::SearchProgress| r.scope.workspace == Some(source);
            rows.iter()
                .rfind(here)
                .is_some_and(|r| matches!(r.state, zephium_host::cards::SearchState::Finished(_)))
        })?;
        println!("SEEN search ended while away {ended}");
        self.update(|s, w, cx| s.switch_workspace(source, w, cx))?;
        ensure!(
            self.wait("search map", |s| s.cards().iter().any(|c| s
                .subject(c.id)
                .is_some_and(|v| v
                    .subject
                    .at_address("https://lume.example.org/")
                    .is_some())))
                .await?
        );
        let in_sight = self
            .until(8, |s, cx| {
                let layer = s.search.read(cx);
                let canvas = s.canvas.read(cx);
                layer.card().is_some()
                    && !layer.unseen()
                    && !canvas.travelling()
                    && s.place == crate::shell::Place::Canvas
                    && layer
                        .bounds()
                        .is_some_and(|r| crate::shell::camera::shows(canvas.camera(), r, s.area()))
            })
            .await;
        if !in_sight {
            let why = self.update(|s, _, cx| {
                let (layer, canvas) = (s.search.read(cx), s.canvas.read(cx));
                format!(
                    "open {} unseen {} travelling {} touched {} at {:?} in {:?}",
                    layer.card().is_some(),
                    layer.unseen(),
                    canvas.travelling(),
                    canvas.touched(),
                    layer
                        .bounds()
                        .map(|r| canvas.camera().project(r, s.area().view)),
                    s.area().free
                )
            })?;
            self.picture("21-map-back", None).await?;
            anyhow::bail!("the search is not in sight: {why}");
        }
        ensure!(record("searches come back", in_sight));
        ensure!(record(
            "search stays on the canvas and out of the sidebar",
            self.update(|s, w, cx| {
                let model = s.sidebar_model(w, cx);
                s.search.read(cx).card().is_some_and(|id| {
                    model.row(side::card_key(id)).is_none()
                        && model.chosen() == s.workspace().map(side::workspace_key)
                })
            })?
        ));
        self.picture("21-map", None).await
    }
}
