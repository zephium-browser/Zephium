use serde::{Deserialize, Serialize};
use specta::Type;
use zephium_core::work::{WorkAreaId, WorkEnvironmentId};

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlDeskVisitsV1 {
    pub desk: WorkEnvironmentId,
    #[specta(type = f64)]
    pub baseline: u64,
    #[specta(type = Vec<(WorkAreaId, f64)>)]
    pub areas: Vec<(WorkAreaId, u64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ControlClientKindV1 {
    Cli,
    Mcp,
    Session,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ControlPairKindV1 {
    Cli,
    Mcp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ControlPresetV1 {
    CommandLine,
    Read,
    ReadAndChange,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlConfirmV1 {
    pub id: String,
    pub client_label: String,
    pub action_label: String,
    pub detail: String,
    pub danger: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlPairV1 {
    pub id: String,
    pub kind: ControlPairKindV1,
    pub name: String,
    pub parent_process: Option<String>,
    pub presets: Vec<ControlPresetV1>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlClientV1 {
    pub id: String,
    pub name: String,
    pub kind: ControlClientKindV1,
    pub connected: bool,
    pub scopes: Vec<String>,
    pub last_used: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ControlClassV1 {
    Read,
    Write,
    Act,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlAuditV1 {
    pub at: String,
    pub client: String,
    pub action: String,
    pub class: ControlClassV1,
    pub outcome: String,
    pub ms: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlCliStatusV1 {
    pub installed: bool,
    pub version: Option<String>,
    pub browser_access: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlBrowserTabV1 {
    pub id: String,
    pub host: Option<String>,
    pub personal: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlBrowserSessionV1 {
    pub id: String,
    pub client: String,
    pub stopping: bool,
    pub paused: bool,
    pub signed_in: Option<ControlBrowserSpaceV1>,
    pub tabs: Vec<ControlBrowserTabV1>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlBrowserSpaceV1 {
    pub name: String,
    pub origin: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlSettingsV1 {
    pub cli_command: String,
    pub browser: Option<ControlBrowserSessionV1>,
    pub cli: ControlCliStatusV1,
    pub clients: Vec<ControlClientV1>,
    pub recent_actions: Vec<ControlAuditV1>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ControlPairAnswerV1 {
    Allow {
        preset: ControlPresetV1,
        browser_access: bool,
        ask_start_stop: bool,
    },
    Deny,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ControlNeedsV1 {
    pub confirms: Vec<ControlConfirmV1>,
    pub pairs: Vec<ControlPairV1>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ControlUiErrorV1 {
    Invalid,
    NotFound,
    Expired,
    Private,
    ProfileClosed,
    Unavailable,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pairing_requires_a_named_preset_and_explicit_options() {
        let allow =
            json!({"kind":"allow","preset":"read","browser_access":false,"ask_start_stop":false});
        let answer: ControlPairAnswerV1 = serde_json::from_value(allow.clone()).unwrap();
        assert_eq!(serde_json::to_value(answer).unwrap(), allow);
        assert!(serde_json::from_value::<ControlPairAnswerV1>(
            json!({"kind":"allow","preset":"root"})
        )
        .is_err());
        assert!(serde_json::from_value::<ControlPairAnswerV1>(
            json!({"kind":"allow","preset":"read"})
        )
        .is_err());
    }
}
