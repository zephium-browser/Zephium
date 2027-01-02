//! A compatible endpoint and its key travel as a single profile-bound vault item.
//! Neither editing the settings database nor switching profiles can redirect a key.
use std::sync::Arc;
use zephium_agentic::lead::{
    detect_local_servers, LeadClient, LeadSecret, LeadStaticCredential, LeadTarget, LocalServerKind,
};
use zephium_core::{ids::ProfileId, navigation::is_loopback, work::model::*};
use zephium_credentials as vault;
use zephium_product::workspace::LeadModel;
use zeroize::Zeroizing;

pub const OWN: &str = ":own";
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Connection {
    base: String,
    model: String,
    key: Zeroizing<String>,
}
impl Connection {
    pub fn new(base: String, model: String, key: String) -> Result<Self, &'static str> {
        let value = Self {
            base,
            model,
            key: Zeroizing::new(key),
        };
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> Result<LeadTarget, &'static str> {
        let bad = "Write an address that starts with https:// and ends in /v1. For a server on this computer, http:// works too.";
        let url = url::Url::parse(&self.base).map_err(|_| bad)?;
        let here = is_loopback(&url);
        let keyed = !self.key.is_empty();
        if self.base.len() > 512
            || self.base.trim_end_matches('/') != url.as_str().trim_end_matches('/')
            || keyed && self.base.contains(self.key.as_str())
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.scheme() != "https" && !(here && url.scheme() == "http")
            || url.path().trim_end_matches('/') != "/v1"
        {
            return Err(bad);
        }
        if self.model.is_empty()
            || keyed && self.model.contains(self.key.as_str())
            || self.model.len() > 160
            || !self
                .model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:/".contains(&b))
            || zephium_agents::contains_recognized_secret(&self.model)
        {
            return Err("Write the model’s name the way the service writes it.");
        }
        if !keyed && !here {
            return Err("Add the key of this service.");
        }
        self.secret()
            .map_err(|_| "This key can’t be right. Copy it once more.")?;
        LeadTarget::compatible(&self.base).map_err(|_| bad)
    }
    /// A server on this computer mostly asks for no key, but the way there
    /// carries one, so it gets a word that opens nothing.
    fn secret(&self) -> Result<LeadSecret, WorkModelError> {
        LeadSecret::new(if self.key.is_empty() {
            "none".into()
        } else {
            self.key.to_string()
        })
    }
    fn label(&self) -> String {
        format!("{} · {}", self.model, self.base)
    }
    fn client(self) -> Result<LeadModel, WorkModelError> {
        let target = self.validate().map_err(|_| WorkModelError::BadRequest)?;
        let credential = Arc::new(LeadStaticCredential::new(self.secret()?));
        let entry = WorkModelEntry {
            id: OWN.into(),
            display_name: self.model.clone(),
            recommended: false,
            model: WorkModelRef {
                provider: WorkModelProvider::Compatible,
                wire: target.wire(),
                model: self.model,
            },
            roles: vec![WorkModelRole::Lead],
            context_window: 32768,
            max_output: 2048,
            supports: WorkModelSupports {
                tools: true,
                vision: false,
                prompt_cache: false,
                reasoning: false,
                native_search: false,
            },
            price: None,
        };
        Ok(LeadModel {
            entry,
            client: Arc::new(LeadClient::new(target, credential, None)),
            page: None,
            same_house: false,
        })
    }
}
/// A model server found running on this computer.
pub struct Here {
    pub name: &'static str,
    pub base: &'static str,
    pub models: Vec<String>,
}
/// Asks the two usual places on this computer, and nowhere else. What a server
/// calls its models is kept only where it could be saved as it stands.
pub(crate) async fn here() -> Vec<Here> {
    let fits = |base: &str, model: &String| {
        Connection::new(base.into(), model.clone(), String::new()).is_ok()
    };
    let found = detect_local_servers().await.into_iter().map(|server| Here {
        name: match server.kind {
            LocalServerKind::Ollama => "Ollama",
            LocalServerKind::LmStudio => "LM Studio",
        },
        base: server.base,
        models: server
            .models
            .into_iter()
            .filter(|model| fits(server.base, model))
            .take(40)
            .collect(),
    });
    found.filter(|server| !server.models.is_empty()).collect()
}
pub enum Edit {
    Read,
    Save(Connection),
    Remove,
}
fn service(profile: ProfileId) -> String {
    format!("app.zephium.answer|{profile}")
}
const ACCOUNT: &str = "answer";
const FAILED: &str = "Couldn’t access the saved connection.";
fn load(profile: ProfileId) -> Result<Option<Connection>, &'static str> {
    let _guard = vault::turn().map_err(|_| FAILED)?;
    let bytes = match vault::read_password(vault::running_identity(), &service(profile), ACCOUNT) {
        Ok(bytes) => bytes,
        Err(vault::VaultError::Missing) => return Ok(None),
        Err(_) => return Err(FAILED),
    };
    let value: Connection = serde_json::from_slice(&bytes).map_err(|_| FAILED)?;
    value.validate()?;
    Ok(Some(value))
}
/// Where it answers from, its key and its model, to ask it whether it does.
pub(super) fn whole(profile: ProfileId) -> Result<(LeadTarget, LeadSecret, String), &'static str> {
    let own = load(profile)?.ok_or("No model is connected.")?;
    let secret = own.secret().map_err(|_| FAILED)?;
    Ok((own.validate()?, secret, own.model))
}
pub(crate) fn edit(profile: ProfileId, edit: Edit) -> Result<Option<String>, &'static str> {
    if cfg!(test) || vault::running_identity().is_none() {
        return Err(FAILED);
    }
    let service = service(profile);
    match edit {
        Edit::Read => Ok(load(profile)?.map(|v| v.label())),
        Edit::Save(v) => {
            v.validate()?;
            let bytes = Zeroizing::new(serde_json::to_vec(&v).map_err(|_| FAILED)?);
            let _guard = vault::turn().map_err(|_| FAILED)?;
            vault::write_password(&service, ACCOUNT, &bytes).map_err(|_| FAILED)?;
            Ok(Some(v.label()))
        }
        Edit::Remove => {
            let _guard = vault::turn().map_err(|_| FAILED)?;
            match vault::delete_password(&service, ACCOUNT) {
                Ok(()) | Err(vault::VaultError::Missing) => Ok(None),
                Err(_) => Err(FAILED),
            }
        }
    }
}
pub(crate) async fn own(profile: ProfileId) -> Result<LeadModel, WorkModelError> {
    if cfg!(test) || vault::running_identity().is_none() {
        return Err(WorkModelError::MissingKey);
    }
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::task::spawn_blocking(move || {
            load(profile)
                .ok()
                .flatten()
                .ok_or(WorkModelError::MissingKey)?
                .client()
        }),
    )
    .await
    .map_err(|_| WorkModelError::MissingKey)?
    .map_err(|_| WorkModelError::MissingKey)?
}
pub(crate) struct Thinking(pub LeadClient, pub Option<WorkModelReasoning>);
impl WorkModelClient for Thinking {
    fn call<'a>(
        &'a self,
        mut request: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        if request.reasoning.is_some() && self.1.is_some() {
            request.reasoning = self.1;
        }
        self.0.call(request, events)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_key_cannot_be_placed_in_the_address() {
        for base in [
            "http://example.org/v1",
            "https://key@example.org/v1",
            "https://example.org/v1?key=a",
            "https://example.org/v1/secret",
        ] {
            assert!(Connection::new(base.into(), "chat".into(), "sample".into()).is_err());
        }
    }
    #[test]
    fn plain_http_and_no_key_are_for_this_computer_only() {
        let to = |base: &str, key: &str| Connection::new(base.into(), "chat".into(), key.into());
        for here in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:1234/v1",
            "http://[::1]:8080/v1/",
            "http://models.localhost/v1",
        ] {
            assert!(to(here, "").is_ok(), "{here}");
            assert!(to(here, "sample").is_ok(), "{here}");
        }
        for elsewhere in [
            "http://192.168.1.2/v1",
            "http://example.org/v1",
            "http://localhost.example.org/v1",
            "http://localhost@example.org/v1",
        ] {
            assert!(to(elsewhere, "").is_err(), "{elsewhere}");
            assert!(to(elsewhere, "sample").is_err(), "{elsewhere}");
        }
        assert!(to("https://example.org/v1", "").is_err());
        assert!(to("https://example.org/v1", "sample").is_ok());
    }
}
