//! Parts that follow one another, each a sheet of its own in the order they
//! come: the scenes of a script, the sections of a talk, the steps of a
//! lesson. All of it can be written over where it stands.
use zephium_host::cards::runs::{Chapter, Section};
use zephium_ui::parts::answer::{Leaf, Offered, Shown};
use zephium_ui::tokens::radius;

use super::super::hands::Where;
use super::super::run::Now;
use super::choice::One;
use super::*;

/// The least a part takes, and the air between two of them.
const LEAST: f32 = 190.;
const GAP: f32 = 12.;
/// How much wider the first is than the others, where it is seen.
const OPENS: f32 = 1.7;
/// How high the place of the one that is written next is, at least.
const NEXT: f32 = 160.;

/// From here on two stand side by side where each has its picture beside it.
const PAIRED: f32 = 1040.;
/// Longer words show how they begin, and all of them where they are written.
const LINES: usize = 7;

fn most(width: f32) -> usize {
    (((width + GAP) / (LEAST + GAP)) as usize).clamp(1, 5)
}

/// How many stand in each row, so that no row is left with a single one.
fn rows(count: usize, width: f32) -> usize {
    let lines = count.div_ceil(most(width)).max(1);
    count.div_ceil(lines)
}

/// When one begins. How long it runs is told by the next.
fn starts(at: &str) -> &str {
    let clock = |c: char| c.is_ascii_digit() || c == ':';
    match at.split_once(['-', '–', '—']) {
        Some((from, to)) if [from, to].iter().all(|t| t.trim().chars().all(clock)) => from.trim(),
        _ => at,
    }
}

/// Where they are written.
pub(super) fn block_of(parts: &[Chapter], on: On) -> Option<u16> {
    let own = |b: &&Block| match &b.part {
        Part::Written(Section::Parts { parts: own }) => own == parts,
        _ => false,
    };
    on.doc.blocks.iter().find(own).map(|b| b.id)
}

impl AnswerLayer {
    pub(super) fn parts(
        &mut self,
        parts: &[Chapter],
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let block = block_of(parts, on);
        let s = on.sight.scale;
        let looks: Vec<_> = parts
            .iter()
            .map(|part| {
                let source = on.doc.source(part.picture).cloned();
                self.page_look(source.as_ref(), cx)
            })
            .collect();
        let pictured = looks.iter().any(|look| !look.is_none());
        // While more are written, each keeps the place it came to.
        let writing = self
            .now
            .as_ref()
            .is_some_and(|(_, now)| matches!(now, Now::Starting | Now::Working(_)))
            && on.doc.blocks.last().map(|b| b.id) == block;
        // A script says what is heard and what is seen, side by side.
        let paired = parts.iter().any(|part| !part.seen.is_empty());
        let seen = pictured || paired;
        // One made of words alone is read from top to bottom.
        let across = match writing {
            _ if paired => 1 + usize::from(pictured && on.width >= PAIRED && parts.len() > 1),
            true => most(on.width),
            false => rows(parts.len(), on.width),
        };
        let free = on.width - GAP * (across as f32 - 1.);
        let room = (free / (across as f32 + OPENS - 1.)).floor() + GAP >= LEAST;
        let opens = !paired
            && across > 2
            && room
            && parts.len() <= across
            && looks.first().is_some_and(|look| !look.is_none());
        let shares = across as f32 + if opens { OPENS - 1. } else { 0. };
        let each = (free / shares).floor();
        let mut lines: Vec<Vec<AnyElement>> = vec![];
        for (i, (part, look)) in parts.iter().zip(looks).enumerate() {
            let width = match opens && i == 0 {
                true => (each * OPENS).floor(),
                false => each,
            };
            let shown = seen.then(|| match look {
                look if !look.is_none() => Shown::Still(look),
                _ if !part.yours.is_empty() => Shown::Yours,
                _ => Shown::Number(i + 1),
            });
            let shown = shown.map(|shown| (shown, paired));
            let leaf = self.chapter(i, part, shown, block, on.wide(width), cx);
            if i % across == 0 {
                lines.push(vec![]);
            }
            let leaf = div().flex_none().w(s.at(width)).child(leaf);
            if let Some(line) = lines.last_mut() {
                line.push(leaf.into_any_element());
            }
        }
        if writing && !parts.len().is_multiple_of(across) {
            let next = div()
                .flex_none()
                .w(s.at(each))
                .min_h(s.at(NEXT))
                .rounded(s.of(radius::card()))
                .bg(on.sight.look.fill.quiet);
            if let Some(line) = lines.last_mut() {
                line.push(next.into_any_element());
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(s.at(GAP))
            .children(
                lines
                    .into_iter()
                    .map(|line| div().flex().items_stretch().gap(s.at(GAP)).children(line)),
            )
            .into_any_element()
    }

    /// The same where it is one part of a page.
    pub(in crate::shell::answer) fn parts_in(
        &mut self,
        parts: &[Chapter],
        doc: &AnswerView,
        width: f32,
        (sight, trace): (&Sight, &Trace),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = On {
            doc,
            sight,
            trace,
            width,
            free: self.free,
        };
        self.parts(parts, on, cx)
    }

    fn chapter(
        &mut self,
        i: usize,
        part: &Chapter,
        shown: Option<(Shown, bool)>,
        block: Option<u16>,
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (on.sight.scale, on.sight.look);
        let place = |what: &str, words: String| Where {
            block: block.unwrap_or_default(),
            at: Spot::Cell {
                of: part.name.clone(),
                what: what.to_owned(),
            },
            words,
        };
        let title = Step {
            weight: text::title().weight,
            ..text::reading()
        };
        let named = (on.trace).words(part.name.clone(), title, 2, look.ink.primary, s);
        let step = text::body();
        let said = spoken(&part.words);
        let empty = said.is_empty();
        // What is read aloud is the work itself, so it stands in full ink.
        let aloud = match shown {
            Some((_, true)) => look.ink.primary,
            _ => look.ink.secondary,
        };
        let ink = if empty { look.ink.tertiary } else { aloud };
        let runs = match empty {
            // What only they can say has its place, and says what belongs there.
            true => vec![Run::Plain(match part.yours.is_empty() {
                true => "Nothing here yet".into(),
                false => capital_of(&part.yours),
            })],
            false => self.runs(on.doc, &part.words, on.sight),
        };
        let drawn = Prose {
            id: format!("part-{i}").into(),
            runs,
            step,
            ink,
            // What is read aloud is never cut.
            lines: (!matches!(shown, Some((_, true)))).then_some(LINES),
            trace: on.trace.clone(),
            open: self.follows(cx),
            scale: s,
        };
        let (name, words) = match block {
            Some(_) => {
                let to = place("name", part.name.clone());
                let name = self.open_to(on.doc, to, named, (title, look.ink.primary), on.sight, cx);
                let to = place("words", said.clone());
                let ink = (step, aloud);
                (name, self.open_to(on.doc, to, drawn, ink, on.sight, cx))
            }
            None => (named.into_any_element(), drawn.into_any_element()),
        };
        let (shown, paired) = shown.unzip();
        let pictured = matches!(shown, Some(Shown::Still(_)));
        let seen = (paired == Some(true)).then(|| {
            let (step, ink) = match pictured {
                true => (text::small(), look.ink.tertiary),
                false => (text::body(), look.ink.secondary),
            };
            let ink = match part.seen.is_empty() {
                true => look.ink.tertiary,
                false => ink,
            };
            let words = match part.seen.is_empty() {
                true if pictured => SharedString::default(),
                true => "Nothing to see yet".into(),
                false => capital_of(&part.seen),
            };
            let words = (on.trace).words(words, step, if pictured { 2 } else { 5 }, ink, s);
            match block {
                Some(_) => {
                    let to = place("seen", part.seen.clone());
                    self.open_to(on.doc, to, words, (step, look.ink.secondary), on.sight, cx)
                }
                None => words.into_any_element(),
            }
        });
        // Words that stand there already leave room for what is theirs.
        let own = (!empty && !part.yours.is_empty()).then(|| {
            let step = text::body();
            let own = capital_of(&part.yours);
            let words = (on.trace).words(own, step, 3, look.ink.tertiary, s);
            match block {
                Some(_) => {
                    let to = place("yours", part.yours.clone());
                    self.open_to(on.doc, to, words, (step, look.ink.secondary), on.sight, cx)
                }
                None => words.into_any_element(),
            }
        });
        let leaf = Leaf {
            shown,
            seen,
            own,
            at: starts(&part.at).to_owned().into(),
            name,
            said: words,
            width: on.width,
            scale: s,
        };
        let one = One {
            is: Offered {
                name: part.name.clone().into(),
                ..Default::default()
            },
            told: vec![],
            page: Some(part.picture).filter(|n| *n > 0),
            url: String::new(),
            kept: format!("{} {}\n{said}", part.at, part.name)
                .trim()
                .to_owned(),
        };
        let leaf = self.thing(i, &one, leaf.into_any_element(), on, cx);
        self.coming(("part", i), leaf, on.sight)
            .size_full()
            .into_any_element()
    }
}

fn capital_of(words: &str) -> SharedString {
    super::super::parts::capital(words).into()
}

#[cfg(test)]
mod tests {
    use super::rows;

    #[test]
    fn parts_stand_in_even_rows() {
        assert_eq!(rows(5, 1108.), 5);
        assert_eq!(rows(6, 1108.), 3);
        assert_eq!(rows(7, 1108.), 4);
        assert_eq!(rows(4, 660.), 2);
        assert_eq!(rows(3, 340.), 1);
    }
}
