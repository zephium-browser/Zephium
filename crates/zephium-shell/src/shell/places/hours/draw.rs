use super::super::act;
use super::*;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement, Styled,
};
use zephium_ui::{
    parts::{inline, Button, ButtonKind, ButtonSize, Typed as _},
    sign::Sign,
    tokens::{radius, size, space, text, ActiveLook as _},
};

fn duration(ms: i64) -> String {
    let m = ms / 60000;
    match m {
        0 if ms > 0 => "<1m".into(),
        0..60 => format!("{m}m"),
        _ if m % 60 == 0 => format!("{}h", m / 60),
        _ => format!("{}h {}m", m / 60, m % 60),
    }
}
fn choice(id: &'static str, label: &'static str, on: bool) -> Button {
    Button::new(id, label)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
        .on(on)
}
fn row() -> gpui::Div {
    div().flex().items_center().gap(space::s6())
}
fn stack() -> gpui::Div {
    div().flex().flex_col().gap(space::s12()).min_w_0()
}
impl Shell {
    pub(in crate::shell::places) fn render_hours(
        &mut self,
        width: Pixels,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.places.hours.loaded {
            self.hours_query(cx)
        }
        let entry = self.line("Site to pause", Self::add_site, w, cx);
        let look = cx.look();
        let h = &self.places.hours;
        let wide = width >= size::menu_wide() * 3. + space::s32();
        let heading = row()
            .child(div().step(text::title()).flex_1().child("Time"))
            .child(choice("day", "Day", !h.week).on_press(act(cx, |s, _, cx| s.period(false, cx))))
            .child(choice("week", "Week", h.week).on_press(act(cx, |s, _, cx| s.period(true, cx))))
            .child(
                Button::icon(
                    "beside-time",
                    if self.places.beside {
                        Sign::Open
                    } else {
                        Sign::Split
                    },
                    "Toggle split view",
                )
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
                .on_press(act(cx, |s, _, cx| s.split_panel(cx))),
            );
        let mut content = stack()
            .w_full()
            .max_w(size::menu_wide() * 4.)
            .gap(space::s24())
            .child(heading);
        if h.failed {
            content = content.child(row().child("Couldn’t load Time").child(
                choice("retry", "Try again", false).on_press(act(cx, |s, _, cx| s.hours_query(cx))),
            ));
        } else if h.data.report.buckets.is_empty() {
            content = content.child("Reading time…");
        } else {
            let report = self.report_column(cx);
            let options = &h.data.options;
            let mut focus = stack().child(div().step(text::heading()).child("Focus"));
            if let Some(line) = self.focus_status() {
                focus = focus.child(div().step(text::lead()).child(line)).child(
                    Button::new("stop", "End focus").on_press(act(cx, |s, _, cx| s.end_focus(cx))),
                );
            } else {
                let minutes = h.minutes.unwrap_or(25);
                let mut lengths = row();
                for (id, name, n) in [
                    ("short", "15 min", 15),
                    ("medium", "25 min", 25),
                    ("long", "45 min", 45),
                ] {
                    lengths = lengths.child(choice(id, name, n == minutes).on_press(act(
                        cx,
                        move |s, _, cx| {
                            s.places.hours.minutes = Some(n);
                            cx.notify()
                        },
                    )));
                }
                let name = &self.store.state.canvas.workspace.name;
                focus = focus
                    .child(div().one_line().text_color(look.ink.secondary).child(
                        if name.is_empty() {
                            "This workspace".to_owned()
                        } else {
                            name.clone()
                        },
                    ))
                    .child(lengths)
                    .child(
                        Button::new("start", "Start focus")
                            .kind(ButtonKind::Main)
                            .on_press(act(cx, move |s, _, cx| s.start_focus(minutes, None, cx))),
                    )
                    .child(
                        row()
                            .child(div().flex_1().child("Repeat with breaks"))
                            .child(
                                choice(
                                    "breaks",
                                    if options.breaks { "On" } else { "Off" },
                                    options.breaks,
                                )
                                .on_press(act(cx, |s, _, cx| {
                                    s.change_options(|o| o.breaks = !o.breaks, cx)
                                })),
                            ),
                    );
            }
            focus = focus.child(
                row().child(div().flex_1().child("Daily goal")).child(
                    Button::new(
                        "goal",
                        options
                            .goal
                            .map_or("Off".to_string(), |m| duration(i64::from(m) * 60000)),
                    )
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, _, cx| {
                        s.change_options(
                            |o| {
                                o.goal = match o.goal {
                                    None => Some(30),
                                    Some(30) => Some(60),
                                    Some(60) => Some(120),
                                    _ => None,
                                }
                            },
                            cx,
                        )
                    })),
                ),
            );
            if let Some(goal) = options.goal {
                focus = focus.child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.secondary)
                        .child(format!(
                            "{} of {} today",
                            duration(h.data.focused_today),
                            duration(i64::from(goal) * 60000)
                        )),
                );
            }
            focus = focus
                .child(
                    div()
                        .mt(space::s12())
                        .step(text::label())
                        .child("Paused during focus"),
                )
                .child(
                    row()
                        .child(div().flex_1().min_w_0().child(inline::line(
                            &entry,
                            "Site to pause",
                            FontWeight::NORMAL,
                        )))
                        .child(
                            Button::icon("add-site", Sign::Add, "Pause site")
                                .kind(ButtonKind::Bare)
                                .on_press(act(cx, |s, w, cx| s.add_site(false, w, cx))),
                        ),
                );
            for (i, site) in options.shut.iter().cloned().enumerate() {
                focus = focus.child(
                    row()
                        .child(div().flex_1().one_line().child(site.clone()))
                        .child(
                            Button::icon(("drop-site", i), Sign::Close, "Remove site")
                                .kind(ButtonKind::Bare)
                                .size(ButtonSize::Small)
                                .on_press(act(cx, move |s, _, cx| {
                                    s.change_options(|o| o.shut.retain(|v| *v != site), cx)
                                })),
                        ),
                );
            }
            content = content.child(
                div()
                    .flex()
                    .gap(space::s32())
                    .when(!wide, |el| el.flex_col())
                    .child(report.when(wide, |el| el.flex_1()))
                    .child(focus.when(wide, |el| el.w(size::menu_wide()).flex_none())),
            );
        }
        div()
            .id("time")
            .size_full()
            .overflow_y_scroll()
            .step(text::body())
            .child(
                div()
                    .flex()
                    .justify_center()
                    .px(if wide { space::s32() } else { space::s16() })
                    .pb(space::s32() * 3.)
                    .child(content),
            )
            .into_any_element()
    }
    fn period(&mut self, week: bool, cx: &mut Context<Self>) {
        let h = &mut self.places.hours;
        h.week = week;
        h.selected = None;
        self.hours_query(cx);
    }
    fn report_column(&self, cx: &mut Context<Self>) -> gpui::Div {
        let look = cx.look();
        let h = &self.places.hours;
        let data = &h.data;
        let values = data
            .report
            .buckets
            .iter()
            .map(|b| b.browse_ms + b.work_ms)
            .collect::<Vec<_>>();
        let peak = values.iter().copied().max().unwrap_or_default().max(1);
        let total = values.iter().sum::<i64>();
        let difference = total - data.last_week;
        let comparison = if data.last_week == 0 {
            "No time recorded last week".to_owned()
        } else if difference == 0 {
            "Same as last week".into()
        } else {
            format!(
                "{} {} than last week",
                duration(difference.abs()),
                if difference > 0 { "more" } else { "less" }
            )
        };
        let height = space::s32() * 4.;
        let mut bars = div().flex().h(height).w_full().items_end();
        let mut labels = div()
            .flex()
            .w_full()
            .step(text::small())
            .text_color(look.ink.tertiary);
        let first = super::super::week_start() as usize;
        for (i, ms) in values.iter().copied().enumerate() {
            let color = if h.selected == Some(i as u32) {
                look.ink.primary
            } else if ms == 0 {
                look.ink.faint
            } else {
                look.ink.secondary
            };
            bars = bars.child(
                div()
                    .id(("hour", i))
                    .h_full()
                    .flex_1()
                    .flex()
                    .items_end()
                    .px(if h.week { space::s6() } else { space::s2() })
                    .child(
                        div()
                            .rounded(radius::row())
                            .w_full()
                            .h((height * (ms as f32 / peak as f32)).max(space::s4()))
                            .bg(color),
                    )
                    .on_hover(cx.listener(move |s, on: &bool, _, cx| {
                        let h = &mut s.places.hours;
                        if *on || h.selected == Some(i as u32) {
                            h.selected = on.then_some(i as u32);
                            s.hours_query(cx);
                            cx.notify();
                        }
                    })),
            );
            if h.week || i % 6 == 0 {
                let label = if h.week {
                    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][(first + i) % 7].to_owned()
                } else {
                    format!("{i}:00")
                };
                labels = labels.child(
                    div()
                        .flex_1()
                        .when(h.week, |el| el.text_center())
                        .child(label),
                )
            }
        }
        let mut column = stack()
            .child(div().step(text::display()).child(duration(total)))
            .child(div().text_color(look.ink.secondary).child(comparison))
            .child(bars)
            .child(labels);
        if let Some(i) = h.selected {
            let name = if h.week {
                [
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                    "Sunday",
                ][(first + i as usize) % 7]
                    .to_owned()
            } else {
                format!("{i}:00 – {}:00", i + 1)
            };
            if let Some(ms) = values.get(i as usize) {
                column = column.child(format!("{name}    {}", duration(*ms)))
            }
        }
        for (name, items) in [
            ("Workspaces", data.workspaces.clone()),
            (
                "Sites",
                data.report
                    .sites
                    .iter()
                    .map(|s| (s.site.clone(), s.spent_ms))
                    .collect(),
            ),
        ] {
            column = column.child(div().mt(space::s12()).step(text::heading()).child(name));
            if items.is_empty() {
                column = column.child(
                    div()
                        .text_color(look.ink.tertiary)
                        .child("No time recorded"),
                )
            }
            for (label, ms) in items {
                column = column.child(
                    row()
                        .child(div().flex_1().one_line().child(label))
                        .child(div().text_color(look.ink.secondary).child(duration(ms))),
                );
            }
        }
        column
    }
}
