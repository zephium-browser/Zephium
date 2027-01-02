use super::*;
use crate::shell::sessions::SessionIntent;
use zephium_canvas::model::{Camera, Point};
use zephium_host::cards::outside::protocol::{ConfigChange, ModeId, Place, Provider, State};

/// Coding agents, played by a script in place of the real ones, which cannot
/// be reached from here: `ZEPHIUM_CHECK_AGENTS` names the folder it lies in.
/// This side is the person: starts them, watches, answers, steers and reads.
impl<H: Capture> Check<'_, H> {
    async fn sees(
        &self,
        label: &str,
        seconds: u64,
        when: impl Fn(&Shell, &gpui::App) -> bool,
    ) -> Result<bool> {
        let start = Instant::now();
        while !self.shell.read_with(self.cx, |s, cx| when(s, cx))? {
            if start.elapsed() > Duration::from_secs(seconds) {
                let states = self.shell.read_with(self.cx, |s, cx| {
                    let works = s.session_layer.read(cx).works.iter();
                    works
                        .map(|w| format!("{}: {:?}", w.title, w.state))
                        .collect::<Vec<_>>()
                        .join("; ")
                })?;
                let told = self.shell.read_with(self.cx, |s, _| {
                    s.notices.message.as_ref().map(|m| m.0.clone())
                })?;
                println!("SEEN {label}: {states}; told {told:?}");
                return Ok(record(label, false));
            }
            self.pause(20).await;
        }
        Ok(record(label, true))
    }

    async fn says(&mut self, words: &str) -> Result<()> {
        self.update(|s, w, cx| {
            s.open_words(w, cx);
            s.set_field(words.into(), w, cx);
        })?;
        self.pause(60).await;
        self.key("enter")
    }

    async fn starts(&mut self, who: Provider, place: Place, words: &str) -> Result<CardId> {
        let folder = self.out.join("reading-list");
        self.update(|s, w, cx| {
            s.begin_session(who, w, cx);
            if let Some(new) = &mut s.working.new {
                (new.folder, new.place) = (Some(folder), Some(place));
            }
        })?;
        self.pause(200).await;
        // With others at work there it is said again that it shall start.
        self.update(|s, w, cx| {
            s.open_words(w, cx);
            s.set_field(words.into(), w, cx);
        })?;
        self.pause(60).await;
        self.key(if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "ctrl-enter"
        })?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            let real = self.shell.read_with(self.cx, |s, cx| {
                let chosen = s.working.chosen?;
                s.session_layer.read(cx).work(chosen)?;
                s.working.live.contains_key(&chosen).then_some(chosen)
            })?;
            if let Some(card) = real {
                return Ok(card);
            }
            self.pause(20).await;
        }
        anyhow::bail!("it did not start")
    }

    /// Another one in the same folder is told of, and waits for its turn.
    async fn second_waits(&mut self, first: CardId) -> Result<()> {
        self.look_at(1., false)?;
        self.update(|s, w, cx| s.choose_session(Some(first), w, cx))?;
        self.says("stream the dates").await?;
        self.sees("the first is at work", 5, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.work(first).is_some_and(|w| w.works())
        })
        .await?;
        let folder = self.out.join("reading-list");
        self.update(|s, w, cx| {
            s.begin_session(Provider::Claude, w, cx);
            if let Some(new) = &mut s.working.new {
                (new.folder, new.place) = (Some(folder), Some(Place::Folder));
            }
            s.open_words(w, cx);
            s.set_field("Count the entries".into(), w, cx);
        })?;
        self.pause(700).await;
        self.picture("sessions-20-meets", None).await?;
        let before = self
            .shell
            .read_with(self.cx, |s, cx| s.session_layer.read(cx).works.len())?;
        self.key("enter")?;
        self.sees("the second waits", 3, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.works.len() == before && layer.work(first).is_some_and(|w| w.next.len() == 1)
        })
        .await?;
        self.pause(500).await;
        self.picture("sessions-21-next", None).await?;
        self.sees("the second starts after the first", 60, |s, cx| {
            let layer = s.session_layer.read(cx);
            let new = layer.works.iter().any(|w| w.title == "Count the entries");
            new && layer.work(first).is_some_and(|w| w.next.is_empty())
        })
        .await?;
        self.sees("both ready", 20, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.works.iter().all(|w| !w.works())
        })
        .await?;
        Ok(())
    }

    /// A task goes to an agent with what belongs to it, and without what the
    /// person took out.
    async fn task_goes(&mut self) -> Result<()> {
        use crate::shell::places::Panel;
        use zephium_core::product as p;
        // The press is enough: nobody is let in from outside for it.
        let open = self.update(|s, _, _| s.connected.outside.as_ref().map(|o| o.enabled()))?;
        record("nobody is let in from outside", open == Some(false));
        let page = self.shell.read_with(self.cx, |s, _| {
            let mut cards = s.cards().iter();
            let page = cards.find(|c| matches!(c.kind, p::CardKind::Page(_)));
            page.map(|c| c.id)
        })?;
        let folder = self.out.join("reading-list");
        let id = p::ResourceId::generate();
        self.update(|s, w, cx| {
            let step = |title: &str| zephium_core::tasks::TaskStep {
                id: p::ResourceId::generate().to_string(),
                title: title.into(),
                completed: false,
            };
            let task = p::Task {
                plan: Box::new(p::TaskPlan {
                    steps: vec![step("Give every entry a day"), step("Say which have none")],
                    ..Default::default()
                }),
                id,
                title: "Name the entries without a day".into(),
                notes: "The day stands in the first line of each file. Guess nothing.".into(),
                due: Some(s.today()),
                due_time: None,
                deadline: None,
                repeat: None,
                project: None,
                context: p::TaskContext {
                    owner: p::Owner::Person,
                    workspace: s.workspace(),
                    cards: page.into_iter().collect(),
                    source: None,
                    watch: None,
                },
                state: p::TaskState::Ready,
                run: false,
                review: false,
            };
            s.commit_plan(p::PlannerEdit::Add(vec![task], None), cx);
            s.show_panel(Some(Panel::Tasks), cx);
            s.focus_canvas(w, cx);
        })?;
        self.sees("the task is there", 10, |s, _| {
            s.store.state.attention.tasks.contains_key(&id)
        })
        .await?;
        self.pause(600).await;
        self.update(|s, w, cx| {
            let agent = String::from("{\"kind\":\"claude\"}");
            s.offer_task(id, p::Doer::Coding { agent, folder }, w, cx)
        })?;
        self.sees("the task is open", 5, |s, _| s.places.task_open())
            .await?;
        self.pause(700).await;
        self.picture("sessions-22-gives", None).await?;
        self.update(|s, _, cx| s.leave_out(p::Along::Steps, true, cx))?;
        self.pause(300).await;
        self.picture("sessions-23-without", None).await?;
        self.update(|s, _, cx| s.give_offered(cx))?;
        self.sees("the agent has what was given", 20, |s, cx| {
            let layer = s.session_layer.read(cx);
            let mut told = layer.works.iter().filter_map(|w| Some(w.asked()?.0));
            told.any(|t| t.contains("Guess nothing.") && !t.contains("Say which have none"))
        })
        .await?;
        self.pause(700).await;
        self.picture("sessions-24-given", None).await?;
        self.update(|s, w, cx| {
            s.show_panel(None, cx);
            s.focus_canvas(w, cx);
        })?;
        self.sees("the given task is ready", 20, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.works.iter().all(|w| !w.works())
        })
        .await?;
        Ok(())
    }

    fn ready(s: &Shell, cx: &gpui::App, card: CardId) -> bool {
        let layer = s.session_layer.read(cx);
        layer
            .work(card)
            .is_some_and(|w| matches!(w.state, State::Ready { .. }) && w.ended.is_some())
    }

    fn asks_now(s: &Shell, cx: &gpui::App, card: CardId) -> bool {
        let layer = s.session_layer.read(cx);
        layer.work(card).is_some_and(|w| w.request().is_some())
    }

    fn look_at(&mut self, zoom: f32, all: bool) -> Result<()> {
        self.update(|s, _, cx| {
            let layer = s.session_layer.read(cx);
            let each: Vec<_> = match (all, s.working.chosen) {
                (false, Some(card)) => layer.bounds(card).into_iter().collect(),
                _ => layer
                    .works
                    .iter()
                    .flat_map(|w| {
                        let page = w.page.and_then(|p| s.card(p));
                        let page = page.map(|p| p.bounds.rect());
                        layer.bounds(w.card).into_iter().chain(page)
                    })
                    .collect(),
            };
            let Some(whole) = each.into_iter().reduce(|a, b| a.union(b)) else {
                return;
            };
            let area = s.area();
            let fits = (area.free.size.x / (whole.size.x + 64.))
                .min(area.free.size.y / (whole.size.y + 64.));
            let zoom = if all { zoom.min(fits) } else { zoom };
            let off = area.free.center() - area.view.center();
            let center = Point::new(
                whole.center().x - off.x / zoom,
                whole.center().y - off.y / zoom,
            );
            s.canvas
                .update(cx, |c, cx| c.glide(Camera::new(center, zoom), cx));
        })
    }

    /// How evenly the window is drawn for a while.
    async fn frames(&mut self, seconds: u64) -> Result<String> {
        let seen: Rc<std::cell::RefCell<Vec<Instant>>> = Rc::default();
        fn again(seen: Rc<std::cell::RefCell<Vec<Instant>>>, w: &mut Window, until: Instant) {
            w.on_next_frame(move |w, _| {
                seen.borrow_mut().push(Instant::now());
                if Instant::now() < until {
                    again(seen, w, until);
                }
            });
        }
        let until = Instant::now() + Duration::from_secs(seconds);
        let to = seen.clone();
        self.cx.update(move |w, _| again(to, w, until))?;
        self.pause(seconds * 1000 + 200).await;
        let seen = seen.borrow();
        let mut gaps: Vec<f32> = seen
            .windows(2)
            .map(|w| (w[1] - w[0]).as_secs_f32() * 1000.)
            .collect();
        gaps.sort_by(f32::total_cmp);
        let at = |part: f32| gaps.get((gaps.len() as f32 * part) as usize).copied();
        Ok(format!(
            "{:.1} frames a second, half within {:.1} ms, 99 of 100 within {:.1} ms, longest {:.1} ms",
            gaps.len() as f32 / seconds as f32,
            at(0.5).unwrap_or(0.),
            at(0.99).unwrap_or(0.),
            gaps.last().copied().unwrap_or(0.)
        ))
    }

    /// How long the app itself has worked so far, in thousandths of a second.
    fn worked() -> Result<u64> {
        let own = std::process::id().to_string();
        let told = std::process::Command::new("ps")
            .args(["-o", "time=", "-p", &own])
            .output()?;
        let told = String::from_utf8(told.stdout)?;
        let mut seconds = 0.;
        for part in told.trim().split(':') {
            seconds = seconds * 60. + part.parse::<f64>()?;
        }
        Ok((seconds * 1000.) as u64)
    }

    pub(super) async fn sessions(&mut self) -> Result<()> {
        self.fresh().await?;
        self.host()?.borrow_mut().hold_active();
        ensure!(
            self.sees("agents found", 10, |s, _| s.working.installed.len() == 3)
                .await?
        );
        self.update(|s, w, cx| s.begin_session(Provider::Claude, w, cx))?;
        self.picture("sessions-1-start", None).await?;
        self.update(|s, w, cx| s.escape(w, cx))?;

        // It starts, asks, and is answered with a key.
        let before = Instant::now();
        let a = self
            .starts(
                Provider::Claude,
                Place::Folder,
                "Sort the reading list by date and show it to me",
            )
            .await?;
        println!("SEEN started in {} ms", before.elapsed().as_millis());
        self.look_at(1., false)?;
        ensure!(
            self.sees("it asks", 20, |s, cx| Self::asks_now(s, cx, a))
                .await?
        );
        // A key that was on its way when the question came is no answer.
        self.key("1")?;
        self.pause(60).await;
        let still = self
            .shell
            .read_with(self.cx, |s, cx| Self::asks_now(s, cx, a))?;
        record("early key is no answer", still);
        self.update(|s, w, cx| s.choose_session(Some(a), w, cx))?;
        self.pause(600).await;
        self.picture("sessions-2-asks", None).await?;
        self.look_at(0.42, false)?;
        self.pause(900).await;
        self.picture("sessions-2-asks-far", None).await?;
        self.look_at(1., false)?;
        self.pause(700).await;
        self.update(|s, w, cx| s.focus_canvas(w, cx))?;
        self.key("1")?;
        self.sees("answered with a key", 5, |s, cx| !Self::asks_now(s, cx, a))
            .await?;
        self.pause(700).await;
        self.picture("sessions-3-writes", None).await?;
        self.sees("it is ready", 40, |s, cx| Self::ready(s, cx, a))
            .await?;
        self.sees("changes told", 5, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.work(a).is_some_and(|w| w.files().len() == 2)
        })
        .await?;
        self.sees("its page is found", 12, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer
                .work(a)
                .is_some_and(|w| w.serves.is_some() || w.page.is_some())
        })
        .await?;
        self.picture("sessions-4-done", None).await?;
        self.update(|s, w, cx| s.session_intent(&SessionIntent::Serve(a), w, cx))?;
        let shown = |s: &Shell, cx: &gpui::App| {
            let page = s.session_layer.read(cx).work(a).and_then(|w| w.page);
            page.is_some_and(|p| s.pages.borrow().presented(p))
        };
        self.sees("its page is beside the talk", 12, shown).await?;
        let page = self.shell.read_with(self.cx, |s, cx| {
            let page = s.session_layer.read(cx).work(a).and_then(|w| w.page)?;
            let state = s.store.state.pages.cards.get(&page)?;
            Some(format!(
                "gone {} loading {} {} {:?} {:?}",
                state.gone, state.loading, state.failed, state.failure, state.refused
            ))
        })?;
        println!("SEEN page {page:?}");
        self.pause(900).await;
        self.picture("sessions-7-beside", None).await?;
        self.update(|s, w, cx| s.open_whole(a, Some(0), w, cx))?;
        self.picture("sessions-6-changes", None).await?;
        self.update(|s, w, cx| {
            let page = s.session_layer.read(cx).work(a).and_then(|w| w.page);
            if let Some(page) = page {
                s.session_intent(&SessionIntent::Find(page), w, cx);
            }
        })?;
        self.sees("its page is on the canvas", 10, shown).await?;
        self.look_at(0.62, true)?;
        self.pause(900).await;
        self.picture("sessions-5-page", None).await?;
        self.update(|s, w, cx| s.open_whole(a, None, w, cx))?;
        self.pause(700).await;
        self.key("escape")?;
        self.sees("back with one key", 3, |s, cx| {
            s.session_layer.read(cx).whole.is_none()
        })
        .await?;

        // What it changed is taken back, in the folder too.
        self.sees("can be taken back", 8, |s, cx| {
            s.session_layer.read(cx).work(a).is_some_and(|w| w.undoes)
        })
        .await?;
        self.update(|s, w, cx| s.session_intent(&SessionIntent::Undo(a), w, cx))?;
        let list = self.out.join("reading-list/src/list.ts");
        let start = Instant::now();
        let back = loop {
            let now = std::fs::read_to_string(&list)?;
            if !now.contains("sorted") {
                break true;
            }
            if start.elapsed() > Duration::from_secs(8) {
                break false;
            }
            self.pause(50).await;
        };
        record("taken back", back);
        self.sees("no change is left", 3, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.work(a).is_some_and(|w| w.files().is_empty())
        })
        .await?;
        self.picture("sessions-25-back", None).await?;
        self.update(|s, w, cx| s.open_whole(a, None, w, cx))?;
        self.pause(700).await;
        self.picture("sessions-26-back-whole", None).await?;
        self.key("escape")?;
        self.pause(700).await;

        // It is told something while it works, and stopped.
        self.update(|s, w, cx| s.choose_session(Some(a), w, cx))?;
        self.says("stream it").await?;
        self.sees("works again", 8, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.work(a).is_some_and(|w| w.works())
        })
        .await?;
        self.pause(900).await;
        self.says("and then the archive").await?;
        self.pause(300).await;
        self.picture("sessions-8-told", None).await?;
        self.update(|s, _, cx| s.halt_session(a, cx))?;
        self.sees("stopped", 10, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.work(a).is_some_and(|w| !w.works())
        })
        .await?;
        self.picture("sessions-9-stopped", None).await?;

        // What it asks in other ways.
        self.says("choose").await?;
        self.sees("a question", 10, |s, cx| Self::asks_now(s, cx, a))
            .await?;
        self.pause(500).await;
        self.picture("sessions-10-question", None).await?;
        self.key("2")?;
        self.sees("chosen", 8, |s, cx| !Self::asks_now(s, cx, a))
            .await?;
        self.sees("ready after choosing", 10, |s, cx| Self::ready(s, cx, a))
            .await?;
        self.says("delete the build").await?;
        self.sees("asks to delete", 10, |s, cx| Self::asks_now(s, cx, a))
            .await?;
        self.pause(500).await;
        self.picture("sessions-11-deletes", None).await?;
        self.key("2")?;
        self.sees("refused", 8, |s, cx| !Self::asks_now(s, cx, a))
            .await?;
        self.sees("ready after refusing", 10, |s, cx| Self::ready(s, cx, a))
            .await?;

        // A yes that is kept answers the very same command, and no other.
        self.says("test it").await?;
        self.sees("asks to test", 10, |s, cx| Self::asks_now(s, cx, a))
            .await?;
        self.pause(500).await;
        self.key("2")?;
        self.sees("ready after a kept yes", 10, |s, cx| Self::ready(s, cx, a))
            .await?;
        self.says("test it").await?;
        self.sees("the same is not asked again", 10, |s, cx| {
            use zephium_host::cards::outside::protocol::ItemBody;
            let layer = s.session_layer.read(cx);
            let yes = |b: &ItemBody| matches!(b, ItemBody::Agent { markdown } if markdown == "You said yes.");
            let twice = |w: &crate::shell::sessions::Work| w.items.iter().filter(|i| yes(&i.body)).count() == 2;
            Self::ready(s, cx, a) && layer.work(a).is_some_and(twice)
        })
        .await?;
        self.says("test and clean").await?;
        self.sees("more than the same is asked", 10, |s, cx| {
            Self::asks_now(s, cx, a)
        })
        .await?;
        self.pause(500).await;
        self.key("2")?;
        self.sees("ready after refusing more", 10, |s, cx| {
            Self::ready(s, cx, a)
        })
        .await?;
        self.says("change it").await?;
        self.sees("asks to change", 10, |s, cx| Self::asks_now(s, cx, a))
            .await?;
        self.pause(500).await;
        self.picture("sessions-12-long-change", None).await?;
        self.key("1")?;
        self.pause(400).await;
        let still = self
            .shell
            .read_with(self.cx, |s, cx| Self::asks_now(s, cx, a))?;
        record("no yes to what is not shown", still);
        self.update(|s, w, cx| s.open_whole(a, None, w, cx))?;
        self.pause(500).await;
        self.picture("sessions-13-whole-change", None).await?;
        self.key("1")?;
        self.sees("answered where all is shown", 8, |s, cx| {
            !Self::asks_now(s, cx, a)
        })
        .await?;
        self.sees("ready after changing", 10, |s, cx| Self::ready(s, cx, a))
            .await?;

        // A very long one.
        self.says("many steps").await?;
        self.pause(1500).await;
        self.sees("many steps done", 60, |s, cx| Self::ready(s, cx, a))
            .await?;
        self.pause(500).await;
        self.picture("sessions-14-long", None).await?;
        let smooth = self.frames(2).await?;
        println!("SEEN long session {smooth}");
        self.key("escape")?;

        // What goes wrong.
        self.says("limit").await?;
        self.sees("limit reached", 10, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.work(a).is_some_and(|w| w.failure().is_some())
        })
        .await?;
        self.pause(400).await;
        self.look_at(1., false)?;
        self.picture("sessions-15-limit", None).await?;
        let b = self
            .starts(
                Provider::Acp {
                    preset_or_custom: "gemini".into(),
                },
                Place::OwnCopy,
                "leave",
            )
            .await?;
        self.sees("it quit", 15, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.work(b).is_some_and(|w| w.failure().is_some())
        })
        .await?;
        self.look_at(1., false)?;
        self.pause(900).await;
        self.picture("sessions-16-quit", None).await?;
        self.says("go on with the list").await?;
        self.sees("goes on after it quit", 15, |s, cx| {
            let chosen = s.working.chosen;
            let layer = s.session_layer.read(cx);
            chosen
                .and_then(|c| layer.work(c))
                .is_some_and(|w| w.failure().is_none() && w.ended.is_some())
        })
        .await?;

        // Five at once.
        let gemini = Provider::Acp {
            preset_or_custom: "gemini".into(),
        };
        for (who, words) in [
            (Provider::Claude, "stream the summaries"),
            (gemini.clone(), "stream the archive"),
            (Provider::Claude, "stream the covers"),
            (gemini, "stream the authors"),
        ] {
            self.starts(who, Place::Folder, words).await?;
        }
        self.update(|s, w, cx| s.choose_session(Some(a), w, cx))?;
        self.says("stream the dates").await?;
        self.look_at(0.42, true)?;
        self.pause(1200).await;
        let working = self.shell.read_with(self.cx, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.works.iter().filter(|w| w.works()).count()
        })?;
        println!("SEEN {working} at work at once");
        record("five at once", working == 5);
        let smooth = self.frames(4).await?;
        println!("SEEN five from afar {smooth}");
        self.picture("sessions-17-five", None).await?;
        self.look_at(0.75, false)?;
        self.pause(700).await;
        let smooth = self.frames(4).await?;
        println!("SEEN five near {smooth}");
        self.sees("all ready", 90, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.works.iter().all(|w| !w.works())
        })
        .await?;

        // What went on after the limit is the one that streamed.
        let first = self.shell.read_with(self.cx, |s, _| s.working.chosen)?;
        let a = first.context("none is chosen")?;
        self.second_waits(a).await?;
        self.task_goes().await?;
        self.update(|s, _, cx| {
            s.show_settings(crate::shell::places::SettingsGroup::Connections, cx)
        })?;
        self.pause(900).await;
        self.picture("sessions-27-own-setup", None).await?;
        self.update(|s, w, cx| {
            s.show_panel(None, cx);
            s.focus_canvas(w, cx);
        })?;
        self.pause(500).await;

        // With full access it says so, near and far, and before that what it is.
        let was = self.shell.read_with(self.cx, |s, _| s.working.chosen)?;
        self.update(|s, w, cx| s.choose_session(Some(a), w, cx))?;
        self.look_at(0.75, false)?;
        self.pause(700).await;
        self.update(|s, _, cx| {
            s.working.check_modes += 1;
            cx.notify();
        })?;
        self.pause(500).await;
        self.picture("sessions-28-ways", None).await?;
        self.key("escape")?;
        for (way, free) in [("full_access", true), ("ask", false)] {
            let change = ConfigChange::Mode(ModeId(way.into()));
            self.update(|s, _, cx| s.configure_session(a, change, cx))?;
            self.sees("says what holds it", 5, |s, cx| {
                let layer = s.session_layer.read(cx);
                layer.work(a).is_some_and(|w| w.free().is_empty() != free)
            })
            .await?;
            if free {
                self.pause(300).await;
                self.picture("sessions-29-full", None).await?;
                self.look_at(0.42, true)?;
                self.pause(900).await;
                self.picture("sessions-30-full-far", None).await?;
            }
        }
        self.update(|s, w, cx| s.choose_session(was, w, cx))?;

        // A narrow window.
        let was = self.cx.update(|w, _| {
            let was = w.viewport_size();
            w.resize(gpui::size(was.width * 0.625, was.height * 0.78));
            was
        })?;
        self.pause(900).await;
        self.look_at(0.7, false)?;
        self.pause(700).await;
        self.picture("sessions-18-narrow", None).await?;
        // What went on after the limit has a card of its own.
        self.update(|s, w, cx| {
            if let Some(now) = s.working.chosen {
                s.open_whole(now, None, w, cx);
            }
        })?;
        self.pause(700).await;
        self.picture("sessions-19-narrow-whole", None).await?;
        self.key("escape")?;
        self.cx.update(|w, _| w.resize(was))?;
        self.pause(1500).await;

        // They are still there after going away and coming back.
        let many = self
            .shell
            .read_with(self.cx, |s, cx| s.session_layer.read(cx).works.len())?;
        self.update(|s, _, cx| {
            s.leave_sessions(cx);
            s.read_sessions(cx);
        })?;
        self.sees("still there", 10, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.works.len() == many
        })
        .await?;
        self.sees("still says what was taken back", 3, |s, cx| {
            let layer = s.session_layer.read(cx);
            layer.works.iter().any(|w| !w.undone.is_empty())
        })
        .await?;
        println!("REST");
        self.update(|s, w, cx| s.focus_canvas(w, cx))?;
        self.pause(6_000).await;
        let before = Self::worked()?;
        self.pause(6_000).await;
        let worked = Self::worked()? - before;
        println!("SEEN {worked} ms of work in six seconds at rest");
        // Drawing it once a frame takes far more.
        record("nothing drawn at rest", worked < 120);
        Ok(())
    }
}
