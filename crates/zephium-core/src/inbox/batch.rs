use super::*;
use crate::{
    capture::{dates, fold},
    tasks::Date,
};
use std::collections::BTreeSet;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct BatchPlan {
    pub apply: Vec<(InboxId, OptionId)>,
    pub leave: Vec<InboxId>,
    pub separately: Vec<(InboxId, SeparateReason)>,
    pub schedule: Option<Date>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SeparateReason {
    Danger,
    AlwaysAllow,
    NoOption,
    MultipleOptions,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum BatchRefusal {
    Invalid,
    Ambiguous {
        phrase: String,
        candidates: Vec<InboxId>,
    },
    NoMatch {
        phrase: String,
    },
}
#[derive(Clone, Copy)]
enum Verb {
    Affirm,
    Negate,
    Done,
    Dismiss,
    Schedule(Date),
}
fn verb(words: &[&str], today: Date) -> Option<(Verb, usize)> {
    let first = *words.first()?;
    Some(match first {
        "yes" | "y" | "ok" | "okay" | "sure" | "approve" | "allow" | "accept" => (Verb::Affirm, 1),
        "go" if words.get(1) == Some(&"ahead") => (Verb::Affirm, 2),
        "no" | "n" | "deny" | "decline" | "reject" | "skip" => (Verb::Negate, 1),
        "done" => (Verb::Done, 1),
        "dismiss" => (Verb::Dismiss, 1),
        "later" => (Verb::Schedule(today.add_days(1)?), 1),
        _ => (1..=words.len().min(3))
            .rev()
            .find_map(|n| dates::day(&words[..n], today).map(|date| (Verb::Schedule(date), n)))?,
    })
}
fn ordinal(words: &[&str], len: usize) -> Option<usize> {
    let [value] = words.strip_prefix(&["the"]).unwrap_or(words) else {
        return None;
    };
    Some(match *value {
        "first" | "1st" => 0,
        "second" | "2nd" => 1,
        "third" | "3rd" => 2,
        "fourth" | "4th" => 3,
        "fifth" | "5th" => 4,
        "sixth" | "6th" => 5,
        "seventh" | "7th" => 6,
        "eighth" | "8th" => 7,
        "ninth" | "9th" => 8,
        "last" => len.saturating_sub(1),
        _ => return None,
    })
}
fn matches_phrase(item: &InboxItem, words: &[&str]) -> bool {
    let source = match &item.source {
        InboxSource::You => "you",
        InboxSource::System => "system",
        InboxSource::Control { client } => client,
        InboxSource::Agent { provider, .. } => &provider.label,
        InboxSource::GitHub { repo, .. } => repo,
    };
    let author = match &item.source {
        InboxSource::GitHub { author, .. } => author.as_deref(),
        _ => None,
    };
    [
        Some(item.title.as_str()),
        item.task_title.as_deref(),
        item.area_name.as_deref(),
        Some(source),
        author,
    ]
    .into_iter()
    .flatten()
    .any(|s| {
        let haystack = fold(s);
        words.iter().all(|word| haystack.contains(word))
    })
}
fn matcher(words: &[&str], items: &[InboxItem]) -> Result<usize, BatchRefusal> {
    if words.is_empty() {
        return Err(BatchRefusal::Invalid);
    }
    let phrase = words.join(" ");
    if let Some(i) = ordinal(words, items.len()) {
        return (i < items.len())
            .then_some(i)
            .ok_or(BatchRefusal::NoMatch { phrase });
    }
    let terms: Vec<_> = words
        .iter()
        .filter(|w| {
            !matches!(**w, "the" | "one" | "ones")
                && w.chars().filter(|c| c.is_alphabetic()).count() >= 3
        })
        .copied()
        .collect();
    if terms.is_empty() {
        return Err(BatchRefusal::Invalid);
    }
    let hits: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| matches_phrase(i, &terms))
        .collect();
    match hits.as_slice() {
        [(i, _)] => Ok(*i),
        [] => Err(BatchRefusal::NoMatch { phrase }),
        _ => Err(BatchRefusal::Ambiguous {
            phrase,
            candidates: hits.into_iter().map(|(_, i)| i.id.clone()).collect(),
        }),
    }
}
fn option(item: &InboxItem, verb: Verb) -> Result<&OptionId, SeparateReason> {
    if item.danger {
        return Err(SeparateReason::Danger);
    }
    let mut selected = None;
    let mut refusal = SeparateReason::NoOption;
    for o in &item.options {
        let matches = match verb {
            Verb::Affirm => o.class == AnswerClass::Affirm,
            Verb::Negate => o.class == AnswerClass::Negate,
            Verb::Done => matches!(o.effect, InboxEffect::TaskDone { .. }),
            Verb::Dismiss => o.effect == InboxEffect::Dismiss,
            Verb::Schedule(_) => {
                matches!(item.kind, InboxKind::Result | InboxKind::Capture)
                    && matches!(o.effect, InboxEffect::Schedule { .. })
            }
        };
        if !matches {
            continue;
        }
        if !o.batch_safe() {
            refusal = if !o.once || o.label == OptionLabel::AllowAlways {
                SeparateReason::AlwaysAllow
            } else {
                SeparateReason::Danger
            };
            continue;
        }
        if selected.replace(&o.id).is_some() {
            return Err(SeparateReason::MultipleOptions);
        }
    }
    selected.ok_or(refusal)
}
pub fn parse(line: &str, items: &[InboxItem], today: Date) -> Result<BatchPlan, BatchRefusal> {
    if line.len() > 500 || line.contains('\0') || items.len() > 100 || items.is_empty() {
        return Err(BatchRefusal::Invalid);
    }
    let mut ids = BTreeSet::new();
    if !items.iter().all(|i| ids.insert(&i.id)) {
        return Err(BatchRefusal::Invalid);
    }
    let normalized = fold(line)
        .replace([','], " , ")
        .replace(['.', '!', '?', ':', ';'], " ");
    let words: Vec<_> = normalized.split_whitespace().collect();
    let (verb, used) = verb(&words, today).ok_or(BatchRefusal::Invalid)?;
    let mut rest = &words[used..];
    while let Some(tail) = rest.strip_prefix(&[","]) {
        rest = tail
    }
    if matches!(rest.first(), Some(&("to" | "for"))) {
        rest = &rest[1..];
        if rest.is_empty() {
            return Err(BatchRefusal::Invalid);
        }
    }
    let mut only = None;
    if matches!(
        rest.first(),
        Some(&("all" | "everything" | "them" | "these" | "both"))
    ) {
        rest = &rest[1..]
    } else if let Some(tail) = rest.strip_prefix(&["the", "rest"]) {
        rest = tail
    } else if let Some(i) = ordinal(rest, items.len()) {
        if i >= items.len() {
            return Err(BatchRefusal::NoMatch {
                phrase: rest.join(" "),
            });
        }
        only = Some(i);
        rest = &[]
    }
    if let Some(tail) = rest.strip_prefix(&[","]) {
        rest = tail
    }
    let mut except = BTreeSet::new();
    if !rest.is_empty() {
        let clauses = match rest {
            ["except" | "but" | "not", tail @ ..]
            | ["apart", "from", tail @ ..]
            | ["other", "than", tail @ ..] => tail,
            _ => return Err(BatchRefusal::Invalid),
        };
        let mut start = 0;
        for end in 0..=clauses.len() {
            if end == clauses.len() || matches!(clauses[end], "," | "and" | "or") {
                if start == end
                    && end > 0
                    && clauses[end - 1] == ","
                    && matches!(clauses.get(end), Some(&("and" | "or")))
                {
                    start = end + 1;
                    continue;
                }
                except.insert(matcher(&clauses[start..end], items)?);
                start = end + 1;
            }
        }
    }
    let mut plan = BatchPlan {
        apply: vec![],
        leave: vec![],
        separately: vec![],
        schedule: match verb {
            Verb::Schedule(d) => Some(d),
            _ => None,
        },
    };
    for (i, item) in items.iter().enumerate() {
        if except.contains(&i) || only.is_some_and(|target| target != i) {
            plan.leave.push(item.id.clone());
            continue;
        }
        match option(item, verb) {
            Ok(o) => plan.apply.push((item.id.clone(), o.clone())),
            Err(reason) => plan.separately.push((item.id.clone(), reason)),
        }
    }
    Ok(plan)
}
pub fn resolve<'a>(
    item: &'a InboxItem,
    generation: &str,
    option: &str,
    now: i64,
) -> Result<&'a InboxEffect, AnswerRefusal> {
    let o = item.option(generation, option, now)?;
    let eligible = match o.effect {
        InboxEffect::Schedule { .. } => matches!(item.kind, InboxKind::Result | InboxKind::Capture),
        InboxEffect::Dismiss | InboxEffect::TaskDone { .. } => true,
        _ => o.class != AnswerClass::Neutral,
    };
    (!item.danger && eligible && o.batch_safe())
        .then_some(&o.effect)
        .ok_or(AnswerRefusal::Invalid)
}
