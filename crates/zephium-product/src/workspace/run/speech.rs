//! What the lead writes becomes the answer: piece by piece while it is being
//! written, then once more as a whole.
use super::*;
use crate::workspace::answer::layout;
use crate::workspace::answer::written::{self, Pages};

impl<H: Host + Checkpoints + 'static> Run<H> {
    fn paper(&self) -> Pages<'_> {
        Pages::new(&self.state.sources, &self.state.request.words)
    }

    /// Puts the page as written so far in place of what stood there.
    pub(super) async fn write(&mut self, words: &str) -> Result<()> {
        let words = written::whole(words, 32 * 1024);
        if !words.is_empty() && !safe(words, 32 * 1024) {
            return Ok(());
        }
        let parts = written::read(words, &self.paper());
        let mut answer = self.answer().clone();
        let Some(changed) = answer.write(parts)? else {
            return Ok(());
        };
        let values = answer.render(&self.state.sources, &self.state.request.words)?;
        if !self.written {
            self.written = true;
            self.log(Activity::Writing);
        }
        self.show_answer(answer, values, changed).await
    }

    /// Takes back what turned out to be a word on the way.
    pub(super) fn unwrite(&mut self) -> Result<()> {
        self.state.answer.write(vec![])?;
        self.written = false;
        self.events.push(Event::Text(String::new()));
        Ok(())
    }

    /// The finished pieces go on the page, the line being written is said
    /// as it comes.
    pub(super) async fn stream(&mut self, text: &str) -> Result<()> {
        let settled = written::settled(text);
        let (done, rest) = text.split_at(settled);
        // A first line on its own may still turn out to announce a search.
        if done.starts_with('#') || self.pages() > 0 || settled > 240 {
            if settled > self.settled {
                self.settled = settled;
                self.write(done).await?;
            }
            self.events
                .push(Event::Text(written::growing(rest, &self.paper())));
        } else {
            self.events
                .push(Event::Text(written::growing(text, &self.paper())));
        }
        Ok(())
    }

    /// It looked and hardly read anything, and still settles on one of them
    /// or writes as if it had. Asks it to go on, once.
    pub(super) fn too_little(&self) -> Option<String> {
        let looked = (self.state.record.iter())
            .any(|a| matches!(a, Activity::Search(_) | Activity::Opened(_)));
        if !looked || self.state.chat.thin || self.state.request.beside || self.state.acted() {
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
                thing.places.iter().any(|(_, p)| read(p))
            }),
            _ => None,
        };
        let why = match (self.pages(), picks) {
            (0, _) => "You looked, and no page of it opened.",
            (1, Some(_)) => "You would have them choose, and you have read a single page.",
            (_, Some(false)) => "Nothing you read says anything about the one you would take.",
            _ => return None,
        };
        Some(format!("{why} Go on looking before you answer: in other words, on the pages of those who make it, by their address, at others who write about it. Only if it cannot be found, write the answer again: say plainly what you could not find out, and settle on nothing that rests on it."))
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
        let missing = pages.missing();
        doubtful.retain(|line| !missing.iter().any(|m| m.contains(line.as_str())));
        let choice = self.answer().blocks().iter().any(|b| {
            matches!(&b.part, Part::Written { section: Section::Grid { rows, .. } } if rows.len() > 1)
        });
        let unsold = layout::unsold(
            self.answer().blocks(),
            &self.state.sources,
            &self.state.request.words,
        );
        (choice || !doubtful.is_empty() || !missing.is_empty())
            .then(|| model::review::ask(&doubtful, &missing, &unsold))
    }

    pub(super) async fn amend(&mut self, fixes: &[model::review::Fix]) -> Result<()> {
        let (words, count) = model::review::corrected(&self.state.chat.page, fixes);
        if count > 0 {
            self.write(&words).await?;
            self.state.chat.page = words;
        }
        self.log(Activity::Checked(count as u8));
        Ok(())
    }
}
