//! What is asked where the encyclopedia has nothing: the registries of three
//! kinds of packages, a library of books and a guide to series. Each is taken
//! only for the very name that was asked.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;
use zephium_core::thing::{Credit, Kind, Thing};

use crate::{
    net::{self, Failed, Net},
    wiki::clip,
    words::{self, Match},
};

const SHORT: usize = 160;
const MAX_WORDS: usize = 600;

pub(crate) async fn find(
    net: &Net,
    name: &str,
    kind: Kind,
    near: &str,
) -> Result<Option<Thing>, Failed> {
    match kind {
        Kind::Program => package(net, name, near).await,
        Kind::Book => book(net, name, near).await,
        Kind::Film => series(net, name, None).await,
        _ => Ok(None),
    }
}

/// A string of another's answer, one bounded line.
fn text(value: &Value, most: usize) -> String {
    value.as_str().map(|s| clip(s, most)).unwrap_or_default()
}

fn link(value: &Value) -> String {
    value
        .as_str()
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
        .filter(|url| url.len() <= 500)
        .unwrap_or_default()
        .to_owned()
}

fn program(name: &str, what: String, home: String, facts: Vec<(&str, String)>) -> Thing {
    Thing {
        kind: Kind::Program,
        name: name.to_owned(),
        what,
        home,
        facts: facts
            .into_iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
        ..Thing::default()
    }
}

/// "2024-05-01T10:00:00Z" as "1 May 2024".
fn day(time: &Value) -> String {
    time.as_str()
        .and_then(|time| time.get(..10))
        .and_then(|day| day.parse::<jiff::civil::Date>().ok())
        .map(|day| day.strftime("%-d %B %Y").to_string())
        .unwrap_or_default()
}

async fn package(net: &Net, asked: &str, near: &str) -> Result<Option<Thing>, Failed> {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    if asked.len() > 100
        || !asked.chars().all(fits)
        || !asked.starts_with(|c: char| c.is_alphanumeric())
    {
        return Ok(None);
    }
    let name = asked.to_ascii_lowercase();
    let near = words::fold(near);
    let says = |signs: &[&str]| {
        near.split(|c: char| !c.is_alphanumeric())
            .any(|word| signs.contains(&word))
    };
    let rust = says(&["rust", "cargo", "crate"]);
    let js = says(&["javascript", "typescript", "js", "node", "npm"]);
    let python = says(&["python", "pip", "pypi"]);
    let any = !(rust || js || python);
    // Packages are written small. "Linear" with nothing near it is an app.
    if any && name != asked {
        return Ok(None);
    }
    let (rust, js, python) = tokio::join!(
        async {
            if rust || any {
                crates(net, &name).await
            } else {
                Ok(None)
            }
        },
        async {
            if js || any {
                npm(net, &name).await
            } else {
                Ok(None)
            }
        },
        async {
            if python || any {
                pypi(net, &name).await
            } else {
                Ok(None)
            }
        },
    );
    let mut found: Vec<Thing> = [rust?, js?, python?].into_iter().flatten().collect();
    // The same name in two registries is two programs, and which is meant
    // is not known.
    Ok(if found.len() == 1 { found.pop() } else { None })
}

async fn crates(net: &Net, name: &str) -> Result<Option<Thing>, Failed> {
    let mut url = net::under("https://crates.io/api/v1/crates", name)?;
    url.set_query(Some("include=default_version"));
    let Some(reply) = net.json::<Value>(&url).await? else {
        return Ok(None);
    };
    let (it, version) = (&reply["crate"], &reply["versions"][0]);
    let home = Some(link(&it["homepage"]))
        .filter(|home| !home.is_empty())
        .unwrap_or_else(|| link(&it["repository"]));
    let mut thing = program(
        name,
        text(&it["description"], SHORT),
        home,
        vec![
            ("Latest", text(&it["default_version"], 40)),
            ("Released", day(&version["created_at"])),
            ("Licence", text(&version["license"], 80)),
        ],
    );
    thing.from = vec![Credit::new(
        "crates.io",
        format!("https://crates.io/crates/{name}"),
    )];
    Ok(Some(thing))
}

async fn npm(net: &Net, name: &str) -> Result<Option<Thing>, Failed> {
    let mut url = net::under("https://registry.npmjs.org", name)?;
    url.path_segments_mut().map_err(|()| Failed)?.push("latest");
    let Some(it) = net.json::<Value>(&url).await? else {
        return Ok(None);
    };
    let downloads = net::under("https://api.npmjs.org/downloads/point/last-week", name)?;
    let week = net.json::<Value>(&downloads).await.ok().flatten();
    let week = week.and_then(|w| w["downloads"].as_u64());
    let mut thing = program(
        name,
        text(&it["description"], SHORT),
        link(&it["homepage"]),
        vec![
            ("Latest", text(&it["version"], 40)),
            ("Licence", text(&it["license"], 80)),
            ("Downloads a week", week.map(count).unwrap_or_default()),
        ],
    );
    thing.from = vec![Credit::new(
        "npm",
        format!("https://www.npmjs.com/package/{name}"),
    )];
    Ok(Some(thing))
}

fn count(number: u64) -> String {
    match number {
        n if n >= 1_000_000 => format!("{:.1} million", n as f64 / 1e6),
        n if n >= 1_000 => format!("{},{:03}", n / 1_000, n % 1_000),
        n => n.to_string(),
    }
}

async fn pypi(net: &Net, name: &str) -> Result<Option<Thing>, Failed> {
    let mut url = net::under("https://pypi.org/pypi", name)?;
    url.path_segments_mut().map_err(|()| Failed)?.push("json");
    let Some(reply) = net.json::<Value>(&url).await? else {
        return Ok(None);
    };
    let it = &reply["info"];
    let home = [
        &it["home_page"],
        &it["project_urls"]["Homepage"],
        &it["project_urls"]["Source"],
    ]
    .into_iter()
    .map(link)
    .find(|home| !home.is_empty())
    .unwrap_or_default();
    // Some put the whole licence where its name goes.
    let licence = [&it["license_expression"], &it["license"]]
        .into_iter()
        .filter_map(Value::as_str)
        .find(|name| !name.is_empty() && name.len() <= 60)
        .unwrap_or_default();
    let mut thing = program(
        name,
        text(&it["summary"], SHORT),
        home,
        vec![
            ("Latest", text(&it["version"], 40)),
            ("Released", day(&reply["urls"][0]["upload_time_iso_8601"])),
            ("Licence", clip(licence, 60)),
        ],
    );
    thing.from = vec![Credit::new(
        "PyPI",
        format!("https://pypi.org/project/{name}/"),
    )];
    Ok(Some(thing))
}

#[derive(Deserialize)]
struct Books {
    docs: Vec<Book>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Book {
    key: String,
    title: String,
    author_name: Vec<String>,
    first_publish_year: Option<i32>,
    cover_i: Option<i64>,
    number_of_pages_median: Option<u32>,
    edition_count: u32,
}

async fn book(net: &Net, name: &str, near: &str) -> Result<Option<Thing>, Failed> {
    let asked = if near.is_empty() {
        name.to_owned()
    } else {
        format!("{name} {near}")
    };
    let url = net::url(
        "https://openlibrary.org/search.json",
        &[
            ("q", asked.as_str()),
            ("limit", "5"),
            (
                "fields",
                "key,title,author_name,first_publish_year,cover_i,number_of_pages_median,edition_count",
            ),
        ],
    )?;
    let Some(books) = net.json::<Books>(&url).await? else {
        return Ok(None);
    };
    let near = words::fold(near);
    let by = |book: &Book| {
        book.author_name.iter().any(|author| {
            words::fold(author)
                .split_whitespace()
                .any(|part| part.len() > 2 && near.contains(part))
        })
    };
    let mut same: Vec<Book> = books
        .docs
        .into_iter()
        .filter(|book| words::fold(&book.title) == words::fold(name))
        .collect();
    if same.iter().any(by) {
        same.retain(by);
    }
    same.sort_by_key(|book| std::cmp::Reverse(book.edition_count));
    // Two writers' books of one title: only one far better known is meant.
    if let [first, rest @ ..] = same.as_slice() {
        let rival = rest.iter().find(|b| b.author_name != first.author_name);
        if !by(first) && rival.is_some_and(|b| first.edition_count < b.edition_count * 3) {
            return Ok(None);
        }
    }
    let Some(book) = same.into_iter().next() else {
        return Ok(None);
    };
    if words::certain(name, &book.title, None, false) != Match::Same
        || !book.key.starts_with("/works/")
    {
        return Ok(None);
    }
    let author = book.author_name.first().map(|a| clip(a, 80));
    let facts = [
        ("By", author.clone()),
        ("Year", book.first_publish_year.map(|y| y.to_string())),
        ("Pages", book.number_of_pages_median.map(|p| p.to_string())),
    ];
    Ok(Some(Thing {
        kind: Kind::Book,
        name: clip(&book.title, SHORT),
        what: author.map(|a| format!("book by {a}")).unwrap_or_default(),
        pictures: book
            .cover_i
            .filter(|id| *id > 0)
            .map(|id| format!("https://covers.openlibrary.org/b/id/{id}-L.jpg"))
            .into_iter()
            .collect(),
        facts: facts
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_owned(), value?)))
            .collect(),
        from: vec![Credit::new(
            "Open Library",
            format!("https://openlibrary.org{}", book.key),
        )],
        ..Thing::default()
    }))
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Show {
    url: String,
    name: String,
    premiered: Option<String>,
    average_runtime: Option<u32>,
    official_site: Value,
    genres: Vec<String>,
    rating: HashMap<String, Option<f32>>,
    network: Option<Channel>,
    web_channel: Option<Channel>,
    image: Option<HashMap<String, String>>,
    summary: Option<String>,
}

#[derive(Deserialize)]
struct Channel {
    name: String,
}

/// `known`: the same series as already told, to be sure it is that one.
pub(crate) async fn series(
    net: &Net,
    name: &str,
    known: Option<&Thing>,
) -> Result<Option<Thing>, Failed> {
    let url = net::url("https://api.tvmaze.com/singlesearch/shows", &[("q", name)])?;
    let Some(show) = net.json::<Show>(&url).await? else {
        return Ok(None);
    };
    if words::fold(&show.name) != words::fold(name) {
        return Ok(None);
    }
    let year = show.premiered.as_deref().and_then(|day| day.get(..4));
    if let Some(known) = known {
        let told = known.facts.iter().find(|(name, _)| name == "Year");
        let same = match (year, told) {
            (Some(year), Some((_, told))) => told == year,
            (Some(year), None) => known.words.contains(year) || known.what.contains(year),
            (None, _) => false,
        };
        if !same {
            return Ok(None);
        }
    }
    let channel = show.network.or(show.web_channel).map(|c| clip(&c.name, 80));
    let facts = [
        ("Year", year.map(str::to_owned)),
        ("Runs", show.average_runtime.map(|m| format!("{m} min"))),
        ("On", channel),
        (
            "Genre",
            Some(clip(&show.genres.join(", "), 80)).filter(|g| !g.is_empty()),
        ),
    ];
    let picture = show
        .image
        .and_then(|mut image| image.remove("medium"))
        .filter(|url| url.starts_with("https://static.tvmaze.com/"));
    let summary = plain(&show.summary.unwrap_or_default());
    Ok(Some(Thing {
        kind: Kind::Film,
        name: clip(&show.name, SHORT),
        what: "television series".to_owned(),
        words: clip(&summary, MAX_WORDS),
        pictures: picture.into_iter().collect(),
        home: link(&show.official_site),
        rating: show
            .rating
            .get("average")
            .copied()
            .flatten()
            .map(|r| format!("{r:.1} of 10"))
            .unwrap_or_default(),
        facts: facts
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_owned(), value?)))
            .collect(),
        from: vec![Credit::new(
            "TVmaze",
            Some(show.url)
                .filter(|url| url.starts_with("https://www.tvmaze.com/"))
                .unwrap_or_default(),
        )],
        ..Thing::default()
    }))
}

/// A summary without its markup.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}
