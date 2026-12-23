//! Something made of parts that follow one another: a script by its scenes, a
//! talk, a lesson, a recipe. Each has a name, its own words, and when it comes
//! where that is known.
use super::written::{line, unmarked, Pages};
use super::*;
use std::borrow::Cow;

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Chapter {
    pub at: String,
    pub name: String,
    pub words: Words,
    /// The page whose picture shows it.
    pub picture: Citation,
    /// What only the person can put here. Its place stays empty for them.
    pub yours: String,
    /// What is seen meanwhile, in a few words.
    pub seen: String,
    /// The few lines of code that are seen.
    pub code: String,
}

const MOST: usize = 16;
/// More lines are no longer seen at a glance.
const CODE: usize = 8;

/// "0:20 | Why now | [3]", or "0:20 Why now" on a line of its own.
fn head(raw: &str, pages: &Pages) -> Option<Chapter> {
    let bold = raw.starts_with("**") && raw.trim_end_matches(':').ends_with("**");
    let set = raw.starts_with('#') || bold;
    let text = raw.trim_start_matches(['#', '*', '-', ' ']);
    let text = text.trim_end_matches(':').trim_end_matches('*').trim();
    let mut cells = text.trim_matches('|').split('|').map(str::trim);
    let (at, name, shown) = match raw.contains(" | ") || raw.starts_with('|') {
        true if raw.starts_with('|') => ("", cells.next()?, cells.next()),
        true => (cells.next()?, cells.next()?, cells.next()),
        false => match days::time(text) {
            Some((at, name)) if set || name.chars().count() <= 48 => (at, name, None),
            None if set => ("", text, None),
            _ => return None,
        },
    };
    if at.chars().count() > 16 || name.is_empty() {
        return None;
    }
    let picture = shown
        .and_then(|n| n.trim_matches(['[', ']', '(', ')']).parse().ok())
        .filter(|n| pages.get(*n).is_some_and(Source::pictured));
    Some(Chapter {
        at: at.replace('-', "–"),
        name: truncate(&spoken(&line(name, pages)), 80).0,
        picture: picture.unwrap_or(0),
        ..Default::default()
    })
}

/// Words that are to be said need no quotation marks around all of them,
/// whether or not a page stands behind them.
fn unquoted(said: &str) -> Cow<'_, str> {
    let said = said.trim();
    let mut words = said;
    while let Some(at) = words.strip_suffix(']').and_then(|w| w.rfind('[')) {
        words = words[..at].trim_end();
    }
    let pages = &said[words.len()..];
    let bare = [('"', '"'), ('“', '”'), ('„', '“'), ('«', '»')];
    let bare = bare
        .into_iter()
        .find_map(|(from, to)| words.strip_prefix(from)?.strip_suffix(to));
    match bare.filter(|s| !s.contains(['"', '“', '”', '„', '«', '»'])) {
        Some(bare) if pages.is_empty() => bare.into(),
        Some(bare) => format!("{bare}{pages}").into(),
        None => said.into(),
    }
}

pub(super) fn read(body: &str, pages: &Pages) -> Vec<Chapter> {
    let mut parts: Vec<(Chapter, Vec<&str>)> = vec![];
    for raw in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let code = raw.strip_prefix("code:");
        if let (Some(code), Some((part, _))) = (code, parts.last_mut()) {
            if part.code.lines().count() < CODE {
                let code = code.strip_prefix(' ').unwrap_or(code);
                // A line keeps where it begins.
                let (margin, code) = code.split_at(code.len() - code.trim_start().len());
                part.code
                    .push_str(&" ".repeat(margin.chars().count().min(24)));
                part.code.push_str(&truncate(code, 160).0);
                part.code.push('\n');
            }
        } else if let Some(part) = head(raw, pages) {
            if parts.len() == MOST {
                break;
            }
            parts.push((part, vec![]));
        } else if let Some((part, said)) = parts.last_mut() {
            let raw = unmarked(raw);
            let (key, rest) = raw.split_once(':').unwrap_or_default();
            match key.trim().trim_matches('*').to_ascii_lowercase().as_str() {
                "yours" => part.yours = truncate(rest.trim(), 240).0,
                "seen" => part.seen = spoken(&line(&truncate(rest.trim(), 240).0, pages)),
                "said" => said.push(rest.trim()),
                _ => said.push(raw),
            }
        }
    }
    parts
        .into_iter()
        .map(|(part, said)| Chapter {
            words: line(&unquoted(&said.join(" ")), pages),
            code: part.code.trim_end().to_owned(),
            ..part
        })
        .collect()
}

pub(super) fn hold(parts: &[Chapter], pages: &Pages) -> bool {
    (1..=MOST).contains(&parts.len())
        && parts.iter().all(|p| {
            maybe(&p.at, 48)
                && safe(&p.name, 320)
                && (p.words.is_empty() || super::written::holds_line(&p.words, pages))
                && maybe(&p.yours, 1024)
                && maybe(&p.seen, 1024)
                && maybe(&p.code, 8 * 1024)
                && (p.picture == 0 || pages.get(p.picture).is_some())
        })
}

impl Chapter {
    pub(super) fn plain(&self) -> String {
        let said = plainly(&self.words);
        let said = if said.is_empty() { &self.yours } else { &said };
        let seen = match self.seen.is_empty() {
            true => String::new(),
            false => format!("\n[{}]", self.seen),
        };
        let code = match self.code.is_empty() {
            true => String::new(),
            false => format!("\n{}", self.code),
        };
        format!("{} {}\n{said}{seen}{code}", self.at, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::super::written::tests::page;
    use super::*;

    #[test]
    fn a_script_is_read_scene_by_scene_and_what_only_they_can_say_stays_theirs() {
        let pages = [page("https://zed.dev/blog", "Zed draws like a game.", true)];
        let pages = Pages::new(&pages, "a video about it");
        let body = "0:00 | Opening | [1]\nsaid: “This is one frame.\nIt has eight milliseconds.” [1]\nseen: a frame, taken apart\ncode: fn frame() {\ncode:     draw()\ncode: }\n\n0:20-1:10 | Why now | [9]\nPeople leave web views. [1]\n| Would I take it\nyours: what speaks for it\n";
        let parts = read(body, &pages);
        assert!(hold(&parts, &pages));
        let of = |i: usize| {
            (
                parts[i].at.as_str(),
                parts[i].name.as_str(),
                parts[i].picture,
            )
        };
        assert_eq!(of(0), ("0:00", "Opening", 1));
        // There is no such page.
        assert_eq!(of(1), ("0:20–1:10", "Why now", 0));
        assert_eq!(of(2), ("", "Would I take it", 0));
        let said = "This is one frame. It has eight milliseconds.";
        assert_eq!(parts[0].seen, "a frame, taken apart");
        assert_eq!(spoken(&parts[0].words), said);
        assert_eq!(parts[0].code, "fn frame() {\n    draw()\n}");
        assert!(parts[2].words.is_empty());
        assert_eq!(parts[2].yours, "what speaks for it");
        assert_eq!(read("## 1:30 The end\nGood night.", &pages)[0].at, "1:30");
        assert!(read("Only words here.", &pages).is_empty());
    }
}
