//! What may be drawn as a fact, and where it is from. A value is only ever
//! made by looking it up: on a page that was read, among what the person has
//! here, in what they asked, or by working it out from such values. What is
//! found nowhere makes no value, and its place stays empty.
use super::written::{cited, spoken, Pages, Row, Span, Words};
use super::*;

/// Where a value is from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Basis {
    /// A page that was read.
    Page(Citation),
    /// Something of the person's own: a note, a card, a page only they see.
    Here(Citation),
    /// Their own words.
    Asked,
    /// Worked out from values that stand beside it.
    Worked,
}

/// A value with its origin. Only looking it up makes one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Known {
    words: Words,
    basis: Basis,
}

impl Known {
    pub fn words(&self) -> &[Span] {
        &self.words
    }
    pub fn basis(&self) -> Basis {
        self.basis
    }
}

/// What stands in a place that is for a value.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Place {
    Known(Known),
    /// The agent's own judgement. It never holds a figure.
    Said(Words),
    Empty,
}

/// Every number in a text, written one way: 160.000 and 160,000 are the same,
/// and so are 829,99 and 829.99, or 349 and 349.00.
pub(super) fn figures(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .filter_map(figure)
}

fn figure(text: &str) -> Option<String> {
    let text = text.trim_matches(['.', ',']);
    let mut parts = text.split(['.', ',']);
    let mut out = parts.next().filter(|p| !p.is_empty())?.to_owned();
    for part in parts {
        if part.len() != 3 {
            out.push('.');
        }
        out.push_str(part);
    }
    if out.contains('.') {
        let short = out.trim_end_matches('0').trim_end_matches('.').len();
        out.truncate(short);
    }
    Some(out)
}

/// The numbers a value stands on, without those that only name something:
/// the 4 of "M4", the 3 of "3D".
fn sought(text: &str) -> Vec<String> {
    let mut out = vec![];
    for word in text.split(|c: char| c.is_whitespace() || matches!(c, '/' | '(' | ')')) {
        let Some(at) = word.find(|c: char| c.is_ascii_digit()) else {
            continue;
        };
        let name = word[..at].chars().any(char::is_alphabetic)
            || matches!(
                word.trim_matches(|c: char| !c.is_alphanumeric()),
                "2D" | "3D"
            );
        if !name {
            out.extend(figures(word));
        }
    }
    out
}

/// Small counts stand on every page and prove nothing there.
fn count(number: &str) -> bool {
    number.parse::<u32>().is_ok_and(|n| n <= 12)
}

/// A number that says where it is from by itself: 348 or 4.6, but not 40.
fn telling(number: &str) -> bool {
    number
        .parse::<u64>()
        .map_or(number.contains('.'), |n| n > 100 && n % 10 != 0)
}

/// The figures of one text.
#[derive(Default)]
struct Told(HashSet<String>);

impl Told {
    fn of(text: &str) -> Self {
        Self(figures(text).collect())
    }
    fn holds(&self, number: &str) -> bool {
        self.0.contains(number)
            || number.parse::<u32>().is_ok_and(|n| {
                // "$830" for a price of $829.99 is how people say it.
                let below = format!("{}.9", n.saturating_sub(1));
                n > 0 && self.0.iter().any(|g| g.starts_with(&below))
            })
    }
}

/// The figures of everything an answer may point at.
pub(super) struct Figures {
    pages: Vec<Told>,
    asked: Told,
}

impl Figures {
    pub(super) fn of(sources: &[Source], request: &str) -> Self {
        Self {
            pages: sources.iter().map(|s| Told::of(&s.text)).collect(),
            asked: Told::of(request),
        }
    }

    /// Whether anyone gave this number, or it is one the agent may count.
    pub(super) fn given(&self, number: &str) -> bool {
        count(number)
            || self.asked.holds(number)
            || self.pages.iter().any(|told| told.holds(number))
    }

    fn page(&self, n: Citation) -> Option<&Told> {
        self.pages.get(usize::from(n).wrapping_sub(1))
    }
}

/// The one amount a value comes to.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Amount {
    pub(super) value: i128,
    decimals: u32,
    /// A currency, or the word after the number.
    pub(super) unit: String,
}

impl Amount {
    pub(super) fn of(text: &str) -> Option<Self> {
        let value = formula::amount(text)?;
        let at = text.find(|c: char| c.is_ascii_digit())?;
        let rest = text[at..].trim_start_matches(|c: char| {
            c.is_ascii_digit() || c.is_whitespace() || matches!(c, '.' | ',')
        });
        let unit = match text.chars().find(|c| matches!(c, '$' | '€' | '£' | '¥')) {
            Some(money) => money.to_string(),
            None => rest
                .chars()
                .take_while(|c| c.is_alphabetic() || *c == '%')
                .collect::<String>()
                .to_lowercase(),
        };
        let decimals = figures(text)
            .next()?
            .split_once('.')
            .map_or(0, |(_, rest)| rest.len());
        Some(Self {
            value,
            decimals: u32::try_from(decimals).ok()?.min(6),
            unit,
        })
    }

    fn near(&self, n: i128) -> bool {
        (n - self.value).abs() * 2 <= ONE / 10_i128.pow(self.decimals)
    }

    /// Whether it comes out of what stands beside and above it: their sum or
    /// difference, or one of them so many times.
    fn worked(&self, beside: &[Self], above: &[Self], asked: &[i128]) -> bool {
        let same = |a: &&Self| a.unit == self.unit;
        if above.len() > 1
            && above.iter().all(|a| a.unit == self.unit)
            && self.near(above.iter().map(|a| a.value).sum())
        {
            return true;
        }
        let near: Vec<i128> = beside
            .iter()
            .chain(above)
            .filter(same)
            .map(|a| a.value)
            .collect();
        near.iter().enumerate().any(|(i, a)| {
            near[..i]
                .iter()
                .any(|b| self.near(a + b) || self.near(a - b) || self.near(b - a))
                || asked
                    .iter()
                    .filter(|b| **b != 0)
                    .any(|b| self.near(a * b / ONE) || self.near(a * ONE / b))
        })
    }
}

impl Pages<'_> {
    fn basis(&self, n: Citation) -> Option<Basis> {
        let source = self.get(n)?;
        Some(match source.page {
            Some(_) if !source.entered => Basis::Page(n),
            _ => Basis::Here(n),
        })
    }

    /// Looks a value up. `owner` is the page that speaks for the thing it is
    /// about.
    pub(super) fn place(&self, words: &Words, owner: Citation) -> Place {
        self.place_among(words, owner, |_| false)
    }

    fn place_among(
        &self,
        words: &Words,
        owner: Citation,
        worked: impl FnOnce(&Amount) -> bool,
    ) -> Place {
        let text = spoken(words);
        if text.is_empty() {
            return Place::Empty;
        }
        let known = |mut words: Words, basis| {
            // Every value from a page names it.
            if let Basis::Page(n) | Basis::Here(n) = basis
                && !words.iter().any(|s| s.page().is_some())
            {
                words.push(Span::Cite(n));
            }
            Place::Known(Known { words, basis })
        };
        let named: Vec<Citation> = cited(words)
            .chain((owner > 0).then_some(owner))
            .filter(|n| self.get(*n).is_some())
            .collect();
        let sought = sought(&text);
        if sought.is_empty() {
            // The words it rests on were looked up when they were read.
            let says = words.iter().find(|s| matches!(s, Span::Says { .. }));
            if let Some(says) = says
                && let Some(from) = says.page().and_then(|n| self.basis(n))
            {
                let mut words = only(words, None);
                words.push(says.clone());
                return known(words, from);
            }
            let itself =
                |n: &&Citation| text.split_whitespace().count() > 1 && self.says(**n, &text);
            return named
                .iter()
                .find(itself)
                .copied()
                .or_else(|| self.names(&text))
                .and_then(|n| Some(known(only(words, Some(n)), self.basis(n)?)))
                .unwrap_or_else(|| Place::Said(only(words, None)));
        }
        let all = self.figures();
        let holds = |n: Citation| {
            all.page(n)
                .is_some_and(|told| sought.iter().all(|v| told.holds(v)))
        };
        if let Some(from) = named
            .iter()
            .find(|n| holds(**n))
            .and_then(|n| self.basis(*n))
        {
            return known(words.clone(), from);
        }
        // Told from several of the pages it names.
        let together = |v: &String| {
            let mut pages = named.iter().filter_map(|n| all.page(*n));
            pages.any(|told| told.holds(v))
        };
        if named.len() > 1
            && sought.iter().all(together)
            && let Some(from) = self.basis(named[0])
        {
            return known(words.clone(), from);
        }
        if sought.iter().all(|v| all.asked.holds(v)) {
            return known(only(words, None), Basis::Asked);
        }
        if Amount::of(&text).is_some_and(|value| worked(&value)) {
            return known(only(words, None), Basis::Worked);
        }
        // Named after the wrong page, or none. A round number would be found
        // on one that speaks of something else, unless the words around it
        // stand there too.
        let phrase = text.split_whitespace().count() > 2;
        let tells = sought.iter().any(|v| telling(v));
        let holds = |n: Citation| {
            tells && holds(n)
                || phrase && self.get(n).is_some_and(|s| contains_value(&s.text, &text))
        };
        let mut others = (1..=self.sources.len()).filter_map(|n| Citation::try_from(n).ok());
        others
            .find_map(|n| Some((n, self.basis(n).filter(|_| holds(n))?)))
            .map_or(Place::Empty, |(n, from)| known(only(words, Some(n)), from))
    }

    /// The page that speaks of the people and things a value consists of, when
    /// it consists of nothing else.
    fn names(&self, text: &str) -> Option<Citation> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let big = |w: &&str| w.chars().next().is_some_and(char::is_uppercase);
        let small = |w: &&str| w.chars().count() <= 3 && w.chars().all(char::is_lowercase);
        if words.iter().filter(|w| big(w)).count() < 2 || !words.iter().all(|w| big(w) || small(w))
        {
            return None;
        }
        let mut names = vec![String::new()];
        for word in &words {
            let ends = !big(word) || word.ends_with([',', ';']);
            if big(word)
                && let Some(name) = names.last_mut()
            {
                name.push_str(if name.is_empty() { "" } else { " " });
                name.push_str(word.trim_end_matches([',', ';']));
            }
            if ends {
                names.push(String::new());
            }
        }
        names.retain(|name| !name.is_empty());
        let told = |s: &Source| {
            names
                .iter()
                .all(|name| s.text.contains(name.as_str()) && contains_value(&s.text, name))
        };
        let at = self.sources.iter().position(told)?;
        Citation::try_from(at + 1).ok()
    }

    /// Every place of a table but the names. `heads` are the pages of the
    /// things in its head, where they stand there.
    pub(super) fn places(&self, rows: &[Row], heads: &[Citation]) -> Vec<Vec<Place>> {
        let asked: Vec<i128> = super::numbers(self.request).take(6).collect();
        let columns = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
        let mut above = vec![Vec::new(); columns];
        rows.iter()
            .map(|row| {
                let mut beside = vec![];
                let cells = row.cells.iter().enumerate().skip(1);
                cells
                    .map(|(i, cell)| {
                        let head = heads.get(i).copied().filter(|n| *n > 0);
                        let place = self.place_among(cell, head.unwrap_or(row.source), |v| {
                            v.worked(&beside, &above[i], &asked)
                        });
                        if let Place::Known(known) = &place
                            && let Some(amount) = Amount::of(&spoken(&known.words))
                        {
                            beside.push(amount.clone());
                            above[i].push(amount);
                        }
                        place
                    })
                    .collect()
            })
            .collect()
    }
}

/// The same words, pointing at `n` alone.
fn only(words: &Words, n: Option<Citation>) -> Words {
    let words = words.iter().filter(|s| s.page().is_none());
    words.cloned().chain(n.map(Span::Cite)).collect()
}
