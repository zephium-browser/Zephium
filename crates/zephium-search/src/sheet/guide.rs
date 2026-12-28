//! Which page says how something is done, where that is what was asked for.
//! It is only told from the words of the question and of the results: nothing
//! is read before the person wants the steps.

use super::*;

/// How a question for the way to do a thing begins.
const ASKS: &[&str] = &[
    "how to ",
    "how do i ",
    "how do you ",
    "how can i ",
    "how should i ",
    "jak ",
    "wie ",
    "comment ",
    "como ",
    "cómo ",
    "come ",
    "hoe ",
    "hur ",
    "hvordan ",
    "kuinka ",
    "miten ",
    "cum ",
    "nasıl ",
    "как ",
    "як ",
];

/// Words for the doing itself, wherever they stand.
const DOES: &[&str] = &[
    "recipe",
    "recipes",
    "tutorial",
    "instructions",
    "guide",
    "diy",
    "steps",
    "step-by-step",
    "disassembly",
    "teardown",
    "walkthrough",
    "przepis",
    "przepisy",
    "instrukcja",
    "poradnik",
    "krok",
    "rezept",
    "rezepte",
    "anleitung",
    "recette",
    "tutoriel",
    "receta",
    "ricetta",
    "guía",
    "guida",
    "receita",
    "recept",
    "opskrift",
    "рецепт",
    "інструкція",
    "инструкция",
];

/// Whoever writes there tells of it, or shows it, and does not set it down.
const TALKS: &[&str] = &[
    "youtube",
    "youtu",
    "tiktok",
    "instagram",
    "facebook",
    "reddit",
    "quora",
    "pinterest",
    "x",
    "twitter",
    "vimeo",
];

fn asks(query: &str) -> bool {
    ASKS.iter().any(|ask| query.starts_with(ask)) || does(query)
}

fn does(words: &str) -> bool {
    let mut words = words.split(|c: char| !c.is_alphanumeric() && c != '-');
    words.any(|word| DOES.contains(&word))
}

fn talks(page: &Page) -> bool {
    let at = page.at.as_ref().unwrap_or(&page.url);
    let host = at.host_str().unwrap_or_default();
    let is_talk = |name: &str| TALKS.contains(&name);
    // A coded link says only by the name of its site where it leads.
    page.by.is_some()
        || page.is_story
        || host.split('.').any(|part| part.len() > 1 && is_talk(part))
        || is_talk(&page.site.to_lowercase())
}

/// How many sentences in a row stand there as a list.
fn listed(text: &str) -> usize {
    let is_said = |item: &&str| {
        let item = item.trim();
        item.ends_with(['.', '!', '…']) && item.split(' ').count() >= 4
    };
    text.split('·').filter(is_said).count()
}

/// Two steps that count, one after the other: "Step 1 … ; Step 2 …".
fn counts(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    let number = |i: usize| {
        let number = words.get(i + 1)?.trim_end_matches([':', '.', ')', ',']);
        number.parse::<usize>().ok()
    };
    let one = (0..words.len())
        .find(|i| number(*i) == Some(1) && words[*i].chars().all(char::is_alphabetic));
    one.is_some_and(|one| {
        let is_two = |i: usize| words[i].eq_ignore_ascii_case(words[one]) && number(i) == Some(2);
        (one + 1..words.len()).any(is_two)
    })
}

/// How far down the list one is still looked for.
const NEAR: usize = 6;

/// The page to read the steps from, if one of them seems to have any. Two
/// things have to speak for it: that the way to do it was asked for, that the
/// page is called so, or that its steps can be seen in the results already.
pub fn guide(query: &str, sheet: &Sheet, left_out: impl Fn(&Page) -> bool) -> Option<usize> {
    let query = query.trim().to_lowercase();
    let asked = usize::from(asks(&query));
    let speaks = |page: &Page| {
        let title = page.title.to_lowercase();
        let text = page.text.as_deref().or(page.good.words.as_deref());
        let text = text.unwrap_or_default().to_lowercase();
        let called = usize::from(asks(&title) || does(&title) || title.contains(" how to "));
        let shown = match (counts(&text), listed(&text)) {
            (true, _) => 2,
            (_, 2..) => 1 + asked,
            _ => 0,
        };
        asked + called + shown
    };
    let pages = sheet.pages.iter().enumerate().take(NEAR);
    let pages = pages.filter(|(_, page)| page.ask.is_none() && !talks(page) && !left_out(page));
    let best = pages.map(|(i, page)| (speaks(page), i));
    // Of two that speak as clearly the engine's first one is meant.
    let best = best.reduce(|a, b| if b.0 > a.0 { b } else { a });
    best.filter(|(speaks, _)| *speaks >= 2).map(|(_, i)| i)
}

#[cfg(test)]
mod tests {
    use super::super::good::found as page;
    use super::*;

    fn of(query: &str, pages: Vec<Page>) -> Option<usize> {
        let sheet = Sheet {
            pages,
            ..Sheet::default()
        };
        guide(query, &sheet, |_| false)
    }

    #[test]
    fn the_steps_are_offered_from_the_page_that_has_them() {
        let talk = || page("youtube", "How to fold a boat", "");
        let shop = || page("shop", "Paper boats, 12 pieces", "In stock · Free delivery");
        let own = || page("fold", "How To Fold A Boat | Fold", "");
        assert_eq!(
            of("how to fold a boat", vec![talk(), shop(), own()]),
            Some(2)
        );
        // An office lists what to do and calls it nothing.
        let office = page(
            "office",
            "Get a card",
            "What to do · Take the form from our page. · Fill in every line of it. · Bring it to us.",
        );
        assert_eq!(of("jak wyrobić kartę", vec![shop(), office]), Some(1));
        // Steps that can be seen are offered to whoever did not ask how.
        let steps = page(
            "mend",
            "Phone 9",
            "Step 1 Take off the back ; Step 2 Lift the screen",
        );
        assert_eq!(of("phone 9 battery", vec![shop(), steps]), Some(1));
        assert_eq!(
            of(
                "flat bread recipe",
                vec![page("cook", "Flat bread recipe", "")]
            ),
            Some(0)
        );
    }

    #[test]
    fn nothing_is_offered_where_nothing_speaks_for_steps() {
        let page = |title: &str, text: &str| page("a", title, text);
        assert_eq!(
            of(
                "how to fold a boat",
                vec![page("Boats", "All about boats.")]
            ),
            None
        );
        assert_eq!(
            of("best boats", vec![page("Buying guide: boats", "")]),
            None
        );
        assert_eq!(
            of("jak wysoki jest dąb", vec![page("Dąb", "Drzewo.")]),
            None
        );
        assert_eq!(
            of("boat 1 or boat 2", vec![page("Boats", "Boat 1 and boat 3")]),
            None
        );
        assert_eq!(of("", vec![]), None);
    }

    #[test]
    fn a_page_that_had_none_gives_way_to_the_next() {
        let pages = vec![
            page("a", "How to fold a boat", ""),
            page("b", "Fold a boat: a guide", ""),
        ];
        let sheet = Sheet {
            pages,
            ..Sheet::default()
        };
        let next = guide("how to fold a boat", &sheet, |page| page.site == "a");
        assert_eq!(next, Some(1));
    }
}
