use crate::{Error, Mode, Result};
use std::collections::HashMap;
use url::Url;
pub use zephium_core::product::{FieldEntry, FieldTarget, ProfileId};
use zephium_core::{
    home::normalized,
    navigation,
    search::{normalized_match_quality, remote_query_allowed, MAX_RESULTS},
};
use zephium_map::{query::PassageKind, read_query, QueryKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Address(Url),
    Switch(FieldTarget),
    Search(String, Mode),
    Question(String),
    Command(String),
    Mode(Mode),
}

pub struct Suggestion {
    pub title: String,
    pub action: Action,
}

struct Row {
    entry: FieldEntry,
    title: String,
    address: String,
}

pub struct Field {
    profile: ProfileId,
    rows: Vec<Row>,
    titles: HashMap<String, usize>,
    urls: HashMap<Url, usize>,
}

fn priority(target: &FieldTarget) -> u16 {
    match target {
        FieldTarget::App(_) => 45,
        FieldTarget::Card(..) => 40,
        FieldTarget::Workspace(..) => 35,
        FieldTarget::History => 12,
    }
}

impl Field {
    pub fn new(profile: ProfileId, entries: impl IntoIterator<Item = FieldEntry>) -> Self {
        let mut rows: Vec<_> = entries
            .into_iter()
            .take(12_000)
            .filter(|e| {
                e.title.len() <= 4096
                    && e.address.len() <= 8192
                    && (e.address.is_empty() || navigation::is_allowed_str(&e.address))
            })
            .map(|entry| Row {
                title: normalized(&entry.title),
                address: entry.address.to_lowercase(),
                entry,
            })
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse(priority(&r.entry.target)));
        let mut titles = HashMap::new();
        let mut urls = HashMap::new();
        for (i, row) in rows.iter().enumerate() {
            if row.entry.target == FieldTarget::History {
                continue;
            }
            if !row.title.is_empty() {
                titles.entry(row.title.clone()).or_insert(i);
            }
            if let Ok(url) = Url::parse(&row.entry.address) {
                urls.entry(url).or_insert(i);
            }
        }
        Self {
            profile,
            rows,
            titles,
            urls,
        }
    }

    pub fn understand(&self, profile: ProfileId, input: &str) -> Result<Action> {
        if self.profile != profile {
            return Err(Error::Refused);
        }
        let text = input.trim();
        if input.len() > 2048 || text.is_empty() || text.chars().any(char::is_control) {
            return Err(Error::Invalid);
        }
        if let Some(command) = text.strip_prefix('/') {
            let (name, rest) = command
                .split_once(char::is_whitespace)
                .unwrap_or((command, ""));
            if !(1..=63).contains(&name.len())
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return Err(Error::Invalid);
            }
            let mode = match name.to_ascii_lowercase().as_str() {
                "everything" => Mode::Everything,
                "shopping" => Mode::Shopping,
                "research" => Mode::Research,
                "companies" => Mode::Companies,
                "people" => Mode::People,
                "finance" => Mode::Finance,
                _ => return Ok(Action::Command(command.into())),
            };
            let rest = rest.trim();
            return if rest.is_empty() {
                Ok(Action::Mode(mode))
            } else if navigation::search_query(rest).is_some() {
                Ok(Action::Search(rest.into(), mode))
            } else {
                Err(Error::Invalid)
            };
        }
        let switch = |&i: &usize| Action::Switch(self.rows[i].entry.target.clone());
        // Page titles are untrusted and must never intercept typed addresses.
        if !navigation::is_query(text) {
            let url = navigation::classify(text).ok_or(Error::Invalid)?;
            return Ok(self
                .urls
                .get(&url)
                .map(switch)
                .unwrap_or(Action::Address(url)));
        }
        if let Some(hit) = self.titles.get(&normalized(text)) {
            return Ok(switch(hit));
        }
        let query = read_query(text).map_err(|_| Error::Invalid)?;
        Ok(
            if text.ends_with('?')
                || matches!(
                    query.kind(),
                    QueryKind::Passage {
                        kind: PassageKind::Question
                    }
                )
            {
                Action::Question(text.into())
            } else {
                Action::Search(text.into(), Mode::Everything)
            },
        )
    }

    /// The caller can re-rank when web completions arrive. A late echo
    /// cannot change what Enter means, and web text is always a search.
    pub fn suggest(
        &self,
        profile: ProfileId,
        input: &str,
        web: Option<&WebSuggestions>,
    ) -> Result<Vec<Suggestion>> {
        let action = self.understand(profile, input)?;
        if matches!(action, Action::Command(_) | Action::Mode(_)) {
            return Ok(vec![Suggestion {
                title: input.trim().into(),
                action,
            }]);
        }
        let q = normalized(input);
        let mut top: Vec<(u16, usize)> = Vec::with_capacity(MAX_RESULTS + 1);
        for (i, row) in self.rows.iter().enumerate() {
            let quality = normalized_match_quality(&q, &row.title, &row.address);
            if quality == 0 {
                continue;
            }
            let score = quality + priority(&row.entry.target);
            let at = top.partition_point(|(s, _)| *s >= score);
            if at < MAX_RESULTS {
                top.insert(at, (score, i));
                top.truncate(MAX_RESULTS);
            }
        }
        let mut ranked = Vec::new();
        for (score, i) in top {
            let e = &self.rows[i].entry;
            let action = if e.target == FieldTarget::History {
                let Ok(u) = Url::parse(&e.address) else {
                    continue;
                };
                Action::Address(u)
            } else {
                Action::Switch(e.target.clone())
            };
            ranked.push((
                score,
                Suggestion {
                    title: e.title.clone(),
                    action,
                },
            ));
        }
        if let Some(web) =
            web.filter(|w| w.profile == profile && w.query == q && remote_query_allowed(input))
        {
            for phrase in &web.phrases {
                let score = normalized_match_quality(&q, &normalized(phrase), "").min(80);
                ranked.push((
                    score,
                    Suggestion {
                        title: phrase.clone(),
                        action: Action::Search(phrase.clone(), Mode::Everything),
                    },
                ));
            }
        }
        ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let mut out = Vec::new();
        for (_, hit) in ranked {
            if !out.iter().any(|h: &Suggestion| {
                h.action == hit.action || normalized(&h.title) == normalized(&hit.title)
            }) {
                out.push(hit);
                if out.len() == MAX_RESULTS {
                    break;
                }
            }
        }
        Ok(out)
    }
}

pub struct WebSuggestions {
    profile: ProfileId,
    query: String,
    phrases: Vec<String>,
}

impl WebSuggestions {
    /// Bounded OpenSearch response supplied by the profile's suggestion transport.
    pub fn parse(profile: ProfileId, query: &str, body: &[u8]) -> Result<Self> {
        if !remote_query_allowed(query) || body.len() > 32 * 1024 {
            return Err(Error::Refused);
        }
        let data: serde_json::Value = serde_json::from_slice(body).map_err(|_| Error::Protocol)?;
        let query = normalized(query);
        if data[0].as_str().map(normalized).as_ref() != Some(&query) {
            return Err(Error::Protocol);
        }
        let phrases = data[1]
            .as_array()
            .ok_or(Error::Protocol)?
            .iter()
            .filter_map(|s| s.as_str());
        Ok(Self::collect(profile, query, phrases))
    }

    /// Reuse an admitted stream without sending keystrokes to a second endpoint.
    pub fn from_subject(profile: ProfileId, subject: &crate::Subject) -> Result<Self> {
        let query = &subject.request().query;
        if !remote_query_allowed(query) {
            return Err(Error::Refused);
        }
        let phrases = subject
            .entity()
            .into_iter()
            .flat_map(|entity| entity.related.iter().map(|r| r.name.as_str()))
            .chain(
                subject
                    .hits()
                    .iter()
                    .map(|hit| hit.first.item.title.as_str()),
            );
        Ok(Self::collect(profile, normalized(query), phrases))
    }

    fn collect<'a>(
        profile: ProfileId,
        query: String,
        phrases: impl Iterator<Item = &'a str>,
    ) -> Self {
        let phrases = phrases
            .take(10)
            .map(str::trim)
            .filter(|s| {
                s.len() <= 512
                    && !s.chars().any(char::is_control)
                    && navigation::search_query(s).is_some()
            })
            .take(4)
            .map(str::to_owned)
            .collect();
        Self {
            profile,
            query,
            phrases,
        }
    }
}
