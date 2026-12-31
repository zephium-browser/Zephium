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
