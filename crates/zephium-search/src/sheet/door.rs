//! The address a result can be read at. An engine codes its links and shows
//! the address in words, "example.com › guide › first-steps". Those say where
//! it is only as long as nothing of them was left out.

use crate::words::{joined, tokens};
use crate::{Fact, Value};
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub url: Url,
    /// It was told, not put together. What stands behind another one has to
    /// go by the same title.
    pub is_sure: bool,
}

impl Door {
    pub(super) fn of(url: &Url, facts: &[Fact], title: &str) -> Option<Self> {
        if !crate::is_result_redirect(url) {
            return crate::address(url).then(|| Self {
                url: url.clone(),
                is_sure: true,
            });
        }
        let line = facts.iter().find(|fact| fact.name == "address")?;
        let Value::Text(line) = &line.value else {
            return None;
        };
        Self::shown(line, title)
    }

    fn shown(line: &str, title: &str) -> Option<Self> {
        let line = line.trim();
        let line = line.strip_prefix("https://")?;
        let mut parts = line.split('›').map(str::trim);
        let host = parts.next().filter(|host| host.contains('.'))?;
        let crumbs: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
        let mut url = Url::parse(&format!("https://{host}")).ok()?;
        if crumbs.is_empty() {
            return crate::address(&url).then_some(Self { url, is_sure: true });
        }
        // An encyclopedia files an article under its title.
        let is_article = host.ends_with(".wikipedia.org") && crumbs[0] == "wiki";
        let cut = |part: &str| part.contains("...") || part.contains('…');
        let named;
        let crumbs = if is_article && crumbs.len() == 2 && cut(crumbs[1]) {
            if title.is_empty() || cut(title) {
                return None;
            }
            named = title.replace(' ', "_");
            vec![crumbs[0], named.as_str()]
        } else {
            crumbs
        };
        // "Guides" is what a part is called, "guides" is where it is.
        let is_path = |part: &&str| {
            let is_written = |c: char| c.is_alphanumeric() || "-_.~%(),'!+@".contains(c);
            part.chars().all(is_written)
                && (is_article || !part.starts_with(char::is_uppercase))
                && !cut(part)
        };
        if !crumbs.iter().all(is_path) {
            return None;
        }
        url.path_segments_mut().ok()?.pop_if_empty().extend(&crumbs);
        crate::address(&url).then_some(Self {
            url,
            is_sure: false,
        })
    }

    /// Whether a page that calls itself `said` is the one that was found.
    pub(crate) fn is(&self, title: &str, said: &str) -> bool {
        if self.is_sure {
            return true;
        }
        let (one, other) = (joined(title), joined(said));
        if one.is_empty() || other.is_empty() {
            return false;
        }
        let words = tokens(title);
        let said = tokens(said);
        let shared = words.iter().filter(|word| said.contains(word)).count();
        other.contains(&one) || one.contains(&other) || shared * 5 >= words.len() * 3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_read_only_when_all_of_it_is_there() {
        let at = |line: &str, title: &str| {
            let door = Door::shown(line, title)?;
            Some((door.url.to_string(), door.is_sure))
        };
        let some = |url: &str, sure| Some((url.to_owned(), sure));
        assert_eq!(
            at("https://obsidian.md", ""),
            some("https://obsidian.md/", true)
        );
        assert_eq!(
            at("https://cap.so › blog › rebuilding-cap", ""),
            some("https://cap.so/blog/rebuilding-cap", false)
        );
        assert_eq!(
            at("https://en.wikipedia.org › wiki › Mar...", "Marie Curie"),
            some("https://en.wikipedia.org/wiki/Marie_Curie", false)
        );
        for lost in [
            "https://developer.mozilla.org › ... › Layout cookbook",
            "https://bootstrap.build › Guides",
            "https://www.umcs.pl › zyciorys-m...",
            "70+ comments  ·  8 months ago",
            "http://example.com",
        ] {
            assert_eq!(at(lost, "Any"), None, "{lost}");
        }
    }

    #[test]
    fn what_was_put_together_has_to_go_by_the_same_title() {
        let door = Door::shown("https://cap.so › blog › rebuilding-cap", "").unwrap();
        assert!(door.is(
            "why we rebuilt our desktop app",
            "Why We Rebuilt Our Desktop App | Cap"
        ));
        assert!(!door.is("why we rebuilt our desktop app", "Page not found"));
    }
}
