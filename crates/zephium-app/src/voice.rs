//! Dictation engines for the Work bar and the cloud half of a take: which
//! engines can run, which one the person chose, and the upload with the keys
//! and session Work's models already hold. Nothing here logs audio or words.

use zephium_agentic::lead::{self, TranscriptionTarget};
use zephium_core::work::model::{WorkModelError, WorkModelProvider};

use crate::work_models;

/// Who turns speech into words.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum VoiceEngine {
    /// Apple's recognizer on this Mac.
    OnDevice,
    /// The signed-in account's hosted transcription.
    Zephium,
    /// The person's own OpenAI key.
    OpenAi,
    /// The person's own Groq key.
    Groq,
}

const ENGINE_KEY: &str = "voice.engine";
const LANGUAGE_KEY: &str = "voice.language";
/// Recording is unavailable while the product exposes Voice as a preview.
pub const RECORDING_ENABLED: bool = false;

/// Settings display order.
const CLOUD_ENGINES: [VoiceEngine; 3] =
    [VoiceEngine::Zephium, VoiceEngine::OpenAi, VoiceEngine::Groq];

impl VoiceEngine {
    fn id(self) -> &'static str {
        match self {
            Self::OnDevice => "on_device",
            Self::Zephium => "zephium",
            Self::OpenAi => "openai",
            Self::Groq => "groq",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        [Self::OnDevice, Self::Zephium, Self::OpenAi, Self::Groq]
            .into_iter()
            .find(|engine| engine.id() == id)
    }

    /// Whether the audio leaves this device.
    pub fn cloud(self) -> bool {
        self != Self::OnDevice
    }
}

/// The engine the person chose in Settings → AI, if any.
pub fn chosen() -> Option<VoiceEngine> {
    work_models::setting(ENGINE_KEY).and_then(|id| VoiceEngine::from_id(&id))
}

pub fn choose(engine: Option<VoiceEngine>) -> bool {
    work_models::store_setting(
        ENGINE_KEY.to_owned(),
        engine.map(VoiceEngine::id).unwrap_or_default().to_owned(),
    )
}

/// A BCP 47 tag such as `pl` or `en-GB`, or `None` for the system's.
fn valid_language(tag: &str) -> bool {
    (2..=35).contains(&tag.len())
        && tag.split('-').all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        && tag
            .bytes()
            .take_while(|b| *b != b'-')
            .all(|b| b.is_ascii_alphabetic())
}

/// The language the person chose for dictation; `None` follows the system.
pub fn language() -> Option<String> {
    work_models::setting(LANGUAGE_KEY).filter(|tag| valid_language(tag))
}

pub fn choose_language(tag: Option<&str>) -> bool {
    match tag {
        Some(tag) if !valid_language(tag) => false,
        tag => work_models::store_setting(LANGUAGE_KEY.to_owned(), tag.unwrap_or_default().into()),
    }
}

/// The cloud engines usable now, in display order.
pub async fn cloud_engines() -> Vec<VoiceEngine> {
    let mut usable = Vec::new();
    for engine in CLOUD_ENGINES {
        let ready = match engine {
            VoiceEngine::Zephium => work_models::hosted_transcriber().await.is_some(),
            VoiceEngine::OpenAi => work_models::key_usable(WorkModelProvider::OpenAi).await,
            VoiceEngine::Groq => work_models::key_usable(WorkModelProvider::Groq).await,
            VoiceEngine::OnDevice => false,
        };
        if ready {
            usable.push(engine);
        }
    }
    usable
}

/// An unset preference permits only local recognition.
pub fn effective(
    chosen: Option<VoiceEngine>,
    on_device: bool,
    cloud: &[VoiceEngine],
) -> Option<VoiceEngine> {
    match chosen.unwrap_or(VoiceEngine::OnDevice) {
        VoiceEngine::OnDevice => on_device.then_some(VoiceEngine::OnDevice),
        engine => cloud.contains(&engine).then_some(engine),
    }
}

/// Uploads one WAV take to `engine`. `language` is a hint; without it the
/// model detects the language.
pub async fn transcribe(
    engine: VoiceEngine,
    wav: &[u8],
    language: Option<&str>,
) -> Result<String, WorkModelError> {
    if !RECORDING_ENABLED || chosen() != Some(engine) {
        return Err(WorkModelError::BadRequest);
    }
    let provider = match engine {
        VoiceEngine::OnDevice => return Err(WorkModelError::BadRequest),
        VoiceEngine::Zephium => {
            let (session, transcriber) = work_models::hosted_transcriber()
                .await
                .ok_or(WorkModelError::MissingKey)?;
            let target = TranscriptionTarget::cloud(
                &session.base(),
                &transcriber.id,
                transcriber.max_request_bytes,
            )?;
            let credential = session.credential();
            // The take's usage settles server-side: the account refreshes and
            // checks the receipt however the take ended.
            let observer: lead::LeadCloudObserver = {
                let session = session.clone();
                std::sync::Arc::new(move |record| session.recorded(record))
            };
            let transcript = lead::transcribe_observed(
                &target,
                credential.as_ref(),
                wav,
                language,
                Some(&observer),
            )
            .await?;
            if let Some(id) = &transcript.request_id {
                session.sourced(id, &work_models::WorkCallSource::Voice);
            }
            return Ok(transcript.text);
        }
        VoiceEngine::OpenAi => WorkModelProvider::OpenAi,
        VoiceEngine::Groq => WorkModelProvider::Groq,
    };
    let target = TranscriptionTarget::direct(provider)?;
    let credential = work_models::key_credential(provider);
    let result = lead::transcribe(&target, credential.as_ref(), wav, language).await;
    if result == Err(WorkModelError::Unauthorized) {
        work_models::key_refused(provider);
    }
    result.map(|transcript| transcript.text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use VoiceEngine::*;

    #[test]
    fn local_or_unset_never_admits_cloud() {
        assert_eq!(effective(None, true, &[Zephium, OpenAi]), Some(OnDevice));
        assert_eq!(effective(Some(OnDevice), true, &[OpenAi]), Some(OnDevice));
        assert_eq!(effective(None, false, &[OpenAi, Zephium]), None);
        assert_eq!(effective(Some(OnDevice), false, &[Groq]), None);
        assert_eq!(effective(None, false, &[]), None);
    }

    #[test]
    fn a_chosen_cloud_engine_wins_while_it_is_usable() {
        assert_eq!(effective(Some(Groq), true, &[OpenAi, Groq]), Some(Groq));
        assert_eq!(effective(Some(Groq), true, &[OpenAi]), None);
        assert_eq!(effective(Some(Zephium), false, &[OpenAi]), None);
    }

    #[tokio::test]
    async fn preview_refuses_audio_before_resolving_any_credential() {
        for engine in [OnDevice, Zephium, OpenAi, Groq] {
            assert_eq!(
                transcribe(engine, b"fixture", None).await,
                Err(WorkModelError::BadRequest)
            );
        }
    }

    #[test]
    fn engine_ids_round_trip_and_unknown_ones_read_as_unset() {
        for engine in [OnDevice, Zephium, OpenAi, Groq] {
            assert_eq!(VoiceEngine::from_id(engine.id()), Some(engine));
        }
        assert_eq!(VoiceEngine::from_id("whisper"), None);
        assert!(!OnDevice.cloud() && Zephium.cloud());
    }

    #[test]
    fn only_plain_language_tags_are_kept() {
        for tag in ["pl", "en-GB", "zh-Hant-TW", "es-419"] {
            assert!(valid_language(tag), "{tag}");
        }
        for tag in [
            "",
            "p",
            "en_GB",
            "en-",
            "419",
            "x".repeat(40).as_str(),
            "pl;rm",
        ] {
            assert!(!valid_language(tag), "{tag}");
        }
    }
}
