//! How words that arrive come onto the screen. They come in lumps and are
//! shown as if somebody wrote them: whole words at an even pace, code and
//! tables by the line. Only the end of what is written is touched.

use std::sync::Arc;
use std::time::Instant;

use zephium_host::cards::outside::Reading;
use zephium_host::cards::runs::{Row, Section, Span, Words};

/// Letters in a second at the least.
const LEAST: f32 = 70.;
/// How far the screen is behind while more comes, and once all of it is there.
const BEHIND: f32 = 0.45;
const LAST: f32 = 0.25;
/// How soon it takes on another pace, so that a lump is not seen as one.
const EASES: f32 = 0.18;
/// What is no text counts as so many letters: it is there or not.
pub(in crate::shell) const WHOLE: usize = 48;

/// How the words come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Manner {
    Words,
    /// In larger, calmer steps: a sentence or a line at once.
    Calm,
    /// Nobody watches, or it stands there already.
    Now,
}

/// So many letters of a text are shown, and how fast that grows.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::shell) struct Pace {
    shown: f32,
    speed: f32,
    at: Option<Instant>,
}

impl Pace {
    fn step(&mut self, now: Instant, all: usize, over: bool, manner: Manner) -> bool {
        let all = all as f32;
        let gone = self.at.map_or(0., |at| {
            now.saturating_duration_since(at).as_secs_f32().min(0.1)
        });
        self.at = Some(now);
        if manner == Manner::Now || self.shown >= all {
            // What was read anew may be shorter than before.
            self.shown = all;
            self.speed = 0.;
            return false;
        }
        let soon = if over { LAST } else { BEHIND };
        let wants = LEAST.max((all - self.shown) / soon);
        self.speed += (wants - self.speed) * (1. - (-gone / EASES).exp());
        self.shown = (self.shown + self.speed.max(LEAST) * gone).min(all);
        self.shown < all
    }
}

/// Parts that follow one another, and how far the screen is in them.
#[derive(Default)]
pub(in crate::shell) struct Flow {
    pace: Pace,
    calm: bool,
    /// Where each part ends, in letters.
    ends: Vec<usize>,
}

impl Flow {
    /// The first `same` parts are what they were. After them come others, as
    /// long as they are said to be.
    pub fn set(&mut self, same: usize, long: impl Iterator<Item = usize>) {
        self.ends.truncate(same);
        let mut end = self.ends.last().copied().unwrap_or(0);
        self.ends.extend(long.map(|long| {
            end += long;
            end
        }));
    }

    /// Goes on writing. True while there is more to show.
    pub fn step(&mut self, now: Instant, over: bool, manner: Manner) -> bool {
        self.calm = manner == Manner::Calm;
        let all = self.ends.last().copied().unwrap_or(0);
        self.pace.step(now, all, over, manner)
    }

    /// So many parts are there in full, and so many letters of the next.
    pub fn at(&self) -> (usize, usize) {
        let shown = self.pace.shown as usize;
        let whole = self.ends.partition_point(|end| *end <= shown);
        let from = whole.checked_sub(1).map_or(0, |n| self.ends[n]);
        (whole, shown - from)
    }

    /// Goes on where this one is.
    pub fn goes_on(&mut self, from: &Telling) {
        self.pace = from.flow.pace;
        self.pace.shown = from.letters() as f32;
    }

    /// So many letters are on the screen.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub fn letters(&self) -> usize {
        self.pace.shown as usize
    }

    pub fn is_calm(&self) -> bool {
        self.calm
    }
}

/// One text on its way to the screen.
#[derive(Default)]
pub(in crate::shell) struct Telling {
    reading: Reading,
    flow: Flow,
}

/// What of a text is on the screen: these parts in full, and the one that is
/// being written.
pub(in crate::shell) struct Seen<'a> {
    pub whole: &'a [Arc<Section>],
    pub last: Option<Section>,
}

impl Seen<'_> {
    /// No more parts than so many letters fill, for a place that shows only
    /// the beginning.
    pub fn first(self, most: usize) -> Self {
        let mut long = 0;
        let fits = |part: &&Arc<Section>| {
            let fits = long < most;
            long += letters(part);
            fits
        };
        let whole = self.whole.iter().take_while(fits).count();
        let last = self.last.filter(|_| whole == self.whole.len());
        Self {
            whole: &self.whole[..whole],
            last,
        }
    }
}

impl Telling {
    /// The words as they are now. What stood there before stays as it is.
    pub fn take(&mut self, words: &str, over: bool) {
        let before = self.reading.parts().to_vec();
        self.reading.read(words, over);
        self.count(&before);
    }

    /// The words are others than before, not more of them.
    pub fn anew(&mut self) {
        self.reading = Reading::default();
        self.flow.ends.clear();
    }

    fn count(&mut self, before: &[Arc<Section>]) {
        let parts = self.reading.parts();
        let same = |(a, b): &(&Arc<Section>, &Arc<Section>)| Arc::ptr_eq(a, b);
        let kept = before.iter().zip(parts).take_while(same).count();
        let kept = kept.min(self.flow.ends.len());
        self.flow
            .set(kept, parts[kept..].iter().map(|p| letters(p)));
    }

    /// Goes on writing. True while there is more to show.
    pub fn step(&mut self, now: Instant, over: bool, manner: Manner) -> bool {
        self.flow.step(now, over, manner)
    }

    pub fn seen(&self) -> Seen<'_> {
        let parts = self.reading.parts();
        let (whole, into) = self.flow.at();
        let last = parts.get(whole);
        Seen {
            whole: &parts[..whole.min(parts.len())],
            last: last.and_then(|p| cut(p, into, self.flow.calm)),
        }
    }

    /// The words of it that are on the screen.
    pub fn told(&self) -> String {
        let seen = self.seen();
        let whole = seen.whole.iter().map(|part| plain(part));
        whole.chain(seen.last.as_ref().map(plain)).collect()
    }

    /// So many letters of it are on the screen.
    pub fn letters(&self) -> usize {
        let (whole, into) = self.flow.at();
        let parts = self.reading.parts();
        let before = parts.iter().take(whole).map(|part| letters(part));
        before.sum::<usize>() + if whole < parts.len() { into } else { 0 }
    }

    /// So many parts of it are on the screen.
    pub fn long(&self) -> usize {
        let seen = self.seen();
        seen.whole.len() + usize::from(seen.last.is_some())
    }
}

fn many(words: &Words) -> usize {
    let one = |span: &Span| match span {
        Span::Plain(s) | Span::Strong(s) | Span::Soft(s) | Span::Code(s) => s.chars().count(),
        Span::Link { words, .. } => words.chars().count(),
        _ => 0,
    };
    words.iter().map(one).sum()
}

fn row_letters(row: &Row) -> usize {
    row.cells.iter().map(many).sum()
}

/// How many letters a part is long.
pub(in crate::shell) fn letters(part: &Section) -> usize {
    let long = match part {
        Section::Title { text } | Section::Heading { text } => text.chars().count(),
        Section::Quote { text, .. } | Section::Code { text, .. } => text.chars().count(),
        Section::Text { words } | Section::Turned { words } => many(words),
        Section::List { items, .. } => items.iter().map(many).sum(),
        Section::Grid { columns, rows, .. } => {
            let heads: usize = columns.iter().map(|c| c.chars().count()).sum();
            heads + rows.iter().map(row_letters).sum::<usize>()
        }
        _ => WHOLE,
    };
    long.max(1)
}

/// The words of a text and nothing else.
pub(in crate::shell) fn plain(part: &Section) -> String {
    let one = |span: &Span| match span {
        Span::Plain(s) | Span::Strong(s) | Span::Soft(s) | Span::Code(s) => s.clone(),
        Span::Link { words, .. } => words.clone(),
        _ => String::new(),
    };
    match part {
        Section::Text { words } | Section::Turned { words } => words.iter().map(one).collect(),
        Section::Title { text } | Section::Heading { text } => text.clone(),
        _ => String::new(),
    }
}

/// The first `n` letters of a part, back to where a word, a sentence or a
/// line ends. None where not even that much is there.
pub(in crate::shell) fn cut(part: &Section, n: usize, calm: bool) -> Option<Section> {
    let ends = |text: &str| -> usize {
        let upto = text.char_indices().nth(n).map_or(text.len(), |(at, _)| at);
        word_end(text, upto, calm)
    };
    match part {
        Section::Text { words } => {
            let words = cut_words(words, n, calm);
            (!words.is_empty()).then_some(Section::Text { words })
        }
        Section::Turned { words } => {
            let words = cut_words(words, n, calm);
            (!words.is_empty()).then_some(Section::Turned { words })
        }
        Section::List { style, items } => {
            let mut left = n;
            let mut shown = Vec::new();
            for item in items {
                let long = many(item);
                if long > left {
                    let words = cut_words(item, left, calm);
                    shown.extend((!words.is_empty()).then_some(words));
                    break;
                }
                shown.push(item.clone());
                left -= long;
            }
            (!shown.is_empty()).then_some(Section::List {
                style: *style,
                items: shown,
            })
        }
        Section::Quote { text, source } => {
            let end = ends(text);
            (end > 0).then(|| Section::Quote {
                text: text[..end].to_owned(),
                source: *source,
            })
        }
        Section::Code { language, text } => {
            let upto = text.char_indices().nth(n).map_or(text.len(), |(at, _)| at);
            let end = text[..upto].rfind('\n')?;
            Some(Section::Code {
                language: language.clone(),
                text: text[..end].to_owned(),
            })
        }
        Section::Grid {
            columns,
            rows,
            pick,
            heads,
            told,
            named,
            measures,
        } => {
            let heads_long: usize = columns.iter().map(|c| c.chars().count()).sum();
            let mut left = n.checked_sub(heads_long)?;
            let fits = |row: &&Row| {
                let long = row_letters(row);
                let fits = long <= left;
                left = left.saturating_sub(long);
                fits
            };
            Some(Section::Grid {
                columns: columns.clone(),
                rows: rows.iter().take_while(fits).cloned().collect(),
                pick: *pick,
                heads: heads.clone(),
                told: told.clone(),
                named: *named,
                measures: measures.clone(),
            })
        }
        Section::Title { text } | Section::Heading { text } => {
            let text = text[..ends(text)].to_owned();
            let title = matches!(part, Section::Title { .. });
            (!text.is_empty()).then_some(match title {
                true => Section::Title { text },
                false => Section::Heading { text },
            })
        }
        // A picture is there or it is not.
        _ => None,
    }
}

/// Where the last word ends before `upto`, or the last sentence.
fn word_end(text: &str, upto: usize, calm: bool) -> usize {
    if upto >= text.len() {
        return text.len();
    }
    let head = &text[..upto];
    if !calm {
        // The word goes on right behind it.
        let next = text[upto..].chars().next().is_some_and(char::is_whitespace);
        return match next {
            true => upto,
            false => head.rfind(char::is_whitespace).unwrap_or(0),
        };
    }
    let ends = [". ", "! ", "? ", ": ", "\n"];
    let at = ends
        .iter()
        .filter_map(|end| head.rfind(end).map(|n| n + 1))
        .max();
    at.unwrap_or(0)
}

fn cut_words(words: &Words, n: usize, calm: bool) -> Words {
    let mut left = n;
    let mut out = Words::default();
    for span in words {
        let text = match span {
            Span::Plain(s) | Span::Strong(s) | Span::Soft(s) | Span::Code(s) => s,
            Span::Link { words, .. } => words,
            _ => {
                out.push(span.clone());
                continue;
            }
        };
        let long = text.chars().count();
        if long <= left {
            out.push(span.clone());
            left -= long;
            continue;
        }
        let upto = text.char_indices().nth(left).map_or(0, |(at, _)| at);
        let end = word_end(text, upto, calm);
        if end > 0 {
            let text = text[..end].to_owned();
            out.push(match span {
                Span::Strong(_) => Span::Strong(text),
                Span::Soft(_) => Span::Soft(text),
                // A name of code or a link is there as a whole.
                Span::Code(_) | Span::Link { .. } => break,
                _ => Span::Plain(text),
            });
        }
        break;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const TEXT: &str = "The page holds seats for **ten minutes** and says so.\n\n- one\n- two of them\n\n```sh\nls -la\npwd\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n";

    fn said(telling: &Telling) -> String {
        let seen = telling.seen();
        format!("{:?}{:?}", seen.whole, seen.last)
    }

    fn frame() -> Duration {
        Duration::from_secs(1) / 60
    }

    #[test]
    fn words_come_whole_and_all_of_them_come() {
        let mut telling = Telling::default();
        let begins = Instant::now();
        let words: Vec<&str> = TEXT.split_inclusive(' ').collect();
        let mut text = String::new();
        let mut before = 0;
        for (n, word) in words.iter().enumerate() {
            text.push_str(word);
            telling.take(&text, false);
            telling.step(begins + frame() * n as u32, false, Manner::Words);
            let shown = said(&telling);
            assert!(!shown.contains("minut\""), "half a word in {shown}");
            assert!(telling.long() >= before);
            before = telling.long();
        }
        telling.take(&text, true);
        let from = begins + frame() * words.len() as u32;
        let mut frames = 0;
        while telling.step(from + frame() * frames, true, Manner::Words) {
            frames += 1;
            assert!(frames < 120, "the end does not come");
        }
        let seen = telling.seen();
        assert!(seen.last.is_none());
        let mut all = Reading::default();
        assert_eq!(
            format!("{:?}", seen.whole),
            format!("{:?}", all.read(TEXT, true))
        );
    }

    #[test]
    fn a_lump_does_not_show_as_one() {
        let mut telling = Telling::default();
        let now = Instant::now();
        let text = "word ".repeat(120);
        telling.take(&text, false);
        telling.step(now, false, Manner::Words);
        let mut most = 0.;
        let mut speeds = vec![];
        for n in 1..60 {
            let before = telling.flow.pace.shown;
            telling.step(now + frame() / 2 * n, false, Manner::Words);
            let step = telling.flow.pace.shown - before;
            speeds.push(step);
            most = step.max(most);
        }
        // Never a jump: from one frame to the next it is about the same.
        assert!(speeds.windows(2).all(|s| (s[1] - s[0]).abs() < most / 8.));
        assert!(most < 12., "{most} letters in one frame");
    }

    #[test]
    fn code_and_tables_come_by_the_line() {
        let code = Section::Code {
            language: "sh".into(),
            text: "ls -la\npwd".into(),
        };
        assert!(cut(&code, 4, false).is_none());
        assert!(
            matches!(cut(&code, 8, false), Some(Section::Code { text, .. }) if text == "ls -la")
        );
        let calm = Section::Text {
            words: vec![Span::Plain("It is done. Then more comes".into())],
        };
        assert!(
            matches!(cut(&calm, 20, true), Some(Section::Text { words }) if words == vec![Span::Plain("It is done.".into())])
        );
    }
}
