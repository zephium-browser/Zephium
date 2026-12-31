//! The blocks a run puts up on the canvas, what the app finds out for them
//! beside it, and the one sentence that stands over them.
use super::*;
use crate::workspace::blocks::{self, Evidence, Got, Told, Want};
use crate::workspace::comparison::contains_value;
use std::time::Duration;

/// Longer nobody waits for a picture or the weather once all else is there.
const REST: Duration = Duration::from_secs(4);
/// What is said over the blocks: a sentence, and one or two under it.
const HEAD: usize = 160;
const WHY: usize = 260;

impl<H: Host + Checkpoints + 'static> Run<H> {
    /// Whether what it makes stands on the canvas as blocks.
    pub(super) fn builds(&self) -> bool {
        self.state.request.builds()
    }

    pub(super) fn has_made(&self) -> bool {
        !self.answer().made().is_empty()
    }

    /// Puts a block up and says what of it does not stand.
    pub(super) async fn put_up(&mut self, name: &str, args: &Value) -> Result<Value> {
        let words = self.state.words();
        let seen = Evidence::new(&self.state.sources, &words);
        let Told { made, notes } = blocks::call(name, args, seen).map_err(why)?;
        let (id, wants) = (made.id.clone(), made.wants());
        let mut answer = self.answer().clone();
        answer.put_up(made)?;
        self.stand_card().await?;
        self.state.answer = answer;
        self.writes();
        self.events.push(Event::Made);
        self.find_out(wants);
        let mut told = json!({ "shown": id });
        // What hangs on a block that is still to come is no fault yet.
        let board = self.answer().board(false);
        let open = board.block(&id).map_or(vec![], |m| board.unanswered(m));
        if !notes.is_empty() {
            told["left_out"] = json!(notes);
        }
        if !open.is_empty() {
            told["not_worked_out"] = json!(open);
        }
        if let Some(sum) = board.block(&id).and_then(|m| board.sum_of(m)) {
            told["comes_to"] = json!(sum);
        }
        Ok(told)
    }

    /// Asks for what the app finds out by itself. A name leaves the browser
    /// only where a search with it might.
    fn find_out(&mut self, wants: Vec<Want>) {
        let wants: Vec<_> = wants
            .into_iter()
            .filter(|w| !self.answer().got().iter().any(|(had, _)| had == w))
            .filter(|w| !self.asked_for.contains(w))
            .collect();
        let (may, not): (Vec<_>, Vec<_>) = wants
            .into_iter()
            .partition(|w| self.may_leave(&w.told()).is_ok());
        for want in not {
            self.state.answer.take_in(want, Got::Nothing);
        }
        if may.is_empty() {
            return;
        }
        self.asked_for.extend(may.iter().cloned());
        let (host, key) = (self.host.clone(), self.key());
        self.work.known.spawn(async move {
            let got = host.know(key, may.clone()).await;
            let nothing = std::iter::repeat_with(|| Got::Nothing);
            let got = got.into_iter().chain(nothing);
            may.into_iter().zip(got).collect()
        });
    }

    pub(super) fn found_out(&mut self, all: Vec<(Want, Got)>) {
        for (want, got) in all {
            self.state.answer.take_in(want, got);
        }
        self.events.push(Event::Made);
    }

    /// Takes in what is still on its way, and goes on without the rest.
    pub(super) async fn all_found_out(&mut self) {
        let until = tokio::time::Instant::now() + REST;
        while let Ok(Some(all)) = tokio::time::timeout_at(until, self.work.known.join_next()).await
        {
            if let Ok(all) = all {
                self.found_out(all);
            }
        }
    }

    /// The words over the blocks, and nothing beyond them.
    pub(super) fn over_blocks(&self, text: &str) -> String {
        // One that was told so and wrote a page all the same is cut to this.
        let long = self.shortened && text.len() > 700 && self.builds();
        if !self.has_made() && !long {
            return text.to_owned();
        }
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let taken = lines.clone().find(|l| l.starts_with("by:"));
        let mut lines = lines
            .by_ref()
            .filter(|l| !l.starts_with("by:") && !l.starts_with(['|', '`', '>', '!', '-', '*']));
        let Some(first) = lines.next() else {
            return String::new();
        };
        let head = first.trim_start_matches('#').trim();
        let (head, rest) = match first.starts_with('#') {
            true => (head, ""),
            // It forgot to say which one is the sentence.
            false => sentence(head),
        };
        let mut out = format!("# {}", within(head, HEAD));
        let under = lines.find(|l| !l.starts_with('#')).unwrap_or(rest);
        if !under.is_empty() {
            out.push_str("\n\n");
            out.push_str(&within(under, WHY));
        }
        if let Some(taken) = taken {
            out.push_str("\n\n");
            out.push_str(taken);
        }
        out
    }

    /// What each block comes to, for the writer.
    pub(super) fn sums(&self) -> String {
        let board = self.answer().board(false);
        let sums = self.answer().made().iter();
        let sums = sums.filter_map(|m| Some(format!("{}: {}", m.id, board.sum_of(m)?)));
        let sums: Vec<_> = sums.collect();
        match sums.is_empty() {
            true => "nothing adds up in them".into(),
            false => sums.join("; "),
        }
    }

    /// Figures over the blocks that neither stand in them nor on a page.
    pub(super) fn made_up(&self, text: &str) -> Vec<String> {
        let shown = self.answer().board(false).says();
        let words = self.state.words();
        let said = |figure: &str| {
            contains_value(&shown, figure)
                || contains_value(&words, figure)
                || (self.state.sources.iter()).any(|s| contains_value(&s.text, figure))
        };
        let line = text.lines().filter(|l| !l.starts_with("by:"));
        let parts = line.flat_map(|l| l.split_whitespace());
        let figure = |w: &str| {
            let w = w.trim_matches(|c: char| !c.is_alphanumeric() && !"€$£%°".contains(c));
            // One or two of something is counted at a glance.
            (w.chars().filter(char::is_ascii_digit).count() > 1).then(|| w.to_owned())
        };
        let mut out: Vec<_> = parts.filter_map(figure).filter(|f| !said(f)).collect();
        out.dedup();
        out
    }
}

/// The first sentence, and what follows it.
fn sentence(text: &str) -> (&str, &str) {
    let end = text
        .match_indices(['.', '!', '?'])
        .map(|(at, _)| at + 1)
        .find(|at| text[*at..].starts_with(' '));
    match end {
        Some(at) => (text[..at].trim_end_matches('.'), text[at..].trim()),
        None => (text, ""),
    }
}

/// As many whole sentences as fit, or the first one cut at a word.
fn within(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let cut = truncate(text, most).0;
    let whole = cut.rmatch_indices(['.', '!', '?']).find(|(at, _)| {
        let next = text[at + 1..].chars().next();
        next.is_none_or(char::is_whitespace)
    });
    match whole {
        Some((at, _)) if at > most / 3 => cut[..=at].to_owned(),
        _ => format!("{}…", &cut[..cut.rfind(' ').unwrap_or(cut.len())]),
    }
}
