//! A policy's rules in one text and a few tables, not an object per string.
use super::{Action, Rule, MAX_RULES, MAX_SCOPE_DOMAINS};
use serde::de::Error as _;
use serde::ser::SerializeStruct as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug)]
struct Span {
    start: u32,
    len: u32,
}

#[derive(Clone, Copy, Debug)]
struct Packed {
    selector: Span,
    /// Its included then excluded domains in `Rules::domains`.
    domains: u32,
    include: u16,
    exclude: u16,
    /// Its place in `Rules::actions`, or `NO_ACTION`.
    action: u32,
    exception: bool,
}

const NO_ACTION: u32 = u32::MAX;

/// Rules in canonical order.
#[derive(Clone, Debug, Default)]
pub(super) struct Rules {
    text: String,
    rules: Vec<Packed>,
    domains: Vec<Span>,
    actions: Vec<Action>,
}

#[derive(Debug)]
struct TooLarge;

impl Rules {
    fn push<S: AsRef<str>>(
        &mut self,
        selector: &str,
        action: Option<Action>,
        include: &[S],
        exclude: &[S],
        exception: bool,
    ) -> Result<(), TooLarge> {
        if include.len().max(exclude.len()) > MAX_SCOPE_DOMAINS {
            return Err(TooLarge);
        }
        let selector = self.add(selector)?;
        let domains = u32::try_from(self.domains.len()).map_err(|_| TooLarge)?;
        for domain in include.iter().chain(exclude) {
            let span = self.add(domain.as_ref())?;
            self.domains.push(span);
        }
        let action = match action {
            None => NO_ACTION,
            Some(action) => {
                self.actions.push(action);
                u32::try_from(self.actions.len() - 1).map_err(|_| TooLarge)?
            }
        };
        self.rules.push(Packed {
            selector,
            domains,
            include: include.len() as u16,
            exclude: exclude.len() as u16,
            action,
            exception,
        });
        Ok(())
    }

    fn add(&mut self, text: &str) -> Result<Span, TooLarge> {
        let start = u32::try_from(self.text.len()).map_err(|_| TooLarge)?;
        let len = u32::try_from(text.len()).map_err(|_| TooLarge)?;
        start.checked_add(len).ok_or(TooLarge)?;
        self.text.push_str(text);
        Ok(Span { start, len })
    }

    fn fit(mut self) -> Self {
        self.text.shrink_to_fit();
        self.rules.shrink_to_fit();
        self.domains.shrink_to_fit();
        self.actions.shrink_to_fit();
        self
    }

    fn text(&self, span: Span) -> &str {
        let start = span.start as usize;
        &self.text[start..start + span.len as usize]
    }

    pub(super) fn from_sorted(rules: Vec<Rule>) -> Option<Self> {
        let mut packed = Self::default();
        for rule in rules {
            packed
                .push(
                    &rule.selector,
                    rule.action,
                    &rule.include,
                    &rule.exclude,
                    rule.exception,
                )
                .ok()?;
        }
        Some(packed.fit())
    }

    pub(super) fn len(&self) -> usize {
        self.rules.len()
    }

    pub(super) fn get(&self, index: usize) -> RuleRef<'_> {
        let rule = self.rules[index];
        let start = rule.domains as usize;
        let middle = start + usize::from(rule.include);
        let end = middle + usize::from(rule.exclude);
        RuleRef {
            selector: self.text(rule.selector),
            action: self.actions.get(rule.action as usize),
            include: Domains {
                rules: self,
                spans: &self.domains[start..middle],
            },
            exclude: Domains {
                rules: self,
                spans: &self.domains[middle..end],
            },
            exception: rule.exception,
        }
    }

    pub(super) fn iter(&self) -> impl ExactSizeIterator<Item = RuleRef<'_>> {
        (0..self.len()).map(|index| self.get(index))
    }

    pub(super) fn strictly_ordered(&self) -> bool {
        (1..self.len()).all(|i| self.get(i - 1).order(&self.get(i)) == Ordering::Less)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Domains<'a> {
    rules: &'a Rules,
    spans: &'a [Span],
}

impl<'a> Domains<'a> {
    pub(super) fn iter(self) -> impl ExactSizeIterator<Item = &'a str> {
        self.spans.iter().map(move |span| self.rules.text(*span))
    }
    pub(super) fn len(self) -> usize {
        self.spans.len()
    }
    pub(super) fn is_empty(self) -> bool {
        self.spans.is_empty()
    }
    pub(super) fn strictly_ordered(self) -> bool {
        self.iter().zip(self.iter().skip(1)).all(|(a, b)| a < b)
    }
}

impl Serialize for Domains<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

#[derive(Clone, Copy)]
pub(super) struct RuleRef<'a> {
    pub(super) selector: &'a str,
    pub(super) action: Option<&'a Action>,
    pub(super) include: Domains<'a>,
    pub(super) exclude: Domains<'a>,
    pub(super) exception: bool,
}

impl RuleRef<'_> {
    /// The order of [`Rule`].
    fn order(&self, other: &Self) -> Ordering {
        self.selector
            .cmp(other.selector)
            .then_with(|| self.action.cmp(&other.action))
            .then_with(|| self.include.iter().cmp(other.include.iter()))
            .then_with(|| self.exclude.iter().cmp(other.exclude.iter()))
            .then_with(|| self.exception.cmp(&other.exception))
    }
}

/// Exactly as [`Rule`] is written.
impl Serialize for RuleRef<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let fields = 4 + usize::from(self.action.is_some());
        let mut rule = serializer.serialize_struct("Rule", fields)?;
        rule.serialize_field("selector", self.selector)?;
        if let Some(action) = self.action {
            rule.serialize_field("action", action)?;
        }
        rule.serialize_field("include", &self.include)?;
        rule.serialize_field("exclude", &self.exclude)?;
        rule.serialize_field("exception", &self.exception)?;
        rule.end()
    }
}

impl Serialize for Rules {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

#[derive(Deserialize)]
struct Text<'a>(#[serde(borrow)] Cow<'a, str>);

impl AsRef<str> for Text<'_> {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored<'a> {
    #[serde(borrow)]
    selector: Text<'a>,
    #[serde(default)]
    action: Option<Action>,
    #[serde(borrow)]
    include: Vec<Text<'a>>,
    #[serde(borrow)]
    exclude: Vec<Text<'a>>,
    exception: bool,
}

/// One rule at a time: the stored policy is never a tree of its strings.
impl<'de> Deserialize<'de> for Rules {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Rules;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("cosmetic rules")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Rules, A::Error> {
                let mut rules = Rules::default();
                while let Some(rule) = seq.next_element::<Stored<'de>>()? {
                    if rules.len() >= MAX_RULES {
                        return Err(A::Error::custom("too many rules"));
                    }
                    rules
                        .push(
                            rule.selector.as_ref(),
                            rule.action,
                            &rule.include,
                            &rule.exclude,
                            rule.exception,
                        )
                        .map_err(|_| A::Error::custom("rule is too large"))?;
                }
                Ok(rules.fit())
            }
        }
        deserializer.deserialize_seq(Visitor)
    }
}

/// Which rules a host's own names lead to, and which general selectors a
/// class or id leads to. Both are places in the rules, in the order of the
/// text they are found by.
#[derive(Debug)]
pub(super) struct Index {
    pub(super) rules: Rules,
    /// A place in `rules.domains` and the rule it belongs to.
    scoped: Vec<(u32, u32)>,
    /// Exclusion-only rules: everywhere but on the sites they name.
    exclusions: Vec<u32>,
    generic: Vec<u32>,
}

/// The class or id, with its mark, a general selector is found by. None for
/// one that starts with neither or whose name needs escapes or Unicode.
pub(super) fn plain_key(selector: &str) -> Option<&str> {
    let bytes = selector.as_bytes();
    if !matches!(bytes.first(), Some(b'.' | b'#')) {
        return None;
    }
    let name = bytes[1..]
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        .count();
    let ends = bytes
        .get(name + 1)
        .is_none_or(|next| next.is_ascii() && *next != b'\\');
    (name > 0 && ends).then(|| &selector[..name + 1])
}

impl Index {
    pub(super) fn new(rules: Rules, mut generic: Vec<u32>) -> Self {
        let mut scoped = Vec::with_capacity(rules.domains.len());
        let mut exclusions = Vec::new();
        for (index, rule) in rules.rules.iter().enumerate() {
            let index = index as u32;
            if rule.include == 0 && rule.exclude != 0 {
                exclusions.push(index);
            }
            scoped.extend((0..u32::from(rule.include)).map(|i| (rule.domains + i, index)));
        }
        let name = |place: u32| rules.text(rules.domains[place as usize]);
        scoped.sort_by(|a, b| name(a.0).cmp(name(b.0)));
        scoped.shrink_to_fit();
        let key = |rule: &u32| plain_key(rules.text(rules.rules[*rule as usize].selector));
        generic.retain(|rule| key(rule).is_some());
        generic.sort_by(|a, b| key(a).cmp(&key(b)));
        generic.shrink_to_fit();
        Self {
            rules,
            scoped,
            exclusions,
            generic,
        }
    }

    pub(super) fn exclusions(&self) -> impl Iterator<Item = RuleRef<'_>> {
        self.exclusions.iter().map(|i| self.rules.get(*i as usize))
    }

    /// The rules that name exactly `domain`.
    pub(super) fn naming<'a>(
        &'a self,
        domain: &str,
    ) -> impl Iterator<Item = RuleRef<'a>> + use<'a> {
        let name = |place: u32| self.rules.text(self.rules.domains[place as usize]);
        let start = self.scoped.partition_point(|(d, _)| name(*d) < domain);
        let len = self.scoped[start..].partition_point(|(d, _)| name(*d) == domain);
        self.scoped[start..start + len]
            .iter()
            .map(|(_, rule)| self.rules.get(*rule as usize))
    }

    fn generic_selector(&self, place: u32) -> &str {
        self.rules.text(self.rules.rules[place as usize].selector)
    }

    /// General selectors for a class or id written with its mark.
    pub(super) fn generic(&self, token: &str) -> impl Iterator<Item = &str> {
        let key = |rule: &u32| plain_key(self.generic_selector(*rule));
        let start = self.generic.partition_point(|rule| key(rule) < Some(token));
        let len = self.generic[start..].partition_point(|rule| key(rule) == Some(token));
        self.generic[start..start + len]
            .iter()
            .map(|rule| self.generic_selector(*rule))
    }

    #[cfg(test)]
    pub(super) fn generic_selectors(&self) -> impl Iterator<Item = &str> {
        self.generic.iter().map(|rule| self.generic_selector(*rule))
    }

    pub(super) fn has_generic(&self) -> bool {
        !self.generic.is_empty()
    }

    /// The general selectors by name, as `[[name, [selector, ..]], ..]`.
    pub(super) fn table(&self) -> impl Serialize + '_ {
        Table(self)
    }
}

struct Table<'a>(&'a Index);
struct Selectors<'a>(&'a Index, &'a [u32]);

impl Serialize for Table<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let key = |rule: &u32| plain_key(self.0.generic_selector(*rule));
        serializer.collect_seq(
            self.0
                .generic
                .chunk_by(|a, b| key(a) == key(b))
                .map(|same| (key(&same[0]), Selectors(self.0, same))),
        )
    }
}

impl Serialize for Selectors<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.1.iter().map(|rule| self.0.generic_selector(*rule)))
    }
}

const _: () = assert!(MAX_SCOPE_DOMAINS <= u16::MAX as usize && size_of::<Packed>() == 24);
