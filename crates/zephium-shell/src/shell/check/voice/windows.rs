use super::*;

const CTRL: u32 = 0x11;
const SHIFT: u32 = 0x10;
const SPACE: u32 = 0x20;
const CHORD: [u32; 3] = [CTRL, SHIFT, SPACE];

impl<H: Capture> Check<'_, H> {
    async fn page_keyboard(&mut self, page: CardId) -> Result<()> {
        self.update(|s, w, cx| s.pages.borrow_mut().focus(page, w, cx))?;
        ensure!(
            self.wait("voice native page focus", |s| s
                .pages
                .borrow()
                .native_keyboard(page))
                .await?
        );
        ensure!(self.update(|s, w, cx| s.pages.borrow().has_keyboard(page, w, cx))?);
        Ok(())
    }

    fn repeat_voice(&mut self) -> Result<()> {
        let keystroke = Keystroke::parse(key!("shift-space"))?;
        self.cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::KeyDown(gpui::KeyDownEvent {
                    keystroke,
                    is_held: true,
                    prefer_character_input: false,
                }),
                cx,
            );
        })
    }

    async fn page_hold(&mut self, page: CardId, keys: &Cell<[u32; 3]>) -> Result<Arc<Script>> {
        // Empty transcript on Finish, so the local page never launches an agent.
        let script = self.script_voice("", None)?;
        self.page_keyboard(page).await?;
        keys.set(CHORD);
        self.update(|s, w, cx| -> Result<()> {
            ensure!(s.pages.borrow().native_keyboard(page));
            let item = s
                .pages
                .borrow()
                .voice_item(page)
                .context("missing voice page")?;
            s.page_keys(item, "work.dictate", Instant::now(), w, cx);
            Ok(())
        })??;
        self.voice_step("voice page held", |s| {
            s.voice.held.is_some() && script.input.lock().is_ok_and(|i| i.is_some())
        })
        .await?;
        self.repeat_voice()?;
        self.page_keyboard(page).await?;
        self.voice_step("voice held past tap", |s| {
            s.voice
                .held
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() >= zephium_host::voice::HOLD)
                && s.pages.borrow().native_keyboard(page)
                && matches!(s.capsule.voice, Some(Voice::Listening(_)))
        })
        .await?;
        Ok(script)
    }

    pub(super) async fn voice_restored(&mut self) -> Result<()> {
        self.cx.update(|w, _| w.activate_window())?;
        self.await_window(|w| w.is_visible() && w.is_window_active())
            .await
    }

    async fn await_window(&mut self, ready: impl Fn(&Window) -> bool) -> Result<()> {
        let start = Instant::now();
        while !self.cx.update(|w, _| ready(w))? {
            ensure!(
                start.elapsed() < Duration::from_secs(8),
                "voice window did not change state"
            );
            self.pause(35).await;
        }
        Ok(())
    }

    async fn interrupted_hold(
        &mut self,
        label: &str,
        script: &Script,
        before: usize,
    ) -> Result<()> {
        self.voice_step(label, |s| {
            s.capsule.voice.is_none()
                && s.voice.held.is_none()
                && s.voice.windows.armed()
                && s.voice.windows.finishes == before
                && script
                    .stopped
                    .lock()
                    .is_ok_and(|v| *v == Some(Stop::Interrupt))
        })
        .await
    }

    pub(super) async fn windows_voice(&mut self) -> Result<()> {
        for (fault, label, words, target) in [
            (
                Fault::NoMicrophone,
                "voice missing microphone",
                "Connect a microphone or choose one in Sound.",
                "ms-settings:sound",
            ),
            (
                Fault::MicrophoneDenied,
                "voice microphone access",
                "Allow microphone access in Windows Settings.",
                "ms-settings:privacy-microphone",
            ),
            (
                Fault::MicrophoneBusy,
                "voice microphone busy",
                "Close the other app using the microphone.",
                "",
            ),
        ] {
            self.script_voice("", Some(fault))?;
            self.key(key!("shift-space"))?;
            self.voice_release()?;
            self.voice_step(label, |s| {
                matches!(s.capsule.voice, Some(Voice::Issue(issue)) if issue == fault && capsule::voice::help(issue) == (words, target))
            }).await?;
            self.picture(
                &format!(
                    "voice-{}",
                    label.trim_start_matches("voice ").replace(' ', "-")
                ),
                None,
            )
            .await?;
            self.key("escape")?;
        }

        let page = self.enter(&format!("{}state", self.url)).await?;
        let keys = Rc::new(Cell::new([0; 3]));
        let mut finishes = self.update(|s, _, _| {
            s.voice.windows.injected = Some(keys.clone());
            s.voice.windows.finishes
        })?;
        for [first, second, last] in [
            [SPACE, CTRL, SHIFT],
            [SPACE, SHIFT, CTRL],
            [CTRL, SPACE, SHIFT],
            [CTRL, SHIFT, SPACE],
            [SHIFT, CTRL, SPACE],
            [SHIFT, SPACE, CTRL],
        ] {
            let script = self.page_hold(page, &keys).await?;
            ensure!(self.update(|s, _, _| s.pages.borrow().native_keyboard(page))?);
            keys.set([0, second, last]);
            finishes += 1;
            self.voice_step("voice first release", |s| {
                s.voice.held.is_none()
                    && s.capsule.voice.is_none()
                    && !s.voice.windows.watching()
                    && !s.voice.windows.armed()
                    && s.voice.windows.finishes == finishes
                    && script
                        .stopped
                        .lock()
                        .is_ok_and(|v| *v == Some(Stop::Finish))
            })
            .await?;
            keys.set([first, second, last]);
            self.key(key!("shift-space"))?;
            ensure!(self.update(|s, _, _| s.voice.held.is_none() && s.capsule.voice.is_none())?);
            keys.set([0, second, last]);
            self.pause(35).await;
            keys.set([0, 0, last]);
            self.update(|s, _, _| s.voice.windows.key_up(second))?;
            self.pause(35).await;
            keys.set([0; 3]);
            self.update(|s, _, _| s.voice.windows.key_up(last))?;
            self.voice_step("voice rearmed", |s| s.voice.windows.armed())
                .await?;
            self.repeat_voice()?;
            ensure!(self.update(|s, _, _| s.voice.windows.finishes == finishes
                && s.capsule.voice.is_none()
                && s.voice.held.is_none())?);
        }
        record("voice page releases", true);
        record("voice repeat", true);

        let script = self.page_hold(page, &keys).await?;
        let mut app = self.cx.update(|_, cx| cx.to_async())?;
        let other = app
            .open_window(gpui::WindowOptions::default(), |_, cx| {
                cx.new(|_| gpui::Empty)
            })
            .await?;
        other.update(&mut app, |_, w, _| w.activate_window())?;
        let lost = self
            .interrupted_hold("voice deactivated", &script, finishes)
            .await;
        let inactive = self.await_window(|w| !w.is_window_active()).await;
        other.update(&mut app, |_, w, _| w.remove_window())?;
        self.voice_restored().await?;
        lost?;
        inactive?;
        keys.set([0; 3]);
        self.voice_release()?;
        self.repeat_voice()?;

        let script = self.page_hold(page, &keys).await?;
        self.cx.update(|w, _| w.minimize_window())?;
        let lost = self
            .interrupted_hold("voice minimised", &script, finishes)
            .await;
        let hidden = self.await_window(|w| !w.is_visible()).await;
        self.voice_restored().await?;
        lost?;
        hidden?;
        keys.set([0; 3]);
        self.voice_release()?;
        self.repeat_voice()?;

        let script = self.page_hold(page, &keys).await?;
        self.update(|s, w, cx| s.close_card(w, cx))?;
        self.interrupted_hold("voice page closed", &script, finishes)
            .await?;
        keys.set([0; 3]);
        self.voice_release()?;
        self.repeat_voice()?;
        self.voice_step("voice back on canvas", |s| {
            s.place == Place::Canvas
                && s.card(page).is_none()
                && s.capsule.voice.is_none()
                && s.voice.held.is_none()
                && s.voice.windows.finishes == finishes
        })
        .await?;
        self.update(|s, _, _| s.voice.windows.injected = None)
    }
}
