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
    used: Option<u64>,
    window: Option<u64>,
    cost: Option<f64>,
) -> SessionEvent {
    SessionEvent::Usage {
        input_tokens: input,
        output_tokens: output,
        context_used: used,
        context_window: window.filter(|w| *w > 0),
        cost_usd: cost.filter(|v| v.is_finite() && *v >= 0.),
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
    // Before the first stretch stand the names of the file.
    let mut within = !diff.lines().any(|l| l.starts_with("@@"));
    let (mut added, mut removed) = (0, 0);
    for line in diff.lines() {
        within |= line.starts_with("@@");
        added += u32::from(within && line.starts_with('+'));
        removed += u32::from(within && line.starts_with('-'));
    }
    FileDiff {
        path: cap(path, 4096),
        kind,
        added,
        removed,
        diff,
    }
}
pub(crate) fn replacement(old: &str, new: &str) -> String {
    let mut out = format!(
        "@@ -1,{} +1,{} @@\n",
        old.lines().count(),
        new.lines().count()
    );
    // What stays the same around a change is no change.
    let diff = similar::TextDiff::configure()
        .timeout(std::time::Duration::from_millis(100))
        .diff_lines(old, new);
    for change in diff.iter_all_changes() {
        out.push(match change.tag() {
            similar::ChangeTag::Equal => ' ',
            similar::ChangeTag::Delete => '-',
            similar::ChangeTag::Insert => '+',
        });
        let line = change.value();
        out.push_str(&cap(line.strip_suffix('\n').unwrap_or(line), TEXT));
        out.push('\n');
        if out.len() >= TEXT {
            return cap(&out, TEXT);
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
enum WriteJob {
    Frame(Vec<u8>, Option<SessionEvent>),
    Prompt {
        header: V,
        params: V,
        provider: Provider,
        content: Vec<crate::attachments::Part>,
    },
}
type Writing =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<process::Writer, Failure>> + Send>>;
pub(crate) struct Writes {
    writer: Option<process::Writer>,
    current: Option<Writing>,
    queue: VecDeque<(WriteJob, usize)>,
    bytes: usize,
    current_bytes: usize,
    writing_prompt: bool,
    settled: Option<SessionEvent>,
}
impl Writes {
    fn new(writer: process::Writer) -> Self {
        Self {
            writer: Some(writer),
            current: None,
            queue: VecDeque::new(),
            bytes: 0,
            current_bytes: 0,
            writing_prompt: false,
            settled: None,
        }
    }
    fn push(&mut self, job: WriteJob, weight: usize) -> Result<(), Failure> {
        if self.queue.len() >= 32 || self.bytes.saturating_add(weight) > LINE + 1 {
            return Err(Failure::Overloaded);
        }
        self.bytes += weight;
        self.queue.push_back((job, weight));
        Ok(())
    }
    pub fn pending(&self) -> bool {
        self.current.is_some() || !self.queue.is_empty()
    }
    pub async fn one(&mut self) -> Result<Option<SessionEvent>, Failure> {
        if self.current.is_none() {
            let Some((job, weight)) = self.queue.pop_front() else {
                return std::future::pending().await;
            };
            self.current_bytes = weight;
            self.writing_prompt = matches!(job, WriteJob::Prompt { .. });
            let mut writer = self.writer.take().ok_or(Failure::Protocol)?;
            let mut job = job;
            if let WriteJob::Frame(_, settled) = &mut job {
                self.settled = settled.take()
            }
            self.current = Some(Box::pin(async move {
                match job {
                    WriteJob::Frame(data, _) => {
                        writer
                            .write_all(&data)
                            .await
                            .map_err(|_| Failure::Protocol)?;
                        writer.flush().await.map_err(|_| Failure::Protocol)?;
                    }
                    WriteJob::Prompt {
                        header,
                        params,
                        provider,
                        content,
                    } => {
                        crate::attachments::write_prompt(
                            &mut writer,
                            header,
                            params,
                            &provider,
                            content,
                        )
                        .await?
                    }
                }
                Ok(writer)
            }));
        }
        let result = self.current.as_mut().expect("in-flight write").await;
        self.current = None;
        self.writing_prompt = false;
        self.bytes -= self.current_bytes;
        self.writer = Some(result?);
        Ok(self.settled.take())
    }
    pub fn prepare_stop(&mut self) -> bool {
        self.queue.retain(|(job, weight)| {
            if matches!(job, WriteJob::Prompt { .. }) {
                self.bytes -= weight;
                false
            } else {
                true
            }
        });
        // A partial JSON line can only be cancelled by closing stdin.
        !self.writing_prompt
    }
    pub async fn progress(&mut self) -> Result<SessionEvent, Failure> {
        loop {
            if let Some(event) = self.one().await? {
                return Ok(event);
            }
        }
    }
    pub async fn flush(&mut self, completed: &mut Vec<SessionEvent>) -> Result<(), Failure> {
        while self.pending() {
            completed.extend(self.one().await?);
        }
        Ok(())
    }
}
pub(crate) struct Link {
    pub step: SessionStep,
    pub opened: std::time::Instant,
    pub process: process::Process,
    pub input: Writes,
    pub lines: process::Lines<process::Reader>,
    pub stderr: ErrorOutput,
    serial: u64,
}
impl Link {
    pub async fn open(
        loc: &Located,
        spec: &StartSpec,
        (args, places): (Vec<String>, crate::setup::Places),
        log: Option<crate::diagnostics::SessionLog>,
    ) -> Result<Self, Failure> {
        let mut cmd = loc.command(spec.folder.clone());
        cmd.log = log;
        if spec.copy_of.is_some() {
            let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
            for (name, value) in [
                ("GIT_CONFIG_NOSYSTEM", "1"),
                ("GIT_CONFIG_GLOBAL", null),
                ("GIT_ATTR_NOSYSTEM", "1"),
                ("GIT_TERMINAL_PROMPT", "0"),
                ("GIT_ALLOW_PROTOCOL", ""),
                ("GIT_PAGER", "cat"),
                ("GIT_NO_LAZY_FETCH", "1"),
                ("GIT_CONFIG_COUNT", "5"),
                ("GIT_CONFIG_KEY_0", "core.hooksPath"),
                ("GIT_CONFIG_VALUE_0", null),
                ("GIT_CONFIG_KEY_1", "core.fsmonitor"),
                ("GIT_CONFIG_VALUE_1", "false"),
                ("GIT_CONFIG_KEY_2", "gc.auto"),
                ("GIT_CONFIG_VALUE_2", "0"),
                ("GIT_CONFIG_KEY_3", "maintenance.auto"),
                ("GIT_CONFIG_VALUE_3", "false"),
                ("GIT_CONFIG_KEY_4", "protocol.allow"),
                ("GIT_CONFIG_VALUE_4", "never"),
            ] {
                cmd.env.push((name.into(), value.into()));
            }
        }
        #[cfg(target_os = "macos")]
        {
            cmd.group_record.clone_from(&spec.group_record);
        }
        cmd.args.extend(args.into_iter().map(Into::into));
        for (name, place) in places {
            cmd.env.push((name.into(), place.into_os_string()));
        }
        if let Some(endpoint) = &spec.mcp {
            for (name, value) in &endpoint.env {
                if matches!(name.as_str(), "ZEPHIUM_GRANT" | "ZEPHIUM_CONTROL_CHANNEL") {
                    if name == "ZEPHIUM_CONTROL_CHANNEL" {
                        cmd.env.push((
                            "ZEPHIUM_CLI".into(),
                            endpoint.program.clone().into_os_string(),
                        ));
                    }
                    cmd.env.push((name.into(), value.into()));
                }
            }
        }
        let (process, input, output, error) = cmd.spawn_bounded().await?;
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
            opened: std::time::Instant::now(),
            step: SessionStep::Handshake("initialize"),
            process,
            input: Writes::new(input),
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
        self.frame(v, None)
    }
    fn frame(&mut self, v: &V, settled: Option<SessionEvent>) -> Result<(), Failure> {
        #[cfg(all(feature = "record", debug_assertions))]
        if let Some(rec) = &mut self.lines.recorder {
            rec.sent(v)?
        }
        let mut bytes = serde_json::to_vec(v).map_err(|_| Failure::Protocol)?;
        if bytes.len() > LINE {
            return Err(Failure::Protocol);
        }
        bytes.push(b'\n');
        let weight = bytes.capacity();
        self.input.push(WriteJob::Frame(bytes, settled), weight)
    }
    pub async fn next(&mut self) -> Result<Option<V>, Failure> {
        tokio::select! {
            value = self.lines.next() => value,
            result = self.input.progress() => Err(result.err().unwrap_or(Failure::Protocol)),
        }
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
        method: &'static str,
        params: V,
        backlog: &mut Vec<V>,
    ) -> Result<V, Failure> {
        self.step = SessionStep::Handshake(method);
        let id = self.rpc(method, params).await?;
        let mut bytes = None;
        loop {
            let v = self.next().await?.ok_or(Failure::Protocol)?;
            if v["id"] == id && v.get("method").is_none() {
                return v.get("result").cloned().ok_or(Failure::Protocol);
            }
            let used = bytes
                .get_or_insert_with(|| backlog.iter().map(|v| v.to_string().len()).sum::<usize>());
            *used += v.to_string().len();
            if backlog.len() >= 256 || *used > HISTORY {
                return Err(Failure::Overloaded);
            }
            backlog.push(v);
        }
    }
}
pub(crate) struct Pending {
    pub request: Request,
    pub wire_id: V,
    pub answering: bool,
    pub params: V,
}
/// Asked for and not needed: a refusal means only that it can't.
#[derive(Clone, Copy)]
pub(crate) enum Optional {
    Limits,
    Skills,
    Compact,
}
enum Outstanding {
    Method(String),
    Steer {
        turn: TurnId,
        client: String,
        input: TurnInput,
    },
}
impl From<&str> for Outstanding {
    fn from(method: &str) -> Self {
        Self::Method(method.into())
    }
}
pub(crate) struct Driver {
    pub(crate) embedded_context: bool,
    pub provider: Provider,
    pub folder: std::path::PathBuf,
    pub native: NativeId,
    pub parent: Option<NativeId>,
    pub caps: Capabilities,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: ModeId,
    pub turn: Option<TurnId>,
    pub requests: HashMap<RequestId, Pending>,
    pub interrupted: bool,
    pub held_interrupt: bool,
    outstanding: HashMap<u64, Outstanding>,
    pub backlog: Vec<V>,
    pub history: Vec<Item>,
    pub user_inputs: HashMap<String, TurnInput>,
    pub unknown: u64,
    pub context_used: Option<u64>,
    pub model_config: String,
    pub effort_config: String,
    pub mode_config: Option<String>,
    pub messages: HashMap<String, String>,
    pub chunk: Option<(String, ItemId)>,
    pub queued: VecDeque<TurnId>,
    pub scoped_edits: std::collections::HashSet<ItemId>,
    /// What it said it comes with, for the log, and whether that is known.
    pub brings: Option<String>,
    pub known: bool,
    /// Whether the commands it offers have been told.
    pub offered: bool,
    /// Facts to tell with the next events.
    pub facts: Vec<Known>,
    /// Answers to write without anybody deciding anything.
    pub replies: Vec<V>,
    optional: HashMap<u64, Optional>,
    /// Requests whose refusal ends the session, as going on would mean working
    /// with more leave than the person chose.
    pub strict: std::collections::HashSet<String>,
    /// Threads of sub-agents, and the item each stands under.
    pub children: HashMap<String, ItemId>,
    pub limits: Vec<Limit>,
    /// The last thing Claude said, as it names it.
    pub point: Option<String>,
}
impl Driver {
    pub fn new(spec: &StartSpec) -> Self {
        Self {
            embedded_context: false,
            provider: spec.provider.clone(),
            folder: spec.folder.clone(),
            native: NativeId(String::new()),
            parent: None,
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
            context_used: None,
            model_config: String::new(),
            effort_config: String::new(),
            mode_config: None,
            messages: Default::default(),
            chunk: None,
            queued: VecDeque::new(),
            scoped_edits: Default::default(),
            brings: None,
            known: false,
            offered: false,
            facts: vec![],
            replies: vec![],
            optional: HashMap::new(),
            strict: Default::default(),
            children: HashMap::new(),
            limits: vec![],
            point: None,
        }
    }
    pub fn awaiting_reply(&self) -> bool {
        !self.outstanding.is_empty()
    }
    pub fn started(&self) -> SessionEvent {
        SessionEvent::Started {
            native: self.native.clone(),
            parent: self.parent.clone(),
            model: self.model.clone(),
            mode: Some(self.mode.clone()).filter(|m| !m.0.is_empty()),
            capabilities: self.caps.clone(),
        }
    }
    pub fn begin(&mut self, turn: TurnId) -> SessionEvent {
        self.context_used = None;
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
            parent: None,
        })
    }
    pub fn end(&mut self, outcome: TurnOutcome) -> Vec<SessionEvent> {
        self.interrupted = false;
        self.held_interrupt = false;
        self.scoped_edits.clear();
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
        if options.len() > 64
            || options.iter().enumerate().any(|(i, o)| {
                o.native.is_empty() || options[..i].iter().any(|prev| prev.native == o.native)
            })
        {
            return Err(Failure::Protocol);
        }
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
                answering: false,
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
    ) -> Result<(), Failure> {
        let pending = self.requests.get_mut(id).ok_or(Failure::Protocol)?;
        let said = (self.provider == Provider::Codex)
            .then(|| codex::said_as_answer(pending, answer))
            .flatten();
        if let Some(text) = said {
            if !valid_answer(&pending.request, answer) {
                return Err(Failure::Protocol);
            }
            pending.answering = true;
            return self.say_into_turn(link, id, text);
        }
        let response = match self.provider {
            Provider::Codex => codex::answer(pending, answer)?,
            Provider::Claude => claude::answer(pending, answer)?,
            Provider::Acp { .. } => acp::answer(pending, answer)?,
        };
        let event = SessionEvent::RequestSettled {
            id: id.clone(),
            outcome: if matches!(answer, Answer::Cancel) {
                RequestOutcome::Cancelled
            } else {
                RequestOutcome::Answered
            },
        };
        link.frame(&response, Some(event))?;
        pending.answering = true;
        Ok(())
    }
    fn say_into_turn(
        &mut self,
        link: &mut Link,
        asked: &RequestId,
        text: String,
    ) -> Result<(), Failure> {
        let turn = self.turn.clone().ok_or(Failure::Protocol)?;
        if self.outstanding.len() >= 64 || self.user_inputs.len() >= 32 {
            return Err(Failure::Overloaded);
        }
        let client = uuid::Uuid::new_v4().to_string();
        let input = TurnInput {
            text,
            ..Default::default()
        };
        let id = link.id();
        let call = json!({"jsonrpc":"2.0","id":id,"method":"turn/steer","params":{
            "threadId":self.native,"expectedTurnId":turn,"clientUserMessageId":client,
            "input":[{"type":"text","text":input.text,"text_elements":[]}],
        }});
        let settled = SessionEvent::RequestSettled {
            id: asked.clone(),
            outcome: RequestOutcome::Answered,
        };
        link.frame(&call, Some(settled))?;
        self.user_inputs.insert(client.clone(), input.clone());
        self.outstanding.insert(
            id,
            Outstanding::Steer {
                turn,
                client,
                input,
            },
        );
        Ok(())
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
    pub async fn optional(
        &mut self,
        link: &mut Link,
        method: &str,
        params: V,
        what: Optional,
    ) -> Result<(), Failure> {
        if self.optional.len() < 16 {
            let id = link.rpc(method, params).await?;
            self.optional.insert(id, what);
        }
        Ok(())
    }
    pub async fn receive(&mut self, link: &mut Link, v: V) -> Result<Vec<SessionEvent>, Failure> {
        let mut events = self.answered(link, v).await?;
        for reply in std::mem::take(&mut self.replies) {
            link.write(&reply).await?;
        }
        events.extend(self.facts.drain(..).map(SessionEvent::Known));
        Ok(events)
    }
    async fn answered(&mut self, link: &mut Link, v: V) -> Result<Vec<SessionEvent>, Failure> {
        if let Some(what) = v["id"]
            .as_u64()
            .filter(|_| v.get("method").is_none())
            .and_then(|id| self.optional.remove(&id))
        {
            return Ok(codex::optional(self, what, &v));
        }
        if let Some(method) = v["id"]
            .as_u64()
            .filter(|_| v.get("method").is_none())
            .and_then(|id| self.outstanding.remove(&id))
        {
            let method = match method {
                Outstanding::Steer {
                    turn,
                    client,
                    input,
                } => {
                    if v.get("error").is_some() {
                        self.user_inputs.remove(&client);
                        let mut item = input.user_item(turn, ItemStatus::Declined);
                        item.id = ItemId(client);
                        return Ok(vec![SessionEvent::Item(item)]);
                    }
                    return Ok(vec![]);
                }
                Outstanding::Method(method) => method,
            };
            if v.get("error").is_some() {
                return Err(Failure::Protocol);
            }
            if method == "session/set_config_option" && v["result"]["configOptions"].is_array() {
                acp::configs(self, &v["result"]["configOptions"])?;
                return Ok(vec![self.started()]);
            }
            if method == "session/prompt" {
                let outcome = match s(&v["result"], "stopReason") {
                    "end_turn" => TurnOutcome::Completed,
                    "cancelled" => TurnOutcome::Interrupted,
                    "max_tokens" | "max_turn_requests" => {
                        TurnOutcome::Failed(Failure::UsageLimit { resets_at: None })
                    }
                    _ => TurnOutcome::Failed(Failure::Protocol),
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
            Provider::Claude=>claude::control(link,json!({"subtype":"interrupt"})).await.map(drop),
            Provider::Acp{..}=>link.write(&json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":self.native}})).await,
        }
    }
    pub async fn send(
        &mut self,
        link: &mut Link,
        spec: &StartSpec,
        input: &TurnInput,
        admitted: Option<TurnId>,
        steer: Option<TurnId>,
    ) -> Result<Vec<SessionEvent>, Failure> {
        if let Some(turn) = &steer
            && self.turn.as_ref() != Some(turn)
        {
            let mut item = input.user_item(turn.clone(), ItemStatus::Declined);
            item.id = ItemId(uuid::Uuid::new_v4().to_string());
            return Ok(vec![SessionEvent::Item(item)]);
        }
        let content =
            crate::attachments::content(spec, input, self.caps.images, self.embedded_context)
                .await?;
        let (method, mut params) = match self.provider {
            Provider::Codex => {
                if let Some(turn) = &steer {
                    (
                        "turn/steer",
                        json!({"threadId":self.native,"expectedTurnId":turn}),
                    )
                } else {
                    let (approval, sandbox) = codex::policy(&self.mode)?;
                    let mut turn = json!({"threadId":self.native,"effort":self.effort,"model":self.model,"summary":"concise","approvalPolicy":approval,"approvalsReviewer":"user"});
                    let (key, within) = codex::within(sandbox, true);
                    turn[key] = within;
                    ("turn/start", turn)
                }
            }
            Provider::Acp { .. } => ("session/prompt", json!({"sessionId":self.native})),
            Provider::Claude => ("", json!({"role":"user"})),
        };
        if self.provider == Provider::Codex
            && steer.is_none()
            && let Some(model) = &self.model
        {
            let mode = if self.mode.0 == "plan" {
                "plan"
            } else {
                "default"
            };
            params["collaborationMode"] = json!({"mode":mode,"settings":{"model":model,"reasoning_effort":self.effort,"developer_instructions":null}});
        }
        if self.provider == Provider::Codex
            && (steer.is_some() || !input.attachments.is_empty() || input.handoff.is_some())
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
            let request = if let Some(turn) = steer {
                Outstanding::Steer {
                    turn,
                    client: s(&params, "clientUserMessageId").into(),
                    input: input.clone(),
                }
            } else {
                Outstanding::from(method)
            };
            self.outstanding.insert(id, request);
            json!({"jsonrpc":"2.0","id":id,"method":method})
        };
        #[cfg(all(feature = "record", debug_assertions))]
        if let Some(rec) = &mut link.lines.recorder {
            rec.sent(&header)?
        }
        let weight = content
            .iter()
            .map(|part| match part {
                crate::attachments::Part::Json(v) => v.to_string().len(),
                crate::attachments::Part::Image { .. } => size_of::<crate::attachments::Part>(),
            })
            .sum::<usize>()
            + header.to_string().len()
            + params.to_string().len();
        link.input.push(
            WriteJob::Prompt {
                header,
                params,
                provider: self.provider.clone(),
                content,
            },
            weight,
        )?;
        match self.provider {
            Provider::Codex => Ok(vec![]),
            _ => {
                let turn = admitted.unwrap_or_else(|| TurnId(ulid::Ulid::new().to_string()));
                let mut events = vec![];
                if self.turn.is_none() {
                    events.push(self.begin(turn.clone()))
                } else {
                    if self.queued.len() >= 32 {
                        return Err(Failure::Overloaded);
                    }
                    self.queued.push_back(turn.clone());
                }
                events.push(SessionEvent::Item(input.user_item(turn, ItemStatus::Done)));
                Ok(events)
            }
        }
    }
}
impl TurnInput {
    pub(crate) fn user_item(&self, turn: TurnId, status: ItemStatus) -> Item {
        Item {
            id: ItemId(turn.0.clone()),
            turn,
            seq: 0,
            rev: 0,
            status,
            parent: None,
            body: ItemBody::User {
                text: self.text.clone(),
                attachments: self.attachments.clone(),
                handoff: self.handoff.clone(),
            },
        }
    }
}
impl Request {
    pub fn accepts(&self, answer: &Answer) -> bool {
        valid_answer(self, answer)
    }
}
pub(crate) fn valid_answer(req: &Request, a: &Answer) -> bool {
    match a {
        Answer::Option(id) => {
            !id.is_empty() && req.options.iter().filter(|o| &o.native == id).count() == 1
        }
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
        .enumerate()
        .map(|(index, q)| {
            let key = if claude { "question" } else { "id" };
            if rows[..index].iter().any(|other| other[key] == q[key])
                || s(q, "question").trim().is_empty()
                || q["isSecret"] == true
            {
                return Err(Failure::Protocol);
            }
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
