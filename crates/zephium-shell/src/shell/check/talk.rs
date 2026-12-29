use super::*;
use crate::pages::runs::replay::Scripted;
use zephium_host::page_tools::PassageResult;
use zephium_ui::tokens::space;

pub(super) const FIRST: &str = "What resolution does it have?";
pub(super) const SECOND: &str = "And how much does it cost?";

/// Only state and counts. Neither page text nor an address belongs in the log.
fn observed(s: &Shell) -> String {
    let a = &s.connected.agent;
    let t = s.front.talk.as_ref();
    let notes = s
        .cards()
        .iter()
        .filter(|c| matches!(c.kind, CardKind::Note(_)))
        .count();
    let tools = &s.front.tools;
    let page = s.open_page_id().map(|id| {
        (
            s.pages.borrow().anonymous(id),
            s.pages.borrow().presented(id),
            s.page_state(id).map(|p| (p.loading, p.failed)),
        )
    });
    let panel = t.map(|t| (t.changed, t.citation.get(), t.keep.get()));
    let about = tools.about.as_ref().map(|a| (a.readable, a.failure));
    let run = a.projected.as_ref().map(|r| {
        (
            r.state,
            r.live,
            r.error.is_some(),
            r.streaming.len(),
            r.document.as_ref().map(|d| d.sources.len()),
        )
    });
    format!(
        "place {:?} anonymous/presented/(loading,failed) {page:?} panel(changed,cite,keep) {panel:?} \
         epoch {} ready {} questions/error {about:?} mark {:?} starting {} \
         state/live/error/stream/sources {run:?} calls {:?} notes {notes}",
        s.place,
        tools.epoch,
        tools.presented,
        tools.passage,
        a.start.is_some(),
        a.script.as_ref().map(Scripted::calls)
    )
}

impl<H: Capture> Check<'_, H> {
    async fn talk_step(
        &self,
        label: &str,
        want: &'static str,
        condition: impl Fn(&Shell) -> bool,
    ) -> Result<()> {
        println!("SEEN {label} waiting for {want}");
        ensure!(self.within_seconds(label, 14, condition).await?, want);
        Ok(())
    }

    fn question(&mut self, words: &'static str) -> Result<()> {
        self.update(|s, w, cx| {
            let talk = s.front.talk.as_ref().context("missing composer")?;
            if words == FIRST {
                let focused = talk.input.focus_handle(cx).is_focused(w);
                ensure!(
                    record("composer retained focus", focused),
                    "composer lost focus on arrival"
                );
            }
            talk.input.update(cx, |i, cx| {
                if words != FIRST {
                    i.focus(w, cx);
                }
                i.set_value(words, w, cx)
            });
            Ok::<_, anyhow::Error>(())
        })??;
        self.key("enter").context("submitting the question")
    }

    async fn scroll_at(&self, id: CardId, want: i32) -> Result<()> {
        let start = Instant::now();
        loop {
            let read = self.host()?.borrow().position(id).inspect_err(|_| {
                println!("SEEN expected scroll near {want}, no resident page to measure");
            })?;
            let scroll = tokio::time::timeout(Duration::from_secs(2), read)
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .map(|p| p.scroll);
            if scroll.is_some_and(|y| y.abs_diff(want) <= 24) {
                return Ok(());
            }
            if start.elapsed() > Duration::from_secs(5) {
                println!("SEEN expected scroll near {want}, saw {scroll:?}");
                record("passage position", false);
                anyhow::bail!("passage position");
            }
            self.pause(80).await;
        }
    }

    /// Goes over the last answer with the pointer, from its buttons upwards,
    /// until it is on the mark of the page. A mark stands within the words,
    /// and those of earlier answers stand above.
    fn citation(&mut self) -> Result<gpui::Point<gpui::Pixels>> {
        let keep = self
            .update(|s, _, _| s.front.talk.as_ref()?.keep.get())?
            .context("answer")?;
        let right = self.cx.update(|w, _| w.viewport_size().width)?;
        self.update(|s, _, cx| s.dialogue.update(cx, |d, _| d.cited.set(None)))?;
        let top = size::field_bar() + space::s8();
        let mut at = gpui::point(keep.x, keep.y);
        while at.y > top {
            self.cx.update(|w, cx| {
                w.dispatch_event(
                    PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers: Default::default(),
                    }),
                    cx,
                );
            })?;
            let on = self.update(|s, _, _| s.front.talk.as_ref()?.citation.get())?;
            if let Some(at) = on {
                return Ok(at);
            }
            // Closer steps than a mark is wide or high.
            at.x += space::s6();
            if at.x >= right {
                at = gpui::point(keep.x, at.y - space::s6());
            }
        }
        anyhow::bail!("no mark of the page in the answer")
    }

    async fn passage(&mut self, id: CardId) -> Result<()> {
        println!("SEEN moving page to 500 before hover");
        self.host()?
            .borrow()
            .move_page(
                id,
                PagePosition {
                    scroll: 500,
                    zoom_percent: 100,
                },
            )
            .context("moving the camera page before hover")?;
        self.scroll_at(id, 500).await?;
        // The answer is whole a frame before its buttons are drawn.
        self.talk_step("answer drawn", "the buttons under the answer", |s| {
            s.front
                .talk
                .as_ref()
                .is_some_and(|t| t.keep.get().is_some())
        })
        .await?;
        self.picture("talk-answered", Some(id)).await?;
        let at = self.citation()?;
        println!("SEEN the mark of the page at {at:?}");
        self.talk_step("passage lit", "hover matched the passage", |s| {
            s.front.tools.passage == Some(PassageResult::Previewed)
        })
        .await?;
        self.scroll_at(id, 500).await?;
        self.click(at).await?;
        self.talk_step("passage clicked", "click matched the passage", |s| {
            s.front.tools.passage == Some(PassageResult::Scrolled)
        })
        .await?;
        self.scroll_at(id, 0).await?;
        record("passage scrolled", true);
        self.picture("talk-marked", Some(id)).await
    }

    pub(super) async fn talk(&mut self, port: u16) -> Result<()> {
        self.walk_talk(port).await.inspect_err(|why| {
            let action = why
                .downcast_ref::<&'static str>()
                .copied()
                .unwrap_or("window or input unavailable");
            let state = self
                .shell
                .read_with(self.cx, |s, _| observed(s))
                .unwrap_or_else(|_| "window closed".into());
            println!("SEEN talk interrupted at {action}, saw {state}");
        })
    }

    pub(super) async fn camera_talk(&mut self, script: &Scripted) -> Result<(CardId, usize)> {
        self.talk_step("camera ready", "completed run with a camera source", |s| {
            let a = &s.connected.agent;
            a.done && !a.live && a.document.as_ref().is_some_and(|d| !d.sources.is_empty())
        })
        .await?;
        let id = self
            .update(|s, _, _| {
                s.connected
                    .agent
                    .document
                    .as_ref()?
                    .sources
                    .first()
                    .map(|p| p.card)
            })?
            .context("camera page")?;
        let before = script.calls();
        println!("SEEN entering camera and pressing page shortcut");
        // Keep the run's public view. Visit would replace it with a private
        // throwaway view, which deliberately has no page reader.
        self.update(|s, w, cx| s.enter_card(id, w, cx))?;
        self.key(key!("alt-p"))?;
        self.talk_step(
            "margin opened",
            "shortcut opened the camera composer",
            |s| s.front.talk.is_some() && s.open_page_id() == Some(id),
        )
        .await?;
        self.talk_step("open page", "open and presented anonymous camera", |s| {
            s.place == Place::Open(id)
                && s.top.value() == 1.
                && s.card(id).is_some_and(|c| c.open)
                && s.pages.borrow().presented(id)
                && s.pages.borrow().anonymous(id)
                && s.store.state.canvas.bindings.anonymous.contains(&id)
        })
        .await?;
        self.talk_step(
            "local questions",
            "what one asks of a shop without another model call",
            |s| {
                s.front.talk.is_some()
                    && script.calls() == before
                    && s.front.tools.about.as_ref().is_some_and(|a| {
                        a.kind == Some(zephium_host::page_tools::PageKind::Product)
                    })
            },
        )
        .await?;
        Ok((id, before))
    }

    pub(super) async fn first_page_answer(&mut self, id: CardId) -> Result<()> {
        self.talk_step(
            "answer streaming",
            "partial text while running beside page",
            |s| {
                s.talking_here()
                    && s.connected
                        .agent
                        .projected
                        .as_ref()
                        .is_some_and(|r| r.live && !r.streaming.is_empty())
            },
        )
        .await?;
        self.talk_step("page answer", "completed 33 MP answer", |s| {
            let a = &s.connected.agent;
            a.done
                && !a.live
                && s.talking_here()
                && s.place == Place::Open(id)
                && a.document.as_ref().is_some_and(|d| {
                    d.answer.blocks().len() == 1
                        && d.sources
                            .iter()
                            .any(|source| source.card == id && source.text.contains("33 MP"))
                })
        })
        .await?;
        Ok(())
    }

    async fn walk_talk(&mut self, port: u16) -> Result<()> {
        println!("SEEN preparing empty workspace and local camera replay");
        self.host()?.borrow_mut().hold_active();
        self.fresh().await?;
        self.talk_step(
            "workspace active",
            "agent access to the empty workspace",
            |s| s.runs().is_some(),
        )
        .await?;
        let script = Scripted::talk(port).ok().context("local page script")?;
        self.update(|s, w, cx| {
            s.connected.agent.script = Some(script.clone());
            s.start_agent("Open the A7C II body".into(), None, w, cx);
        })?;
        let (id, before) = self.camera_talk(&script).await?;
        self.picture("talk-open", Some(id)).await?;
        self.question(FIRST)?;
        self.first_page_answer(id).await?;
        self.passage(id).await?;
        self.question(SECOND)?;
        self.talk_step(
            "follow up",
            "price from the same page with previous answer in context",
            |s| {
                let a = &s.connected.agent;
                a.done
                    && !a.live
                    && script.calls() == before + 2
                    && a.document.as_ref().is_some_and(|d| {
                        d.request() == SECOND
                            && d.sources
                                .iter()
                                .any(|p| p.card == id && p.text.contains("2199"))
                    })
            },
        )
        .await?;
        self.question("What is included?")?;
        self.talk_step("answer pending", "third question still running", |s| {
            script.calls() == before + 3
                && s.connected
                    .agent
                    .projected
                    .as_ref()
                    .is_some_and(|r| r.live && !r.streaming.is_empty())
        })
        .await?;
        println!("SEEN requesting Stop on the live page run");
        self.run_button(answer::RunIntent::Stop)?;
        self.talk_step("answer stopped", "paused and no longer streaming", |s| {
            !s.connected.agent.live
                && matches!(
                    s.running.as_ref().map(|r| &r.view.now),
                    Some(answer::Now::Stopped(label)) if label == "Stopped"
                )
        })
        .await?;
        let url = format!("{}a7-iii", self.url);
        let epoch = self.update(|s, _, _| s.front.tools.epoch)?;
        println!("SEEN navigating to the second camera on the same card");
        ensure!(record(
            "navigation accepted",
            self.update(|s, _, _| s.pages.borrow().navigate(id, &url))?
        ));
        self.talk_step(
            "page changed",
            "new document with notice and fresh questions",
            |s| {
                s.front.tools.epoch != epoch
                    && s.front.talk.as_ref().is_some_and(|t| t.changed)
                    && s.front.tools.about.as_ref().is_some_and(|a| a.readable)
            },
        )
        .await?;
        self.key(key!("alt-p"))?;
        self.talk_step("margin closed", "composer dismissed on same page", |s| {
            s.front.talk.is_none() && s.place == Place::Open(id)
        })
        .await?;
        self.key(key!("alt-p"))?;
        self.talk_step(
            "page thread restored",
            "both camera answers and Keep button",
            |s| {
                // While it slides, a press is nobody's.
                !s.tools.aside.moving()
                    && s.front
                        .talk
                        .as_ref()
                        .is_some_and(|t| t.keep.get().is_some())
                    && [FIRST, SECOND].iter().all(|words| {
                        s.run_cards().values().any(|c| {
                            let CardKind::AgentSession(run) = c.kind else {
                                return false;
                            };
                            c.origin == Origin::Card(id)
                                && !s.store.state.canvas.outline.contains(&c.id)
                                && s.store.state.runs.entries.get(&run).is_some_and(|row| {
                                    row.document.is_some() && row.words == *words
                                })
                        })
                    })
            },
        )
        .await?;
        let (answer, expected) = self.update(|s, _, cx| {
            ensure!(s.answer_layer.read(cx).is_empty(), "page run on canvas");
            let row = s
                .store
                .state
                .runs
                .entries
                .values()
                .find(|r| r.words == SECOND)
                .context("second turn")?;
            let card = row.answer.context("second answer")?;
            let view = s.answer_view(card, row.document.as_ref().context("missing document")?);
            Ok::<_, anyhow::Error>((card, view.kept()))
        })??;
        println!("SEEN clicking Keep on the restored answer");
        let at = self
            .update(|s, _, _| s.front.talk.as_ref()?.keep.get())?
            .context("keep button")?;
        self.click(at).await?;
        self.talk_step("note on canvas", "Kept beside the same page", |s| {
            s.place == Place::Open(id)
                && s.front.talk.is_some()
                && s.kept_note(answer)
                    .is_some_and(|note| s.store.state.canvas.outline.contains(&note))
        })
        .await?;
        let read = self
            .update(|s, _, _| s.kept_note(answer).map(|note| s.store.link.content(note)))?
            .context("kept note")?;
        let body = tokio::time::timeout(Duration::from_secs(5), read).await?;
        ensure!(
            record(
                "note kept",
                matches!(body, Ok(zephium_host::contract::Content::Note(text))
            if !expected.trim().is_empty() && text.contains(expected.trim()) && text.contains("/a7c-ii"))
            ),
            "missing answer or original source in note document"
        );
        self.picture("talk-restored", Some(id)).await?;
        let kept = self
            .update(|s, _, _| s.front.talk.as_ref()?.keep.get())?
            .context("Kept link")?;
        self.click(kept).await?;
        self.talk_step("kept opens note", "Notes open from Kept", |s| {
            s.card_shows(places::Panel::Notes)
        })
        .await
    }
}
