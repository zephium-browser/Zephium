//! Official home addresses are matched by host, never by page title.
use url::Url;

pub fn known_site(text: &str) -> Option<(&'static str, Url)> {
    let site = crate::catalog::strong(text)?;
    Some((site.name, site.url()?))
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
