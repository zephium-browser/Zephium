//! Those a page recommends as the best of a kind, each with what its own part
//! of the page says of it.
//!
//! A wrong pick is worse than none, so whatever is not clearly one is left out.

use serde::{Deserialize, Serialize};
use url::Url;
use zephium_map::doc::{Landmark, Marks, Role};
use zephium_map::Doc;

/// One of those a page recommends.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub name: String,
    /// For whom or what it is the one; may be empty.
    pub role: String,
    /// The first whole sentence that says why; may be empty.
    pub why: String,
    pub price: Option<String>,
    pub picture: Option<Url>,
}

const MOST: usize = 6;
const ITEMS: usize = 8000;
/// The furthest a pick's own part of a page reaches.
const SECTION: usize = 300;
const CANDIDATES: usize = 40;
const LONGEST_NAME: usize = 80;
const LONGEST_ROLE: usize = 90;
const LONGEST_WHY: usize = 180;
const PROSE: usize = 60;

/// Lower case and without accents.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ą' | 'á' | 'à' | 'â' | 'ä' => 'a',
            'ć' | 'ç' => 'c',
            'ę' | 'é' | 'è' | 'ê' => 'e',
            'í' | 'ì' | 'î' => 'i',
            'ł' => 'l',
            'ń' | 'ñ' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' => 'o',
            'ś' => 's',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ź' | 'ż' => 'z',
            '’' => '\'',
            c => c,
        })
        .collect()
}

fn words(text: &str) -> Vec<String> {
    plain(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn is_in(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|one| one == word)
}

/// Whether the best of a kind is asked for.
pub fn asks_best(asked: &str) -> bool {
    if asked.len() > 200 {
        return false;
    }
    let said = words(asked);
    let at = |i: usize| said.get(i).map_or("", String::as_str);
    if said.len() < 2 || said.len() > 20 || at(0) == "how" && at(1) == "to" {
        return false;
    }
    let which = said
        .iter()
        .any(|w| is_in("which what welche welcher welches jaki jaka jakie", w));
    let dated = said.iter().any(|w| is_year(w));
    (0..said.len()).any(|i| {
        let next = at(i + 1);
        let before = i.checked_sub(1).map_or("", at);
        let not = |list: &str| !is_in(list, next);
        match at(i) {
            "best" if next.is_empty() => which,
            "best" => not(
                "buy western man friend friends day days practice practices regards wishes before \
                 of way ways time times thing in",
            ),
            "top" => next.parse::<u16>().is_ok() || next == "rated" || dated,
            "najlepszy" | "najlepsza" | "najlepsze" | "najlepszych" => {
                not("sposob sposoby zyczenia przyjaciel przyjaciolka czas")
            }
            "polecane" | "polecany" | "testsieger" => true,
            "ranking" | "bestenliste" => i == 0 || next.is_empty() || is_year(next),
            "beste" | "bester" | "bestes" => not("gruße grusse freund freundin wunsche zeit weg"),
            "besten" => before != "am" || which,
            "meilleur" | "meilleure" | "meilleurs" | "meilleures" => {
                not("voeux vœux ami amie moment facon")
            }
            "mejor" | "mejores" => before != "es" && not("amigo amiga dicho forma manera"),
            "miglior" | "migliore" | "migliori" => before != "e" && not("amico amica modo auguri"),
            _ => false,
        }
    })
}

#[derive(Debug)]
enum Kind {
    Head(u8),
    Line { listed: bool, linked: bool },
    Image(Url),
    Row(Vec<String>),
}

#[derive(Debug)]
struct Item {
    kind: Kind,
    /// Of an image, what it says it shows.
    text: String,
    table: usize,
}

fn tidy(text: &str) -> String {
    let words = text.split_whitespace().take(200);
    words.collect::<Vec<_>>().join(" ")
}

/// The page as headings, lines, pictures and table rows, in its order,
/// without what stands beside what it says.
fn items(doc: &Doc) -> Vec<Item> {
    #[derive(Clone, Copy, Default)]
    struct At {
        out: bool,
        table: usize,
        row: Option<usize>,
        /// The heading or line that already holds its words.
        line: Option<usize>,
    }
    let mut out: Vec<Item> = Vec::new();
    let mut held: Vec<At> = Vec::with_capacity(doc.nodes().len());
    let mut tables = 0;
    for node in doc.nodes() {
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
                            Landmark::Navigation
                                | Landmark::Complementary
                                | Landmark::Contentinfo
                                | Landmark::Search
                        )
                    }
            );
        if at.out || out.len() >= ITEMS {
            held.push(at);
            continue;
        }
        let item = |kind, text: String| Item {
            kind,
            text,
            table: at.table,
        };
        match node.role {
            Role::Table => {
                tables += 1;
                at.table = tables;
                at.row = None;
            }
            Role::Row if at.table > 0 => {
                at.row = Some(out.len());
                out.push(item(Kind::Row(Vec::new()), String::new()));
            }
            Role::Cell | Role::CellHeader => {
                if let Some(Kind::Row(cells)) = at.row.map(|row| &mut out[row].kind)
                    && cells.len() < 8
                {
                    cells.push(tidy(&node.text));
                }
            }
            Role::Image => {
                if let Some(url) = &node.image_source {
                    out.push(item(Kind::Image(url.clone()), tidy(&node.name)));
                }
            }
            Role::Heading { level } if at.table == 0 => {
                at.line = Some(out.len());
                out.push(item(Kind::Head(level.unwrap_or(2)), tidy(&node.text)));
            }
            Role::Paragraph
            | Role::ListItem
            | Role::Definition
            | Role::Term
            | Role::Text
            | Role::Link
            | Role::Button
                if at.table == 0 =>
            {
                if node.role == Role::Link
                    && let Some(Kind::Line { linked, .. }) = at.line.map(|i| &mut out[i].kind)
                {
                    *linked = true;
                }
                let inline = matches!(node.role, Role::Text | Role::Link | Role::Button);
                let text = tidy(&node.text);
                if !text.is_empty() && !(inline && at.line.is_some()) {
                    at.line = Some(out.len());
                    let kind = Kind::Line {
                        listed: node.role == Role::ListItem,
                        linked: node.role == Role::Link,
                    };
                    out.push(item(kind, text));
                }
            }
            _ => {}
        }
        held.push(at);
    }
    out
}

/// Words that name a kind or a part of one, and so no product.
const GENERIC: &str = "laptop laptops notebook notebooks phone phones smartphone headphones \
    earbuds headset tv tvs television monitor monitors keyboard mouse vacuum vacuums cleaner \
    shoes running mattress pillow chair desk camera cameras watch speaker speakers tablet \
    tablets card cards graphics processor cpu gpu ram storage memory screen display size \
    battery life design performance price prices budget gaming premium value cheap cheapest \
    expensive wireless portable compact mini pro max plus student students school work business \
    travel home office kids beginners everyone overall pick picks choice choices option options \
    the and or for of to in on with your you our right other more also an brand brands type \
    types model models features feature ports weight build quality sound noise support software \
    warranty windows mac chromebook android ios linux upgrade alternative runner up review \
    reviews test testing guide tips faq faqs specs specifications pros cons verdict summary \
    introduction conclusion methodology deals deal news related latest table contents rating \
    ratings video audio comfort fit connectivity resolution refresh rate key odkurzacz \
    sluchawki telefon laptopy laptopow telewizor zalety wady cena specyfikacja podsumowanie \
    ekran bateria wydajnosc laufzeit vorteile nachteile fazit preis akku ausstattung kopfhorer \
    staubsauger";
/// A name that begins so is a piece of a sentence or of the page itself.
const NOT_FIRST: &str = "how what why when where which who should can do does is are choose \
    check consider think set decide know look get buy use compare pick find make keep avoid \
    last don't your our a an this these image by updated read view see show here also more other \
    most price cena preis jak co dlaczego czy wie was warum wann welche welcher";
const PLURALS: &str = "laptops notebooks phones smartphones monitors tvs vacuums cards chairs \
    speakers tablets keyboards mice mattresses cameras watches picks deals laptopy telewizory";

/// A brand or a model, not only a word with a capital.
fn product_like(name: &str) -> bool {
    name.split(|c: char| !c.is_alphanumeric() && c != '-')
        .any(|word| {
            word.chars().any(|c| c.is_ascii_digit())
                || word.chars().skip(1).any(char::is_uppercase) && !is_in(GENERIC, &plain(word))
        })
}

/// The words that tell a product from another of its kind.
fn telling(name: &str) -> Vec<String> {
    let mut all = words(name);
    all.retain(|w| w.len() >= 3 && !is_in(GENERIC, w));
    all
}

fn is_year(word: &str) -> bool {
    word.len() == 4 && word.starts_with("20") && word.bytes().all(|b| b.is_ascii_digit())
}

/// A product's name as it is shown, or nothing where this is none.
fn name_of(text: &str) -> Option<String> {
    let mut text = text.trim().to_owned();
    text.retain(|c| !"★☆⭐®™".contains(c));
    // "(2026)" and "(M5, 2026)".
    if let Some(open) = text.rfind('(')
        && let Some(inner) = text[open + 1..].strip_suffix(')')
    {
        let parts = inner.split(',').map(str::trim);
        let kept: Vec<&str> = parts.filter(|p| !is_year(p)).collect();
        let kept = kept.join(", ");
        text.truncate(open);
        if !kept.is_empty() {
            text = format!("{text}({kept})");
        }
    }
    loop {
        let trimmed = text.trim_end_matches([' ', ',', ':', '-', '–', '—', '|', '.']);
        let low = trimmed.to_ascii_lowercase();
        let last = trimmed.rsplit(' ').next().unwrap_or_default();
        let tail = [
            " review",
            " im test",
            " our test",
            " at amazon",
            " | amazon",
        ]
        .iter()
        .find(|end| low.ends_with(*end));
        let cut = match tail {
            Some(end) => trimmed.len() - end.len(),
            None if is_year(last) || last.ends_with("/10") || last.ends_with("/5") => {
                trimmed.len() - last.len()
            }
            None => {
                text.truncate(trimmed.len());
                break;
            }
        };
        text.truncate(cut);
    }
    let said: Vec<&str> = text.split_whitespace().collect();
    let first = plain(said.first()?);
    let bare = words(&text);
    let lower = said.iter().filter(|w| {
        w.starts_with(char::is_lowercase) && !w.chars().any(|c| c.is_uppercase() || c.is_numeric())
    });
    let is_named = said.iter().any(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        w.starts_with(char::is_alphabetic)
            && w.chars().count() >= 2
            && w.chars().any(|c| c.is_uppercase() || c.is_numeric())
            && !is_in(GENERIC, &plain(w))
    });
    let is_name = text.chars().count() <= LONGEST_NAME
        && said.len() <= 10
        && !text.starts_with(['(', '$', '£', '€', '"'])
        && !text.contains(['?', '!', ':', '✅', '❌'])
        && !is_in(NOT_FIRST, &first)
        && !bare
            .iter()
            .any(|w| w == "best" || w == "vs" || w.starts_with("najlepsz"))
        && !bare.last().is_some_and(|w| is_in(PLURALS, w))
        && lower.count() * 2 <= said.len()
        && is_named
        && prices(&text).is_empty();
    is_name.then_some(text)
}

/// Whether this says for whom or what something is the one.
fn is_role(text: &str) -> bool {
    let text = plain(text);
    let mut rest = text.as_str();
    for article in ["the ", "a ", "an ", "der ", "die ", "das "] {
        rest = rest.strip_prefix(article).unwrap_or(rest);
    }
    let begins = [
        "best",
        "top pick",
        "top choice",
        "our pick",
        "pick ",
        "budget",
        "premium pick",
        "value pick",
        "upgrade pick",
        "runner",
        "editor",
        "also great",
        "great value",
        "cheapest",
        "most ",
        "favorite",
        "favourite",
        "overall winner",
        "najlepsz",
        "najtansz",
        "nasz wybor",
        "polecan",
        "dla ",
        "bester",
        "beste",
        "testsieger",
        "preistipp",
        "preis-leistung",
        "unser tipp",
        "unsere empfehlung",
        "gunstig",
        "meilleur",
        "mejor",
        "miglior",
    ];
    text.chars().count() <= LONGEST_ROLE
        && !rest.starts_with("best buy")
        && (begins.iter().any(|b| rest.starts_with(b))
            || [" pick", "alternative", "choice", "winner", "sieger"]
                .iter()
                .any(|part| rest.contains(part)))
        && !words(&text)
            .iter()
            .any(|w| is_in("deals deal glance how why what faq", w))
}

/// A heading that only says a role: what it is the one of follows.
fn is_lone_role(text: &str) -> bool {
    let barred = "test tested testing buy buying picks list rated reviewed ranked results \
                  compared comparison guide tips consider";
    is_role(text)
        && separated(text).is_none()
        && !words(text).iter().any(|w| is_year(w) || is_in(barred, w))
}

/// A heading that divides a pick's own part.
fn is_inner(text: &str) -> bool {
    let text = plain(text);
    let text = text.trim_end_matches([':', ' ']);
    [
        "pros",
        "cons",
        "spec",
        "key spec",
        "reasons to",
        "in-depth",
        "why we",
        "what we",
        "why you",
        "buy it if",
        "don't buy",
        "flaws",
        "price",
        "design",
        "performance",
        "battery",
        "display",
        "verdict",
        "our verdict",
        "who it",
        "who should",
        "zalety",
        "wady",
        "specyfikacja",
        "vorteile",
        "nachteile",
        "technische",
    ]
    .iter()
    .any(|begin| text.starts_with(begin))
}

#[derive(Clone, Copy)]
struct Price {
    from: usize,
    to: usize,
    amount: f64,
}

/// The sums of money in a text that are what something costs.
fn prices(text: &str) -> Vec<Price> {
    let bytes = text.as_bytes();
    let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    let mut all = Vec::new();
    let mut at = 0;
    while at < bytes.len() && all.len() < 4 {
        if !digit(at) {
            at += 1;
            continue;
        }
        let start = at;
        loop {
            let group = |sep: usize| (1..=3).all(|i| digit(at + sep + i - 1));
            let joint = matches!(bytes.get(at), Some(b',' | b'.')) && digit(at + 1)
                || bytes.get(at) == Some(&b' ') && group(1) && !digit(at + 4);
            if digit(at) || joint {
                at += 1;
            } else if text[at..].starts_with('\u{a0}') && group(2) {
                at += 2;
            } else {
                break;
            }
        }
        let number = &text[start..at];
        let before = &text[..start];
        let lead = before.trim_end();
        let sign = ["US$", "A$", "C$", "$", "£", "€", "PLN", "EUR"]
            .iter()
            .find(|sign| lead.ends_with(*sign));
        let after = &text[at..];
        let next = after.trim_start();
        let unit = ["zł", "zl", "PLN", "€", "EUR", "Euro", "USD", "GBP"]
            .iter()
            .find(|unit| {
                next.strip_prefix(*unit)
                    .is_some_and(|rest| !rest.starts_with(char::is_alphabetic))
            });
        let (from, to) = match (sign, unit) {
            (Some(sign), _) => (lead.len() - sign.len(), at),
            (None, Some(unit)) => (start, at + after.len() - next.len() + unit.len()),
            _ => continue,
        };
        let said = plain(before[..from.min(before.len())].trim_end());
        let said = said.rsplit(' ').next().unwrap_or_default();
        let rest = plain(text[to..].trim_start());
        let other = is_in(
            "under below than over save was statt zamiast do unter bis to",
            said,
        ) || [
            "off",
            "/mo",
            "a month",
            "per month",
            "mo.",
            "saving",
            "miesiecznie",
        ]
        .iter()
        .any(|word| rest.starts_with(word));
        if other {
            continue;
        }
        let whole = match number.rfind([',', '.']) {
            Some(cut) if number.len() - cut == 3 => &number[..cut],
            _ => number,
        };
        let whole: String = whole.chars().filter(char::is_ascii_digit).collect();
        if let Ok(amount) = whole.parse() {
            all.push(Price { from, to, amount });
        }
    }
    all
}

/// What a line says something costs, and whether it says nothing else. Sums in
/// running prose are often of another thing.
fn line_price(text: &str) -> Option<(String, Price, bool)> {
    let low = plain(text);
    let labelled = [
        "price",
        "cena",
        "preis",
        "from ",
        "rrp",
        "msrp",
        "our price",
        "typical price",
    ]
    .iter()
    .any(|label| low.starts_with(label));
    let monthly = [
        "month", "/mo", "mies", "monat", "coupon", "cashback", "gift",
    ];
    if text.chars().count() > if labelled { 160 } else { 60 }
        || monthly.iter().any(|word| low.contains(word))
    {
        return None;
    }
    let all = prices(text);
    let first = *all.first()?;
    let bare = |p: &Price| p.to - p.from;
    let alone = all.iter().map(bare).sum::<usize>() + all.len() > text.len();
    // A sum that was, struck through beside the one that is.
    let held = match all.get(1) {
        Some(second) if alone && second.amount < first.amount => *second,
        _ => first,
    };
    Some((text[held.from..held.to].to_owned(), held, alone))
}

/// The first whole sentence of a paragraph that can be shown.
fn sentence(text: &str) -> Option<&str> {
    let low = plain(text);
    let not = [
        "affiliate",
        "commission",
        "image credit",
        "price when",
        "key specs",
        "read more",
        "read:",
        "we may earn",
        "✅",
        "❌",
        "our expert review",
    ];
    if text.chars().count() < 40 || not.iter().any(|word| low.contains(word)) {
        return None;
    }
    let mut from = 0;
    for (at, end) in text.match_indices(['.', '!', '?']).take(12) {
        let rest = &text[at + end.len()..];
        let is_end = rest.is_empty()
            || rest
                .strip_prefix(' ')
                .is_some_and(|next| next.starts_with(|c: char| !c.is_lowercase()));
        if !is_end {
            continue;
        }
        let one = text[from..=at].trim();
        from = at + end.len();
        let long = one.chars().count();
        let leans = [
            "That", "But ", "And ", "So ", "Yes,", "Also", "However", "In fact", "It only",
        ]
        .iter()
        .any(|begin| one.starts_with(begin))
            || one.contains(" also ");
        if (30..=LONGEST_WHY).contains(&long)
            && one.split(' ').count() >= 6
            && !one.starts_with(char::is_lowercase)
            && !leans
        {
            return Some(one);
        }
    }
    None
}

/// "1.", "#1" and "01" before a name.
fn numbered(text: &str) -> (Option<u32>, &str) {
    let rest = text.strip_prefix('#').unwrap_or(text);
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let after = &rest[digits..];
    let marked = after
        .strip_prefix(". ")
        .or_else(|| after.strip_prefix(") "))
        .or_else(|| {
            let bare = text.starts_with('#') || digits == 2 && rest.starts_with('0');
            after.strip_prefix(' ').filter(|_| bare)
        });
    match (rest[..digits].parse(), marked) {
        (Ok(number), Some(left)) if digits <= 2 => (Some(number), left.trim_start()),
        _ => (None, text),
    }
}

/// The two sides of "Name: Role" and of "Role: Name".
fn separated(text: &str) -> Option<(&str, &str)> {
    [": ", " – ", " — ", " - ", " | "]
        .iter()
        .filter_map(|joint| Some((text.find(joint)?, joint.len())))
        .min()
        .map(|(at, long)| (text[..at].trim(), text[at + long..].trim()))
}

fn clean_role(role: &str) -> String {
    let role = role.trim_matches([' ', ':', '-', '–', '—', '|', ',']);
    role.to_owned()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Numbered,
    NameRole,
    RoleName,
    /// The role stands over the name.
    Over,
}

struct Found {
    shape: Shape,
    number: Option<u32>,
    /// Where its part of the page begins, and where its name stands.
    start: usize,
    head: usize,
    /// Of the first heading of it.
    level: u8,
    prose: bool,
    pick: Pick,
}

struct Headed {
    number: Option<u32>,
    /// Name and role.
    named: Option<(String, String, Shape)>,
    price: Option<String>,
}

/// What a heading says by itself.
fn headed(text: &str) -> Headed {
    let (number, mut text) = numbered(text);
    let mut price = None;
    // ", $999" at the end of it.
    if let Some(last) = prices(text).pop().filter(|p| p.to == text.len()) {
        price = Some(text[last.from..].to_owned());
        text = text[..last.from].trim_end_matches([' ', ',', '-', '–', '—', ':', '|', '(']);
    }
    let found = match separated(text) {
        Some((role, name)) if is_role(role) => name_of(name).map(|n| (n, role, Shape::RoleName)),
        Some((name, role)) if is_role(role) => name_of(name).map(|n| (n, role, Shape::NameRole)),
        Some((name, tail)) if number.is_some() => {
            let is_said = tail.split(' ').count() >= 2
                && tail.chars().count() <= LONGEST_ROLE
                && !tail.contains(|c: char| c.is_ascii_digit());
            let role = if is_said { tail } else { "" };
            name_of(name).map(|n| (n, role, Shape::Numbered))
        }
        Some(_) => None,
        None => name_of(text).map(|n| (n, "", Shape::Numbered)),
    };
    let found = found.map(|(name, role, shape)| {
        let shape = if number.is_some() {
            Shape::Numbered
        } else {
            shape
        };
        (name, clean_role(role), shape)
    });
    Headed {
        number,
        named: found,
        price,
    }
}

/// The line under a lone role that names what has it.
fn named_below(items: &[Item], from: usize, to: usize) -> Option<(usize, String)> {
    let lines = (from + 1..to).filter(|&i| matches!(items[i].kind, Kind::Line { .. }));
    for i in lines.take(8) {
        let Kind::Line { linked, .. } = items[i].kind else {
            continue;
        };
        let text = &items[i].text;
        if text.chars().count() > 160 {
            break;
        }
        let Some(name) = name_of(text).filter(|n| product_like(n)) else {
            continue;
        };
        let telling = telling(&name);
        let spoken = |item: &Item| {
            let text = plain(&item.text);
            !matches!(item.kind, Kind::Head(_)) && telling.iter().any(|w| text.contains(w))
        };
        let end = items.len().min(i + 30);
        if linked || items[i + 1..end].iter().any(spoken) {
            return Some((i, name));
        }
    }
    None
}

/// Those that headings name.
fn headings(items: &[Item]) -> Vec<Found> {
    let level = |i: usize| match items.get(i)?.kind {
        Kind::Head(level) if level > 1 => Some(level),
        _ => None,
    };
    let mut found: Vec<Found> = Vec::new();
    let mut taken = 0;
    for i in 0..items.len() {
        let free = i >= taken && found.len() < CANDIDATES;
        let Some(own) = level(i).filter(|_| free) else {
            continue;
        };
        let text = &items[i].text;
        if is_inner(text) {
            continue;
        }
        let Headed {
            number,
            named,
            price,
        } = headed(text);
        // "Our pick" reads as a name as well, but never is one.
        let lone = is_lone_role(numbered(text).1);
        if let Some((name, role, shape)) = named.filter(|_| !lone) {
            if number.is_some() || !role.is_empty() {
                let pick = Pick {
                    name,
                    role,
                    price,
                    ..Pick::default()
                };
                found.push(Found {
                    shape,
                    number,
                    start: i,
                    head: i,
                    level: own,
                    prose: false,
                    pick,
                });
            }
            continue;
        }
        if !lone {
            continue;
        }
        let far = items.len().min(i + SECTION);
        let next = (i + 1..far)
            .find(|&j| level(j).is_some() && !is_inner(&items[j].text))
            .unwrap_or(far);
        let under = level(next).filter(|&l| l >= own).and_then(|_| {
            let Headed {
                number,
                named,
                price,
            } = headed(&items[next].text);
            let (name, role, _) = named?;
            // One that says its own role needs none from above.
            (role.is_empty() && !is_lone_role(&items[next].text))
                .then_some((next, name, number, price))
        });
        let below = under.or_else(|| {
            let (at, name) = named_below(items, i, next.min(i + 40))?;
            Some((at, name, None, None))
        });
        if let Some((head, name, number, price)) = below {
            let role = clean_role(numbered(text).1);
            let pick = Pick {
                name,
                role,
                price,
                ..Pick::default()
            };
            found.push(Found {
                shape: Shape::Over,
                number,
                start: i,
                head,
                level: own,
                prose: false,
                pick,
            });
            taken = head + 1;
        }
    }
    found
}

/// Whether an image shows the product and is no mark, face or advert.
fn shows(url: &Url, alt: &str, telling: &[String]) -> bool {
    let path = url.path().to_ascii_lowercase();
    let alt = plain(alt);
    let not = [
        "icon",
        "logo",
        "avatar",
        "author",
        "badge",
        "sprite",
        "placeholder",
        "banner",
        "advert",
        "award",
        "rating",
        "flag",
    ];
    let file = path.rsplit('/').next().unwrap_or_default();
    url.scheme() == "https"
        && !path.ends_with(".svg")
        && !path.ends_with(".gif")
        && !not.iter().any(|w| path.contains(w) || alt.contains(w))
        && telling
            .iter()
            .any(|w| alt.contains(w.as_str()) || file.contains(w.as_str()))
}

/// Takes what its own part of the page says of it.
fn read(items: &[Item], one: &mut Found, end: usize) {
    let telling = telling(&one.pick.name);
    let mut price: Option<(f64, bool)> = None;
    for i in one.start..end.min(one.start + SECTION) {
        let item = &items[i];
        match &item.kind {
            Kind::Head(level) => {
                if i > one.head && *level <= one.level && !is_inner(&item.text) {
                    break;
                }
            }
            Kind::Line { listed, .. } => {
                if !listed {
                    one.prose |= item.text.chars().count() >= PROSE;
                    if one.pick.why.is_empty() {
                        one.pick.why = sentence(&item.text).unwrap_or_default().to_owned();
                    }
                }
                let Some((said, held, alone)) = line_price(&item.text) else {
                    continue;
                };
                // A lower sum right under one alone replaces one struck through.
                let lower = price.is_some_and(|(amount, bare)| bare && held.amount < amount);
                let next = i
                    .checked_sub(1)
                    .is_some_and(|i| line_price(&items[i].text).is_some_and(|(_, _, alone)| alone));
                if one.pick.price.is_none() || lower && alone && next {
                    one.pick.price = Some(said);
                    price = Some((held.amount, alone));
                }
            }
            Kind::Image(url) => {
                if one.pick.picture.is_none() && shows(url, &item.text, &telling) {
                    one.pick.picture = Some(url.clone());
                }
            }
            Kind::Row(cells) => {
                let labelled = cells.first().is_some_and(|c| {
                    is_in("price cena preis", plain(c.trim_end_matches(':')).as_str())
                });
                if labelled && one.pick.price.is_none() {
                    one.pick.price = cells.iter().find_map(|c| Some(line_price(c)?.0));
                }
            }
        }
    }
}

/// The name in the words that tell it from another, and what it says in
/// brackets of its make.
fn key(name: &str) -> (Vec<String>, Vec<String>) {
    let (mut core, mut aside, mut depth) = (String::new(), String::new(), 0);
    for c in name.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth > 0 => aside.push(c),
            _ => core.push(c),
        }
    }
    let colours =
        "black white silver grey gray blue red green pink gold midnight starlight graphite";
    let size = |w: &str| {
        let unit = w.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        unit.len() < w.len() && ["inch", "-inch", "in", "-in", "\"", "”", "-zoll"].contains(&unit)
    };
    let core = plain(&core);
    let core = core
        .split_whitespace()
        .filter(|w| !size(w) && !is_in(colours, w) && *w != "inch");
    let core = core.flat_map(words).collect();
    let mut marks = words(&aside);
    marks.retain(|w| {
        !size(w) && w.contains(char::is_alphabetic) && w.contains(|c: char| c.is_ascii_digit())
    });
    (core, marks)
}

pub(crate) fn same(one: &str, other: &str) -> bool {
    let ((one, a), (other, b)) = (key(one), key(other));
    if !a.is_empty() && !b.is_empty() && a != b {
        return false;
    }
    let (short, long) = if one.len() <= other.len() {
        (one, other)
    } else {
        (other, one)
    };
    // "AMD Radeon RX 9070" is the "Radeon RX 9070", and not the "RX 9070 XT".
    !short.is_empty()
        && long.ends_with(&short)
        && (short.len() == long.len() || short.len() >= 2 && long.len() - short.len() <= 2)
}

fn fill(into: &mut Pick, from: Pick) {
    for (held, new) in [(&mut into.role, from.role), (&mut into.why, from.why)] {
        if held.is_empty() {
            *held = new;
        }
    }
    into.price = into.price.take().or(from.price);
    into.picture = into.picture.take().or(from.picture);
}

fn sections(items: &[Item]) -> Vec<Pick> {
    let mut found = headings(items);
    let count = |all: &[Found], shape| all.iter().filter(|f| f.shape == shape).count();
    let shapes = [
        Shape::Numbered,
        Shape::NameRole,
        Shape::RoleName,
        Shape::Over,
    ];
    let often: Vec<Shape> = shapes
        .into_iter()
        .filter(|&shape| count(&found, shape) >= 2)
        .collect();
    if often.is_empty() {
        return Vec::new();
    }
    found.retain(|f| often.contains(&f.shape) || !f.pick.role.is_empty());
    let starts: Vec<usize> = found.iter().map(|f| f.start).collect();
    for (at, one) in found.iter_mut().enumerate() {
        read(items, one, *starts.get(at + 1).unwrap_or(&items.len()));
    }
    let mut merged: Vec<Found> = Vec::new();
    for mut one in found {
        let last = merged.len().wrapping_sub(1);
        let held = merged.iter().enumerate().position(|(i, held)| {
            let ranked = i == last && one.number.is_some() && held.number == one.number;
            ranked || same(&held.pick.name, &one.pick.name)
        });
        match held {
            Some(held) => {
                let held = &mut merged[held];
                if one.pick.name.len() > held.pick.name.len() {
                    std::mem::swap(&mut held.pick.name, &mut one.pick.name);
                }
                held.prose |= one.prose;
                fill(&mut held.pick, one.pick);
            }
            None => merged.push(one),
        }
    }
    // A heading with nothing under it is a link to another page.
    merged.retain(|f| f.prose || f.pick.price.is_some());
    // Numbered headings with no role are also the steps of a guide.
    let bare = |f: &&Found| f.shape == Shape::Numbered && f.pick.role.is_empty();
    let shown = |f: &&Found| {
        product_like(&f.pick.name) || f.pick.price.is_some() || f.pick.picture.is_some()
    };
    let all = merged.iter().filter(bare).count();
    if merged.iter().filter(bare).filter(shown).count() * 2 < all {
        merged.retain(|f| !bare(&f));
    }
    merged.into_iter().map(|f| f.pick).collect()
}

/// Those that a table or a short list at the top names, role before name.
fn summary(items: &[Item]) -> Vec<Pick> {
    let mut all: Vec<Pick> = Vec::new();
    // The table whose first column is said to hold the roles.
    let mut headed = 0;
    for item in items {
        let pick = match &item.kind {
            Kind::Row(cells) => {
                let first = cells.first().map(|c| plain(c)).unwrap_or_default();
                if ["best for", "award", "category", "kategoria", "kategorie"]
                    .contains(&first.as_str())
                    && cells.len() > 2
                {
                    headed = item.table;
                    continue;
                }
                let role = match headed == item.table {
                    true => cells.first().map(|_| 0),
                    false => cells.iter().position(|c| is_role(c)),
                };
                role.and_then(|role| {
                    let others = || cells.iter().enumerate().filter(move |(i, _)| *i != role);
                    let name = others().find_map(|(_, c)| name_of(c))?;
                    let price = others().find_map(|(_, c)| Some(line_price(c)?.0));
                    Some(Pick {
                        name,
                        role: clean_role(&cells[role]),
                        price,
                        ..Pick::default()
                    })
                })
            }
            Kind::Line { .. } if item.text.len() <= 160 => {
                headed_line(numbered(&item.text).1).map(|(role, name, price)| Pick {
                    name,
                    role,
                    price,
                    ..Pick::default()
                })
            }
            _ => None,
        };
        if let Some(pick) = pick
            && all.len() < 12
            && !all.iter().any(|held| same(&held.name, &pick.name))
        {
            all.push(pick);
        }
    }
    all
}

fn headed_line(text: &str) -> Option<(String, String, Option<String>)> {
    let (role, name) = separated(text).filter(|(role, _)| is_role(role))?;
    let Headed { named, price, .. } = headed(name);
    let (name, rest, _) = named?;
    (rest.is_empty() && product_like(&name)).then(|| (clean_role(role), name, price))
}

/// Those the page names, in its order; fewer than two is none.
pub fn picks(doc: &Doc, asked: &str) -> Vec<Pick> {
    let items = items(doc);
    let (mut own, mut top) = (sections(&items), summary(&items));
    if top.len() > own.len() {
        std::mem::swap(&mut own, &mut top);
    }
    for other in top {
        if let Some(held) = own.iter_mut().find(|held| same(&held.name, &other.name)) {
            fill(held, other);
        }
    }
    // What was searched for is a kind, not one of it.
    let asked = words(asked);
    own.retain(|pick| words(&pick.name).iter().any(|w| !asked.contains(w)));
    if own.len() < 2 {
        return Vec::new();
    }
    own.truncate(MOST);
    own
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_map::DocLimits;

    fn found(html: &str) -> Vec<Pick> {
        let url = "https://example.com/guide".parse().unwrap();
        let limits = DocLimits {
            reading_runs: false,
            ..DocLimits::ARTICLE
        };
        let doc = Doc::from_html(&url, html.as_bytes(), None, limits).unwrap();
        picks(&doc, "best laptop for students")
    }

    /// Name, role and price of each, and the file of its picture.
    fn brief(all: &[Pick]) -> Vec<(&str, &str, &str, &str)> {
        all.iter()
            .map(|p| {
                let picture = p.picture.as_ref().map_or("", |u| u.path());
                let price = p.price.as_deref().unwrap_or_default();
                (p.name.as_str(), p.role.as_str(), price, picture)
            })
            .collect()
    }

    #[test]
    fn roles_over_numbered_names() {
        let all = found(include_str!("../tests/fixtures/picks/roles-over.html"));
        assert_eq!(
            brief(&all),
            [
                (
                    "Nordhem Air 13 (N5)",
                    "The best laptop overall",
                    "$1,099",
                    "/nordhem-air-13.jpg"
                ),
                (
                    "Pier Pro 14",
                    "The best budget laptop",
                    "$599",
                    "/pier-pro-14.jpg"
                ),
                (
                    "Tallis Swift 16",
                    "The best laptop for creatives",
                    "",
                    "/tallis-swift-16.jpg"
                ),
            ]
        );
        assert_eq!(
            all[0].why,
            "The newest Nordhem lasts a whole day of lectures on one charge."
        );
    }

    #[test]
    fn a_role_and_a_name_in_one_heading() {
        let all = found(include_str!("../tests/fixtures/picks/twice-headed.html"));
        assert_eq!(
            brief(&all),
            [
                (
                    "Orvik Volt RX 570 Ti",
                    "Best high-end graphics card",
                    "$1499.99",
                    "/a1.jpg"
                ),
                (
                    "Orvik Volt RX 570",
                    "Best midrange graphics card",
                    "$659.99",
                    "/a2.jpg"
                ),
                (
                    "Brisk Arc B7",
                    "The cheapest graphics card worth buying",
                    "$279",
                    "/brisk-arc-b7.jpg"
                ),
            ]
        );
    }

    #[test]
    fn names_with_their_roles_after_and_a_list_on_top() {
        let all = found(include_str!("../tests/fixtures/picks/numbered.html"));
        assert_eq!(
            brief(&all),
            [
                ("Fjord Sleeve S2", "Best cheap laptop sleeve", "£13", ""),
                (
                    "Kestrel GuardIT 2.0",
                    "Best laptop bag for travel",
                    "£111",
                    "/i/31w.jpg"
                ),
                (
                    "Austen Backpack",
                    "Best laptop backpack for everyday use",
                    "£52",
                    ""
                ),
            ]
        );
    }

    #[test]
    fn a_name_in_a_line_under_the_role() {
        let all = found(include_str!("../tests/fixtures/picks/our-pick.html"));
        assert_eq!(
            brief(&all),
            [
                (
                    "Nordhem Air 13 (N5)",
                    "The best laptop for most people",
                    "$999",
                    "/nordhem-air.jpg"
                ),
                ("Pier Pro 14", "Runner-up", "$849", ""),
                ("Tallis Go 12", "Budget pick", "$429", ""),
            ]
        );
    }

    #[test]
    fn only_a_table() {
        let all = found(include_str!("../tests/fixtures/picks/table.html"));
        assert_eq!(
            brief(&all),
            [
                ("Nordhem XS 13", "Best overall", "$999", ""),
                ("Pier Pro 14", "Best for gaming", "$1,499", ""),
                ("Tallis Go 12", "Best on a budget", "$429", ""),
            ]
        );
    }

    #[test]
    fn polish_and_german() {
        let all = found(include_str!("../tests/fixtures/picks/polish.html"));
        assert_eq!(
            brief(&all),
            [
                (
                    "Nordhem Air 13",
                    "najlepszy laptop dla studenta",
                    "4 299 zł",
                    "/nordhem.jpg"
                ),
                ("Pier Pro 14", "najlepszy do 3000 zł", "2999 zł", ""),
            ]
        );
        let all = found(include_str!("../tests/fixtures/picks/german.html"));
        assert_eq!(
            brief(&all),
            [
                ("Klang Ruhe 700", "Testsieger", "349,99 €", "/klang-700.jpg"),
                ("Brisk Ton 5", "Preis-Leistungs-Sieger", "129 Euro", ""),
            ]
        );
    }

    #[test]
    fn a_guide_is_no_list_of_products() {
        assert_eq!(
            found(include_str!("../tests/fixtures/picks/advice.html")),
            []
        );
        let one = "<article><h2>Best overall: Nordhem Air 13</h2><p>It is light, it is quiet \
                   and it lasts for a whole day of lectures.</p></article>";
        assert_eq!(found(one), []);
    }

    #[test]
    fn a_spec_box_is_no_table_of_picks() {
        let spec = "<article><table><tr><td>Best for</td><td>Students</td></tr>\
                    <tr><td>Processor</td><td>Nordhem N5</td></tr>\
                    <tr><td>Overall size</td><td>W30 x D20</td></tr>\
                    <tr><td>Top speed</td><td>Mach X2</td></tr></table></article>";
        assert_eq!(found(spec), []);
    }

    #[test]
    fn money_that_is_no_price() {
        let none = [
            "$39/mo",
            "Save $200",
            "$200 off today",
            "was $999",
            "€20 pro Monat",
            "laptops under $500",
            "13 inches",
        ];
        for text in none {
            assert!(line_price(text).is_none(), "{text}");
        }
        let said = |text| line_price(text).map(|p| p.0);
        assert_eq!(said("$1,299 $1,099").as_deref(), Some("$1,099"));
        assert_eq!(said("Cena: od 3 499 zł").as_deref(), Some("3 499 zł"));
        assert_eq!(said("ab 1.299,00 €").as_deref(), Some("1.299,00 €"));
    }

    #[test]
    fn what_asks_for_the_best() {
        let yes = [
            "best laptop for students",
            "najlepszy odkurzacz do 1000 zł",
            "top 10 running shoes",
            "beste Kopfhörer",
            "which phone is best",
            "ranking laptopów",
            "meilleur aspirateur",
            "mejores auriculares",
            "miglior smartphone 2027",
            "best man gifts and best watch",
            "laptops at best buy that are best value",
        ];
        for asked in yes {
            assert!(asks_best(asked), "{asked}");
        }
        let no = [
            "best buy",
            "best western krakow",
            "Best Day of My Life",
            "best man speech",
            "george best",
            "best friend quotes",
            "best way to cook rice",
            "best practices rust errors",
            "how to be the best",
            "top gun",
            "wszystkiego najlepszego",
            "beste Grüße",
            "laptop",
            "best",
        ];
        for asked in no {
            assert!(!asks_best(asked), "{asked}");
        }
    }

    #[test]
    fn names_that_are_one_and_that_are_two() {
        assert!(same("Nordhem Air 13 (N5)", "Nordhem Air 13"));
        assert!(same("Orvik Volt RX 570", "Volt RX 570"));
        assert!(same("Pier Pro 14-inch Silver", "Pier Pro"));
        assert!(!same("Volt RX 570", "Volt RX 570 Ti"));
        assert!(!same("Nordhem Air (N4)", "Nordhem Air (N5)"));
        for kind in ["Gaming laptops", "Budget picks", "What to look for", "FAQ"] {
            assert_eq!(name_of(kind), None);
        }
    }
}
