//! Built-ins and the profile library share a name, a one-line hint and a body.
use super::*;
use serde_json::{json, Value};

const BUILT_IN: [&str; 14] = [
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
    include_str!("../../skills/fix.md"),
    include_str!("../../skills/learn.md"),
    include_str!("../../skills/claim.md"),
    include_str!("../../skills/hand.md"),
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

/// What there is, and with `whole` what ours say: opening one takes a turn.
/// Those of the person stay closed until they are asked for.
pub(super) fn index(personal: &[Skill], whole: bool) -> Value {
    let mut seen = std::collections::HashSet::new();
    let ours = |name: &str| guide(&[], name).filter(|body| guide(personal, name) == Some(body));
    let entry = |(name, hint, _): (&str, &str, &str)| match ours(name).filter(|_| whole) {
        Some(body) => json!({"name":name,"when":hint,"guide":body}),
        None => json!({"name":name,"when":hint}),
    };
    let all = entries(personal).filter(|(name, _, _)| seen.insert(*name));
    Value::Array(all.map(entry).collect())
}

pub(super) fn guide<'a>(personal: &'a [Skill], name: &str) -> Option<&'a str> {
    entries(personal)
        .find(|(n, _, _)| *n == name)
        .map(|(_, _, body)| body)
}
