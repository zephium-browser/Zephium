//! Titles, sites and passages the way a person would write them. A results
//! page glues names together, repeats the site and cuts in the middle.

use std::sync::LazyLock;

use regex::Regex;

use crate::words::{capital, clipped, joined, tidy};

/// The longest name of a site that is shown as it is.
const SITE: usize = 28;
const BETWEEN: [&str; 7] = [" | ", " - ", " – ", " — ", " · ", " : ", " • "];

/// Where a shop is and how to call it, "Address: … Phone: …", is no passage on
/// the thing, and mostly another of its shops.
pub(super) fn is_form(text: &str) -> bool {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:^|[.;,·|•]\s*)\p{Lu}[\p{L} ]{2,18}:\s").expect("a pattern")
    });
    NAME.find_iter(text).count() > 1
}

#[test]
fn a_form_is_told_from_a_passage() {
    assert!(is_form(
        "Address: 1 Example St, Town 12345. Phone: 5550100. Website: a.example"
    ));
    assert!(is_form(
        "Adres: ul. Przykładowa 1, Miasto · Telefon: 555 01 00"
    ));
    assert!(!is_form("One thing is sure: it is open. The rest is not."));
    assert!(!is_form(
        "Open: Mon to Fri. It sells what you need for a day outside."
    ));
    assert!(!is_form(""));
}

/// Places where people post, rather than pages about something.
const POSTS: [&str; 10] = [
    "Facebook",
    "Instagram",
    "LinkedIn",
    "Pinterest",
    "Snapchat",
    "Threads",
    "TikTok",
    "X",
    "X (Twitter)",
    "YouTube",
];

/// Places where people talk about something.
const TALK: [&str; 3] = ["Hacker News", "Quora", "Reddit"];

pub fn is_talk(site: &str) -> bool {
    TALK.contains(&site) || is_posts(site)
}

pub fn is_posts(site: &str) -> bool {
    POSTS.contains(&site)
}

/// The same name, with the accents that were left out of the other.
pub(super) fn is_accented(title: &str, name: &str) -> bool {
    let same = |(a, b): (char, char)| a == b || b.is_ascii_alphabetic() && !a.is_ascii();
    title.chars().count() == name.chars().count()
        && title != name
        && title.chars().zip(name.chars()).all(same)
}

/// An encyclopedia says what something is before anything else.
pub fn is_book(site: &str) -> bool {
    matches!(site, "Wikipedia" | "Wikipédia" | "Britannica")
}

/// Whether two passages begin with much the same words, as one text does
/// that was cut in two ways.
pub fn alike(a: &str, b: &str) -> bool {
    let first = |text: &str| -> Vec<String> {
        let words = text.split_whitespace().map(joined);
        words.filter(|w| !w.is_empty()).take(12).collect()
    };
    let (a, b) = (first(a), first(b));
    let shared = a.iter().filter(|word| b.contains(word)).count();
    shared * 2 > a.len()
}

/// A service by the name people use for it.
pub fn service(name: &str) -> &str {
    if name == "X (Twitter)" {
        return "X";
    }
    if name.starts_with("Google Play ") {
        return "Google Play";
    }
    name.strip_prefix("Amazon ")
        .filter(|rest| rest.starts_with("Prime "))
        .unwrap_or(name)
}

/// What stands before those who play in it, in the language of the other
/// labels.
pub fn playing<'a>(mut labels: impl Iterator<Item = &'a str>) -> &'static str {
    let told = labels.find_map(|label| match label {
        "Réalisateur" | "Réalisateurs" | "Réalisatrice" | "Date de sortie" => Some("Avec"),
        "Créateurs du programme" | "Premier épisode" | "Diffuseur" => Some("Avec"),
        "Regisseur" | "Regisseurin" | "Erscheinungsdatum" => Some("Mit"),
        "Reżyser" | "Reżyseria" | "Data premiery" => Some("Występują"),
        _ => None,
    });
    told.unwrap_or("With")
}

/// The passage without the name of its page, which some end with.
pub fn untailed(text: String, title: &str) -> String {
    let tail = text.trim_end_matches('.').rsplit_once(". ");
    match tail {
        Some((said, tail)) if joined(tail) == joined(title) => format!("{said}."),
        _ => text,
    }
}

/// An encyclopedia's words without the marks that led to its notes, as in
/// "Ikea [a]".
pub fn unnoted(text: &str) -> String {
    static NOTE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r" ?\[(?:[a-z]|[0-9]{1,2})\]").expect("a pattern")
    });
    NOTE.replace_all(text, "").into_owned()
}

/// The words without the name of the encyclopedia they were taken from.
pub fn unsigned(text: String) -> String {
    match text.rsplit_once(". ") {
        Some((said, book)) if is_book(book.trim_end_matches('.')) => format!("{said}."),
        _ => text,
    }
}

/// Without little pictures, and with letters that only look like bold or
/// slanted ones as what they are.
fn letters(raw: &str) -> String {
    let plain = |c: char| {
        let at = u32::from(c);
        let (from, first) = match at {
            0x1D400..=0x1D6A3 => ((at - 0x1D400) % 52, 'A'),
            0x1D7CE..=0x1D7FF => return char::from_digit((at - 0x1D7CE) % 10, 10).unwrap_or(c),
            _ => return c,
        };
        let (from, first) = if from < 26 {
            (from, first)
        } else {
            (from - 26, 'a')
        };
        char::from_u32(u32::from(first) + from).unwrap_or(c)
    };
    raw.chars().filter(|c| !emoji(*c)).map(plain).collect()
}

#[test]
fn letters_that_only_look_bold_are_letters() {
    assert_eq!(letters("𝐇𝐄𝐑𝐄 𝘪𝘴 𝟐𝟎"), "HERE is 20");
}

fn emoji(c: char) -> bool {
    matches!(c, '\u{1F000}'..='\u{1FAFF}' | '\u{2600}'..='\u{27BF}' | '\u{FE0E}' | '\u{FE0F}' | '\u{200D}' | '\u{20E3}')
}

/// Some engines only give the address of a site: "stackoverflow.com" is
/// Stack Overflow.
pub(super) fn of_host(raw: &str) -> Option<String> {
    if raw.contains(' ') || !raw.contains('.') {
        return None;
    }
    let told = raw.trim_start_matches("www.").to_owned();
    let raw = raw.to_lowercase();
    // "en.wikipedia.org" is Wikipedia, in one of its languages.
    let raw = match raw.split_once('.') {
        Some((language, rest)) if language.len() == 2 && rest.contains('.') => rest,
        _ => &raw,
    };
    let url = url::Url::parse(&format!("https://{raw}/")).ok()?;
    let host = url.host_str()?.trim_start_matches("www.");
    // Nobody reads "xn--skpiec-x0a.pl".
    let host = match host.contains("xn--") {
        true => &told,
        false => host,
    };
    // Written as more than one word, or known by another name.
    let known = match host {
        "apps.apple.com" => Some("App Store"),
        "developer.mozilla.org" => Some("MDN"),
        "news.ycombinator.com" => Some("Hacker News"),
        "play.google.com" => Some("Google Play"),
        "stackexchange.com" => Some("Stack Exchange"),
        "stackoverflow.com" => Some("Stack Overflow"),
        _ => {
            let known = crate::catalog::exact(crate::words::label(&url));
            let known = known.iter().find(|site| {
                let home = site.url();
                home.is_some_and(|home| crate::matches_site(&url, &home))
            });
            known.map(|site| site.name)
        }
    };
    Some(known.unwrap_or(host).to_owned())
}

/// The name of a site, and who writes there: "YouTube · Lofi Girl" is
/// YouTube, by Lofi Girl.
pub fn site(raw: &str) -> (String, Option<String>) {
    let raw = tidy(raw);
    let raw = raw.replace(" (.gov)", "");
    let raw = raw.trim_matches(|c: char| c.is_whitespace() || matches!(c, '|' | '-' | '·'));
    if let Some((site, by)) = raw.split_once(" · ")
        && !site.is_empty()
        && !by.is_empty()
    {
        return (site.trim().into(), Some(by.trim().into()));
    }
    if let Some(name) = of_host(raw) {
        return (name, None);
    }
    // One of many like it, and then where they all are.
    if let Some((wiki, _)) = raw.split_once(" | ").filter(|(w, _)| w.ends_with(" Wiki")) {
        return (wiki.into(), None);
    }
    if raw.chars().count() <= SITE {
        return (raw.into(), None);
    }
    // A whole motto stands where the name should be. The name ends it after
    // a bar, or begins it.
    let last = raw.rsplit(" | ").next().unwrap_or(raw);
    let short = if last.chars().count() <= SITE {
        last
    } else {
        let end = [" - ", " – ", " — ", ": ", ", "]
            .iter()
            .filter_map(|b| raw.find(b))
            .min();
        &raw[..end.unwrap_or(raw.len())]
    };
    (short.trim().into(), None)
}

/// A title without its site, which stands beside it, and without decoration.
pub fn title(raw: &str, site: &str) -> String {
    let mut title = tidy(&letters(raw));
    // A mark of the ones who wrote it: "[US] Good beginner machine".
    if let Some((mark, rest)) = title.strip_prefix('[').and_then(|t| t.split_once("] "))
        && mark.chars().count() <= 12
        && rest.contains(' ')
    {
        title = rest.to_owned();
    }
    while let Some(at) = title.rfind(" #") {
        if title[at + 2..].contains(' ') {
            break;
        }
        title.truncate(at);
    }
    // Whoever wrote it stands beside it anyway.
    if let Some(at) = title.find(" | by ").filter(|at| *at > 3) {
        title.truncate(at);
    }
    let own = joined(site);
    let says_site = |part: &str| {
        let part_joined = joined(part);
        let (words, of_site) = (part.split(' ').count(), site.split(' ').count());
        !part_joined.is_empty()
            && (part_joined == own
                || part == "Fandom" && site.ends_with(" Wiki")
                || part_joined.len() > 3 && own.contains(&part_joined)
                || own.len() > 3 && part_joined.contains(&own) && words <= of_site + 3)
    };
    while let Some((at, between)) = BETWEEN
        .iter()
        .filter_map(|b| title.rfind(b).map(|at| (at, *b)))
        .max()
    {
        if at < 3 || !says_site(&title[at + between.len()..]) {
            break;
        }
        title.truncate(at);
    }
    // Questions on some sites begin with their subject: "rust - Why does…".
    if joined(site).contains("stack")
        && let Some((tag, rest)) = title.split_once(" - ")
        && !tag.contains(' ')
    {
        title = rest.to_owned();
    }
    if clipped(&title) {
        let cut = title.trim_end_matches(['…', '.', ' ']);
        let mut whole = cut.trim_end_matches([' ', ',', ':', '-', '|', '&']);
        // In the middle of a list it ends with the last one that is whole.
        if whole == cut
            && whole.matches(", ").count() > 1
            && let Some((list, _)) = whole.rsplit_once(", ")
        {
            whole = list;
        }
        // Nor does it end inside brackets.
        if let Some((before, _)) = whole
            .rsplit_once(" (")
            .filter(|(_, rest)| !rest.contains(')'))
        {
            whole = before;
        }
        format!("{whole}…")
    } else {
        let title = title.trim_matches(|c: char| c.is_whitespace() || matches!(c, '|' | '•'));
        // A bar would begin the next line.
        match title.split_once(" | ") {
            Some((name, rest)) if !name.contains(": ") => format!("{name}: {rest}"),
            _ => title.to_owned(),
        }
    }
}

/// The name of a part of `site`. Its address may stand before it, as in
/// "Harbour.example — history".
pub(super) fn part(raw: &str, site: &str) -> String {
    let title = title(raw, site);
    let mut cuts = BETWEEN.iter().filter_map(|b| title.split_once(b));
    match cuts.find(|(address, _)| address.contains('.') && !address.contains(' ')) {
        Some((_, part)) => capital(part),
        None => title,
    }
}

/// What a title says beyond the `name` of what it is about: of "Inception
/// (2010) | Cast, reviews and more" that is the second half.
pub fn more(title: &str, name: &str) -> Option<String> {
    static PARTS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\s[|–—•·:-]\s|:\s|,\s").expect("a pattern")
    });
    static ASIDE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\([^)]*\)|\b(?:19|20)[0-9]{2}\b").expect("a pattern")
    });
    let wanted = joined(name);
    let bare = |part: &str| joined(&ASIDE.replace_all(part, " "));
    let is_name = |part: &str| joined(part) == wanted || bare(part) == wanted;
    // "Apple iPhone 16" is the iPhone 16.
    let is_made = |part: &str| part.split_once(' ').is_some_and(|(_, rest)| is_name(rest));
    let address = |part: &str| part.contains('.') && !part.contains(' ');
    let mut rest = title.trim();
    while let Some(cut) = PARTS.find(rest) {
        let part = &rest[..cut.start()];
        if !is_name(part) && !is_made(part) && !address(part) {
            break;
        }
        rest = &rest[cut.end()..];
    }
    let whole = rest.len() == title.trim().len();
    // "Inception - Film 2010" says nothing that is not known.
    if is_name(rest) || !whole && rest.split_whitespace().count() <= 2 {
        return None;
    }
    (!rest.is_empty()).then(|| capital(rest))
}

/// What an engine writes under a page it may not read.
const SILENT: [&str; 9] = [
    "No information is available for this page.",
    "Brak informacji o tej stronie.",
    "Für diese Seite sind keine Informationen verfügbar.",
    "Aucune information n'est disponible pour cette page.",
    "No hay información disponible sobre esta página.",
    "Nessuna informazione disponibile per questa pagina.",
    "Não há nenhuma informação disponível para esta página.",
    "Er is geen informatie beschikbaar over deze pagina.",
    "Немає інформації про цю сторінку.",
];

/// What a page says of itself, where it says something: a list of codes or
/// figures is nothing to read.
pub fn passage(raw: &str) -> Option<String> {
    let text = tidy(&letters(raw));
    let text = text.trim_start_matches(['•', '·', '-', ' ', '—']);
    let whole = joined(text);
    if SILENT.iter().any(|said| joined(said) == whole) {
        return None;
    }
    let (mut all, mut read) = (0, 0);
    for word in text.split(' ') {
        all += 1;
        read += usize::from(word.chars().filter(|c| c.is_lowercase()).count() > 1);
    }
    // A figure that a word runs into was in a table: "AT&T$799.00Includes".
    static TABLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\p{L}[$€£][0-9]|[$€£][0-9.,]*[0-9]\p{L}|(?:zł|Kč|₴)[0-9]")
            .expect("a pattern")
    });
    // Many ends and little between them are the cells of a table as well.
    let ends = text.matches(". ").count();
    let cells = ends >= 4 && all < 5 * ends;
    // So is the same amount again and again.
    static MONEY: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"[$€£]\s?[0-9][0-9.,]*|[0-9][0-9.,]*\s?[$€£]").expect("a pattern")
    });
    let mut amounts: Vec<&str> = MONEY.find_iter(text).map(|m| m.as_str()).collect();
    let count = amounts.len();
    amounts.sort_unstable();
    amounts.dedup();
    let cells = cells || amounts.len() < count;
    (all >= 5 && read * 2 >= all && !cells && !TABLE.is_match(text)).then(|| {
        // It may break off without saying so.
        if clipped(text) || text.ends_with([',', ';', ':']) {
            format!(
                "{}…",
                text.trim_end_matches(['…', '.', ' ', ',', ';', ':', '|'])
            )
        } else {
            text.to_owned()
        }
    })
}

const MONTHS: [&str; 41] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec", "fév",
    "avr", "mai", "jui", "aoû", "déc", "mär", "okt", "dez", "ene", "abr", "ago", "dic", "gen",
    "mag", "giu", "lug", "set", "ott", "out", "fev", "sty", "lut", "kwi", "maj", "cze", "sie",
    "wrz", "paź",
];

fn is_date(text: &str) -> bool {
    let words: Vec<&str> = text.split(' ').collect();
    let number = |w: &str, most: usize| {
        let w = w.trim_end_matches(',');
        (1..=most).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_digit())
    };
    let month = |w: &str| {
        let w = w.trim_end_matches(['.', ',']).to_lowercase();
        w.chars().count() <= 10 && MONTHS.iter().any(|m| w.starts_with(m))
    };
    // A capital inside a word is the end of a name: "MarkJul 4, 2014".
    let glued = |w: &&str| w.chars().skip(1).any(char::is_uppercase);
    if words.iter().any(glued) {
        return false;
    }
    match words.as_slice() {
        [a, b, year] if number(year, 4) && year.len() == 4 => {
            month(a) && number(b, 2) || number(a, 2) && month(b)
        }
        [n, _, "ago"] => number(n, 2),
        ["Il", "y", "a", n, _] => number(n, 2),
        _ => false,
    }
}

/// What a video says of itself, where all of it came as one line:
/// "How to…YouTube Good HousekeepingMar 3, 2026".
pub struct Glued {
    pub title: String,
    pub by: String,
    pub when: String,
}

pub fn glued(raw: &str) -> Option<Glued> {
    const SITES: [&str; 4] = ["YouTube", "TikTok", "Vimeo", "Dailymotion"];
    let (at, site) = SITES
        .iter()
        .filter_map(|site| {
            let at = raw.rfind(&format!("{site} "))?;
            let before = raw[..at].chars().next_back()?;
            (!before.is_whitespace()).then_some((at, *site))
        })
        .max()?;
    let rest = &raw[at + site.len() + 1..];
    let date = rest
        .char_indices()
        .filter(|(_, c)| c.is_ascii_digit() || c.is_uppercase())
        .map(|(i, _)| i)
        .find(|i| *i > 0 && is_date(rest[*i..].trim_end()))?;
    Some(Glued {
        title: title(&raw[..at], site),
        by: rest[..date].trim().into(),
        when: rest[date..].trim().into(),
    })
}

#[test]
fn what_a_results_page_glued_together_comes_apart() {
    for (raw, by, when) in [
        (
            "The Simplest Way to Clean & Descale a Kettle + TINECO S5 ...YouTube GoCleanCoSep 26, 2025",
            "GoCleanCo",
            "Sep 26, 2025",
        ),
        (
            "INCEPTION - Bande Annonce Officielle (VF)YouTube Warner Bros. France6 janv. 2010",
            "Warner Bros. France",
            "6 janv. 2010",
        ),
        (
            "Percentage Trick: 15% of 80 in Your Head (No Calculator)YouTube VisualFractions1 month ago",
            "VisualFractions",
            "1 month ago",
        ),
        (
            "How To Convert Between Miles And Kilometres Using 5 ...YouTube Maths MarkJul 4, 2014",
            "Maths Mark",
            "Jul 4, 2014",
        ),
        (
            "What Is a 5K in Miles? (5 km to mi)YouTube MagnetsAndMotorsIl y a 1 mois",
            "MagnetsAndMotors",
            "Il y a 1 mois",
        ),
    ] {
        let found = glued(raw).expect(raw);
        assert_eq!((found.by.as_str(), found.when.as_str()), (by, when));
        assert!(!found.title.contains("YouTube"));
    }
    for raw in [
        "How to watch YouTube on a TV",
        "Inception - Regarder le film completARTE.tvil y a 9 heures",
        "YouTube ",
        "",
    ] {
        assert!(glued(raw).is_none(), "{raw}");
    }
}

#[test]
fn a_title_does_not_repeat_its_site() {
    for (raw, by, want) in [
        ("Inception (2010) - IMDb", "IMDb", "Inception (2010)"),
        (
            "Définitions : sérendipité - Dictionnaire de français Larousse",
            "Larousse",
            "Définitions : sérendipité",
        ),
        (
            "rust - Erronous mutable borrow (E0502) when trying to remove and insert ...",
            "stackoverflow.com",
            "Erronous mutable borrow (E0502) when trying to remove and insert…",
        ),
        (
            "What time is it in Tokyo, Japan right now? 🕒",
            "24 timezones",
            "What time is it in Tokyo, Japan right now?",
        ),
        (
            "17 × 23 = ? Solve in SECONDS! #maths #shorts",
            "YouTube",
            "17 × 23 = ? Solve in SECONDS!",
        ),
        ("X", "X", "X"),
        (
            "Inception : Leonardo DiCaprio, Ken Watanabe, Elliot ...",
            "Amazon",
            "Inception : Leonardo DiCaprio, Ken Watanabe…",
        ),
        (
            "All You SHOULD Know Before Going (2026 ...",
            "Tripadvisor",
            "All You SHOULD Know Before Going…",
        ),
    ] {
        assert_eq!(title(raw, by), want);
    }
}

#[test]
fn a_page_says_what_it_is_good_for() {
    let film = |title| more(title, "Inception");
    for (title, want) in [
        ("Inception", None),
        ("Inception (2010)", None),
        ("Inception - Film 2010", None),
        ("Inception (2010) - Christopher Nolan", None),
        ("Watch Inception", Some("Watch Inception")),
        (
            "Inception : explication de la fin, durée et analyse du film",
            Some("Explication de la fin, durée et analyse du film"),
        ),
        (
            "Inception review – the virtual reinvention",
            Some("Inception review – the virtual reinvention"),
        ),
    ] {
        assert_eq!(film(title).as_deref(), want, "{title}");
    }
    let phone = |title| more(title, "iPhone 16");
    assert_eq!(
        phone("Apple iPhone 16: Deals, Prices, Colors, Sizes & Specs").as_deref(),
        Some("Deals, Prices, Colors, Sizes & Specs")
    );
    assert_eq!(phone("Buy iPhone 16").as_deref(), Some("Buy iPhone 16"));
    let person = |title| more(title, "Marie Curie");
    assert_eq!(
        person("Marie Curie | Biography, Nobel Prize, Accomplishments…").as_deref(),
        Some("Biography, Nobel Prize, Accomplishments…")
    );
    assert_eq!(
        person("Marie Curie: Lighting the Way for Women in Science").as_deref(),
        Some("Lighting the Way for Women in Science")
    );
    assert_eq!(
        person("Marie Curie the scientist | Bio, facts & quotes").as_deref(),
        Some("Marie Curie the scientist | Bio, facts & quotes")
    );
    assert_eq!(person("").as_deref(), None);
}

#[test]
fn a_text_is_known_again_and_ends_where_it_ends() {
    let long = "Marie Curie, née le 7 novembre 1867 à Varsovie et morte le 4 juillet 1934";
    let short = "Marie Curie (ou Marie Skłodowska-Curie), née le 7 novembre 1867 à Varsovie";
    assert!(alike(long, short));
    assert!(!alike(
        long,
        "The official site, with tickets and opening hours"
    ));
    let ends = |text: &str| untailed(text.into(), "IKEA");
    assert_eq!(ends("It sells furniture. IKEA."), "It sells furniture.");
    assert_eq!(ends("It sells furniture."), "It sells furniture.");
    assert_eq!(ends("IKEA."), "IKEA.");
    let noted = "IKEA (or Ikea [a]) was founded in 1943[12] in Sweden.";
    let plain = "IKEA (or Ikea) was founded in 1943 in Sweden.";
    assert_eq!(unnoted(noted), plain);
    assert_eq!(service("Google Play Movies & TV"), "Google Play");
    assert_eq!(service("Google Play Films et TV"), "Google Play");
    assert_eq!(
        unsigned("Elle est née à Varsovie. Wikipédia".into()),
        "Elle est née à Varsovie."
    );
    assert_eq!(
        unsigned("It runs on Wikipedia".into()),
        "It runs on Wikipedia"
    );
    assert_eq!(service("Amazon Prime Video"), "Prime Video");
    assert_eq!(service("Amazon Music"), "Amazon Music");
    assert_eq!(service("X (Twitter)"), "X");
    assert_eq!(
        title(
            "The Long Shore: why it stays | by A Name | Pages | Dec, 2026",
            "Medium"
        ),
        "The Long Shore: why it stays"
    );
    assert_eq!(
        title("Harbour Lights Wiki - Fandom", "Harbour Lights Wiki"),
        "Harbour Lights Wiki"
    );
    assert_eq!(part("Harbour.example — history", "Google"), "History");
    assert_eq!(part("Opening hours - Harbour", "Harbour"), "Opening hours");
    assert_eq!(title("[UK] A first boat", "Forum"), "A first boat");
    assert_eq!(playing(["Height", "Réalisateur"].into_iter()), "Avec");
    assert_eq!(playing(std::iter::empty()), "With");
}

#[test]
fn an_address_gets_its_name() {
    let name = |raw| site(raw).0;
    assert_eq!(name("stackoverflow.com"), "Stack Overflow");
    assert_eq!(name("www.github.com"), "GitHub");
    assert_eq!(name("www.rustfaq.org"), "rustfaq.org");
    assert_eq!(name("doc.rust-lang.org"), "doc.rust-lang.org");
    assert_eq!(name("www.Łódka.pl"), "Łódka.pl");
}

#[test]
fn a_motto_is_not_a_name() {
    for (raw, want) in [
        (
            "Bon Appétit: Recipes, Cooking, Entertaining, Restaurants | Bon Appétit",
            "Bon Appétit",
        ),
        ("Futura, le média qui explore le monde", "Futura"),
        ("Paris Je t'aime - Office de Tourisme", "Paris Je t'aime"),
        ("NASA (.gov)", "NASA"),
        ("Harbour Lights Wiki | Fandom", "Harbour Lights Wiki"),
        ("Académie française |", "Académie française"),
    ] {
        assert_eq!(site(raw).0, want);
    }
    assert_eq!(
        site("Reddit · r/ColinAndSamir"),
        ("Reddit".into(), Some("r/ColinAndSamir".into()))
    );
}

#[test]
fn codes_and_figures_are_not_a_passage() {
    assert!(passage("E0502 E0503 E0504 E0505 E0506 E0507 E0508 ...").is_none());
    assert!(passage("iPhone 16, iPhone 16 Plus · 1 019,99 € · 699 € · 699 €").is_none());
    let cells =
        "for 36 months at a rate of 8.16%. Price to buy. Fixed rate. Rate. Interest in all.";
    assert!(passage(cells).is_none());
    let twice = "It is $5/month. With the larger plan you pay $5/month for as long as you stay.";
    assert!(passage(twice).is_none());
    assert_eq!(
        passage("The film follows a teacher from a small town,").as_deref(),
        Some("The film follows a teacher from a small town…")
    );
    assert_eq!(
        passage("E0502 means you changed a value while a reference to it was still in use.")
            .as_deref(),
        Some("E0502 means you changed a value while a reference to it was still in use.")
    );
}
