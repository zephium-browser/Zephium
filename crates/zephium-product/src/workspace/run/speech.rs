//! What the lead writes becomes the answer: piece by piece while it is being
//! written, then once more as a whole.
use super::*;
use crate::workspace::answer::written::{self, Pages};

impl<H: Host + Checkpoints + 'static> Run<H> {
    fn paper(&self) -> Pages<'_> {
        Pages {
            sources: &self.state.sources,
            request: &self.state.request.words,
        }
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

    /// Figures on the page that nothing read supports, or a choice someone
    /// will act on: both are worth a second reading.
    pub(super) fn second_reading(&self) -> Option<model::review::Review> {
        if self.pages() < 2
            || self.state.acts()
            || self.state.earlier.private
            || self.state.private_outline
            || self.state.visited()
            || !self.state.recalled.is_empty()
        {
            return None;
        }
        let words = &self.state.chat.page;
        let doubtful = written::doubtful(words, &self.paper());
        let choice = self.answer().blocks().iter().any(|b| {
            matches!(&b.part, Part::Written { section: Section::Grid { rows, .. } } if rows.len() > 1)
        });
        (choice || !doubtful.is_empty()).then(|| model::review::Review {
            question: self.state.words(),
            written: words.clone(),
            doubtful,
            pages: self
                .state
                .sources
                .iter()
                .enumerate()
                .filter(|(_, s)| s.page.is_some() && !matches!(s.kind, CardKind::Image(_)))
                .map(|(i, s)| conversation::evidence(i, s))
                .collect(),
            boundary: zephium_agentic::PageDataBoundary::for_run(self.key().run.bytes()),
        })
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
