use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "workspace.read", alias = "desk.read")]
    DeskRead,
    #[serde(rename = "tasks.read")]
    TasksRead,
    #[serde(rename = "notes.read")]
    NotesRead,
    #[serde(rename = "tabs.read")]
    TabsRead,
    #[serde(rename = "pages.read")]
    PagesRead,
    #[serde(rename = "time.read")]
    TimeRead,
    #[serde(rename = "agents.read")]
    AgentsRead,
    #[serde(rename = "search.read")]
    SearchRead,
    #[serde(rename = "needs.read")]
    NeedsRead,
    #[serde(rename = "workspace.write", alias = "desk.write")]
    DeskWrite,
    #[serde(rename = "tasks.write")]
    TasksWrite,
    #[serde(rename = "notes.write")]
    NotesWrite,
    #[serde(rename = "tabs.write")]
    TabsWrite,
    #[serde(rename = "spaces.write")]
    SpacesWrite,
    #[serde(rename = "search.web")]
    SearchWeb,
    #[serde(rename = "agents.write")]
    AgentsWrite,
    #[serde(rename = "agents.lifecycle")]
    AgentsLifecycle,
    #[serde(rename = "agents.handoff")]
    AgentsHandoff,
    #[serde(rename = "act")]
    Act,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpPreset {
    Read,
    ReadAndChange,
}

const COMMON_READ: [Scope; 7] = [
    Scope::DeskRead,
    Scope::TasksRead,
    Scope::NotesRead,
    Scope::AgentsRead,
    Scope::TimeRead,
    Scope::SearchRead,
    Scope::NeedsRead,
];
const BROWSER: [Scope; 3] = [Scope::TabsRead, Scope::PagesRead, Scope::SearchWeb];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeSet {
    global: BTreeSet<Scope>,
    bound: Option<(String, BTreeSet<Scope>)>,
    browser_access: bool,
}

impl ScopeSet {
    pub fn workspace(change: bool) -> Self {
        use Scope::*;
        let mut global = BTreeSet::from([DeskRead, TasksRead, NotesRead]);
        if change {
            global.extend([DeskWrite, TasksWrite, NotesWrite, TabsWrite]);
        }
        Self {
            global,
            bound: None,
            browser_access: change,
        }
    }
    pub fn command_line(browser_access: bool) -> Self {
        use Scope::*;
        let mut global = BTreeSet::from(COMMON_READ);
        global.extend([
            DeskWrite,
            TasksWrite,
            NotesWrite,
            TabsWrite,
            SpacesWrite,
            SearchWeb,
            AgentsWrite,
            AgentsLifecycle,
            AgentsHandoff,
            Act,
        ]);
        Self {
            global,
            bound: None,
            browser_access,
        }
    }

    /// “See tabs and read pages” grants browser access. “Ask me to start or stop agents”
    /// grants agent lifecycle consent. Sending messages requires separate agents.write consent.
    pub fn paired_mcp(preset: McpPreset, browser_access: bool, ask_start_stop: bool) -> Self {
        use Scope::*;
        let mut global = BTreeSet::from(COMMON_READ);
        if preset == McpPreset::ReadAndChange {
            global.extend([TasksWrite, NotesWrite, DeskWrite, AgentsHandoff]);
        }
        if ask_start_stop {
            global.extend([Act, AgentsLifecycle]);
        }
        Self {
            global,
            bound: None,
            browser_access,
        }
    }

    pub fn agent_session(home_task: Option<&str>) -> Self {
        use Scope::*;
        Self {
            global: BTreeSet::from([DeskRead, TasksRead, NotesRead, AgentsHandoff]),
            bound: home_task.filter(|id| !id.is_empty()).map(|id| {
                (
                    id.to_owned(),
                    BTreeSet::from([TasksWrite, NotesWrite, DeskWrite, AgentsRead]),
                )
            }),
            browser_access: false,
        }
    }

    pub(crate) fn legacy_agent_preset(&self) -> Option<McpPreset> {
        if !self.global.contains(&Scope::AgentsWrite)
            || !self.global.contains(&Scope::Act)
            || self.global.contains(&Scope::AgentsLifecycle)
        {
            return None;
        }
        [McpPreset::Read, McpPreset::ReadAndChange]
            .into_iter()
            .find(|preset| {
                let mut legacy = Self::paired_mcp(*preset, self.browser_access, true);
                legacy.global.remove(&Scope::AgentsLifecycle);
                legacy.global.insert(Scope::AgentsWrite);
                self == &legacy
            })
    }
    /// Restore consent only when loading a registration written by the pre-lifecycle schema.
    pub fn restore_legacy_preset(self, kind: crate::ports::ClientKind) -> Self {
        use crate::ports::ClientKind;
        match kind {
            ClientKind::Mcp => {
                if let Some(preset) = self.legacy_agent_preset() {
                    return Self::paired_mcp(preset, self.browser_access, true);
                }
            }
            ClientKind::Cli => {
                let cli = Self::command_line(self.browser_access);
                let mut legacy = cli.clone();
                legacy.global.remove(&Scope::AgentsLifecycle);
                if self == legacy {
                    return cli;
                }
            }
            ClientKind::Session => {}
        }
        self
    }

    pub fn with_browser_access(self, on: bool) -> Self {
        Self {
            browser_access: on,
            ..self
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (Scope, Option<&str>)> {
        let global = self.global.iter().copied().chain(
            BROWSER
                .into_iter()
                .filter(|scope| self.browser_access && !self.global.contains(scope)),
        );
        global.map(|scope| (scope, None)).chain(
            self.bound.iter().flat_map(|(task, scopes)| {
                scopes.iter().map(|&scope| (scope, Some(task.as_str())))
            }),
        )
    }

    pub fn allows(&self, scope: Scope, task: Option<&str>) -> bool {
        self.iter()
            .any(|(granted, bound)| granted == scope && (bound.is_none() || bound == task))
    }
}

impl Serialize for ScopeSet {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter().map(|(scope, bound)| {
            let serde_json::Value::String(mut label) =
                serde_json::to_value(scope).expect("scope name")
            else {
                unreachable!()
            };
            if let Some(task) = bound {
                label.push_str("@task:");
                label.push_str(task);
            }
            label
        }))
    }
}
impl<'de> Deserialize<'de> for ScopeSet {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let labels = Vec::<String>::deserialize(d)?;
        if labels.len() > 19 {
            return Err(D::Error::custom("Too many scopes"));
        }
        let mut set = Self::default();
        for label in labels {
            let (name, task) = label
                .split_once("@task:")
                .map_or((label.as_str(), None), |(n, t)| (n, Some(t)));
            let scope: Scope = serde_json::from_value(serde_json::Value::String(name.into()))
                .map_err(|_| D::Error::custom("Unknown scope"))?;
            if set.iter().any(|(g, _)| g == scope) {
                return Err(D::Error::custom("Duplicate scope"));
            }
            if let Some(id) = task {
                if id.is_empty() || id.len() > 128 || id.contains('@') {
                    return Err(D::Error::custom("Invalid bound"));
                }
                let (task, scopes) = set
                    .bound
                    .get_or_insert_with(|| (id.into(), BTreeSet::new()));
                if task != id {
                    return Err(D::Error::custom("Conflicting bounds"));
                }
                scopes.insert(scope);
            } else {
                set.global.insert(scope);
            }
        }
        if BROWSER.iter().all(|scope| set.global.contains(scope)) {
            set.browser_access = true;
            set.global.remove(&Scope::TabsRead);
            set.global.remove(&Scope::PagesRead);
            if !set.global.contains(&Scope::SpacesWrite) {
                set.global.remove(&Scope::SearchWeb);
            }
        }
        Ok(set)
    }
}

#[cfg(test)]
mod tests {
    use super::{McpPreset, Scope::*, ScopeSet};

    #[test]
    fn session_bounds_do_not_widen_when_the_task_is_absent() {
        for task in [Some("task"), None, Some("")] {
            let scopes = ScopeSet::agent_session(task).with_browser_access(true);
            for scope in [TasksWrite, NotesWrite, DeskWrite, AgentsRead] {
                assert_eq!(scopes.allows(scope, Some("task")), task == Some("task"));
                assert!(!scopes.allows(scope, Some("other")));
                assert!(!scopes.allows(scope, None));
            }
            for scope in [AgentsWrite, Act, SpacesWrite] {
                assert!(!scopes.allows(scope, task));
            }
            for scope in [TabsRead, PagesRead, SearchWeb] {
                assert!(scopes.allows(scope, None));
                assert!(!scopes
                    .clone()
                    .with_browser_access(false)
                    .allows(scope, task));
            }
        }
    }

    #[test]
    fn cli_and_mcp_presets_preserve_independent_opt_ins() {
        let cli = ScopeSet::command_line(false);
        assert_eq!(cli.iter().count(), 17);
        assert!(cli.allows(Act, None));
        assert!(cli.allows(SearchWeb, None));
        assert!(!cli.allows(PagesRead, None));
        assert_eq!(ScopeSet::command_line(true).iter().count(), 19);
        let read = ScopeSet::paired_mcp(McpPreset::Read, false, false);
        assert_eq!(read.iter().count(), 7);
        assert!(!read.allows(DeskWrite, None));
        let change = ScopeSet::paired_mcp(McpPreset::ReadAndChange, false, true);
        for scope in [
            TasksWrite,
            NotesWrite,
            DeskWrite,
            AgentsHandoff,
            Act,
            AgentsLifecycle,
        ] {
            assert!(change.allows(scope, None));
        }
        for scope in [TabsRead, PagesRead, SearchWeb, SpacesWrite, AgentsWrite] {
            assert!(!change.allows(scope, None));
        }
        let pages = ScopeSet::paired_mcp(McpPreset::Read, true, false);
        for scope in [TabsRead, PagesRead, SearchWeb] {
            assert!(pages.allows(scope, None));
        }
        assert!(!pages.allows(Act, None));
    }
}
