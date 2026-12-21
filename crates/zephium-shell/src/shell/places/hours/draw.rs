use super::super::act;
use super::*;
use gpui::{
    div, AnyElement, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled,
};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_ui::{
    parts::{
        inline, place, Body, Button, ButtonKind, ButtonSize, Lead, Menu, MenuButton, MenuItem,
        Opens, Switch, Typed as _,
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
fn row() -> gpui::Div {
    div().flex().items_center().gap(space::s6())
}
fn stack() -> gpui::Div {
    div().flex().flex_col().gap(space::s12()).min_w_0()
}
impl Shell {
    fn minute_dial(&self, running: Option<i64>, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let hours = &self.places.hours;
        let minutes = hours
            .custom
            .as_ref()
            .and_then(|(input, _)| input.read(cx).value().trim().parse::<u16>().ok())
            .or(hours.minutes)
            .unwrap_or(25)
            .clamp(MIN_FOCUS_MINUTES, MAX_FOCUS_MINUTES);
        let value = running.unwrap_or(i64::from(minutes));
        let side = size::control_l() * 3.;
        let radius = side / 2. - space::s6();
        let dots = (0..60).map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / 60.;
            let dot = if i % 5 == 0 { space::s4() } else { space::s2() };
            let center = (side - dot) / 2.;
            div()
                .absolute()
                .left(center + radius * angle.sin())
                .top(center - radius * angle.cos())
                .size(dot)
                .rounded_full()
                .bg(if i < value {
                    look.ink.primary
                } else {
                    look.guide
                })
        });
        let dial = div()
            .relative()
            .flex_none()
            .size(side)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(look.fill.quiet_hover)
            .children(dots);
        let dial = if running.is_some() {
            dial.child(div().step(text::title()).child(value.to_string()))
        } else {
            dial.child(
                Button::new("focus-length", value.to_string())
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, |s, w, cx| s.set_minutes(None, w, cx))),
            )
        };
        let dial = dial.child(
            div()
                .step(text::caption())
                .text_color(look.ink.secondary)
                .child("min"),
        );
        let adjust = |id: &'static str, sign, label: &'static str, n: u16| {
            Button::icon(id, sign, label)
                .disabled(n == minutes)
                .on_press(act(cx, move |s, w, cx| s.set_minutes(Some(n), w, cx)))
        };
        row()
            .w_full()
            .justify_center()
            .children(running.is_none().then(|| {
                adjust(
                    "less-focus",
                    Sign::Minus,
                    "Five minutes less",
                    minutes.saturating_sub(5).max(MIN_FOCUS_MINUTES),
                )
            }))
            .child(dial)
            .children(running.is_none().then(|| {
                adjust(
                    "more-focus",
                    Sign::Add,
                    "Five minutes more",
                    (minutes + 5).min(MAX_FOCUS_MINUTES),
                )
            }))
            .into_any_element()
    }

    pub(in crate::shell::places) fn render_hours(
        &mut self,
        width: Pixels,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.places.hours.loaded && self.places.hours.read.is_none() {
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
        let wide = !place::narrow(width);
        let week = h.week;
        let change = act(cx, move |s, _, cx| s.period(!week, cx));
        let (tracking, days) = self.time_policy();
        let choices = [(30, "30 days"), (90, "90 days"), (365, "1 year")]
            .into_iter()
            .map(|(n, label)| {
                let item = MenuItem::new(label, label).on_press(act(cx, move |s, _, cx| {
                    s.set(P::Retention, V::Number(n), cx)
                }));
                if n == days {
                    item.ticked()
                } else {
                    item
                }
            })
            .collect();
        let privacy = Menu::new("time-records", size::menu_wide())
            .titled("Keep records for", choices)
            .group(vec![MenuItem::new("clear-time", "Delete time records…")
                .danger()
                .on_press(act(cx, |s, _, cx| {
                    s.places.hours.confirm_clear = true;
                    cx.notify()
                }))]);
        let heading = place::toolbar()
            .child(place::title().flex_1().child("Time"))
            .child(place::period("time-period", week, change))
            .child(
                Opens::new(
                    "time-options",
                    |open, press| {
                        Button::icon("time-more", Sign::More, "Time records")
                            .kind(ButtonKind::Bare)
                            .on(open)
                            .on_press(move |w, cx| press(w, cx))
                    },
                    Body::Menu(privacy),
                )
                .anchor(gpui::Anchor::TopRight),
            )
            .child(
                place::split_button("beside-time", self.places.beside)
                    .on_press(act(cx, |s, _, cx| s.split_panel(cx))),
            );
        let mut content = stack()
            .w_full()
            .max_w(place::content_width(width))
            .gap(space::s24())
            .child(heading);
        let start = if week {
            (self.today().weekday() + 7 - super::super::week_start()) % 7
        } else {
            0
        };
        let date = self
            .today()
            .add_days(-i32::from(start) - h.previous * if week { 7 } else { 1 })
            .unwrap_or(self.today());
        let label = super::super::words::say_whole_day(date);
        let mut nav = row()
            .flex_wrap()
            .child({
                let button = Button::icon("earlier", Sign::Back, "Earlier")
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, move |s, _, cx| {
                        s.places.hours.previous = (s.places.hours.previous + 1).min(3650);
                        s.period(week, cx)
                    }));
                #[cfg(all(debug_assertions, feature = "check-app"))]
                let button = crate::shell::check::locate(button, self.places.control.clone());
                button
            })
            .child(div().step(text::label()).child(if week {
                format!("Week of {label}")
            } else {
                label
            }));
        if h.previous > 0 {
            nav = nav
                .child(
                    Button::icon("later", Sign::Forward, "Later")
                        .kind(ButtonKind::Bare)
                        .on_press(act(cx, move |s, _, cx| {
                            s.places.hours.previous -= 1;
                            s.period(week, cx)
                        })),
                )
                .child(
                    Button::new("now", "Today")
                        .kind(ButtonKind::Bare)
                        .on_press(act(cx, move |s, _, cx| {
                            s.places.hours.previous = 0;
                            s.period(week, cx)
                        })),
                );
        }
        if let Some(site) = &h.site {
            nav = nav.child(
                Button::new("all-sites", site.clone())
                    .sign(Sign::Close)
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, move |s, _, cx| {
                        s.places.hours.site = None;
                        s.period(week, cx)
                    })),
            )
        }
        content = content.child(nav);
        if h.confirm_clear {
            content = content
                .child("Delete all site and workspace time? Focus rounds will stay.")
                .child(
                    row()
                        .child(
                            Button::new("keep-time", "Cancel")
                                .kind(ButtonKind::Bare)
                                .on_press(act(cx, |s, _, cx| {
                                    s.places.hours.confirm_clear = false;
                                    cx.notify()
                                })),
                        )
                        .child(
                            Button::new("delete-time", "Delete")
                                .kind(ButtonKind::Danger)
                                .on_press(act(cx, |s, _, cx| {
                                    s.places.hours.confirm_clear = false;
                                    s.save_clock(Clock::Clear, cx);
                                    cx.notify()
                                })),
                        ),
                );
        }
        if h.failed {
            content = content.child(place::Empty::new("Couldn’t load time report", "").action(
                Button::new("retry", "Try again").on_press(act(cx, |s, _, cx| s.hours_query(cx))),
            ));
        } else if h.data.report.buckets.is_empty() {
            content = content.child(place::Empty::new("Loading time report…", ""));
        } else {
            let empty = h
                .data
                .report
                .buckets
                .iter()
                .all(|b| b.work_ms == 0 && b.browse_ms == 0);
            let report = if empty {
                let name = if week {
                    "No time recorded for this week"
                } else {
                    "No time recorded for this day"
                };
                let message = if tracking {
                    place::Empty::new(
                        name,
                        "Recording is on. Time spent on sites and in workspaces will appear here.",
                    )
                } else {
                    place::Empty::new(name, "Recording is off. You can track time spent on sites and in workspaces on this device.")
                        .action(Button::new("start-tracking", "Turn on recording").on_press(act(cx, |s, _, cx| s.set(P::Track, V::Switch(true), cx))))
                };
                stack().child(message)
            } else {
                self.chart(cx)
            };
            let lists = self.breakdown(cx);
            let options = &h.data.options;
            let mut focus = stack().child(div().step(text::label()).child("Focus"));
            if let Some(line) = self.focus_status() {
                focus = focus
                    .child(self.minute_dial(Some(self.focus_minutes_left()), cx))
                    .child(div().child(line))
                    .child(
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
                let lengths = self.minute_dial(None, cx);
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
                        .child(lengths)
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
                                .child(div().flex_1().min_w_0().child("Repeat with breaks"))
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
            if tracking || !empty {
                let weak = cx.weak_entity();
                let toggle = Switch::new("track", "Record site and workspace time", tracking)
                    .on_change(move |on, _, cx| {
                        let _ = weak.update(cx, |s, cx| s.set(P::Track, V::Switch(on), cx));
                    });
                focus = focus.child(
                    row()
                        .w_full()
                        .child(div().min_w_0().flex_1().child("Record time"))
                        .child(toggle),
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
            .key_context("Place")
            .track_focus(&keyboard)
            .track_scroll(&self.places.scroll)
            .size_full()
            .overflow_y_scroll()
            .step(text::body())
            .child(
                div()
                    .flex()
                    .justify_center()
                    .px(place::inset(width))
                    .pb(space::s32() * 3.)
                    .child(content),
            )
            .into_any_element()
    }
    fn period(&mut self, week: bool, cx: &mut Context<Self>) {
        let h = &mut self.places.hours;
        if h.week != week {
            h.previous = 0;
        }
        h.week = week;
        h.reopen(false);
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
            "{} {} than the week before.",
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
        let average = total
            / if h.previous > 0 {
                7
            } else {
                ((self.today().weekday() as usize + 7 - first) % 7 + 1) as i64
            };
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
        if !data.rounds.is_empty() {
            let mut rounds =
                stack().child(div().step(text::label()).child("Finished focus rounds"));
            for &(end, ms) in &data.rounds {
                if let Ok(t) = jiff::Timestamp::from_millisecond(end) {
                    rounds = rounds.child(
                        row()
                            .child(
                                div()
                                    .flex_1()
                                    .child(t.strftime("%a %d %b · %H:%M").to_string()),
                            )
                            .child(duration(ms)),
                    );
                }
            }
            lists = lists.child(rounds);
        }
        for sites in [false, true] {
            if !sites && h.site.is_some() {
                continue;
            }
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
                continue;
            }
            for (i, (name, ms)) in items.into_iter().enumerate() {
                let lead = if sites {
                    self.site_lead(&format!("https://{name}"), name)
                } else {
                    Lead::Sign(Sign::Canvas)
                };
                let site = name.clone();
                let week = h.week;
                list = list.child(
                    row()
                        .id(("time-share", i * 2 + usize::from(sites)))
                        .group("time-share")
                        .relative()
                        .py(space::s4())
                        .child(lead.draw(look.ink.secondary, &look))
                        .child(div().min_w_0().flex_1().one_line().child(name.clone()))
                        .children((sites && h.site.is_none()).then(|| {
                            Button::icon(("time-site", i), Sign::Forward, "Show site time")
                                .kind(ButtonKind::Bare)
                                .size(ButtonSize::Small)
                                .on_press(act(cx, move |s, _, cx| {
                                    s.places.hours.site = Some(site.clone());
                                    s.period(week, cx)
                                }))
                        }))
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
