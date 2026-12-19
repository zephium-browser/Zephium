//! Hand-maintained factual home addresses, from the product's app catalog
//! (zephium-product/src/sites.rs), the bundled shortcut registry and public
//! home addresses. This selection is original Zephium data, MPL-2.0.
//! Hosts double as keys into the window's bundled marks and profile icon
//! cache. Looking up a name never contacts a site.
use url::Url;
pub(crate) const SITES: &[(&str, &str)] = &[
    ("Apple", "www.apple.com"),
    ("Amazon", "www.amazon.com"),
    ("Stripe", "stripe.com"),
    ("Notion", "www.notion.com"),
    ("Linear", "linear.app"),
    ("GitHub", "github.com"),
    ("YouTube", "www.youtube.com"),
    ("Figma", "www.figma.com"),
    ("Google", "www.google.com"),
    ("Gmail", "mail.google.com"),
    ("Google Calendar", "calendar.google.com"),
    ("Slack", "app.slack.com"),
    ("Spotify", "open.spotify.com"),
    ("WhatsApp", "web.whatsapp.com"),
    ("Wikipedia", "www.wikipedia.org"),
    ("LinkedIn", "www.linkedin.com"),
    ("Discord", "discord.com"),
    ("Instagram", "www.instagram.com"),
    ("Reddit", "www.reddit.com"),
    ("Microsoft", "www.microsoft.com"),
    ("Netflix", "www.netflix.com"),
    ("ChatGPT", "chatgpt.com"),
    ("Claude", "claude.ai"),
];

pub fn known_site(text: &str) -> Option<(&'static str, Url)> {
    if let Some((name, host)) = SITES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(text.trim()))
    {
        return Some((name, Url::parse(&format!("https://{host}/")).ok()?));
    }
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
    if let Some((name, _)) = SITES
        .iter()
        .find(|(_, d)| d.strip_prefix("www.").unwrap_or(d) == domain)
    {
        return Some(name);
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

// Additional public home addresses verified directly on 2026-12-19. They
// are suggestions only. The catalog need not imply a site's ownership.
pub(crate) const ALTERNATIVES: &[(&str, &str, &str)] = &[
    ("Linear", "linear-solutions.com", "Access control systems"),
    ("Notion", "notion.online", "Music and culture magazine"),
    ("Arc", "arc.dev", "Remote hiring platform"),
    ("Arc", "www.arc.io", "Commerce infrastructure platform"),
];

pub(crate) fn kind(name: &str) -> Option<&'static str> {
    Some(match name {
        "Apple" => "Consumer electronics company",
        "Amazon" => "Online shopping platform",
        "Stripe" => "Online payment platform",
        "GitHub" => "Software development platform",
        "Linear" => "Project management software",
        "Notion" => "Team workspace software",
        "YouTube" => "Video sharing platform",
        "Google" => "Web search engine",
        "Google Calendar" => "Online calendar service",
        "Gmail" => "Email service",
        "Slack" => "Team messaging service",
        "ChatGPT" | "Claude" => "AI assistant",
        "Figma" => "Interface design software",
        "Netflix" => "Video streaming service",
        "Spotify" => "Music streaming service",
        "WhatsApp" | "Discord" => "Group messaging service",
        "Instagram" => "Photo sharing platform",
        "LinkedIn" => "Professional networking platform",
        "Microsoft" => "Software and services company",
        "Reddit" => "Social news platform",
        "Wikipedia" => "Multilingual online encyclopedia",
        _ => return None,
    })
}
