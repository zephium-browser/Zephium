//! The exact bytes of the two request bodies, recorded from the mapping they
//! replaced.

use serde_json::{json, Value};

use super::{public_search_request, structured_request};
use crate::{
    AgentProviderCallConfig, AgentProviderKind, AgentProviderModelRevision,
    AgentProviderPricingProfile, AgentProviderPricingRevision, AgentProviderReasoningEffort,
    AgentProviderStreamBudget, SemanticTokenizerRevision,
};

fn call(model: &str, effort: AgentProviderReasoningEffort) -> AgentProviderCallConfig {
    AgentProviderCallConfig::try_for_test(
        AgentProviderKind::OpenAiResponses,
        AgentProviderModelRevision::try_new(model.into()).unwrap(),
        effort,
        SemanticTokenizerRevision::try_new("wire:v1".into()).unwrap(),
        AgentProviderPricingProfile::try_new(AgentProviderPricingRevision::new(1).unwrap(), 32_768)
            .unwrap(),
        1,
        4_096,
        AgentProviderStreamBudget::STANDARD,
    )
    .unwrap()
}

/// Byte for byte where objects keep their order, as in the app. A build that
/// sorts keys sorts both sides.
#[track_caller]
fn assert_wire(body: &Value, recorded: &str) {
    let recorded: Value = serde_json::from_str(recorded).unwrap();
    assert_eq!(
        serde_json::to_string(body).unwrap(),
        serde_json::to_string(&recorded).unwrap()
    );
}

const EFFORTS: [(AgentProviderReasoningEffort, &str); 6] = [
    (AgentProviderReasoningEffort::None, "none"),
    (AgentProviderReasoningEffort::Low, "low"),
    (AgentProviderReasoningEffort::Medium, "medium"),
    (AgentProviderReasoningEffort::High, "high"),
    (AgentProviderReasoningEffort::XHigh, "xhigh"),
    (AgentProviderReasoningEffort::Max, "max"),
];

#[test]
fn a_structured_request_is_unchanged() {
    let schema = json!({"type":"object","properties":{
        "z":{"type":"string","minLength":1},
        "a":{"$ref":"#/$defs/a","description":"d"}}});
    for (effort, name) in EFFORTS {
        for model in ["gpt-5.6-terra", "gpt-4.1-mini"] {
            let body = structured_request(
                &call(model, effort),
                "Say \"hi\"\n\ttab \u{1f600} \u{7}".into(),
                "  Keep it short.\n",
                "answer",
                schema.clone(),
            )
            .unwrap();
            assert_wire(
                &body,
                &r##"{"input":[{"type":"message","role":"user","content":[{"type":"input_text","text":"Say \"hi\"\n\ttab 😀 \u0007"}]}],"model":"MODEL","instructions":"Keep it short.","max_output_tokens":4096,"stream":false,"tool_choice":"none","text":{"format":{"type":"json_schema","name":"answer","schema":{"type":"object","properties":{"z":{"type":"string","minLength":1},"a":{"$ref":"#/$defs/a","description":"d"}}},"strict":true}},"truncation":"disabled","parallel_tool_calls":false,"reasoning":{"effort":"EFFORT"},"service_tier":"default","store":false,"tools":[]}"##
                    .replace("MODEL", model)
                    .replace("EFFORT", name),
            );
        }
    }
}

#[test]
fn empty_content_and_blank_instructions_are_unchanged() {
    let body = structured_request(
        &call("gpt-5.6-terra", AgentProviderReasoningEffort::Medium),
        String::new(),
        "  ",
        "answer",
        json!({}),
    )
    .unwrap();
    assert_wire(
        &body,
        r#"{"input":[{"type":"message","role":"user","content":[{"type":"input_text","text":""}]}],"model":"gpt-5.6-terra","max_output_tokens":4096,"stream":false,"tool_choice":"none","text":{"format":{"type":"json_schema","name":"answer","schema":{},"strict":true}},"truncation":"disabled","parallel_tool_calls":false,"reasoning":{"effort":"medium"},"service_tier":"default","store":false,"tools":[]}"#,
    );
}

#[test]
fn a_public_search_request_is_unchanged() {
    for (effort, name) in EFFORTS {
        let body =
            public_search_request(&call("gpt-5.6-terra", effort), "rust sse".into(), "Search.")
                .unwrap();
        assert_wire(
            &body,
            &r#"{"input":[{"type":"message","role":"user","content":[{"type":"input_text","text":"rust sse"}]}],"model":"gpt-5.6-terra","instructions":"Search.","max_output_tokens":4096,"stream":false,"tool_choice":"required","tools":[{"type":"web_search","search_context_size":"medium"}],"truncation":"disabled","parallel_tool_calls":false,"reasoning":{"effort":"EFFORT"},"service_tier":"default","store":false,"max_tool_calls":1,"background":false}"#
                .replace("EFFORT", name),
        );
        // This model takes no reasoning setting.
        let body =
            public_search_request(&call("gpt-4.1-mini", effort), "rust sse".into(), "Search.")
                .unwrap();
        assert_wire(
            &body,
            r#"{"input":[{"type":"message","role":"user","content":[{"type":"input_text","text":"rust sse"}]}],"model":"gpt-4.1-mini","instructions":"Search.","max_output_tokens":4096,"stream":false,"tool_choice":"required","tools":[{"type":"web_search","search_context_size":"medium"}],"truncation":"disabled","parallel_tool_calls":false,"store":false,"service_tier":"default","max_tool_calls":1,"background":false}"#,
        );
    }
}
