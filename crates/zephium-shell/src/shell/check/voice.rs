//! Exercise the real key, island, input handler and run admission. Only
//! the recognizer and agent are scripted. No device or speech permissions.
use super::*;
use island::Voice;
use std::sync::Mutex;
use zephium_host::voice::{Control, Conversation, Fault, Listener, Stop};

struct Script {
    input: Mutex<Option<Arc<dyn Listener>>>,
    words: &'static str,
}

impl Conversation for Script {
    fn listen(
        &self,
        events: Arc<dyn Listener>,
        control: &Control,
    ) -> std::result::Result<String, Fault> {
        if self.words.is_empty() {
            return Err(Fault::DeviceLost);
        }
        events.ready();
        events.levels(&[0.18, 0.42, 0.81, 0.54, 0.22]);
        *self.input.lock().map_err(|_| Fault::Recognizer)? = Some(events);
        match control.wait(Duration::from_secs(60)) {
            Some(Stop::Finish) => Ok(self.words.into()),
            _ => Ok(String::new()),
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

    async fn utterance(&mut self, words: &'static str) -> Result<Arc<Script>> {
        let script = Arc::new(Script {
            input: Mutex::default(),
            words,
        });
        self.update(|s, _, _| s.voice.script = Some(script.clone()))?;
        self.key(key!("shift-space"))?;
        if !words.is_empty() {
            ensure!(
                self.wait("voice listening", |s| matches!(
                    s.island.voice,
                    Some(Voice::Listening(_))
                ) && script
                    .input
                    .lock()
                    .is_ok_and(|i| i.is_some()))
                    .await?
            );
        }
        Ok(script)
    }

    pub(super) async fn voice(&mut self, port: u16) -> Result<()> {
        self.fresh().await?;
        self.update(|s, w, cx| s.new_field(w, cx))?;
        self.pause(100).await;
        let script = self.utterance("Grüße aus Łódź, Саша").await?;
        self.picture("voice-listening", None).await?;
        script
            .input
            .lock()
            .ok()
            .and_then(|i| i.clone())
            .context("no listener")?
            .partial(script.words);
        self.picture("voice-words", None).await?;
        self.voice_release()?;
        ensure!(
            self.wait("voice released", |s| s.island.voice.is_none())
                .await?
        );
        ensure!(self.update(|s, _, cx| s.field.text(cx) == script.words)?);
        self.key(key!("shift-space"))?;
        self.voice_release()?;
        self.key("escape")?;
        self.pause(100).await;
        ensure!(record(
            "voice discarded",
            self.update(|s, _, cx| s.island.voice.is_none() && s.field.text(cx) == script.words)?
        ));
        self.update(|s, w, cx| {
            s.field.clear(w, cx);
            s.field.close(w, cx);
            s.focus_canvas(w, cx)
        })?;
        self.utterance("").await?;
        self.voice_release()?;
        ensure!(
            self.wait("voice device lost", |s| matches!(
                s.island.voice,
                Some(Voice::Issue(Fault::DeviceLost))
            ))
            .await?
        );
        self.picture("voice-device", None).await?;
        self.key("escape")?;
        self.update(|s, _, cx| s.show_settings(places::SettingsGroup::Agent, cx))?;
        self.picture("voice-settings", None).await?;
        let agent = crate::pages::runs::replay::Scripted::local(port)
            .ok()
            .context("local agent")?;
        self.update(|s, w, cx| {
            s.show_panel(None, cx);
            s.focus_canvas(w, cx);
            s.connected.agent.script = Some(agent.clone());
        })?;
        self.pause(100).await;
        let question = self
            .utterance("Compare the A7C II and A7 III for cropping at a body budget of 2400 USD?")
            .await?;
        self.voice_release()?;
        ensure!(self.update(|s, _, _| matches!(s.island.voice, Some(Voice::Listening(_))))?);
        self.key(key!("shift-space"))?;
        self.voice_release()?;
        ensure!(
            self.wait("voice asked", |s| agent.calls() > 0
                && s.running
                    .as_ref()
                    .is_some_and(|run| run.view.asked == question.words))
                .await?
        );
        self.picture("voice-asked", None).await
    }
}
