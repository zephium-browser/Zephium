use crate::{Error, Mode, Result};
use std::{collections::HashMap, sync::LazyLock};
use url::Url;
pub use zephium_core::product::{FieldEntry, FieldTarget, ProfileId};
use zephium_core::search::ShortcutRegistry;
use zephium_core::{
    home::normalized,
    navigation,
    search::{normalized_match_quality, remote_query_allowed, MAX_RESULTS},
};
use zephium_map::{query::PassageKind, read_query, QueryKind};

static DEFAULTS: LazyLock<ShortcutRegistry> = LazyLock::new(ShortcutRegistry::default);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Address(Url),
    Answer(crate::InstantAnswer),
    Switch(FieldTarget),
    Search(String, Mode),
    Question(String),
    Command(String),
    Mode(Mode),
}

pub struct Suggestion {
    pub title: String,
    pub kind: Option<&'static str>,
    pub action: Action,
}

impl Suggestion {
    pub fn shortcut(registry: &ShortcutRegistry, input: &str) -> Option<Self> {
        let (entry, q) = registry.active(input)?;
        Some(Self {
            kind: None,
            title: entry.name.clone(),
            action: Action::Address(entry.resolve(&q)?),
        })
    }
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
    homes: HashMap<String, usize>,
    shortcuts: Option<ShortcutRegistry>,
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
        let mut homes = HashMap::new();
        let mut ambiguous = std::collections::HashSet::new();
        for (i, row) in rows.iter().enumerate() {
            let history = row.entry.target == FieldTarget::History;
            if !history && row.entry.address.is_empty() && !row.title.is_empty() {
                titles.entry(row.title.clone()).or_insert(i);
            }
            let Ok(url) = Url::parse(&row.entry.address) else {
                continue;
            };
            if url.scheme() == "https"
                && url.port().is_none()
                && let Some(key) = crate::sites::site_key(&url)
                && (matches!(row.entry.target, FieldTarget::App(_))
                    || url.path() == "/" && url.query().is_none() && url.fragment().is_none())
            {
                let key = key.to_ascii_lowercase();
                let prior = *homes.entry(key.clone()).or_insert(i);
                if prior != i
                    && !matches!(rows[prior].entry.target, FieldTarget::App(_))
                    && let Ok(first) = Url::parse(&rows[prior].entry.address)
                    && !crate::matches_site(&url, &first)
                {
                    ambiguous.insert(key);
                }
            }
            if !history {
                urls.entry(url).or_insert(i);
            }
        }
        homes.retain(|name, _| !ambiguous.contains(name));
        Self {
            profile,
            rows,
            titles,
            urls,
            homes,
            shortcuts: None,
        }
    }

    pub fn with_shortcuts(mut self, shortcuts: ShortcutRegistry) -> Self {
        self.shortcuts = Some(shortcuts);
        self
    }

    pub fn shortcut(&self, profile: ProfileId, input: &str) -> Option<Suggestion> {
        if self.profile != profile {
            return None;
        }
        Suggestion::shortcut(self.shortcuts.as_ref().unwrap_or(&DEFAULTS), input)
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
        if let Some(shortcut) = self.shortcut(profile, input) {
            return Ok(shortcut.action);
        }
        if let Some(answer) = crate::instant(text, None) {
            return Ok(Action::Answer(answer));
        }
        if let Some(&i) = self.homes.get(&text.to_ascii_lowercase()) {
            let row = &self.rows[i].entry;
            if row.target == FieldTarget::History {
                return Ok(Action::Address(
                    Url::parse(&row.address).map_err(|_| Error::Invalid)?,
                ));
            }
            return Ok(switch(&i));
        }
        if let Some((_, url)) = crate::known_site(text) {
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

    fn destinations(&self, q: &str) -> Vec<Suggestion> {
        let mut matches = Vec::new();
        let sites = crate::sites_starting_with(q);
        let mut add = |name: &str, url: Url, kind: Option<&'static str>| {
            if matches.iter().any(|s: &Suggestion| {
                let Action::Address(prior) = &s.action else {
                    return false;
                };
                prior == &url
                    || s.title.eq_ignore_ascii_case(name)
                        && (crate::matches_site(prior, &url)
                            || zephium_map::SiteKey::from_url(prior)
                                == zephium_map::SiteKey::from_url(&url))
            }) {
                return;
            }
            matches.push(Suggestion {
                title: name.into(),
                kind,
                action: Action::Address(url),
            });
        };
        for site in sites
            .iter()
            .filter(|s| s.name.eq_ignore_ascii_case(q) && crate::sites::kind(s.name).is_none())
        {
            if let Some(url) = site.url() {
                add(site.name, url, Some(site.kind))
            }
        }
        // A bare shortcut can suggest the site, but only a space activates it.
        if !q.contains(' ')
            && let Some(s) = self.shortcut(self.profile, &format!("{q} "))
            && let Action::Address(url) = s.action
        {
            add(&s.title, url, Some("Site search"));
        }
        for (name, _) in crate::sites::SITES {
            if name.to_ascii_lowercase().starts_with(q)
                && let Some((_, url)) = crate::known_site(name)
            {
                let kind = crate::sites::kind(name);
                add(name, url, kind)
            }
        }
        for &(name, domain, kind) in crate::sites::ALTERNATIVES {
            if name.to_ascii_lowercase().starts_with(q)
                && let Ok(url) = Url::parse(&format!("https://{domain}/"))
            {
                add(name, url, Some(kind))
            }
        }
        for site in sites {
            if let Some(url) = site.url() {
                add(site.name, url, Some(site.kind))
            }
        }
        matches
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
                kind: None,
                title: input.trim().into(),
                action,
            }]);
        }
        if let Some(shortcut) = self.shortcut(profile, input) {
            return Ok(vec![shortcut]);
        }
        let q = normalized(input);
        let typing = !web.is_some_and(|w| w.submitted && w.profile == profile && w.query == q);
        let prefix = typing && q.chars().nth(1).is_some() && navigation::is_query(input);
        let destinations = if prefix && !matches!(action, Action::Answer(..) | Action::Question(..))
        {
            self.destinations(&q)
        } else {
            Vec::new()
        };
        let mut out = Vec::new();
        if matches!(action, Action::Search(..))
            && prefix
            && (!destinations.is_empty() || web.is_none())
        {
            out.push(Suggestion {
                title: input.trim().into(),
                kind: None,
                action: action.clone(),
            });
        }
        if matches!(
            action,
            Action::Address(_) | Action::Switch(_) | Action::Answer(_)
        ) {
            let title = if let Action::Answer(answer) = &action {
                answer.local()
            } else {
                crate::known_site(input)
                    .map(|(name, _)| name.to_owned())
                    .or_else(|| {
                        self.homes
                            .get(&input.trim().to_ascii_lowercase())
                            .map(|i| self.rows[*i].entry.title.clone())
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| input.trim().into())
            };
            let kind = match &action {
                Action::Address(url) => crate::sites::kind(&title).or_else(|| {
                    crate::catalog::exact(input)
                        .into_iter()
                        .find(|s| crate::catalog::agrees(*s, url))
                        .map(|s| s.kind)
                }),
                _ => None,
            };
            out.push(Suggestion {
                title,
                action,
                kind,
            });
            if navigation::is_query(input) {
                out.push(Suggestion {
                    kind: None,
                    title: input.trim().into(),
                    action: Action::Search(input.trim().into(), Mode::Everything),
                });
            }
        }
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
                    kind: None,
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
                        kind: None,
                        title: phrase.clone(),
                        action: Action::Search(phrase.clone(), Mode::Everything),
                    },
                ));
            }
        }
        // Personal matches precede catalog completions. A completion never
        // changes the action selected by understand().
        ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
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
        let mut at = out
            .iter()
            .enumerate()
            .find(|(i, r)| {
                *i > 0 && matches!(r.action, Action::Search(..)) && normalized(&r.title) != q
            })
            .map_or(out.len(), |(i, _)| i);
        for candidate in destinations {
            if at >= MAX_RESULTS {
                break;
            }
            if out.iter().any(|r| {
                r.action == candidate.action
                    || r.title.eq_ignore_ascii_case(&candidate.title)
                        && match (&r.action, &candidate.action) {
                            (Action::Switch(..), _) => true,
                            (Action::Address(a), Action::Address(b)) => crate::matches_site(a, b),
                            _ => false,
                        }
            }) {
                continue;
            }
            out.insert(at, candidate);
            at += 1;
        }
        out.truncate(MAX_RESULTS);
        Ok(out)
    }
}

pub struct WebSuggestions {
    profile: ProfileId,
    query: String,
    phrases: Vec<String>,
    submitted: bool,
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
        let mut results = Self::collect(profile, normalized(query), phrases);
        results.submitted = true;
        Ok(results)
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
            submitted: false,
        }
    }
}
