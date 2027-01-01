//! Whether what was found is what was asked for. A wrong picture is worse than
//! none, so whatever is not certain is left out.

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
use zephium_core::thing::Kind;

/// Lower case and without accents, as `data/places.py` writes its spellings.
pub(crate) fn fold(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in text.to_lowercase().chars() {
        match c {
            'ł' => plain.push('l'),
            'ø' => plain.push('o'),
            'đ' => plain.push('d'),
            'ß' => plain.push_str("ss"),
            'æ' => plain.push_str("ae"),
            'œ' => plain.push_str("oe"),
            'ı' => plain.push('i'),
            '’' | 'ʻ' | 'ʼ' => plain.push('\''),
            '-' => plain.push(' '),
            c => plain.push(c),
        }
    }
    plain.nfd().filter(|c| !is_combining_mark(*c)).collect()
}

fn words(text: &str) -> Vec<String> {
    let text: String = fold(text).chars().filter(|c| *c != '\'').collect();
    text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '+' | '#'))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A title without what stands in brackets after it: "Whiplash (2014 film)".
pub(crate) fn bare(title: &str) -> &str {
    match title.rfind(" (") {
        Some(at) if title.ends_with(')') => &title[..at],
        _ => title,
    }
}

/// Words of a place's name that many places share: they set none apart.
const COMMON: &[&str] = &[
    "the",
    "and",
    "old",
    "new",
    "town",
    "city",
    "great",
    "royal",
    "national",
    "saint",
    "san",
    "santa",
    "sao",
    "des",
    "dos",
    "das",
    "del",
    "tower",
    "church",
    "market",
    "castle",
    "temple",
    "shrine",
    "pavilion",
    "bridge",
    "square",
    "museum",
    "park",
    "cathedral",
    "palace",
    "garden",
    "gardens",
    "hall",
    "gate",
    "house",
    "library",
    "bookshop",
    "bookstore",
    "shop",
    "theatre",
    "theater",
    "cafe",
    "restaurant",
    "hotel",
    "street",
    "avenue",
    "fort",
    "monastery",
    "abbey",
    "basilica",
    "chapel",
    "mosque",
    "synagogue",
    "university",
    "statue",
    "monument",
    "beach",
    "river",
    "lake",
    "mount",
    "island",
    "mercado",
    "livraria",
    "igreja",
    "torre",
    "ponte",
    "praca",
    "rua",
    "palacio",
    "jardim",
    "museu",
    "castelo",
    "capela",
    "convento",
    "mosteiro",
    "teatro",
    "cais",
    "largo",
    "kosciol",
    "zamek",
    "wieza",
    "rynek",
    "plac",
    "muzeum",
    "most",
    "ulica",
];
/// What a stop is called, in a description or a title of it.
const STOPS: &str =
    "station|airport|stop|line|stacja|przystanek|lotnisko|linia|*bahnhof|haltestelle|flughafen";
/// The words of a name that show a stop is what is asked for.
const STOP_ASKED: &[&str] = &[
    "station",
    "airport",
    "stop",
    "estacao",
    "gare",
    "aeroporto",
    "stacja",
    "dworzec",
    "lotnisko",
    "bahnhof",
    "flughafen",
];
/// What ends the names an article gives its subject and starts what it says
/// of it.
const VERBS: [&str; 7] = [" is ", " was ", " are ", " to ", " jest ", " ist ", " war "];

/// Whether a page about a place in the same town may be taken for a name that
/// no page carries: its title has at least half of the words that set the name
/// apart, or its opening gives the whole name as one of the subject's own. A
/// stop named after its neighbour is not the neighbour.
pub(crate) fn alike(
    asked: &str,
    near: &str,
    title: &str,
    description: &str,
    opening: &str,
) -> bool {
    let name = words(asked);
    let stop = |text: &str| has(&split(&text.to_lowercase()), STOPS);
    if (stop(title) || stop(description)) && !name.iter().any(|w| STOP_ASKED.contains(&w.as_str()))
    {
        return false;
    }
    let town = words(near);
    let apart: Vec<&String> = name
        .iter()
        .filter(|w| w.chars().count() > 2 && !COMMON.contains(&w.as_str()) && !town.contains(w))
        .collect();
    let title = words(title);
    let shared = apart.iter().filter(|w| title.contains(w)).count();
    // "Vasco da Gama Bridge" is not the "Centro Vasco da Gama".
    let is_other = |w: &&String| COMMON.contains(&w.as_str()) && w.len() > 3 && !name.contains(w);
    if shared < apart.len() && title.iter().any(|w| is_other(&w)) {
        return false;
    }
    if !apart.is_empty() && shared * 2 >= apart.len() {
        return true;
    }
    let name = match name.split_first() {
        Some((first, rest)) if first == "the" => rest,
        _ => &name[..],
    };
    let Some(end) = VERBS.iter().filter_map(|verb| opening.find(verb)).min() else {
        return false;
    };
    name.len() > 1
        && words(&opening[..end])
            .windows(name.len())
            .any(|window| window == name)
}

/// Words that say what sort of thing is meant and are no part of its name.
const SORTS: &[&str] = &[
    "app", "software", "library", "film", "movie", "book", "novel", "game", "album", "song",
    "band", "series", "city", "the",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Match {
    Same,
    /// A wider article that covers what was asked for among others.
    Family,
    No,
}

/// `from` is the name that led to the title, where the source sent one on to
/// another, and `part` whether it was sent to a part of the page only.
pub(crate) fn certain(asked: &str, title: &str, from: Option<&str>, part: bool) -> Match {
    let mut wanted = words(asked);
    let named: Vec<String> = wanted
        .iter()
        .filter(|word| !SORTS.contains(&word.as_str()))
        .cloned()
        .collect();
    if !named.is_empty() {
        wanted = named;
    }
    let whole = words(title);
    let short = words(bare(title));
    let led = from.map(words).unwrap_or_default();
    let there = |word: &String| whole.contains(word) || led.contains(word);
    let digits = |word: &&String| word.chars().any(|c| c.is_ascii_digit());
    let found = wanted.iter().filter(|word| there(word)).count();
    if wanted.is_empty() || !wanted.iter().filter(digits).all(there) || found * 3 < wanted.len() * 2
    {
        return Match::No;
    }
    let missing = !wanted.iter().all(|word| whole.contains(word));
    let extra = short.iter().filter(|word| !wanted.contains(word)).count();
    // Without the source's word for it, a much longer title is another thing.
    if from.is_none() && extra > (wanted.len() / 2).max(1) {
        return Match::No;
    }
    let list = matches!(
        short.first().map(String::as_str),
        Some("list" | "lista" | "liste")
    );
    // "De'Longhi Dedica" sent on to "De'Longhi": its maker, not it.
    let maker =
        missing && !short.is_empty() && wanted.len() > short.len() && wanted.starts_with(&short);
    let model = wanted.iter().filter(digits).any(|w| !whole.contains(w));
    if list || maker || model || (part && missing) {
        Match::Family
    } else {
        Match::Same
    }
}

/// Words a short description of this kind has, and words that rule it out, in
/// English, Polish and German. A star takes any word that ends so, as German
/// joins them.
fn signs(kind: Kind, language: &str) -> (&'static str, &'static str) {
    match (kind, language) {
        (Kind::Film, "en") => (
            "film|movie|miniseries|television series|tv series|web series|sitcom|anime",
            "director|actor|actress|producer|company|festival|award|soundtrack|album|song|score",
        ),
        (Kind::Film, "pl") => (
            "film|serial|miniserial",
            "reżyser|aktor|aktorka|producent|wytwórnia|festiwal|nagroda|album|ścieżka",
        ),
        (Kind::Film, "de") => (
            "*film|*serie|filmdrama|filmkomödie|*thriller",
            "*regisseur|*schauspieler|*schauspielerin|*produzent|*studio|festival|*preis|album|*musik",
        ),
        (Kind::Book, "en") => (
            "novel|book|novella|memoir|comic|manga|play|poem|short story collection|biography|literary work|written work",
            "author|writer|novelist|film|series|award",
        ),
        (Kind::Book, "pl") => (
            "powieść|książka|zbiór opowiadań|poemat|dramat|komiks|nowela|reportaż",
            "pisarz|pisarka|autor|film|serial|nagroda",
        ),
        (Kind::Book, "de") => (
            "*roman|*buch|*novelle|*erzählung|*erzählungen|comic|drama|gedicht",
            "*autor|*autorin|*schriftsteller|*film|*serie|*preis",
        ),
        (Kind::Music, "en") => (
            "album|song|single|band|musician|singer|composer|rapper|opera|symphony|musical group|musical work|duo|songwriter|dj",
            "film|video game|award|festival|label|computer",
        ),
        (Kind::Music, "pl") => (
            "album|singel|piosenka|utwór|zespół|muzyk|piosenkarz|piosenkarka|wokalista|wokalistka|kompozytor|raper|opera|grupa muzyczna",
            "film|gra|nagroda|festiwal|wytwórnia",
        ),
        (Kind::Music, "de") => (
            "*album|*lied|song|single|*band|*musiker|*musikerin|*sänger|*sängerin|*komponist|rapper|*oper|*sinfonie",
            "*film|*spiel|*preis|festival|*label",
        ),
        (Kind::Game, "en") => (
            "video game|game",
            "developer|publisher|company|award|awards|film|console|engine",
        ),
        (Kind::Game, "pl") => ("gra", "producent|wydawca|nagroda|film|konsola"),
        (Kind::Game, "de") => (
            "*spiel",
            "*entwickler|*herausgeber|*unternehmen|*preis|*film|*verleihung|*konsole",
        ),
        // A person is told by a life's years, or by the class they are of.
        (Kind::Person, "en") => (
            "born|human|politician|physicist|writer|actor|actress|singer|footballer|painter|composer|philosopher|scientist|poet|director|musician|entrepreneur|engineer",
            "film|album|song|series|band|university|company|award|war|dynasty",
        ),
        (Kind::Person, "pl") => (
            "ur|polityk|pisarz|pisarka|aktor|aktorka|piosenkarz|piosenkarka|piłkarz|malarz|kompozytor|filozof|poeta|poetka|reżyser|fizyk|fizyczka|uczony|uczona",
            "film|album|serial|zespół|uniwersytet|nagroda|wojna|dynastia",
        ),
        (Kind::Person, "de") => (
            "*politiker|*politikerin|*physiker|*physikerin|*schriftsteller|*schriftstellerin|*schauspieler|*schauspielerin|*sänger|*sängerin|*fußballspieler|*maler|*komponist|*philosoph|*dichter|*regisseur",
            "*film|*album|*serie|*band|universität|*preis|*krieg|*dynastie",
        ),
        (Kind::Place, "en") => (
            "city|town|village|river|mountain|lake|island|country|state|capital|museum|park|castle|tower|bridge|building|region|station|church|square|district|neighbourhood|neighborhood|landmark|monument|beach|palace|cathedral|airport|hotel|restaurant|county|province|valley|sea|peninsula|municipality|bookshop|bookstore|shop|market|library|theatre|theater|garden|zoo|stadium|gallery|cemetery|fountain|gate|fort|fortress|convent|monastery|abbey|basilica|chapel|temple|mosque|synagogue|university|statue|parish|street|avenue|quarter|harbour|cellar|café|cafe|aquarium|waterfall|cave|forest|volcano|hill|bay",
            "film|album|song|band|club|shooting|company|team|festival",
        ),
        (Kind::Place, "pl") => (
            "miasto|wieś|rzeka|góra|szczyt|jezioro|wyspa|państwo|stolica|zamek|wieża|muzeum|park|most|budynek|region|dzielnica|plac|kościół|katedra|pałac|gmina|województwo|dworzec|lotnisko|plaża|zabytek|księgarnia|sklep|targ|teatr|ogród|stadion|galeria|cmentarz|klasztor|bazylika|kaplica|synagoga|uniwersytet|pomnik|ulica|kawiarnia|wodospad|jaskinia|las",
            "film|album|piosenka|zespół|klub",
        ),
        (Kind::Place, "de") => (
            "*stadt|*dorf|*fluss|*berg|*see|insel|*staat|*schloss|*burg|*turm|*museum|*park|*brücke|*gebäude|region|*bauwerk|stadtteil|platz|*kirche|dom|palast|gemeinde|bahnhof|flughafen|strand|*buchhandlung|*markt|*theater|*garten|*stadion|*galerie|*friedhof|*kloster|abtei|*kapelle|*straße|*denkmal|*café|*höhle|wasserfall",
            "*film|*album|*lied|*band|*verein",
        ),
        (Kind::Program, "en") => (
            "software|library|framework|runtime|application|app|programming language|tool|browser|editor|website|web service|service|platform|operating system|program|package|database|compiler|toolkit|engine|social network",
            "company|film|album|song|band",
        ),
        (Kind::Program, "pl") => (
            "oprogramowanie|biblioteka|program|aplikacja|język programowania|przeglądarka|serwis|system operacyjny|framework|edytor|narzędzie",
            "przedsiębiorstwo|firma|film|album|zespół",
        ),
        (Kind::Program, "de") => (
            "*software|*bibliothek|*programm|app|*sprache|*browser|*editor|framework|betriebssystem|*dienst|*anwendung|website",
            "*unternehmen|*film|*album|*band",
        ),
        _ => ("", ""),
    }
}

fn split(description: &str) -> Vec<&str> {
    description
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Whether any of the signs, a word or some in a row, stands among the words.
fn has(words: &[&str], signs: &str) -> bool {
    signs
        .split('|')
        .filter(|sign| !sign.is_empty())
        .any(|sign| {
            let parts: Vec<&str> = sign.split(' ').collect();
            words.windows(parts.len()).any(|window| {
                window
                    .iter()
                    .zip(&parts)
                    .all(|(word, part)| match part.strip_prefix('*') {
                        Some(end) => word.ends_with(end),
                        None => word == part,
                    })
            })
        })
}

/// "(1867–1934)" after a description is a life.
fn years(description: &str) -> bool {
    description.split('(').skip(1).any(|after| {
        let mut after = after.chars();
        after.by_ref().take(4).filter(char::is_ascii_digit).count() == 4
            && after.next() == Some('–')
    })
}

/// Whether the description is one of this kind of thing.
pub(crate) fn fits(kind: Kind, description: &str, language: &str) -> bool {
    let lower = description.to_lowercase();
    let words = split(&lower);
    let (is, is_not) = signs(kind, language);
    ((kind == Kind::Person && years(&lower)) || has(&words, is)) && !has(&words, is_not)
}

/// Whether the description names something this kind is certainly not.
pub(crate) fn excluded(kind: Kind, description: &str, language: &str) -> bool {
    has(&split(&description.to_lowercase()), signs(kind, language).1)
}

/// Kinds whose own word says which of several of one name is meant.
pub(crate) fn tells_apart(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Film | Kind::Book | Kind::Music | Kind::Game | Kind::Program
    )
}

/// Whether a description says it is a town.
pub(crate) fn town(description: &str) -> bool {
    has(
        &split(&description.to_lowercase()),
        "city|town|village|capital|municipality|miasto|wieś|stolica|*stadt|*dorf|gemeinde",
    )
}

/// Kinds that are only taken when the source says they are of them.
pub(crate) fn must_fit(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Film
            | Kind::Book
            | Kind::Music
            | Kind::Game
            | Kind::Person
            | Kind::Place
            | Kind::Program
    )
}

/// Whether a description of this language is enough to refuse a work by.
pub(crate) fn reads(kind: Kind, language: &str) -> bool {
    matches!(kind, Kind::Film | Kind::Book | Kind::Music | Kind::Game)
        && !signs(kind, language).0.is_empty()
}

/// Something that is sold, cooked or lives is not a film or a song that
/// happens to carry its name. Only a description that is plainly a work's,
/// "2014 film" or "album by", rules it out: a film camera is a ware.
pub(crate) fn another(kind: Kind, description: &str, language: &str) -> bool {
    let lower = description.to_lowercase();
    let words = split(&lower);
    let dated = words
        .first()
        .is_some_and(|w| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit()));
    let made = has(&words, "by|autorstwa|von");
    matches!(kind, Kind::Ware | Kind::Dish | Kind::Living)
        && (dated || made)
        && [Kind::Film, Kind::Music, Kind::Game, Kind::Book]
            .into_iter()
            .any(|work| fits(work, description, language))
}

/// Whether the description is one of a series that is watched.
pub(crate) fn series(description: &str) -> bool {
    let lower = description.to_lowercase();
    has(
        &split(&lower),
        "television series|tv series|web series|serial telewizyjny|serial animowany|miniserial|*fernsehserie|miniseries|sitcom|anime",
    )
}

/// What an encyclopedia says first, without how the name is spoken: that
/// stands in signs few can read, and of a sound only the gap is left.
pub(crate) fn unspoken(text: &str) -> String {
    const SOUNDS: &[char] = &[
        'ˈ', 'ˌ', 'ə', 'ɪ', 'ɛ', 'ʊ', 'ʃ', 'ʒ', 'ɐ', 'ɾ', 'ŋ', 'ɑ', 'ɔ', 'ː', 'ʁ', 'ɡ',
    ];
    let Some((open, close)) = text
        .find('(')
        .and_then(|open| Some((open, open + text[open..].find(')')?)))
    else {
        return text.to_owned();
    };
    let inside = &text[open + 1..close];
    let mut said = String::with_capacity(inside.len());
    let mut rest = inside;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((_, after)) = after.split_once(']') else {
            break;
        };
        said.push_str(before);
        rest = after;
    }
    said.push_str(rest);
    let is_told = |part: &&str| {
        let part = part.trim();
        !part.is_empty() && !part.ends_with(':') && !part.contains(SOUNDS)
    };
    // Dates have commas of their own.
    let parts = || said.split(';').flat_map(|part| part.split(", "));
    if inside == said && parts().all(|part| is_told(&part)) {
        return text.to_owned();
    }
    let told: Vec<&str> = parts().filter(is_told).map(str::trim).collect();
    let before = text[..open].trim_end();
    let after = &text[close + 1..];
    match told.is_empty() {
        true => format!("{before}{after}"),
        false => format!("{before} ({}){after}", told.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_a_name_is_spoken_is_left_out() {
        assert_eq!(
            unspoken("Espresso ( , Italian: [eˈsprɛsso]) is coffee (strong)."),
            "Espresso is coffee (strong)."
        );
        assert_eq!(
            unspoken("Lisbon ( LIZ-bən; Portuguese: Lisboa [liʒˈβoɐ]) is a city."),
            "Lisbon (Portuguese: Lisboa) is a city."
        );
        for plain in [
            "Albert Einstein (14 March 1879 – 18 April 1955) was",
            "A plain one",
        ] {
            assert_eq!(unspoken(plain), plain);
        }
    }
}
