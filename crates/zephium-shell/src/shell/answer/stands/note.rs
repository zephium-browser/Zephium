//! Words to keep: a script, a speech, an essay. They grow on the sheet a note
//! has, and once all of them are there the person's own note lies in the same
//! place, to go on writing in. What is seen meanwhile stands beside them.
use zephium_host::cards::runs::Chapter;
use zephium_ui::material::{edge_layer, Reach, Relief};
use zephium_ui::parts::answer::Scene;
use zephium_ui::tokens::{radius, Depth};

use super::super::hands::Where;
use super::*;

/// From here on what is seen stands beside the words, which take this much of
/// the width.
const BESIDE: f32 = 860.;
const WORDS: f32 = 0.6;
const IN: f32 = 24.;
/// A place for more of it than fits is read inside.
const MOST: f32 = 1600.;
/// What stands in one line of a wide place without words beside it.
const LEAST: f32 = 300.;

/// How wide the words are, with what is seen beside them or alone.
pub(super) fn wide(width: f32, scenes: bool) -> f32 {
    match scenes && width >= BESIDE {
        true => (width * WORDS).round(),
        false => width.min(LINE),
    }
}

/// How each line of a note is written, and what stands there of it.
fn line_of(line: &str) -> (Step, &str) {
    let step = crate::shell::note::note_step(line);
    let words = line.trim_start_matches('#');
    (
        step,
        if words.len() < line.len() {
            words.trim()
        } else {
            line
        },
    )
}

/// How high a note with these words is.
fn note_high(title: &str, text: &str, wide: f32, cx: &gpui::App) -> f32 {
    let title = Some(format!("# {title}")).filter(|_| !title.is_empty());
    let all = title.iter().map(String::as_str).chain(text.lines());
    let high: f32 = all
        .map(|line| {
            let (step, words) = line_of(line.trim());
            let (rows, line) = match words.is_empty() {
                true => (1, space::s4()),
                false => (lines(words, step, wide - IN * 2., 64, cx), step.line),
            };
            rows as f32 * f32::from(line) + f32::from(space::s4())
        })
        .sum();
    (high + IN * 2.).min(MOST).ceil()
}

/// Where a note stands that holds what an answer wrote.
pub(super) fn note_key() -> u64 {
    key("the-note")
}

impl AnswerLayer {
    /// The words, and beside them what is seen while they are said.
    pub(super) fn written_out(
        &mut self,
        (title, text, parts): (&str, &str, &[Chapter]),
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let beside = !parts.is_empty() && on.width >= BESIDE;
        let wide = wide(on.width, !parts.is_empty());
        let words = match &self.noted {
            // The note itself lies here, as high as what stands in it now.
            Some((_, now)) if on.free => {
                let high = match now {
                    Some(now) => note_high("", now, wide, cx),
                    None => note_high(title, text, wide, cx),
                };
                div()
                    .relative()
                    .h(s.at(high))
                    .child(self.stood(note_key(), on.sight))
                    .into_any_element()
            }
            _ => self.note((title, text), on, cx),
        };
        let words = div().flex_none().w(s.at(wide)).child(words);
        if parts.is_empty() {
            return words.into_any_element();
        }
        let width = match beside {
            true => on.width - wide - APART,
            false => on.width,
        };
        let seen = self.scenes(parts, on.wide(width), cx);
        let both = div().flex().gap(s.at(APART));
        match beside {
            true => both.items_start(),
            false => both.flex_col(),
        }
        .child(words)
        .child(seen)
        .into_any_element()
    }

    /// The words as they come, on a sheet like the one they will lie on.
    pub(in crate::shell::answer) fn note_in(
        &mut self,
        (title, text): (&str, &str),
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
        self.note((title, text), on, cx)
    }

    fn note(&mut self, (title, text): (&str, &str), on: On, cx: &mut Context<Self>) -> AnyElement {
        let (s, look) = (on.sight.scale, on.sight.look);
        let title = Some(format!("# {title}")).filter(|_| !title.is_empty());
        let all = title.iter().map(String::as_str).chain(text.lines());
        let all = all.map(str::trim).filter(|line| !line.is_empty());
        let open = self.follows(cx);
        let drawn = all.enumerate().map(|(i, line)| {
            let (step, words) = line_of(line);
            Prose {
                id: format!("note-{i}").into(),
                runs: vec![Run::Plain(words.to_owned().into())],
                step,
                ink: look.ink.primary,
                lines: None,
                trace: on.trace.clone(),
                open: open.clone(),
                scale: s,
            }
        });
        div()
            .relative()
            .rounded(s.of(radius::card()))
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Control))
            .flex()
            .flex_col()
            .gap(s.of(space::s8()))
            .p(s.at(IN))
            .children(drawn.collect::<Vec<_>>())
            .child(edge_layer(
                s.of(radius::card()),
                look.edge(Relief::Raised, Reach::Control),
            ))
            .into_any_element()
    }

    /// What is seen, part after part.
    fn scenes(&mut self, parts: &[Chapter], on: On, cx: &mut Context<Self>) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        let block = super::parts::block_of(parts, on);
        let across = ((on.width + APART) / (LEAST + APART)).floor().max(1.);
        let each = ((on.width - APART * (across - 1.)) / across).floor();
        let mut drawn = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            let source = on.doc.source(part.picture).cloned();
            if part.code.is_empty() && source.is_some() {
                self.large.push(part.picture);
            }
            let place = |what: &str, words: &str| Where {
                block: block.unwrap_or_default(),
                at: Spot::Cell {
                    of: part.name.clone(),
                    what: what.to_owned(),
                },
                words: words.to_owned(),
            };
            let title = Step {
                weight: text::title().weight,
                ..text::body()
            };
            let open = |what: &str, words: &str, (step, ink), cx: &mut Context<Self>| {
                let shown = (on.trace).words(words.to_owned(), step, 3, ink, s);
                match block {
                    Some(_) => {
                        self.open_to(on.doc, place(what, words), shown, (step, ink), on.sight, cx)
                    }
                    None => shown.into_any_element(),
                }
            };
            let name = open("name", &part.name, (title, look.ink.primary), cx);
            let seen = (!part.seen.is_empty())
                .then(|| open("seen", &part.seen, (text::small(), look.ink.secondary), cx));
            let scene = Scene {
                at: super::parts::starts(&part.at).to_owned().into(),
                name,
                code: part.code.clone().into(),
                still: match part.code.is_empty() {
                    true => self.page_look(source.as_ref(), cx),
                    false => zephium_ui::parts::found::Still::None,
                },
                seen,
                width: each,
                scale: s,
            };
            let scene = div().w(s.at(each)).child(scene);
            drawn.push(self.coming(("scene", i), scene, on.sight));
        }
        div()
            .flex_none()
            .w(s.at(on.width))
            .flex()
            .flex_wrap()
            .gap(s.at(APART))
            .children(drawn)
    }
}
