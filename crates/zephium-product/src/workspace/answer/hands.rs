//! What a person changes in an answer by hand. It is theirs from then on:
//! what they write counts as their own words and needs no page to stand on.
use super::written::{spoken, Section, Span, Words};
use super::*;

/// One change, by the names that stand there, so that it holds however the
/// answer is laid out.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Hand {
    /// Other words in one place, or none there any more.
    Write {
        block: u16,
        at: Spot,
        words: String,
    },
    Drop {
        block: u16,
        at: Spot,
    },
    /// Of the things to choose from, this one.
    Take {
        block: u16,
        name: String,
    },
    /// Something in a part of it is moved, swapped or taken.
    Turn {
        block: String,
        turn: crate::workspace::blocks::Turn,
    },
    /// A line of a list is done, or is open again. It goes by its words.
    Tick(String),
    /// As it was before the last change.
    Back,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Spot {
    /// The whole block: a title or a paragraph.
    All,
    /// What is said of a thing under one label.
    Cell { of: String, what: String },
    /// One of several by its name: a row, a line, a stop.
    One(String),
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Hands {
    words: Vec<String>,
    /// They settled on it themselves.
    chose: bool,
    before: Vec<Before>,
    /// The lines of its lists that are done.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ticked: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Before {
    at: usize,
    block: Block,
    chose: bool,
    gone: bool,
    /// All of it, where their reply had the whole answer written again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    all: Vec<Block>,
}

const BACK: usize = 12;
const LONG: usize = 2048;

/// Where a table says this of a thing, whichever way its things stand.
pub(super) fn place_in(
    columns: &[String],
    rows: &[Row],
    of: &str,
    what: &str,
) -> Option<(usize, usize)> {
    [(of, what), (what, of)]
        .into_iter()
        .find_map(|(row, column)| {
            let c = columns.iter().skip(1).position(|c| c == column)? + 1;
            let r = rows.iter().position(|r| is(&r.cells[0], row))?;
            Some((r, c))
        })
}

impl Hands {
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Answer {
    /// Whether the person settled on the one it takes.
    pub fn chosen(&self) -> bool {
        self.hands.chose
    }

    /// The one of a table it takes, by its name.
    pub(super) fn taken(&self, table: u16) -> Option<String> {
        let block = self.blocks.iter().find(|b| b.id == table)?;
        let Part::Written {
            section:
                Section::Grid {
                    columns,
                    rows,
                    pick,
                    ..
                },
        } = &block.part
        else {
            return None;
        };
        match pick {
            Some(at) => columns.get(usize::from(*at)).cloned(),
            None => rows.iter().find(|r| r.picked).map(|r| spoken(&r.cells[0])),
        }
    }

    /// The lines of its lists they ticked off.
    pub fn ticked(&self) -> &[String] {
        &self.hands.ticked
    }

    /// Ticks a line off, or takes that back.
    fn tick(&mut self, line: &str) -> Result<()> {
        let ticked = &mut self.hands.ticked;
        if let Some(at) = ticked.iter().position(|l| l == line) {
            ticked.remove(at);
            return Ok(());
        }
        let there = self.blocks.iter().any(|b| match &b.part {
            Part::Written {
                section: Section::List { items, .. },
            } => items.iter().any(|words| spoken(words) == line),
            _ => false,
        });
        if !there {
            return Err(Error::Missing);
        }
        ticked.push(line.to_owned());
        let over = ticked.len().saturating_sub(64);
        ticked.drain(..over);
        Ok(())
    }

    pub fn goes_back(&self) -> bool {
        !self.hands.before.is_empty()
    }

    /// Something they said while it was being worked out is theirs as well.
    pub(crate) fn heard(&mut self, words: &str) {
        self.hands.words.push(words.to_owned());
        let over = self.hands.words.len().saturating_sub(64);
        self.hands.words.drain(..over);
    }

    /// What they asked, and what they said and wrote into the answer since.
    pub fn their_words<'a>(&self, asked: &'a str) -> std::borrow::Cow<'a, str> {
        if self.hands.words.is_empty() {
            return asked.into();
        }
        let mut out = asked.to_owned();
        for words in &self.hands.words {
            out.push('\n');
            out.push_str(words);
        }
        out.into()
    }

    /// Keeps it as it is, since all of it is about to be written again. What
    /// they changed or settled on was in the one before.
    pub(crate) fn turns(&mut self) {
        if let Some(block) = self.blocks.first().cloned() {
            self.hands.before = vec![Before {
                at: 0,
                block,
                chose: std::mem::take(&mut self.hands.chose),
                gone: false,
                all: self.blocks.clone(),
            }];
        }
    }

    /// Whether nothing was written since [`Self::turns`].
    pub(crate) fn unturned(&self) -> bool {
        self.earlier().is_some_and(|before| *before == *self.blocks)
    }

    /// As it was before all of it was written again, while it still can be.
    pub(crate) fn earlier(&self) -> Option<&[Block]> {
        let mut before = self.hands.before.iter().rev();
        before.find_map(|b| (!b.all.is_empty()).then_some(b.all.as_slice()))
    }

    pub(crate) fn by_hand(&mut self, change: &Hand) -> Result<()> {
        let (id, chose) = match change {
            Hand::Tick(line) => return self.tick(line),
            Hand::Turn { block, turn } => {
                let made = self.made.iter_mut().find(|m| m.id == *block);
                return made.and_then(|m| m.turn(turn)).ok_or(Error::Missing);
            }
            Hand::Back => {
                let was = self.hands.before.pop().ok_or(Error::Missing)?;
                self.hands.chose = was.chose;
                if !was.all.is_empty() {
                    self.blocks = was.all;
                    return Ok(());
                }
                match self.blocks.iter_mut().find(|b| b.id == was.block.id) {
                    Some(block) => *block = was.block,
                    None if was.gone => {
                        self.blocks.insert(was.at.min(self.blocks.len()), was.block)
                    }
                    None => return Err(Error::Stale),
                }
                return Ok(());
            }
            Hand::Take { block, .. } => (*block, true),
            Hand::Write { block, .. } | Hand::Drop { block, .. } => (*block, self.hands.chose),
        };
        let at = self.blocks.iter().position(|b| b.id == id);
        let at = at.ok_or(Error::Missing)?;
        let was = self.blocks[at].clone();
        let Part::Written { section } = &mut self.blocks[at].part else {
            return Err(Error::Invalid);
        };
        let keeps = match change {
            Hand::Write { at, words, .. } => {
                let words = words.trim();
                require(words.is_empty() || safe(words, LONG))?;
                section.write_at(at, words)?;
                if !words.is_empty() {
                    self.hands.words.push(words.to_owned());
                }
                true
            }
            Hand::Drop { at, .. } => section.drop_at(at)?,
            Hand::Take { name, .. } => {
                section.take(name)?;
                true
            }
            Hand::Tick(_) | Hand::Turn { .. } | Hand::Back => true,
        };
        if !keeps {
            self.blocks.remove(at);
        }
        self.hands.before.push(Before {
            at,
            block: was,
            chose: self.hands.chose,
            gone: !keeps,
            all: vec![],
        });
        self.hands.chose = chose;
        let over = self.hands.before.len().saturating_sub(BACK);
        self.hands.before.drain(..over);
        let over = self.hands.words.len().saturating_sub(64);
        self.hands.words.drain(..over);
        Ok(())
    }
}

fn plain(words: &str) -> Words {
    match words {
        "" => vec![],
        words => vec![Span::Plain(words.to_owned())],
    }
}

/// What a line begins with, which is what it goes by.
fn is(words: &[Span], name: &str) -> bool {
    spoken(words).trim() == name.trim()
}

impl Section {
    fn write_at(&mut self, at: &Spot, to: &str) -> Result<()> {
        let place: &mut Words = match (self, at) {
            (Self::Title { text } | Self::Heading { text }, Spot::All) => {
                require(!to.is_empty())?;
                *text = to.to_owned();
                return Ok(());
            }
            (Self::Text { words }, Spot::All) => words,
            (Self::List { items, .. }, Spot::One(name)) => items
                .iter_mut()
                .find(|w| is(w, name))
                .ok_or(Error::Missing)?,
            (Self::Parts { parts }, Spot::Cell { of, what }) => {
                let part = parts.iter_mut().find(|p| p.name == *of);
                let part = part.ok_or(Error::Missing)?;
                match what.as_str() {
                    "name" => {
                        require(!to.is_empty() && to.chars().count() <= 80)?;
                        part.name = to.to_owned();
                    }
                    "words" => part.words = plain(to),
                    "seen" => {
                        require(to.chars().count() <= 240)?;
                        part.seen = to.to_owned();
                    }
                    "yours" => {
                        require(to.chars().count() <= 240)?;
                        part.yours = to.to_owned();
                    }
                    _ => return Err(Error::Invalid),
                }
                return Ok(());
            }
            (Self::Facts { items }, Spot::One(name)) => {
                let fact = items.iter_mut().find(|f| f.label == *name);
                &mut fact.ok_or(Error::Missing)?.value
            }
            (Self::Grid { columns, rows, .. }, Spot::Cell { of, what }) => {
                let (r, c) = place_in(columns, rows, of, what).ok_or(Error::Missing)?;
                // It no longer says what the page says.
                rows[r].cells[c] = plain(to);
                return Ok(());
            }
            _ => return Err(Error::Invalid),
        };
        require(!to.is_empty())?;
        *place = plain(to);
        Ok(())
    }

    /// Takes one out. Nothing is left once the last of them goes.
    fn drop_at(&mut self, at: &Spot) -> Result<bool> {
        fn out<T>(items: &mut Vec<T>, of: impl FnMut(&T) -> bool) -> Result<bool> {
            let at = items.iter().position(of).ok_or(Error::Missing)?;
            items.remove(at);
            Ok(!items.is_empty())
        }
        let name = match at {
            Spot::All => return Ok(false),
            Spot::One(name) => name,
            Spot::Cell { .. } => return self.write_at(at, "").map(|()| true),
        };
        match self {
            Self::List { items, .. } => out(items, |w| is(w, name)),
            Self::Facts { items } => out(items, |f| f.label == *name),
            Self::Items { items } => out(items, |i| i.name == *name),
            Self::Parts { parts } => out(parts, |p| p.name == *name),
            Self::Waits { items } => {
                let at = items.iter().position(|w| w.name == *name);
                let at = at.ok_or(Error::Missing)?;
                items.remove(at);
                // Those that came after it follow nothing now.
                for wait in items.iter_mut() {
                    wait.after = match wait.after.map(usize::from) {
                        Some(n) if n == at => None,
                        Some(n) if n > at => wait.after.map(|n| n - 1),
                        _ => wait.after,
                    };
                }
                Ok(!items.is_empty())
            }
            Self::Costs { costs } => out(&mut costs.items, |c| c.name == *name),
            Self::Days { days } => {
                let day = days
                    .iter_mut()
                    .find(|d| d.stops.iter().any(|s| s.name == *name));
                let day = day.ok_or(Error::Missing)?;
                day.stops.retain(|s| s.name != *name);
                days.retain(|d| !d.stops.is_empty());
                Ok(!days.is_empty())
            }
            Self::Chart { points, .. } => {
                require(points.len() > 2)?;
                out(points, |p| p.label == *name)
            }
            Self::Grid {
                columns,
                rows,
                pick,
                heads,
                ..
            } => {
                if let Some(at) = rows.iter().position(|r| is(&r.cells[0], name)) {
                    rows.remove(at);
                    return Ok(!rows.is_empty());
                }
                let at = columns.iter().skip(1).position(|c| c == name);
                let at = at.ok_or(Error::Missing)? + 1;
                columns.remove(at);
                if at < heads.len() {
                    heads.remove(at);
                }
                for row in rows.iter_mut() {
                    row.cells.remove(at);
                }
                *pick = match pick.map(usize::from) {
                    Some(n) if n == at => None,
                    Some(n) if n > at => pick.map(|n| n - 1),
                    _ => *pick,
                };
                Ok(columns.len() > 1)
            }
            _ => Err(Error::Invalid),
        }
    }

    fn take(&mut self, name: &str) -> Result<()> {
        let Self::Grid {
            columns,
            rows,
            pick,
            ..
        } = self
        else {
            return Err(Error::Invalid);
        };
        if let Some(at) = columns.iter().skip(1).position(|c| c == name) {
            *pick = u8::try_from(at + 1).ok();
            return Ok(());
        }
        let at = rows.iter().position(|r| is(&r.cells[0], name));
        let at = at.ok_or(Error::Missing)?;
        for (i, row) in rows.iter_mut().enumerate() {
            row.picked = i == at;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::known::Place;
    use super::super::layout::{Layout, Stands};
    use super::super::written::{read, tests::page, Pages};
    use super::*;

    const TABLE: &str = "# Take the Pro\n\n| | Price | Zoom |\n|---|---|---|\n| **Pro** [1] | €9 [1] | 4x |\n| Air [1] | €7 [1] | 2x |\n| Mini | €5 [1] | 1x |";

    fn answer(sources: &[Source]) -> Answer {
        let mut answer = Answer::default();
        answer.write(read(TABLE, &Pages::new(sources, ""))).unwrap();
        answer
    }

    fn values(answer: &Answer, sources: &[Source]) -> (Option<usize>, Vec<Vec<String>>) {
        let words = answer.their_words("");
        let Stands::Choice { things, pick, .. } = Layout::of(answer.blocks(), sources, &words)
            .settled(answer)
            .stands
        else {
            panic!("no choice")
        };
        let said = |p: &Place| match p {
            Place::Known(k) => spoken(k.words()),
            Place::Said(w) => spoken(w),
            Place::Open | Place::Unsaid | Place::Empty => String::new(),
        };
        let row = |t: &super::super::layout::Thing| {
            let places = t.places.iter().map(|(_, p)| said(p));
            std::iter::once(t.name.clone()).chain(places).collect()
        };
        (pick, things.iter().map(row).collect())
    }

    #[test]
    fn a_line_is_ticked_off_and_opened_again() {
        let mut a = Answer::default();
        let list = "# Go\n\n## Before you go\n\n- Take the passport\n- Print the ticket";
        a.write(read(list, &Pages::new(&[], ""))).unwrap();
        let line = || Hand::Tick("Print the ticket".into());
        a.by_hand(&line()).unwrap();
        assert_eq!(a.ticked(), ["Print the ticket"]);
        assert_eq!(
            Layout::of(a.blocks(), &[], "").settled(&a).ticked,
            a.ticked()
        );
        // It is no change of the words, so nothing is taken back by it.
        assert!(!a.goes_back());
        let kept: Answer = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        assert_eq!(kept.ticked(), a.ticked());
        a.by_hand(&line()).unwrap();
        assert!(a.ticked().is_empty());
        assert!(a.by_hand(&Hand::Tick("Buy a boat".into())).is_err());
    }

    #[test]
    fn what_they_write_stands_there_and_can_be_taken_back() {
        let sources = [page(
            "https://a.example/x",
            "Pro €9 4x, Air €7 2x, Mini €5 1x",
            true,
        )];
        let mut a = answer(&sources);
        let table = a.blocks().last().unwrap().id;
        let before = a.clone();
        a.by_hand(&Hand::Write {
            block: table,
            at: Spot::Cell {
                of: "Air".into(),
                what: "Price".into(),
            },
            words: "€6.50".into(),
        })
        .unwrap();
        // No page says so, and it is not left out for that.
        assert_eq!(values(&a, &sources).1[1][1], "€6.50");
        a.by_hand(&Hand::Take {
            block: table,
            name: "Air".into(),
        })
        .unwrap();
        assert!(a.chosen() && values(&a, &sources).0 == Some(1));
        a.by_hand(&Hand::Drop {
            block: table,
            at: Spot::One("Mini".into()),
        })
        .unwrap();
        assert_eq!(values(&a, &sources).1.len(), 2);
        for _ in 0..3 {
            a.by_hand(&Hand::Back).unwrap();
        }
        assert!(!a.chosen() && !a.goes_back());
        assert_eq!(a.blocks().len(), before.blocks().len());
        assert_eq!(values(&a, &sources), values(&before, &sources));
        assert!(a.by_hand(&Hand::Back).is_err());
    }

    #[test]
    fn a_scene_is_written_over_dropped_and_brought_back() {
        let script = "# The film\n\n```parts\n0:00 | Opening\nOne frame.\n0:20 | The end\nyours: what you think\n```";
        let mut a = Answer::default();
        a.write(read(script, &Pages::new(&[], ""))).unwrap();
        let block = a.blocks().last().unwrap().id;
        let of = |what: &str| Spot::Cell {
            of: "The end".into(),
            what: what.into(),
        };
        let write = |at, words: &str| Hand::Write {
            block,
            at,
            words: words.into(),
        };
        a.by_hand(&write(of("words"), "I would take it.")).unwrap();
        a.by_hand(&write(of("name"), "Would I")).unwrap();
        assert!(a.by_hand(&write(of("words"), "Too late.")).is_err());
        let opening = Hand::Drop {
            block,
            at: Spot::One("Opening".into()),
        };
        a.by_hand(&opening).unwrap();
        let parts = |a: &Answer| match Layout::of(a.blocks(), &[], "").stands {
            Stands::Parts(parts) => parts,
            _ => panic!("no parts"),
        };
        let left = parts(&a);
        assert_eq!((left.len(), left[0].name.as_str()), (1, "Would I"));
        assert_eq!(spoken(&left[0].words), "I would take it.");
        for _ in 0..3 {
            a.by_hand(&Hand::Back).unwrap();
        }
        assert_eq!(parts(&a).len(), 2);
        assert!(parts(&a)[1].words.is_empty());
    }

    #[test]
    fn a_change_that_fits_nowhere_changes_nothing() {
        let mut a = answer(&[]);
        let whole = a.clone();
        let table = a.blocks().last().unwrap().id;
        for (block, at) in [
            (999, Spot::All),
            (table, Spot::One("Max".into())),
            (
                table,
                Spot::Cell {
                    of: "Pro".into(),
                    what: "Weight".into(),
                },
            ),
        ] {
            assert!(a.by_hand(&Hand::Drop { block, at }).is_err());
        }
        assert!(a == whole);
    }
}
