use super::*;
use serde::{Deserialize, Serialize};

const KEY: &str = "profile.external_links";
const LIMIT: usize = 256;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LinkSource {
    Site(String),
    App { bundle: String, name: String },
}

impl LinkSource {
    pub fn site(url: &url::Url) -> Option<Self> {
        url.host_str().map(|s| Self::Site(s.to_owned()))
    }

    fn valid(&self) -> bool {
        match self {
            Self::Site(site) => {
                site.len() <= 255 && url::Host::parse(site).is_ok_and(|h| h.to_string() == *site)
            }
            Self::App { bundle, name } => {
                !bundle.is_empty()
                    && bundle.len() <= 255
                    && bundle
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
                    && !name.trim().is_empty()
                    && name.len() <= 128
                    && !name.chars().any(char::is_control)
            }
        }
    }

    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::App { bundle: a, .. }, Self::App { bundle: b, .. }) => a == b,
            _ => self == other,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LinkRule {
    pub source: LinkSource,
    pub profile: ProfileId,
}

impl ProfilesView {
    pub fn destination(&self, url: &url::Url, sender: Option<&LinkSource>) -> Option<ProfileId> {
        let find = |source: &LinkSource| {
            self.links
                .iter()
                .find(|r| r.source.matches(source))
                .map(|r| r.profile)
        };
        LinkSource::site(url)
            .as_ref()
            .and_then(find)
            .or_else(|| sender.and_then(find))
    }
}

pub(super) fn read_rules(
    store: &SqliteStore,
    profiles: &[PersistedProfile],
) -> Result<Vec<LinkRule>> {
    let value = match store.app_setting_readback(KEY) {
        AppSettingReadback::Missing => return Ok(Vec::new()),
        AppSettingReadback::Unavailable => return Err(WRITE),
        AppSettingReadback::Value(value) => value,
    };
    if value.len() > 256 * 1024 {
        return Err(WRITE);
    }
    let mut rules: Vec<LinkRule> = serde_json::from_str(&value).map_err(|_| WRITE)?;
    if rules.len() > LIMIT || rules.iter().any(|r| !r.source.valid()) {
        return Err(WRITE);
    }
    rules.retain(|r| profiles.iter().any(|p| p.id == r.profile));
    Ok(rules)
}

pub(super) fn write_rules(store: &SqliteStore, rules: &[LinkRule]) -> Result<()> {
    if rules.len() > LIMIT {
        return Err("Remove a link rule first.");
    }
    if rules.iter().any(|r| !r.source.valid()) {
        return Err(STALE);
    }
    let value = serde_json::to_string(rules).map_err(|_| WRITE)?;
    if !store.set_app_setting(KEY.into(), value.clone())
        || !store.flush()
        || store.app_setting(KEY) != Some(value)
    {
        return Err(WRITE);
    }
    Ok(())
}

pub(super) fn edit(
    store: &SqliteStore,
    profiles: &[PersistedProfile],
    rule: LinkRule,
    remember: bool,
) -> Result<()> {
    let mut rules = read_rules(store, profiles)?;
    if remember {
        rules.retain(|r| !r.source.matches(&rule.source));
        rules.push(rule);
    } else {
        rules.retain(|r| *r != rule);
    }
    write_rules(store, &rules)
}

#[tokio::test]
async fn local_rules_route_only_the_exact_host_and_survive_reopening() {
    use crate::{cards::Profile, ProfileDirectory};
    let (dir, temp) = ProfileDirectory::throwaway().unwrap();
    let first = Profile::prepare(dir).await.unwrap();
    let personal = first.id();
    let owner = &first.profiles;
    let app = LinkSource::App {
        bundle: "example.mail".into(),
        name: "Mail".into(),
    };
    let url = url::Url::parse("https://work.example/private/path?q=hidden").unwrap();
    let site = LinkSource::site(&url).unwrap();
    for ask in [
        ProfileAsk::Create("Work".into()),
        ProfileAsk::RememberLink(app.clone()),
    ] {
        owner.ask(ask).unwrap().await.unwrap().unwrap();
    }
    let work = owner
        .latest()
        .value
        .profiles
        .iter()
        .find(|p| p.id != personal)
        .unwrap()
        .id;
    let second = first.named(work).await.unwrap();
    second
        .profiles
        .ask(ProfileAsk::RememberLink(site.clone()))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    assert!(second.close().await && first.close().await);
    let first = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
        .await
        .unwrap();
    let saved = first.profiles.latest();
    let view = &saved.value;
    assert_eq!(view.destination(&url, Some(&app)), Some(work));
    let sub = url::Url::parse("https://other.work.example/").unwrap();
    assert_eq!(view.destination(&sub, None), None);
    assert_eq!(view.destination(&sub, Some(&app)), Some(personal));
    assert_eq!(site, LinkSource::Site("work.example".into()));
    let keep: Vec<_> = view
        .profiles
        .iter()
        .filter(|p| p.id != work)
        .cloned()
        .collect();
    assert_eq!(read_rules(&first.store, &keep).unwrap().len(), 1);
    first
        .profiles
        .ask(ProfileAsk::ForgetLink(LinkRule {
            source: site,
            profile: work,
        }))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.profiles.latest().value.destination(&url, None), None);
    assert!(first.close().await);
}
