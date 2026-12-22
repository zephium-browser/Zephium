//! Whether what an answer offers to buy can be bought today, by the words
//! the page that gives its price has beside that price.
use super::layout::Thing;
use super::written::{spoken, Pages};
use crate::workspace::money::prices;

/// Said of a thing that nobody can order now, as shops write it.
const GONE: &[&str] = &[
    "sold out",
    "out of stock",
    "currently unavailable",
    "temporarily unavailable",
    "no longer available",
    "discontinued",
    "ausverkauft",
    "nicht verfügbar",
    "nicht lieferbar",
    "nicht mehr lieferbar",
    "nicht mehr erhältlich",
    "épuisé",
    "rupture de stock",
    "indisponible",
    "agotado",
    "no disponible",
    "esaurito",
    "non disponibile",
    "esgotado",
    "indisponível",
    "uitverkocht",
    "niet leverbaar",
    "niedostępny",
    "wyprzedane",
    "нет в наличии",
    "немає в наявності",
];
/// Said of one that somebody had before.
const USED: &[&str] = &[
    "refurbished",
    "renewed",
    "pre-owned",
    "second hand",
    "second-hand",
    "used from",
    "used, ",
    "(used)",
    "gebraucht",
    "generalüberholt",
    "d'occasion",
    "reconditionné",
    "reacondicionado",
    "ricondizionato",
    "usato",
    "używany",
];

/// How far from a price its page still speaks of it.
const BESIDE: usize = 90;
/// How close two prices of one thing stand.
const TOGETHER: usize = 12;

/// Where the last line or sentence of `text` begins.
fn line(text: &str) -> usize {
    let ends = ["\n", ". ", "|"];
    ends.iter()
        .filter_map(|e| text.rfind(e).map(|at| at + e.len()))
        .max()
        .unwrap_or(0)
}

/// Whether the page this thing's price is from offers it today, and new
/// unless they asked for a used one. A page that says nothing offers it.
pub(super) fn sold(thing: &Thing, pages: &Pages, used: bool) -> bool {
    let Some(price) = thing.price() else {
        return true;
    };
    let Some(page) = price.page().and_then(|n| pages.get(n)) else {
        return true;
    };
    let said = spoken(price.words());
    let Some((_, _, asked)) = prices(&said).next() else {
        return true;
    };
    let text = page.text.as_str();
    let mut all: Vec<(usize, usize, bool)> = Vec::new();
    for (found, _, value) in prices(text) {
        let at = found.as_ptr() as usize - text.as_ptr() as usize;
        match all.last_mut() {
            // "€829" is not once more the "829" inside it.
            Some((_, end, _)) if at < *end => {}
            // The old price beside the new one: both are of one thing.
            Some((_, end, ours)) if at - *end < TOGETHER && line(&text[*end..at]) == 0 => {
                *end = at + found.len();
                *ours |= value == asked;
            }
            _ => all.push((at, at + found.len(), value == asked)),
        }
    }
    let name = thing.name.split_whitespace().next().unwrap_or_default();
    let mut offered = None;
    for (i, &(at, end, ours)) in all.iter().enumerate() {
        if !ours {
            continue;
        }
        // From the line of its name, or its own, up to the line of the next.
        let least = i.checked_sub(1).map_or(0, |i| all[i].1);
        let from = text.ceil_char_boundary(at.saturating_sub(BESIDE).max(least));
        let before = &text[from..at];
        let from = from
            + before
                .rfind(name)
                .map_or(line(before), |n| line(&before[..n]));
        let to = text.floor_char_boundary((end + BESIDE).min(text.len()));
        let to = match all.get(i + 1) {
            Some(next) if next.0 <= to => end + line(&text[end..next.0]),
            _ => to,
        };
        let beside = text[from..to].to_lowercase();
        let says = |words: &[&str]| words.iter().any(|w| beside.contains(w));
        offered = Some(offered == Some(true) || !says(GONE) && (used || !says(USED)));
    }
    offered.unwrap_or(true)
}

/// Whether they asked for one that somebody had before.
pub(super) fn wants_used(request: &str) -> bool {
    let request = request.to_lowercase();
    let says = |w: &&str| request.contains(w.trim_matches([',', ' ', '(', ')']));
    USED.iter().any(|w| says(w)) || request.split_whitespace().any(|w| w == "used")
}

#[cfg(test)]
mod tests {
    use super::super::layout::{Layout, Stands};
    use super::super::written::{read, tests::page, Pages};
    use super::super::*;

    fn names(text: &str, request: &str) -> (Vec<String>, Option<usize>, Vec<String>) {
        let sources = [page("https://shop.example/list", text, true)];
        let words = "# Take the Alpha\n\nIt is quiet.\n\n| | Price | Noise |\n|---|---|---|\n| **Alpha** [1] | €499 | low |\n| Beta [1] | €299 | low |\n| Gamma [1] | €199 | high |";
        let mut answer = Answer::default();
        let parts = read(words, &Pages::new(&sources, request));
        answer.write(parts).unwrap();
        let gone = layout::unsold(answer.blocks(), &sources, request);
        let laid = Layout::of(answer.blocks(), &sources, request);
        let Stands::Choice { things, pick, .. } = laid.stands else {
            panic!("no choice")
        };
        (things.into_iter().map(|t| t.name).collect(), pick, gone)
    }

    #[test]
    fn what_nobody_sells_today_is_no_choice() {
        let all = names("Alpha €499 in stock. Beta €299. Gamma €199.", "a fan");
        assert_eq!(
            all,
            (
                vec!["Alpha".into(), "Beta".into(), "Gamma".into()],
                Some(0),
                vec![]
            )
        );
        // The word stands beside the price of another one.
        let one = names(
            "Alpha €499 in stock. Beta €299 Sold out. Gamma €199.",
            "a fan",
        );
        assert_eq!(
            one,
            (
                vec!["Alpha".into(), "Gamma".into()],
                Some(0),
                vec!["Beta".into()]
            )
        );
        // Only the writer can take back what the head says to take.
        let used = "Alpha (Renewed) €499. Beta €299. Gamma €199.";
        let (all, _, gone) = names(used, "a fan");
        assert_eq!((all.len(), gone), (3, vec!["Alpha".to_owned()]));
        assert!(names(used, "a used fan").2.is_empty());
        // Sold out in one shop, and on sale in the next line.
        let two = "Alpha €499 sold out. Beta €299. Gamma €199. Alpha €499 in stock.";
        assert_eq!(names(two, "a fan").0.len(), 3);
        // One line for each thing said of it, and an old price beside the new.
        let lines = "Alpha\nIn stock\n€499\nBeta\n€299 €399\nSold out\nGamma\nRefurbished\n€199";
        assert_eq!(
            names(lines, "a fan").2,
            vec!["Beta".to_owned(), "Gamma".to_owned()]
        );
    }
}
