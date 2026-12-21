//! Exercise shortcut dispatch, the island, input handler and run admission.
//! Speech and agent replies are scripted. No device or speech permissions.
use super::*;
use island::Voice;
use std::sync::Mutex;
use zephium_host::voice::{Control, Conversation, Fault, Listener, Stop, Utterance};
#[cfg(windows)]
mod windows;

pub(super) struct Script {
    input: Mutex<Option<Arc<dyn Listener>>>,
    words: &'static str,
    stopped: Mutex<Option<Stop>>,
    fault: Option<Fault>,
}

impl Script {
    pub(super) fn listening(&self, s: &Shell) -> bool {
        matches!(s.island.voice, Some(Voice::Listening(_)))
            && self.input.lock().is_ok_and(|i| i.is_some())
            && self.stopped.lock().is_ok_and(|stop| stop.is_none())
            && !s.voice.settings_requested
            && s.asking.is_empty()
    }

    fn partial(&self) -> Result<()> {
        self.input
            .lock()
            .ok()
            .and_then(|i| i.clone())
            .context("no listener")?
            .partial(self.words);
        Ok(())
    }
}

impl Conversation for Script {
    fn listen(
        &self,
        events: Arc<dyn Listener>,
        control: &Control,
    ) -> std::result::Result<Utterance, Fault> {
        if let Some(fault) = self.fault {
            return Err(fault);
        }
        events.ready();
        events.levels(&[0.18, 0.42, 0.81, 0.54, 0.22]);
        *self.input.lock().map_err(|_| Fault::Recognizer)? = Some(events);
        let stop = control
            .wait(Duration::from_secs(60))
            .ok_or(Fault::Recognizer)?;
        *self.stopped.lock().map_err(|_| Fault::Recognizer)? = Some(stop);
        match stop {
            Stop::Finish => Ok(Utterance {
                words: self.words.into(),
                locale: "en-US".into(),
            }),
            _ => Ok(Utterance::default()),
        }
    }

    fn answer(&self, _: &str, _: &Control) -> std::result::Result<(), Fault> {
        Err(Fault::Playback)
    }
}

impl<H: Capture> Check<'_, H> {
    fn voice_release(&mut self) -> Result<()> {
        self.cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::KeyUp(gpui::KeyUpEvent {
                    keystroke: Keystroke::parse("space")?,
                }),
                cx,
            );
            Ok(())
        })?
    }

    // No transcript, draft, page data or keys in diagnostics.
    pub(super) fn voice_seen(&mut self, step: &str) -> Result<()> {
        self.update(|s, w, cx| {
            let state = match &s.island.voice {
                None => "idle",
                Some(Voice::Listening(_)) => "listening",
                Some(Voice::Finishing) => "finishing",
                Some(Voice::Issue(fault)) => {
                    println!("SEEN voice issue {fault:?}");
                    "issue"
                }
                Some(_) => "speaking",
            };
            let a = &s.connected.agent;
            println!("SEEN {step} state {state} held {} field focus {} panel {:?} talk {} starting {} calls {}",
                s.voice.held.is_some(), s.field.focused(w, cx), s.places.open, s.talking_here(), a.start.is_some(),
                a.script.as_ref().map_or(0, |script| script.calls()));
        })
    }

    async fn voice_step(&mut self, label: &str, check: impl Fn(&Shell) -> bool) -> Result<()> {
        let passed = self.wait(label, check).await?;
        self.voice_seen(label)?;
        ensure!(passed);
        Ok(())
    }

    fn script_voice(&mut self, words: &'static str, fault: Option<Fault>) -> Result<Arc<Script>> {
        let script = Arc::new(Script {
            input: Mutex::default(),
            stopped: Mutex::default(),
            words,
            fault,
        });
        let expected: Arc<dyn Conversation> = script.clone();
        ensure!(self.update(|s, _, _| {
            s.voice.script = Some(expected.clone());
            s.system_voice(false)
                .is_some_and(|v| Arc::ptr_eq(&v, &expected))
        })?);
        Ok(script)
    }

    pub(super) async fn listen_until_quit(&mut self) -> Result<Arc<Script>> {
        let script = self.script_voice("", None)?;
        self.update(|s, w, cx| {
            #[cfg(windows)]
            {
                s.voice.windows.background_script = true;
            }
            s.listen_voice(false, w, cx);
        })?;
        ensure!(
            self.wait("script listening", |s| script.listening(s))
                .await?
        );
        Ok(script)
    }

    fn voice_down(&mut self, words: &'static str) -> Result<Arc<Script>> {
        let script = self.script_voice(words, words.is_empty().then_some(Fault::DeviceLost))?;
        self.key(key!("shift-space"))?;
        Ok(script)
    }

    fn voice_tap(&mut self) -> Result<()> {
        self.key(key!("shift-space"))?;
        self.voice_release()
    }

    async fn tapped_turn(&mut self, words: &'static str) -> Result<Arc<Script>> {
        let script = self.voice_down(words)?;
        // Release before waiting for the worker. A slow start isn't a hold.
        self.voice_release()?;
        self.voice_step("voice tapped", |s| {
            s.voice.held.is_none()
                && matches!(s.island.voice, Some(Voice::Listening(_)))
                && script.input.lock().is_ok_and(|i| i.is_some())
        })
        .await?;
        Ok(script)
    }

    pub(super) async fn voice(&mut self, port: u16) -> Result<()> {
        #[cfg(windows)]
        self.voice_restored().await?;
        ensure!(record(
            "voice scripted only",
            self.update(|s, _, _| {
                s.system_voice(false).is_none() && s.system_voice(true).is_none()
            })?
        ));
        self.host()?.borrow_mut().hold_active();
        self.fresh().await?;
        self.voice_step("voice workspace", |s| s.runs().is_some())
            .await?;
        self.update(|s, w, cx| s.new_field(w, cx))?;
        let script = self.voice_down(
            "Bitte kürze die Einleitung und behalte die Namen und Ortsangaben am Ende bei. Grüße aus Łódź, Саша"
        )?;
        self.voice_step("voice listening", |s| {
            matches!(s.island.voice, Some(Voice::Listening(_)))
                && s.voice.held.is_some()
                && script.input.lock().is_ok_and(|i| i.is_some())
        })
        .await?;
        script.partial()?;
        self.picture("voice-words", None).await?;
        let tail = self.update(|s, _, cx| {
            matches!(&s.island.voice, Some(Voice::Listening(line))
                if line.read(cx).words.ends_with("Grüße aus Łódź, Саша"))
        })?;
        ensure!(record("voice words", tail));
        self.voice_release()?;
        self.voice_step("voice released", |s| {
            s.island.voice.is_none()
                && s.voice.held.is_none()
                && script
                    .stopped
                    .lock()
                    .is_ok_and(|stop| *stop == Some(Stop::Finish))
        })
        .await?;
        ensure!(record(
            "voice inserted",
            self.update(|s, _, cx| s.field.text(cx) == script.words)?
        ));
        let cancelled = self.tapped_turn("Do not insert this").await?;
        self.key("escape")?;
        self.voice_step("voice discarded", |s| {
            s.island.voice.is_none()
                && cancelled
                    .stopped
                    .lock()
                    .is_ok_and(|stop| *stop == Some(Stop::Interrupt))
        })
        .await?;
        ensure!(record(
            "voice draft kept",
            self.update(|s, _, cx| s.field.text(cx) == script.words)?
        ));
        self.update(|s, w, cx| {
            s.field.clear(w, cx);
            s.field.close(w, cx);
            s.focus_canvas(w, cx)
        })?;
        self.voice_down("")?;
        self.voice_release()?;
        self.voice_step("voice device lost", |s| {
            matches!(s.island.voice, Some(Voice::Issue(Fault::DeviceLost)))
        })
        .await?;
        self.picture("voice-device", None).await?;
        self.key("escape")?;
        self.voice_step("voice dismissed", |s| s.island.voice.is_none())
            .await?;
        #[cfg(windows)]
        self.windows_voice().await?;
        self.update(|s, _, cx| s.show_settings(places::SettingsGroup::Agent, cx))?;
        self.voice_step("voice settings", |s| {
            s.places.open == Some(places::Panel::Settings)
        })
        .await?;
        self.picture("voice-settings", None).await?;
        let agent = crate::pages::runs::replay::Scripted::talk(port)
            .ok()
            .context("local agent")?;
        self.update(|s, w, cx| {
            s.show_panel(None, cx);
            s.focus_canvas(w, cx);
            s.connected.agent.script = Some(agent.clone());
        })?;
        let question = self
            .tapped_turn("What resolution does the A7C II body have?")
            .await?;
        self.voice_tap()?;
        self.voice_step("voice asked", |s| {
            agent.calls() > 0
                && s.running
                    .as_ref()
                    .is_some_and(|run| run.view.asked == question.words)
        })
        .await?;
        let (page, before) = self.camera_talk(&agent).await?;
        let draft = "Keep this draft";
        self.update(|s, w, cx| {
            if let Some(talk) = &s.front.talk {
                talk.input.update(cx, |i, cx| {
                    i.set_value(draft, w, cx);
                    i.focus(w, cx)
                });
            }
        })?;
        self.tapped_turn(talk::FIRST).await?;
        self.picture("voice-listening", Some(page)).await?;
        self.voice_tap()?;
        self.first_page_answer(page).await?;
        self.tapped_turn(talk::SECOND).await?;
        self.voice_tap()?;
        self.voice_step("voice follow up", |s| {
            let a = &s.connected.agent;
            s.talking_here()
                && s.place == Place::Open(page)
                && a.done
                && !a.live
                && agent.calls() == before + 4
                && a.document.as_ref().is_some_and(|d| {
                    d.request() == talk::SECOND
                        && d.sources
                            .iter()
                            .any(|p| p.card == page && p.text.contains("2199"))
                })
        })
        .await?;
        ensure!(record(
            "voice composer kept",
            self.update(|s, w, cx| s.front.talk.as_ref().is_some_and(|t| {
                t.input.read(cx).value() == draft && t.input.focus_handle(cx).is_focused(w)
            }))?
        ));
        self.picture("voice-asked", Some(page)).await?;
        ensure!(record(
            "voice no system prompts",
            self.update(|s, _, _| { !s.voice.settings_requested && s.asking.is_empty() })?
        ));
        Ok(())
    }
}
