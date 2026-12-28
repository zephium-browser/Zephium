//! Words with their emphasis, their links and the marks of the pages they
//! rest on. A mark is the site's own sign, set into the line where the page
//! is relied on, so that one sees whose word it is without reading a list.

use std::ops::Range;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, App, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveElement as _,
    IntoElement, ParentElement, Pixels, RenderImage, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled, StyledText, UnderlineStyle, Window,
};

use super::{reads, ringed, site_mark, source_name, words, Cite, Hears, Scale, Trace};
use crate::look::text::mono;
use crate::parts::Typed as _;
use crate::tokens::{line, radius, space, text, ActiveLook, Step};

#[derive(Clone)]
pub enum Run {
    Plain(SharedString),
    Strong(SharedString),
    Soft(SharedString),
    Code(SharedString),
    /// Words that lead to an address.
    Link(SharedString, SharedString),
    Mark(Cited),
}

impl Run {
    /// Its words alone.
    pub fn said(&self) -> &str {
        match self {
            Self::Plain(words)
            | Self::Strong(words)
            | Self::Soft(words)
            | Self::Code(words)
            | Self::Link(words, _) => words,
            Self::Mark(_) => "",
        }
    }
}

/// A page that is relied on.
#[derive(Clone)]
pub struct Cited {
    pub source: Cite,
    pub site: SharedString,
    pub title: SharedString,
    /// What sets its page apart from another of the same site, else empty.
    pub page: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    /// Its own words for it, where they are known.
    pub says: Option<SharedString>,
    /// Seen only where one looks: under the pointer, or from the keys.
    pub shy: bool,
}

impl Cited {
    pub fn shy(self) -> Self {
        Self { shy: true, ..self }
    }
}

#[derive(IntoElement)]
pub struct Prose {
    pub id: SharedString,
    pub runs: Vec<Run>,
    pub step: Step,
    pub ink: Hsla,
    /// At most this many lines.
    pub lines: Option<usize>,
    pub trace: Trace,
    pub open: Hears<SharedString>,
    pub scale: Scale,
}

/// The room a mark takes in the line, and how large it is, for words of 15.
pub(super) const ROOM: &str = "\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}";
const MARK: f32 = 0.88;

/// Runs as they are set: words that stand right before a mark hold on to
/// it, and a mark stands behind the full stop, not before it.
fn set(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::with_capacity(runs.len());
    let mut runs = runs.into_iter().peekable();
    while let Some(run) = runs.next() {
        let Run::Mark(_) = run else {
            out.push(run);
            continue;
        };
        if let Some(Run::Plain(before)) = out.last_mut() {
            *before = before.trim_end().to_owned().into();
        }
        let mut marks = vec![run];
        while let Some(Run::Mark(_) | Run::Plain(_)) = runs.peek() {
            match runs.peek() {
                Some(Run::Plain(between)) if !between.trim().is_empty() => break,
                Some(Run::Plain(_)) => {
                    let gap = runs.next();
                    if !matches!(runs.peek(), Some(Run::Mark(_))) {
                        marks.extend(gap);
                        break;
                    }
                }
                _ => marks.extend(runs.next()),
            }
        }
        if let Some(Run::Plain(after)) = runs.peek_mut() {
            let stop = after.len()
                - after
                    .trim_start_matches(['.', ',', ';', ':', '!', '?', ')', '”', '"'])
                    .len();
            if stop > 0 {
                out.push(Run::Plain(after[..stop].to_owned().into()));
                *after = after[stop..].to_owned().into();
            }
        }
        out.extend(marks);
    }
    out
}

struct Laid {
    words: String,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, SharedString)>,
    marks: Vec<(Range<usize>, Cited)>,
    codes: Vec<(Range<usize>, SharedString)>,
}

impl Prose {
    /// As one string, where it is only read aloud or seen from far off.
    pub fn spoken(runs: &[Run]) -> String {
        runs.iter()
            .filter_map(|run| match run {
                Run::Plain(s) | Run::Strong(s) | Run::Soft(s) | Run::Code(s) | Run::Link(s, _) => {
                    Some(s.as_ref())
                }
                Run::Mark(_) => None,
            })
            .collect()
    }

    /// The ink all of it is set in, and how much of it the words lose that
    /// do not stand out. An ink that lets the ground through can only be
    /// taken back from a stronger one, a stronger one cannot be laid over it.
    fn inks(&self, look: &crate::tokens::Look) -> (Hsla, Option<f32>) {
        let (own, full) = (self.ink, look.ink.primary);
        let alike = Hsla { a: full.a, ..own } == full && own.a < full.a;
        match alike {
            true => (full, Some(1. - own.a / full.a)),
            false => (own, None),
        }
    }

    fn laid(&mut self, look: &crate::tokens::Look) -> Laid {
        let faded = HighlightStyle {
            fade_out: self.inks(look).1,
            ..Default::default()
        };
        let mut laid = Laid {
            words: String::new(),
            styles: Vec::new(),
            links: Vec::new(),
            marks: Vec::new(),
            codes: Vec::new(),
        };
        let mut strong = false;
        for run in set(std::mem::take(&mut self.runs)) {
            let from = laid.words.len();
            let stood = std::mem::replace(&mut strong, matches!(run, Run::Strong(_)));
            let mut put = |words: &str| {
                laid.words.push_str(words);
                from..from + words.len()
            };
            match run {
                Run::Plain(s) => {
                    let at = put(&s);
                    // What ends strong words is as dark as they are.
                    let ends = |c: char| matches!(c, '.' | ',' | ':' | ';' | '!' | '?');
                    let end = match s.chars().next() {
                        Some(c) if stood && ends(c) => at.start + c.len_utf8(),
                        _ => at.start,
                    };
                    if end > at.start {
                        laid.styles.push((at.start..end, HighlightStyle::default()));
                    }
                    if end < at.end {
                        laid.styles.push((end..at.end, faded));
                    }
                }
                Run::Strong(s) => {
                    let at = put(&s);
                    laid.styles.push((
                        at,
                        HighlightStyle {
                            color: Some(look.ink.primary),
                            font_weight: Some(FontWeight(text::title().weight)),
                            ..Default::default()
                        },
                    ));
                }
                Run::Soft(s) => {
                    let at = put(&s);
                    laid.styles.push((
                        at,
                        HighlightStyle {
                            font_style: Some(FontStyle::Italic),
                            ..faded
                        },
                    ));
                }
                Run::Code(s) => {
                    let at = put(&s);
                    laid.codes.push((at.clone(), mono().into()));
                    laid.styles.push((
                        at,
                        HighlightStyle {
                            color: Some(look.ink.primary),
                            ..Default::default()
                        },
                    ));
                }
                Run::Link(s, url) => {
                    let at = put(&s);
                    laid.styles.push((
                        at.clone(),
                        HighlightStyle {
                            color: Some(look.ink.primary),
                            underline: Some(UnderlineStyle {
                                thickness: line::edge(),
                                color: Some(look.ink.tertiary),
                                wavy: false,
                            }),
                            ..Default::default()
                        },
                    ));
                    laid.links.push((at, url));
                }
                Run::Mark(cited) => {
                    let at = put(if cited.shy { "" } else { ROOM });
                    laid.marks.push((at, cited));
                }
            }
        }
        laid
    }
}

impl RenderOnce for Prose {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (step, s) = (self.step, self.scale);
        if !reads(step, s) {
            let lines = self.lines.unwrap_or(24);
            return words(Self::spoken(&self.runs), step, lines, self.ink, s);
        }
        let ink = self.inks(&look).0;
        let laid = self.laid(&look);
        let set = s.step(step);
        let styled = StyledText::new(laid.words)
            .with_highlights(laid.styles)
            .with_font_family_overrides(laid.codes);
        let layout = styled.layout().clone();
        let (under, mine) = self.trace.marks.under(layout.clone());
        let follows = (self.trace.marks).over(layout.clone(), mine, self.trace.marking.clone());
        let (ranges, addresses): (Vec<_>, Vec<_>) = laid.links.into_iter().unzip();
        let open = self.open.clone();
        let linked = addresses.clone();
        let body = gpui::InteractiveText::new(self.id.clone(), styled).on_click(
            ranges.clone(),
            move |i, window, cx| {
                if let Some(url) = linked.get(i) {
                    cx.stop_propagation();
                    open(url.clone(), window, cx);
                }
            },
        );
        // Beside a large figure it is no larger than beside words.
        let most = f32::from(s.step(text::reading()).size);
        let side = f32::from(set.size).min(most) * MARK;
        let mut over = Vec::with_capacity(laid.marks.len());
        for (i, (at, cited)) in laid.marks.into_iter().enumerate() {
            let lit = self.trace.is(Some(cited.source));
            let tip = match &cited.says {
                Some(says) => format!("“{says}” · {}", cited.site).into(),
                None if cited.title.is_empty() => cited.site.clone(),
                None => format!("{} · {}", cited.site, cited.title).into(),
            };
            let el = div()
                .id((self.id.clone(), i))
                .size(gpui::px(side) + space::s2() * 2.)
                .p(space::s2())
                .bg(if lit {
                    look.fill.quiet_on
                } else {
                    gpui::transparent_black()
                })
                .hover(|el| el.opacity(1.).bg(look.fill.quiet_on))
                .tooltip(move |_, cx| crate::parts::Tooltip::new(tip.clone()).wrapped().view(cx))
                .child(site_mark(cited.icon, &cited.site, side, &look, Scale(1.)));
            let name = source_name(&cited.site, &cited.page);
            let el = self
                .trace
                .wire(el, Some(cited.source), name, radius::mark(), &look);
            let ring = look.focus;
            let el = el.when(cited.shy && !lit, |el| {
                el.opacity(0.)
                    .group_hover(self.id.clone(), |el| el.opacity(1.))
                    .focus_visible(move |el| ringed(el.opacity(1.), ring))
            });
            over.push((at, cited.shy, el.into_any_element()));
        }
        let height = set.line;
        let half = gpui::px(side) / 2. + space::s2();
        let marks = canvas(
            move |bounds, window, cx| {
                over.into_iter()
                    .filter_map(|(at, shy, mut el)| {
                        let from = layout.position_for_index(at.start)?;
                        let to = layout.position_for_index(at.end)?;
                        // Room that wrapped has its end on the next line.
                        let wide = if to.y == from.y {
                            to.x - from.x
                        } else {
                            Pixels::ZERO
                        };
                        // One that is shy stands behind the words, in no room
                        // of its own.
                        let left = if shy {
                            half + space::s4()
                        } else {
                            Pixels::ZERO
                        };
                        let place = gpui::point(
                            from.x + wide / 2. - half + space::s2() / 2. + left,
                            from.y + height / 2. - half,
                        );
                        if place.y > bounds.bottom() {
                            return None;
                        }
                        el.prepaint_as_root(place, gpui::AvailableSpace::min_size(), window, cx);
                        Some(el)
                    })
                    .collect::<Vec<_>>()
            },
            |_, marks, window, cx| {
                for mut mark in marks {
                    mark.paint(window, cx);
                }
            },
        )
        .absolute()
        .inset_0();
        let el = div()
            .group(self.id.clone())
            .relative()
            .min_w_0()
            .step(Step {
                size: set.size,
                line: set.line,
                weight: step.weight,
            })
            .text_color(ink);
        let el = match self.lines {
            Some(lines) => el.lines(lines),
            None => el,
        };
        el.child(under).child(body).child(follows).child(marks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_stands_behind_the_full_stop() {
        let cited = |n| {
            Run::Mark(Cited {
                source: n,
                site: "a".into(),
                page: "".into(),
                title: "".into(),
                icon: None,
                says: None,
                shy: false,
            })
        };
        let runs = vec![
            Run::Plain("It folds flat ".into()),
            cited(1),
            Run::Plain(" ".into()),
            cited(2),
            Run::Plain(". It is light".into()),
        ];
        let out = set(runs);
        assert_eq!(Prose::spoken(&out), "It folds flat. It is light");
        assert!(matches!(&out[1], Run::Plain(s) if s == "."));
        assert!(
            matches!((&out[2], &out[3]), (Run::Mark(a), Run::Mark(b)) if a.source == 1 && b.source == 2)
        );
    }
}
