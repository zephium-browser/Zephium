//! Days off work, school holidays and the Sundays shops are open.

use super::{About, Asked};

/// Countries the calendars know, and what they are called in a search.
const COUNTRIES: &[(&str, &str)] = &[
    ("PL", "poland|polska|polsce|polski|polen|pl"),
    ("DE", "germany|niemcy|niemczech|niemiec|deutschland"),
    ("GB", "uk|u.k|england|anglii|anglia|wielka brytania|wielkiej brytanii|great britain|britain|united kingdom|grossbritannien"),
    ("AT", "austria|austrii|osterreich"),
    ("CH", "switzerland|szwajcaria|szwajcarii|schweiz"),
    ("FR", "france|francja|francji|frankreich"),
    ("IT", "italy|wlochy|wloszech|italien"),
    ("ES", "spain|hiszpania|hiszpanii|spanien"),
    ("PT", "portugal|portugalia|portugalii"),
    ("NL", "netherlands|holandia|holandii|niederlande"),
    ("BE", "belgium|belgia|belgii|belgien"),
    ("CZ", "czechia|czech republic|czechy|czechach|tschechien"),
    ("SK", "slovakia|slowacja|slowacji|slowakei"),
    ("LT", "lithuania|litwa|litwie|litauen"),
    ("HU", "hungary|wegry|wegrzech|ungarn"),
    ("IE", "ireland|irlandia|irlandii|irland"),
];

const REGIONS: &[(&str, &str)] = &[
    ("PL-DS", "dolnoslaskie|dolnoslaskim|dolny slask"),
    ("PL-KP", "kujawsko pomorskie|kujawsko pomorskim|kujawy"),
    ("PL-LB", "lubelskie|lubelskim|lubelszczyzna"),
    ("PL-LU", "lubuskie|lubuskim"),
    ("PL-LD", "lodzkie|lodzkim"),
    ("PL-MA", "malopolskie|malopolskim|malopolska|malopolsce"),
    ("PL-MZ", "mazowieckie|mazowieckim|mazowsze|mazowszu"),
    ("PL-OP", "opolskie|opolskim"),
    ("PL-PD", "podkarpackie|podkarpackim|podkarpacie"),
    ("PL-PK", "podlaskie|podlaskim|podlasie"),
    ("PL-PM", "pomorskie|pomorskim|pomorze"),
    ("PL-SK", "slaskie|slaskim|slask|slasku"),
    ("PL-SL", "swietokrzyskie|swietokrzyskim"),
    (
        "PL-WN",
        "warminsko mazurskie|warminsko mazurskim|warmia|mazury",
    ),
    (
        "PL-WP",
        "wielkopolskie|wielkopolskim|wielkopolska|wielkopolsce",
    ),
    (
        "PL-ZP",
        "zachodniopomorskie|zachodniopomorskim|zachodnie pomorze",
    ),
    ("DE-BB", "brandenburg"),
    ("DE-BE", "berlin"),
    ("DE-BW", "baden wurttemberg|bw"),
    ("DE-BY", "bayern|bavaria|bawaria|bawarii"),
    ("DE-HB", "bremen"),
    ("DE-HE", "hessen"),
    ("DE-HH", "hamburg"),
    ("DE-MV", "mecklenburg vorpommern"),
    ("DE-NI", "niedersachsen"),
    ("DE-NW", "nordrhein westfalen|nrw"),
    ("DE-RP", "rheinland pfalz"),
    ("DE-SH", "schleswig holstein"),
    ("DE-SL", "saarland"),
    ("DE-SN", "sachsen"),
    ("DE-ST", "sachsen anhalt"),
    ("DE-TH", "thuringen"),
    ("GB-SCT", "scotland|szkocja|szkocji|schottland"),
    ("GB-NIR", "northern ireland|irlandia polnocna|nordirland"),
];

/// Words that change nothing about what is asked.
const FILLERS: &[&str] = &[
    "w",
    "we",
    "na",
    "do",
    "dla",
    "o",
    "od",
    "pracy",
    "kiedy",
    "sa",
    "jest",
    "bedzie",
    "beda",
    "sie",
    "jakie",
    "ktore",
    "ile",
    "czy",
    "ten",
    "ta",
    "tym",
    "tych",
    "rok",
    "roku",
    "woj",
    "wojewodztwie",
    "najblizsze",
    "najblizsza",
    "nastepne",
    "nastepna",
    "lista",
    "kalendarz",
    "terminy",
    "termin",
    "daty",
    "in",
    "on",
    "the",
    "of",
    "for",
    "is",
    "are",
    "what",
    "when",
    "which",
    "this",
    "next",
    "year",
    "upcoming",
    "list",
    "calendar",
    "dates",
    "wann",
    "sind",
    "ist",
    "die",
    "der",
    "das",
    "am",
    "im",
    "dieses",
    "jahr",
    "nachste",
    "nachsten",
    "welche",
    "gibt",
    "es",
];

fn codes(asked: &mut Asked, table: &[(&'static str, &str)]) -> Option<&'static str> {
    table.iter().find_map(|(code, names)| {
        let names: Vec<&str> = names.split('|').collect();
        asked.take(&names).then_some(*code)
    })
}

/// The country and region a search is about: named, or else the person's.
fn whereabouts(asked: &mut Asked, own: &str) -> Option<(String, String)> {
    let region = codes(asked, REGIONS);
    let named = codes(asked, COUNTRIES);
    let country = named
        .or_else(|| region.map(|code| &code[..2]))
        .unwrap_or(own);
    let region = region.filter(|code| code.starts_with(country));
    COUNTRIES
        .iter()
        .any(|(code, _)| *code == country)
        .then(|| (country.to_owned(), region.unwrap_or_default().to_owned()))
}

pub(super) fn shops(mut asked: Asked, own: &str) -> Option<About> {
    let named = codes(&mut asked, COUNTRIES);
    let country = named.unwrap_or(own);
    let trading = asked.take(&[
        "niedziele handlowe",
        "niedziela handlowa",
        "niedziele handlowa",
        "handlowe niedziele",
        "handlowa niedziela",
        "trading sunday",
        "trading sundays",
        "sunday trading",
        "shopping sunday",
        "shopping sundays",
        "verkaufsoffene sonntage",
        "verkaufsoffener sonntag",
    ]);
    let shop = asked.take(&["sklepy", "sklep", "shops", "stores"]);
    let sunday = asked.take(&["niedziele", "niedziela", "sunday", "sundays"]);
    asked.take(&[
        "otwarte", "czynne", "otwarty", "open", "dzis", "dzisiaj", "jutro", "today", "tomorrow",
        "tygodniu",
    ]);
    asked.take(FILLERS);
    asked.year();
    // Only Poland's table is kept.
    (country == "PL" && (trading || shop && sunday) && asked.done()).then(|| About::Shops {
        country: country.to_owned(),
    })
}

pub(super) fn school(mut asked: Asked, own: &str) -> Option<About> {
    let winter = asked.take(&[
        "ferie zimowe",
        "winter holidays",
        "school winter break",
        "winterferien",
        "ferie",
    ]);
    let summer = asked.take(&[
        "wakacje szkolne",
        "koniec roku szkolnego",
        "summer holidays",
        "school summer break",
        "sommerferien",
    ]);
    let school = asked.take(&[
        "school holidays",
        "half term",
        "schulferien",
        "ferie szkolne",
    ]);
    // Words that are a journey as often as a school's calendar.
    let vague = asked.take(&["wakacje", "ferien", "holidays"]);
    let asks = asked.take(&["kiedy", "when", "wann", "szkolne", "school"]);
    let year = asked.year();
    let (country, region) = whereabouts(&mut asked, own)?;
    asked.take(&[
        "zaczynaja",
        "zaczyna",
        "start",
        "starts",
        "begin",
        "beginnen",
        "szkola",
        "szkole",
    ]);
    asked.take(FILLERS);
    let pinned = asks || year.is_some() || !region.is_empty();
    let german = vague && country == "DE" && pinned;
    let polish = vague && country == "PL" && asks;
    if !(winter || school || summer && pinned || german || polish) || !asked.done() {
        return None;
    }
    let which = match (winter, summer || polish) {
        (true, _) => "winter",
        (_, true) => "summer",
        _ => "",
    };
    Some(About::School {
        country,
        region,
        which: which.to_owned(),
    })
}

pub(super) fn holidays(mut asked: Asked, own: &str) -> Option<About> {
    let plain = asked.take(&[
        "dni wolne od pracy",
        "dni wolne",
        "swieta panstwowe",
        "swieta ustawowe",
        "swieta wolne od pracy",
        "dlugie weekendy",
        "public holidays",
        "bank holidays",
        "national holidays",
        "gesetzliche feiertage",
        "feiertage",
    ]);
    // Alone these are a feast at home or a journey: a year has to stand with them.
    let vague = asked.take(&["swieta", "holidays"]);
    let year = asked.year();
    let (country, region) = whereabouts(&mut asked, own)?;
    asked.take(FILLERS);
    (asked.done() && (plain || vague && year.is_some())).then_some(About::Holidays {
        country,
        region,
        year,
    })
}
