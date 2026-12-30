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
    /// The answer this one goes on from. It is no page, so nothing names it.
    Before,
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
    /// Another of the things was measured in this, and this one was not.
    Open,
    /// Something is said of another in this, and nothing of this one.
    Unsaid,
    Empty,
}

impl Place {
    /// Its words as a cell begins.
    pub(super) fn begun(self) -> Self {
        match self {
            Self::Known(Known { words, basis }) => Self::Known(Known {
                words: super::each::begun(words),
                basis,
            }),
            Self::Said(words) => Self::Said(super::each::begun(words)),
            other => other,
        }
    }
}

/// A number, written one way: 160.000 and 160,000 are the same, and so are
/// 829,99 and 829.99, or 100K and 100,000.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Figure {
    text: String,
    /// It only names something: the 4 of "M4", the 3 of "3D".
    named: bool,
    /// Said shortly, it stands for every number that rounds to it: 1.3 million
    /// for 1,297,000.
    round: Option<f64>,
    /// "5 M" may be five million, or five of something, and "7B" is written
    /// "7b" elsewhere.
    plain: Option<String>,
}

/// Every number in a text.
pub(super) fn figures(text: &str) -> Vec<Figure> {
    figures_in(&formula::joined(text))
}

fn figures_in(text: &str) -> Vec<Figure> {
    let digit = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',');
    let mut out = vec![];
    let mut at = 0;
    while let Some(from) = text[at..].find(|c: char| c.is_ascii_digit()) {
        let from = at + from;
        let run = text[from..].find(|c| !digit(c));
        let end = run.map_or(text.len(), |n| from + n);
        at = end;
        let Some(number) = figure(&text[from..end]) else {
            continue;
        };
        let apart = |c: char| c.is_whitespace() || matches!(c, '/' | '(' | ')');
        let before = text[..from].rsplit(apart).next().unwrap_or_default();
        let whole = &text[from - before.len()..];
        let whole = whole.split(apart).next().unwrap_or_default();
        let whole = whole.trim_matches(|c: char| !c.is_alphanumeric());
        let named = before.chars().any(char::is_alphabetic) || matches!(whole, "2D" | "3D");
        let ended = text[from..end].ends_with([',', '.']);
        let after = &text[end..];
        let rest = after.trim_start_matches([' ', '\u{a0}', '\u{202f}', '-']);
        let letters = rest.find(|c: char| !c.is_alphabetic());
        let (unit, behind) = rest.split_at(letters.unwrap_or(rest.len()));
        let close = rest.len() == after.len();
        // "3 M5 chips" are three.
        let counts = !ended && !named && !behind.starts_with(|c: char| c.is_ascii_digit());
        let times = counts.then(|| zephium_search::times(unit, close)).flatten();
        let Some(zeros) = times else {
            out.push(Figure {
                named,
                ..Figure::exactly(number)
            });
            continue;
        };
        // Three places before such a word are not thousands: 1.297 million.
        let number = match text[from..end].split_once('.') {
            Some((whole, rest)) if !rest.contains(['.', ',']) && !whole.contains(',') => {
                format!("{whole}.{rest}")
            }
            _ => number,
        };
        out.push(Figure {
            round: rounds(&number, zeros),
            plain: (!close || unit == "B").then(|| number.clone()),
            text: longer(&number, zeros),
            named,
        });
    }
    out
}

/// The number with so many places more: 2.5 and three are 2500.
fn longer(number: &str, zeros: usize) -> String {
    let (whole, rest) = number.split_once('.').unwrap_or((number, ""));
    let (moved, left) = rest.split_at(rest.len().min(zeros));
    let mut out = format!("{whole}{moved:0<zeros$}");
    if !left.is_empty() {
        out.push('.');
        out.push_str(left);
    }
    let short = out.trim_start_matches('0').len().max(1);
    out.split_off(out.len() - short)
}

/// Half of the last place it gives.
fn rounds(number: &str, zeros: usize) -> Option<f64> {
    let given = number.split_once('.').map_or(0, |(_, rest)| rest.len());
    let places = i32::try_from(zeros).ok()? - i32::try_from(given).ok()?;
    Some(10_f64.powi(places) / 2.)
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

/// Whether something costs nothing, by the word for it. A trial does only for
/// a while, and "cookie-free" says nothing of money.
fn is_free(text: &str) -> bool {
    const FREE: [&str; 10] = [
        "free",
        "gratis",
        "kostenlos",
        "gratuit",
        "gratuite",
        "gratuito",
        "darmo",
        "darmowy",
        "безкоштовно",
        "бесплатно",
    ];
    const OF: [&str; 9] = [
        "trial", "trials", "shipping", "delivery", "returns", "from", "of", "to", "test",
    ];
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let plain = |w: &str| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        };
        let next = words.peek().map(|w| plain(w)).unwrap_or_default();
        if FREE.contains(&plain(word).as_str()) && !OF.contains(&next.as_str()) {
            return true;
        }
    }
    false
}

/// The numbers a value stands on, without those that only name something.
/// One that says only that it is free stands on nothing being asked for it.
pub(super) fn sought(text: &str) -> Vec<Figure> {
    let mut out = figures(text);
    out.retain(|f| !f.named);
    if out.is_empty() && only_free(text) {
        out.push(Figure::exactly("0".to_owned()));
    }
    out
}

pub(super) fn only_free(text: &str) -> bool {
    text.split_whitespace().count() <= 2 && is_free(text)
}

impl Figure {
    fn exactly(text: String) -> Self {
        Self {
            text,
            named: false,
            round: None,
            plain: None,
        }
    }
}

/// The number a word stands for, as far as people write them out.
fn counted(word: &str) -> Option<&'static str> {
    const COUNTS: [(&str, &str); 12] = [
        ("1", "once einmal einmalig раз"),
        ("2", "two twice zwei zweimal deux dos два дві двічі дважды"),
        ("3", "three thrice drei dreimal trois tres три тричі трижды"),
        ("4", "four vier quatre cuatro чотири четыре"),
        ("5", "five fünf cinq cinco пʼять пять"),
        ("6", "six sechs seis шість шесть"),
        ("7", "seven sieben sept siete сім семь"),
        ("8", "eight acht huit ocho вісім восемь"),
        ("9", "nine neun neuf nueve девʼять девять"),
        ("10", "ten zehn dix diez десять"),
        ("11", "eleven elf onze once одинадцять одиннадцать"),
        ("12", "twelve zwölf douze doce дванадцять двенадцать"),
    ];
    let long = (2..=12).contains(&word.chars().count());
    let word = long.then(|| word.to_lowercase())?;
    let says = |(_, words): &&(&str, &str)| words.split(' ').any(|w| w == word);
    COUNTS.iter().find(says).map(|(number, _)| *number)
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
        // On a page "19.50 176" may just as well be a price and the pages.
        let said = figures(text).into_iter().chain(figures_in(text));
        Self(
            said.flat_map(|f| [Some(f.text), f.plain].into_iter().flatten())
                .collect(),
        )
    }

    /// A page that says something is free says that it costs 0, and one that
    /// says "two or three times" says 2 and 3.
    fn on(page: &str) -> Self {
        let mut told = Self::of(page);
        let words = page.split(|c: char| !c.is_alphabetic());
        told.0.extend(words.filter_map(counted).map(str::to_owned));
        if is_free(page) {
            told.0.insert("0".to_owned());
        }
        told
    }
    fn holds(&self, figure: &Figure) -> bool {
        let number = &figure.text;
        let about = |round: f64| {
            let is = number.parse::<f64>().unwrap_or(f64::NAN);
            let near = |g: &String| g.parse::<f64>().is_ok_and(|g| (g - is).abs() <= round);
            self.0.iter().any(near)
        };
        self.0.contains(number)
            || figure.plain.as_ref().is_some_and(|n| self.0.contains(n))
            || figure.round.is_some_and(about)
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
            pages: sources.iter().map(|s| Told::on(&s.text)).collect(),
            asked: Told::of(request),
        }
    }

    /// Whether anyone gave this number, or it is one the agent may count.
    pub(super) fn given(&self, number: &Figure) -> bool {
        count(&number.text)
            || self.asked.holds(number)
            || self.pages.iter().any(|told| told.holds(number))
    }

    fn page(&self, n: Citation) -> Option<&Told> {
        self.pages.get(usize::from(n).wrapping_sub(1))
    }
}

/// Whether each figure and each name in one line stands in what was said
/// there, or was asked with.
pub(super) fn stated(line: &str, said: &str, asked: &str) -> bool {
    let (told, question) = (Told::of(said), Told::of(asked));
    let given = |f: &Figure| told.holds(f) || question.holds(f);
    let words = |text: &str| -> HashSet<String> {
        let words = text.split(|c: char| !c.is_alphanumeric());
        words.map(str::to_lowercase).collect()
    };
    let there = &words(said) | &words(asked);
    // "27 Dec" says the same as "27 December".
    let short = |a: &str, b: &str| a.chars().count() >= 3 && b.starts_with(a);
    let same =
        |w: &str| there.contains(w) || there.iter().any(|other| short(w, other) || short(other, w));
    // The first word is large wherever a line begins.
    let mut names = (line.split(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .skip(1)
        .filter(|w| w.chars().next().is_some_and(char::is_uppercase));
    figures(line).iter().all(given) && names.all(|w| same(&w.to_lowercase()))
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
        let digits = text[at..].find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')));
        let decimals = figure(&text[at..digits.map_or(text.len(), |n| at + n)])?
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
        if measures::is_unsaid(&text) {
            return Place::Unsaid;
        }
        if measures::is_open(&text) {
            return Place::Open;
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
            // One word alone proves nothing, unless it is a mark such as IPX8.
            let exact = text.contains(char::is_whitespace) || text.contains(char::is_numeric);
            let itself = |n: &&Citation| exact && self.says(**n, &text);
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
        let together = |v: &Figure| {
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
        let tells = sought.iter().any(|v| telling(&v.text));
        let holds = |n: Citation| {
            tells && holds(n)
                || phrase && self.get(n).is_some_and(|s| contains_value(&s.text, &text))
        };
        let mut others = (1..=self.sources.len()).filter_map(|n| Citation::try_from(n).ok());
        others
            .find_map(|n| Some((n, self.basis(n).filter(|_| holds(n))?)))
            .map_or_else(
                // That it is free is a word of the agent's then, as any other.
                || {
                    if only_free(&text) {
                        Place::Said(only(words, None))
                    } else if self.said_before(&sought) {
                        known(only(words, None), Basis::Before)
                    } else {
                        Place::Empty
                    }
                },
                |(n, from)| known(only(words, Some(n)), from),
            )
    }

    /// "€246 (€82 a night)" for three nights: the page says one of the two,
    /// and the other is that so many times.
    fn reckoned(&self, words: &Words, owner: Citation, many: &[i128]) -> Place {
        let named = cited(words).chain((owner > 0).then_some(owner));
        let sought = sought(&spoken(words));
        for n in named {
            let (Some(told), Some(basis)) = (self.figures().page(n), self.basis(n)) else {
                continue;
            };
            let (there, not): (Vec<_>, Vec<_>) = sought.iter().partition(|f| told.holds(f));
            let ([rate], [sum]) = (&there[..], &not[..]) else {
                continue;
            };
            let of = |f: &Figure| Amount::of(&f.text);
            let (Some(rate), Some(sum)) = (of(rate), of(sum)) else {
                continue;
            };
            if many.iter().any(|m| sum.near(rate.value * m / ONE)) {
                return Place::Known(Known {
                    words: only(words, Some(n)),
                    basis,
                });
            }
        }
        Place::Empty
    }

    pub(super) fn is_answer(&self, n: Citation) -> bool {
        let source = self.sources.get(usize::from(n).wrapping_sub(1));
        source.is_some_and(|s| s.page.is_none() && matches!(s.kind, CardKind::Answer(_)))
    }

    /// The page an answer from before had the figures of this sentence from:
    /// the shortest passage that has them all. Without a figure nobody knows.
    pub(super) fn stated_on(&self, sentence: &str) -> Option<Citation> {
        let sought = sought(sentence);
        let all = (!sought.is_empty()).then(|| self.figures())?;
        let pages = (1..).zip(self.sources).filter(|(_, s)| s.page.is_some());
        pages
            .filter(|(n, _)| {
                let told = all.page(*n);
                told.is_some_and(|told| sought.iter().all(|v| told.holds(v)))
            })
            .min_by_key(|(_, s)| s.text.len())
            .map(|(n, _)| n)
    }

    /// Whether an answer from before says all of these.
    fn said_before(&self, sought: &[Figure]) -> bool {
        let all = self.figures();
        let mut told = (1..).zip(self.sources).filter_map(|(n, source)| {
            let answer = matches!(source.kind, CardKind::Answer(_));
            answer.then(|| all.page(n)).flatten()
        });
        told.any(|told| sought.iter().all(|v| told.holds(v)))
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
    /// things in its head, where they stand there. What a column is for so
    /// many of, "for 3 nights", is worked out from what stands beside it.
    pub(super) fn places(
        &self,
        columns: &[String],
        rows: &[Row],
        heads: &[Citation],
    ) -> Vec<Vec<Place>> {
        let many: Vec<Vec<i128>> = (columns.iter())
            .map(|name| {
                let words = name.split(|c: char| !c.is_alphanumeric());
                let words = words.map(|word| counted(word).unwrap_or(word));
                words.filter_map(formula::amount).collect()
            })
            .collect();
        let asked: Vec<i128> = super::numbers(&self.request).take(6).collect();
        let across = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
        let mut above = vec![Vec::new(); across];
        rows.iter()
            .map(|row| {
                let mut beside = vec![];
                let cells = row.cells.iter().enumerate().skip(1);
                cells
                    .map(|(i, cell)| {
                        let head = heads.get(i).copied().filter(|n| *n > 0);
                        let owner = head.unwrap_or(row.source);
                        let many = many.get(i).map_or(&[][..], Vec::as_slice);
                        let many = [&asked, many].concat();
                        let place =
                            self.place_among(cell, owner, |v| v.worked(&beside, &above[i], &many));
                        let place = match place {
                            Place::Empty => self.reckoned(cell, owner, &many),
                            place => place,
                        };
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

#[cfg(test)]
mod tests {
    use super::super::written::{read, tests::page, Pages};
    use super::*;

    fn told(words: &str) -> Vec<String> {
        figures(words).into_iter().map(|f| f.text).collect()
    }

    #[test]
    fn a_number_is_the_same_however_short_it_is_written() {
        for (short, long) in [
            ("100K", "100,000"),
            ("10k", "10.000"),
            ("1 million", "1,000,000"),
            ("2.5 Mio.", "2 500 000"),
            ("1.297 million", "1,297,000"),
            ("$5B", "$5,000,000,000"),
        ] {
            assert_eq!(told(short), told(long), "{short} and {long}");
        }
        // How far, how much of it, and what only bears a number.
        assert_eq!(told("10m deep, 3 M5 chips, 48 MP"), ["10", "3", "5", "48"]);
    }

    /// A question that goes on from an answer may name that answer. What a
    /// person wants to see is the page, at the words themselves.
    #[test]
    fn a_mark_of_the_answer_before_leads_to_its_page() {
        let line = "product: A7C II | resolution: 33 MP | body only";
        let mut before = page("https://camera.example", "33 MP [1], and light", false);
        before.page = None;
        before.kind = CardKind::Answer(ResourceId::generate());
        let whole = format!("{line}\nWhat others say of it");
        let sources = [
            before,
            page("https://camera.example", &whole, false),
            page("https://camera.example", line, false),
        ];
        let pages = Pages::new(&sources, "What resolution does it have?");
        let marks = |answer: &str| match &read(answer, &pages)[..] {
            [Part::Written {
                section: Section::Text { words },
                ..
            }] => words.iter().filter_map(Span::page).collect::<Vec<_>>(),
            _ => panic!("no words"),
        };
        assert_eq!(marks("It has 33 MP [1]."), [3]);
        assert!(marks("It has 45 MP [1].").is_empty());
        assert!(marks("It is light [1].").is_empty());
    }

    #[test]
    fn a_value_holds_on_a_page_that_says_it_in_its_own_way() {
        let sources = [
            page(
                "https://count.example/pricing",
                "Hobby\nFree\nUp to 100K events per month\n6 months data retention",
                false,
            ),
            page(
                "https://plain.example/pricing",
                "Starter $9/month 250 sites. Up to 10k monthly pageviews. Start your free trial. Plus $19.50 176 sites",
                false,
            ),
            page(
                "https://models.example/run",
                "qwen3:32b runs on 24 GB. Downloaded 23,114 times. Its case is rated IPX8.",
                false,
            ),
        ];
        let pages = Pages::new(&sources, "a free way to count visitors");
        let place = |words: &str, n| {
            let table = format!("| | A |\n|---|---|\n| **It** [{n}] | {words} [{n}] |");
            match &read(&table, &pages)[..] {
                [Part::Written {
                    section: Section::Grid { rows, .. },
                    ..
                }] => pages.places(&[], rows, &[])[0].first().cloned(),
                // Without one value that holds, the whole form goes.
                _ => None,
            }
        };
        let from = |n| Some(Basis::Page(n));
        let basis = |words: &str, n| match place(words, n) {
            Some(Place::Known(known)) => Some(known.basis()),
            _ => None,
        };
        for (words, n) in [
            ("100,000", 1),
            ("100,000 events", 1),
            ("$0", 1),
            ("Free", 1),
            ("10,000 page views", 2),
            ("$9", 2),
            ("$19.50", 2),
            ("176", 2),
            ("32B", 3),
            ("23K", 3),
            ("IPX8", 3),
        ] {
            assert_eq!(basis(words, n), from(n), "{words}");
        }
        // A free trial is no price, and a rounder number is no closer one.
        assert_eq!(basis("$0", 2), None);
        assert_eq!(basis("23,400", 3), None);
        assert!(matches!(place("Free", 2), Some(Place::Said(_))));
    }
}
