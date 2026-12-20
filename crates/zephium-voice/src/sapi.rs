//! An in-process dictation grammar owns its microphone for just one turn.
//! A shared recognizer would keep listening after the window lets go.
use crate::{
    wasapi::{fault, Com},
    Control, Fault, Listener, Stop, Utterance,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use windows::{
    core::{IUnknown, Interface, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Globalization::{LocaleNameToLCID, ResolveLocaleName},
        Media::Speech::*,
        System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER},
    },
};

fn token(category: PCWSTR, language: Option<&str>) -> Option<(ISpObjectToken, String)> {
    let languages = language.map_or_else(crate::preferred_languages, |s| vec![s.to_owned()]);
    // SAFETY: caller entered COM on this worker. Filters and locale buffers
    // are live for the duration of their respective synchronous calls.
    unsafe {
        let tokens: ISpObjectTokenCategory =
            CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_INPROC_SERVER).ok()?;
        tokens.SetId(category, false).ok()?;
        languages.into_iter().find_map(|tag| {
            let mut locale = [0; 85];
            if ResolveLocaleName(&HSTRING::from(&tag), Some(&mut locale)) == 0 {
                return None;
            }
            let id = LocaleNameToLCID(PCWSTR(locale.as_ptr()), 0) & 0xffff;
            if id == 0 {
                return None;
            }
            let filter = HSTRING::from(format!("Language={id:x}"));
            tokens
                .EnumTokens(&filter, PCWSTR::null())
                .ok()?
                .Item(0)
                .ok()
                .map(|token| (token, tag))
        })
    }
}

#[derive(Default)]
struct Transcript {
    complete: String,
    pending: bool,
}

impl Transcript {
    fn drain(&mut self, context: &ISpRecoContext, events: &dyn Listener) -> Result<bool, Fault> {
        // SAFETY: only hypothesis, recognition and end-of-stream are queued.
        // GetEvents transfers one reference per object event. GetText returns
        // a separately allocated, null-terminated COM string.
        unsafe {
            for _ in 0..64 {
                let mut event = SPEVENT::default();
                let mut count = 0;
                context
                    .GetEvents(1, &mut event, &mut count)
                    .map_err(|_| Fault::DeviceLost)?;
                if count == 0 {
                    break;
                }
                let kind = SPEVENTENUM(event._bitfield & 0xffff);
                if kind == SPEI_END_SR_STREAM {
                    return Ok(true);
                }
                if event.lParam.0 == 0 || event._bitfield >> 16 != SPET_LPARAM_IS_OBJECT.0 {
                    continue;
                }
                let result = IUnknown::from_raw(event.lParam.0 as *mut _)
                    .cast::<ISpRecoResult>()
                    .map_err(|_| Fault::Recognizer)?;
                let mut text = PWSTR::null();
                result
                    .GetText(0, u32::MAX, true, &mut text, None)
                    .map_err(|_| Fault::Recognizer)?;
                if text.is_null() {
                    continue;
                }
                let words = text.to_string();
                CoTaskMemFree(Some(text.0.cast()));
                let words = words.map_err(|_| Fault::Recognizer)?;
                if words.len() + self.complete.len() + usize::from(!self.complete.is_empty())
                    > crate::MAX_WORD_BYTES
                {
                    return Err(Fault::Recognizer);
                }
                let phrase = format!("{} {}", self.complete, words).trim().to_owned();
                events.partial(&phrase);
                self.pending = kind != SPEI_RECOGNITION;
                if !self.pending {
                    self.complete = phrase;
                }
            }
        }
        Ok(false)
    }
}

// Interrupts, device failures and timeouts must stop capture before releasing
// the grammar and context. Only an explicit finish may drain pending speech.
struct Recording<'a>(Option<&'a ISpRecognizer>);

impl Drop for Recording<'_> {
    fn drop(&mut self) {
        if let Some(recognizer) = self.0 {
            // SAFETY: the recognizer and apartment outlive this guard.
            let _ = unsafe { recognizer.SetRecoState(SPRST_INACTIVE_WITH_PURGE) };
        }
    }
}

pub(super) fn listen(
    language: Option<&str>,
    events: Arc<dyn Listener>,
    control: &Control,
) -> Result<Utterance, Fault> {
    let _com = Com::enter()?;
    let (engine, locale) = token(SPCAT_RECOGNIZERS, language).ok_or(Fault::LanguageUnavailable)?;
    let mut transcript = Transcript::default();
    // SAFETY: all interfaces are worker-local and released before COM exits.
    unsafe {
        let recognizer: ISpRecognizer =
            CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| Fault::Recognizer)?;
        recognizer.SetRecognizer(&engine).map_err(fault)?;
        recognizer.SetRecoState(SPRST_INACTIVE).map_err(fault)?;
        if control.stopped() {
            return Ok(Utterance::default());
        }
        let input: IUnknown =
            CoCreateInstance(&SpMMAudioIn, None, CLSCTX_INPROC_SERVER).map_err(fault)?;
        recognizer.SetInput(&input, true).map_err(fault)?;
        let context = recognizer.CreateRecoContext().map_err(fault)?;
        // SPFEI_FLAGCHECK plus the three events drained above.
        let mask = (1u64 << SPEI_RESERVED1.0)
            | (1u64 << SPEI_RESERVED2.0)
            | (1u64 << SPEI_HYPOTHESIS.0)
            | (1u64 << SPEI_RECOGNITION.0)
            | (1u64 << SPEI_END_SR_STREAM.0);
        context.SetNotifyWin32Event().map_err(fault)?;
        context.SetInterest(mask, mask).map_err(fault)?;
        let grammar = context.CreateGrammar(1).map_err(fault)?;
        grammar
            .LoadDictation(PCWSTR::null(), SPLO_STATIC)
            .map_err(fault)?;
        grammar.SetDictationState(SPRS_ACTIVE).map_err(fault)?;
        if control.stopped() {
            return Ok(Utterance::default());
        }
        let mut recording = Recording(Some(&recognizer));
        recognizer.SetRecoState(SPRST_ACTIVE).map_err(fault)?;
        events.ready();
        let start = Instant::now();
        let mut last = start;
        let mut position = 0;
        loop {
            if start.elapsed() >= Duration::from_millis(crate::MAX_MS.into()) {
                return Err(Fault::TooLong);
            }
            if let Some(reason) = control.wait(Duration::from_millis(40)) {
                if reason == Stop::Interrupt {
                    return Ok(Utterance::default());
                }
                break;
            }
            if transcript.drain(&context, events.as_ref())? {
                return Err(Fault::DeviceLost);
            }
            let mut status = SPRECOGNIZERSTATUS::default();
            recognizer
                .GetStatus(&mut status)
                .map_err(|_| Fault::DeviceLost)?;
            if status.AudioStatus.CurDevicePos != position {
                position = status.AudioStatus.CurDevicePos;
                last = Instant::now();
            } else if last.elapsed() > Duration::from_secs(3) {
                return Err(Fault::DeviceLost);
            }
            events.levels(&[status.AudioStatus.dwAudioLevel.min(100) as f32 / 100.]);
            if start.elapsed() > Duration::from_secs(20)
                && transcript.complete.is_empty()
                && !transcript.pending
            {
                return Err(Fault::Silence);
            }
        }
        recognizer.SetRecoState(SPRST_INACTIVE).map_err(fault)?;
        recording.0 = None;
        let end = Instant::now();
        while !transcript.drain(&context, events.as_ref())?
            && end.elapsed() < Duration::from_secs(2)
        {
            if control.wait(Duration::ZERO) == Some(Stop::Interrupt) {
                return Ok(Utterance::default());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    // A provisional instruction must never reach the command router.
    if transcript.pending {
        Err(Fault::Recognizer)
    } else if transcript.complete.is_empty() {
        Err(Fault::Silence)
    } else {
        Ok(Utterance {
            words: transcript.complete,
            locale,
        })
    }
}

pub(super) fn speak(words: &str, language: Option<&str>, control: &Control) -> Result<(), Fault> {
    let _com = Com::enter().map_err(|_| Fault::Playback)?;
    // SAFETY: the voice and its token are released in this apartment. Never
    // interpret answer text as markup or a path.
    unsafe {
        let voice: ISpVoice =
            CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER).map_err(|_| Fault::Playback)?;
        if let Some((choice, _)) = token(SPCAT_VOICES, language) {
            let _ = voice.SetVoice(&choice);
        }
        if control.stopped() {
            return Ok(());
        }
        voice
            .Speak(
                &HSTRING::from(words),
                (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32,
                None,
            )
            .map_err(|_| Fault::Playback)?;
        let start = Instant::now();
        while control.wait(Duration::from_millis(30)).is_none()
            && start.elapsed() < Duration::from_secs(60)
        {
            let mut status = SPVOICESTATUS::default();
            voice
                .GetStatus(&mut status, std::ptr::null_mut())
                .map_err(|_| Fault::Playback)?;
            if status.dwRunningState == SPRS_DONE.0 as u32 {
                return Ok(());
            }
        }
        let _ = voice.Speak(PCWSTR::null(), SPF_PURGEBEFORESPEAK.0 as u32, None);
    }
    Ok(())
}
