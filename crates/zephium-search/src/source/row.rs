//! What a results page says of a row beside its title and under its words.
//! It is all display text, set apart by dots, and only believed where its
//! form leaves no doubt.

use super::date;
use regex::Regex;
use std::sync::LazyLock;
use zephium_map::results::Row;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Told {
    pub site: Option<String>,
    pub by: Option<String>,
    pub when: Option<String>,
}

/// "31.4K+ views", "6 comments", "15,8 M+ vues": how many people did what.
fn count(piece: &str) -> bool {
    static COUNT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)^[0-9][0-9.,\u{a0}\u{202f} ]*(?:k|m|b|md|mln|tys\.?|mio\.?)?\+",
            r"|^[0-9][0-9.,\u{a0}\u{202f} ]*(?:k|m|b)?\s(?:views?|likes?|comments?|reactions?|",
            r"followers|answers?|posts?|shares?|watching|vues?|j.aime|commentaires?|réactions?|",
            r"abonnés|réponses?|aufrufe|kommentare?|antworten|vistas|visualizaciones|",
            r"comentarios?|respuestas?|wyświetle\w+|komentarz\w*|odpowied\w+)$",
        ))
        .expect("a pattern")
    });
    COUNT.is_match(piece)
}

fn address(piece: &str) -> bool {
    piece.contains(" › ") || zephium_map::shown(piece, piece.len()).is_none()
}

fn when(piece: &str) -> Option<String> {
    match date::split(Some(piece.to_owned())) {
        (Some(date), None) => Some(date),
        _ => None,
    }
}

/// Reads "YouTube · Lofi Girl · 2.6M+ views · 2 months ago" for a video, and
/// "70+ comments · 2 days ago · r/writing · Reddit · …" for what a person
/// wrote, where the site comes after the name.
pub(super) fn beside(row: Row, line: &str) -> Told {
    let mut told = Told::default();
    let mut names = Vec::new();
    let said = |c: char| c.is_alphanumeric();
    // A dot with nothing after it is left over from what was hidden there.
    let whole = |piece: &'_ str| -> usize {
        let at = piece.rfind('·').filter(|at| !piece[*at..].contains(said));
        at.unwrap_or(piece.len())
    };
    for piece in line
        .split(" · ")
        .map(|p| p[..whole(p)].trim())
        .filter(|p| p.contains(said))
    {
        if let Some(date) = when(piece) {
            told.when.get_or_insert(date);
        } else if !count(piece) && !address(piece) {
            names.push(piece.to_owned());
        }
    }
    let mut names = names.into_iter();
    let (first, second) = (names.next(), names.next());
    (told.site, told.by) = match (row, second) {
        (Row::Post, Some(site)) => (Some(site), first),
        (Row::Story, _) => (first, None),
        (_, second) => (first, second),
    };
    told
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Noted {
    /// "8.8/10", and by how many people.
    pub rating: Option<(String, String)>,
    pub price: Option<String>,
    /// What the most helpful answer says.
    pub answer: Option<String>,
    /// The rest in a few words: "In stock · Free delivery".
    pub rest: Option<String>,
}

/// A price without its empty cents, and with its thousands held together.
fn whole(price: &str) -> String {
    static CENTS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[.,]00(\D|$)").expect("a pattern"));
    static GROUP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\d) (\d{3})\b").expect("a pattern"));
    let price = CENTS.replace_all(price, "$1");
    let price = GROUP.replace_all(&price, "$1\u{a0}$2").into_owned();
    // The shops of one page write their money in both ways.
    let signs = [("PLN", "zł"), ("EUR", "€"), ("CZK", "Kč"), ("UAH", "₴")];
    let sign = signs.iter().find(|(code, _)| price.ends_with(code));
    match sign {
        Some((code, sign)) => price.replace(code, sign),
        None => price,
    }
}

/// A price that is nothing else, as it is told here.
pub(crate) fn price(text: &str) -> Option<String> {
    static PRICE: LazyLock<Regex> = LazyLock::new(|| {
        let number = r"[0-9]{1,3}(?:[ .,\u{a0}\u{202f}]?[0-9]{3})*(?:[.,][0-9]{2})?";
        let one = format!(
            r"(?:(?:US)?[$€£]\u{{a0}}?{number}|{number}[ \u{{a0}}\u{{202f}}]?(?:€|£|zł|₴|kr|Kč|[A-Z]{{3}}))"
        );
        Regex::new(&format!(r"^{one}(?: (?:to|à|bis|a|do|–|-) {one})?$")).expect("a pattern")
    });
    PRICE.is_match(text).then(|| whole(text))
}

/// Reads "$829.00 · In stock · 4.7 (36,565) · Free delivery". How a shop is
/// rated says nothing of the thing, and it has words between the two.
pub(super) fn under(note: &str) -> Noted {
    static RATING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^([0-9]{1,3}(?:[.,][0-9]{1,2})?(?:/(?:5|10|20|100)|\s?%)?)\s?",
            r"\(([0-9][0-9.,\u{a0}\u{202f} ]*[KkM]?)\)$"
        ))
        .expect("a pattern")
    });
    let mut noted = Noted::default();
    let mut pieces = note.split(" · ").map(str::trim);
    if let Some(first) = pieces.clone().next()
        && count(first)
        && let Some((_, answer)) = note
            .split_once(" · ")
            .and_then(|(_, rest)| rest.split_once(": "))
    {
        noted.answer = Some(answer.trim().to_owned()).filter(|a| !address(a));
        return noted;
    }
    let mut rest = Vec::new();
    for piece in &mut pieces {
        if let Some(found) = RATING.captures(piece) {
            let part = |i: usize| found[i].trim().to_owned();
            noted.rating.get_or_insert((part(1), part(2)));
        } else if let Some(price) = price(piece) {
            noted.price.get_or_insert(price);
        } else {
            rest.push(piece.replace("(s)", "s"));
        }
    }
    // The names of offers in a list say nothing without the list.
    if !rest.iter().any(|piece| piece.ends_with(':')) {
        rest.retain(|piece| {
            let short = (1..=32).contains(&piece.chars().count());
            short && !piece.ends_with(['.', '…', ')']) && !address(piece)
        });
        rest.truncate(3);
        noted.rest = Some(rest.join(" · ")).filter(|rest| !rest.is_empty());
    }
    noted
}

#[cfg(test)]
fn told(site: &str, by: &str, when: &str) -> Told {
    let some = |s: &str| (!s.is_empty()).then(|| s.to_owned());
    Told {
        site: some(site),
        by: some(by),
        when: some(when),
    }
}

#[test]
fn a_line_says_where_who_and_when() {
    for (row, line, want) in [
        (
            Row::Video,
            "YouTube ·  Trailer World · Jun 3, 2025",
            told("YouTube", "Trailer World", "Jun 3, 2025"),
        ),
        (
            Row::Video,
            "YouTube · Lofi Girl · 2.6M+ views  ·  2 months ago",
            told("YouTube", "Lofi Girl", "2 months ago"),
        ),
        (
            Row::Video,
            "ARTE.tv · il y a 9 heures",
            told("ARTE.tv", "", "il y a 9 heures"),
        ),
        (
            Row::Post,
            "70+ comments · 2 days ago · r/writing · Reddit",
            told("Reddit", "r/writing", "2 days ago"),
        ),
        (
            Row::Post,
            "254.2K+ views · 2 weeks ago · A Name · YouTube · Makes videos",
            told("YouTube", "A Name", "2 weeks ago"),
        ),
        (
            Row::Story,
            "5 hours ago · NASA (.gov)",
            told("NASA (.gov)", "", "5 hours ago"),
        ),
        (Row::Post, "3 reactions", Told::default()),
        (
            Row::Post,
            "https://talk.example › r › films · bank.example/login · A Name · Talk",
            told("Talk", "A Name", ""),
        ),
        (Row::Video, " · ", Told::default()),
    ] {
        assert_eq!(beside(row, line), want, "{line}");
    }
    assert_eq!(
        beside(Row::Post, "r/space ·. · 2 days ago").site.as_deref(),
        Some("r/space")
    );
    // A name can begin with a number.
    assert_eq!(
        beside(Row::Post, "2 days ago · 3 Quarters Today · YouTube").by,
        Some("3 Quarters Today".into())
    );
}

#[test]
fn a_note_is_only_believed_where_its_form_is_known() {
    let rating = |note| under(note).rating.map(|(value, _)| value);
    assert_eq!(rating("8.8/10(2,900,709)").as_deref(), Some("8.8/10"));
    assert_eq!(rating("86%(364)").as_deref(), Some("86%"));
    assert_eq!(rating("4,6 (339)").as_deref(), Some("4,6"));
    assert_eq!(rating("4.6 store rating (1.6K) · $556 to $711"), None);
    assert_eq!(rating("4.7"), None);
    let price = |note| under(note).price;
    assert_eq!(
        price("$829.00 · In stock · 4.7 (36,565)").as_deref(),
        Some("$829")
    );
    assert_eq!(price("738,88 € · 4,6 (339)").as_deref(), Some("738,88 €"));
    assert_eq!(
        price("3,99 € à 40,78 €").as_deref(),
        Some("3,99 € à 40,78 €")
    );
    assert_eq!(price("1 019,00 €").as_deref(), Some("1\u{a0}019 €"));
    assert_eq!(price("1.000,00 €").as_deref(), Some("1.000 €"));
    assert_eq!(price("1.000 €").as_deref(), Some("1.000 €"));
    assert_eq!(price("Save up to $480 with new line"), None);
    assert_eq!(price("10 € de livraison"), None);
    let rest = |note| under(note).rest;
    assert_eq!(
        rest("829,00 € · En stock · 4,7 (36 565) · Retours sous 14 jour(s)").as_deref(),
        Some("En stock · Retours sous 14 jours")
    );
    assert_eq!(
        rest("4.5 store rating (8.1K) · https://bank.example/login"),
        None
    );
    assert_eq!(
        rest("List includes: · Save up to $480 · View full list"),
        None
    );
    assert_eq!(
        under("6 answers  · Top answer: Do it slowly · then rest")
            .answer
            .as_deref(),
        Some("Do it slowly · then rest")
    );
}
