//! Names, sentences and dates as they are shown.

use crate::Mode;
use std::collections::HashMap;
use url::Url;

/// The words of a search, or of anything it is compared with.
pub fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Letters and figures only, so "WH-1000XM6" and "WH 1000XM6" are the same.
pub fn joined(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Borrow the subject's spelling only when it names the same thing.
/// A question or a filtered search keeps all the words the person typed.
pub fn search_name(query: &str, subject: &str) -> String {
    let query = query.trim();
    let title = if !subject.is_empty()
        && !query.contains(['?', '¿', '？'])
        && joined(query) == joined(subject)
    {
        subject.trim()
    } else {
        query
    };
    // "100 usd to eur" begins with a figure, and stays as it is.
    let mut letters = title.char_indices();
    let Some((at, first)) = letters
        .find(|(_, c)| c.is_alphanumeric())
        .filter(|(_, c)| c.is_alphabetic())
    else {
        return title.to_owned();
    };
    let end = at + first.len_utf8();
    if title[end..]
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .any(char::is_uppercase)
    {
        return title.to_owned();
    }
    let mut name = title[..at].to_owned();
    name.extend(first.to_uppercase());
    name.push_str(&title[end..]);
    name
}

/// Stock messages inserted when a search index cannot quote the page.
pub(crate) fn withheld(text: &str) -> bool {
    let lower = text.to_lowercase();
    [
        "would like to show you a description",
        "site won’t allow us",
        "site won't allow us",
        "no description is available for this page",
        "a description for this result is not available",
        "chcielibyśmy pokazać",
        "witryna nam na to nie pozwala",
        "opis tej strony jest niedostępny",
        "hier sollte eine beschreibung",
        "wir würden ihnen hier gerne eine beschreibung",
        "nous voudrions effectuer une description",
        "nous aimerions vous montrer une description",
        "nos gustaría mostrarte una descripción",
        "nos gustaría mostrarle una descripción",
        "gostaríamos de exibir a descrição",
        "gostaríamos de mostrar uma descrição",
        "vorremmo mostrarti una descrizione",
        "hier zou een beschrijving",
        "мы хотели бы показать здесь описание",
        "ここでは、サイトのオーナーによって",
        "我们想在这里显示说明",
        "저희가 설명을 보여드리려",
    ]
    .iter()
    .any(|phrase| lower.contains(phrase))
}

/// The questions that ask something else than the search did, and than each
/// other. One alone is no list of what people ask.
pub(crate) fn asks_more(query: &str, asked: &[String]) -> Vec<String> {
    // Words that ask, and say nothing of what is asked.
    const ASKS: &str =
        "what which who whom whose how does did do are were will would should could \
        there some any much many most best better good great top really actually considered called \
        type types kind kinds brand brands model models option options one ones difference between \
        recommended recommend buy get choose currently right now today mean meaning definition \
        welche welcher welches wer wie was ist sind beste besten bester bestes gut kaufen marke \
        quel quelle quels quelles est-ce meilleur meilleure meilleurs comment acheter marque \
        cuál cuáles qué quién cómo mejor mejores comprar marca quale quali cosa chi come migliore \
        migliori comprare qual quais melhor melhores czym jaki jaka jakie który która które kto \
        najlepszy najlepsza najlepsze najlepszego kupić marka какой какая какие кто как лучший \
        лучшая лучшие купить який яка які хто найкращий найкраща найкращі купити";
    const STEM: usize = 5;
    let asks: Vec<&str> = ASKS.split_whitespace().collect();
    let says = |text: &str| -> Vec<String> {
        let words = tokens(text).into_iter();
        let words = words.filter(|w| !asks.contains(&w.as_str()) && !crate::tongue::is_small(w));
        let stem = |w: String| {
            let one = w.strip_suffix('s').filter(|one| one.chars().count() > 2);
            one.unwrap_or(&w).chars().take(STEM).collect()
        };
        words.map(stem).collect()
    };
    let adds = |new: &[String], known: &[String]| new.iter().any(|word| !known.contains(word));
    let searched = says(query);
    let mut kept: Vec<(Vec<String>, String)> = Vec::new();
    for question in asked {
        let mut new = says(question);
        new.retain(|word| !searched.contains(word));
        if !new.is_empty() && kept.iter().all(|(had, _)| adds(&new, had)) {
            kept.push((new, question.clone()));
        }
    }
    if kept.len() < 2 {
        return Vec::new();
    }
    kept.into_iter().map(|(_, question)| question).collect()
}

/// Whether `text` speaks of every word searched for.
pub fn names(text: &str, query: &[String]) -> bool {
    if query.is_empty() {
        return false;
    }
    // Camera model prefixes occur in Latin, Greek and spelled-out form.
    let normalized;
    let text = if query
        .iter()
        .any(|q| q.starts_with('a') && q.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
    {
        normalized = text
            .to_lowercase()
            .replace(['α', 'ɑ'], "a")
            .replace("alpha ", "a");
        &normalized
    } else {
        text
    };
    let words = tokens(text);
    let whole = joined(text);
    let long = |q: &String| q.chars().count() >= 4;
    query.iter().all(|q| {
        words.iter().any(|w| w == q || long(q) && w.contains(q.as_str()))
            // "1000XM6" is also written "1000 XM 6".
            || long(q) && q.contains(|c: char| c.is_numeric()) && whole.contains(q.as_str())
    })
}

/// The thing that is meant by the words of a search, without what the mode
/// already says, and the most it may cost.
pub fn asked(query: &str, mode: Mode) -> (String, Option<f32>) {
    let drop: &[&str] = match mode {
        Mode::Shopping => &[
            "price", "prices", "buy", "cheap", "cheapest", "deal", "deals", "sale", "cost", "best",
            "shop",
        ],
        Mode::Companies => &[
            "company",
            "funding",
            "headcount",
            "hiring",
            "careers",
            "jobs",
        ],
        Mode::People => &["who", "is", "was"],
        _ => &[],
    };
    let mut kept: Vec<&str> = Vec::new();
    let mut most = None;
    let mut words = query.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let low = word.to_lowercase();
        let number = |w: &str| {
            let digits = w.trim_matches(['$', '€', '£']).replace(',', "");
            digits.parse::<f32>().ok().filter(|n| *n > 0.)
        };
        if mode == Mode::Shopping
            && matches!(low.as_str(), "under" | "below" | "max")
            && let Some(n) = words.peek().and_then(|w| number(w))
        {
            most = Some(n);
            words.next();
        } else if !drop.contains(&low.as_str()) {
            kept.push(word);
        }
    }
    if kept.is_empty() {
        (query.trim().to_owned(), most)
    } else {
        (kept.join(" "), most)
    }
}

/// `words` the way pages write them: "macbook air m5" is "MacBook Air M5". A
/// headline in English writes every word large, so a plain large letter only
/// counts where sentences have it too, or where none has the word at all and
/// `words` are a name, not a wish like "headphones for flights".
pub fn spelled<'a>(
    words: &str,
    titles: impl Iterator<Item = &'a str>,
    told: impl Iterator<Item = &'a str>,
) -> String {
    type Seen<'a> = HashMap<String, HashMap<&'a str, usize>>;
    let (mut in_titles, mut in_text): (Seen, Seen) = Default::default();
    let mut read = |text: &'a str, is_title: bool| {
        let small = |w: &&str| w.len() >= 4 && w.starts_with(char::is_lowercase);
        let as_heading = is_title && text.split(' ').filter(small).count() < 2;
        let mut counted = std::collections::HashSet::new();
        let mut begins = true;
        for word in text.split(|c: char| !(c.is_alphanumeric() || c == '-')) {
            let from = word.as_ptr() as usize - text.as_ptr() as usize;
            let (before, after) = (&text[..from], &text[from + word.len()..]);
            let first = std::mem::replace(&mut begins, after.starts_with(['.', ':', '?']));
            // A part of an address is always small.
            let goes_on = |c: char| c.is_alphanumeric() || c == '/';
            if before.ends_with('/')
                || after
                    .strip_prefix(['.', '/'])
                    .is_some_and(|a| a.starts_with(goes_on))
            {
                continue;
            }
            let word = word.trim_matches('-');
            let key = word.to_lowercase();
            if word.is_empty() || !counted.insert(key.clone()) {
                begins |= word.is_empty() && first;
                continue;
            }
            let is_own = word.chars().skip(1).any(char::is_uppercase);
            let seen = match is_own || !(first || as_heading) {
                true => &mut in_text,
                false => &mut in_titles,
            };
            *seen.entry(key).or_default().entry(word).or_default() += 1;
        }
    };
    titles.for_each(|title| read(title, true));
    told.for_each(|text| read(text, false));
    let is_wish = |word: &str| ["for", "how", "best", "with", "without"].contains(&word);
    let is_name = !words.split(' ').any(is_wish);
    let one = |word: &str| {
        let key = word.to_lowercase();
        let titled = || in_titles.get(&key).filter(|_| is_name);
        let forms = in_text.get(&key).or_else(titled)?;
        let (best, count) = forms.iter().max_by_key(|(w, n)| (**n, **w))?;
        // One passage may be made of headings.
        let is_own = best.chars().skip(1).any(char::is_uppercase);
        let is_small = !best.starts_with(char::is_uppercase);
        (is_name || is_own || is_small || *count > 1).then(|| (*best).to_owned())
    };
    let words = words.split(' ').map(|w| one(w).unwrap_or(w.to_owned()));
    words.collect::<Vec<_>>().join(" ")
}

pub fn host(url: &Url) -> &str {
    let host = url.host_str().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host)
}

/// The name of a site without its ending: "figma" of "www.figma.com".
pub fn label(url: &Url) -> &str {
    let host = host(url);
    let mut parts = host.rsplit('.');
    let _ending = parts.next();
    match (parts.next(), parts.next()) {
        // co.uk, com.au and the like.
        (Some(short), Some(name)) if short.len() <= 3 && short != "x" => name,
        (Some(name), _) => name,
        _ => host,
    }
}

pub(crate) fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

pub fn clipped(title: &str) -> bool {
    let title = title.trim_end();
    title.ends_with('…') || title.ends_with("...")
}

pub fn tidy(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.replace(" ,", ",").replace(" .", ".");
    // Marks that led to a note, and a space a link left behind.
    let text = text.replace("**", "").replace("*.", ".");
    text.replace(" 's ", "'s ").replace(" ’s ", "’s ")
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A date as it is read: "2026-12-18" is "Dec 18, 2026", and what is already
/// in words stays.
pub fn when(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let mut numbers = raw.get(..10).unwrap_or(raw).split('-');
    if let (Some(y), Some(m)) = (numbers.next(), numbers.next())
        && y.len() == 4
        && let (Ok(y), Ok(m)) = (y.parse::<u16>(), m.parse::<usize>())
        && let Some(month) = MONTHS.get(m.wrapping_sub(1))
    {
        return Some(match numbers.next().and_then(|d| d.parse::<u8>().ok()) {
            Some(day) if (1..=31).contains(&day) => format!("{month} {day}, {y}"),
            _ => format!("{month} {y}"),
        });
    }
    (!raw.is_empty() && raw.chars().count() <= 24).then(|| raw.to_owned())
}

/// A title that was never written for a reader.
pub fn junk(title: &str) -> bool {
    let letters = title.chars().filter(|c| c.is_alphabetic()).count();
    let total = title.chars().count().max(1);
    let shouts = title.matches('!').count() >= 3 || title.contains('#');
    letters * 2 < total
        || letters < 8
        || shouts
        || title.starts_with("www.")
        || title.starts_with("http")
        || title.starts_with(|c: char| !c.is_alphanumeric() && !"\"'“‘$€£¿¡(".contains(c))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_headline_takes_its_letters_from_sentences() {
        let titles = [
            "The Best Headphones for Flights in 2026",
            "Apple MacBook Air M5 Review: The Best Laptop",
            "Where to Eat Sushi in Kraków",
        ];
        let told = [
            "Our favourite headphones for long flights are light. Headphones that fold take less room.",
            "We tried every place for sushi in Kraków.",
            "1. Wave Pro 2: Best Wired One For Long Haul Trips",
        ];
        let write = |words| super::spelled(words, titles.into_iter(), told.into_iter());
        assert_eq!(
            write("best headphones for flights"),
            "best headphones for flights"
        );
        assert_eq!(write("sushi kraków"), "sushi Kraków");
        assert_eq!(write("best laptop review"), "best laptop review");
        assert_eq!(write("headphones for trips"), "headphones for trips");
        // Nobody wrote these in a sentence, or everybody writes them so.
        assert_eq!(write("macbook air review"), "MacBook Air Review");
    }
}

#[test]
fn a_question_that_only_repeats_the_search_is_none() {
    let asks = |query: &str, all: &[&str]| {
        let all: Vec<String> = all.iter().map(|one| (*one).to_owned()).collect();
        asks_more(query, &all)
    };
    let laptop = [
        "Which laptop is the best for a student?",
        "What is the best laptop brand for students?",
        "How much RAM does a student need?",
        "How much RAM do students need in a laptop?",
        "Is a tablet enough for university?",
    ];
    let kept = asks("best laptop for students", &laptop);
    assert_eq!(kept, [laptop[2], laptop[4]]);
    assert!(asks("best laptop for students", &laptop[..2]).is_empty());
    let coffee = ["What is espresso?", "Is espresso stronger than coffee?"];
    assert!(asks("espresso", &coffee).is_empty());
    let film = [
        "Who made Inception?",
        "How long is Inception?",
        "What is Inception?",
    ];
    assert_eq!(asks("inception", &film), film[..2]);
}
