use crate::{
    github::valid_repo_part,
    ids::{ResourceId, SpaceId},
    tasks::TaskAgent,
};
use std::{
    collections::BTreeSet,
    path::{Component, Path},
};
pub type ConnectionId = ResourceId;
pub const MAX_RULES_TEXT_BYTES: usize = 4000;
pub const MAX_AREA_REPOS: usize = 16;
pub const MAX_AREA_FOLDERS: usize = 8;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct AreaSettings {
    pub space: SpaceId,
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub revision: u64,
    pub rules: AreaRules,
    pub connections: AreaConnections,
    pub default_agent: Option<TaskAgent>,
}
impl AreaSettings {
    pub fn new(space: SpaceId) -> Self {
        Self {
            space,
            revision: 0,
            rules: AreaRules::default(),
            connections: AreaConnections::default(),
            default_agent: None,
        }
    }
    pub fn validate(&self) -> bool {
        self.rules.validate()
            && self.connections.validate()
            && self.default_agent.as_ref().is_none_or(|a| {
                a.validate()
                    && a.folder
                        .is_none_or(|id| self.connections.folders.iter().any(|f| f.id == id))
            })
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct AreaRules {
    pub text: String,
    pub start_on_ready: bool,
    pub agent_mode: AgentModeRule,
    pub review_finished: bool,
    pub allow: BTreeSet<Allowance>,
}
impl AreaRules {
    pub fn validate(&self) -> bool {
        self.text.len() <= MAX_RULES_TEXT_BYTES && !self.text.contains('\0')
    }
}
impl Default for AreaRules {
    fn default() -> Self {
        Self {
            text: String::new(),
            start_on_ready: true,
            agent_mode: AgentModeRule::Edits,
            review_finished: false,
            allow: BTreeSet::new(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AgentModeRule {
    Ask,
    ReadOnly,
    Edits,
}
#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy, Ord, PartialOrd,
)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Allowance {
    OpenPages,
    ClosePages,
    StartHelperAgents,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct AreaConnections {
    pub repos: Vec<RepoConnection>,
    pub folders: Vec<FolderConnection>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct RepoConnection {
    pub id: ConnectionId,
    pub owner: String,
    pub repo: String,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct FolderConnection {
    pub id: ConnectionId,
    pub path: String,
    pub name: String,
}
pub(crate) fn local_path(value: &str) -> bool {
    let path = Path::new(value);
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return false;
    }
    !(value.contains('\0')
        || value.len() > 4096
        || !path.is_absolute()
        || value.starts_with("//")
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir)))
}

#[cfg(all(windows, test))]
#[test]
fn folder_connections_require_a_drive_path() {
    assert!(local_path(r"C:\work"));
    assert!(local_path(r"\\?\C:\work"));
    assert!(!local_path(r"\\server\share\work"));
    assert!(!local_path(r"\\?\UNC\server\share\work"));
    assert!(!local_path(r"\\.\pipe\work"));
}

impl AreaConnections {
    pub fn validate(&self) -> bool {
        if self.repos.len() > MAX_AREA_REPOS || self.folders.len() > MAX_AREA_FOLDERS {
            return false;
        }
        let mut ids = BTreeSet::new();
        self.repos.iter().enumerate().all(|(i, r)| {
            ids.insert(r.id)
                && valid_repo_part(&r.owner)
                && valid_repo_part(&r.repo)
                && !self.repos[..i].iter().any(|p| {
                    p.owner.eq_ignore_ascii_case(&r.owner) && p.repo.eq_ignore_ascii_case(&r.repo)
                })
        }) && self.folders.iter().enumerate().all(|(i, f)| {
            ids.insert(f.id)
                && local_path(&f.path)
                && !f.name.trim().is_empty()
                && f.name.len() <= 128
                && !f.name.contains('\0')
                && !self.folders[..i]
                    .iter()
                    .any(|p| Path::new(&p.path) == Path::new(&f.path))
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AreaField {
    Rules(AreaRules),
    Connections(AreaConnections),
    DefaultAgent(Option<TaskAgent>),
}
impl AreaField {
    pub fn valid_set(set: &[Self]) -> bool {
        (1..=3).contains(&set.len())
            && set.iter().enumerate().all(|(i, f)| {
                !set[..i]
                    .iter()
                    .any(|v| std::mem::discriminant(v) == std::mem::discriminant(f))
                    && match f {
                        Self::Rules(r) => r.validate(),
                        Self::Connections(c) => c.validate(),
                        Self::DefaultAgent(a) => a.as_ref().is_none_or(TaskAgent::validate),
                    }
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AreaDisposal {
    MoveTo(SpaceId),
    Trash,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn area_defaults_and_limits() {
        let mut a = AreaSettings::new(1.into());
        assert!(a.validate() && a.rules.start_on_ready);
        a.rules.text = "é".repeat(2000);
        assert!(a.validate());
        a.rules.text.push('a');
        assert!(!a.validate());
        a.rules.text.clear();
        let r = RepoConnection {
            id: 2.into(),
            owner: "Org".into(),
            repo: "Repo".into(),
        };
        a.connections.repos = vec![r.clone(); 17];
        assert!(!a.validate());
        a.connections.repos.truncate(2);
        a.connections.repos[1].id = 3.into();
        a.connections.repos[1].repo = "repo".into();
        assert!(!a.validate());
        a.connections.repos.clear();
        a.connections.folders.push(FolderConnection {
            id: 1.into(),
            path: "relative".into(),
            name: "Folder".into(),
        });
        assert!(!a.validate());
    }
}
