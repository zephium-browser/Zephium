use zephium_control::{McpPreset, ScopeSet};
use zephium_ipc::control::ControlPresetV1;

pub fn client_scopes(
    preset: ControlPresetV1,
    browser_access: bool,
    ask_start_stop: bool,
) -> ScopeSet {
    match preset {
        ControlPresetV1::CommandLine => ScopeSet::command_line(browser_access),
        ControlPresetV1::Read => {
            ScopeSet::paired_mcp(McpPreset::Read, browser_access, ask_start_stop)
        }
        ControlPresetV1::ReadAndChange => {
            ScopeSet::paired_mcp(McpPreset::ReadAndChange, browser_access, ask_start_stop)
        }
    }
}

pub fn scope_labels(scopes: &ScopeSet) -> Vec<String> {
    scopes
        .iter()
        .filter_map(|(scope, task)| {
            let serde_json::Value::String(mut label) = serde_json::to_value(scope).ok()? else {
                return None;
            };
            if let Some(task) = task {
                label.push_str("@task:");
                label.push_str(task);
            }
            Some(label)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_preserves_task_bounds_and_independent_access_switches() {
        let session = ScopeSet::agent_session(Some("task"));
        assert!(scope_labels(&session).contains(&"tasks.write@task:task".into()));
        assert!(!scope_labels(&session).contains(&"tasks.write".into()));
        let cli = scope_labels(&client_scopes(ControlPresetV1::CommandLine, false, false));
        assert!(cli.contains(&"act".into()));
        assert!(!cli.contains(&"tabs.read".into()));
        let mcp = scope_labels(&client_scopes(ControlPresetV1::Read, true, false));
        assert!(mcp.contains(&"pages.read".into()));
        assert!(!mcp.contains(&"act".into()));
        assert!(!mcp.contains(&"tasks.write".into()));
    }
}
