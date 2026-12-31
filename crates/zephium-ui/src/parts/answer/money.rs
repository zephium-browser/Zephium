//! What something comes to, part by part, each as wide as it weighs. What a
//! page asks stands solid; what is only set aside, or left, is an outline.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window,
};

use super::{Cite, Scale, Trace};
use crate::parts::Typed as _;
use crate::tokens::{line, radius, space, text, ActiveLook, Look};

#[derive(Clone)]
pub struct Share {
    pub value: SharedString,
    pub name: SharedString,
    /// How much of the whole it is, against the others.
    pub part: f32,
    /// The page that asks this much.
    pub source: Option<Cite>,
    /// No page asks it, it is only thought of.
    pub aside: bool,
    /// It is not spent.
    pub left: bool,
    /// It is more than there is.
    pub over: bool,
}

#[derive(IntoElement)]
pub struct Money {
    pub shares: Vec<Share>,
    pub width: f32,
    pub trace: Trace,
    pub scale: Scale,
}

const HIGH: f32 = 52.;
const GAP: f32 = 4.;
/// Under this its amount and a name of two lines would not fit into it.
const LEAST: f32 = 128.;
/// From here on they stand side by side with their words in them.
const ROOMY: f32 = 560.;
const BAR: f32 = 10.;
/// What says of a row which part of the bar is its own.
const MARK: f32 = 8.;
/// What a letter of its name takes.
const LETTER: f32 = 6.4;
/// Rows are read across, so they run no wider than this.
const READ: f32 = 616.;

/// Every part as wide as it weighs, none so narrow that it cannot be read.
fn widths(parts: &[f32], width: f32, least: f32) -> Vec<f32> {
    let room = width - GAP * parts.len().saturating_sub(1) as f32;
    let least = least.min(room / parts.len().max(1) as f32);
    let mut fixed = vec![false; parts.len()];
    loop {
        let taken = fixed.iter().filter(|f| **f).count() as f32 * least;
        let free: f32 = (parts.iter().zip(&fixed))
            .filter(|(_, fixed)| !**fixed)
            .map(|(part, _)| part.max(0.))
            .sum();
        let of = |part: f32| (room - taken) * part.max(0.) / free.max(f32::EPSILON);
        let narrow = (0..parts.len()).find(|i| !fixed[*i] && of(parts[*i]) < least);
        match narrow {
            Some(i) => fixed[i] = true,
            None => {
                let each = parts.iter().zip(&fixed);
                return each
                    .map(|(part, fixed)| if *fixed { least } else { of(*part) })
                    .collect();
            }
        }
    }
}

impl Share {
    /// Its name, and that it is only set aside.
    fn called(&self) -> SharedString {
        match self.aside {
            true => format!("{}, set aside", self.name).into(),
            false => self.name.clone(),
        }
    }

    fn fits(&self, wide: f32) -> bool {
        self.called().chars().count() as f32 * LETTER <= wide - 24.
    }

    /// Whether two lines hold its name. The first may end early.
    fn holds(&self, wide: f32) -> bool {
        self.name.chars().count() as f32 * LETTER <= (wide - 24.) * 1.7
    }

    fn inks(&self, look: &Look) -> (gpui::Hsla, gpui::Hsla) {
        if self.over {
            (look.status.wait.text, look.ink.secondary)
        } else if self.left {
            (look.ink.secondary, look.ink.tertiary)
        } else {
            (look.ink.primary, look.ink.secondary)
        }
    }
}

impl RenderOnce for Money {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self {
            shares,
            width,
            trace,
            scale: s,
        } = self;
        let parts: Vec<f32> = shares.iter().map(|s| s.part).collect();
        let mut wide = widths(&parts, width, LEAST);
        let mut each = shares.iter().zip(&wide);
        let roomy = width >= ROOMY && each.all(|(share, wide)| share.holds(*wide));
        let width = if roomy { width } else { width.min(READ) };
        if !roomy {
            wide = widths(&parts, width, BAR);
        }
        // Either each of them says that it is set aside, or one line for all.
        let all = shares.len() > 1 && shares.iter().all(|share| share.aside || share.left);
        let mut aside = shares.iter().zip(&wide).filter(|(share, _)| share.aside);
        let each = !all && roomy && aside.all(|(share, wide)| share.fits(*wide));
        let is_told = !each && shares.iter().any(|share| share.aside);
        let corner = s.of(if roomy { radius::row() } else { radius::mark() });
        let bar = shares.iter().zip(wide).enumerate().map(|(i, (share, w))| {
            let (ink, soft) = share.inks(&look);
            let lit = trace.is(share.source);
            let el = div()
                .id(("share", i))
                .flex_none()
                .w(s.at(w))
                .map(|el| match roomy {
                    true => el.min_h(s.at(HIGH)).py(s.of(space::s6())),
                    false => el.h(s.at(BAR)),
                })
                .rounded(corner)
                .map(|el| match share.source.is_some() && !share.over {
                    true => el.bg(match (roomy, lit) {
                        (true, true) => look.fill.quiet_hover,
                        (true, false) => look.fill.quiet,
                        (false, true) => look.ink.primary,
                        (false, false) => look.ink.tertiary,
                    }),
                    false => el
                        .border(line::link())
                        .border_dashed()
                        .border_color(look.link),
                })
                .when(roomy, |el| {
                    el.flex()
                        .flex_col()
                        .justify_center()
                        .px(s.of(space::s12()))
                        .child(
                            trace
                                .words(share.value.clone(), text::label(), 1, ink, s)
                                .figures(),
                        )
                        .child(trace.words(
                            if each {
                                share.called()
                            } else {
                                share.name.clone()
                            },
                            text::small(),
                            2,
                            soft,
                            s,
                        ))
                });
            let name = format!("{}, {}", share.called(), share.value).into();
            trace.wire(el, share.source, name, corner, &look)
        });
        let bar = div().flex().gap(s.at(GAP)).children(bar);
        // In a column there is no room in them, so it is said under them.
        let rows = (!roomy).then(|| {
            div().flex().flex_col().children(shares.iter().map(|share| {
                let (ink, soft) = share.inks(&look);
                let name = trace.words(share.name.clone(), text::body(), 2, soft, s);
                let value = trace.words(share.value.clone(), text::label(), 1, ink, s);
                // Marked as its part of the bar is.
                let mark = div()
                    .flex_none()
                    .size(s.at(MARK))
                    .mt(s.at((f32::from(text::body().line) - MARK) / 2.))
                    .rounded_full()
                    .map(|el| match share.source.is_some() && !share.over {
                        true => el.bg(look.ink.tertiary),
                        false => el
                            .border(line::link())
                            .border_dashed()
                            .border_color(look.link),
                    });
                div()
                    .flex()
                    .items_start()
                    .py(s.of(space::s4()))
                    .gap(s.of(space::s8()))
                    .child(mark)
                    .child(name.flex_1())
                    .child(value.flex_none().figures())
            }))
        });
        let note = is_told.then(|| {
            let said = match all {
                true => "All of it is only set aside. No page has asked for it yet.",
                false => "What is only outlined is set aside, no page asks it.",
            };
            trace.words(said, text::small(), 2, look.ink.tertiary, s)
        });
        div()
            .w(s.at(width))
            .flex()
            .flex_col()
            .gap(s.of(space::s8()))
            .child(bar)
            .children(rows)
            .children(note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_part_can_still_be_read() {
        let got = widths(&[238., 250., 290., 10.], 1000., LEAST);
        assert!((got.iter().sum::<f32>() + 3. * GAP - 1000.).abs() < 0.01);
        assert_eq!(got[3], LEAST);
        assert!(got[0] < got[1] && got[1] < got[2]);
        // More of them than there is room for share it alike.
        assert_eq!(widths(&[1., 2.], 104., LEAST), [50., 50.]);
    }
}
