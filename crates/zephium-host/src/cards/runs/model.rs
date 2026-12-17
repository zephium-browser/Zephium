use super::*;
use zephium_agentic::lead::{
    self, LeadClient, LeadCredential, LeadSecret, LeadStaticCredential, LeadTarget,
};
use zephium_core::work::model::{WorkModelError, WorkModelRole};

impl From<WorkModelError> for StartError {
    fn from(error: WorkModelError) -> Self {
        Self::Run(Error::Model(error))
    }
}
impl Runs {
    pub(super) async fn model(&self) -> std::result::Result<LeadModel, StartError> {
        let mut account = None;
        let (origin, credential): (String, Arc<dyn LeadCredential>) = if let Ok(address) =
            std::env::var("ZEPHIUM_MODEL_ORIGIN")
        {
            let origin = url::Url::parse(&address).map_err(|_| WorkModelError::BadRequest)?;
            if origin.origin().ascii_serialization() != address.trim_end_matches('/')
                || !(origin.scheme() == "https"
                    || (origin.scheme() == "http"
                        && matches!(origin.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
            {
                return Err(WorkModelError::BadRequest.into());
            }
            // An anonymous session identifier, never the person's account bearer.
            let session = LeadSecret::new(ResourceId::generate().to_string())?;
            (address, Arc::new(LeadStaticCredential::new(session)))
        } else {
            if matches!(self.partition, Partition::Ephemeral(_)) {
                return Err(StartError::NotSetUp);
            }
            let store = self.store.clone();
            let session = tokio::task::spawn_blocking(move || crate::account::card_session(&store))
                .await
                .map_err(|_| Error::Unavailable)?
                .ok_or(StartError::NotSetUp)?;
            let target = (session.base(), session.credential());
            account = Some(session);
            target
        };
        let secret = credential.secret().await?;
        let catalog = lead::fetch_cloud_catalog(&origin, &secret).await?;
        let default = catalog.defaults.and_then(|d| d.lead);
        let row = catalog
            .models
            .into_iter()
            .filter(|r| {
                r.available
                    && r.entry.supports.tools
                    && r.entry.roles.contains(&WorkModelRole::Lead)
            })
            .max_by_key(|r| (Some(&r.entry.id) == default.as_ref(), r.entry.recommended))
            .ok_or(StartError::NotSetUp)?;
        let target = LeadTarget::cloud(&origin, row.upstream)?;
        if target.wire() != row.entry.model.wire {
            return Err(WorkModelError::Protocol.into());
        }
        let mut client = LeadClient::new(target, credential, row.entry.price.clone())
            .with_call_limits(row.idle_timeout_ms, row.max_duration_ms);
        if let Some(max) = row.max_request_bytes {
            client = client.with_request_limit(max)
        }
        if let Some(limit) = row.max_search_calls {
            client = client.with_search_limit(limit)
        }
        if let Some(session) = account {
            client = client.with_cloud_observer(Arc::new(move |r| session.recorded(r)))
        }
        Ok(LeadModel {
            entry: row.entry,
            client: Arc::new(client),
        })
    }
}
