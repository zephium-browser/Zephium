//! The island at the foot of the canvas. At rest it holds the tools for the
//! canvas. What an agent does, asks or has done grows out of it and goes
//! back into it. Over an open page it only comes when someone is needed.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, size as area, AnyElement, App, Bounds, Context, InteractiveElement,
    IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};
use zephium_ui::movement::{Opening, Spring};
use zephium_ui::parts::island::{apart, Island, Spoken};
use zephium_ui::parts::{
    Button, ButtonKind, ButtonSize, ListRow, RunState, TextField, Turning, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, size, space, text, ActiveLook as _};

use super::answer::{Remedy, RunIntent};
use super::status::RunLine;
use super::{creature, Place, Shell};

mod focus;
mod tools;
pub(super) mod voice;

/// The single turn shown in the island.
#[derive(Clone)]
pub enum Voice {
    Listening(gpui::Entity<Spoken>),
    Finishing,
    Live(gpui::Entity<Spoken>, bool),
    /// Why, the system setting that helps, and how to go on.
    Disconnected(&'static str, &'static str, &'static str),
    Issue(zephium_host::voice::Fault),
    /// What was heard of the person so far, and how loud they are.
    Hears(SharedString, [f32; 5]),
    /// What is being said to them.
    Says(SharedString, [f32; 5]),
}

/// What has grown out of the tools.
#[derive(Clone, Copy, PartialEq)]
enum Over {
    Nothing,
    Focus,
    FocusSheet,
    /// One line about the run, by its state.
    Line(&'static str),
    /// The run opened from its line.
    Run,
    /// Every agent at work here.
    Agents,
    /// The words for an agent of the workspace.
    Work,
    /// A decision, by its number.
    Asks(u64),
    Voice,
}

pub struct IslandState {
    /// A drag moves the canvas. Kept here too, for reading the canvas while
    /// the window is drawn would draw the window whenever the canvas moves.
    hand: bool,
    /// What the finished answer is called.
    pub result: Option<SharedString>,
    /// The line was opened.
    pub open: bool,
    pub(super) focus_open: bool,
    pub voice: Option<Voice>,
    over: Over,
    /// How far what it holds has come in.
    words: Opening,
    width: Spring,
    height: Spring,
    /// How large what it holds was laid out, and how wide its tools.
    laid: Rc<Cell<(f32, f32)>>,
    tools: Rc<Cell<f32>>,
    /// A finished run whose answer the person has had before them.
    pub had: Option<u64>,
}

impl Default for IslandState {
    fn default() -> Self {
        Self {
            hand: false,
            result: None,
            open: false,
            focus_open: false,
            voice: None,
            over: Over::Nothing,
            words: Opening::new(motion::open(), motion::close()),
            width: Spring::at(0., motion::open()),
            height: Spring::at(0., motion::open()),
            laid: Rc::default(),
            tools: Rc::default(),
            had: None,
        }
    }
}

impl IslandState {
    /// The room it takes at the foot of the canvas once it is at rest. Its
    /// tools come back with the canvas, so their room is kept while a page is
    /// open over it.
    pub fn settled(&self) -> Pixels {
        px(self.height.target()).max(Island::foot())
    }
}

impl Shell {
    /// Something is open at the bottom. One line about a run is not: it can
    /// stay for hours.
    pub(super) fn stands_at_bottom(&self) -> bool {
        !matches!(
            self.island.over,
            Over::Nothing | Over::Line(_) | Over::Focus
        )
    }
}

/// Notes how large the thing around it came out.
fn noted(note: impl Fn(gpui::Size<Pixels>) -> bool + 'static) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            if note(bounds.size) {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| (),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Shell {
    /// Shows someone speaking, or no longer.
    pub fn show_voice(&mut self, voice: Option<Voice>, cx: &mut Context<Self>) {
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if matches!(
            voice,
            Some(Voice::Issue(zephium_host::voice::Fault::NeedsConsent))
        ) {
            println!("FAIL voice speech permission requested");
            return self.cancel_voice(cx);
        }
        self.island.voice = voice;
        cx.notify();
    }

    /// Opens the island into the run it speaks of, or closes it.
    pub fn open_run(&mut self, open: bool, cx: &mut Context<Self>) {
        self.island.focus_open = false;
        self.island.open = open;
        cx.notify();
    }

    fn show_agents(&self) -> bool {
        self.store
            .state
            .runs
            .active
            .iter()
            .any(|key| Some(*key) != self.connected.agent.key && !self.stands_here(key))
    }

    /// Whether it is told on this canvas already, as a piece of work.
    fn stands_here(&self, key: &crate::pages::runs::Key) -> bool {
        self.working.card_of(key.run).is_some()
    }

    fn island_runs(&self) -> impl Iterator<Item = &crate::pages::runs::Key> {
        let beside = self
            .talking_here()
            .then_some(self.connected.agent.key)
            .flatten();
        self.store
            .state
            .runs
            .active
            .iter()
            .filter(move |key| Some(**key) != beside && !self.stands_here(key))
    }

    /// What the island holds now, and what it looks like.
    fn over_island(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Over, Option<AnyElement>) {
        let over_page = self.place != Place::Canvas;
        if let Some(voice) = self.island.voice.clone() {
            let sheet = self.stop_sheet(cx).or_else(|| self.voice_review(wide, cx));
            // Nothing counts down before them. It is said once it matters.
            let ends = self.live_limits().and_then(|(seconds, _, low)| {
                if seconds <= 30 {
                    Some("Voice ends in less than half a minute")
                } else {
                    low.then_some("Voice is close to its limit")
                }
            });
            let limits = ends.map(|words| {
                div()
                    .px(space::s12())
                    .pt(space::s6())
                    .step(text::small())
                    .text_color(cx.look().ink.secondary)
                    .child(words)
            });
            let row = self.voice_part(voice, wide, cx);
            return (
                Over::Voice,
                Some(
                    div()
                        .w(wide)
                        .flex()
                        .flex_col()
                        .children(sheet.map(|s| s.width(wide).bare()))
                        .children(limits)
                        .child(row)
                        .into_any_element(),
                ),
            );
        }
        // While the agent's place is open, what it has to say stands there.
        if self.aside_out() {
            return (Over::Nothing, None);
        }
        if self.flow.stop.is_some() {
            let sheet = self.stop_sheet(cx).map(|sheet| {
                let sheet = sheet.width(wide).bare();
                div().pt(space::s4()).child(sheet).into_any_element()
            });
            return (Over::Asks(self.flow_serial()), sheet);
        }
        if self.speaks_to_session()
            && self.place == Place::Canvas
            && self.places.open.is_none()
            && let Some(part) = self.session_part(wide, window, cx)
        {
            return (Over::Work, Some(part));
        }
        if (!over_page || self.focus_status().is_some())
            && self.show_agents()
            && !matches!(
                self.run_line(),
                Some(RunLine::Asking { .. } | RunLine::Question { .. })
            )
        {
            return if self.island.open {
                (Over::Agents, Some(self.agents_part(wide, cx)))
            } else {
                let count = self.island_runs().count();
                let says = if count == 1 {
                    "1 agent at work".into()
                } else {
                    format!("{count} agents at work").into()
                };
                let row = self.line_row(RunState::Working(Turning::Going), says, None, cx);
                (Over::Line("Agents"), Some(row))
            };
        }
        let Some(line) = self.run_line() else {
            return (Over::Nothing, None);
        };
        let quiet = match &line {
            // The page itself already shows its own permission question.
            RunLine::Asking {
                page: Some(page), ..
            } => Some(*page) == self.front_card(),
            RunLine::Asking { .. } => false,
            // What was said in the chat is answered there. Only while it works
            // with the chat closed is there something to say of it here.
            line if self.connected.agent.aside => !matches!(
                line,
                RunLine::Starting { .. } | RunLine::Working { .. } | RunLine::Stopping
            ),
            // It stands on the canvas with its answers.
            RunLine::Question { .. } => !over_page,
            _ => over_page && self.focus_status().is_none(),
        };
        if quiet {
            return (Over::Nothing, None);
        }
        if matches!(line, RunLine::Done { id, .. } if self.island.had == Some(id)) {
            return (Over::Nothing, None);
        }
        if self.island.open && line.opens() {
            return (Over::Run, Some(self.run_part(&line, wide, cx)));
        }
        let says = match &line {
            RunLine::Done { .. } => self.island.result.clone().unwrap_or_else(|| line.step()),
            line => line.step(),
        };
        let acts = self.run_actions(&line, cx);
        let row = self.line_row(line.mark(), says, Some(acts), cx);
        (Over::Line(line.word()), Some(row))
    }

    /// Whether the canvas's own tools are there: never over an open page.
    pub(super) fn has_tools(&self, cx: &Context<Self>) -> bool {
        self.places.open.is_none()
            && !self.steps_alone(cx)
            && self.beside_card(cx) > 0.
            && (self.dock.target() >= 0.5 || self.is_today())
    }

    /// Draws the island into the canvas, `well` large, and says what it covers.
    pub(super) fn render_island(
        &mut self,
        well: gpui::Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        if self.island.voice.is_none()
            && self.places.open.is_some()
            && self.focus_status().is_none()
        {
            return None;
        }
        // Full hands press what they do not mean to.
        if self.island.voice.is_none() && self.steps_alone(cx) {
            return None;
        }
        let beside = self.beside_card(cx);
        let whole = self.whole_talk(well.width, cx);
        let has_tools = self.island.voice.is_none() && whole.is_none() && self.has_tools(cx);
        // It stands in the middle of what is seen of the canvas.
        let seen = self.seen_in_well();
        let (from, room) = match whole {
            Some(talk) => (px(0.), talk),
            None => (seen.0, seen.1 - seen.0),
        };
        let most = room - space::s16() * 2.;
        if most < size::control_m() * 5. {
            return None;
        }
        let wide = size::ask().min(most - Island::pad() * 2.);
        let (over, held) = self.with_focus(wide, window, cx);
        let reduce = self.reduce();
        let island = &mut self.island;
        let came = island.over != over;
        if came {
            island.over = over;
            // What it held is gone at once; only what comes takes its time.
            island.words = Opening::new(motion::open(), motion::close());
            island.words.turn(true, reduce);
        }
        if over == Over::Nothing {
            island.laid.set((0., 0.));
            island.open = false;
            if !has_tools {
                island.height = Spring::at(0., motion::open());
                return None;
            }
        }
        // Where the bar is short of room, names are the first to go.
        let named = room >= size::named_room();
        let tools = has_tools.then(|| self.tools_row(named, most, cx));
        let island = &mut self.island;
        let (over_w, over_h) = island.laid.get();
        let tools_w = if has_tools { island.tools.get() } else { 0. };
        let foot = if has_tools {
            f32::from(Island::foot())
        } else {
            0.
        };
        let pad = f32::from(Island::pad()) * 2.;
        let (w, h) = (over_w.max(tools_w) + pad, over_h + foot);
        // It is first seen at its size, and only then moves from one to the
        // next.
        let fresh = island.height.target() == 0. || island.width.target() <= pad;
        for (spring, to) in [(&mut island.width, w), (&mut island.height, h)] {
            if fresh {
                *spring = Spring::at(to, motion::open());
            } else if spring.target() != to {
                spring.aim(to, motion::open(), reduce);
            }
        }
        let now = cx.background_executor().now();
        let mut moving = island.width.step(now);
        moving |= island.height.step(now);
        moving |= island.words.step(now);
        if moving {
            window.request_animation_frame();
        }
        let (now_w, now_h) = (px(island.width.value()), px(island.height.value()));
        let laid = island.laid.clone();
        let held = held.map(|el| {
            let el = div()
                .relative()
                .flex_none()
                .max_w(most)
                .child(el)
                .child(noted(move |size| {
                    let size = (f32::from(size.width), f32::from(size.height));
                    laid.replace(size) != size
                }));
            (el.into_any_element(), px(over_w), island.words.part())
        });
        let at = point(
            from + (room - now_w) / 2.,
            well.height - space::s16() - now_h,
        );
        let covers = Bounds::new(at, area(now_w, now_h));
        if whole.is_some() {
            // The talk ends above the field that stands over it.
            self.session_layer
                .update(cx, |l, cx| l.stands_over(px(h) + space::s16(), cx));
        }
        let seen = match (over, self.place) {
            (Over::Voice, _) => 1.,
            (Over::Nothing, _) | (_, Place::Canvas) => beside,
            _ => 1.,
        };
        let el = div()
            .absolute()
            .left(at.x)
            .top(at.y)
            .opacity(seen)
            .child(Island {
                width: now_w,
                height: now_h,
                over: held,
                tools,
            })
            .into_any_element();
        // Its shadow ends with the talk and leaves the page beside it clean.
        let el = match whole {
            Some(talk) => div()
                .absolute()
                .top_0()
                .left_0()
                .w(talk)
                .h_full()
                .overflow_hidden()
                .child(el)
                .into_any_element(),
            None => el,
        };
        Some((el, covers))
    }

    /// One line in plain words, its sign before it and what can be done
    /// about it after.
    fn line_row(
        &self,
        mark: RunState,
        says: SharedString,
        acts: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let opens = self.show_agents() || self.run_line().is_some_and(|line| line.opens());
        // What has ended has its own way out beside it.
        let more = opens && matches!(mark, RunState::Working(_) | RunState::Starting);
        let spoken = says.clone();
        div()
            .id("island-line")
            .role(gpui::Role::Button)
            .aria_label(spoken)
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::control_l() + space::s4())
            .pl(space::s12())
            .pr(space::s4())
            .when(opens, |el| {
                el.tab_index(0)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.open_run(true, cx)))
            })
            .child(creature::at_work(mark))
            .child(
                div()
                    .max_w(size::ask() - space::s32() * 2.)
                    .one_line()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .child(says),
            )
            .children(acts)
            .when(more, |el| {
                el.child(
                    Button::icon("island-open", Sign::Up, "Show more")
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, |this, _, cx| this.open_run(true, cx))),
                )
            })
            .into_any_element()
    }

    /// The head of what the line opens into, with the way back.
    fn opened_head(&self, says: SharedString, cx: &mut Context<Self>) -> gpui::Div {
        let look = cx.look();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(space::s8())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(says),
            )
            .child(
                Button::icon("island-close", Sign::Down, "Show less")
                    .size(ButtonSize::Small)
                    .on_press(self.on_shell(cx, |this, _, cx| this.open_run(false, cx))),
            )
    }

    /// Every agent at work here, each leading to its own work.
    fn agents_part(&self, wide: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let runs = &self.store.state.runs;
        let runs: Vec<_> = self
            .island_runs()
            .map(|&key| {
                let Some(run) = runs.entries.get(&key.run) else {
                    let name = self
                        .store
                        .state
                        .attention
                        .tasks
                        .get(&key.run)
                        .map(|(t, _)| super::answer::short(&t.title, 40))
                        .unwrap_or_else(|| "Agent".into());
                    return (
                        key,
                        RunState::Working(Turning::Going),
                        SharedString::from(name),
                        SharedString::from("Another workspace"),
                    );
                };
                let waits = run.permission.is_some() || run.needs_page.is_some();
                let (mark, does) = match waits {
                    true => (RunState::Waiting, "Needs you".into()),
                    false => (
                        RunState::Working(Turning::Going),
                        super::connect::agent::doing(run, &self.store),
                    ),
                };
                let asked = run.words.lines().next().unwrap_or_default();
                (run.key, mark, super::answer::short(asked, 40).into(), does)
            })
            .collect();
        let says = if runs.len() == 1 {
            "1 agent at work".into()
        } else {
            format!("{} agents at work", runs.len()).into()
        };
        div()
            .w(wide)
            .px(space::s6())
            .pt(space::s8())
            .pb(space::s4())
            .flex()
            .flex_col()
            .child(self.opened_head(says, cx).pl(space::s6()).pb(space::s4()))
            .children(
                runs.into_iter()
                    .enumerate()
                    .map(|(i, (run, mark, asked, does))| {
                        let mark = creature::at_work(mark);
                        let here = run.scope() == self.store.state.canvas.scope;
                        let pick = ListRow::new(("island-agent", i), asked)
                            .lead(mark)
                            .end(
                                div()
                                    .flex_none()
                                    .step(text::small())
                                    .text_color(look.ink.tertiary)
                                    .child(does),
                            )
                            .on_press(self.on_shell(cx, move |this, window, cx| {
                                this.island.open = false;
                                if here {
                                    this.view_agent(run.run, window, cx)
                                } else {
                                    this.connected.open_task = Some(run.run);
                                    this.switch_workspace(run.workspace, window, cx);
                                }
                            }));
                        div()
                            .flex()
                            .items_center()
                            .gap(space::s4())
                            .child(div().min_w_0().flex_1().child(pick))
                            .when(here, |el| {
                                el.child(
                                    Button::new(("agent-stop", i), "Stop")
                                        .kind(ButtonKind::Bare)
                                        .size(ButtonSize::Small)
                                        .on_press(self.on_shell(cx, move |this, _, _| {
                                            this.enqueue(super::m::Ask::Run(
                                                crate::pages::runs::RunAsk::Pause(run),
                                            ));
                                        })),
                                )
                            })
                    }),
            )
            .into_any_element()
    }

    /// The run, opened from its line: what was asked, the plan for it, what
    /// it does now, and a line to steer it.
    fn run_part(&self, line: &RunLine, wide: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let Some(running) = self.running.as_ref() else {
            return div().into_any_element();
        };
        let live = matches!(line, RunLine::Starting { .. } | RunLine::Working { .. });
        let detail = match line {
            RunLine::NotSetUp { .. } => super::status::NOT_SET_UP_LONG.into(),
            line => line.step(),
        };
        let plan = self.run_plan();
        let plan = plan.iter().filter(|_| live).map(|step| {
            div()
                .flex()
                .gap(space::s8())
                .step(text::body())
                .text_color(look.ink.secondary)
                .child(
                    div()
                        .flex_none()
                        .mt(space::s8())
                        .size(space::s4())
                        .rounded_full()
                        .bg(look.ink.faint),
                )
                .child(div().flex_1().min_w_0().lines(2).child(step.clone()))
        });
        let steer = match line {
            RunLine::Starting { id, .. } | RunLine::Working { id, .. } if *id != 0 => Some(*id),
            _ => None,
        };
        let inner = wide - space::s12() * 2.;
        let steer = steer.map(|id| self.steer(id, &running.say, inner, cx));
        div()
            .w(wide)
            .px(space::s12())
            .pt(space::s8())
            .pb(space::s6())
            .flex()
            .flex_col()
            .gap(space::s8())
            .child(self.opened_head("You asked".into(), cx))
            .child(
                div()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .lines(3)
                    .child(super::answer::short(
                        running.view.asked.lines().next().unwrap_or_default(),
                        180,
                    )),
            )
            .child(div().flex().flex_col().gap(space::s4()).children(plan))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .child(creature::at_work(line.mark()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .step(text::body())
                            .text_color(look.ink.primary)
                            .lines(3)
                            .child(detail),
                    )
                    .child(self.run_actions(line, cx)),
            )
            .children(steer)
            .into_any_element()
    }

    /// Words for a run that works: what should change.
    fn steer(
        &self,
        id: u64,
        say: &gpui::Entity<gpui_component::input::InputState>,
        wide: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let words = say.clone();
        let shell = cx.entity().downgrade();
        let send = Rc::new(move |window: &mut Window, cx: &mut App| {
            let text = words.read(cx).value().trim().to_string();
            if text.is_empty() {
                return;
            }
            let _ = shell.update(cx, |this, cx| {
                this.run_intent(RunIntent::Say { run: id, text }, window, cx)
            });
        });
        let by_key = send.clone();
        div()
            .flex()
            .items_center()
            .gap(space::s8())
            .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.key == "enter" {
                    cx.stop_propagation();
                    by_key(window, cx);
                }
            })
            .child(TextField::new(
                say,
                "Tell it what should change",
                wide - size::control_m() - space::s8(),
            ))
            .child(
                Button::icon("run-say", Sign::Send, "Send to the run")
                    .kind(ButtonKind::Main)
                    .on_press(move |window, cx| send(window, cx)),
            )
            .into_any_element()
    }

    fn run_click(
        &self,
        i: RunIntent,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        self.on_shell(cx, move |this, window, cx| {
            if !matches!(i, RunIntent::Stop(_)) {
                this.island.open = false;
            }
            this.run_intent(i.clone(), window, cx)
        })
    }

    /// What can be done about the run from its line.
    pub(super) fn run_actions(&self, line: &RunLine, cx: &mut Context<Self>) -> AnyElement {
        let close = |name: &'static str, id: u64, cx: &mut Context<Self>| {
            Button::icon("run-dismiss", Sign::Close, name)
                .size(ButtonSize::Small)
                .on_press(self.run_click(RunIntent::Dismiss(id), cx))
        };
        let button =
            |id: &'static str, label: SharedString, i: RunIntent, cx: &mut Context<Self>| {
                Button::new(id, label)
                    .kind(ButtonKind::Usual)
                    .size(ButtonSize::Small)
                    .on_press(self.run_click(i, cx))
            };
        let mut actions = Vec::new();
        match line {
            RunLine::Starting { id, .. } | RunLine::Working { id, .. } => actions.push(
                Button::new("run-stop", "Stop")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(self.run_click(RunIntent::Stop(*id), cx)),
            ),
            RunLine::Asking {
                page: Some(card), ..
            } => {
                let card = *card;
                actions.push(
                    Button::new("run-show", "Show the page")
                        .kind(ButtonKind::Main)
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, move |this, window, cx| {
                            this.open_card(card, window, cx)
                        })),
                );
            }
            RunLine::Question { .. } => {
                actions.push(button("run-answer", "Answer".into(), RunIntent::Result, cx));
            }
            RunLine::Asking { page: None, .. } | RunLine::Stopping => {}
            RunLine::Stopped { id, .. } => {
                let on = RunIntent::Continue(*id);
                actions.push(button("run-continue", "Continue".into(), on, cx));
                actions.push(close("Close", *id, cx));
            }
            RunLine::Failed { id, remedies, .. } => {
                for remedy in remedies {
                    let (name, label, i) = match remedy {
                        Remedy::TryAgain => {
                            ("run-again", "Try again".into(), RunIntent::TryAgain(*id))
                        }
                        Remedy::Continue => {
                            ("run-continue", "Continue".into(), RunIntent::Continue(*id))
                        }
                        Remedy::Open(card, label) => {
                            ("run-page", label.clone(), RunIntent::Open(*card))
                        }
                        Remedy::SetUp => ("run-setup", "Choose a model".into(), RunIntent::SetUp),
                    };
                    actions.push(button(name, label, i, cx));
                }
                actions.push(close("Leave it", *id, cx));
            }
            RunLine::NotSetUp { id } => {
                let label = "Choose a model".into();
                actions.push(button("run-setup", label, RunIntent::SetUp, cx));
                actions.push(close("Not now", *id, cx));
            }
            RunLine::Done { id, .. } => {
                actions.push(button("run-open", "Show".into(), RunIntent::Result, cx));
                actions.push(close("Close", *id, cx));
            }
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s4())
            .children(actions)
            .into_any_element()
    }

    /// Without room for all of them, those go that have another way: who
    /// codes, then how near the canvas is.
    fn tools_row(&self, named: bool, room: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let wide = self.island.tools.clone();
        let zoom = size::control_s() * 3. + space::s12();
        let least = size::control_m() * 4. + space::s32() + Island::pad() * 2.;
        let zooms = room >= least + zoom;
        let codes = room >= least + zoom + size::control_m() * 2.5;
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s2())
            .child(self.pointer_tool(cx))
            .child(apart(cx))
            .child(self.adds(cx))
            .child(self.talk_tool(named, cx))
            .when(!self.store.link.private, |el| {
                let el = el.child(self.asks(cx));
                el.children(codes.then(|| self.starts(cx)).flatten())
            })
            .when(zooms, |el| el.child(apart(cx)).child(self.nearness(cx)))
            .child(noted(move |size| {
                let now = f32::from(size.width);
                (wide.replace(now) - now).abs() > 0.5
            }))
            .into_any_element()
    }
}
