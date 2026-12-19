//! Built-ins and the profile library share a name, a one-line hint and a body.
use super::*;
use serde_json::{json, Value};

const BUILT_IN: [&str; 8] = [
    include_str!("../../skills/compare.md"),
    include_str!("../../skills/research.md"),
    include_str!("../../skills/trip.md"),
    include_str!("../../skills/day.md"),
    include_str!("../../skills/shop.md"),
    include_str!("../../skills/explain.md"),
    include_str!("../../skills/review.md"),
    include_str!("../../skills/message.md"),
];

fn entries(personal: &[Skill]) -> impl Iterator<Item = (&str, &str, &str)> {
    let own = personal.iter().filter_map(|s| {
        let (hint, body) = s
            .instructions
            .trim()
            .split_once('\n')
            .unwrap_or((&s.name, &s.instructions));
        (safe(&s.name, 128) && safe(hint, 256) && safe(body, 4096)).then_some((
            s.name.as_str(),
            hint,
            body,
        ))
    });
    own.chain(BUILT_IN.iter().filter_map(|text| {
        let (name, rest) = text.split_once('\n')?;
        let (hint, body) = rest.split_once('\n')?;
        Some((name, hint, body))
    }))
}

pub(super) fn index(personal: &[Skill], opened: &[String]) -> (Value, Vec<Value>) {
    let mut seen = std::collections::HashSet::new();
    let mut index = Vec::new();
    let mut results = Vec::new();
    for (name, hint, body) in entries(personal) {
        if seen.insert(name) {
            if opened.iter().any(|n| n == name) {
                results.push(json!({"opened_skill":name,"guide":body}));
            } else {
                index.push(json!({"name":name,"when":hint}));
            }
        }
    }
    (Value::Array(index), results)
}
