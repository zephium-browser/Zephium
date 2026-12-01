use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum InstalledAgentV1 {
    ClaudeCode,
    Codex,
    Gemini,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum OnboardingAfterV1 {
    StartAgent { agent: InstalledAgentV1 },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_intent_accepts_only_a_named_supported_agent() {
        let json = serde_json::json!({"kind":"start_agent","agent":"claude_code"});
        assert_eq!(
            serde_json::from_value::<OnboardingAfterV1>(json).unwrap(),
            OnboardingAfterV1::StartAgent {
                agent: InstalledAgentV1::ClaudeCode
            }
        );
        for invalid in [
            serde_json::json!({"kind":"start_agent","agent":"custom"}),
            serde_json::json!({"kind":"start_agent"}),
            serde_json::json!({"kind":"start_agent","agent":"codex","program":"other"}),
            serde_json::json!({"kind":"launch","agent":"codex"}),
        ] {
            assert!(serde_json::from_value::<OnboardingAfterV1>(invalid).is_err());
        }
    }
}
