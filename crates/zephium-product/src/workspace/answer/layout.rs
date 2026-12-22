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
    pub stands: Stands,
    /// What could be done next, in the person's words.
    pub next: Vec<String>,
    /// Blocks that no thing shows, in their order. They stand below it.
    pub rest: Vec<u16>,
}

pub enum Stands {
    /// Things to choose between, and the one it settles on.
    Choice {
        things: Vec<Thing>,
        pick: Option<usize>,
    },
    /// One thing to see: a film, a book, a place.
    Work {
        shows: Vec<Shows>,
        facts: Vec<(String, Known)>,
        further: Vec<Item>,
    },
    /// Days, hour by hour, and what they cost.
    Days {
        days: Vec<(String, Vec<Appointment>)>,
        costs: Vec<(String, Known)>,
    },
    /// What waits for them, the most urgent first.
    Waits(Vec<Item>),
    /// An idea, drawn, and where to read on.
    Idea { drawn: u16, further: Vec<Item> },
    /// One fact that was worked out here.
    Fact(u16),
    /// Words that are themselves what was asked for.
    Page,
}

pub enum Shows {
    /// The picture a page names for itself, and what it shows.
    Picture(Citation, String),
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

impl Layout {
    pub fn of(answer: &Answer, sources: &[Source], request: &str) -> Self {
        let pages = Pages::new(sources, request);
        let mut out = Self {
            head: None,
            words: vec![],
            stands: Stands::Page,
            next: vec![],
            rest: vec![],
        };
        let mut found = Found::default();
        for block in answer.blocks() {
            match &block.part {
                Part::Written { section } => match section {
                    Section::Title { text } if out.head.is_none() => out.head = Some(text.clone()),
                    // Words after the first thing belong to what they follow.
                    Section::Text { words } if !found.any() => out.words.push(words.clone()),
                    Section::Next { items } => out.next.clone_from(items),
                    section => {
                        if !found.takes(section, block.id, &pages) {
                            out.rest.push(block.id);
                        }
                    }
                },
                Part::DayPlan { date, events } => found.days.push((date.clone(), events.clone())),
                Part::Diagram { .. } if found.drawn.is_none() => found.drawn = Some(block.id),
                Part::Time { .. } | Part::Conversion { .. } if found.fact.is_none() => {
                    found.fact = Some(block.id);
                }
                _ => out.rest.push(block.id),
            }
        }
        out.stands = found.stands(&mut out.rest);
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
    shows: Vec<Shows>,
    facts: Vec<(String, Known)>,
    further: Vec<Item>,
    days: Vec<(String, Vec<Appointment>)>,
    drawn: Option<u16>,
    fact: Option<u16>,
    /// Which block each of them is from, for what is left over.
    of: [Vec<u16>; 3],
}

const SHOWS: usize = 0;
const FACTS: usize = 1;
const FURTHER: usize = 2;

impl Found {
    fn any(&self) -> bool {
        !self.things.is_empty()
            || self.of.iter().any(|ids| !ids.is_empty())
            || !self.days.is_empty()
            || self.drawn.is_some()
    }

    fn takes(&mut self, section: &Section, id: u16, pages: &Pages) -> bool {
        match section {
            Section::Grid { .. } if self.things.is_empty() => {
                (self.things, self.pick) = things(section, pages);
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
                    if let Place::Known(known) = pages.place(&item.value, 0) {
                        self.facts.push((item.label.clone(), known));
                    }
                }
                self.of[FACTS].push(id);
            }
            Section::Items { items } => {
                self.further.extend(items.iter().cloned());
                self.of[FURTHER].push(id);
            }
            Section::Chart { .. } if self.drawn.is_none() => self.drawn = Some(id),
            _ => return false,
        }
        true
    }

    /// The way that suits, and what it has no place for goes to `rest`.
    fn stands(self, rest: &mut Vec<u16>) -> Stands {
        let [shows, facts, further] = self.of;
        let mut left = |ids: &[&[u16]]| rest.extend(ids.iter().flat_map(|ids| ids.iter()));
        let drawn: Vec<u16> = self.drawn.into_iter().collect();
        let fact: Vec<u16> = self.fact.into_iter().collect();
        let stands = if !self.things.is_empty() {
            // The pictures of a choice are those of the things themselves.
            left(&[&facts, &further, &drawn, &fact]);
            Stands::Choice {
                things: self.things,
                pick: self.pick,
            }
        } else if !self.days.is_empty() {
            left(&[&shows, &further, &drawn, &fact]);
            Stands::Days {
                days: self.days,
                costs: self.facts,
            }
        } else if !self.shows.is_empty() {
            left(&[&drawn, &fact]);
            Stands::Work {
                shows: self.shows,
                facts: self.facts,
                further: self.further,
            }
        } else if let Some(id) = self.drawn {
            left(&[&facts, &fact]);
            Stands::Idea {
                drawn: id,
                further: self.further,
            }
        } else if !self.further.is_empty() {
            left(&[&facts, &fact]);
            Stands::Waits(self.further)
        } else if let Some(id) = self.fact {
            left(&[&facts]);
            Stands::Fact(id)
        } else {
            left(&[&facts]);
            Stands::Page
        };
        rest.sort_unstable();
        stands
    }
}

/// The things a table compares, whether they stand below each other or side
/// by side, and the one in bold.
fn things(section: &Section, pages: &Pages) -> (Vec<Thing>, Option<usize>) {
    let Section::Grid {
        columns,
        rows,
        pick,
        heads,
    } = section
    else {
        return Default::default();
    };
    let places = pages.places(rows, heads);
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
    let picked = pick
        .map(|i| usize::from(i) - 1)
        .or_else(|| rows.iter().position(|r| r.picked));
    // A table of anything else, such as hours or costs, is no choice.
    let paged = things.iter().filter(|t| t.page.is_some()).count();
    if things.len() < 2 || picked.is_none() && paged < 2 {
        return Default::default();
    }
    for i in 0..things.len() {
        let page = things[i].page;
        let alone = things.iter().filter(|t| t.page == page).count() == 1;
        things[i].own = alone && page.is_some_and(|n| about(pages, n, &things[i].name));
    }
    (things, picked)
}

/// Whether a page is about this thing: most of its name stands in the title.
fn about(pages: &Pages, n: Citation, name: &str) -> bool {
    let Some((_, title)) = pages.get(n).and_then(|s| s.page.as_ref()) else {
        return false;
    };
    let words = |text: &str| -> HashSet<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let (name, title) = (words(name), words(title));
    !name.is_empty() && name.intersection(&title).count() * 2 > name.len()
}

impl Known {
    /// The page to open for it.
    pub fn page(&self) -> Option<Citation> {
        match self.basis() {
            Basis::Page(n) | Basis::Here(n) => Some(n),
            Basis::Asked | Basis::Worked => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::written::{read, tests::page};
    use super::*;

    fn laid(words: &str, sources: &[Source], request: &str) -> Layout {
        let mut answer = Answer::default();
        let parts = read(words, &Pages::new(sources, request));
        answer.write(parts).unwrap();
        Layout::of(&answer, sources, request)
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
        let Stands::Choice { things, pick } = got.stands else {
            panic!("no choice")
        };
        assert_eq!((things.len(), pick, got.words.len()), (3, Some(0), 1));
        assert_eq!(things[0].price().unwrap().basis(), Basis::Page(2));
        assert_eq!(things[1].price().unwrap().basis(), Basis::Page(1));
        // Nobody measured the noise, and no page knows the last price.
        assert_eq!(things[0].places[2].1, Place::Empty);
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
        assert_eq!(told, ["110 €", "4 €", "", "114 €"]);
        let basis = |i: usize| match &Pages::new(&sources, "").places(rows, &[])[i][0] {
            Place::Known(known) => Some(known.basis()),
            _ => None,
        };
        assert_eq!(
            (basis(1), basis(2), basis(3)),
            (Some(Basis::Page(1)), None, Some(Basis::Worked))
        );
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
            Stands::Waits(items) if items.len() == 1
        ));
        assert!(matches!(
            stands("```day 2026-12-22\n09:00-10:00 Write\n10:00-12:00 Learn\n```"),
            Stands::Days { days, .. } if days[0].1.len() == 2
        ));
        assert!(matches!(
            stands("# How\n\n```diagram Way\nA -> B: asks\n```"),
            Stands::Idea { drawn: 101, .. }
        ));
        assert!(matches!(
            stands("```chart MB\nBefore: 214\nAfter: 306\n```"),
            Stands::Idea { .. }
        ));
        assert!(matches!(stands("Just a line."), Stands::Page));
    }

    #[test]
    fn what_a_layout_has_no_place_for_is_never_lost() {
        let got = laid(
            "# Take it\n\n| | Price |\n|---|---|\n| **RTX 5060 Ti** [2] | €499 |\n| RTX 3090 [1] | €829 |\n\nMeasure your case first.\n\n```facts\nMemory: 24 GB [1]\n```",
            &cards(),
            "",
        );
        assert!(matches!(got.stands, Stands::Choice { .. }));
        assert_eq!(got.rest, [102, 103]);
    }
}
