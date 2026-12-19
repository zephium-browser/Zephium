//! What a result's own page says about itself, read without an account. It
//! fills in what the search left out: a picture, a price, a few facts, the
//! parts of a site. Everything here is the page's word and never more.

use crate::{Money, Picture};
use url::Url;
use zephium_map::{
    doc::Role,
    glance::{self, Decimal},
    query::SectionRole,
    site::{read_site, SiteInputs, Tier},
    Doc, DocLimits, SiteKey,
};

/// The most parts of a site worth naming.
pub const MAX_PARTS: usize = 6;
/// Facts kept from a page's own summary table.
const MAX_FACTS: usize = 24;

pub(crate) const LIMITS: DocLimits = DocLimits {
    article_content: true,
    ..DocLimits::SITE_PAGE
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub url: Url,
}

#[derive(Clone, Default)]
pub struct Detail {
    /// Where the page really is, when the result only pointed to it.
    pub url: Option<Url>,
    pub site: Option<String>,
    pub text: Option<String>,
    pub picture: Option<Picture>,
    pub icon: Option<Url>,
    pub author: Option<String>,
    pub published: Option<String>,
    pub price: Option<Money>,
    pub in_stock: Option<bool>,
    /// Out of fifty, and how many people said so.
    pub rating: Option<(u8, Option<u32>)>,
    pub seconds: Option<u32>,
    /// The paragraph of a reference page that says what it is about.
    pub lead: Option<String>,
    /// What a summary table beside the text says, in its order.
    pub facts: Vec<(String, String)>,
    pub parts: Vec<Part>,
}

fn money(amount: &Decimal, currency: &glance::Currency) -> Money {
    Money {
        amount: amount.as_str().to_owned(),
        currency: currency.as_str().to_owned(),
    }
}

/// Reads one page that has been parsed already.
pub fn detail(doc: &Doc) -> Detail {
    let glance = glance::glance(doc);
    let head = doc.head();
    let mut out = Detail {
        url: Some(doc.page().clone()),
        site: glance.site.clone(),
        text: glance.text.clone(),
        icon: glance.icon.as_deref().cloned(),
        author: glance.author.clone(),
        published: glance.published.as_ref().map(|d| d.as_str().to_owned()),
        picture: glance.picture.clone().map(|url| Picture {
            width: head.image_size.map(|s| s.0),
            height: head.image_size.map(|s| s.1),
            shape: None,
            url,
        }),
        lead: glance.title.as_deref().and_then(|t| lead(doc, t)),
        facts: table(doc),
        parts: parts(doc),
        ..Default::default()
    };
    for fact in &glance.facts {
        match fact {
            glance::Fact::Price { amount, currency } => out.price = Some(money(amount, currency)),
            glance::Fact::PriceRange { low, currency, .. } => {
                out.price.get_or_insert_with(|| money(low, currency));
            }
            glance::Fact::Rating { tenths, count } => out.rating = Some((*tenths, *count)),
            glance::Fact::Duration { seconds } => out.seconds = Some(*seconds),
            glance::Fact::InStock(yes) => out.in_stock = Some(*yes),
            glance::Fact::Date { .. }
            | glance::Fact::Location(_)
            | glance::Fact::Author(_)
            | glance::Fact::Version(_) => {}
        }
    }
    out
}

/// The words of a node: its own, or those of what it holds.
fn words(doc: &Doc, at: usize) -> String {
    let nodes = doc.nodes();
    let mut out = String::new();
    let mut said: Vec<bool> = Vec::new();
    for (i, node) in nodes.iter().enumerate().skip(at) {
        // `said` is true where this node or one above it has spoken.
        let above = match node.parent {
            _ if i == at => false,
            Some(p) if p as usize >= at => said[p as usize - at],
            _ => break,
        };
        let text = node.text.trim();
        let speaks = !above && !node.hidden && node.role != Role::Image && !text.is_empty();
        if speaks {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(text);
        }
        said.push(above || speaks || node.hidden);
    }
    unmarked(&out)
}

/// Takes out "[3]" and the like, and the gaps they leave.
fn unmarked(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']').filter(|n| *n <= 12) else {
            break;
        };
        out.push_str(&rest[..open]);
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = out.replace(" ,", ",").replace(" )", ")").replace("( ", "(");
    // A date written a second time for machines: "May 4, 2020 (2020-05-04)".
    while let Some(open) = out.find(" (").filter(|at| {
        let inside = out[at + 2..].split(')').next().unwrap_or_default();
        inside.is_empty()
            || inside.len() == 10 && inside.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    }) {
        let end = out[open..].find(')').map_or(out.len(), |n| open + n + 1);
        out.replace_range(open..end, "");
    }
    out
}

/// The paragraph that says what `name` is.
fn lead(doc: &Doc, name: &str) -> Option<String> {
    let name = crate::story::head(name).to_lowercase();
    doc.nodes()
        .iter()
        .enumerate()
        .filter(|(_, n)| n.role == Role::Paragraph && !n.hidden)
        .take(40)
        .find_map(|(at, _)| {
            let text = words(doc, at);
            let start: String = text.chars().take(80).collect::<String>().to_lowercase();
            (text.len() >= 60
                && start.contains(&name)
                && (text.contains(" is ") || text.contains(" was ")))
            .then_some(text)
        })
}

/// The summary table a reference page keeps beside its text: each row a name
/// and what it is.
fn table(doc: &Doc) -> Vec<(String, String)> {
    let nodes = doc.nodes();
    let mut out: Vec<(String, String)> = Vec::new();
    let mut current = None;
    // "Population" stands over "• City" and "• Metro".
    let mut group: Option<(String, bool)> = None;
    for (at, node) in nodes.iter().enumerate() {
        if node.role != Role::Row || node.hidden {
            continue;
        }
        if out.len() >= MAX_FACTS {
            break;
        }
        let holder = std::iter::successors(node.parent, |p| nodes[*p as usize].parent)
            .find(|p| nodes[*p as usize].role == Role::Table);
        if holder.is_none() || holder != current {
            if out.len() >= 3 {
                break;
            }
            out.clear();
            current = holder;
            group = None;
        }
        let cells: Vec<usize> = (at + 1..nodes.len())
            .take_while(|i| nodes[*i].role != Role::Row)
            .filter(|i| {
                nodes[*i].parent == Some(at as u32)
                    && matches!(nodes[*i].role, Role::Cell | Role::CellHeader)
            })
            .collect();
        let [name, value] = cells.as_slice() else {
            if let [name] = cells.as_slice() {
                let name = words(doc, *name);
                let name = name.split(" (").next().unwrap_or_default();
                group = Some((name.to_owned(), false));
            }
            continue;
        };
        if nodes[*name].role != Role::CellHeader || nodes[*value].role != Role::Cell {
            continue;
        }
        let (mut name, value) = (words(doc, *name), words(doc, *value));
        if let Some(sub) = name.strip_prefix('•') {
            // The first under a heading is what the heading asks for.
            name = match &mut group {
                Some((group, said @ false)) => {
                    *said = true;
                    group.clone()
                }
                Some((group, true)) => format!("{group} {}", sub.trim()),
                None => sub.trim().to_owned(),
            };
        }
        if (1..=40).contains(&name.len()) && (1..=240).contains(&value.len()) {
            out.push((name, value));
        }
    }
    if out.len() >= 3 {
        out
    } else {
        Vec::new()
    }
}

/// How soon someone wants this part of a site. Lower comes first.
fn rank(role: Option<SectionRole>) -> Option<u8> {
    use SectionRole::*;
    Some(match role {
        Some(Download | Install) => 0,
        Some(Pricing) => 1,
        Some(Documentation | Api | Reference) => 2,
        Some(Product | Features) => 3,
        Some(Changelog | Releases) => 4,
        Some(Learn | Examples | Playground) => 5,
        Some(Blog | News) => 6,
        Some(Community | Integrations | Customers) => 7,
        Some(Support | Status) => 8,
        Some(About | Careers | Security) => 9,
        Some(Solutions | Enterprise) => 10,
        None => 11,
        Some(Legal | Contact | SignUp | Login | Home) => return None,
    })
}

/// What a menu holds besides the parts of its site.
const NOT_PARTS: [&str; 8] = [
    "search",
    "menu",
    "see all",
    "explore all",
    "skip to",
    "back to",
    "all ",
    "cart",
];

/// The few parts of its site a page's menu names.
fn parts(doc: &Doc) -> Vec<Part> {
    let Ok(place) = read_site(doc, &SiteInputs::default()) else {
        return Vec::new();
    };
    let home = SiteKey::from_url(doc.page());
    let mut found: Vec<(u8, usize, Part)> = Vec::new();
    let entries = place
        .sections
        .iter()
        .flat_map(|s| std::iter::once(s).chain(&s.children));
    for (i, entry) in entries.enumerate() {
        let url = entry.key.as_url();
        if entry.menu_only
            || entry.off_site
            || entry.tier == Tier::Action && entry.role.is_none()
            || SiteKey::from_url(url) != home
            || entry.key.page_match() == place.entry.page_match()
            || !(2..=28).contains(&entry.label.chars().count())
            || NOT_PARTS
                .iter()
                .any(|w| entry.label.to_lowercase().starts_with(w))
        {
            continue;
        }
        let Some(rank) = rank(entry.role) else {
            continue;
        };
        if found
            .iter()
            .any(|(_, _, p)| p.url == *url || p.name.eq_ignore_ascii_case(&entry.label))
        {
            continue;
        }
        found.push((
            rank,
            i,
            Part {
                name: entry.label.clone(),
                url: url.clone(),
            },
        ));
    }
    // One of a kind is enough: three download pages are one part.
    found.sort_by_key(|(rank, i, _)| (*rank, *i));
    let mut last = None;
    found.retain(|(rank, ..)| *rank == 11 || last.replace(*rank) != Some(*rank));
    found.truncate(MAX_PARTS);
    found.into_iter().map(|(_, _, part)| part).collect()
}
