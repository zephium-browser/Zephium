//! Built-ins and the profile library share a name, a one-line hint and a body.
use super::*;
use serde_json::{json, Value};

const BUILT_IN: [&str; 10] = [
    include_str!("../../skills/compare.md"),
    include_str!("../../skills/research.md"),
    include_str!("../../skills/trip.md"),
    include_str!("../../skills/day.md"),
    include_str!("../../skills/shop.md"),
    include_str!("../../skills/explain.md"),
    include_str!("../../skills/review.md"),
    include_str!("../../skills/message.md"),
    include_str!("../../skills/work.md"),
    include_str!("../../skills/code.md"),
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

#[derive(Clone)]
pub struct SkillInfo {
    pub name: String,
    pub hint: String,
    pub body: String,
    /// The person wrote it or changed it.
    pub own: bool,
    /// Zephium has one of this name.
    pub ours: bool,
}

pub fn describe(personal: &[Skill]) -> Vec<SkillInfo> {
    let mut seen = std::collections::HashSet::new();
    let ours: Vec<_> = entries(&[]).map(|(name, _, _)| name).collect();
    entries(personal)
        .filter(|(name, _, _)| seen.insert(*name))
        .map(|(name, hint, body)| SkillInfo {
            own: personal.iter().any(|s| s.name == name),
            ours: ours.contains(&name),
            name: name.into(),
            hint: hint.into(),
            body: body.into(),
        })
        .collect()
}

pub(super) fn index(personal: &[Skill]) -> Value {
    let mut seen = std::collections::HashSet::new();
    Value::Array(
        entries(personal)
            .filter(|(name, _, _)| seen.insert(*name))
            .map(|(name, hint, _)| json!({"name":name,"when":hint}))
            .collect(),
    )
}

pub(super) fn guide<'a>(personal: &'a [Skill], name: &str) -> Option<&'a str> {
    entries(personal)
        .find(|(n, _, _)| *n == name)
        .map(|(_, _, body)| body)
}
