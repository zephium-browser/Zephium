//! Two things held against each other: which two a search asks of, and the
//! rows in which a page's table tells them apart.
//!
//! A value under the wrong thing is worse than no rows, so whatever cannot be
//! placed with certainty is left out.

use serde::{Deserialize, Serialize};
use zephium_map::doc::{Landmark, Marks, Role};
use zephium_map::Doc;

/// Words that hold two things against each other and say nothing else.
const HARD: [&str; 3] = ["vs", "versus", "kontra"];
/// These also join what is no comparison, so more is asked of their sides.
const SOFT: [&str; 4] = ["or", "czy", "oder", "ou"];
/// Phrases that name a comparison, and what stands between its two things.
const PHRASES: [(&str, &[&str]); 12] = [
    ("difference between", &["and", "&", "vs"]),
    ("differences between", &["and", "&", "vs"]),
    ("comparison between", &["and", "&", "vs"]),
    ("comparison of", &["and", "&", "vs"]),
    ("compare", &["and", "&", "with", "to", "vs"]),
    ("roznica miedzy", &["a", "i", "vs"]),
    ("roznice miedzy", &["a", "i", "vs"]),
    ("porownanie", &["i", "z", "vs"]),
    ("porownaj", &["i", "z", "vs"]),
    ("unterschied zwischen", &["und", "vs"]),
    ("unterschiede zwischen", &["und", "vs"]),
    ("roznica pomiedzy", &["a", "i", "vs"]),
];
/// What may stand before such a phrase.
const LEAD: [&str; 20] = [
    "what", "what's", "whats", "is", "are", "the", "a", "an", "there", "any", "main", "key",
    "biggest", "jaka", "jest", "sa", "was", "ist", "der", "die",
];
const BETTER: [&str; 7] = [
    "which one is better",
    "which is better",
    "what is better",
    "what's better",
    "co jest lepsze",
    "co lepsze",
    "was ist besser",
];
/// What may stand after both things and belongs to neither.
const AFTER: [&str; 11] = [
    "for", "in", "dla", "do", "fur", "pour", "para", "on", "with", "after", "during",
];
const TOPICS: [&str; 27] = [
    "camera",
    "cameras",
    "comparison",
    "compare",
    "specs",
    "spec",
    "price",
    "prices",
    "performance",
    "review",
    "reviews",
    "reddit",
    "difference",
    "differences",
    "benchmark",
    "benchmarks",
    "features",
    "gaming",
    "programming",
    "porownanie",
    "vergleich",
    "which",
    "is",
    "better",
    "lepsze",
    "besser",
    "explained",
];
const VARIANTS: [&str; 10] = [
    "pro", "max", "plus", "mini", "ultra", "ti", "super", "fe", "xt", "xtx",
];
const QUESTION: [&str; 10] = [
    "how", "why", "when", "where", "should", "can", "does", "do", "is", "are",
];
/// With one of these a side of "or" is a piece of a sentence.
const SENTENCE: [&str; 54] = [
    "i", "you", "we", "they", "he", "she", "it", "be", "to", "not", "no", "yes", "am", "was",
    "were", "will", "would", "could", "have", "has", "did", "get", "buy", "make", "take", "what",
    "which", "who", "now", "never", "ever", "true", "false", "or", "and", "if", "that", "my",
    "your", "jest", "sa", "warto", "nie", "tak", "jak", "co", "kupic", "ist", "sind", "soll",
    "ich", "nicht", "pas", "non",
];
const IDIOMS: [(&str, &str); 22] = [
    ("dead", "alive"),
    ("more", "less"),
    ("sooner", "later"),
    ("sink", "swim"),
    ("win", "lose"),
    ("trick", "treat"),
    ("heads", "tails"),
    ("all", "nothing"),
    ("hit", "miss"),
    ("black", "white"),
    ("on", "off"),
    ("in", "out"),
    ("make", "break"),
    ("love", "hate"),
    ("do", "die"),
    ("rain", "shine"),
    ("truth", "dare"),
    ("left", "right"),
    ("right", "wrong"),
    ("vrai", "faux"),
    ("ja", "nein"),
    ("oui", "non"),
];

/// Lower case and without accents, for telling words apart.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'ć' | 'č' | 'ç' => 'c',
            'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ł' => 'l',
            'ń' | 'ñ' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
            'ś' | 'š' => 's',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ź' | 'ż' | 'ž' => 'z',
            '’' => '\'',
            c => c,
        })
        .collect()
}

#[derive(Clone)]
struct Word {
    said: String,
    plain: String,
}

fn word(said: &str) -> Option<Word> {
    let said = said.trim_start_matches(['"', '„', '“', '\'']);
    let said = said.trim_end_matches(['?', '!', '.', ':', '"', '”', '\'']);
    let said = match said.to_lowercase().as_str() {
        "v.s" => "vs",
        _ => said,
    };
    (!said.is_empty()).then(|| Word {
        said: said.to_owned(),
        plain: plain(said),
    })
}

/// The two things that are held against each other in what was searched for.
pub fn two(asked: &str) -> Option<[String; 2]> {
    if asked.len() > 200 {
        return None;
    }
    let words: Vec<Word> = asked.split_whitespace().filter_map(word).collect();
    if words.len() > 20 {
        return None;
    }
    let starts = |at: usize, phrase: &str| {
        let mut rest = words[at..].iter();
        phrase
            .split(' ')
            .all(|part| rest.next().is_some_and(|w| w.plain == part))
    };
    let phrase = (0..words.len())
        .take_while(|&at| at == 0 || LEAD.contains(&words[at - 1].plain.as_str()))
        .find_map(|at| {
            let held = PHRASES.iter().find(|(phrase, _)| starts(at, phrase))?;
            Some((at + held.0.split(' ').count(), held.1))
        });
    let from = match phrase {
        Some((from, _)) => from,
        None => BETTER
            .iter()
            .find(|lead| !words.is_empty() && starts(0, lead))
            .map_or(0, |lead| lead.split(' ').count()),
    };
    let rest = &words[from..];
    // The joint, how many words it takes and whether it is a soft one.
    let joint = |at: usize| -> Option<(usize, usize, bool)> {
        // Joints are told apart with their accents: "où" asks where.
        let said = rest[at].said.to_lowercase();
        let next = rest.get(at + 1).map(|w| w.plain.as_str());
        let is_name = said == "vs"
            && matches!(next, Some("code" | "studio"))
            && (at == 0
                || HARD.contains(&rest[at - 1].plain.as_str())
                || rest[at - 1].said == "or");
        if is_name {
            return None;
        }
        if let Some((_, joints)) = phrase {
            return joints.contains(&said.as_str()).then_some((at, 1, false));
        }
        if said == "compared" && matches!(next, Some("to" | "with")) {
            return Some((at, 2, false));
        }
        let soft = SOFT.contains(&said.as_str());
        (soft || HARD.contains(&said.as_str())).then_some((at, 1, soft))
    };
    let mut joints = (0..rest.len()).filter_map(joint);
    let (at, long, soft) = joints.next()?;
    if joints.next().is_some() {
        return None;
    }
    let mut one = rest[..at].to_vec();
    let mut other = rest[at + long..].to_vec();
    trim_after(&mut one, &mut other);
    for side in [&mut one, &mut other] {
        let article = |w: &Word| matches!(w.plain.as_str(), "a" | "an" | "the");
        if side.len() > 1 && article(&side[0]) {
            side.remove(0);
        }
    }
    if one.is_empty() || other.is_empty() {
        return None;
    }
    let other = completed(&one, other);
    let is_thing = |side: &Vec<Word>| {
        let barred = |w: &Word| match soft {
            true => SENTENCE.contains(&w.plain.as_str()) || QUESTION.contains(&w.plain.as_str()),
            false => QUESTION.contains(&w.plain.as_str()),
        };
        side.len() <= if soft { 4 } else { 6 }
            && !side.iter().any(barred)
            && !side.iter().any(|w| w.said.ends_with([',', ';']))
            && side
                .iter()
                .any(|w| w.plain.chars().any(char::is_alphanumeric))
    };
    if !is_thing(&one) || !is_thing(&other) {
        return None;
    }
    let text =
        |side: &[Word], of: fn(&Word) -> &str| side.iter().map(of).collect::<Vec<_>>().join(" ");
    let (a, b) = (text(&one, |w| &w.plain), text(&other, |w| &w.plain));
    let is_number = |side: &str| side.chars().all(|c| !c.is_alphabetic());
    let is_idiom = IDIOMS
        .iter()
        .any(|&(x, y)| (a == x && b == y) || (a == y && b == x));
    if a == b || (is_number(&a) && is_number(&b)) || (soft && is_idiom) {
        return None;
    }
    Some([text(&one, |w| &w.said), text(&other, |w| &w.said)])
}

fn is_year(word: &str) -> bool {
    word.len() == 4
        && (word.starts_with("19") || word.starts_with("20"))
        && word.bytes().all(|b| b.is_ascii_digit())
}

/// Takes off what follows the second thing, and the same off the first where
/// it was said of both.
fn trim_after(one: &mut Vec<Word>, other: &mut Vec<Word>) {
    let cut = (1..other.len()).find(|&at| AFTER.contains(&other[at].plain.as_str()));
    if let Some(at) = cut {
        other.truncate(at);
    }
    let dated = one.iter().any(|w| is_year(&w.plain));
    while other.len() > 1 {
        let last = other[other.len() - 1].plain.clone();
        let battery =
            last == "life" && other.len() > 2 && other[other.len() - 2].plain == "battery";
        if battery {
            other.truncate(other.len() - 2);
            let same = one.len() > 2 && one[one.len() - 1].plain == "life";
            if same && one[one.len() - 2].plain == "battery" {
                one.truncate(one.len() - 2);
            }
            continue;
        }
        if !(TOPICS.contains(&last.as_str()) || !dated && is_year(&last)) {
            break;
        }
        other.pop();
        if one.len() > 1 && one.last().is_some_and(|w| w.plain == last) {
            one.pop();
        }
    }
}

/// "s24" is ("s", ""), "16e" is ("", "e"). Longer words are no model number.
fn model(word: &str) -> Option<(&str, &str)> {
    let from = word.find(|c: char| c.is_ascii_digit())?;
    let (lead, rest) = word.split_at(from);
    let to = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let tail = &rest[to..];
    let letters = |s: &str| s.len() <= 3 && s.bytes().all(|b| b.is_ascii_lowercase());
    (letters(lead) && letters(tail)).then_some((lead, tail))
}

/// "16" after "iphone 17" is "iphone 16": where only the end of the second
/// thing is said, its begin is the first one's.
fn completed(one: &[Word], other: Vec<Word>) -> Vec<Word> {
    const ENDS: [&str; 7] = ["", "e", "s", "c", "x", "xt", "ti"];
    let begun = |at: usize, other: Vec<Word>| {
        let mut all = one[..at].to_vec();
        all.extend(other);
        all
    };
    let variant = |w: &Word| VARIANTS.contains(&w.plain.as_str());
    if other.iter().all(variant) {
        let Some(number) = one.iter().position(|w| model(&w.plain).is_some()) else {
            return other;
        };
        let at = one.iter().skip(number + 1).position(variant);
        return begun(at.map_or(one.len(), |at| number + 1 + at), other);
    }
    let Some((lead, tail)) = model(&other[0].plain) else {
        return other;
    };
    let rest_is_end = other[1..].iter().all(|w| {
        variant(w)
            || matches!(w.plain.as_str(), "inch" | "air" | "edge" | "lite")
            || one.iter().any(|o| o.plain == w.plain)
    });
    // "s25 ultra" after "galaxy s25" names its number itself.
    let said_again = !lead.is_empty() && one.iter().any(|w| w.plain == other[0].plain);
    if !rest_is_end || said_again {
        return other;
    }
    let like = |w: &Word| {
        model(&w.plain).is_some_and(|(l, t)| {
            l == lead
                && (!lead.is_empty() || t == tail || ENDS.contains(&t) && ENDS.contains(&tail))
        })
    };
    match one.iter().rposition(like) {
        Some(at) => begun(at, other),
        None => other,
    }
}

/// Something both things have, with what the page says of each, in the order
/// the things were asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub name: String,
    pub of: [String; 2],
    /// The one that is better in it, where nobody would say otherwise.
    pub better: Option<usize>,
    /// For whoever asks for all of it.
    pub rest: bool,
}

const LOOKED_AT: usize = 400;
/// A wider row is not read: cut short, its count would say nothing.
const WIDEST: usize = 32;
const MOST: usize = 12;
const LONGEST_VALUE: usize = 60;
const LONGEST_NAME: usize = 40;

#[derive(Default)]
struct Cell {
    is_head: bool,
    text: String,
    /// What a picture in it says.
    mark: Option<bool>,
    /// It has something to buy it by.
    sells: bool,
    notes: Vec<String>,
}

#[derive(Default)]
struct Table {
    caption: String,
    rows: Vec<Vec<Cell>>,
}

/// The tables of a page as their rows and cells. Spans are not kept by the
/// page as it is read, so a row is only trusted by its count of cells.
fn tables(doc: &Doc) -> Vec<Table> {
    #[derive(Clone, Copy, Default)]
    struct At {
        out: bool,
        table: Option<usize>,
        row: Option<usize>,
        cell: Option<usize>,
    }
    let nodes = doc.nodes();
    let mut tables: Vec<Table> = Vec::new();
    let mut held: Vec<At> = Vec::with_capacity(nodes.len());
    let mut rows = 0;
    for node in nodes {
        let parent = node.parent.and_then(|p| held.get(p as usize));
        let mut at = parent.copied().unwrap_or_default();
        at.out |= node.hidden
            || node.marks.has(Marks::SPONSORED)
            || node.marks.has(Marks::GENERATED)
            || matches!(
                node.role,
                Role::Dialog
                    | Role::Landmark {
                        landmark: Some(
                            Landmark::Navigation | Landmark::Complementary | Landmark::Search
                        )
                    }
            );
        if at.out {
            held.push(at);
            continue;
        }
        match node.role {
            Role::Table => {
                at = At {
                    table: Some(tables.len()),
                    ..At::default()
                };
                tables.push(Table::default());
            }
            Role::Row => {
                at.cell = None;
                at.row = None;
                if let Some(table) = at.table.filter(|_| rows < LOOKED_AT) {
                    rows += 1;
                    at.row = Some(tables[table].rows.len());
                    tables[table].rows.push(Vec::new());
                }
            }
            Role::Cell | Role::CellHeader => {
                at.cell = None;
                if let Some((table, row)) = at.table.zip(at.row) {
                    let row = &mut tables[table].rows[row];
                    if row.len() <= WIDEST {
                        at.cell = Some(row.len());
                        row.push(Cell {
                            is_head: node.role == Role::CellHeader,
                            text: joined_words(&node.text),
                            mark: mark(&node.name),
                            ..Cell::default()
                        });
                    }
                }
            }
            _ => {
                if let Some(((table, row), cell)) = at.table.zip(at.row).zip(at.cell) {
                    let cell = &mut tables[table].rows[row][cell];
                    if node.role != Role::Link {
                        cell.mark = cell.mark.or_else(|| mark(&node.name));
                    }
                    if matches!(node.role, Role::Button | Role::Link) {
                        cell.sells |= sells(node.accessible_name()) || sells(&node.text);
                    }
                    let is_note = node.role == Role::Link
                        && is_footnote(&node.text)
                        && node.destination.as_ref().is_some_and(|to| {
                            to.fragment().is_some() && to.path() == doc.page().path()
                        });
                    if is_note {
                        cell.notes.push(joined_words(&node.text));
                    }
                } else if let Some(table) = at.table.filter(|_| at.row.is_none()) {
                    // What stands in a table and in no row is its caption.
                    let caption = &mut tables[table].caption;
                    if caption.len() < 300 && !node.text.is_empty() {
                        caption.push_str(&node.text);
                        caption.push(' ');
                    }
                }
            }
        }
        held.push(at);
    }
    tables
}

fn joined_words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_footnote(text: &str) -> bool {
    let inner = text.trim().trim_matches(['[', ']', '(', ')', ' ']);
    !inner.is_empty()
        && inner.len() <= 3
        && inner
            .chars()
            .all(|c| c.is_ascii_digit() || "*†‡".contains(c))
}

fn sells(text: &str) -> bool {
    let text = plain(text);
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).collect();
    words.iter().any(|w| matches!(*w, "buy" | "kup" | "kaufen"))
        || [
            "check price",
            "see price",
            "view deal",
            "shop now",
            "add to cart",
            "add to basket",
            "sprawdz cene",
            "zum angebot",
        ]
        .iter()
        .any(|phrase| text.contains(phrase))
}

/// What the name of a picture says, where it says yes or no.
fn mark(name: &str) -> Option<bool> {
    match plain(name.trim()).as_str() {
        "yes" | "check" | "checkmark" | "check mark" | "tick" | "supported" | "included"
        | "available" | "✓" | "✔" | "✅" => Some(true),
        "no" | "cross" | "x mark" | "not supported" | "not included" | "not available" | "✗"
        | "✘" | "❌" => Some(false),
        _ => None,
    }
}

/// A cell's text without footnotes.
fn clean(cell: &Cell) -> String {
    let mut text = cell.text.clone();
    for note in &cell.notes {
        if let Some(at) = text.rfind(note.as_str()) {
            text.replace_range(at..at + note.len(), "");
        }
    }
    let mut from = 0;
    while let Some(open) = text[from..].find('[').map(|at| at + from) {
        let Some(close) = text[open..].find(']').map(|at| at + open) else {
            break;
        };
        let inner = text[open + 1..close].trim();
        let is_note = is_footnote(inner)
            || matches!(inner, "citation needed" | "a" | "b" | "c" | "d" | "note");
        match is_note {
            true => text.replace_range(open..=close, ""),
            false => from = open + 1,
        }
    }
    text.retain(|c| !"¹²³⁴⁵⁶⁷⁸⁹†‡".contains(c));
    joined_words(text.trim().trim_end_matches('*'))
}

/// The value of a cell as it is shown, or nothing where it says nothing.
fn value(cell: &Cell) -> Option<String> {
    const YES: &str = "✓✔✅☑";
    const NO: &str = "✗✘✕✖❌☒×";
    let mut text = clean(cell);
    let mut said = cell.mark;
    let symbol = text.chars().next().and_then(|c| {
        let is = |all: &str| all.contains(c);
        (is(YES) || is(NO)).then(|| (is(YES), c.len_utf8()))
    });
    // "×3" counts something.
    if let Some((yes, long)) = symbol {
        let rest = text[long..].trim_start_matches('\u{fe0f}');
        if rest.chars().next().is_none_or(|c| !c.is_ascii_digit()) {
            said = Some(yes);
            text = rest.trim().to_owned();
        }
    }
    let bare = plain(text.trim_start_matches(['—', '–', '-', ' ']));
    let nothing = matches!(
        bare.as_str(),
        "n/a" | "na" | "tba" | "tbd" | "unknown" | "?" | "x" | "not available yet"
    ) || !text.is_empty() && bare.is_empty();
    if nothing || text.contains('★') {
        return None;
    }
    // Zeros that only pad a column of figures, unseen on the page.
    if text.starts_with('0') && text[1..].starts_with(|c: char| c.is_ascii_digit()) {
        text = text.trim_start_matches('0').to_owned();
    }
    let word = match said {
        Some(true) => "Yes",
        _ => "No",
    };
    let text = match (text.is_empty(), said) {
        (true, Some(_)) => word.to_owned(),
        (true, None) => return None,
        (false, _) if bare == "yes" => "Yes".to_owned(),
        (false, _) if bare == "no" => "No".to_owned(),
        // A cross before words takes them back; a tick only agrees with them.
        (false, Some(false)) if !bare.starts_with("no") => format!("No, {text}"),
        _ => text,
    };
    short(&text)
}

/// Whole, or its first sentence or clause. Never cut inside one.
fn short(text: &str) -> Option<String> {
    if text.chars().count() <= LONGEST_VALUE {
        return Some(text.to_owned());
    }
    let sentence = text.match_indices(". ").find(|(at, _)| {
        let next = text[at + 2..].chars().next();
        next.is_some_and(char::is_uppercase)
    });
    let clause = [
        "! ",
        "; ",
        " (",
        " – ",
        " — ",
        ", which ",
        ", while ",
        ", allowing ",
        ", making ",
    ]
    .iter()
    .filter_map(|end| text.find(end));
    let at = sentence.map(|(at, _)| at).into_iter().chain(clause).min()?;
    let first = text[..at].trim_end_matches(['.', ',', ':', ' ']);
    // A bare yes or no would drop what it hangs on.
    let is_whole = first.chars().count() >= 4;
    (is_whole && first.chars().count() <= LONGEST_VALUE).then(|| first.to_owned())
}

fn label(cell: &Cell) -> Option<String> {
    const OWN: [&str; 17] = [
        "rating",
        "our rating",
        "score",
        "our score",
        "user rating",
        "editor rating",
        "overall rating",
        "overall score",
        "verdict",
        "our verdict",
        "reference",
        "references",
        "reference(s)",
        "website",
        "source",
        "where to buy",
        "buy",
    ];
    let text = clean(cell);
    let text = text.trim_end_matches([':', ' ']);
    let is_name = text.chars().any(char::is_alphanumeric)
        && text.chars().count() <= LONGEST_NAME
        && !OWN.contains(&plain(text).as_str());
    is_name.then(|| text.to_owned())
}

/// A thing's name in the words that tell it from another.
#[derive(Default)]
struct Named {
    brands: Vec<&'static str>,
    core: String,
}

fn named(text: &str) -> Named {
    const BRANDS: [(&str, &str); 20] = [
        ("apple", "apple"),
        ("samsung", "samsung"),
        ("galaxy", "samsung"),
        ("google", "google"),
        ("sony", "sony"),
        ("bose", "bose"),
        ("nvidia", "nvidia"),
        ("geforce", "nvidia"),
        ("amd", "amd"),
        ("radeon", "amd"),
        ("intel", "intel"),
        ("microsoft", "microsoft"),
        ("amazon", "amazon"),
        ("oracle", "oracle"),
        ("xiaomi", "xiaomi"),
        ("oneplus", "oneplus"),
        ("huawei", "huawei"),
        ("dell", "dell"),
        ("lenovo", "lenovo"),
        ("asus", "asus"),
    ];
    let text = plain(text);
    let mut words: Vec<&str> = Vec::new();
    let mut from = None;
    for (at, c) in text.char_indices() {
        if c.is_alphanumeric() {
            from.get_or_insert(at);
            continue;
        }
        if let Some(from) = from.take() {
            words.push(&text[from..at]);
        }
        // "c++", "c#" and "S25+" are other things than without.
        if matches!(c, '+' | '#') {
            words.push(&text[at..at + 1]);
        }
    }
    if let Some(from) = from {
        words.push(&text[from..]);
    }
    let many = words.len() > 1;
    let mut out = Named::default();
    for word in words {
        if let Some((_, brand)) = BRANDS.iter().find(|(said, _)| *said == word) {
            if !out.brands.contains(brand) {
                out.brands.push(brand);
            }
            continue;
        }
        if matches!(word, "the" | "database" | "db" | "5g") || many && word == "js" {
            continue;
        }
        out.core.push_str(match word {
            "postgres" => "postgresql",
            "reactjs" => "react",
            "vuejs" => "vue",
            "js" => "javascript",
            "ts" => "typescript",
            "k8s" => "kubernetes",
            "mongo" => "mongodb",
            "golang" => "go",
            "nodejs" => "node",
            "quietcomfort" => "qc",
            word => word,
        });
    }
    out
}

/// How surely `head` names `name`: 0 in the same words, 1 with more that says
/// nothing else. `None` for another thing, also for a variant of it.
fn names(head: &str, name: &Named) -> Option<u8> {
    let fits = |head: &Named| {
        let brands = head.brands.is_empty()
            || name.brands.is_empty()
            || head.brands.iter().any(|b| name.brands.contains(b));
        if !brands || head.core.is_empty() != name.core.is_empty() {
            return None;
        }
        if head.core == name.core {
            return Some(0);
        }
        // "WH-1000XM5" is the "XM5".
        let lead = head.core.strip_suffix(&name.core)?;
        let digits = lead.trim_start_matches(|c: char| c.is_ascii_lowercase());
        let is_model = name.core.starts_with(char::is_alphabetic)
            && name.core.contains(|c: char| c.is_ascii_digit())
            && lead.len() - digits.len() <= 3
            && (3..=4).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_digit());
        is_model.then_some(1)
    };
    let whole = fits(&named(head));
    // "MacBook Air (13-inch)".
    whole.or_else(|| {
        let (open, close) = (head.find('(')?, head.rfind(')')?);
        let rest = format!("{}{}", &head[..open], head.get(close + 1..)?);
        fits(&named(&rest)).map(|_| 1)
    })
}

/// The one that names it most surely, if only one does.
fn only(tiers: impl Iterator<Item = (usize, Option<u8>)>) -> Option<usize> {
    let held: Vec<(u8, usize)> = tiers.filter_map(|(at, tier)| Some((tier?, at))).collect();
    let best = held.iter().map(|(tier, _)| *tier).min()?;
    let mut all = held.iter().filter(|(tier, _)| *tier == best);
    let (_, at) = all.next()?;
    all.next().is_none().then_some(*at)
}

fn pair(find: impl Fn(&Named) -> Option<usize>, names: &[Named; 2]) -> Option<[usize; 2]> {
    let [one, other] = [find(&names[0])?, find(&names[1])?];
    (one != other).then_some([one, other])
}

/// The columns a row of heads gives to the two things.
fn columns(row: &[Cell], things: &[Named; 2]) -> Option<[usize; 2]> {
    if row.len() < 3 {
        return None;
    }
    let corner = clean(&row[0]);
    let heads: Vec<String> = row.iter().map(clean).collect();
    let find = |thing: &Named| {
        only((1..heads.len()).map(|at| {
            let alone = names(&heads[at], thing);
            // "GeForce RTX" in the corner and "5080" over the column.
            let both = || names(&format!("{corner} {}", heads[at]), thing);
            let is_end = heads[at].starts_with(|c: char| c.is_ascii_digit());
            (at, alone.or_else(|| is_end.then(both).flatten()))
        }))
    };
    pair(find, things)
}

/// For a table without heads over its two columns of values: the order in
/// which its caption or the page's title names the things.
fn titled(table: &Table, title: &str, things: &[Named; 2]) -> Option<[usize; 2]> {
    const HEADS: [&str; 14] = [
        "feature",
        "features",
        "category",
        "aspect",
        "spec",
        "specification",
        "criteria",
        "parameter",
        "attribute",
        "model",
        "name",
        "device",
        "product",
        "",
    ];
    let wide = table.rows.iter().filter(|row| row.len() > 1);
    let headed = |row: &Vec<Cell>| {
        row.len() != 3 || row[1..].iter().any(|c| c.is_head && !c.text.is_empty())
    };
    let first = table.rows.first()?.first()?;
    if wide.clone().count() < 2
        || wide.into_iter().any(headed)
        || HEADS.contains(&plain(&first.text).trim_end_matches(':'))
        // A first row that speaks of them is a head of some other kind.
        || table.rows.first()?.iter().skip(1).any(|c| {
            let said = named(&c.text);
            things.iter().any(|t| !t.core.is_empty() && said.core.contains(&t.core))
        })
    {
        return None;
    }
    let parts = title.split([':', '|', '–', '—']);
    let parts = parts.flat_map(|part| part.split(" - "));
    let mut said = std::iter::once(table.caption.as_str())
        .chain(parts)
        .filter_map(two);
    said.find_map(|[a, b]| {
        let is = |said: &str, thing: usize| names(said, &things[thing]).is_some();
        if is(&a, 0) && is(&b, 1) && !is(&a, 1) {
            Some([1, 2])
        } else if is(&a, 1) && is(&b, 0) && !is(&a, 0) {
            Some([2, 1])
        } else {
            None
        }
    })
}

fn row(name: &Cell, one: &Cell, other: &Cell) -> Option<Row> {
    if one.sells || other.sells || name.sells {
        return None;
    }
    let row = Row {
        name: label(name)?,
        of: [value(one)?, value(other)?],
        better: None,
        rest: false,
    };
    let same = |v: &str| plain(v).trim_end_matches('.').to_owned();
    (same(&row.of[0]) != same(&row.of[1])).then_some(row)
}

/// Rows of a table whose columns are the things.
fn down(table: &Table, things: &[Named; 2], title: &str) -> Option<Vec<Row>> {
    let head = table.rows.iter().take(3).enumerate();
    let head = head
        .filter_map(|(at, r)| Some((at + 1, r.len(), columns(r, things)?)))
        .next();
    let (from, wide, mut of) = match head {
        Some(head) => head,
        None => (0, 3, titled(table, title, things)?),
    };
    let mut out = Vec::new();
    for cells in table.rows.iter().skip(from) {
        // A group's first row has the group's label before its own.
        if cells.len() == wide + 1
            && cells
                .iter()
                .enumerate()
                .all(|(at, c)| c.is_head == (at < 2))
        {
            out.extend(row(&cells[1], &cells[of[0] + 1], &cells[of[1] + 1]));
        }
        if cells.len() != wide {
            continue;
        }
        // Heads among the values are a new head, or a label of two cells.
        if cells[1..].iter().any(|c| c.is_head) {
            if cells[1..].iter().all(|c| c.is_head && !c.text.is_empty()) {
                match columns(cells, things) {
                    Some(new) => of = new,
                    // Other things stand under this one.
                    None => break,
                }
            }
            continue;
        }
        out.extend(row(&cells[0], &cells[of[0]], &cells[of[1]]));
    }
    Some(out)
}

/// Rows of a table whose rows are the things and whose columns are what is
/// said of them.
fn across(table: &Table, things: &[Named; 2]) -> Option<Vec<Row>> {
    let head = table.rows.first()?;
    let wide = head.len();
    if wide < 3 || !head[1..].iter().all(|c| c.is_head) {
        return None;
    }
    let find = |thing: &Named| {
        let rows = table.rows.iter().enumerate().skip(1);
        only(rows.map(|(at, r)| {
            let tier = r.first().and_then(|c| names(&clean(c), thing));
            (at, tier)
        }))
    };
    let [one, other] = pair(find, things)?;
    let (one, other) = (&table.rows[one], &table.rows[other]);
    if one.len() != wide || other.len() != wide {
        return None;
    }
    let cells = (1..wide).filter_map(|at| row(&head[at], &one[at], &other[at]));
    Some(cells.collect())
}

/// What the tables of a page say of both things under one name, where they say
/// it differently. Fewer than two such rows are none.
pub fn rows(doc: &Doc, asked: [&str; 2]) -> Vec<Row> {
    let things = asked.map(named);
    if things
        .iter()
        .any(|t| t.core.is_empty() && t.brands.is_empty())
    {
        return Vec::new();
    }
    let title = &doc.head().title;
    let mut out: Vec<Row> = Vec::new();
    for table in tables(doc) {
        let found = down(&table, &things, title).or_else(|| across(&table, &things));
        for row in found.into_iter().flatten() {
            let held = plain(&row.name);
            if out.len() < MOST && !out.iter().any(|r| plain(&r.name) == held) {
                out.push(row);
            }
        }
    }
    if out.len() < 2 {
        out.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_map::DocLimits;

    fn read(html: &str, asked: [&str; 2]) -> Vec<Row> {
        let url = "https://example.com/page".parse().unwrap();
        let doc = Doc::from_html(&url, html.as_bytes(), None, DocLimits::ARTICLE).unwrap();
        rows(&doc, asked)
    }

    fn flat(rows: &[Row]) -> Vec<(&str, &str, &str)> {
        rows.iter()
            .map(|r| (r.name.as_str(), r.of[0].as_str(), r.of[1].as_str()))
            .collect()
    }

    #[test]
    fn two_things_are_told_from_what_was_asked() {
        for (asked, one, other) in [
            ("iphone 17 vs 16", "iphone 17", "iphone 16"),
            ("rtx 4090 vs 5080", "rtx 4090", "rtx 5080"),
            ("galaxy s25 vs s25 ultra", "galaxy s25", "s25 ultra"),
            ("galaxy s25 vs s24", "galaxy s25", "galaxy s24"),
            (
                "iphone 17 pro vs pro max",
                "iphone 17 pro",
                "iphone 17 pro max",
            ),
            ("rtx 4090 vs rx 7900 xtx", "rtx 4090", "rx 7900 xtx"),
            ("Postgres vs. MySQL for programming?", "Postgres", "MySQL"),
            ("sony xm5 czy bose qc ultra", "sony xm5", "bose qc ultra"),
            ("react or vue", "react", "vue"),
            ("iphone 17 camera vs 16 camera", "iphone 17", "iphone 16"),
            ("iphone 17 vs 16 2026", "iphone 17", "iphone 16"),
            (
                "macbook air 2024 vs macbook air 2025",
                "macbook air 2024",
                "macbook air 2025",
            ),
            ("vs code vs cursor", "vs code", "cursor"),
            ("co lepsze iphone czy samsung", "iphone", "samsung"),
            ("mac oder windows", "mac", "windows"),
            ("chrome ou firefox", "chrome", "firefox"),
            ("java compared to kotlin", "java", "kotlin"),
            ("difference between tcp and udp in networking", "tcp", "udp"),
            (
                "what is the difference between a crocodile and an alligator",
                "crocodile",
                "alligator",
            ),
            ("różnica między kawą a herbatą", "kawą", "herbatą"),
            ("Unterschied zwischen HTTP und HTTPS", "HTTP", "HTTPS"),
            ("compare python and ruby", "python", "ruby"),
            ("porównanie Xbox i PlayStation", "Xbox", "PlayStation"),
        ] {
            assert_eq!(
                two(asked),
                Some([one.to_owned(), other.to_owned()]),
                "{asked}"
            );
        }
    }

    #[test]
    fn what_compares_nothing_gives_none() {
        for asked in [
            "to be or not to be",
            "now or never",
            "yes or no",
            "more or less",
            "a vs b vs c",
            "react, vue or svelte",
            "should i buy or rent a house",
            "how to install postgres or mysql",
            "czy warto kupić iphone",
            "iphone 17 vs",
            "vs code",
            "2 or 3",
            "rust vs rust",
            "weather tomorrow",
            "où est la gare",
            "",
        ] {
            assert_eq!(two(asked), None, "{asked}");
        }
    }

    #[test]
    fn columns_in_the_other_order_of_a_real_page() {
        let page = include_str!("../tests/fixtures/versus/ido.html");
        let found = read(page, ["ido", "esperanto"]);
        assert_eq!(found.len(), MOST);
        let found = flat(&found);
        assert_eq!(
            found[1],
            (
                "Gender",
                "gender-neutral by default; masculine and feminine optional",
                "Originally: masculine by default"
            )
        );
        assert_eq!(
            found[9],
            ("No. of speakers", "c. 1,000–5,000", "c. 100,000–2,000,000")
        );
        // A table that has the two the other way round, further down.
        assert_eq!(
            found[10],
            ("Regular", "skolo, kafeo, lernas", "lernejo, kafo, lernas")
        );
    }

    #[test]
    fn variants_are_other_things() {
        let page = include_str!("../tests/fixtures/versus/s25.html");
        let found = read(page, ["galaxy s25", "s25 ultra"]);
        assert_eq!(
            flat(&found),
            [
                ("Thickness", "7.2 mm", "8.2 mm"),
                ("Weight", "162 g", "218 g"),
                ("Display size", "6.2 in (157 mm)", "6.9 in (175 mm)"),
                ("Battery capacity", "4,000 mAh", "5,000 mAh"),
            ]
        );
        assert_eq!(read(page, ["galaxy s25", "galaxy s24"]), []);
        assert_eq!(read(page, ["iphone 17", "iphone 16"]), []);
    }

    #[test]
    fn a_corner_that_begins_the_names_and_labels_of_two_cells() {
        let page = include_str!("../tests/fixtures/versus/rtx.html");
        let found = read(page, ["rtx 5090", "rtx 5080"]);
        assert_eq!(
            flat(&found),
            [
                ("Launch MSRP (USD)", "1,999", "999"),
                ("GPU die", "GB202-300", "GB203-400"),
                ("CUDA cores", "21,760", "10,752"),
                ("Texture mapping unit", "680", "336"),
            ]
        );
        assert_eq!(read(page, ["rtx 4090", "rtx 5080"]), []);
    }

    #[test]
    fn long_sentences_and_columns_without_a_name_give_nothing() {
        let aws = include_str!("../tests/fixtures/versus/aws.html");
        assert_eq!(read(aws, ["postgres", "mysql"]), []);
        let tcp = include_str!("../tests/fixtures/versus/tcp.html");
        assert_eq!(read(tcp, ["tcp", "udp"]), []);
    }

    #[test]
    fn marks_footnotes_shops_and_ratings() {
        let page = r#"<article><table>
            <tr><th></th><th>Apple iPhone 17 Pro</th><th>Apple iPhone 17</th><th>iPhone 16</th></tr>
            <tr><th>Display</th></tr>
            <tr><th>Zoom:</th><td>8x</td><td><img alt="Yes" src="y.png"></td><td>✗</td></tr>
            <tr><th>Refresh</th><td>1</td><td>120 Hz<sup><a href="/page#n1">1</a></sup></td><td>60 Hz</td></tr>
            <tr><th>Chip</th><td>1</td><td>A19</td><td>A19</td></tr>
            <tr><th>Price</th><td>1</td><td>$799 <a href="/shop">Buy</a></td><td>$699</td></tr>
            <tr><th>Our rating</th><td>1</td><td>9/10</td><td>8/10</td></tr>
            <tr><th>Modem</th><td>1</td><td>C1X</td><td>— N/a</td></tr>
            <tr><th>Spanned</th><td colspan="2">both</td><td>one</td></tr>
        </table></article>"#;
        assert_eq!(
            flat(&read(page, ["iphone 17", "iphone 16"])),
            [("Zoom", "Yes", "No"), ("Refresh", "120 Hz", "60 Hz")]
        );
    }

    #[test]
    fn a_title_names_columns_that_have_no_heads() {
        let page = |title: &str, head: &str| {
            format!(
                "<head><title>{title}</title></head><body><article><table>{head}\
                 <tr><td>Kind</td><td>relational</td><td>object-relational</td></tr>\
                 <tr><td>Since</td><td>1995</td><td>1996</td></tr></table></article></body>"
            )
        };
        let found = read(
            &page("MySQL vs PostgreSQL - a guide", ""),
            ["postgres", "mysql"],
        );
        assert_eq!(
            flat(&found),
            [
                ("Kind", "object-relational", "relational"),
                ("Since", "1996", "1995")
            ]
        );
        assert_eq!(
            read(&page("A guide to databases", ""), ["postgres", "mysql"]),
            []
        );
        let other = "<tr><th></th><th>Free</th><th>Paid</th></tr>";
        assert_eq!(
            read(&page("MySQL vs PostgreSQL", other), ["mysql", "postgres"]),
            []
        );
        let td = "<tr><td>Kind of</td><td>MySQL 8</td><td>PostgreSQL 16</td></tr>";
        assert_eq!(
            read(&page("MySQL vs PostgreSQL", td), ["mysql", "postgres"]),
            []
        );
    }

    #[test]
    fn long_values_are_cut_only_at_an_end() {
        assert_eq!(
            short("Up to 27 hours of video. It was measured by the maker under its own terms."),
            Some("Up to 27 hours of video".into())
        );
        let run_on = "one long run of words that has no end anywhere and goes on and on";
        assert_eq!(short(run_on), None);
        assert_eq!(
            short("Yes (with an adapter that is sold apart from the phone, in some places)"),
            None
        );
    }
}
