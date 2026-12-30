//! What the person chose among all that was found: pages to open beside each
//! other, or to keep with where they are from. A whole answer is kept the
//! same way.

use super::*;
use std::fmt::Write as _;
use url::Url;
use zephium_host::cards::runs::regional;
use zephium_search::{is_result_redirect, Page, Pair};

/// Pages that stand beside each other in one window.
pub(super) const MOST: usize = 4;

/// Something that was chosen, in the order it was.
pub(super) struct Picked {
    /// Stands for its page, wherever that is seen.
    pub key: u64,
    url: String,
    title: SharedString,
    of: Option<CardId>,
    /// How it is written down.
    source: Source,
}

/// Open these beside each other.
pub struct Together(pub Vec<Chosen>);
impl EventEmitter<Together> for SearchLayer {}

/// Write this down with the search.
pub struct Noted {
    pub search: CardId,
    pub name: SharedString,
    pub words: String,
}
impl EventEmitter<Noted> for SearchLayer {}

/// Keep these among the bookmarks, each by its title and its address.
pub struct Marked(pub Vec<(SharedString, String)>);
impl EventEmitter<Marked> for SearchLayer {}

/// More were chosen than stand beside each other.
pub struct TooMany;
impl EventEmitter<TooMany> for SearchLayer {}

/// A page in a note: how it is called, where it is, and what it says.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Source {
    title: String,
    /// Its address, where that is known for good.
    url: Option<Url>,
    site: String,
    /// The site by itself, for a page whose own address is not known.
    home: Option<Url>,
    /// What it costs there, or when it is from.
    note: String,
    words: String,
}

/// A link as it stands in a note.
fn link(words: &str, url: &Url) -> String {
    let words = words.replace('[', "(").replace(']', ")");
    let url = url.as_str().replace('(', "%28").replace(')', "%29");
    format!("[{words}]({url})")
}

/// Its words are the first of the page, not all of them.
const WORDS: usize = 220;

/// The day that is meant by "3 days ago", as the note is read much later.
fn day_of(when: &str, found: i64) -> String {
    let at = jiff::Timestamp::from_millisecond(found).unwrap_or_else(|_| jiff::Timestamp::now());
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    zephium_search::day_of(when, &at)
}

impl Source {
    fn of(page: &Page, url: Option<Url>, found: i64) -> Self {
        let price = page.price.as_deref().map(regional);
        let when = page.when.as_deref().map(|when| day_of(when, found));
        Self {
            title: page.title.clone(),
            url,
            site: page.site.clone(),
            home: page.at.clone(),
            note: price.or(when).unwrap_or_default(),
            words: page.text.clone().unwrap_or_default(),
        }
    }

    fn line(&self) -> String {
        let title = self.title.trim_end_matches(['…', '.', ' ']);
        let mut line = match &self.url {
            Some(url) => link(title, url),
            None => title.to_owned(),
        };
        let site = match (&self.url, &self.home) {
            (None, Some(home)) if !self.site.is_empty() => link(&self.site, home),
            _ => self.site.clone(),
        };
        // A site that is its own title says it once.
        for part in [site, self.note.clone()] {
            if !part.is_empty() && part != self.title {
                let _ = write!(line, ", {part}");
            }
        }
        line
    }
}

/// Everything of one answer, the way someone would write it down.
pub(super) fn written(sheet: &Sheet, sources: &[Source]) -> String {
    let mut out = Vec::new();
    let about = sheet.about.clone().unwrap_or_default();
    if let Some(said) = &sheet.said {
        let said = [&said.said, &said.note].map(|part| regional(part));
        out.push(said.into_iter().filter(|part| !part.is_empty()).collect());
    } else if !about.is_empty() {
        out.push(vec![about]);
    }
    // Whether it is open just now is of no use later. Its hours are a fact.
    let now = usize::from(sheet.hours.is_some() && sheet.figures.iter().any(|f| f.of.is_none()));
    let figures = sheet.figures.iter().skip(now).map(|figure| {
        let value = regional(&figure.value);
        let value = match figure.of.as_ref().filter(|url| !is_result_redirect(url)) {
            Some(url) => link(&value, url),
            None => value,
        };
        // "503K ratings" is how many, and not what it is called.
        match figure.note.starts_with(|c: char| c.is_ascii_digit()) {
            true => format!("**{value}** {}", figure.note),
            false => format!("**{}** {value}", figure.note),
        }
    });
    let facts = sheet.facts.iter();
    let facts = facts.map(|(name, value)| format!("**{name}** {}", regional(value)));
    let offers = sheet.offers.iter().map(|offer| {
        let price = regional(&offer.price);
        match is_result_redirect(&offer.url) {
            true => format!("- {} {price}", offer.shop),
            false => format!("- {} {price}", link(&offer.shop, &offer.url)),
        }
    });
    out.push(figures.chain(facts).collect());
    out.push(offers.collect());
    let words = sheet.words.iter().map(|words| format!("> {words}"));
    out.push(words.collect());
    out.push(sources.iter().map(|s| format!("- {}", s.line())).collect());
    joined(out)
}

/// Two answers in one note: what is known of both, and where each is from.
pub(super) fn written_both(names: [&str; 2], pair: &Pair, sources: &[Source]) -> String {
    let mut out: Vec<Vec<String>> = Vec::new();
    for row in &pair.rows {
        let values = row.values.each_ref().map(|told| {
            let value = regional(&told.value);
            match told.of.as_ref().filter(|url| !is_result_redirect(url)) {
                Some(url) => link(&value, url),
                None => value,
            }
        });
        let of = |i: usize| format!("- {}: {}", names[i], values[i]);
        out.push(vec![format!("**{}**", row.name), of(0), of(1)]);
    }
    let both = pair.both.iter();
    let both = both.map(|(name, value)| format!("**{name}**, both: {}", regional(value)));
    out.push(both.collect());
    out.push(sources.iter().map(|s| format!("- {}", s.line())).collect());
    joined(out)
}

/// Only what was chosen, each with the first of what it says.
pub(super) fn written_picks<'a>(sources: impl Iterator<Item = &'a Source>) -> String {
    let parts = sources.map(|source| {
        let mut lines = vec![format!("- {}", source.line())];
        if !source.words.is_empty() {
            lines.push(format!("> {}", first_of(&source.words)));
        }
        lines
    });
    joined(parts.collect())
}

fn joined(parts: Vec<Vec<String>>) -> String {
    let parts = parts.into_iter().filter(|part| !part.is_empty());
    let parts: Vec<_> = parts.map(|part| part.join("\n")).collect();
    parts.join("\n\n")
}

/// Its first words, up to the end of a sentence or at least of a word.
fn first_of(words: &str) -> String {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((end, _)) = words.char_indices().nth(WORDS) else {
        return words;
    };
    let cut = &words[..end];
    if let Some(at) = cut.rfind(". ").filter(|at| *at > end / 2) {
        return cut[..=at].to_owned();
    }
    let at = cut.rfind(' ').unwrap_or(end);
    format!("{}…", cut[..at].trim_end_matches([',', ';', ':', '.']))
}

impl SearchLayer {
    /// Which one of those that were chosen it is, from the first on.
    pub(super) fn pick_of(&self, spot: Spot) -> Option<usize> {
        if self.picked.is_empty() {
            return None;
        }
        let (key, ..) = self.thing(spot)?;
        self.picked.iter().position(|picked| picked.key == key)
    }

    /// Chooses it with the others, or leaves it out again.
    pub(super) fn pick(&mut self, spot: Spot, cx: &mut Context<Self>) {
        if let Some(at) = self.pick_of(spot) {
            self.picked.remove(at);
        } else if self.picked.len() == MOST {
            cx.emit(TooMany);
        } else if let Some(picked) = self.picked_from(spot) {
            self.picked.push(picked);
        }
        self.lay(cx);
    }

    fn picked_from(&self, spot: Spot) -> Option<Picked> {
        let (key, url, title, _) = self.thing(spot)?;
        Some(Picked {
            key,
            url: url.to_string(),
            title,
            of: match spot {
                Spot::Held(row, i) => self.held_page(row, i).map(|(card, ..)| card),
                _ => None,
            },
            source: self.source(spot)?,
        })
    }

    /// Nothing is chosen any more. False if nothing was.
    pub(super) fn pick_none(&mut self, cx: &mut Context<Self>) -> bool {
        let had = !self.picked.is_empty();
        self.picked.clear();
        if had {
            self.lay(cx);
        }
        had
    }

    /// Opens what was chosen beside each other. False if nothing was.
    pub(super) fn open_picked(&mut self, cx: &mut Context<Self>) -> bool {
        let pages = self.picked.drain(..).map(|picked| Chosen {
            key: picked.key,
            url: picked.url,
            title: picked.title,
            picture: None,
            wish: Wish::Beside,
            of: picked.of,
        });
        let pages: Vec<_> = pages.collect();
        if pages.is_empty() {
            return false;
        }
        cx.emit(Together(pages));
        self.lay(cx);
        true
    }

    /// Where a page really is. The engine's own way to it is known only once
    /// the person has gone there.
    fn address(&self, key: u64, url: &Url) -> Option<Url> {
        if !is_result_redirect(url) {
            return Some(url.clone());
        }
        let mut opened = self.opened.values().flatten();
        let page = opened.find(|page| page.key == key)?;
        Url::parse(page.url.as_deref()?).ok()
    }

    /// The page behind something, as it stands in a note.
    fn source(&self, spot: Spot) -> Option<Source> {
        let (key, url, title, _) = self.thing(spot)?;
        let url = self.address(key, url);
        if let Spot::Page(i) = spot {
            return Some(Source::of(
                self.sheet()?.pages.get(i)?,
                url,
                self.found_at(),
            ));
        }
        let mut source = Source {
            title: title.into(),
            url,
            ..Source::default()
        };
        let Some(sheet) = self.sheet().filter(|_| self.laid.halves.is_none()) else {
            return Some(source);
        };
        match spot {
            Spot::Side(g, i) => match self.laid.sides.get(g)?.0 {
                super::place::Beside::Clips => {
                    let clip = sheet.clips.get(i)?;
                    source.site = clip.by.clone();
                    source.note = clip.length.clone().unwrap_or_default();
                }
                super::place::Beside::Offers => {
                    source.note = regional(&sheet.offers.get(i)?.price);
                }
                super::place::Beside::Added(_) => {
                    let page = &sheet.brought.get(i)?.page;
                    return Some(Source::of(page, source.url, self.found_at()));
                }
                kind => {
                    let page = kind.pages(sheet)?.get(i)?;
                    return Some(Source::of(page, source.url, self.found_at()));
                }
            },
            Spot::Jump(i) => source.note = regional(sheet.jumps.get(i)?.note.as_deref()?),
            Spot::Mark(i) => source.note = regional(&sheet.figures.get(i)?.value),
            _ => {}
        }
        Some(source)
    }

    /// The first pages of an answer, as they stand in a note.
    fn sources(&self, sheet: &Sheet) -> Vec<Source> {
        let first = sheet.pages.iter().take(sheet.first_pages());
        first
            .map(|page| {
                let url = self.address(key(&page.id), &page.url);
                Source::of(page, url, self.found_at())
            })
            .collect()
    }

    /// When the open search was asked.
    fn found_at(&self) -> i64 {
        self.now.as_ref().map_or(0, |now| now.row.time)
    }

    /// Writes down what was chosen, or all of the answer.
    pub(in crate::shell) fn note(&mut self, cx: &mut Context<Self>) {
        let Some(noted) = self.noted() else { return };
        cx.emit(noted);
        self.pick_none(cx);
    }

    fn noted(&self) -> Option<Noted> {
        let now = self.now.as_ref().filter(|now| now.shown.is_some())?;
        let picks = || written_picks(self.picked.iter().map(|picked| &picked.source));
        let both = self.both().zip(self.laid.halves.as_ref());
        let (search, name, words) = if let Some((both, halves)) = both {
            let [one, other] = both.map(Row::thing);
            let words = if self.picked.is_empty() {
                let first = both.map(|row| self.sources(&row.sheet).into_iter().next());
                let first: Vec<_> = first.into_iter().flatten().collect();
                written_both([&one, &other], &halves.pair, &first)
            } else {
                picks()
            };
            (both[0].card()?, format!("{one} and {other}").into(), words)
        } else {
            let words = if self.picked.is_empty() {
                written(&now.row.sheet, &self.sources(&now.row.sheet))
            } else {
                picks()
            };
            (now.row.card()?, now.row.name(), words)
        };
        let is_there = !words.is_empty();
        is_there.then_some(Noted {
            search,
            name,
            words,
        })
    }

    /// There is something to write down.
    pub(super) fn can_note(&self) -> bool {
        self.now.as_ref().is_some_and(|now| {
            now.shown.is_some() && now.row.card().is_some() && !now.run && now.found()
        })
    }

    /// A note about what is open lies in the workspace.
    pub(super) fn is_noted(&self) -> bool {
        let card = match self.both() {
            Some(both) => both[0].card(),
            None => self.card(),
        };
        card.is_some_and(|card| self.notes.contains_key(&card))
    }

    /// Keeps what was chosen among the bookmarks, or what is at `spot`.
    /// False if there is nothing.
    pub(in crate::shell) fn bookmark(&mut self, cx: &mut Context<Self>) -> bool {
        let at = self.cursor.or(self.over);
        let mut pages: Vec<_> = self.picked.iter().map(|p| p.source.clone()).collect();
        if pages.is_empty() {
            pages.extend(at.and_then(|spot| self.source(spot)));
        }
        if pages.is_empty() {
            return false;
        }
        let pages = pages.into_iter().filter_map(|source| {
            let url = source.url?.to_string();
            Some((source.title.into(), url))
        });
        cx.emit(Marked(pages.collect()));
        self.pick_none(cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(title: &str, url: Option<&str>) -> Source {
        Source {
            title: title.into(),
            url: url.map(|url| Url::parse(url).expect("an address")),
            site: "Moor".into(),
            home: Url::parse("https://moor.example/").ok(),
            ..Source::default()
        }
    }

    #[test]
    fn a_page_is_written_down_with_where_it_is() {
        let known = source("A [good] kettle", Some("https://moor.example/a_(b)"));
        let line = "[A (good) kettle](https://moor.example/a_%28b%29), Moor";
        assert_eq!(known.line(), line);
        // One whose address only the engine knows says whose it is.
        let coded = Source {
            note: "€20".into(),
            ..source("A kettle", None)
        };
        let line = "A kettle, [Moor](https://moor.example/), €20";
        assert_eq!(coded.line(), line);
        let long = "It boils. ".repeat(40);
        let told = Source {
            words: long,
            ..known
        };
        let words = written_picks([&told, &coded].into_iter());
        let lines: Vec<_> = words.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[1].starts_with("> It boils. ") && lines[1].ends_with("It boils."));
        assert_eq!(lines[3], format!("- {line}"));
    }

    #[test]
    fn an_answer_is_written_down_with_all_that_is_known() {
        let sheet = Sheet {
            about: Some("Tower in Moor".into()),
            words: Some("It stands by the sea.".into()),
            facts: vec![("Height".into(), "30 m".into())],
            ..Sheet::default()
        };
        let sources = [source("The tower", Some("https://moor.example/tower"))];
        assert_eq!(
            written(&sheet, &sources),
            "Tower in Moor\n\n**Height** 30 m\n\n> It stands by the sea.\n\n\
             - [The tower](https://moor.example/tower), Moor"
        );
    }
}
