//! Compile only operations the idle document walker can perform within its limits.
use super::{valid_style, validate_selector, Action, CosmeticError};
use adblock::filters::cosmetic::{CosmeticFilter, CosmeticFilterOperator as Op};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    steps: Vec<Step>,
    remove: bool,
    style: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Step {
    Text(String),
    Descendant(String, String),
    Upward(String),
    Css(String, String, String),
    Path(String),
}

// The page uses only literal search, anchors and alternatives. Never send
// an arbitrary regular expression to a backtracking engine.
fn pattern(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 1024 {
        return false;
    }
    let Some(rest) = raw.strip_prefix('/') else {
        return true;
    };
    let Some(body) = rest.strip_suffix("/i").or_else(|| rest.strip_suffix('/')) else {
        return false;
    };
    body.split('|').count() <= 32
        && body.split('|').all(|part| {
            let word = part.trim_start_matches('^').trim_end_matches('$');
            !word.is_empty()
                && !word.contains([
                    '\\', '[', ']', '(', ')', '{', '}', '+', '*', '?', '.', '^', '$',
                ])
        })
}

pub(super) fn extended(s: &str) -> bool {
    [
        ":has-text(",
        ":matches-",
        ":upward(",
        ":xpath(",
        ":others(",
        ":watch-attr(",
        ":shadow(",
        ":min-text-length(",
        ":-abp-",
        ":contains(",
    ]
    .iter()
    .any(|op| s.contains(op))
}

impl Filter {
    pub(super) fn valid(&self) -> bool {
        !self.steps.is_empty()
            && self.steps.len() <= 4
            && self.style.as_deref().is_none_or(valid_style)
            && self.steps.iter().all(|step| match step {
                Step::Text(text) => pattern(text),
                Step::Descendant(selector, text) => {
                    validate_selector(selector).is_ok() && pattern(text)
                }
                Step::Upward(target) => {
                    if target.bytes().all(|b| b.is_ascii_digit()) {
                        target.parse::<u8>().is_ok_and(|n| (1..=16).contains(&n))
                    } else {
                        validate_selector(target).is_ok()
                    }
                }
                Step::Css(pseudo, name, text) => {
                    matches!(pseudo.as_str(), "" | "::before" | "::after")
                        && !name.is_empty()
                        && name.len() <= 64
                        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        && pattern(text)
                }
                Step::Path(text) => {
                    let value = text.trim_start_matches('~');
                    value.starts_with('/')
                        && !value.contains(['\\', '(', ')'])
                        && value.len() <= 512
                }
            })
    }
}

pub(super) fn compile(
    parsed: &CosmeticFilter,
    action: Option<Action>,
) -> Result<(String, Option<Action>), CosmeticError> {
    let bad = CosmeticError::InvalidPolicy;
    let mut ops = parsed.selector.iter();
    let mut steps = Vec::new();
    if let Some(Op::MatchesPath(path)) = parsed.selector.first() {
        steps.push(Step::Path(path.clone()));
        ops.next();
    }
    let Some(Op::CssSelector(css)) = ops.next() else {
        return Err(bad);
    };
    let mut selector = css.trim();
    // The CSS parser preserves nested procedural operators as plain CSS.
    // Split a final descendant test, refusing unhandled nesting.
    if extended(selector) {
        let (outer, inner) = selector.rsplit_once(":has(").ok_or(bad)?;
        let (child, text) = inner
            .strip_suffix("))")
            .and_then(|s| s.split_once(":has-text("))
            .ok_or(bad)?;
        steps.push(Step::Descendant(child.trim().to_owned(), text.to_owned()));
        selector = outer;
    }
    validate_selector(selector)?;
    for op in ops {
        steps.push(match op {
            Op::HasText(text) => Step::Text(text.clone()),
            Op::Upward(target) => Step::Upward(target.trim().to_owned()),
            Op::MatchesCss(test) | Op::MatchesCssBefore(test) | Op::MatchesCssAfter(test) => {
                let (name, value) = test.split_once(':').ok_or(bad)?;
                let pseudo = match op {
                    Op::MatchesCssBefore(_) => "::before",
                    Op::MatchesCssAfter(_) => "::after",
                    _ => "",
                };
                Step::Css(
                    pseudo.to_owned(),
                    name.trim().to_owned(),
                    value.trim().to_owned(),
                )
            }
            _ => return Err(bad),
        });
    }
    if steps.is_empty() {
        return Ok((selector.to_owned(), action));
    }
    let remove = matches!(action, Some(Action::Remove));
    let style = if let Some(Action::Style(s)) = action {
        Some(s)
    } else {
        None
    };
    let filter = Filter {
        steps,
        remove,
        style,
    };
    if !filter.valid() {
        return Err(bad);
    }
    Ok((selector.to_owned(), Some(Action::Filter(filter))))
}
