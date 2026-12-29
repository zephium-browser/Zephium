//! What the lead writes becomes the answer: piece by piece while it is being
//! written, then once more as a whole.
use super::*;
use crate::workspace::answer::layout;
use crate::workspace::answer::turned;
use crate::workspace::answer::written::{self, Pages};
use zephium_core::work::model::{WorkModelMessage, WorkModelPart};

impl<H: Host + Checkpoints + 'static> Run<H> {
    fn paper(&self) -> Pages<'_> {
        let asked = self.answer().their_words(&self.state.request.words);
        Pages::new(&self.state.sources, asked)
    }

    /// Puts the page as written so far in place of what stood there.
    pub(super) async fn write(&mut self, words: &str) -> Result<()> {
        let words = written::whole(words, 32 * 1024);
        if !words.is_empty() && !safe(words, 32 * 1024) {
            return Ok(());
        }
        let words = turned::carried(words, &self.state.chat.page);
        // All of it is there now, and only values may be missing.
        let mut parts = written::read(&words, &self.paper().sought());
        self.state.chat.page = words.into_owned();
        turned::settle(&mut parts, self.state.chat.took.as_deref());
        let before = self.events.len();
        self.put(parts).await?;
        // Its places say something else now, though no word of it is new.
        let told = |e: &Event| matches!(e, Event::Part(..));
        if !self.events[before..].iter().any(told)
            && let Some(last) = self.answer().blocks().last().cloned()
            && let Some(output) = self.outputs()?.remove(&last.id)
        {
            self.events.push(Event::Part(last, output));
        }
        Ok(())
    }

    /// The same of what is whole while more is being written.
    async fn write_on(&mut self, words: &str) -> Result<()> {
        if !safe(words, 32 * 1024) {
            return Ok(());
        }
        let parts = written::read(words, &self.paper().writes());
        self.put(parts).await
    }

    /// It is written anew because values were missing. What stands there keeps
    /// its things and its lines, and takes only the values it waits for.
    /// Where its last value has it take another one, all of it changes with
    /// that value and goes on from there.
    async fn fill_in(&mut self, words: &str) -> Result<()> {
        let parts = {
            let pages = self.paper().writes();
            let mut anew = written::read(words, &pages);
            let there = self.answer().blocks().iter().map(|b| &b.part);
            let whole = turned::lines(&anew) >= turned::lines(there.clone());
            let took = self.state.chat.took.as_deref();
            let another = turned::another(&anew, took);
            if another && whole {
                turned::settle(&mut anew, took);
                return self.put(anew).await;
            }
            // No value comes under a head that is about to change.
            if !whole && (another || turned::told(&anew)) {
                return Ok(());
            }
            let new = anew.iter().find_map(|part| {
                match part {
                    Part::Written { section } => Some(section),
                    _ => None,
                }
                .filter(|s| matches!(s, Section::Grid { .. }))
            });
            let Some(new) = new else {
                return Ok(());
            };
            let mut took = false;
            let parts: Vec<Part> = there
                .cloned()
                .map(|part| match part {
                    Part::Written { section } => {
                        let filled = section.filled(new, &pages).filter(|_| !took);
                        took |= filled.is_some();
                        let section = filled.unwrap_or(section);
                        Part::Written { section }
                    }
                    part => part,
                })
                .collect();
            if !took {
                return Ok(());
            }
            parts
        };
        self.put(parts).await
    }

    /// The last look at what is held against each other: a value that shows no
    /// page is a guess, and none is drawn.
    pub(super) async fn prove(&mut self) -> Result<()> {
        let words = written::whole(&self.state.chat.page, 32 * 1024);
        let pages = self.paper().settled();
        let mut parts = written::read(words, &pages);
        // It says anew what they know already. What stands in it without a page
        // holds no figure, and a table of it with holes says less than it did.
        if self.goes_on() && !pages.left().unproven.is_empty() {
            parts = written::read(words, &self.paper());
        }
        turned::settle(&mut parts, self.state.chat.took.as_deref());
        self.put(parts).await
    }

    fn parts(&self) -> impl Iterator<Item = &Part> {
        self.answer().blocks().iter().map(|b| &b.part)
    }

    /// Whether it says anew what an earlier answer said, and had no reason to
    /// look for more.
    fn goes_on(&self) -> bool {
        let looks = |a: &Activity| {
            matches!(
                a,
                Activity::Search(_) | Activity::Opened(_) | Activity::Visited(_)
            )
        };
        !self.state.earlier.cards.is_empty() && !self.state.record.iter().any(looks)
    }

    /// It wrote, and nothing of that could be shown, or not the table it is
    /// about. Says so.
    pub(super) fn came_to_nothing(&self, text: &str) -> Option<String> {
        let table = text.lines().any(|line| line.starts_with('|'));
        let lost = table && self.empty == 0 && !has_table(self.parts());
        if self.has_answer() && !lost {
            return None;
        }
        if !table {
            return Some(
                "You wrote nothing they can see. Write the answer now, from what you have.".into(),
            );
        }
        let pages = self.paper();
        written::read(text, &pages);
        let missing = pages.left().missing;
        let missing = missing[..missing.len().min(MOST_GAPS)].join("\n- ");
        Some(format!(
            "They cannot see your table, as nothing you read says its values:\n- {missing}\nWrite the whole answer again now, without looking anything up: each value just as it is said there, with its page behind it, and in words where no figure is said. What is said nowhere leaves the table, and a sentence under it says so. They see only what you write then, so not a word about this."
        ))
    }

    async fn put(&mut self, parts: Vec<Part>) -> Result<()> {
        let mut answer = self.answer().clone();
        let Some(changed) = answer.write(parts)? else {
            return Ok(());
        };
        let values = answer.render(&self.state.sources, &self.state.request.words)?;
        if self.state.chat.took.is_none() {
            let parts = answer.blocks().iter().map(|b| &b.part);
            self.state.chat.took = turned::took(parts);
        }
        if !self.written {
            self.written = true;
            self.log(Activity::Writing);
        }
        self.show_answer(answer, values, changed).await
    }

    /// Takes back what turned out to be a word on the way.
    pub(super) fn unwrite(&mut self) -> Result<()> {
        // An answer that is only to be completed stays where it is.
        if self.state.chat.filling {
            return Ok(());
        }
        self.state.answer.write(vec![])?;
        self.state.chat.page.clear();
        self.state.chat.took = self.state.chat.leans.clone();
        if std::mem::take(&mut self.written) {
            self.events.push(Event::Unwritten);
        }
        self.events.push(Event::Text(String::new()));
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

    /// The finished pieces go on the page, the line being written is said
    /// as it comes.
    pub(super) async fn stream(&mut self, text: &str) -> Result<()> {
        let (settled, inside) = written::settled(text);
        if self.state.chat.filling {
            // What they said may change every one of them.
            if settled > self.settled && !self.state.chat.renews {
                self.settled = settled;
                self.fill_in(&text[..settled]).await?;
            }
            return Ok(());
        }
        if self.unread() {
            if composes(text) {
                // Calls that came before it still want their replies.
                if self.turn.as_ref().is_some_and(|t| t.received == 0) {
                    self.turn = None;
                    self.unwrite()?;
                    self.look_first();
                }
                return Ok(());
            }
            // Not shown before it is clear what it becomes.
            if text.starts_with('#') && text.len() < HELD {
                return Ok(());
            }
        }
        let (done, rest) = text.split_at(settled);
        // A first line on its own may still turn out to announce a search.
        if done.starts_with('#') || self.pages() > 0 || settled > 240 {
            // What sends it back to look is not laid out before it did.
            if settled > self.settled && !(self.scant() && composes(done)) {
                self.settled = settled;
                self.write_on(done).await?;
            }
            // A thing that is still being written shows once it is whole.
            // Beside a page it is told line by line, and a head is no line of it.
            let heads = self.state.request.beside && rest.trim_start().starts_with('#');
            let said = match inside || heads {
                true => String::new(),
                false => written::growing(rest, &self.paper()),
            };
            self.events.push(Event::Text(said));
        } else if !(self.state.request.beside && text.trim_start().starts_with('#')) {
            self.events
                .push(Event::Text(written::growing(text, &self.paper())));
        }
        Ok(())
    }

    /// Whether it looked, and was not sent back to go on with that yet.
    fn may_go_on(&self) -> bool {
        let looked = (self.state.record.iter())
            .any(|a| matches!(a, Activity::Search(_) | Activity::Opened(_)));
        let told = self.state.chat.thin || self.state.chat.filling;
        looked && !told && !self.state.request.beside && !self.state.acted()
    }

    fn scant(&self) -> bool {
        self.pages() < 2 && self.may_go_on()
    }

    /// It looked and hardly read anything, and still settles on one of them
    /// or writes as if it had. Asks it to go on, once.
    pub(super) fn too_little(&self) -> Option<String> {
        if !self.may_go_on() {
            return None;
        }
        let blocks = self.answer().blocks();
        let words = &self.state.request.words;
        let picks = match layout::Layout::of(blocks, &self.state.sources, words).stands {
            layout::Stands::Choice {
                things,
                pick: Some(pick),
                ..
            } => things.get(pick).map(|thing| {
                let read = |p: &answer::Place| matches!(p, answer::Place::Known(k) if k.basis() != answer::Basis::Worked);
                // One a page speaks of only lacks its proof, which is asked for
                // while the answer stands.
                let named = |s: &Source| s.page.is_some() && s.text.contains(&thing.name);
                thing.places.iter().any(|(_, p)| read(p)) || self.state.sources.iter().any(named)
            }),
            _ => None,
        };
        let why = match (self.pages(), picks) {
            (0, _) => "You looked, and no page of it opened.",
            (1, Some(_)) => "You would have them choose, and you have read a single page.",
            (_, Some(false)) => "Nothing you read says anything about the one you would take.",
            _ => return None,
        };
        Some(format!("{why} Go on looking before you answer: in other words, on the pages of those who make it, by their address, at others who write about it. Only if it cannot be found, write the answer again: say plainly what you could not find out, and settle on nothing that rests on it. They see only what you write then, so not a word about this one."))
    }

    /// What the things to choose from do not say yet, though the table has a
    /// place for it. Sends the writer for it, once.
    pub(super) fn gaps(&self) -> Option<String> {
        if self.state.chat.filling || self.state.request.beside || self.state.acted() {
            return None;
        }
        let blocks = self.answer().blocks();
        let words = &self.state.request.words;
        let layout::Stands::Choice { things, each, .. } =
            layout::Layout::of(blocks, &self.state.sources, words).stands
        else {
            return None;
        };
        let empty = things.iter().flat_map(|thing| {
            let places = thing.places.iter();
            let places = places.filter(|(_, place)| *place == answer::Place::Empty);
            places.map(|(label, _)| format!("{}: {label}", thing.name))
        });
        let empty: Vec<String> = empty.take(MOST_GAPS).collect();
        if self.goes_on() {
            return None;
        }
        if each.is_some() {
            return (!empty.is_empty()).then(|| {
                format!(
                    "One side of these is missing, or a figure in it stands on no page you named for it:\n- {}\nThere is something for and something against everything, and they have to see both. Look up what you need for it, all at once, then write the whole answer again. They see only what you write then, so not a word about this.",
                    empty.join("\n- ")
                )
            });
        }
        // A table of sentences is none.
        let said = things.iter().flat_map(|t| &t.places);
        let said: Vec<usize> = said
            .filter_map(|(_, place)| match place {
                answer::Place::Known(known) => Some(answer::spoken(known.words())),
                answer::Place::Said(words) => Some(answer::spoken(words)),
                answer::Place::Open
                | answer::Place::Unsaid
                | answer::Place::Empty
                | answer::Place::Due(_) => None,
            })
            .map(|words| words.split_whitespace().count())
            .collect();
        if layout::wordy(&said) {
            return Some("Most of your table are sentences, so it is no table. Write the whole answer again and tell each of them instead, with ```each: its name and page, the one reason for it, the one against it, and in one line what is true of all of them. If a few figures decide after all, keep the table, with those alone. They see only what you write then, so not a word about this.".into());
        }
        // A value or two is put right in the second look.
        let pages = self.paper();
        written::read(&self.state.chat.page, &pages);
        let written::Left {
            unproven: guessed,
            unlike,
            ..
        } = pages.left();
        if empty.is_empty() && guessed.len() > FEW_GUESSES {
            return Some(format!(
                "These values of your table show no page, and leave it if they stay so:\n- {}\nPut behind each the few words of a page you read that say it, copied exactly and in its own language, [3 \"slides beneath a train seat\"]. Look up all that no page you read says now, at once. What you think of one of them is no value: it belongs in the paragraph, or goes. Then write the whole answer again. They see only what you write then, so not a word about this.",
                guessed[..guessed.len().min(MOST_GUESSES)].join("\n- ")
            ));
        }
        let unlike = match &unlike[..] {
            [] => String::new(),
            cells => format!(
                "\nThese say in words what is a measured figure for another one. Look for theirs as well:\n- {}",
                cells[..cells.len().min(MOST_GAPS)].join("\n- ")
            ),
        };
        (!empty.is_empty()).then(|| {
            format!(
                "Nothing you read gives these places of your table their value:\n- {}{unlike}\nLook up all of them now, at once: on the page where whoever makes it states it, its prices, its limits, its manual, or with visit_site where a number shows only once something is set there. Then write the whole answer again, with them. Where a maker keeps one to itself, the cell says so and shows its words for it, No public price [3 \"Talk to sales\"]. What they did not ask for and still has no answer for each of them leaves the table whole. They see only what you write then, so not a word about this.",
                empty.join("\n- ")
            )
        })
    }

    /// Figures on the page that nothing read supports, or a choice someone
    /// will act on: both are worth a second look. Asks for it.
    pub(super) fn second_reading(&self) -> Option<String> {
        if self.pages() == 0 || self.state.acted() {
            return None;
        }
        let pages = self.paper();
        let mut doubtful = written::doubtful(&self.state.chat.page, &pages);
        written::read(&self.state.chat.page, &pages);
        let left = pages.left();
        let missing = &left.missing;
        doubtful.retain(|line| !missing.iter().any(|m| m.contains(line.as_str())));
        // Whether one of them is marked as the one to take.
        let choice = self.answer().blocks().iter().find_map(|b| match &b.part {
            Part::Written {
                section: Section::Grid { rows, pick, .. },
            } if rows.len() > 1 => Some(pick.is_some() || rows.iter().any(|r| r.picked)),
            _ => None,
        });
        let unsold = layout::unsold(
            self.answer().blocks(),
            &self.state.sources,
            &self.state.request.words,
        );
        (choice.is_some() || !doubtful.is_empty() || !missing.is_empty()).then(|| {
            let took = self.state.chat.took.as_deref();
            let aim = self
                .state
                .chat
                .aim
                .as_ref()
                .map(super::conversation::Aim::said);
            let reason = choice.is_some().then(|| aim.unwrap_or_default());
            let unmarked = choice == Some(false);
            model::review::ask(&doubtful, &left, &unsold, unmarked, took, reason.as_deref())
        })
    }

    pub(super) async fn amend(&mut self, second: &model::review::Second) -> Result<()> {
        let (mut words, count) = model::review::corrected(&self.state.chat.page, &second.fixes);
        if let Some(why) = &second.turned {
            words = turned::put(&words, why);
        }
        if count > 0 || second.turned.is_some() {
            self.write(&words).await?;
            self.state.chat.page = words;
        }
        self.log(Activity::Checked(count as u8));
        Ok(())
    }
}

fn has_table<'a>(mut parts: impl Iterator<Item = &'a Part>) -> bool {
    parts.any(|part| match part {
        Part::Written { section } => matches!(section, Section::Grid { .. }),
        Part::Table { .. } => true,
        _ => false,
    })
}

/// How much is written before it shows, while it may still turn out to need
/// pages nobody has read.
const HELD: usize = 600;
const MOST_GAPS: usize = 8;
const FEW_GUESSES: usize = 3;
const MOST_GUESSES: usize = 24;
/// Said with whatever sends it to look for values once more.
pub(super) const TURNS: &str = " They know which one you take so far. If what you find makes you take another of these, take that one, and say so in the first line. Then one line of its own stands right under the first line: \"turned: \" and one short sentence, said to them, with what turned it round and the name of the one before. If your choice stays, there is no such line.";
const LOOK_FIRST: &str = "Not yet. What you began rests on nothing you read, and nobody has seen it. Look first, as far as this needs: at those who make it, those who use it, those who measured it. Then write it whole. Only if they gave you all it takes, or it cannot be found, write it as it is, and say what you could not find out.";

/// Whether this lays out what is on sale, on the way, due or to be shown:
/// forms whose every value is a page's.
pub(super) fn composes(text: &str) -> bool {
    const FORMS: [&str; 6] = ["parts", "days", "costs", "facts", "waits", "each"];
    let form = |line: &str| {
        let fence = line.strip_prefix("```");
        let name = fence.and_then(|f| f.split_whitespace().next());
        name.is_some_and(|name| FORMS.contains(&name))
    };
    text.lines().any(|line| line.starts_with('|') || form(line))
}
