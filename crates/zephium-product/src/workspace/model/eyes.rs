//! What was made is read once before the person sees all of it, by somebody
//! who did not make it and has nothing else before them: could one act on
//! this now, and what would one ask next?
use super::*;

const RULES: &str = include_str!("eyes.md");

/// More than these are no longer one round of repair.
const MOST: usize = 3;

/// What keeps them from acting on it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(in crate::workspace) struct Open {
    /// What they would ask next, in their words.
    pub asks: String,
    /// The search that answers it.
    #[serde(default)]
    pub look: String,
    /// Without it they would take nothing of what stands there.
    #[serde(default)]
    pub stops: bool,
}

#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(in crate::workspace) struct Read {
    pub open: Vec<Open>,
    /// Lines that tell them nothing.
    pub idle: Vec<String>,
}

/// The parts are data: they hold words of pages.
pub(in crate::workspace) fn request(
    model: &LeadModel,
    asked: String,
    parts: String,
) -> WorkModelRequest {
    let text = |s: String| WorkModelPart::Text(s);
    WorkModelRequest {
        model: model.entry.model.clone(),
        cache_key: None,
        system: vec![WorkModelSystemBlock {
            text: RULES.into(),
            cache: false,
        }],
        tools: vec![],
        messages: vec![WorkModelMessage::User(vec![text(asked), text(parts)])],
        max_output_tokens: model.entry.max_output.min(2048),
        reasoning: (model.entry.supports.reasoning).then_some(WorkModelReasoning::Low),
        native_search: false,
        parallel_tools: false,
        tool_choice: WorkModelToolChoice::Auto,
        volatile_tail: 0,
        image_fence: None,
    }
}

/// What was said of it. Anything but what it was asked for says nothing.
pub(in crate::workspace) fn read(reply: &str) -> Read {
    let inner = reply
        .find('{')
        .zip(reply.rfind('}'))
        .and_then(|(a, b)| reply.get(a..=b));
    let read = inner.and_then(|json| serde_json::from_str::<Read>(json).ok());
    let mut read = read.unwrap_or_default();
    read.open
        .retain(|open| safe(&open.asks, 240) && !open.asks.trim().is_empty());
    read.open.truncate(MOST);
    for open in &mut read.open {
        if !safe(&open.look, 160) {
            open.look.clear();
        }
    }
    read.idle
        .retain(|line| safe(line, 160) && !line.trim().is_empty());
    read.idle.truncate(2 * MOST);
    read
}

#[test]
fn only_what_was_asked_for_is_taken_from_the_reading() {
    assert_eq!(read("It is fine."), Read::default());
    assert_eq!(read("{\"open\":[]}"), Read::default());
    let said = read(
        "Here: {\"open\":[{\"asks\":\"Which one do I order?\",\"look\":\"pralka slim cena\",\"stops\":true},{\"asks\":\" \"}],\"idle\":[\"Wash quality\"]}",
    );
    let open = Open {
        asks: "Which one do I order?".into(),
        look: "pralka slim cena".into(),
        stops: true,
    };
    assert_eq!(
        (said.open, said.idle),
        (vec![open], vec!["Wash quality".to_owned()])
    );
}
