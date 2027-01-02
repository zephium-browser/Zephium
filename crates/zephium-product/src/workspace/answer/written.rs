//! The answer as the lead writes it: one page of Markdown from top to bottom,
//! with a few fenced blocks for what plain Markdown cannot say. Only its
//! structure is taken over. A citation has to name a page that was read, a
//! link an address that stood in one, and a number the page it is cited to.
use super::known::{figures, Figures, Place};
use super::*;
use pulldown_cmark::{
    CodeBlockKind, Event as Mark, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd,
};

/// A run of words in one style.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Span {
    Plain(String),
    Strong(String),
    Soft(String),
    Code(String),
    /// The number of a page that was read.
    Cite(Citation),
    /// A page, and the sentence on it that says so, in its own language.
    /// Empty where that is no sentence.
    Says {
        page: Citation,
        words: String,
    },
    Link {
        words: String,
        url: String,
    },
}

/// One line or paragraph.
pub type Words = Vec<Span>;

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub label: String,
    pub value: Words,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub cells: Vec<Words>,
    /// The page that speaks for the thing this row is about, or 0.
    pub source: Citation,
    /// The one the answer settles on.
    pub picked: bool,
}

/// Something that opens: a pull request, a message, an article.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub name: String,
    pub url: String,
    pub detail: Words,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bar {
    pub label: String,
    /// In millionths.
    pub value: i64,
    pub source: Citation,
    /// The one the answer is about.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub picked: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Points,
    Steps,
    Tasks,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case", deny_unknown_fields)]
pub enum Section {
    /// What the whole answer comes to.
    Title {
        text: String,
    },
    Heading {
        text: String,
    },
    // An older answer had a line of its own on why it changed its mind.
    #[serde(alias = "turned")]
    Text {
        words: Words,
    },
    List {
        style: Style,
        items: Vec<Words>,
    },
    Facts {
        items: Vec<Named>,
    },
    Grid {
        columns: Vec<String>,
        rows: Vec<Row>,
        /// The column the answer settles on, where the things stand across.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pick: Option<u8>,
        /// The pages of the things in the head, one for each column.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        heads: Vec<Citation>,
        /// They are told and not measured, a reason for and one against each,
        /// and this is true of all of them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        told: Option<Words>,
        /// It says what it is of before it is filled in: things to choose from.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        named: bool,
        /// Which of its values can be drawn, and by what.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        measures: Vec<Drawn>,
    },
    /// What it went by where nobody said it, each for the person to change.
    By {
        parts: Vec<String>,
    },
    Items {
        items: Vec<Item>,
    },
    /// What waits for the person, the most urgent first.
    Waits {
        items: Vec<Wait>,
    },
    /// Something made of parts that follow one another.
    Parts {
        parts: Vec<Chapter>,
    },
    /// Days one after the other, stop by stop.
    Days {
        days: Vec<Day>,
    },
    /// What it comes to in money, part by part.
    Costs {
        costs: Costs,
    },
    /// The pictures of pages that were read, side by side.
    Pictures {
        items: Vec<Fact>,
    },
    Video {
        url: String,
        title: String,
    },
    Chart {
        unit: String,
        points: Vec<Bar>,
        /// A course over time instead of amounts beside each other.
        course: bool,
    },
    Quote {
        text: String,
        source: Citation,
    },
    Code {
        language: String,
        text: String,
    },
    /// Words they keep and write on in: a script, a speech, an essay. Once all
    /// of it is there it is a note of theirs.
    Note {
        title: String,
        text: String,
    },
    /// What could be done next, in the person's own words.
    Next {
        items: Vec<String>,
    },
}

/// As much as is read aloud in half an hour.
const NOTE: usize = 28 * 1024;
const PIECES: usize = 48;
const WORDS: usize = 4096;

/// What an answer may point at.
pub(crate) struct Pages<'a> {
    pub(super) sources: &'a [Source],
    pub(super) request: std::borrow::Cow<'a, str>,
    figures: std::cell::OnceCell<Figures>,
    folded: std::cell::OnceCell<Vec<String>>,
    missing: std::cell::RefCell<Vec<String>>,
    empty: std::cell::RefCell<Vec<String>>,
    /// The person is about to see it, so no place in it stays empty.
    shows: bool,
}

/// What a form was given and does not rest on a page.
#[derive(Default)]
pub(crate) struct Left {
    /// Stays out of it, as nobody gave it.
    pub(crate) missing: Vec<String>,
    /// What was asked of one of several things and has no value.
    pub(crate) empty: Vec<String>,
}

/// Only its letters and figures, so that how something is set, spaced and
/// quoted makes no difference.
fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push(' ');
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !matches!(c, '\'' | '’' | '\u{ad}') && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

impl<'a> Pages<'a> {
    pub(crate) fn new(
        sources: &'a [Source],
        request: impl Into<std::borrow::Cow<'a, str>>,
    ) -> Self {
        Self {
            sources,
            request: request.into(),
            figures: Default::default(),
            folded: Default::default(),
            missing: Default::default(),
            empty: Default::default(),
            shows: false,
        }
    }

    /// The same for what the person is about to see.
    pub(crate) fn shown(self) -> Self {
        Self {
            shows: true,
            ..self
        }
    }

    pub(crate) fn left(self) -> Left {
        Left {
            missing: self.missing.into_inner(),
            empty: self.empty.into_inner(),
        }
    }

    /// Whether these are things that pages speak of or that one is to be
    /// chosen from, and not a plan or an idea in the form of a table.
    pub(super) fn speak_of(&self, rows: &[Row], heads: &[Citation], pick: Option<u8>) -> bool {
        let named = rows.iter().any(|r| r.source > 0) || heads.iter().any(|n| *n > 0);
        let picked = pick.is_some() || rows.iter().any(|r| r.picked);
        (named || picked) && self.sources.iter().any(|s| s.page.is_some())
    }

    /// Whether these words stand on a page, whole. What was left out of them
    /// is marked with dots.
    pub(super) fn says(&self, n: Citation, words: &str) -> bool {
        let all = self
            .folded
            .get_or_init(|| self.sources.iter().map(|s| folded(&s.text)).collect());
        let Some(text) = self
            .get(n)
            .and_then(|_| all.get(usize::from(n).wrapping_sub(1)))
        else {
            return false;
        };
        let words = words.replace("...", "…");
        let mut parts = words.split('…').map(folded).filter(|p| p.len() > 2);
        let mut from = 0;
        let long: usize = words
            .chars()
            .filter(|c| c.is_alphanumeric())
            .map(char::len_utf8)
            .sum();
        // A mark such as IPX8 is short and says one thing only.
        let mark = |of: fn(char) -> bool| words.contains(of);
        let mark = long > 3
            && mark(char::is_alphabetic)
            && mark(char::is_numeric)
            && !mark(char::is_whitespace);
        (mark || long >= 6)
            && parts.all(|part| match text[from..].find(&part) {
                // The space that ends one begins the next.
                Some(at) => {
                    from += at + part.len() - 1;
                    true
                }
                None => false,
            })
    }

    fn any(&self, holds: impl Fn(&str) -> bool) -> bool {
        self.folded
            .get_or_init(|| self.sources.iter().map(|s| folded(&s.text)).collect())
            .iter()
            .any(|text| holds(text))
    }

    /// Whether a page names this person or thing. A name is often the start
    /// of what someone is called there: Lena is lenaq.
    pub(super) fn knows(&self, name: &str) -> bool {
        let name = folded(name);
        name.len() > 3 && self.any(|text| text.contains(name.trim_end()))
    }

    /// Whether these words stand on a page, however few they are.
    pub(super) fn states(&self, words: &str) -> bool {
        let words = folded(words);
        words.len() > 3 && self.any(|text| text.contains(&words))
    }

    /// All figures on them, gathered when the first is looked for.
    pub(super) fn figures(&self) -> &Figures {
        self.figures
            .get_or_init(|| Figures::of(self.sources, &self.request))
    }

    pub(super) fn get(&self, n: Citation) -> Option<&Source> {
        self.sources
            .get(usize::from(n).wrapping_sub(1))
            .filter(|s| {
                s.page.is_some() || !matches!(s.kind, CardKind::Search(_) | CardKind::Answer(_))
            })
    }

    /// The page that was read at an address.
    pub(super) fn of(&self, address: &str) -> Option<Citation> {
        self.at(&url::Url::parse(address).ok()?)
    }

    /// The page at an address, when it was read.
    fn at(&self, url: &url::Url) -> Option<Citation> {
        self.sources
            .iter()
            .position(|s| {
                s.page.as_ref().is_some_and(|(address, _)| {
                    url::Url::parse(address).is_ok_and(|read| {
                        read.origin() == url.origin()
                            && crate::workspace::evidence::same_page(&read, url)
                    })
                })
            })
            .and_then(|i| Citation::try_from(i + 1).ok())
    }

    /// An address the person may be sent to: it stood in something that was
    /// read. One made up on the way could carry off what the run knows.
    fn known(&self, address: &str) -> Option<String> {
        if let Ok(n) = address.trim_start_matches('#').parse::<Citation>() {
            return Some(self.get(n)?.page.as_ref()?.0.clone());
        }
        let url = url::Url::parse(address).ok()?;
        if url.scheme() != "https" || !safe(address, 2048) {
            return None;
        }
        if let Some(n) = self.at(&url) {
            return Some(self.get(n)?.page.as_ref()?.0.clone());
        }
        let stands = |text: &str| {
            text.match_indices(address).any(|(at, _)| {
                text[at + address.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '|'))
            })
        };
        (self.sources.iter().any(|s| stands(&s.text)) || stands(&self.request))
            .then(|| address.to_owned())
    }

    /// The page that carries a sentence cited to `n`, or none. An amount of
    /// money that page does not state is looked for on others about the same
    /// thing: what stands on one about something else is another price.
    fn carries(&self, n: Citation, sentence: &str) -> Option<Citation> {
        let holds = |s: &Source| unsourced_amount(sentence, [s], &self.request).is_none();
        if self.get(n).is_some_and(holds) {
            return Some(n);
        }
        if self.is_answer(n) {
            return self.stated_on(sentence);
        }
        let named = |s: &Source| s.page.as_ref().map(|(_, title)| folded(title));
        let of = named(self.get(n)?)?;
        let same = |s: &Source| {
            let title = named(s).unwrap_or_default();
            let mut words = of.split(' ').filter(|w| w.len() > 3);
            words.any(|word| title.contains(&format!(" {word} ")))
        };
        (1..=self.sources.len())
            .filter_map(|i| Citation::try_from(i).ok())
            .find(|i| self.get(*i).is_some_and(|s| same(s) && holds(s)))
    }
}

/// The words of a line without their style, citations as `[n]`.
pub fn plainly(words: &[Span]) -> String {
    let mut out = String::new();
    for span in words {
        match span {
            Span::Plain(t) | Span::Strong(t) | Span::Soft(t) | Span::Code(t) => out.push_str(t),
            Span::Link { words, .. } => out.push_str(words),
            Span::Cite(n) | Span::Says { page: n, .. } => out.push_str(&format!(" [{n}]")),
        }
    }
    out.trim().to_owned()
}

/// The same without the citations, as a person would read it out.
pub fn spoken(words: &[Span]) -> String {
    words
        .iter()
        .map(|s| match s {
            Span::Plain(t) | Span::Strong(t) | Span::Soft(t) | Span::Code(t) => t.as_str(),
            Span::Link { words, .. } => words,
            Span::Cite(_) | Span::Says { .. } => "",
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(crate) fn cited(words: &[Span]) -> impl Iterator<Item = Citation> + '_ {
    words.iter().filter_map(Span::page)
}

impl Span {
    /// The page it names, where it is the mark of one.
    pub fn page(&self) -> Option<Citation> {
        match self {
            Self::Cite(n) | Self::Says { page: n, .. } => Some(*n),
            _ => None,
        }
    }
}

/// Builds one line. Text is kept until its style changes, so a citation
/// split over several events is still one.
#[derive(Default)]
struct Line {
    out: Words,
    text: String,
    strong: usize,
    soft: usize,
    link: Option<(String, usize)>,
}

/// The pages named in "2, 4" or "2–5".
fn numbers(inside: &str) -> Option<Vec<Citation>> {
    let one = |n: &str| n.trim().trim_start_matches('#').parse::<Citation>().ok();
    let mut out = Vec::new();
    for part in inside.split([',', ';']) {
        match part.split_once(['-', '–']) {
            Some((from, to)) => {
                let (from, to) = (one(from)?, one(to)?);
                if from == 0 || to < from || to - from > 8 {
                    return None;
                }
                out.extend(from..=to);
            }
            None => out.push(one(part)?),
        }
    }
    Some(out)
}

/// A page with the words on it, as in `3 "barely audible"`.
fn quoted(inside: &str) -> Option<(Citation, &str)> {
    let (n, words) = inside.trim().split_once(char::is_whitespace)?;
    let n = n.trim_start_matches('#').trim_end_matches([',', ':']);
    let marks = ['"', '“', '”', '„', '«', '»', '\'', '‘', '’', ' '];
    let said = words.trim();
    let whole = said.starts_with(marks);
    let words = said.trim_matches(marks);
    (whole && !words.is_empty()).then_some((n.parse().ok()?, words))
}

impl Line {
    fn flush(&mut self, pages: &Pages) {
        let text = std::mem::take(&mut self.text);
        let mut tail = text.as_str();
        while let Some(at) = tail.find('[') {
            // What a page says may hold a bracket of its own.
            let end = tail[at + 1..]
                .find("\"]")
                .filter(|_| quoted(&tail[at + 1..]).is_some())
                .map(|end| at + 2 + end);
            let end = end.or_else(|| tail[at + 1..].find(']').map(|end| at + 1 + end));
            let Some(end) = end else {
                break;
            };
            let (inside, rest) = (&tail[at + 1..end], &tail[end + 1..]);
            if let Some((n, words)) = quoted(inside) {
                self.push(&tail[..at]);
                self.says(n, words, pages);
                tail = rest;
                continue;
            }
            let numbers = numbers(inside);
            match numbers {
                Some(numbers) if !inside.trim().is_empty() => {
                    self.push(&tail[..at]);
                    for n in numbers {
                        self.cite(n, pages);
                    }
                    tail = rest;
                }
                _ => {
                    self.push(&tail[..at + 1]);
                    tail = &tail[at + 1..];
                }
            }
        }
        self.push(tail);
    }

    /// The page that says these words. When none does, the number stands for
    /// what it names, as without them.
    fn says(&mut self, n: Citation, words: &str, pages: &Pages) {
        let all = (1..=pages.sources.len()).filter_map(|n| Citation::try_from(n).ok());
        let Some(page) = std::iter::once(n)
            .chain(all)
            .find(|n| pages.says(*n, words))
        else {
            return self.cite(n, pages);
        };
        if let Some(Span::Plain(t) | Span::Strong(t)) = self.out.last_mut() {
            t.truncate(t.trim_end().len());
        }
        // A row or a menu proves a value too, and is no sentence to show.
        let text = pages.get(page).map_or("", |s| &s.text);
        let words = crate::workspace::model::quote::whole(words, text).unwrap_or_default();
        self.out.push(Span::Says { page, words });
    }

    fn cite(&mut self, n: Citation, pages: &Pages) {
        // Only what was said since the last page answers for this one.
        let from = self.out.iter().rposition(|s| s.page().is_some());
        let run = self.out.len() - from.map_or(0, |at| at + 1);
        let before = match run {
            0 => plainly(&self.out),
            run => plainly(&self.out[self.out.len() - run..]),
        };
        let sentence = before.rsplit(". ").next().unwrap_or(&before);
        let Some(n) = pages.carries(n, sentence) else {
            if let Some(Span::Plain(t) | Span::Strong(t)) = self.out.last_mut() {
                t.truncate(t.trim_end().len());
            }
            return;
        };
        if let Some(Span::Plain(t) | Span::Strong(t)) = self.out.last_mut() {
            t.truncate(t.trim_end().len());
        }
        let mut run = self.out.iter().rev().map_while(Span::page);
        if !run.any(|before| before == n) {
            self.out.push(Span::Cite(n));
        }
    }

    fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // The words of a link are its own, not the end of what stands before.
        let begins = matches!(&self.link, Some((_, from)) if *from == self.out.len());
        let same = match self.out.last_mut().filter(|_| !begins) {
            Some(Span::Strong(t)) if self.strong > 0 => Some(t),
            Some(Span::Soft(t)) if self.strong == 0 && self.soft > 0 => Some(t),
            Some(Span::Plain(t)) if self.strong == 0 && self.soft == 0 => Some(t),
            _ => None,
        };
        match same {
            Some(t) => t.push_str(text),
            None => self.out.push(if self.strong > 0 {
                Span::Strong(text.to_owned())
            } else if self.soft > 0 {
                Span::Soft(text.to_owned())
            } else {
                Span::Plain(text.to_owned())
            }),
        }
    }

    fn mark(&mut self, event: Mark, pages: &Pages) {
        match event {
            Mark::Text(t) => self.text.push_str(&t),
            Mark::SoftBreak | Mark::HardBreak => self.text.push(' '),
            Mark::Code(t) => {
                self.flush(pages);
                self.out.push(Span::Code(t.into_string()));
            }
            Mark::Start(Tag::Strong) => {
                self.flush(pages);
                self.strong += 1;
            }
            Mark::End(TagEnd::Strong) => {
                self.flush(pages);
                self.strong = self.strong.saturating_sub(1);
            }
            Mark::Start(Tag::Emphasis) => {
                self.flush(pages);
                self.soft += 1;
            }
            Mark::End(TagEnd::Emphasis) => {
                self.flush(pages);
                self.soft = self.soft.saturating_sub(1);
            }
            Mark::Start(Tag::Link {
                dest_url,
                link_type,
                ..
            }) => {
                self.flush(pages);
                // An address on its own reads as the site it is on.
                let url = if matches!(link_type, LinkType::Email) {
                    String::new()
                } else {
                    dest_url.into_string()
                };
                self.link = Some((url, self.out.len()));
            }
            Mark::End(TagEnd::Link) => {
                self.flush(pages);
                let Some((address, from)) = self.link.take() else {
                    return;
                };
                let words = spoken(&self.out[from.min(self.out.len())..]);
                let Some(url) = pages.known(&address) else {
                    return;
                };
                self.out.truncate(from);
                // "[4](address)" is the mark of page 4, written with its way.
                let mark = words.trim().trim_matches(['[', ']']);
                if !mark.is_empty() && mark.bytes().all(|b| b.is_ascii_digit()) {
                    if let Some(Span::Plain(t) | Span::Strong(t)) = self.out.last_mut() {
                        t.truncate(t.trim_end().len());
                    }
                    if let Some(page) = pages.of(&url) {
                        self.out.push(Span::Cite(page));
                        return;
                    }
                }
                let bare = words.contains("://") || words.is_empty();
                self.out.push(Span::Link {
                    words: if bare { site_of(&url) } else { words },
                    url,
                });
            }
            _ => {}
        }
    }

    fn end(&mut self, pages: &Pages) -> Words {
        self.flush(pages);
        let mut out = std::mem::take(self).out;
        if let Some(Span::Plain(t)) = out.first_mut() {
            *t = t.trim_start().to_owned();
        }
        if let Some(Span::Plain(t)) = out.last_mut() {
            t.truncate(t.trim_end().len());
        }
        out.retain(
            |s| !matches!(s, Span::Plain(t) | Span::Strong(t) | Span::Soft(t) if t.is_empty()),
        );
        out
    }
}

fn site_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| Some(u.host_str()?.trim_start_matches("www.").to_owned()))
        .unwrap_or_default()
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// One line on its own, as the fenced blocks hold them.
pub(super) fn line(text: &str, pages: &Pages) -> Words {
    let mut line = Line::default();
    for event in Parser::new_ext(text.trim(), options()) {
        line.mark(event, pages);
    }
    line.end(pages)
}

/// A label and what follows it. The first colon that is not inside a time or
/// an address parts them.
pub(super) fn named(text: &str) -> Option<(&str, &str)> {
    let at = text
        .match_indices(':')
        .find(|(at, _)| text[at + 1..].starts_with(char::is_whitespace))
        .map(|(at, _)| at)?;
    let (label, value) = (text[..at].trim(), text[at + 1..].trim());
    (!label.is_empty() && !value.is_empty()).then_some((label, value))
}

pub(super) fn unmarked(text: &str) -> &str {
    let text = text.trim();
    let mark = ["- ", "* ", "• "].iter().find_map(|m| text.strip_prefix(m));
    mark.unwrap_or(text).trim()
}

/// The number a page writes, in millionths.
fn number(text: &str) -> Option<i64> {
    let start = text.find(|c: char| c.is_ascii_digit() || matches!(c, '-' | '−'))?;
    let rest = &text[start..];
    let end = rest
        .char_indices()
        .find(|(i, c)| {
            !(c.is_ascii_digit() || matches!(c, '.' | ',') || *i == 0 && matches!(c, '-' | '−'))
        })
        .map_or(rest.len(), |(i, _)| i);
    let n = rest[..end].trim_end_matches(['.', ',']).replace('−', "-");
    let value = formula::amount(&n)?;
    i64::try_from(value).ok()
}

fn fenced(info: &str, body: &str, pages: &Pages) -> Vec<Part> {
    // The end of it is sometimes written on its last line.
    let body = body.trim_end();
    let body = body.strip_suffix("```").unwrap_or(body);
    let (kind, rest) = info
        .trim()
        .split_once(char::is_whitespace)
        .unwrap_or((info.trim(), ""));
    let kind = kind.trim_end_matches(':');
    let lines = || body.lines().map(unmarked).filter(|l| !l.is_empty());
    let piece = match kind.to_ascii_lowercase().as_str() {
        "facts" => {
            let items: Vec<_> = lines()
                .filter_map(|l| {
                    let (label, value) = named(l)?;
                    Some(Named {
                        label: spoken(&line(label, pages)),
                        value: line(value, pages),
                    })
                })
                .take(24)
                .collect();
            (!items.is_empty()).then_some(Section::Facts { items })
        }
        "chart" | "line" => {
            let points: Vec<_> = lines()
                .filter_map(|l| {
                    let (label, value) = named(l)?;
                    let mut value = line(value, pages);
                    let place = pages.place(&value, 0);
                    // A share is measured against the whole.
                    let whole = rest.contains('%') && spoken(&value) == "100";
                    if !whole && !fill(&mut value, place, pages) {
                        return None;
                    }
                    let label = line(label, pages);
                    Some(Bar {
                        picked: label.iter().any(|s| matches!(s, Span::Strong(_))),
                        label: spoken(&label),
                        value: number(&spoken(&value))?,
                        source: cited(&value).next().unwrap_or(0),
                    })
                })
                .take(48)
                .collect();
            (points.len() > 1).then(|| Section::Chart {
                unit: truncate(rest.trim(), 40).0,
                points,
                course: kind.eq_ignore_ascii_case("line"),
            })
        }
        "next" => {
            let items: Vec<_> = lines()
                .map(|l| spoken(&line(l, pages)))
                .filter(|l| safe(l, 160))
                .take(4)
                .collect();
            (!items.is_empty()).then_some(Section::Next { items })
        }
        "waits" => {
            let (items, loose) = waits::read(body, pages);
            if items.is_empty() {
                return read(body, pages);
            }
            let mut parts = vec![Part::Written {
                section: Section::Waits { items },
            }];
            let words = line(&loose.join(" "), pages);
            if !words.is_empty() {
                let section = Section::Text { words };
                parts.push(Part::Written { section });
            }
            return parts;
        }
        "days" => {
            let days = days::read(body, pages);
            if days.is_empty() {
                return read(body, pages);
            }
            Some(Section::Days { days })
        }
        "parts" => {
            let parts = parts::read(body, pages);
            if parts.is_empty() {
                return read(body, pages);
            }
            Some(Section::Parts { parts })
        }
        "each" => match each::read(rest, body, pages) {
            Some(each) => Some(each),
            None => return read(body, pages),
        },
        "note" => {
            let text = unpaged(body);
            (!text.trim().is_empty()).then(|| Section::Note {
                title: truncate(&spoken(&line(rest, pages)), 160).0,
                text: whole(text.trim(), NOTE).to_owned(),
            })
        }
        "costs" => match Costs::read(rest, body, pages) {
            Some(costs) => Some(Section::Costs { costs }),
            None => return fenced("facts", body, pages),
        },
        "message" => return message(body),
        "day" => return day(rest, body, pages),
        "diagram" => return diagram(rest, body),
        _ => {
            let text = body.trim_end().to_owned();
            (!text.trim().is_empty()).then(|| Section::Code {
                language: truncate(kind, 24).0,
                text: truncate(&text, 12 * 1024).0,
            })
        }
    };
    piece
        .map(|section| Part::Written { section })
        .into_iter()
        .collect()
}

/// Words without the marks of pages in them, which nobody reads aloud.
fn unpaged(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(at) = rest.find('[') {
        let (before, after) = rest.split_at(at);
        let mark = after.find(']').map(|end| &after[1..end]);
        let is_page = |mark: &str| {
            let number = mark.split_whitespace().next().unwrap_or_default();
            number.trim_matches(',').parse::<Citation>().is_ok()
        };
        match mark.filter(|mark| is_page(mark)) {
            Some(mark) => {
                out.push_str(before.trim_end_matches(' '));
                rest = &after[mark.len() + 2..];
            }
            None => {
                out.push_str(before);
                out.push('[');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn message(body: &str) -> Vec<Part> {
    let (mut to, mut subject) = (String::new(), String::new());
    let mut rest = body.trim_start();
    for _ in 0..2 {
        let (first, after) = rest.split_once('\n').unwrap_or((rest, ""));
        let Some((label, value)) = named(first) else {
            break;
        };
        match label.to_lowercase().as_str() {
            "to" => to = truncate(value, 256).0,
            "subject" => subject = truncate(value, 256).0,
            _ => break,
        }
        rest = after;
    }
    let body = rest.trim();
    if body.is_empty() {
        return vec![];
    }
    vec![Part::MessageDraft {
        to,
        subject,
        body: truncate(body, 8192).0,
        source: 0,
    }]
}

/// A day with hours. One that overlaps itself is shown as it was written.
fn day(date: &str, body: &str, pages: &Pages) -> Vec<Part> {
    let mut events = vec![];
    let mut words = vec![];
    for l in body.lines().map(unmarked).filter(|l| !l.is_empty()) {
        words.push(line(l, pages));
        let Some((hours, title)) = l.split_once(char::is_whitespace) else {
            continue;
        };
        let Some((start, end)) = hours.split_once(['-', '–']) else {
            continue;
        };
        let title = line(title, pages);
        events.push(Appointment {
            start: start.trim().to_owned(),
            end: end.trim().to_owned(),
            source: cited(&title).next().unwrap_or(0),
            title: truncate(&spoken(&title), 250).0,
        });
    }
    let whole = events.len() == words.len() && !events.is_empty();
    let day = Part::DayPlan {
        date: date.trim().to_owned(),
        events,
    };
    let ctx = Context {
        request: &pages.request,
        sources: pages.sources,
        controls: BTreeMap::new(),
        left: 0,
    };
    if whole && ctx.world(&day).is_ok() {
        return vec![day];
    }
    take_why();
    if words.is_empty() {
        return vec![];
    }
    vec![Part::Written {
        section: Section::List {
            style: Style::Points,
            items: words,
        },
    }]
}

/// Whether one can follow the arrows over all of it. Pieces that lie apart
/// tell nobody how something works.
fn hangs_together(nodes: &[Node], edges: &[Edge]) -> bool {
    let mut reached: Vec<&str> = nodes.first().map(|n| &*n.id).into_iter().collect();
    let mut at = 0;
    while let Some(id) = reached.get(at).copied() {
        at += 1;
        for edge in edges {
            let other = match id {
                id if id == edge.from => &*edge.to,
                id if id == edge.to => &*edge.from,
                _ => continue,
            };
            if !reached.contains(&other) {
                reached.push(other);
            }
        }
    }
    reached.len() == nodes.len()
}

/// `One -> Another: what goes between them`, a line for each arrow.
fn diagram(title: &str, body: &str) -> Vec<Part> {
    let mut nodes: Vec<Node> = vec![];
    let mut edges = vec![];
    let mut node = |name: &str| {
        let marks = ['"', '“', '”', '`'];
        let name = name.trim();
        // A name in quotes as a whole needs none in a box of its own.
        let inside = name
            .strip_prefix(marks)
            .and_then(|n| n.strip_suffix(marks))
            .filter(|n| !n.contains(marks));
        let name = inside.unwrap_or(name);
        let label = truncate(name.trim(), 48).0;
        match nodes.iter().find(|n| n.label == label) {
            Some(n) => n.id.clone(),
            None => {
                let id = format!("n{}", nodes.len() + 1);
                nodes.push(Node {
                    id: id.clone(),
                    label,
                    note: String::new(),
                    source: None,
                });
                id
            }
        }
    };
    for l in body.lines().map(unmarked) {
        // One line may lead on over several, and the last says what passes.
        let l = l.replace("-->", "->").replace('→', "->");
        let stops: Vec<&str> = l.split("->").collect();
        for (i, pair) in stops.windows(2).enumerate() {
            let last = i + 2 == stops.len();
            let (to, label) = named(pair[1])
                .filter(|_| last)
                .unwrap_or((pair[1].trim(), ""));
            let bare = |name: &str| !name.contains(char::is_alphanumeric);
            if bare(pair[0]) || bare(to) {
                continue;
            }
            let (from, to) = (node(pair[0]), node(to));
            if from != to {
                edges.push(Edge {
                    from,
                    to,
                    label: truncate(label, 48).0,
                });
            }
        }
    }
    edges.truncate(32);
    if !(2..=16).contains(&nodes.len()) || !hangs_together(&nodes, &edges) {
        return vec![];
    }
    vec![Part::Diagram {
        title: truncate(title.trim(), 80).0,
        nodes,
        edges,
    }]
}

/// Whether a line fits and every number in it names a page.
pub(super) fn holds_line(w: &Words, pages: &Pages) -> bool {
    !w.is_empty()
        && w.len() <= 128
        && safe(&plainly(w), WORDS)
        && cited(w).all(|n| pages.get(n).is_some())
}

/// A list whose every line starts with a link is a list of things to open.
fn openable(items: &[Words]) -> Option<Vec<Item>> {
    items
        .iter()
        .map(|item| {
            let (first, rest) = item.split_first()?;
            let Span::Link { words, url } = first else {
                return None;
            };
            let mut detail = rest.to_vec();
            if let Some(Span::Plain(t)) = detail.first_mut() {
                *t = t
                    .trim_start_matches([' ', ':', ',', '-', '–', '—', '·'])
                    .to_owned();
            }
            detail.retain(|s| !matches!(s, Span::Plain(t) if t.is_empty()));
            Some(Item {
                name: words.clone(),
                url: url.clone(),
                detail,
            })
        })
        .collect()
}

#[derive(Default)]
struct Page {
    parts: Vec<Part>,
    line: Line,
    items: Vec<Words>,
    tasks: bool,
    lists: Vec<bool>,
    /// The things its table is of, said before the first of them.
    names: Vec<String>,
    columns: Vec<String>,
    heads: Vec<Citation>,
    across: Option<u8>,
    cells: Vec<Words>,
    rows: Vec<Row>,
    quote: bool,
    fence: Option<(String, String)>,
    picture: Option<(String, String)>,
}

impl Page {
    fn piece(&mut self, section: Section) {
        // Pictures written one after another stand side by side.
        if let (
            Section::Pictures { items },
            Some(Part::Written {
                section: Section::Pictures { items: before },
            }),
        ) = (&section, self.parts.last_mut())
        {
            before.extend(items.iter().cloned());
            before.truncate(6);
            return;
        }
        self.parts.push(Part::Written { section });
    }

    fn paragraph(&mut self, pages: &Pages) {
        let words = self.line.end(pages);
        if words.is_empty() {
            return;
        }
        if let Some(parts) = by::read(&words) {
            if !parts.is_empty() {
                self.piece(Section::By { parts });
            }
            return;
        }
        if self.quote {
            let source = cited(&words).next().unwrap_or(0);
            let text = spoken(&words)
                .trim_matches(['"', '“', '”', '„', '«', '»'])
                .to_owned();
            // Only what a page really says stands as its words.
            if pages
                .get(source)
                .is_some_and(|s| contains_value(&s.text, &text))
            {
                self.piece(Section::Quote { text, source });
                return;
            }
        }
        self.piece(Section::Text { words });
    }

    fn row(&mut self, pages: &Pages) {
        let mut cells = std::mem::take(&mut self.cells);
        cells.truncate(self.columns.len());
        cells.resize(self.columns.len(), vec![]);
        let Some(first) = cells.first_mut() else {
            return;
        };
        // A name that leads to a page speaks for that page.
        let leads = first.iter().find_map(|s| match s {
            Span::Link { url, .. } => pages.of(url),
            _ => None,
        });
        let source = cited(first).next().or(leads).unwrap_or(0);
        let picked = is_bold(first);
        first.retain(|s| s.page().is_none());
        if picked {
            for s in first.iter_mut() {
                if let Span::Strong(t) = s {
                    *s = Span::Plain(std::mem::take(t));
                }
            }
        }
        self.rows.push(Row {
            cells,
            source,
            picked,
        });
    }

    fn mark(&mut self, event: Mark, pages: &Pages) {
        if let Some((_, body)) = &mut self.fence {
            match event {
                Mark::Text(t) => body.push_str(&t),
                Mark::End(TagEnd::CodeBlock) => {
                    let (info, body) = self.fence.take().unwrap_or_default();
                    self.parts.extend(fenced(&info, &body, pages));
                }
                _ => {}
            }
            return;
        }
        if let Some((_, alt)) = &mut self.picture {
            match event {
                Mark::Text(t) | Mark::Code(t) => alt.push_str(&t),
                Mark::End(TagEnd::Image) => {
                    let (address, alt) = self.picture.take().unwrap_or_default();
                    self.pictured(&address, alt, pages);
                }
                _ => {}
            }
            return;
        }
        match event {
            Mark::Start(Tag::CodeBlock(kind)) => {
                self.paragraph(pages);
                let info = match kind {
                    CodeBlockKind::Fenced(info) => info.into_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.fence = Some((info, String::new()));
            }
            Mark::Start(Tag::Image { dest_url, .. }) => {
                self.line.flush(pages);
                self.picture = Some((dest_url.into_string(), String::new()));
            }
            Mark::Start(Tag::BlockQuote(_)) => self.quote = true,
            Mark::End(TagEnd::BlockQuote(_)) => {
                self.paragraph(pages);
                self.quote = false;
            }
            Mark::Start(Tag::List(first)) => {
                // Words above a list inside an item belong to that item.
                if !self.lists.is_empty() {
                    self.item(pages);
                }
                self.lists.push(first.is_some());
            }
            Mark::TaskListMarker(_) => self.tasks = true,
            Mark::End(TagEnd::Item) => self.item(pages),
            Mark::End(TagEnd::List(_)) => {
                let steps = self.lists.pop().unwrap_or(false);
                if self.lists.is_empty() {
                    let items = std::mem::take(&mut self.items);
                    let style = if std::mem::take(&mut self.tasks) {
                        Style::Tasks
                    } else if steps {
                        Style::Steps
                    } else {
                        Style::Points
                    };
                    if let Some(items) = openable(&items).filter(|_| style == Style::Points) {
                        self.piece(Section::Items { items });
                    } else if !items.is_empty() {
                        self.piece(Section::List { style, items });
                    }
                }
            }
            Mark::End(TagEnd::Heading(level)) => {
                let text = spoken(&self.line.end(pages));
                if text.is_empty() {
                } else if level == HeadingLevel::H1 && self.parts.is_empty() {
                    self.piece(Section::Title { text });
                } else {
                    self.piece(Section::Heading { text });
                }
            }
            Mark::End(TagEnd::Paragraph) => {
                if self.lists.is_empty() {
                    self.paragraph(pages);
                } else {
                    self.line.text.push(' ');
                }
            }
            Mark::End(TagEnd::TableCell) => {
                let words = self.line.end(pages);
                self.cells.push(words);
            }
            Mark::End(TagEnd::TableHead) => {
                let heads = std::mem::take(&mut self.cells);
                let mut picks = heads.iter().enumerate().skip(1).filter(|(_, c)| is_bold(c));
                self.across = match (picks.next(), picks.next()) {
                    (Some((i, _)), None) => u8::try_from(i).ok(),
                    _ => None,
                };
                self.names = heads.first().map(|c| names(&spoken(c))).unwrap_or_default();
                let named = !self.names.is_empty();
                let own = |(i, c): (usize, &Words)| match named && i == 0 {
                    true => 0,
                    false => cited(c).next().unwrap_or(0),
                };
                self.heads = heads.iter().enumerate().map(own).take(8).collect();
                if self.heads.iter().all(|n| *n == 0) {
                    self.heads.clear();
                }
                self.columns = heads
                    .iter()
                    .map(|c| truncate(&spoken(c), 64).0)
                    .take(8)
                    .collect();
                if named && let Some(first) = self.columns.first_mut() {
                    first.clear();
                }
            }
            Mark::End(TagEnd::TableRow) => self.row(pages),
            Mark::End(TagEnd::Table) => {
                let mut rows = std::mem::take(&mut self.rows);
                let mut columns = std::mem::take(&mut self.columns);
                let heads = std::mem::take(&mut self.heads);
                let names = std::mem::take(&mut self.names);
                rows = in_order(rows, &names);
                let pick = self
                    .across
                    .take()
                    .filter(|i| usize::from(*i) < columns.len());
                rows.truncate(40);
                // Bold in every row is a habit, not a choice.
                if rows.iter().filter(|r| r.picked).count() > 1 {
                    rows.iter_mut().for_each(|r| r.picked = false);
                }
                let across = pick.is_some() || !heads.is_empty();
                let measures = measures::taken(&mut columns, &mut rows, across);
                if !rows.is_empty() {
                    self.piece(Section::Grid {
                        columns,
                        rows,
                        pick,
                        heads,
                        told: None,
                        named: !names.is_empty(),
                        measures,
                    });
                }
            }
            other => self.line.mark(other, pages),
        }
    }

    fn item(&mut self, pages: &Pages) {
        let words = self.line.end(pages);
        if !words.is_empty() && self.items.len() < 64 {
            self.items.push(words);
        }
    }

    fn pictured(&mut self, address: &str, alt: String, pages: &Pages) {
        let source = address
            .trim_start_matches('#')
            .parse::<Citation>()
            .ok()
            .or_else(|| pages.at(&url::Url::parse(address).ok()?));
        let alt = truncate(alt.trim(), 200).0;
        let shown = |n: &Citation| pages.get(*n).is_some_and(Source::pictured);
        if let Some(source) = source.filter(shown) {
            self.piece(Section::Pictures {
                items: vec![Fact { source, text: alt }],
            });
            return;
        }
        let Some(url) = pages.known(address) else {
            return;
        };
        if film(&url) {
            self.piece(Section::Video { url, title: alt });
        }
    }
}

/// An address whose page is a film.
fn film(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    let host = url.host_str().unwrap_or("").trim_start_matches("www.");
    match host {
        "youtube.com" | "m.youtube.com" => {
            url.path() == "/watch" && url.query_pairs().any(|(k, _)| k == "v")
        }
        "youtu.be" | "vimeo.com" => url.path().len() > 1,
        _ => false,
    }
}

/// What an answer is made of, as it is written.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Title,
    Words,
    /// Things held against each other, on the way, due or to be shown. All of
    /// it is known once it is whole.
    Form,
    /// A text of theirs, which is read while it is being written.
    Text,
    Other,
}

struct Group {
    kind: Kind,
    from: usize,
    to: usize,
    /// Nothing more of it comes.
    whole: bool,
}

/// The forms whose every value is a page's.
const FORMS: [&str; 6] = ["parts", "days", "costs", "facts", "waits", "each"];

/// Whether this lays out what is on sale, on the way, due or to be shown.
pub(crate) fn composes(words: &str) -> bool {
    words.lines().any(|line| {
        let name = line.strip_prefix("```").unwrap_or_default();
        let name = name.split_whitespace().next().unwrap_or_default();
        line.starts_with('|') || FORMS.contains(&name)
    })
}

fn groups(words: &str) -> Vec<Group> {
    let mut out: Vec<Group> = vec![];
    let mut fence = false;
    let mut at = 0;
    for line in words.split_inclusive('\n') {
        let from = at;
        at += line.len();
        let (text, ended) = (line.trim(), line.ends_with('\n'));
        if fence {
            let Some(last) = out.last_mut() else {
                continue;
            };
            let closes = text == "```";
            if last.kind != Kind::Text || closes || text.is_empty() && ended {
                last.to = at;
            }
            if closes {
                (last.whole, fence) = (true, false);
            }
            continue;
        }
        let kind = match text {
            "" => {
                if let Some(last) = out.last_mut().filter(|_| ended) {
                    last.whole = true;
                }
                continue;
            }
            _ if by::is_sign(text) => Kind::Other,
            _ if text.starts_with("# ") => Kind::Title,
            _ if text.starts_with('|') => Kind::Form,
            _ if text.starts_with("```") => {
                fence = true;
                match text[3..].split_whitespace().next() {
                    Some("note") => Kind::Text,
                    _ => Kind::Form,
                }
            }
            _ if text.starts_with(['#', '-', '*', '>', '!'])
                || text.starts_with(|c: char| c.is_ascii_digit())
                    && text.contains(". ")
                    && text.split(". ").next().is_some_and(|n| n.len() < 3) =>
            {
                match text.starts_with("**") {
                    true => Kind::Words,
                    false => Kind::Other,
                }
            }
            _ => Kind::Words,
        };
        let same = |last: &&mut Group| {
            let runs = matches!(kind, Kind::Words | Kind::Form) && last.kind == kind;
            !fence && !last.whole && (runs || kind == Kind::Words && last.kind == Kind::Other)
        };
        if let Some(last) = out.last_mut().filter(same) {
            last.to = at;
            continue;
        }
        if let Some(last) = out.last_mut() {
            last.whole = true;
        }
        out.push(Group {
            kind,
            from,
            to: if kind == Kind::Text { from } else { at },
            whole: ended && (kind == Kind::Title || by::is_sign(text)),
        });
    }
    out
}

/// How much of what is being written can stand for good: the first line with
/// the words under it and the form that carries it, and once those stand,
/// each further thing when it is whole.
pub(crate) fn firm(words: &str, stands: bool) -> usize {
    /// So much without a first line is the answer itself, and no word on the
    /// way to one.
    const TOLD: usize = 240;
    let all = groups(words);
    let (open, whole) = match all.split_last() {
        Some((last, before)) if !last.whole => (Some(last), before),
        _ => (None, &all[..]),
    };
    let form = |g: &Group| g.kind == Kind::Form;
    let text = open.filter(|g| g.kind == Kind::Text && g.to > g.from);
    let is = |g: &&Group, form: &str| words[g.from..].starts_with(form);
    // What it costs stands under the days, so it waits for them.
    let costs = whole.iter().find(|g| is(g, "```costs"));
    let costs = costs.filter(|_| !whole.iter().any(|g| is(&g, "```days")));
    let end = text.or(whole.last()).map_or(0, |g| g.to);
    let end = costs.map_or(end, |g| end.min(g.from));
    if stands {
        return end;
    }
    let Some(title) = whole.iter().position(|g| g.kind == Kind::Title) else {
        let told = end > TOLD || text.is_some();
        return if told && !all.iter().any(form) {
            end
        } else {
            0
        };
    };
    let under = &whole[title + 1..];
    let carried = whole.iter().any(form);
    let next = open.is_some_and(|g| !form(g)) || carried;
    let ready = !open.is_some_and(form) && !under.is_empty() && next;
    if ready {
        end
    } else {
        0
    }
}

/// The page with its first line and the words under it on top, where it was
/// written with the form they rest on ahead of them.
pub(crate) fn arranged(words: &str) -> std::borrow::Cow<'_, str> {
    let all = groups(words);
    let title = all.iter().position(|g| g.kind == Kind::Title);
    let Some(title) = title.filter(|at| all[..*at].iter().any(|g| g.kind == Kind::Form)) else {
        return words.into();
    };
    // Only what stands right under it: what follows would push the form down.
    let under = all.get(title + 1).is_some_and(|g| g.kind == Kind::Words);
    let last = title + usize::from(under);
    let order = (title..=last).chain(0..title).chain(last + 1..all.len());
    let text = |i: usize| {
        let to = if all[i].whole { all[i].to } else { words.len() };
        words[all[i].from..to].trim_end()
    };
    let mut out = order.map(text).collect::<Vec<_>>().join("\n\n");
    out.push('\n');
    out.into()
}

/// What is being written, for whoever is told it in a talk: its words as they
/// are, without the marks of pages. It ends where the first form begins.
pub(crate) fn told(words: &str) -> String {
    let form = |line: &str| line.starts_with(['|', '!', '`']) || by::is_sign(line);
    let mut out = String::new();
    for line in words.split_inclusive('\n') {
        if form(line.trim_start()) {
            break;
        }
        let mut rest = line;
        while let Some(at) = rest.find('[') {
            let (before, mark) = rest.split_at(at);
            let page = mark[1..].starts_with(|c: char| c.is_ascii_digit());
            let Some(end) = mark.find(']') else {
                // Whether it is a mark shows with what comes next.
                out.push_str(before.trim_end());
                return out;
            };
            match page {
                true => out.push_str(before.trim_end_matches(' ')),
                false => out.push_str(&rest[..at + end + 1]),
            }
            rest = &mark[end + 1..];
        }
        out.push_str(rest);
    }
    out.truncate(out.floor_char_boundary(8192));
    out
}

/// The line being written, as far as it reads as words. A table, a block or
/// a picture shows once it is whole.
pub(crate) fn growing(words: &str, pages: &Pages) -> String {
    let text = words.trim_start();
    if text.starts_with(['|', '`', '!']) || text.contains("```") {
        return String::new();
    }
    let mut text = text.trim_start_matches(['#', '>', ' ']);
    if let Some(at) = text.rfind('[').filter(|at| !text[*at..].contains(']')) {
        text = &text[..at];
    }
    let mut line = Line::default();
    for event in Parser::new_ext(text, options()) {
        match event {
            Mark::Text(_) | Mark::Code(_) | Mark::SoftBreak | Mark::HardBreak => {
                line.mark(event, pages)
            }
            Mark::End(TagEnd::Item | TagEnd::Paragraph) => line.text.push(' '),
            _ => {}
        }
    }
    let mut said = spoken(&line.end(pages)).replace(['*', '`'], "");
    if said.len() > 2000 {
        said.truncate(said.floor_char_boundary(2000));
    }
    said
}

/// As much of the words as fits, never half a line.
pub(crate) fn whole(words: &str, limit: usize) -> &str {
    if words.len() <= limit {
        return words;
    }
    let cut = &words[..words.floor_char_boundary(limit)];
    &cut[..cut.rfind('\n').unwrap_or(cut.len())]
}

/// A pipe inside code parts no columns.
fn guarded(words: &str) -> std::borrow::Cow<'_, str> {
    if !words
        .lines()
        .any(|l| l.trim_start().starts_with('|') && l.contains('`'))
    {
        return words.into();
    }
    let mut out = String::with_capacity(words.len() + 8);
    for line in words.split_inclusive('\n') {
        let table = line.trim_start().starts_with('|');
        let mut code = false;
        let mut last = ' ';
        for c in line.chars() {
            if c == '`' {
                code = !code;
            }
            if table && code && c == '|' && last != '\\' {
                out.push('\\');
            }
            out.push(c);
            last = c;
        }
    }
    out.into()
}

pub(crate) fn read(words: &str, pages: &Pages) -> Vec<Part> {
    let words = by::apart(words);
    let words = guarded(&words);
    let mut page = Page::default();
    for event in Parser::new_ext(&words, options()) {
        page.mark(event, pages);
        if page.parts.len() >= PIECES {
            break;
        }
    }
    // A line that was cut off still counts.
    page.paragraph(pages);
    let mut parts: Vec<_> = page
        .parts
        .into_iter()
        .filter_map(|part| match part {
            Part::Written { section } => grounded(section, pages)
                .filter(|s| s.holds(pages))
                .map(|section| Part::Written { section }),
            part => Some(part),
        })
        .collect();
    parts.truncate(PIECES);
    by::once(&mut parts);
    parts
}

/// A value nobody gave leaves its place empty, and a form without any goes.
fn grounded(mut section: Section, pages: &Pages) -> Option<Section> {
    match &mut section {
        Section::Facts { items } => {
            items.retain_mut(|f| {
                let place = pages.place(&f.value, 0);
                fill(&mut f.value, place, pages)
            });
            (!items.is_empty()).then_some(section)
        }
        Section::Grid {
            columns,
            rows,
            heads,
            pick,
            told: of_all,
            measures,
            ..
        } => {
            measures.retain(|m| measures::given(&m.by, pages));
            if columns.len() < 2 {
                return Some(section);
            }
            let places = pages.places(columns, rows, heads);
            let proves = of_all.is_none() && pages.speak_of(rows, heads, *pick);
            let across = pick.is_some() || !heads.is_empty();
            let mut told = vec![false; columns.len()];
            for (row, places) in rows.iter_mut().zip(places) {
                let name = spoken(&row.cells[0]);
                for (i, place) in (1..).zip(places) {
                    let said = spoken(&row.cells[i]);
                    if place == Place::Empty && (proves || of_all.is_some()) {
                        let said = match said.is_empty() {
                            true => String::new(),
                            false => format!(" (you wrote {said})"),
                        };
                        let line = match across {
                            true => format!("{}: {name}{said}", columns[i]),
                            false => format!("{name}: {}{said}", columns[i]),
                        };
                        pages.empty.borrow_mut().push(line);
                    }
                    told[i] |= fill(&mut row.cells[i], place, pages);
                }
            }
            if !told.contains(&true) {
                return None;
            }
            if pages.shows && of_all.is_none() {
                lone(&mut told, rows, across);
            }
            // What was asked of every thing and answered for none goes. A
            // thing stays, also when nothing is known of it.
            if pick.is_some() || !heads.is_empty() {
                rows.retain(|r| r.cells[1..].iter().any(is_said));
            } else {
                // What speaks for a thing and what against keep their places.
                let keeps = |(i, told): (usize, &bool)| i == 0 || *told || of_all.is_some();
                let mut kept = told.iter().enumerate().map(keeps);
                columns.retain(|_| kept.next().unwrap_or(true));
                for row in rows.iter_mut() {
                    let mut kept = told.iter().enumerate().map(keeps);
                    row.cells.retain(|_| kept.next().unwrap_or(true));
                }
                // A line that is no thing says nothing without its value, and
                // a sum nothing of its parts.
                let before = rows.len();
                let thing = |r: &Row| r.picked || r.source > 0;
                rows.retain(|r| thing(r) || r.cells[1..].iter().any(|c| !c.is_empty()));
                if rows.is_empty() || rows.len() == 1 && before > 1 && rows[0].source == 0 {
                    return None;
                }
            }
            if pages.shows && of_all.is_none() {
                closed(columns, rows, across, proves);
            }
            Some(section)
        }
        _ => Some(section),
    }
}

/// Leaves no place empty before the person sees it. What most of them have no
/// value for goes, and so does a thing that nothing is known of. A place that
/// is left says that nobody states it, and in a table of their own a dash.
fn closed(columns: &mut Vec<String>, rows: &mut Vec<Row>, across: bool, proves: bool) {
    let half = |held: usize, all: usize| held * 2 >= all;
    let held = |r: &Row| r.cells[1..].iter().filter(|c| is_said(c)).count();
    if !proves {
    } else if across {
        if rows.iter().any(|r| half(held(r), r.cells.len() - 1)) {
            rows.retain(|r| half(held(r), r.cells.len() - 1));
        }
    } else {
        let known = rows.iter().filter(|r| r.picked || held(r) > 0).count();
        if known > 1 {
            rows.retain(|r| r.picked || held(r) > 0);
        }
        let keeps: Vec<bool> = (0..columns.len())
            .map(|i| {
                let held = rows.iter().filter(|r| is_said(&r.cells[i])).count();
                i == 0 || half(held, rows.len())
            })
            .collect();
        if keeps[1..].contains(&true) {
            let mut kept = keeps.iter();
            columns.retain(|_| kept.next() == Some(&true));
            for row in rows.iter_mut() {
                let mut kept = keeps.iter();
                row.cells.retain(|_| kept.next() == Some(&true));
            }
        }
    }
    let none = if proves { measures::UNSAID } else { "–" };
    let cells = rows.iter_mut().flat_map(|r| r.cells.iter_mut().skip(1));
    for cell in cells.filter(|c| c.is_empty()) {
        *cell = vec![Span::Plain(none.into())];
    }
}

/// The things a head or a fence names, parted by semicolons. A single name is
/// no list of them.
pub(super) fn names(words: &str) -> Vec<String> {
    let name = |part: &str| {
        let part = part.split('[').next().unwrap_or_default();
        part.trim().trim_matches(['*', '`']).trim().to_owned()
    };
    let names: Vec<String> = words.split(';').map(name).collect();
    let all = (2..=MOST).contains(&names.len()) && names.iter().all(|n| safe(n, 96));
    if all {
        names
    } else {
        vec![]
    }
}

/// Things that are held against each other are no more than these.
const MOST: usize = 12;

/// Each in the place its name has.
pub(super) fn in_order(rows: Vec<Row>, names: &[String]) -> Vec<Row> {
    if names.is_empty() {
        return rows;
    }
    let same = |row: &Row, name: &str| {
        folded(&row.cells.first().map(|c| spoken(c)).unwrap_or_default()) == folded(name)
    };
    let mut places: Vec<Option<Row>> = names.iter().map(|_| None).collect();
    let mut other = vec![];
    for row in rows {
        let at = names.iter().position(|name| same(&row, name));
        match at.filter(|at| places[*at].is_none()) {
            Some(at) => places[at] = Some(row),
            None => other.push(row),
        }
    }
    // One that is called a little differently is the next that is missing.
    let mut other = other.into_iter();
    for place in places.iter_mut().filter(|p| p.is_none()) {
        *place = other.next();
    }
    places.into_iter().flatten().chain(other).collect()
}

/// What only one of three things or more has an answer for sets none of them
/// against another. It goes, as long as something else does.
fn lone(told: &mut [bool], rows: &mut Vec<Row>, abreast: bool) {
    let holds = is_said;
    if abreast {
        let compares = |r: &Row| r.cells[1..].iter().filter(|c| holds(c)).count() > 1;
        if told.len() > 3 && rows.iter().any(compares) {
            rows.retain(compares);
        }
        return;
    }
    let compares = |i: usize| rows.iter().filter(|r| holds(&r.cells[i])).count() > 1;
    let kept: Vec<bool> = (0..told.len()).map(compares).collect();
    if rows.len() > 2 && rows.iter().any(|r| r.picked) && kept[1..].contains(&true) {
        told.copy_from_slice(&kept);
    }
}

/// Whether a cell has a value, and not only that nobody measured one.
fn is_said(words: &Words) -> bool {
    !words.is_empty() && !measures::is_open(&spoken(words))
}

/// Puts what was found in its place, and says whether anything was.
fn fill(words: &mut Words, place: Place, pages: &Pages) -> bool {
    if place == Place::Empty && !words.is_empty() {
        pages.missing.borrow_mut().push(plainly(words));
    }
    *words = match place {
        Place::Known(known) => known.words().to_vec(),
        Place::Said(words) => words,
        Place::Open | Place::Unsaid => vec![Span::Plain(spoken(words))],
        Place::Empty => vec![],
    };
    is_said(words)
}

impl Section {
    /// Whether every line fits and every number names a page.
    fn holds(&self, pages: &Pages) -> bool {
        let line = |w: &Words| holds_line(w, pages);
        let local = |n: Citation| n == 0 || pages.get(n).is_some();
        match self {
            Self::Title { text } | Self::Heading { text } => safe(text, 240),
            Self::Text { words } => line(words),
            Self::By { parts } => by::holds(parts),
            Self::List { items, .. } => (1..=64).contains(&items.len()) && items.iter().all(line),
            Self::Facts { items } => {
                (1..=24).contains(&items.len())
                    && items.iter().all(|f| safe(&f.label, 96) && line(&f.value))
            }
            Self::Grid {
                columns,
                rows,
                pick,
                heads,
                told,
                ..
            } => {
                let heads = heads.is_empty() || heads.len() == columns.len();
                heads
                    && told.as_ref().is_none_or(|w| w.is_empty() || line(w))
                    && (1..=8).contains(&columns.len())
                    && pick.is_none_or(|i| (1..columns.len()).contains(&usize::from(i)))
                    && columns.iter().all(|c| maybe(c, 64))
                    && (1..=40).contains(&rows.len())
                    && rows.iter().all(|r| {
                        local(r.source)
                            && r.cells.len() == columns.len()
                            && r.cells.iter().all(|c| c.is_empty() || line(c))
                    })
            }
            Self::Items { items } => {
                (1..=64).contains(&items.len())
                    && items.iter().all(|i| {
                        safe(&i.name, 512)
                            && valid_url(&i.url)
                            && (i.detail.is_empty() || line(&i.detail))
                    })
            }
            Self::Waits { items } => waits::hold(items, pages),
            Self::Days { days } => days::hold(days, pages),
            Self::Parts { parts } => parts::hold(parts, pages),
            Self::Costs { costs } => costs.hold(pages),
            Self::Pictures { items } => {
                (1..=6).contains(&items.len())
                    && items
                        .iter()
                        .all(|p| maybe(&p.text, 256) && pages.get(p.source).is_some())
            }
            Self::Video { url, title } => valid_url(url) && maybe(title, 256),
            Self::Chart { unit, points, .. } => {
                maybe(unit, 48)
                    && (2..=48).contains(&points.len())
                    && points.iter().all(|p| safe(&p.label, 96) && local(p.source))
            }
            Self::Quote { text, source } => safe(text, 2048) && pages.get(*source).is_some(),
            Self::Code { language, text } => maybe(language, 24) && safe(text, 16 * 1024),
            Self::Note { title, text } => maybe(title, 640) && safe(text, NOTE),
            Self::Next { items } => {
                (1..=4).contains(&items.len()) && items.iter().all(|i| safe(i, 200))
            }
        }
    }

    pub(super) fn check(&self, sources: &[Source], request: &str) -> Result<()> {
        require(self.holds(&Pages::new(sources, request)))
    }

    /// The piece as plain lines, for the next question and for reading out.
    pub(super) fn plain(&self) -> String {
        let lines = |items: &[Words]| items.iter().map(|w| plainly(w)).collect::<Vec<_>>();
        match self {
            Self::Title { text } | Self::Heading { text } => text.clone(),
            Self::Text { words } => plainly(words),
            Self::By { parts } => format!("Went by: {}", parts.join("; ")),
            Self::List { items, .. } => lines(items).join("\n"),
            Self::Facts { items } => items
                .iter()
                .map(|f| format!("{}: {}", f.label, plainly(&f.value)))
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Grid {
                rows,
                told: Some(all),
                ..
            } => {
                let one = |r: &Row| {
                    let [name, good, bad] = [0, 1, 2].map(|i| r.cells.get(i).map(|c| plainly(c)));
                    let of = |says: &str, words: Option<String>| {
                        let words = words.filter(|w| !w.is_empty());
                        words.map(|w| format!("\n{says}: {w}")).unwrap_or_default()
                    };
                    let picked = if r.picked { " (recommended)" } else { "" };
                    let name = name.unwrap_or_default();
                    format!("{name}{picked}{}{}", of("For", good), of("Against", bad))
                };
                let all = (!all.is_empty()).then(|| format!("All of them: {}", plainly(all)));
                let lines = rows.iter().map(one).chain(all);
                lines.collect::<Vec<_>>().join("\n")
            }
            Self::Grid {
                columns,
                rows,
                pick,
                ..
            } => std::iter::once(columns.join(" | "))
                .chain(rows.iter().map(|r| {
                    let mut row = lines(&r.cells).join(" | ");
                    if r.source > 0 {
                        row.push_str(&format!(" [{}]", r.source));
                    }
                    if r.picked {
                        row.push_str(" (recommended)");
                    }
                    row
                }))
                .chain(
                    pick.and_then(|i| columns.get(usize::from(i)))
                        .map(|name| format!("Recommended: {name}")),
                )
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Items { items } => items
                .iter()
                .map(|i| format!("{} {} {}", i.name, i.url, plainly(&i.detail)))
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Waits { items } => {
                let lines: Vec<_> = items.iter().map(Wait::plain).collect();
                lines.join("\n")
            }
            Self::Days { days } => {
                let lines: Vec<_> = days.iter().map(Day::plain).collect();
                lines.join("\n")
            }
            Self::Parts { parts } => {
                let lines: Vec<_> = parts.iter().map(Chapter::plain).collect();
                lines.join("\n")
            }
            Self::Costs { costs } => costs.plain(),
            Self::Pictures { items } => items
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Video { url, title } => format!("{title} {url}"),
            Self::Chart { unit, points, .. } => points
                .iter()
                .map(|p| {
                    let n = formula::exact(i128::from(p.value)).unwrap_or_default();
                    format!("{}: {n} {unit}", p.label)
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Quote { text, source } => format!("“{text}” [{source}]"),
            Self::Code { text, .. } => text.clone(),
            Self::Note { title, text } => format!("{title}\n{text}"),
            Self::Next { .. } => String::new(),
        }
    }
}

/// Figures that no page and not the person gave, each with the words around
/// it, for a second look. A sum worked out on the way is among them.
pub(crate) fn doubtful(words: &str, pages: &Pages) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    // What could be done next says nothing about the world yet.
    let mut within = "";
    let lines = words.lines().filter(|l| {
        let fence = l.trim_start().strip_prefix("```");
        if let Some(kind) = fence {
            within = kind.split_whitespace().next().unwrap_or_default();
        }
        // What is set aside is a plan and no page has to know of it.
        // What was worked out from another money has that beside it.
        let own = |l: &str| !l.contains('[') || days::other_money(l, "").is_some();
        let aside = within == "costs" && own(l);
        let code = l.trim_start().starts_with("code:");
        fence.is_none() && within != "next" && !aside && !code
    });
    for sentence in lines.flat_map(|l| l.split('|')).flat_map(|l| l.split(". ")) {
        if out.len() >= 12 {
            break;
        }
        let bare = sentence.trim().trim_matches(['*', '`', '-', ' ']);
        let words: Vec<&str> = bare.split_whitespace().collect();
        for (i, word) in words.iter().enumerate() {
            if word.contains(['[', ']', '(', '#', ':', '/']) {
                continue;
            }
            // "100 thousand" says its figure in two words.
            let two = words.get(i + 1).map(|next| format!("{word} {next}"));
            let own = figures(word).len();
            let said = figures(two.as_deref().unwrap_or(word));
            if !said.iter().take(own).all(|n| pages.figures().given(n)) {
                out.push(truncate(bare, 160).0);
                break;
            }
        }
    }
    out
}

/// A name set in bold, whatever pages stand behind it.
pub(super) fn is_bold(name: &[Span]) -> bool {
    name.iter().any(|s| matches!(s, Span::Strong(_)))
        && (name.iter()).all(|s| matches!(s, Span::Strong(_)) || s.page().is_some())
}

#[cfg(test)]
pub(super) mod tests {
    #[test]
    fn what_is_told_has_no_marks_and_stops_at_a_form() {
        let told = super::told;
        assert_eq!(told("The body has"), "The body has");
        assert_eq!(told("It costs 5 USD [2"), "It costs 5 USD");
        let marked = "# The Bose\nIt is softer [3 \"With glasses it seals.\"]. More";
        assert_eq!(told(marked), "# The Bose\nIt is softer. More");
        assert_eq!(
            told("See [the maker](https://a.example)."),
            "See [the maker](https://a.example)."
        );
        assert_eq!(told("Three:\n\n| A | B |\n"), "Three:\n\n");
        assert_eq!(told("| A | B |\n|---|---|\n"), "");
    }

    use super::*;

    pub(in crate::workspace::answer) fn page(url: &str, text: &str, picture: bool) -> Source {
        Source {
            card: CardId::generate(),
            changed: 1,
            kind: CardKind::Page(zephium_core::ids::ItemId::generate()),
            detail: None,
            text: text.into(),
            page: Some((url.into(), "Page".into())),
            read_ms: None,
            dated: None,
            picture: picture.then(|| "https://example.org/a.jpg".into()),
            shown: vec![],
            entered: false,
            extraction: WorkArtifactId::generate(),
        }
    }

    fn pieces(words: &str, sources: &[Source]) -> Vec<Section> {
        read(words, &Pages::new(sources, ""))
            .into_iter()
            .filter_map(|p| match p {
                Part::Written { section } => Some(section),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_answer_is_read_from_top_to_bottom() {
        let sources = [
            page(
                "https://shop.example/sony",
                "The WH-1000XM6 costs $449.99 and weighs 254 g",
                true,
            ),
            page(
                "https://bose.example/ultra",
                "QuietComfort Ultra, $449.00",
                true,
            ),
        ];
        let got = pieces(
            "# Take the Sony\n\nIt **folds** and keeps `ANC` on [1].\n\n| Two that fit | Price |\n|---|---|\n| **Sony WH-1000XM6** [1] | $449.99 |\n| Bose Ultra [2] | $449.00 |\n\n![The Sony](1)\n![The Bose](2)\n\n```facts\nWeight: 254 g [1]\n```\n\n```next\nPut it in my basket\n```",
            &sources,
        );
        assert_eq!(
            got[0],
            Section::Title {
                text: "Take the Sony".into()
            }
        );
        assert!(
            matches!(&got[1], Section::Text { words } if words.contains(&Span::Strong("folds".into()))
            && words.contains(&Span::Code("ANC".into())) && words.contains(&Span::Cite(1)))
        );
        let Section::Grid { rows, .. } = &got[2] else {
            panic!("{got:?}")
        };
        assert_eq!((rows[0].source, rows[0].picked), (1, true));
        assert_eq!((rows[1].source, rows[1].picked), (2, false));
        assert!(matches!(&got[3], Section::Pictures { items } if items.len() == 2));
        assert!(matches!(&got[4], Section::Facts { items } if items[0].label == "Weight"));
        assert!(matches!(&got[5], Section::Next { items } if items.len() == 1));
    }

    /// A shop writes its price in more than one way, and the lowest price of
    /// something else is no source for it.
    #[test]
    fn a_price_keeps_the_page_it_was_read_on() {
        let titled = |title: &str, text: &str| {
            let mut page = page("https://shop.example/", text, false);
            page.page.as_mut().expect("a page").1 = title.into();
            page
        };
        let price = "{\"box\":[{\"displayPrice\":\"1\u{a0}299,00 zł\",\"priceAmount\":1299.00}]}";
        let sources = [
            titled(
                "Sony WH-1000XM6",
                "Cena: 1 247,00 zł. Lowest: 1 299,00 zł, 999 zł.",
            ),
            titled("Bose QuietComfort Ultra", price),
            titled(
                "Bose QuietComfort Ultra, offers",
                "Best offers\n1 699,00zł\nBlack",
            ),
        ];
        let page = |words: &str| match &pieces(words, &sources)[0] {
            Section::Text { words } => words.iter().find_map(Span::page),
            other => panic!("{other:?}"),
        };
        assert_eq!(page("Bose is 1 299,00 zł [2]."), Some(2));
        assert_eq!(page("Bose is 1 699 zł [3]."), Some(3));
        assert_eq!(page("Bose is 1 699 zł [2]."), Some(3), "of the same thing");
        assert_eq!(page("Bose is 999 zł [2]."), None);
    }

    #[test]
    fn the_column_in_bold_is_the_choice() {
        let grid = |heads: &str| {
            let words = format!("{heads}\n|---|---|---|\n| Zoom | near | far |");
            match pieces(&words, &[]).remove(0) {
                Section::Grid { columns, pick, .. } => (columns.join(","), pick),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(grid("| What | **A** | B |"), ("What,A,B".into(), Some(1)));
        assert_eq!(grid("| What | **A** | **B** |").1, None);
        assert_eq!(grid("| **What** | A | B |").1, None);
    }

    #[test]
    fn what_one_is_picked_by_is_shown_on_a_page_and_asked_of_more_than_one() {
        let sources = [page(
            "https://a.example/",
            "The sea is 19 °C. Trains run to the beach.",
            false,
        )];
        let words = "| | **Here** | There | Beyond |\n|---|---|---|---|\n| Sea | 19 °C [1] | 19 °C [1] | |\n| Way | By train [1 \"Trains run to the beach\"] | | |\n| Why | It feels right | Pick it for walks | |";
        let labels = |pages: Pages| {
            let parts = read(words, &pages);
            let rows = parts.into_iter().find_map(|p| match p {
                Part::Written {
                    section: Section::Grid { rows, .. },
                } => Some(rows),
                _ => None,
            });
            let rows = rows.expect("a table");
            rows.iter().map(|r| spoken(&r.cells[0])).collect::<Vec<_>>()
        };
        // Before anyone sees it, it may still get its page.
        assert_eq!(labels(Pages::new(&sources, "")), ["Sea", "Way", "Why"]);
        assert_eq!(labels(Pages::new(&sources, "").shown()), ["Sea", "Why"]);
    }

    /// Reads answers that were written for recorded pages, so that they can
    /// be drawn: `asked.txt`, `page.md` and `pages.json` of every directory
    /// in `ZEPHIUM_ANSWERS`, and `said.txt` where they said more on the way,
    /// become its `answer.json`, after what `tools.json`
    /// holds, where there is one. How it comes, piece by piece, becomes its
    /// `steps.json`.
    #[test]
    #[ignore = "prepares recorded answers for pictures"]
    fn recorded() {
        let dir = std::env::var("ZEPHIUM_ANSWERS").expect("a directory");
        for entry in std::fs::read_dir(dir).expect("answers") {
            let at = entry.expect("an answer").path();
            let file = |name: &str| std::fs::read_to_string(at.join(name));
            let (Ok(words), Ok(request)) = (file("page.md"), file("asked.txt")) else {
                continue;
            };
            let said = file("said.txt").unwrap_or_default();
            let request = format!("{request}\n{said}");
            let sources: Vec<Source> =
                serde_json::from_str(&file("pages.json").expect("pages")).expect("sources");
            let words = arranged(&words);
            let pages = Pages::new(&sources, &request).shown();
            let parts = read(&words, &pages);
            println!("{}: {} parts", at.display(), parts.len());
            for line in doubtful(&words, &pages) {
                println!("  no page says: {line}");
            }
            let left = pages.left();
            for line in &left.missing {
                println!("  stays empty: {line}");
            }
            let tools = file("tools.json").unwrap_or_else(|_| "[]".into());
            let mut blocks: Vec<Block> = serde_json::from_str(&tools).expect("blocks");
            blocks.extend((100..).zip(parts).map(|(id, part)| Block { id, part }));
            let answer = serde_json::to_string(&blocks).expect("json");
            std::fs::write(at.join("answer.json"), answer).expect("written");
            let steps = serde_json::to_string(&steps(&words, &sources, &request)).expect("json");
            std::fs::write(at.join("steps.json"), steps).expect("written");
        }
    }

    /// Every state of an answer that is seen while it is written.
    fn steps(words: &str, sources: &[Source], request: &str) -> Vec<Vec<Block>> {
        let mut answer = Answer::default();
        let (mut steps, mut stood) = (vec![], 0);
        let ends = words.match_indices('\n').map(|(at, _)| at + 1);
        for end in ends.chain([words.len()]) {
            let firm = firm(&words[..end], stood > 0);
            if firm > stood {
                stood = firm;
                let pages = Pages::new(sources, request).shown();
                let said = read(&arranged(&words[..firm]), &pages);
                answer.write(said).expect("a step");
                steps.push(answer.blocks().to_vec());
            }
        }
        steps
    }

    #[test]
    fn costs_wait_for_the_days_they_stand_under() {
        let words = "# Go\n\nTwo days.\n\n```costs €900\nRoom: €240\n```\n\n```days\nFriday: \nMorning: walk\n```\n\nBook soon.\n";
        let costs = words.find("```costs").unwrap();
        let days = words.find("```\n\nBook").unwrap() + 4;
        assert_eq!(firm(&words[..days - 6], true), costs);
        assert_eq!(firm(&words[..days], true), days);
    }

    #[test]
    fn what_stands_while_it_is_written_is_whole_and_only_grows() {
        let words = "# Take the first\n\nIt boils fast [1].\n\n| | Price |\n|---|---|\n| **One** [1] | $19.50 [1] |\n| Two [2] | $29.50 [2] |\n\nMeasure your shelf.\n\n```next\nPut it in my basket\n```\n";
        let sources = [
            page("https://a.example/one", "Kettle One costs $19.50.", false),
            page("https://b.example/two", "Kettle Two costs $29.50.", false),
        ];
        // The form may be written ahead of the first line it carries.
        let (title, rest) = words.split_at(words.find('|').unwrap());
        let table = &rest[..rest.find("\n\n").unwrap()];
        let ahead = format!("{table}\n\n{title}{}", &rest[table.len() + 2..]);
        for words in [words, &ahead] {
            let steps = steps(words, &sources, "");
            assert!(steps.len() > 2, "{words}");
            // From the first moment on there is the whole table under it.
            let Part::Written {
                section: Section::Grid { rows, .. },
            } = &steps[0][2].part
            else {
                panic!("no table")
            };
            assert_eq!(rows.len(), 2);
            for two in steps.windows(2) {
                assert!(two[1].starts_with(&two[0]));
            }
        }
    }

    #[test]
    fn a_link_leads_only_where_a_page_led() {
        let sources = [page(
            "https://github.com/notifications",
            "Fix the split view https://github.com/acme/app/pull/448 review requested",
            false,
        )];
        let list = pieces(
            "- [Fix the split view](https://github.com/acme/app/pull/448): wants your review",
            &sources,
        );
        assert!(
            matches!(&list[0], Section::Items { items } if items[0].url.ends_with("/pull/448")
                && plainly(&items[0].detail) == "wants your review")
        );
        // Its words stay its own after others, and a page's number with its
        // address is the mark of that page.
        let within = pieces(
            "Look at [the review](https://github.com/acme/app/pull/448) in [1](https://github.com/notifications).",
            &sources,
        );
        let Section::Text { words } = &within[0] else {
            panic!()
        };
        assert_eq!(spoken(words), "Look at the review in.");
        assert_eq!(cited(words).collect::<Vec<_>>(), [1]);
        // An address nobody showed the run could carry off what it read.
        let made_up = pieces(
            "See [the list](https://evil.example/?q=split-view) and [more](https://github.com/acme/app/pull/4).",
            &sources,
        );
        assert!(
            matches!(&made_up[0], Section::Text { words } if !words.iter().any(|s| matches!(s, Span::Link { .. }))),
            "{made_up:?}"
        );
    }

    #[test]
    fn a_price_is_cited_only_to_a_page_that_states_it() {
        let sources = [
            page("https://a.example/", "The card costs $829.99 today", false),
            page("https://b.example/", "A review without prices", false),
        ];
        let got = pieces(
            "It costs $829.99 [2]. It is quiet [2]. It costs $700.00 [1].",
            &sources,
        );
        let Section::Text { words } = &got[0] else {
            panic!()
        };
        assert_eq!(cited(words).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn a_line_without_its_value_goes_and_a_thing_stays() {
        let costs = "| For both | Limit |\n|---|---|\n| Flights | €300 |\n| Room | €250 |\n| **Total** | €900 |";
        let pages = Pages::new(&[], "a weekend for 900 euros");
        assert!(read(costs, &pages).is_empty());
        let given = Pages::new(&[], "flights 300, room 250, 900 in all");
        assert_eq!(read(costs, &given).len(), 1);
    }

    #[test]
    fn what_was_written_a_little_off_is_read_as_meant() {
        assert_eq!(numbers("2–5, #7"), Some(vec![2, 3, 4, 5, 7]));
        assert_eq!(numbers("2026-12"), None);
        assert_eq!(numbers("5-2"), None);
        let day = "```day 2026-12-22\n09:00-10:00 Write```";
        let parts = read(day, &Pages::new(&[], "a day"));
        let drawn = "```diagram: What it means\n\"it\" -> glass -> Meaning of \"it\": adds up\n  ^      |\n```";
        let parts_of = read(drawn, &Pages::new(&[], "a drawing"));
        let Some(Part::Diagram { nodes, edges, .. }) = parts_of.first() else {
            panic!()
        };
        let names: Vec<_> = nodes.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(names, ["it", "glass", "Meaning of \"it\""]);
        assert_eq!(edges[1].label, "adds up");
        let Some(Part::DayPlan { events, .. }) = parts.first() else {
            panic!("no day");
        };
        assert_eq!(events[0].title, "Write");
    }

    #[test]
    fn half_an_answer_shows_only_what_is_finished() {
        let words = "# Take it\n\nBecause it lasts.\n\n```facts\nWeight: 2";
        assert_eq!(firm(words, false), 0);
        assert_eq!(firm("Only one line", false), 0);
        // A text stands by itself, and the next piece once it is whole.
        let words = "# Take it\n\nBecause it lasts.\n\nIt is light too";
        let first = "# Take it\n\nBecause it lasts.\n\n".len();
        assert_eq!(
            words[..firm(words, false)].trim_end(),
            words[..first].trim_end()
        );
        assert_eq!(firm(words, true), firm(words, false));
        assert!(firm(&format!("{words}.\n\n"), true) > words.len());
    }

    #[test]
    fn code_keeps_its_pipes_and_a_quote_its_exact_words() {
        let sources = [page("https://a.example/", "She said it folds flat.", false)];
        let got = pieces(
            "| Form | Means |\n|---|---|\n| `|x| x + 1` | a closure |\n",
            &sources,
        );
        assert!(
            matches!(&got[0], Section::Grid { rows, .. } if rows[0].cells[0] == [Span::Code("|x| x + 1".into())])
        );
        let got = pieces("> it folds flat [1]\n\n> it is the best [1]", &sources);
        assert!(matches!(&got[0], Section::Quote { source: 1, .. }));
        assert!(matches!(&got[1], Section::Text { .. }));
    }

    #[test]
    fn a_day_and_a_message_become_what_they_are() {
        let all = read(
            "```day 2026-12-22\n09:00-10:30 Write the plan\n10:30–11:00 Walk\n```\n\n```message\nTo: Anna\nSubject: Friday\n\nHello Anna,\ncan we move it?\n```\n\n```diagram How it works\nPage -> Engine: asks\nEngine -> Page: draws\n```",
            &Pages::new(&[], ""),
        );
        assert!(
            matches!(&all[0], Part::DayPlan { events, .. } if events.len() == 2 && events[1].start == "10:30")
        );
        assert!(
            matches!(&all[1], Part::MessageDraft { to, body, .. } if to == "Anna" && body.starts_with("Hello"))
        );
        assert!(
            matches!(&all[2], Part::Diagram { nodes, edges, .. } if nodes.len() == 2 && edges.len() == 2)
        );
    }

    #[test]
    fn a_chart_of_the_persons_own_numbers_needs_no_page() {
        let words = "```line MB\nSpoczynek: 214\nPrzesuwanie: 306\nPo chwili: 228\nPotem: 190\n```";
        let got = read(
            words,
            &Pages::new(&[], "idle 214, karty 306, po chwili 228"),
        );
        let [Part::Written {
            section:
                Section::Chart {
                    unit,
                    points,
                    course: true,
                },
        }] = got.as_slice()
        else {
            panic!("no course")
        };
        // The last one nobody gave.
        assert_eq!(
            (unit.as_str(), points.len(), points[1].value),
            ("MB", 3, 306_000_000)
        );
    }

    #[test]
    fn a_figure_nobody_gave_is_looked_at_again() {
        let sources = [page(
            "https://a.example/",
            "It weighs 254 g and costs $449",
            false,
        )];
        let pages = Pages::new(&sources, "under 500");
        assert!(doubtful("It weighs 254 g [1]. Under 500 it is the one of 3.", &pages).is_empty());
        assert_eq!(doubtful("It weighs 264 g [1].", &pages).len(), 1);
        let sources = [page(
            "https://a.example/",
            "160,000 km for $1,829.99",
            false,
        )];
        let pages = Pages::new(&sources, "");
        assert!(doubtful("Nach 160.000 km, 1.829,99 $ oder rund 1.830 $.", &pages).is_empty());
        assert_eq!(doubtful("Nach 160.500 km.", &pages).len(), 1);
    }
}
