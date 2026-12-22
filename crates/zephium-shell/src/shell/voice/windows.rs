use super::*;
use zephium_core::accelerator::{Accelerator, Platform};
use zephium_host::voice::{VoiceChord, VoiceWindow, HOLD, MAX_MS};

pub(super) const LIMIT: Duration = Duration::from_millis(MAX_MS as u64);

#[derive(Default)]
pub(in crate::shell) struct Keys {
    window: Option<Rc<VoiceWindow>>,
    pub(super) started: Option<Instant>,
    watch: Option<Task<()>>,
    chord: Option<(Instant, Rc<VoiceChord>)>,
    cleared: Option<Instant>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) injected: Option<Rc<std::cell::Cell<[u32; 3]>>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) finishes: usize,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) background_script: bool,
}

impl Keys {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn watching(&self) -> bool {
        self.watch.is_some()
    }

    pub(in crate::shell) fn armed(&self) -> bool {
        self.watch.is_none() && self.chord.as_ref().is_none_or(|(_, chord)| chord.all_up())
    }

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn key_up(&self, key: u32) {
        if let (Some((_, chord)), Some(keys)) = (&self.chord, &self.injected) {
            chord.observe(key, true, |vk| keys.get().contains(&vk));
        }
    }

    pub(super) fn stop_watch(&mut self) {
        self.watch = None;
    }

    pub(super) fn first_release(&self, at: Instant) -> Instant {
        self.chord
            .as_ref()
            .and_then(|(_, c)| c.first_up())
            .map_or(at, |first| first.min(at))
    }

    pub(super) fn recording(&self, control: &Arc<Control>) {
        if let Some(window) = &self.window {
            window.recording(control);
        }
    }

    pub(super) fn active_since(&self, at: Instant) -> bool {
        // Only the quit check's scripted listener starts without foreground.
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if self.background_script {
            return true;
        }
        cfg!(test) || self.window.as_ref().is_some_and(|w| w.active_since(at))
    }

    pub(super) fn accepts(&self, at: Instant, w: &Window) -> bool {
        self.armed()
            && self.cleared.is_none_or(|last| at > last)
            && at.elapsed() < LIMIT
            && (cfg!(test) || (w.is_window_active() && w.is_visible()))
            && self.active_since(at)
    }

    pub(super) fn reset(&mut self) {
        self.watch = None;
        self.chord = None;
        self.cleared = Some(Instant::now());
    }
}

#[derive(Debug, PartialEq)]
enum Sample {
    Held,
    Partial,
    AllUp,
    Expired,
}

fn sample(key: Accelerator, start: Instant, now: Instant, down: &impl Fn(u32) -> bool) -> Sample {
    if now.saturating_duration_since(start) >= LIMIT {
        return Sample::Expired;
    }
    let mut any = down(key.key.virtual_key());
    let mut all = any;
    // VK_CONTROL, VK_SHIFT and VK_MENU each include either side.
    for (required, vk) in [(key.ctrl, 0x11), (key.shift, 0x10), (key.alt, 0x12)] {
        if required {
            let pressed = down(vk);
            any |= pressed;
            all &= pressed;
        }
    }
    if all {
        Sample::Held
    } else if any {
        Sample::Partial
    } else {
        Sample::AllUp
    }
}

impl Shell {
    pub(in crate::shell) fn observe_voice_window(&mut self, w: &Window, cx: &mut Context<Self>) {
        if cfg!(test) || self.voice.windows.window.is_some() {
            return;
        }
        let Some((window, lost)) = VoiceWindow::observe(w) else {
            return;
        };
        self.voice.windows.window = Some(window);
        cx.spawn(async move |weak, cx| {
            while lost.recv().await.is_ok() {
                if weak
                    .update(cx, |s, cx| {
                        let keys = &s.voice.windows;
                        if keys.started.is_some_and(|at| !keys.active_since(at)) {
                            s.voice_blur(cx);
                        } else if keys
                            .chord
                            .as_ref()
                            .is_some_and(|(at, _)| !keys.active_since(*at))
                        {
                            s.voice.windows.reset();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn voice_window_ready(&mut self, w: &Window, cx: &mut Context<Self>) -> bool {
        // Session notifications may not yet be available just after sign-in.
        // Retry on demand without listening during an unobserved session.
        self.observe_voice_window(w, cx);
        if !cfg!(test) && self.voice.windows.window.is_none() {
            self.notice("Voice is unavailable in this window.", cx);
            return false;
        }
        true
    }

    pub(in crate::shell) fn leave_voice_page(&mut self, cx: &mut Context<Self>) {
        if self.voice.live.is_none() && self.voice.windows.started.is_some() {
            self.voice_blur(cx);
        }
    }

    pub(super) fn clear_voice_input(&mut self) {
        if self.voice.windows.started.take().is_some() {
            self.release_voice_key();
        }
    }

    pub(super) fn watch_release(&mut self, start: Instant, cx: &mut Context<Self>) {
        let settings = self
            .everyday
            .view
            .as_ref()
            .map_or(&self.store.state.settings, |v| &v.settings);
        let binding = match settings
            .value
            .keymap
            .iter()
            .find(|k| k.id == "work.dictate")
        {
            Some(entry) => entry.accelerator.as_deref(),
            None => {
                zephium_core::commands::get("work.dictate").and_then(|c| c.default_accelerator())
            }
        };
        let Some(key) = binding.and_then(|k| Accelerator::parse(k, Platform::CURRENT)) else {
            return self.voice_blur(cx);
        };
        // Synthetic GPUI events have no corresponding global key state.
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let Some(injected) = self.voice.windows.injected.clone() else {
            return;
        };
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let down = move |vk| injected.get().contains(&vk);
        #[cfg(not(all(debug_assertions, feature = "check-app")))]
        let down = zephium_host::voice::pressed;
        if cfg!(test) {
            return;
        }
        let chord = VoiceChord::track(key);
        self.voice.windows.chord = Some((start, chord.clone()));
        self.voice.windows.cleared = Some(start);
        let task = cx.spawn(async move |weak, cx| loop {
            let now = Instant::now();
            let state = sample(key, start, now, &down);
            if state != Sample::Held || chord.first_up().is_some() {
                let _ = weak.update(cx, |s, cx| {
                    if s.voice.windows.watch.is_none()
                        || s.voice
                            .windows
                            .chord
                            .as_ref()
                            .is_none_or(|(_, current)| !Rc::ptr_eq(current, &chord))
                    {
                        return;
                    }
                    if state == Sample::Expired {
                        return s.voice_blur(cx);
                    }
                    s.page_key_up(start, now, cx);
                    if state == Sample::AllUp {
                        s.voice.windows.chord = None;
                    }
                });
                break;
            }
            cx.background_executor().timer(HOLD / 16).await;
        });
        self.voice.windows.watch = Some(task);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partial_repress_cannot_rearm_or_move_the_first_release() {
        let binding = Accelerator::parse("Ctrl+Shift+Space", Platform::Other).unwrap();
        for [first, second, last] in [[0x11, 0x10, 0x20], [0x10, 0x20, 0x11], [0x20, 0x11, 0x10]] {
            let chord = VoiceChord::track(binding);
            let keys = Keys {
                chord: Some((Instant::now(), chord.clone())),
                ..Keys::default()
            };
            chord.observe(0x12, true, |_| true);
            assert!(chord.first_up().is_none());
            chord.observe(first, true, |vk| vk != first);
            let released = chord.first_up().unwrap();
            chord.observe(first, false, |_| true);
            chord.observe(first, true, |vk| vk != first);
            chord.observe(second, true, |vk| vk == last);
            assert!(!keys.armed());
            chord.observe(last, true, |_| false);
            assert!(keys.armed());
            assert_eq!(keys.first_release(released + HOLD), released);
        }
    }

    #[test]
    fn sampler_follows_the_binding_and_expires_without_a_release() {
        let start = Instant::now();
        for (binding, keys) in [
            ("Ctrl+Shift+Space", [0x11, 0x10, 0x20]),
            ("Ctrl+Alt+F6", [0x11, 0x12, 0x75]),
        ] {
            let key = Accelerator::parse(binding, Platform::Other).unwrap();
            let read = |elapsed, up| {
                sample(key, start, start + elapsed, &|vk| {
                    keys.contains(&vk) && vk != up
                })
            };
            assert_eq!(read(HOLD, 0), Sample::Held);
            for vk in keys {
                assert_eq!(read(HOLD, vk), Sample::Partial);
            }
            assert_eq!(sample(key, start, start + HOLD, &|_| false), Sample::AllUp);
            assert_eq!(read(LIMIT, 0), Sample::Expired);
        }
    }
}
