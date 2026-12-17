use crate::Failure;
use serde_json::{json, Value};
use std::{
    fs::{File, OpenOptions},
    hash::{BuildHasher, RandomState},
    io::Write,
    path::Path,
};

pub(crate) struct Recorder {
    file: File,
    salt: RandomState,
    bytes: usize,
}
impl Recorder {
    pub fn new(path: &Path) -> Result<Self, Failure> {
        if !path.is_absolute() {
            return Err(Failure::Protocol);
        }
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        Ok(Self {
            file: opts.open(path).map_err(|_| Failure::Spawn)?,
            salt: RandomState::new(),
            bytes: 0,
        })
    }
    pub fn sent(&mut self, v: &Value) -> Result<(), Failure> {
        let mut expected = json!({});
        for ptr in ["/type", "/method", "/request/subtype"] {
            if let Some(s) = v.pointer(ptr).and_then(Value::as_str) {
                expected[ptr] = json!(s)
            }
        }
        self.write(json!({"read":expected}))
    }
    pub fn received(&mut self, v: &Value) -> Result<(), Failure> {
        self.write(json!({"emit":self.scrub("",v)}))
    }
    fn write(&mut self, v: Value) -> Result<(), Failure> {
        let mut line = serde_json::to_vec(&v).map_err(|_| Failure::Protocol)?;
        line.push(b'\n');
        self.bytes += line.len();
        if self.bytes > 16 << 20 {
            return Err(Failure::Overloaded);
        }
        self.file.write_all(&line).map_err(|_| Failure::Spawn)
    }
    fn scrub(&self, key: &str, v: &Value) -> Value {
        match v {
            Value::Object(obj) => Value::Object(
                obj.iter()
                    .filter(|(k, _)| {
                        KEYS.split_ascii_whitespace()
                            .any(|known| known == k.as_str())
                    })
                    .map(|(k, v)| (k.clone(), self.scrub(k, v)))
                    .collect(),
            ),
            Value::Array(a) => {
                Value::Array(a.iter().take(256).map(|v| self.scrub(key, v)).collect())
            }
            Value::String(s)
                if key == "request_id"
                    && s.strip_prefix('z')
                        .is_some_and(|n| n.parse::<u64>().is_ok()) =>
            {
                v.clone()
            }
            Value::String(s)
                if matches!(
                    key,
                    "id" | "threadId"
                        | "turnId"
                        | "itemId"
                        | "request_id"
                        | "session_id"
                        | "sessionId"
                        | "tool_use_id"
                        | "toolCallId"
                        | "optionId"
                        | "parent_tool_use_id"
                ) =>
            {
                json!(format!("fixture-{:x}", self.salt.hash_one(s)))
            }
            Value::String(s) if TOKENS.split_ascii_whitespace().any(|t| t == s) => v.clone(),
            Value::String(_) => json!(if matches!(key, "cwd" | "path" | "file_path") {
                "/fixture"
            } else {
                "fixture"
            }),
            _ => v.clone(),
        }
    }
}
const KEYS:&str="jsonrpc id method params result error data nextCursor type subtype request_id session_id sessionId threadId turnId itemId item turn thread content text markdown summary command cwd path tool name server arguments input output delta status total last tokenUsage inputTokens outputTokens modelContextWindow model models value displayName isDefault supportedReasoningEfforts reasoningEffort inputModalities account requiresOpenaiAuth message event index content_block thinking request response parent_tool_use_id tool_use_id tool_name permission_suggestions availableDecisions acceptWithExecpolicyAmendment execpolicy_amendment proposedExecpolicyAmendment behavior rules toolName ruleContent destination title permission_scope usage input_tokens output_tokens total_cost_usd is_error protocolVersion agentCapabilities sessionCapabilities resume list fork loadSession promptCapabilities image modes availableModes currentModeId configOptions category options optionId kind toolCall toolCallId sessionUpdate update entries used size stopReason action files changes diff exitCode durationMs aggregatedOutput branch gitInfo updatedAt preview reason question label description questions permissions role success plan serverName mode scope isOther isSecret";
const TOKENS:&str="2.0 initialize initialized account/read model/list thread/start thread/resume thread/fork thread/list thread/read turn/start turn/steer turn/interrupt turn/started turn/completed turn/plan/updated turn/diff/updated thread/tokenUsage/updated item/started item/completed item/agentMessage/delta item/commandExecution/outputDelta item/reasoning/summaryTextDelta item/plan/delta item/commandExecution/requestApproval item/fileChange/requestApproval item/permissions/requestApproval item/tool/requestUserInput mcpServer/elicitation/request session/new session/load session/resume session/fork session/prompt session/cancel session/list session/update session/request_permission system init assistant user result stream_event message_start content_block_start content_block_delta control_response control_request control_cancel_request can_use_tool agentMessage userMessage commandExecution reasoning fileChange mcpToolCall plan webSearch text thinking text_delta thinking_delta tool_use tool_result Bash Edit Write TodoWrite ExitPlanMode AskUserQuestion success accept acceptForSession decline cancel completed failed interrupted in_progress pending allow deny session addRules agent_message_chunk agent_thought_chunk tool_call tool_call_update usage_update allow_once allow_always reject_once reject_always end_turn";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn captured_wire_retains_correlations_and_scrubs_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture.jsonl");
        let mut record = Recorder::new(&path).unwrap();
        let item = "private-id";
        let text = "private text";
        record
            .sent(&json!({"method":"turn/start","params":{"text":text}}))
            .unwrap();
        for _ in 0..2 {
            record.received(&json!({"method":"item/agentMessage/delta","params":{"itemId":item,"delta":text,"cwd":"/private/location"}})).unwrap()
        }
        drop(record);
        let captured = std::fs::read_to_string(&path).unwrap();
        for secret in [item, text, "/private/location"] {
            assert!(!captured.contains(secret))
        }
        let rows = captured
            .lines()
            .map(|s| serde_json::from_str::<Value>(s).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(rows[0]["read"]["/method"], "turn/start");
        assert_eq!(rows[1], rows[2]);
        assert_eq!(rows[1]["emit"]["method"], "item/agentMessage/delta");
        assert!(Recorder::new(&path).is_err());
    }
}
