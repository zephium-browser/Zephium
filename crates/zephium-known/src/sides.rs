//! What tells two things apart, from the box of facts at the head of each
//! one's page of the English Wikipedia (CC BY-SA 4.0): what both boxes ask and
//! answer differently. Three requests: one for the names of both pages, one
//! for the head of each.

use std::{collections::HashSet, time::Duration};

use serde::{Deserialize, Serialize};
use tokio::time::{timeout_at, Instant};
use url::Url;
use zephium_core::thing::{Credit, Kind};

use crate::{
    asked, kept,
    net::{self, Failed},
    wiki::{self, plain, Candidate, Look, Wanted},
    words::{self, fold},
    Known, DAY,
};

const API: &str = "https://en.wikipedia.org/w/api.php";
const WAIT: Duration = Duration::from_secs(5);
const KEPT: i64 = 14 * DAY;
/// A page with too little may say more tomorrow.
const NONE_KEPT: i64 = DAY;
/// As much of a page's head and of its box as is read.
const MAX_HTML: usize = 512 * 1024;
const MAX_READ: usize = 120;
/// Fewer rows than this compare nothing, and more are not read by anyone.
const LEAST: usize = 3;
const MOST: usize = 12;
const LINE: usize = 60;
/// Items of a list that are told.
const ITEMS: usize = 3;

/// What a box asks and nobody compares by: marks, names, kin and links.
const LEFT_OUT: &[&str] = &[
    "website",
    "logo",
    "image",
    "repository",
    "slogan",
    "tagline",
    "codename",
    "code name",
    "predecessor",
    "successor",
    "series",
    "product family",
    "family",
    "also known as",
    "also called",
    "other name",
    "other",
    "related",
    "chronology",
    "footnote",
    "note",
    "compatib",
    "controller input",
    "coordinates",
    "influenced",
    "area code",
    "postal code",
    "zip code",
];

/// What pages call the same thing, and the one name it goes by here.
const NAMES: &[(&str, &str)] = &[
    ("release", "released"),
    ("release date", "released"),
    ("first released", "released"),
    ("initial release", "released"),
    ("first appeared", "released"),
    ("stable release", "latest version"),
    ("latest release", "latest version"),
    ("mass", "weight"),
    ("os", "operating system"),
    ("implementation language", "written in"),
    ("introductory price", "price"),
    ("launch price", "price"),
    ("manufacturers", "manufacturer"),
    ("system-on-chip", "chip"),
    ("system on a chip", "chip"),
];

/// What decides between two things of a kind, the weightiest first. Rows that
/// share a place are parted by `|`.
fn order(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Ware => &[
            "price",
            "display",
            "cpu|processor|system on a chip|chip",
            "memory|ram",
            "storage",
            "rear camera|camera|front camera",
            "battery",
            "weight",
            "dimensions|size",
            "released",
        ],
        Kind::Program => &[
            "type",
            "license|licence",
            "written in",
            "initial release",
            "latest version",
            "developer",
            "platform|operating system",
        ],
        Kind::Place => &["population", "area", "elevation"],
        // What it is was not said: what its box holds tells it.
        _ => &[
            "price",
            "display",
            "cpu|processor|system on a chip|chip",
            "memory|ram",
            "storage",
            "rear camera|camera|front camera",
            "battery",
            "weight",
            "population",
            "area",
            "elevation",
            "type",
            "license|licence",
            "written in",
            "latest version",
            "released|initial release",
            "developer",
            "platform|operating system",
        ],
    }
}

/// What is asked of both, and what each of them answers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Side {
    pub name: String,
    pub of: [String; 2],
    /// The one of them that is better in it, where nobody would say otherwise.
    pub better: Option<usize>,
    /// For whoever wants to know all of it.
    pub rest: bool,
}

/// What tells two things apart, as an open encyclopedia has it of both.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sides {
    pub rows: Vec<Side>,
    /// The articles that say so.
    pub from: Vec<Credit>,
}

impl Known {
    /// None where either has no page of its own, their pages share too little,
    /// or it took too long. `kind` only helps to find the pages and to put the
    /// rows in order.
    pub async fn sides(&self, names: [&str; 2], kind: Kind) -> Option<Sides> {
        let names = names.map(asked);
        if names.iter().any(String::is_empty) {
            return None;
        }
        let key = kept::key(&("sides/4", fold(&names[0]), fold(&names[1]), kind));
        let now = self.now();
        if let Some((held, true)) = self.kept.get::<Option<Sides>>(&key, now) {
            return held;
        }
        let deadline = Instant::now() + WAIT;
        let sides = timeout_at(deadline, ask(self, names, kind))
            .await
            .ok()?
            .ok()?;
        let life = if sides.is_some() { KEPT } else { NONE_KEPT };
        self.kept.put(&key, &sides, now + life);
        sides
    }
}

struct Article {
    title: String,
    url: String,
    /// The page is of something wider than what was asked for.
    broader: bool,
}

async fn ask(known: &Known, names: [String; 2], kind: Kind) -> Result<Option<Sides>, Failed> {
    let [first, second] = articles(known, &names, kind).await?;
    let (Some(first), Some(second)) = (first, second) else {
        return Ok(None);
    };
    let (one, other) = tokio::join!(head(known, &first.title), head(known, &second.title));
    let (Some(one), Some(other)) = (one?, other?) else {
        return Ok(None);
    };
    let boxes = [
        read(&one, &names[0], kind, first.broader),
        read(&other, &names[1], kind, second.broader),
    ];
    let [Some(one), Some(other)] = boxes else {
        return Ok(None);
    };
    let rows = apart(&one, &other, kind);
    if rows.len() < LEAST {
        return Ok(None);
    }
    let rows = in_plain_words(rows, &one, &other);
    let credit = |url: String| Credit::new("Wikipedia, CC BY-SA 4.0", url);
    let mut from = vec![credit(first.url), credit(second.url)];
    from.dedup();
    Ok(Some(Sides { rows, from }))
}

/// The page of each name, matched as a thing's is: by the very title, and
/// searched for where no title is it.
async fn articles(
    known: &Known,
    names: &[String; 2],
    kind: Kind,
) -> Result<[Option<Article>; 2], Failed> {
    let wanted = names.clone().map(|name| Wanted {
        name,
        kind,
        near: String::new(),
        around: None,
        there: None,
    });
    let looks = wiki::titles(&known.net, "en", &[&wanted[0], &wanted[1]]).await?;
    let mut found = [None, None];
    for ((slot, wanted), look) in found.iter_mut().zip(&wanted).zip(looks) {
        // A name of several things, and nothing to say which.
        let unsure = look.several && !words::tells_apart(kind);
        let mut article = sure(look);
        if article.is_none() && !unsure {
            article = sure(wiki::search(&known.net, "en", wanted, true).await?);
        }
        *slot = article;
    }
    Ok(found)
}

/// The likeliest page that needs no look at its class.
fn sure(look: Look) -> Option<Article> {
    let candidate: Candidate = look.candidates.into_iter().find(|c| !c.doubtful)?;
    let broader = candidate.item.is_none() && candidate.thing.words.is_empty();
    let url = candidate.thing.from.into_iter().next()?.url;
    let title = title(&url)?;
    Some(Article {
        title,
        url,
        broader,
    })
}

/// The title an article's address stands for.
fn title(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    let tail = url.path().strip_prefix("/wiki/")?;
    let pair = format!("t={}", tail.replace('&', "%26").replace('+', "%2B"));
    let (_, title) = url::form_urlencoded::parse(pair.as_bytes()).next()?;
    Some(title.replace('_', " "))
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    parse: Option<Parsed>,
}

#[derive(Deserialize)]
struct Parsed {
    #[serde(default)]
    text: String,
}

/// What stands above a page's first heading, where its box is.
async fn head(known: &Known, title: &str) -> Result<Option<String>, Failed> {
    let query = [
        ("action", "parse"),
        ("format", "json"),
        ("formatversion", "2"),
        ("redirects", "1"),
        ("page", title),
        ("prop", "text"),
        ("section", "0"),
        ("disablelimitreport", "1"),
        ("disableeditsection", "1"),
    ];
    let reply: Option<Reply> = known.net.json(&net::url(API, &query)?).await?;
    Ok(reply
        .and_then(|reply| reply.parse)
        .map(|parsed| parsed.text))
}

/// The page's box of facts, whole: one that never closes is not read.
fn infobox(html: &str) -> Option<&str> {
    let html = &html[..html.floor_char_boundary(MAX_HTML)];
    let start = html.match_indices("<table").find_map(|(at, _)| {
        let tag = html[at..].split('>').next()?;
        let class = tag.split_once("class=\"")?.1.split('"').next()?;
        class
            .split_whitespace()
            .any(|c| c == "infobox")
            .then_some(at)
    })?;
    let mut depth = 0usize;
    for (at, _) in html[start..].match_indices('<') {
        let rest = &html[start + at..];
        if rest.starts_with("<table") {
            depth += 1;
        } else if rest.starts_with("</table>") {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(&html[start..start + at]);
            }
        }
    }
    None
}

/// What stands inside the first element whose class starts so.
fn after<'a>(row: &'a str, class: &str) -> Option<&'a str> {
    let at = row.find(&format!("class=\"{class}"))?;
    row[at..].split_once('>').map(|(_, rest)| rest)
}

/// One row of a box: what it is called, what is told of it in a line, and all
/// that it says.
#[derive(Clone, Debug, Default)]
struct Row {
    name: String,
    told: String,
    whole: String,
}

/// The rows of the box as they are to be told, in the order they stand.
fn read(html: &str, thing: &str, kind: Kind, broader: bool) -> Option<Vec<Row>> {
    let name = words_of(thing);
    let several = fold(thing).contains(" and ");
    let mut rows: Vec<Row> = Vec::new();
    let mut header = String::new();
    let mut measured = HashSet::new();
    let mut named = false;
    for row in infobox(html)?.split("<tr").skip(1).take(MAX_READ) {
        // What stands below the box is another box's.
        if row.contains("class=\"infobox-below") {
            break;
        }
        if let Some(inside) = after(row, "infobox-header") {
            header = lines(inside.split("</th>").next().unwrap_or_default()).join(" ");
            header = header
                .split('(')
                .next()
                .unwrap_or_default()
                .trim()
                .to_owned();
            continue;
        }
        let label = after(row, "infobox-label").and_then(|l| l.split("</th>").next());
        let (Some(label), Some(data)) = (label, after(row, "infobox-data")) else {
            continue;
        };
        let label = lines(label).join(" ");
        let label = match label.strip_prefix('•') {
            Some(part) => match measure(&header, part.trim(), &mut measured) {
                Some(label) => label,
                None => continue,
            },
            None => label,
        };
        let Some(label) = called(&label, kind) else {
            continue;
        };
        let data = data.rsplit_once("</td>").map_or(data, |(inside, _)| inside);
        let cell = Cell::of(&label, lines(data), &name);
        named |= cell.names_more(&name, thing);
        // A wider page's price and dates are its first model's unless it says
        // whose they are.
        let dated = matches!(
            label.as_str(),
            "Price" | "Released" | "Initial release" | "Latest version"
        );
        if broader && dated && !cell.own {
            continue;
        }
        let Some(value) = cell.told(&label, &name, several) else {
            continue;
        };
        if !rows.iter().any(|row| row.name == label) {
            rows.push(Row {
                name: label,
                told: value,
                // Of several at once no one figure is the one.
                whole: match several {
                    true => String::new(),
                    false => cell.chosen(&name, several).join(", "),
                },
            });
        }
    }
    // A wider page stands for one of its own only where its box tells them
    // apart.
    (!broader || named).then_some(rows)
}

/// A bulleted row under "Area", "Population" or "Elevation": the first is the
/// measure itself. Under any other heading it means nothing by itself.
fn measure(header: &str, part: &str, measured: &mut HashSet<String>) -> Option<String> {
    let header = header.to_lowercase();
    if !matches!(header.as_str(), "area" | "population" | "elevation") {
        return None;
    }
    match part.to_lowercase().as_str() {
        "density" => Some(format!("{header} density")),
        "rank" => None,
        part @ ("metro" | "urban") => Some(format!("{part} {header}")),
        part if part.ends_with("density") => None,
        _ => measured.insert(header.clone()).then_some(header),
    }
}

/// A row's name as a person reads it, or None where the row is left out.
fn called(label: &str, kind: Kind) -> Option<String> {
    let label = label.replace("(s)", "");
    let label = label.split('(').next()?.trim().trim_end_matches(':').trim();
    let lower = label.to_lowercase();
    let left = LEFT_OUT.iter().any(|word| {
        // A word's start is enough for the longer ones, as in "compatibility".
        lower == *word || (word.len() > 5 && lower.contains(word))
    });
    if label.is_empty() || left || label.chars().count() > 40 {
        return None;
    }
    let same = NAMES.iter().find(|(said, _)| *said == lower);
    let name = match same {
        Some((_, "released")) if kind == Kind::Program => "initial release",
        Some((_, ours)) => ours,
        None => label,
    };
    let mut chars = name.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// A cell as its lines: a list's items and what a break parts.
fn lines(html: &str) -> Vec<String> {
    let mut marked = html
        .replace('\n', " ")
        .replace("<sup>2</sup>", "²")
        .replace("<sup>3</sup>", "³");
    for tag in [
        "<br", "<li>", "<li ", "</li", "<p>", "</p", "<div", "</div", "<ul", "</ul",
    ] {
        marked = marked.replace(tag, &format!("\n{tag}"));
    }
    plain(&marked)
        .split('\n')
        .map(tidy)
        .filter(|line| !line.is_empty())
        .collect()
}

/// A line without marks of footnotes and signs that cannot be seen.
fn tidy(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut marked = 0usize;
    for c in line.chars() {
        match c {
            '[' => marked += 1,
            ']' => marked = marked.saturating_sub(1),
            '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' => {}
            '\u{2010}' | '\u{2011}' if marked == 0 => out.push('-'),
            c if marked == 0 => out.push(c),
            _ => {}
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    out.trim_matches([';', ',', ' ']).to_owned()
}

fn words_of(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric() && c != '+')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether a label is words of the name, as "16" or "16 Plus" are of "iPhone
/// 16 Plus".
fn of_name(label: &str, name: &[String]) -> bool {
    let label = words_of(label);
    !label.is_empty() && name.windows(label.len()).any(|w| w == label)
}

/// "16: 170 g" as the variant it is of and what is said of it.
fn labelled(line: &str) -> (Option<&str>, &str) {
    let at = line
        .match_indices(':')
        .map(|(at, _)| at)
        .find(|&at| line[at + 1..].is_empty() || line[at + 1..].starts_with(' '));
    match at {
        Some(at)
            if at > 0
                && line[..at].chars().count() <= 24
                && line[..at].split(' ').count() <= 4
                && !line[..at].contains('(') =>
        {
            (Some(&line[..at]), line[at + 1..].trim())
        }
        _ => (None, line),
    }
}

/// What one cell says, each piece with the variant it is said of.
struct Cell {
    parts: Vec<(Option<String>, String)>,
    /// Whether it says which part is of the name asked for.
    own: bool,
}

impl Cell {
    fn of(row: &str, lines: Vec<String>, name: &[String]) -> Self {
        let is_screen = matches!(row, "Display" | "Screen");
        let mut lines: Vec<String> = lines
            .into_iter()
            .map(|line| asides(&dated(&line), name, is_screen))
            .filter(|line| !line.is_empty() && !line.eq_ignore_ascii_case(row))
            .collect();
        let mut own = false;
        if let Some((value, named)) = column(&lines, name) {
            (lines, own) = (vec![value], named);
        }
        let varied = lines.iter().any(|line| labelled(line).0.is_some());
        let mut parts = Vec::new();
        let mut heading: Option<String> = None;
        for line in &lines {
            let (mut label, text) = labelled(line);
            // A year is when it was so, not which one it is.
            if label.is_some_and(|l| l.len() == 4 && l.bytes().all(|b| b.is_ascii_digit())) {
                label = None;
            }
            if text.is_empty() {
                heading = label.map(str::to_owned);
                continue;
            }
            if varied && !label.is_some_and(|l| of_name(l, name)) {
                // "OLED 16: 6.1 in": the variant is named inside the line.
                if let Some((at, variant)) = inside(text, name) {
                    parts.push((Some(variant), text[at..].trim().to_owned()));
                    continue;
                }
            }
            let label = label.map(str::to_owned).or_else(|| heading.take());
            parts.push((label, text.to_owned()));
        }
        own |= parts
            .iter()
            .any(|(label, _)| label.as_deref().is_some_and(|l| of_name(l, name)));
        Self { parts, own }
    }

    /// Whether it tells of a variant by words that the page's title has not.
    fn names_more(&self, name: &[String], thing: &str) -> bool {
        let last = words_of(thing).pop().unwrap_or_default();
        self.parts.iter().any(|(label, _)| {
            label
                .as_deref()
                .is_some_and(|l| of_name(l, name) && words_of(l).contains(&last))
        })
    }

    /// The pieces that are of what was asked for; of all that is listed where
    /// none is said to be.
    fn chosen(&self, name: &[String], several: bool) -> Vec<String> {
        let matched: Vec<(&str, &str)> = self
            .parts
            .iter()
            .filter_map(|(label, text)| Some((label.as_deref()?, text.as_str())))
            .filter(|(label, _)| of_name(label, name))
            .collect();
        // "16 Plus" rather than "16" where both are words of the name.
        let longest: Vec<(&str, &str)> = matched
            .iter()
            .filter(|(label, _)| {
                let own = words_of(label);
                !matched.iter().any(|(other, _)| {
                    let other = words_of(other);
                    other.len() > own.len() && other.windows(own.len()).any(|w| w == own)
                })
            })
            .copied()
            .collect();
        let bare: Vec<&str> = self
            .parts
            .iter()
            .filter(|(label, _)| label.is_none())
            .map(|(_, text)| text.as_str())
            .collect();
        let under = |words: &[&str]| -> Vec<String> {
            self.parts
                .iter()
                .filter(|(label, _)| {
                    label
                        .as_deref()
                        .is_some_and(|l| words.contains(&l.to_lowercase().as_str()))
                })
                .map(|(_, text)| text.clone())
                .collect()
        };
        if !longest.is_empty() {
            // "@ 3.8 GHz" goes on from what stands above the variants.
            let goes_on = longest.iter().any(|(_, text)| text.starts_with('@'));
            return match bare.first() {
                Some(head) if goes_on && several => vec![(*head).to_owned()],
                Some(head) if goes_on => vec![format!("{head} {}", longest[0].1)],
                _ if several => longest.iter().map(|(l, t)| format!("{l}: {t}")).collect(),
                _ => longest.iter().map(|(_, t)| (*t).to_owned()).collect(),
            };
        }
        let usual = under(&["base", "original", "standard"]);
        if !usual.is_empty() {
            return usual.into_iter().take(1).collect();
        }
        if !bare.is_empty() {
            return bare.into_iter().map(str::to_owned).collect();
        }
        let world = under(&["ww", "worldwide"]);
        if !world.is_empty() {
            return world;
        }
        self.parts
            .iter()
            .map(|(label, text)| match label {
                Some(label) => format!("{label}: {text}"),
                None => text.clone(),
            })
            .collect()
    }

    /// One clean line, cut only between whole parts.
    fn told(&self, row: &str, name: &[String], several: bool) -> Option<String> {
        let mut items = self.chosen(name, several);
        // When it came out is one day, not the list of where it did.
        if matches!(row, "Released" | "Initial release") {
            items.truncate(1);
        }
        let mut told = String::new();
        let mut seen = HashSet::new();
        for item in items.iter().filter(|i| seen.insert(fold(i))).take(ITEMS) {
            let more = if told.is_empty() {
                item.clone()
            } else {
                format!("{told}, {item}")
            };
            if more.chars().count() > LINE {
                break;
            }
            told = more;
        }
        if told.is_empty() {
            told = cut(items.first()?)?;
        }
        let link = told.starts_with("www.")
            || told.starts_with("http")
            || (!told.contains(' ') && told.contains('/') && told.contains('.'));
        (!link && told.chars().any(char::is_alphanumeric)).then_some(told)
    }
}

/// Where "16:" stands inside a line, and which words of the name that is.
fn inside(text: &str, name: &[String]) -> Option<(usize, String)> {
    let lower = text.to_ascii_lowercase();
    // The most words of the name first.
    (1..=name.len()).rev().find_map(|length| {
        name.windows(length).find_map(|words| {
            let words = words.join(" ");
            let mark = format!(" {words}: ");
            let at = lower.find(&mark)?;
            Some((at + mark.len(), words))
        })
    })
}

/// "X / S:" above "US$499 / 299": the column of what was asked for, else the
/// first. Both are told where both were asked for. With it, whether the column
/// is one the name says.
fn column(lines: &[String], name: &[String]) -> Option<(String, bool)> {
    let [head, values, ..] = lines else {
        return None;
    };
    if head.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let heads: Vec<&str> = head.trim_end_matches(':').split(" / ").collect();
    let values: Vec<&str> = values.split(" / ").collect();
    if heads.len() < 2 || heads.len() != values.len() {
        return None;
    }
    if heads.iter().any(|h| h.split(' ').count() > 2) {
        return None;
    }
    // "US$499 / 399": the money is written once.
    let money = values[0].split(|c: char| c.is_ascii_digit()).next()?;
    let of = |i: usize| match values[i].starts_with(|c: char| c.is_ascii_digit()) {
        true => format!("{money}{}", values[i]),
        false => values[i].to_owned(),
    };
    let mine: Vec<usize> = (0..heads.len())
        .filter(|&i| of_name(heads[i], name))
        .collect();
    let value = match mine[..] {
        [] => of(0),
        [one] => of(one),
        _ => mine
            .iter()
            .map(|&i| format!("{}: {}", heads[i], of(i)))
            .collect::<Vec<_>>()
            .join(", "),
    };
    Some((value, !mine.is_empty()))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Without "2 years ago", and with "September 12, 2025" as "12 September
/// 2025".
fn dated(line: &str) -> String {
    let line = line
        .split(';')
        // What follows "ago" is not about how long ago it was.
        .map(|piece| piece.split_once(" ago").map_or(piece, |(_, after)| after))
        .collect::<Vec<_>>()
        .join(";");
    let line = line.replace("; (", " (").replace(";(", " (");
    let words: Vec<&str> = line.split(' ').filter(|w| !w.is_empty()).collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let month = words[i].trim_start_matches('(');
        let open = &words[i][..words[i].len() - month.len()];
        let date = (|| {
            MONTHS.contains(&month).then_some(())?;
            let day: u8 = words.get(i + 1)?.strip_suffix(',')?.parse().ok()?;
            let year = words.get(i + 2)?;
            let digits = year.bytes().take_while(u8::is_ascii_digit).count();
            (digits == 4 && (1..=31).contains(&day)).then(|| format!("{open}{day} {month} {year}"))
        })();
        match date {
            Some(date) => {
                out.push(date);
                i += 3;
            }
            None => {
                out.push(words[i].to_owned());
                i += 1;
            }
        }
    }
    out.join(" ")
}

const IMPERIAL: [&str; 8] = ["in", "oz", "lb", "lbs", "ft", "mi", "mph", "°F"];
const METRIC: [&str; 10] = ["mm", "cm", "m", "km", "g", "kg", "km²", "m²", "L", "°C"];

/// Whether it is an amount in one of these units.
fn amount(text: &str, units: &[&str]) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit() || c == '~')
        && text
            .split_whitespace()
            .next_back()
            .is_some_and(|unit| units.contains(&unit))
}

/// Where the imperial amount that ends the line starts.
fn imperial_start(line: &str) -> Option<usize> {
    let (mut start, mut end) = (None, line.trim_end().len());
    for word in line.trim_end().rsplit(' ') {
        let from = end - word.len();
        let unit = IMPERIAL.contains(&word) || word == "sq";
        let number = word.chars().any(|c| c.is_ascii_digit())
            && word
                .chars()
                .all(|c| c.is_ascii_digit() || ".,~–-".contains(c));
        // The last word has to be a unit, or no amount ends here.
        if !(unit || start.is_some() && (number || word == "×")) {
            break;
        }
        start = Some(from);
        end = from.saturating_sub(1);
    }
    start
}

/// What brackets add: the metric amount takes the place of the imperial one,
/// and what repeats, ranks or is of another variant goes. A screen is known by
/// its inches everywhere.
fn asides(line: &str, name: &[String], is_screen: bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('(') {
        let mut depth = 0usize;
        let close = rest[open..].char_indices().find_map(|(at, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(open + at)
        });
        let Some(close) = close else {
            break;
        };
        let inside = rest[open + 1..close].trim();
        out.push_str(&rest[..open]);
        rest = &rest[close + 1..];
        let iso = inside.len() == 10
            && inside.bytes().filter(|b| *b == b'-').count() == 2
            && inside.bytes().all(|b| b == b'-' || b.is_ascii_digit());
        let digits = inside.bytes().filter(u8::is_ascii_digit).count();
        let again = digits >= 4 && out.contains(inside);
        let rank = digits > 0
            && ["st", "nd", "rd", "th"].iter().any(|end| {
                inside
                    .strip_suffix(end)
                    .is_some_and(|n| n.parse::<u16>().is_ok())
            });
        let other = labelled(inside).0.is_some_and(|l| !of_name(l, name));
        if iso || again || rank || other || amount(inside, &IMPERIAL) {
            continue;
        }
        match imperial_start(&out).filter(|_| amount(inside, &METRIC)) {
            Some(_) if is_screen => {}
            Some(start) => {
                out.truncate(start);
                out.push_str(inside);
                if rest.trim_start().starts_with(|c: char| c.is_ascii_digit()) {
                    out.push(',');
                }
            }
            None => {
                out.push('(');
                out.push_str(inside);
                out.push(')');
            }
        }
    }
    out.push_str(rest);
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    out.replace(" ,", ",")
        .trim_matches([';', ',', ' '])
        .to_owned()
}

/// As many of a long value's parts as fit, without what stands in brackets if
/// that is what makes it long.
fn cut(value: &str) -> Option<String> {
    if value.chars().count() <= LINE {
        return Some(value.to_owned());
    }
    let mut depth = 0usize;
    let mut end = None;
    for (count, (at, c)) in value.char_indices().enumerate() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' | ';' if depth == 0 && value[at + 1..].starts_with(' ') && count <= LINE => {
                end = Some(at);
            }
            _ => {}
        }
    }
    let end = end.or_else(|| {
        let at = value.find(" (")?;
        (value[..at].chars().count() <= LINE).then_some(at)
    })?;
    Some(value[..end].to_owned())
}

/// Values that differ only in case, signs or a plural say the same.
fn said(value: &str) -> Vec<String> {
    words_of(value)
        .into_iter()
        .map(|word| word.trim_end_matches('s').to_owned())
        .collect()
}

/// The numbers in `text` that are followed by one of these units, if only
/// after another number: both of "128 or 256 GB" are of the unit. In "128 GB
/// UFS 3.1, 256 GB" the version in the middle is not.
fn figures(text: &str, units: &[&str]) -> Vec<f64> {
    let mut out = vec![];
    let mut open = vec![];
    let mut named = false;
    for word in text.split([' ', '\u{a0}', '(', ')', '/', '+', '×']) {
        let ends = word.ends_with([',', ';']);
        let word = word
            .trim_start_matches('~')
            .trim_end_matches([',', ';', '.', ':']);
        let end = word.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')));
        let (digits, unit) = word.split_at(end.unwrap_or(word.len()));
        match digits.replace(',', "").parse::<f64>() {
            Ok(_) if named && digits.contains('.') && end.is_none() && ends => open.clear(),
            Ok(number) => open.push(number),
            Err(_) if !digits.is_empty() => open.clear(),
            Err(_) => {}
        }
        let unit = unit.trim_start_matches('-');
        if units.contains(&unit) {
            out.append(&mut open);
        } else if !matches!(unit, "" | "or" | "and" | "to" | "–") {
            open.clear();
        }
        named = digits.is_empty() && !matches!(unit, "" | "or" | "and" | "to" | "–");
    }
    out
}

fn plainly(number: f64) -> String {
    match number.fract() == 0. {
        true => format!("{number}"),
        false => format!("{number:.2}").trim_end_matches('0').to_owned(),
    }
}

/// What a person asks of such a thing, out of what its box says of it, and how
/// much that is where more or less of it is better.
fn plain_row(asked: &str, said: &str) -> Option<(String, Vec<f64>)> {
    let first = |units: &[&str]| figures(said, units).first().copied();
    Some(match asked {
        "Screen" => {
            let wide = first(&["in", "inch", "inches", "″"])?;
            let fast = figures(said, &["Hz"]).into_iter().reduce(f64::max);
            match fast {
                Some(fast) => (
                    format!("{} in, {} Hz", plainly(wide), plainly(fast)),
                    vec![fast],
                ),
                None => (format!("{} in", plainly(wide)), vec![]),
            }
        }
        "Camera" => {
            let all = figures(said, &["MP"]);
            let all = &all[..all.len().min(3)];
            let told: Vec<_> = all.iter().map(|n| plainly(*n)).collect();
            (!all.is_empty()).then(|| (format!("{} MP", told.join(" + ")), all.to_vec()))?
        }
        "Battery" => {
            let much = first(&["mAh"])?;
            (format!("{} mAh", grouped(much)), vec![much])
        }
        "Storage" => {
            let small = figures(said, &["GB"]).into_iter();
            let large = figures(said, &["TB"]).into_iter().map(|n| n * 1024.);
            let all: Vec<f64> = small.chain(large).collect();
            let least = all.iter().copied().reduce(f64::min)?;
            let told = match least >= 1024. {
                true => format!("{} TB", plainly(least / 1024.)),
                false => format!("{} GB", plainly(least)),
            };
            match all.len() {
                1 => (told, vec![least]),
                _ => (format!("from {told}"), vec![least]),
            }
        }
        "Weight" => {
            let kilos = first(&["kg"]);
            let much = kilos.map(|n| n * 1000.).or_else(|| first(&["g"]))?;
            let told = match kilos {
                Some(kilos) => format!("{} kg", plainly(kilos)),
                None => format!("{} g", plainly(much)),
            };
            // The lighter one is the better one.
            (told, vec![-much])
        }
        _ => return None,
    })
}

/// "3692" as "3,692".
fn grouped(number: f64) -> String {
    let digits = format!("{number:.0}");
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What one asks of a thing one carries around, in the words one asks it
/// with, and everything else behind it. Of any other two the first few rows
/// stand there and the rest behind them.
fn in_plain_words(rows: Vec<(String, [String; 2])>, one: &[Row], other: &[Row]) -> Vec<Side> {
    const ASKED: [(&str, &str); 5] = [
        ("Screen", "display|screen"),
        ("Camera", "rear camera|camera"),
        ("Battery", "battery"),
        ("Storage", "storage"),
        ("Weight", "weight"),
    ];
    const SHOWN: usize = 6;
    let whole = |rows: &[Row], names: &str| {
        let is = |row: &&Row| names.split('|').any(|name| name == row.name.to_lowercase());
        rows.iter().find(is).map(|row| row.whole.clone())
    };
    let mut plain = vec![];
    let mut taken = vec![];
    for (name, names) in ASKED {
        let told = |rows: &[Row]| plain_row(name, &whole(rows, names)?);
        let (Some(a), Some(b)) = (told(one), told(other)) else {
            continue;
        };
        taken.push(names);
        if a.0 == b.0 {
            continue;
        }
        // Better in one and worse in another is neither.
        let pairs = || a.1.iter().zip(&b.1);
        let same = a.1.len() == b.1.len() && !a.1.is_empty();
        let better = match same {
            true if pairs().all(|(a, b)| a >= b) && pairs().any(|(a, b)| a > b) => Some(0),
            true if pairs().all(|(a, b)| b >= a) && pairs().any(|(a, b)| b > a) => Some(1),
            _ => None,
        };
        plain.push(Side {
            name: name.to_owned(),
            of: [a.0, b.0],
            better,
            rest: false,
        });
    }
    let is_plain = plain.len() >= LEAST;
    if !is_plain {
        plain.clear();
    }
    let front = |name: &str| matches!(name, "Price");
    let mut out = vec![];
    for (i, (name, of)) in rows.into_iter().enumerate() {
        let lower = name.to_lowercase();
        let is_told = taken
            .iter()
            .any(|names| names.split('|').any(|n| n == lower));
        // What the plain words leave out of a screen or a camera is for those
        // who ask for it. Of the others nothing is missing.
        if is_plain && is_told && !matches!(&*lower, "display" | "screen" | "rear camera") {
            continue;
        }
        out.push(Side {
            rest: match is_plain {
                true => !front(&name),
                false => i >= SHOWN,
            },
            name,
            of,
            better: None,
        });
    }
    let (rest, mut first): (Vec<_>, Vec<_>) = out.into_iter().partition(|row| row.rest);
    first.extend(plain);
    first.extend(rest);
    first
}

/// The rows both have and answer differently, what decides first. It is the
/// same whichever of the two stands first.
fn apart(one: &[Row], other: &[Row], kind: Kind) -> Vec<(String, [String; 2])> {
    let order = order(kind);
    let mut rows: Vec<(usize, usize, (String, [String; 2]))> = one
        .iter()
        .enumerate()
        .filter_map(|(at, row)| {
            let (name, mine) = (&row.name, &row.told);
            let lower = name.to_lowercase();
            let (there, other) = other
                .iter()
                .enumerate()
                .find(|(_, row)| row.name.to_lowercase() == lower)?;
            let theirs = &other.told;
            if said(mine) == said(theirs) {
                return None;
            }
            let rank = order
                .iter()
                .position(|place| place.split('|').any(|word| word == lower))
                .unwrap_or(order.len());
            let row = (name.clone(), [mine.clone(), theirs.clone()]);
            Some((rank, at + there, row))
        })
        .collect();
    rows.sort_by(|a, b| (a.0, a.1, &a.2 .0).cmp(&(b.0, b.1, &b.2 .0)));
    rows.into_iter().take(MOST).map(|(_, _, row)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{asked, known};

    type Answers = Vec<(&'static [&'static str], &'static str)>;

    macro_rules! recorded {
        ($name:literal) => {
            include_str!(concat!("../tests/data/sides-", $name, ".json"))
        };
    }

    macro_rules! page {
        ($title:literal, $file:literal) => {
            (&[concat!("page=", $title, "&")], recorded!($file))
        };
    }

    struct Pair {
        names: [&'static str; 2],
        kind: Kind,
        answers: Answers,
    }

    fn pairs() -> [Pair; 5] {
        let pair = |names, kind, titles, one, other| Pair {
            names,
            kind,
            answers: vec![(&["action=query"], titles), one, other],
        };
        [
            pair(
                ["iPhone 17", "iPhone 16"],
                Kind::Ware,
                recorded!("iphone-titles"),
                page!("IPhone 17", "iphone-17"),
                page!("IPhone 16", "iphone-16"),
            ),
            pair(
                ["PostgreSQL", "MySQL"],
                Kind::Program,
                recorded!("database-titles"),
                page!("PostgreSQL", "postgresql"),
                page!("MySQL", "mysql"),
            ),
            pair(
                ["PlayStation 5", "Xbox Series X and Series S"],
                Kind::Ware,
                recorded!("console-titles"),
                page!("PlayStation 5", "playstation-5"),
                page!("Xbox Series X and Series S", "xbox-series"),
            ),
            pair(
                ["Toyota Corolla", "Honda Civic"],
                Kind::Ware,
                recorded!("car-titles"),
                page!("Toyota Corolla", "corolla"),
                page!("Honda Civic", "civic"),
            ),
            pair(
                [
                    "Python (programming language)",
                    "Ruby (programming language)",
                ],
                Kind::Program,
                recorded!("language-titles"),
                page!("Python (programming language)", "python"),
                page!("Ruby (programming language)", "ruby"),
            ),
        ]
    }

    fn rows(sides: &Sides) -> Vec<(&str, &str, &str)> {
        sides
            .rows
            .iter()
            .map(|row| (row.name.as_str(), row.of[0].as_str(), row.of[1].as_str()))
            .collect()
    }

    #[tokio::test]
    async fn recorded_pairs_are_told_apart_and_kept() {
        let [phones, databases, consoles, cars, languages] = pairs().map(|pair| async move {
            let known = known(pair.answers);
            let sides = known.sides(pair.names, pair.kind).await.unwrap();
            assert_eq!(
                known.sides(pair.names, pair.kind).await.as_ref(),
                Some(&sides)
            );
            assert_eq!(asked(&known).len(), 3, "{:?}", pair.names);
            sides
        });

        let phones = phones.await;
        // Both have 8 GB, written two ways: no row of memory.
        let (rest, first): (Vec<_>, Vec<_>) = phones.rows.iter().partition(|row| row.rest);
        let told = |row: &&Side| (row.name.clone(), row.of.clone(), row.better);
        let row = |name: &str, one: &str, other: &str, better| {
            (name.to_owned(), [one, other].map(str::to_owned), better)
        };
        assert_eq!(
            first.iter().map(told).collect::<Vec<_>>(),
            [
                row("Screen", "6.3 in, 120 Hz", "6.1 in", None),
                row("Camera", "48 + 48 MP", "48 + 12 MP", Some(0)),
                row("Battery", "3,692 mAh", "3,561 mAh", Some(0)),
                row("Storage", "from 256 GB", "from 128 GB", Some(0)),
                row("Weight", "177 g", "170 g", Some(1)),
            ]
        );
        let rest: Vec<_> = rest.iter().map(|row| row.name.as_str()).collect();
        let named = [
            "Display",
            "Chip",
            "Rear camera",
            "Front camera",
            "Dimensions",
        ];
        assert_eq!(rest[..named.len()], named);

        let databases = databases.await;
        assert_eq!(
            rows(&databases),
            [
                (
                    "License",
                    "PostgreSQL License (free and open-source, permissive)",
                    "GPLv2 or proprietary"
                ),
                (
                    "Written in",
                    "C (and C++ for the LLVM dependency)",
                    "C, C++"
                ),
                ("Initial release", "8 July 1996", "23 May 1995"),
                (
                    "Latest version",
                    "19.0 / 19 November 2026",
                    "26.10.0.1 / 24 November 2026"
                ),
                (
                    "Developer",
                    "PostgreSQL Global Development Group",
                    "Oracle Corporation"
                ),
            ]
        );
        assert_eq!(
            databases.from[1],
            Credit::new(
                "Wikipedia, CC BY-SA 4.0",
                "https://en.wikipedia.org/wiki/MySQL"
            )
        );

        let consoles = consoles.await;
        let consoles = rows(&consoles);
        assert_eq!(
            consoles[0],
            ("Price", "US$499", "X: US$499.99, S: US$299.99")
        );
        assert_eq!(
            consoles[4],
            ("Storage", "825 GB", "X: 1 or 2 TB, S: 512 GB or 1 TB")
        );
        assert_eq!(consoles[5], ("Weight", "4.5 kg", "X: 4.4 kg, S: 1.93 kg"));
        assert_eq!(
            consoles[7],
            ("Released", "12 November 2020", "10 November 2020")
        );

        assert_eq!(
            rows(&cars.await),
            [
                ("Manufacturer", "Toyota", "Honda"),
                ("Production", "November 1966 – present", "1972–present"),
                (
                    "Class",
                    "Subcompact car (1966–1991), Compact car (1991–present)",
                    "Subcompact car (1972–1991), Compact car (1991–present)"
                ),
            ]
        );

        let languages = languages.await;
        let languages = rows(&languages);
        assert_eq!(
            languages[1],
            ("Initial release", "20 February 1991", "1995")
        );
        assert_eq!(
            languages[2],
            (
                "Latest version",
                "3.15.3 / 8 December 2026",
                "4.1.0 / 25 December 2026"
            )
        );
        assert_eq!(
            languages[4],
            (
                "Paradigm",
                "Multi-paradigm: object-oriented, procedural (imperative)",
                "Multi-paradigm: functional, imperative, object-oriented"
            )
        );
    }

    #[test]
    fn a_figure_belongs_to_the_unit_behind_it() {
        for (text, units, all) in [
            ("128, 256 or 512 GB NVMe", "GB", vec![128., 256., 512.]),
            (
                "128 GB UFS 3.1, 256 GB UFS 4.0, 1 TB",
                "GB",
                vec![128., 256.],
            ),
            ("3,692 mAh, 14.351 Wh", "mAh", vec![3692.]),
            (
                "48 MP, f/1.6, 26 mm (wide), 12 MP, f/2.2",
                "MP",
                vec![48., 12.],
            ),
            ("6.1 in (155 mm) 2556 × 1179", "in", vec![6.1]),
            ("Apple A19 with 6 cores", "GB", vec![]),
        ] {
            assert_eq!(figures(text, &[units]), all, "{text}");
        }
    }

    #[tokio::test]
    async fn the_other_way_round_is_the_same_rows_turned() {
        for pair in pairs() {
            let [one, other] = pair.names;
            let (first, second) = (known(pair.answers.clone()), known(pair.answers));
            let mut there = first.sides([one, other], pair.kind).await.unwrap();
            let back = second.sides([other, one], pair.kind).await.unwrap();
            for row in &mut there.rows {
                row.of.reverse();
                row.better = row.better.map(|better| 1 - better);
            }
            there.from.reverse();
            assert_eq!(there, back);
        }
    }

    /// As the encyclopedia answers for names it sends on to one page. Written
    /// by hand after the recorded answers.
    const PLUS: &str = r#"{"query":{
        "redirects":[{"from":"iPhone 16 Plus","to":"IPhone 16"},{"from":"iPhone 16 Ultra","to":"IPhone 16"}],
        "pages":[
            {"title":"IPhone 17","description":"2025 smartphone by Apple","extract":"A phone.",
             "fullurl":"https://en.wikipedia.org/wiki/IPhone_17","pageprops":{"wikibase_item":"Q1"}},
            {"title":"IPhone 16","description":"2024 smartphone by Apple","extract":"A phone.",
             "fullurl":"https://en.wikipedia.org/wiki/IPhone_16","pageprops":{"wikibase_item":"Q2"}}]}}"#;
    const ONE_BOX: &str = r#"{"query":{
        "redirects":[{"from":"Xbox Series X","to":"Xbox Series X and Series S"},
            {"from":"Xbox Series S","to":"Xbox Series X and Series S"}],
        "pages":[{"title":"Xbox Series X and Series S","description":"Home video game consoles",
            "extract":"Two consoles.","pageprops":{"wikibase_item":"Q3"},
            "fullurl":"https://en.wikipedia.org/wiki/Xbox_Series_X_and_Series_S"}]}}"#;

    #[tokio::test]
    async fn of_the_variants_a_box_lists_the_one_asked_for_is_told() {
        let answers = || {
            vec![
                (&["action=query"] as &[_], PLUS),
                page!("IPhone 17", "iphone-17"),
                page!("IPhone 16", "iphone-16"),
            ]
        };
        let sides = known(answers())
            .sides(["iPhone 17", "iPhone 16 Plus"], Kind::Ware)
            .await
            .unwrap();
        assert!(rows(&sides).contains(&("Weight", "177 g", "199 g")));
        // The page's day of release is not said to be the Plus's.
        let page: Reply = serde_json::from_str(recorded!("iphone-16")).unwrap();
        let page = page.parse.unwrap().text;
        let released = |name, broader| {
            let rows = read(&page, name, Kind::Ware, broader).unwrap();
            rows.iter().any(|row| row.name == "Released")
        };
        assert!(released("iPhone 16", false));
        assert!(!released("iPhone 16 Plus", true));
        // A model the box never names has no page that is its own.
        let none = known(answers())
            .sides(["iPhone 17", "iPhone 16 Ultra"], Kind::Ware)
            .await;
        assert_eq!(none, None);

        let answers = vec![
            (&["action=query"] as &[_], ONE_BOX),
            page!("Xbox Series X and Series S", "xbox-series"),
        ];
        let sides = known(answers)
            .sides(["Xbox Series X", "Xbox Series S"], Kind::Ware)
            .await
            .unwrap();
        assert_eq!(rows(&sides)[0], ("Price", "US$499.99", "US$299.99"));
        assert!(rows(&sides).contains(&("Weight", "4.4 kg", "1.93 kg")));
        assert_eq!(sides.from.len(), 1);
    }

    /// Written by hand: a car and a language, and a box that never closes.
    const STRANGERS: &str = r#"{"query":{"pages":[
        {"title":"Toyota Corolla","description":"Japanese compact car","extract":"A car.",
         "fullurl":"https://en.wikipedia.org/wiki/Toyota_Corolla","pageprops":{"wikibase_item":"Q1"}},
        {"title":"Python (programming language)","description":"General-purpose programming language",
         "extract":"A language.","pageprops":{"wikibase_item":"Q2"},
         "fullurl":"https://en.wikipedia.org/wiki/Python_(programming_language)"}]}}"#;
    const BROKEN: &str = r#"{"parse":{"title":"Honda Civic","text":"<table class=\"infobox\"><tr><th class=\"infobox-label\">Manufacturer</th><td class=\"infobox-data\">Honda</td></tr><tr><th class=\"infobox-label\">Production</th><td class=\"infobox-data\">1972</td></tr><tr><th class=\"infobox-label\">Class</th><td class=\"infobox-data\">Compact</td></tr>"}}"#;

    #[tokio::test]
    async fn nothing_shared_or_a_broken_box_is_none() {
        let strangers = known(vec![
            (&["action=query"], STRANGERS),
            page!("Toyota Corolla", "corolla"),
            page!("Python (programming language)", "python"),
        ]);
        let names = ["Toyota Corolla", "Python (programming language)"];
        assert_eq!(strangers.sides(names, Kind::Thing).await, None);
        assert_eq!(asked(&strangers).len(), 3);

        let [_, _, _, cars, _] = pairs();
        let mut answers = cars.answers;
        answers[2].1 = BROKEN;
        assert_eq!(known(answers).sides(cars.names, cars.kind).await, None);
    }
}
