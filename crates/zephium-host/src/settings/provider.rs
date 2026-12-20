//! A compatible endpoint and its key travel as a single profile-bound vault item.
//! Neither editing the settings database nor switching profiles can redirect a key.
use std::sync::Arc;
use zephium_agentic::lead::{LeadClient, LeadSecret, LeadStaticCredential, LeadTarget};
use zephium_core::{ids::ProfileId, work::model::*};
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
        let bad = "Use an HTTPS address ending in /v1 and a model ID.";
        let url = url::Url::parse(&self.base).map_err(|_| bad)?;
        if self.base.len() > 512
            || self.base.trim_end_matches('/') != url.as_str().trim_end_matches('/')
            || self.base.contains(self.key.as_str())
            || self.model.contains(self.key.as_str())
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.scheme() != "https"
            || url.path().trim_end_matches('/') != "/v1"
            || self.model.is_empty()
            || self.model.len() > 160
            || !self
                .model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:/".contains(&b))
            || zephium_agents::contains_recognized_secret(&self.model)
        {
            return Err(bad);
        }
        LeadSecret::new(self.key.to_string()).map_err(|_| "Check the key.")?;
        LeadTarget::compatible(&self.base).map_err(|_| bad)
    }
    fn label(&self) -> String {
        format!("{} · {}", self.model, self.base)
    }
    fn client(self) -> Result<LeadModel, WorkModelError> {
        let target = self.validate().map_err(|_| WorkModelError::BadRequest)?;
        let credential = Arc::new(LeadStaticCredential::new(LeadSecret::new(
            self.key.to_string(),
        )?));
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
        })
    }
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
}
