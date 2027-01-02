//! The services a person has a key of their own for. Each key is one item in
//! the system's vault, bound to the profile, and goes only to its service.
use super::provider::Thinking;
use std::sync::{Arc, Mutex};
use zephium_agentic::lead::{
    check_key, list_models, models, LeadClient, LeadKeyCheck, LeadSecret, LeadStaticCredential,
    LeadTarget,
};
use zephium_core::{ids::ProfileId, work::model::*};
use zephium_credentials as vault;
use zephium_product::workspace::LeadModel;
use zeroize::Zeroizing;

/// Those one can have a key for, in the order they are listed.
pub const SERVICES: [WorkModelProvider; 9] = [
    WorkModelProvider::Anthropic,
    WorkModelProvider::OpenAi,
    WorkModelProvider::Google,
    WorkModelProvider::XAi,
    WorkModelProvider::Mistral,
    WorkModelProvider::DeepSeek,
    WorkModelProvider::OpenRouter,
    WorkModelProvider::Groq,
    WorkModelProvider::Cerebras,
];
/// What a model answered with one's own key is called among the settings.
const MARK: &str = ":own/";
const FAILED: &str = "Couldn’t open the saved key.";

/// A model of one of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// As it is kept as the answering model.
    pub id: String,
    pub name: String,
    pub recommended: bool,
}
pub enum Ask {
    /// Which of them have a key.
    Look,
    /// Keeps a key once its service took it.
    Keep(WorkModelProvider, String),
    Remove(WorkModelProvider),
    /// Whether the key is still taken, and for which models.
    Test(WorkModelProvider),
    /// The same of the connection that is written out whole.
    TestOwn,
}
pub enum Reply {
    Held(Vec<WorkModelProvider>),
    Offers(WorkModelProvider, Vec<Offer>),
    Works,
}

/// Where a key of this service is made.
pub fn key_page(of: WorkModelProvider) -> Option<&'static str> {
    Some(match of {
        WorkModelProvider::Anthropic => "https://platform.claude.com/settings/keys",
        WorkModelProvider::OpenAi => "https://platform.openai.com/api-keys",
        WorkModelProvider::Google => "https://aistudio.google.com/apikey",
        WorkModelProvider::DeepSeek => "https://platform.deepseek.com/api_keys",
        WorkModelProvider::OpenRouter => "https://openrouter.ai/settings/keys",
        WorkModelProvider::XAi => "https://console.x.ai",
        WorkModelProvider::Mistral => "https://console.mistral.ai/api-keys",
        WorkModelProvider::Groq => "https://console.groq.com/keys",
        WorkModelProvider::Cerebras => "https://cloud.cerebras.ai",
        WorkModelProvider::Compatible | WorkModelProvider::Cloud => return None,
    })
}

/// Whose model this is and what it is called, when it answers with a key of
/// one's own.
pub fn named(id: &str) -> Option<(WorkModelProvider, String)> {
    let (maker, model) = parts(id)?;
    let known = models::builtin().into_iter().find(|entry| {
        let of = &entry.model;
        of.provider == maker && of.model == model
    });
    Some((maker, known.map_or(model.to_owned(), |e| e.display_name)))
}
/// Who answers. Where keys are off none can be read, so a model that needs one
/// stays chosen and the usual one answers.
pub fn answering(chosen: String) -> String {
    let own = chosen == super::provider::OWN || named(&chosen).is_some();
    match own && !crate::launch::keeps_secrets() {
        true => String::new(),
        false => chosen,
    }
}
fn parts(id: &str) -> Option<(WorkModelProvider, &str)> {
    let (slug, model) = id.strip_prefix(MARK)?.split_once('/')?;
    let maker = models::provider_from_slug(slug).filter(|of| SERVICES.contains(of))?;
    (!model.is_empty()).then_some((maker, model))
}

fn offers(entries: Vec<WorkModelEntry>) -> Vec<Offer> {
    let known = models::builtin();
    let mut all: Vec<_> = entries
        .into_iter()
        .filter(|entry| entry.supports.tools && entry.roles.contains(&WorkModelRole::Lead))
        .map(|entry| {
            let at = known.iter().position(|known| known.id == entry.id);
            let own = at.map(|at| &known[at]);
            let offer = Offer {
                id: format!("{MARK}{}", entry.id),
                name: own.map_or(entry.display_name, |own| own.display_name.clone()),
                recommended: own.is_some_and(|own| own.recommended),
            };
            (at.unwrap_or(usize::MAX), offer)
        })
        // What can't be kept among the settings isn't offered.
        .filter(|(_, offer)| {
            offer.id.len() <= 160 && offer.id.bytes().all(|b| b.is_ascii_graphic())
        })
        .collect();
    // The ones that are known here come first, in their own order.
    all.sort_by_key(|(at, _)| *at);
    all.into_iter().map(|(_, offer)| offer).collect()
}

/// Those of its models that are known here, without asking the service.
pub fn known(of: WorkModelProvider) -> Vec<Offer> {
    let all = models::builtin().into_iter();
    offers(all.filter(|entry| entry.model.provider == of).collect())
}

/// How thorough this one can be told to be.
pub fn levels(id: &str) -> Vec<WorkModelReasoning> {
    parts(id).map_or_else(Vec::new, |(of, model)| models::efforts(of, model))
}

/// The service carries whose key it is: Windows knows an item by that alone.
fn item(profile: ProfileId, of: WorkModelProvider) -> (String, &'static str) {
    let slug = models::provider_slug(of);
    (format!("app.zephium.answer-key.{slug}|{profile}"), "answer")
}
fn open() -> bool {
    !cfg!(test) && vault::running_identity().is_some()
}
fn read(profile: ProfileId, of: WorkModelProvider) -> Result<Option<LeadSecret>, &'static str> {
    let _guard = vault::turn().map_err(|_| FAILED)?;
    let (service, account) = item(profile, of);
    match vault::read_password(vault::running_identity(), &service, account) {
        Ok(bytes) => {
            let text = std::str::from_utf8(&bytes).map_err(|_| FAILED)?;
            LeadSecret::new(text.to_owned())
                .map(Some)
                .map_err(|_| FAILED)
        }
        Err(vault::VaultError::Missing) => Ok(None),
        Err(_) => Err(FAILED),
    }
}
fn held(profile: ProfileId) -> Result<Vec<WorkModelProvider>, &'static str> {
    let _guard = vault::turn().map_err(|_| FAILED)?;
    let mut held = Vec::new();
    for of in SERVICES {
        let (service, account) = item(profile, of);
        let there = vault::password_present(vault::running_identity(), &service, account);
        if there.map_err(|_| FAILED)? {
            held.push(of);
        }
    }
    Ok(held)
}
fn write(profile: ProfileId, of: WorkModelProvider, key: &str) -> Result<(), &'static str> {
    let _guard = vault::turn().map_err(|_| FAILED)?;
    let (service, account) = item(profile, of);
    vault::write_password(&service, account, key.as_bytes()).map_err(|_| "Couldn’t save the key.")
}
fn remove(profile: ProfileId, of: WorkModelProvider) -> Result<(), &'static str> {
    let _guard = vault::turn().map_err(|_| FAILED)?;
    let (service, account) = item(profile, of);
    match vault::delete_password(&service, account) {
        Ok(()) | Err(vault::VaultError::Missing) => Ok(()),
        Err(_) => Err("Couldn’t remove the key."),
    }
}
/// All of a profile that goes.
pub(crate) fn forget(profile: ProfileId) -> Result<(), &'static str> {
    if !open() {
        return Err(FAILED);
    }
    SERVICES.into_iter().try_for_each(|of| remove(profile, of))
}

/// What the service says of a key, in plain words.
fn said(check: LeadKeyCheck) -> Result<Vec<WorkModelEntry>, &'static str> {
    Err(match check {
        LeadKeyCheck::Valid(entries) => return Ok(entries),
        LeadKeyCheck::Invalid => "This key was refused. Copy it once more.",
        LeadKeyCheck::Unreachable => "The service can’t be reached. Try again.",
        LeadKeyCheck::Billing => "The key is right, but its account has no credit left.",
        LeadKeyCheck::RateLimited => "The service wants a pause. Try again in a minute.",
        LeadKeyCheck::ProviderDown => "The service is down right now. Try again later.",
        LeadKeyCheck::Failed => "The service answered with something unexpected.",
    })
}
async fn checked(
    of: WorkModelProvider,
    secret: &LeadSecret,
) -> Result<Vec<WorkModelEntry>, &'static str> {
    let target = LeadTarget::direct(of).map_err(|_| FAILED)?;
    let entries = said(check_key(&target, secret).await)?;
    // One of them only says that the key is right.
    if !entries.is_empty() {
        return Ok(entries);
    }
    let listed = list_models(&target, secret).await;
    listed.map_err(|_| "The key is right, but its models couldn’t be read.")
}
async fn aside<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
) -> Result<T, &'static str> {
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|_| FAILED)?
}

pub(crate) async fn ask(profile: ProfileId, ask: Ask) -> Result<Reply, &'static str> {
    if !open() {
        return Err(FAILED);
    }
    match ask {
        Ask::Look => aside(move || held(profile)).await.map(Reply::Held),
        Ask::Keep(of, key) => {
            const BAD: &str = "This key can’t be right. Copy it once more.";
            let key = Zeroizing::new(key);
            let secret = LeadSecret::new(key.to_string()).map_err(|_| BAD)?;
            let entries = checked(of, &secret).await?;
            aside(move || write(profile, of, key.trim())).await?;
            seen(of, &entries);
            Ok(Reply::Offers(of, offers(entries)))
        }
        Ask::Remove(of) => aside(move || {
            remove(profile, of)?;
            held(profile)
        })
        .await
        .map(Reply::Held),
        Ask::Test(of) => {
            let secret = aside(move || read(profile, of)).await?;
            let secret = secret.ok_or("There is no key for this service.")?;
            let entries = checked(of, &secret).await?;
            seen(of, &entries);
            Ok(Reply::Offers(of, offers(entries)))
        }
        Ask::TestOwn => {
            let (target, secret, model) = aside(move || super::provider::whole(profile)).await?;
            let entries = said(check_key(&target, &secret).await)?;
            let there = entries.is_empty() || entries.iter().any(|e| e.model.model == model);
            match there {
                true => Ok(Reply::Works),
                false => Err("It answers, but has no model of this name."),
            }
        }
    }
}

/// What the services said of their models, until the app is closed. Only what
/// they can is kept, never a key.
static SEEN: Mutex<Vec<WorkModelEntry>> = Mutex::new(Vec::new());
fn seen(of: WorkModelProvider, entries: &[WorkModelEntry]) {
    if let Ok(mut kept) = SEEN.lock() {
        kept.retain(|entry| entry.model.provider != of);
        kept.extend_from_slice(entries);
    }
}

/// The model of this name, ready to answer with the person's key.
pub(crate) async fn answers(
    profile: ProfileId,
    id: &str,
    effort: Option<WorkModelReasoning>,
    proxy: reqwest::Proxy,
) -> Result<LeadModel, WorkModelError> {
    let (of, model) = parts(id).ok_or(WorkModelError::BadRequest)?;
    if !open() {
        return Err(WorkModelError::MissingKey);
    }
    let secret = aside(move || read(profile, of)).await;
    let secret = secret.ok().flatten().ok_or(WorkModelError::MissingKey)?;
    let target = LeadTarget::direct(of)?;
    let same = |entry: &WorkModelEntry| entry.model.provider == of && entry.model.model == model;
    let kept = || SEEN.lock().ok()?.iter().find(|entry| same(entry)).cloned();
    let known = models::builtin().into_iter().find(same).or_else(kept);
    let entry = match known {
        Some(entry) => entry,
        None => {
            let entries = list_models(&target, &secret).await?;
            seen(of, &entries);
            entries
                .into_iter()
                .find(same)
                .ok_or(WorkModelError::BadRequest)?
        }
    };
    let effort = effort.and_then(|asked| {
        let mut can = models::efforts(of, model).into_iter();
        can.rfind(|can| *can as u8 <= asked as u8)
    });
    let credential = Arc::new(LeadStaticCredential::new(secret));
    let client = LeadClient::new(target, credential, entry.price.clone()).through(proxy);
    Ok(LeadModel {
        entry,
        client: Arc::new(Thinking(client, effort)),
        page: None,
        same_house: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_kept_by_its_service_and_name() {
        let all = offers(models::builtin());
        assert!(!all.is_empty());
        for offer in &all {
            let (maker, name) = named(&offer.id).unwrap();
            assert!(SERVICES.contains(&maker) && name == offer.name, "{offer:?}");
            assert!(known(maker).contains(offer));
        }
        assert_eq!(
            named(":own/openrouter/some/model"),
            Some((WorkModelProvider::OpenRouter, "some/model".into()))
        );
        for other in [
            ":own",
            "anthropic/x",
            ":own/zephium/x",
            ":own/openai/",
            ":own/nobody/x",
        ] {
            assert_eq!(named(other), None, "{other}");
        }
    }

    #[test]
    fn every_service_can_be_asked_and_says_where_its_keys_are() {
        for of in SERVICES {
            assert!(LeadTarget::direct(of).is_ok());
            let page = url::Url::parse(key_page(of).unwrap()).unwrap();
            assert_eq!(page.scheme(), "https");
        }
    }
}
