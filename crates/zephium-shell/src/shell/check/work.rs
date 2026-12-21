use super::*;
use crate::pages::runs::{replay::Scripted, Activity, Output};
use answer::{AnswerIntent, Now, RunIntent};
use field::Pick;
use flow::FlowIntent;
use places::{Panel, PlaceIntent};
use zephium_canvas::model;
use zephium_host::cards::runs as core;
use zephium_host::product as p;

/// A place on the canvas that no card of the check is near.
const AWAY: f32 = 40_000.;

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
    fn flow(&mut self, intent: FlowIntent) -> Result<()> {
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
            s.island.open = true;
            cx.notify();
        })?;
        self.picture("23-island-run", None).await?;
        self.update(|s, _, cx| {
            s.island.open = false;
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
            let map = s.search.read(cx);
            let mut occupied = map.taken();
            occupied.extend(map.bounds());
            occupied.extend(
                s.cards()
                    .iter()
                    .filter(|c| s.store.subject(c.id).is_none())
                    // A search of a run is words on the sheet, not a card.
                    .filter(|c| {
                        let of_run = s.run_cards().get(&c.id);
                        !of_run.is_some_and(|c| matches!(c.kind, p::CardKind::Search(_)))
                    })
                    .map(|c| s.canvas_rect(c, cx)),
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
        let agent = |p: &Pick| matches!(p, Pick::Agent(_));
        if journey && std::env::var_os("ZEPHIUM_MODEL_ORIGIN").is_none() {
            self.submit(words, agent)?;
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
        self.submit(words, agent)?;
        // The sheet names the site, never its address.
        let site = media::site_name(&self.url).context("check site")?;
        for (calls, choice) in [(2, FlowIntent::DoItMyself), (5, FlowIntent::AllowOnce)] {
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
            self.flow(choice)?;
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
                    && a.document.as_ref().is_some_and(|d| {
                        matches!(
                            d.outputs.get(&3),
                            Some(Output::Comparison {
                                recommended: Some(1),
                                ..
                            })
                        )
                    })
            })
            .await?
        );
        ensure!(
            self.wait("workspace named from the question", |s| {
                s.store.state.canvas.workspace.name == "Compare the A7C II and A7 III"
            })
            .await?
        );
        ensure!(
            self.wait("finished answer has its values", |s| {
                let Some(key) = s.connected.agent.key else {
                    return false;
                };
                s.store
                    .state
                    .attention
                    .outcomes
                    .get(&key.run)
                    .is_some_and(|o| {
                        o.line.contains("9")
                            && o.line.contains("700")
                            && !o.line.contains(['{', '}'])
                    })
            })
            .await?
        );
        ensure!(record(
            "field owns the finished reply",
            self.until(4, |s, cx| s.answer_in_field()
                && !s.canvas.read(cx).travelling())
                .await
        ));
        self.picture("13-field-answer", None).await?;
        self.update(|s, w, cx| {
            let serial = s.connected.agent.preview.context("missing field answer")?;
            s.open_reply(serial, false, w, cx);
            Ok::<_, anyhow::Error>(())
        })??;
        ensure!(record(
            "run owns the open document",
            self.until(4, |s, cx| !s.answer_in_field()
                && s.shows_answer(cx)
                && s.answer_layer.read(cx).doc.is_some())
                .await
        ));
        self.picture("13-agent", None).await?;
        self.update(|s, _, cx| {
            let paper = s.answer_bounds(cx).context("missing sheet")?;
            let positions = &s.search.read(cx).spine.positions;
            ensure!(positions.len() >= 2 && positions.values().all(|r| !r.overlaps(paper)));
            let work = positions.values().copied().fold(paper, crate::model::union);
            s.look_at(work, cx);
            Ok::<_, anyhow::Error>(())
        })??;
        self.picture("13-agent-pages", None).await?;
        self.update(|s, _, cx| {
            let at = s
                .search
                .read(cx)
                .spine
                .positions
                .values()
                .min_by(|a, b| a.origin.y.total_cmp(&b.origin.y))
                .copied()
                .context("missing source page")?;
            s.look_at(at, cx);
            Ok::<_, anyhow::Error>(())
        })??;
        self.picture("13-agent-page-near", None).await?;
        self.update(|s, _, cx| s.face_answer(cx))?;
        ensure!(self.until(4, |s, cx| !s.canvas.read(cx).travelling()).await);
        self.check_answer()?;
        self.agent_frame().await?;
        let (runs, key, id) = self
            .update(|s, _, cx| {
                let a = &s.connected.agent;
                let id = a.answer?;
                let result = (s.runs()?, a.key?, id);
                s.answer_layer
                    .update(cx, |l, cx| l.set_control(2, 1600, cx));
                Some(result)
            })?
            .context("missing answer")?;
        ensure!(
            self.wait("adjustment settled", |s| {
                let a = &s.connected.agent;
                a.edit.is_none()
                    && a.load.is_none()
                    && a.document.as_ref().is_some_and(|d| {
                        matches!(
                            d.outputs.get(&3),
                            Some(Output::Comparison {
                                recommended: Some(2),
                                ..
                            })
                        )
                    })
            })
            .await?
        );
        let doc = runs.document(id).await.ok().context("answer")?;
        record(
            "budget changed",
            matches!(doc.outputs.get(&4),Some(Output::Chart(v)) if v==&[-599,101])
                && doc.answer.written_for().get(&2) == Some(&2400),
        );
        self.picture("14-budget", None).await?;
        self.update(|_, _, cx| cx.emit(AnswerIntent::Rewrite(id)))?;
        ensure!(
            self.wait("opening rewritten", |s| s
                .connected
                .agent
                .document
                .as_ref()
                .is_some_and(|d| d.answer.written_for().get(&2) == Some(&1600)))
                .await?
        );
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
            script.calls() == 11
                && log.contains(&Activity::Paused)
                && log.contains(&Activity::Continued)
                && log.contains(&Activity::Adjusted(2)),
        );
        self.update(|_, _, cx| {
            cx.emit(AnswerIntent::Further(
                id,
                "How much is the A7 III body?".into(),
            ))
        })?;
        ensure!(
            self.wait("follow-up in the same thread", |s| {
                let a = &s.connected.agent;
                a.done
                    && a.key != Some(key)
                    && a.projected
                        .as_ref()
                        .is_some_and(|row| row.thread == key.run)
                    && a.answer.is_some_and(|card| card != id)
            })
            .await?
        );
        self.update(|s, _, cx| {
            let spine = &s.search.read(cx).spine;
            ensure!(spine.rows.len() == 1 && spine.rows[0].run.requests.len() == 2);
            ensure!(s.answer_layer.read(cx).history.len() == 1);
            s.face_answer(cx);
            Ok::<_, anyhow::Error>(())
        })??;
        self.picture("14-agent-follow-up", None).await?;
        ensure!(self.update(|s, _, cx| s.fold_agent(cx))?);
        self.picture("14-agent-folded", None).await?;
        self.update(|s,w,cx| {
            s.new_field(w, cx);
            s.type_in_field("1600 - 1499", w, cx);
            ensure!(matches!(s.field.rows.first().map(|r| &r.pick), Some(Pick::Copy(answer)) if answer.value == "101"));
            Ok::<_, anyhow::Error>(())
        })??;
        self.picture("14-quick-answer", None).await?;
        self.update(|s, w, cx| s.field_escape(w, cx))?;
        Ok(())
    }
    /// A real question through the local service, pictured at every stage.
    /// `n` numbers the pictures; the second question follows the first. A
    /// `short` one ends with its answer, seen near and from afar.
    pub(super) async fn live_agent(&mut self, words: &str, n: u8, short: bool) -> Result<()> {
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
        let name = |i: u8, what: &str| format!("{}-{what}", n + i);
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
        self.picture(&name(0, "question"), None).await?;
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
                self.picture(&name(3, "sources"), None).await?;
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
        if self.update(|s, _, _| s.answer_in_field())? {
            self.picture(&name(4, "field-reply"), None).await?;
            self.update(|s, w, cx| {
                if let Some(serial) = s.connected.agent.preview {
                    s.open_reply(serial, false, w, cx);
                }
            })?;
        }
        // The view glides to the finished answer.
        self.pause(900).await;
        self.picture(&name(4, "answer"), None).await?;
        self.check_answer()?;
        if short {
            self.update(|s, _, cx| {
                if let Some(answer) = s.answer_bounds(cx) {
                    s.canvas.update(cx, |c, cx| {
                        c.glide(Camera::new(answer.center(), 0.34), cx);
                    });
                }
            })?;
            self.pause(900).await;
            self.picture(&name(5, "far"), None).await?;
            return Ok(());
        }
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
                .is_some_and(|(doc, _)| {
                    doc.blocks.iter().any(|b| {
                        matches!(&b.part, answer::Part::Text { text, .. } if !text.trim().is_empty())
                    })
                })
        })?;
        ensure!(record("live agent", plan && (page || read) && written));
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
        self.update(|s, _, cx| s.show_panel(Some(Panel::Needs), cx))?;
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
        ensure!(
            self.until(8, |s, cx| {
                let layer = s.search.read(cx);
                let canvas = s.canvas.read(cx);
                layer.card().is_some()
                    && !layer.unseen()
                    && !canvas.travelling()
                    && s.place == crate::shell::Place::Canvas
                    && layer
                        .subject_bounds()
                        .is_some_and(|r| crate::shell::camera::shows(canvas.camera(), r, s.area()))
            })
            .await
        );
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
        self.picture("21-map", None).await?;
        let camera = self.update(|s, _, cx| {
            let layer = s.search.read(cx);
            let spine = layer.spine.bounds().context("missing timeline")?;
            ensure!(layer.spine.rows.len() >= 2);
            let camera = s.canvas.read(cx).camera();
            s.look_at(spine, cx);
            Ok::<_, anyhow::Error>(camera)
        })??;
        self.picture("21-timeline", None).await?;
        self.update(|s, _, cx| s.canvas.update(cx, |c, cx| c.glide(camera, cx)))?;
        ensure!(self.until(4, |s, cx| !s.canvas.read(cx).travelling()).await);
        Ok(())
    }
}
