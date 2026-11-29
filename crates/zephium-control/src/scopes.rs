use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "desk.read")]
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
    #[serde(rename = "desk.write")]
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
            AgentsHandoff,
            Act,
        ]);
        Self {
            global,
            bound: None,
            browser_access,
        }
    }

    pub fn paired_mcp(preset: McpPreset, browser_access: bool, ask_start_stop: bool) -> Self {
        use Scope::*;
        let mut global = BTreeSet::from(COMMON_READ);
        if preset == McpPreset::ReadAndChange {
            global.extend([TasksWrite, NotesWrite, DeskWrite, AgentsHandoff]);
        }
        if ask_start_stop {
            global.extend([Act, AgentsWrite]);
        }
        Self {
            global,
            bound: None,
            browser_access,
        }
    }

    pub fn agent_session(task: Option<&str>) -> Self {
        use Scope::*;
        Self {
            global: BTreeSet::from([DeskRead, TasksRead, NotesRead, AgentsHandoff]),
            bound: task.filter(|id| !id.is_empty()).map(|id| {
                (
                    id.to_owned(),
                    BTreeSet::from([TasksWrite, NotesWrite, DeskWrite, AgentsRead]),
                )
            }),
            browser_access: false,
        }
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
        assert_eq!(cli.iter().count(), 16);
        assert!(cli.allows(Act, None));
        assert!(cli.allows(SearchWeb, None));
        assert!(!cli.allows(PagesRead, None));
        assert_eq!(ScopeSet::command_line(true).iter().count(), 18);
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
            AgentsWrite,
        ] {
            assert!(change.allows(scope, None));
        }
        for scope in [TabsRead, PagesRead, SearchWeb, SpacesWrite] {
            assert!(!change.allows(scope, None));
        }
        let pages = ScopeSet::paired_mcp(McpPreset::Read, true, false);
        for scope in [TabsRead, PagesRead, SearchWeb] {
            assert!(pages.allows(scope, None));
        }
        assert!(!pages.allows(Act, None));
    }
}
