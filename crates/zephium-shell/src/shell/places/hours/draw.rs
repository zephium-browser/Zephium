use super::super::act;
use super::*;
use gpui::{
    div, AnyElement, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled,
};
use zephium_ui::{
    parts::{
        inline, Body, Button, ButtonKind, ButtonSize, Lead, Menu, MenuButton, MenuItem, Opens,
        Segment, Segmented, Switch, Typed as _,
    },
    sign::Sign,
    tokens::{line, radius, size, space, text, ActiveLook as _},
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
        let keyboard = self
            .places
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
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
            let report = self.chart(cx);
            let lists = self.breakdown(cx);
            let options = &h.data.options;
            let mut focus = stack().child(div().step(text::label()).child("Focus"));
            if let Some(line) = self.focus_status() {
                focus = focus.child(div().child(line)).child(
                    row()
                        .flex_wrap()
                        .child(
                            Button::new(
                                "pause-round",
                                if self.focus_paused() {
                                    "Resume"
                                } else {
                                    "Pause"
                                },
                            )
                            .on_press(act(cx, |s, _, cx| s.toggle_focus(cx))),
                        )
                        .child(
                            Button::new("stop", "End focus")
                                .on_press(act(cx, |s, _, cx| s.end_focus(cx))),
                        ),
                );
            } else {
                let chosen = match (h.custom.is_some(), h.minutes) {
                    (true, _) => 3,
                    (_, Some(15)) => 0,
                    (_, Some(45)) => 2,
                    _ => 1,
                };
                let weak = cx.weak_entity();
                let lengths = Segmented::new(
                    "focus-length",
                    "Minutes",
                    ["15", "25", "45", "Other"].map(Segment::new).to_vec(),
                    chosen,
                )
                .on_change(move |i, w, cx| {
                    let _ = weak.update(cx, |s, cx| {
                        s.set_minutes([15, 25, 45].get(i).copied(), w, cx)
                    });
                });
                let name = &self.store.state.canvas.workspace.name;
                focus =
                    focus
                        .child(div().one_line().text_color(look.ink.secondary).child(
                            if name.is_empty() {
                                "This workspace".to_owned()
                            } else {
                                name.clone()
                            },
                        ))
                        .child(row().child(lengths))
                        .children(h.custom.as_ref().map(|(input, _)| {
                            inline::line(input, "Focus minutes", FontWeight::NORMAL)
                        }))
                        .child(
                            Button::new(
                                "start",
                                if h.custom.is_some() {
                                    "Start focus".to_string()
                                } else {
                                    format!("Start {} min focus", h.minutes.unwrap_or(25))
                                },
                            )
                            .kind(ButtonKind::Main)
                            .on_press(act(cx, |s, _, cx| s.begin_round(cx))),
                        )
                        .child(
                            row()
                                .child(div().flex_1().child("Repeat with breaks"))
                                .child(
                                    Switch::new("breaks", "Repeat with breaks", options.breaks)
                                        .on_change({
                                            let weak = cx.weak_entity();
                                            move |on, _, cx| {
                                                let _ = weak.update(cx, |s, cx| {
                                                    s.change_options(|o| o.breaks = on, cx)
                                                });
                                            }
                                        }),
                                ),
                        );
            }
            let goal = options.goal.map(|n| i64::from(n) * 60000);
            let choices = [None, Some(30), Some(60), Some(120)]
                .into_iter()
                .enumerate()
                .map(|(i, n)| {
                    let item = MenuItem::new(
                        ("goal", i),
                        n.map_or("Off".into(), |v| duration(i64::from(v) * 60000)),
                    )
                    .on_press(act(cx, move |s, _, cx| {
                        s.change_options(|o| o.goal = n, cx)
                    }));
                    if options.goal == n {
                        item.ticked()
                    } else {
                        item
                    }
                })
                .collect();
            let progress = goal.map_or("Off".into(), |ms| {
                format!("{} of {}", duration(h.data.focused_today), duration(ms))
            });
            focus = focus.child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .child("Daily goal")
                    .child(
                        Opens::new(
                            "goals",
                            move |open, press| {
                                MenuButton::new("goal", progress)
                                    .size(ButtonSize::Small)
                                    .open(open)
                                    .on_press(move |w, cx| press(w, cx))
                            },
                            Body::Menu(Menu::new("goal-options", size::menu_wide()).group(choices)),
                        )
                        .anchor(gpui::Anchor::TopRight),
                    ),
            );
            if let Some(ms) = goal {
                focus = focus.child(div().h(line::edge()).bg(look.ink.faint).child(
                    div().h_full().bg(look.ink.primary).w(gpui::relative(
                        (h.data.focused_today as f32 / ms as f32).clamp(0., 1.),
                    )),
                ));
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
            content = if wide {
                content.child(
                    div()
                        .flex()
                        .gap(space::s32())
                        .child(stack().flex_1().child(report).child(lists))
                        .child(focus.w(size::menu_wide()).flex_none()),
                )
            } else {
                content.child(report).child(focus).child(lists)
            };
        }
        div()
            .id("time")
            .track_focus(&keyboard)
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
        h.reopen();
        h.data.report.buckets.clear();
        self.hours_query(cx);
        cx.notify()
    }
}

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

fn insight(data: &Overview, values: &[i64], total: i64) -> Option<String> {
    if total < 60000 {
        return None;
    }
    if let Some((name, ms)) = data
        .workspaces
        .first()
        .filter(|(name, ms)| !name.is_empty() && *ms > total / 2)
    {
        return Some(format!("{} on {name}.", duration(*ms)));
    }
    if data.last_week > 0 && (total - data.last_week).abs() >= 60000 {
        return Some(format!(
            "{} {} than this time last week.",
            duration((total - data.last_week).abs()),
            if total > data.last_week {
                "more"
            } else {
                "less"
            }
        ));
    }
    (values.len() == 24 && values[..12].iter().sum::<i64>() > total / 2)
        .then(|| "Most of this time was before noon.".into())
}
impl Shell {
    fn chart(&self, cx: &mut Context<Self>) -> gpui::Div {
        let look = cx.look();
        let h = &self.places.hours;
        let values: Vec<_> = h
            .data
            .report
            .buckets
            .iter()
            .map(|b| b.browse_ms + b.work_ms)
            .collect();
        let peak = values.iter().copied().max().unwrap_or_default();
        let total = values.iter().sum::<i64>();
        let mut column = stack()
            .child(div().step(text::display()).child(duration(total)))
            .children(
                insight(&h.data, &values, total)
                    .map(|sentence| div().text_color(look.ink.secondary).child(sentence)),
            );
        if peak == 0 {
            return column.child(
                div()
                    .text_color(look.ink.tertiary)
                    .child("No time recorded"),
            );
        }
        let (start, end) = if h.week {
            (0, values.len())
        } else {
            (
                values
                    .iter()
                    .position(|v| *v > 0)
                    .unwrap_or_default()
                    .saturating_sub(1),
                (values.iter().rposition(|v| *v > 0).unwrap_or_default() + 2).min(values.len()),
            )
        };
        let height = space::s32() * 3.;
        let mut bars = div().flex().relative().h(height).w_full().items_end();
        let mut labels = div()
            .flex()
            .w_full()
            .step(text::small())
            .text_color(look.ink.tertiary);
        let first = super::super::week_start() as usize;
        let average = total / ((self.today().weekday() as usize + 7 - first) % 7 + 1) as i64;
        let mut caption = if h.week {
            format!("Daily average   {}", duration(average))
        } else {
            String::new()
        };
        for (i, &ms) in values.iter().enumerate().take(end).skip(start) {
            let at = i as u32;
            let selected = h.selected == Some(at);
            let name = if h.week {
                DAYS[(first + i) % 7].to_owned()
            } else {
                format!("{i}:00 – {}:00", i + 1)
            };
            let says = format!("{name}    {}", duration(ms));
            if selected {
                caption = says.clone()
            }
            let color = if selected {
                look.ink.primary
            } else if ms == 0 {
                look.ink.faint
            } else {
                look.ink.secondary
            };
            bars = bars.child(
                div()
                    .id(("hour", i))
                    .role(gpui::Role::Button)
                    .aria_label(says)
                    .aria_selected(selected)
                    .tab_index(0)
                    .focus_visible(|e| e.bg(look.fill.quiet))
                    .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                        let next = match e.keystroke.key.as_str() {
                            "left" => Some(
                                s.places
                                    .hours
                                    .selected
                                    .unwrap_or(at)
                                    .saturating_sub(1)
                                    .max(start as u32),
                            ),
                            "right" => Some(
                                (s.places.hours.selected.unwrap_or(at) + 1).min((end - 1) as u32),
                            ),
                            "enter" | "space" => (s.places.hours.pinned != Some(at)).then_some(at),
                            "escape" => None,
                            _ => return,
                        };
                        s.places.hours.pinned = next;
                        s.choose_hour(next, cx);
                        w.prevent_default();
                        cx.stop_propagation();
                    }))
                    .cursor_pointer()
                    .h_full()
                    .flex_1()
                    .flex()
                    .items_end()
                    .justify_center()
                    .child(
                        div()
                            .rounded(radius::row())
                            .w(gpui::relative(0.74))
                            .max_w(size::control_l())
                            .bg(color)
                            .h((height * (ms as f32 / peak as f32)).max(line::edge())),
                    )
                    .on_hover(cx.listener(move |s, on: &bool, _, cx| {
                        let h = &s.places.hours;
                        if *on {
                            s.choose_hour(Some(at), cx)
                        } else if h.selected == Some(at) {
                            s.choose_hour(h.pinned, cx)
                        }
                    }))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let h = &mut s.places.hours;
                        let pick = (h.pinned != Some(at)).then_some(at);
                        h.pinned = pick;
                        s.choose_hour(pick, cx)
                    })),
            );
            let label = if h.week {
                DAYS[(first + i) % 7][..2].to_owned()
            } else if (i - start) % (end - start).div_ceil(5) == 0 {
                format!("{i}")
            } else {
                String::new()
            };
            labels = labels.child(div().min_w_0().flex_1().text_center().child(label))
        }
        if h.week {
            bars = bars.child(
                div()
                    .absolute()
                    .left_0()
                    .w_full()
                    .bottom(height * (average as f32 / peak as f32).min(1.))
                    .h(line::edge())
                    .bg(look.ink.primary),
            );
        }
        column = column.child(bars).child(labels).child(
            div()
                .h(text::small().line)
                .step(text::small())
                .text_color(look.ink.secondary)
                .child(caption),
        );
        column
    }
    fn breakdown(&self, cx: &mut Context<Self>) -> gpui::Div {
        let look = cx.look();
        let h = &self.places.hours;
        // Keep the previous rows in place until the requested slice arrives.
        let pending = h.selected.is_some() && h.read.is_some();
        let data = h.detail.as_ref().unwrap_or(&h.data);
        let total = h
            .selected
            .and_then(|i| data.report.buckets.get(i as usize))
            .map_or_else(
                || {
                    data.report
                        .buckets
                        .iter()
                        .map(|b| b.work_ms + b.browse_ms)
                        .sum::<i64>()
                },
                |b| b.work_ms + b.browse_ms,
            )
            .max(1);
        let mut lists = stack().gap(space::s24()).opacity(if pending {
            zephium_ui::tokens::opacity::disabled()
        } else {
            1.
        });
        for sites in [false, true] {
            let mut list =
                stack()
                    .gap(space::s8())
                    .child(div().step(text::label()).child(if sites {
                        "Sites"
                    } else {
                        "Workspaces"
                    }));
            let items = if sites {
                data.report
                    .sites
                    .iter()
                    .map(|s| (&s.site, s.spent_ms))
                    .collect::<Vec<_>>()
            } else {
                data.workspaces.iter().map(|(k, m)| (k, *m)).collect()
            };
            if items.is_empty() {
                list = list.child(
                    div()
                        .text_color(look.ink.tertiary)
                        .child("No time recorded"),
                )
            }
            for (name, ms) in items {
                let lead = if sites {
                    self.site_lead(&format!("https://{name}"), name)
                } else {
                    Lead::Sign(Sign::Canvas)
                };
                list = list.child(
                    row()
                        .group("time-share")
                        .relative()
                        .py(space::s4())
                        .child(lead.draw(look.ink.secondary, &look))
                        .child(div().min_w_0().flex_1().one_line().child(name.clone()))
                        .child(div().text_color(look.ink.secondary).child(duration(ms)))
                        .child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .h(line::edge())
                                .w(gpui::relative((ms as f32 / total as f32).clamp(0., 1.)))
                                .invisible()
                                .group_hover("time-share", |e| e.visible())
                                .bg(look.ink.secondary),
                        ),
                );
            }
            lists = lists.child(list)
        }
        lists
    }
}
