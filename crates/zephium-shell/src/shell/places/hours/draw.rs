use super::super::act;
use super::focus::say_long as duration;
use super::*;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement, Styled,
};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_ui::{
    parts::{
        place, tile, Body, Button, ButtonKind, ButtonSize, Lead, Menu, MenuButton, MenuItem, Opens,
        Typed as _,
    },
    sign::Sign,
    tokens::{line, radius, size, space, text, ActiveLook as _, Look},
};

fn row() -> gpui::Div {
    div().flex().items_center().gap(space::s6())
}
fn stack() -> gpui::Div {
    div().flex().flex_col().gap(space::s12()).min_w_0()
}

impl Shell {
    /// The hours, or where the time went.
    pub(in crate::shell::places) fn render_hours(
        &mut self,
        width: Pixels,
        side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.places.hours.loaded && self.places.hours.read.is_none() {
            self.hours_query(cx)
        }
        if side && self.places.open == Some(Panel::Time) {
            self.calendar_side(width, w, cx)
        } else if self.places.hours.report {
            self.render_spent(width, side, w, cx)
        } else {
            self.render_calendar(width, side, w, cx)
        }
    }

    fn spent_menu(&self, cx: &Context<Self>) -> Menu {
        let (tracking, days) = self.time_policy();
        let record = MenuItem::new("track", "Record time").on_press(act(cx, move |s, _, cx| {
            s.set(P::Track, V::Switch(!tracking), cx)
        }));
        let record = if tracking { record.ticked() } else { record };
        let kept = [(30, "30 days"), (90, "90 days"), (365, "1 year")].map(|(n, label)| {
            let item = MenuItem::new(label, label).on_press(act(cx, move |s, _, cx| {
                s.set(P::Retention, V::Number(n), cx)
            }));
            if n == days {
                item.ticked()
            } else {
                item
            }
        });
        Menu::new("time-records", size::menu_wide())
            .group(vec![record])
            .titled("Keep it for", kept.into())
            .group(vec![MenuItem::new("clear-time", "Delete it all…")
                .danger()
                .on_press(act(cx, |s, _, cx| {
                    s.places.hours.confirm_clear = true;
                    cx.notify()
                }))])
    }

    fn spent_head(&self, side: bool, cx: &Context<Self>) -> gpui::Div {
        let week = self.places.hours.week;
        let change = act(cx, move |s, _, cx| s.period(!week, cx));
        let leave = Button::icon("leave-spent", Sign::Back, "Calendar")
            .kind(ButtonKind::Bare)
            .help_keys("Esc")
            .on_press(act(cx, |s, w, cx| {
                s.show_time_spent(false, cx);
                s.focus_at(At::Time, w, cx);
            }));
        let title = div()
            .min_w_0()
            .flex_1()
            .one_line()
            .step(if side { text::title() } else { text::heading() })
            .child("Time spent");
        self.first_line(side)
            .pl_0()
            .gap(space::s4())
            .child(leave)
            .child(title)
            .when(!side, |el| {
                el.child(place::period("time-period", week, change))
            })
            .child(
                Opens::new(
                    "time-options",
                    |open, press| {
                        Button::icon("time-more", Sign::More, "More")
                            .kind(ButtonKind::Bare)
                            .on(open)
                            .on_press(move |w, cx| press(w, cx))
                    },
                    Body::Menu(self.spent_menu(cx)),
                )
                .anchor(gpui::Anchor::TopRight),
            )
            .child(
                place::split_button("beside-spent", side)
                    .on_press(act(cx, |s, _, cx| s.split_panel(Panel::Time, cx))),
            )
    }

    /// Which day or week, and the site it is about.
    fn spent_days(&self, side: bool, cx: &Context<Self>) -> gpui::Div {
        let look = cx.look();
        let h = &self.places.hours;
        let week = h.week;
        let today = self.today();
        let start = if week {
            (today.weekday() + 7 - super::super::week_start()) % 7
        } else {
            0
        };
        let date = today
            .add_days(-i32::from(start) - h.previous * if week { 7 } else { 1 })
            .unwrap_or(today);
        let label = if week {
            match h.previous {
                0 => "This week".into(),
                1 => "Last week".into(),
                _ => format!("Week of {}", super::super::words::say_date(date)),
            }
        } else {
            super::super::words::say_day(date, today)
        };
        let earlier = Button::icon("earlier", Sign::Previous, "Earlier")
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .on_press(act(cx, move |s, _, cx| {
                s.places.hours.previous = (s.places.hours.previous + 1).min(3650);
                s.period(week, cx)
            }));
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let earlier = crate::shell::check::locate(earlier, self.places.control.clone());
        // The card has no room for a switch: the words are it.
        let words = if side {
            let choices = [(false, "By day"), (true, "By week")].map(|(on, name)| {
                let item = MenuItem::new(name, name).on_press(act(cx, move |s, _, cx| {
                    if s.places.hours.week != on {
                        s.period(on, cx)
                    }
                }));
                if on == week {
                    item.ticked()
                } else {
                    item
                }
            });
            Opens::new(
                "spent-period",
                move |open, press| {
                    MenuButton::new("spent-days", label)
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .open(open)
                        .on_press(move |w, cx| press(w, cx))
                },
                Body::Menu(Menu::new("spent-periods", size::menu_choices()).group(choices.into())),
            )
            .into_any_element()
        } else {
            div()
                .step(text::label())
                .text_color(look.ink.secondary)
                .child(label)
                .into_any_element()
        };
        row()
            .gap(space::s4())
            .child(earlier)
            .child(words)
            .when(h.previous > 0, |el| {
                el.child(
                    Button::icon("later", Sign::Next, "Later")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, _, cx| {
                            s.places.hours.previous -= 1;
                            s.period(week, cx)
                        })),
                )
            })
            .when_some(h.site.clone(), |el, site| {
                el.child(
                    Button::new("all-sites", site)
                        .sign(Sign::Close)
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, _, cx| {
                            s.places.hours.site = None;
                            s.period(week, cx)
                        })),
                )
            })
    }

    fn render_spent(
        &mut self,
        width: Pixels,
        side: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let keyboard = self.places.hands.time.focus(cx);
        let h = &self.places.hours;
        let wide = !side && !place::narrow(width);
        let tracking = self.time_policy().0;
        let inner = if side {
            width - space::s8() * 2.
        } else {
            place::content_width(width)
        };
        let mut content = stack().w(inner).gap(space::s16()).child(
            stack()
                .gap(space::s4())
                .child(self.spent_head(side, cx))
                .child(self.spent_days(side, cx)),
        );
        if h.confirm_clear {
            content = content.child(
                stack()
                    .px(space::s8())
                    .child("Delete all the time on sites and in workspaces? Finished focus stays.")
                    .child(
                        row()
                            .child(
                                Button::new("delete-time", "Delete")
                                    .kind(ButtonKind::Danger)
                                    .size(ButtonSize::Small)
                                    .on_press(act(cx, |s, _, cx| {
                                        s.places.hours.confirm_clear = false;
                                        s.save_clock(Clock::Clear, cx);
                                        cx.notify()
                                    })),
                            )
                            .child(
                                Button::new("keep-time", "Keep it")
                                    .kind(ButtonKind::Bare)
                                    .size(ButtonSize::Small)
                                    .on_press(act(cx, |s, _, cx| {
                                        s.places.hours.confirm_clear = false;
                                        cx.notify()
                                    })),
                            ),
                    ),
            );
        }
        let buckets = &h.data.report.buckets;
        let body = if h.failed {
            place::Empty::new("Couldn’t read your time", "It is safe. Try once more.")
                .action(
                    Button::new("retry", "Try again")
                        .on_press(act(cx, |s, _, cx| s.hours_query(cx))),
                )
                .into_any_element()
        } else if buckets.is_empty() {
            // It is read in a moment, which needs no words.
            div().into_any_element()
        } else if buckets.iter().all(|b| b.work_ms + b.browse_ms == 0) {
            let empty = if tracking {
                place::Empty::new(
                    "No time yet",
                    "Time on sites and in workspaces shows up here",
                )
            } else {
                place::Empty::new(
                    "Not recorded",
                    "Zephium can keep how long you are on sites and in workspaces. It stays on this device.",
                )
                .action(Button::new("start-tracking", "Record time").on_press(act(
                    cx,
                    |s, _, cx| s.set(P::Track, V::Switch(true), cx),
                )))
            };
            stack()
                .child(empty)
                .child(self.breakdown(wide, cx))
                .into_any_element()
        } else {
            stack()
                .gap(if wide { space::s32() } else { space::s24() })
                .child(self.chart(wide, w, cx))
                .child(self.breakdown(wide, cx))
                .into_any_element()
        };
        div()
            .id("time")
            .role(gpui::Role::Region)
            .aria_label("Time")
            .key_context("Place")
            .track_focus(&keyboard)
            .track_scroll(&self.places.hands.time.scroll)
            .size_full()
            .overflow_y_scroll()
            .step(text::body())
            .text_color(cx.look().ink.primary)
            .child(
                div()
                    .flex()
                    .justify_center()
                    .pb(space::s32())
                    .child(content.child(div().when(side, |el| el.px(space::s8())).child(body))),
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

/// What the period before is called that this one is held against. Of a day
/// that isn't over, only as much counts as there was of it by now.
fn week_before(week: bool, previous: i32, date: zephium_core::tasks::Date) -> String {
    let day = DAYS[date.weekday() as usize % 7];
    match (week, previous) {
        (true, 0) => "last week by now".into(),
        (true, _) => "the week before".into(),
        (false, 0) => format!("last {day} by now"),
        (false, _) => format!("the {day} before"),
    }
}

fn insight(data: &Overview, values: &[i64], total: i64, before: &str) -> Option<String> {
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
            "{} {} than {before}.",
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
/// All that has no colour of its own in the bars.
fn other_ink(look: &Look) -> Hsla {
    look.ink.primary.opacity(0.12)
}

/// So much of a bar's place is left between it and the next.
const APART: f32 = 0.74;

impl Shell {
    /// The sites that took most of the time, in the colour each is known by.
    fn site_inks(&self, look: &Look) -> Vec<(&str, Hsla)> {
        let sites = self.places.hours.data.report.sites.iter();
        // What has no colour is told apart by how light it is.
        let mut plain = [0.62, 0.46, 0.34, 0.26].into_iter();
        let sites = sites.filter(|site| !site.series.is_empty());
        let sites = sites.map(|site| {
            let all = match self.site_lead(&format!("https://{}", site.site), &site.site) {
                Lead::Picture(icon) => tile::colours(&icon),
                _ => Vec::new(),
            };
            (site.site.as_str(), all)
        });
        let mut sites: Vec<_> = sites.enumerate().collect();
        // Who has one colour only is asked first, so that each has its own.
        sites.sort_by_key(|(n, (_, all))| (all.is_empty(), all.len(), *n));
        let alike = |a: f32, b: f32| (a - b).abs().min(1. - (a - b).abs()) < 0.07;
        let mut inks: Vec<(usize, &str, Hsla)> = Vec::new();
        for (n, (site, all)) in sites {
            let taken = |ink: &Hsla| {
                let mut inks = inks.iter();
                inks.any(|(_, _, old)| old.s > 0. && alike(old.h, ink.h))
            };
            // They stand beside each other, so none shouts.
            let ink = all.into_iter().find(|ink| !taken(ink)).map(|ink| Hsla {
                s: ink.s.min(0.68),
                l: ink.l.clamp(0.5, 0.62),
                ..ink
            });
            let ink = ink.unwrap_or_else(|| {
                let plain = plain.next().unwrap_or(0.26);
                look.ink.primary.opacity(plain)
            });
            inks.push((n, site, ink));
        }
        inks.sort_by_key(|(n, ..)| *n);
        inks.into_iter().map(|(_, site, ink)| (site, ink)).collect()
    }

    fn chart(&self, wide: bool, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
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
        let ago = if h.week { 0 } else { h.previous };
        let date = self.today().add_days(-ago).unwrap_or(self.today());
        let before = week_before(h.week, h.previous, date);
        let mut column = stack()
            .child(div().step(text::display()).child(duration(total)))
            .children(
                insight(&h.data, &values, total, &before)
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
        let height = space::s32() * if wide { 6. } else { 3. };
        let inks = self.site_inks(&look);
        let sites = &h.data.report.sites;
        let other = other_ink(&look);
        let held = h
            .bars
            .get_or_init(|| cx.focus_handle().tab_index(0).tab_stop(true))
            .clone();
        let mut bars = div()
            .id("hours-bars")
            .role(gpui::Role::ListBox)
            .aria_label(if h.week {
                "Time by day, left and right to choose"
            } else {
                "Time by hour, left and right to choose"
            })
            .track_focus(&held)
            .rounded(radius::row())
            .focus_visible(|e| e.shadow(look.focus_shadow()))
            .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                let (first, last) = (start as u32, (end as u32).saturating_sub(1));
                let h = &s.places.hours;
                let next = match e.keystroke.key.as_str() {
                    "left" => Some(h.selected.map_or(last, |i| i.saturating_sub(1).max(first))),
                    "right" => Some(h.selected.map_or(first, |i| (i + 1).min(last))),
                    "home" => Some(first),
                    "end" => Some(last),
                    "enter" | "space" => h.selected.filter(|_| h.pinned != h.selected),
                    "escape" if h.selected.is_some() || h.pinned.is_some() => None,
                    _ => return,
                };
                s.places.hours.pinned = next;
                s.choose_hour(next, cx);
                w.prevent_default();
                cx.stop_propagation();
            }))
            .flex()
            .relative()
            .h(height)
            .w_full()
            .items_end();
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
            // Each site with its part, what took most of the day first.
            let mut left = ms;
            let mut parts: Vec<(f32, Hsla)> = Vec::new();
            for (name, ink) in &inks {
                let site = sites.iter().find(|site| site.site == *name);
                let took = site.and_then(|site| site.series.get(i)).copied();
                let took = took.unwrap_or(0).min(left);
                left -= took;
                parts.push((took as f32 / peak as f32, *ink));
            }
            parts.push((left as f32 / peak as f32, other));
            let parts = parts.into_iter().filter(|(part, _)| *part > 0.004);
            let parts: Vec<_> = parts.collect();
            let dim = h.selected.is_some() && !selected;
            bars = bars.child(
                div()
                    .id(("hour", i))
                    .role(gpui::Role::ListBoxOption)
                    .aria_label(says)
                    .aria_selected(selected)
                    .when(selected && held.is_focused(window), |el| {
                        el.aria_active_descendant()
                    })
                    .cursor_pointer()
                    .h_full()
                    .flex_1()
                    .flex()
                    .items_end()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .flex_col_reverse()
                            .gap(line::edge())
                            .w(gpui::relative(APART))
                            .max_w(size::control_l() * 2.)
                            .when(dim, |el| {
                                el.opacity(zephium_ui::tokens::opacity::disabled())
                            })
                            .when(parts.is_empty(), |el| {
                                el.child(div().h(line::edge()).bg(look.ink.faint))
                            })
                            .children(parts.into_iter().map(|(part, ink)| {
                                div()
                                    .h((height * part - line::edge()).max(line::edge()))
                                    .rounded(radius::mark().min(height * part / 2.))
                                    .bg(ink)
                            })),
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
    fn breakdown(&self, wide: bool, cx: &mut Context<Self>) -> gpui::Div {
        let look = cx.look();
        let h = &self.places.hours;
        // Keep the previous rows in place until the requested slice arrives.
        let pending = h.selected.is_some() && h.read.is_some();
        let data = h.detail.as_ref().unwrap_or(&h.data);
        let inks = self.site_inks(&look);
        let hours = h.data.report.buckets.iter().enumerate();
        let hours = hours.filter(|(i, _)| h.selected.is_none_or(|one| one as usize == *i));
        let whole: i64 = hours.map(|(_, b)| b.browse_ms + b.work_ms).sum();
        let mut lists = div()
            .flex()
            .min_w_0()
            .map(|el| match wide {
                true => el.items_start().gap(space::s32() * 1.5),
                false => el.flex_col().gap(space::s24()),
            })
            .opacity(if pending {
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
            lists = lists.child(rounds.when(wide, |el| el.flex_1()));
        }
        for sites in [true, false] {
            if !sites && h.site.is_some() {
                continue;
            }
            let mut list = stack().gap(space::s2()).when(wide, |el| el.flex_1()).child(
                div().pb(space::s4()).step(text::title()).child(if sites {
                    "Sites"
                } else {
                    "Workspaces"
                }),
            );
            let mut items = if sites {
                data.report
                    .sites
                    .iter()
                    .map(|s| (&s.site, s.spent_ms))
                    .collect::<Vec<_>>()
            } else {
                data.workspaces.iter().map(|(k, m)| (k, *m)).collect()
            };
            // What was on no site is part of the bars, so it is named too.
            let cut = data.report.sites.len() >= zephium_core::time::MAX_REPORT_SITES;
            let here = if cut { "Everywhere else" } else { "In Zephium" };
            let here = here.to_owned();
            if sites && h.site.is_none() {
                let named: i64 = items.iter().map(|(_, ms)| *ms).sum();
                let left = whole - named;
                if left >= 60_000 {
                    items.push((&here, left));
                    items.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
                }
            }
            if items.is_empty() {
                continue;
            }
            let most = items.iter().map(|(_, ms)| *ms).max().unwrap_or(1).max(1);
            for (i, (name, ms)) in items.into_iter().enumerate() {
                let on_site = sites && !std::ptr::eq(name, &here);
                let lead = if sites && !on_site {
                    Lead::Sign(Sign::Home)
                } else if sites {
                    self.site_lead(&format!("https://{name}"), name)
                } else {
                    Lead::Sign(Sign::Canvas)
                };
                let site = name.clone();
                let week = h.week;
                let plain = match sites {
                    true => other_ink(&look),
                    false => look.ink.primary.opacity(0.3),
                };
                let ink = inks.iter().find(|(of, _)| sites && of == name);
                let ink = ink.map_or(plain, |(_, ink)| *ink);
                let part = ms as f32 / most as f32;
                list = list.child(
                    row()
                        .id(("time-share", i * 2 + usize::from(sites)))
                        .gap(space::s12())
                        .h(size::table_row() + space::s4())
                        .mx(-space::s8())
                        .px(space::s8())
                        .rounded(radius::row())
                        .child(lead.draw(look.ink.secondary, &look))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(space::s4())
                                .child(
                                    row()
                                        .child(
                                            div().min_w_0().flex_1().one_line().child(name.clone()),
                                        )
                                        .child(
                                            div()
                                                .figures()
                                                .step(text::label())
                                                .text_color(look.ink.secondary)
                                                .child(duration(ms)),
                                        ),
                                )
                                .child(
                                    div()
                                        .h(space::s4())
                                        .w(gpui::relative(part.max(0.01)))
                                        .rounded(space::s2())
                                        .bg(ink),
                                ),
                        )
                        .when(on_site && h.site.is_none(), |el| {
                            el.role(gpui::Role::Button)
                                .aria_label(format!("{name}, {}", duration(ms)))
                                .tab_index(0)
                                .focus_visible(|el| el.shadow(look.focus_shadow()))
                                .cursor_pointer()
                                .hover(|el| el.bg(look.fill.quiet))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.places.hours.site = Some(site.clone());
                                    s.period(week, cx)
                                }))
                        }),
                );
            }
            lists = lists.child(list)
        }
        lists
    }
}
