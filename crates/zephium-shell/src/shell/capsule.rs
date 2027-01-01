//! Where the one that does the work meets them while the chat is closed. On
//! the canvas it grows out of the tools at the foot, over a page it stands in
//! the lower right corner. What it hears, asks, does or has done is said there.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, point, px, size as area, AnyElement, App, Bounds, Context, Entity, InteractiveElement,
    IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled,
    Task, Window,
};
use zephium_ui::movement::{Opening, Spring};
use zephium_ui::parts::capsule::Capsule;
use zephium_ui::parts::island::Spoken;
use zephium_ui::parts::{
    Button, ButtonKind, ButtonSize, ListRow, RunState, TextField, Turning, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, size, space, text, ActiveLook as _};

use super::answer::{Remedy, RunIntent};
use super::island::noted;
use super::status::RunLine;
use super::{creature, Place, Shell};

mod focus;
pub(super) mod voice;

/// The single turn shown there.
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

/// What it holds.
#[derive(Clone, Copy, Default, PartialEq)]
enum Over {
    #[default]
    Nothing,
    Focus,
    FocusSheet,
    /// One line about the run, by its state.
    Line(&'static str),
    /// The run opened from its line.
    Run,
    /// Every agent at work here.
    Agents,
    /// A decision, by its number.
    Asks(u64),
    Voice,
}

#[derive(Default)]
pub struct CapsuleState {
    /// What the finished answer is called.
    pub result: Option<SharedString>,
    /// The line was opened.
    pub open: bool,
    pub(super) focus_open: bool,
    pub voice: Option<Voice>,
    over: Over,
    /// How far what it holds has come in, and how large it is by then.
    words: Option<Opening>,
    size: Option<(Spring, Spring)>,
    /// It has grown out of the canvas's tools.
    grown: bool,
    /// How large what it holds was laid out.
    laid: Rc<Cell<(f32, f32)>>,
    /// The one that listens, as large as it stands there.
    pub(super) face: Option<Entity<creature::Creature>>,
    /// A finished run whose answer the person has had before them.
    pub had: Option<u64>,
    /// The run that was seen at work here. What came of it is news for a
    /// moment, and then it is told at the head of the workspace.
    news: Option<u64>,
    told: Option<Task<()>>,
    /// Where it stands in the window.
    pub(super) bounds: Option<Bounds<Pixels>>,
}

/// So long something that came is news.
const NEWS: std::time::Duration = std::time::Duration::from_secs(8);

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
        self.capsule.voice = voice;
        cx.notify();
    }

    /// Someone speaks, and it is not seen in the chat.
    fn voice_apart(&self) -> Option<&Voice> {
        self.capsule.voice.as_ref().filter(|_| !self.voice_here())
    }

    /// Opens it into the run it speaks of, or closes it.
    pub fn open_run(&mut self, open: bool, cx: &mut Context<Self>) {
        self.capsule.focus_open = false;
        self.capsule.open = open;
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

    fn runs_apart(&self) -> impl Iterator<Item = &crate::pages::runs::Key> {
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

    /// What it holds now, and what that looks like.
    fn holds(&mut self, wide: Pixels, cx: &mut Context<Self>) -> (Over, Option<AnyElement>) {
        let over_page = self.place != Place::Canvas;
        if let Some(voice) = self.voice_apart().cloned() {
            let sheet = self.stop_sheet(cx).or_else(|| self.voice_review(wide, cx));
            let limits = self.voice_ends().map(|words| {
                div()
                    .px(space::s8())
                    .pt(space::s6())
                    .step(text::small())
                    .text_color(cx.look().ink.secondary)
                    .child(words)
            });
            let row = self.voice_part(voice, cx);
            return (
                Over::Voice,
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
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
        if (!over_page || self.focus_status().is_some())
            && self.show_agents()
            && !matches!(
                self.run_line(),
                Some(RunLine::Asking { .. } | RunLine::Question { .. })
            )
        {
            return if self.capsule.open {
                (Over::Agents, Some(self.agents_part(wide, cx)))
            } else {
                let count = self.runs_apart().count();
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
        if matches!(line, RunLine::Done { id, .. } if !self.is_news(id)) {
            return (Over::Nothing, None);
        }
        if self.capsule.open && line.opens() {
            return (Over::Run, Some(self.run_part(&line, wide, cx)));
        }
        let says = match &line {
            RunLine::Done { .. } => self.capsule.result.clone().unwrap_or_else(|| line.step()),
            line => line.step(),
        };
        let acts = self.run_actions(&line, cx);
        let row = self.line_row(line.mark(), says, Some(acts), cx);
        (Over::Line(line.word()), Some(row))
    }

    /// Whether what came of this one is still told here.
    pub(super) fn is_news(&self, id: u64) -> bool {
        self.capsule.news == Some(id) && self.capsule.had != Some(id)
    }

    fn follow_news(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.running.as_ref().map(|run| run.view.id) else {
            return;
        };
        match self.run_line() {
            Some(RunLine::Done { .. }) => {
                if !self.is_news(id) || self.capsule.told.is_some() {
                    return;
                }
                let window = self.window;
                self.capsule.told = Some(cx.spawn(async move |this, cx| loop {
                    cx.background_executor().timer(NEWS).await;
                    let over = this.update(cx, |this, cx| {
                        // Nobody saw it, or they have it in their hands.
                        let is_here = cfg!(test) || cx.active_window() == Some(window);
                        let over = is_here && !this.capsule.open;
                        if over && this.capsule.news == Some(id) {
                            this.capsule.news = None;
                            cx.notify();
                        }
                        over
                    });
                    if over.unwrap_or(true) {
                        break;
                    }
                }));
            }
            Some(RunLine::Failed { .. } | RunLine::Stopped { .. } | RunLine::NotSetUp { .. })
            | None => {}
            Some(_) => (self.capsule.news, self.capsule.told) = (Some(id), None),
        }
    }

    /// Draws it into a place `well` large, and says what it covers. Where the
    /// canvas's tools are, it takes them into its own piece.
    pub(super) fn render_capsule(
        &mut self,
        well: gpui::Size<Pixels>,
        seen: (Pixels, Pixels),
        tools: &mut Option<(AnyElement, Bounds<Pixels>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        self.keep_listening(cx);
        self.follow_news(cx);
        let speaks = self.voice_apart().is_some();
        let hidden = self.places.open.is_some() && self.focus_status().is_none();
        // Full hands press what they do not mean to.
        if !speaks && (hidden || self.steps_alone(cx)) {
            return None;
        }
        let most = seen.1 - seen.0 - space::s16() * 2.;
        if most < size::control_m() * 5. {
            return None;
        }
        let wide = size::ask().min(most - Capsule::pad() * 2.);
        let (over, held) = self.with_focus(wide, window, cx);
        let reduce = self.reduce();
        let now = cx.background_executor().now();
        let state = &mut self.capsule;
        // It does not go from one place to the other, but is there anew.
        if state.grown != tools.is_some() {
            state.grown = tools.is_some();
            (state.size, state.over) = (None, Over::Nothing);
        }
        if state.over != over {
            state.over = over;
            // What it held is gone at once; only what comes takes its time.
            let mut words = Opening::new(motion::open(), motion::close());
            words.turn(true, reduce);
            state.words = Some(words);
        }
        let bar = tools.as_ref().map(|(_, at)| *at);
        let held = held.filter(|_| over != Over::Nothing);
        let goes = held.is_none();
        if goes {
            state.laid.set((0., 0.));
            state.open = false;
            let out = |size: &(Spring, Spring)| bar.is_some() && size.1.value() > 0.5;
            // The tools stay, so what grew out of them goes back into them.
            if !state.size.as_ref().is_some_and(out) {
                state.size = None;
                return None;
            }
        }
        let pad = f32::from(Capsule::pad()) * 2.;
        let (over_w, over_h) = state.laid.get();
        let mut to = (over_w + pad, over_h + pad);
        if let Some(bar) = bar {
            to.0 = to.0.max(bar.size.width.into());
            if over_w <= 0. {
                to.1 = 0.;
            }
        }
        // It is first seen at its size, and only then goes from one to the
        // next.
        let known = over_w > 0.;
        let springs = state.size.get_or_insert_with(|| {
            let at = |v| Spring::at(v, motion::open());
            (at(to.0), at(to.1))
        });
        let mut moving = false;
        for (spring, to) in [(&mut springs.0, to.0), (&mut springs.1, to.1)] {
            if bar.is_none() && spring.target() <= pad {
                *spring = Spring::at(to, motion::open());
            } else if spring.target() != to {
                spring.aim(to, motion::open(), reduce);
            }
            moving |= spring.step(now);
        }
        let words = state.words.as_mut().map_or(1., |words| {
            moving |= words.step(now);
            words.part()
        });
        if moving {
            window.request_animation_frame();
        }
        let now = area(px(springs.0.value().max(0.)), px(springs.1.value().max(0.)));
        let laid = state.laid.clone();
        let fills = bar.map(|at| at.size.width - Capsule::pad() * 2.);
        let held = div()
            .relative()
            .flex_none()
            .max_w(most)
            .when_some(fills, |el, wide| el.min_w(wide))
            .children(held)
            .child(noted(move |size| {
                let size = (f32::from(size.width), f32::from(size.height));
                laid.replace(size) != size
            }))
            .into_any_element();
        if let Some((tools, bar)) = tools.take() {
            let whole = area(now.width, now.height + bar.size.height);
            let left = (bar.center().x - now.width / 2.)
                .min(seen.1 - space::s16() - now.width)
                .max(seen.0 + space::s16());
            let at = Bounds::new(point(left, bar.top() - now.height), whole);
            let words = if known { words } else { 0. };
            let el = div()
                .absolute()
                .left(at.left())
                .top(at.top())
                .opacity(self.beside_card(cx))
                .child(Capsule::new(whole, held, words).tools(tools))
                .into_any_element();
            return Some((el, at));
        }
        let at = point(
            seen.1 - space::s16() - now.width,
            well.height - space::s16() - now.height,
        );
        let el = div()
            .absolute()
            .left(at.x)
            .top(at.y)
            .when(!known, |el| el.opacity(0.))
            .child(Capsule::new(now, held, words))
            .into_any_element();
        Some((el, Bounds::new(at, now)))
    }

    /// The one that listens is there as long as somebody speaks.
    fn keep_listening(&mut self, cx: &mut Context<Self>) {
        let speaks = self.voice_apart().is_some();
        if self.capsule.face.is_some() != speaks {
            let kin = creature::chosen();
            self.capsule.face =
                speaks.then(|| creature::Creature::visiting(kin, Capsule::face(), cx));
        }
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
            .child(div().flex_1())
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
            .runs_apart()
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
                                this.capsule.open = false;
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
                this.capsule.open = false;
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
}
