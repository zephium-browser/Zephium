//! The page, never the writer, determines whether a rate is conditional.
use super::*;

const CONDITIONS: &[&str] = &[
    "new customer",
    "new subscriber",
    "new member",
    "first time buyer",
    "first time customer",
    "new user",
    "first month only",
    "annual billing only",
    "billed annually",
    "first year only",
    "returning customer",
    "existing customer",
    "members only",
    "introductory",
    "students only",
    "neukunden",
    "nouveaux clients",
    "nuevos clientes",
];

const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

fn year(text: &str) -> Option<&str> {
    words(text)
        .find(|s| s.len() == 4 && s.starts_with("20") && s.bytes().all(|b| b.is_ascii_digit()))
}

fn month(text: &str) -> Option<&str> {
    words(text).find(|s| MONTHS.contains(s) && (*s != "may" || year(text).is_some()))
}

fn sentence<'a>(line: &'a str, anchor: &str) -> Option<&'a str> {
    line.split(". ").find(|s| {
        s.match_indices(anchor).any(|(i, _)| {
            let left = s[..i].trim_end_matches(['.', ',']);
            let right = s[i + anchor.len()..].trim_start_matches(['.', ',']);
            !left.ends_with(|c: char| c.is_ascii_digit())
                && !right.starts_with(|c: char| c.is_ascii_digit())
        })
    })
}

pub(super) fn check(
    sources: &[Source],
    source: Citation,
    text: &str,
    label: &str,
    request: &str,
) -> Result<()> {
    if !safe(text, 2048) {
        return Err(Error::Invalid);
    }
    let Some(digits) = text
        .split(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))
        .map(|w| w.trim_matches(['.', ',']))
        .find(|w| !w.is_empty())
    else {
        return Ok(());
    };
    let page = &sources
        .get(usize::from(source).wrapping_sub(1))
        .ok_or(Error::Invalid)?
        .text;
    let page = page.to_lowercase().replace(['–', '—', '‑', '-'], " ");
    // A standalone day or model number elsewhere on the page is not
    // evidence about the quoted measurement.
    let quote = text.to_lowercase().replace(['–', '—', '‑', '-'], " ");
    let anchor = if page.contains(&quote) {
        quote.as_str()
    } else {
        digits
    };
    let context = format!("{label} {text}")
        .to_lowercase()
        .replace(['–', '—', '‑', '-'], " ");
    let request = request.to_lowercase();
    let mut header = "";
    let mut dated = None;
    for line in page.lines() {
        if line.starts_with('|') {
            if line.contains(" from ") || line.contains(" until ") {
                header = line;
            }
        } else {
            header = "";
        }
        let Some(near) = sentence(line, anchor) else {
            continue;
        };
        for condition in CONDITIONS {
            let phrase = *condition;
            if near.contains(phrase) && !context.contains(phrase) {
                return Err(why(format!("Source {source} limits {digits} to “{phrase}”. Say so in its row label or omit the figure.")));
            }
        }
        let date = if !header.is_empty() {
            let index = line.split('|').position(|c| c.contains(anchor));
            index.and_then(|i| header.split('|').nth(i)).unwrap_or(near)
        } else {
            near
        };
        if let Some(y) = year(date) {
            if year(&request) == Some(y)
                && month(&request).is_none_or(|m| month(date).is_none_or(|d| d == m))
            {
                return Ok(());
            }
            dated.get_or_insert((y, month(date)));
        } else if let Some(m) = month(date)
            && (date.contains(&format!("in {m}")) || date.contains(&format!("from {m}")))
            && (!context.contains(m) || month(&request).is_some_and(|asked| asked != m))
            && !request.contains(m)
        {
            return Err(why(format!(
                "Source {source} gives {digits} for {m}. Keep the month in the row label."
            )));
        }
    }
    if let Some((y, m)) = dated {
        let period = format!("{} {y}", m.unwrap_or(""));
        if year(&request).is_some_and(|asked| asked != y)
            || month(&request).zip(m).is_some_and(|(a, b)| a != b)
        {
            return Err(why(format!("Source {source} dates {digits} to {period}, not the requested period. Use matching evidence or report insufficient.")));
        }
        if !context.contains(y) || m.is_some_and(|m| !context.contains(m)) {
            return Err(why(format!(
                "Keep the date {period} given for {digits} in its row label."
            )));
        }
    }
    Ok(())
}
