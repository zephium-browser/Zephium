//! Offline inline completion for the address field.
//!
//! Matching lives here so the shell, the native overlay and tests share one
//! deterministic ranking policy. Inputs are candidates gathered by the shell
//! from open tabs, bookmarks, history, submitted searches and a small curated
//! list of popular sites. No network provider takes part.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use specta::Type;
use url::Url;

use crate::navigation;

/// What accepting a completion means: go to a canonical address or search for
/// the completed phrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum CompletionKind {
    Url,
    Search,
}

/// One inline completion: the typed prefix stays exactly as typed, the suffix
/// is what the field draws ahead of the caret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AddressCompletion {
    pub kind: CompletionKind,
    /// The whole field text when the suggestion is accepted.
    pub completion_text: String,
    /// Only the appended part after the typed text.
    pub suffix: String,
    /// Canonical navigation target: an absolute URL for `Url`, the search
    /// phrase for `Search`.
    pub target: String,
}

/// Where a candidate came from. Higher tiers win at equal evidence; the
/// numeric policy lives in [`complete`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionSource {
    OpenTab,
    Bookmark,
    History,
    SearchQuery,
    Popular,
}

/// One thing that may complete the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub source: CompletionSource,
    /// An absolute URL for URL sources, the submitted phrase for a search.
    pub value: String,
    /// How many times the source was used; at least one.
    pub count: u32,
    /// Unix seconds of the last use, zero when unknown.
    pub last_used: i64,
    /// Order the source reported it in, lower first. The store already ranks
    /// history by frecency, so earlier rows get a small boost.
    pub rank: u32,
}

impl Candidate {
    pub fn new(source: CompletionSource, value: impl Into<String>) -> Self {
        Self {
            source,
            value: value.into(),
            count: 1,
            last_used: 0,
            rank: 0,
        }
    }

    pub fn counted(mut self, count: u32, last_used: i64) -> Self {
        self.count = count.max(1);
        self.last_used = last_used;
        self
    }

    pub fn ranked(mut self, rank: u32) -> Self {
        self.rank = rank;
        self
    }
}

/// Curated offline fallback, roughly ordered by global popularity. It only
/// ever answers with a host prefix of at least two characters and always
/// scores below a real history match.
pub const POPULAR_SITES: &[&str] = &[
    "google.com",
    "youtube.com",
    "facebook.com",
    "instagram.com",
    "wikipedia.org",
    "x.com",
    "twitter.com",
    "amazon.com",
    "tiktok.com",
    "reddit.com",
    "whatsapp.com",
    "linkedin.com",
    "netflix.com",
    "gmail.com",
    "discord.com",
    "spotify.com",
    "github.com",
    "pinterest.com",
    "twitch.tv",
    "microsoft.com",
    "apple.com",
    "bing.com",
    "duckduckgo.com",
    "yahoo.com",
    "ebay.com",
    "paypal.com",
    "stackoverflow.com",
    "stackexchange.com",
    "medium.com",
    "notion.so",
    "figma.com",
    "chatgpt.com",
    "openai.com",
    "claude.ai",
    "anthropic.com",
    "gemini.google.com",
    "dropbox.com",
    "drive.google.com",
    "docs.google.com",
    "mail.google.com",
    "maps.google.com",
    "calendar.google.com",
    "photos.google.com",
    "translate.google.com",
    "play.google.com",
    "store.google.com",
    "outlook.com",
    "office.com",
    "live.com",
    "zoom.us",
    "teams.microsoft.com",
    "slack.com",
    "trello.com",
    "asana.com",
    "monday.com",
    "airbnb.com",
    "booking.com",
    "expedia.com",
    "tripadvisor.com",
    "uber.com",
    "lyft.com",
    "doordash.com",
    "ubereats.com",
    "walmart.com",
    "target.com",
    "bestbuy.com",
    "ikea.com",
    "etsy.com",
    "shopify.com",
    "aliexpress.com",
    "temu.com",
    "alibaba.com",
    "quora.com",
    "substack.com",
    "wordpress.com",
    "blogger.com",
    "tumblr.com",
    "flickr.com",
    "vimeo.com",
    "dailymotion.com",
    "soundcloud.com",
    "bandcamp.com",
    "imdb.com",
    "rottentomatoes.com",
    "goodreads.com",
    "nytimes.com",
    "bbc.com",
    "cnn.com",
    "reuters.com",
    "theguardian.com",
    "forbes.com",
    "bloomberg.com",
    "wsj.com",
    "hackernews.com",
    "news.ycombinator.com",
    "producthunt.com",
    "vercel.com",
    "netlify.com",
    "cloudflare.com",
    "digitalocean.com",
    "heroku.com",
    "aws.amazon.com",
    "azure.microsoft.com",
    "gitlab.com",
    "bitbucket.org",
    "npmjs.com",
    "pypi.org",
    "crates.io",
    "docker.com",
    "kubernetes.io",
    "rust-lang.org",
    "developer.mozilla.org",
    "w3schools.com",
    "geeksforgeeks.org",
    "leetcode.com",
    "kaggle.com",
    "coursera.org",
    "udemy.com",
    "edx.org",
    "khanacademy.org",
    "duolingo.com",
    "archive.org",
    "patreon.com",
    "kickstarter.com",
    "indeed.com",
    "glassdoor.com",
    "yelp.com",
    "trip.com",
    "weather.com",
    "accuweather.com",
    "speedtest.net",
    "canva.com",
    "adobe.com",
    "behance.net",
    "dribbble.com",
    "unsplash.com",
    "pexels.com",
    "deviantart.com",
    "steampowered.com",
    "steamcommunity.com",
    "epicgames.com",
    "roblox.com",
    "minecraft.net",
    "ea.com",
    "playstation.com",
    "xbox.com",
    "nintendo.com",
    "telegram.org",
    "web.whatsapp.com",
    "signal.org",
    "threads.net",
    "snapchat.com",
    "telegram.me",
    "mega.nz",
    "proton.me",
    "protonmail.com",
    "icloud.com",
];

/// Best completion for `input` among `candidates`, or `None` when nothing
/// extends what was typed.
pub fn complete(input: &str, candidates: &[Candidate], now: i64) -> Option<AddressCompletion> {
    if input.is_empty() || input.len() > 256 || input.trim() != input {
        return None;
    }
    // One character is never confident enough: typing "i" must stay quiet.
    if input.chars().count() < 2 {
        return None;
    }
    let typed = parse_url_input(input);
    let query_like = !input.contains(['.', '/', ':', '?', '#', '@', '\\']);
    let mut best: Option<(f64, AddressCompletion)> = None;
    let mut seen: HashMap<String, f64> = HashMap::new();

    let mut consider = |score: f64, completion: AddressCompletion| {
        let key = match completion.kind {
            CompletionKind::Url => format!("url:{}", completion.target.to_ascii_lowercase()),
            CompletionKind::Search => format!("search:{}", completion.target.to_ascii_lowercase()),
        };
        let quality = 10.0 * (input.len() as f64 / completion.completion_text.len().max(1) as f64);
        let total = score + quality;
        if seen.get(&key).is_some_and(|previous| *previous >= total) {
            return;
        }
        seen.insert(key, total);
        let replace = match &best {
            None => true,
            Some((previous, current)) => {
                total > *previous
                    || (total == *previous
                        && (completion.completion_text.len() < current.completion_text.len()
                            || (completion.completion_text.len() == current.completion_text.len()
                                && completion.target < current.target)))
            }
        };
        if replace {
            best = Some((total, completion));
        }
    };

    for candidate in candidates {
        match candidate.source {
            CompletionSource::SearchQuery => {
                if !query_like {
                    continue;
                }
                let Some(completion) = query_completion(input, &candidate.value) else {
                    continue;
                };
                let score =
                    250.0 + 2.0 * frecency(candidate, now) - f64::from(candidate.rank) * 8.0;
                consider(score, completion);
            }
            source => {
                let Some(typed) = &typed else {
                    continue;
                };
                let Some(completion) = url_completion(input, typed, &candidate.value) else {
                    continue;
                };
                let score = match source {
                    CompletionSource::OpenTab => 2000.0 + frecency(candidate, now),
                    CompletionSource::Bookmark => 1400.0 + frecency(candidate, now),
                    CompletionSource::History => 1200.0 + frecency(candidate, now),
                    CompletionSource::Popular => {
                        let rank = POPULAR_SITES
                            .iter()
                            .position(|host| {
                                completion
                                    .target
                                    .eq_ignore_ascii_case(&format!("https://{host}"))
                                    || completion
                                        .target
                                        .eq_ignore_ascii_case(&format!("http://{host}"))
                            })
                            .unwrap_or(POPULAR_SITES.len());
                        let lift = (POPULAR_SITES.len().saturating_sub(rank) as f64
                            / POPULAR_SITES.len() as f64)
                            * 300.0;
                        500.0 + lift
                    }
                    CompletionSource::SearchQuery => unreachable!(),
                };
                let score = match source {
                    CompletionSource::Popular => score,
                    _ => score - f64::from(candidate.rank) * 8.0,
                };
                consider(score, completion);
            }
        }
    }

    best.map(|(_, completion)| completion)
}

fn frecency(candidate: &Candidate, now: i64) -> f64 {
    let count = candidate.count.max(1) as f64;
    count.ln_1p() * recency_weight(candidate.last_used, now)
}

fn recency_weight(last_used: i64, now: i64) -> f64 {
    if last_used <= 0 {
        return 10.0;
    }
    let age = now.saturating_sub(last_used).max(0);
    match age {
        0..=86_400 => 100.0,
        86_401..=604_800 => 70.0,
        604_801..=2_592_000 => 50.0,
        2_592_001..=7_776_000 => 30.0,
        _ => 10.0,
    }
}

struct Typed<'a> {
    scheme: Option<&'static str>,
    rest: &'a str,
    host_end: usize,
    keep_www: bool,
}

fn parse_url_input(input: &str) -> Option<Typed<'_>> {
    if input.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = input.to_ascii_lowercase();
    let (scheme, scheme_len) = if lower.starts_with("https://") {
        (Some("https"), "https://".len())
    } else if lower.starts_with("http://") {
        (Some("http"), "http://".len())
    } else if lower.contains("://")
        || lower.starts_with("mailto:")
        || lower.starts_with("javascript:")
    {
        return None;
    } else {
        (None, 0)
    };
    let rest = &input[scheme_len..];
    if rest.is_empty() {
        return None;
    }
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..host_end];
    if host.is_empty()
        || host.contains(['@', ':', '\\'])
        || host.starts_with('.')
        || host.contains("..")
    {
        return None;
    }
    // A path completion is only offered once the typed text already has one.
    if host_end < rest.len() && !rest[host_end..].starts_with('/') {
        return None;
    }
    let keep_www = host.len() > 4 && host[..4].eq_ignore_ascii_case("www.");
    if keep_www && host.len() == 4 {
        return None;
    }
    Some(Typed {
        scheme,
        rest,
        host_end,
        keep_www,
    })
}

fn url_completion(input: &str, typed: &Typed<'_>, value: &str) -> Option<AddressCompletion> {
    let url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !navigation::is_allowed(&url) {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    if host.is_empty() || host.contains(['@', ':', '\\']) {
        return None;
    }
    let bare = host.strip_prefix("www.").unwrap_or(&host);
    let display_host = if typed.keep_www {
        format!("www.{bare}")
    } else {
        bare.to_owned()
    };
    let scheme = typed.scheme.unwrap_or("https");
    if typed.host_end < typed.rest.len() {
        let mut candidate = display_host;
        let path = url.path().trim_end_matches('/');
        if !path.is_empty() {
            candidate.push_str(path);
        }
        if let Some(query) = url.query() {
            candidate.push('?');
            candidate.push_str(query);
        }
        let prefix = typed.rest;
        if candidate.len() <= prefix.len()
            || !candidate[..prefix.len()].eq_ignore_ascii_case(prefix)
        {
            return None;
        }
        let suffix = candidate[prefix.len()..].to_owned();
        let target = format!("{scheme}://{candidate}");
        Some(AddressCompletion {
            kind: CompletionKind::Url,
            completion_text: format!("{input}{suffix}"),
            suffix,
            target,
        })
    } else {
        let prefix = &typed.rest[..typed.host_end];
        if display_host.len() <= prefix.len()
            || !display_host[..prefix.len()].eq_ignore_ascii_case(prefix)
        {
            return None;
        }
        let suffix = display_host[prefix.len()..].to_owned();
        let target = format!("{scheme}://{display_host}");
        Some(AddressCompletion {
            kind: CompletionKind::Url,
            completion_text: format!("{input}{suffix}"),
            suffix,
            target,
        })
    }
}

fn query_completion(input: &str, query: &str) -> Option<AddressCompletion> {
    let query = query.trim();
    if query.is_empty()
        || query.len() > 256
        || query.len() <= input.len()
        || !query[..input.len()].eq_ignore_ascii_case(input)
        || !navigation::is_query(query)
    {
        return None;
    }
    let suffix = query[input.len()..].to_owned();
    Some(AddressCompletion {
        kind: CompletionKind::Search,
        completion_text: format!("{input}{suffix}"),
        suffix,
        target: query.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn history(url: &str, count: u32, age_secs: i64) -> Candidate {
        Candidate::new(CompletionSource::History, url).counted(count, NOW - age_secs)
    }

    fn popular() -> Vec<Candidate> {
        POPULAR_SITES
            .iter()
            .map(|host| Candidate::new(CompletionSource::Popular, format!("https://{host}")))
            .collect()
    }

    #[test]
    fn popular_list_is_deduplicated_and_covers_common_destinations() {
        let mut seen = std::collections::HashSet::new();
        for host in POPULAR_SITES {
            assert!(seen.insert(*host), "duplicate popular host: {host}");
            assert!(!host.starts_with("www."), "bare host expected: {host}");
            assert!(host.contains('.'), "host expected: {host}");
        }
        for wanted in [
            "instagram.com",
            "youtube.com",
            "github.com",
            "google.com",
            "tiktok.com",
            "reddit.com",
            "wikipedia.org",
            "gmail.com",
            "x.com",
            "twitter.com",
            "linkedin.com",
            "whatsapp.com",
            "discord.com",
            "netflix.com",
            "spotify.com",
            "amazon.com",
            "notion.so",
            "figma.com",
            "chatgpt.com",
        ] {
            assert!(POPULAR_SITES.contains(&wanted), "missing {wanted}");
        }
        assert!((80..=160).contains(&POPULAR_SITES.len()));
    }

    #[test]
    fn popular_prefix_preserves_typed_casing_and_canonical_target() {
        let candidates = popular();
        let upper = complete("Ins", &candidates, NOW).unwrap();
        assert_eq!(upper.kind, CompletionKind::Url);
        assert_eq!(upper.completion_text, "Instagram.com");
        assert_eq!(upper.suffix, "tagram.com");
        assert_eq!(upper.target, "https://instagram.com");

        let lower = complete("insta", &candidates, NOW).unwrap();
        assert_eq!(lower.completion_text, "instagram.com");
        assert_eq!(lower.suffix, "gram.com");
        assert_eq!(lower.target, "https://instagram.com");

        let short = complete("in", &candidates, NOW).unwrap();
        assert_eq!(short.completion_text, "instagram.com");
        assert!(complete("i", &candidates, NOW).is_none());
        assert!(complete("", &candidates, NOW).is_none());
        assert!(complete("  ins", &candidates, NOW).is_none());
        assert!(complete("ins ", &candidates, NOW).is_none());
    }

    #[test]
    fn schemes_and_www_prefixes_strip_for_matching_and_display() {
        let candidates = popular();
        let secure = complete("https://ins", &candidates, NOW).unwrap();
        assert_eq!(secure.completion_text, "https://instagram.com");
        assert_eq!(secure.suffix, "tagram.com");
        assert_eq!(secure.target, "https://instagram.com");

        let insecure = complete("http://ins", &candidates, NOW).unwrap();
        assert_eq!(insecure.completion_text, "http://instagram.com");
        assert_eq!(insecure.target, "http://instagram.com");

        let www = complete("www.ins", &candidates, NOW).unwrap();
        assert_eq!(www.completion_text, "www.instagram.com");
        assert_eq!(www.suffix, "tagram.com");
        assert_eq!(www.target, "https://www.instagram.com");

        assert!(complete("https://", &candidates, NOW).is_none());
        assert!(complete("ftp://ins", &candidates, NOW).is_none());
        assert!(complete("user:pass@ins", &candidates, NOW).is_none());
    }

    #[test]
    fn user_history_beats_the_popular_fallback_and_deduplicates_spellings() {
        let mut candidates = popular();
        candidates.push(history("http://www.instagram.com/", 1, 60));
        candidates.push(history("https://instagram.com", 1, 120));
        let chosen = complete("ins", &candidates, NOW).unwrap();
        assert_eq!(chosen.target, "https://instagram.com");
        assert_eq!(chosen.completion_text, "instagram.com");

        // A custom site is only known from history.
        let custom = vec![history("https://inspector.example/docs", 2, 30)];
        let chosen = complete("insp", &custom, NOW).unwrap();
        assert_eq!(chosen.completion_text, "inspector.example");
        assert_eq!(chosen.target, "https://inspector.example");
    }

    #[test]
    fn frequent_recent_history_beats_a_stale_domain() {
        let candidates = vec![
            history("https://instant.example", 1, 120 * 86_400),
            history("https://instagram.com", 12, 3_600),
        ];
        let chosen = complete("ins", &candidates, NOW).unwrap();
        assert_eq!(chosen.target, "https://instagram.com");
        assert_eq!(chosen.suffix, "tagram.com");
    }

    #[test]
    fn deep_path_completion_needs_a_slash_and_keeps_the_path() {
        let candidates = vec![
            history("https://github.com/org/repo", 4, 600),
            history("https://github.com/rust-lang/rust", 3, 600),
        ];
        // Without a slash only the bare host completes, and it is already whole.
        assert!(complete("github.com", &candidates, NOW).is_none());
        let host = complete("git", &candidates, NOW).unwrap();
        assert_eq!(host.target, "https://github.com");
        assert_eq!(host.completion_text, "github.com");
        let path = complete("github.com/o", &candidates, NOW).unwrap();
        assert_eq!(path.completion_text, "github.com/org/repo");
        assert_eq!(path.suffix, "rg/repo");
        assert_eq!(path.target, "https://github.com/org/repo");
        let with_scheme = complete("https://github.com/r", &candidates, NOW).unwrap();
        assert_eq!(
            with_scheme.completion_text,
            "https://github.com/rust-lang/rust"
        );
        assert_eq!(with_scheme.suffix, "ust-lang/rust");
    }

    #[test]
    fn open_tabs_and_bookmarks_outrank_history_and_popular() {
        let candidates = vec![
            Candidate::new(CompletionSource::Popular, "https://instagram.com"),
            history("https://instagram.com", 20, 60),
            Candidate::new(CompletionSource::Bookmark, "https://instagram.com").counted(1, NOW),
        ];
        let chosen = complete("ins", &candidates, NOW).unwrap();
        assert_eq!(chosen.target, "https://instagram.com");
        // The target is deduplicated, and the tab tier would win over the bookmark.
        let with_tab = vec![
            Candidate::new(CompletionSource::Bookmark, "https://instagram.com"),
            Candidate::new(CompletionSource::OpenTab, "https://instagram.com"),
        ];
        assert_eq!(
            complete("ins", &with_tab, NOW).unwrap().target,
            "https://instagram.com"
        );
        let only_custom = vec![
            Candidate::new(CompletionSource::Popular, "https://instagram.com"),
            Candidate::new(CompletionSource::OpenTab, "https://inspector.example"),
        ];
        assert_eq!(
            complete("ins", &only_custom, NOW).unwrap().target,
            "https://inspector.example"
        );
    }

    #[test]
    fn removing_a_bookmark_drops_its_completion() {
        let saved = vec![Candidate::new(
            CompletionSource::Bookmark,
            "https://zephium.example/docs",
        )];
        assert_eq!(
            complete("zephium.example/d", &saved, NOW).unwrap().target,
            "https://zephium.example/docs"
        );
        // Once deleted the bookmark no longer feeds the engine.
        assert!(complete("zephium.example/d", &[], NOW).is_none());
    }

    #[test]
    fn submitted_searches_complete_as_search_only_when_they_clearly_win() {
        let query = Candidate::new(CompletionSource::SearchQuery, "instagram login");
        let candidates = vec![
            query.clone(),
            Candidate::new(CompletionSource::Popular, "https://instagram.com"),
        ];
        // One previous search does not beat the brand domain fallback.
        let chosen = complete("ins", &candidates, NOW).unwrap();
        assert_eq!(chosen.kind, CompletionKind::Url);
        assert_eq!(chosen.target, "https://instagram.com");

        // Searched many times recently, the query wins and submits that search.
        let frequent = vec![
            Candidate::new(CompletionSource::SearchQuery, "instagram login").counted(40, NOW - 120),
            Candidate::new(CompletionSource::Popular, "https://instagram.com"),
        ];
        let chosen = complete("ins", &frequent, NOW).unwrap();
        assert_eq!(chosen.kind, CompletionKind::Search);
        assert_eq!(chosen.completion_text, "instagram login");
        assert_eq!(chosen.suffix, "tagram login");
        assert_eq!(chosen.target, "instagram login");

        // With no domain match the query still completes.
        let only_query = vec![Candidate::new(CompletionSource::SearchQuery, "rust book")];
        let chosen = complete("ru", &only_query, NOW).unwrap();
        assert_eq!(chosen.kind, CompletionKind::Search);
        assert_eq!(chosen.target, "rust book");
        assert_eq!(complete("rust b", &only_query, NOW).unwrap().suffix, "ook");
        assert!(complete("rust c", &only_query, NOW).is_none());

        // Real history still outranks a once-used query.
        let with_history = vec![
            Candidate::new(CompletionSource::SearchQuery, "instagram login").counted(2, NOW),
            history("https://instagram.com", 1, 60),
        ];
        assert_eq!(
            complete("ins", &with_history, NOW).unwrap().kind,
            CompletionKind::Url
        );
    }

    #[test]
    fn prose_and_invalid_inputs_never_complete_to_urls() {
        let candidates = popular();
        assert!(complete("git hub", &candidates, NOW).is_none());
        assert!(complete("ins/t", &candidates, NOW).is_none());
        assert!(complete("ins:x", &candidates, NOW).is_none());
        assert!(complete("a", &candidates, NOW).is_none());
    }
}
