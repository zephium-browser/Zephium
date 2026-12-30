//! What is known of a thing in single values, and the page that says each.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::sheet::width_of_figures;
use super::{fit, lines, say, site_mark, width, Scale, Whose};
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
    /// What stands on lines of its own is told in rows.
    pub value: SharedString,
    /// Its mark stands at the value and leads there.
    pub page: Option<Source>,
}

/// What opens a page by its address.
pub type Opens = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// What is known of a thing: side by side with a label over each value where
/// all of them fit whole, or as rows that keep step with the prose beside
/// them.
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
    /// The least and the most a name has in a row, with the air after it.
    const LABEL: (f32, f32) = (116., 176.);
    const AIR: f32 = 12.;
    /// Between two that stand side by side.
    const APART: f32 = 28.;
    /// A few names or a school with its city need a second line.
    pub const LINES: usize = 2;
    const SIGN: f32 = 14.;
    const NEAR: f32 = 6.;

    /// A value that is too long for its lines ends at a whole word.
    #[must_use]
    pub fn fitted(mut self, wide: f32, cx: &App) -> Self {
        self.rows = self.in_rows(wide, cx);
        if self.rows {
            let label = self.label(cx);
            for fact in &mut self.facts {
                let mark = fact.page.as_ref().map_or(0., |_| Self::SIGN + Self::NEAR);
                let wide = wide - label - mark;
                if fact.value.contains('\n') {
                    continue;
                }
                let short = fit(&fact.value, text::label(), wide, self.lines, cx);
                let short: SharedString = match short.contains('\n') {
                    true => short.replace('\n', " ").into(),
                    false => short,
                };
                fact.value = whole_names(&fact.value, &short).map_or(short, Into::into);
            }
        }
        self
    }

    fn label(&self, cx: &App) -> f32 {
        let names = self
            .facts
            .iter()
            .map(|f| width(&f.name, text::body(), cx) + Self::AIR);
        names
            .fold(Self::LABEL.0, f32::max)
            .min(Self::LABEL.1)
            .ceil()
    }

    /// An address or the hours of a week cut in their middle tell nothing.
    fn in_rows(&self, wide: f32, cx: &App) -> bool {
        let whole = |fact: &Fact| {
            let mark = fact.page.as_ref().map_or(0., |_| Self::SIGN + Self::NEAR);
            let value = width_of_figures(&fact.value, text::title(), cx) + mark;
            value.max(width(&fact.name, text::small(), cx))
        };
        let gaps = self.facts.len().saturating_sub(1) as f32 * Self::APART;
        let is_list = self.facts.iter().any(|fact| fact.value.contains('\n'));
        self.rows || is_list || self.facts.iter().map(whole).sum::<f32>() + gaps > wide
    }

    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        if !self.in_rows(wide, cx) {
            return Self::HEIGHT;
        }
        let label = self.label(cx);
        let high = |fact: &Fact| {
            let mark = fact.page.as_ref().map_or(0., |_| Self::SIGN + Self::NEAR);
            let wide = wide - label - mark;
            let value = fact.value.split('\n');
            let value = value.map(|line| lines(line, text::label(), wide, self.lines, cx));
            let value = value.sum::<usize>().min(self.lines);
            let name = label - Self::AIR;
            let name = lines(&fact.name, text::body(), name, Self::LINES, cx);
            let more = value.max(name) - 1;
            f32::from(text::reading().line) + more as f32 * f32::from(text::label().line)
        };
        self.facts.iter().map(high).sum()
    }
}

/// Of a few names one that was cut in its middle is left out, so long as two
/// are left.
fn whole_names(all: &str, short: &str) -> Option<String> {
    let kept = short.strip_suffix('…')?;
    let rest = all.strip_prefix(kept)?;
    let last = kept.rfind(", ")?;
    let names = kept[..last].matches(", ").count() + 1;
    (names > 1 && !rest.starts_with(',')).then(|| format!("{}…", &kept[..last]))
}

#[test]
fn a_name_is_not_cut_in_its_middle() {
    let all = "Ana Example, Bo Example, Cleo Maria Example, Dan Example";
    let short = |short: &str| whole_names(all, short);
    let two = Some("Ana Example, Bo Example…".to_owned());
    assert_eq!(short("Ana Example, Bo Example, Cleo…"), two);
    assert_eq!(short("Ana Example, Bo Example…"), None);
    assert_eq!(short("Ana Example, Bo…"), None);
    assert_eq!(short(all), None);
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
    let mark = site_mark(whose.icon, Facts::SIGN, look, s);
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
                        say(fact.name, text::body(), Self::LINES, look.ink.tertiary, s)
                            .flex_none()
                            .w(s.at(label - Self::AIR))
                            .mr(s.at(Self::AIR)),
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
            .gap(s.at(Self::APART))
            .overflow_hidden()
            .children(facts.map(|(i, fact)| {
                let value = say(fact.value, text::title(), 1, look.ink.primary, s).figures();
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .flex_none()
                    .child(say(fact.name, text::small(), 1, look.ink.tertiary, s))
                    .child(sourced(value, (i, self.rows), fact.page, open, &look, s))
            }))
    }
}
