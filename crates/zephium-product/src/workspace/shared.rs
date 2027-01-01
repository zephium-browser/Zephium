//! One list of abilities, for our agent and for programs from outside. What
//! one side can do and the other can't has its reason written here.
use super::{model, LeadModel, Request};
use zephium_control::catalog::Name;
use zephium_core::work::model::*;

struct Silent;
impl WorkModelClient for Silent {
    fn call<'a>(
        &'a self,
        _: WorkModelRequest,
        _: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async { Err(WorkModelError::Protocol) })
    }
}

/// A tool of our agent, and the ability it is.
const SAME: &[(&str, Name)] = &[
    ("web_search", Name::Search),
    ("web_fetch", Name::Open),
    ("read_results", Name::Open),
    ("read", Name::Read),
    ("recall", Name::Read),
    ("skill", Name::Read),
    ("visit_site", Name::Read),
    ("use", Name::Use),
    ("note", Name::Put),
    ("propose_plan", Name::Task),
    ("learned", Name::Put),
    ("arrange", Name::Arrange),
    ("name_workspace", Name::Arrange),
    ("workflow", Name::Run),
];
const ONLY_OURS: &[(&str, &str)] = &[
    (
        "look_here",
        "their history, notes and tasks go to no other program at once",
    ),
    (
        "do_here",
        "only what the person says in the app itself moves and deletes what is theirs",
    ),
    (
        "ask_person",
        "another program asks where the person talks to it",
    ),
    (
        "tell_work",
        "what the person says to another program never reaches our agent",
    ),
    ("aim", "what it sets out for itself"),
    ("lean", "it speaks to the person about its own answer"),
    (
        "propose_watch",
        "a check needs a schedule the person sees; another program asks our agent for it",
    ),
    (
        "show_",
        "a part of a written answer, which another program doesn't write",
    ),
];
const ONLY_THEIRS: &[(Name, &str)] = &[
    (
        Name::Look,
        "our agent is given the outline of the workspace with the question",
    ),
    (Name::Ask, "the lead answers directly"),
    (
        Name::Time,
        "only explicitly connected programs request time",
    ),
    (
        Name::Plan,
        "only a granted caller can read the accepted workspace plan through the control channel",
    ),
    (Name::Take, "a person offers a task to one connected client"),
    (
        Name::Report,
        "the native run driver already reports our agent’s state",
    ),
    (
        Name::Collect,
        "only the connected program that asked can receive the person’s reply",
    ),
];

/// Something for every field a schema names.
fn of_its_own_kind(schema: &serde_json::Value) -> serde_json::Value {
    use serde_json::{json, Value};
    if let Some(one) = schema["enum"].as_array().and_then(|all| all.first()) {
        return one.clone();
    }
    match schema["type"].as_str() {
        Some("object") => {
            let fields = schema["properties"].as_object().into_iter().flatten();
            let fields = fields.map(|(name, of)| (name.clone(), of_its_own_kind(of)));
            Value::Object(fields.collect())
        }
        Some("array") => json!([of_its_own_kind(&schema["items"])]),
        Some("integer" | "number") => json!(1),
        Some("boolean") => json!(true),
        _ => json!("one"),
    }
}

#[test]
fn both_sides_have_each_ability_or_a_reason() {
    let lead = LeadModel {
        page: None,
        same_house: false,
        client: std::sync::Arc::new(Silent),
        entry: WorkModelEntry {
            id: "none".into(),
            display_name: "None".into(),
            model: WorkModelRef {
                provider: WorkModelProvider::Cloud,
                wire: WorkModelWire::ChatCompletions,
                model: "none".into(),
            },
            roles: vec![WorkModelRole::Lead],
            recommended: false,
            context_window: 128_000,
            max_output: 4096,
            price: None,
            supports: WorkModelSupports {
                tools: true,
                vision: false,
                prompt_cache: false,
                reasoning: false,
                native_search: false,
            },
        },
    };
    let everything = model::Offered {
        hands: true,
        pages: 1,
        results: true,
        unnamed: true,
        memories: true,
        own_skills: true,
        others: true,
        acts: true,
        last: false,
        stronger: false,
        from_itself: false,
        says: false,
    };
    let request = Request {
        spoken: false,
        does: false,
        picked: None,
        words: "Buy it".into(),
        selected: vec![],
        beside: false,
        typed: true,
        workspace: true,
        workflows: vec![zephium_core::ids::ResourceId::generate()],
        before: vec![],
        after: None,
        aside: false,
    };
    let (_, turn) = model::turn(&lead, vec![], &everything, &request);
    // Without their things in hand a note is a tool of its own.
    let without = model::Offered {
        hands: false,
        ..everything
    };
    let (_, apart) = model::turn(&lead, vec![], &without, &request);
    let all = turn.tools.iter().chain(&apart.tools);
    let ours: Vec<_> = all.map(|t| t.name.as_str()).collect();
    // What a tool asks for it also takes.
    for tool in turn.tools.iter().chain(&apart.tools) {
        let mut arguments = of_its_own_kind(&tool.schema);
        // The run takes this one out before anything reads the rest.
        arguments.as_object_mut().unwrap().remove("complete");
        let call = WorkModelToolCall {
            id: "1".into(),
            name: tool.name.clone(),
            arguments,
        };
        let why = model::parse(call).err().unwrap_or_default();
        assert!(!why.contains("unknown field"), "{}: {why}", tool.name);
    }
    let mut parts = false;
    for tool in &ours {
        // What stands on a canvas is put up from one list by everybody.
        if super::blocks::is_block(tool) || *tool == "begin" {
            parts = true;
            continue;
        }
        assert!(
            SAME.iter().any(|(name, _)| name == tool)
                || ONLY_OURS.iter().any(|(name, _)| tool.starts_with(name)),
            "{tool} is new for our agent. Say which ability it is, or why others don't have it."
        );
    }
    // Theirs is one tool with the same list.
    assert!(parts && Name::from_wire("show") == Some(Name::Show));
    for (tool, _) in SAME {
        assert!(ours.contains(tool), "our agent lost {tool}");
    }
    for name in Name::ALL.iter().filter(|name| **name != Name::Show) {
        assert_ne!(
            SAME.iter().any(|(_, ability)| ability == name),
            ONLY_THEIRS.iter().any(|(ability, _)| ability == name),
            "{name:?}: one side has it, or there is a reason. Not both."
        );
    }
}
