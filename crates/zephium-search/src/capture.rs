//! Only in the temporary-profile check. Retain the engine's extracted rows,
//! including media tabs. No DOM, snippets, opaque paths, thumbnails or cookies.
use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use url::Url;
use zephium_core::search::SearchEngine;
use zephium_map::SiteKey;

pub fn cases() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    include_str!("../tests/fixtures/journeys.tsv")
        .lines()
        .skip(27)
        .filter_map(|row| {
            let mut cols = row.split('\t');
            Some((cols.next()?, cols.next()?, cols.next()?))
        })
}

#[derive(Serialize, Deserialize)]
struct Page {
    query: String,
    engine: SearchEngine,
    rows: Vec<Record>,
    before: String,
}

fn public(word: &str, query: &str) -> bool {
    let w = word.to_lowercase();
    query.split_whitespace().any(|q| q.to_lowercase() == w)
        || zephium_map::query::SECTION_WORDS
            .iter()
            .any(|(s, _)| *s == w)
        || matches!(
            w.as_str(),
            "official"
                | "site"
                | "website"
                | "www"
                | "manual"
                | "login"
                | "wiki"
                | "browser"
                | "watch"
                | "channel"
                | "product"
                | "review"
                | "en"
                | "pl"
                | "fr"
                | "de"
                | "es"
                | "kr"
                | "cn"
                | "jp"
                | "ko"
                | "zh"
        )
}
fn clean(url: &Url, q: &str, i: usize) -> Option<Url> {
    let site = SiteKey::from_url(url)?;
    let domain = url.domain()?;
    let host = if domain == site.as_str()
        || domain
            .strip_suffix(site.as_str())
            .is_some_and(|p| public(p.trim_end_matches('.'), q))
    {
        domain.to_owned()
    } else {
        format!("item-{i}.{}", site.as_str())
    };
    let mut out = Url::parse(&format!("{}://{host}/", url.scheme())).ok()?;
    out.set_port(url.port()).ok()?;
    for segment in url.path_segments()?.filter(|s| !s.is_empty()).take(6) {
        if public(segment, q) {
            out.path_segments_mut().ok()?.push(segment);
        } else {
            out.path_segments_mut().ok()?.push(&format!("item-{i}"));
            break;
        }
    }
    if url.query().is_some() && out.path() == "/watch" {
        out.query_pairs_mut().append_pair("v", &format!("{i:011}"));
    }
    Some(out)
}

pub fn save(subject: &Subject, query: &str) -> Option<Vec<u8>> {
    if subject.request().query != query || !cases().any(|(q, _, _)| q == query) {
        return None;
    }
    let mut words = HashMap::new();
    let mut images = HashMap::new();
    let mut rows = Vec::new();
    for (i, record) in subject.hits().iter().flat_map(Hit::records).enumerate() {
        if record.source != FromSource::Page {
            continue;
        }
        let mut row = record.clone();
        let item = &mut row.item;
        let Some(url) = clean(&item.url, query, i) else {
            continue;
        };
        item.id = format!("row-{i}");
        item.site = Site {
            name: url.domain()?.into(),
            icon: None,
        };
        item.url = url;
        item.title = item
            .title
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .take(32)
            .map(|w| {
                if public(w, query) {
                    return w.to_owned();
                }
                let next = words.len();
                format!("term{}", words.entry(w.to_lowercase()).or_insert(next))
            })
            .collect::<Vec<_>>()
            .join(" ");
        if item.title.is_empty() {
            item.title = format!("result {i}")
        }
        item.text = None;
        item.published = None;
        item.facts.clear();
        item.about.clear();
        if let Some(pic) = item.picture.as_mut() {
            let next = images.len();
            let id = images.entry(pic.url.clone()).or_insert(next);
            pic.url = Url::parse(&format!("https://images.invalid/{id}.jpg")).ok()?;
            pic.shape = None;
        }
        rows.push(row);
    }
    if rows.is_empty() {
        return None;
    }
    let engine = subject.engine()?;
    let before = summary(&Story::new(
        &rebuild(query, engine, rows.clone()).ok()?,
        &Details::default(),
    ));
    serde_json::to_vec(&Page {
        query: query.into(),
        engine,
        before,
        rows,
    })
    .ok()
}
pub fn replay_page(bytes: &[u8], query: &str) -> Result<(String, Story)> {
    let (before, subject) = replay_subject(bytes, query)?;
    Ok((before, Story::new(&subject, &Details::default())))
}

pub fn replay_subject(bytes: &[u8], query: &str) -> Result<(String, Subject)> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(Error::Limit);
    }
    let page: Page = serde_json::from_slice(bytes).map_err(|_| Error::Protocol)?;
    if page.query != query || page.rows.is_empty() || !cases().any(|(q, _, _)| q == query) {
        return Err(Error::Invalid);
    }
    Ok((page.before, rebuild(query, page.engine, page.rows)?))
}
fn rebuild(query: &str, engine: SearchEngine, rows: Vec<Record>) -> Result<Subject> {
    let mut subject = Subject::new(Request::new(query, Mode::Everything))?;
    subject.engine = Some(engine);
    subject.append(rows)?;
    Ok(subject)
}

pub fn summary(s: &Story) -> String {
    let domain = s
        .about
        .url
        .as_ref()
        .and_then(|url| url.domain())
        .unwrap_or("—");
    let labels = s
        .about
        .parts
        .iter()
        .chain(&s.about.places)
        .map(|p| p.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let topics = s
        .topics()
        .map(|(topic, n)| format!("{topic:?} {n}"))
        .collect::<Vec<_>>()
        .join(", ");
    let after = format!(
        "{domain} (official {}) · {labels} · {topics} · {} subject pictures · compact {}",
        s.about.official,
        s.about.pictures.len(),
        s.compact()
    );
    after.replace(char::is_control, " ")
}

// Armed by a single temporary-profile check for the current case only.
static OUTLINE: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

pub fn begin_outline(query: &str) {
    if let Ok(mut slot) = OUTLINE.lock() {
        *slot = Some((query.to_owned(), String::new()));
    }
}

pub fn take_outline() -> Option<String> {
    OUTLINE.lock().ok()?.take().map(|(_, outline)| outline)
}

pub(crate) fn unreadable(query: &str, html: &str) {
    if let Ok(mut slot) = OUTLINE.lock()
        && let Some((expected, outline)) = slot.as_mut()
        && query == expected
        && let Some((_, rows)) = html.rsplit_once("<!--outline:")
        && let Some(rows) = rows.strip_suffix("-->")
    {
        *outline = sanitize(rows);
    }
}

fn sanitize(rows: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for row in rows.lines().take(512) {
        let mut parts = row.split(".c");
        let Some(
            tag @ ("main" | "article" | "section" | "div" | "ol" | "ul" | "li" | "h1" | "h2" | "h3"
            | "h4" | "a" | "p" | "span" | "form" | "button" | "img"),
        ) = parts.next()
        else {
            continue;
        };
        out.push_str(tag);
        for id in parts.take(4).filter_map(|s| s.parse::<u8>().ok()) {
            let _ = write!(out, ".c{id}");
        }
        out.push('\n');
    }
    out
}

#[test]
fn outline_cannot_echo_page_data() {
    assert_eq!(
        sanitize("article.c1.csecret.c2\na.c4 https://private.test\nsecret\nimg.c256"),
        "article.c1.c2\na\nimg\n"
    );
}
