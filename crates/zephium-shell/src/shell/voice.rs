//! One turn belongs to one window. The audio thread can replace the latest
//! level and words but cannot queue up frames or submit a request itself.
use super::*;

use capsule::Voice;
use std::{sync::Arc, time::Instant};
use zephium_host::cards::runs as core;
use zephium_host::voice::{Control, Conversation, Fault, Stop};
use zephium_ui::parts::island::{self as spoken, Spoken};
pub(super) mod live;
mod route;
#[cfg(windows)]
mod windows;
pub(super) use route::Editor;

#[derive(Default)]
pub(super) struct VoiceState {
    pub(super) held: Option<(gpui::Keystroke, Instant)>,
    #[cfg(windows)]
    pub(super) windows: windows::Keys,
    job: Option<Job>,
    live: Option<live::Active>,
    coding: Option<Task<()>>,
    reply: Option<(u64, Arc<dyn Conversation>)>,
    /// How it sounds, for the field of the chat.
    pub(super) wave: Option<Entity<conversation::heard::Wave>>,
    /// It is said into something else than the chat, though that is open.
    pub(super) away: bool,
    /// What the words now said to the agent point at.
    pub(super) meant: live::points::Meant,
    keys: Option<Subscription>,
    /// What was put into the talk.
    #[cfg(test)]
    kept: Vec<zephium_host::cards::runs::Said>,
    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub(super) script: Option<Arc<dyn Conversation>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) settings_requested: bool,
}

struct Job {
    control: Arc<Control>,
    _task: Task<()>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.control.signal(Stop::Interrupt);
    }
}

impl Shell {
    fn release_voice_key(&mut self) {
        self.voice.held = None;
        #[cfg(windows)]
        self.voice.windows.stop_watch();
    }

    pub(super) fn voice_down(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        if w.is_key_repeat() {
            return;
        }
        self.voice_press(Instant::now(), w, cx)
    }

    pub(super) fn voice_press(&mut self, at: Instant, w: &mut Window, cx: &mut Context<Self>) {
        if self.voice.held.is_some() {
            return;
        }
        #[cfg(windows)]
        if !self.voice_window_ready(w, cx) || !self.voice.windows.accepts(at, w) {
            return;
        }
        // Resolve in the shell's actual dispatch path. The default lookup
        // uses the render stack, which is empty after layout.
        let key = w
            .highest_precedence_binding_for_action_in(&actions::Talk, &self.focus)
            .and_then(|b| b.keystrokes().first().map(|k| k.inner().clone()));
        #[cfg(windows)]
        if key.is_none() {
            return;
        }
        self.voice.held = key.map(|k| (k, at));
        self.toggle_voice(w, cx);
        #[cfg(windows)]
        if matches!(self.capsule.voice, Some(Voice::Listening(_))) {
            self.watch_release(at, cx);
        } else {
            self.release_voice_key();
        }
    }

    pub fn page_key_up(&mut self, pressed: Instant, at: Instant, cx: &mut Context<Self>) {
        if self
            .voice
            .held
            .as_ref()
            .is_some_and(|(_, start)| *start == pressed)
        {
            self.end_voice_press(at, cx);
        }
    }
    pub(super) fn voice_up(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some((held, _)) = &self.voice.held
            && held.key == key
        {
            self.end_voice_press(Instant::now(), cx);
        }
    }
    fn end_voice_press(&mut self, at: Instant, cx: &mut Context<Self>) {
        if let Some((_, when)) = &self.voice.held {
            #[cfg(windows)]
            let at = self.voice.windows.first_release(at);
            let Some(elapsed) = at.checked_duration_since(*when) else {
                return;
            };
            #[cfg(windows)]
            if !self.voice.windows.active_since(*when) || elapsed >= windows::LIMIT {
                return self.voice_blur(cx);
            }
            self.release_voice_key();
            if elapsed >= zephium_host::voice::HOLD {
                self.finish_voice(cx)
            }
        }
    }
    pub(super) fn voice_modifiers(&mut self, modifiers: gpui::Modifiers, cx: &mut Context<Self>) {
        if let Some((held, _)) = &self.voice.held
            && !held.modifiers.is_subset_of(&modifiers)
        {
            self.end_voice_press(Instant::now(), cx);
        }
    }

    pub(super) fn voice_blur(&mut self, cx: &mut Context<Self>) {
        if self.asks_microphone() {
            return;
        }
        #[cfg(windows)]
        self.voice.windows.reset();
        self.release_voice_key();
        self.cancel_voice(cx);
    }

    pub(super) fn toggle_voice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.capsule.voice, Some(Voice::Listening(_))) {
            return self.finish_voice(cx);
        }
        self.listen_voice(false, w, cx)
    }
    pub(super) fn finish_voice(&mut self, cx: &mut Context<Self>) {
        if matches!(self.capsule.voice, Some(Voice::Listening(_)))
            && let Some(job) = &self.voice.job
        {
            #[cfg(all(windows, debug_assertions, feature = "check-app"))]
            {
                self.voice.windows.finishes += 1;
            }
            job.control.signal(Stop::Finish);
            #[cfg(windows)]
            self.release_voice_key();
            self.show_voice(Some(Voice::Finishing), cx);
        }
    }
    pub(super) fn stop_live(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.capsule.voice,
            Some(Voice::Live(..) | Voice::Disconnected(..))
        ) {
            self.cancel_voice(cx)
        }
    }
    pub(super) fn cancel_voice(&mut self, cx: &mut Context<Self>) {
        #[cfg(windows)]
        self.clear_voice_input();
        // Closing it loses nothing of what was said.
        self.keep_said(false, cx);
        self.let_go_points(cx);
        self.voice.live = None;
        self.voice.job = None;
        self.voice.keys = None;
        self.voice.reply = None;
        self.voice.wave = None;
        self.voice.away = false;
        if self.capsule.voice.is_some() {
            self.show_voice(None, cx)
        }
    }

    fn listen_keys(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        self.voice.keys = Some(cx.intercept_keystrokes(move |e, w, cx| {
            let _ = weak.update(cx, |s, cx| {
                if !s.focus.contains_focused(w, cx) && !s.focus.is_focused(w) {
                    return;
                }
                let escape = e.keystroke.key == "escape";
                if escape || matches!(s.capsule.voice, Some(Voice::Says(..))) {
                    s.cancel_voice(cx);
                    if escape {
                        cx.stop_propagation()
                    }
                }
            });
        }));
    }

    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub(super) fn system_voice(&self, _: bool) -> Option<Arc<dyn Conversation>> {
        self.voice.script.clone()
    }

    #[cfg(not(any(test, all(debug_assertions, feature = "check-app"))))]
    fn system_voice(&self, online: bool) -> Option<Arc<dyn Conversation>> {
        let language = match self
            .store
            .state
            .settings
            .value
            .value(Preference::VoiceLanguage)
        {
            PreferenceValue::Text(tag) if tag != "system" => Some(tag),
            _ => None,
        };
        Some(Arc::new(zephium_host::voice::SystemVoice {
            language,
            allow_online: online,
        }))
    }

    pub(super) fn listen_voice(&mut self, online: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.starting() || matches!(self.capsule.voice, Some(Voice::Finishing)) {
            return;
        }
        self.cancel_voice(cx);
        #[cfg(windows)]
        let started = Instant::now();
        #[cfg(windows)]
        if !self.voice_window_ready(w, cx) || !self.voice.windows.active_since(started) {
            return;
        }
        let Some(destination) = self.destination(w, cx) else {
            return self.notice("Choose a note, task or the field to dictate.", cx);
        };
        let Some(voice) = self.system_voice(online) else {
            #[cfg(all(debug_assertions, feature = "check-app"))]
            println!("FAIL voice unscripted recording requested");
            return self.notice("Voice is unavailable during checks.", cx);
        };
        if let Some(id) = destination.page_to_blur() {
            // Keep Escape and release in the shell, without moving the caret
            // if the person was already writing in the page composer.
            let composer = self.front.talk.as_ref().map(|t| t.input.focus_handle(cx));
            let focus = composer
                .as_ref()
                .filter(|f| f.is_focused(w))
                .unwrap_or(&self.focus);
            self.pages.borrow_mut().blur(id, focus, w, cx);
        }
        let line = cx.new(|_| Spoken::new("Starting…"));
        self.voice.away = destination.elsewhere();
        self.voice.wave = Some(self.sounds_like(&line, cx));
        self.show_voice(Some(Voice::Listening(line.clone())), cx);
        self.listen_keys(cx);
        let control = Arc::new(Control::default());
        #[cfg(windows)]
        {
            if !self.voice.windows.active_since(started) {
                return self.voice_blur(cx);
            }
            self.voice.windows.recording(&control);
        }
        let input = match zephium_host::voice::listen(voice.clone(), control.clone()) {
            Ok(input) => input,
            Err(fault) => return self.show_voice(Some(Voice::Issue(fault)), cx),
        };
        let current = control.clone();
        let task = cx.spawn_in(w, async move |weak, cx| {
            while let Some(zephium_host::voice::Update {
                result,
                level,
                words,
                ready,
            }) = input.next().await
            {
                if let Some(result) = result {
                    let _ = weak.update_in(cx, |s, w, cx| {
                        if !s.current_voice(&current) {
                            return;
                        }
                        #[cfg(windows)]
                        {
                            if !s.voice.windows.active_since(started) {
                                return s.voice_blur(cx);
                            }
                            s.clear_voice_input();
                        }
                        s.voice.job = None;
                        match result {
                            Ok(utterance) => {
                                s.cancel_voice(cx);
                                if !utterance.words.trim().is_empty() {
                                    destination.deliver(s, utterance, voice, w, cx)
                                }
                            }
                            Err(fault) => s.show_voice(Some(Voice::Issue(fault)), cx),
                        }
                    });
                    break;
                }
                line.update(cx, |l, cx| {
                    l.sounds(level);
                    if let Some(words) = words {
                        l.says(words.into(), true)
                    } else if ready && l.words == "Starting…" {
                        l.words = spoken::LISTENS.into()
                    }
                    cx.notify();
                });
            }
        });
        #[cfg(windows)]
        {
            self.voice.windows.started = Some(started);
        }
        self.voice.job = Some(Job {
            control,
            _task: task,
        });
    }

    fn sounds_like(
        &self,
        line: &Entity<Spoken>,
        cx: &mut Context<Self>,
    ) -> Entity<conversation::heard::Wave> {
        cx.new(|cx| conversation::heard::Wave::new(line.clone(), cx))
    }

    fn current_voice(&self, control: &Arc<Control>) -> bool {
        self.voice
            .job
            .as_ref()
            .is_some_and(|job| Arc::ptr_eq(control, &job.control))
    }

    pub(super) fn awaiting_voice_answer(&self, id: u64) -> bool {
        self.voice
            .live
            .as_ref()
            .is_some_and(|l| l.answer == Some(id))
            || self
                .voice
                .reply
                .as_ref()
                .is_some_and(|(asked, _)| *asked == id)
    }

    pub(super) fn speak_answer(
        &mut self,
        id: u64,
        view: &answer::AnswerView,
        cx: &mut Context<Self>,
    ) {
        if !self.awaiting_voice_answer(id) {
            return;
        }
        let Some(words) = view
            .blocks
            .iter()
            .find_map(|block| match &block.part {
                answer::Part::Text { text, .. } if !text.trim().is_empty() => {
                    Some(short_answer(text))
                }
                answer::Part::Written(core::Section::Text { words }) => {
                    Some(short_answer(&core::spoken(words)))
                }
                _ => None,
            })
            .or_else(|| {
                view.blocks.iter().find_map(|block| match &block.part {
                    answer::Part::Text { title, .. }
                    | answer::Part::Chart { title, .. }
                    | answer::Part::Plan { title, .. }
                    | answer::Part::Table { title, .. }
                    | answer::Part::Diagram { title, .. }
                        if !title.trim().is_empty() =>
                    {
                        Some(short_answer(title))
                    }
                    _ => None,
                })
            })
        else {
            return;
        };
        self.speak_words(id, words, cx);
        self.mark_said(view);
    }

    /// Says it aloud where that is waited for.
    pub(super) fn speak_words(&mut self, id: u64, words: String, cx: &mut Context<Self>) {
        if words.is_empty() {
            return;
        }
        if let Some(live) = self.voice.live.as_mut().filter(|l| l.answer == Some(id)) {
            live.answer = None;
            if !zephium_host::voice::contains_recognized_secret(&words) {
                live.session.announce(words);
                self.said_answer(cx);
            }
            return;
        }
        let Some((_, voice)) = self.voice.reply.take_if(|(asked, _)| *asked == id) else {
            return;
        };
        if !self
            .store
            .state
            .settings
            .value
            .enabled(Preference::SpeakAnswers)
            || self.voice.job.is_some()
        {
            return;
        }
        self.show_voice(Some(Voice::Says(words.clone().into(), [0.; 5])), cx);
        self.listen_keys(cx);
        let control = Arc::new(Control::default());
        let rx = zephium_host::voice::speak(voice, words, control.clone());
        let current = control.clone();
        let task = cx.spawn(async move |weak, cx| {
            let ok = matches!(rx.recv().await, Ok(Ok(())));
            let _ = weak.update(cx, |s, cx| {
                if !s.current_voice(&current) {
                    return;
                }
                if ok {
                    s.cancel_voice(cx)
                } else {
                    s.voice.job = None;
                    s.show_voice(Some(Voice::Issue(Fault::Playback)), cx)
                }
            });
        });
        self.voice.job = Some(Job {
            control,
            _task: task,
        });
    }
}

fn short_answer(text: &str) -> String {
    let mut result = String::new();
    let mut sentences = 0;
    for word in text.split_whitespace() {
        if result.len() + word.len() > 480 {
            break;
        }
        if !result.is_empty() {
            result.push(' ')
        }
        result.push_str(word);
        if word.ends_with(['.', '?', '!', '。', '！', '？']) {
            sentences += 1;
        }
        if sentences == 2 {
            break;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyUpEvent, Keystroke, ModifiersChangedEvent, PlatformInput};
    use zephium_host::voice::{Listener, Utterance};

    const DICTATED: &str = "New task Grüße aus Łódź, Саша";
    // The input worker admits one turn per process.
    static DEVICE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    struct Script(&'static str, &'static str);
    impl Conversation for Script {
        fn listen(&self, events: Arc<dyn Listener>, control: &Control) -> Result<Utterance, Fault> {
            events.ready();
            events.partial(self.0);
            // A timeout cannot stand in for release. A late completion after
            // Escape or focus loss must be ignored even if it has words.
            control
                .wait(Duration::from_secs(5))
                .ok_or(Fault::Recognizer)?;
            Ok(Utterance {
                words: self.0.into(),
                locale: self.1.into(),
            })
        }
        fn answer(&self, _: &str, _: &Control) -> Result<(), Fault> {
            panic!("dictation spoke an answer")
        }
    }

    fn with_field(
        test: impl FnOnce(&mut bench::Bench) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let _device = DEVICE.lock().unwrap_or_else(|e| e.into_inner());
        bench::run(|b| {
            b.update(|s, w, cx| s.new_field(w, cx))?;
            hold(b, Script(DICTATED, "en"))?;
            test(b)
        })
    }

    fn hold(b: &mut bench::Bench, script: Script) -> anyhow::Result<()> {
        b.cx.update(bind_keys);
        b.update(|s, _, _| s.voice.script = Some(Arc::new(script)))?;
        let down = Keystroke::parse(key!("shift-space"))?;
        b.cx.update_window(b.window, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.dispatch_keystroke(down, cx);
        })?;
        b.update(|s, _, _| {
            assert!(matches!(s.capsule.voice, Some(Voice::Listening(_))));
            let (_, time) = s.voice.held.as_mut().expect("held shortcut");
            *time -= zephium_host::voice::HOLD;
        })
    }

    fn release(b: &mut bench::Bench, modifiers_first: bool) -> anyhow::Result<()> {
        let chord = Keystroke::parse(key!("shift-space"))?;
        let plain = Keystroke::parse("space")?;
        b.cx.update_window(b.window, |_, w, cx| {
            let mods = PlatformInput::ModifiersChanged(ModifiersChangedEvent::default());
            let up = PlatformInput::KeyUp(KeyUpEvent {
                keystroke: if modifiers_first { plain } else { chord },
            });
            let order = if modifiers_first {
                [mods, up]
            } else {
                [up, mods]
            };
            for event in order {
                w.dispatch_event(event, cx);
            }
        })
    }

    fn check_once(b: &mut bench::Bench) -> anyhow::Result<()> {
        assert!(b.read(|s| s.voice.held.is_none()));
        b.settle(|s| s.running.is_none(), |s| s.capsule.voice.is_none())?;
        assert_eq!(b.update(|s, _, cx| s.field.text(cx))?, DICTATED);
        Ok(())
    }

    #[cfg(debug_assertions)]
    #[test]
    fn spoken_question_stays_beside_page() -> anyhow::Result<()> {
        let _device = DEVICE.lock().unwrap_or_else(|e| e.into_inner());
        bench::run(|b| {
            b.update(|s, _, _| s.open_page("https://a.example/".into(), Origin::Field))?;
            b.settle(|_| true, |s| s.open_page_id().is_some())?;
            b.update(|s, w, cx| {
                s.pretend_talk(Default::default(), None, w, cx);
                s.write_here("", w, cx);
            })?;
            let page = b.read(Shell::open_page_id);
            let question = "Was bedeutet das?";
            hold(b, Script(question, "de-DE"))?;
            release(b, true)?;
            b.settle(|s| s.open_page_id() == page, |s| s.capsule.voice.is_none())?;
            b.update(|s, w, cx| {
                let input = &s.front.talk.as_ref().unwrap().input;
                assert!(s.talking_here());
                assert_eq!(s.connected.agent.page, page);
                assert_eq!(s.connected.agent.words, question);
                assert!(input.focus_handle(cx).is_focused(w));
            })
        })
    }

    #[cfg(debug_assertions)]
    #[test]
    fn what_is_said_in_the_chat_stays_there_and_goes_on_with_a_draft() -> anyhow::Result<()> {
        let _device = DEVICE.lock().unwrap_or_else(|e| e.into_inner());
        bench::run(|b| {
            b.update(|s, w, cx| s.toggle_talk(w, cx))?;
            for draft in ["Is it", ""] {
                b.update(|s, w, cx| {
                    s.write_here(draft, w, cx);
                })?;
                hold(b, Script("lighter than that?", "en-US"))?;
                assert!(b.read(|s| s.voice_here()));
                release(b, true)?;
                b.settle(|_| true, |s| s.capsule.voice.is_none())?;
                b.update(|s, _, cx| {
                    let asked = !s.connected.agent.words.is_empty();
                    match draft {
                        "" => assert_eq!(s.connected.agent.words, "lighter than that?"),
                        _ => {
                            assert_eq!(s.typed_here(cx), "Is it lighter than that?");
                            assert!(!asked);
                        }
                    }
                })?;
            }
            Ok(())
        })
    }

    #[test]
    fn stale_releases_cannot_finish_a_tap() -> anyhow::Result<()> {
        with_field(|b| {
            b.update(|s, _, cx| {
                let at = s.voice.held.as_ref().unwrap().1;
                let hold = zephium_host::voice::HOLD;
                // Windows can round a nanosecond back to the same Instant.
                let tick = Duration::from_micros(1);
                s.page_key_up(at - tick, at + hold, cx);
                s.page_key_up(at, at - tick, cx);
                assert!(s.voice.held.is_some());
                s.page_key_up(at, at + hold - tick, cx);
                s.page_key_up(at, at + hold, cx);
                assert!(s.voice.held.is_none());
                assert!(matches!(s.capsule.voice, Some(Voice::Listening(_))));
                s.finish_voice(cx);
            })?;
            check_once(b)
        })
    }

    #[test]
    #[cfg(windows)]
    fn a_lost_release_interrupts_instead_of_delivering() -> anyhow::Result<()> {
        with_field(|b| {
            b.update(|s, _, cx| {
                let at = s.voice.held.as_ref().unwrap().1;
                let control = s.voice.job.as_ref().unwrap().control.clone();
                s.page_key_up(at, at + windows::LIMIT, cx);
                assert!(control.wait(Duration::ZERO) == Some(Stop::Interrupt));
                assert!(s.voice.held.is_none() && s.capsule.voice.is_none());
            })?;
            b.cx.run_until_parked();
            assert!(b.update(|s, _, cx| s.field.text(cx).is_empty())?);
            Ok(())
        })
    }

    #[test]
    fn release_at_the_hold_boundary_finishes() -> anyhow::Result<()> {
        with_field(|b| {
            b.update(|s, _, cx| {
                let at = s.voice.held.as_ref().unwrap().1;
                s.page_key_up(at, at + zephium_host::voice::HOLD, cx);
                assert!(matches!(s.capsule.voice, Some(Voice::Finishing)));
            })?;
            check_once(b)
        })
    }

    #[test]
    fn space_up_before_modifiers() -> anyhow::Result<()> {
        with_field(|b| {
            release(b, false)?;
            check_once(b)
        })
    }
    #[test]
    fn modifiers_up_before_space() -> anyhow::Result<()> {
        with_field(|b| {
            b.cx.update_window(b.window, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                        modifiers: gpui::Modifiers::shift(),
                        ..Default::default()
                    }),
                    cx,
                );
            })?;
            assert!(b.read(|s| s.voice.held.is_none()));
            release(b, true)?;
            check_once(b)
        })
    }
    #[test]
    fn losing_activation_discards_before_late_release() -> anyhow::Result<()> {
        with_field(|b| {
            let control = b.update(|s, _, cx| {
                let control = s.voice.job.as_ref().unwrap().control.clone();
                s.voice_blur(cx);
                control
            })?;
            release(b, true)?;
            b.cx.run_until_parked();
            assert!(control.wait(Duration::ZERO) == Some(Stop::Interrupt));
            assert!(b.read(|s| s.voice.held.is_none()
                && s.capsule.voice.is_none()
                && s.running.is_none()));
            assert!(b.update(|s, _, cx| s.field.text(cx).is_empty())?);
            Ok(())
        })
    }
    #[test]
    fn bare_space_up_inserts_only_in_the_original_editor_and_escape_discards() -> anyhow::Result<()>
    {
        with_field(|b| {
            let up = Keystroke::parse("space")?;
            b.cx.update_window(b.window, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::KeyUp(KeyUpEvent {
                        keystroke: up.clone(),
                    }),
                    cx,
                );
            })?;
            check_once(b)?;
            b.update(|s, w, cx| {
                s.toggle_voice(w, cx);
                s.focus_canvas(w, cx);
                s.finish_voice(cx);
            })?;
            b.settle(|s| s.running.is_none(), |s| s.capsule.voice.is_none())?;
            assert_eq!(b.update(|s, _, cx| s.field.text(cx))?, DICTATED);
            b.update(|s, w, cx| s.field.focus(w, cx))?;
            let escape = Keystroke::parse("escape")?;
            let down = Keystroke::parse(key!("shift-space"))?;
            b.cx.update_window(b.window, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(down, cx);
                w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: up }), cx);
            })?;
            assert!(b.read(|s| matches!(s.capsule.voice, Some(Voice::Listening(_)))));
            b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(escape, cx))?;
            b.cx.run_until_parked();
            assert!(b.read(|s| s.capsule.voice.is_none() && s.running.is_none()));
            assert_eq!(b.update(|s, _, cx| s.field.text(cx))?, DICTATED);
            Ok(())
        })
    }
}
