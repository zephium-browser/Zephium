//! The answer laid out as a composition of cards, read left to right: the
//! lead with its controls, then the parts that carry it.

use super::*;

/// The lead column and the parts column, in canvas units.
pub(super) const LEAD_W: f32 = 520.;
pub(super) const PARTS_W: f32 = 640.;
pub(super) const COLUMN_GAP: f32 = 28.;
const CARD_PAD: f32 = 28.;
const NODE_W: f32 = 168.;
const NODE_H: f32 = 58.;

/// Where each block goes.
#[derive(Default)]
struct Layout<'a> {
    lead: Option<&'a Block>,
    figures: Vec<&'a Block>,
    controls: Vec<&'a Block>,
    side: Vec<&'a Block>,
    parts: Vec<&'a Block>,
    charts: Vec<&'a Block>,
}

fn layout(doc: &AnswerView) -> Layout<'_> {
    let mut l = Layout::default();
    for b in &doc.blocks {
        match &b.part {
            Part::Text { .. } if l.lead.is_none() => l.lead = Some(b),
            Part::Figures { .. } => l.figures.push(b),
            Part::Control { .. } => l.controls.push(b),
            // One bar compares nothing; the table already holds it.
            Part::Chart { points, .. } if points.len() < 2 => {}
            Part::Chart { points, .. } if points.len() <= 6 => l.charts.push(b),
            Part::Text { .. } | Part::Plan { .. } | Part::Excerpt { .. } => l.side.push(b),
            _ => l.parts.push(b),
        }
    }
    l
}

/// Calm curves from each start to its end, leaving and arriving level.
pub(super) fn curves(lines: Vec<(Point, Point)>, scale: f32, color: gpui::Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let o = b.origin;
            let at = |p: Point| gpui::point(o.x + px(p.x * scale), o.y + px(p.y * scale));
            for (a, e) in &lines {
                let (a, e) = (at(*a), at(*e));
                let dx = (e.x - a.x) * 0.5;
                let mut path = gpui::PathBuilder::stroke(px((1.25 * scale).clamp(0.75, 1.5)));
                path.move_to(a);
                path.cubic_bezier_to(e, gpui::point(a.x + dx, a.y), gpui::point(e.x - dx, e.y));
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
                let r = px((2.5 * scale).clamp(1.5, 3.));
                let mut dot = gpui::PathBuilder::fill();
                dot.move_to(gpui::point(e.x + r, e.y));
                dot.arc_to(
                    gpui::point(r, r),
                    px(0.),
                    false,
                    true,
                    gpui::point(e.x - r, e.y),
                );
                dot.arc_to(
                    gpui::point(r, r),
                    px(0.),
                    false,
                    true,
                    gpui::point(e.x + r, e.y),
                );
                if let Ok(path) = dot.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

impl AnswerLayer {
    /// The run's threads: question to what it searched and opened, and
    /// what was read on to the answer.
    pub(super) fn links(&self, screen: &dyn Fn(Rect) -> Rect) -> Option<AnyElement> {
        let q = self.question.as_ref()?;
        let p = self.look.palette;
        let ask = screen(Rect::new(q.at.x, q.at.y, 360., 96.));
        let searches: Vec<Rect> = q
            .searches
            .iter()
            .map(|s| screen(Rect::new(s.at.x, s.at.y, FINDINGS_W, FINDINGS_H)))
            .collect();
        let pages: Vec<Rect> = q
            .pages
            .iter()
            .filter_map(|id| self.cards.get(id))
            .map(|r| screen(*r))
            .collect();
        let left = |r: &Rect| Point::new(r.origin.x, r.origin.y + 44.0f32.min(r.size.y / 2.));
        let right = |r: &Rect| {
            Point::new(
                r.origin.x + r.size.x,
                r.origin.y + 44.0f32.min(r.size.y / 2.),
            )
        };
        let mut lines = Vec::new();
        let from = right(&ask);
        for s in &searches {
            lines.push((from, left(s)));
        }
        for page in &pages {
            // From the search beside or above it, else from the question.
            let start = searches
                .iter()
                .rfind(|s| s.origin.y <= page.origin.y + 1.)
                .or(searches.first())
                .map_or(from, right);
            lines.push((start, left(page)));
        }
        if let Some((_, at)) = &self.doc {
            let end = left(&screen(Rect::new(at.x, at.y, LEAD_W, 96.)));
            let ends: &[Rect] = if pages.is_empty() { &searches } else { &pages };
            for r in ends {
                lines.push((right(r), end));
            }
        }
        (!lines.is_empty()).then(|| curves(lines, 1., p.control.border))
    }

    /// The answer's size on the canvas, as last drawn, else as expected.
    pub(super) fn extent(&self) -> Point {
        if let Ok(Some(size)) = self.extent.lock().map(|e| *e) {
            return size;
        }
        let Some((doc, _)) = &self.doc else {
            return Point::new(LEAD_W, 400.);
        };
        let l = layout(doc);
        let two = !l.parts.is_empty() || !l.charts.is_empty();
        let lead: f32 = 300. + l.controls.len() as f32 * 90. + l.figures.len() as f32 * 70.;
        let side: f32 = l.side.iter().map(|b| part_height(&b.part) + 90.).sum();
        let parts: f32 = l
            .parts
            .iter()
            .map(|b| part_height(&b.part) + 90.)
            .sum::<f32>()
            + if l.charts.is_empty() { 0. } else { 280. };
        Point::new(
            if two {
                LEAD_W + COLUMN_GAP + PARTS_W
            } else {
                LEAD_W
            },
            (lead + side + 240.).max(parts),
        )
    }

    /// Draws the composition with its top left at `at`. Returns whether a
    /// part is still arriving.
    pub(super) fn compose(
        &mut self,
        doc: &AnswerView,
        frame: Rect,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> (AnyElement, bool) {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let busy = std::cell::Cell::new(false);
        let arrived = self.arrived.clone();
        let arrive = |id: u16, el: AnyElement| {
            let t = arrived
                .get(&id)
                .map_or(1., |a| a.elapsed().as_secs_f32() / ARRIVE.as_secs_f32())
                .min(1.);
            if t < 1. {
                busy.set(true);
            }
            div()
                .id(("answer-block", id as u64))
                .opacity(t)
                .mt(z.u(8. * (1. - t)))
                .child(el)
                .into_any_element()
        };
        let card = |el: gpui::Div| {
            el.w_full()
                .rounded(z.of(radius::WINDOW))
                .bg(p.surface.content)
                .border_1()
                .border_color(look.edge())
                .shadow(look.depth(Elevation::Flat))
                .p(z.u(CARD_PAD))
                .flex()
                .flex_col()
                .gap(z.of(space::S16))
        };
        let l = layout(doc);
        let controls = doc.controls();
        let pick_name = doc.blocks.iter().find_map(|b| match &b.part {
            Part::Table {
                columns,
                pick: Some(i),
                ..
            } => columns.get(*i).cloned(),
            _ => None,
        });

        // The lead: verdict, why, key numbers and what can be changed.
        // The lead sits on the canvas itself, like a page's opening.
        let mut lead = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(z.of(space::S20))
            .pt(z.of(space::S8))
            .child(self.lead_head(doc, ink));
        if let Some(b) = l.lead
            && let Part::Text {
                title,
                text: words,
                sources,
                live,
            } = &b.part
        {
            let banner = !*live && self.rewritable(doc);
            let body = div()
                .flex()
                .flex_col()
                .gap(z.of(space::S12))
                .when(banner, |el| el.child(self.banner(doc, ink, cx)))
                .child(ink.step(
                    if title.is_empty() {
                        doc.asked.clone()
                    } else {
                        title.clone()
                    },
                    text::LARGE_TITLE,
                    3,
                    p.text.primary,
                    FontWeight::SEMIBOLD,
                ))
                .child(ink.step(
                    words.clone(),
                    text::TITLE3,
                    12,
                    p.text.secondary,
                    FontWeight::NORMAL,
                ))
                .child(self.cites(doc, sources, ink, cx));
            lead = lead.child(arrive(b.id, body.into_any_element()));
        } else {
            lead = lead.child(ink.step(
                doc.asked.clone(),
                text::LARGE_TITLE,
                3,
                p.text.primary,
                FontWeight::SEMIBOLD,
            ));
        }
        for b in &l.figures {
            if let Part::Figures { items } = &b.part {
                let el = self.figures(items, doc, ink, cx);
                lead = lead.child(arrive(b.id, el));
            }
        }
        for b in &l.controls {
            if let Part::Control {
                label,
                input,
                value,
            } = &b.part
            {
                let el = self.control(b.id, label, input, *value, ink, cx);
                lead = lead.child(arrive(b.id, el));
            }
        }
        let mut left: Vec<AnyElement> = vec![lead.into_any_element()];
        for b in &l.side {
            let el = match &b.part {
                Part::Text {
                    title,
                    text: words,
                    sources,
                    ..
                } => card(div())
                    .when(!title.is_empty(), |el| {
                        el.child(ink.step(
                            title.clone(),
                            text::TITLE2,
                            2,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        ))
                    })
                    .child(ink.step(
                        words.clone(),
                        text::READING,
                        12,
                        p.text.secondary,
                        FontWeight::NORMAL,
                    ))
                    .child(self.cites(doc, sources, ink, cx)),
                Part::Plan {
                    title,
                    days,
                    items,
                    tasks,
                } => {
                    card(div()).child(self.plan(b.id, (title, *days, items, *tasks), doc, ink, cx))
                }
                Part::Excerpt { quote, source } => card(div())
                    .child(
                        div()
                            .pl(z.of(space::S16))
                            .border_l(z.u(2.))
                            .border_color(p.control.border)
                            .child(ink.step(
                                format!("“{quote}”"),
                                text::READING,
                                10,
                                p.text.primary,
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(self.cites(doc, &[*source], ink, cx)),
                _ => continue,
            };
            left.push(arrive(b.id, el.into_any_element()));
        }
        left.push(self.sources_card(doc, ink, cx));

        let mut right: Vec<AnyElement> = Vec::new();
        for b in &l.parts {
            let el = match &b.part {
                Part::Table {
                    title,
                    columns,
                    rows,
                    sources,
                    pick,
                } => card(div())
                    .when(!title.is_empty(), |el| {
                        el.child(ink.step(
                            title.clone(),
                            text::TITLE2,
                            2,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        ))
                    })
                    .child(self.grid((columns, rows, *pick), doc, ink, cx))
                    .child(self.cites(doc, sources, ink, cx)),
                Part::Comparison { fields, options } => {
                    let order = ranked(options, &controls);
                    if order.iter().any(|(i, _)| {
                        self.moving
                            .get(&(b.id, *i))
                            .is_some_and(|m| m.1.elapsed() < MOVE)
                    }) {
                        busy.set(true);
                    }
                    card(div()).child(self.comparison(
                        b.id,
                        (fields, options, &order),
                        doc,
                        ink,
                        cx,
                    ))
                }
                Part::Chart {
                    title,
                    unit,
                    points,
                } => {
                    let (values, shown) = self.chart_values(b.id, points, &controls, &busy);
                    let cited: Vec<Cite> = points.iter().map(|p| p.1).collect();
                    card(div())
                        .child(ink.step(
                            if title.is_empty() {
                                capital(unit)
                            } else {
                                title.to_string()
                            },
                            text::TITLE2,
                            2,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        ))
                        .child(self.chart((unit, points), (&values, &shown), doc, ink, cx))
                        .child(self.cites(doc, &cited, ink, cx))
                }
                Part::Diagram {
                    title,
                    nodes,
                    edges,
                } => card(div())
                    .child(ink.step(
                        title.clone(),
                        text::TITLE2,
                        2,
                        p.text.primary,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(self.diagram(b.id, nodes, edges, doc, ink, cx)),
                Part::Image {
                    picture,
                    alt,
                    source,
                } => card(div())
                    .child(
                        div()
                            .w_full()
                            .h(z.u((PARTS_W - CARD_PAD * 2.) * 0.56))
                            .rounded(z.of(radius::PANEL))
                            .overflow_hidden()
                            .bg(p.control.fill)
                            .when_some(picture.clone(), |el, img| {
                                el.child(
                                    gpui::img(img)
                                        .size_full()
                                        .object_fit(gpui::ObjectFit::Cover),
                                )
                            }),
                    )
                    .child(ink.step(
                        alt.clone(),
                        text::CALLOUT,
                        2,
                        p.text.secondary,
                        FontWeight::NORMAL,
                    ))
                    .child(self.cites(doc, &[*source], ink, cx)),
                _ => continue,
            };
            right.push(arrive(b.id, el.into_any_element()));
        }
        if !l.charts.is_empty() {
            let mut cited = Vec::new();
            let mut charts = Vec::new();
            for b in &l.charts {
                if let Part::Chart {
                    title,
                    unit,
                    points,
                } = &b.part
                {
                    cited.extend(points.iter().map(|p| p.1));
                    let (values, shown) = self.chart_values(b.id, points, &controls, &busy);
                    charts.push((
                        b.id,
                        self.columns_chart(
                            (title, unit, points),
                            (&values, &shown),
                            pick_name.as_ref(),
                            doc,
                            ink,
                            cx,
                        ),
                    ));
                }
            }
            let id = charts.first().map_or(0, |c| c.0);
            let title = if charts.len() > 1 {
                "By the numbers"
            } else {
                ""
            };
            let el = card(div())
                .when(!title.is_empty(), |el| {
                    el.child(ink.step(title, text::TITLE2, 1, p.text.primary, FontWeight::SEMIBOLD))
                })
                .child(
                    div().flex().gap(z.u(32.)).children(
                        charts
                            .into_iter()
                            .map(|(_, c)| div().flex_1().min_w_0().child(c)),
                    ),
                )
                .child(self.source_note(doc, &cited, ink));
            right.push(arrive(id, el.into_any_element()));
        }

        let two = !right.is_empty();
        let size = self.extent.clone();
        let zoom = z.0;
        let el = div()
            .id("answer")
            .absolute()
            .left(px(frame.origin.x))
            .top(px(frame.origin.y))
            .flex()
            .items_start()
            .gap(z.u(COLUMN_GAP))
            .child(
                canvas(
                    move |b, _, _| {
                        if let Ok(mut s) = size.lock() {
                            *s = Some(Point::new(
                                f32::from(b.size.width) / zoom,
                                f32::from(b.size.height) / zoom,
                            ));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .w(z.u(LEAD_W))
                    .flex()
                    .flex_col()
                    .gap(z.u(COLUMN_GAP))
                    .children(left),
            )
            .when(two, |el| {
                el.child(
                    div()
                        .w(z.u(PARTS_W))
                        .flex()
                        .flex_col()
                        .gap(z.u(COLUMN_GAP))
                        .children(right),
                )
            })
            .into_any_element();
        (el, busy.get())
    }

    fn lead_head(&self, doc: &AnswerView, ink: &Ink) -> AnyElement {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let mut seen: Vec<Cite> = doc.blocks.iter().flat_map(|b| cited(&b.part)).collect();
        seen.sort_unstable();
        seen.dedup();
        let read = doc.sources.iter().filter(|s| s.url.is_some()).count();
        let sites = self.sites(doc, &seen);
        let marks = sites.iter().take(5).enumerate().map(|(i, (site, cites))| {
            let icon = cites
                .first()
                .and_then(|n| doc.source(*n))
                .and_then(|s| s.icon.clone())
                .map(|icon| self.icons.tune(icon, look.is_dark()));
            div()
                .flex_none()
                .p(z.u(1.5))
                .rounded_full()
                .bg(p.surface.content)
                .when(i > 0, |el| el.ml(z.u(-5.)))
                .child(ink.site_mark(icon, site, size::ICON))
        });
        let summary = match (read, sites.len()) {
            (0, _) => "Looking for sources".to_string(),
            (1, _) => "Read 1 page".to_string(),
            (n, 0 | 1) => format!("Read {n} pages"),
            (n, s) => format!("Read {n} pages, cites {s} sites"),
        };
        let working = doc.next.is_some();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(z.of(space::S12))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(z.of(space::S6))
                    .child(div().size(z.u(7.)).rounded_full().bg(if working {
                        p.accent
                    } else {
                        p.status.positive
                    }))
                    .child(ink.step(
                        if working { "Working" } else { "Answer" },
                        text::CALLOUT,
                        1,
                        p.text.tertiary,
                        FontWeight::MEDIUM,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(z.of(space::S6))
                    .child(div().flex().items_center().children(marks))
                    .child(ink.step(
                        summary,
                        text::CALLOUT,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    )),
            )
            .into_any_element()
    }

    fn figures(
        &self,
        items: &[(SharedString, SharedString, Option<Cite>)],
        doc: &AnswerView,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ink.look.palette;
        let z = ink.z;
        // A figure is a short number; words keep the size of a heading.
        let short = |v: &SharedString| v.chars().any(|c| c.is_ascii_digit()) && v.len() <= 14;
        let numbers = items.iter().all(|(_, v, _)| short(v));
        div()
            .flex()
            .gap(z.u(28.))
            .py(z.of(space::S4))
            .children(items.iter().enumerate().map(|(i, (label, value, source))| {
                let card = source.and_then(|n| doc.source(n)).and_then(|s| s.card);
                let src = *source;
                let (size, lines) = if numbers {
                    (text::LARGE_TITLE, 1)
                } else {
                    (text::TITLE2, 3)
                };
                div()
                    .id(("figure", i))
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S2))
                    .flex_1()
                    .min_w_0()
                    .when(card.is_some(), |el| el.cursor_pointer())
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        let next = if *on { src } else { None };
                        if this.hover != next {
                            this.hover = next;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if let Some(card) = card {
                            cx.emit(AnswerIntent::OpenSource(card));
                        }
                    }))
                    .child(ink.step(
                        value.clone(),
                        size,
                        lines,
                        p.text.primary,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(ink.step(
                        label.clone(),
                        text::CALLOUT,
                        2,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    ))
            }))
            .into_any_element()
    }

    /// Whether the opening still reads for other settings than these.
    fn rewritable(&self, doc: &AnswerView) -> bool {
        doc.next.is_none()
            && doc
                .blocks
                .iter()
                .any(|b| matches!(b.part, Part::Comparison { .. }))
            && doc.blocks.iter().any(|b| match b.part {
                Part::Control { value, .. } => self.written.get(&b.id).is_some_and(|w| *w != value),
                _ => false,
            })
    }

    fn banner(&self, doc: &AnswerView, ink: &Ink, cx: &mut Context<Self>) -> AnyElement {
        let p = ink.look.palette;
        let z = ink.z;
        let card = doc.card;
        let settings = doc
            .blocks
            .iter()
            .filter_map(|b| {
                let Part::Control {
                    label,
                    input,
                    value,
                } = &b.part
                else {
                    return None;
                };
                let before = *self.written.get(&b.id)?;
                if *value == before {
                    return None;
                }
                Some(match input {
                    InputKind::Choice(choices) => {
                        format!("{label} {}", choices.get(before as usize)?)
                    }
                    _ if label.contains("USD") => format!(
                        "{} {}",
                        label.trim_end_matches(" (USD)"),
                        amount(before, "USD")
                    ),
                    _ => format!("{label} {before}"),
                })
            })
            .collect::<Vec<_>>()
            .join(", ");
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(z.of(space::S8))
            .px(z.of(space::S12))
            .py(z.of(space::S6))
            .rounded(z.of(radius::BUTTON))
            .bg(p.status.warning_tint)
            .child(div().flex_1().min_w_0().child(ink.step(
                format!("Written for {settings}"),
                text::CALLOUT,
                2,
                p.text.secondary,
                FontWeight::MEDIUM,
            )))
            .child(
                Button::new("rewrite-opening", "Rewrite")
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Regular)
                    .on_click({
                        let weak = cx.weak_entity();
                        move |_, cx| {
                            let _ = weak.update(cx, |_, cx| cx.emit(AnswerIntent::Rewrite(card)));
                        }
                    }),
            )
            .into_any_element()
    }

    fn chart_values(
        &self,
        id: u16,
        points: &[(SharedString, Cite, Calc)],
        controls: &HashMap<u16, i64>,
        busy: &std::cell::Cell<bool>,
    ) -> (Vec<f32>, Vec<f32>) {
        let values: Vec<f32> = points
            .iter()
            .map(|(_, _, c)| eval(c, controls, &[]).unwrap_or(0) as f32)
            .collect();
        let shown = match self.bars.get(&id) {
            Some((from, at)) if at.elapsed() < MOVE && from.len() == values.len() => {
                busy.set(true);
                let k = ease(at.elapsed().as_secs_f32() / MOVE.as_secs_f32());
                from.iter()
                    .zip(&values)
                    .map(|(a, v)| a + (v - a) * k)
                    .collect()
            }
            _ => values.clone(),
        };
        (values, shown)
    }

    /// Options as columns, criteria as rows, the pick lit.
    fn grid(
        &self,
        (columns, rows, pick): (&[SharedString], &[Vec<Cell>], Option<usize>),
        doc: &AnswerView,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let n = columns.len().max(1);
        let label_w = if n > 4 { 120. } else { 150. };
        let tint = p.accent_tint;
        let last = rows.len();
        // A column's site: where most of its values come from.
        let site_of = |col: usize| {
            let mut counts: Vec<(Cite, usize)> = Vec::new();
            for row in rows {
                if let Some(Cell::Observed(_, c)) = row.get(col) {
                    match counts.iter_mut().find(|(n, _)| n == c) {
                        Some((_, k)) => *k += 1,
                        None => counts.push((*c, 1)),
                    }
                }
            }
            counts.into_iter().max_by_key(|c| c.1).map(|c| c.0)
        };
        let lit_col = |i: usize| pick == Some(i);
        let head = div()
            .flex()
            .items_end()
            .child(div().w(z.u(label_w)).flex_none())
            .children(columns.iter().enumerate().skip(1).map(|(i, name)| {
                let src = site_of(i);
                let source = src.and_then(|n| doc.source(n));
                let icon = source
                    .and_then(|s| s.icon.clone())
                    .map(|icon| self.icons.tune(icon, look.is_dark()));
                let site = source.map(|s| s.site.clone()).unwrap_or_default();
                div()
                    .flex_1()
                    .min_w_0()
                    .px(z.of(space::S12))
                    .pt(z.of(space::S12))
                    .pb(z.of(space::S8))
                    .when(lit_col(i), |el| el.bg(tint).rounded_t(z.of(radius::PANEL)))
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S6))
                    .when(!site.is_empty(), |el| {
                        el.child(ink.site_mark(icon, &site, size::ICON_LARGE))
                    })
                    .child(ink.step(
                        name.clone(),
                        text::TITLE3,
                        2,
                        p.text.primary,
                        FontWeight::SEMIBOLD,
                    ))
                    .when(lit_col(i), |el| {
                        el.child(ink.step("PICK", text::SUBHEAD, 1, p.link, FontWeight::SEMIBOLD))
                    })
            }));
        let body = rows.iter().enumerate().map(|(r, row)| {
            div()
                .flex()
                .items_stretch()
                .children(row.iter().enumerate().map(|(i, cell)| {
                    let (words, src, label) = match cell {
                        Cell::Label(s) | Cell::Text(s) => (s.clone(), None, i == 0),
                        Cell::Observed(s, c) => (s.clone(), Some(*c), i == 0),
                        Cell::Calc(f) => (
                            eval(f, &HashMap::new(), &[])
                                .map_or("—".into(), |n| amount(n, "").into()),
                            None,
                            i == 0,
                        ),
                    };
                    let card = src.and_then(|n| doc.source(n)).and_then(|s| s.card);
                    let lit = src.is_some() && self.hover == src;
                    div()
                        .id(("cell", (r * 16 + i) as u64))
                        .min_w_0()
                        .px(z.of(space::S12))
                        .py(z.of(space::S8))
                        .border_t_1()
                        .border_color(p.separator)
                        .when(i == 0, |el| el.w(z.u(label_w)).flex_none().pl_0())
                        .when(i > 0, |el| el.flex_1())
                        .when(lit_col(i), |el| el.bg(tint))
                        .when(lit_col(i) && r + 1 == last, |el| {
                            el.rounded_b(z.of(radius::PANEL))
                        })
                        .when(lit, |el| el.bg(p.control.fill))
                        .when(card.is_some(), |el| el.cursor_pointer())
                        .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                            let next = if *on { src } else { None };
                            if this.hover != next && (*on || this.hover == src) {
                                this.hover = next;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if let Some(card) = card {
                                cx.emit(AnswerIntent::OpenSource(card));
                            }
                        }))
                        .child(ink.step(
                            words,
                            if label { text::CALLOUT } else { text::BODY },
                            3,
                            if label {
                                p.text.tertiary
                            } else {
                                p.text.primary
                            },
                            if label || !lit_col(i) {
                                FontWeight::NORMAL
                            } else {
                                FontWeight::MEDIUM
                            },
                        ))
                }))
        });
        div()
            .flex()
            .flex_col()
            .child(head)
            .children(body)
            .into_any_element()
    }

    /// Up to six values as columns, the chosen option lit.
    fn columns_chart(
        &self,
        (title, unit, points): (&SharedString, &SharedString, &[(SharedString, Cite, Calc)]),
        (values, shown): (&[f32], &[f32]),
        pick: Option<&SharedString>,
        doc: &AnswerView,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let hi = values
            .iter()
            .chain(shown)
            .fold(0f32, |m, v| m.max(*v))
            .max(1.);
        let tall = 132.;
        let chosen = |label: &str| {
            pick.is_some_and(|p| {
                let (a, b) = (p.to_lowercase(), label.to_lowercase());
                a.contains(&b) || b.contains(&a)
            })
        };
        div()
            .flex()
            .flex_col()
            .gap(z.of(space::S8))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(z.of(space::S2))
                    .child(ink.step(
                        if title.is_empty() {
                            capital(unit)
                        } else {
                            title.to_string()
                        },
                        text::BODY,
                        1,
                        p.text.primary,
                        FontWeight::SEMIBOLD,
                    ))
                    .when(!title.is_empty() && !unit.is_empty(), |el| {
                        el.child(ink.step(
                            capital(unit),
                            text::CALLOUT,
                            1,
                            p.text.tertiary,
                            FontWeight::NORMAL,
                        ))
                    }),
            )
            .child(
                div()
                    .h(z.u(tall + 22.))
                    .flex()
                    .items_end()
                    .gap(z.of(space::S12))
                    .children(points.iter().enumerate().zip(values.iter().zip(shown)).map(
                        |((n, (label, src, _)), (v, s))| {
                            let src = *src;
                            let card = doc.source(src).and_then(|s| s.card);
                            let lit = self.hover == Some(src);
                            let h = (s.max(0.) / hi * tall).max(3.);
                            let on = chosen(label) || (pick.is_none() && n == 0 && false);
                            div()
                                .id(("column", (src as u64) << 8 | n as u64))
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(z.of(space::S4))
                                .when(card.is_some(), |el| el.cursor_pointer())
                                .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                                    let next = on.then_some(src);
                                    if this.hover != next && (*on || this.hover == Some(src)) {
                                        this.hover = next;
                                        cx.notify();
                                    }
                                }))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    if let Some(card) = card {
                                        cx.emit(AnswerIntent::OpenSource(card));
                                    }
                                }))
                                .child(ink.step(
                                    amount(v.round() as i64, unit),
                                    text::CALLOUT,
                                    1,
                                    p.text.primary,
                                    FontWeight::SEMIBOLD,
                                ))
                                .child(
                                    div()
                                        .w(z.u(34.))
                                        .h(z.u(h))
                                        .rounded_t(z.of(radius::CONTROL))
                                        .bg(if on || lit {
                                            p.accent
                                        } else {
                                            p.control.border
                                        }),
                                )
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap(z.of(space::S12))
                    .border_t_1()
                    .border_color(p.separator)
                    .pt(z.of(space::S6))
                    .children(points.iter().map(|(label, _, _)| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_center()
                            .child(ink.step(
                                label.clone(),
                                text::SUBHEAD,
                                2,
                                if chosen(label) {
                                    p.text.primary
                                } else {
                                    p.text.secondary
                                },
                                FontWeight::MEDIUM,
                            ))
                    })),
            )
            .into_any_element()
    }

    /// Where the numbers came from, as one quiet line.
    fn source_note(&self, doc: &AnswerView, cited: &[Cite], ink: &Ink) -> AnyElement {
        let p = ink.look.palette;
        let sites: Vec<String> = self
            .sites(doc, cited)
            .into_iter()
            .map(|(s, _)| s.to_string())
            .collect();
        ink.step(
            if sites.is_empty() {
                String::new()
            } else {
                format!("From {}", sites.join(", "))
            },
            text::CALLOUT,
            2,
            p.text.tertiary,
            FontWeight::NORMAL,
        )
    }

    /// Boxes in columns by how far along they are, joined left to right.
    fn diagram(
        &self,
        id: u16,
        nodes: &[Node],
        edges: &[(usize, usize, SharedString)],
        doc: &AnswerView,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let n = nodes.len();
        // Each node sits one column after the furthest node leading to it.
        let mut depth = vec![0usize; n];
        for _ in 0..n {
            for &(a, b, _) in edges {
                if a < n && b < n && depth[b] < depth[a] + 1 && depth[a] + 1 < n {
                    depth[b] = depth[a] + 1;
                }
            }
        }
        let cols = depth.iter().max().map_or(1, |d| d + 1);
        let mut rows = vec![0usize; cols];
        let mut slot = vec![(0usize, 0usize); n];
        for (i, d) in depth.iter().enumerate() {
            slot[i] = (*d, rows[*d]);
            rows[*d] += 1;
        }
        let tallest = rows.iter().copied().max().unwrap_or(1);
        let inner = PARTS_W - CARD_PAD * 2.;
        let (gap_x, w) = if cols > 1 {
            let gap = ((inner - cols as f32 * NODE_W) / (cols - 1) as f32).clamp(32., 140.);
            (
                gap,
                ((inner - gap * (cols - 1) as f32) / cols as f32).clamp(96., 220.),
            )
        } else {
            (0., NODE_W.max(inner * 0.5))
        };
        let gap_y = 16.;
        let height = tallest as f32 * (NODE_H + gap_y) - gap_y;
        let at = |i: usize| {
            let (c, r) = slot[i];
            let count = rows[c] as f32;
            let top = (height - (count * (NODE_H + gap_y) - gap_y)) / 2.;
            Point::new(c as f32 * (w + gap_x), top + r as f32 * (NODE_H + gap_y))
        };
        let lines: Vec<(Point, Point)> = edges
            .iter()
            .filter(|(a, b, _)| *a < n && *b < n)
            .map(|&(a, b, _)| {
                let (pa, pb) = (at(a), at(b));
                (
                    Point::new(pa.x + w, pa.y + NODE_H / 2.),
                    Point::new(pb.x, pb.y + NODE_H / 2.),
                )
            })
            .collect();
        let paint = curves(lines, z.0, p.control.border);
        let labels = edges
            .iter()
            // A word on a link only where it fits between neighbours.
            .filter(|(a, b, l)| {
                *a < n && *b < n && !l.is_empty() && gap_x >= 72. && depth[*b] == depth[*a] + 1
            })
            .map(|(a, b, label)| {
                let (pa, pb) = (at(*a), at(*b));
                let x = (pa.x + w + pb.x) / 2.;
                let y = (pa.y + pb.y) / 2. + NODE_H / 2.;
                let lw = gap_x - 8.;
                div()
                    .absolute()
                    .left(z.u(x - lw / 2.))
                    .top(z.u(y - 18.))
                    .w(z.u(lw))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(z.of(space::S4))
                            .rounded(z.of(radius::SMALL))
                            .bg(p.surface.content)
                            .child(ink.step(
                                label.clone(),
                                text::SUBHEAD,
                                1,
                                p.text.tertiary,
                                FontWeight::NORMAL,
                            )),
                    )
            });
        let boxes = nodes.iter().enumerate().map(|(i, node)| {
            let pt = at(i);
            let src = node.source;
            let card = src.and_then(|s| doc.source(s)).and_then(|s| s.card);
            let lit = src.is_some() && self.hover == src;
            let icon = src
                .and_then(|s| doc.source(s))
                .and_then(|s| s.icon.clone())
                .map(|icon| self.icons.tune(icon, look.is_dark()));
            let site = src
                .and_then(|s| doc.source(s))
                .map(|s| s.site.clone())
                .unwrap_or_default();
            div()
                .id(("node", (id as u64) << 8 | i as u64))
                .absolute()
                .left(z.u(pt.x))
                .top(z.u(pt.y))
                .w(z.u(w))
                .h(z.u(NODE_H))
                .px(z.of(space::S8))
                .rounded(z.of(radius::PANEL))
                .bg(if lit {
                    p.accent_tint
                } else {
                    p.surface.content
                })
                .border_1()
                .border_color(if depth[i] == 0 {
                    p.control.border
                } else {
                    p.separator
                })
                .shadow(look.depth(Elevation::Flat))
                .flex()
                .items_center()
                .gap(z.of(space::S6))
                .when(card.is_some(), |el| el.cursor_pointer())
                .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                    let next = if *on { src } else { None };
                    if this.hover != next && (*on || this.hover == src) {
                        this.hover = next;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |_, _, _, cx| {
                    if let Some(card) = card {
                        cx.emit(AnswerIntent::OpenSource(card));
                    }
                }))
                .when(!site.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_none()
                            .child(ink.site_mark(icon, &site, size::ICON_SMALL)),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(ink.step(
                            node.label.clone(),
                            text::CALLOUT,
                            2,
                            p.text.primary,
                            FontWeight::SEMIBOLD,
                        ))
                        .when(!node.note.is_empty(), |el| {
                            el.child(ink.step(
                                node.note.clone(),
                                text::SUBHEAD,
                                1,
                                p.text.tertiary,
                                FontWeight::NORMAL,
                            ))
                        }),
                )
        });
        div()
            .relative()
            .w(z.u(inner))
            .h(z.u(height))
            .child(paint)
            .children(labels)
            .children(boxes)
            .into_any_element()
    }

    fn plan(
        &self,
        id: u16,
        (title, days, items, tasks): (&SharedString, bool, &[(SharedString, Cite)], bool),
        doc: &AnswerView,
        ink: &Ink,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = ink.look.palette;
        let z = ink.z;
        let cited: Vec<Cite> = items.iter().map(|i| i.1).collect();
        let made = self.made.contains(&id);
        let card = doc.card;
        div()
            .flex()
            .flex_col()
            .gap(z.of(space::S8))
            .child(ink.step(
                if title.is_empty() {
                    if days { "Day by day" } else { "Steps" }.into()
                } else {
                    title.clone()
                },
                text::TITLE2,
                2,
                p.text.primary,
                FontWeight::SEMIBOLD,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .children(items.iter().enumerate().map(|(i, (item, src))| {
                        let src = *src;
                        div()
                            .id(("plan-item", (id as u64) << 8 | i as u64))
                            .flex()
                            .items_baseline()
                            .gap(z.of(space::S12))
                            .py(z.of(space::S8))
                            .when(i > 0, |el| el.border_t_1().border_color(p.separator))
                            .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                                let next = on.then_some(src);
                                if this.hover != next && (*on || this.hover == Some(src)) {
                                    this.hover = next;
                                    cx.notify();
                                }
                            }))
                            .child(
                                div()
                                    .w(z.u(if days { 52. } else { 22. }))
                                    .flex_none()
                                    .child(if tasks && !days {
                                        div()
                                            .size(z.u(14.))
                                            .rounded_full()
                                            .border_1()
                                            .border_color(if made {
                                                p.status.positive
                                            } else {
                                                p.control.border
                                            })
                                            .into_any_element()
                                    } else {
                                        ink.step(
                                            if days {
                                                format!("Day {}", i + 1)
                                            } else {
                                                format!("{}", i + 1)
                                            },
                                            text::CALLOUT,
                                            1,
                                            p.text.tertiary,
                                            FontWeight::MEDIUM,
                                        )
                                    }),
                            )
                            .child(div().flex_1().min_w_0().child(ink.step(
                                item.clone(),
                                text::BODY,
                                4,
                                p.text.primary,
                                FontWeight::NORMAL,
                            )))
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(z.of(space::S12))
                    .child(self.cites(doc, &cited, ink, cx))
                    .when(tasks, |el| {
                        el.child(
                            Button::new(
                                ("make-tasks", id as u64),
                                if made { "Added to Tasks" } else { "Make tasks" },
                            )
                            .kind(if made {
                                ButtonKind::Ghost
                            } else {
                                ButtonKind::Primary
                            })
                            .size(ButtonSize::Regular)
                            .disabled(made)
                            .on_click({
                                let weak = cx.weak_entity();
                                move |_, cx| {
                                    let _ = weak.update(cx, |l, cx| {
                                        if l.made.insert(id) {
                                            cx.emit(AnswerIntent::Tasks(card, id));
                                            cx.notify();
                                        }
                                    });
                                }
                            }),
                        )
                    }),
            )
            .into_any_element()
    }

    /// Every page read, each once: its site, its title, and what it is now.
    fn sources_card(&self, doc: &AnswerView, ink: &Ink, cx: &mut Context<Self>) -> AnyElement {
        let look = ink.look;
        let p = look.palette;
        let z = ink.z;
        let mut seen: Vec<&str> = Vec::new();
        let list: Vec<(Cite, &Source)> = doc
            .sources
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let url = s.url.as_deref()?;
                let key = url.trim_end_matches('/');
                if seen.contains(&key) {
                    return None;
                }
                seen.push(key);
                Some((i as Cite + 1, s))
            })
            .collect();
        let shown = list.len().min(10);
        div()
            .w_full()
            .pt(z.of(space::S12))
            .border_t_1()
            .border_color(p.separator)
            .flex()
            .flex_col()
            .gap(z.of(space::S4))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pb(z.of(space::S6))
                    .child(ink.step(
                        "Sources",
                        text::CALLOUT,
                        1,
                        p.text.tertiary,
                        FontWeight::MEDIUM,
                    ))
                    .child(ink.step(
                        match list.len() {
                            0 => "None read yet".to_string(),
                            1 => "1 page".to_string(),
                            n => format!("{n} pages"),
                        },
                        text::CALLOUT,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    )),
            )
            .children(list.into_iter().take(shown).map(|(n, s)| {
                let icon = s
                    .icon
                    .clone()
                    .map(|icon| self.icons.tune(icon, look.is_dark()));
                let lit = self.hover == Some(n);
                let card = s.card;
                let url = s.url.clone();
                let open = s.live;
                div()
                    .id(("source", n as u64))
                    .flex()
                    .items_center()
                    .gap(z.of(space::S8))
                    .h(z.u(30.))
                    .mx(z.of(-space::S6))
                    .px(z.of(space::S6))
                    .rounded(z.of(radius::CONTROL))
                    .cursor_pointer()
                    .when(lit, |el| el.bg(p.control.fill))
                    .hover(|el| el.bg(p.control.fill))
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        let next = on.then_some(n);
                        if this.hover != next && (*on || this.hover == Some(n)) {
                            this.hover = next;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |_, _, _, cx| match (card, open, &url) {
                        (Some(card), true, _) => cx.emit(AnswerIntent::OpenSource(card)),
                        (Some(card), false, Some(url)) => {
                            cx.emit(AnswerIntent::OpenRead(card, url.to_string()))
                        }
                        _ => {}
                    }))
                    .child(
                        div()
                            .flex_none()
                            .child(ink.site_mark(icon, &s.site, size::ICON_SMALL)),
                    )
                    .child(div().w(z.u(112.)).flex_none().child(ink.step(
                        s.site.clone(),
                        text::CALLOUT,
                        1,
                        p.text.tertiary,
                        FontWeight::NORMAL,
                    )))
                    .child(div().flex_1().min_w_0().child(ink.step(
                        s.title.clone(),
                        text::BODY,
                        1,
                        p.text.secondary,
                        FontWeight::NORMAL,
                    )))
                    .when(open, |el| {
                        el.child(ink.step(
                            "On canvas",
                            text::SUBHEAD,
                            1,
                            p.text.tertiary,
                            FontWeight::NORMAL,
                        ))
                    })
            }))
            .into_any_element()
    }
}
