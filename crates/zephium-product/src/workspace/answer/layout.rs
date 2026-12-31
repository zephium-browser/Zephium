//! How an answer stands on the canvas. What is in it says which of six ways
//! suits, so nothing has to name one. Values in it are `Known`, and there is
//! no other way to put one there: what nobody gave is an empty place.
use super::known::Basis;
use super::written::{spoken, Pages};
use super::*;

/// An answer: what it comes to, the few words that decide, and the things.
pub struct Layout {
    pub head: Option<String>,
    pub words: Vec<Words>,
    /// What it asked them before it began, and what they said.
    pub told: Option<(String, String)>,
    /// What it went by where nobody said it, each for them to change.
    pub by: Vec<String>,
    pub stands: Stands,
    /// What it asks back, which is answered where one asks on.
    pub asks: Option<Words>,
    /// What could be done next, in the person's words.
    pub next: Vec<String>,
    /// Blocks that no thing shows, in their order. They stand below it.
    pub rest: Vec<u16>,
    /// Every thing in it as it was written, for where they stand plainly one
    /// below the other.
    pub plain: Vec<u16>,
    /// The person settled on the one it takes.
    pub chosen: bool,
    /// The lines of its lists the person ticked off.
    pub ticked: Vec<String>,
    /// More of it is still to come, below what stands.
    pub open: bool,
}

pub enum Stands {
    /// Things to choose between, the one it settles on, and what is drawn to
    /// show why.
    Choice {
        things: Vec<Thing>,
        pick: Option<usize>,
        drawn: Option<u16>,
        /// The table they are from.
        table: u16,
        /// They are told and not measured, and this is true of all of them.
        each: Option<Words>,
        /// Which of what is said of them can be drawn, and by what.
        measures: Vec<Drawn>,
    },
    /// One thing to see: a film, a book, a place.
    Work {
        /// What it is called, where the head says something about it.
        name: Option<String>,
        /// The one line that says what it is.
        about: Option<Known>,
        shows: Vec<Shows>,
        facts: Vec<(String, Known)>,
        further: Vec<Item>,
    },
    /// Words they keep and write on in, and beside them what belongs to each
    /// part of them.
    Note {
        block: u16,
        title: String,
        text: String,
        parts: Vec<Chapter>,
    },
    /// Parts that follow one another, and all that belongs to them below.
    Parts(Vec<Chapter>),
    /// Days, stop by stop, and what they come to.
    Days {
        days: Vec<Day>,
        costs: Option<Costs>,
    },
    /// What waits for them, the most urgent first, and those of it that have
    /// to go one after the other.
    Waits { items: Vec<Wait>, chain: Vec<usize> },
    /// An idea, drawn, how it goes step by step, and where to read on.
    Idea {
        drawn: u16,
        steps: Vec<Words>,
        further: Vec<Item>,
    },
    /// One fact that was worked out here.
    Fact(u16),
    /// A sentence or two that are the whole answer.
    Said,
    /// Its things are still being written, and stand there once all are.
    Coming,
    /// Words that are themselves what was asked for.
    Page,
}

#[derive(Clone)]
pub enum Shows {
    /// The picture a page names for itself, and what it shows.
    Picture(Citation, String),
    /// Pages about the thing, any of whose pictures shows it.
    Any(Vec<Citation>),
    Film {
        url: String,
        title: String,
    },
}

pub struct Thing {
    pub name: String,
    /// The page that speaks for it.
    pub page: Option<Citation>,
    /// Whether that page is about this thing alone, so that its picture is
    /// this thing's too.
    pub own: bool,
    pub places: Vec<(String, Place)>,
}

impl Thing {
    /// The first of its values that is an amount of money.
    pub fn price(&self) -> Option<&Known> {
        self.places.iter().find_map(|(_, place)| match place {
            Place::Known(known) if !amounts(&spoken(known.words())).is_empty() => Some(known),
            _ => None,
        })
    }
}

/// No longer than this, words are said at once instead of read.
const SHORT: usize = 280;
/// So many figures are one fact and what belongs to it.
const FIGURES: usize = 4;

impl Layout {
    /// With the one the person took, whatever the head of it says, and what
    /// they ticked off.
    pub(crate) fn settled(mut self, answer: &Answer) -> Self {
        self.ticked = answer.ticked().to_vec();
        if let (
            true,
            Stands::Choice {
                things,
                pick,
                table,
                ..
            },
        ) = (answer.chosen(), &mut self.stands)
            && let Some(name) = answer.taken(*table)
            && let Some(at) = things.iter().position(|t| t.name == name)
        {
            *pick = Some(at);
            self.chosen = true;
        }
        self
    }

    /// What the work could be called: the things it is about, or the text
    /// that came of it. Only in words they used themselves.
    pub fn name(&self, request: &str) -> Option<String> {
        let name = match &self.stands {
            Stands::Choice { things, .. } => {
                let names = things.iter().map(|t| bare(&t.name)).collect::<Vec<_>>();
                let fits = |n: &usize| names[..*n].join(", ").chars().count() <= NAME;
                let most = (1..=names.len()).rev().find(fits)?;
                names[..most].join(", ")
            }
            Stands::Note { title, .. } => title.clone(),
            _ => return None,
        };
        let fits = !name.is_empty() && name.chars().count() <= NAME;
        (fits && worded(&name, request)).then_some(name)
    }

    /// The same while more of it is being written. What stands in it already
    /// is what it will be.
    pub fn so_far(blocks: &[Block], sources: &[Source], request: &str) -> Self {
        // What a tool shows stands under the words, so it comes with them.
        let written = blocks.iter().any(|b| b.id >= WRITTEN);
        let blocks = if written { blocks } else { &[] };
        let mut out = Self::of(blocks, sources, request);
        out.open = true;
        if matches!(out.stands, Stands::Page) && out.rest.is_empty() {
            out.stands = Stands::Coming;
        }
        out
    }

    pub fn of(blocks: &[Block], sources: &[Source], request: &str) -> Self {
        Self::laid(blocks, Pages::new(sources, request))
    }

    fn laid(blocks: &[Block], pages: Pages) -> Self {
        let pages = &pages;
        let mut out = Self {
            head: None,
            words: vec![],
            told: None,
            by: vec![],
            stands: Stands::Page,
            asks: None,
            next: vec![],
            rest: vec![],
            plain: vec![],
            chosen: false,
            ticked: vec![],
            open: false,
        };
        let mut found = Found::default();
        // What comes after the rest of the words stays there. Above it, it
        // would push down what stood already.
        let after = |rest: &[u16]| rest.iter().any(|id| *id >= WRITTEN);
        let next = |b: &Block| {
            matches!(
                b.part,
                Part::Written {
                    section: Section::Next { .. }
                }
            )
        };
        let last = blocks.iter().rev().find(|b| !next(b)).map(|b| b.id);
        for block in blocks {
            match &block.part {
                Part::Written { section } => match section {
                    Section::Title { text } if out.head.is_none() => out.head = Some(text.clone()),
                    Section::By { parts } => out.by = parts.clone(),
                    // What it asks at its end is no part of what it says.
                    Section::Text { words }
                        if Some(block.id) == last
                            && !out.words.is_empty()
                            && ends_asking(words) =>
                    {
                        out.asks = Some(words.clone());
                    }
                    // Words after the first thing belong to what they follow.
                    Section::Text { words } if !found.any() && !after(&out.rest) => {
                        out.words.push(words.clone());
                    }
                    Section::Text { words } if asks(words) && out.asks.is_none() => {
                        out.asks = Some(words.clone());
                    }
                    Section::Next { items } => out.next.clone_from(items),
                    section => {
                        out.plain.push(block.id);
                        if after(&out.rest)
                            || !found.takes(section, block.id, pages) && !bare_names(section)
                        {
                            out.rest.push(block.id);
                        }
                    }
                },
                part => {
                    out.plain.push(block.id);
                    match part {
                        Part::Diagram { .. } if found.drawn.is_none() => {
                            found.drawn = Some(block.id);
                        }
                        Part::Time { .. } | Part::Conversion { .. } if found.fact.is_none() => {
                            found.fact = Some(block.id);
                        }
                        Part::Figures { items }
                            if found.fact.is_none() && (1..=FIGURES).contains(&items.len()) =>
                        {
                            found.fact = Some(block.id);
                        }
                        _ => out.rest.push(block.id),
                    }
                }
            }
        }
        let head = out.head.as_deref().unwrap_or_default();
        out.stands = found.stands(head, pages, &mut out.rest);
        let long = out.words.iter().map(|w| spoken(w).chars().count());
        if matches!(out.stands, Stands::Page)
            && out.head.is_none()
            && !out.words.is_empty()
            && out.plain.is_empty()
            && long.sum::<usize>() <= SHORT
        {
            out.stands = Stands::Said;
        }
        out
    }
}

/// What an answer holds, before it is known how it stands.
#[derive(Default)]
struct Found {
    things: Vec<Thing>,
    pick: Option<usize>,
    /// The table the things are from.
    table: u16,
    each: Option<Words>,
    measures: Vec<Drawn>,
    shows: Vec<Shows>,
    facts: Vec<(String, Known)>,
    further: Vec<Item>,
    waits: Vec<Wait>,
    days: Vec<Day>,
    parts: Vec<Chapter>,
    /// Its block, what it is called, and all its words.
    note: Option<(u16, String, String)>,
    costs: Option<(u16, Costs)>,
    drawn: Option<u16>,
    steps: Option<(u16, Vec<Words>)>,
    fact: Option<u16>,
    /// What the one thing is called that the facts are about.
    called: Option<String>,
    /// Whether that name is said for certain, by the only row of a table.
    alone: bool,
    /// Which block each of them is from, for what is left over.
    of: [Vec<u16>; 3],
}

const SHOWS: usize = 0;
const FACTS: usize = 1;
const FURTHER: usize = 2;
/// The longest name of a workspace.
const NAME: usize = 40;
/// More steps than this are read as a list.
const STEPS: usize = 6;

impl Found {
    fn any(&self) -> bool {
        !self.things.is_empty()
            || self.of.iter().any(|ids| !ids.is_empty())
            || !self.days.is_empty()
            || !self.parts.is_empty()
            || self.note.is_some()
            || !self.waits.is_empty()
            || self.drawn.is_some()
            || self.costs.is_some()
    }

    fn takes(&mut self, section: &Section, id: u16, pages: &Pages) -> bool {
        match section {
            Section::Grid { rows, .. } if self.further.is_empty() && theirs(section, pages) => {
                let opens = rows.iter().filter_map(|row| {
                    let (url, _) = pages.get(row.source)?.page.as_ref()?;
                    Some(Item {
                        name: spoken(&row.cells[0]),
                        url: url.clone(),
                        detail: row.cells[1].clone(),
                    })
                });
                self.further.extend(opens);
                self.of[FURTHER].push(id);
            }
            Section::Grid {
                columns,
                rows,
                pick: None,
                heads,
                told: None,
                named: false,
                ..
            } if self.facts.is_empty()
                    && columns.len() > 2
                    // Two things of which one value is left are still two.
                    && heads.iter().skip(1).all(|n| *n == 0)
                    && matches!(&rows[..], [row] if !row.cells[0].is_empty()) =>
            {
                let row = &rows[0];
                (self.called, self.alone) = (Some(spoken(&row.cells[0])), true);
                for (label, value) in columns.iter().zip(&row.cells).skip(1) {
                    self.told(&[Span::Plain(label.clone())], value, row.source, pages);
                }
                if self.facts.is_empty() && self.further.is_empty() {
                    return false;
                }
                self.of[FACTS].push(id);
            }
            Section::Grid { columns, heads, .. }
                if self.facts.is_empty() && of_one(section, pages) =>
            {
                let Section::Grid { rows, .. } = section else {
                    return false;
                };
                let owner = heads.get(1).copied().unwrap_or(0);
                self.called = match rows.iter().find(|r| r.picked) {
                    Some(row) => Some(spoken(&row.cells[0])),
                    None => (owner > 0).then(|| columns[1].clone()),
                };
                let before = self.facts.len() + self.further.len();
                for row in rows {
                    self.told(&row.cells[0], &row.cells[1], owner, pages);
                }
                if self.facts.len() + self.further.len() == before {
                    return false;
                }
                self.of[FACTS].push(id);
            }
            Section::Grid { .. } if self.things.is_empty() => {
                (self.things, self.pick) = things(section, pages);
                if let Section::Grid { told, measures, .. } = section {
                    self.each.clone_from(told);
                    self.measures.clone_from(measures);
                }
                self.table = id;
                return !self.things.is_empty();
            }
            Section::Pictures { items } => {
                let shows = items
                    .iter()
                    .map(|p| Shows::Picture(p.source, p.text.clone()));
                self.shows.extend(shows);
                self.of[SHOWS].push(id);
            }
            Section::Video { url, title } => {
                self.shows.push(Shows::Film {
                    url: url.clone(),
                    title: title.clone(),
                });
                self.of[SHOWS].push(id);
            }
            Section::Facts { items } => {
                for item in items {
                    let label = [Span::Plain(item.label.clone())];
                    self.told(&label, &item.value, 0, pages);
                }
                self.of[FACTS].push(id);
            }
            Section::Items { items } => {
                self.further.extend(items.iter().cloned());
                self.of[FURTHER].push(id);
            }
            Section::Waits { items } if self.waits.is_empty() => {
                self.waits.clone_from(items);
            }
            Section::Parts { parts } if self.parts.is_empty() => self.parts.clone_from(parts),
            Section::Note { title, text } if self.note.is_none() => {
                self.note = Some((id, title.clone(), text.clone()));
            }
            Section::Days { days } if self.days.is_empty() => self.days.clone_from(days),
            Section::Costs { costs } if self.costs.is_none() => {
                self.costs = Some((id, costs.clone()));
            }
            Section::List {
                style: Style::Steps,
                items,
            } if self.drawn.is_some() && self.steps.is_none() && items.len() <= STEPS => {
                self.steps = Some((id, items.clone()));
            }
            Section::Chart { .. } if self.drawn.is_none() => self.drawn = Some(id),
            _ => return false,
        }
        true
    }

    /// One fact, or the way to something where it is a link.
    fn told(&mut self, label: &[Span], value: &Words, owner: Citation, pages: &Pages) {
        let link = label.iter().chain(value).find_map(|span| match span {
            Span::Link { url, .. } => Some(url.clone()),
            _ => None,
        });
        let name = spoken(label);
        if let Some(url) = link {
            self.further.push(Item {
                name,
                url,
                detail: value.clone(),
            });
        } else if let Place::Known(known) = pages.place(value, owner) {
            self.facts.push((name, known));
        }
    }

    /// What the one thing is called, where the head or the question names it.
    fn name(&self, head: &str, pages: &Pages) -> Option<String> {
        let alts = self.shows.iter().filter_map(|show| match show {
            Shows::Picture(_, alt) => Some(alt),
            Shows::Any(_) | Shows::Film { .. } => None,
        });
        let heard = letters(&format!("{head} {}", pages.request));
        let mut names = alts.chain(&self.called);
        names
            .find(|name| {
                let own = letters(name.split('(').next().unwrap_or(name));
                name.chars().count() <= 48 && !own.is_empty() && own.is_subset(&heard)
            })
            .map(|name| name.split('(').next().unwrap_or(name).trim().to_owned())
            .or_else(|| asked_for(&pages.request, head))
            .or_else(|| {
                self.facts
                    .first()
                    .and_then(|(_, known)| repeats(known, head))
            })
            .or_else(|| self.called.clone().filter(|_| self.alone))
    }

    /// The way that suits, and what it has no place for goes to `rest`.
    fn stands(mut self, head: &str, pages: &Pages, rest: &mut Vec<u16>) -> Stands {
        let name = self.name(head, pages);
        // One thing without a picture has that of the page about it.
        if self.shows.is_empty()
            && self.things.is_empty()
            && let Some(name) = &name
        {
            let own = |n: &Citation| {
                pages.get(*n).is_some_and(Source::pictured) && about(pages, *n, name)
            };
            let all = (1..=pages.sources.len()).filter_map(|n| Citation::try_from(n).ok());
            let any: Vec<Citation> = all.filter(own).take(4).collect();
            if !any.is_empty() {
                self.shows.push(Shows::Any(any));
            }
        }
        let [shows, facts, further] = self.of;
        let mut left = |ids: &[&[u16]]| rest.extend(ids.iter().flat_map(|ids| ids.iter()));
        let drawn: Vec<u16> = self.drawn.into_iter().collect();
        let fact: Vec<u16> = self.fact.into_iter().collect();
        let (costs, steps) = (
            self.costs.as_ref().map(|c| c.0),
            self.steps.as_ref().map(|s| s.0),
        );
        let stands = if let Some((block, title, text)) = self.note {
            left(&[&shows, &facts, &further, &drawn, &fact]);
            if !self.things.is_empty() {
                rest.push(self.table);
            }
            Stands::Note {
                block,
                title,
                text,
                parts: self.parts,
            }
        } else if !self.parts.is_empty() {
            left(&[&shows, &facts, &further, &drawn, &fact]);
            if !self.things.is_empty() {
                rest.push(self.table);
            }
            Stands::Parts(self.parts)
        } else if !self.waits.is_empty() {
            left(&[&shows, &facts, &further, &drawn, &fact]);
            if !self.things.is_empty() {
                rest.push(self.table);
            }
            Stands::Waits {
                chain: waits::chain(&self.waits),
                items: self.waits,
            }
        } else if !self.things.is_empty() {
            left(&[&shows, &facts, &further, &fact]);
            let (things, pick) = on_sale(self.things, self.pick, head, pages);
            Stands::Choice {
                pick: pick.filter(|i| {
                    let names = things.iter().map(|t| t.name.as_str());
                    agrees(head, names, *i)
                }),
                things: telling(things),
                drawn: self.drawn,
                table: self.table,
                each: self.each,
                measures: self.measures,
            }
        } else if !self.days.is_empty() {
            left(&[&shows, &facts, &further, &drawn, &fact]);
            Stands::Days {
                days: self.days,
                costs: self.costs.map(|c| c.1),
            }
        } else if !self.shows.is_empty() || name.is_some() && !self.facts.is_empty() {
            left(&[&drawn, &fact]);
            let is = |label: &str| {
                let own = letters(label);
                name.as_deref().is_some_and(|n| letters(n).is_subset(&own))
            };
            let about = self.facts.iter().position(|(label, _)| is(label));
            // A head that says only its name is not said twice.
            let known = name.as_deref().map(letters).unwrap_or_default();
            self.facts
                .retain(|(_, known)| repeats(known, head).is_none());
            let more = letters(head).difference(&known).count() > 4;
            Stands::Work {
                about: about.map(|i| self.facts.remove(i).1),
                name: name.filter(|_| more),
                shows: self.shows,
                facts: self.facts,
                further: self.further,
            }
        } else if let Some(id) = self.drawn {
            left(&[&facts, &fact]);
            Stands::Idea {
                drawn: id,
                steps: self.steps.map(|s| s.1).unwrap_or_default(),
                further: self.further,
            }
        } else if !self.further.is_empty() {
            left(&[&facts, &fact]);
            Stands::Waits {
                items: self.further.into_iter().map(Wait::from).collect(),
                chain: vec![],
            }
        } else if let Some(id) = self.fact {
            left(&[&facts]);
            Stands::Fact(id)
        } else {
            left(&[&facts]);
            Stands::Page
        };
        rest.extend(costs.filter(|_| !matches!(stands, Stands::Days { .. })));
        rest.extend(steps.filter(|_| !matches!(stands, Stands::Idea { .. })));
        rest.sort_unstable();
        stands
    }
}

/// What they asked about, where that is a name and the head says it too:
/// "Whiplash (film)".
fn asked_for(request: &str, head: &str) -> Option<String> {
    let asked = request.split('(').next().unwrap_or(request).trim();
    if asked.is_empty() || asked.chars().count() > 48 {
        return None;
    }
    let at = head
        .char_indices()
        .map(|(at, _)| at)
        .find(|at| starts(&head[*at..], asked))?;
    let end = head[at..]
        .char_indices()
        .nth(asked.chars().count())
        .map_or(head.len(), |(i, _)| at + i);
    let name = &head[at..end];
    let whole = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let named = name
        .split_whitespace()
        .all(|w| w.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit()));
    let whole = whole(head[..at].chars().next_back()) && whole(head[end..].chars().next());
    (named && whole).then(|| name.to_owned())
}

fn starts(text: &str, with: &str) -> bool {
    let mut text = text.chars().flat_map(char::to_lowercase);
    with.chars()
        .flat_map(char::to_lowercase)
        .all(|c| text.next() == Some(c))
}

/// A name the head has said already, such as the model of the one to take.
fn repeats(known: &Known, head: &str) -> Option<String> {
    let said = spoken(known.words());
    let said = said.trim();
    let own = letters(said);
    let named = said.starts_with(char::is_uppercase) && said.chars().count() >= 4;
    (named && own.is_subset(&letters(head))).then(|| said.to_owned())
}

/// Whether words ask the person something, as the last thing they do.
fn asks(words: &Words) -> bool {
    let said = spoken(words);
    said.trim_end().ends_with(['?', '？', '؟'])
}

/// The same of its last words, where a short one on why it asks may follow.
fn ends_asking(words: &Words) -> bool {
    const WHY: usize = 60;
    let said = spoken(words);
    let (question, why) = said.split_once(['?', '？', '؟']).unwrap_or_default();
    asks(words)
        || question.split_whitespace().count() > 3
            && !question.contains(". ")
            && why.chars().count() <= WHY
}

/// Whether most of these values are sentences, by how many words each has.
pub(in crate::workspace) fn wordy(said: &[usize]) -> bool {
    /// A value has no more words than these.
    const VALUE: usize = 6;
    said.iter().filter(|n| **n > VALUE).count() * 2 > said.len()
}

/// A table that was stopped before anything was said of its things.
fn bare_names(section: &Section) -> bool {
    let Section::Grid { rows, named, .. } = section else {
        return false;
    };
    *named
        && rows
            .iter()
            .all(|r| r.cells.iter().skip(1).all(Vec::is_empty))
}

/// Whether a table lists what waits for them on pages of their own.
fn theirs(section: &Section, pages: &Pages) -> bool {
    let Section::Grid { columns, rows, .. } = section else {
        return false;
    };
    let entered = |n: Citation| pages.get(n).is_some_and(|s| s.entered && s.page.is_some());
    columns.len() == 2 && rows.iter().all(|r| entered(r.source))
}

/// Whether a table says several things of one, and not one of several.
fn of_one(section: &Section, pages: &Pages) -> bool {
    let Section::Grid {
        columns,
        rows,
        heads,
        ..
    } = section
    else {
        return false;
    };
    let titled = |row: &Row| {
        let name = row.cells.first().map(|c| spoken(c)).unwrap_or_default();
        let mut all = (1..=pages.sources.len()).filter_map(|n| Citation::try_from(n).ok());
        all.any(|n| about(pages, n, &name))
    };
    // One that is picked is picked out of several, unless a page is about it.
    columns.len() == 2
        && rows
            .iter()
            .all(|r| r.source == 0 && (!r.picked || titled(r)))
        && (heads.iter().any(|n| *n > 0) || rows.iter().filter(|r| titled(r)).count() < 2)
}

/// What it is called, without what stands in brackets behind it.
fn bare(name: &str) -> &str {
    name.split(" (").next().unwrap_or(name)
}

/// Whether every word of a name is one they used. What a page says never
/// names their work.
pub(in crate::workspace) fn worded(name: &str, request: &str) -> bool {
    letters(name).is_subset(&letters(request))
}

/// The words of a name, however they are written.
fn letters(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether the head does not speak for another of these things than the one
/// picked out. Where the two differ, none of them is held out as the one.
pub(super) fn agrees<'a>(
    head: &str,
    names: impl IntoIterator<Item = &'a str>,
    pick: usize,
) -> bool {
    let head = letters(head);
    let named: Vec<(usize, HashSet<String>)> = names
        .into_iter()
        .map(|name| letters(bare(name)))
        .enumerate()
        .filter(|(_, name)| !name.is_empty() && name.is_subset(&head))
        .collect();
    // "iPhone 17 Pro" is not also "iPhone 17".
    let mut whole = named
        .iter()
        .filter(|(_, name)| {
            let mut all = named.iter();
            !all.any(|(_, other)| name.is_subset(other) && name != other)
        })
        .peekable();
    whole.peek().is_none() || whole.any(|(i, _)| *i == pick)
}

/// What of these can be bought today, where that leaves a choice, and which
/// of it the head takes. The one it takes stays whatever its page says: an
/// answer never takes what it does not show.
fn on_sale(
    things: Vec<Thing>,
    pick: Option<usize>,
    head: &str,
    pages: &Pages,
) -> (Vec<Thing>, Option<usize>) {
    let used = sold::wants_used(&pages.request);
    let head = letters(head);
    let named = |t: &Thing| {
        let name = letters(bare(&t.name));
        !name.is_empty() && name.is_subset(&head)
    };
    let stays: Vec<bool> = things
        .iter()
        .map(|t| named(t) || sold::sold(t, pages, used))
        .collect();
    if stays.iter().filter(|s| **s).count() < 2 {
        return (things, pick);
    }
    let pick = pick.filter(|i| stays.get(*i) == Some(&true));
    let pick = pick.map(|i| stays[..i].iter().filter(|s| **s).count());
    let mut stays = stays.iter();
    let things: Vec<Thing> = things
        .into_iter()
        .filter(|_| stays.next() == Some(&true))
        .collect();
    let pick = pick.or_else(|| {
        let mut heads = (0..things.len()).filter(|i| named(&things[*i]));
        heads.next().filter(|_| heads.next().is_none())
    });
    (things, pick)
}

/// What these blocks offer to buy that nobody sells today, by name.
pub(crate) fn unsold(blocks: &[Block], sources: &[Source], request: &str) -> Vec<String> {
    let pages = Pages::new(sources, request);
    let used = sold::wants_used(request);
    let mut gone = vec![];
    for block in blocks {
        if let Part::Written { section } = &block.part {
            let (things, _) = things(section, &pages);
            let not = things.into_iter().filter(|t| !sold::sold(t, &pages, used));
            gone.extend(not.map(|t| t.name));
        }
    }
    gone
}

/// The things without what is the same of all of them, which helps nobody to
/// choose. What they cost stays, and so do the last two things said of each.
fn telling(mut things: Vec<Thing>) -> Vec<Thing> {
    let said = |place: &Place| match place {
        Place::Known(known) => Some(spoken(known.words()).to_lowercase()),
        Place::Said(words) => Some(spoken(words).to_lowercase()),
        Place::Open | Place::Unsaid | Place::Empty => None,
    };
    let labels: Vec<String> = match things.as_slice() {
        [first, _, ..] => first.places.iter().map(|p| p.0.clone()).collect(),
        _ => return things,
    };
    for label in labels {
        let of = |t: &Thing| {
            let place = t.places.iter().find(|p| p.0 == label)?;
            said(&place.1).filter(|said| amounts(said).is_empty())
        };
        let first = of(&things[0]);
        let same = first.is_some() && things.iter().all(|t| of(t) == first);
        if same && things.iter().all(|t| t.places.len() > 2) {
            for thing in &mut things {
                thing.places.retain(|p| p.0 != label);
            }
        }
    }
    things
}

/// The things a table compares, whether they stand below each other or side
/// by side, and the one in bold.
fn things(section: &Section, pages: &Pages) -> (Vec<Thing>, Option<usize>) {
    let Section::Grid {
        columns,
        rows,
        pick,
        heads,
        told,
        named,
        ..
    } = section
    else {
        return Default::default();
    };
    let places = pages.places(columns, rows, heads);
    let label = |i: usize| columns.get(i).cloned().unwrap_or_default();
    let page = |n: Citation| (n > 0).then_some(n);
    let across = pick.is_some() || !heads.is_empty();
    let mut things: Vec<Thing> = if across {
        (1..columns.len())
            .map(|i| Thing {
                name: label(i),
                page: heads.get(i).copied().and_then(page),
                own: false,
                places: rows
                    .iter()
                    .zip(&places)
                    .filter_map(|(row, places)| {
                        let name = row.cells.first().map(|c| spoken(c))?;
                        Some((name, places.get(i - 1)?.clone()))
                    })
                    .collect(),
            })
            .collect()
    } else {
        rows.iter()
            .zip(places)
            .map(|(row, places)| Thing {
                name: row.cells.first().map(|c| spoken(c)).unwrap_or_default(),
                page: page(row.source),
                own: false,
                places: (1..).map(label).zip(places).collect(),
            })
            .collect()
    };
    let mut of_each: Vec<Vec<Place>> = (things.iter_mut())
        .map(|t| {
            t.places
                .iter_mut()
                .map(|p| std::mem::replace(&mut p.1, Place::Empty))
        })
        .map(Iterator::collect)
        .collect();
    measures::beside(&mut of_each);
    for (thing, places) in things.iter_mut().zip(of_each) {
        for (to, place) in thing.places.iter_mut().zip(places) {
            to.1 = place.begun();
        }
    }
    let picked = pick
        .map(|i| usize::from(i) - 1)
        .or_else(|| rows.iter().position(|r| r.picked));
    // A table of anything else, such as hours or costs, is no choice.
    let paged = things.iter().filter(|t| t.page.is_some()).count();
    if things.len() < 2 || picked.is_none() && paged < 2 && told.is_none() && !named {
        return Default::default();
    }
    // What was looked for and is known of none of them.
    if told.is_none() {
        let known = |t: &Thing| t.places.iter().map(|p| p.1 != Place::Empty).collect();
        let known: Vec<Vec<bool>> = things.iter().map(known).collect();
        for thing in &mut things {
            let mut at = 0..;
            let any = |at: usize| known.iter().any(|k| k.get(at) == Some(&true));
            (thing.places).retain(|_| at.next().is_some_and(any));
        }
    }
    if things.iter().all(|t| t.places.is_empty()) {
        return Default::default();
    }
    if told.is_none() {
        let places = things.iter_mut().flat_map(|t| &mut t.places);
        for (_, place) in places.filter(|(_, place)| *place == Place::Empty) {
            *place = Place::Unsaid;
        }
    }
    for i in 0..things.len() {
        let alone = |n: &Citation| {
            about(pages, *n, &things[i].name)
                && (0..things.len()).all(|o| o == i || !about(pages, *n, &things[o].name))
        };
        // The page it names, the one that sells it, or any that is about it.
        let read = (1..=pages.sources.len()).filter_map(|n| Citation::try_from(n).ok());
        let own = things[i]
            .page
            .into_iter()
            .chain(things[i].price().and_then(Known::page))
            .chain(read)
            .find(alone);
        things[i].own = own.is_some();
        things[i].page = own.or(things[i].page);
    }
    (things, picked)
}

/// Whether a page is about this thing: most of its name stands in the title,
/// and what tells it from the one before it, such as 1000XM6.
fn about(pages: &Pages, n: Citation, name: &str) -> bool {
    let Some((_, title)) = pages.get(n).and_then(|s| s.page.as_ref()) else {
        return false;
    };
    let (name, title) = (letters(bare(name)), letters(title));
    let model = |w: &&String| w.len() > 2 && w.contains(|c: char| c.is_ascii_digit());
    name.intersection(&title).count() * 2 > name.len()
        && name.iter().filter(model).all(|w| title.contains(w))
}

impl Known {
    /// The page to open for it.
    pub fn page(&self) -> Option<Citation> {
        match self.basis() {
            Basis::Page(n) | Basis::Here(n) => Some(n),
            Basis::Asked | Basis::Before | Basis::Worked => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::written::{cited, read, tests::page};
    use super::*;

    fn laid(words: &str, sources: &[Source], request: &str) -> Layout {
        let mut answer = Answer::default();
        let parts = read(words, &Pages::new(sources, request));
        answer.write(parts).unwrap();
        Layout::of(answer.blocks(), sources, request)
    }

    fn cards() -> [Source; 3] {
        let mut sources = [
            page(
                "https://a.example/3090",
                "RTX 3090, 24 GB, now €829.00",
                true,
            ),
            page(
                "https://b.example/5060",
                "The RTX 5060 Ti has 16 GB and costs €499",
                true,
            ),
            page(
                "https://c.example/best",
                "The best cards for models at home",
                true,
            ),
        ];
        for (s, title) in sources.iter_mut().zip([
            "GeForce RTX 3090 used",
            "RTX 5060 Ti review",
            "Best cards of the year",
        ]) {
            s.page.as_mut().unwrap().1 = title.into();
        }
        sources
    }

    #[test]
    fn a_choice_keeps_only_what_a_page_gives() {
        let got = laid(
            "# Take the 5060\n\nIt is quiet [2].\n\n| | Price | Memory | Noise |\n|---|---|---|---|\n| **RTX 5060 Ti** [2] | €499 | 16 GB | 31 dB |\n| RTX 3090 [1] | €829 | 24 GB | loud |\n| RTX 9999 [3] | €1,299 | | |",
            &cards(),
            "",
        );
        let Stands::Choice { things, pick, .. } = got.stands else {
            panic!("no choice")
        };
        assert_eq!((things.len(), pick, got.words.len()), (3, Some(0), 1));
        assert_eq!(things[0].price().unwrap().basis(), Basis::Page(2));
        assert_eq!(things[1].price().unwrap().basis(), Basis::Page(1));
        // Nobody measured the noise, and no page knows the last price.
        assert_eq!(things[0].places[2].1, Place::Unsaid);
        assert!(things[2].price().is_none());
        // The page on many cards is not the picture of one.
        assert!(things[0].own && things[1].own && !things[2].own);
    }

    #[test]
    fn a_sum_is_worked_out_and_an_allowance_is_not() {
        let sources = [page(
            "https://h.example/",
            "Room 110 € a night. Tax 4 €",
            false,
        )];
        let words = "| | For both |\n|---|---|\n| Room [1] | 110 € |\n| Tax [1] | 4 € |\n| Food | 180 € |\n| Sum | 114 € |";
        let parts = read(words, &Pages::new(&sources, "for 2 nights"));
        let [Part::Written {
            section: Section::Grid { rows, .. },
        }] = parts.as_slice()
        else {
            panic!("no table")
        };
        let told: Vec<String> = rows.iter().map(|r| spoken(&r.cells[1])).collect();
        assert_eq!(told, ["110 €", "4 €", "114 €"]);
        let basis = |i: usize| match &Pages::new(&sources, "").places(&[], rows, &[])[i][0] {
            Place::Known(known) => Some(known.basis()),
            _ => None,
        };
        assert_eq!(
            (basis(1), basis(2)),
            (Some(Basis::Page(1)), Some(Basis::Worked))
        );
        // A column that says for how many it is, and one that does not.
        let stay = |column: &str, sum: &str| {
            let table = format!(
                "| | A night | {column} |\n|---|---|---|\n| **Room** [1] | 110 € [1] | {sum} |"
            );
            let parts = read(&table, &Pages::new(&sources, "a room"));
            serde_json::to_string(&parts).unwrap().contains(sum)
        };
        assert!(stay("3-night rate", "330 €"));
        assert!(!stay("3-night rate", "310 €"));
        assert!(!stay("The stay", "330 €"));
        assert!(stay("Three-night estimate", "330 € (110 € a night)"));
        assert!(!stay("Three-night estimate", "350 € (110 € a night)"));
    }

    #[test]
    fn a_thing_is_called_what_it_was_asked_for() {
        assert_eq!(
            asked_for("whiplash (film)", "Watch Whiplash if you like it tense").as_deref(),
            Some("Whiplash")
        );
        assert_eq!(asked_for("best cards", "The best cards for home"), None);
        assert_eq!(asked_for("Whip", "Watch Whiplash tonight"), None);
        let asked =
            "# Go in March\n\nIt is quiet then.\n\n- **Friday:** the river\n\nWhich weekend?";
        let asked = laid(asked, &[], "a weekend");
        assert_eq!((asked.words.len(), asked.asks.is_some()), (1, true));
        let sources = [page(
            "https://a.example/one",
            "Space One. ANC in steps",
            false,
        )];
        let words = "# I would take the Space One, for the train\n\n```facts\nModel: Space One [1]\nANC: in steps [1]\n```";
        let Stands::Work { facts, .. } = laid(words, &sources, "headphones?").stands else {
            panic!("no work")
        };
        assert_eq!(facts.len(), 1);
    }

    #[test]
    fn a_table_with_one_row_is_about_one_thing() {
        let words = "# Take the 5060\n\nIt is quiet.\n\n| Card | Price | Memory | Noise |\n|---|---|---|---|\n| **RTX 5060 Ti** [2] | €499 | 16 GB | not checked |";
        let Stands::Work { facts, shows, .. } = laid(words, &cards(), "").stands else {
            panic!("no work")
        };
        let facts: Vec<_> = facts.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!((facts, shows.len()), (vec!["Price", "Memory"], 1));
    }

    #[test]
    fn a_name_is_from_the_page_that_speaks_of_it() {
        let sources = [
            page("https://a.example/one", "A film about a drummer.", false),
            page(
                "https://b.example/two",
                "Directed by Damien Chazelle. With Miles Teller, J. K. Simmons.",
                false,
            ),
        ];
        let words = "# Watch Whiplash tonight\n\n```facts\nDirector: Damien Chazelle\nCast: Miles Teller and J. K. Simmons\nWhere: Prime Video\nMood: tense\n```";
        let Stands::Work { facts, .. } = laid(words, &sources, "whiplash (film)").stands else {
            panic!("no work")
        };
        let from: Vec<_> = facts.iter().map(|(_, known)| known.basis()).collect();
        assert_eq!(from, [Basis::Page(2), Basis::Page(2)]);
    }

    #[test]
    fn words_without_a_figure_are_held_against_the_page() {
        let sources = [
            page(
                "https://a.example/one",
                "Im Flugzeug ist sie „praktisch unhörbar“, bis  40 dB.\nDie Bügel [aus Titan] drücken nicht.",
                false,
            ),
            page("https://b.example/two", "Costs €300 today.", false),
        ];
        let told = |cell: &str| {
            let words = format!(
                "# Take it\n\n| | On a plane | Price |\n|---|---|---|\n| **One** [1] | {cell} | €300 [2] |\n| Two [2] | | €300 |"
            );
            let Stands::Choice { things, .. } = laid(&words, &sources, "which one?").stands else {
                panic!("no choice")
            };
            things.into_iter().next().unwrap().places.remove(0).1
        };
        let from = |cell: &str| match told(cell) {
            Place::Known(known) => {
                let said = known.words().iter().find_map(|s| match s {
                    Span::Says { words, .. } => Some(words.clone()),
                    _ => None,
                });
                Some((known.basis(), said))
            }
            _ => None,
        };
        // Spaces, case and quotes make no difference, and a wrong number does
        // not either: the page that says it is found.
        let says = |words: &str| Some((Basis::Page(1), Some(words.to_owned())));
        let copied = "nearly silent [2 \"ist sie „praktisch unhörbar“, bis 40 dB\"]";
        assert_eq!(
            from(copied),
            says("Im Flugzeug ist sie „praktisch unhörbar“, bis 40 dB.")
        );
        // It proves the value, and is no sentence to show.
        assert_eq!(
            from("nearly silent [2 \"PRAKTISCH unhörbar bis 40 dB\"]"),
            says("")
        );
        assert!(from("titanium [1 \"Die Bügel [aus Titan] drücken nicht\"]").is_some());
        assert!(from("silent [1 \"im Flugzeug … drücken nicht\"]").is_some());
        // What no page says has no page, whatever it claims.
        for made_up in [
            "silent [1 \"angenehm leise im Flugzeug\"]",
            "silent [1 \"unhör\"]",
            "silent [1 \"drücken nicht … im Flugzeug\"]",
            "silent [1]",
        ] {
            assert!(matches!(told(made_up), Place::Said(words) if cited(&words).count() == 0));
        }
        // Words that are there prove no figure that is not.
        assert!(matches!(told("55 dB [1 \"praktisch unhörbar\"]"),
            Place::Known(known) if spoken(known.words()) == "€300"));
    }

    #[test]
    fn each_kind_of_answer_stands_its_own_way() {
        let sources = [page(
            "https://film.example/w",
            "Released 2014. 106 minutes. https://film.example/w/trailer",
            true,
        )];
        let stands = |words: &str| laid(words, &sources, "from 9 to 12, 214 then 306").stands;
        let Stands::Work { shows, facts, .. } = stands(
            "# Yes, tonight\n\nIt winds you up.\n\n![The film](1)\n\n```facts\nYear: 2014 [1]\nLength: 106 minutes [1]\nCost: $3.3 million [1]\n```",
        ) else {
            panic!("no work")
        };
        assert_eq!((shows.len(), facts.len()), (1, 2));
        assert!(matches!(
            stands("# Two wait\n\n- [The trailer](https://film.example/w/trailer): new"),
            Stands::Waits { items, .. } if items.len() == 1
        ));
        assert!(matches!(
            stands("```days\nFriday\n09:00 Write\n10:00 Learn\n```"),
            Stands::Days { days, .. } if days[0].stops.len() == 2
        ));
        assert!(matches!(
            stands("# How\n\n```diagram Way\nA -> B: asks\n```\n\n1. A asks.\n2. B answers."),
            Stands::Idea { drawn: 101, steps, .. } if steps.len() == 2
        ));
        assert!(matches!(
            stands("```chart MB\nBefore: 214\nAfter: 306\n```"),
            Stands::Idea { .. }
        ));
        assert!(matches!(stands("Just a line."), Stands::Said));
        assert!(matches!(stands("# A\n\nJust a line."), Stands::Page));
    }

    #[test]
    fn what_a_layout_has_no_place_for_is_never_lost() {
        let got = laid(
            "# Take it\n\n| | Price |\n|---|---|\n| **RTX 5060 Ti** [2] | €499 |\n| RTX 3090 [1] | €829 |\n\nMeasure your case first.\n\nWhat is your budget?\n\n```facts\nMemory: 24 GB [1]\n```",
            &cards(),
            "",
        );
        assert!(matches!(got.stands, Stands::Choice { .. }));
        assert_eq!(got.rest, [102, 104]);
        assert_eq!(spoken(&got.asks.unwrap()), "What is your budget?");
        let asked = |end: &str| {
            let words = format!("# Take it\n\nIt is quiet.\n\n{end}");
            laid(&words, &cards(), "").asks.is_some()
        };
        assert!(asked("Do you play at night? That would change my choice."));
        assert!(!asked("Not sure? Take the small one."));
    }

    #[test]
    fn what_it_went_by_stands_at_the_end_and_can_be_changed() {
        let words = "# The RTX 5060 Ti\n\nIt is quiet.\n\nby: a desktop; one free slot\n\n| | Price |\n|---|---|\n| **RTX 5060 Ti** [2] | €499 |\n| RTX 3090 [1] | €829.00 |\n";
        let got = laid(words, &cards(), "");
        assert_eq!(got.by, ["A desktop", "One free slot"]);
        assert!(got.words.len() == 1 && matches!(got.stands, Stands::Choice { .. }));
    }

    #[test]
    fn a_script_stands_by_its_scenes_with_what_it_rests_on_under_them() {
        let words = "# The film\n\nTwo scenes.\n\n```parts\n0:00 | Opening\nOne frame.\n0:20 | The end\nGood night.\n```\n\n## What others made\n\n- [A talk](https://a.example/x): short\n\n## The numbers\n\n| | Price |\n|---|---|\n| RTX 5060 Ti [2] | €499 |\n| RTX 3090 [1] | €829.00 |\n";
        let mut sources = cards().to_vec();
        sources.push(page("https://a.example/x", "A talk", false));
        let got = laid(words, &sources, "");
        let Stands::Parts(parts) = got.stands else {
            panic!("no parts")
        };
        assert_eq!((parts.len(), parts[1].at.as_str()), (2, "0:20"));
        assert_eq!(got.rest.len(), 4);
    }

    #[test]
    fn what_is_said_of_one_thing_is_no_choice() {
        let mut sources = [page(
            "https://film.example/w",
            "Whiplash runs 106 minutes, with Miles Teller. https://film.example/w/trailer",
            true,
        )];
        sources[0].page.as_mut().unwrap().1 = "Whiplash (2014)".into();
        let got = laid(
            "# Watch *Whiplash* if you like to be wound up\n\nIt never lets go [1].\n\n| Film | Details |\n|---|---|\n| **Whiplash (2014)** | 106 minutes [1] |\n| Starring | Miles Teller [1] |\n| [Trailer](https://film.example/w/trailer) | on its page [1] |",
            &sources,
            "Whiplash (Film)",
        );
        let Stands::Work {
            name,
            about,
            shows,
            facts,
            further,
        } = got.stands
        else {
            panic!("no work")
        };
        assert_eq!(name.as_deref(), Some("Whiplash"));
        assert_eq!(spoken(about.unwrap().words()), "106 minutes");
        // Its own page lends it the picture nobody asked for.
        assert!(matches!(&shows[..], [Shows::Any(n)] if n == &[1]));
        assert_eq!((facts.len(), further.len()), (1, 1));
    }

    #[test]
    fn what_was_written_after_the_rest_stays_after_it() {
        let words = "# It is out\n\nNew in it:\n\n- one\n- two\n\nTake it with:\n\n```sh\nget it\n```\n\nIt takes a minute.";
        let got = laid(words, &[], "what is new?");
        assert_eq!(
            (got.words.len(), &got.rest[..]),
            (1, &[102, 103, 104, 105][..])
        );
        // And nothing that is seen on the way there moves.
        let mut seen: Vec<u16> = vec![];
        for at in (0..words.len()).filter(|at| words.is_char_boundary(*at)) {
            let end = crate::workspace::answer::written::firm(&words[..at], !seen.is_empty());
            let now = laid(&words[..end], &[], "what is new?").rest;
            assert!(now.starts_with(&seen), "{seen:?} {now:?}");
            seen = now;
        }
        // Of two there is one to take, even where only one thing is said.
        let words = "# Stay with Free\n\nIt has all you use.\n\n| Plan | Price |\n|---|---|\n| **Free** | €0 |\n| Pro | €8 |";
        let stands = laid(words, &[], "€0 or €8?").stands;
        assert!(matches!(stands, Stands::Choice { things, .. } if things.len() == 2));
    }

    #[test]
    fn what_is_the_same_of_all_things_is_left_out() {
        let words = "# Take the Pro\n\n| | Price | Zoom | Front |\n|---|---|---|---|\n| **Pro** | €9 | 4x | 18MP |\n| Air | €9 | 2x | 18MP |";
        let Stands::Choice { things, .. } = laid(words, &[], "€9, 4x, 2x or 18MP?").stands else {
            panic!("no choice")
        };
        let labels: Vec<&str> = things[1].places.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(labels, ["Price", "Zoom"]);
    }

    #[test]
    fn what_the_head_speaks_against_is_not_held_out() {
        let phones = ["iPhone 17", "iPhone 17 Pro"];
        assert!(!agrees("Choose the iPhone 17 Pro for the kids", phones, 0));
        assert!(agrees("Choose the iPhone 17 Pro for the kids", phones, 1));
        assert!(agrees("The iPhone 17 is plenty", phones, 0));
        assert!(agrees("The cheaper one is plenty", phones, 0));
    }
}
