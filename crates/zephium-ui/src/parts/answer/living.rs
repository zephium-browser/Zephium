//! The data stays with the answer or collection. Only the choice of view
//! and sort order belong to this particular occurrence on screen.
use super::{words, Bars, Cite, Grid, Scale, Trace};
use crate::tokens::{line, radius, space, text, ActiveLook};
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
    bars: Option<Bars>,
}

fn amount(s: &str) -> Option<(f64, &str, &str)> {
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
            bars: None,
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
            bars: Some(bars),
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
        let initial = if self.bars.is_some() {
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
            let mut tools = div()
                .id("views")
                .flex()
                .flex_none()
                .items_center()
                .overflow_x_scroll()
                .gap(z.of(space::s2()));
            for (i, (name, target)) in [
                ("Table", Some(View::Table)),
                ("Line", Some(View::Line)),
                ("Bar", Some(View::Bar)),
                ("Share", Some(View::Share)),
                (
                    match choice.order {
                        1 => "↑",
                        -1 => "↓",
                        _ => "Sort",
                    },
                    None,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                if target == Some(View::Share) && !shares {
                    continue;
                }
                let state = state.clone();
                let change = move |cx: &mut App| {
                    state.update(cx, |v, cx| {
                        if let Some(mode) = target {
                            v.view = mode;
                        } else {
                            v.order = match v.order {
                                0 => 1,
                                1 => -1,
                                _ => 0,
                            };
                        }
                        v.hover = None;
                        cx.notify();
                    })
                };
                let click = change.clone();
                tools = tools.child(
                    div()
                        .id(("view", i))
                        .flex_none()
                        .role(gpui::Role::Button)
                        .aria_label(name)
                        .tab_index(0)
                        .cursor_pointer()
                        .px(z.of(space::s6()))
                        .py(z.of(space::s4()))
                        .rounded(z.of(radius::row()))
                        .when(target == Some(view), |el| el.bg(look.fill.quiet_on))
                        .hover(move |e| e.bg(look.fill.quiet_hover))
                        .focus(move |e| e.bg(look.fill.quiet_on))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            click(cx)
                        })
                        .on_key_down(move |e, _, cx| {
                            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation();
                                change(cx)
                            }
                        })
                        .child(words(
                            name,
                            text::small(),
                            1,
                            if target == Some(view) {
                                look.ink.primary
                            } else {
                                look.ink.secondary
                            },
                            z,
                        )),
                );
            }
            if cols > 1 {
                let state = state.clone();
                tools = tools.child(
                    div()
                        .id("metric")
                        .flex_none()
                        .cursor_pointer()
                        .px(z.of(space::s6()))
                        .on_click(move |_, _, cx| {
                            state.update(cx, |v, cx| {
                                v.column = (col + 1) % cols;
                                cx.notify();
                            })
                        })
                        .child(words(
                            format!("{} ›", head[c]),
                            text::small(),
                            1,
                            look.ink.primary,
                            z,
                        )),
                );
            }
            root = root.child(tools);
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
        if view == View::Bar
            && let Some(mut bars) = self.bars.take()
        {
            bars.bars = order.iter().map(|&i| bars.bars[i].clone()).collect();
            return root.child(bars);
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
        if self.grid.is_none() && self.bars.is_none() {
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
                                word.clone(),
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
        let low = values.iter().copied().fold(0., f64::min);
        let high = values.iter().copied().fold(0., f64::max);
        let span = (high - low).max(f64::MIN_POSITIVE);
        if view == View::Line {
            let count = order.len();
            let index = choice.hover.filter(|&i| i < count).unwrap_or(count - 1);
            let row = &self.rows[order[index] + 1];
            let points: Vec<_> = order
                .iter()
                .map(|&i| ((values[i] - low) / span) as f32)
                .collect();
            let line = canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let mut path = PathBuilder::stroke(z.of(line::link()));
                    for (i, &n) in points.iter().enumerate() {
                        let at = point(
                            b.left() + b.size.width * ((i as f32 + 0.5) / count as f32),
                            b.bottom() - b.size.height * n,
                        );
                        if i == 0 {
                            path.move_to(at);
                        } else {
                            path.line_to(at);
                        }
                        let r = z.of(if index == i { space::s4() } else { space::s2() });
                        window.paint_quad(
                            fill(
                                gpui::Bounds::new(at - point(r, r), gpui::size(r * 2., r * 2.)),
                                look.focus,
                            )
                            .corner_radii(r),
                        );
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, look.focus);
                    }
                },
            )
            .size_full();
            let mut hit = div().absolute().inset_0().flex();
            for (i, &r) in order.iter().enumerate() {
                let state = state.clone();
                hit = hit.child(wire(
                    div()
                        .id(("point", i))
                        .flex_1()
                        .h_full()
                        .on_hover(move |over, _, cx| {
                            state.update(cx, |s, cx| {
                                if *over {
                                    s.hover = Some(i);
                                } else if s.hover == Some(i) {
                                    s.hover = None;
                                }
                                cx.notify();
                            })
                        }),
                    r,
                ));
            }
            return root
                .child(words(
                    format!("{}   {}", row[0], row[c]),
                    text::label(),
                    1,
                    look.ink.primary,
                    z,
                ))
                .child(
                    div()
                        .relative()
                        .h(row_height * 3.)
                        .py(z.of(space::s8()))
                        .child(line)
                        .child(hit),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .children([0, count - 1].map(|i| {
                            words(
                                self.rows[order[i] + 1][0].clone(),
                                text::small(),
                                1,
                                look.ink.secondary,
                                z,
                            )
                        })),
                );
        }
        for i in order {
            let row = &self.rows[i + 1];
            let val = values[i];
            let (left, width, label) = if view == View::Share {
                (
                    0.,
                    val / total,
                    format!("{:.1}%  ·  {}", 100. * val / total, row[c]),
                )
            } else {
                (
                    (val.min(0.) - low) / span,
                    val.abs() / span,
                    row[c].to_string(),
                )
            };
            let bar = div()
                .relative()
                .h(z.of(space::s4()))
                .rounded_full()
                .bg(look.fill.quiet)
                .child(
                    div()
                        .absolute()
                        .left(relative(left as f32))
                        .h_full()
                        .w(relative(width as f32))
                        .rounded_full()
                        .bg(look.focus),
                );
            body = body.child(wire(
                div()
                    .id(("bar", i))
                    .flex_none()
                    .h(row_height)
                    .hover(move |e| e.bg(look.fill.quiet))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(words(
                                row[0].clone(),
                                text::small(),
                                1,
                                look.ink.secondary,
                                z,
                            ))
                            .child(words(label, text::small(), 1, look.ink.primary, z)),
                    )
                    .child(bar),
                i,
            ));
        }
        root.child(body)
    }
}
