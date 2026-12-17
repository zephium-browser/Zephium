use super::*;
use crate::tasks::{AgentProviderKind, Timestamp};
use std::collections::BTreeMap;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Ord, PartialOrd)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GroupKey {
    Session {
        session: String,
    },
    Client {
        client: String,
    },
    Github {
        repo: String,
        author: Option<String>,
        reason: String,
    },
    Provider {
        provider: AgentProviderKind,
        acp_agent: Option<String>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct InboxGroup {
    pub key: Option<GroupKey>,
    pub members: Vec<InboxItem>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct InboxSection {
    pub kind: InboxKind,
    pub groups: Vec<InboxGroup>,
}
fn key(i: &InboxItem) -> Option<(GroupKey, i64)> {
    match (i.kind, &i.source) {
        (InboxKind::NeedsYou, InboxSource::Agent { session, .. }) => Some((
            GroupKey::Session {
                session: session.clone(),
            },
            i64::MAX,
        )),
        (InboxKind::NeedsYou, InboxSource::Control { client }) => Some((
            GroupKey::Client {
                client: client.clone(),
            },
            i64::MAX,
        )),
        (InboxKind::Result, InboxSource::Agent { provider, .. }) => Some((
            GroupKey::Provider {
                provider: provider.kind,
                acp_agent: provider.acp_agent.clone(),
            },
            3_600_000,
        )),
        (InboxKind::Update, InboxSource::GitHub { repo, author }) => match &i.group {
            Some(GroupKey::Github { reason, .. }) => Some((
                GroupKey::Github {
                    repo: repo.to_ascii_lowercase(),
                    author: author.as_ref().map(|s| s.to_ascii_lowercase()),
                    reason: reason.clone(),
                },
                86_400_000,
            )),
            _ => None,
        },
        _ => None,
    }
}
fn ordering(a: &InboxItem, b: &InboxItem) -> std::cmp::Ordering {
    a.kind
        .cmp(&b.kind)
        .then_with(|| match a.kind {
            InboxKind::NeedsYou => (a.expires_at.is_none(), a.expires_at, a.created_at).cmp(&(
                b.expires_at.is_none(),
                b.expires_at,
                b.created_at,
            )),
            InboxKind::Capture => a.created_at.cmp(&b.created_at),
            _ => b.created_at.cmp(&a.created_at),
        })
        .then_with(|| a.id.cmp(&b.id))
}
pub fn sections(mut items: Vec<InboxItem>, now: Timestamp) -> Vec<InboxSection> {
    items.retain(|i| i.expires_at.is_none_or(|t| t > now));
    items.sort_by(ordering);
    let mut result: Vec<InboxSection> = Vec::new();
    let mut active = BTreeMap::<GroupKey, usize>::new();
    for item in items {
        if result.last().is_none_or(|s| s.kind != item.kind) {
            result.push(InboxSection {
                kind: item.kind,
                groups: vec![],
            });
            active.clear();
        }
        let groups = &mut result.last_mut().expect("section for current kind").groups;
        if let Some((key, window)) = key(&item) {
            if let Some(index) = active.get(&key) {
                let group = &mut groups[*index];
                if group.members[0].created_at.abs_diff(item.created_at) <= window as u64 {
                    group.key.get_or_insert(key);
                    group.members.push(item);
                    continue;
                }
            }
            active.insert(key, groups.len());
        }
        groups.push(InboxGroup {
            key: None,
            members: vec![item],
        });
    }
    result
}
