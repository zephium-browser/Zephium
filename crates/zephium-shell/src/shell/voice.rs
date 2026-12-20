//! One turn belongs to one window. The audio thread can replace the latest
//! level and words but cannot queue up frames or submit a request itself.
use super::*;

use island::Voice;
use std::{sync::Arc, time::Instant};
use zephium_host::voice::{Control, Conversation, Fault, Stop, SystemVoice};
use zephium_ui::parts::island::Spoken;
mod route;
pub(super) use route::Editor;

#[derive(Default)]
pub(super) struct VoiceState {
    held: Option<(String, Instant)>,
    #[cfg(windows)]
    release: Option<Task<()>>,
    job: Option<Job>,
    reply: Option<(u64, Arc<dyn Conversation>)>,
    keys: Option<Subscription>,
    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub(super) script: Option<Arc<dyn Conversation>>,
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
    pub(super) fn release_voice_key(&mut self) {
        self.voice.held = None;
        #[cfg(windows)]
        {
            self.voice.release = None;
        }
    }

    pub(super) fn voice_down(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.voice.held.is_some() {
            return;
        }
        let key = w
            .highest_precedence_binding_for_action(&actions::Talk)
            .and_then(|b| b.keystrokes().first().map(|k| k.inner().key.clone()));
        self.voice.held = key.map(|k| (k, Instant::now()));
        self.toggle_voice(w, cx);
        #[cfg(windows)]
        if !cfg!(any(test, all(debug_assertions, feature = "check-app")))
            && self.front_card().is_some()
        {
            self.watch_release(cx);
        }
    }
    #[cfg(windows)]
    fn watch_release(&mut self, cx: &mut Context<Self>) {
        use zephium_core::accelerator::{Accelerator, Platform};
        let Some((name, _)) = self.voice.held.clone() else {
            return;
        };
        let settings = self
            .everyday
            .view
            .as_ref()
            .map_or(&self.store.state.settings, |v| &v.settings);
        let Some(key) = settings
            .value
            .keymap
            .iter()
            .find(|k| k.id == "work.dictate")
            .and_then(|k| k.accelerator.as_deref())
            .or_else(|| zephium_core::commands::get("work.dictate")?.default_accelerator())
            .and_then(|k| Accelerator::parse(k, Platform::CURRENT))
        else {
            return;
        };
        self.voice.release = Some(cx.spawn(async move |weak, cx| {
            let start = Instant::now();
            while zephium_host::voice::pressed(key.key.virtual_key())
                && start.elapsed() < Duration::from_secs(240)
            {
                cx.background_executor()
                    .timer(zephium_host::voice::HOLD / 16)
                    .await;
            }
            let _ = weak.update(cx, |s, cx| s.voice_up(&name, cx));
        }));
    }
    pub(super) fn voice_up(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some((held, when)) = &self.voice.held
            && held == key
        {
            let finish = when.elapsed() >= zephium_host::voice::HOLD;
            self.release_voice_key();
            if finish {
                self.finish_voice(cx)
            }
        }
    }
    pub(super) fn toggle_voice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.island.voice, Some(Voice::Listening(_))) {
            return self.finish_voice(cx);
        }
        self.listen_voice(false, w, cx)
    }
    pub(super) fn finish_voice(&mut self, cx: &mut Context<Self>) {
        if matches!(self.island.voice, Some(Voice::Listening(_)))
            && let Some(job) = &self.voice.job
        {
            job.control.signal(Stop::Finish);
            self.show_voice(Some(Voice::Finishing), cx);
        }
    }
    pub(super) fn cancel_voice(&mut self, cx: &mut Context<Self>) {
        self.voice.job = None;
        self.voice.keys = None;
        self.voice.reply = None;
        if self.island.voice.is_some() {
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
                if escape || matches!(s.island.voice, Some(Voice::Says(..))) {
                    s.cancel_voice(cx);
                    if escape {
                        cx.stop_propagation()
                    }
                }
            });
        }));
    }

    fn system_voice(&self, online: bool) -> Option<Arc<dyn Conversation>> {
        #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
        if let Some(script) = self.voice.script.clone() {
            return Some(script);
        }
        if cfg!(test) || cfg!(all(debug_assertions, feature = "check-app")) {
            return None;
        }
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
        Some(Arc::new(SystemVoice {
            language,
            allow_online: online,
        }))
    }

    pub(super) fn listen_voice(&mut self, online: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.starting() || matches!(self.island.voice, Some(Voice::Finishing)) {
            return;
        }
        self.cancel_voice(cx);
        let Some(destination) = self.destination(w, cx) else {
            return self.notice("Choose a note, task or the field to dictate.", cx);
        };
        let Some(voice) = self.system_voice(online) else {
            return self.notice("Voice is unavailable during checks.", cx);
        };
        if destination.over_page()
            && let Some(id) = self.front_card()
        {
            self.pages.borrow_mut().blur(id, &self.focus, w, cx);
        }
        let line = cx.new(|_| Spoken {
            loud: [0.; 5],
            words: "Starting…".into(),
            own: true,
        });
        self.show_voice(Some(Voice::Listening(line.clone())), cx);
        self.listen_keys(cx);
        let control = Arc::new(Control::default());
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
                        s.voice.job = None;
                        match result {
                            Ok(words) => {
                                s.cancel_voice(cx);
                                if !words.trim().is_empty() {
                                    destination.deliver(s, words, voice, w, cx)
                                }
                            }
                            Err(fault) => s.show_voice(Some(Voice::Issue(fault)), cx),
                        }
                    });
                    break;
                }
                line.update(cx, |l, cx| {
                    l.loud = level;
                    if let Some(words) = words {
                        l.words = words.into()
                    } else if ready && l.words == "Starting…" {
                        l.words = "Listening".into()
                    }
                    cx.notify();
                });
            }
        });
        self.voice.job = Some(Job {
            control,
            _task: task,
        });
    }

    fn current_voice(&self, control: &Arc<Control>) -> bool {
        self.voice
            .job
            .as_ref()
            .is_some_and(|job| Arc::ptr_eq(control, &job.control))
    }

    pub(super) fn speak_answer(
        &mut self,
        id: u64,
        view: &answer::AnswerView,
        cx: &mut Context<Self>,
    ) {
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
        let Some(words) = view
            .blocks
            .iter()
            .find_map(|block| match &block.part {
                answer::Part::Text { text, .. } if !text.trim().is_empty() => {
                    Some(short_answer(text))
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
        if words.is_empty() {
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
    use zephium_host::voice::Listener;
    struct Script;
    impl Conversation for Script {
        fn listen(&self, events: Arc<dyn Listener>, control: &Control) -> Result<String, Fault> {
            events.ready();
            events.partial("new task");
            control.wait(Duration::from_secs(5));
            // Even a late completion after Escape may not submit anything.
            Ok("New task Grüße aus Łódź, Саша".into())
        }
        fn answer(&self, _: &str, _: &Control) -> Result<(), Fault> {
            panic!("dictation spoke an answer")
        }
    }
    #[test]
    fn release_inserts_only_in_the_original_editor_and_escape_discards() -> anyhow::Result<()> {
        bench::run(|b| {
            b.cx.update(bind_keys);
            b.update(|s, w, cx| {
                s.voice.script = Some(Arc::new(Script));
                s.new_field(w, cx);
            })?;
            let down = gpui::Keystroke::parse(key!("shift-space"))?;
            let up = gpui::Keystroke::parse("space")?;
            b.cx.update_window(b.window, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(down.clone(), cx);
            })?;
            b.update(|s, _, _| {
                assert!(matches!(s.island.voice, Some(Voice::Listening(_))));
                if let Some((_, time)) = &mut s.voice.held {
                    *time -= zephium_host::voice::HOLD
                }
            })?;
            b.cx.update_window(b.window, |_, w, cx| {
                w.dispatch_event(
                    gpui::PlatformInput::KeyUp(gpui::KeyUpEvent {
                        keystroke: up.clone(),
                    }),
                    cx,
                );
            })?;
            b.settle(|s| s.running.is_none(), |s| s.island.voice.is_none())?;
            let expected = "New task Grüße aus Łódź, Саша";
            assert_eq!(b.update(|s, _, cx| s.field.text(cx))?, expected);
            b.update(|s, w, cx| {
                s.toggle_voice(w, cx);
                s.focus_canvas(w, cx);
                s.finish_voice(cx);
            })?;
            b.settle(|s| s.running.is_none(), |s| s.island.voice.is_none())?;
            assert_eq!(b.update(|s, _, cx| s.field.text(cx))?, expected);
            b.update(|s, w, cx| s.field.focus(w, cx))?;
            let escape = gpui::Keystroke::parse("escape")?;
            b.cx.update_window(b.window, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(down, cx);
                w.dispatch_event(
                    gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: up }),
                    cx,
                );
            })?;
            assert!(b.read(|s| matches!(s.island.voice, Some(Voice::Listening(_)))));
            b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(escape, cx))?;
            b.cx.run_until_parked();
            assert!(b.read(|s| s.island.voice.is_none() && s.running.is_none()));
            assert_eq!(b.update(|s, _, cx| s.field.text(cx))?, expected);
            Ok(())
        })
    }
}
