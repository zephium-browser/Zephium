use super::*;
use zephium_host::voice::Fault;

/// As wide as it is while somebody only speaks, whatever is said.
fn wide() -> Pixels {
    size::voice()
}

impl Shell {
    /// Somebody speaks: the one that listens, how it sounds, and what can be
    /// done about it, with the words over that.
    pub(super) fn voice_part(&self, voice: Voice, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let button = |id: &'static str, sign, name: &'static str| {
            Button::icon(id, sign, name)
                .kind(ButtonKind::Bare)
                .help_above()
        };
        let press = |id: &'static str, name: &'static str| {
            Button::new(id, name)
                .kind(ButtonKind::Usual)
                .size(ButtonSize::Small)
        };
        let state = |words: &'static str| {
            div()
                .step(text::body())
                .text_color(look.ink.secondary)
                .child(words)
                .into_any_element()
        };
        let mut acts: Vec<AnyElement> = vec![];
        let mut why = None;
        let mut close = "Stop";
        let shown = match &voice {
            Voice::Live(_, muted) => {
                let muted = *muted;
                if self.live_open() {
                    let name = match muted {
                        true => "Turn the microphone on",
                        false => "Turn the microphone off",
                    };
                    let mute = button("live-mute", Sign::Speak, name)
                        .on(!muted)
                        .on_press(self.on_shell(cx, move |s, _, _| s.mute_live(!muted)));
                    acts.push(mute.into_any_element());
                }
                self.voice.wave.clone().map(IntoElement::into_any_element)
            }
            Voice::Listening(_) => {
                close = "Discard";
                let done = Button::icon("voice-finish", Sign::Send, "Done")
                    .kind(ButtonKind::Main)
                    .help_above()
                    .on_press(self.on_shell(cx, |s, _, cx| s.finish_voice(cx)));
                acts.push(done.into_any_element());
                self.voice.wave.clone().map(IntoElement::into_any_element)
            }
            Voice::Finishing => Some(state("Finishing…")),
            Voice::Hears(..) => Some(state("Listening")),
            Voice::Says(..) => Some(state("Speaking")),
            Voice::Disconnected(words, setting, again) => {
                let setting = *setting;
                why = Some(*words);
                acts.push(match setting.is_empty() {
                    true => press("live-retry", again)
                        .on_press(self.on_shell(cx, |s, w, cx| s.start_live(w, cx)))
                        .into_any_element(),
                    false => press("live-settings", "Settings")
                        .on_press(self.on_shell(cx, move |s, _, cx| s.voice_settings(setting, cx)))
                        .into_any_element(),
                });
                None
            }
            Voice::Issue(issue) => {
                let (issue, (words, setting)) = (*issue, help(*issue));
                why = Some(words);
                let online = issue == Fault::NeedsConsent;
                let name = match (online, setting.is_empty()) {
                    (true, _) => "Allow once",
                    (_, true) => "Try again",
                    _ => "Settings",
                };
                let act = press("voice-help", name).on_press(self.on_shell(cx, move |s, w, cx| {
                    match setting.is_empty() {
                        true => s.listen_voice(online, w, cx),
                        false => s.voice_settings(setting, cx),
                    }
                }));
                acts.push(act.into_any_element());
                None
            }
        };
        acts.push(
            button("voice-cancel", Sign::Close, close)
                .help_keys("Esc")
                .on_press(self.on_shell(cx, |s, _, cx| s.cancel_voice(cx)))
                .into_any_element(),
        );
        let (heard, told) = self.said_now(cx).unwrap_or_default();
        let words = |words: SharedString, step, ink, lines| {
            (!words.is_empty()).then(|| div().step(step).text_color(ink).lines(lines).child(words))
        };
        let answers = !told.is_empty();
        let heard = match answers {
            true => words(heard, text::small(), look.ink.secondary, 1),
            false => words(heard, text::body(), look.ink.primary, 3),
        };
        let told = words(told, text::body(), look.ink.primary, 4);
        let why = why.and_then(|why| words(why.into(), text::body(), look.ink.primary, 3));
        let said: Vec<_> = heard.into_iter().chain(told).chain(why).collect();
        let row = div()
            .flex()
            .items_center()
            .gap(space::s8())
            .h(Capsule::line())
            .children(self.face_speaks(cx))
            .child(
                div()
                    .id("voice")
                    .role(gpui::Role::Status)
                    .flex()
                    .flex_1()
                    .items_center()
                    .min_w_0()
                    .h(size::icon_l())
                    .children(shown),
            )
            .child(div().flex().flex_none().items_center().children(acts));
        div()
            .w(wide())
            .flex()
            .flex_col()
            .when(!said.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::s4())
                        .px(space::s8())
                        .pt(space::s8())
                        .pb(space::s8())
                        .children(said),
                )
            })
            .child(row)
            .into_any_element()
    }

    /// The one that listens, by what it does.
    fn face_speaks(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let face = self.capsule.face.clone()?;
        let speaks = self.said_now(cx).is_some_and(|(_, told)| !told.is_empty());
        let state = match &self.capsule.voice {
            Some(Voice::Live(_, true)) => creature::State::Sleeps,
            Some(Voice::Issue(_) | Voice::Disconnected(..)) => creature::State::Asks,
            Some(Voice::Says(..)) => creature::State::Found,
            _ if speaks => creature::State::Found,
            _ => creature::State::Reads,
        };
        let still = cx.look().reduce_motion;
        // Told in the next frame: this one is being drawn.
        if face.read(cx).state() != state {
            let face = face.clone();
            cx.defer(move |cx| face.update(cx, |it, cx| it.to(state, still, cx)));
        }
        Some(
            div()
                .flex_none()
                .size(Capsule::face())
                .child(face)
                .into_any_element(),
        )
    }

    /// Goes to where the system lets the microphone be used.
    pub(in crate::shell) fn voice_settings(&mut self, _place: &str, cx: &mut Context<Self>) {
        self.cancel_voice(cx);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        {
            self.voice.settings_requested = true;
            println!("FAIL voice system settings requested");
        }
        #[cfg(not(any(test, all(debug_assertions, feature = "check-app"))))]
        cx.open_url(_place)
    }

    /// Nothing counts down before them. It is said once it matters.
    pub(in crate::shell) fn voice_ends(&self) -> Option<&'static str> {
        let (seconds, _, low) = self.live_limits()?;
        if seconds <= 30 {
            Some("Voice ends in less than half a minute")
        } else {
            low.then_some("Voice is close to its limit")
        }
    }
}

pub(in crate::shell) fn help(issue: Fault) -> (&'static str, &'static str) {
    let (mic, speech, input, language, output) = if cfg!(windows) {
        (
            "ms-settings:privacy-microphone",
            "ms-settings:privacy-speech",
            "ms-settings:sound",
            "ms-settings:speech",
            "ms-settings:sound",
        )
    } else {
        (
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
            "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition",
            "x-apple.systempreferences:com.apple.Sound-Settings.extension?input",
            "x-apple.systempreferences:com.apple.Keyboard-Settings.extension",
            "x-apple.systempreferences:com.apple.Sound-Settings.extension?output",
        )
    };
    match issue {
        Fault::NeedsConsent => (
            "This language needs online recognition. Let the system send audio for this request?",
            "",
        ),
        #[cfg(windows)]
        Fault::MicrophoneDenied => ("Allow microphone access in Windows Settings.", mic),
        #[cfg(not(windows))]
        Fault::MicrophoneDenied => ("Allow microphone access for Zephium.", mic),
        Fault::RecognitionDenied => ("Allow speech recognition for Zephium.", speech),
        Fault::DeviceLost => (
            "The microphone disconnected. Choose an input and try again.",
            input,
        ),
        #[cfg(windows)]
        Fault::NoMicrophone => ("Connect a microphone or choose one in Sound.", input),
        #[cfg(not(windows))]
        Fault::NoMicrophone => ("Choose an available microphone in Sound.", input),
        Fault::NotStarted => ("The microphone didn’t start.", ""),
        #[cfg(windows)]
        Fault::MicrophoneBusy => ("Close the other app using the microphone.", ""),
        #[cfg(windows)]
        Fault::WorkerBusy => ("Please wait a moment and try again.", ""),
        Fault::LanguageUnavailable | Fault::Unsupported => {
            ("Install speech recognition for this language.", language)
        }
        Fault::DictationOff => ("Turn on Dictation in Keyboard settings.", language),
        #[cfg(windows)]
        Fault::Recognizer => ("Speech recognition couldn’t continue.", ""),
        #[cfg(not(windows))]
        Fault::Recognizer => (
            "Speech recognition stopped. Check your speech language.",
            language,
        ),
        Fault::Silence => (
            "I didn’t hear anything. Try speaking closer to the microphone.",
            "",
        ),
        Fault::Playback => ("Check your sound output to hear answers.", output),
        Fault::TooLong => (
            "Try a shorter request. Listening stops after four minutes.",
            "",
        ),
    }
}
