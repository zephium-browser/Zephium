//! The open encyclopedia: the pages of the very names, many in one request,
//! and a search for a name that has no page of its own.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;
use zephium_core::thing::{Credit, Kind, Thing};

use crate::{
    net::{self, Failed, Net},
    places,
    whose::File,
    words::{self, Match},
};

const MAX_WORDS: usize = 600;
const SHORT: usize = 160;
/// Widest original that is taken where the source offers no smaller one.
const WIDE: u32 = 1280;
/// The most titles one request takes.
const MAX_TITLES: usize = 50;
/// How often a long answer is read on.
const MORE: usize = 2;
/// A search offers this many whose class has to be looked up, at most.
const DOUBTFUL: usize = 2;
/// A place farther than this from the town it is said to be near is another,
/// and one closer than the second is in or about it, whatever it is called.
const NEAR_KM: f64 = 200.0;
const IN_TOWN_KM: f64 = 30.0;
/// Marks a title cannot hold; a search can.
const NO_TITLE: [char; 7] = ['#', '<', '>', '[', ']', '{', '}'];

pub(crate) struct Wanted {
    pub name: String,
    pub kind: Kind,
    pub near: String,
    /// Where the town is that `near` names, if it names one.
    pub around: Option<(f64, f64)>,
    /// The language spoken there.
    pub there: Option<&'static str>,
}

pub(crate) struct Candidate {
    pub thing: Thing,
    /// Its number where facts are kept; None where facts would be another's.
    pub item: Option<String>,
    /// Only its class can tell whether it is of the kind asked for.
    pub doubtful: bool,
    /// The file of its picture, to be asked whose it is.
    pub file: Option<File>,
}

/// What may be meant by one name, the likeliest first.
#[derive(Default)]
pub(crate) struct Look {
    pub candidates: Vec<Candidate>,
    /// The name is of several things.
    pub several: bool,
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    query: Query,
    #[serde(default, rename = "continue")]
    more: HashMap<String, Value>,
    #[serde(default)]
    error: Option<Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Query {
    pages: Vec<Page>,
    normalized: Vec<Redirect>,
    redirects: Vec<Redirect>,
}

#[derive(Deserialize)]
struct Redirect {
    from: String,
    to: String,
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

/// The pages of these names, one look for each, from one request.
pub(crate) async fn titles(
    net: &Net,
    language: &str,
    wanted: &[&Wanted],
) -> Result<Vec<Look>, Failed> {
    // Each name's own title first, so that the others are what is left out.
    let spellings: Vec<Vec<String>> = wanted.iter().map(|w| spellings(w)).collect();
    let mut titles: Vec<&str> = Vec::new();
    for round in 0..3 {
        for title in spellings.iter().filter_map(|of| of.get(round)) {
            if titles.len() < MAX_TITLES && !titles.contains(&title.as_str()) {
                titles.push(title);
            }
        }
    }
    let asked = titles.join("|");
    if asked.is_empty() {
        return Ok(wanted.iter().map(|_| Look::default()).collect());
    }
    let query = ask(net, language, &[("titles", &asked)]).await?;
    let steps = |list: &[Redirect]| -> HashMap<String, (String, bool)> {
        list.iter()
            .map(|r| (r.from.clone(), (r.to.clone(), r.tofragment.is_some())))
            .collect()
    };
    let (normalized, redirects) = (steps(&query.normalized), steps(&query.redirects));
    let pages: HashMap<&str, &Page> = query
        .pages
        .iter()
        .map(|page| (page.title.as_str(), page))
        .collect();
    let looks = wanted.iter().zip(&spellings).map(|(wanted, spellings)| {
        let mut look = Look::default();
        let mut seen: Vec<&str> = Vec::new();
        // The name with where it is, before the name alone.
        for spelling in spellings.iter().skip(1).chain(spellings.first()) {
            let written = normalized.get(spelling).map_or(spelling, |(to, _)| to);
            let (mut title, mut from, mut part) = (written, None, false);
            for _ in 0..3 {
                let Some((to, fragment)) = redirects.get(title) else {
                    break;
                };
                (title, from, part) = (to, Some(written.as_str()), part || *fragment);
            }
            let Some(page) = pages.get(title.as_str()) else {
                continue;
            };
            if seen.contains(&page.title.as_str()) {
                continue;
            }
            seen.push(&page.title);
            let plain = Some(spelling) == spellings.first();
            look.several |= plain && page.pageprops.disambiguation.is_some();
            look.candidates
                .extend(judge(wanted, page, language, from, part));
        }
        look
    });
    Ok(looks.collect())
}

/// A name's title, and with where it is in the two ways such titles are
/// written.
fn spellings(wanted: &Wanted) -> Vec<String> {
    let name = &wanted.name;
    if name.contains(NO_TITLE) {
        return Vec::new();
    }
    let mut spellings = vec![name.clone()];
    let near = wanted.near.split(',').next().unwrap_or_default().trim();
    if wanted.kind == Kind::Place && !near.is_empty() && !near.contains(NO_TITLE) {
        spellings.push(format!("{name} ({near})"));
        spellings.push(format!("{name}, {near}"));
    }
    spellings
}

/// What a search for the name finds. In the `last` language asked, a place in
/// the town may be taken though no page carries its name.
pub(crate) async fn search(
    net: &Net,
    language: &str,
    wanted: &Wanted,
    last: bool,
) -> Result<Look, Failed> {
    // There the town is called otherwise, and its place on earth tells which
    // of them is meant.
    let is_there = language != "en" && wanted.there == Some(language) && wanted.around.is_some();
    let words = match wanted.near.as_str() {
        _ if is_there => wanted.name.clone(),
        "" => match hint(wanted.kind, language) {
            "" => wanted.name.clone(),
            hint => format!("{} {hint}", wanted.name),
        },
        near => format!("{} {near}", wanted.name),
    };
    let generator = [
        ("generator", "search"),
        ("gsrsearch", &words),
        ("gsrlimit", "5"),
    ];
    let mut pages = ask(net, language, &generator).await?.pages;
    // Its own article comes before the station that is called after it.
    pages.sort_by_key(|page| (!page.title.starts_with(&wanted.name), page.index));
    let mut look = Look::default();
    for page in &pages {
        let Some(candidate) = judge(wanted, page, language, None, false) else {
            continue;
        };
        let sure = !candidate.doubtful;
        if sure || look.candidates.len() < DOUBTFUL {
            look.candidates.push(candidate);
        }
        if sure {
            break;
        }
    }
    let town = wanted.around.filter(|_| last && wanted.kind == Kind::Place);
    if let Some(town) = town
        && look.candidates.iter().all(|c| c.doubtful)
    {
        let near = pages
            .iter()
            .find_map(|page| nearby(wanted, page, language, town));
        look.candidates.extend(near);
    }
    Ok(look)
}

/// Where nothing has the very name, a hit of the search in or about the town
/// that shares what sets the name apart: the tower that is told of in the
/// article on its church.
fn nearby(wanted: &Wanted, page: &Page, language: &str, town: (f64, f64)) -> Option<Candidate> {
    if page.missing || page.invalid || page.pageprops.disambiguation.is_some() {
        return None;
    }
    let close = places::kilometres(town, position(page)?) < IN_TOWN_KM;
    let alike = words::alike(
        &wanted.name,
        &wanted.near,
        &page.title,
        &page.description,
        &page.extract,
    );
    (close && alike && !words::excluded(wanted.kind, &page.description, language)).then(|| {
        candidate(
            wanted.kind,
            page,
            page.pageprops.wikibase_item.clone(),
            false,
        )
    })
}

/// The page as what was asked for, unless it is certainly or likely not that.
fn judge(
    wanted: &Wanted,
    page: &Page,
    language: &str,
    from: Option<&str>,
    part: bool,
) -> Option<Candidate> {
    let kind = wanted.kind;
    if page.missing || page.invalid || page.pageprops.disambiguation.is_some() {
        return None;
    }
    let family = match words::certain(&wanted.name, &page.title, from, part) {
        Match::No => return None,
        Match::Family => true,
        Match::Same => false,
    };
    if words::another(kind, &page.description, language) {
        return None;
    }
    if family {
        return Some(broader(wanted, page));
    }
    let at = position(page);
    let away = wanted
        .around
        .zip(at)
        .filter(|_| kind == Kind::Place)
        .map(|(town, at)| places::kilometres(town, at));
    if away.is_some_and(|away| away > NEAR_KM) {
        return None;
    }
    let item = page.pageprops.wikibase_item.clone();
    let mut doubtful = false;
    let excluded = words::excluded(kind, &page.description, language);
    let placed = kind == Kind::Place
        && at.is_some()
        && (page.description.is_empty() || away.is_some_and(|away| away < IN_TOWN_KM) && !excluded);
    if words::must_fit(kind) && !words::fits(kind, &page.description, language) && !placed {
        // A film or a book says what it is in its description; its class is
        // asked only where that cannot be read.
        let told = !page.description.is_empty() && words::reads(kind, language);
        if told || excluded || item.is_none() {
            return None;
        }
        doubtful = true;
    }
    Some(candidate(kind, page, item, doubtful))
}

/// What a page says, as what may be meant.
fn candidate(kind: Kind, page: &Page, item: Option<String>, doubtful: bool) -> Candidate {
    let thing = thing(kind, page);
    let file = thing
        .pictures
        .first()
        .and_then(|picture| File::of(picture, &page.pageimage));
    Candidate {
        thing,
        item,
        doubtful,
        file,
    }
}

/// One request, read on while the source says there is more of the same.
async fn ask(net: &Net, language: &str, what: &[(&str, &str)]) -> Result<Query, Failed> {
    let base = [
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
        ("exlimit", "max"),
        ("piprop", "thumbnail|original|name"),
        ("pithumbsize", "500"),
        ("pilimit", "max"),
        ("colimit", "max"),
        ("ppprop", "wikibase_item|disambiguation"),
    ];
    let address = format!("https://{language}.wikipedia.org/w/api.php");
    let mut all = Query::default();
    let mut more: HashMap<String, Value> = HashMap::new();
    for _ in 0..=MORE {
        let further: Vec<(&str, String)> = more
            .iter()
            .map(|(name, value)| match value.as_str() {
                Some(value) => (name.as_str(), value.to_owned()),
                None => (name.as_str(), value.to_string()),
            })
            .collect();
        let query: Vec<(&str, &str)> = base
            .iter()
            .chain(what)
            .copied()
            .chain(further.iter().map(|(name, value)| (*name, value.as_str())))
            .collect();
        let reply: Option<Reply> = net.json(&net::url(&address, &query)?).await?;
        let reply = reply.filter(|reply| reply.error.is_none()).ok_or(Failed)?;
        for page in reply.query.pages {
            match all.pages.iter_mut().find(|p| p.title == page.title) {
                Some(known) => known.fill(page),
                None => all.pages.push(page),
            }
        }
        all.normalized.extend(reply.query.normalized);
        all.redirects.extend(reply.query.redirects);
        more = reply.more;
        // Only what was asked for and not yet told is read on, never further
        // hits of a search.
        if more.is_empty() || more.contains_key("gsroffset") {
            break;
        }
    }
    Ok(all)
}

impl Page {
    /// What a later part of a long answer says of the same page.
    fn fill(&mut self, more: Self) {
        if self.extract.is_empty() {
            self.extract = more.extract;
        }
        if self.thumbnail.is_none() {
            self.thumbnail = more.thumbnail;
        }
        if self.original.is_none() {
            self.original = more.original;
        }
        if self.pageimage.is_empty() {
            self.pageimage = more.pageimage;
        }
        if self.coordinates.is_empty() {
            self.coordinates = more.coordinates;
        }
        if self.description.is_empty() {
            self.description = more.description;
        }
    }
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

fn position(page: &Page) -> Option<(f64, f64)> {
    page.coordinates
        .first()
        .map(|at| (at.lat, at.lon))
        .filter(|(lat, lon)| lat.abs() <= 90.0 && lon.abs() <= 180.0)
}

fn thing(kind: Kind, page: &Page) -> Thing {
    Thing {
        kind,
        name: clip(&spelt(words::bare(&page.title), &page.extract), SHORT),
        what: clip(&page.description, SHORT),
        words: clip(&words::unspoken(&page.extract), MAX_WORDS),
        pictures: picture(page).into_iter().collect(),
        at: position(page),
        from: vec![credit(page)],
        ..Thing::default()
    }
}

/// A title always begins with a capital: "IPhone 17". Its own first words say
/// how it is written.
fn spelt(title: &str, words: &str) -> String {
    const BEGINS: usize = 80;
    let (title, begins) = (title.trim(), &words[..words.floor_char_boundary(BEGINS)]);
    let long = title.chars().count();
    let mut from = begins.char_indices();
    let same = from.find_map(|(at, _)| {
        let end = begins[at..].char_indices().nth(long);
        let there = &begins[at..at + end.map_or(begins.len() - at, |(end, _)| end)];
        (there.to_lowercase() == title.to_lowercase()).then_some(there)
    });
    same.unwrap_or(title).to_owned()
}

/// The pictures another language has of these, by their numbers. What is asked
/// for carries its name in all of them, as most of what is made does.
pub(crate) async fn pictured(
    net: &Net,
    language: &str,
    of: &[(String, String)],
) -> Result<HashMap<String, (String, File)>, Failed> {
    let titles: Vec<&str> = of.iter().map(|(title, _)| title.as_str()).collect();
    let query = ask(net, language, &[("titles", &titles.join("|"))]).await?;
    let known = |page: Page| {
        let item = page.pageprops.wikibase_item.clone()?;
        let is = of.iter().any(|(_, of)| *of == item);
        let picture = picture(&page).filter(|_| is)?;
        let file = File::of(&picture, &page.pageimage)?;
        Some((item, (picture, file)))
    };
    Ok(query.pages.into_iter().filter_map(known).collect())
}

/// One model of a family: the family says what it is and nothing more.
fn broader(wanted: &Wanted, page: &Page) -> Candidate {
    Candidate {
        thing: Thing {
            kind: wanted.kind,
            name: wanted.name.clone(),
            what: clip(&page.description, SHORT),
            from: vec![credit(page)],
            ..Thing::default()
        },
        item: None,
        doubtful: false,
        file: None,
    }
}

fn credit(page: &Page) -> Credit {
    let url = url::Url::parse(&page.fullurl)
        .ok()
        .filter(|url| url.scheme() == "https")
        .map(String::from)
        .unwrap_or_default();
    Credit::new("Wikipedia, CC BY-SA 4.0", url)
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

/// A piece of a page without its markup, and without what the page hides.
pub(crate) fn plain(html: &str) -> String {
    // Enough for any line that is shown.
    const MOST: usize = 4000;
    const EMPTY: [&str; 6] = ["br", "img", "hr", "wbr", "meta", "link"];
    let end = html.floor_char_boundary(MOST);
    let mut rest = &html[..end];
    let mut out = String::new();
    // How deep inside what is not to be seen.
    let mut unseen = 0usize;
    while let Some(open) = rest.find('<') {
        if unseen == 0 {
            out.push_str(&rest[..open]);
        }
        let Some(length) = rest[open..].find('>') else {
            rest = "";
            break;
        };
        let tag = &rest[open + 1..open + length];
        rest = &rest[open + length + 1..];
        let name = tag
            .split(|c: char| !c.is_ascii_alphanumeric())
            .find(|part| !part.is_empty())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let whole = tag.ends_with('/') || EMPTY.contains(&name.as_str());
        if tag.starts_with('/') {
            unseen = unseen.saturating_sub(1);
        } else if !whole {
            let hides = matches!(name.as_str(), "style" | "script")
                || tag.replace(' ', "").contains("display:none");
            if unseen > 0 || hides {
                unseen += 1;
            }
        }
        if matches!(name.as_str(), "br" | "div" | "p" | "li" | "td" | "tr") {
            out.push(' ');
        }
    }
    if unseen == 0 {
        out.push_str(rest);
    }
    entities(&out)
}

/// The signs a page writes by name or number.
fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let sign = rest.find(';').filter(|end| *end <= 8).and_then(|end| {
            let name = &rest[1..end];
            let sign = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "nbsp" => ' ',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code).filter(|c| !c.is_control())?
                }
            };
            Some((sign, end + 1))
        });
        let (sign, length) = sign.unwrap_or(('&', 1));
        out.push(sign);
        rest = &rest[length..];
    }
    out.push_str(rest);
    out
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
