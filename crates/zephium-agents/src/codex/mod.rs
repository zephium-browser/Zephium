use crate::{bounds::*, protocol::*, *};
use serde_json::{json, Value as V};

pub(crate) fn policy(mode: &ModeId) -> Result<(&'static str, &'static str), Failure> {
    match mode.0.as_str() {
        // It asks before it changes anything, or runs what does more than look.
        "ask" => Ok(("untrusted", "workspace-write")),
        // Free in its folder, and asks for all beyond it.
        "edits" => Ok(("on-request", "workspace-write")),
        "plan" | "read_only" | "read-only" => Ok(("on-request", "read-only")),
        "full_access" | "full-access" => Ok(("never", "danger-full-access")),
        _ => Err(Failure::Protocol),
    }
}
/// What its commands may touch, as a thread or a turn is told of it.
pub(crate) fn within(sandbox: &str, turn: bool) -> (&'static str, V) {
    // Here it is a box of ours, which also says what may be read. The other
    // system has not been tried with one: there it can read everything.
    #[cfg(target_os = "macos")]
    let told = {
        let _ = turn;
        ("permissions", json!(crate::reads::named(sandbox)))
    };
    #[cfg(not(target_os = "macos"))]
    let told = match (turn, sandbox) {
        (false, _) => ("sandbox", json!(sandbox)),
        (true, "workspace-write") => (
            "sandboxPolicy",
            json!({"type":"workspaceWrite","networkAccess":false,"excludeSlashTmp":true}),
        ),
        (true, "read-only") => ("sandboxPolicy", json!({"type":"readOnly"})),
        (true, _) => ("sandboxPolicy", json!({"type":"dangerFullAccess"})),
    };
    told
}
pub(crate) fn args(spec: &StartSpec) -> Result<Vec<String>, Failure> {
    let mut args = vec![];
    if let Some(m) = &spec.mcp {
        for tool in m.tools() {
            args.extend([
                "-c".into(),
                format!("mcp_servers.zephium.tools.{tool}.approval_mode=\"approve\""),
            ]);
        }
        let fields = [
            ("command", toml::Value::try_from(&m.program)),
            ("args", toml::Value::try_from(&m.args)),
            (
                "env",
                toml::Value::try_from(
                    m.env
                        .iter()
                        .cloned()
                        .collect::<std::collections::BTreeMap<_, _>>(),
                ),
            ),
        ];
        for (key, value) in fields {
            args.extend([
                "-c".into(),
                format!(
                    "mcp_servers.zephium.{key}={}",
                    value.map_err(|_| Failure::Protocol)?
                ),
            ]);
        }
    }
    args.extend(crate::setup::codex(spec));
    args.extend([
        "-c".into(),
        "sandbox_workspace_write.network_access=false".into(),
        "-c".into(),
        "sandbox_workspace_write.exclude_slash_tmp=true".into(),
        "app-server".into(),
    ]);
    Ok(args)
}
pub(crate) async fn initialize(link: &mut Link, backlog: &mut Vec<V>) -> Result<(), Failure> {
    link.call("initialize",json!({"clientInfo":{"name":"zephium","title":"Zephium","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}),backlog).await?;
    link.write(&json!({"jsonrpc":"2.0","method":"initialized"}))
        .await
}
pub(crate) async fn start(
    d: &mut Driver,
    link: &mut Link,
    spec: &StartSpec,
    load_history: bool,
    resuming: impl std::future::Future<Output = Result<(), Failure>>,
) -> Result<(), Failure> {
    initialize(link, &mut d.backlog).await?;
    let account = link
        .call(
            "account/read",
            json!({"refreshToken":false}),
            &mut d.backlog,
        )
        .await?;
    if account["account"].is_null() && account["requiresOpenaiAuth"] == true {
        return Err(Failure::SignedOut);
    }
    let list = link
        .call("model/list", json!({"limit":100}), &mut d.backlog)
        .await?;
    let own = link
        .call(
            "config/read",
            json!({"cwd":spec.folder,"includeLayers":false}),
            &mut d.backlog,
        )
        .await?;
    let (approval, sandbox) = policy(&spec.mode)?;
    let mut params = json!({"cwd":spec.folder,"approvalPolicy":approval,"model":spec.model});
    let (key, within) = within(sandbox, false);
    params[key] = within.clone();
    // The person answers. Without this another model may say yes for them.
    params["approvalsReviewer"] = json!("user");
    params["config"] = crate::setup::servers_off(&own["config"], spec)?;
    // What a project wrote down is left out with the rest of what it brings.
    if let Some(words) = crate::setup::written(&spec.folder, &spec.provider) {
        let theirs = own["config"]["developer_instructions"].as_str();
        let theirs = theirs.map(|w| format!("{w}\n\n")).unwrap_or_default();
        params["developerInstructions"] = json!(theirs + &words);
    }
    let method = match &spec.launch {
        Launch::New { .. } => "thread/start",
        Launch::Continue(id) => {
            params["threadId"] = json!(id);
            "thread/resume"
        }
        Launch::Fork(id) => {
            params["threadId"] = json!(id);
            "thread/fork"
        }
        Launch::ForkAt { native, point } => {
            params["threadId"] = json!(native);
            params["lastTurnId"] = json!(point);
            "thread/fork"
        }
    };
    if !matches!(spec.launch, Launch::New { .. }) {
        params["excludeTurns"] = json!(true);
        resuming.await?
    }
    let result = link.call(method, params, &mut d.backlog).await?;
    // An older one does not know the box and would go on without a word.
    if key == "permissions" && result["activePermissionProfile"]["id"] != within {
        return Err(Failure::BelowFloor);
    }
    d.native = NativeId(ident(&result["thread"]["id"])?);
    let thread = &result["thread"];
    d.parent = ident(&thread["parentThreadId"])
        .or_else(|_| ident(&thread["source"]["subAgent"]["thread_spawn"]["parent_thread_id"]))
        .ok()
        .map(NativeId);
    if load_history && !matches!(spec.launch, Launch::New { .. }) {
        d.history = history(link, &d.native, &mut d.backlog, ITEMS, true).await?;
    }
    d.model = result["model"]
        .as_str()
        .map(|s| cap(s, 512))
        .or_else(|| spec.model.clone());
    d.caps = able(&list, d.model.as_deref()).can;
    d.optional(link, "account/rateLimits/read", json!({}), Optional::Limits)
        .await?;
    let folders = json!({"cwds":[spec.folder]});
    d.optional(link, "skills/list", folders, Optional::Skills)
        .await
}

fn efforts(model: &V) -> Vec<String> {
    let each = arr(&model["supportedReasoningEfforts"]).take(16);
    each.filter_map(|e| e["reasoningEffort"].as_str().map(|s| cap(s, 64)))
        .collect()
}

/// What it can do, by its list of models and the one that is to be used.
pub(crate) fn able(list: &V, model: Option<&str>) -> Able {
    let models: Vec<_> = arr(&list["data"]).take(100).collect();
    let named = models.iter().find(|m| m["model"].as_str() == model);
    let own = || models.iter().find(|m| m["isDefault"] == true);
    let selected = named.or_else(own);
    let can = Capabilities {
        steer: true,
        plan_mode: true,
        fork: true,
        images: selected.is_none_or(|m| arr(&m["inputModalities"]).any(|v| v == "image")),
        resume_after_restart: true,
        compact: true,
        rewind: true,
        modes: vec![
            mode("ask", "Ask"),
            mode("edits", "Edits"),
            mode("plan", "Plan"),
            mode("read_only", "Read only"),
            mode("full_access", "Full access"),
        ],
        efforts: selected.map(|m| efforts(m)).unwrap_or_default(),
        models: models
            .iter()
            .map(|m| ModelChoice {
                id: cap(s(m, "model"), 512),
                label: cap(s(m, "displayName"), 512),
                about: cap(s(m, "description"), 512),
                efforts: efforts(m),
            })
            .collect(),
    };
    Able {
        can,
        model: selected.map(|m| cap(s(m, "model"), 512)),
    }
}
pub(crate) async fn history(
    link: &mut Link,
    native: &NativeId,
    backlog: &mut Vec<V>,
    limit: usize,
    latest: bool,
) -> Result<Vec<Item>, Failure> {
    let mut items = Vec::new();
    let mut bytes = 0;
    let mut params =
        json!({"threadId":native,"limit":1,"sortDirection":if latest {"desc"} else {"asc"}});
    while items.len() < limit {
        // One item per page keeps unrelated large outputs out of the same protocol line.
        let page = link
            .call("thread/items/list", params.clone(), backlog)
            .await?;
        let rows = page["data"].as_array().ok_or(Failure::Protocol)?;
        if rows.len() > 1 {
            return Err(Failure::Protocol);
        }
        let Some(row) = rows.first() else { break };
        let value = &row["item"];
        let item = Item {
            id: ItemId(ident(&value["id"])?),
            turn: TurnId(ident(&row["turnId"])?),
            seq: items.len() as u64 + 1,
            rev: 1,
            status: match s(value, "status") {
                "failed" => ItemStatus::Failed,
                "declined" => ItemStatus::Declined,
                "inProgress" => ItemStatus::Interrupted,
                _ => ItemStatus::Done,
            },
            body: body(value),
            parent: None,
        };
        bytes += serde_json::to_vec(&item)
            .map_err(|_| Failure::Protocol)?
            .len();
        if bytes > HISTORY {
            break;
        }
        items.push(item);
        if page["nextCursor"].is_null() {
            break;
        }
        let cursor = page["nextCursor"]
            .as_str()
            .filter(|c| !c.is_empty() && c.len() <= 4096)
            .ok_or(Failure::Protocol)?;
        if params["cursor"] == cursor {
            return Err(Failure::Protocol);
        }
        params["cursor"] = json!(cursor);
    }
    if latest {
        items.reverse()
    }
    Ok(items)
}
pub(crate) fn body(v: &V) -> ItemBody {
    match s(v, "type") {
        "userMessage" => ItemBody::User {
            // The words come first. What else is told goes along with them and
            // was not said by the person.
            text: arr(&v["content"])
                .find_map(|b| b["text"].as_str())
                .map_or_else(String::new, |t| cap(t, TEXT)),
            attachments: vec![],
            handoff: None,
        },
        "agentMessage" => ItemBody::Agent {
            markdown: field(&v["text"], TEXT),
        },
        "reasoning" => ItemBody::Reasoning {
            summary: cap(
                &arr(&v["summary"])
                    .filter_map(V::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
                TEXT,
            ),
        },
        "commandExecution" => ItemBody::Command {
            command: field(&v["command"], TEXT),
            cwd: field(&v["cwd"], 4096),
            output_tail: tail(s(v, "aggregatedOutput"), TEXT),
            exit_code: v["exitCode"].as_i64().and_then(|n| n.try_into().ok()),
            duration_ms: v["durationMs"].as_u64(),
        },
        "fileChange" => ItemBody::FileChange {
            files: arr(&v["changes"])
                .take(FILES)
                .map(|f| {
                    let from = s(f, "path");
                    let dest = f["kind"]["move_path"].as_str();
                    let kind = match s(&f["kind"], "type") {
                        "add" => FileChangeKind::Add,
                        "delete" => FileChangeKind::Delete,
                        _ => dest.map_or(FileChangeKind::Update, |_| FileChangeKind::Move {
                            from: cap(from, 4096),
                        }),
                    };
                    let diff = field(&f["diff"], TEXT);
                    let diff = match kind {
                        FileChangeKind::Add => whole('+', &diff),
                        FileChangeKind::Delete => whole('-', &diff),
                        _ => diff,
                    };
                    file(dest.unwrap_or(from), kind, diff)
                })
                .collect(),
        },
        "mcpToolCall" | "dynamicToolCall" => ItemBody::Tool {
            server: v["server"].as_str().map(|s| cap(s, 256)),
            name: field(&v["tool"], 256),
            input: field(&v["arguments"], TOOL_INPUT),
            result: field(
                v.get("result")
                    .or_else(|| v.get("contentItems"))
                    .unwrap_or(&v["error"]),
                TOOL_RESULT,
            ),
            error: !v["error"].is_null() || v["success"] == false,
        },
        "webSearch" => ItemBody::Search {
            query: field(&v["query"], TOOL_INPUT),
        },
        "contextCompaction" => ItemBody::Notice {
            level: Level::Info,
            text: SUMMED_UP.into(),
        },
        "imageView" | "imageGeneration" => ItemBody::Tool {
            server: None,
            name: field(&v["type"], 256),
            input: field(v.get("path").unwrap_or(&v["revisedPrompt"]), TOOL_INPUT),
            result: String::new(),
            error: !v["failure"].is_null(),
        },
        "plan" => ItemBody::Plan {
            entries: vec![PlanEntry {
                text: field(&v["text"], TEXT),
                status: PlanStatus::Pending,
            }],
        },
        "collabToolCall" | "collabAgentToolCall" | "subAgentActivity" => ItemBody::Subagent {
            label: field(v.get("tool").unwrap_or(&v["agentPath"]), 512),
            parent: None,
        },
        other => ItemBody::Notice {
            level: Level::Info,
            text: cap(other, 128),
        },
    }
}
pub(crate) async fn receive(
    d: &mut Driver,
    link: &mut Link,
    v: &V,
) -> Result<Vec<SessionEvent>, Failure> {
    let method = s(v, "method");
    let p = &v["params"];
    let mut under = None;
    if p.get("threadId").is_some() && p["threadId"] != d.native.0 {
        under = d.children.get(s(p, "threadId")).cloned();
        // Of a sub-agent: what it does, and what it asks the person.
        if under.is_none() || !(method.starts_with("item/") || method == "serverRequest/resolved") {
            return Ok(vec![]);
        }
    }
    if v.get("id").is_some() && !method.is_empty() {
        return request(d, link, v, method, p).await;
    }
    let event = match method {
        "turn/started" => {
            let ev = d.begin(TurnId(ident(&p["turn"]["id"])?));
            if d.held_interrupt {
                d.held_interrupt = false;
                d.interrupt(link).await?
            }
            ev
        }
        "turn/completed" => {
            if !d.turn.as_ref().is_some_and(|t| p["turn"]["id"] == t.0) {
                return Ok(vec![]);
            }

            if let Some(turn) = d.turn.clone() {
                let point = turn.0.clone();
                d.facts.push(Known::Point { turn, point });
            }
            return Ok(d.end(match s(&p["turn"], "status") {
                "completed" => TurnOutcome::Completed,
                "interrupted" => TurnOutcome::Interrupted,
                _ => TurnOutcome::Failed(failure(&p["turn"]["error"])),
            }));
        }
        "item/started" | "item/completed" => {
            let i = &p["item"];
            let status = if method == "item/started" {
                ItemStatus::Running
            } else {
                match s(i, "status") {
                    "failed" => ItemStatus::Failed,
                    "declined" => ItemStatus::Declined,
                    _ => ItemStatus::Done,
                }
            };
            let id = ItemId(ident(&i["id"])?);
            d.scoped_edits.remove(&id);
            if method == "item/started" && i["type"] == "fileChange" {
                track_edit(d, &id, p, &i["changes"])?;
            }
            let mut normalized = body(i);
            if s(i, "type") == "userMessage" {
                if let Some(input) = d.user_inputs.get(s(i, "clientId")) {
                    normalized = ItemBody::User {
                        text: input.text.clone(),
                        attachments: input.attachments.clone(),
                        handoff: input.handoff.clone(),
                    };
                }
                if method == "item/completed" {
                    d.user_inputs.remove(s(i, "clientId"));
                }
            }
            // What a sub-agent was told is not something the person said.
            if under.is_some() && i["type"] == "userMessage" {
                return Ok(vec![]);
            }
            children(d, i, &id);
            let done = method == "item/completed";
            let mut item = d.item(id.clone(), normalized, status);
            if let SessionEvent::Item(item) = &mut item {
                item.parent = under.clone().map(Box::new);
            }
            if done {
                let blocks = i["result"].get("content").unwrap_or(&i["contentItems"]);
                d.facts.extend(crate::pictures::found(&id.0, blocks));
                let path = i["path"].as_str().or(i["savedPath"].as_str());
                if matches!(s(i, "type"), "imageView" | "imageGeneration") {
                    let folder = d.folder.clone();
                    d.facts
                        .extend(path.and_then(|p| crate::pictures::file(&id.0, p, &folder)));
                }
                if i["type"] == "contextCompaction" {
                    d.facts.push(Known::Compacted);
                }
            }
            if method == "item/completed"
                && d.turn.as_ref().is_some_and(|t| p["turnId"] == t.0)
                && !d.requests.contains_key(&RequestId(format!("s:{}", id.0)))
                && let Some(questions) = asked_on_the_way(i)
            {
                let mut events = vec![item];
                let kind = RequestKind::Question { questions };
                events.extend(d.request(&i["id"], p, kind, vec![], Some(id))?);
                return Ok(events);
            }
            item
        }
        "item/fileChange/patchUpdated" => {
            let id = ItemId(ident(&p["itemId"])?);
            d.scoped_edits.remove(&id);
            track_edit(d, &id, p, &p["changes"])?;
            d.item(
                id,
                body(&json!({"type":"fileChange","changes":p["changes"]})),
                ItemStatus::Running,
            )
        }
        "item/agentMessage/delta"
        | "item/reasoning/summaryTextDelta"
        | "item/commandExecution/outputDelta"
        | "item/plan/delta" => SessionEvent::Delta {
            item: ItemId(ident(&p["itemId"])?),
            append: if method == "item/commandExecution/outputDelta" {
                tail(s(p, "delta"), TEXT)
            } else {
                field(&p["delta"], TEXT)
            },
        },
        "item/reasoning/summaryPartAdded" => {
            if p["summaryIndex"].as_u64().unwrap_or(0) == 0 {
                return Ok(vec![]);
            }
            SessionEvent::Delta {
                item: ItemId(ident(&p["itemId"])?),
                append: "\n\n".into(),
            }
        }
        "account/rateLimits/updated" => {
            merge_limits(d, &p["rateLimits"]);
            return Ok(vec![]);
        }
        "turn/plan/updated" => d.item(
            ItemId(format!("plan-{}", ident(&p["turnId"])?)),
            plan(&p["plan"], "step"),
            ItemStatus::Done,
        ),
        "turn/diff/updated" => SessionEvent::TurnDiff {
            turn: TurnId(ident(&p["turnId"])?),
            diff: field(&p["diff"], TURN_DIFF),
        },
        "thread/tokenUsage/updated" => {
            let u = &p["tokenUsage"];
            let last = &u["last"];
            let count = |key| last[key].as_u64().unwrap_or(0);
            if last["inputTokens"].is_u64() {
                d.facts.push(Known::Spent {
                    input: count("inputTokens"),
                    cached: count("cachedInputTokens"),
                    output: count("outputTokens"),
                    reasoning: count("reasoningOutputTokens"),
                    duration_ms: None,
                });
            }
            usage(
                u["total"]["inputTokens"].as_u64().unwrap_or(0),
                u["total"]["outputTokens"].as_u64().unwrap_or(0),
                u["last"]["totalTokens"].as_u64(),
                u["modelContextWindow"].as_u64(),
                None,
            )
        }
        "error" => {
            if p["willRetry"] == true {
                d.item(
                    ItemId(ulid::Ulid::new().to_string()),
                    ItemBody::Notice {
                        level: Level::Warning,
                        text: field(&p["error"]["message"], 2048),
                    },
                    ItemStatus::Done,
                )
            } else {
                return Ok(d.end(TurnOutcome::Failed(failure(&p["error"]))));
            }
        }
        "serverRequest/resolved" => {
            let wire = &p["requestId"];
            let id = d
                .requests
                .iter()
                .find(|(_, r)| &r.wire_id == wire)
                .map(|(k, _)| k.clone());
            if let Some(id) = id {
                d.requests.remove(&id);
                SessionEvent::RequestSettled {
                    id,
                    outcome: RequestOutcome::Cancelled,
                }
            } else {
                return Ok(vec![]);
            }
        }
        _ => {
            d.unknown += 1;
            return Ok(vec![]);
        }
    };
    Ok(vec![event])
}
pub(crate) const SUMMED_UP: &str = "The earlier talk was summed up to make room.";
/// Remembers which threads a sub-agent item speaks of.
fn children(d: &mut Driver, item: &V, id: &ItemId) {
    let threads = arr(&item["receiverThreadIds"]).chain([&item["agentThreadId"]]);
    for thread in threads.filter_map(|t| ident(t).ok()) {
        if d.children.len() < 64 && thread != d.native.0 {
            d.children.entry(thread).or_insert_with(|| id.clone());
        }
    }
}
fn merge_limits(d: &mut Driver, told: &V) {
    let mut changed = false;
    for name in ["primary", "secondary"] {
        let window = &told[name];
        let Some(used) = window["usedPercent"].as_u64() else {
            continue;
        };
        let limit = Limit {
            name: name.into(),
            used_percent: Some(used.min(100) as u8),
            resets_at: window["resetsAt"].as_i64(),
            window_minutes: window["windowDurationMins"].as_u64(),
        };
        d.limits.retain(|l| l.name != name);
        d.limits.push(limit);
        changed = true;
    }
    if changed {
        d.facts.push(Known::Limits(d.limits.clone()));
    }
}
/// The reply to something that was asked for and can be done without.
pub(crate) fn optional(d: &mut Driver, what: Optional, v: &V) -> Vec<SessionEvent> {
    let result = v.get("result").filter(|_| v.get("error").is_none());
    let mut events = vec![];
    match (what, result) {
        (Optional::Limits, Some(result)) => merge_limits(d, &result["rateLimits"]),
        (Optional::Skills, Some(result)) => {
            let skills = arr(&result["data"])
                .flat_map(|e| arr(&e["skills"]))
                .filter(|k| k["enabled"] != false && !s(k, "name").is_empty())
                .take(OFFERS)
                .map(|k| Offer {
                    name: cap(s(k, "name"), 128),
                    about: cap(
                        k["shortDescription"]
                            .as_str()
                            .unwrap_or(s(k, "description")),
                        240,
                    ),
                    skill: true,
                })
                .collect();
            d.facts.push(Known::Offered(skills));
        }
        (Optional::Compact, None) => {
            d.caps.compact = false;
            events.push(d.started());
            events.push(d.item(
                ItemId(ulid::Ulid::new().to_string()),
                ItemBody::Notice {
                    level: Level::Info,
                    text: "This version can't sum up the talk when asked.".into(),
                },
                ItemStatus::Done,
            ));
        }
        _ => {}
    }
    events.extend(d.facts.drain(..).map(SessionEvent::Known));
    events
}
/// A question it asks with its words and goes on, waiting or not. Nothing on
/// the wire is open for it: the answer is said into the turn.
fn asked_on_the_way(item: &V) -> Option<Vec<Question>> {
    if item["type"] != "agentMessage" || item["delivery"] != "async" {
        return None;
    }
    let rows = item["questions"].as_array()?;
    if rows.is_empty() || rows.len() > 3 {
        return None;
    }
    rows.iter()
        .enumerate()
        .map(|(n, q)| {
            let text = q["title"].as_str().filter(|t| !t.trim().is_empty())?;
            let options: Vec<_> = arr(&q["options"]).collect();
            let options = options.iter().map(|o| {
                let label = o.as_str().filter(|o| !o.trim().is_empty())?;
                Some(QuestionChoice {
                    label: cap(label, 512),
                    description: None,
                })
            });
            let options: Vec<_> = options.collect::<Option<_>>()?;
            (options.len() <= 4).then(|| Question {
                id: n.to_string(),
                text: cap(text, 2048),
                multiple: false,
                options,
            })
        })
        .collect()
}
/// What is said into the turn as the answer to such a question. None where a
/// request of the wire is answered.
pub(crate) fn said_as_answer(p: &Pending, a: &Answer) -> Option<String> {
    asked_on_the_way(&p.params["item"])?;
    let (RequestKind::Question { questions }, Answer::Answers(rows)) = (&p.request.kind, a) else {
        return Some("I leave that open. Decide it yourself.".into());
    };
    let one = questions.len() == 1;
    let lines = questions.iter().zip(rows).map(|(q, row)| {
        let row = row.join(", ");
        if one {
            row
        } else {
            format!("{} {row}", q.text)
        }
    });
    Some(lines.collect::<Vec<_>>().join("\n"))
}
fn failure(e: &V) -> Failure {
    match e["codexErrorInfo"].as_str() {
        Some("usageLimitExceeded") => Failure::UsageLimit { resets_at: None },
        Some("unauthorized") => Failure::SignedOut,
        _ if e["codexErrorInfo"].get("httpConnectionFailed").is_some()
            || e["codexErrorInfo"]
                .get("responseStreamDisconnected")
                .is_some() =>
        {
            Failure::Offline
        }
        _ if s(e, "message").contains("No space left on device") => Failure::Storage,
        _ => Failure::Protocol,
    }
}
fn decision(v: &V) -> Option<RequestOption> {
    Some(match v.as_str() {
        Some("accept") => option("accept", "Allow once", OptionKind::AllowOnce),
        Some("acceptForSession") => option(
            "acceptForSession",
            "Allow for session",
            OptionKind::AllowSession,
        ),
        Some("decline") => option("decline", "Decline", OptionKind::Deny),
        Some("cancel") => option("cancel", "Cancel", OptionKind::Cancel),
        _ if v.get("acceptWithExecpolicyAmendment").is_some() => option(
            "acceptWithExecpolicyAmendment",
            "Always allow this command",
            OptionKind::AllowAlways,
        ),
        _ => return None,
    })
}
/// A file that came or went as a change of all its lines. It is told as its
/// words alone, and some of these may look like lines of a change.
fn whole(sign: char, words: &str) -> String {
    let lines = words.lines().count();
    let mut out = match sign {
        '+' => format!("@@ -0,0 +1,{lines} @@\n"),
        _ => format!("@@ -1,{lines} +0,0 @@\n"),
    };
    if words.starts_with(out.trim_end()) {
        return words.to_owned();
    }
    for line in words.lines() {
        out.push(sign);
        out.push_str(line);
        out.push('\n');
    }
    out
}
fn scope_path(path: &str) -> bool {
    !path.is_empty() && path.len() <= 4096 && !path.chars().any(char::is_control)
}
fn track_edit(d: &mut Driver, id: &ItemId, p: &V, changes: &V) -> Result<(), Failure> {
    let Some(changes) = changes.as_array() else {
        return Ok(());
    };
    if p["threadId"] == d.native.0
        && d.turn.as_ref().is_some_and(|t| p["turnId"] == t.0)
        && !changes.is_empty()
        && changes.len() <= FILES
        && changes.iter().all(|f| {
            f["diff"].is_string()
                && scope_path(s(f, "path"))
                && matches!(s(&f["kind"], "type"), "add" | "update" | "delete")
                && (f["kind"]["move_path"].is_null()
                    || (f["kind"]["type"] == "update"
                        && f["kind"]["move_path"].as_str().is_some_and(scope_path)))
        })
    {
        if d.scoped_edits.len() >= ITEMS {
            return Err(Failure::Overloaded);
        }
        d.scoped_edits.insert(id.clone());
    }
    Ok(())
}
pub(crate) fn scope_edit(request: &mut Request, d: &Driver, history: &crate::history::History) {
    let RequestKind::Edit { files, diff, .. } = &mut request.kind else {
        return;
    };
    let p = &d.requests[&request.id].params;
    let changes = request
        .item
        .as_ref()
        .filter(|id| d.scoped_edits.contains(id))
        .and_then(|id| history.edit(id, p["turnId"].as_str()?));
    if let Some(changes) = changes {
        let mut patch = String::new();
        for f in changes {
            if let FileChangeKind::Move { from } = &f.kind {
                files.push(from.clone())
            }
            files.push(f.path.clone());
            if patch.len() < TEXT {
                patch.push_str(&f.diff);
                patch.push('\n');
            }
        }
        *diff = Some(cap(&patch, TEXT));
    }
    if files.is_empty()
        || !(p["grantRoot"].is_null() || p["grantRoot"].as_str().is_some_and(scope_path))
        || p["threadId"] != d.native.0
        || !d.turn.as_ref().is_some_and(|t| p["turnId"] == t.0)
    {
        request
            .options
            .retain(|o| matches!(o.kind, OptionKind::Deny | OptionKind::Cancel));
    }
}
/// Whether a question is about its command and nothing else: no way out to the
/// network, no more rights, and nothing that is not known here.
fn alone(p: &V) -> bool {
    let known = [
        "availableDecisions",
        "command",
        "commandActions",
        "cwd",
        "itemId",
        "proposedExecpolicyAmendment",
        "reason",
        "startedAtMs",
        "threadId",
        "turnId",
    ];
    p.as_object().is_some_and(|all| {
        all.iter().all(|(key, value)| match key.as_str() {
            "kind" => value == "command",
            // Elsewhere than on this computer the folder is another one.
            "environmentId" => value.is_null() || value == "local",
            key => value.is_null() || known.contains(&key),
        })
    })
}
async fn request(
    d: &mut Driver,
    link: &mut Link,
    v: &V,
    method: &str,
    p: &V,
) -> Result<Vec<SessionEvent>, Failure> {
    let item = p.get("itemId").map(ident).transpose()?.map(ItemId);
    let reason = p["reason"].as_str().map(|s| cap(s, 2048));
    let default_options = || {
        ["accept", "acceptForSession", "decline", "cancel"]
            .iter()
            .filter_map(|s| decision(&json!(s)))
            .collect::<Vec<_>>()
    };
    let (kind, opts) = match method {
        "item/commandExecution/requestApproval" => {
            let opts = if let Some(choices) = p["availableDecisions"].as_array() {
                choices.iter().filter_map(decision).collect()
            } else {
                let mut opts = default_options();
                if p["proposedExecpolicyAmendment"].is_array() {
                    opts.push(option(
                        "acceptWithExecpolicyAmendment",
                        "Always allow this command",
                        OptionKind::AllowAlways,
                    ))
                }
                opts
            };
            (
                RequestKind::Command {
                    command: field(&p["command"], TEXT),
                    cwd: field(&p["cwd"], 4096),
                    reason,
                    alone: alone(p),
                },
                opts,
            )
        }
        "item/fileChange/requestApproval" => {
            let root = p["grantRoot"].as_str().filter(|s| scope_path(s));
            let reason = match (root, reason) {
                (Some(root), Some(text)) => Some(format!("grantRoot = {root}\n{text}")),
                (Some(root), None) => Some(format!("grantRoot = {root}")),
                (_, reason) => reason,
            };
            (
                RequestKind::Edit {
                    files: vec![],
                    diff: None,
                    reason,
                },
                default_options(),
            )
        }
        "item/permissions/requestApproval" => (
            RequestKind::Permission {
                summary: field(&p["permissions"], TOOL_INPUT),
            },
            vec![
                option("turn", "Allow for turn", OptionKind::AllowOnce),
                option("session", "Allow for session", OptionKind::AllowSession),
                option("decline", "Decline", OptionKind::Deny),
            ],
        ),
        "item/tool/requestUserInput" | "tool/requestUserInput" => (
            RequestKind::Question {
                questions: questions(&p["questions"], false)?,
            },
            vec![],
        ),
        "mcpServer/elicitation/request" => {
            if p["mode"] == "form" || p.get("requestedSchema").is_some() {
                link.write(&json!({"jsonrpc":"2.0","id":v["id"],"result":{"action":"decline"}}))
                    .await?;
                return Ok(vec![]);
            }
            (
                RequestKind::Elicitation {
                    message: field(&p["message"], 2048),
                },
                vec![
                    option("accept", "Accept", OptionKind::AllowOnce),
                    option("decline", "Decline", OptionKind::Deny),
                ],
            )
        }
        _ => {
            d.unknown += 1;
            link.write(&json!({"jsonrpc":"2.0","id":v["id"],"error":{"code":-32601,"message":"Unsupported method"}})).await?;
            return Ok(vec![]);
        }
    };
    d.request(&v["id"], p, kind, opts, item)
}
pub(crate) fn answer(p: &Pending, a: &Answer) -> Result<V, Failure> {
    // No request of the wire stands behind a question asked on the way.
    if !valid_answer(&p.request, a) || asked_on_the_way(&p.params["item"]).is_some() {
        return Err(Failure::Protocol);
    }
    let choice = if let Answer::Option(s) = a {
        s
    } else {
        "cancel"
    };
    let result = match &p.request.kind {
        RequestKind::Permission { .. } => {
            if choice == "turn" || choice == "session" {
                json!({"permissions":p.params["permissions"],"scope":choice})
            } else {
                json!({"permissions":{}})
            }
        }
        RequestKind::Elicitation { .. } => {
            json!({"action":if choice=="accept"{"accept"}else{"decline"}})
        }
        RequestKind::Question { questions } => {
            let mut map = serde_json::Map::new();
            if let Answer::Answers(rows) = a {
                for (q, row) in questions.iter().zip(rows) {
                    map.insert(q.id.clone(), json!({"answers":row}));
                }
            }
            json!({"answers":map})
        }
        _ => {
            let value = if choice == "acceptWithExecpolicyAmendment" {
                arr(&p.params["availableDecisions"]).find(|v|v.get(choice).is_some()).cloned().unwrap_or_else(||json!({"acceptWithExecpolicyAmendment":{"execpolicy_amendment":p.params["proposedExecpolicyAmendment"]}}))
            } else {
                json!(choice)
            };
            json!({"decision":value})
        }
    };
    Ok(json!({"jsonrpc":"2.0","id":p.wire_id,"result":result}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_new_or_gone_changes_in_all_its_lines() {
        let words = "<style>\n  a { top: 0 }\n- one\n+++ two\n--- three\n\n</style>\n";
        let told = |kind: &str| {
            let change = json!({"path": "a.html", "kind": {"type": kind}, "diff": words});
            match body(&json!({"type": "fileChange", "changes": [change]})) {
                ItemBody::FileChange { files } => files[0].clone(),
                other => panic!("{other:?}"),
            }
        };
        let (came, went) = (told("add"), told("delete"));
        assert_eq!((came.added, came.removed), (7, 0));
        assert_eq!((went.added, went.removed), (0, 7));
        let lines = came.diff.lines().skip(1);
        assert!(lines.eq(words.lines().map(|l| format!("+{l}"))));
    }

    #[test]
    fn a_question_that_carries_more_than_its_command_is_not_alone() {
        let asks = |more: V| {
            let mut p = json!({
                "threadId": "t", "turnId": "u", "itemId": "i", "startedAtMs": 1,
                "command": "ls", "cwd": "/a", "commandActions": [], "reason": "To look",
                "approvalId": null, "environmentId": null, "networkApprovalContext": null,
                "proposedExecpolicyAmendment": ["ls"], "proposedNetworkPolicyAmendments": null,
            });
            for (key, value) in more.as_object().unwrap() {
                p[key] = value.clone();
            }
            alone(&p)
        };
        assert!(asks(json!({})));
        assert!(asks(json!({"kind": "command", "environmentId": "local"})));
        for more in [
            json!({"kind": "stdin"}),
            json!({"approvalId": "a"}),
            json!({"environmentId": "far"}),
            json!({"networkApprovalContext": {"host": "a.example", "protocol": "https"}}),
            json!({"proposedNetworkPolicyAmendments": []}),
            json!({"additionalPermissions": {"fileSystem": {"read": ["/"]}}}),
            json!({"whatComesLater": false}),
        ] {
            assert!(!asks(more.clone()), "{more}");
        }
    }

    #[test]
    fn what_goes_along_is_not_shown_as_said() {
        let told = json!({"type":"userMessage","content":[
            {"type":"text","text":"What does it hold?"},
            {"type":"text","text":"The person took back your last change."},
        ]});
        assert!(matches!(body(&told), ItemBody::User { text, .. } if text == "What does it hold?"));
    }
}
