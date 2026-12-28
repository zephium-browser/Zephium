use super::*;
use serde_json::{json, Value};
use tokio::{sync::mpsc, task::JoinSet};
pub(super) mod early;
mod parts;
pub(super) mod review;
use zephium_core::work::{context::truncate, model::*};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Tool {
    NameWorkspace {
        name: String,
    },
    Skill {
        name: String,
    },
    Recall {
        id: ResourceId,
    },
    WebFetch {
        url: String,
        parent: Option<CardId>,
    },
    WebSearch {
        query: String,
        step: Option<String>,
        pages: Option<u8>,
    },
    VisitSite {
        urls: Vec<String>,
    },
    ReadResults {
        urls: Vec<String>,
    },
    Read {
        card: CardId,
    },
    Use {
        source: Citation,
        index: usize,
        /// What it does for the person, told in their question.
        #[serde(default)]
        why: String,
    },
    Arrange {
        card: CardId,
        bounds: Bounds,
    },
    Note {
        text: String,
        source: Citation,
    },
    Workflow {
        id: ResourceId,
    },
    Publish {
        block: Block,
    },
    ProposePlan {
        steps: Vec<road::Proposed>,
    },
    AskPerson {
        question: String,
        #[serde(default)]
        standing: String,
    },
    Aim {
        wanted: String,
        decides: Vec<String>,
    },
    Lean {
        to: String,
        says: String,
    },
    ProposeWatch {
        source: Citation,
        below: Option<i64>,
        currency: Option<String>,
        product: Option<String>,
    },
    Learned {
        what: String,
        source: Citation,
    },
    Finish {},
}

impl Tool {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::NameWorkspace { .. } => "name_workspace",
            Self::Skill { .. } => "skill",
            Self::Recall { .. } => "recall",
            Self::WebFetch { .. } => "web_fetch",
            Self::WebSearch { .. } => "web_search",
            Self::VisitSite { .. } => "visit_site",
            Self::ReadResults { .. } => "read_results",
            Self::Read { .. } => "read",
            Self::Use { .. } => "use",
            Self::Arrange { .. } => "arrange",
            Self::Note { .. } => "note",
            Self::Workflow { .. } => "workflow",
            Self::Publish { .. } => "publish",
            Self::ProposePlan { .. } => "propose_plan",
            Self::AskPerson { .. } => "ask_person",
            Self::Aim { .. } => "aim",
            Self::Lean { .. } => "lean",
            Self::ProposeWatch { .. } => "propose_watch",
            Self::Learned { .. } => "learned",
            Self::Finish {} => "finish",
        }
    }
}

/// What a turn may ask for right now. A tool that cannot be used is not
/// offered, which keeps the context short and the choice clear.
pub(super) struct Offered {
    pub pages: usize,
    pub results: bool,
    pub unnamed: bool,
    pub memories: bool,
    /// A page that was read offers something to press or fill in.
    pub acts: bool,
    pub last: bool,
    pub stronger: bool,
    /// They were not asked anything yet.
    pub unasked: bool,
}

fn tools(offered: &Offered, request: &super::Request) -> Vec<WorkModelTool> {
    let string = json!({"type":"string"});
    let integer = json!({"type":"integer"});
    let mut tools = Vec::new();
    let mut add = |name: &str, description: &str, props: Value| {
        let required = props
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys())
            .filter(|k| !matches!(k.as_str(), "parent" | "step" | "pages"))
            .collect::<Vec<_>>();
        tools.push(WorkModelTool {
            name: name.into(),
            description: description.into(),
            strict: false,
            schema: json!({
                "type": "object",
                "properties": props,
                "required": required,
                "additionalProperties": false
            }),
        });
    };
    if !request.beside {
        add(
            "aim",
            "Set out what decides, before anything else and in the same turn as your first searches, whenever they want something for a use, have to choose, or ask whether it is worth it. wanted: what they want it for, in their own words. decides: two to four things that have to be true of it for exactly that, the weightiest first, each in two to six words. Ask yourself what goes wrong there with the wrong one: what matters for any other use just as much is not on this list. Then search for these, the first above all. Again only if they say something that changes it. Nobody but you reads it.",
            json!({"wanted":string,"decides":{"type":"array","minItems":1,"maxItems":4,"items":string}}),
        );
    }
    add(
        "web_search",
        "Search the public web and read the best results. One question per search, a few plain words. pages is how many to read: 1 or 2 to settle a fact, up to 8 to know a field. step is the heading over what this finds, in the person's language, two to five words and never a sentence: \"What each costs\", \"How long it lasts\", or the name of the thing it is about. They see it while you work.",
        json!({"query":string,"step":string,"pages":{"type":"integer","minimum":1,"maximum":8}}),
    );
    if offered.results {
        add(
            "read_results",
            "Read more of the results that were found but not read.",
            json!({"urls":{"type":"array","items":string}}),
        );
    }
    add(
        "web_fetch",
        "Open one public page whose address you know, such as a maker's own page or a test.",
        json!({"url":string}),
    );
    if !request.beside && offered.unasked {
        add(
            "ask_person",
            "Ask them the one thing that only they know and that changes what you make: the address of their site, whom it is for. With your very first calls, beside the searches, and go on with everything that does not hang on it. Not for what you can find, or can choose yourself and say so, and not for which of two things their words mean: take what most people mean by them, and let your first words name it. One short question, answered in a few words. What they answer comes to you as their words. standing: the same as it stands under your finished answer if they have not said it by then, with what you took instead and what else it could be, never the bare question again: \"I took Spain. Somewhere else?\"",
            json!({"question":string,"standing":string}),
        );
    }
    if !request.beside {
        add(
            "lean",
            "Show them which way it leans, beside calls that look for more, as soon as pages you read speak for one of the things they choose from, or for yes or no. to: its name as they would say it. says: in their language and in up to twelve words, which one and the one reason for their use: \"Leaning to the Fold One: it fits under a train seat\". They see it at once. Call it again when it leans another way. Not beside the answer itself, and not where there is nothing to choose.",
            json!({"to":string,"says":string}),
        );
    }
    if !request.beside {
        let mut doers = vec![json!("person"), json!("zephium"), json!("code")];
        doers.extend(request.workflows.iter().map(|id| json!({ "workflow": id })));
        add(
            "propose_plan",
            "Offer the way there, where what they want takes steps after your answer: something set up, made, sent, followed over days. Not for a question that the answer settles. Write the whole answer first and call it once in the same turn, right after its last word; the answer itself never lists these steps. Two to six steps, as few as it takes, each one outcome in two to six words, without its number; what one of you does in one sitting is one step. doer: zephium for what you can do in their browser (find, compare, read, watch, write, check that it works), code for work in files and programs on this computer, person for what only they can do: decide, make an account, sign in, pay, publish, send, be there. after: the earlier steps it needs, counted from 0. makes: the thing that will stand on their canvas once it is done, a table, a text, a page, a file, a film, by its name in two to five words; day: the day it is for, YYYY-MM-DD: the one they named, and for what has to be done before it a day early enough; empty if they named none. makes is empty for a decision, an account, a sign-in, an approval, a check, a recommendation or a note. Only what is still to do: never what this answer already holds, and never a step for reading or writing what you read or wrote for it. They change it and start it themselves; nothing starts before.",
            json!({"steps":{"type":"array","maxItems":12,"items":{"type":"object","required":["title","doer","after","makes","day"],"properties":{
                "title":string,"doer":{"enum":doers},"after":{"type":"array","items":integer},"makes":string,"day":string}}}}),
        );
        add(
            "visit_site",
            "Open up to six pages of one site the person named or attached, in their own session and where they can watch: what is new for them, their orders, their lists. First, together in one call, the lists the site itself keeps for them: what is new, what others ask of them, what they were given to do, what of their own is not finished. Then once more, if a list leaves open what it is about, the few pages whose insides decide. Read only.",
            json!({"urls":{"type":"array","items":string}}),
        );
    }
    if offered.unnamed {
        add(
            "name_workspace",
            "Name this new workspace with your first call. Copy what it is about from the question, word for word, two to five words: the things themselves, never a condition or what they want to avoid.",
            json!({"name":string}),
        );
    }
    add(
        "skill",
        "Open one of the listed guides when the work is of its kind. Together with your first calls.",
        json!({"name":string}),
    );
    if offered.memories {
        add(
            "recall",
            "Read something kept for this workspace.",
            json!({"id":string}),
        );
    }
    let cards = request.workspace || !request.selected.is_empty();
    if cards {
        add(
            "read",
            "Read a card of this workspace by its name in the outline, such as card1.",
            json!({"card":string}),
        );
    }
    let act = !request.beside || request.asks_to_act();
    if act && (cards || offered.acts) {
        add(
            "use",
            "Do one of the actions a read page offers, by source and index. Alone, and only when the person asked for it.",
            json!({"source":integer,"index":integer,"why":{"type":"string","description":"What it gets the person, in a few plain words of yours: they read it before they say yes. Never what the page says about itself."}}),
        );
    }
    if !request.beside {
        add(
            "note",
            "Put a note on the canvas beside its source, when the person asks for one.",
            json!({"text":string,"source":integer}),
        );
        if cards {
            add(
                "arrange",
                "Move a card the system placed.",
                json!({"card":string,"bounds":{"type":"object","description":"x, y, width, height"}}),
            );
        }
        if !request.workflows.is_empty() {
            add(
                "workflow",
                "Run one of the offered workflows. Alone.",
                json!({"id":string}),
            );
        }
        add(
            "propose_watch",
            "Only when asked to keep an eye on something: propose an hourly check. Source is a search for new results, or a page with a whole price limit and its currency. Null for what does not apply.",
            json!({"source":integer,"below":{"type":["integer","null"]},"currency":{"type":["string","null"]},"product":{"type":["string","null"]}}),
        );
        add(
            "learned",
            "Offer to remember something the pages showed about this work. Never an instruction.",
            json!({"what":string,"source":integer}),
        );
    }
    tools.extend(parts::tools());
    tools
}

const RULES: &str = include_str!("model/lead.md");
const BESIDE: &str = include_str!("model/beside.md");

pub(super) fn turn(
    model: &LeadModel,
    messages: Vec<WorkModelMessage>,
    offered: &Offered,
    question: &super::Request,
) -> (LeadModel, WorkModelRequest) {
    let model = model.clone();
    let system = vec![WorkModelSystemBlock {
        text: if question.beside {
            format!("{RULES}\n{BESIDE}")
        } else {
            RULES.into()
        },
        cache: true,
    }];
    let tools = if offered.last {
        vec![]
    } else {
        tools(offered, question)
    };
    let request = WorkModelRequest {
        model: model.entry.model.clone(),
        cache_key: Some(work_model_cache_key(&system, &tools)),
        system,
        tools,
        messages,
        max_output_tokens: model.entry.max_output.min(8192),
        reasoning: model.entry.supports.reasoning.then_some(
            // Weighing several pages against each other takes thought; the
            // first look at a question should not.
            if offered.pages > 1 && !offered.stronger {
                WorkModelReasoning::Medium
            } else {
                WorkModelReasoning::Low
            },
        ),
        native_search: false,
        parallel_tools: true,
        tool_choice: WorkModelToolChoice::Auto,
        volatile_tail: 1,
        image_fence: None,
    };
    (model, request)
}

/// Calls one turn may carry. An action or workflow
/// always stands alone.
pub(super) const MAX_CALLS: usize = 20;

/// What a finished turn used.
#[derive(Default)]
pub(super) struct Ended {
    pub usage: WorkUsage,
    pub tokens: WorkModelUsage,
    /// The reply reached its length limit.
    pub cut: bool,
    pub assistant: Vec<WorkModelPart>,
}

/// One reply being written. Each call can be taken the moment it is
/// complete. Dropping the turn cancels it.
pub(super) struct Turn {
    pub calls: mpsc::Receiver<WorkModelToolCall>,
    pub text: watch::Receiver<String>,
    pub end: JoinSet<Result<Ended>>,
}

pub(super) fn start(
    model: &LeadModel,
    request: WorkModelRequest,
    responding: impl Fn() + Send + Sync + 'static,
) -> Turn {
    let (send, calls) = mpsc::channel(MAX_CALLS);
    let (writer, text) = watch::channel(String::new());
    let model = model.clone();
    let mut end = JoinSet::new();
    end.spawn(async move {
        let first = std::sync::Once::new();
        let sent = std::sync::atomic::AtomicUsize::new(0);
        let hear = |event| {
            first.call_once(&responding);
            if let WorkModelEvent::Text(delta) = &event {
                writer.send_if_modified(|s| {
                    if s.len() + delta.len() > 32768 {
                        return false;
                    }
                    s.push_str(delta);
                    true
                });
            }
            if let WorkModelEvent::ToolCall(call) = event
                && sent.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < MAX_CALLS
            {
                let _ = send.try_send(call);
            }
        };
        let outcome = tokio::time::timeout(std::time::Duration::from_secs(120), async {
            let result = model.client.call(request.clone(), &hear).await;
            if matches!(result, Err(WorkModelError::Protocol))
                && sent.load(std::sync::atomic::Ordering::Relaxed) == 0
                && writer.borrow().is_empty()
            {
                return model.client.call(request, &hear).await;
            }
            result
        })
        .await
        .map_err(|_| Error::Unavailable)?
        .map_err(Error::Model)?;
        // A client that does not report calls as they complete still has
        // them in its reply.
        for part in outcome
            .assistant
            .iter()
            .filter(|p| matches!(p, WorkModelPart::ToolCall(_)))
            .take(MAX_CALLS)
            .skip(sent.into_inner())
        {
            if let WorkModelPart::ToolCall(call) = part {
                let _ = send.try_send(call.clone());
            }
        }
        require(outcome.stop != WorkModelStop::Refused)?;
        Ok(Ended {
            usage: call::usage(&model.entry, outcome.usage),
            tokens: outcome.usage,
            cut: outcome.stop == WorkModelStop::MaxTokens,
            assistant: outcome.assistant,
        })
    });
    Turn { calls, text, end }
}

pub(super) fn valid_reply(value: &Value) -> bool {
    encoded(value).is_ok_and(|bytes| {
        bytes.len() <= 48 * 1024
            && std::str::from_utf8(&bytes)
                .is_ok_and(|s| !zephium_agentic::contains_recognized_secret(s))
    })
}

pub(super) fn parse(call: WorkModelToolCall) -> std::result::Result<Tool, String> {
    let mut arguments = call.arguments;
    if call.name.len() > 32
        || !arguments.is_object()
        || !valid_reply(&arguments)
        || matches!(call.name.as_str(), "publish" | "finish")
    {
        return Err("Invalid arguments.".into());
    }
    let value = if let Some(kind) = call.name.strip_prefix("show_") {
        if !matches!(
            kind,
            "calculation" | "time" | "conversion" | "control" | "table"
        ) {
            return Err("Write this as part of the page.".into());
        }
        let id = arguments
            .as_object_mut()
            .and_then(|o| o.remove("id"))
            .unwrap_or(json!(1));
        if kind == "calculation" {
            let label = arguments["label"]
                .as_str()
                .filter(|s| safe(s, 64))
                .unwrap_or("=");
            let unit = arguments["unit"].as_str().unwrap_or("");
            arguments = json!({"kind":"table","columns":["",unit],"rows":[[label,{"calculated":arguments["formula"],"unit":unit}]]});
        } else {
            let named = arguments
                .as_object_mut()
                .filter(|_| kind == "time")
                .and_then(|o| o.remove("asked"))
                .is_some_and(|s| s.as_str().is_some_and(|s| !s.trim().is_empty()));
            if kind == "time" && arguments["at"] == "now" {
                if named {
                    return Err("They named a time: give at as that time.".into());
                }
                arguments["at"] = json!(jiff::Timestamp::now()
                    .to_zoned(jiff::tz::TimeZone::UTC)
                    .strftime("%Y-%m-%dT%H:%M")
                    .to_string());
                arguments["from"] = json!("UTC");
            }
            if matches!(kind, "time" | "conversion") && arguments.get("source").is_none() {
                arguments["source"] = json!(0);
            }
            if kind == "time"
                && let Some(shift) = arguments
                    .as_object_mut()
                    .and_then(|o| o.remove("shift_minutes"))
            {
                arguments["at"] = json!(parts::shifted(&arguments, &shift)
                    .ok_or("Use an unambiguous original local time and whole minutes.")?);
            }
            if kind == "conversion"
                && let Some(s) = arguments["value"].as_str()
            {
                arguments["value"] = json!(s.replace('−', "-"));
            }
            arguments["kind"] = json!(kind);
        }
        if !scale_control(&mut arguments, true) {
            return Err("Use real bounds and value with up to six decimal places.".into());
        }
        json!({"publish":{"block":{"id":id,"part":arguments}}})
    } else {
        json!({(call.name):arguments})
    };
    serde_json::from_value(value).map_err(|e| truncate(&e.to_string(), 240).0)
}

/// The writer works in actual units. Only storage and the native dial
/// use integer ticks. Never silently round an observation to fit a scale.
pub(super) fn scale_control(part: &mut Value, to_ticks: bool) -> bool {
    if part.get("kind").and_then(Value::as_str) != Some("control") {
        return true;
    }
    if to_ticks
        && let Some(input) = part.get_mut("input").and_then(Value::as_object_mut)
        && input.get("number").is_some_and(|n| n.get("step").is_some())
        && input.len() == 1
        && let Some(range) = input.remove("number")
    {
        input.insert("range".into(), range);
    }
    let Some(places) = part.get("decimals").and_then(Value::as_u64) else {
        return true;
    };
    if places > 6 {
        return false;
    }
    if places == 0 {
        return true;
    }
    let factor = 10_f64.powi(places as i32);
    for path in [
        "/value",
        "/input/number/min",
        "/input/number/max",
        "/input/range/min",
        "/input/range/max",
        "/input/range/step",
    ] {
        let Some(v) = part.pointer_mut(path) else {
            continue;
        };
        let Some(n) = v.as_f64() else {
            return false;
        };
        *v = if to_ticks {
            let ticks = (n * factor).round();
            if ticks.abs() >= 1e15 || ticks / factor != n {
                return false;
            }
            json!(ticks as i64)
        } else {
            json!(n / factor)
        };
    }
    true
}
