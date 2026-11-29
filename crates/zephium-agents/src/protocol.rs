use crate::{acp, bounds::*, claude, codex, locate::Located, process, *};
use serde_json::{json, Value as V};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::AsyncWriteExt;

pub(crate) fn s<'a>(v: &'a V, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
pub(crate) fn arr(v: &V) -> impl Iterator<Item = &V> {
    v.as_array().into_iter().flatten()
}
pub(crate) fn field(v: &V, max: usize) -> String {
    if v.is_null() {
        String::new()
    } else if let Some(s) = v.as_str() {
        cap(s, max)
    } else {
        cap(&v.to_string(), max)
    }
}
pub(crate) fn ident(v: &V) -> Result<String, Failure> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512 && !s.contains('\0'))
        .map(str::to_owned)
        .ok_or(Failure::Protocol)
}
pub(crate) fn mode(id: &str, label: &str) -> Mode {
    Mode {
        id: ModeId(id.into()),
        label: label.into(),
    }
}
pub(crate) fn option(id: &str, label: &str, kind: OptionKind) -> RequestOption {
    RequestOption {
        native: id.into(),
        label: label.into(),
        kind,
    }
}
pub(crate) fn usage(
    input: u64,
    output: u64,
    window: Option<u64>,
    cost: Option<f64>,
) -> SessionEvent {
    SessionEvent::Usage {
        input_tokens: input,
        output_tokens: output,
        context_window: window,
        cost_usd: cost,
    }
}
pub(crate) fn plan(v: &V, text: &str) -> ItemBody {
    ItemBody::Plan {
        entries: arr(v)
            .take(256)
            .map(|e| PlanEntry {
                text: cap(s(e, text), 1024),
                status: match s(e, "status") {
                    "completed" => PlanStatus::Completed,
                    "inProgress" | "in_progress" => PlanStatus::InProgress,
                    _ => PlanStatus::Pending,
                },
            })
            .collect(),
    }
}
pub(crate) fn file(path: &str, kind: FileChangeKind, diff: String) -> FileDiff {
    let diff = cap(&diff, TEXT);
    FileDiff {
        path: cap(path, 4096),
        kind,
        added: diff
            .lines()
            .filter(|s| s.starts_with('+') && !s.starts_with("+++"))
            .count() as u32,
        removed: diff
            .lines()
            .filter(|s| s.starts_with('-') && !s.starts_with("---"))
            .count() as u32,
        diff,
    }
}
pub(crate) fn replacement(old: &str, new: &str) -> String {
    let mut out = format!(
        "@@ -1,{} +1,{} @@\n",
        old.lines().count(),
        new.lines().count()
    );
    for (prefix, body) in [('-', old), ('+', new)] {
        for line in body.lines() {
            out.push(prefix);
            out.push_str(&cap(line, TEXT));
            out.push('\n');
            if out.len() >= TEXT {
                return cap(&out, TEXT);
            }
        }
    }
    out
}
pub(crate) fn endpoint(spec: &StartSpec) -> V {
    spec.mcp.as_ref().map(|m|json!({"type":"stdio","command":m.program,"args":m.args,"env":m.env.iter().cloned().collect::<std::collections::BTreeMap<_,_>>()})).unwrap_or(V::Null)
}
#[derive(Clone)]
pub(crate) struct ErrorOutput {
    ring: Arc<Mutex<VecDeque<u8>>>,
    drained: tokio::sync::watch::Receiver<bool>,
}
impl ErrorOutput {
    pub async fn finish(&mut self) -> Vec<u8> {
        let _ =
            tokio::time::timeout(Duration::from_millis(250), self.drained.wait_for(|v| *v)).await;
        self.ring
            .lock()
            .expect("stderr ring")
            .iter()
            .copied()
            .collect()
    }
}
pub(crate) struct Link {
    pub process: process::Process,
    pub input: process::Writer,
    pub lines: process::Lines<process::Reader>,
    pub stderr: ErrorOutput,
    serial: u64,
}
impl Link {
    pub fn open(loc: &Located, spec: &StartSpec, args: Vec<String>) -> Result<Self, Failure> {
        let mut cmd = loc.command(spec.folder.clone());
        cmd.args.extend(args.into_iter().map(Into::into));
        if let Some((_, v)) = spec
            .mcp
            .as_ref()
            .and_then(|m| m.env.iter().find(|(k, _)| k == "ZEPHIUM_GRANT"))
        {
            cmd.env.push(("ZEPHIUM_GRANT".into(), v.into()));
        }
        if let Some((_, v)) = spec.env_extra.first() {
            cmd.env
                .retain(|(k, _)| !k.eq_ignore_ascii_case("ANTHROPIC_API_KEY"));
            cmd.env.push(("ANTHROPIC_API_KEY".into(), v.into()));
        }
        let (process, input, output, error) = cmd.spawn()?;
        let stderr = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR)));
        let (finished, drained) = tokio::sync::watch::channel(false);
        let reader = stderr.clone();
        tokio::spawn(async move {
            process::drain(error, reader).await;
            finished.send_replace(true);
        });
        let stderr = ErrorOutput {
            ring: stderr,
            drained,
        };
        let lines = process::Lines::new(output);
        #[cfg(all(feature = "record", debug_assertions))]
        let lines = {
            let mut lines = lines;
            if let Some((_, path)) = loc.record_session.as_ref().filter(|(id, _)| id == &spec.id) {
                lines.recorder = Some(crate::record::Recorder::new(path)?)
            }
            lines
        };
        Ok(Self {
            process,
            input,
            lines,
            stderr,
            serial: 0,
        })
    }
    pub async fn stop(self) {
        let Self { process, input, .. } = self;
        drop(input);
        process.stop().await
    }
    pub async fn startup_error(&mut self) -> String {
        let bytes = self.stderr.finish().await;
        String::from_utf8_lossy(&bytes).to_ascii_lowercase()
    }
    pub async fn write(&mut self, v: &V) -> Result<(), Failure> {
        #[cfg(all(feature = "record", debug_assertions))]
        if let Some(rec) = &mut self.lines.recorder {
            rec.sent(v)?
        }
        let mut bytes = serde_json::to_vec(v).map_err(|_| Failure::Protocol)?;
        if bytes.len() > LINE {
            return Err(Failure::Protocol);
        }
        bytes.push(b'\n');
        self.input
            .write_all(&bytes)
            .await
            .map_err(|_| Failure::Protocol)?;
        self.input.flush().await.map_err(|_| Failure::Protocol)
    }
    pub fn id(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
    pub async fn rpc(&mut self, method: &str, params: V) -> Result<u64, Failure> {
        let id = self.id();
        self.write(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        Ok(id)
    }
    pub async fn call(
        &mut self,
        method: &str,
        params: V,
        backlog: &mut Vec<V>,
    ) -> Result<V, Failure> {
        let id = self.rpc(method, params).await?;
        let mut bytes = 0;
        loop {
            let v = self.lines.next().await?.ok_or(Failure::Protocol)?;
            if v["id"] == id && v.get("method").is_none() {
                return v.get("result").cloned().ok_or(Failure::Protocol);
            }
            bytes += v.to_string().len();
            if backlog.len() >= 256 || bytes > HISTORY {
                return Err(Failure::Overloaded);
            }
            backlog.push(v);
        }
    }
}
pub(crate) struct Pending {
    pub request: Request,
    pub wire_id: V,
    pub params: V,
}
pub(crate) struct Driver {
    pub provider: Provider,
    pub native: NativeId,
    pub caps: Capabilities,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: ModeId,
    pub turn: Option<TurnId>,
    pub requests: HashMap<RequestId, Pending>,
    pub interrupted: bool,
    pub held_interrupt: bool,
    pub outstanding: HashMap<u64, String>,
    pub backlog: Vec<V>,
    pub history: Vec<Item>,
    pub user_inputs: HashMap<String, TurnInput>,
    pub unknown: u64,
    pub model_config: String,
    pub messages: HashMap<String, String>,
    pub chunk: Option<(String, ItemId)>,
    pub queued: VecDeque<TurnId>,
}
impl Driver {
    pub fn new(spec: &StartSpec) -> Self {
        Self {
            provider: spec.provider.clone(),
            native: NativeId(String::new()),
            caps: Capabilities::default(),
            model: spec.model.clone(),
            effort: spec.effort.clone(),
            mode: spec.mode.clone(),
            turn: None,
            requests: HashMap::new(),
            interrupted: false,
            held_interrupt: false,
            outstanding: HashMap::new(),
            backlog: vec![],
            history: vec![],
            user_inputs: HashMap::new(),
            unknown: 0,
            model_config: String::new(),
            messages: Default::default(),
            chunk: None,
            queued: VecDeque::new(),
        }
    }
    pub fn started(&self) -> SessionEvent {
        SessionEvent::Started {
            native: self.native.clone(),
            model: self.model.clone(),
            capabilities: self.caps.clone(),
        }
    }
    pub fn begin(&mut self, turn: TurnId) -> SessionEvent {
        self.turn = Some(turn.clone());
        self.chunk = None;
        SessionEvent::TurnStarted { turn }
    }
    pub fn item(&self, id: ItemId, body: ItemBody, status: ItemStatus) -> SessionEvent {
        SessionEvent::Item(Item {
            id,
            turn: self
                .turn
                .clone()
                .unwrap_or_else(|| TurnId("history".into())),
            seq: 0,
            rev: 0,
            body,
            status,
        })
    }
    pub fn end(&mut self, outcome: TurnOutcome) -> Vec<SessionEvent> {
        self.interrupted = false;
        self.held_interrupt = false;
        self.messages.clear();
        self.user_inputs.clear();
        self.chunk = None;
        self.turn
            .take()
            .map(|turn| vec![SessionEvent::TurnEnded { turn, outcome }])
            .unwrap_or_default()
    }
    pub fn request(
        &mut self,
        v: &V,
        p: &V,
        kind: RequestKind,
        options: Vec<RequestOption>,
        item: Option<ItemId>,
    ) -> Result<Vec<SessionEvent>, Failure> {
        let wire_id = v.clone();
        let id = RequestId(if v.is_number() {
            format!("#{v}")
        } else {
            format!("s:{}", ident(v)?)
        });
        if self.requests.len() >= 64
            || p.to_string().len() > TEXT
            || self.requests.contains_key(&id)
        {
            return Err(Failure::Overloaded);
        }
        let request = Request {
            id: id.clone(),
            item,
            kind,
            options,
        };
        self.requests.insert(
            id,
            Pending {
                request: request.clone(),
                wire_id,
                params: p.clone(),
            },
        );
        Ok(vec![SessionEvent::RequestOpened(request)])
    }
    pub async fn answer(
        &mut self,
        link: &mut Link,
        id: &RequestId,
        answer: &Answer,
    ) -> Result<SessionEvent, Failure> {
        let pending = self.requests.get(id).ok_or(Failure::Protocol)?;
        let response = match self.provider {
            Provider::Codex => codex::answer(pending, answer)?,
            Provider::Claude => claude::answer(pending, answer)?,
            Provider::Acp { .. } => acp::answer(pending, answer)?,
        };
        link.write(&response).await?;
        self.requests.remove(id);
        Ok(SessionEvent::RequestSettled {
            id: id.clone(),
            outcome: if matches!(answer, Answer::Cancel) {
                RequestOutcome::Cancelled
            } else {
                RequestOutcome::Answered
            },
        })
    }
    pub async fn tracked(
        &mut self,
        link: &mut Link,
        method: &str,
        params: V,
    ) -> Result<(), Failure> {
        if self.outstanding.len() >= 64 {
            return Err(Failure::Overloaded);
        }
        let id = link.rpc(method, params).await?;
        self.outstanding.insert(id, method.into());
        Ok(())
    }
    pub async fn receive(&mut self, link: &mut Link, v: V) -> Result<Vec<SessionEvent>, Failure> {
        if let Some(method) = v["id"]
            .as_u64()
            .filter(|_| v.get("method").is_none())
            .and_then(|id| self.outstanding.remove(&id))
        {
            if v.get("error").is_some() {
                return Err(Failure::Protocol);
            }
            if method == "session/prompt" {
                let outcome = if v["result"]["stopReason"] == "cancelled" {
                    TurnOutcome::Interrupted
                } else {
                    TurnOutcome::Completed
                };
                let mut events = vec![];
                if outcome == TurnOutcome::Completed {
                    events.extend(acp::finish_chunk(self))
                }
                events.extend(self.end(outcome));
                return Ok(events);
            }
            return Ok(vec![]);
        }
        match self.provider {
            Provider::Codex => codex::receive(self, link, &v).await,
            Provider::Claude => claude::receive(self, &v),
            Provider::Acp { .. } => acp::receive(self, link, &v).await,
        }
    }
    pub async fn interrupt(&mut self, link: &mut Link) -> Result<(), Failure> {
        if self.turn.is_none() {
            self.held_interrupt = true;
            return Ok(());
        }
        self.interrupted = true;
        match self.provider{
            Provider::Codex=>self.tracked(link,"turn/interrupt",json!({"threadId":self.native,"turnId":self.turn})).await,
            Provider::Claude=>claude::control(link,json!({"subtype":"interrupt"})).await,
            Provider::Acp{..}=>link.write(&json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":self.native}})).await,
        }
    }
    pub async fn send(
        &mut self,
        link: &mut Link,
        spec: &StartSpec,
        input: TurnInput,
    ) -> Result<Vec<SessionEvent>, Failure> {
        let content = crate::attachments::content(spec, &input, self.caps.images).await?;
        let (method, mut params) = match self.provider {
            Provider::Codex => {
                if let Some(turn) = &self.turn {
                    (
                        "turn/steer",
                        json!({"threadId":self.native,"expectedTurnId":turn}),
                    )
                } else {
                    let (approval, sandbox) = codex::policy(&self.mode)?;
                    let policy = match sandbox {
                        "workspace-write" => json!({"type":"workspaceWrite","networkAccess":false}),
                        "read-only" => json!({"type":"readOnly"}),
                        _ => json!({"type":"dangerFullAccess"}),
                    };
                    (
                        "turn/start",
                        json!({"threadId":self.native,"effort":self.effort,"model":self.model,"summary":"concise","approvalPolicy":approval,"sandboxPolicy":policy}),
                    )
                }
            }
            Provider::Acp { .. } => ("session/prompt", json!({"sessionId":self.native})),
            Provider::Claude => ("", json!({"role":"user"})),
        };
        if self.provider == Provider::Codex
            && (!input.attachments.is_empty() || input.handoff.is_some())
        {
            if self.user_inputs.len() >= 32 {
                return Err(Failure::Overloaded);
            }
            let id = uuid::Uuid::new_v4().to_string();
            params["clientUserMessageId"] = json!(id);
            self.user_inputs.insert(id, input.clone());
        }
        let header = if self.provider == Provider::Claude {
            json!({"type":"user","parent_tool_use_id":null,"session_id":self.native})
        } else {
            if self.outstanding.len() >= 64 {
                return Err(Failure::Overloaded);
            }
            let id = link.id();
            self.outstanding.insert(id, method.into());
            json!({"jsonrpc":"2.0","id":id,"method":method})
        };
        #[cfg(all(feature = "record", debug_assertions))]
        if let Some(rec) = &mut link.lines.recorder {
            rec.sent(&header)?
        }
        crate::attachments::write_prompt(&mut link.input, header, params, &self.provider, content)
            .await?;
        match self.provider {
            Provider::Codex => Ok(vec![]),
            _ => {
                let turn = TurnId(ulid::Ulid::new().to_string());
                let mut events = vec![];
                if self.turn.is_none() {
                    events.push(self.begin(turn.clone()))
                } else {
                    if self.queued.len() >= 32 {
                        return Err(Failure::Overloaded);
                    }
                    self.queued.push_back(turn.clone());
                }
                events.push(SessionEvent::Item(Item {
                    id: ItemId(turn.0.clone()),
                    turn,
                    seq: 0,
                    rev: 0,
                    status: ItemStatus::Done,
                    body: ItemBody::User {
                        text: input.text,
                        attachments: input.attachments,
                        handoff: input.handoff,
                    },
                }));
                Ok(events)
            }
        }
    }
}
pub(crate) fn valid_answer(req: &Request, a: &Answer) -> bool {
    match a {
        Answer::Option(id) => req.options.iter().any(|o| &o.native == id),
        Answer::Answers(rows) => {
            matches!(&req.kind,RequestKind::Question{questions} if rows.len()==questions.len() && rows.iter().zip(questions).all(|(row,q)|!row.is_empty() && row.len()<=if q.multiple{4}else{1} && row.iter().all(|s|!s.is_empty()&&s.len()<=2048)))
        }
        Answer::Cancel => true,
    }
}
pub(crate) fn questions(v: &V, claude: bool) -> Result<Vec<Question>, Failure> {
    let rows = v
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 3)
        .ok_or(Failure::Protocol)?;
    rows.iter()
        .map(|q| {
            if arr(&q["options"]).count() > 4 {
                return Err(Failure::Protocol);
            }
            Ok(Question {
                id: ident(&q[if claude { "question" } else { "id" }])?,
                text: cap(s(q, "question"), 2048),
                multiple: q["multiSelect"].as_bool().unwrap_or(false),
                options: arr(&q["options"])
                    .map(|o| QuestionChoice {
                        label: cap(s(o, "label"), 512),
                        description: o["description"].as_str().map(|s| cap(s, 1024)),
                    })
                    .collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn questions_keep_native_ids_and_reject_unrepresentable_shapes() {
        let q = json!({"id":"native-q","question":"Which?","options":[{"label":"One"}]});
        let rows = questions(&json!([q.clone()]), false).unwrap();
        assert_eq!(rows[0].id, "native-q");
        assert!(questions(&json!([q.clone(), q.clone(), q.clone(), q.clone()]), false).is_err());
        let mut too_many = q;
        too_many["options"] = json!([1, 2, 3, 4, 5]);
        assert!(questions(&json!([too_many]), false).is_err());
    }
}
