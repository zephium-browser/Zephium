use super::*;
use zephium_host::voice::Fault;

impl Shell {
    pub(super) fn voice_part(
        &self,
        voice: Voice,
        wide: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let base = div()
            .flex()
            .items_center()
            .gap(space::s8())
            .w(wide)
            .min_h(size::control_l() + space::s4())
            .py(space::s6())
            .pl(space::s12())
            .pr(space::s6());
        let close = Button::icon("voice-cancel", Sign::Close, "Cancel voice")
            .help_above()
            .help_keys("Esc")
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, |s, _, cx| s.cancel_voice(cx)));
        let label = |words: &'static str| {
            div()
                .min_w_0()
                .flex_1()
                .step(text::body())
                .text_color(look.ink.primary)
                .child(words)
        };
        match voice {
            Voice::Live(line, muted) => base
                .child(div().min_w_0().flex_1().child(line))
                .when(self.live_open(), |el| {
                    el.child(
                        Button::new("live-mute", if muted { "Resume" } else { "Mute" })
                            .size(ButtonSize::Small)
                            .on_press(self.on_shell(cx, move |s, _, _| s.mute_live(!muted))),
                    )
                })
                .child(close),
            Voice::Disconnected(why, setting, again) => base
                .child(label(why))
                .child(if setting.is_empty() {
                    Button::new("live-retry", again)
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, |s, w, cx| s.start_live(w, cx)))
                } else {
                    Button::new("live-settings", "Settings")
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, move |s, _, cx| s.voice_settings(setting, cx)))
                })
                .child(close),
            Voice::Listening(line) => base
                .child(div().min_w_0().flex_1().child(line))
                .child(
                    Button::new("voice-finish", "Done")
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, |s, _, cx| s.finish_voice(cx))),
                )
                .child(close),
            Voice::Finishing => base.child(label("Finishing…")).child(close),
            Voice::Issue(issue) => {
                let (words, setting) = help(issue);
                base.child(label(words))
                    .child(
                        Button::new(
                            "voice-help",
                            if issue == Fault::NeedsConsent {
                                "Allow once"
                            } else if setting.is_empty() {
                                "Try again"
                            } else {
                                "Settings"
                            },
                        )
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, move |s, w, cx| {
                            if setting.is_empty() {
                                s.listen_voice(issue == Fault::NeedsConsent, w, cx)
                            } else {
                                s.voice_settings(setting, cx)
                            }
                        })),
                    )
                    .child(close)
            }
            Voice::Hears(words, loud) | Voice::Says(words, loud) => {
                let own = matches!(self.island.voice, Some(Voice::Hears(..)));
                let words = if own && words.is_empty() {
                    "Listening".into()
                } else {
                    words
                };
                let mut line = Spoken::new(words);
                (line.loud, line.own) = (loud, own);
                base.child(line).child(
                    Button::new("voice-stop", "Stop")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, |s, _, cx| s.cancel_voice(cx))),
                )
            }
        }
        .into_any_element()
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
