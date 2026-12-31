//! What an agent says in plain words, drawn as those of an answer are.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{div, AnyElement, IntoElement, ParentElement, SharedString, Styled};
use zephium_host::cards::runs::{spoken, Section, Span, Style};
use zephium_ui::parts::answer::{
    self as look, Grid, GridCell, Hears, Lines, Mark, Prose, Quote, Run, Scale, Snippet, Trace,
};
use zephium_ui::tokens::{radius, space, text, Look, Step};

use super::pace::Seen;

/// What words are set with.
pub(in crate::shell) struct Page {
    pub scale: Scale,
    pub look: Look,
    pub trace: Trace,
    pub open: Hears<SharedString>,
}

fn runs(words: &[Span]) -> Vec<Run> {
    let run = |span: &Span| {
        Some(match span {
            Span::Plain(s) => Run::Plain(s.clone().into()),
            Span::Strong(s) => Run::Strong(s.clone().into()),
            Span::Soft(s) => Run::Soft(s.clone().into()),
            Span::Code(s) => Run::Code(s.clone().into()),
            Span::Link { words, url } => Run::Link(words.clone().into(), url.clone().into()),
            Span::Cite(_) | Span::Says { .. } => return None,
        })
    };
    words.iter().filter_map(run).collect()
}

/// The room between two parts of one message.
fn between(before: &Section, after: &Section) -> gpui::Pixels {
    match (before, after) {
        (Section::Heading { .. }, _) => space::s6(),
        (_, Section::Heading { .. }) => space::s24(),
        _ => space::s12(),
    }
}

fn place(id: u64, n: usize) -> u16 {
    (id as u16) << 6 | (n as u16 & 63)
}

impl Page {
    /// What of a message is there, the first words of it in `first`.
    pub fn message(&self, id: u64, seen: &Seen, first: Step) -> gpui::Div {
        let s = self.scale;
        let mut before: Option<&Section> = None;
        let mut page = div().flex().flex_col().min_w_0();
        let parts = seen.whole.iter().map(|p| &**p).chain(&seen.last);
        for (i, section) in parts.enumerate() {
            let step = if i == 0 { first } else { text::reading() };
            let Some(drawn) = self.section(place(id, i), section, step) else {
                continue;
            };
            let gap = before.map_or(gpui::px(0.), |b| between(b, section));
            page = page.child(div().min_w_0().pt(s.of(gap)).child(drawn));
            before = Some(section);
        }
        page
    }

    /// The `n`th part of a message alone. The first words are shown as
    /// `first` makes them.
    pub fn part(
        &self,
        id: u64,
        n: usize,
        seen: &Seen,
        first: impl Fn(&Section) -> Section,
    ) -> Option<AnyElement> {
        let all = |n: usize| match seen.whole.get(n) {
            Some(part) => Some(&**part),
            None => seen.last.as_ref().filter(|_| n == seen.whole.len()),
        };
        let part = all(n)?;
        let before = n.checked_sub(1).and_then(all);
        let gap = before.map_or(gpui::px(0.), |b| between(b, part));
        let text = |s: &Section| matches!(s, Section::Text { .. });
        let own = (text(part) && !(0..n).filter_map(all).any(text)).then(|| first(part));
        let part = own.as_ref().unwrap_or(part);
        let drawn = self.section(place(id, n), part, text::reading())?;
        let drawn = div().min_w_0().pt(self.scale.of(gap)).child(drawn);
        Some(drawn.into_any_element())
    }

    /// One part by itself.
    pub fn said(&self, section: &Section) -> Option<AnyElement> {
        self.section(0, section, text::reading())
    }

    fn prose(&self, id: u16, runs: Vec<Run>, step: Step) -> Prose {
        Prose {
            id: format!("said-{id}").into(),
            runs,
            step,
            ink: self.look.ink.primary,
            lines: None,
            trace: self.trace.clone(),
            open: self.open.clone(),
            scale: self.scale,
        }
    }

    fn section(&self, id: u16, section: &Section, step: Step) -> Option<AnyElement> {
        let (look, s) = (&self.look, self.scale);
        Some(match section {
            Section::Title { text: words } | Section::Heading { text: words } => {
                look::words(words.clone(), text::title(), 3, look.ink.primary, s).into_any_element()
            }
            Section::Text { words } => self.prose(id, runs(words), step).into_any_element(),
            Section::List { style, items } => gpui::div()
                .pl(s.at(4.))
                .child(Lines {
                    items: items
                        .iter()
                        .enumerate()
                        .map(|(n, words)| {
                            Prose {
                                id: format!("said-{id}-{n}").into(),
                                runs: runs(words),
                                step: text::reading(),
                                ink: look.ink.primary,
                                lines: None,
                                trace: self.trace.clone(),
                                open: self.open.clone(),
                                scale: s,
                            }
                            .into_any_element()
                        })
                        .collect(),
                    boxes: Vec::new(),
                    mark: match style {
                        Style::Steps => Mark::Step,
                        _ => Mark::Point,
                    },
                    scale: s,
                })
                .into_any_element(),
            Section::Code { language, text } => Snippet {
                id,
                language: language.clone().into(),
                words: text.clone().into(),
                wraps: true,
                scale: s,
            }
            .into_any_element(),
            Section::Quote { text, .. } => Quote {
                words: text.clone().into(),
                trace: self.trace.clone(),
                scale: s,
            }
            .into_any_element(),
            Section::Grid { columns, rows, .. } => Grid {
                id,
                heads: columns.iter().map(|c| c.clone().into()).collect(),
                pictures: vec![],
                rows: rows
                    .iter()
                    .map(|row| {
                        let mut cells = row.cells.iter().map(|c| spoken(c));
                        let name = cells.next().unwrap_or_default();
                        let cell = |words: String| GridCell {
                            words: words.into(),
                            ..Default::default()
                        };
                        (name.into(), cells.map(cell).collect())
                    })
                    .collect(),
                sums: vec![],
                pick: None,
                from: None,
                trace: self.trace.clone(),
                scale: s,
            }
            .into_any_element(),
            _ => return None,
        })
    }

    /// What the person asked, a step back from what came of it.
    pub fn asked(&self, words: &str, lines: usize) -> gpui::Div {
        let words = words.trim().replace('\n', " ");
        look::words(
            words,
            text::body(),
            lines,
            self.look.ink.tertiary,
            self.scale,
        )
    }
}

/// What the person said, on a ground of its own: it is theirs, and what is
/// answered stands free. `about` is what it was said beside.
pub(in crate::shell) fn yours(
    words: impl IntoElement,
    about: Option<SharedString>,
    look: &Look,
) -> gpui::Div {
    let about =
        about.map(|about| look::words(about, text::small(), 1, look.ink.tertiary, Scale(1.)));
    div()
        .flex()
        .flex_none()
        .flex_col()
        .max_w_full()
        .gap(space::s2())
        .px(space::s12())
        .py(space::s8())
        .rounded(radius::card())
        .bg(look.fill.quiet)
        .children(about)
        .child(words)
}

/// Nothing to point at: what an agent says names no sources.
pub(in crate::shell) fn traceless() -> Trace {
    Trace {
        lit: None,
        over: Rc::new(|_, _, _| {}),
        open: Rc::new(|_, _, _| {}),
        marks: Default::default(),
        marking: Rc::new(|_| {}),
    }
}

/// The lower end of something that goes on, where it is cut.
pub(in crate::shell) fn fading(high: gpui::Pixels, look: &Look, up: bool) -> impl IntoElement {
    let ground = look.tone.well;
    let (from, to) = (ground.opacity(0.), ground);
    div()
        .absolute()
        .left_0()
        .right_0()
        .when(up, |el| el.top_0())
        .when(!up, |el| el.bottom_0())
        .h(high)
        .bg(gpui::linear_gradient(
            if up { 0. } else { 180. },
            gpui::linear_color_stop(from, 0.),
            gpui::linear_color_stop(to, 1.),
        ))
}
