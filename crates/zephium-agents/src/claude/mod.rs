use crate::{bounds::*, protocol::*, *};
use serde_json::{json, Value as V};

pub(crate) fn rejects_stdio(stderr: &str) -> bool {
    stderr.contains("permission-prompt-tool")
        && ["unknown", "unrecognized", "invalid", "unsupported"]
            .iter()
            .any(|s| stderr.contains(s))
}
pub(crate) fn permission_mode(mode: &ModeId) -> Result<&'static str, Failure> {
    match mode.0.as_str() {
        "ask" | "default" | "manual" => Ok("default"),
        "edits" | "acceptEdits" => Ok("acceptEdits"),
        "plan" => Ok("plan"),
        "auto" => Ok("auto"),
        "full_access" | "bypassPermissions" => Ok("bypassPermissions"),
        _ => Err(Failure::Protocol),
    }
}
pub(crate) fn args(
    spec: &StartSpec,
    native: &NativeId,
    fallback: bool,
) -> Result<Vec<String>, Failure> {
    let tool = if fallback {
        "mcp__zephium__permission"
    } else {
        "stdio"
    };
    let mut args = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--permission-prompt-tool",
        tool,
        "--permission-mode",
        permission_mode(&spec.mode)?,
    ]
    .map(str::to_owned)
    .to_vec();
    let mcp = if let Some(server) = &spec.mcp {
        args.push("--allowedTools".into());
        args.push(
            server
                .tools()
                .map(|name| format!("mcp__zephium__{name}"))
                .collect::<Vec<_>>()
                .join(","),
        );
        json!({"zephium":endpoint(spec)})
    } else {
        json!({})
    };
    args.extend(["--mcp-config".into(), json!({"mcpServers":mcp}).to_string()]);
    match &spec.launch {
        Launch::New { .. } => args.extend(["--session-id".into(), native.0.clone()]),
        Launch::Continue(id) => args.extend(["--resume".into(), id.0.clone()]),
        Launch::Fork(id) => args.extend(["--resume".into(), id.0.clone(), "--fork-session".into()]),
        Launch::ForkAt { native, point } => args.extend([
            "--resume".into(),
            native.0.clone(),
            "--fork-session".into(),
            "--resume-session-at".into(),
            point.clone(),
        ]),
    }
    for (flag, v) in [("--model", &spec.model), ("--effort", &spec.effort)] {
        if let Some(v) = v {
            args.extend([flag.into(), v.clone()])
        }
    }
    Ok(args)
}
pub(crate) async fn control(link: &mut Link, request: V) -> Result<String, Failure> {
    let id = format!("z{}", link.id());
    link.write(&json!({"type":"control_request","request_id":id,"request":request}))
        .await?;
    Ok(id)
}
/// What it calls the model it takes by itself.
pub(crate) const OWN: &str = "default";

/// Its first answer, which says what it can do. What else it says meanwhile
/// goes into the backlog.
pub(crate) async fn initialize(link: &mut Link, backlog: &mut Vec<V>) -> Result<V, Failure> {
    let id = control(link, json!({"subtype":"initialize"})).await?;
    loop {
        let v = link.next().await?.ok_or(Failure::Protocol)?;
        if v["type"] == "control_response" && v["response"]["request_id"] == id {
            return match v["response"]["subtype"] == "success" {
                true => Ok(v),
                false => Err(Failure::Protocol),
            };
        }
        if backlog.len() >= 64 || v.to_string().len() > TEXT {
            return Err(Failure::Overloaded);
        }
        backlog.push(v)
    }
}

/// What it can do, by that answer.
pub(crate) fn can(r: &V) -> Capabilities {
    let models = arr(&r["models"]).take(100).map(|m| ModelChoice {
        id: field(&m["value"], 512),
        label: field(&m["displayName"], 512),
        about: field(&m["description"], 512),
        efforts: vec![],
    });
    let mut models: Vec<_> = models.collect();
    if models.is_empty() {
        models.push(ModelChoice {
            id: OWN.into(),
            label: "Default".into(),
            about: String::new(),
            efforts: vec![],
        })
    }
    Capabilities {
        fork: true,
        images: true,
        plan_mode: true,
        resume_after_restart: true,
        compact: true,
        rewind: true,
        modes: vec![
            mode("ask", "Ask"),
            mode("edits", "Edits"),
            mode("plan", "Plan"),
            mode("auto", "Auto"),
            mode("full_access", "Full access"),
        ],
        models,
        efforts: ["low", "medium", "high", "xhigh", "max"]
            .into_iter()
            .map(String::from)
            .collect(),
        ..Default::default()
    }
}

pub(crate) async fn start(d: &mut Driver, link: &mut Link) -> Result<(), Failure> {
    let v = initialize(link, &mut d.backlog).await?;
    if let Some(id) = v["session_id"].as_str() {
        d.native = NativeId(ident(&json!(id))?)
    }
    let r = &v["response"]["response"];
    d.caps = can(r);
    let offered: Vec<_> = arr(&r["commands"])
        .filter(|c| !s(c, "name").is_empty())
        .take(OFFERS)
        .map(|c| Offer {
            name: cap(s(c, "name").trim_start_matches('/'), 128),
            about: cap(s(c, "description"), 240),
            skill: false,
        })
        .collect();
    if !offered.is_empty() {
        d.offered = true;
        d.facts.push(Known::Offered(offered));
    }
    Ok(())
}
fn tool(name: &str, input: &V, parent: Option<ItemId>) -> ItemBody {
    match name {
        "Bash" => ItemBody::Command {
            command: field(&input["command"], TEXT),
            cwd: field(&input["cwd"], 4096),
            output_tail: String::new(),
            exit_code: None,
            duration_ms: None,
        },
        "Edit" | "MultiEdit" | "Write" => {
            let diff = if name == "Write" {
                replacement("", s(input, "content"))
            } else if name == "MultiEdit" {
                let mut out = String::new();
                for e in arr(&input["edits"]).take(FILES) {
                    out.push_str(&replacement(s(e, "old_string"), s(e, "new_string")));
                    if out.len() >= TEXT {
                        break;
                    }
                }
                out
            } else {
                replacement(s(input, "old_string"), s(input, "new_string"))
            };
            ItemBody::FileChange {
                files: vec![file(
                    s(input, "file_path"),
                    if name == "Write" {
                        FileChangeKind::Add
                    } else {
                        FileChangeKind::Update
                    },
                    diff,
                )],
            }
        }
        "TodoWrite" => plan(&input["todos"], "content"),
        "Agent" | "Task" => ItemBody::Subagent {
            label: field(&input["description"], 512),
            parent,
        },
        "Glob" | "Grep" | "WebSearch" => ItemBody::Search {
            query: field(input.get("pattern").unwrap_or(&input["query"]), TOOL_INPUT),
        },
        _ => ItemBody::Tool {
            server: None,
            name: cap(name, 256),
            input: field(input, TOOL_INPUT),
            result: String::new(),
            error: false,
        },
    }
}
pub(crate) fn assistant_items(turn: &TurnId, v: &V) -> Result<Vec<Item>, Failure> {
    let m = &v["message"];
    let msg = ident(&m["id"])?;
    let parent = v["parent_tool_use_id"]
        .as_str()
        .map(|s| ItemId(cap(s, 512)));
    let mut events = vec![];
    for (n, b) in arr(&m["content"]).take(256).enumerate() {
        let mut id = ItemId(format!("{msg}/{n}"));
        let mut status = ItemStatus::Done;
        let body = match s(b, "type") {
            "text" => ItemBody::Agent {
                markdown: field(&b["text"], TEXT),
            },
            "thinking" => ItemBody::Reasoning {
                summary: field(&b["thinking"], TEXT),
            },
            "tool_use" => {
                id = ItemId(ident(&b["id"])?);
                status = ItemStatus::Running;
                tool(s(b, "name"), &b["input"], parent.clone())
            }
            _ => continue,
        };
        events.push(Item {
            id,
            turn: turn.clone(),
            seq: 0,
            rev: 0,
            body,
            status,
            parent: parent.clone().map(Box::new),
        })
    }
    Ok(events)
}
pub(crate) fn receive(d: &mut Driver, v: &V) -> Result<Vec<SessionEvent>, Failure> {
    let event = match s(v, "type") {
        "system" if v["subtype"] == "init" => {
            d.native = NativeId(ident(&v["session_id"])?);
            d.model = v["model"].as_str().map(|s| cap(s, 512));
            // It says so at each turn. Once is enough.
            if !std::mem::replace(&mut d.known, true) {
                d.brings = Some(crate::found::told(v));
            }
            // Its own word counts: it can leave a plan by itself.
            if let Some(told) = v["permissionMode"].as_str() {
                d.mode = ModeId(match told {
                    "default" => "ask".into(),
                    "acceptEdits" => "edits".into(),
                    "bypassPermissions" => "full_access".into(),
                    other => cap(other, 64),
                });
            }
            let skills: std::collections::HashSet<_> =
                arr(&v["skills"]).filter_map(V::as_str).collect();
            // Names alone, where the handshake told nothing more.
            if !std::mem::replace(&mut d.offered, true) {
                let named: Vec<_> = arr(&v["slash_commands"])
                    .filter_map(V::as_str)
                    .take(OFFERS)
                    .map(|name| Offer {
                        name: cap(name, 128),
                        about: String::new(),
                        skill: skills.contains(name),
                    })
                    .collect();
                if !named.is_empty() {
                    d.facts.push(Known::Offered(named));
                }
            }
            let mut events = vec![d.started()];
            if arr(&v["mcp_servers"]).any(|m| m["name"] == "zephium" && m["status"] == "failed") {
                events.push(d.item(
                    ItemId("zephium-mcp".into()),
                    ItemBody::Notice {
                        level: Level::Warning,
                        text: "Zephium's browser tools didn't start in this session, so the agent works without them. Restart the session to try again.".into(),
                    },
                    ItemStatus::Done,
                ))
            }
            return Ok(events);
        }
        "stream_event" => {
            let e = &v["event"];
            let parent = s(v, "parent_tool_use_id");
            if parent.len() > 512 {
                return Err(Failure::Protocol);
            }
            let n = e["index"].as_u64().unwrap_or(0);
            match s(e, "type") {
                "message_start" => {
                    if d.messages.len() >= 64 && !d.messages.contains_key(parent) {
                        return Err(Failure::Overloaded);
                    }
                    d.messages
                        .insert(parent.into(), ident(&e["message"]["id"])?);
                    return Ok(vec![]);
                }
                "message_stop" => {
                    d.messages.remove(parent);
                    return Ok(vec![]);
                }
                "content_block_start" => {
                    let b = &e["content_block"];
                    let body = match s(b, "type") {
                        "thinking" => ItemBody::Reasoning {
                            summary: field(&b["thinking"], TEXT),
                        },
                        "text" => ItemBody::Agent {
                            markdown: field(&b["text"], TEXT),
                        },
                        _ => return Ok(vec![]),
                    };
                    let mut item = d.item(
                        ItemId(format!(
                            "{}/{n}",
                            d.messages.get(parent).ok_or(Failure::Protocol)?
                        )),
                        body,
                        ItemStatus::Running,
                    );
                    if let SessionEvent::Item(item) = &mut item {
                        item.parent = under(parent);
                    }
                    item
                }
                "content_block_delta" => {
                    let delta = &e["delta"];
                    let text = match s(delta, "type") {
                        "text_delta" => s(delta, "text"),
                        "thinking_delta" => s(delta, "thinking"),
                        _ => return Ok(vec![]),
                    };
                    SessionEvent::Delta {
                        item: ItemId(format!(
                            "{}/{n}",
                            d.messages.get(parent).ok_or(Failure::Protocol)?
                        )),
                        append: cap(text, TEXT),
                    }
                }
                _ => return Ok(vec![]),
            }
        }
        "assistant" => {
            if v["parent_tool_use_id"].is_null() {
                if let Some(point) = v["uuid"].as_str().filter(|p| p.len() <= 128) {
                    d.point = Some(point.to_owned());
                }
                let u = &v["message"]["usage"];
                if let Some(input) = u["input_tokens"].as_u64() {
                    d.context_used = Some(
                        input
                            .saturating_add(u["cache_creation_input_tokens"].as_u64().unwrap_or(0))
                            .saturating_add(u["cache_read_input_tokens"].as_u64().unwrap_or(0))
                            .saturating_add(u["output_tokens"].as_u64().unwrap_or(0)),
                    );
                }
            }
            let turn = d.turn.clone().unwrap_or_else(|| TurnId("history".into()));
            return Ok(assistant_items(&turn, v)?
                .into_iter()
                .map(SessionEvent::Item)
                .collect());
        }
        "user" => {
            let mut out = vec![];
            for b in arr(&v["message"]["content"])
                .filter(|b| b["type"] == "tool_result")
                .take(256)
            {
                let failed = b["is_error"] == true;
                let id = ident(&b["tool_use_id"])?;
                d.facts.extend(crate::pictures::found(&id, &b["content"]));
                let mut item = d.item(
                    ItemId(id),
                    ItemBody::Tool {
                        server: None,
                        name: String::new(),
                        input: String::new(),
                        result: result_text(&b["content"]),
                        error: failed,
                    },
                    if failed {
                        ItemStatus::Failed
                    } else {
                        ItemStatus::Done
                    },
                );
                if let SessionEvent::Item(item) = &mut item {
                    item.parent = under(s(v, "parent_tool_use_id"));
                }
                out.push(item)
            }
            return Ok(out);
        }
        "result" => {
            let u = &v["usage"];
            let count = |key| u[key].as_u64().unwrap_or(0);
            if u["input_tokens"].is_u64() {
                d.facts.push(Known::Spent {
                    input: count("input_tokens")
                        .saturating_add(count("cache_creation_input_tokens"))
                        .saturating_add(count("cache_read_input_tokens")),
                    cached: count("cache_read_input_tokens"),
                    output: count("output_tokens"),
                    reasoning: 0,
                    duration_ms: v["duration_ms"].as_u64(),
                });
            }
            if let Some((turn, point)) = d.turn.clone().zip(d.point.clone()) {
                d.facts.push(Known::Point { turn, point });
            }
            let mut out = vec![usage(
                u["input_tokens"].as_u64().unwrap_or(0),
                u["output_tokens"].as_u64().unwrap_or(0),
                d.context_used,
                v["modelUsage"]
                    .as_object()
                    .and_then(|models| {
                        d.model.as_ref().and_then(|id| models.get(id)).or_else(|| {
                            if models.len() == 1 {
                                models.values().next()
                            } else {
                                None
                            }
                        })
                    })
                    .and_then(|u| u["contextWindow"].as_u64()),
                v["total_cost_usd"].as_f64(),
            )];
            let outcome = if d.interrupted {
                TurnOutcome::Interrupted
            } else if v["subtype"] == "success" && v["is_error"] != true {
                TurnOutcome::Completed
            } else {
                let errors = format!(
                    "{} {} {}",
                    field(&v["result"], 2048),
                    field(&v["errors"], 2048),
                    s(v, "subtype")
                )
                .to_lowercase();
                TurnOutcome::Failed(
                    if errors.contains("rate_limit") || errors.contains("usage limit") {
                        Failure::UsageLimit { resets_at: None }
                    } else if errors.contains("enospc")
                        || errors.contains("no space left on device")
                    {
                        Failure::Storage
                    } else if errors.contains("connection error")
                        || errors.contains("network is unreachable")
                        || errors.contains("econnreset")
                    {
                        Failure::Offline
                    } else if errors.contains("authentication") || errors.contains("not logged in")
                    {
                        Failure::SignedOut
                    } else {
                        Failure::Protocol
                    },
                )
            };
            out.extend(d.end(outcome));
            if let Some(turn) = d.queued.pop_front() {
                out.push(d.begin(turn))
            }
            return Ok(out);
        }
        "system" if v["subtype"] == "compact_boundary" => {
            d.facts.push(Known::Compacted);
            d.item(
                ItemId(ulid::Ulid::new().to_string()),
                ItemBody::Notice {
                    level: Level::Info,
                    text: crate::codex::SUMMED_UP.into(),
                },
                ItemStatus::Done,
            )
        }
        "rate_limit_event" if v["rate_limit_info"]["status"] != "rejected" => {
            limit(d, &v["rate_limit_info"]);
            return Ok(vec![]);
        }
        "rate_limit_event" => {
            limit(d, &v["rate_limit_info"]);
            return Ok(d.end(TurnOutcome::Failed(Failure::UsageLimit {
                resets_at: v["rate_limit_info"]["resetsAt"]
                    .as_i64()
                    .map(|n| n.to_string()),
            })));
        }
        "system" if v["subtype"] == "api_retry" => d.item(
            ItemId(ulid::Ulid::new().to_string()),
            ItemBody::Notice {
                level: Level::Warning,
                text: "Retrying provider request".into(),
            },
            ItemStatus::Done,
        ),
        "control_request" => {
            let p = &v["request"];
            if p["subtype"] != "can_use_tool" {
                // Told that it can't be done here, it goes on.
                d.unknown += 1;
                if let Ok(id) = ident(&v["request_id"]) {
                    d.replies.push(json!({"type":"control_response","response":{"subtype":"error","request_id":id,"error":"Zephium does not answer this request"}}));
                }
                return Ok(vec![]);
            }
            let input = &p["input"];
            let name = s(p, "tool_name");
            let kind = match name {
                "AskUserQuestion" => RequestKind::Question {
                    questions: questions(&input["questions"], true)?,
                },
                "ExitPlanMode" => RequestKind::Plan {
                    markdown: field(&input["plan"], TEXT),
                },
                _ => RequestKind::Tool {
                    name: cap(name, 256),
                    title: cap(
                        &[
                            s(p, "title"),
                            s(p, "description"),
                            s(p, "decision_reason"),
                            s(p, "blocked_path"),
                        ]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                        2048,
                    ),
                    // Whoever is asked must see all of it.
                    input: field(input, TEXT),
                },
            };
            let mut opts = vec![];
            if name != "AskUserQuestion" {
                opts.push(option("allow", "Allow once", OptionKind::AllowOnce));
                if let Some(rules) = session_suggestions(p) {
                    opts.push(option(
                        "allowForSession",
                        &format!("Allow for session · {}", field(&json!(rules), TOOL_INPUT)),
                        OptionKind::AllowSession,
                    ))
                }
            }
            opts.extend([
                option("deny", "Deny", OptionKind::Deny),
                option("denyAndStop", "Deny and stop", OptionKind::DenyAndStop),
            ]);
            return d.request(
                &v["request_id"],
                p,
                kind,
                opts,
                p["tool_use_id"].as_str().map(|s| ItemId(cap(s, 512))),
            );
        }
        "control_cancel_request" => {
            let id = RequestId(format!("s:{}", ident(&v["request_id"])?));
            if d.requests.remove(&id).is_none() {
                return Ok(vec![]);
            }
            SessionEvent::RequestSettled {
                id,
                outcome: RequestOutcome::Cancelled,
            }
        }
        "control_response" if v["response"]["subtype"] == "error" => {
            if d.strict.contains(s(&v["response"], "request_id")) {
                return Err(Failure::Protocol);
            }
            d.item(
                ItemId(ulid::Ulid::new().to_string()),
                ItemBody::Notice {
                    level: Level::Warning,
                    text: "Claude did not take that change.".into(),
                },
                ItemStatus::Done,
            )
        }
        _ => {
            d.unknown += 1;
            return Ok(vec![]);
        }
    };
    Ok(vec![event])
}
fn under(parent: &str) -> Option<Box<ItemId>> {
    (!parent.is_empty()).then(|| Box::new(ItemId(cap(parent, 512))))
}
/// Only what it says itself: the window it names, and how full where it says.
fn limit(d: &mut Driver, info: &V) {
    let name = s(info, "rateLimitType");
    if name.is_empty() {
        return;
    }
    let name = cap(name, 64);
    let limit = Limit {
        used_percent: info["utilization"]
            .as_f64()
            .filter(|u| u.is_finite() && *u >= 0.)
            .map(|u| (u * 100.).min(100.) as u8),
        resets_at: info["resetsAt"].as_i64(),
        window_minutes: None,
        name,
    };
    d.limits.retain(|l| l.name != limit.name);
    if d.limits.len() < 8 {
        d.limits.push(limit);
        d.facts.push(Known::Limits(d.limits.clone()));
    }
}
fn session_suggestions(params: &V) -> Option<&Vec<V>> {
    let rules = params["permission_suggestions"].as_array()?;
    (params
        .get("suppress_always_allow_rule")
        .is_none_or(|v| v == false)
        && !rules.is_empty()
        && rules.iter().all(|r| r["destination"] == "session"))
    .then_some(rules)
}
pub(crate) fn answer(p: &Pending, a: &Answer) -> Result<V, Failure> {
    if !valid_answer(&p.request, a) {
        return Err(Failure::Protocol);
    }
    let mut input = p.params["input"].clone();
    let r = match a {
        Answer::Answers(rows) => {
            let RequestKind::Question { questions } = &p.request.kind else {
                return Err(Failure::Protocol);
            };
            input["answers"] = json!(questions
                .iter()
                .zip(rows)
                .map(|(q, row)| (q.id.clone(), row.join(", ")))
                .collect::<std::collections::BTreeMap<_, _>>());
            json!({"behavior":"allow","updatedInput":input})
        }
        Answer::Option(id) if id == "allowForSession" => {
            json!({"behavior":"allow","updatedInput":input,"updatedPermissions":session_suggestions(&p.params).ok_or(Failure::Protocol)?})
        }
        Answer::Option(id) if id == "allow" => json!({"behavior":"allow","updatedInput":input}),
        Answer::Option(id) if id == "denyAndStop" => {
            json!({"behavior":"deny","message":"Declined in Zephium","interrupt":true})
        }
        _ => json!({"behavior":"deny","message":"Declined in Zephium"}),
    };
    Ok(
        json!({"type":"control_response","response":{"subtype":"success","request_id":p.wire_id,"response":r}}),
    )
}

pub(crate) fn result_text(content: &V) -> String {
    if let Some(text) = content.as_str() {
        return tail(text, TEXT);
    }
    let mut result = String::new();
    for block in arr(content) {
        if let Some(text) = block["text"].as_str() {
            if !result.is_empty() {
                result.push('\n')
            }
            result.push_str(text);
        }
    }
    tail(&result, TEXT)
}
