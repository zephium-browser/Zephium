use crate::Request;
use std::collections::HashMap;
use url::Url;
use zephium_core::search::SearchEngine;
use zephium_map::{results::Organic, FirstLayer, PageKey};

fn primary(s: &str) -> &str {
    s.split(['-', '_']).next().unwrap_or_default()
}
fn region(s: &str) -> Option<&str> {
    s.split(['-', '_'])
        .skip(1)
        .find(|s| s.len() == 2 && s.bytes().all(|c| c.is_ascii_alphabetic()))
}
impl Request {
    /// Set once for the search, so later engine tabs use the same region.
    pub fn system_languages(&mut self) {
        let locale = sys_locale::get_locale();
        #[cfg(not(windows))]
        if locale.is_none() {
            return;
        }
        self.languages(locale.as_deref().unwrap_or_default(), crate::Person::here());
    }

    fn languages(&mut self, locale: &str, person: Option<crate::Person>) {
        if self.language.is_empty() {
            self.language = primary(locale).to_ascii_lowercase();
        }
        if self.country.is_empty() {
            self.country = person
                .and_then(crate::Person::country_code)
                .unwrap_or_else(|| region(locale).unwrap_or_default().to_ascii_uppercase());
        }
    }

    pub(super) fn localize(&self, engine: SearchEngine, url: &mut Url) {
        let lang = primary(&self.language).to_ascii_lowercase();
        let country = self.country.to_ascii_lowercase();
        let valid = |s: &str| s.len() == 2 && s.bytes().all(|c| c.is_ascii_alphabetic());
        if !valid(&lang) {
            return;
        }
        let mut pairs = url.query_pairs_mut();
        match engine {
            SearchEngine::DuckDuckGo if valid(&country) => {
                let local = match country.as_str() {
                    "us" | "gb" | "uk" | "au" | "nz" | "ie" | "in" | "za" => "en",
                    "ca" if lang != "fr" => "en",
                    "pl" => "pl",
                    "at" | "de" => "de",
                    "jp" => "jp",
                    "br" => "pt",
                    "mx" | "ar" => "es",
                    _ => &lang,
                };
                let country = if country == "gb" { "uk" } else { &country };
                pairs.append_pair("kl", &format!("{country}-{local}"));
            }
            SearchEngine::Google => {
                pairs.append_pair("hl", &lang);
                if valid(&country) {
                    pairs.append_pair("gl", &country);
                }
            }
            SearchEngine::Bing => {
                pairs.append_pair("setlang", &lang);
                if valid(&country) {
                    pairs.append_pair("cc", &country);
                }
            }
            SearchEngine::Brave => {
                pairs.append_pair("search_lang", &lang);
                if valid(&country) {
                    pairs.append_pair("country", &country);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn region_changes_apply_to_the_next_request() {
    let mut first = Request::default();
    first.languages("en-GB", Some(crate::Person::of("en-US")));
    let mut next = Request::default();
    let person = crate::Person::of("pl-PL");
    next.languages("en-GB", Some(person));
    first.languages("en-GB", Some(person));
    assert_eq!(first.country, "US");
    assert_eq!(next.country, "PL");
    assert_eq!(next.language, "en");
}

fn language(tag: &str) -> Option<&str> {
    let s = primary(tag);
    Some(match s {
        "kr" => "ko",
        "cn" | "tw" | "hk" => "zh",
        "jp" => "ja",
        "us" | "uk" | "gb" | "au" => "en",
        "br" => "pt",
        "en" | "pl" | "de" | "es" | "fr" | "it" | "pt" | "nl" | "cs" | "sv" | "da" | "fi"
        | "no" | "ukr" | "ru" | "ja" | "ko" | "zh" | "tr" | "ar" | "he" | "hu" | "ro" | "hi"
        | "th" | "vi" | "el" | "sk" => s,
        _ => return None,
    })
}

// Only fold variants of the same path. Preserve product IDs, other
// subdomains, and all parameters other than explicit language selectors.
fn variant(url: &Url) -> Option<(zephium_map::PageMatch, Option<String>)> {
    let mut u = url.clone();
    let mut lang = None;
    let host = url.domain()?;
    if let Some((tag, rest)) = host.split_once('.')
        && rest.contains('.')
        && let Some(l) = language(tag)
        && zephium_map::SiteKey::from_url(url)?.as_str() != host
    {
        u.set_host(Some(rest)).ok()?;
        lang = Some(l.to_owned());
    }
    let path = url.path().trim_start_matches('/');
    let (tag, rest) = path.split_once('/').unwrap_or((path, ""));
    let tag = tag.to_ascii_lowercase();
    if let Some(l) = language(&tag)
        && (tag.len() == 2 || region(&tag).is_some())
        && zephium_map::PlaceKey::from_url(url).is_none_or(|p| p.tenant.is_none())
    {
        u.set_path(&format!("/{rest}"));
        lang = Some(l.to_owned());
    }
    if url.query().is_some() {
        u.set_query(None);
        for (k, v) in url.query_pairs() {
            if matches!(k.as_ref(), "lang" | "language" | "locale" | "hl")
                && let Some(l) = language(&v)
            {
                lang = Some(l.to_owned());
            } else {
                u.query_pairs_mut().append_pair(&k, &v);
            }
        }
    }
    Some((PageKey::from_url(&u).ok()?.page_match(), lang))
}

pub(super) fn prefer(layer: &mut FirstLayer, preferred: &str) {
    let mut languages = vec![primary(preferred).to_ascii_lowercase()];
    languages.extend(
        sys_locale::get_locales()
            .take(6)
            .map(|s| primary(&s).to_ascii_lowercase()),
    );
    languages.retain(|l| !l.is_empty());
    let mut seen = HashMap::new();
    let mut rows: Vec<Organic> = Vec::new();
    for mut row in layer.organic.drain(..) {
        let Some((key, tag)) = variant(&row.url) else {
            rows.push(row);
            continue;
        };
        let score = tag.as_ref().map_or(languages.len(), |l| {
            languages.iter().position(|v| v == l).unwrap_or(usize::MAX)
        });
        // A foreign storefront is not a substitute for the home page.
        if score == usize::MAX
            && !languages.is_empty()
            && key
                .as_str()
                .split_once('/')
                .is_some_and(|(_, path)| path.is_empty() || path.starts_with('?'))
        {
            continue;
        }
        row.sitelinks.retain(|link| {
            variant(&link.url).is_none_or(|(_, lang)| {
                lang.is_none_or(|l| languages.is_empty() || languages.contains(&l))
            })
        });
        let (at, best) = seen.entry(key).or_insert((rows.len(), score));
        if *at == rows.len() {
            rows.push(row);
            continue;
        }
        let prior = &mut rows[*at];
        if score < *best {
            std::mem::swap(prior, &mut row);
            *best = score;
        }
        if prior.official.is_none() {
            prior.official = row.official
        }
    }
    layer.organic = rows;
}
