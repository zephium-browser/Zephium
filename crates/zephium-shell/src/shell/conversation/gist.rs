//! What an answer comes to where it is said and not laid out: the few words
//! that lead, the things it is about, and the pages it rests on.

use std::sync::Arc;

use gpui::{RenderImage, SharedString};
use zephium_host::cards::runs::{self, spoken, Activity, Place, Section, Span, Stands};

use super::dialogue::Did;
use crate::media;
use crate::model::CardId;
use crate::shell::answer::{self, AnswerView, Cite};

/// Words that lead are no longer than this. One sentence alone may be longer.
const LEADS: usize = 48;
const ALL: usize = 56;
/// A figure that is itself the answer.
const FIGURE: usize = 14;
/// More things than these stand as rows.
pub(super) const ABREAST: usize = 4;
const VALUE: usize = 12;
const FIGURES: usize = 2;
const ROWS: usize = 3;
/// So many pages are named, and the others counted.
pub(super) const NAMED: usize = 3;
const QUOTE: usize = 26;

/// What stands large at the beginning of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Begins {
    /// Not known before more of it is there.
    Unknown,
    /// All of it is said the same.
    Even,
    /// So many letters lead.
    Leads(usize),
    /// It is said in a long sentence. What was marked in it leads, from this
    /// letter on and so many, and the sentence stays whole.
    Marked(usize, usize),
}

impl Begins {
    pub fn leads(self) -> bool {
        matches!(self, Self::Leads(_) | Self::Marked(..))
    }
}

/// How a part that comes first begins, `over` once nothing is added to it.
pub(super) fn begins(section: &Section, over: bool) -> Begins {
    let words = match section {
        Section::Title { text } => return Begins::Leads(text.chars().count()),
        Section::Text { words } => words,
        _ => return Begins::Even,
    };
    let all = letters(words);
    let count = all.chars().count();
    let mut said = all.chars().enumerate().peekable();
    let mut end = None;
    while let Some((n, c)) = said.next() {
        let next = said.peek().map(|(_, c)| *c);
        let ends = matches!(c, '.' | '!' | '?') && next.is_some_and(char::is_whitespace);
        // A number of a list, or a letter of a name, ends nothing.
        if ends && n > 1 || c == '\n' && n > 0 {
            end = Some(if c == '\n' { n } else { n + 1 });
            break;
        }
    }
    let more = end.is_some_and(|end| all.chars().skip(end).any(|c| !c.is_whitespace()));
    match end.filter(|_| more) {
        Some(n) if n <= LEADS => Begins::Leads(n),
        Some(end) => marked(words, end),
        None if !over && count <= ALL => Begins::Unknown,
        None if count <= ALL && !all.trim_end().ends_with(':') => Begins::Leads(count),
        None => marked(words, count),
    }
}

/// The words that were made to stand out before this letter.
fn marked(words: &[Span], end: usize) -> Begins {
    let mut from = 0;
    for span in words {
        let long = letters(std::slice::from_ref(span)).chars().count();
        if from + long > end {
            break;
        }
        if matches!(span, Span::Strong(_)) && (2..=LEADS).contains(&long) {
            return Begins::Marked(from, long);
        }
        from += long;
    }
    Begins::Even
}

/// Whether these words are a figure, and nothing else has to be said.
pub(super) fn is_figure(words: &str) -> bool {
    let words = words.trim_end_matches('.');
    words.chars().count() <= FIGURE
        && words.chars().any(|c| c.is_ascii_digit())
        && words.split_whitespace().count() <= 3
}

fn letters(words: &[Span]) -> String {
    let one = |span: &Span| match span {
        Span::Plain(s) | Span::Strong(s) | Span::Soft(s) | Span::Code(s) => s.clone(),
        Span::Link { words, .. } => words.clone(),
        Span::Cite(_) | Span::Says { .. } => String::new(),
    };
    words.iter().map(one).collect()
}

/// The words that lead, as far as they are there.
pub(super) fn lead(section: &Section, begins: Begins) -> String {
    let (from, many) = match begins {
        Begins::Leads(many) => (0, many),
        Begins::Marked(from, many) => (from, many),
        _ => return String::new(),
    };
    match section {
        Section::Title { text } => text.clone(),
        Section::Text { words } => {
            let words = letters(words);
            let mut words = words.chars().skip(from).take(many);
            let first = words.next().into_iter().flat_map(char::to_uppercase);
            first.chain(words).collect()
        }
        _ => String::new(),
    }
}

/// What follows on them.
pub(super) fn rest(section: &Section, begins: Begins) -> Option<Section> {
    let many = match begins {
        Begins::Leads(many) => many,
        _ => return Some(section.clone()),
    };
    let Section::Text { words } = section else {
        return None;
    };
    let mut skip = many;
    let mut out: Vec<Span> = vec![];
    for span in words {
        let long = letters(std::slice::from_ref(span)).chars().count();
        if skip >= long {
            skip -= long;
            // The page behind what leads is named below.
            if long > 0 || out.is_empty() {
                continue;
            }
        }
        let cut = |s: &str| s.chars().skip(skip).collect::<String>();
        out.push(match span {
            Span::Plain(s) => Span::Plain(cut(s)),
            Span::Strong(s) => Span::Strong(cut(s)),
            Span::Soft(s) => Span::Soft(cut(s)),
            Span::Code(s) => Span::Code(cut(s)),
            other => other.clone(),
        });
        skip = 0;
        if out.len() == 1
            && let Some(Span::Plain(s)) = out.first_mut()
        {
            *s = s.trim_start().to_owned();
            if s.is_empty() {
                out.clear();
            }
        }
    }
    (!letters(&out).trim().is_empty()).then_some(Section::Text { words: out })
}

/// One of the things it is about.
#[derive(Clone)]
pub(super) struct Thing {
    pub name: SharedString,
    pub url: Option<SharedString>,
    /// That page is about this thing alone, so its picture is this thing's.
    pub own: bool,
    pub card: Option<CardId>,
    pub site: SharedString,
    /// What the page looks like that is open here.
    pub picture: Option<Arc<RenderImage>>,
    /// Its price and the like, in one line.
    pub figures: SharedString,
}

#[derive(Clone, Default)]
pub(super) struct Things {
    pub all: Vec<Thing>,
    pub pick: Option<usize>,
    /// What else is known of each: a name, and one value for each of them.
    pub rows: Vec<(SharedString, Vec<SharedString>)>,
}

fn value(place: &Place) -> Option<String> {
    let words = match place {
        Place::Known(known) => spoken(known.words()),
        Place::Said(words) => spoken(words),
        Place::Open | Place::Unsaid | Place::Empty => return None,
    };
    (!words.trim().is_empty()).then(|| words.trim().to_owned())
}

fn figure(words: &str) -> bool {
    words.chars().count() <= VALUE && words.chars().any(|c| c.is_ascii_digit())
}

/// The things an answer lets one choose between.
pub(super) fn things(view: &AnswerView) -> Option<Things> {
    let layout = view.stands.as_deref()?;
    let Stands::Choice { things, pick, .. } = &layout.stands else {
        return None;
    };
    if things.len() < 2 {
        return None;
    }
    let mut used: Vec<String> = vec![];
    let all: Vec<Thing> = things.iter().map(|t| of(view, t, &mut used)).collect();
    let mut labels: Vec<&String> = vec![];
    for (label, _) in things.iter().flat_map(|t| &t.places) {
        if !labels.contains(&label) && !used.contains(label) {
            labels.push(label);
        }
    }
    let rows = labels.into_iter().filter_map(|label| {
        let of = |t: &runs::Thing| {
            let place = t.places.iter().find(|(l, _)| l == label);
            place.and_then(|(_, place)| value(place))
        };
        let values: Vec<Option<String>> = things.iter().map(of).collect();
        (values.iter().flatten().count() > 1).then(|| {
            let shown = |v: Option<String>| v.unwrap_or_else(|| "–".into()).into();
            (
                label.clone().into(),
                values.into_iter().map(shown).collect::<Vec<_>>(),
            )
        })
    });
    let rows = rows.take(ROWS).collect();
    let head = layout.head.as_deref().unwrap_or_default();
    let pick = pick.or_else(|| named(&all, head));
    let mut all = all;
    shortened(&mut all);
    Some(Things { all, pick, rows })
}

fn of(view: &AnswerView, thing: &runs::Thing, used: &mut Vec<String>) -> Thing {
    let source = thing.page.map(usize::from);
    let source = source.and_then(|n| view.sources.get(n.checked_sub(1)?));
    let mut values: Vec<(bool, &String, String)> = vec![];
    let price = thing.price().map(|known| spoken(known.words()));
    for (label, place) in &thing.places {
        let Some(words) = value(place).filter(|words| figure(words)) else {
            continue;
        };
        values.push((Some(&words) != price.as_ref(), label, words));
    }
    values.sort_by_key(|(other, ..)| *other);
    values.truncate(FIGURES);
    for (_, label, _) in &values {
        if !used.contains(label) {
            used.push((*label).clone());
        }
    }
    let figures: Vec<_> = values.into_iter().map(|(.., words)| words).collect();
    Thing {
        name: thing.name.clone().into(),
        url: source.and_then(|s| s.url.clone()),
        own: thing.own,
        card: source.and_then(|s| s.card),
        site: source.map(|s| s.site.clone()).unwrap_or_default(),
        picture: source.and_then(|s| s.picture.clone()),
        figures: figures.join("  ").into(),
    }
}

/// Where one of the names is too long to stand under its picture, each is
/// called by its first words, as many as tell it from the others.
fn shortened(all: &mut [Thing]) {
    const FITS: usize = 16;
    if all.len() > ABREAST || all.iter().all(|t| t.name.chars().count() <= FITS) {
        return;
    }
    let names: Vec<Vec<String>> = (all.iter())
        .map(|t| t.name.split_whitespace().map(str::to_owned).collect())
        .collect();
    let short = |own: usize| {
        let name = &names[own];
        // "The Ritz" is not called "The".
        let least = 1 + usize::from(name.first().is_some_and(|w| w.chars().count() < 4));
        let alone = |many: &usize| {
            let others = names.iter().enumerate().filter(|(n, _)| *n != own);
            let first = &name[..*many];
            others
                .into_iter()
                .all(|(_, other)| !other.starts_with(first))
        };
        let many = (least.min(name.len())..=name.len()).find(alone);
        many.map(|many| name[..many].join(" "))
    };
    let short: Vec<_> = (0..all.len()).map(short).collect();
    for (thing, short) in all.iter_mut().zip(short) {
        if let Some(short) = short.filter(|s| !s.is_empty()) {
            thing.name = short.into();
        }
    }
}

fn bits(words: &str) -> Vec<String> {
    let bits = words.split(|c: char| !c.is_alphanumeric() && c != '-');
    let bits = bits.filter(|w| w.chars().count() > 2);
    bits.map(str::to_lowercase).collect()
}

/// Which one of them these words speak of, by what no other is called.
pub(super) fn named(all: &[Thing], words: &str) -> Option<usize> {
    let said = bits(words);
    let names: Vec<Vec<String>> = all.iter().map(|t| bits(&t.name)).collect();
    let mut found = (0..all.len()).filter(|n| {
        let own = names[*n].iter().filter(|bit| {
            let others = names.iter().enumerate().filter(|(m, _)| m != n);
            others.flat_map(|(_, bits)| bits).all(|other| other != *bit)
        });
        own.into_iter().any(|bit| said.contains(bit))
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// Whether what they ask now is about what they were shown just before: it
/// goes on from it without saying what it is about.
pub(super) fn goes_on(all: &[Thing], asked: &str) -> bool {
    const SHORT: usize = 9;
    if named(all, asked).is_some() {
        return true;
    }
    let words = bits(asked);
    let long = asked.split_whitespace().count();
    let points = [
        "them", "these", "those", "one", "ones", "which", "they", "both", "either",
    ];
    let leads = asked.split_whitespace().next().unwrap_or_default();
    let on = ["and", "but", "then", "what", "or", "also"];
    let on = on.contains(&leads.to_lowercase().trim_matches(','));
    long <= SHORT
        && (words.iter().any(|w| points.contains(&w.as_str()))
            || on && {
                // "And if …", "What about …": nothing of its own is named.
                let about = asked.to_lowercase();
                about.contains(" if ") || about.starts_with("what about") || long <= 4
            })
}

/// A page it rests on, by the name a person knows it by.
#[derive(Clone)]
pub(super) struct Mark {
    /// Nought for one that no word of the answer names.
    pub n: Cite,
    pub name: SharedString,
    /// None for a place on the page in front.
    pub url: Option<SharedString>,
}

/// The pages an answer rests on, in the order it names them.
pub(super) fn marks(view: &AnswerView) -> Vec<Mark> {
    let mut out: Vec<Mark> = vec![];
    let mut seen: Vec<&str> = vec![];
    for n in view.blocks.iter().flat_map(answer::Block::citations) {
        let Some(source) = view.sources.get(usize::from(n).wrapping_sub(1)) else {
            continue;
        };
        // Places on the page in front are numbered: here each is known by its
        // first words.
        let here = source.site.chars().all(|c| c.is_ascii_digit());
        let name: SharedString = match here || source.site.is_empty() {
            true => format!("“{}”", answer::short(source.title.trim(), QUOTE)).into(),
            false => source.site.clone(),
        };
        let place = match here {
            true => &*source.title,
            false => source.url.as_deref().unwrap_or(&source.site),
        };
        if seen.contains(&place) || out.iter().any(|m| m.name == name) {
            continue;
        }
        seen.push(place);
        out.push(Mark {
            n,
            name,
            url: source.url.clone().filter(|_| !here),
        });
    }
    out
}

/// The pages it read for this answer, where it names none of them by itself.
/// One that only came along from the answer before is named by words alone
/// that rest on it, and so is the page in front of them.
pub(super) fn read(view: Option<&AnswerView>, steps: &[Activity], did: &[Did]) -> Vec<Mark> {
    let given = |url: &str| {
        let mut given = did.iter().filter(|did| did.given);
        given.any(|did| did.url.as_deref() == Some(url))
    };
    let sources = steps.iter().filter_map(|step| match step {
        Activity::Read(_, n) => view?.sources.get(usize::from(*n).checked_sub(1)?),
        _ => None,
    });
    let sources = sources.filter_map(|source| source.url.clone());
    let sources = sources.filter(|url| !given(url));
    let pages = did.iter().filter(|did| !did.given);
    let pages = pages.filter_map(|did| Some(did.url.clone()?.into()));
    let mut out: Vec<Mark> = vec![];
    for url in pages.chain(sources) {
        let Some(name) = media::site_name(&url) else {
            continue;
        };
        if out.iter().all(|mark| mark.name.as_ref() != name) {
            out.push(Mark {
                n: 0,
                name: name.into(),
                url: Some(url),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(words: &str) -> Section {
        Section::Text {
            words: vec![Span::Plain(words.into())],
        }
    }

    #[test]
    fn the_first_words_lead_where_they_are_few() {
        let two = text("Then the Bose. Its cushions are softer at the temples, and it holds.");
        assert_eq!(begins(&two, true), Begins::Leads(14));
        assert_eq!(lead(&two, Begins::Leads(14)), "Then the Bose.");
        let Some(Section::Text { words }) = rest(&two, Begins::Leads(14)) else {
            panic!("nothing follows")
        };
        assert!(matches!(&words[0], Span::Plain(s) if s.starts_with("Its cushions")));
        // As soon as a second one begins it is known, and stays so.
        assert_eq!(begins(&text("Hello. "), false), Begins::Unknown);
        assert_eq!(begins(&text("Hello. W"), false), Begins::Leads(6));
        // One alone leads as a whole.
        let one = text("On 28 March at two, an hour is lost.");
        assert_eq!(begins(&one, true), Begins::Leads(36));
        assert_eq!(begins(&one, false), Begins::Unknown);
        assert!(rest(&one, Begins::Leads(36)).is_none());
        let long =
            text("It takes out the most engine noise of the three and costs a hundred less.");
        assert_eq!(begins(&long, true), Begins::Even);
        assert_eq!(begins(&text("It costs 3.5 times"), false), Begins::Unknown);
        assert_eq!(begins(&text("What you need:"), true), Begins::Even);
    }

    #[test]
    fn a_figure_is_an_answer() {
        assert!(is_figure("6,650 km"));
        assert!(is_figure("30 hours."));
        assert!(!is_figure("Then the Bose."));
        assert!(!is_figure("On 14 January at nine"));
    }

    #[test]
    fn what_goes_on_is_about_the_same_things() {
        let of = |name: &str| Thing {
            name: name.to_owned().into(),
            url: None,
            own: false,
            card: None,
            site: "".into(),
            picture: None,
            figures: "".into(),
        };
        let all = [of("Sony WH-1000XM6"), of("Bose QuietComfort Ultra")];
        assert_eq!(named(&all, "Then the Bose."), Some(1));
        assert_eq!(named(&all, "The Sony or the Bose."), None);
        assert!(goes_on(&all, "And if I wear glasses?"));
        assert!(goes_on(&all, "which of them folds?"));
        assert!(goes_on(
            &all,
            "does the Sony fit into my bag for the flight to Tokyo?"
        ));
        assert!(!goes_on(&all, "How long is the Nile?"));
        assert!(!goes_on(&all, "What did I promise Maya about the talk"));
    }

    #[test]
    fn a_long_name_is_cut_to_what_tells_it_apart() {
        let thing = |name: &str| Thing {
            name: name.to_owned().into(),
            url: None,
            own: false,
            card: None,
            site: "".into(),
            picture: None,
            figures: "".into(),
        };
        let names = |all: &[&str]| {
            let mut all: Vec<_> = all.iter().map(|n| thing(n)).collect();
            shortened(&mut all);
            all.iter().map(|t| t.name.to_string()).collect::<Vec<_>>()
        };
        let three = [
            "Sony WH-1000XM6",
            "Bose QuietComfort Ultra",
            "AirPods Max 2",
        ];
        assert_eq!(names(&three), ["Sony", "Bose", "AirPods"]);
        let two = ["Sony WH-1000XM6 black", "Sony WH-1000XM5"];
        assert_eq!(names(&two), ["Sony WH-1000XM6", "Sony WH-1000XM5"]);
        assert_eq!(
            names(&["The Ritz London", "The Savoy grand hotel"]),
            ["The Ritz", "The Savoy"]
        );
        assert_eq!(names(&["Fold One", "Fold City"]), ["Fold One", "Fold City"]);
    }

    /// A long sentence leads with what was marked in it, and stays whole.
    #[test]
    fn what_was_marked_leads_a_long_sentence() {
        let words = vec![
            Span::Plain("The Amazon, as most measure it today, is ".into()),
            Span::Strong("about 6,400 km long".into()),
            Span::Plain(", a little shorter than the Nile. Some say more.".into()),
        ];
        let long = Section::Text { words };
        let begins = begins(&long, true);
        assert_eq!(begins, Begins::Marked(41, 19));
        assert_eq!(lead(&long, begins), "About 6,400 km long");
        assert_eq!(rest(&long, begins), Some(long));
    }

    #[test]
    fn a_page_it_read_is_named_where_the_words_name_none() {
        let page = |url: &str| Did {
            sign: zephium_ui::sign::Sign::Page,
            words: "Nile".into(),
            url: Some(url.into()),
            given: url.contains("apple"),
        };
        let did = [
            page("https://www.apple.com/shop"),
            page("https://www.britannica.com/place/Nile-River"),
            page("https://www.britannica.com/place/Africa"),
        ];
        let marks = read(None, &[], &did);
        assert_eq!(marks.len(), 1);
        assert_eq!((marks[0].n, marks[0].url.is_some()), (0, true));

        // What the answer before had read is not where their tasks are from.
        let source = |url: &str| answer::Source {
            card: None,
            site: "".into(),
            icon: None,
            title: "".into(),
            url: Some(url.to_owned().into()),
            live: false,
            entered: false,
            picture: None,
        };
        let view = AnswerView {
            card: CardId::generate(),
            asked: "".into(),
            blocks: vec![],
            sources: vec![
                source("https://www.idealo.de/"),
                source("https://www.nasa.gov/"),
            ],
            next: None,
            said: None,
            stands: None,
            made: None,
            road: None,
        };
        assert!(read(Some(&view), &[], &[]).is_empty());
        let steps = [Activity::Read(CardId::generate(), 2)];
        let own = read(Some(&view), &steps, &[]);
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].url.as_deref(), Some("https://www.nasa.gov/"));
    }
}
