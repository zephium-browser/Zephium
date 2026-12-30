//! Which of the pages a run reads is seen large, and for how long. One that
//! gives nothing makes way, and what it has already comes by in turn.

use std::time::{Duration, Instant};

use super::dialogue::Read;

/// So long one page is looked at.
const STANDS: Duration = Duration::from_secs(5);
/// Nobody has read a line sooner.
const LEAST: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Reads {
    /// The one that is large, and after it those beside it.
    all: Vec<Read>,
    /// Since when the first one is it.
    since: Option<Instant>,
    /// The first one gave nothing, and nor did any other.
    rests: bool,
    /// The first one is all there is, and was seen long enough.
    old: bool,
}

impl Reads {
    pub fn front(&self) -> Option<&Read> {
        self.all.first().filter(|_| !self.rests)
    }

    /// The same while it goes.
    pub fn last(&self) -> Option<&Read> {
        self.all.first()
    }

    pub fn beside(&self) -> &[Read] {
        self.all.get(1..).unwrap_or_default()
    }

    /// The first one while it is news. After that what it is at says more.
    pub fn news(&self) -> Option<&Read> {
        self.front().filter(|_| !self.old)
    }

    /// How long the first one is seen already.
    pub fn seen(&self, now: Instant) -> Duration {
        let since = self.since.unwrap_or(now);
        now.saturating_duration_since(since)
    }

    fn brings(&mut self, at: usize, now: Option<Instant>) {
        if at < self.all.len() {
            let read = self.all.remove(at);
            self.all.insert(0, read);
        }
        (self.since, self.rests, self.old) = (now, false, false);
    }

    /// What is known of them now, the latest first. Without a moment it is
    /// seen from the next step on.
    pub fn come(&mut self, reads: &[Read], now: Option<Instant>) {
        if reads.is_empty() {
            return;
        }
        let before = std::mem::take(&mut self.all);
        let kept = before
            .iter()
            .filter_map(|b| reads.iter().find(|r| r.url == b.url));
        let new = |r: &&Read| before.iter().all(|b| b.url != r.url);
        self.all = kept.chain(reads.iter().filter(new)).cloned().collect();
        let gives = |r: &&Read| {
            let had = |b: &Read| b.url == r.url && !b.words.is_empty();
            !r.words.is_empty() && !before.iter().any(had)
        };
        let told = reads.iter().find(gives).map(|r| r.url.clone());
        let told = told.and_then(|url| self.all.iter().position(|r| r.url == url));
        let same = before.first().is_some_and(|b| b.url == self.all[0].url);
        let bare = before.first().is_none_or(|b| b.words.is_empty());
        match told {
            // One that says something, and none that only loads, takes the
            // place of a page while it is being read.
            Some(at) if !same || bare || now.is_none_or(|now| self.seen(now) >= LEAST) => {
                self.brings(at, now)
            }
            _ if !same => self.brings(0, now),
            _ => {}
        }
    }

    /// Whether another one is seen from now on, or none.
    pub fn step(&mut self, now: Instant) -> bool {
        self.since.get_or_insert(now);
        if self.all.is_empty() || self.rests || self.seen(now) < STANDS {
            return false;
        }
        let says = |r: &Read| !r.words.is_empty();
        if let Some(at) = self.all.iter().skip(1).position(says) {
            let was = self.all.remove(0);
            self.all.push(was);
            self.brings(at, Some(now));
            return true;
        }
        match says(&self.all[0]) {
            true => !std::mem::replace(&mut self.old, true),
            false => {
                self.rests = true;
                true
            }
        }
    }

    /// When there is something to do again.
    pub fn next(&self) -> Option<Instant> {
        let since = self.since.filter(|_| !self.rests && !self.old)?;
        Some(since + STANDS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(url: &str, words: &str) -> Read {
        Read {
            url: url.into(),
            title: url.to_owned().into(),
            site: url.to_owned().into(),
            words: words.to_owned().into(),
        }
    }

    #[test]
    fn a_page_that_gives_nothing_makes_way() {
        let start = Instant::now();
        let at = |s: f32| start + Duration::from_secs_f32(s);
        let mut reads = Reads::default();
        let front = |reads: &Reads| reads.front().map(|r| r.url.clone());
        reads.come(&[read("a", "")], Some(at(0.)));
        assert_eq!(front(&reads).as_deref(), Some("a"));
        // The first line there is takes its place at once.
        reads.come(&[read("b", "It costs 249 €."), read("a", "")], Some(at(1.)));
        assert_eq!(front(&reads).as_deref(), Some("b"));
        // One that only loads waits beside it.
        let c = [read("c", ""), read("b", "It costs 249 €."), read("a", "")];
        reads.come(&c, Some(at(1.5)));
        assert_eq!(
            (front(&reads).as_deref(), reads.beside().len()),
            (Some("b"), 2)
        );
        // It is all there is, so what goes on is said over it.
        assert!(!reads.step(at(5.)));
        assert!(reads.news().is_some());
        assert!(reads.step(at(6.)) && !reads.step(at(7.)));
        assert!(front(&reads).as_deref() == Some("b") && reads.news().is_none());
        let c = [
            read("c", "30 hours"),
            read("b", "It costs 249 €."),
            read("a", ""),
        ];
        reads.come(&c, Some(at(8.)));
        assert_eq!(reads.news().map(|r| &*r.url), Some("c"));
        // From then on they take turns, without the one that says nothing.
        for (s, url) in [(13., "b"), (18., "c"), (23., "b")] {
            assert!(!reads.step(at(s - 0.1)) && reads.step(at(s)));
            assert_eq!(front(&reads).as_deref(), Some(url));
        }
    }

    #[test]
    fn grey_lines_alone_do_not_stay() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut reads = Reads::default();
        reads.come(&[read("a", "")], Some(at(0)));
        assert_eq!(reads.next(), Some(at(5)));
        assert!(!reads.step(at(4)) && reads.step(at(5)));
        assert!(reads.front().is_none() && reads.next().is_none());
        // The same again is no news.
        reads.come(&[read("a", "")], Some(at(6)));
        assert!(reads.front().is_none());
        reads.come(&[read("a", "It costs 249 €.")], Some(at(7)));
        assert_eq!(reads.front().map(|r| &*r.url), Some("a"));
    }
}
