//! Official home addresses are matched by host, never by page title.
use url::Url;

pub fn known_site(text: &str) -> Option<(&'static str, Url)> {
    let site = crate::catalog::strong(text)?;
    Some((site.name, site.url()?))
}

/// A place people go to in order to use it, not a name they look up. Each line
/// says what for, where, and what else than its name in the catalog leads there.
struct Used {
    word: &'static str,
    address: &'static str,
    names: std::str::Split<'static, char>,
}

fn used() -> impl Iterator<Item = Used> {
    include_str!("../catalog/places.tsv")
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            Some(Used {
                word: parts.next()?,
                address: parts.next()?,
                names: parts,
            })
        })
}

fn at(address: &str) -> Option<Url> {
    Url::parse(&format!("https://{address}")).ok()
}

/// What this address is used for in a browser: mail, video, maps. Return may
/// go there for its name alone.
pub fn used_for(url: &Url) -> Option<&'static str> {
    let address = url.as_str().strip_prefix("https://")?;
    let address = address.trim_end_matches('/');
    used().find(|u| u.address == address).map(|u| u.word)
}

/// The place whose name was typed.
pub fn place_to_use(text: &str) -> Option<(&'static str, Url)> {
    let typed = text.trim().to_lowercase();
    let is_typed = |name: &str| name.to_lowercase() == typed;
    let own = used().find_map(|mut place| {
        let first = place.names.next()?;
        let named = is_typed(first) || place.names.any(is_typed);
        named.then_some((first, at(place.address)?))
    });
    own.or_else(|| {
        let known = crate::catalog::exact(&typed).into_iter();
        let mut known = known.filter_map(|site| Some((site.name, site.url()?)));
        known.find(|(_, url)| used_for(url).is_some())
    })
}

fn host(u: &Url) -> &str {
    let name = u.domain().unwrap_or_default();
    name.strip_prefix("www.").unwrap_or(name)
}

pub fn matches_site(url: &Url, home: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && (host(url) == host(home)
            || matches!(
                (host(url), host(home)),
                ("notion.so" | "app.notion.com", "notion.com")
            ))
}

/// Prefer the service's name when the address is a subdomain such as
/// mail.google.com. Never use a document title as a destination key.
pub(crate) fn site_key(url: &Url) -> Option<&str> {
    let domain = host(url);
    match domain {
        "mail.google.com" => return Some("Gmail"),
        "calendar.google.com" => return Some("Google Calendar"),
        "app.slack.com" => return Some("Slack"),
        "web.whatsapp.com" => return Some("WhatsApp"),
        "open.spotify.com" => return Some("Spotify"),
        _ => {}
    }
    let label = domain.split_once('.')?.0;
    if label.len() < 3 || label.starts_with("xn--") {
        return None;
    }
    if let Some((_, home)) = known_site(label) {
        return matches_site(url, &home).then_some(label);
    }
    Some(label)
}
