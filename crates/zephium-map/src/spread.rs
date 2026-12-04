//! A page the person has open, spread out: the links it shows them, read from
//! what is on their screen, laid out as a map. Cards come only from the
//! screen. A link is read only when the page passes [`public`] and a
//! cookieless stranger fetching it is shown that same link; every request
//! and redirect hop is held to [`public`] again.

use crate::{
    destinations::target_key,
    doc::{Landmark, Role},
    results::{FirstLayer, Organic},
    Doc, Node,
};
use std::collections::BTreeSet;
use url::Url;

/// The most links one page spreads into.
pub const MAX_SPREAD: usize = 24;
/// Fewer links than this outside a page's menus and the menus are read too.
const FEW: usize = 6;
/// How far after a link its words may sit and still be said of it.
const NEAR: usize = 24;

const CHROME: &[&str] = &[
    "about",
    "about us",
    "accessibility",
    "careers",
    "comments",
    "contact",
    "contact us",
    "cookie policy",
    "cookies",
    "continue reading",
    "help",
    "home",
    "jobs",
    "learn more",
    "log in",
    "login",
    "menu",
    "more",
    "next",
    "newsletter",
    "previous",
    "privacy",
    "privacy policy",
    "read more",
    "register",
    "reply",
    "search",
    "see all",
    "see more",
    "share",
    "show more",
    "sign in",
    "sign up",
    "skip to content",
    "skip to main content",
    "subscribe",
    "terms",
    "terms of service",
    "terms of use",
    "view all",
];

const COUNTED: &[&str] = &[
    "ago", "comment", "comments", "day", "days", "hour", "hours", "like", "likes", "min", "mins",
    "minute", "minutes", "point", "points", "repl", "replies", "reply", "review", "reviews",
    "share", "shares", "votes",
];

/// The landmarks around a node, nearest first.
fn landmarks<'a>(nodes: &'a [Node], mut at: usize) -> impl Iterator<Item = Option<Landmark>> + 'a {
    std::iter::from_fn(move || loop {
        at = nodes[at].parent_index()?;
        if let Role::Landmark { landmark } = nodes[at].role {
            return Some(landmark);
        }
    })
}

fn chrome(nodes: &[Node], at: usize) -> bool {
    landmarks(nodes, at).any(|landmark| {
        matches!(
            landmark,
            Some(Landmark::Navigation | Landmark::Banner | Landmark::Contentinfo)
        )
    })
}

fn inside_form(nodes: &[Node], at: usize) -> bool {
    landmarks(nodes, at).any(|landmark| matches!(landmark, Some(Landmark::Search | Landmark::Form)))
}

/// Words that name a page, rather than a count, a time, an address or a control.
fn named(text: &str) -> bool {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    if letters < 3 || CHROME.contains(&lower.trim_end_matches(['.', '…', '›', '»', '→']).trim())
    {
        return false;
    }
    let counted = words
        .first()
        .is_some_and(|first| first.chars().any(|c| c.is_ascii_digit()))
        && words.len() <= 3
        && words.iter().skip(1).all(|word| {
            COUNTED
                .iter()
                .any(|counted| word.trim_end_matches(['.', ',']).starts_with(counted))
        });
    let host = words.len() == 1
        && lower.contains('.')
        && lower.split('.').all(|label| {
            !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-')
        });
    !counted && !host && !crate::glance::is_glance_boilerplate(text)
}

/// The words a page says beside a link, when they say more than the link does.
fn context(nodes: &[Node], at: usize, title: &str) -> Option<String> {
    let parent = nodes[at].parent_index();
    let scope = parent.and_then(|p| nodes[p].parent_index()).or(parent)?;
    let within = |mut node: usize| loop {
        if node == scope {
            return true;
        }
        match nodes[node].parent_index() {
            Some(up) => node = up,
            None => return false,
        }
    };
    nodes
        .iter()
        .enumerate()
        .skip(at + 1)
        .take(NEAR)
        .take_while(|(_, node)| node.role != Role::Link || node.text.trim().is_empty())
        .find(|(n, node)| {
            node.role == Role::Paragraph && !node.hidden && within(*n) && node.text != title
        })
        .and_then(|(_, node)| crate::shown(&node.text, 300))
        .filter(|text| text.chars().nth(39).is_some())
}

/// A link a stranger may read: nothing in its address carries the person's
/// session, account or a one-time key.
pub fn public(url: &Url) -> bool {
    const KEYS: &[&str] = &[
        "access_token",
        "auth",
        "code",
        "email",
        "id_token",
        "key",
        "nonce",
        "otp",
        "password",
        "session",
        "sessionid",
        "sid",
        "sig",
        "signature",
        "state",
        "ticket",
        "token",
        "uid",
        "user",
    ];
    const PLACES: &[&str] = &[
        "account",
        "admin",
        "billing",
        "cart",
        "checkout",
        "confirm",
        "delete",
        "inbox",
        "login",
        "logout",
        "messages",
        "orders",
        "remove",
        "reset",
        "settings",
        "signin",
        "signout",
        "unsubscribe",
        "verify",
    ];
    const HOSTS: &[&str] = &[
        "accounts", "account", "admin", "auth", "id", "login", "mail", "sso",
    ];
    let opaque = |segment: &str| {
        segment.len() >= 24
            && segment.bytes().filter(u8::is_ascii_digit).count() * 4 >= segment.len()
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| {
            let first = host
                .trim_start_matches("www.")
                .split('.')
                .next()
                .unwrap_or_default();
            !HOSTS.contains(&first)
        })
        && !url
            .query_pairs()
            .any(|(key, _)| KEYS.contains(&key.to_ascii_lowercase().as_str()))
        && url.path_segments().into_iter().flatten().all(|segment| {
            let lower = segment.to_ascii_lowercase();
            !opaque(segment) && !PLACES.iter().any(|place| lower == *place)
        })
}

/// The links a page shows, in the order it shows them, as a map's first layer:
/// its menus, header and footer only when its body says too little.
pub fn links(doc: &Doc, page: &Url) -> FirstLayer {
    let nodes = doc.nodes();
    let gather = |menus: bool| {
        let mut seen = BTreeSet::new();
        let mut organic = Vec::new();
        for (at, node) in nodes.iter().enumerate() {
            if organic.len() == MAX_SPREAD {
                break;
            }
            let Some(url) = node.destination.as_ref() else {
                continue;
            };
            if node.role != Role::Link
                || node.hidden
                || inside_form(nodes, at)
                || (!menus && chrome(nodes, at))
                || crate::key::same_page(url, page)
                || url.origin() == page.origin() && url.path() == page.path()
            {
                continue;
            }
            let Some(title) = crate::shown(node.accessible_name(), 160).filter(|t| named(t)) else {
                continue;
            };
            let Some(key) = target_key(url) else { continue };
            if !seen.insert(key.page_match().clone()) {
                continue;
            }
            organic.push(Organic {
                brand: Default::default(),
                snippet: context(nodes, at, &title),
                key,
                url: url.clone(),
                title,
                rank: organic.len() as u32,
                official: None,
                discussion: false,
                sitelinks: Vec::new(),
            });
        }
        organic
    };
    let mut organic = gather(false);
    if organic.len() < FEW {
        organic = gather(true);
    }
    FirstLayer {
        organic,
        ..FirstLayer::default()
    }
}
