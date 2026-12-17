use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use url::Url;

pub(crate) const INDEX_BYTES: usize = 16 * 1024;
const MAX_LINKS: usize = 32;
const MAX_LINK_BYTES: usize = 512;

fn candidate(base: &Url, href: &str) -> Option<Url> {
    if href.len() > MAX_LINK_BYTES || href.chars().any(char::is_control) {
        return None;
    }
    let url = base.join(href).ok()?;
    (url.origin() == base.origin()
        && url.as_str().len() <= MAX_LINK_BYTES
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.path().ends_with(".md"))
    .then_some(url)
}

pub(crate) fn header_alternate(base: &Url, header: &str) -> Option<Url> {
    let mut quoted = false;
    let mut uri = false;
    let mut escaped = false;
    header
        .split(|ch| {
            if escaped {
                escaped = false;
            } else if quoted && ch == '\\' {
                escaped = true;
            } else if !uri && ch == '"' {
                quoted = !quoted;
            } else if !quoted && ch == '<' {
                uri = true;
            } else if !quoted && ch == '>' {
                uri = false;
            } else if !quoted && !uri && ch == ',' {
                return true;
            }
            false
        })
        .find_map(|entry| {
            let (href, params) = entry.trim().strip_prefix('<')?.split_once('>')?;
            // A quoted extension may contain text that looks like a rel parameter.
            let mut quoted = false;
            if params.contains('\\') || !params.trim_start().starts_with(';') {
                return None;
            }
            let alternate = params
                .split(|ch| {
                    if ch == '"' {
                        quoted = !quoted;
                    }
                    !quoted && ch == ';'
                })
                .filter_map(|param| param.trim().split_once('='))
                .any(|(key, value)| {
                    let value = value.trim();
                    key.trim().eq_ignore_ascii_case("rel")
                        && value
                            .strip_prefix('"')
                            .and_then(|s| s.strip_suffix('"'))
                            .unwrap_or(value)
                            .split_ascii_whitespace()
                            .any(|token| token.eq_ignore_ascii_case("alternate"))
                });
            alternate.then(|| candidate(base, href)).flatten()
        })
}

pub(crate) fn advertised(base: &Url, bytes: &[u8]) -> Option<Url> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(INDEX_BYTES)]);
    let doc = dom_query::Document::from(head.as_ref());
    let resolved = doc.select("head > base[href]").attr("href");
    let resolved = resolved
        .as_ref()
        .map(|href| base.join(href))
        .transpose()
        .ok()?
        .unwrap_or_else(|| base.clone());
    if resolved.origin() != base.origin() {
        return None;
    }
    doc.select("head > link[href][rel]")
        .nodes()
        .iter()
        .find_map(|link| {
            let rel = link.attr("rel")?;
            if !rel
                .split_ascii_whitespace()
                .any(|token| token.eq_ignore_ascii_case("alternate"))
            {
                return None;
            }
            candidate(&resolved, &link.attr("href")?)
        })
}

pub(crate) fn links(base: &Url, bytes: &[u8]) -> Vec<Url> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (_, target) = line.trim_start().strip_prefix("- [")?.split_once("](")?;
            candidate(base, target.split_once(')')?.0)
        })
        .take(MAX_LINKS)
        .collect()
}

pub(crate) fn matching(entries: &[Url], page: &Url) -> Option<Url> {
    entries
        .iter()
        .find(|url| {
            let path = url.path().strip_suffix(".md").unwrap_or_default();
            page.query() == url.query()
                && (path == page.path()
                    || page.path().strip_suffix(".html") == Some(path)
                    || (page.path().ends_with('/')
                        && path.strip_suffix("index") == Some(page.path())))
        })
        .cloned()
}

#[derive(Default)]
pub(crate) struct Indexes(VecDeque<Index>);

struct Index {
    origin: String,
    generation: u64,
    read: Instant,
    links: Vec<Url>,
}

impl Indexes {
    pub(crate) fn lookup(&self, origin: &str, generation: u64, page: &Url) -> Option<Option<Url>> {
        self.0
            .iter()
            .find(|entry| {
                entry.origin == origin
                    && entry.generation == generation
                    && entry.read.elapsed() < Duration::from_secs(600)
            })
            .map(|entry| matching(&entry.links, page))
    }

    pub(crate) fn insert(&mut self, origin: String, generation: u64, links: Vec<Url>) {
        self.0.retain(|entry| entry.origin != origin);
        if self.0.len() == 32 {
            self.0.pop_front();
        }
        self.0.push_back(Index {
            origin,
            generation,
            read: Instant::now(),
            links,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bounded_same_origin_alternate_can_replace_the_page() {
        let page = Url::parse("https://docs.example/a").unwrap();
        assert_eq!(
            header_alternate(
                &page,
                r#"<wrong.md>; title="foo; rel=alternate", <right.md>; rel="alternate"; type="text/markdown""#
            ),
            Some(page.join("right.md").unwrap())
        );
        assert!(header_alternate(&page, r#"<wrong.md>; title="foo; rel=alternate""#).is_none());
        let markup = br##"<head><link href="//evil.example/a.md" rel="alternate">
          <link rel="alternate" href="https://user@docs.example/a.md">
          <link rel="alternate" href="malformed.md#fragment">
          <link href="correct.md" rel="canonical ALTERNATE"></head>"##;
        assert_eq!(
            advertised(&page, markup),
            Some(page.join("correct.md").unwrap())
        );
        assert!(advertised(
            &page,
            br#"<base href="//evil.example/"><link rel="alternate" href="page.md">"#
        )
        .is_none());
        assert!(advertised(&page, &[vec![b' '; INDEX_BYTES], markup.to_vec()].concat()).is_none());
    }

    #[test]
    fn index_matches_only_the_requested_page_and_route_generation() {
        let page = Url::parse("https://docs.example/guide/?lang=en").unwrap();
        let index = page.join("/llms.txt").unwrap();
        let entries = links(&index, b"- [guide](/other.md)\n- [unsafe](https://elsewhere.test/guide/index.md?lang=en)\n- [guide](/guide/index.md?lang=en)\n");
        assert_eq!(entries.len(), 2);
        let mut cache = Indexes::default();
        let origin = page.origin().ascii_serialization();
        cache.insert(origin.clone(), 7, entries);
        assert_eq!(
            cache.lookup(&origin, 7, &page),
            Some(Some(page.join("index.md?lang=en").unwrap()))
        );
        assert_eq!(cache.lookup(&origin, 8, &page), None);
        assert_eq!(
            cache.lookup(&origin, 7, &page.join("?lang=fr").unwrap()),
            Some(None)
        );
        assert!(links(&index, &[0xff]).is_empty());
    }
}
