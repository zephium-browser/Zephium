//! Normalize prices for evidence matching and format them for the answer.
use super::formula;

const BEFORE: [(&str, &str); 7] = [
    ("US$", "$"),
    ("€", "€"),
    ("$", "$"),
    ("£", "£"),
    ("EUR", "€"),
    ("USD", "$"),
    ("GBP", "£"),
];
const AFTER: [(&str, &str); 9] = [
    ("€", "€"),
    ("£", "£"),
    ("$", "$"),
    ("eur", "€"),
    ("euros", "€"),
    ("euro", "€"),
    ("usd", "$"),
    ("us dollars", "$"),
    ("gbp", "£"),
];

const SIGNS: [char; 14] = [
    '$', '€', '£', '¥', '₴', '₽', '₹', '₺', '₩', '₪', '฿', '₫', '₸', '₾',
];
const CODES: [&str; 38] = [
    "EUR", "USD", "GBP", "PLN", "CHF", "SEK", "NOK", "DKK", "ISK", "CZK", "HUF", "RON", "BGN",
    "RSD", "UAH", "RUB", "TRY", "GEL", "KZT", "JPY", "CNY", "KRW", "TWD", "HKD", "SGD", "INR",
    "THB", "IDR", "MYR", "PHP", "VND", "AUD", "NZD", "CAD", "MXN", "BRL", "ZAR", "Ft",
];
const NAMES: [&str; 19] = [
    "zł", "kr", "kč", "lei", "лв", "грн", "руб", "тг", "euro", "euros", "eur", "usd", "gbp", "pln",
    "dollars", "pounds", "yuan", "円", "元",
];

/// Whether a word says which money a number is.
pub fn currency(word: &str) -> bool {
    let word = word.trim_matches(|c: char| c.is_ascii_punctuation() && c != '$');
    word.contains(SIGNS) || CODES.contains(&word) || NAMES.contains(&word.to_lowercase().as_str())
}

fn word(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Digits with their marks at the start of the text, and their length.
fn digits(text: &str) -> Option<&str> {
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .unwrap_or(text.len());
    let run = text[..end].trim_end_matches(['.', ',']);
    run.starts_with(|c: char| c.is_ascii_digit()).then_some(run)
}

struct Amount<'a> {
    sign: Option<&'static str>,
    run: &'a str,
    len: usize,
}

fn amount(text: &str) -> Option<Amount<'_>> {
    let blank = |t: &str| {
        t.chars()
            .next()
            .filter(|c| matches!(c, ' ' | '\u{a0}' | '\u{202f}'))
            .map_or(0, char::len_utf8)
    };
    let (mut sign, mut at) = (None, 0);
    if let Some((mark, s)) = BEFORE.iter().find(|(m, _)| text.starts_with(m)) {
        at = mark.len() + blank(&text[mark.len()..]);
        sign = Some(*s);
    }
    let mut run = digits(&text[at..])?;
    while let Some(rest) = text[at + run.len()..].strip_prefix([' ', ' ']) {
        let Some(next) = digits(rest) else { break };
        if next.bytes().take_while(u8::is_ascii_digit).count() != 3 {
            break;
        }
        run = &text[at..text.len() - rest.len() + next.len()];
    }
    let len = at + run.len();
    let rest = &text[len..];
    if sign.is_some() {
        return Some(Amount { sign, run, len });
    }
    let gap = blank(rest);
    let low: String = rest[gap..]
        .chars()
        .take(12)
        .flat_map(char::to_lowercase)
        .collect();
    for (mark, s) in AFTER {
        // "5 €10" is a count before an amount, "5 eurozone" no amount.
        if low.starts_with(mark) && !word(low[mark.len()..].chars().next()) {
            let len = len + gap + mark.len();
            return Some(Amount {
                sign: Some(s),
                run,
                len,
            });
        }
    }
    Some(Amount { sign, run, len })
}

/// The literal amount and its currency, for cited prices and spending limits.
pub(crate) fn prices(text: &str) -> impl Iterator<Item = (&str, &'static str, i128)> {
    text.char_indices().filter_map(|(at, c)| {
        if !(c.is_ascii_digit() || matches!(c, '$' | '€' | '£' | 'U' | 'E' | 'G'))
            || text[..at].ends_with(char::is_alphanumeric)
        {
            return None;
        }
        let a = amount(&text[at..])?;
        let sign = a.sign?;
        let end = at + a.len;
        let rest = &text[end..];
        if rest.starts_with(char::is_alphanumeric)
            && !rest.starts_with("at ")
            && !rest.starts_with("List:")
            && !rest.starts_with("Typical:")
        {
            return None;
        }
        Some((&text[at..end], sign, formula::amount(a.run)?))
    })
}

/// What a page names as the one thing to pay, in its own words. Where it
/// names none, or two that differ, nobody can say.
pub fn total<'a>(lines: impl Iterator<Item = &'a str>) -> Option<String> {
    /// The last word on it, and a total that may still change.
    const LAST: [&str; 13] = [
        "order total",
        "grand total",
        "total to pay",
        "total due",
        "total amount",
        "amount due",
        "amount to pay",
        "to pay",
        "you pay",
        "gesamtsumme",
        "gesamtbetrag",
        "zu zahlen",
        "endbetrag",
    ];
    const NOT: [&str; 11] = [
        "sav", "discount", "before", "excl", "without", "ohne", "netto", "month", "monat",
        "monthly", "estimate",
    ];
    let mut found: [Vec<(&str, &str, i128)>; 2] = Default::default();
    let mut lines = lines.map(str::trim).filter(|l| !l.is_empty()).peekable();
    while let Some(line) = lines.next() {
        let low = line.to_lowercase();
        let last = LAST.iter().any(|name| low.starts_with(name));
        let named = last || low.starts_with("total");
        if !named || line.len() > 120 || NOT.iter().any(|word| low.contains(word)) {
            continue;
        }
        let mut here: Vec<_> = prices(line).collect();
        // The amount often stands by itself, after its name.
        if here.is_empty()
            && let Some(next) = lines.peek()
            && let Some(alone) = prices(next).next().filter(|(said, ..)| said == next)
        {
            here.push(alone);
        }
        found[usize::from(!last)].extend(here);
    }
    let [last, plain] = found;
    let all = if last.is_empty() { plain } else { last };
    let (said, sign, amount) = *all.first()?;
    all.iter()
        .all(|(_, s, n)| (*s, *n) == (sign, amount))
        .then(|| said.to_owned())
}

fn number(run: &str, rest: &str) -> Option<String> {
    // Told by its measure: "1.659 €/l" is a price with three decimals.
    let value = if formula::by_measure(run, rest) {
        formula::decimal(run)?
    } else {
        formula::amount(run)?
    };
    formula::exact(value)
}

/// Money as one answer writes it. `kept` leaves "from €60 to €140" a
/// sentence; without it every range is drawn together, to compare words.
pub(super) fn tidy(text: &str, kept: bool) -> String {
    format_text(text, kept, "en", None)
}

#[cfg(test)]
fn local(text: &str, language: &str) -> String {
    format_text(text, true, language, Some(formula::mark(text)))
}

/// Only the presentation changes. The evidence and the calculator still
/// use the original number and currency.
pub(super) fn display(sign: &str, digits: &str, language: &str) -> String {
    let mut parts = language.split(['-', '_']);
    let base = parts.next().unwrap_or("");
    let code = match parts.next() {
        Some("DE" | "AT") => "de",
        Some("PL") => "pl",
        Some("FR") => "fr",
        Some("IT" | "ES" | "DK") => "it",
        Some("NL") => "nl",
        Some("US" | "GB" | "AU" | "IE") => "en",
        _ => base,
    };
    let group = match code {
        "de" | "es" | "it" | "id" | "ro" | "sr" | "vi" | "sl" | "ca" | "el" | "da" | "hr"
        | "nl" | "tr" => '.',
        "fr" => ' ',
        "ru" | "uk" | "pl" | "bg" | "lt" | "et" | "lv" | "sv" | "fi" | "cs" | "sk" | "hu"
        | "nb" | "no" => ' ',
        "pt" if language == "pt-BR" => '.',
        "pt" => ' ',
        _ => return format!("{sign}{digits}"),
    };
    let number: String = digits
        .chars()
        .map(|c| match c {
            ',' => group,
            '.' => ',',
            _ => c,
        })
        .collect();
    if sign.is_empty() {
        return number;
    }
    match (code, language) {
        ("nl", _) | (_, "pt-BR") => format!("{sign} {number}"),
        ("tr", _) => format!("{sign}{number}"),
        _ => format!("{number} {sign}"),
    }
}

/// Regional typography is applied only to the copy drawn in the window.
pub fn regional(text: &str) -> String {
    shown(text, None)
}

/// The same of what was written the English way, where "1,285 m" can only be
/// more than a thousand and "14.351 Wh" a little over fourteen.
pub fn regional_english(text: &str) -> String {
    shown(text, Some('.'))
}

fn shown(text: &str, mark: Option<char>) -> String {
    static REGION: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| sys_locale::get_locale().unwrap_or_else(|| "en".into()));
    let person = zephium_search::Person::here();
    let theirs = person.map(|person| person.text(text, false));
    let text = theirs.as_deref().unwrap_or(text);
    let mark = mark.or_else(|| formula::mark(text));
    format_text(text, true, &REGION, Some(mark))
}

/// "1 444,22 zł", where thousands stand apart. Only with its money after it:
/// "Model 3 100 km" are two numbers.
fn in_groups(here: &str) -> Option<&str> {
    let blank = |text: &str| {
        let first = text.chars().next();
        let first = first.filter(|c| matches!(c, ' ' | '\u{a0}' | '\u{202f}'));
        first.map_or(0, char::len_utf8)
    };
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let mut end = digits(here);
    let first = end;
    loop {
        let next = end + blank(&here[end..]);
        if next == end || digits(&here[next..]) != 3 {
            break;
        }
        end = next + 3;
    }
    if !(1..=3).contains(&first) || end == first {
        return None;
    }
    if here[end..].starts_with([',', '.']) && digits(&here[end + 1..]) == 2 {
        end += 3;
    }
    let unit = here[end..].split_whitespace().next()?;
    currency(unit).then(|| &here[..end])
}

/// "PLN 470" and "470 PLN" as they are written where one pays with it.
/// Between the two ends of a range.
const JOINTS: [&str; 6] = [" to ", "–", "-", " – ", " - ", " bis "];

fn coined(here: &str, region: &str) -> Option<(String, usize)> {
    const COINS: [(&str, &str); 6] = [
        ("PLN", "zł"),
        ("zł", "zł"),
        ("CZK", "Kč"),
        ("Kč", "Kč"),
        ("HUF", "Ft"),
        ("Ft", "Ft"),
    ];
    let coin = |text: &str| COINS.iter().find(|(coin, _)| text.starts_with(coin));
    let blank = |text: &str| {
        let first = text.chars().next();
        let first = first.filter(|c| matches!(c, ' ' | '\u{a0}' | '\u{202f}'));
        first.map_or(0, char::len_utf8)
    };
    let ahead = coin(here);
    let from = ahead.map_or(0, |(coin, _)| coin.len() + blank(&here[coin.len()..]));
    let raw = in_groups(&here[from..]).or_else(|| digits(&here[from..]))?;
    let mut end = from + raw.len();
    // What is paid, where it stands behind the figure.
    let behind = |end: usize| {
        let gap = blank(&here[end..]);
        let (coin, sign) = coin(&here[end + gap..])?;
        let end = end + gap + coin.len();
        (!word(here[end..].chars().next())).then_some((end, *sign))
    };
    let own = behind(end);
    // "3191–4576 zł": the one money is that of both ends.
    let most = JOINTS.iter().find_map(|joint| {
        let end = own.map_or(end, |(end, _)| end);
        let from = end + joint.len();
        let rest = here[end..].strip_prefix(joint)?;
        // "PLN 50 – PLN 75" says it twice.
        let again = coin(rest).map_or(0, |(coin, _)| coin.len() + blank(&rest[coin.len()..]));
        let rest = &rest[again..];
        let high = in_groups(rest).or_else(|| digits(rest))?;
        let after = high.len() + blank(&rest[high.len()..]);
        let after = coin(&rest[after..]).map_or(high.len(), |(coin, _)| after + coin.len());
        let paid = ahead.is_some() || own.is_some() || after > high.len();
        let more = formula::amount(high)? > formula::amount(raw)?;
        let whole = !word(rest[after..].chars().next());
        (paid && more && whole).then_some((high, from + again + after))
    });
    let sign = match (ahead, own, most) {
        (Some((_, sign)), ..) => *sign,
        (None, Some((to, sign)), _) => {
            end = to;
            sign
        }
        (None, None, most) => {
            let all = &here[..most?.1];
            COINS.iter().find(|(coin, _)| all.ends_with(coin))?.1
        }
    };
    let number = |raw: &str| {
        let number = formula::exact(formula::amount(raw)?)?;
        Some(display("", &number, region))
    };
    if let Some((high, to)) = most {
        return Some((format!("{}–{} {sign}", number(raw)?, number(high)?), to));
    }
    if word(here[end..].chars().next()) {
        return None;
    }
    Some((format!("{} {sign}", number(raw)?), end))
}

/// `mark` stands before decimals where this was written, if that is known.
fn figure(here: &str, region: &str, mark: Option<char>) -> Option<(String, usize)> {
    if let Some(paid) = coined(here, region) {
        return Some(paid);
    }
    if !here.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    if let Some(raw) = here.get(..10)
        && !here[10..].starts_with(char::is_alphanumeric)
        && let Ok(date) = raw.parse::<jiff::civil::Date>()
    {
        let (y, m, d) = (date.year(), date.month(), date.day());
        let shown = match region.split(['-', '_']).nth(1).unwrap_or(region) {
            "US" => format!("{m:02}/{d:02}/{y}"),
            "DE" | "PL" | "AT" | "CH" | "de" | "pl" => format!("{d:02}.{m:02}.{y}"),
            "GB" | "IE" | "FR" | "ES" | "IT" | "AU" | "fr" | "es" | "it" => {
                format!("{d:02}/{m:02}/{y}")
            }
            _ => raw.into(),
        };
        return Some((shown, 10));
    }
    let raw = in_groups(here).or_else(|| digits(here))?;
    let tail = &here[raw.len()..];
    // What the first of a range counts stands behind the second.
    let high = JOINTS.iter().find_map(|joint| {
        let rest = tail.strip_prefix(joint)?;
        Some((joint, digits(rest)?))
    });
    let tail = high.map_or(tail, |(joint, high)| &tail[joint.len() + high.len()..]);
    let unit = tail
        .trim_start()
        .split(|c: char| !(c.is_alphabetic() || matches!(c, '%' | '°')))
        .next()?;
    let measured =
        MEASURES.contains(&unit.to_lowercase().as_str()) || matches!(unit, "MB" | "ms" | "MP");
    if (tail.starts_with(char::is_alphabetic) && !measured)
        || raw.starts_with('0') && raw.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
    {
        return None;
    }
    if raw.matches(['.', ',']).count() > 1 {
        let groups = raw.split(['.', ',']).skip(1);
        if !groups.clone().all(|n| n.len() == 3) && !(raw.contains('.') && raw.contains(',')) {
            return None;
        }
    }
    // Without what it counts, 19115 is a number one calls, a postal code or a
    // model as well as an amount.
    if !raw.contains(['.', ',']) && (raw.len() < 4 || !measured) {
        return None;
    }
    let n = match formula::lone(raw, tail, mark) {
        _ if raw.matches(['.', ',']).count() != 1 => formula::amount(raw)?,
        formula::Lone::Decimals => formula::decimal(raw)?,
        formula::Lone::Thousands => formula::amount(raw)?,
        // Better the way the page has it than wrong by a thousand.
        formula::Lone::Unsaid => return None,
    };
    let number = formula::exact(n)?;
    // "644,10 zł" keeps its cents, and "18,50 kWh" says no more than 18.5.
    let number = if number.contains('.') && !currency(unit) {
        number.trim_end_matches('0')
    } else {
        &number
    };
    Some((display("", number, region), raw.len()))
}

/// `figures` is given where other figures than money are written anew too,
/// with the mark that stands before their decimals if that is known.
fn format_text(text: &str, kept: bool, language: &str, figures: Option<Option<char>>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let here = &text[at..];
        let mut back = text[..at].chars().rev();
        let (last, beyond) = (back.next(), back.next());
        let starts = !word(last)
            && !last.is_some_and(|c| matches!(c, '.' | ',' | '$' | '€' | '£' | '-' | '/' | '\''))
            // "1 200 €" is one number, not 200 after a 1.
            && !(last.is_some_and(char::is_whitespace)
                && c.is_ascii_digit()
                && beyond.is_some_and(|c| c.is_ascii_digit()));
        if starts
            && let Some((words, len)) = written(here, &text[..at], kept, language)
                .or_else(|| figure(here, language, figures?))
        {
            out.push_str(&words);
            at += len;
        } else {
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

fn written(here: &str, before: &str, kept: bool, language: &str) -> Option<(String, usize)> {
    let a = amount(here)?;
    let ends = |rest: &str| {
        // "$3.5 million" and "€40k" are said as they stand.
        let next = rest
            .trim_start()
            .split([' ', ',', '.'])
            .next()
            .unwrap_or("");
        !word(rest.chars().next()) && !matches!(next, "million" | "billion" | "thousand")
    };
    for joint in JOINTS {
        let Some(rest) = here[a.len..].strip_prefix(joint) else {
            continue;
        };
        let Some(b) = amount(rest) else { break };
        let tail = &rest[b.len..];
        let close = matches!(joint, "–" | "-");
        let goes_on = |t: &str| {
            let next = t.trim_start().split([' ', ',', '.']).next().unwrap_or("");
            t.is_empty()
                || t.starts_with(['/', '.', ',', ';', ')'])
                || matches!(next, "per" | "a" | "an" | "each" | "for" | "in" | "and")
        };
        // "Room 2 – 140 €" and "€5 - 10 minutes" are no ranges.
        let sign = match (a.sign, b.sign) {
            (Some(x), Some(y)) if x == y => x,
            (None, Some(y)) if close || joint == " to " || joint == " bis " => y,
            (Some(x), None) if close || goes_on(tail) => x,
            _ => break,
        };
        let (low, high) = (number(a.run, tail)?, number(b.run, tail)?);
        if formula::amount(&low)? >= formula::amount(&high)? || !ends(tail) || tail.starts_with('-')
        {
            break;
        }
        let sentence = kept && before.to_lowercase().ends_with("from ");
        let words = if sentence {
            format!(
                "{} to {}",
                display(sign, &low, language),
                display(sign, &high, language)
            )
        } else {
            display(sign, &format!("{low}–{high}"), language)
        };
        return Some((words, a.len + joint.len() + b.len));
    }
    let (sign, rest) = (a.sign?, &here[a.len..]);
    ends(rest).then_some(())?;
    Some((display(sign, &number(a.run, rest)?, language), a.len))
}

/// Units a page writes behind a number; a comma before them may be a
/// decimal one.
const MEASURES: [&str; 26] = [
    "kwh", "wh", "kw", "w", "ps", "l", "liter", "litres", "km", "m", "cm", "mm", "kg", "g", "h",
    "std", "min", "ct", "cent", "cents", "%", "°c", "zoll", "gb", "tb", "db",
];

/// A measure as an English answer writes it: "19,2 kWh je 100 km" is
/// "19.2 kWh/100 km". Grouped numbers and everything else stay.
pub(super) fn measured(text: &str) -> String {
    let blank = |t: &str| t.len() - t.trim_start_matches([' ', '\u{a0}', '\u{202f}']).len();
    let unit = |t: &str| {
        let end = t
            .find(|c: char| !(c.is_alphabetic() || matches!(c, '%' | '°')))
            .unwrap_or(t.len());
        let known = MEASURES.contains(&t[..end].to_lowercase().as_str());
        known.then_some(end)
    };
    // What a rate is for, after "je", "pro" or a stroke.
    let per = |t: &str, priced: bool| -> Option<(String, usize)> {
        let lead = [" je ", " pro ", " auf ", " per ", " / ", "/"]
            .iter()
            .find(|p| t.starts_with(**p))?;
        let rest = &t[lead.len()..];
        if let Some(after) = rest.strip_prefix("100") {
            let gap = blank(after);
            let km = after[gap..].strip_prefix("km").map_or(0, |_| gap + 2);
            let tail = &after[km..];
            if word(tail.chars().next()) || (km == 0 && tail.starts_with([',', '.'])) {
                return None;
            }
            return Some(("/100 km".into(), lead.len() + 3 + km));
        }
        if matches!(*lead, " per " | " / " | "/") && !priced {
            return None;
        }
        let end = unit(rest)?;
        Some((format!("/{}", &rest[..end]), lead.len() + end))
    };
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let last = text[..at].chars().next_back();
        let starts = c.is_ascii_digit()
            && !word(last)
            && !last.is_some_and(|c| matches!(c, '.' | ',' | '/' | '\''));
        let Some(run) = digits(&text[at..]).filter(|_| starts) else {
            out.push(c);
            at += c.len_utf8();
            continue;
        };
        let rest = &text[at + run.len()..];
        let priced = matches!(last, Some('€' | '$' | '£'));
        let gap = blank(rest);
        let end = unit(&rest[gap..]).map(|n| gap + n);
        // The first of "15,5–19,2 kWh" is measured by the second.
        let shared = ["–", "-", " – ", " - ", " to ", " bis "]
            .iter()
            .any(|joint| {
                rest.strip_prefix(joint)
                    .and_then(|t| digits(t).map(|d| &t[d.len()..]))
                    .is_some_and(|t| unit(&t[blank(t)..]).is_some())
            });
        let decimal = run.split_once(',').is_some_and(|(head, tail)| {
            !run.contains('.')
                && !tail.contains(',')
                && (tail.len() < 3 || (head == "0" && tail.len() == 3))
        });
        if decimal && (end.is_some() || shared) {
            out.push_str(&run.replace(',', "."));
        } else {
            out.push_str(run);
        }
        at += run.len();
        if let Some(end) = end {
            out.push_str(match &rest[..end] {
                " Cent" => " cents",
                kept => kept,
            });
            at += end;
        }
        if (end.is_some() || priced)
            && let Some((words, len)) = per(&text[at..], priced)
        {
            out.push_str(&words);
            at += len;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{format_text, local, measured, tidy};

    #[test]
    fn regional_figures_preserve_model_identifiers_and_dates() {
        let t =
            "€179, 7.25 euros, 60 to 140 € · 2027-03-16 · 100,000 km · 18.5 kWh · ID.3 · v1.2.3";
        assert_eq!(
            local(t, "de-DE"),
            "179 €, 7,25 €, 60–140 € · 16.03.2027 · 100.000 km · 18,5 kWh · ID.3 · v1.2.3"
        );
        assert_eq!(
            local("€179 and 100,000 km", "en-PL"),
            "179 € and 100 000 km"
        );
        assert_eq!(local("2027-03-16, 7,25 €", "en-US"), "03/16/2027, €7.25");
        for from in ["1 444,22 zł", "1\u{a0}444,22 zł", "1444,22 zł"] {
            assert_eq!(local(from, "en-US"), "1,444.22 zł");
        }
        assert_eq!(local("Model 3 100 km", "en-US"), "Model 3 100 km");
        assert_eq!(local("644,10 zł", "en-US"), "644.10 zł");
        assert_eq!(
            local("852 PLN, from PLN 1,470 or zł 470", "en-US"),
            "852 zł, from 1,470 zł or 470 zł"
        );
        assert_eq!(local("1 880 PLN", "pl-PL"), "1\u{a0}880 zł");
        for from in ["PLN 3191–4576", "3191–4576 zł", "3,191 zł - 4,576 zł"] {
            assert_eq!(local(from, "en-PL"), "3\u{a0}191–4\u{a0}576 zł", "{from}");
        }
    }

    #[test]
    fn a_figure_is_never_wrong_by_a_thousand() {
        // One that leaves no doubt says how the others are meant.
        for (from, to) in [
            ("14.351 Wh at 3.89 V", "14,351 Wh at 3,89 V"),
            ("14,351 Wh at 3.89 V", "14 351 Wh at 3,89 V"),
            ("14.351 Wh at 3,89 V", "14 351 Wh at 3,89 V"),
            ("0.289 kWh", "0,289 kWh"),
            ("€1.200", "1 200 €"),
            ("12,000 km", "12 000 km"),
            ("4500–5200 kWh", "4 500–5 200 kWh"),
        ] {
            let to = to.replace(' ', "\u{a0}");
            assert_eq!(local(from, "pl").replace(' ', "\u{a0}"), to, "{from}");
        }
        // Where nothing says it, it stays as whoever wrote it has it.
        for same in ["14.351 Wh", "3,692 kg", "1950–1955", "Call 19115 today"] {
            assert_eq!(local(same, "pl"), same);
        }
        assert_eq!(
            format_text("14.351 Wh, 1,285 m", true, "pl", Some(Some('.'))),
            "14,351 Wh, 1\u{a0}285 m"
        );
    }

    #[test]
    fn a_measure_reads_as_an_english_answer_writes_it() {
        for (from, to) in [
            ("19,2 kWh je 100 km", "19.2 kWh/100 km"),
            ("19,2 kWh je 100", "19.2 kWh/100 km"),
            ("15,5–19,2 kWh/100km", "15.5–19.2 kWh/100 km"),
            ("39,8 Cent pro kWh", "39.8 cents/kWh"),
            ("€0.39 je kWh", "€0.39/kWh"),
            ("0,289 kWh", "0.289 kWh"),
            ("8,5 l auf 100 km", "8.5 l/100 km"),
        ] {
            assert_eq!(measured(from), to);
            assert_eq!(measured(to), to);
        }
        for same in [
            "1,200 km",
            "12.000 km",
            "Model 3, 153 Wh/km",
            "30 min per day",
            "1,2 and 3",
            "€0.39 per kWh in 2026, 5 pro tips",
        ] {
            let kept = same.replace(" per kWh", "/kWh");
            assert_eq!(measured(same), kept);
        }
    }

    #[test]
    fn a_page_names_what_is_paid_or_nobody_does() {
        let total = |lines: &[&str]| super::total(lines.iter().copied());
        let some = |words: &str| Some(words.to_owned());
        assert_eq!(
            total(&["Subtotal €250.00", "Order total: €279.00"]),
            some("€279.00")
        );
        assert_eq!(total(&["Total", "$48.20", "Place order"]), some("$48.20"));
        assert_eq!(total(&["Total €279", "Total €279.00"]), some("€279"));
        assert_eq!(total(&["Total €250", "Amount due €279"]), some("€279"));
        for unclear in [
            &["Total €279", "Total €299"][..],
            &["Total €279 €299"],
            &["Total savings €20"],
            &["Subtotal €250", "Shipping €5"],
            &["Total", "Two lamps for €40"],
            &["Total before tax $40"],
        ] {
            assert_eq!(total(unclear), None, "{unclear:?}");
        }
    }

    #[test]
    fn money_reads_one_way_and_other_numbers_are_left_alone() {
        for (from, to) in [
            ("7.25 euros a day", "€7.25 a day"),
            ("60 to 140 € per night", "€60–140 per night"),
            ("Expect from 60 to 140 €.", "Expect from €60 to €140."),
            ("€50 - €75, €55-80", "€50–75, €55–80"),
            ("1,160 to 2,140 EUR", "€1,160–2,140"),
            ("$249.00 or €1.200", "$249 or €1,200"),
            ("0,39 €/kWh", "€0.39/kWh"),
            ("1.659 €/l", "€1.659/l"),
            ("10-15 euros", "€10–15"),
        ] {
            assert_eq!(tidy(from, true), to);
            assert_eq!(tidy(to, true), to);
        }
        assert_eq!(tidy("from 60 to 140 €", false), "from €60–140");
        for (language, text) in [
            ("de", "1.234,56 €"),
            ("fr", "1 234,56 €"),
            ("pl", "1 234,56 €"),
        ] {
            assert_eq!(local("€1,234.56", language), text);
            assert_eq!(tidy(text, false), "€1,234.56");
        }
        assert_eq!(local("€0.3618/kWh", "de"), "0,3618 €/kWh");
        assert_eq!(local("$60–140", "fr"), "60–140 $");
        for same in [
            "20-25 minutes",
            "A$300 or 1 200 €",
            "$3.5 million",
            "CA$40",
            "2026-12-19",
            "Model 3, 153 Wh/km",
            "from €5 to 10 minutes",
        ] {
            assert_eq!(tidy(same, true), same);
        }
    }
}
