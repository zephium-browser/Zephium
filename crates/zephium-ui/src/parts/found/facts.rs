//! What is known of a thing in single values, and the page that says each.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{lines, say, site_mark, width, Scale, Whose};
use crate::parts::answer::Trace;
use crate::parts::{Tooltip, Typed as _};
use crate::tokens::{line, radius, text, ActiveLook, Look};

/// The page that says something, and where it lies.
#[derive(Clone)]
pub struct Source {
    pub whose: Whose,
    pub url: SharedString,
    /// Its own words for it, where they are known.
    pub says: SharedString,
}

#[derive(Clone, Default)]
pub struct Fact {
    pub name: SharedString,
    pub value: SharedString,
    /// Its mark stands at the value and leads there.
    pub page: Option<Source>,
}

/// What opens a page by its address.
pub type Opens = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// What is known of a thing: side by side with a label over each value, or
/// as rows that keep step with the prose beside them.
#[derive(Clone, IntoElement)]
pub struct Facts {
    pub facts: Vec<Fact>,
    pub rows: bool,
    /// How many lines a value in a row may take.
    pub lines: usize,
    /// Without it the marks only say whose words these are.
    pub open: Option<Opens>,
    /// Its values can be marked and taken along.
    pub trace: Option<Trace>,
    pub scale: Scale,
}

impl Facts {
    const HEIGHT: f32 = 36.;
    /// The least and the most a name has in a row.
    const LABEL: (f32, f32) = (116., 176.);
    /// A few names or a school with its city need a second line.
    pub const LINES: usize = 2;
    const SIGN: f32 = 14.;
    const NEAR: f32 = 6.;

    fn label(&self, cx: &App) -> f32 {
        let names = self
            .facts
            .iter()
            .map(|f| width(&f.name, text::body(), cx) + 12.);
        names
            .fold(Self::LABEL.0, f32::max)
            .min(Self::LABEL.1)
            .ceil()
    }

    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        if !self.rows {
            return Self::HEIGHT;
        }
        let label = self.label(cx);
        let high = |fact: &Fact| {
            let mark = fact.page.as_ref().map_or(0., |_| Self::SIGN + Self::NEAR);
            let wide = wide - label - mark;
            let more = lines(&fact.value, text::label(), wide, self.lines, cx) - 1;
            f32::from(text::reading().line) + more as f32 * f32::from(text::label().line)
        };
        self.facts.iter().map(high).sum()
    }
}

/// A value with the mark of its page after it. In rows the marks stand under
/// each other at the end.
fn sourced(
    value: Div,
    (fact, rows): (usize, bool),
    page: Option<Source>,
    open: Option<&Opens>,
    look: &Look,
    s: Scale,
) -> gpui::AnyElement {
    let Some(Source { whose, url, says }) = page else {
        return value.into_any_element();
    };
    let step = f32::from(text::label().line);
    let mark = site_mark(whose.icon, &whose.name, Facts::SIGN, look, s);
    let mark = div()
        .flex_none()
        .mt(s.at((step - Facts::SIGN) / 2.))
        .child(mark);
    let both = div()
        .max_w_full()
        .flex()
        .when(rows, |el| el.w_full().justify_between())
        .items_start()
        .gap(s.at(Facts::NEAR))
        .child(value.min_w_0())
        .child(mark);
    let Some(open) = open.cloned() else {
        return both.into_any_element();
    };
    let (key, again) = (open.clone(), url.clone());
    let (ring, hover) = (look.focus, look.fill.quiet_hover);
    let name = whose.name.clone();
    let tip: SharedString = match says.is_empty() {
        true => name.clone(),
        false => format!("“{says}” · {name}").into(),
    };
    both.id(SharedString::from(format!("fact-{fact}-{url}")))
        .role(Role::Link)
        .aria_label(SharedString::from(format!("Source: {name}")))
        .tab_index(0)
        .cursor_pointer()
        .rounded(s.of(radius::mark()))
        .hover(move |el| el.bg(hover))
        .focus_visible(move |el| {
            el.shadow(vec![gpui::BoxShadow {
                color: ring,
                offset: gpui::Point::default(),
                blur_radius: gpui::px(0.),
                spread_radius: line::focus(),
                inset: false,
            }])
        })
        .tooltip(move |_, cx| Tooltip::new(tip.clone()).wrapped().view(cx))
        .on_click(move |_, window, cx| open(url.clone(), window, cx))
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "enter" {
                cx.stop_propagation();
                key(again.clone(), window, cx);
            }
        })
        .into_any_element()
}

impl RenderOnce for Facts {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let label = self.label(cx);
        let open = self.open.as_ref();
        // Over a value that leads to its page the pointer says so.
        let trace = self.trace.map(|mut trace| {
            if open.is_some() {
                trace.marks = trace.marks.pressed();
            }
            trace
        });
        let facts = self.facts.into_iter().enumerate();
        if self.rows {
            let air = s.of((text::reading().line - text::label().line) / 2.);
            let row = |(i, fact): (usize, Fact)| {
                let ink = look.ink.primary;
                let value = match &trace {
                    Some(trace) => trace.words(fact.value, text::label(), self.lines, ink, s),
                    None => say(fact.value, text::label(), self.lines, ink, s),
                }
                .figures();
                div()
                    .flex()
                    .py(air)
                    .child(
                        say(fact.name, text::body(), 1, look.ink.tertiary, s)
                            .flex_none()
                            .w(s.at(label)),
                    )
                    .child(div().flex_1().min_w_0().flex().child(sourced(
                        value,
                        (i, self.rows),
                        fact.page,
                        open,
                        &look,
                        s,
                    )))
            };
            return div().size_full().children(facts.map(row));
        }
        div()
            .size_full()
            .flex()
            .gap(s.at(28.))
            .overflow_hidden()
            .children(facts.map(|(i, fact)| {
                let value = say(fact.value, text::title(), 1, look.ink.primary, s).figures();
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .flex_none()
                    .max_w(s.at(240.))
                    .child(say(fact.name, text::small(), 1, look.ink.tertiary, s))
                    .child(sourced(value, (i, self.rows), fact.page, open, &look, s))
            }))
    }
}
