//! One conversation uses the system input and output devices. A completed
//! utterance goes through the caller's ordinary editor or agent run. No
//! recognizer has the authority to invoke a tool itself.
use crate::{Ending, Fault, Listener};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
#[cfg(target_os = "macos")]
use std::time::Instant;

/// The locale is the one the recognizer actually used, including when
/// it chose a fallback from the system's preferred languages.
#[derive(Default)]
pub struct Utterance {
    pub words: String,
    pub locale: String,
}

pub trait Conversation: Send + Sync {
    fn listen(&self, events: Arc<dyn Listener>, control: &Control) -> Result<Utterance, Fault>;
    fn answer(&self, words: &str, control: &Control) -> Result<(), Fault>;
}

pub struct SystemVoice {
    pub language: Option<String>,
    /// Permission for just this turn, never written to preferences.
    pub allow_online: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Finish,
    Interrupt,
    End(Ending),
}

/// Shared by the capture callbacks, worker and window. Interrupt always
/// supersedes release, including while a permission dialog is up.
#[derive(Default)]
pub struct Control {
    stop: Mutex<Option<Stop>>,
    changed: Condvar,
}
impl Control {
    pub fn signal(&self, reason: Stop) {
        if let Ok(mut stop) = self.stop.lock() {
            if stop.is_none()
                || reason == Stop::Interrupt
                || matches!(reason, Stop::End(Ending::Lost | Ending::Failed))
                    && *stop == Some(Stop::Finish)
            {
                *stop = Some(reason);
            }
            self.changed.notify_all();
        }
    }

    pub fn wait(&self, timeout: Duration) -> Option<Stop> {
        let Ok(stop) = self.stop.lock() else {
            return Some(Stop::Interrupt);
        };
        match self
            .changed
            .wait_timeout_while(stop, timeout, |s| s.is_none())
        {
            Ok((stop, _)) => *stop,
            Err(_) => Some(Stop::Interrupt),
        }
    }

    pub fn stopped(&self) -> bool {
        self.stop.lock().map_or(true, |s| s.is_some())
    }
}

impl Conversation for SystemVoice {
    fn listen(&self, events: Arc<dyn Listener>, control: &Control) -> Result<Utterance, Fault> {
        #[cfg(windows)]
        return crate::sapi::listen(self.language.as_deref(), events, control);
        #[cfg(target_os = "macos")]
        {
            use crate::{Capture, Outcome, Recognition};
            let language = self.language.as_deref();
            let (recognition, locale) = if let Some(locale) = crate::on_device_locale(language) {
                (
                    Recognition::OnDevice {
                        locale: locale.clone(),
                    },
                    locale,
                )
            } else {
                let locale =
                    crate::apple::online_locale(language).ok_or(Fault::LanguageUnavailable)?;
                if !self.allow_online {
                    return Err(Fault::NeedsConsent);
                }
                (
                    Recognition::Online {
                        locale: locale.clone(),
                    },
                    locale,
                )
            };
            if control.stopped() {
                return Ok(Utterance::default());
            }
            let capture = Capture::start(recognition, false, events.clone())?;
            events.ready();
            let start = Instant::now();
            let stop = loop {
                if let Some(stop) = control.wait(Duration::from_secs(1)) {
                    break stop;
                }
                if !events.receiving() {
                    return Err(Fault::DeviceLost);
                }
                if start.elapsed() > Duration::from_millis(crate::MAX_MS.into()) {
                    return Err(Fault::TooLong);
                }
            };
            match stop {
                Stop::Interrupt => return Ok(Utterance::default()),
                Stop::End(Ending::Lost) => return Err(Fault::DeviceLost),
                Stop::End(Ending::Limit) => return Err(Fault::TooLong),
                Stop::End(Ending::NothingHeard) => return Err(Fault::Silence),
                _ => {}
            }
            let result = capture.finish()?;
            if stop == Stop::End(Ending::Failed) {
                return Err(Fault::Recognizer);
            }
            match result {
                Outcome::Text(words) => Ok(Utterance { words, locale }),
                _ => Err(Fault::Silence),
            }
        }
    }

    fn answer(&self, words: &str, control: &Control) -> Result<(), Fault> {
        if control.stopped() {
            return Ok(());
        }
        #[cfg(windows)]
        return crate::sapi::speak(words, self.language.as_deref(), control);
        #[cfg(target_os = "macos")]
        {
            use objc2_avf_audio::{
                AVSpeechBoundary, AVSpeechSynthesisVoice, AVSpeechSynthesizer, AVSpeechUtterance,
            };
            use objc2_foundation::NSString;
            // SAFETY: the retained objects stay on this worker until speech
            // finishes or is interrupted. The utterance is plain text.
            unsafe {
                let voice = AVSpeechSynthesizer::new();
                let utterance =
                    AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(words));
                if let Some(language) = &self.language {
                    let chosen = AVSpeechSynthesisVoice::voiceWithLanguage(Some(
                        &NSString::from_str(language),
                    ));
                    utterance.setVoice(chosen.as_deref());
                }
                voice.speakUtterance(&utterance);
                let start = Instant::now();
                while voice.isSpeaking() {
                    if control.wait(Duration::from_millis(30)).is_some()
                        || start.elapsed() > Duration::from_secs(60)
                    {
                        voice.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
                        break;
                    }
                }
            }
            Ok(())
        }
    }
}

/// A tap leaves the conversation open. A held key ends it on release.
pub const HOLD: Duration = Duration::from_millis(320);
