//! What the excerpts of a results page name as the best, and who names it.
//!
//! The pages themselves can often not be read, and an excerpt is a line or two
//! of broken text. A wrong name is worse than none, so only a few plain ways of
//! saying "this one is the best" are read.

/// The most pages and letters of each that are looked at. The text is from the
/// web and may be of any length.
const PAGES: usize = 12;
const LETTERS: usize = 600;
const TITLE: usize = 200;
const MOST: usize = 5;
const FOUND: usize = 60;
const NAME_WORDS: usize = 7;
const NAME_LETTERS: usize = 80;
const ROLE_WORDS: usize = 8;

/// One page of the results, as far as it is read here.
pub struct Says<'a> {
    pub site: &'a str,
    pub title: &'a str,
    pub text: &'a str,
}

/// Something that is named as the best.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    /// As one calls it, the fullest form any of them uses that is not a
    /// description: "MacBook Air 13 (M5)".
    pub name: String,
    /// What it is best for, in a few words as said by the first that says so:
    /// "Best overall", "Best budget Windows laptop". Empty where nobody says.
    pub role: String,
    /// Why, as the first that says so has it right after the name. Empty where
    /// nobody does, or where too little of it is shown.
    pub why: String,
    /// What it costs, where the same sentence says so: "$700".
    pub price: Option<String>,
    /// Who names it, by their places in the slice, in order, each once.
    pub by: Vec<usize>,
}

/// Words that begin or end no name.
const NO_EDGE: &str = "the a an our my your this that these those it its they we i you he she \
    here there which what when where who why how if but and or so also then another most more \
    some each every no not yes is are was be for with from at in on of to by as than under over \
    around about below above just only read see check choose buy get compare price pick picks \
    choice option options model models brand value deal deals overall winner none now today \
    other all any both first second third favourite favorite editors editor recommended \
    featured sponsored image photo source update updated verdict pros cons summary faq rating \
    score ten ta te oraz lub nie jest nasz naszym cena opinie sprawdz jaki jaka jakie ktory der \
    die das den dem ein eine und oder unser unsere ist sind nicht fur mit von preis vergleich \
    kaufberatung welche welcher good great excellent average poor";
/// Words that no name holds: with one of them it is a sentence or a heading.
const NEVER: &str = "for with is are was to how why what vs versus best you your our we dla fur \
    mit ranking review reviews guide test";
/// Words that make another model of the same name.
const VARIANTS: &str = "pro max plus mini ultra lite se neo fe xl xt xtx ti super air go slim \
    flip fold edge classic sport elite trail gtx";
const ARTICLES: &str = "the a an der die das den ein eine";
/// Where a role stops: what follows is about the one who says it.
const ROLE_STOPS: &str = "you we we've i i've that which right available around so because \
    thanks if but currently today ever yet to can is are on den wir man ktory ktora jaki jaka";
const DANGLING: &str = "for of to with and or the a an in on at dla do i z na w fur und mit der \
    die das";
/// A label with one of these speaks of a trait of something, or heads a page.
const NOT_A_ROLE: &str = "feature features reason reasons thing things part way time deal deals \
    downside drawback bit how why what price prices cena preis tip tips";

fn is_in(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|one| one == word)
}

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

fn tokens(text: &str) -> Vec<String> {
    plain(&text.replace('+', " plus "))
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// "laptops" and "laptop" are one word.
fn single(word: &str) -> &str {
    match word.strip_suffix('s') {
        Some(rest) if rest.len() >= 3 && !rest.ends_with('s') => rest,
        _ => word,
    }
}

fn has_digit(word: &str) -> bool {
    word.chars().any(|c| c.is_ascii_digit())
}

fn is_year(word: &str) -> bool {
    word.len() == 4 && word.starts_with("20") && word.bytes().all(|b| b.is_ascii_digit())
}

/// A word without the marks around it. A mark for inches stays on a figure.
fn bare(word: &str) -> &str {
    let word = word.trim_start_matches(|c: char| !c.is_alphanumeric() && !"$£€&+".contains(c));
    let end = word.trim_end_matches(|c: char| !c.is_alphanumeric() && !"$£€&+\"”".contains(c));
    let letters = end.trim_end_matches(['"', '”']);
    if letters.ends_with(|c: char| c.is_ascii_digit()) {
        end
    } else {
        letters
    }
}

fn low(word: &str) -> String {
    plain(bare(word)).trim_end_matches(['"', '”']).to_owned()
}

/// Whether the clause ends with this word.
fn closes(word: &str) -> bool {
    word.ends_with([',', ';', ':', '.', '!', '?'])
}

fn is_dash(word: &str) -> bool {
    matches!(word, "-" | "–" | "—")
}

fn is_capital(word: &str) -> bool {
    let word = bare(word);
    word.starts_with(char::is_uppercase)
        || has_digit(word)
        || word.chars().skip(1).any(char::is_uppercase)
}

struct Sentence<'a> {
    words: Vec<&'a str>,
    /// Its number in a list.
    number: Option<u32>,
    /// The excerpt ends in it, so its last word may be a part of one.
    cut: bool,
}

/// "1.", "2)" and "#3".
fn marker(word: &str) -> Option<u32> {
    let rest = word.strip_prefix('#');
    let digits = rest.unwrap_or(word);
    let marked = digits
        .strip_suffix(['.', ')'])
        .or_else(|| rest.map(|_| digits))?;
    (marked.len() <= 2).then(|| marked.parse().ok()).flatten()
}

fn ends_sentence(word: &str) -> bool {
    let word = word.trim_end_matches([')', '"', '”', '\'', '’', ']']);
    let short = [
        "dr.", "mr.", "mrs.", "st.", "vs.", "np.", "tzw.", "ok.", "ca.", "bzw.", "inkl.",
        "approx.", "no.", "nr.", "e.g.", "i.e.",
    ];
    word.ends_with(['.', '!', '?']) && !short.contains(&word.to_lowercase().as_str())
}

/// The excerpt as the sentences it is made of.
fn sentences(text: &str) -> Vec<Sentence<'_>> {
    let end = text.char_indices().nth(LETTERS).map(|(at, _)| at);
    let shortened = end.is_some();
    let mut rest = &text[..end.unwrap_or(text.len())];
    let mut all = Vec::new();
    let mut last = 0;
    while !rest.is_empty() {
        // Engines join passages with these, and a shop its traits.
        let joint = ["...", "…", " ; ", "·", "•", "|", "\n", "▪", "●"]
            .iter()
            .filter_map(|joint| Some((rest.find(joint)?, *joint)))
            .min_by_key(|(at, _)| *at);
        let (chunk, joint, next) = match joint {
            Some((at, joint)) => (&rest[..at], joint, &rest[at + joint.len()..]),
            None => (rest, "", ""),
        };
        rest = next;
        let cut = matches!(joint, "..." | "…") || shortened && joint.is_empty();
        let mut words = Vec::new();
        let mut number = None;
        let mut push = |words: &mut Vec<_>, number: &mut Option<u32>| {
            let words = std::mem::take(words);
            if !words.is_empty() {
                all.push(Sentence {
                    words,
                    number: number.take(),
                    cut: false,
                });
            }
        };
        // A long dash is often set without spaces.
        for word in chunk
            .split_whitespace()
            .flat_map(|w| w.split_inclusive('—'))
        {
            let (word, dash) = match word.strip_suffix('—') {
                Some(before) => (before, true),
                None => (word, false),
            };
            let listed = marker(word).filter(|&n| words.is_empty() || n == last + 1);
            if let Some(n) = listed {
                push(&mut words, &mut number);
                number = Some(n);
                last = n;
            } else if !word.is_empty() {
                let labelled = words.iter().any(|w: &&str| w.ends_with(':'));
                if labelled && matches!(bare(word), "Best" | "Runner-up" | "Najlepszy") {
                    push(&mut words, &mut number);
                }
                words.push(word);
                if ends_sentence(word) {
                    push(&mut words, &mut number);
                }
            }
            if dash {
                words.push("—");
            }
        }
        push(&mut words, &mut number);
        if cut && let Some(one) = all.last_mut() {
            // A sentence that reached its full stop was not cut.
            one.cut = !one.words.last().is_some_and(|w| ends_sentence(w));
        }
    }
    all
}

/// Words that may be a name, and where they stand.
#[derive(Clone, Copy)]
struct Run {
    from: usize,
    to: usize,
}

/// A word that can be part of a name. In an excerpt written all in small
/// letters any word can, and the name then has to show a figure.
fn namey(word: &str, casual: bool) -> bool {
    is_capital(word)
        || word == "&"
        || word == "+"
        || casual
            && !bare(word).is_empty()
            && !is_in(NO_EDGE, &low(word))
            && !is_in(NEVER, &low(word))
}

/// The words a name can be made of, from the start of `words`.
fn leading(words: &[&str], casual: bool) -> Option<Run> {
    let mut from = 0;
    while words.get(from).is_some_and(|w| is_in(ARTICLES, &low(w))) {
        from += 1;
    }
    let mut to = from;
    let mut open = false;
    while let Some(word) = words.get(to) {
        open |= word.starts_with('(');
        let plus = to > from && low(word) == "plus" && has_digit(words[to - 1]);
        if !open && !plus && !namey(word, casual) {
            break;
        }
        to += 1;
        if open {
            open = !word.contains(')');
            if !open && closes(word) {
                break;
            }
        } else if closes(word) {
            break;
        }
    }
    (to > from && !open).then_some(Run { from, to })
}

/// The words a name can be made of, up to the end of `words`, where nothing
/// before them makes them a part of something longer.
fn trailing(words: &[&str], asked: &[String], casual: bool) -> Option<Run> {
    let mut to = words.len();
    // "the Sony WH-1000XM6 headphones".
    while to > 0 && asked.iter().any(|a| a == single(&low(words[to - 1]))) {
        if is_capital(words[to - 1]) {
            break;
        }
        to -= 1;
    }
    let mut from = to;
    let mut open = false;
    while from > 0 {
        let word = words[from - 1];
        open |= word.contains(')');
        let article = is_in(ARTICLES, &low(word));
        if !open && (article || !namey(word, casual) || from < to && closes(word)) {
            break;
        }
        open &= !word.starts_with('(');
        from -= 1;
    }
    let before = from.checked_sub(1).map(|at| words[at]);
    let free = before.is_none_or(|word| {
        let low = low(word);
        closes(word)
            || is_dash(word)
            || is_in(ARTICLES, &low)
            || low == "model"
            || low == "zdaniem"
            || asked.iter().any(|a| a == single(&low))
    });
    (to > from && free && !open).then_some(Run { from, to })
}

/// The brackets of a name, without years and sizes. A year stays where nothing
/// else tells the thing.
fn trim_brackets(name: &str) -> String {
    let Some((open, close)) = name.find('(').zip(name.rfind(')')) else {
        return name.to_owned();
    };
    if close < open {
        return name.to_owned();
    }
    let head = name[..open].trim_end();
    let inner = &name[open + 1..close];
    let tail = &name[close + 1..];
    let size = |part: &str| {
        let low = plain(part);
        has_digit(&low)
            && ["inch", "-in", "\"", "”", "zoll", "cal", "mm"]
                .iter()
                .any(|unit| low.contains(unit))
    };
    // A sum in brackets goes whole: its comma separates nothing.
    if inner.contains(['$', '£', '€']) || inner.ends_with("zł") {
        return format!("{head}{tail}");
    }
    let kept: Vec<&str> = inner
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty() && !is_year(p) && !size(p) && p.split(' ').count() <= 2)
        .collect();
    let untold = kept.is_empty() && !has_digit(head) && !head.contains(' ');
    if untold && inner.split(',').any(|p| is_year(p.trim())) {
        format!("{head} ({}){tail}", inner.trim())
    } else if kept.is_empty() {
        format!("{head}{tail}")
    } else {
        format!("{head} ({}){tail}", kept.join(", "))
    }
}

/// The name that a run of words spells, or nothing where this is no name.
fn name_of(words: &[&str], asked: &[String], title: &str, strict: bool) -> Option<String> {
    let mut text: String = words.join(" ");
    text.retain(|c| !"★☆⭐®™*".contains(c));
    let mut text = trim_brackets(text.trim());
    loop {
        text.truncate(
            text.trim_end_matches([' ', ',', ';', ':', '.', '!', '?'])
                .len(),
        );
        let last = text.rsplit(' ').next().unwrap_or_default();
        if !is_year(bare(last)) {
            break;
        }
        let cut = text.len() - last.len();
        text.truncate(cut);
    }
    let kind = |w: &str| !has_digit(w) && asked.iter().any(|a| a == single(&low(w)));
    let mut rest: Vec<&str> = text.split_whitespace().collect();
    // "Windows laptops" is a sort of thing, and so is "Windows Laptop". A
    // longer name may end in its sort: "Barista Express Espresso Machine".
    if rest
        .last()
        .is_some_and(|w| kind(w) && plain(bare(w)) != single(&low(w)))
    {
        return None;
    }
    let all = rest.len();
    while rest.last().is_some_and(|w| kind(w)) {
        rest.pop();
    }
    if rest.len() < all && rest.len() < 2 && !rest.iter().any(|w| has_digit(w)) {
        return None;
    }
    // Marks that opened a quote or a bracket that is not closed.
    let text = text.trim_matches([' ', '\'', '‘', '“', '-', '–', '—']);
    let text = text.strip_prefix('"').unwrap_or(text);
    let said: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    let first = said.first()?;
    let lows: Vec<String> = said.iter().map(|w| low(w)).collect();
    let edge = |w: &String| is_in(NO_EDGE, w);
    let strong = said.len() >= 2
        || said
            .iter()
            .any(|w| has_digit(w) || bare(w).chars().skip(1).any(char::is_uppercase));
    let casual = !text.chars().any(char::is_uppercase);
    let money = |w: &&str| w.contains(['$', '£', '€']) || matches!(low(w).as_str(), "zl" | "pln");
    let fine = said.len() <= NAME_WORDS
        && text.chars().count() <= NAME_LETTERS
        && text.chars().filter(|c| c.is_alphabetic()).count() >= 2
        && !text.contains([':', '?', '!', ',', '=', '/'])
        && !edge(&lows[0])
        && !edge(&lows[lows.len() - 1])
        && !first.chars().all(|c| c.is_ascii_digit())
        && !lows
            .iter()
            .any(|w| is_in(NEVER, w) || w.starts_with("najlepsz") || w.starts_with("beste"))
        && !said.iter().any(money)
        && tokens(text)
            .iter()
            .any(|w| !is_year(w) && !is_in(NO_EDGE, w) && !asked.iter().any(|a| a == single(w)))
        && (!casual || said.len() >= 2 && said.iter().any(|w| has_digit(w)))
        && (!strict || strong)
        && tokens(text) != tokens(title);
    if !fine {
        return None;
    }
    if !casual {
        return Some(text.to_owned());
    }
    let written = said.iter().map(|word| {
        let mut letters = word.chars();
        letters.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(letters).collect()
        })
    });
    Some(written.collect::<Vec<_>>().join(" "))
}

/// Whether these words open by saying that something is the best.
fn praises(words: &[&str]) -> bool {
    let all: Vec<String> = words.iter().take(8).map(|w| low(w)).collect();
    let mut rest = all.as_slice();
    while let Some((first, tail)) = rest.split_first() {
        let lead = "the a an our my unser unsere nasz naszym naszych der die das den probably \
                    simply currently still also overall but and while";
        if !is_in(lead, first) {
            break;
        }
        rest = tail;
    }
    let Some(first) = rest.first() else {
        return false;
    };
    let opens = is_in(
        "best top budget premium upgrade value runner-up runner winner overall editor's editors testsieger \
         preistipp bester beste bestes besten favourite favorite",
        first,
    ) || [
        "najlepsz",
        "najtansz",
        "polecan",
        "preis-leistung",
        "zwyciez",
    ]
    .iter()
    .any(|begin| first.starts_with(begin))
        || first.ends_with("sieger");
    // "our second favourite pick", "nasz wybór", "unser Tipp".
    let lead = &all[..all.len() - rest.len()];
    let owned = lead
        .iter()
        .any(|w| is_in("our my unser unsere nasz naszym naszych", w))
        && rest.iter().take(3).any(|w| {
            is_in(
                "pick choice favourite favorite winner wybor faworyt faworytem typ favorit tipp \
                 empfehlung testsieger",
                w,
            )
        });
    (opens || owned) && !all.iter().any(|w| is_in(NOT_A_ROLE, w))
}

/// What the words say something is the best for.
fn role_of(words: &[&str], cut: bool, asked: &[String], title: &[String]) -> String {
    let mut words = words;
    while let Some((first, rest)) = words.split_first() {
        let lead = "the a an our my unser unsere der die das den nasz naszym probably simply \
                    currently still also but and while";
        // "Der beste" stays as German needs it.
        let german = is_in("der die das", &low(first))
            && rest.first().is_some_and(|w| low(w).starts_with("beste"));
        if german || !is_in(lead, &low(first)) {
            break;
        }
        words = rest;
    }
    let mut said: Vec<&str> = Vec::new();
    let mut stopped = false;
    for word in words {
        let low = low(word);
        if word.starts_with('(') || is_dash(word) || is_year(&low) || is_in(ROLE_STOPS, &low) {
            stopped = true;
            break;
        }
        if !bare(word).is_empty() {
            said.push(bare(word));
        }
        if closes(word) {
            stopped = true;
            break;
        }
    }
    if cut && !stopped {
        said.pop();
    }
    if said.len() > ROLE_WORDS {
        let at = said.iter().position(|w| is_in("for dla fur", &low(w)));
        said.truncate(at.unwrap_or(0));
    }
    while said.last().is_some_and(|w| is_in(DANGLING, &low(w))) {
        said.pop();
    }
    let lows: Vec<String> = said.iter().map(|w| low(w)).collect();
    let is_kind = |w: &String| {
        let w = single(w);
        asked.iter().chain(title).any(|a| a == w)
    };
    // "Best student laptop overall".
    let says_overall = lows.iter().any(|w| w == "overall");
    if lows.len() > 2
        && lows[0] == "best"
        && says_overall
        && lows[1..].iter().all(|w| w == "overall" || is_kind(w))
    {
        return "Best overall".to_owned();
    }
    let vague = "favourite favorite pick top choice second third faworyt faworytem typ wybor \
                 favorit tipp empfehlung";
    // "Our favourite so far" does not say what for.
    let says_for = lows.iter().any(|w| is_in("for dla fur", w));
    let only_liked = !says_for
        && lows.iter().any(|w| is_in(vague, w))
        && !lows.iter().any(|w| {
            is_in("best budget premium upgrade value overall", w) || w.starts_with("najlepsz")
        });
    let only_asked = lows.iter().all(|w| {
        is_in("best choice pick option", w)
            || w.starts_with("najlepsz")
            || w.starts_with("beste")
            || { asked.iter().any(|a| a == single(w)) }
    });
    if only_liked || only_asked {
        return String::new();
    }
    let role = said.join(" ");
    let mut letters = role.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// The one sum a sentence says something costs. Limits, ranges, savings and
/// payments by the month are of something else.
fn price_in(words: &[&str]) -> Option<String> {
    let text = words.join(" ");
    let mut found: Vec<String> = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(|c: char| c.is_ascii_digit()) {
        let start = from + at;
        let mut end = start;
        let digit = |at: usize| text.as_bytes().get(at).is_some_and(u8::is_ascii_digit);
        while digit(end)
            || matches!(text.as_bytes().get(end), Some(b',' | b'.' | b' '))
                && digit(end + 1)
                && (text.as_bytes()[end] != b' ' || digit(end + 3) && !digit(end + 4))
        {
            end += 1;
        }
        from = end;
        let before = text[..start].trim_end();
        let sign = ["US$", "A$", "C$", "$", "£", "€"]
            .into_iter()
            .find(|sign| before.ends_with(sign));
        let after = text[end..].trim_start();
        let unit = ["zł", "PLN", "€", "EUR", "Euro"].into_iter().find(|unit| {
            after
                .strip_prefix(unit)
                .is_some_and(|rest| !rest.starts_with(char::is_alphabetic))
        });
        let (first, last) = match (sign, unit) {
            (Some(sign), _) => (before.len() - sign.len(), end),
            (None, Some(unit)) => (start, text.len() - after.len() + unit.len()),
            _ => continue,
        };
        let lead = text[..first].trim_end();
        let word = plain(lead.rsplit(' ').next().unwrap_or_default());
        let next = text[last..].trim_start();
        let other = is_in(
            "under below than over save unter bis ponizej do to",
            word.trim_start_matches('('),
        ) || lead.ends_with(['-', '–'])
            || ["-", "–", "to ", "off", "/mo", "a month", "per month"]
                .iter()
                .any(|mark| next.starts_with(mark));
        if other {
            continue;
        }
        found.push(text[first..last].to_owned());
    }
    found.dedup();
    match found.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

/// What a sentence after a name says of it, as far as it is shown whole.
fn reason(one: &Sentence<'_>) -> Option<String> {
    const LEAST: usize = 5;
    const MOST: usize = 32;
    const OPENS: &str =
        "it it's its this that's with thanks he er es sie das dieser dieses dank to \
        ten ta jest ma dzieki";
    /// A clause that ends with one of these goes on.
    const GOES_ON: &str = "between while which who where when whether because so as if than into \
        over under from by at on its your their our this these is are has have can will not but \
        very more most also even plus bei uber unter zwischen oraz lub nie jest przez przy od";
    let opens = one
        .words
        .first()
        .is_some_and(|word| is_in(OPENS, &low(word)));
    if !opens || one.number.is_some() || praises(&one.words) {
        return None;
    }
    let mut words = one.words.as_slice();
    if one.cut {
        // The last word of it may be half of one.
        words = &words[..words.len() - 1];
        while let Some(last) = words.last() {
            let low = low(last);
            if !is_in(GOES_ON, &low) && !is_in(DANGLING, &low) {
                break;
            }
            words = &words[..words.len() - 1];
        }
    }
    (LEAST..=MOST).contains(&words.len()).then(|| {
        let said = words.join(" ");
        let end = |c: char| matches!(c, ',' | ';' | ':' | '.' | '-' | '–' | '—') || c == ' ';
        format!("{}.", said.trim_end_matches(end))
    })
}

struct Found {
    name: String,
    role: String,
    price: Option<String>,
    /// After which sentence.
    at: usize,
}

struct Reading<'a> {
    asked: &'a [String],
    title: &'a str,
    kinds: Vec<String>,
}

impl Reading<'_> {
    /// What one sentence names. `next` is the one after it, where a list puts
    /// what an item is for.
    fn read(&self, one: &Sentence<'_>, next: Option<&Sentence<'_>>, found: &mut Vec<Found>) {
        let words = one.words.as_slice();
        let casual = !words.iter().any(|w| w.contains(char::is_uppercase));
        let price = price_in(words);
        let before = found.len();
        let mut add = |name: String, role: String| {
            if found.len() < FOUND && !found[before..].iter().any(|f| same(&f.name, &name)) {
                let price = price.clone();
                found.push(Found {
                    name,
                    role,
                    price,
                    at: 0,
                });
            }
        };
        // The name at the very end of a cut excerpt may be half of one.
        let whole = |run: &Run| !(one.cut && run.to == words.len());
        let name = |run: Run, strict: bool| {
            name_of(&words[run.from..run.to], self.asked, self.title, strict)
        };
        let role = |from: &[&str], cut: bool| role_of(from, cut, self.asked, &self.kinds);
        // A name after a label or a "is the" ends where the clause does, or
        // where something is said about it. Else it only describes: "the
        // Windows laptop".
        let after = |run: Run, from: usize| {
            let follows = words.get(from + run.to).map(|w| low(w));
            let said = closes(words[from + run.to - 1])
                || follows.is_none_or(|w| {
                    w.is_empty()
                    || is_in(
                        "for which that with and but from at in on because thanks as if when by \
                             - – — dla z i ktory fur mit und",
                        &w,
                    )
                });
            let has_figure = words[from + run.from..from + run.to]
                .iter()
                .any(|w| has_digit(w));
            said || has_figure
        };
        let beside = |run: Run, from: usize| Run {
            from: from + run.from,
            to: from + run.to,
        };

        // "Role: Name", "Name: Role" and the same with a dash.
        for (at, word) in words.iter().enumerate() {
            let dash = is_dash(word);
            if !dash && !word.ends_with(':') {
                continue;
            }
            let (left, right) = (&words[..at + usize::from(!dash)], &words[at + 1..]);
            let label = left.len() <= ROLE_WORDS
                && praises(left)
                && !left.last().is_some_and(|w| is_in("for dla fur", &low(w)))
                && !left.iter().any(|w| {
                    let low = low(w);
                    is_year(&low)
                        || low != single(&low) && self.asked.iter().any(|a| a == single(&low))
                });
            if label {
                if let Some(run) = leading(right, casual) {
                    let far = beside(run, at + 1);
                    let alone = run.to - run.from > 1
                        || has_digit(right[run.from])
                        || !right[run.to - 1].ends_with(',');
                    if alone
                        && after(run, at + 1)
                        && whole(&far)
                        // "Value: Fair" is a rating, not a name.
                        && let Some(name) = name(far, left.len() == 1)
                    {
                        add(name, role(left, false));
                    }
                }
            } else if (praises(right) || one.number.is_some())
                && let Some(run) = trailing(left, self.asked, casual)
                // The label is the name and nothing else.
                && (run.from == 0 || run.from == 1 && is_in(ARTICLES, &low(left[0])))
                && let Some(name) = name(run, false)
            {
                let told = praises(right);
                let role = if told {
                    role(right, one.cut)
                } else {
                    String::new()
                };
                if told || name.split(' ').any(has_digit) {
                    add(name, role);
                }
            }
        }

        // "Name is the best ...", "our favourite ... is the Name".
        for (at, word) in words.iter().enumerate() {
            let copula = low(word);
            if !is_in("is are ist sind to jest sa", &copula) {
                continue;
            }
            let german = is_in("ist sind", &copula);
            let polish = is_in("to jest sa", &copula);
            let (left, right) = (&words[..at], &words[at + 1..]);
            let told = praises(right)
                // "to" is also English, where it says no such thing.
                && (copula != "to" || right.first().is_some_and(|w| low(w).starts_with("najlepsz")));
            if told {
                if let Some(run) = trailing(left, self.asked, casual) {
                    // One capital at the start of a sentence may be any word.
                    let lone = run.from == 0 && run.to == 1;
                    if let Some(name) = name(run, german || lone) {
                        add(name, role(right, one.cut));
                    }
                }
                continue;
            }
            // The praise has to open the clause, not sit inside it. What
            // stands after the last comma wins over the sentence's start, and
            // the start says nothing past an "is" of its own.
            let last = left.iter().rposition(|w| closes(w)).map_or(0, |at| at + 1);
            let again = left.iter().any(|w| is_in("is are ist sind jest", &low(w)));
            let clause = match &left[last..] {
                near if praises(near) || again => near,
                _ => left,
            };
            if !praises(clause) || polish && copula == "to" && !low(clause[0]).starts_with("na") {
                continue;
            }
            if let Some(run) = leading(right, casual) {
                let far = beside(run, at + 1);
                if after(run, at + 1)
                    && whole(&far)
                    && let Some(name) = name(far, german)
                {
                    add(name, role(clause, false));
                }
            }
        }

        // "1. Name. Best for ...".
        if one.number.is_some()
            && found.len() == before
            && let Some(run) = leading(words, casual)
            && (run.to == words.len() || words[run.to].starts_with('('))
            && whole(&run)
            && let Some(name) = name(run, false)
        {
            let told = next.filter(|n| n.number.is_none() && praises(&n.words));
            let role = told.map_or_else(String::new, |n| role(&n.words, n.cut));
            let model = name
                .split(' ')
                .any(|w| has_digit(w) || bare(w).chars().skip(1).any(char::is_uppercase));
            // Numbered lines are also the steps of a guide.
            if told.is_some() || model {
                let price = price.clone();
                found.push(Found {
                    name,
                    role,
                    price,
                    at: 0,
                });
            }
        }
        // With two names in one sentence, whose the sum is cannot be told.
        if found.len() > before + 1 {
            for one in &mut found[before..] {
                one.price = None;
            }
        }
    }
}

/// The words of a name outside its brackets, and those inside.
fn key(name: &str) -> (Vec<String>, Vec<String>) {
    let (mut core, mut aside, mut depth) = (String::new(), String::new(), 0_i32);
    for c in name.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth > 0 => aside.push(c),
            _ => core.push(c),
        }
    }
    let mut aside = tokens(&aside);
    let mut core = tokens(&core);
    core.retain(|w| !is_year(w));
    aside.retain(|w| !is_year(w));
    (core, aside)
}

/// Whether two names are of one thing: all words of one are in the other, and
/// what the other adds does not make it another model.
fn same(one: &str, other: &str) -> bool {
    let (one, other) = (key(one), key(other));
    let size = |k: &(Vec<String>, Vec<String>)| k.0.len() + k.1.len();
    let (short, long) = if size(&one) <= size(&other) {
        (one, other)
    } else {
        (other, one)
    };
    let all: Vec<&String> = short.0.iter().chain(&short.1).collect();
    let held = |w: &String| long.0.contains(w) || long.1.contains(w);
    if all.is_empty() || !all.iter().all(|w| held(w)) {
        return false;
    }
    let added = |w: &&String| !all.contains(w);
    if long
        .0
        .iter()
        .chain(&long.1)
        .filter(added)
        .any(|w| is_in(VARIANTS, w))
    {
        return false;
    }
    let more: Vec<&String> = long.0.iter().filter(added).collect();
    if all.len() == 1 {
        // Only a maker's name before it.
        return more.len() <= 2 && long.0.ends_with(&short.0);
    }
    // "13" may be its size; "7800X3D" and "1080" say which one it is.
    !more
        .iter()
        .any(|w| has_digit(w) && (w.len() >= 3 || w.contains(char::is_alphabetic)))
}

/// The fullest of the forms, without a maker that others leave out.
fn shown(forms: &[String]) -> String {
    let capitals = |f: &String| f.contains(char::is_uppercase);
    let size = |f: &String| (capitals(f), tokens(f).len());
    let mut best = &forms[0];
    for form in forms {
        if size(form) > size(best) {
            best = form;
        }
    }
    let said: Vec<&str> = best.split(' ').collect();
    let begins = |at: usize| {
        forms.iter().any(|form| {
            let form = tokens(form);
            form.first() == tokens(said[at]).first()
                && !said[..at]
                    .iter()
                    .any(|w| tokens(w).iter().any(|w| form.contains(w)))
        })
    };
    let from = (1..=2)
        .rev()
        .find(|&at| at + 1 < said.len() && begins(at))
        .unwrap_or(0);
    said[from..].join(" ")
}

/// What these pages name as the best of what was asked for, those first that
/// most of them name, then in the order they were found. At most 5.
pub fn named(asked: &str, pages: &[Says<'_>]) -> Vec<Named> {
    let asked: String = asked.chars().take(TITLE).collect();
    let asked: Vec<String> = tokens(&asked)
        .iter()
        .map(|w| single(w).to_owned())
        .collect();
    let mut all: Vec<(Vec<String>, Named)> = Vec::new();
    for (place, page) in pages.iter().take(PAGES).enumerate() {
        let title: String = page.title.chars().take(TITLE).collect();
        let reading = Reading {
            asked: &asked,
            title: &title,
            kinds: tokens(&title)
                .iter()
                .map(|w| single(w).to_owned())
                .collect(),
        };
        let sentences = sentences(page.text);
        let mut found = Vec::new();
        for (at, one) in sentences.iter().enumerate() {
            let before = found.len();
            reading.read(one, sentences.get(at + 1), &mut found);
            found[before..].iter_mut().for_each(|one| one.at = at);
        }
        for one in found {
            let held = all
                .iter_mut()
                .find(|(forms, _)| forms.iter().all(|form| same(form, &one.name)));
            let (forms, named) = match held {
                Some(held) => held,
                None => {
                    all.push((Vec::new(), Named::default()));
                    let last = all.len() - 1;
                    &mut all[last]
                }
            };
            forms.push(one.name);
            if named.role.is_empty() {
                named.role = one.role;
            }
            if named.why.is_empty() {
                let next = sentences.get(one.at + 1);
                named.why = next.and_then(reason).unwrap_or_default();
            }
            named.price = named.price.take().or(one.price);
            if named.by.last() != Some(&place) {
                named.by.push(place);
            }
        }
    }
    all.sort_by_key(|(_, named)| std::cmp::Reverse(named.by.len()));
    all.truncate(MOST);
    all.into_iter()
        .map(|(forms, mut named)| {
            named.name = shown(&forms);
            named
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(asked: &str, pages: &[(&str, &str)]) -> Vec<Named> {
        let pages: Vec<Says<'_>> = pages
            .iter()
            .map(|&(title, text)| Says {
                site: "",
                title,
                text,
            })
            .collect();
        let mut all = named(asked, &pages);
        all.iter_mut().for_each(|one| one.why.clear());
        all
    }

    fn one(name: &str, role: &str, price: Option<&str>, by: &[usize]) -> Named {
        Named {
            name: name.to_owned(),
            role: role.to_owned(),
            price: price.map(str::to_owned),
            by: by.to_vec(),
            ..Named::default()
        }
    }

    #[test]
    fn why_is_said_only_as_far_as_it_is_shown() {
        let why = |text: &str| {
            let sentences = sentences(text);
            sentences.get(1).and_then(reason).unwrap_or_default()
        };
        assert_eq!(
            why(
                "The best is the Air 13. This premium ultraportable is easy to carry between cl..."
            ),
            "This premium ultraportable is easy to carry."
        );
        assert_eq!(
            why("The best is the Air 13. It lasts a whole day of lectures. And more."),
            "It lasts a whole day of lectures."
        );
        // Half a thought, and what is about something else.
        assert_eq!(
            why("The best is the Air 13. It's convenient to lug ..."),
            ""
        );
        assert_eq!(
            why("The best is the Air 13. Read our guide to all the laptops here."),
            ""
        );
    }

    const LAPTOPS: [(&str, &str); 7] = [
        (
            "Best College Laptops: Tested Picks for Research, Writing ...",
            "1. MacBook Air (M5). Best College Laptop Overall · Apple M5 (10-core CPU) ; 2. Dell XPS 13 (2026). The best budget Windows laptop for c...",
        ),
        (
            "The Best Laptops for College Students",
            r#"Why we like the HP OmniBook 5 14": For around $700, the HP OmniBook 5 14" is the best thin-and-light laptop you can get. It's ..."#,
        ),
        (
            "Best laptop for students UK 2026: Our favourites, all tried ...",
            "Our favourite laptop so far in 2026 is the Apple MacBook Neo. Our second favourite pick is the Honor MagicBook 16. Best student laptop overall: Apple ...",
        ),
        (
            "The 6 Best Laptops For College of 2026",
            "The best laptop for college we've tested is the Apple MacBook Air 13 (M5, 2026). This premium ultraportable is easy to carry between cl...",
        ),
        (
            "best laptops for college students 2026 — everything you ...",
            "sweet spot ($500-$800): · lenovo ideapad slim 5 — the best value new laptop you can buy right now. 16gb ram, good battery, handles everything ...",
        ),
        (
            "Laptops for students",
            "Our choice for a Windows laptop to make spreadsheets and presentations|15,6 inches|Windows|Intel Core ...",
        ),
        (
            "Student Laptops | Lenovo",
            "Some of our most popular laptops for college students might be: • Light and flexible 2 in 1 Yoga laptops are great for both study, downtime, and touc...",
        ),
    ];

    #[test]
    fn excerpts_as_a_search_gave_them() {
        assert_eq!(
            read("best laptop for students", &LAPTOPS),
            [
                one("MacBook Air 13 (M5)", "Best overall", None, &[0, 3]),
                one("Dell XPS 13", "Best budget Windows laptop", None, &[0]),
                one(
                    "HP OmniBook 5 14\"",
                    "Best thin-and-light laptop",
                    Some("$700"),
                    &[1]
                ),
                one("Apple MacBook Neo", "", None, &[2]),
                one("Honor MagicBook 16", "", None, &[2]),
            ]
        );
        // The sixth, which the limit leaves out above.
        assert_eq!(
            read("best laptop for students", &LAPTOPS[4..]),
            [one(
                "Lenovo Ideapad Slim 5",
                "Best value new laptop",
                None,
                &[0]
            )]
        );
    }

    #[test]
    fn shoes_by_label_dash_and_list() {
        let pages = [
            (
                "Best Running Shoes for Flat Feet",
                "Best overall: Brooks Adrenaline GTS 24. Best for wide feet: ASICS Gel-Kayano 31, from $165.",
            ),
            (
                "We tested 20 stability shoes",
                "1) Hoka Arahi 7 – Best lightweight option 2) Brooks Adrenaline GTS – the best all-rounder",
            ),
            (
                "Flat feet guide",
                "1. Check your arch. 2. Choose stability shoes. The Hoka Arahi 7 running shoes are our top pick for flat feet.",
            ),
        ];
        assert_eq!(
            read("best running shoes for flat feet", &pages),
            [
                one("Brooks Adrenaline GTS 24", "Best overall", None, &[0, 1]),
                one("Hoka Arahi 7", "Best lightweight option", None, &[1, 2]),
                one(
                    "ASICS Gel-Kayano 31",
                    "Best for wide feet",
                    Some("$165"),
                    &[0]
                ),
            ]
        );
    }

    #[test]
    fn another_model_is_another_thing() {
        let pages = [
            (
                "Headphones",
                "Our top pick is the Sony WH-1000XM6. Runner-up: Apple AirPods Max.",
            ),
            (
                "Noise cancelling",
                "The Sony WH-1000XM5 is the best value. The AirPods Pro 3 are the best earbuds.",
            ),
            ("More", "Best overall: Sony WH 1000XM6 headphones"),
        ];
        let names: Vec<(String, Vec<usize>)> = read("best noise cancelling headphones", &pages)
            .into_iter()
            .map(|n| (n.name, n.by))
            .collect();
        assert_eq!(
            names,
            [
                ("Sony WH-1000XM6".to_owned(), vec![0, 2]),
                ("Apple AirPods Max".to_owned(), vec![0]),
                ("Sony WH-1000XM5".to_owned(), vec![1]),
                ("AirPods Pro 3".to_owned(), vec![1]),
            ]
        );
        assert!(!same("iPhone 17", "iPhone 17 Pro"));
        assert!(!same("Ryzen 7 7800X3D", "Ryzen 7 7700"));
        assert!(!same("Ryzen 7", "Ryzen 7 7800X3D"));
        assert!(!same("iPhone", "iPhone 17"));
    }

    #[test]
    fn in_polish() {
        let pages = [
            (
                "Ranking laptopów dla studenta",
                "Najlepszy laptop dla studenta to Acer Aspire 5. Najlepszy wybór do 3000 zł: Lenovo IdeaPad Slim 3 — 2 799 zł.",
            ),
            (
                "Jaki laptop na studia?",
                "Naszym faworytem jest Acer Aspire 5, który kosztuje 2499 zł. Apple MacBook Air M4 to najlepszy laptop dla grafika.",
            ),
        ];
        assert_eq!(
            read("najlepszy laptop dla studenta", &pages),
            [
                one("Acer Aspire 5", "", Some("2499 zł"), &[0, 1]),
                one(
                    "Lenovo IdeaPad Slim 3",
                    "Najlepszy wybór do 3000 zł",
                    Some("2 799 zł"),
                    &[0]
                ),
                one(
                    "Apple MacBook Air M4",
                    "Najlepszy laptop dla grafika",
                    None,
                    &[1]
                ),
            ]
        );
    }

    #[test]
    fn in_german() {
        let pages = [
            (
                "Kaffeemaschine Test 2026",
                "Testsieger: De'Longhi Magnifica Evo. Die beste Kaffeemaschine ist der Vollautomat.",
            ),
            (
                "Die besten Kaffeemaschinen",
                "Die Sage Barista Express ist unser Testsieger. Preis-Leistungs-Sieger: Philips 3300 für 399 €.",
            ),
        ];
        assert_eq!(
            read("beste Kaffeemaschine Test", &pages),
            [
                one("De'Longhi Magnifica Evo", "Testsieger", None, &[0]),
                one("Sage Barista Express", "Testsieger", None, &[1]),
                one(
                    "Philips 3300",
                    "Preis-Leistungs-Sieger",
                    Some("399 €"),
                    &[1]
                ),
            ]
        );
    }

    #[test]
    fn an_excerpt_says_several_things_at_once() {
        let pages = [(
            "Vacuum guide",
            "Best Overall: Dyson V15 Detect Best Budget: Shark Navigator Best for Pets: Miele Complete C3",
        )];
        assert_eq!(
            read("best vacuum", &pages),
            [
                one("Dyson V15 Detect", "Best Overall", None, &[0]),
                one("Shark Navigator", "Best Budget", None, &[0]),
                one("Miele Complete C3", "Best for Pets", None, &[0]),
            ]
        );
        let pages = [(
            "Laptops",
            "The best laptop for most students is the MacBook Air, but the best Windows laptop is the Dell XPS 13 ($1,099).",
        )];
        assert_eq!(
            read("best laptop for students", &pages),
            [
                one("MacBook Air", "Best laptop for most students", None, &[0]),
                one("Dell XPS 13", "Best Windows laptop", None, &[0]),
            ]
        );
    }

    #[test]
    fn nothing_is_better_than_something_wrong() {
        let pages = [
            ("Maker", "Discover the best espresso machines from our range. Our machines are the best choice for your kitchen."),
            ("Shop", "Best sellers|Espresso Machines|Under $500|Free delivery. Best price: $399.99. Top rated: 4.8 stars"),
            ("Guide", "What is the best espresso machine? The best thing about it is the price. Battery life is the best reason to buy."),
            ("Steps", "1. Set your budget. 2. Choose a boiler. 3. Read reviews."),
            ("Cut", "Best overall: Breville ... Our favourite is the Gaggia Classic..."),
            ("Heading", "Best espresso machines 2026: Manual, Automatic, Capsule. Best for: Beginners."),
            ("Vague", "The best option is the automatic machine. Comfort is our top priority."),
        ];
        assert_eq!(read("best espresso machine under 500", &pages), []);
    }

    #[test]
    fn any_text_is_read_safely() {
        let long = "é ( ) : — … 1. Best overall: ".repeat(2000);
        let odd = "Best: İ™ (( ,, ))) is the is the 💻 – – 99999999999999999999 € $ zł";
        read("ß best", &[(&long, &long), (odd, odd), ("", "")]);
        assert!(read("", &[]).is_empty());
    }
}
