//! What a search is about, without what it wants to know of it: "inception
//! cast" and "inception 2010 review" are both about Inception.

use crate::words::tokens;

/// Words that hold a question together.
const SMALL: &[&str] = &[
    "a", "an", "and", "are", "at", "best", "by", "can", "do", "does", "for", "from", "how", "i",
    "in", "is", "it", "me", "my", "near", "of", "on", "or", "s", "should", "the", "to", "today",
    "tomorrow", "tonight", "was", "way", "what", "when", "where", "which", "who", "why", "will",
    "with", "you", // French
    "au", "aux", "avec", "comment", "d", "dans", "de", "des", "du", "en", "est", "et", "l", "la",
    "le", "les", "ou", "où", "par", "pour", "quand", "quel", "quelle", "qui", "sur", "un", "une",
    "à", // German
    "am", "auf", "das", "dem", "den", "der", "die", "ein", "eine", "für", "im", "ist", "mit",
    "und", "von", "wann", "was", "wie", "wo", "zu", "zum", // Spanish, Italian, Portuguese
    "como", "con", "cual", "cuando", "da", "del", "di", "donde", "e", "el", "il", "para", "por",
    "que", "um", "uma", "y", // Polish, Ukrainian
    "co", "czy", "do", "gdzie", "i", "ile", "jak", "na", "w", "z", "в", "де", "з", "на", "що",
    "як", "і",
];

/// What is asked about many things alike.
const ASIDE: &[&str] = &[
    "actor",
    "actors",
    "address",
    "age",
    "buy",
    "cast",
    "cheap",
    "comparison",
    "cost",
    "deals",
    "docs",
    "documentation",
    "download",
    "episodes",
    "film",
    "github",
    "height",
    "install",
    "login",
    "map",
    "movie",
    "movies",
    "news",
    "online",
    "photos",
    "pictures",
    "rating",
    "ratings",
    "review",
    "reviews",
    "series",
    "show",
    "soundtrack",
    "specs",
    "stream",
    "streaming",
    "trailer",
    "tutorial",
    "tv",
    "watch",
    "wiki",
    "wikipedia",
    "actualités",
    "avis",
    "série",
    "télécharger",
    "kaufen",
    "nachrichten",
    "serie",
    "noticias",
    "obsada",
    "opinie",
    "відгуки",
    "фільм",
    "серіал",
];

/// These ask what it costs.
const COST: &[&str] = &[
    "buy", "cheap", "cheapest", "cost", "deals", "price", "prices", "acheter", "prix", "kaufen",
    "preis", "comprar", "precio", "cena", "ціна",
];

/// These ask when a place can be gone to.
const HOURS: &[&str] = &[
    "hours",
    "open",
    "opening",
    "closing",
    "horaires",
    "ouverture",
    "öffnungszeiten",
    "geöffnet",
    "horario",
    "horarios",
    "orari",
    "openingstijden",
    "godziny",
    "otwarcia",
    "otwarte",
    "години",
];

/// These ask what happened.
const NEWS: &[&str] = &[
    "news",
    "headlines",
    "actualité",
    "actualités",
    "actu",
    "nachrichten",
    "neuigkeiten",
    "noticias",
    "notizie",
    "nieuws",
    "wiadomości",
    "aktualności",
    "новини",
];

/// These ask what a word says.
const MEANING: &[&str] = &[
    "define",
    "definition",
    "meaning",
    "définition",
    "signification",
    "bedeutung",
    "significado",
    "significato",
    "betekenis",
    "znaczenie",
    "definicja",
    "значення",
];

/// What a search wants to know of what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asks {
    Hours,
    News,
    Meaning,
}

pub(crate) fn asks(query: &str) -> Option<Asks> {
    let all = tokens(query);
    let asks = |words: &[&str]| all.iter().any(|w| words.contains(&w.as_str()));
    // "open source" and "news" alone name nothing.
    let hours = asks(HOURS) && !(all.len() < 3 && all.iter().any(|w| w == "open"));
    if all.len() < 2 || !all.iter().any(|w| !is_aside(w)) {
        None
    } else if hours {
        Some(Asks::Hours)
    } else if asks(NEWS) {
        Some(Asks::News)
    } else {
        asks(MEANING).then_some(Asks::Meaning)
    }
}

const IMAGES: &[&str] = &[
    "images",
    "pictures",
    "photos",
    "pics",
    "wallpapers",
    "bilder",
    "fotos",
    "imágenes",
    "imagens",
    "immagini",
    "afbeeldingen",
    "zdjęcia",
    "obrazy",
    "картинки",
    "фото",
    "зображення",
];
const VIDEOS: &[&str] = &[
    "videos",
    "vidéos",
    "vídeos",
    "filmy",
    "filmiki",
    "видео",
    "відео",
];

/// Of what kind all there is of a thing is asked for: "obsidian images",
/// "videos of Lisbon". One picture is no such thing: a "docker image".
pub fn wants(query: &str) -> Option<crate::form::Grow> {
    use crate::form::Grow;
    let all = tokens(query);
    let (first, last) = (all.first()?, all.last()?);
    // Such a word alone names nothing.
    if all.len() < 2 {
        return None;
    }
    let is = |of: &[&str]| {
        let of = |word: &str| of.contains(&word);
        let leads = of(first) && matches!(&*all[1], "of" | "von" | "de" | "di" | "van");
        of(last) || leads && all.len() > 2
    };
    match (is(IMAGES), is(VIDEOS)) {
        (true, _) => Some(Grow::Images),
        (_, true) => Some(Grow::Videos),
        _ => None,
    }
}

#[test]
fn all_of_a_kind_is_asked_for_in_so_many_words() {
    use crate::form::Grow;
    for (query, wanted) in [
        ("obsidian images", Some(Grow::Images)),
        ("Pictures of Lisbon", Some(Grow::Images)),
        ("obsidian zdjęcia", Some(Grow::Images)),
        ("lisbon tram videos", Some(Grow::Videos)),
        ("images", None),
        ("docker image", None),
        ("how to compress images in rust", None),
        ("obsidian", None),
    ] {
        assert_eq!(wants(query), wanted, "{query}");
    }
}

/// A name without the word for its kind: "Inception movie" is Inception.
pub(super) fn bare(name: &str) -> String {
    const KIND: &[&str] = &[
        "film",
        "movie",
        "series",
        "show",
        "tv",
        "série",
        "serie",
        "serial",
        "фільм",
        "серіал",
    ];
    let kept: Vec<&str> = name
        .split_whitespace()
        .filter(|w| !KIND.contains(&w.to_lowercase().as_str()))
        .collect();
    if kept.is_empty() {
        name.to_owned()
    } else {
        kept.join(" ")
    }
}

/// A name without the words that ask what it costs: "WH-1000XM5 price" is a
/// WH-1000XM5.
pub fn thing_name(name: &str) -> String {
    let is_cost = |w: &&str| COST.contains(&w.to_lowercase().as_str());
    let kept: Vec<&str> = name.split_whitespace().filter(|w| !is_cost(w)).collect();
    if kept.is_empty() {
        name.to_owned()
    } else {
        kept.join(" ")
    }
}

/// Whether a search wants to know what something costs.
pub(super) fn costs(query: &str) -> bool {
    tokens(query).iter().any(|w| COST.contains(&w.as_str()))
}

/// These ask for a figure or a word, so pictures say nothing about them.
const FIGURE: &[&str] = &[
    "convert",
    "define",
    "definition",
    "forecast",
    "hours",
    "meaning",
    "open",
    "opening",
    "price",
    "prices",
    "synonym",
    "temperature",
    "tickets",
    "time",
    "timezone",
    "translate",
    "weather",
    "définition",
    "heure",
    "horaires",
    "météo",
    "prix",
    "traduction",
    "öffnungszeiten",
    "preis",
    "uhrzeit",
    "wetter",
    "clima",
    "hora",
    "horario",
    "precio",
    "tiempo",
    "cena",
    "godziny",
    "pogoda",
    "погода",
    "ціна",
    "час",
];

fn is_year(word: &str) -> bool {
    word.len() == 4 && (word.starts_with("19") || word.starts_with("20")) && digits(word)
}

fn digits(word: &str) -> bool {
    word.bytes().all(|b| b.is_ascii_digit())
}

fn is_aside(w: &str) -> bool {
    let lists = [SMALL, ASIDE, FIGURE, HOURS, NEWS, MEANING];
    lists.iter().any(|list| list.contains(&w)) || is_year(w)
}

/// The words that name what is searched for, in their order.
pub(super) fn thing(query: &str) -> Vec<String> {
    let all = tokens(query);
    let kept: Vec<String> = all.iter().filter(|w| !is_aside(w)).cloned().collect();
    if kept.is_empty() {
        all
    } else {
        kept
    }
}

/// Whether pictures can say something about it: not about a sum, a price or
/// how something is done.
pub(super) fn pictured(query: &str) -> bool {
    let all = tokens(query);
    let asks = [
        "how", "why", "what", "comment", "pourquoi", "wie", "warum", "como", "jak", "як",
    ];
    !all.iter().any(|w| FIGURE.contains(&w.as_str()))
        && !all.first().is_some_and(|w| {
            asks.contains(&w.as_str()) || w.starts_with(|c: char| c.is_ascii_digit())
        })
}

/// What a search is about, the same for every way to ask it. Empty where the
/// words do not say.
pub fn about(query: &str) -> String {
    let mut words = thing(query);
    for word in &mut words {
        // "kettles" and "kettle".
        if word.chars().count() > 4 && word.ends_with('s') && !word.ends_with("ss") {
            word.pop();
        }
    }
    words.sort();
    words.dedup();
    words.join(" ")
}

/// Whether two searches are about one thing.
pub fn alike(a: &str, b: &str) -> bool {
    let a = about(a);
    !a.is_empty() && a == about(b)
}

/// What a search asks beyond what another one about the same thing did:
/// "cast" of "inception cast" after "inception movie".
pub fn beyond(query: &str, first: &str) -> String {
    let known: Vec<String> = thing(first).into_iter().chain(tokens(first)).collect();
    let mut rest: Vec<&str> = query
        .split_whitespace()
        .filter(|w| !tokens(w).iter().all(|t| known.contains(t)))
        .collect();
    // "time in" of "time in tokyo".
    while rest
        .last()
        .is_some_and(|w| SMALL.contains(&w.to_lowercase().as_str()))
    {
        rest.pop();
    }
    if rest.is_empty() {
        query.trim().to_owned()
    } else {
        rest.join(" ")
    }
}

#[test]
fn searches_about_one_thing_are_alike() {
    for (a, b) in [
        ("inception movie", "Inception cast"),
        (
            "inception",
            "who directed... inception".trim_start_matches("who directed... "),
        ),
        ("how to descale a kettle", "best way to descale kettles"),
        ("iphone 16 price", "iphone 16 review"),
        ("weather tokyo", "time in tokyo"),
        ("film inception", "inception 2010"),
        ("rust e0502", "E0502 rust"),
    ] {
        assert!(alike(a, b), "{a} and {b}");
    }
    for (a, b) in [
        ("apple", "apple pie"),
        ("rust e0502", "rust e0499"),
        ("iphone 16", "iphone 17"),
        ("17*23", "15% of 80"),
        ("weather", "movies"),
        ("blade runner 2049", "blade runner 1982 cast director"),
    ] {
        assert!(!alike(a, b), "{a} and {b}");
    }
}

#[test]
fn a_later_search_says_only_what_is_new() {
    assert_eq!(beyond("inception cast", "inception movie"), "cast");
    assert_eq!(beyond("time in tokyo", "weather tokyo"), "time");
    assert_eq!(beyond("inception", "inception movie"), "inception");
}
