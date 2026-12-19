//! Repeated words must come from independent sites. Engine image grids
//! often match just the name, dropping the words that distinguish it.
use super::{sort::is_film, words::tokens};
use crate::{Evidence, Hit, Item, Kind};
use std::collections::{HashMap, HashSet};
use zephium_map::SiteKey;

pub(super) struct Consensus {
    terms: HashSet<String>,
    focus: HashSet<String>,
    pages: HashSet<zephium_map::PageMatch>,
    sparse: bool,
}

impl Consensus {
    pub fn from(web: &[&Hit], query: &[String]) -> Self {
        let terms: HashSet<_> = query.iter().cloned().collect();
        let mut support = HashMap::<String, HashSet<SiteKey>>::new();
        let mut pages = HashSet::new();
        let mut sources = HashSet::new();
        for hit in web.iter().take(20) {
            let item = &hit.first.item;
            if matches!(hit.first.evidence, Evidence::SiteLink | Evidence::Related)
                || is_film(&item.url)
            {
                continue;
            }
            let Some(site) = SiteKey::from_url(&item.url) else {
                continue;
            };
            let title: HashSet<_> = tokens(&item.title).into_iter().collect();
            if title.is_disjoint(&terms) {
                continue;
            }
            sources.insert(site.clone());
            if terms.is_subset(&title)
                && let Ok(key) = zephium_map::PageKey::from_url(&item.url)
            {
                pages.insert(key.page_match());
            }
            for word in title
                .into_iter()
                .filter(|w| w.len() >= 4 || terms.contains(w))
            {
                support.entry(word).or_default().insert(site.clone());
            }
        }
        let focus = support
            .into_iter()
            .filter(|(_, sites)| sites.len() >= 2 && sites.len() * 2 >= sources.len())
            .map(|(w, _)| w)
            .collect();
        Self {
            terms,
            focus,
            pages,
            sparse: sources.len() == 1 && web.len() == 1,
        }
    }
    pub fn accepts(&self, item: &Item) -> bool {
        if !matches!(item.kind, Kind::Video | Kind::Image) && !is_film(&item.url) {
            return true;
        }
        if self.terms.is_empty() {
            return false;
        }
        let mut words: HashSet<_> = tokens(&item.title).into_iter().collect();
        words.extend(tokens(item.url.path()));
        if self.terms.len() == 1 && self.sparse {
            return true;
        }
        if self.terms.len() > 1 && self.terms.is_subset(&words) {
            return true;
        }
        if self.terms.len() == 1
            && self.terms.is_subset(&words)
            && (self.focus.len() <= 1 || self.focus.intersection(&words).count() >= 2)
        {
            return true;
        }
        if self.focus.intersection(&words).count() >= 2 && !self.terms.is_disjoint(&words) {
            return true;
        }
        zephium_map::PageKey::from_url(&item.url)
            .is_ok_and(|key| self.pages.contains(&key.page_match()))
    }
}
