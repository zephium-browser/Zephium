//! The open encyclopedia: first the page of that very name, then a search.

use serde::Deserialize;
use zephium_core::thing::{Credit, Kind, Thing};

use crate::{
    facts::{self, Facts},
    net::{self, Failed, Net},
    words::{self, Match},
};

const MAX_WORDS: usize = 600;
const SHORT: usize = 160;
/// Widest original that is taken where the source offers no smaller one.
const WIDE: u32 = 1280;
/// How many search hits may be looked up by their class.
const LOOKED_UP: usize = 2;

pub(crate) struct Hit {
    pub thing: Thing,
    /// Its number where facts are kept; None where facts would be another's.
    pub item: Option<String>,
    /// Facts that were already read to tell its kind.
    pub facts: Option<Facts>,
    /// Nothing that was asked on the way to it failed.
    pub whole: bool,
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    query: Query,
    #[serde(default)]
    error: Option<serde_json::Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Query {
    pages: Vec<Page>,
    redirects: Vec<Redirect>,
}

#[derive(Deserialize)]
struct Redirect {
    from: String,
    #[serde(default)]
    tofragment: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Page {
    title: String,
    missing: bool,
    invalid: bool,
    index: u32,
    description: String,
    extract: String,
    thumbnail: Option<Image>,
    original: Option<Image>,
    pageimage: String,
    coordinates: Vec<At>,
    pageprops: Props,
    fullurl: String,
}

#[derive(Deserialize)]
struct Image {
    source: String,
    #[serde(default)]
    width: u32,
}

#[derive(Deserialize)]
struct At {
    lat: f64,
    lon: f64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Props {
    wikibase_item: Option<String>,
    disambiguation: Option<serde_json::Value>,
}

pub(crate) async fn find(
    net: &Net,
    name: &str,
    kind: Kind,
    near: &str,
    language: &str,
) -> Result<Option<Hit>, Failed> {
    let mut failed = false;
    let mut looked = 0;
    let languages = if language == "en" {
        vec!["en"]
    } else {
        vec![language, "en"]
    };
    // Kinds whose own word says which of several is meant.
    let told = matches!(
        kind,
        Kind::Film | Kind::Book | Kind::Music | Kind::Game | Kind::Program
    );
    for language in languages {
        let mut several = false;
        for search in [false, true] {
            // A name of several things, and nothing to say which.
            if search && several && near.is_empty() && !told {
                return Ok(None);
            }
            // A title cannot hold these; a search can.
            if !search && name.contains(['#', '<', '>', '[', ']', '{', '}']) {
                continue;
            }
            let query = match ask(net, name, kind, near, language, search).await {
                Ok(query) => query,
                Err(Failed) => {
                    failed = true;
                    continue;
                }
            };
            let redirect = (!search).then(|| query.redirects.first()).flatten();
            let from = redirect.map(|r| r.from.as_str());
            let part = redirect.is_some_and(|r| r.tofragment.is_some());
            let mut pages = query.pages;
            pages.sort_by_key(|page| page.index);
            for page in pages {
                several |= !search && page.pageprops.disambiguation.is_some();
                if page.missing || page.invalid || page.pageprops.disambiguation.is_some() {
                    continue;
                }
                let family = match words::certain(name, &page.title, from, part) {
                    Match::No => continue,
                    Match::Family => true,
                    Match::Same => false,
                };
                if words::another(kind, &page.description, language) {
                    continue;
                }
                if family {
                    return Ok(Some(Hit {
                        whole: !failed,
                        ..broader(name, kind, page)
                    }));
                }
                let item = page.pageprops.wikibase_item.clone();
                let mut facts = None;
                let placed = kind == Kind::Place && !page.coordinates.is_empty();
                if words::must_fit(kind)
                    && !words::fits(kind, &page.description, language)
                    && !(placed && page.description.is_empty())
                {
                    // A film or a book says what it is in its description;
                    // its class is asked only where that cannot be read.
                    let told = !page.description.is_empty() && words::reads(kind, language);
                    let Some(item) = item.as_deref().filter(|_| !told && looked < LOOKED_UP) else {
                        continue;
                    };
                    looked += 1;
                    match facts::of(net, item, kind).await {
                        Ok(read) if read.fits(kind) => facts = Some(read),
                        Ok(_) => continue,
                        Err(Failed) => {
                            failed = true;
                            continue;
                        }
                    }
                }
                return Ok(Some(Hit {
                    thing: thing(kind, page),
                    item,
                    facts,
                    whole: !failed,
                }));
            }
        }
    }
    if failed {
        Err(Failed)
    } else {
        Ok(None)
    }
}

async fn ask(
    net: &Net,
    name: &str,
    kind: Kind,
    near: &str,
    language: &str,
    search: bool,
) -> Result<Query, Failed> {
    let mut query = vec![
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("redirects", "1"),
        (
            "prop",
            "description|extracts|pageimages|coordinates|pageprops|info",
        ),
        ("inprop", "url"),
        ("exintro", "1"),
        ("explaintext", "1"),
        ("exsentences", "3"),
        ("piprop", "thumbnail|original|name"),
        ("pithumbsize", "500"),
        ("ppprop", "wikibase_item|disambiguation"),
    ];
    let words = match near {
        "" => match hint(kind, language) {
            "" => name.to_owned(),
            hint => format!("{name} {hint}"),
        },
        near => format!("{name} {near}"),
    };
    if search {
        query.extend([
            ("generator", "search"),
            ("gsrsearch", words.as_str()),
            ("gsrlimit", "5"),
            ("exlimit", "5"),
            ("pilimit", "5"),
            ("colimit", "5"),
        ]);
    } else {
        query.push(("titles", name));
    }
    let url = net::url(
        &format!("https://{language}.wikipedia.org/w/api.php"),
        &query,
    )?;
    let reply: Option<Reply> = net.json(&url).await?;
    let reply = reply.filter(|reply| reply.error.is_none());
    Ok(reply.ok_or(Failed)?.query)
}

/// What is added to a search when nothing near the name says what is meant.
fn hint(kind: Kind, language: &str) -> &'static str {
    match (kind, language) {
        (Kind::Film, "en" | "pl" | "de") => "film",
        (Kind::Book, "en") => "book",
        (Kind::Book, "pl") => "powieść",
        (Kind::Book, "de") => "roman",
        (Kind::Music, "en" | "de") => "album",
        (Kind::Game, "en") => "video game",
        (Kind::Game, "pl") => "gra",
        (Kind::Game, "de") => "spiel",
        (Kind::Program, "en" | "de") => "software",
        (Kind::Program, "pl") => "program",
        _ => "",
    }
}

fn thing(kind: Kind, page: Page) -> Thing {
    Thing {
        kind,
        name: clip(words::bare(&page.title), SHORT),
        what: clip(&page.description, SHORT),
        words: clip(&page.extract, MAX_WORDS),
        pictures: picture(&page).into_iter().collect(),
        at: page
            .coordinates
            .first()
            .map(|at| (at.lat, at.lon))
            .filter(|(lat, lon)| lat.abs() <= 90.0 && lon.abs() <= 180.0),
        from: vec![credit(&page)],
        ..Thing::default()
    }
}

/// One model of a family: the family says what it is and nothing more.
fn broader(name: &str, kind: Kind, page: Page) -> Hit {
    Hit {
        thing: Thing {
            kind,
            name: name.to_owned(),
            what: clip(&page.description, SHORT),
            from: vec![credit(&page)],
            ..Thing::default()
        },
        item: None,
        facts: None,
        whole: true,
    }
}

fn credit(page: &Page) -> Credit {
    let url = url::Url::parse(&page.fullurl)
        .ok()
        .filter(|url| url.scheme() == "https")
        .map(String::from)
        .unwrap_or_default();
    Credit::new("Wikipedia", url)
}

/// The page's picture where it shows the thing: not a flag, a map or a mark.
fn picture(page: &Page) -> Option<String> {
    let file = page.pageimage.to_lowercase();
    let signs = |word: &str| {
        matches!(
            word,
            "flag" | "flaga" | "flagge" | "map" | "mapa" | "karte" | "locator" | "location"
        )
    };
    if file.ends_with(".svg") || file.split(|c: char| !c.is_alphabetic()).any(signs) {
        return None;
    }
    let image = page
        .thumbnail
        .as_ref()
        .or_else(|| page.original.as_ref().filter(|i| i.width <= WIDE))?;
    let mut url = url::Url::parse(&image.source).ok()?;
    if !matches!(
        url.host_str(),
        Some("upload.wikimedia.org" | "thumb.wikimedia.org")
    ) || url.path().to_lowercase().contains(".svg")
    {
        return None;
    }
    url.set_scheme("https").ok()?;
    url.set_host(Some("upload.wikimedia.org")).ok()?;
    url.set_query(None);
    Some(url.into())
}

/// One line of another's words, no longer than asked.
pub(crate) fn clip(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = line.char_indices();
    match chars.nth(most) {
        None => line,
        Some((end, _)) => {
            let cut = line[..end].rfind(' ').unwrap_or(end);
            format!("{}…", &line[..cut])
        }
    }
}
