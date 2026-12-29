//! The bodies of tool-free OpenAI Responses requests, before Zephium's byte
//! admission boundary. Field order is part of the recorded request.

use serde::Serialize;
use serde_json::{json, Value};

use crate::AgentProviderCallConfig;
use zephium_core::work::planning::WorkPlanningError;

#[derive(Serialize)]
struct Request<'a> {
    input: [Message<'a>; 1],
    model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<&'a str>,
    max_output_tokens: u32,
    stream: bool,
    tool_choice: &'static str,
    text: Text<'a>,
    truncation: &'static str,
    parallel_tool_calls: bool,
    reasoning: Reasoning,
    service_tier: &'static str,
    store: bool,
    /// Always present and empty: the request declares that it offers no
    /// capability, and token counting sees the same declaration.
    tools: [(); 0],
}

#[derive(Serialize)]
struct Message<'a> {
    r#type: &'static str,
    role: &'static str,
    content: [InputText<'a>; 1],
}

#[derive(Serialize)]
struct InputText<'a> {
    r#type: &'static str,
    text: &'a str,
}

#[derive(Serialize)]
struct Text<'a> {
    format: Format<'a>,
}

#[derive(Serialize)]
struct Format<'a> {
    r#type: &'static str,
    name: &'a str,
    schema: Value,
    strict: bool,
}

#[derive(Serialize)]
struct Reasoning {
    effort: &'static str,
}

/// Converts only the closed, tool-free Work request vocabulary. The caller
/// bounds context first and serializes/counts the returned final body once.
pub(super) fn structured_request(
    call: &AgentProviderCallConfig,
    content: String,
    instructions: &'static str,
    name: &'static str,
    schema: Value,
) -> Result<Value, WorkPlanningError> {
    serde_json::to_value(Request {
        input: [Message {
            r#type: "message",
            role: "user",
            content: [InputText {
                r#type: "input_text",
                text: &content,
            }],
        }],
        model: call.model().as_str(),
        instructions: Some(instructions.trim()).filter(|text| !text.is_empty()),
        max_output_tokens: call.max_output_tokens(),
        stream: false,
        tool_choice: "none",
        text: Text {
            format: Format {
                r#type: "json_schema",
                name,
                schema,
                strict: true,
            },
        },
        truncation: "disabled",
        parallel_tool_calls: false,
        reasoning: Reasoning {
            effort: call.reasoning_effort().as_openai_str(),
        },
        service_tier: "default",
        store: false,
        tools: [],
    })
    .map_err(|_| WorkPlanningError::Invalid)
}

/// The public search vocabulary is separate from all tool-free Work requests.
pub(super) fn public_search_request(
    call: &AgentProviderCallConfig,
    query: String,
    instructions: &'static str,
) -> Result<Value, WorkPlanningError> {
    let mut body = structured_request(
        call,
        query,
        instructions,
        "unused",
        json!({"type":"object"}),
    )?;
    let object = body.as_object_mut().ok_or(WorkPlanningError::Invalid)?;
    object.remove("text");
    if call.model().as_str() == "gpt-4.1-mini" {
        object.remove("reasoning");
    }
    object.insert(
        "tools".into(),
        json!([{"type":"web_search","search_context_size":"medium"}]),
    );
    object.insert("tool_choice".into(), json!("required"));
    object.insert("max_tool_calls".into(), json!(1));
    object.insert("background".into(), json!(false));
    Ok(body)
}

#[cfg(test)]
mod tests;
