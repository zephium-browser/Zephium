//! The focus: one line that says what it is on and how long is left, and the
//! circle under it to turn. It is on what the calendar says for now, on what
//! is being done, or on the workspace, unless the person says otherwise.
use super::super::act;
use super::*;
use crate::shell::places::words::clock;
use gpui::{div, prelude::*, AnyElement, Pixels, SharedString};
use zephium_ui::{
    parts::{
        inline, Body, Button, ButtonKind, ButtonSize, Dial, DialMark, Fold, Menu, MenuItem, Opens,
        Typed as _,
    },
    sign::{Glyph, Sign},
    tokens::{radius, size, space, text, ActiveLook as _},
};

/// The most tasks that are offered to focus on.
const OFFERED: usize = 8;

/// What a round is on that is on nothing of its own.
const NO_TASK: &str = "No task";

impl Shell {
    pub(super) fn title_of(&self, id: ResourceId) -> Option<SharedString> {
        let known = self.places_task(id).map(|t| t.title);
        known.or_else(|| {
            let mut tasks = self.calendar_agenda()?.tasks.iter();
            tasks.find(|t| t.id == id).map(|t| t.title.clone().into())
        })
    }

    /// What a focus begun now is on.
    pub(super) fn focus_on(&self) -> (Option<ResourceId>, SharedString) {
        let here = || {
            let name = &self.store.state.canvas.workspace.name;
            let name = if name.is_empty() || day_named(name).is_some() {
                NO_TASK.into()
            } else {
                name.clone().into()
            };
            (None, name)
        };
        if let Some(chosen) = self.places.hours.on {
            let named = chosen.and_then(|id| Some((Some(id), self.title_of(id)?)));
            return named.unwrap_or_else(here);
        }
        let doing = || {
            let mut tasks = self.places.tasks.tasks.iter();
            tasks
                .find(|t| !t.run && !t.agent && t.state == super::super::TaskState::Running)
                .map(|t| t.id)
        };
        self.planned_now()
            .or_else(doing)
            .and_then(|id| Some((Some(id), self.title_of(id)?)))
            .unwrap_or_else(here)
    }

    pub(in crate::shell::places) fn render_focus(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let whole = self.places.open == Some(Panel::Time);
        let open = self.places.hours.dial.unwrap_or(whole);
        let line = self.focus_line_of(open, whole, cx);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let line = {
            let target = if open {
                Default::default()
            } else {
                self.places.control.clone()
            };
            crate::shell::check::locate(line, target)
        };
        if let Some(over) = self.places.hours.over.clone().filter(|_| !open) {
            return self.round_over(over, cx);
        }
        let high = self.places.hours.high.clone();
        let measured = high.clone();
        let body = open.then(|| {
            div()
                .relative()
                .child(self.focus_body(width, window, cx))
                .child(
                    gpui::canvas(move |b, _, _| measured.set(b.size.height), |_, _, _, _| ())
                        .absolute()
                        .inset_0(),
                )
                .into_any_element()
        });
        let guess = high.get().max(width);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(line)
            .child(Fold::new(
                "focus-fold",
                open,
                guess,
                body.into_iter().collect(),
            ))
            .into_any_element()
    }

    /// What this minute is for, how long that goes on, and what follows.
    fn say_now(&self, minutes: u16) -> (SharedString, String, f32) {
        let (task, on) = self.focus_on();
        let now = self.minute_now();
        if self.places.hours.on.is_none() {
            if let Some(ends) = self.block_ends() {
                let left = ends.saturating_sub(now);
                let said = format!(
                    "Until {}, {} left",
                    clock(ends),
                    say_long(i64::from(left) * 60_000)
                );
                return (on, said, f32::from(left));
            }
            if task.is_none()
                && let Some((next, from)) = self.block_next()
            {
                let left = f32::from(from - now).min(60.);
                return (
                    format!("Free until {}", clock(from)).into(),
                    format!("Then {next}"),
                    left,
                );
            }
        }
        match task {
            Some(_) => (on, format!("{minutes} min"), f32::from(minutes)),
            None if on == NO_TASK => ("Focus".into(), format!("{minutes} min"), f32::from(minutes)),
            None => (
                "Focus".into(),
                format!("{minutes} min on {on}"),
                f32::from(minutes),
            ),
        }
    }

    /// A round came to its end: the task is done, or it goes on a little.
    fn round_over(&self, over: Over, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let task = over
            .task
            .filter(|_| over.task.and_then(|id| self.title_of(id)).is_some());
        let small =
            |id: &'static str, name: &'static str| Button::new(id, name).size(ButtonSize::Small);
        div()
            .id("focus-over")
            .role(gpui::Role::Status)
            .flex()
            .flex_col()
            .flex_none()
            .gap(space::s8())
            .p(space::s8())
            .rounded(radius::card())
            .bg(look.fill.quiet)
            .child(
                div()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(over.name.clone()),
                    )
                    .child(
                        div()
                            .step(text::small())
                            .figures()
                            .text_color(look.ink.tertiary)
                            .child(format!("{} of focus", say_long(over.minutes * 60_000))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(space::s6())
                    .children(task.map(|id| {
                        small("focus-done", "Task done").on_press(act(cx, move |s, _, cx| {
                            s.places.hours.over = None;
                            s.tick_task(id, false, cx)
                        }))
                    }))
                    .child(
                        small("focus-more", "10 more min").on_press(act(cx, move |s, _, cx| {
                            s.places.hours.over = None;
                            s.start_focus(10, task, cx)
                        })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::icon("focus-leave", Sign::Close, "Close")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, |s, _, cx| {
                                s.places.hours.over = None;
                                cx.notify()
                            })),
                    ),
            )
            .into_any_element()
    }

    /// One row that says it all, and starts or pauses it.
    fn focus_line_of(&self, open: bool, whole: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let minutes = self.focus_minutes();
        let running = self.places.hours.running.is_some();
        let (name, about, left) = match &self.places.hours.running {
            Some(r) => {
                let left = self.focus_minutes_left();
                let (name, about) = match r.session.phase {
                    FocusPhase::Focus => (r.name.clone(), format!("{left} min left")),
                    FocusPhase::Break => ("Break".into(), format!("{left} min left")),
                    FocusPhase::LongBreak => ("Long break".into(), format!("{left} min left")),
                };
                let about = if r.paused.is_some() {
                    format!("Paused, {about}")
                } else {
                    about
                };
                (name.into(), about, left as f32)
            }
            None if open => ("Focus".into(), String::new(), 0.),
            None => self.say_now(minutes),
        };
        let (sign, says) = match (running, self.focus_paused()) {
            (false, _) => (Sign::Play, "Focus"),
            (true, true) => (Sign::Play, "Resume"),
            (true, false) => (Sign::Pause, "Pause"),
        };
        let turn = act(cx, move |s, _, cx| {
            s.places.hours.dial = (open == whole).then_some(!open);
            // The card has room for one of them.
            s.fold_month();
            cx.notify();
        });
        let spoken = if about.is_empty() {
            name.to_string()
        } else {
            format!("{name}, {about}")
        };
        div()
            .id("focus-line")
            .role(gpui::Role::Button)
            .aria_label(spoken)
            .aria_expanded(open)
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s12())
            .px(space::s8())
            .h(if about.is_empty() {
                size::control_l()
            } else {
                size::table_row() + space::s4()
            })
            .rounded(radius::row())
            .cursor_pointer()
            .hover(|el| el.bg(look.fill.quiet_hover))
            .when(!open || running, |el| el.child(DialMark::new(left)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(name),
                    )
                    .when(!about.is_empty(), |el| {
                        el.child(
                            div()
                                .one_line()
                                .step(text::small())
                                .figures()
                                .text_color(look.ink.tertiary)
                                .child(about),
                        )
                    }),
            )
            .when(!open || running, |el| {
                el.child(
                    Button::icon("focus-turns", sign, says)
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, _, cx| {
                            cx.stop_propagation();
                            if running {
                                s.toggle_focus(cx)
                            } else {
                                s.begin_round(cx)
                            }
                        })),
                )
            })
            .when(open && !running, |el| {
                el.child(
                    Glyph::new(Sign::Up)
                        .size(size::icon_s())
                        .color(look.ink.tertiary),
                )
            })
            .on_click(move |_, w, cx| turn(w, cx))
            .into_any_element()
    }

    fn focus_body(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let runs = self.places.hours.running.is_some();
        let forward = self.beside_part("focus-forward", runs, window, cx);
        let h = &self.places.hours;
        let set = self.focus_minutes();
        let running = h.running.as_ref();
        let left = self.focus_minutes_left();
        let shown = running.map_or(i64::from(set), |_| left);
        let ends = {
            let m = i64::from(self.minute_now()) + shown;
            clock((m % (24 * 60)) as u16)
        };
        let under = if self.focus_paused() {
            "Paused".to_owned()
        } else {
            format!("until {ends}")
        };
        let middle = div()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .step(if runs {
                        text::display()
                    } else {
                        text::heading()
                    })
                    .figures()
                    .text_color(look.ink.primary)
                    .child(shown.to_string()),
            )
            .child(
                div()
                    .step(text::small())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(under),
            );
        let side = (width - space::s24() * 2.).min(size::menu_choices());
        let dial = Dial::new("focus-dial", "Minutes to focus", shown as f32)
            .range(MIN_FOCUS_MINUTES, MAX_FOCUS_MINUTES)
            .side(side)
            .forward(forward)
            .middle(middle);
        let dial = if running.is_some() {
            dial
        } else {
            let weak = cx.weak_entity();
            dial.on_change(move |minutes, _, cx| {
                let _ = weak.update(cx, |s, cx| {
                    s.places.hours.minutes = Some(minutes);
                    cx.notify();
                });
            })
        };
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let dial = crate::shell::check::locate(dial, self.places.control.clone());
        let does = if running.is_some() {
            let paused = self.focus_paused();
            let (sign, name) = if paused {
                (Sign::Play, "Resume")
            } else {
                (Sign::Pause, "Pause")
            };
            div()
                .flex()
                .gap(space::s8())
                .child(
                    Button::new("pause-round", name)
                        .sign(sign)
                        .on_press(act(cx, |s, _, cx| s.toggle_focus(cx))),
                )
                .child(
                    Button::new("end-round", "End").on_press(act(cx, |s, _, cx| s.end_focus(cx))),
                )
        } else {
            div().child(
                Button::new("start-round", "Start")
                    .sign(Sign::Play)
                    .on_press(act(cx, |s, _, cx| s.begin_round(cx))),
            )
        };
        let on = running.is_none().then(|| self.choose_focus(cx));
        let sites = self
            .places
            .hours
            .sites
            .then(|| self.focus_sites(window, cx));
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(space::s12())
            .pt(space::s8())
            .pb(space::s12())
            .children(on)
            .child(dial)
            .child(does)
            .child(self.focus_facts(cx))
            .children(sites)
            .into_any_element()
    }

    /// What it is on, to press and choose something else.
    fn choose_focus(&self, cx: &Context<Self>) -> AnyElement {
        let (on, name) = self.focus_on();
        let item = |id: Option<ResourceId>, name: SharedString, sign: Sign| {
            let key: SharedString = id.map_or("here".into(), |id| id.to_string()).into();
            let item = MenuItem::new(key, name)
                .sign(sign)
                .on_press(act(cx, move |s, _, cx| {
                    s.places.hours.on = Some(id);
                    cx.notify();
                }));
            if id == on {
                item.ticked()
            } else {
                item
            }
        };
        let here = &self.store.state.canvas.workspace.name;
        let here: SharedString = if here.is_empty() || day_named(here).is_some() {
            NO_TASK.into()
        } else {
            here.clone().into()
        };
        let tasks = self.due_today().into_iter();
        let tasks = tasks.filter(|t| !t.is_over() && !t.run).take(OFFERED);
        let tasks: Vec<_> = tasks
            .map(|t| item(Some(t.id), t.title, Sign::Task))
            .collect();
        let menu = Menu::new("focus-on", size::menu_wide())
            .group(vec![item(None, here, Sign::Canvas)])
            .group(tasks);
        let look = cx.look();
        Opens::new(
            "focus-on",
            move |_, press| {
                div()
                    .id("focus-on-what")
                    .role(gpui::Role::Button)
                    .aria_label("What to focus on")
                    .tab_index(0)
                    .focus_visible(|el| el.shadow(look.focus_shadow()))
                    .flex()
                    .items_center()
                    .gap(space::s4())
                    .max_w(size::menu_choices())
                    .px(space::s8())
                    .h(size::control_s())
                    .rounded_full()
                    .cursor_pointer()
                    .text_color(look.ink.secondary)
                    .hover(|el| el.bg(look.fill.quiet).text_color(look.ink.primary))
                    .step(text::label())
                    .child(div().min_w_0().one_line().child(name))
                    .child(
                        Glyph::new(Sign::Down)
                            .size(size::icon_s())
                            .color(look.ink.tertiary),
                    )
                    .on_key_down({
                        let press = press.clone();
                        move |e, w, cx| {
                            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                                press(w, cx)
                            }
                        }
                    })
            },
            Body::Menu(menu),
        )
        .into_any_element()
    }

    /// How it goes, flat and small: with breaks, for how long a day, and what
    /// stays shut.
    fn focus_facts(&self, cx: &Context<Self>) -> AnyElement {
        let h = &self.places.hours;
        let options = &h.data.options;
        let fact = |id: &'static str, words: String, on: bool| {
            Button::new(id, words)
                .kind(ButtonKind::Soft)
                .size(ButtonSize::Small)
                .on(on)
        };
        let breaks = options.breaks;
        let goals = [None, Some(30), Some(60), Some(120), Some(240)];
        let goals = goals.into_iter().enumerate().map(|(i, n)| {
            let name = n.map_or("No goal".into(), |n| say_long(i64::from(n) * 60000));
            let item = MenuItem::new(("goal", i), name).on_press(act(cx, move |s, _, cx| {
                s.change_options(|o| o.goal = n, cx)
            }));
            if options.goal == n {
                item.ticked()
            } else {
                item
            }
        });
        let menu = Menu::new("goal-options", size::menu_choices()).titled("A day", goals.collect());
        let done = say_long(h.data.focused_today);
        let goal = match options.goal {
            Some(n) => format!("{done} of {}", say_long(i64::from(n) * 60000)),
            None => "Goal".into(),
        };
        let shut = options.shut.len();
        let shut = match shut {
            0 => "Block sites".into(),
            1 => "1 site blocked".into(),
            n => format!("{n} sites blocked"),
        };
        div()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(space::s4())
            .child(
                fact("focus-breaks", "Breaks".into(), breaks).on_press(act(cx, move |s, _, cx| {
                    s.change_options(|o| o.breaks = !breaks, cx)
                })),
            )
            .child(Opens::new(
                "goals",
                move |open, press| {
                    Button::new("focus-goal", goal)
                        .kind(ButtonKind::Soft)
                        .size(ButtonSize::Small)
                        .on(open)
                        .on_press(move |w, cx| press(w, cx))
                },
                Body::Menu(menu),
            ))
            .child(
                fact("focus-sites", shut, h.sites).on_press(act(cx, |s, _, cx| {
                    s.places.hours.sites = !s.places.hours.sites;
                    cx.notify();
                })),
            )
            .into_any_element()
    }

    /// The sites that stay shut, and a line to add one.
    fn focus_sites(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let entry = self.shut_line(window, cx);
        let look = cx.look();
        let shut = self.places.hours.data.options.shut.clone();
        let rows = shut.into_iter().enumerate().map(|(i, site)| {
            let lead = self.site_lead(&format!("https://{site}"), &site);
            let name = site.clone();
            div()
                .id(("shut-site", i))
                .flex()
                .items_center()
                .gap(space::s8())
                .h(size::row())
                .pl(space::s8())
                .pr(space::s4())
                .rounded(radius::row())
                .hover(|el| el.bg(look.fill.quiet))
                .child(lead.draw(look.ink.secondary, &look))
                .child(div().flex_1().min_w_0().one_line().child(name))
                .child(
                    Button::icon(("open-site", i), Sign::Close, "Unblock")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, _, cx| {
                            s.change_options(|o| o.shut.retain(|v| *v != site), cx)
                        })),
                )
        });
        let rows: Vec<_> = rows.collect();
        div()
            .w_full()
            .flex()
            .flex_col()
            .step(text::body())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .h(size::row())
                    .px(space::s8())
                    .child(
                        Glyph::new(Sign::Add)
                            .size(size::icon_s())
                            .color(look.ink.tertiary),
                    )
                    .child(div().flex_1().min_w_0().child(inline::words(
                        &entry,
                        "A site to block",
                        text::body(),
                    ))),
            )
            .children(rows)
            .into_any_element()
    }
}

/// "25 min", "1 h 20 min".
pub(super) fn say_long(ms: i64) -> String {
    let m = ms / 60000;
    match (m / 60, m % 60) {
        (0, 0) if ms > 0 => "Under a minute".into(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}
