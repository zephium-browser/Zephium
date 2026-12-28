//! A small question: the one value as large as it can be said, with the
//! words it belongs to, or the sentence that is all there is to say. Under it
//! one line to go on from, and nothing else.

use zephium_host::cards::runs::{spoken, Span};
use zephium_ui::parts::answer::under;
use zephium_ui::parts::Typed as _;

use super::super::world::Twofold;
use super::*;

/// How wide it stands, and in how many letters it is still said large.
pub(in crate::shell::answer) const NARROW: f32 = 760.;
const AT_ONCE: usize = 160;
const ROW: f32 = 32.;
/// Between figures that stand beside each other.
const BESIDE: f32 = 40.;

/// The value itself.
fn large(both: bool) -> Step {
    let grown = if both { 1.7 } else { 1.2 };
    Step {
        size: text::display().size * grown,
        line: text::display().line * grown,
        ..text::display()
    }
}

fn sentence(letters: usize, both: bool) -> Step {
    let grown = if letters <= AT_ONCE && both { 1.27 } else { 1. };
    Step {
        size: text::heading().size * grown,
        line: text::heading().line * grown * 1.06,
        weight: text::label().weight,
    }
}

/// A value and the words around it.
struct Told {
    large: SharedString,
    beside: String,
    below: String,
}

impl Told {
    fn of(pair: &Twofold) -> Self {
        let clocks = pair.to.clock.is_some();
        let short = |at: &SharedString| match at.strip_prefix('0') {
            Some(rest) if clocks && !rest.starts_with(':') => rest.to_owned().into(),
            _ => at.clone(),
        };
        let day = |note: &SharedString| note.split(',').next().unwrap_or_default().to_owned();
        let (from, to) = (&pair.from, &pair.to);
        if !clocks {
            return Self {
                large: to.large.clone(),
                beside: to.name.to_string(),
                below: format!("{} {}", from.large, from.name).trim().to_owned(),
            };
        }
        let other = from.note != to.note;
        let on = |note: &SharedString| match other {
            true => format!(" on {}", day(note)),
            false => String::new(),
        };
        Self {
            large: short(&to.large),
            beside: format!("{} in {}", on(&to.note), to.name).trim().to_owned(),
            below: format!(
                "when it is {}{} in {}",
                short(&from.large),
                on(&from.note),
                from.name
            ),
        }
    }
}

impl AnswerLayer {
    /// The value, and what it belongs to.
    pub(super) fn fact(
        &mut self,
        id: u16,
        layout: &Layout,
        on: On,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (s, ink) = (on.sight.scale, on.sight.look.ink);
        let block = on.doc.blocks.iter().find(|b| b.id == id)?;
        let mut others = None;
        let mut again = false;
        let (told, sources) = match &block.part {
            Part::Pair(pair) => {
                let words: Vec<String> = layout.words.iter().map(|w| spoken(w)).collect();
                again = pair.repeats(&words.join(" "));
                (Told::of(pair), pair.source.into_iter().collect())
            }
            Part::Figures { items } => {
                let (name, value, _) = items.first()?;
                let more = items.iter().skip(1).map(|(name, value, _)| {
                    let value = on
                        .trace
                        .words(value.clone(), text::title(), 1, ink.primary, s);
                    let name = on
                        .trace
                        .words(name.clone(), text::small(), 2, ink.tertiary, s);
                    div().flex().flex_col().child(value.figures()).child(name)
                });
                if items.len() > 1 {
                    let row = div().flex().flex_wrap().gap(s.at(BESIDE)).children(more);
                    others = Some(row);
                }
                let sources: Vec<Cite> = items.iter().filter_map(|i| i.2).collect();
                let told = Told {
                    large: value.clone(),
                    beside: name.to_string(),
                    below: String::new(),
                };
                (told, sources)
            }
            _ => return None,
        };
        let step = large(on.both());
        let beside = Step {
            weight: text::label().weight,
            ..text::heading()
        };
        let value = on.trace.words(told.large, step, 1, ink.primary, s);
        let level = under(step) - under(beside);
        let beside = on.trace.words(told.beside, beside, 2, ink.secondary, s);
        let fact = div()
            .flex()
            .flex_wrap()
            .items_end()
            .gap_x(s.of(space::s16()))
            .child(value.flex_none())
            .child(beside.pb(s.at(level)));
        let below = (!told.below.is_empty())
            .then(|| on.trace.words(told.below, text::lead(), 2, ink.tertiary, s));
        let fact = self.coming("head", fact, on.sight);
        let words = if again {
            None
        } else {
            self.told(layout, on, cx)
        };
        let from =
            (!sources.is_empty()).then(|| self.origins(on.doc, &sources, (on.sight, on.trace)));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(s.of(space::s8()))
                .children(
                    layout
                        .head
                        .clone()
                        .map(|head| on.trace.words(head, text::lead(), 3, ink.secondary, s)),
                )
                .child(fact)
                .children(below)
                .children(others.map(|others| others.pt(s.of(space::s8()))))
                .children(words)
                .children(from)
                .into_any_element(),
        )
    }

    /// The sentence that answers it.
    pub(super) fn sentence(
        &mut self,
        words: &[Words],
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, ink) = (on.sight.scale, on.sight.look.ink);
        let long = words.iter().map(|w| spoken(w).chars().count()).sum();
        let step = sentence(long, on.both());
        // Where a few words are the answer, they stand out from the rest.
        let strong = |w: &Words| {
            let span = |s: &Span| matches!(s, Span::Strong(_));
            w.iter().any(span) && !w.iter().all(|s| span(s) || s.page().is_some())
        };
        let ink = match words.iter().any(strong) {
            true => ink.secondary,
            false => ink.primary,
        };
        let said = words.iter().enumerate().map(|(i, words)| Prose {
            id: format!("told-{i}").into(),
            runs: self.runs(on.doc, words, on.sight),
            step,
            ink,
            lines: None,
            trace: on.trace.clone(),
            open: self.follows(cx),
            scale: s,
        });
        let said: Vec<_> = said.collect();
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .children(said)
            .into_any_element()
    }

    /// The one line under it: what it is doing still, or the way on.
    pub(super) fn small_foot(
        &mut self,
        on: On,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, doc) = (on.sight.scale, on.doc);
        let state = self.question.as_ref().and_then(|q| self.state(q, on.sight));
        let line = match (window, self.followed.clone(), &doc.next, state) {
            (_, Some(words), ..) => {
                let words = self.went_on(words, false, on, cx);
                let high = self.own_high(on, on.width, (false, false), cx);
                return self.glide(foot::own_key(), on.width, high, words, on.sight);
            }
            (None, ..) => return div().into_any_element(),
            (_, _, _, Some(state)) => div().flex_1().child(state),
            (_, _, Some(step), None) => self.doing(step.clone(), on),
            (Some(window), ..) => {
                let (field, acts) = self.asking(doc, on.sight, window, cx);
                let card = doc.card;
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(s.of(space::s8()))
                    .cursor_text()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.focus_further(card, window, cx);
                        }),
                    )
                    .child(self.face(crate::shell::creature::State::Rests, on))
                    .child(field)
                    .children(self.how(on, cx))
                    .child(div().flex().children(acts))
            }
        };
        let part = self.came("own");
        let line = div().flex().items_center().h_full().child(line);
        let line = self.glide(foot::own_key(), on.width, ROW, line.opacity(part), on.sight);
        let way = self.way_open(on, cx);
        // Its sign stands over the first letter, as the words do.
        div()
            .ml(-s.of(space::s6()))
            .child(line)
            .children(way)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_ui::parts::answer::Reading;

    fn clock(at: (u8, u8), large: &str, name: &str, note: &str) -> Reading {
        Reading {
            clock: Some(at),
            large: large.to_owned().into(),
            name: name.to_owned().into(),
            note: note.to_owned().into(),
        }
    }

    #[test]
    fn a_time_says_the_day_only_where_it_is_another() {
        let mut pair = Twofold {
            name: "".into(),
            price: "".into(),
            from: clock((16, 0), "16:00", "Los Angeles", "Saturday, 19 December"),
            to: clock((1, 0), "01:00", "Warsaw", "Sunday, 20 December"),
            about: "".into(),
            sign: None,
            alike: false,
            source: None,
        };
        let told = Told::of(&pair);
        assert_eq!(told.large, "1:00");
        assert_eq!(told.beside, "on Sunday in Warsaw");
        assert_eq!(told.below, "when it is 16:00 on Saturday in Los Angeles");
        pair.from = clock((0, 5), "00:05", "London", "Sunday, 20 December");
        let told = Told::of(&pair);
        assert_eq!((told.beside, told.below).0, "in Warsaw");
        assert_eq!(Told::of(&pair).below, "when it is 0:05 in London");
    }
}
