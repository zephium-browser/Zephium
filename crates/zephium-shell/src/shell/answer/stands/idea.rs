//! An idea: how it hangs together, drawn as large as there is room, and under
//! it how it goes, one step beside the other.

use zephium_host::cards::runs::Span;
use zephium_ui::parts::Typed as _;

use super::*;

/// So many steps stand in a row.
const ACROSS: usize = 4;

/// The name a step begins with, and what is said of it.
fn parted(words: &[Span]) -> (Option<String>, Words) {
    let Some((Span::Strong(name), rest)) = words.split_first() else {
        return (None, words.to_vec());
    };
    let mut rest = rest.to_vec();
    if let Some(Span::Plain(first)) = rest.first_mut() {
        *first = first
            .trim_start_matches([':', '.', ',', '-', '–', '—', ' '])
            .to_owned();
        let mut letters = first.chars();
        if let Some(c) = letters.next() {
            *first = c.to_uppercase().chain(letters).collect();
        }
    }
    let name = name.trim_end_matches([':', '.']).to_owned();
    (Some(name), rest)
}

impl AnswerLayer {
    pub(super) fn idea(&mut self, layout: &Layout, on: On, cx: &mut Context<Self>) -> AnyElement {
        let Stands::Idea {
            drawn,
            steps,
            further,
        } = &layout.stands
        else {
            return div().into_any_element();
        };
        let (s, look) = (on.sight.scale, on.sight.look);
        let block = on.doc.blocks.iter().find(|b| b.id == *drawn);
        let drawn = block
            .and_then(|block| self.said(on.doc, block, on.width, (on.sight, on.trace), true, cx));
        let drawn = drawn.map(|drawn| self.coming("drawn", drawn, on.sight));
        let across = match (on.both(), steps.len()) {
            (false, _) => 1,
            (true, n) if n <= ACROSS => n.max(1),
            (true, _) => ACROSS - 1,
        };
        let wide = ((on.width - APART * (across - 1) as f32) / across as f32).floor();
        let told: Vec<_> = steps
            .iter()
            .enumerate()
            .map(|(i, words)| {
                let (name, words) = parted(words);
                let words = Prose {
                    id: format!("step-{i}").into(),
                    runs: self.runs(on.doc, &words, on.sight),
                    step: text::reading(),
                    ink: look.ink.secondary,
                    lines: None,
                    trace: on.trace.clone(),
                    open: self.follows(cx),
                    scale: s,
                };
                let number =
                    look::words((i + 1).to_string(), text::small(), 1, look.ink.tertiary, s);
                let step = div()
                    .w(s.at(wide))
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s4()))
                    .child(number.figures())
                    .children(name.map(|name| {
                        let step = Step {
                            weight: text::title().weight,
                            ..text::lead()
                        };
                        on.trace.words(name, step, 2, look.ink.primary, s)
                    }))
                    .child(words);
                self.coming(("step", i), step, on.sight)
            })
            .collect();
        let steps =
            (!told.is_empty()).then(|| div().flex().flex_wrap().gap(s.at(APART)).children(told));
        let ways = (!further.is_empty()).then(|| self.ways(further, on, cx));
        div()
            .flex()
            .flex_col()
            .gap(s.at(APART))
            .children(drawn)
            .children(steps)
            .children(ways)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_with_a_name_is_told_under_it() {
        let words = [
            Span::Strong("It asks:".into()),
            Span::Plain(" who here could I be?".into()),
        ];
        let (name, said) = parted(&words);
        assert_eq!(name.as_deref(), Some("It asks"));
        assert_eq!(said, [Span::Plain("Who here could I be?".into())]);
        assert_eq!(parted(&said), (None, said.clone()));
    }
}
