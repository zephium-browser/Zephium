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

#[derive(Clone)]
pub struct Suggestion {
    pub title: String,
    pub kind: Option<&'static str>,
    pub action: Action,
    pub shortcut_query: Option<String>,
}

impl Suggestion {
    pub fn shortcut(registry: &ShortcutRegistry, input: &str) -> Option<Self> {
        Self::resolve_shortcut(registry, input).ok().flatten()
    }

    fn resolve_shortcut(registry: &ShortcutRegistry, input: &str) -> Result<Option<Self>> {
        let Some((entry, q)) = registry.active(input) else {
            return Ok(None);
        };
        Ok(Some(Self {
            kind: None,
            title: entry.name.clone(),
            action: Action::Address(entry.resolve(&q).ok_or(Error::Invalid)?),
            shortcut_query: Some(q.into_owned()),
        }))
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
    locale: crate::catalog::Locale,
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
                && (matches!(row.entry.target, FieldTarget::App(_))
                    || url.path() == "/" && url.query().is_none() && url.fragment().is_none())
                && let Some(key) = crate::sites::site_key(&url)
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
            locale: crate::catalog::Locale::system(),
        }
    }

    /// Replay the same local ranking for a specific system locale.
    pub fn with_locale(mut self, tag: &str) -> Self {
        self.locale = crate::catalog::Locale::parse(tag);
        self
    }

    pub fn with_shortcuts(mut self, shortcuts: ShortcutRegistry) -> Self {
        self.shortcuts = Some(shortcuts);
        self
    }

    pub fn shortcut(&self, profile: ProfileId, input: &str) -> Option<Suggestion> {
        self.resolve_shortcut(profile, input).ok().flatten()
    }

    fn resolve_shortcut(&self, profile: ProfileId, input: &str) -> Result<Option<Suggestion>> {
        if self.profile != profile {
            return Err(Error::Refused);
        }
        if input.len() > 2048 || input.trim().is_empty() || input.chars().any(char::is_control) {
            return Err(Error::Invalid);
        }
        Suggestion::resolve_shortcut(self.shortcuts.as_ref().unwrap_or(&DEFAULTS), input)
    }

    /// Words after a site shortcut that make no address, such as a file path.
    /// Nothing else should then be offered for them.
    pub fn rejects_shortcut(&self, input: &str) -> bool {
        self.shortcuts
            .as_ref()
            .unwrap_or(&DEFAULTS)
            .active(input)
            .is_some_and(|(entry, words)| entry.resolve(&words).is_none())
    }

    pub fn understand(&self, profile: ProfileId, input: &str) -> Result<Action> {
        if let Some(shortcut) = self.resolve_shortcut(profile, input)? {
            return Ok(shortcut.action);
        }
        self.classify(input.trim())
    }

    fn classify(&self, text: &str) -> Result<Action> {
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
        // What the person named exactly comes before the catalog of sites.
        if let Some(hit) = self.titles.get(&normalized(text)) {
            return Ok(switch(hit));
        }
        // Who types the name of a company looks it up; a mailbox is opened.
        if let Some((_, url)) = crate::place_to_use(text) {
            return Ok(self
                .urls
                .get(&url)
                .map(switch)
                .unwrap_or(Action::Address(url)));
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

    /// Only catalog matches, in this field's language and region.
    pub fn sites_starting_with(&self, text: &str) -> Vec<crate::SiteMatch> {
        crate::catalog::starting(text, self.locale)
    }

    fn destinations(&self, q: &str) -> Vec<Suggestion> {
        // A bare shortcut can suggest the site, but only a space activates it.
        if !q.contains(' ')
            && let Some(mut s) = self.shortcut(self.profile, &format!("{q} "))
        {
            s.kind = Some("Site search");
            return vec![s];
        }
        self.sites_starting_with(q)
            .into_iter()
            .filter_map(|s| {
                Some(Suggestion {
                    title: s.name.into(),
                    kind: Some(s.kind),
                    action: Action::Address(s.url()?),
                    shortcut_query: None,
                })
            })
            .collect()
    }

    /// The caller accepts the selected row's action. Late completions only append.
    pub fn suggest(
        &self,
        profile: ProfileId,
        input: &str,
        web: Option<&WebSuggestions>,
    ) -> Result<Vec<Suggestion>> {
        if let Some(shortcut) = self.resolve_shortcut(profile, input)? {
            return Ok(vec![shortcut]);
        }
        let action = self.classify(input.trim())?;
        if matches!(action, Action::Command(_) | Action::Mode(_)) {
            return Ok(vec![Suggestion {
                kind: None,
                title: input.trim().into(),
                action,
                shortcut_query: None,
            }]);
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
        let mut out = Vec::new();
        let search = || Suggestion {
            title: input.trim().into(),
            kind: None,
            action: Action::Search(input.trim().into(), Mode::Everything),
            shortcut_query: None,
        };
        let stale = web.is_some_and(|w| w.profile != profile || w.query != q);
        if matches!(action, Action::Search(..))
            && prefix
            && (!destinations.is_empty() || top.is_empty() && !stale)
        {
            out.push(search());
            // Its own site is one step away.
            let home = crate::known_site(input).map(|(_, url)| Action::Address(url));
            out.extend(
                destinations
                    .iter()
                    .find(|r| Some(&r.action) == home.as_ref())
                    .cloned(),
            );
        }
        if matches!(
            action,
            Action::Address(_) | Action::Switch(_) | Action::Answer(_) | Action::Question(_)
        ) {
            let matching = destinations.iter().find(|r| r.action == action);
            let title = match &action {
                Action::Answer(answer) => answer.local(),
                Action::Switch(target) => self
                    .rows
                    .iter()
                    .find(|r| &r.entry.target == target)
                    .map(|r| r.entry.title.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| input.trim().into()),
                _ => matching.map_or_else(|| input.trim().into(), |r| r.title.clone()),
            };
            out.push(Suggestion {
                title,
                kind: matching
                    .filter(|r| r.shortcut_query.is_none())
                    .and_then(|r| r.kind),
                action,
                shortcut_query: None,
            });
            if navigation::is_query(input) {
                out.push(search());
            }
        }
        let mut personal = Vec::new();
        for (_, i) in top {
            let e = &self.rows[i].entry;
            let address = Url::parse(&e.address).ok();
            let action = if e.target == FieldTarget::History {
                let Some(u) = address.clone() else { continue };
                Action::Address(u)
            } else {
                Action::Switch(e.target.clone())
            };
            let duplicate = address.is_some_and(|url| {
                if personal.iter().any(|p| same_page(p, &url)) {
                    return true;
                }
                personal.push(url);
                false
            });
            if !duplicate && !out.iter().any(|r| r.action == action) {
                out.push(Suggestion {
                    title: e.title.clone(),
                    kind: None,
                    action,
                    shortcut_query: None,
                });
                if out.len() == MAX_RESULTS {
                    break;
                }
            }
        }
        for candidate in destinations {
            if let Action::Address(url) = &candidate.action
                && !personal
                    .iter()
                    .any(|p| same_page(p, url) || url.path() == "/" && crate::matches_site(p, url))
                && !out.iter().any(|r| r.action == candidate.action)
            {
                out.push(candidate);
            }
        }
        if let Some(web) = web.filter(|_| !stale && remote_query_allowed(input)) {
            for phrase in &web.phrases {
                if !out.iter().any(|r| r.title.eq_ignore_ascii_case(phrase)) {
                    out.push(Suggestion {
                        kind: None,
                        title: phrase.clone(),
                        action: Action::Search(phrase.clone(), Mode::Everything),
                        shortcut_query: None,
                    });
                }
            }
        }
        out.truncate(MAX_RESULTS);
        Ok(out)
    }
}

fn same_page(a: &Url, b: &Url) -> bool {
    a == b
        || crate::matches_site(a, b)
            && a.path() == b.path()
            && a.query() == b.query()
            && a.fragment() == b.fragment()
}

pub struct WebSuggestions {
    profile: ProfileId,
    query: String,
    phrases: Vec<String>,
    submitted: bool,
}

impl WebSuggestions {
    pub fn phrases(&self) -> &[String] {
        &self.phrases
    }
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
