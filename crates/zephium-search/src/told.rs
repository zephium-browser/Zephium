//! What a page says of itself before it is opened: the picture it shares, who
//! wrote it, and the words that answer. One plain request, no account and no
//! cookies, and only for what stands large.

use crate::form::{Computer, Seek};
use crate::part::Part;
use crate::words::tokens;
use crate::{Door, Error, Pick, Picture, Pictures, Result, Row};
use serde::{Deserialize, Serialize};
use zephium_map::reading::{Block, Reading, Run};
use zephium_map::{Doc, DocLimits};
use zephium_map_driver::media;

/// A part of a page as it is read here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Passage {
    /// What the next parts are about.
    Head(String),
    Words(String),
    /// Several short ones, each on its own line.
    Points(Vec<String>),
    Code(String),
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Told {
    pub picture: Option<Picture>,
    /// The mark of the site it is on, larger than an engine has it.
    #[serde(default)]
    pub mark: Option<url::Url>,
    pub by: Option<String>,
    pub when: Option<String>,
    pub words: Vec<Passage>,
    /// Where its own site gives it out, by the computer it says it is for.
    /// `None` is a page for every one.
    #[serde(default)]
    pub gets: Vec<(Option<Computer>, url::Url)>,
    /// What tells two things apart, where it was read for that.
    #[serde(default)]
    pub held: Vec<Row>,
    /// Those it names as the best of their kind, where it was read for that.
    #[serde(default)]
    pub picks: Vec<Pick>,
}

/// With less than this a page does not answer anything.
const ENOUGH: usize = 160;

impl Told {
    /// It says as much as an answer takes, or shows how something is written.
    pub fn says_enough(&self) -> bool {
        let long = |part: &Passage| match part {
            Passage::Head(_) => 0,
            Passage::Words(words) => words.chars().count(),
            Passage::Points(all) => all.iter().map(|one| one.chars().count()).sum(),
            Passage::Code(_) => ENOUGH,
        };
        self.words.iter().map(long).sum::<usize>() >= ENOUGH
    }

    /// It has what it was read for.
    pub fn answers(&self, seek: &Seek) -> bool {
        match seek {
            Seek::Words => self.says_enough(),
            Seek::Two(_) => self.held.len() > 2,
            Seek::Best(_) => self.picks.len() > 1,
            Seek::Code => self
                .words
                .iter()
                .any(|part| matches!(part, Passage::Code(_))),
        }
    }
}

/// More than this has no room before the page is opened.
const MOST: usize = 2600;
const PARTS: usize = 14;
/// Shorter is a label.
const SHORTEST: usize = 40;

impl Pictures {
    /// The words of the page behind `door`, as far as a question needs them.
    pub async fn text(&self, door: &Door) -> Result<String> {
        const MOST: usize = 8 * 1024;
        if !self.has_films() {
            return Err(Error::Refused);
        }
        let limits = DocLimits {
            reading_runs: false,
            ..DocLimits::ARTICLE
        };
        media::read_destination(&self.io, &self.robots, &door.url, limits, |doc| {
            let reading = zephium_map::reading::reading(doc);
            let reading = reading.ok_or(zephium_map::session::Failure::Unreadable)?;
            let mut text = String::new();
            for part in reading.blocks.iter().filter_map(part) {
                let words = match part {
                    Passage::Head(words) | Passage::Words(words) | Passage::Code(words) => words,
                    Passage::Points(all) => all.join("\n"),
                };
                text.push_str(&words);
                text.push('\n');
                if text.len() > MOST {
                    break;
                }
            }
            Ok(text)
        })
        .await
        .map_err(|_| Error::Unavailable)
    }

    /// Reads what stands behind `door`. `title` and `passage` are what the
    /// engine showed of it, and `seek` what it is read for.
    pub async fn told(
        &self,
        door: &Door,
        title: &str,
        passage: Option<&str>,
        seek: &Seek,
    ) -> Result<Told> {
        if !self.has_films() {
            return Err(Error::Refused);
        }
        let limits = DocLimits {
            reading_runs: false,
            ..DocLimits::ARTICLE
        };
        let (title, passage) = (title.to_owned(), passage.map(str::to_owned));
        let (of, seek) = (door.clone(), seek.clone());
        media::read_destination(&self.io, &self.robots, &door.url, limits, move |doc| {
            let read = zephium_map::reading::reading_with_glance(doc);
            let glance = zephium_map::glance::result(doc);
            let reading = read.and_then(|(reading, _)| reading);
            let named = glance.title.iter().chain(reading.iter().map(|r| &r.title));
            if !of.is_sure && !named.into_iter().any(|said| of.is(&title, said)) {
                return Err(zephium_map::session::Failure::Unreadable);
            }
            Ok(Told {
                picture: glance.picture.map(|url| Picture {
                    url,
                    width: None,
                    height: None,
                    shape: None,
                }),
                mark: glance.icon.map(|url| *url),
                by: glance.author,
                when: glance
                    .published
                    .and_then(|day| crate::words::when(day.as_str())),
                gets: gets(doc),
                held: match &seek {
                    Seek::Two([one, other]) => crate::rows(doc, [one, other]),
                    _ => Vec::new(),
                },
                picks: match &seek {
                    Seek::Best(asked) => crate::picks(doc, asked),
                    _ => Vec::new(),
                },
                words: reading
                    .map(|reading| begins(&reading, passage.as_deref(), &seek))
                    .unwrap_or_default(),
            })
        })
        .await
        .map_err(|_| Error::Unavailable)
    }
}

/// The pages of its own site that say they give it out for a computer. A link
/// that names none is for those that a short line of the page names, as
/// "Available for macOS and Windows" under a button does. A site that asks the
/// browser which computer it is on names the wrong one to a reader without
/// one, and then leads to a page for all of them.
fn gets(doc: &Doc) -> Vec<(Option<Computer>, url::Url)> {
    const FILES: [&str; 6] = [".dmg", ".pkg", ".zip", ".exe", ".msi", ".msix"];
    const LINE: usize = 160;
    let bare = |url: &url::Url| {
        let host = url.host_str()?;
        Some(host.trim_start_matches("www.").to_owned())
    };
    let Some(home) = bare(doc.page()) else {
        return Vec::new();
    };
    let links = doc.nodes().iter().filter(|n| !n.hidden);
    let links = links.filter_map(|n| {
        let url = n
            .destination
            .as_ref()
            .filter(|url| url.scheme() == "https")?;
        let is_own = bare(url)? == home || bare(url)?.ends_with(&format!(".{home}"));
        let path = url.path().to_lowercase();
        let is_page = !FILES.iter().any(|end| path.ends_with(end)) && path != "/";
        let name = n.accessible_name();
        let says = Part::of(name, "") == Some(Part::Download)
            || path
                .split('/')
                .any(|part| matches!(part, "download" | "downloads"));
        (is_own && is_page && says && name.chars().count() < LINE).then_some((name, path, url))
    });
    let links: Vec<_> = links.take(24).collect();
    let named = |on: Computer| {
        let mut lines = doc.nodes().iter().map(|n| n.accessible_name());
        lines.any(|line| line.chars().count() < LINE && on.is_named(line))
    };
    let every = [Computer::Mac, Computer::Windows].into_iter();
    let every = every.filter_map(|on| {
        let own =
            |(name, path, _): &&(&str, String, &url::Url)| on.is_named(name) || on.is_named(path);
        let other = |(name, path, _): &&(&str, String, &url::Url)| {
            Computer::says_any(name) || Computer::says_any(path)
        };
        let link = links.iter().find(own);
        let link = link.or_else(|| links.iter().find(|l| !other(l)).filter(|_| named(on)));
        link.map(|(.., url)| (Some(on), (*url).clone()))
    });
    let all = links.iter().find(|(name, path, _)| {
        let is_named = Computer::Mac.is_named(name) || Computer::Windows.is_named(name);
        is_named && !Computer::says_any(path)
    });
    let all = all.map(|(.., url)| (None, (*url).clone()));
    every.chain(all).collect()
}

impl Passage {
    /// The few words an engine has of a page. Code and steps that ran
    /// together in them stand apart again.
    pub fn of(text: &str) -> Vec<Self> {
        if let Some(parts) = rules(text) {
            return parts;
        }
        let steps: Vec<&str> = text.split(" · ").map(str::trim).collect();
        let long: usize = steps.iter().map(|step| step.chars().count()).sum();
        if steps.len() > 2 && long > steps.len() * 16 {
            let steps = steps.into_iter().map(str::to_owned);
            return vec![Self::Points(steps.collect())];
        }
        // What is only headings that ran together is not read either.
        let words: Vec<&str> = text.split_whitespace().collect();
        let loud = words
            .iter()
            .filter(|word| word.starts_with(char::is_uppercase));
        match words.len() > 11 && loud.count() * 100 > words.len() * 42 {
            true => Vec::new(),
            false => vec![Self::Words(text.to_owned())],
        }
    }
}

/// ".box { display: flex; }" in the middle of a sentence.
fn rules(text: &str) -> Option<Vec<Passage>> {
    let open = text.find('{')?;
    let close = open + text[open..].find('}')?;
    let inside = &text[open + 1..close];
    let lines: Vec<&str> = inside
        .split(';')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let is_rule = |line: &&str| {
        let name = line.split_once(':').map(|(name, _)| name.trim());
        let is_name = |c: char| c.is_ascii_lowercase() || c == '-';
        name.is_some_and(|name| !name.is_empty() && name.chars().all(is_name))
    };
    if lines.is_empty() || !lines.iter().all(is_rule) {
        return None;
    }
    let before = text[..open].trim_end();
    let from = before.rfind(char::is_whitespace).map_or(0, |at| at + 1);
    // "flexbox:.center" is the end of one sentence and the begin of a rule.
    let from = match before[from..].rfind(":.") {
        Some(at) => from + at + 1,
        None => from,
    };
    let mut code = format!("{} {{\n", before[from..].trim());
    for line in lines {
        code.push_str(&format!("  {line};\n"));
    }
    code.push('}');
    let words = |text: &str| {
        let text = text.trim();
        (text.chars().count() > 12).then(|| Passage::Words(text.to_owned()))
    };
    let all = [
        words(&before[..from]),
        Some(Passage::Code(code)),
        words(&text[close + 1..]),
    ];
    Some(all.into_iter().flatten().collect())
}

fn said(runs: &[Run]) -> String {
    let text: String = runs.iter().map(|run| run.text.as_str()).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Headings and buttons that ran together are not something to read, and
/// neither is what a page has to say of its own links.
fn is_told(words: &str) -> bool {
    if words.contains("affiliate") && words.len() < 240 {
        return false;
    }
    let all: Vec<&str> = words.split_whitespace().collect();
    // They often stand before what the page says, as one piece with it.
    let first = &all[..all.len().min(48)];
    let begins = |word: &&&str| word.starts_with(char::is_uppercase);
    let loud = first.iter().filter(begins).count();
    let ends = |word: &&&str| word.ends_with(['.', '!', '?', ':', '…', '。', '”', '"', ')']);
    let ends = all.iter().filter(ends).count();
    ends > 0 && ends * 45 >= all.len() && (all.len() < 12 || loud * 100 < first.len() * 42)
}

/// A heading without the link to itself that many pages put into it, which only
/// a screen reader is meant to hear.
fn heading(text: &str) -> &str {
    const LINKS: [&str; 5] = [
        "Link to this heading",
        "Direct link to ",
        "Permalink to ",
        "Permalink",
        "#",
    ];
    let text = LINKS.iter().fold(text, |text, link| {
        let text = text.strip_prefix(link).unwrap_or(text);
        text.strip_suffix(link).unwrap_or(text)
    });
    text.trim_matches([' ', '¶', '“', '”'])
}

fn part(block: &Block) -> Option<Passage> {
    match block {
        Block::Heading { text, .. } => {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let text = heading(&text).to_owned();
            let is_short = (3..=90).contains(&text.chars().count());
            is_short.then_some(Passage::Head(text))
        }
        Block::Paragraph(runs) | Block::Quote(runs) => {
            let words = said(runs);
            let is_told = words.chars().count() >= SHORTEST && is_told(&words);
            is_told.then_some(Passage::Words(words))
        }
        Block::List { items, .. } => {
            let items: Vec<String> = items.iter().map(|runs| said(runs)).collect();
            let items: Vec<String> = items.into_iter().filter(|w| !w.is_empty()).collect();
            (items.len() > 1).then_some(Passage::Points(items))
        }
        Block::Code { text, .. } => {
            let text = text.trim_matches('\n').trim_end();
            (!text.is_empty()).then(|| Passage::Code(text.to_owned()))
        }
        _ => None,
    }
}

fn length(part: &Passage) -> usize {
    match part {
        Passage::Head(words) | Passage::Words(words) | Passage::Code(words) => words.len(),
        Passage::Points(all) => all.iter().map(String::len).sum(),
    }
}

/// A heading over what a page comes to, all in one place.
fn sums_up(head: &str) -> bool {
    const SAYS: [&str; 22] = [
        "summary",
        "tl;dr",
        "tldr",
        "at a glance",
        "in short",
        "in brief",
        "short answer",
        "quick answer",
        "key differences",
        "main differences",
        "key takeaways",
        "the difference",
        "overview",
        "podsumowanie",
        "w skrócie",
        "najważniejsze różnice",
        "główne różnice",
        "zusammenfassung",
        "auf einen blick",
        "das wichtigste",
        "en bref",
        "en resumen",
    ];
    let head = head.to_lowercase();
    SAYS.iter().any(|says| head.contains(says))
}

/// "5. How they copy": the middle of a list, which begins elsewhere.
fn is_later(head: &str) -> bool {
    let number = head.split(['.', ')', ':', ' ']).next().unwrap_or_default();
    number.parse::<u32>().is_ok_and(|n| (2..100).contains(&n))
}

/// Where a page is read from: the part of it the engine found, from the
/// heading over it on. Where that is the middle of something, what the page
/// says in short, or its first words.
fn start(parts: &[Passage], asked: &[String], seek: &Seek) -> Option<usize> {
    /// So far under its heading something still is what that part is about.
    const UNDER: usize = 5;
    let is_head = |i: &usize| matches!(parts[*i], Passage::Head(_));
    let over = |i: usize| (0..=i).rev().find(is_head);
    if *seek == Seek::Code {
        // How it is written, with what is said before that.
        let code = |part: &Passage| matches!(part, Passage::Code(_));
        let first = parts.iter().position(code)?;
        let from = over(first).filter(|from| first - from <= UNDER);
        return Some(from.unwrap_or_else(|| first.saturating_sub(1)));
    }
    let holds = |part: &Passage| {
        let words = match part {
            Passage::Words(words) => tokens(words),
            Passage::Points(all) => all.iter().flat_map(|one| tokens(one)).collect(),
            Passage::Head(_) | Passage::Code(_) => return 0,
        };
        asked.iter().filter(|word| words.contains(word)).count()
    };
    let best = parts.iter().enumerate().map(|(i, part)| (holds(part), i));
    let best = best.max_by_key(|(held, i)| (*held, std::cmp::Reverse(*i)));
    let found = best.filter(|(held, _)| held * 2 > asked.len());
    if let Some((_, i)) = found {
        let from = over(i);
        let is_near = from.is_none_or(|from| i - from <= UNDER);
        let is_late =
            from.is_some_and(|from| matches!(&parts[from], Passage::Head(head) if is_later(head)));
        if is_near && !is_late && !matches!(seek, Seek::Two(_)) {
            return Some(from.unwrap_or(i));
        }
    }
    let in_short = |part: &Passage| matches!(part, Passage::Head(head) if sums_up(head));
    let short = parts.iter().position(in_short);
    short.or(found.map(|_| 0))
}

/// The part of it that answers, and what follows. Where nothing of it does,
/// what the engine has of it, and its first words.
fn begins(reading: &Reading, passage: Option<&str>, seek: &Seek) -> Vec<Passage> {
    let parts = reading.blocks.iter().filter_map(part);
    // Its own name stands over it already.
    let is_name =
        |part: &Passage| matches!(part, Passage::Head(name) if same(name, &reading.title));
    let parts: Vec<Passage> = parts.filter(|part| !is_name(part)).collect();
    let asked = passage.map(tokens).unwrap_or_default();
    let mut out: Vec<Passage> = Vec::new();
    let mut all = 0;
    let from = start(&parts, &asked, seek).unwrap_or_else(|| {
        // Its own summary, which is not a part of the page.
        let own = passage.filter(|passage| passage.chars().count() >= SHORTEST);
        let own = own.filter(|passage| !crate::form::tells::is_menu(passage));
        out.extend(own.into_iter().flat_map(Passage::of));
        0
    });
    for part in parts.into_iter().skip(from) {
        if out.len() == PARTS || all > MOST {
            break;
        }
        // One with nothing under it is only a name.
        if matches!(part, Passage::Head(_)) && matches!(out.last(), Some(Passage::Head(_))) {
            out.pop();
        }
        all += length(&part);
        out.push(part);
    }
    if matches!(out.last(), Some(Passage::Head(_))) {
        out.pop();
    }
    if let Some(Passage::Words(words)) = out.first_mut() {
        *words = from_a_sentence(words).to_owned();
    }
    out
}

fn same(one: &str, other: &str) -> bool {
    crate::words::joined(one) == crate::words::joined(other)
}

/// A piece that sets in amid a sentence is read from the next one on.
fn from_a_sentence(words: &str) -> &str {
    if !words.starts_with(char::is_lowercase) {
        return words;
    }
    let mut ends = words.match_indices(['.', '!', '?']);
    let next = ends.find_map(|(at, end)| {
        let rest = words[at + end.len()..].strip_prefix(' ')?;
        rest.starts_with(char::is_uppercase).then_some(rest)
    });
    next.unwrap_or(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(html: &str) -> Reading {
        let url = "https://example.com/guide".parse().unwrap();
        let limits = DocLimits {
            reading_runs: false,
            ..DocLimits::ARTICLE
        };
        let doc = zephium_map::Doc::from_html(&url, html.as_bytes(), None, limits).unwrap();
        zephium_map::reading::reading(&doc).unwrap()
    }

    #[test]
    fn a_page_is_read_from_a_whole_sentence_with_what_it_is_about() {
        assert_eq!(
            from_a_sentence("on one condition. The rice is fresh."),
            "The rice is fresh."
        );
        assert_eq!(from_a_sentence("npm runs it."), "npm runs it.");
        let page = reading(&format!(
            "<article><h1>Bread</h1><p>{}</p><h2>Why it stays flat</h2><p>The starter was not \
                 awake yet when it met the flour, so nothing in the dough makes gas.</p>\
                 <h2>Shop</h2><h2>More</h2></article>",
            "All there is to know of bread, from flour to crust. ".repeat(12)
        ));
        let told = begins(
            &page,
            Some("The starter was not awake yet when it met the flour"),
            &Seek::Words,
        );
        assert_eq!(told[0], Passage::Head("Why it stays flat".into()));
        assert!(matches!(told.last(), Some(Passage::Words(_))), "{told:?}");
    }

    #[test]
    fn headings_that_ran_together_are_not_read() {
        assert!(is_told(
            "Homemade pierogi are tasty pockets of dough filled with cheese."
        ));
        assert!(is_told(
            "Zum Einrichten braucht man einen Schlüssel und ein Konto."
        ));
        let loud = "I Can’t Get Enough Of These Pierogi Because… What Are Pierogi? Ingredient \
                    Notes How to Make Pierogi Tips for The Best Pierogi How to Cook Pierogi.";
        assert!(!is_told(loud));
        assert!(!is_told(
            "Sign in Create an account Help and support Contact us About this site"
        ));
    }

    #[test]
    fn code_and_steps_stand_apart_again() {
        let code = Passage::of(
            "Center a div element using flexbox:.center { display: flex; align-items: center; }",
        );
        assert_eq!(
            code,
            [
                Passage::Words("Center a div element using flexbox:".into()),
                Passage::Code(".center {\n  display: flex;\n  align-items: center;\n}".into()),
            ]
        );
        let steps =
            Passage::of("Turn it off at the wall · Hold the button for a minute · Turn it on");
        assert!(matches!(&steps[..], [Passage::Points(all)] if all.len() == 3));
        for plain in [
            "A set {1, 2} of numbers",
            "4.5 · 12 · yes",
            "One { two: three four",
        ] {
            assert_eq!(Passage::of(plain), [Passage::Words(plain.into())]);
        }
    }

    #[test]
    fn it_begins_where_the_answer_is() {
        let long = "Nothing of this has to do with what was looked for, but it is here. ".repeat(9);
        let html = format!(
            "<html><head><title>A guide to boxes</title></head><body><article><h1>A guide to boxes</h1>\
             <p>{long}</p><h2>The middle</h2><p>To center a box within another box, first turn the \
             outer box into a flex container.</p><pre><code>.box {{\n  display: flex;\n}}</code></pre>\
             <p>{long}</p></article></body></html>"
        );
        let reading = reading(&html);
        let found = begins(
            &reading,
            Some("To center a box within another box, first turn"),
            &Seek::Words,
        );
        assert_eq!(found[0], Passage::Head("The middle".into()));
        assert!(matches!(&found[1], Passage::Words(w) if w.starts_with("To center a box")));
        assert_eq!(
            found[2],
            Passage::Code(".box {\n  display: flex;\n}".into())
        );
        let own = "A summary with quite other thoughts than any paragraph.";
        let first = begins(&reading, Some(own), &Seek::Words);
        assert_eq!(first[0], Passage::Words(own.into()));
        assert!(matches!(&first[1], Passage::Words(w) if w.starts_with("Nothing of this")));
    }

    #[test]
    fn it_does_not_set_in_amid_a_list() {
        let some = "Nothing of this is what one wants to know first, and it goes on for a while. ";
        let html = format!(
            "<html><head><title>Oak or ash</title></head><body><article><h1>Oak or ash</h1>\
             <p>{some}{some}</p><h2>1. Their weight</h2><p>{some}{some}</p>\
             <h2>5. How they burn</h2><p>Ash burns hot and fast, and oak burns slowly for a whole night.</p>\
             <h2>Key differences</h2><p>Oak is heavy and lasts outside. Ash bends and does not.</p>\
             <pre><code>saw --fine ash</code></pre><p>{some}{some}</p></article></body></html>"
        );
        let reading = reading(&html);
        let found = Some("Ash burns hot and fast, and oak burns slowly");
        let told = begins(&reading, found, &Seek::Words);
        assert_eq!(told[0], Passage::Head("Key differences".into()));
        let told = begins(&reading, None, &Seek::Code);
        assert_eq!(told[0], Passage::Head("Key differences".into()));
    }
}
