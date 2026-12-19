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
pub(super) fn development(partition: Partition) -> Option<&'static str> {
    if !cfg!(debug_assertions) {
        return None;
    }
    local_origin(partition, &std::env::var("ZEPHIUM_MODEL_ORIGIN").ok()?)
}

fn local_origin(partition: Partition, address: &str) -> Option<&'static str> {
    const LOCAL: &str = "http://127.0.0.1:8787";
    (matches!(partition, Partition::Ephemeral(_))
        && address.strip_suffix('/').unwrap_or(address) == LOCAL)
        .then_some(LOCAL)
}

impl Runs {
    pub(super) async fn model(&self) -> std::result::Result<LeadModel, StartError> {
        let mut account = None;
        let (origin, credential): (String, Arc<dyn LeadCredential>) = if let Some(local) =
            development(self.partition)
        {
            let session = LeadSecret::new(ResourceId::generate().to_string())?;
            (local.into(), Arc::new(LeadStaticCredential::new(session)))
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
        let catalog = tokio::time::timeout(
            Duration::from_secs(20),
            lead::fetch_cloud_catalog(&origin, &secret),
        )
        .await
        .map_err(|_| WorkModelError::Network)??;
        let defaults = catalog.defaults.unwrap_or_default();
        let account = account.map(Arc::new);
        let resolve = |role,
                       default: Option<String>|
         -> std::result::Result<LeadModel, StartError> {
            let row = catalog
                .models
                .iter()
                .filter(|r| r.available && r.entry.supports.tools && r.entry.roles.contains(&role))
                .max_by_key(|r| (Some(&r.entry.id) == default.as_ref(), r.entry.recommended))
                .ok_or(StartError::NotSetUp)?;
            let target = LeadTarget::cloud(&origin, row.upstream)?;
            if target.wire() != row.entry.model.wire {
                return Err(WorkModelError::Protocol.into());
            }
            let mut client = LeadClient::new(target, credential.clone(), row.entry.price.clone())
                .with_call_limits(row.idle_timeout_ms, row.max_duration_ms);
            if let Some(max) = row.max_request_bytes {
                client = client.with_request_limit(max)
            }
            if let Some(limit) = row.max_search_calls {
                client = client.with_search_limit(limit)
            }
            if let Some(session) = account.clone() {
                client = client.with_cloud_observer(Arc::new(move |r| session.recorded(r)))
            }
            Ok(LeadModel {
                entry: row.entry.clone(),
                client: Arc::new(client),
                page: None,
            })
        };
        let mut lead = resolve(WorkModelRole::Lead, defaults.lead)?;
        if let Ok(page) = resolve(WorkModelRole::Page, defaults.page)
            && page.entry.id != lead.entry.id
        {
            lead.page = Some(Arc::new(page));
        }
        Ok(lead)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_temporary_profile_can_use_the_exact_loopback_origin() {
        let local = "http://127.0.0.1:8787";
        let temporary = Partition::Ephemeral(1.into());
        assert_eq!(local_origin(temporary, local), Some(local));
        assert_eq!(local_origin(temporary, &format!("{local}/")), Some(local));
        assert_eq!(local_origin(Partition::Persistent(1.into()), local), None);
        for address in [
            "http://127.0.0.1:8787@elsewhere.example",
            "http://127.0.0.1:8787/v1",
            "http://127.0.0.1:8788",
            "https://elsewhere.example",
        ] {
            assert_eq!(local_origin(temporary, address), None);
        }
    }
}
