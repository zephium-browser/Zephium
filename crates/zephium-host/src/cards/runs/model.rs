use super::*;
use zephium_agentic::lead::{
    self, LeadClient, LeadCredential, LeadSecret, LeadStaticCredential, LeadTarget,
};
use zephium_core::work::model::{WorkModelError, WorkModelProvider, WorkModelRole};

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

pub(crate) fn local_service() -> Option<&'static str> {
    if !cfg!(debug_assertions) {
        return None;
    }
    local_address(&std::env::var("ZEPHIUM_MODEL_ORIGIN").ok()?)
}

fn local_origin(partition: Partition, address: &str) -> Option<&'static str> {
    if !matches!(partition, Partition::Ephemeral(_)) {
        return None;
    }
    local_address(address)
}
fn local_address(address: &str) -> Option<&'static str> {
    const LOCAL: &str = "http://127.0.0.1:8787";
    (address.strip_suffix('/').unwrap_or(address) == LOCAL).then_some(LOCAL)
}

impl Runs {
    pub(super) async fn model(&self) -> std::result::Result<LeadModel, StartError> {
        use crate::settings::{provider, services};
        use zephium_core::{
            preferences::{Preference as P, PreferenceValue as V},
            work::model::WorkModelReasoning as Effort,
        };
        let settings = self.jobs.settings.borrow().value.clone();
        let V::Text(chosen) = settings.value(P::AnswerModel) else {
            return Err(StartError::NotSetUp);
        };
        if chosen == provider::OWN {
            if matches!(self.partition, Partition::Ephemeral(_)) {
                return Err(StartError::NotSetUp);
            }
            return Ok(provider::own(self.scope.profile).await?);
        }
        let own = services::named(&chosen).is_some();
        if own && matches!(self.partition, Partition::Ephemeral(_)) {
            return Err(StartError::NotSetUp);
        }
        let effort = match settings.value(P::Thinking) {
            V::Text(s) => match s.as_str() {
                "low" => Some(Effort::Low),
                "medium" => Some(Effort::Medium),
                "high" => Some(Effort::High),
                "xhigh" => Some(Effort::XHigh),
                "max" => Some(Effort::Max),
                _ => None,
            },
            _ => None,
        };
        if own {
            let proxy = self.search.routes.proxy();
            let model = services::answers(self.scope.profile, &chosen, effort, proxy);
            return Ok(model.await?);
        }
        #[cfg(debug_assertions)]
        if development(self.partition).is_some()
            && let Some(said) = replay::said()
        {
            return Ok(said);
        }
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
                .ok_or(StartError::SignIn)?;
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
        .map_err(|_| WorkModelError::Network)?;
        // The catalog uses the same refusal for an expired session and an
        // account that lacks access. Only the former needs a new sign-in.
        if matches!(catalog, Err(WorkModelError::Unauthorized))
            && let Some(hosted) = &account
            && matches!(
                hosted.0.refresh(true).await,
                Err(zephium_account::AccountError::SignedOut)
            )
        {
            return Err(StartError::SignIn);
        }
        let catalog = catalog?;
        let defaults = catalog.defaults.unwrap_or_default();
        let account = account.map(Arc::new);
        let resolve = |role,
                       default: Option<String>|
         -> std::result::Result<(LeadModel, WorkModelProvider), StartError> {
            let row = catalog
                .models
                .iter()
                .filter(|r| {
                    (role != WorkModelRole::Lead || chosen.is_empty() || r.entry.id == chosen)
                        && r.available
                        && r.entry.supports.tools
                        && r.entry.roles.contains(&role)
                })
                .max_by_key(|r| (Some(&r.entry.id) == default.as_ref(), r.entry.recommended))
                .ok_or(StartError::NotSetUp)?;
            let target = LeadTarget::cloud(&origin, row.upstream)?;
            if target.wire() != row.entry.model.wire {
                return Err(WorkModelError::Protocol.into());
            }
            let mut client = LeadClient::new(target, credential.clone(), row.entry.price.clone())
                .through(self.search.routes.proxy())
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
            let model = LeadModel {
                entry: row.entry.clone(),
                client: Arc::new(provider::Thinking(
                    client,
                    // As hard as it was asked to, or as it can.
                    effort.and_then(|asked| {
                        lead::models::efforts(row.upstream, &row.entry.model.model)
                            .into_iter()
                            .rfind(|can| *can as u8 <= asked as u8)
                    }),
                )),
                page: None,
                same_house: false,
            };
            Ok((model, row.upstream))
        };
        let lead = resolve(WorkModelRole::Lead, defaults.lead)?;
        // A model they chose answers everything itself.
        let page = match chosen.is_empty() {
            true => resolve(WorkModelRole::Page, defaults.page).ok(),
            false => None,
        };
        Ok(together(lead, page))
    }
}

/// The two that share a run. Both are from one catalogue, behind one address
/// and with one key, so what is left to know is who runs them. One that only
/// passes on to others doesn't say who does.
fn together(
    (mut lead, house): (LeadModel, WorkModelProvider),
    page: Option<(LeadModel, WorkModelProvider)>,
) -> LeadModel {
    use WorkModelProvider as P;
    let page = page.filter(|(page, _)| page.entry.id != lead.entry.id);
    if let Some((page, its)) = page {
        let is_known = !matches!(house, P::OpenRouter | P::Compatible | P::Cloud);
        lead.same_house = is_known && house == its;
        lead.page = Some(Arc::new(page));
    }
    lead
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_house_is_one_provider_that_is_known() {
        use WorkModelProvider as P;
        let model = |id: &str| {
            let mut model = replay::any();
            model.entry.id = id.into();
            model
        };
        let same = |lead, page| {
            let both = together((model("quick"), lead), Some((model("strong"), page)));
            assert!(both.page.is_some());
            both.same_house
        };
        assert!(same(P::OpenAi, P::OpenAi));
        assert!(!same(P::OpenAi, P::Anthropic));
        // These pass on to somebody they don't name.
        for through in [P::OpenRouter, P::Compatible, P::Cloud] {
            assert!(!same(through, through));
        }
        // One that they chose is alone, and so is one that is both.
        let alone = together((model("quick"), P::OpenAi), None);
        assert!(alone.page.is_none() && !alone.same_house);
        let twice = Some((model("quick"), P::OpenAi));
        assert!(together((model("quick"), P::OpenAi), twice).page.is_none());
    }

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
