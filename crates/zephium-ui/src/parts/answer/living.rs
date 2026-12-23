//! The data stays with the answer or collection. Only the choice of view
//! and sort order belong to this particular occurrence on screen.
use super::{words, Bars, Cite, Grid, Scale, Trace};
use crate::{
    parts::{Button, ButtonKind, ButtonSize, Segment, Segmented},
    sign::Sign,
    tokens::{line, radius, space, text, ActiveLook},
};
use gpui::{
    canvas, div, fill, point, prelude::*, relative, AnyElement, App, PathBuilder, SharedString,
    Window,
};

#[derive(Clone, Copy, PartialEq)]
enum View {
    Table,
    Bar,
    Line,
    Share,
}
#[derive(Clone, Copy)]
struct Choice {
    view: View,
    order: i8,
    column: usize,
    hover: Option<usize>,
}
#[derive(IntoElement)]
pub struct Living {
    key: SharedString,
    rows: Vec<Vec<SharedString>>,
    numbers: Vec<(usize, Vec<f64>)>,
    trace: Option<Trace>,
    sources: Vec<Vec<Option<Cite>>>,
    scale: Scale,
    grid: Option<Grid>,
    bar_chart: bool,
}

pub(super) fn amount(s: &str) -> Option<(f64, &str, &str)> {
    let s = s.trim();
    let start = s.find(|c: char| c.is_ascii_digit() || c == '-' || c == '+')?;
    let end = start
        + s[start..]
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
            .unwrap_or(s.len() - start);
    let prefix = s[..start].trim();
    let suffix = s[end..].trim();
    if suffix.contains(|c: char| c.is_ascii_digit() || c == ',')
        || !matches!(prefix, "" | "$" | "£" | "€" | "¥")
    {
        return None;
    }
    let n = s[start..end].parse::<f64>().ok()?;
    (n.is_finite() && n.abs() < 1e30).then_some((n, prefix, suffix))
}

impl Living {
    pub fn table(key: SharedString, rows: Vec<Vec<SharedString>>, scale: Scale) -> Self {
        let mut numbers = Vec::new();
        if let [head, first, ..] = rows.as_slice() {
            for c in 1..head.len() {
                let Some((_, prefix, suffix)) = first.get(c).and_then(|v| amount(v)) else {
                    continue;
                };
                let values = rows[1..]
                    .iter()
                    .map(|r| {
                        let (n, p, s) = amount(r.get(c)?)?;
                        (p == prefix && s == suffix).then_some(n)
                    })
                    .collect::<Option<Vec<_>>>();
                if let Some(values) = values {
                    numbers.push((c, values));
                }
            }
        }
        Self {
            key,
            rows,
            numbers,
            scale,
            trace: None,
            sources: Vec::new(),
            grid: None,
            bar_chart: false,
        }
    }

    pub fn grid(grid: Grid) -> AnyElement {
        let mut rows = vec![grid.heads.clone()];
        rows.extend(grid.rows.iter().map(|(name, cells)| {
            std::iter::once(name.clone())
                .chain(cells.iter().map(|c| c.words.clone()))
                .collect()
        }));
        // Keep totals at the foot of the table and out of the series.
        // Leave grouped subtotals in their original context.
        if let Some(first) = grid.sums.iter().position(|v| *v) {
            if grid.sums[first..].contains(&false) {
                return grid.into_any_element();
            }
            rows.truncate(first + 1);
        }
        let mut data = Self::table(format!("table-{}", grid.id).into(), rows, grid.scale);
        if data.numbers.is_empty() {
            return grid.into_any_element();
        }
        data.sources = grid
            .rows
            .iter()
            .map(|(_, cells)| cells.iter().map(|c| c.source).collect())
            .collect();
        data.trace = Some(grid.trace.clone());
        data.grid = Some(grid);
        data.into_any_element()
    }

    pub fn chart(bars: Bars, values: Vec<f64>) -> Self {
        let mut rows = vec![vec!["Name".into(), "Value".into()]];
        rows.extend(
            bars.bars
                .iter()
                .map(|b| vec![b.name.clone(), b.value.clone()]),
        );
        let sources = bars.bars.iter().map(|b| vec![b.source]).collect();
        Self {
            key: format!("chart-{}", bars.id).into(),
            rows,
            numbers: if values.is_empty()
                || values.len() != bars.bars.len()
                || values.iter().any(|v| !v.is_finite() || v.abs() >= 1e30)
            {
                Vec::new()
            } else {
                vec![(1, values)]
            },
            scale: bars.scale,
            trace: Some(bars.trace.clone()),
            sources,
            bar_chart: true,
            grid: None,
        }
    }
}

impl RenderOnce for Living {
    fn render(mut self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let z = self.scale;
        let dated = self.rows.get(1).and_then(|r| r.first()).is_some_and(|s| {
            s.len() == 10
                && s.as_bytes()[4] == b'-'
                && s.as_bytes()[7] == b'-'
                && s.bytes().filter(u8::is_ascii_digit).count() == 8
        });
        let initial = if self.bar_chart {
            View::Bar
        } else if dated && self.grid.is_none() && !self.numbers.is_empty() {
            View::Line
        } else {
            View::Table
        };
        let state = w.use_keyed_state(self.key.clone(), cx, |_, _| Choice {
            view: initial,
            order: 0,
            column: 0,
            hover: None,
        });
        let choice = *state.read(cx);
        let mut root = div()
            .id(self.key.clone())
            .group(self.key.clone())
            .flex()
            .flex_col()
            .gap(z.of(space::s4()));
        let Some(head) = self.rows.first() else {
            return root;
        };
        let cols = self.numbers.len();
        let col = choice.column.min(cols.saturating_sub(1));
        let (c, values) = self
            .numbers
            .get(col)
            .map_or((1, &[][..]), |(c, v)| (*c, v.as_slice()));
        let total: f64 = values.iter().sum();
        let shares = total > 0. && values.iter().all(|n| *n >= 0.);
        let view = if cols == 0 || choice.view == View::Share && !shares {
            View::Table
        } else {
            choice.view
        };
        let mut order: Vec<_> = (0..self.rows.len() - 1).collect();
        if choice.order != 0 && cols > 0 {
            order.sort_by(|&a, &b| {
                if choice.order == 1 {
                    values[a].total_cmp(&values[b])
                } else {
                    values[b].total_cmp(&values[a])
                }
            });
        }
        if cols > 0 {
            let series = values.len();
            let index = choice.hover.filter(|&i| i < series).unwrap_or(series - 1);
            // The latest of a course speaks for it, and a total for its parts.
            // Any other table has no line above the rest.
            let sum = self.grid.as_ref().filter(|_| choice.hover.is_none());
            let sum = sum.and_then(|g| g.rows.get(g.sums.iter().position(|s| *s)?));
            let quiet = self.grid.is_some() && !dated && choice.hover.is_none() && sum.is_none();
            let name = match sum {
                Some((name, _)) => name.to_string(),
                None => short(&self.rows[index + 1][0]),
            };
            let main = match sum.and_then(|(_, cells)| cells.get(c - 1)) {
                Some(cell) => cell.words.clone(),
                None => self.rows[index + 1][c].clone(),
            };
            let mut caption = if cols > 1 {
                format!("{} · {name}", head[c])
            } else {
                name
            };
            if sum.is_none() && index > 0 && (dated || weekday(&self.rows[index + 1][0])) {
                let prior = values[index - 1];
                let pct = (values[index] - prior) / prior.abs() * 100.;
                if pct.is_finite() {
                    caption = format!("{pct:+.1}%  ·  {caption}");
                }
            }
            let mut views = vec![
                (View::Table, "Table", Sign::Table),
                (View::Line, "Line", Sign::Money),
                (View::Bar, "Bar", Sign::Bars),
            ];
            if shares {
                views.push((View::Share, "Share", Sign::Proportions))
            }
            let selected = views.iter().position(|v| v.0 == view).unwrap_or_default();
            let items = views
                .iter()
                .map(|&(_, name, sign)| Segment::icon(name, sign))
                .collect();
            let mode = state.clone();
            let selector =
                Segmented::new("views", "View", items, selected).on_change(move |i, _, cx| {
                    mode.update(cx, |v, cx| {
                        v.view = views[i].0;
                        v.hover = None;
                        cx.notify()
                    })
                });
            let sort = state.clone();
            let direction = match choice.order {
                1 => Sign::Up,
                -1 => Sign::Down,
                _ => Sign::Unfold,
            };
            let icon = |id, sign, label| {
                Button::icon(id, sign, label)
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
            };
            let mut controls = div()
                .id("options")
                .focusable()
                .tab_stop(false)
                .bg(look.tone.raised)
                .rounded_full()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(z.of(space::s2()))
                .opacity(0.)
                .group_hover(self.key.clone(), |el| el.opacity(1.))
                .in_focus(|el| el.opacity(1.))
                .child(selector)
                .child(
                    icon("order", direction, "Sort by value").on_press(move |_, cx| {
                        sort.update(cx, |v, cx| {
                            v.order = match v.order {
                                0 => 1,
                                1 => -1,
                                _ => 0,
                            };
                            v.hover = None;
                            cx.notify()
                        });
                    }),
                );
            if cols > 1 {
                let metric = state.clone();
                controls = controls.child(
                    icon("metric", Sign::Split, "Next numeric column").on_press(move |_, cx| {
                        metric.update(cx, |v, cx| {
                            v.column = (col + 1) % cols;
                            v.hover = None;
                            cx.notify()
                        })
                    }),
                );
            }
            root = root.child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(z.of(space::s8()))
                    .flex_none()
                    .when(!quiet, |el| {
                        el.child(words(main, text::heading(), 1, look.ink.primary, z))
                            .child(div().min_w_0().flex_1().child(words(
                                caption,
                                text::small(),
                                1,
                                look.ink.secondary,
                                z,
                            )))
                    })
                    .child(div().absolute().right_0().child(controls)),
            );
        }
        if view == View::Table
            && let Some(mut grid) = self.grid.take()
        {
            let n = order.len();
            grid.rows = order
                .iter()
                .map(|&i| grid.rows[i].clone())
                .chain(grid.rows[n..].iter().cloned())
                .collect();
            return root.child(grid);
        }
        let wire = |el: gpui::Stateful<gpui::Div>, i: usize| {
            if let Some(trace) = &self.trace {
                let source = self
                    .sources
                    .get(i)
                    .and_then(|r| r.get(c - 1))
                    .copied()
                    .flatten();
                trace.wire(
                    el,
                    source,
                    self.rows[i + 1][0].clone(),
                    z.of(radius::row()),
                    &look,
                )
            } else {
                el
            }
        };
        let row_height = z.of(text::body().line + space::s12());
        let mut body = div().id("data").flex().flex_col().overflow_y_scroll();
        if self.grid.is_none() && !self.bar_chart {
            body = body.max_h(row_height * 6.);
        }
        if view == View::Table {
            let width = z.of(text::body().size * 6.);
            for (i, r) in std::iter::once(0)
                .chain(order.into_iter().map(|i| i + 1))
                .enumerate()
            {
                let mut row = div()
                    .id(("data-row", i))
                    .flex()
                    .items_center()
                    .flex_none()
                    .h(row_height)
                    .border_b(line::edge())
                    .border_color(look.guide)
                    .hover(move |e| e.bg(look.fill.quiet));
                for (j, word) in self.rows[r].iter().enumerate() {
                    row = row.child(
                        div()
                            .flex_1()
                            .min_w(width)
                            .when(j > 0, |e| e.flex().justify_end())
                            .child(words(
                                if j == 0 && dated {
                                    short(word).into()
                                } else {
                                    word.clone()
                                },
                                if i == 0 { text::small() } else { text::body() },
                                1,
                                if i == 0 {
                                    look.ink.secondary
                                } else {
                                    look.ink.primary
                                },
                                z,
                            )),
                    );
                }
                body = body.child(if r == 0 { row } else { wire(row, r - 1) });
            }
            return root.child(
                div()
                    .id("columns")
                    .overflow_x_scroll()
                    .child(body.min_w(width * head.len() as f32)),
            );
        }
        let hit = |i: usize| {
            let state = state.clone();
            div().id(("hover", i)).on_hover(move |over, _, cx| {
                state.update(cx, |v, cx| {
                    if *over {
                        v.hover = Some(i)
                    } else if v.hover == Some(i) {
                        v.hover = None
                    }
                    cx.notify()
                })
            })
        };
        let count = order.len();
        if view == View::Share {
            let mut strip = div()
                .flex()
                .flex_none()
                .h(z.of(text::label().line))
                .rounded(z.of(radius::row()))
                .overflow_hidden();
            for (j, &i) in order.iter().enumerate() {
                let tone = look.focus.opacity([1., 0.46, 0.78, 0.3, 0.62][j % 5]);
                let label = format!("{:.1}%   {}", values[i] / total * 100., self.rows[i + 1][c]);
                strip = strip.child(
                    hit(i)
                        .w(relative((values[i] / total) as f32))
                        .h_full()
                        .bg(tone)
                        .border_r(line::edge())
                        .border_color(look.tone.raised),
                );
                body = body.child(wire(
                    div()
                        .id(("share", i))
                        .flex()
                        .items_center()
                        .gap(z.of(space::s8()))
                        .flex_none()
                        .h(row_height)
                        .child(div().size(z.of(space::s8())).rounded_full().bg(tone))
                        .child(div().flex_1().min_w_0().child(words(
                            short(&self.rows[i + 1][0]),
                            text::body(),
                            1,
                            look.ink.primary,
                            z,
                        )))
                        .child(words(label, text::label(), 1, look.ink.secondary, z)),
                    i,
                ));
            }
            return root.child(strip).child(body);
        }
        let low = values.iter().copied().fold(0., f64::min);
        let high = values.iter().copied().fold(0., f64::max);
        let high = if high == low { 1. } else { high };
        let span = (high - low).max(f64::MIN_POSITIVE);
        let base = (-low / span) as f32;
        let points: Vec<_> = order
            .iter()
            .map(|&i| ((values[i] - low) / span) as f32)
            .collect();
        let mark = choice
            .hover
            .and_then(|i| order.iter().position(|&r| r == i))
            .unwrap_or(count - 1);
        let plot = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let step = b.size.width / count as f32;
                let at = |i: usize, n: f32| {
                    point(
                        b.left() + step * (i as f32 + 0.5),
                        b.bottom() - b.size.height * n,
                    )
                };
                for f in [0., 0.5, 1.] {
                    window.paint_quad(fill(
                        gpui::Bounds::new(
                            point(b.left(), at(0, f).y),
                            gpui::size(b.size.width, line::edge()),
                        ),
                        look.guide,
                    ));
                }
                let tone = look.focus;
                if view == View::Line {
                    let mut path = PathBuilder::stroke(z.of(space::s2()));
                    let mut shade = PathBuilder::fill();
                    shade.move_to(at(0, 0.));
                    for (i, &n) in points.iter().enumerate() {
                        let p = at(i, n);
                        if i == 0 {
                            path.move_to(p)
                        } else {
                            path.line_to(p)
                        }
                        shade.line_to(p)
                    }
                    shade.line_to(at(count - 1, 0.));
                    shade.close();
                    if let Ok(area) = shade.build() {
                        window.paint_path(area, tone.opacity(0.08))
                    }
                    if let Ok(curve) = path.build() {
                        window.paint_path(curve, tone)
                    }
                    for (i, &n) in points.iter().enumerate() {
                        let r = z.of(if i == mark || i + 1 == count {
                            space::s4()
                        } else {
                            space::s2()
                        });
                        window.paint_quad(
                            fill(
                                gpui::Bounds::new(
                                    at(i, n) - point(r, r),
                                    gpui::size(r * 2., r * 2.),
                                ),
                                tone,
                            )
                            .corner_radii(r),
                        );
                    }
                } else {
                    let width = (step * 0.68).min(row_height);
                    for (i, &n) in points.iter().enumerate() {
                        let h = b.size.height * (base - n).abs();
                        let p = at(i, base.max(n)) - point(width * 0.5, gpui::Pixels::ZERO);
                        let r = z.of(space::s4()).min(h * 0.5).min(width * 0.5);
                        window.paint_quad(
                            fill(
                                gpui::Bounds::new(p, gpui::size(width, h)),
                                tone.opacity(if i == mark { 1. } else { 0.65 }),
                            )
                            .corner_radii(r),
                        );
                    }
                }
            },
        )
        .size_full();
        let mut targets = div().absolute().inset_0().flex();
        for &i in &order {
            targets = targets.child(
                hit(i)
                    .flex_1()
                    .h_full()
                    .child(wire(div().id(("point", i)).size_full(), i)),
            );
        }
        let ticks = |n: f64| {
            let label = if n != 0. && !(0.01..1e6).contains(&n.abs()) {
                format!("{n:.1e}")
            } else if n.fract() == 0. {
                format!("{n:.0}")
            } else {
                format!("{n:.2}")
            };
            words(label, text::small(), 1, look.ink.tertiary, z)
        };
        let mut axis = div().flex();
        for (i, &index) in order.iter().enumerate() {
            let show = count <= 5 || i == 0 || i == count - 1 || i == count / 2;
            axis = axis.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .when(show, |e| {
                        e.child(words(
                            short(&self.rows[index + 1][0]),
                            text::small(),
                            1,
                            look.ink.secondary,
                            z,
                        ))
                    }),
            );
        }
        let height = row_height * 5.;
        root.child(
            div()
                .flex()
                .gap(z.of(space::s8()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .h(height + z.of(text::small().line))
                        .child(ticks(high))
                        .child(ticks((high + low) / 2.))
                        .child(ticks(low)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(z.of(space::s8()))
                        .pt(z.of(text::small().line * 0.5))
                        .child(div().relative().h(height).child(plot).child(targets))
                        .child(axis),
                ),
        )
    }
}

fn weekday(s: &str) -> bool {
    matches!(
        s,
        "Monday" | "Tuesday" | "Wednesday" | "Thursday" | "Friday" | "Saturday" | "Sunday"
    )
}

fn short(s: &str) -> String {
    if weekday(s) {
        return s[..3].to_owned();
    }
    if s.len() == 10
        && s.as_bytes()[4] == b'-'
        && s.as_bytes()[7] == b'-'
        && s.bytes().filter(u8::is_ascii_digit).count() == 8
        && let (Ok(m @ 1..=12), Ok(d @ 1..=31)) = (s[5..7].parse::<usize>(), s[8..].parse::<u8>())
    {
        let month = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ][m - 1];
        return format!("{d} {month}");
    }
    s.to_owned()
}
