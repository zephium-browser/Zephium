pub(crate) mod presets;
use crate::{bounds::*, protocol::*, *};
use serde_json::{json, Value as V};

pub(crate) async fn initialize(link: &mut Link, backlog: &mut Vec<V>) -> Result<V, Failure> {
    let v=link.call("initialize",json!({"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false},"clientInfo":{"name":"zephium","version":env!("CARGO_PKG_VERSION")}}),backlog).await?;
    if v["protocolVersion"] != 1 {
        return Err(Failure::Protocol);
    }
    Ok(v["agentCapabilities"].clone())
}
pub(crate) fn configs(d: &mut Driver, opts: &V) -> Result<(), Failure> {
    for option in arr(opts).take(64) {
        let category = s(option, "category");
        if !matches!(category, "model" | "mode" | "thought_level") || !option["options"].is_array()
        {
            continue;
        }
        let config = ident(&option["id"])?;
        let mut choices = vec![];
        for value in arr(&option["options"])
            .take(128)
            .flat_map(|group| {
                group["options"]
                    .as_array()
                    .map_or(std::slice::from_ref(group), Vec::as_slice)
            })
            .take(128)
        {
            let id = ident(&value["value"])?;
            if choices.iter().any(|choice: &ModelChoice| choice.id == id) {
                return Err(Failure::Protocol);
            }
            choices.push(ModelChoice {
                id,
                label: field(&value["name"], 512),
                about: field(&value["description"], 512),
                efforts: vec![],
            });
        }
        let current = option["currentValue"].as_str().map(|s| cap(s, 512));
        match category {
            "thought_level" => {
                d.effort_config = config;
                d.caps.efforts = choices.into_iter().map(|c| c.id).collect();
                d.effort = current;
            }
            "mode" => {
                d.mode_config = Some(config);
                d.caps.modes = choices.into_iter().map(|c| mode(&c.id, &c.label)).collect();
                if let Some(value) = current {
                    d.mode = ModeId(value)
                }
            }
            _ => {
                d.model_config = config;
                d.caps.models = choices;
                d.model = current;
            }
        }
    }
    Ok(())
}

/// All of what a tool would do: whoever is asked must see it.
fn asked(tool: &V) -> String {
    if !tool["rawInput"].is_null() {
        return field(&tool["rawInput"], TEXT);
    }
    let edits: Vec<_> = arr(&tool["content"])
        .filter(|c| c["type"] == "diff")
        .collect();
    let Some(first) = edits.first() else {
        return String::new();
    };
    if edits.iter().any(|e| e["path"] != first["path"]) {
        return field(&json!({"changes": edits}), TEXT);
    }
    let each = edits
        .iter()
        .map(|e| json!({"old_string": e["oldText"], "new_string": e["newText"]}));
    field(
        &json!({"file_path": first["path"], "edits": each.collect::<Vec<_>>()}),
        TEXT,
    )
}

pub(crate) fn mode_change(d: &Driver, mode: &ModeId) -> (&'static str, V) {
    match &d.mode_config {
        Some(config) => (
            "session/set_config_option",
            json!({"sessionId":d.native,"configId":config,"value":mode}),
        ),
        None => (
            "session/set_mode",
            json!({"sessionId":d.native,"modeId":mode}),
        ),
    }
}

pub(crate) async fn start(
    d: &mut Driver,
    link: &mut Link,
    spec: &StartSpec,
    resuming: impl std::future::Future<Output = Result<(), Failure>>,
) -> Result<(), Failure> {
    let caps = initialize(link, &mut d.backlog).await?;
    let session = &caps["sessionCapabilities"];
    let resume = session["resume"].is_object();
    let load = caps["loadSession"] == true;
    d.caps.resume_after_restart = resume || load;
    d.caps.fork = session["fork"].is_object();
    d.embedded_context = caps["promptCapabilities"]["embeddedContext"] == true;
    d.caps.images = caps["promptCapabilities"]["image"] == true;
    let mut params = json!({"cwd":spec.folder,"mcpServers":servers(spec)});
    let method = match &spec.launch {
        Launch::New { .. } => "session/new",
        Launch::Continue(id) => {
            params["sessionId"] = json!(id);
            if resume {
                "session/resume"
            } else if load {
                "session/load"
            } else {
                return Err(Failure::Protocol);
            }
        }
        Launch::Fork(id) if d.caps.fork => {
            params["sessionId"] = json!(id);
            "session/fork"
        }
        _ => return Err(Failure::Protocol),
    };
    if !matches!(spec.launch, Launch::New { .. }) {
        resuming.await?
    }
    let result = link.call(method, params, &mut d.backlog).await?;
    d.native = match &spec.launch {
        Launch::Continue(id) => id.clone(),
        _ => NativeId(ident(&result["sessionId"])?),
    };
    d.caps.modes = arr(&result["modes"]["availableModes"])
        .take(64)
        .filter_map(|m| Some(mode(&ident(&m["id"]).ok()?, &field(&m["name"], 512))))
        .collect();
    // The person can have set another one up as the usual one.
    if let Ok(now) = ident(&result["modes"]["currentModeId"]) {
        d.mode = ModeId(now);
    }
    configs(d, &result["configOptions"])?;
    let usual = ["", "default"].contains(&&*spec.mode.0)
        && (d.mode.0 == "default" || !d.caps.modes.iter().any(|m| m.id.0 == "default"));
    if !usual {
        let wanted = match spec.mode.0.is_empty() {
            true => ModeId("default".into()),
            false => spec.mode.clone(),
        };
        if !d.caps.modes.iter().any(|m| m.id == wanted) {
            return Err(Failure::Protocol);
        }
        let (method, params) = mode_change(d, &wanted);
        let response = link.call(method, params, &mut d.backlog).await?;
        d.mode = wanted;
        configs(d, &response["configOptions"])?;
    }
    if let Some(model) = &spec.model {
        if !d.caps.models.iter().any(|m| m.id == *model) {
            return Err(Failure::Protocol);
        }
        let response = link
            .call(
                "session/set_config_option",
                json!({"sessionId":d.native,"configId":d.model_config,"value":model}),
                &mut d.backlog,
            )
            .await?;
        d.model = Some(model.clone());
        configs(d, &response["configOptions"])?;
    }
    if let Some(effort) = &spec.effort {
        if !d.caps.efforts.contains(effort) {
            return Err(Failure::Protocol);
        }
        let response = link
            .call(
                "session/set_config_option",
                json!({"sessionId":d.native,"configId":d.effort_config,"value":effort}),
                &mut d.backlog,
            )
            .await?;
        d.effort = Some(effort.clone());
        configs(d, &response["configOptions"])?;
    }
    Ok(())
}
pub(crate) fn finish_chunk(d: &mut Driver) -> Option<SessionEvent> {
    d.chunk.take().map(|(kind, id)| {
        d.item(
            id,
            if kind == "agent_message_chunk" {
                ItemBody::Agent {
                    markdown: String::new(),
                }
            } else {
                ItemBody::Reasoning {
                    summary: String::new(),
                }
            },
            ItemStatus::Done,
        )
    })
}
pub(crate) async fn receive(
    d: &mut Driver,
    link: &mut Link,
    v: &V,
) -> Result<Vec<SessionEvent>, Failure> {
    let p = &v["params"];
    let method = s(v, "method");
    if let Some(sid) = p["sessionId"].as_str()
        && sid != d.native.0
    {
        return Err(Failure::Protocol);
    }
    if method == "session/request_permission" {
        let tool = &p["toolCall"];
        let choices = p["options"]
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 64)
            .ok_or(Failure::Protocol)?;
        let opts = choices
            .iter()
            .map(|o| {
                let kind = match s(o, "kind") {
                    "allow_once" => OptionKind::AllowOnce,
                    "allow_always" => OptionKind::AllowAlways,
                    "reject_once" | "reject_always" => OptionKind::Deny,
                    _ => return Err(Failure::Protocol),
                };
                Ok(option(
                    &ident(&o["optionId"])?,
                    &field(&o["name"], 512),
                    kind,
                ))
            })
            .collect::<Result<_, _>>()?;
        return d.request(
            &v["id"],
            p,
            RequestKind::Tool {
                name: tool["kind"]
                    .as_str()
                    .map_or_else(|| "Tool".to_owned(), |kind| cap(kind, 256)),
                title: field(&tool["title"], 512),
                input: asked(tool),
            },
            opts,
            tool["toolCallId"].as_str().map(|s| ItemId(cap(s, 512))),
        );
    }
    if method != "session/update" {
        if v.get("method").is_some() && v.get("id").is_some() {
            link.write(&json!({"jsonrpc":"2.0","id":v["id"],"error":{"code":-32601,"message":"Unsupported method"}})).await?
        }
        d.unknown += 1;
        return Ok(vec![]);
    }
    let u = &p["update"];
    let kind = s(u, "sessionUpdate");
    let mut out = vec![];
    if d.chunk.as_ref().is_some_and(|(k, _)| k != kind) {
        out.extend(finish_chunk(d))
    }
    let ev = match kind {
        "agent_message_chunk" | "agent_thought_chunk" => {
            if u["content"]["type"] != "text" {
                return Ok(out);
            }
            let id = if let Some((_, id)) = &d.chunk {
                id.clone()
            } else {
                let id = ItemId(ulid::Ulid::new().to_string());
                d.chunk = Some((kind.into(), id.clone()));
                out.push(d.item(
                    id.clone(),
                    if kind == "agent_message_chunk" {
                        ItemBody::Agent {
                            markdown: String::new(),
                        }
                    } else {
                        ItemBody::Reasoning {
                            summary: String::new(),
                        }
                    },
                    ItemStatus::Running,
                ));
                id
            };
            SessionEvent::Delta {
                item: id,
                append: field(&u["content"]["text"], TEXT),
            }
        }
        "tool_call" | "tool_call_update" => {
            let files = arr(&u["content"])
                .filter(|c| c["type"] == "diff")
                .take(FILES)
                .map(|c| {
                    file(
                        s(c, "path"),
                        if c["oldText"].is_null() {
                            FileChangeKind::Add
                        } else {
                            FileChangeKind::Update
                        },
                        replacement(s(c, "oldText"), s(c, "newText")),
                    )
                })
                .collect::<Vec<_>>();
            let body = if files.is_empty() {
                ItemBody::Tool {
                    server: None,
                    name: field(&u["title"], 256),
                    input: field(&u["rawInput"], TOOL_INPUT),
                    result: field(u.get("rawOutput").unwrap_or(&u["content"]), TOOL_RESULT),
                    error: u["status"] == "failed",
                }
            } else {
                ItemBody::FileChange { files }
            };
            d.item(
                ItemId(ident(&u["toolCallId"])?),
                body,
                match s(u, "status") {
                    "completed" => ItemStatus::Done,
                    "failed" => ItemStatus::Failed,
                    _ => ItemStatus::Running,
                },
            )
        }
        "plan" => d.item(
            ItemId(format!(
                "plan-{}",
                d.turn.as_ref().map_or("history", |t| &t.0)
            )),
            plan(&u["entries"], "content"),
            ItemStatus::Done,
        ),
        "usage_update" => usage(
            u["used"].as_u64().unwrap_or(0),
            0,
            u["used"].as_u64(),
            u["size"].as_u64(),
            u["cost"]["amount"]
                .as_f64()
                .filter(|_| u["cost"]["currency"] == "USD"),
        ),
        "current_mode_update" => {
            d.mode = ModeId(ident(&u["currentModeId"])?);
            d.started()
        }
        "config_option_update" => {
            configs(d, &u["configOptions"])?;
            d.started()
        }
        "user_message_chunk" => d.item(
            ItemId(ulid::Ulid::new().to_string()),
            ItemBody::User {
                text: field(&u["content"]["text"], TEXT),
                attachments: vec![],
                handoff: None,
            },
            ItemStatus::Done,
        ),
        _ => {
            d.unknown += 1;
            return Ok(out);
        }
    };
    out.push(ev);
    Ok(out)
}
pub(crate) fn answer(p: &Pending, a: &Answer) -> Result<V, Failure> {
    if !valid_answer(&p.request, a) {
        return Err(Failure::Protocol);
    }
    let outcome = match a {
        Answer::Cancel => json!({"outcome":"cancelled"}),
        Answer::Option(id) => json!({"outcome":"selected","optionId":id}),
        _ => return Err(Failure::Protocol),
    };
    Ok(json!({"jsonrpc":"2.0","id":p.wire_id,"result":{"outcome":outcome}}))
}
/// Zephium's tools as an ACP session's MCP servers: the scoped CLI and its grant.
pub(crate) fn servers(spec: &StartSpec) -> Vec<V> {
    spec.mcp
        .iter()
        .map(|m| {
            json!({"name":"zephium","command":m.program,"args":m.args,"env":m.env.iter().map(|(k,v)|json!({"name":k,"value":v})).collect::<Vec<_>>()})
        })
        .collect()
}
