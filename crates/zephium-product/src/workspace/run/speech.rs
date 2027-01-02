//! What the lead writes becomes the answer. Nothing of it is shown before it
//! has been held against what was read, and what is shown stays as it is.
use super::*;
use crate::workspace::answer::layout;
use crate::workspace::answer::written::{self, Left, Pages};
use zephium_core::work::model::{WorkModelMessage, WorkModelPart};

/// What was written and nobody has seen yet.
pub(super) struct Draft {
    answer: Answer,
    left: Left,
    /// Figures in its sentences that nobody gave.
    doubtful: Vec<String>,
}

impl Draft {
    pub(super) fn blocks(&self) -> &[Block] {
        self.answer.blocks()
    }
}

/// What it is sent back for, before anyone sees the answer.
pub(super) enum Back {
    /// It hardly read anything.
    Read(String),
    /// Its table asks what nothing it read says.
    Fill(String),
    /// Not all they asked for is in it, or done.
    Whole(String),
    /// What it recommends lacks something nobody can do without.
    Open(String),
    /// Nothing is left of what it wrote.
    Again(String),
}

impl<H: Host + Checkpoints + 'static> Run<H> {
    fn paper(&self) -> Pages<'_> {
        let asked = self.answer().their_words(&self.state.request.words);
        Pages::new(&self.state.sources, asked)
    }

    /// The parts without one that cannot be shown. That is no reason to break
    /// off the work.
    fn showable(&self, parts: Vec<Part>) -> Vec<Part> {
        let fits = |parts: Vec<Part>| {
            let mut answer = self.answer().clone();
            let (sources, words) = (&self.state.sources, &self.state.request.words);
            answer.write(parts).is_ok() && answer.render(sources, words).is_ok()
        };
        if fits(parts.clone()) {
            return parts;
        }
        self.trace(|| "a part of it cannot be shown".into());
        parts
            .into_iter()
            .filter(|p| fits(vec![p.clone()]))
            .collect()
    }

    /// What these words come to, for nobody to see yet.
    pub(super) fn draft(&self, words: &str) -> Result<Draft> {
        let words = written::arranged(written::whole(words, WRITTEN));
        let pages = self.paper();
        let parts = self.showable(written::read(&words, &pages));
        let mut answer = self.answer().clone();
        answer.write(parts)?;
        let doubtful = match self.pages() {
            0 => vec![],
            _ => written::doubtful(&words, &pages),
        };
        Ok(Draft {
            answer,
            left: pages.left(),
            doubtful,
        })
    }

    /// Lets the person see these words, in place of what stood there.
    pub(super) async fn show(&mut self, words: &str) -> Result<()> {
        let words = written::whole(words, WRITTEN);
        if !words.is_empty() && !safe(words, WRITTEN) {
            return Ok(());
        }
        let parts = written::read(&written::arranged(words), &self.paper().shown());
        let parts = self.showable(parts);
        self.state.chat.page = words.to_owned();
        self.unseen = false;
        self.stands |= !parts.is_empty();
        let opens = self.has_made() && self.says_what_is_open();
        self.put(parts).await?;
        if opens {
            self.stand_card().await?;
            self.events.push(Event::Made);
        }
        Ok(())
    }

    fn has_written(&self) -> bool {
        let written = |b: &Block| matches!(b.part, Part::Written { .. });
        self.answer().blocks().iter().any(written)
    }

    /// Keeps a page that is looked at once more before they see it.
    pub(super) fn keeps(&mut self, words: &str) {
        self.state.chat.page = written::whole(words, WRITTEN).to_owned();
        self.unseen = true;
        self.writes();
    }

    async fn put(&mut self, parts: Vec<Part>) -> Result<()> {
        let mut answer = self.answer().clone();
        let Some(changed) = answer.write(parts)? else {
            return Ok(());
        };
        let values = answer.render(&self.state.sources, &self.state.request.words)?;
        self.writes();
        self.show_answer(answer, values, changed).await
    }

    pub(super) fn writes(&mut self) {
        if !std::mem::replace(&mut self.written, true) {
            self.log(Activity::Writing);
        }
    }

    /// Takes in what is being written. What is whole and holds stands at once,
    /// and the line that follows is read as it comes.
    pub(super) async fn stream(&mut self, text: &str) -> Result<()> {
        // The one sentence over what stands there comes when it is whole.
        if self.has_made() {
            return Ok(());
        }
        // Where an answer stands already, this one takes its place in one piece.
        let there = !self.stands && self.has_written();
        if self.held || there {
            return Ok(());
        }
        // Where they talk with it, they see it being said from its first word.
        let talks = self.state.request.aside || self.state.request.beside;
        if talks && !self.stands {
            self.events.push(Event::Text(written::told(text)));
        }
        if !self.stands && self.unread() {
            if written::composes(text) {
                // Calls that came before it still want their replies.
                if self.turn.as_ref().is_some_and(|t| t.received == 0) {
                    self.turn = None;
                    self.look_first();
                    if talks {
                        self.events.push(Event::Text(String::new()));
                    }
                }
                return Ok(());
            }
            // It may still turn out to want a look.
            if text.starts_with('#') && text.len() < HELD {
                return Ok(());
            }
        }
        let end = written::firm(text, self.stands);
        if end > self.settled {
            let words = &text[..end];
            let draft = self.draft(words)?;
            let back = !self.stands && self.sent_back(&draft, words, false).is_some();
            if back || self.second_reading(&draft).is_some() {
                // It is told so once it has written all of it.
                self.held = true;
                self.writes();
                // One figure in it may be put right. They go on reading.
                if back || !talks || self.stands {
                    self.events.push(Event::Text(String::new()));
                }
                return Ok(());
            }
            self.settled = end;
            self.show(words).await?;
        }
        if self.stands {
            let rest = &text[self.settled..];
            let said = written::growing(rest, &self.paper());
            self.events.push(Event::Text(said));
        }
        Ok(())
    }

    /// Whether there is nothing yet that an answer could rest on: no page, no
    /// card, nothing from before. Only what was not told so already.
    pub(super) fn unread(&self) -> bool {
        let read = |s: &Source| !matches!(s.kind, CardKind::Search(_));
        !(self.state.chat.thin
            || self.state.request.beside
            || self.state.acted()
            || !self.state.request.before.is_empty()
            || self.state.sources.iter().any(read))
    }

    /// Sends the writer to look before it lays out what only pages can carry.
    pub(super) fn look_first(&mut self) {
        self.state.chat.thin = true;
        let ask = vec![WorkModelPart::Text(LOOK_FIRST.into())];
        (self.state.chat.messages).push(WorkModelMessage::User(ask));
    }

    /// What this still lacks and is worth going back for, each once. Whether
    /// it is `whole`, or more of it is still to come.
    pub(super) fn sent_back(&self, draft: &Draft, words: &str, whole: bool) -> Option<Back> {
        let chat = &self.state.chat;
        let first = !chat.thin && !chat.filling;
        let read = || self.too_little(draft).filter(|_| first).map(Back::Read);
        let gaps = || self.gaps(draft).or_else(|| self.guesses(draft));
        let gaps = || gaps().or_else(|| self.unfounded(words));
        let gaps = || gaps().filter(|_| !chat.filling).map(Back::Fill);
        let more = |back| match back {
            Back::Read(ask) => Back::Read(self.and_lacks(draft, words, ask)),
            Back::Fill(ask) => Back::Fill(self.and_lacks(draft, words, ask)),
            other => other,
        };
        read()
            .or_else(gaps)
            .map(more)
            .or_else(|| self.came_to_nothing(draft, words))
            .or_else(|| {
                let lacks = || self.lacks(draft, words, whole).map(Back::Whole);
                (!chat.whole).then(lacks).flatten()
            })
    }

    pub(super) fn laid(&self, draft: &Draft) -> layout::Stands {
        let words = &self.state.request.words;
        layout::Layout::of(draft.answer.blocks(), &self.state.sources, words).stands
    }

    /// It looked, and has too little to settle on one of them, or no page at
    /// all to write from.
    fn too_little(&self, draft: &Draft) -> Option<String> {
        let looked = (self.state.record.iter())
            .any(|a| matches!(a, Activity::Search(_) | Activity::Opened(_)));
        if !looked || self.state.request.beside || self.state.acted() {
            return None;
        }
        let picked = match self.laid(draft) {
            layout::Stands::Choice {
                things,
                pick: Some(pick),
                ..
            } => things.get(pick).map(|thing| {
                let read = |p: &answer::Place| matches!(p, answer::Place::Known(k) if k.basis() != answer::Basis::Worked);
                let named = |s: &Source| s.page.is_some() && s.text.contains(&thing.name);
                thing.places.iter().any(|(_, p)| read(p)) || self.state.sources.iter().any(named)
            }),
            _ => None,
        };
        let why = match (self.pages(), picked) {
            (0, _) => "You looked, and no page of it opened.",
            (_, Some(false)) => "Nothing you read says anything about the one you would take.",
            (1, _) if self.chooses() && !self.goes_on() => {
                "You read a single page, and nobody can choose from one."
            }
            _ => return None,
        };
        Some(format!("{why} Look once more, in other words, on the pages of those who make it, by their address, or at others who write about it. Then write the answer. What cannot be found you say plainly, and settle on nothing that rests on it. {UNSEEN}"))
    }

    /// Whether they are to choose between things.
    pub(super) fn chooses(&self) -> bool {
        let mut guides = self.state.guides.iter();
        guides.any(|g| matches!(&**g, "Compare and choose" | "Shop"))
    }

    /// What its table asks and nothing it read says.
    fn gaps(&self, draft: &Draft) -> Option<String> {
        if self.state.request.beside || self.state.acted() || self.goes_on() {
            return None;
        }
        let layout::Stands::Choice { things, each, .. } = self.laid(draft) else {
            // Side by side, with not a word of a page in it.
            let bare = |b: &Block| match &b.part {
                Part::Written {
                    section: Section::Grid { rows, heads, .. },
                } => {
                    let cells = rows.iter().flat_map(|r| &r.cells[1..]);
                    rows.len() > 1
                        && rows.iter().all(|r| r.source == 0)
                        && heads.iter().all(|n| *n == 0)
                        && cells.flat_map(|c| written::cited(c)).count() == 0
                }
                _ => false,
            };
            let read = self.pages() > 0 && self.chooses();
            return (read && draft.answer.blocks().iter().any(bare)).then(|| THOUGHT.into());
        };
        // A table of sentences is none.
        if each.is_none() {
            let said = things.iter().flat_map(|t| &t.places);
            let said: Vec<usize> = said
                .filter_map(|(_, place)| match place {
                    answer::Place::Known(known) => Some(answer::spoken(known.words())),
                    answer::Place::Said(words) => Some(answer::spoken(words)),
                    answer::Place::Open | answer::Place::Unsaid | answer::Place::Empty => None,
                })
                .map(|words| words.split_whitespace().count())
                .collect();
            if layout::wordy(&said) {
                return Some(format!("Most of your table are sentences, so it is no table. Write the whole answer again and tell each of them with ```each instead, or keep the table with the few figures and plain facts that decide. {UNSEEN}"));
            }
            if self.pages() > 0 && !weighs(&things) {
                return Some(THOUGHT.into());
            }
        }
        let empty = &draft.left.empty;
        (!empty.is_empty()).then(|| {
            let empty = empty[..empty.len().min(MOST_GAPS)].join("\n- ");
            format!("Nothing you read says these:\n- {empty}\nIf one of them decides, look all of those up now, at once, where whoever makes it states it. Then write the whole answer again. What stands on a page is copied as it is there, with that page behind it. A question your table asks and most of them have no answer for leaves it. {UNSEEN}")
        })
    }

    /// It read to help them choose, and says what it thought before.
    fn unfounded(&self, words: &str) -> Option<String> {
        let marks = words.split('[').skip(1);
        let mut marks = marks.filter(|after| after.starts_with(|c: char| c.is_ascii_digit()));
        let read = self.pages() > 0 && self.chooses();
        let own = self.state.request.beside || self.state.acted() || self.goes_on();
        (read && !own && marks.next().is_none()).then(|| UNFOUNDED.replace("{}", UNSEEN))
    }

    /// Its sum is mostly what it thought of, and what it read has some.
    fn guesses(&self, draft: &Draft) -> Option<String> {
        let sums = draft.answer.blocks().iter().filter_map(|b| match &b.part {
            Part::Written {
                section: Section::Costs { costs },
            } => Some(costs),
            _ => None,
        });
        let guessed = |c: &answer::Costs| {
            let own = c.items.iter().filter(|i| i.page == 0).count();
            own > 2 && c.items.len() - own < 2 || own == c.items.len()
        };
        if self.goes_on() || !sums.into_iter().any(guessed) {
            return None;
        }
        let priced =
            |s: &Source| s.page.is_some() && s.text.lines().any(crate::workspace::evidence::priced);
        let sources = self.state.sources.iter().enumerate();
        let pages = sources.filter(|(_, s)| priced(s));
        let pages: Vec<_> = pages.map(|(i, _)| format!("[{}]", i + 1)).take(8).collect();
        (!pages.is_empty()).then(|| {
            let pages = pages.join(", ");
            format!("Most amounts in your sum are ones you thought of, and nobody can go by that. {pages} name prices. Take for each part the figure nearest to their days from the page that has it, with that page behind it and in its name what it is for. Look up once more, all at once, only what none of them has. Then write the whole answer again. {UNSEEN}")
        })
    }

    /// Whether it says anew what an earlier answer said, and had no reason to
    /// look for more.
    pub(super) fn goes_on(&self) -> bool {
        let looks = |a: &Activity| {
            matches!(
                a,
                Activity::Search(_) | Activity::Opened(_) | Activity::Visited(_)
            )
        };
        !self.state.earlier.cards.is_empty() && !self.state.record.iter().any(looks)
    }

    /// It wrote, and nothing of that could be shown, or not the table it is
    /// about.
    fn came_to_nothing(&self, draft: &Draft, text: &str) -> Option<Back> {
        let table = text.lines().any(|line| line.starts_with('|'));
        let parts = draft.answer.blocks().iter().map(|b| &b.part);
        let lost = table && self.empty == 0 && !has_table(parts);
        if !lost && (self.has_answer() || !draft.answer.is_empty()) {
            return None;
        }
        if !table {
            return Some(Back::Again(
                "You wrote nothing they can see. Write the answer now, from what you have.".into(),
            ));
        }
        let missing = &draft.left.missing;
        let missing = missing[..missing.len().min(MOST_GAPS)].join("\n- ");
        Some(Back::Again(format!("Nothing you read says the values of your table:\n- {missing}\nWrite the whole answer again now, without looking anything up: with each value just as a page says it and that page behind it, or without the table, in a few sentences. Keep what you found: a sum you worked out stands in your sentences, with the figures it comes from and their pages. {UNSEEN}")))
    }

    /// Figures in it that nobody gave, or what nobody sells today: worth a
    /// second look before anyone acts on them.
    pub(super) fn second_reading(&self, draft: &Draft) -> Option<String> {
        if self.pages() == 0 || self.state.acted() {
            return None;
        }
        let (sources, words) = (&self.state.sources, &self.state.request.words);
        let unsold = layout::unsold(draft.answer.blocks(), sources, words);
        let missing = &draft.left.missing;
        let mut doubtful = draft.doubtful.clone();
        doubtful.retain(|line| !missing.iter().any(|m| m.contains(line.as_str())));
        (!doubtful.is_empty() || !unsold.is_empty())
            .then(|| model::review::ask(&doubtful, &draft.left, &unsold))
    }

    /// Lets the page they have not seen stand, with what was put right in it.
    pub(super) async fn settle(&mut self, fixes: &[model::review::Fix]) -> Result<()> {
        let page = self.state.chat.page.clone();
        // What they see already stays.
        let seen = if self.stands { self.settled } else { 0 };
        let (seen, new) = page.split_at(seen.min(page.len()));
        let (new, count) = model::review::corrected(new, fixes);
        self.log(Activity::Checked(count as u8));
        self.show(&format!("{seen}{new}")).await
    }
}

/// Whether the things are told apart by more than what is thought of them:
/// by a figure, or in more than one way of which a page says something.
fn weighs(things: &[layout::Thing]) -> bool {
    let known = |at: usize| {
        let mut places = things.iter().filter_map(|t| t.places.get(at));
        places.any(|(_, p)| matches!(p, answer::Place::Known(_)))
    };
    let figure = |p: &answer::Place| match p {
        answer::Place::Known(k) => answer::spoken(k.words()).contains(|c: char| c.is_numeric()),
        _ => false,
    };
    let wide = things.iter().map(|t| t.places.len()).max().unwrap_or(0);
    let mut places = things.iter().flat_map(|t| &t.places);
    places.any(|(_, p)| figure(p)) || wide > 1 && (0..wide).any(known)
}

fn has_table<'a>(mut parts: impl Iterator<Item = &'a Part>) -> bool {
    parts.any(|part| match part {
        Part::Written { section } => matches!(section, Section::Grid { .. }),
        Part::Table { .. } => true,
        _ => false,
    })
}

/// How much may be written at once.
pub(super) const WRITTEN: usize = 32 * 1024;
/// How much is written before it shows, while it may still turn out to need
/// pages nobody has read.
const HELD: usize = 600;
const MOST_GAPS: usize = 8;
pub(super) const UNSEEN: &str = "Nobody has seen what you wrote, so not a word about this.";
const THOUGHT: &str = "Your table holds what you think of them, and that belongs in your words. What tells them apart is what one can measure, count or look up: what it runs on, needs, holds or leaves out, and what it costs today if they would buy it. Look up now, at once, what of that you have not read, for each of them by its name. Then write the whole answer again, with that as its table, each value with its page. Nobody has seen what you wrote, so not a word about this.";
const UNFOUNDED: &str = "Nothing in your answer comes from a page you read, so they could have had it from anyone. Take from those pages what decides it for them, each with its page: a bill in a case like theirs, what a test found, today's price, what changes next year. Where they were about something else, look once more now, at once, in other words. Then write the whole answer again. If nobody says it, that is half a sentence, and what you know of the things yourself still makes the choice: keep the one you would take. {}";
const LOOK_FIRST: &str = "Not yet. What you began rests on nothing you read, and nobody has seen it. Look first, as far as this needs. Then write it whole. Only if they gave you all it takes, or it cannot be found, write it as it is, and say what you could not find out.";
