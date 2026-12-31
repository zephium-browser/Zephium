//! The place where one speaks with one's agent, beside the canvas or a page:
//! one field at the top beside its face, what waits for a yes hanging from
//! it, and under it what was said, the newest first.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    deferred, div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, SharedString, Styled as _, Window,
};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::companion::{Made, Unsaid};
use zephium_ui::parts::field::models::Models;
use zephium_ui::parts::{
    inline, Button, ButtonKind, ButtonSize, Handler, ListRow, Stand, StandMark, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth};

use super::ask::Begins;
use super::moves::folded;
use crate::shell::answer::{self, RunIntent};
use crate::shell::places::{words, Act, Need, TaskRow, TaskState};
use crate::shell::status::{RunLine, NOT_SET_UP_LONG};
use crate::shell::{creature, Chrome, Shell};

/// How much of what would happen a person can see before saying yes.
const FACTS: usize = 5;

/// The creature, where there is nothing else.
const HOME: f32 = 144.;

/// So many days are left, in words.
fn days_left(days: i32) -> SharedString {
    const NAMES: [&str; 6] = ["Two", "Three", "Four", "Five", "Six", "Seven"];
    match days {
        ..0 => "Still to do".into(),
        0 => "Due today".into(),
        1 => "Due tomorrow".into(),
        n => match NAMES.get(n as usize - 2) {
            Some(name) => format!("{name} days left").into(),
            None => "Next here".into(),
        },
    }
}

impl Shell {
    /// What waits for the person here, with its answers. While the agent's
    /// place is open the island leaves this to it.
    pub(in crate::shell) fn waits_here(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // That one hangs from the field or is asked in the talk itself.
        if self.flow.stop.is_some() {
            return None;
        }
        let line = self.run_line()?;
        let says = match &line {
            RunLine::Asking { .. } => line.step(),
            RunLine::NotSetUp { .. } => NOT_SET_UP_LONG.into(),
            _ => return None,
        };
        let look = cx.look();
        let acts = self.run_actions(&line, cx);
        Some(
            div()
                .px(space::s8())
                .flex()
                .flex_col()
                .gap(space::s8())
                .child(
                    div()
                        .flex()
                        .gap(space::s8())
                        .child(creature::at_work(line.mark()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .step(text::title())
                                .text_color(look.ink.primary)
                                .child(says),
                        ),
                )
                .child(div().pl(size::icon_l() + space::s8()).child(acts))
                .into_any_element(),
        )
    }

    /// What moves here goes on: the room in the field, and what hangs from it.
    pub(in crate::shell) fn keep_hanging(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let alone = self.dialogue.read(cx).is_empty();
        if self.companion.home.is_some() != alone {
            let kin = creature::chosen();
            let it = alone.then(|| creature::Creature::visiting(kin, gpui::px(HOME), cx));
            self.companion.home = it;
        }
        let reduce = self.reduce();
        let writes = !self.typed_here(cx).is_empty() || self.picks_beside();
        let need = self.stop_need().filter(|_| !self.asked_in_talk());
        let hangs = need.is_some();
        if hangs {
            self.companion.need = need;
        }
        let heard = self.heard_now(cx);
        let hears = heard.is_some();
        let asked = self.question_serial;
        let speech = &mut self.companion;
        if let Some(heard) = heard {
            (speech.heard, speech.before) = (heard, asked);
        }
        if speech.hears.heads_open() != hears {
            // What became a question stands at its place in the talk.
            speech.hears.turn(hears, reduce || speech.before != asked);
        }
        let hearing = speech.hears.step(cx.background_executor().now());
        let leads = speech.hears.heads_open();
        self.dialogue.update(cx, |d, cx| d.hears(leads, cx));
        let speech = &mut self.companion;
        if speech.grows.heads_open() != writes {
            speech.grows.turn(writes, reduce);
        }
        if speech.hangs.heads_open() != hangs {
            speech.hangs.turn(hangs, reduce);
        }
        let now = cx.background_executor().now();
        let grows = speech.grows.step(now);
        if speech.hangs.step(now) || grows || hearing {
            w.request_animation_frame();
        } else if !hangs {
            speech.need = None;
        }
    }

    /// On Windows the face stands above, beside the system's buttons.
    fn field_wide(&self) -> Pixels {
        let beside = match self.chrome {
            Chrome::Mac => size::control_m() + space::s8(),
            Chrome::Windows => gpui::px(0.),
        };
        size::agent() - space::s8() * 2. - beside
    }

    /// Where words are written. It is one line until there are any, and then
    /// has room for what goes with them.
    fn talk_field(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.companion.field()?;
        let look = cx.look();
        let words = line.read(cx).value().trim().to_owned();
        let writes = !words.is_empty();
        let grows = self.companion.grows.part();
        let agent = &self.connected.agent;
        let begins = agent.aside && agent.start.is_some();
        // Of several, each is stopped where it stands.
        let works = {
            let mut here = self.works_here(cx);
            here.next().filter(|_| here.next().is_none())
        };
        // Without a word there one talks; with some, one says the rest.
        let aloud = self.on_shell(cx, move |s, w, cx| match writes {
            true => s.toggle_voice(w, cx),
            false => s.start_live(w, cx),
        });
        let spoken = self.spoken_field(cx);
        let aloud: Handler = std::rc::Rc::new(aloud);
        // Both are there while the field grows, each under its own name.
        let speak = |id: &'static str| {
            let aloud = aloud.clone();
            let name = if writes { "Dictate" } else { "Speak" };
            Button::icon(id, Sign::Speak, name).on_press(move |w, cx| aloud(w, cx))
        };
        let rests = if begins || works.is_some() {
            let serial = agent.serial();
            Button::icon("talk-stop", Sign::Stop, "Stop").on_press(self.on_shell(
                cx,
                move |s, w, cx| match works {
                    Some(key) if !begins => s.stop_here(key, w, cx),
                    _ => s.run_intent(RunIntent::Stop(serial), w, cx),
                },
            ))
        } else {
            speak("talk-aloud")
        };
        // What stands at its end in one line, in the middle of that line.
        let edge = (size::control_l() - size::control_m()) / 2.;
        let rests = (grows < 1. && spoken.is_none()).then(|| {
            div()
                .absolute()
                .top(edge)
                .right(edge)
                .opacity(1. - grows)
                .child(rests)
        });
        let names = self.mention_choices(&words).into_iter().enumerate();
        let names: Vec<_> = names
            .map(|(n, (id, name))| {
                ListRow::new(("talk-mention", n), name)
                    .on_press(self.on_shell(cx, move |s, w, cx| s.add_mention(id, w, cx)))
            })
            .collect();
        let along = self.talk_along(writes, cx);
        let tools = (grows > 0. && spoken.is_none()).then(|| {
            let send = Button::icon("talk-send", Sign::Send, "Send")
                .kind(ButtonKind::Main)
                .on_press(self.on_shell(cx, |s, w, cx| s.converse(None, w, cx)));
            let row = div()
                .flex()
                .items_center()
                .gap(space::s4())
                .px(space::s6())
                .pb(space::s6())
                .child(self.can_add(cx))
                .child(self.model_choice(true, false, cx))
                .child(div().flex_1())
                .child(speak("talk-speak"))
                .child(send);
            folded(grows, self.field_wide(), row)
        });
        let line_high = text::body().line;
        let hidden = spoken.is_some() && !writes;
        let end = match spoken.is_some() {
            true => space::s8(),
            false => size::control_m() + edge * 2.,
        };
        let corner = radius::card();
        Some(
            div()
                .id("talk-field")
                .relative()
                .flex()
                .flex_col()
                .min_h(size::control_l())
                .rounded(corner)
                .bg(look.fill.quiet)
                .lit(corner, look.edge(Relief::Field, Reach::Control))
                .capture_key_down(cx.listener(Self::talk_key))
                .child(
                    div()
                        .pl(space::s8())
                        .pr(end)
                        .py((size::control_l() - line_high) / 2.)
                        // It keeps the keyboard, also while the voice is seen
                        // in its place.
                        .when(hidden, |el| el.absolute().inset_0().opacity(0.))
                        .child(inline::field(line, creature::ask())),
                )
                .children(spoken)
                .when(!along.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(space::s4())
                            .px(space::s6())
                            .pb(space::s6())
                            .children(along),
                    )
                })
                .when(!names.is_empty(), |el| {
                    el.child(div().px(space::s4()).pb(space::s4()).children(names))
                })
                .children(tools)
                .children(rests)
                .into_any_element(),
        )
    }

    /// The list of who can answer, under the field it was opened from.
    fn picks_here(&self, room: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.picks_beside() {
            return None;
        }
        let look = cx.look();
        let high = match self.without_models(cx).is_some() {
            true => Models::height_without(),
            false => Models::height(),
        };
        let panel = div()
            .id("talk-models")
            .h(high.min(room))
            .overflow_hidden()
            .occlude()
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .capture_key_down(cx.listener(Self::models_key))
            .on_mouse_down_out(cx.listener(|s, _, w, cx| s.put_models_away(w, cx)))
            .child(self.models_card(cx));
        let below = div()
            .absolute()
            .left_0()
            .right_0()
            .top_full()
            .pt(space::s8())
            .child(panel);
        Some(deferred(below).into_any_element())
    }

    /// What it is about to do that cannot be taken back. It hangs from the
    /// field: a yes, a no, or other words.
    fn hanging(&self, need: &Need, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let answers = need.answers.iter().enumerate().rev();
        // Stopping all of it is at the field, not here.
        let stops = |act: &Act| matches!(act, Act::Flow(crate::shell::flow::FlowIntent::Stop(_)));
        let answers = answers.filter(|(_, (.., act))| !stops(act));
        let mut answers: Vec<_> = answers.collect();
        answers.reverse();
        let main = answers.first().map(|(n, _)| *n);
        let answers = answers.into_iter().map(|(n, (name, _, act))| {
            let act = act.clone();
            Button::new(("talk-yes", n), name.clone())
                .kind(match Some(n) == main {
                    true => ButtonKind::Main,
                    false => ButtonKind::Usual,
                })
                .on_press(self.on_shell(cx, move |s, w, cx| s.need_act(&act, w, cx)))
        });
        let answers: Vec<_> = answers.collect();
        let site = self.flow.stop.as_ref().map(|stop| stop.site.clone());
        let icon = site.as_ref().and_then(|site| {
            let host = crate::media::site(site).unwrap_or_else(|| site.to_string());
            self.board.borrow().site_icon(&host)
        });
        let facts = need.facts.iter().take(FACTS).map(|(name, value)| {
            div()
                .flex()
                .items_baseline()
                .gap(space::s16())
                .min_h(size::control_s())
                .child(
                    div()
                        .flex_none()
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .child(*name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_right()
                        .lines(3)
                        .step(text::body())
                        .text_color(look.ink.primary)
                        .child(value.clone()),
                )
        });
        let facts: Vec<_> = facts.collect();
        let corner = radius::window();
        div()
            .pt(space::s8())
            // Room for what it casts.
            .pb(space::s24())
            .child(
                div()
                    .id("talk-hangs")
                    .flex()
                    .flex_col()
                    .gap(space::s12())
                    .p(space::s16())
                    .rounded(corner)
                    .bg(look.tone.raised)
                    .shadow(look.shadow(Depth::Card))
                    .lit(corner, look.edge(Relief::Raised, Reach::Panel))
                    .child(
                        div()
                            .flex()
                            .gap(space::s12())
                            .children(icon.map(|icon| {
                                gpui::img(icon)
                                    .flex_none()
                                    .size(size::control_l())
                                    .rounded(radius::row())
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .step(text::title())
                                            .text_color(look.ink.primary)
                                            .child(need.asks.clone()),
                                    )
                                    .child(
                                        div()
                                            .step(text::body())
                                            .text_color(look.ink.secondary)
                                            .child(need.means.clone()),
                                    ),
                            ),
                    )
                    .when(!facts.is_empty(), |el| el.child(div().children(facts)))
                    .children(need.always.as_ref().map(|site| self.always_tick(site, cx)))
                    .child(div().flex().gap(space::s8()).children(answers)),
            )
            .into_any_element()
    }

    /// What is next in this workspace, where nothing is open or chosen.
    fn next_here(&self) -> Option<&TaskRow> {
        let here = self.workspace()?;
        let tasks = self.places.tasks.tasks.iter();
        tasks
            .filter(|t| t.state == TaskState::Ready && !t.run && !t.agent && t.due.is_some())
            .filter(|t| t.workspace.as_ref().is_some_and(|(id, _)| *id == here))
            .min_by_key(|t| t.due)
    }

    /// Nothing was said and nothing is due: there is only the one who
    /// listens. It wakes when somebody comes, and looks up from what it is
    /// told.
    fn waits_for_them(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(it) = self.companion.home.clone() else {
            return div().into_any_element();
        };
        let still = cx.look().reduce_motion;
        let state = match self.companion.grows.heads_open() || self.voice.held.is_some() {
            true => creature::State::Reads,
            false => creature::State::Rests,
        };
        // Told in the next frame: this one is being drawn.
        if it.read(cx).state() != state {
            let it = it.clone();
            cx.defer(move |cx| it.update(cx, |it, cx| it.to(state, still, cx)));
        }
        let home = self.dialogue.read(cx).home(HOME, it);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .child(div().flex_grow(2.))
            .child(home)
            .child(div().flex_grow(3.))
            .into_any_element()
    }

    /// Before anything was said: what they have before them, what one could
    /// say of it, or what is next here.
    fn beginning(&self, begins: Option<Begins>, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let head = |words: SharedString| {
            div()
                .lines(3)
                .step(text::heading())
                .text_color(look.ink.primary)
                .child(words)
        };
        let place = div().flex().flex_col().px(space::s16()).gap(space::s12());
        let Some(begins) = begins else {
            let Some(task) = self.next_here() else {
                return self.waits_for_them(cx);
            };
            let today = self.today();
            let due = task.due.unwrap_or(today);
            let left = (-1..8).find(|n| today.add_days(*n) == Some(due));
            let left = left.unwrap_or(if due < today { -1 } else { 8 });
            let (id, when) = (task.id, words::say_day(due, today));
            return place
                .child(head(days_left(left)))
                .child(Made {
                    gone: false,
                    marks: vec![],
                    id: "talk-next".into(),
                    lead: StandMark::new(Stand::Todo)
                        .size(size::icon_m())
                        .into_any_element(),
                    name: task.title.clone(),
                    line: None,
                    end: when.into(),
                    lit: false,
                    over: None,
                    press: Some(std::rc::Rc::new(self.on_shell(cx, move |s, w, cx| {
                        s.open_pin(id, w, cx);
                    }))),
                })
                .into_any_element();
        };
        let asks = begins.asks.into_iter().enumerate().map(|(n, asks)| {
            Unsaid::new(("talk-begin", n), asks)
                .on_press(self.on_shell(cx, move |s, w, cx| {
                    s.write_here(asks, w, cx);
                    s.converse(None, w, cx);
                }))
                .into_any_element()
        });
        let mut asks: Vec<_> = asks.collect();
        if let Some(to) = begins.works {
            let (_, who) = crate::shell::sessions::known(&to);
            asks.push(
                Unsaid::new("talk-work", format!("Give it to {who}"))
                    .on_press(self.on_shell(cx, move |s, w, cx| {
                        let handed = crate::shell::sessions::Handed {
                            to: to.clone(),
                            words: String::new(),
                            this: true,
                        };
                        s.give_over(handed, w, cx)
                    }))
                    .into_any_element(),
            );
        }
        place
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s4())
                    .child(
                        div()
                            .one_line()
                            .step(text::body())
                            .text_color(look.ink.secondary)
                            .child(begins.line),
                    )
                    .child(head(begins.name)),
            )
            .child(div().flex().flex_col().children(asks))
            .into_any_element()
    }

    /// The words that are marked on the page, which a question would be about.
    fn marked_here(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.page_along()?;
        let marked = self.front.tools.about.as_ref()?.marked.as_ref()?;
        let look = cx.look();
        let watch = Button::new("watch-marked", "Watch this")
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, |s, w, cx| {
                if let Some(id) = s.open_page_id() {
                    s.watch_card(id, "this changes", None, w, cx)
                }
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(space::s8())
                .px(space::s12())
                .py(space::s8())
                .rounded(radius::card())
                .bg(look.fill.quiet)
                .child(
                    div()
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .child(answer::short(marked, 240)),
                )
                .child(watch)
                .into_any_element(),
        )
    }

    /// All of it, in a place this large. The face stands beside the field.
    pub(in crate::shell) fn speaking_place(
        &mut self,
        room: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.forget_left_out(cx);
        let look = cx.look();
        let pad = space::s8();
        let empty = self.dialogue.read(cx).is_empty();
        let says = self.page_says().map(|words| {
            div()
                .px(pad)
                .step(text::body())
                .text_color(look.ink.secondary)
                .child(self.tr(words))
        });
        let waits = self.waits_here(cx);
        let hangs = self.companion.hangs.part();
        let need = self.companion.need.clone().filter(|_| hangs > 0.);
        let need = need.map(|need| folded(hangs, room.width - pad * 2., self.hanging(&need, cx)));
        let marked = self.marked_here(cx);
        let hears = self.companion.hears.part();
        let heard = self.heard_here(cx).filter(|_| hears > 0.);
        let heard = heard.map(|heard| {
            let inside = div().pt(space::s24()).px(pad).child(heard);
            folded(hears, room.width - pad * 2., inside)
        });
        let unheard = self.unheard(cx);
        let needs = self.voice_needs(room.width - pad * 2., cx);
        let can_ask = !self.store.link.private;
        let field = can_ask.then(|| self.talk_field(cx)).flatten();
        let picks = self.picks_here(room.height - size::field_bar() * 2., cx);
        let under = says.is_some()
            || marked.is_some()
            || waits.is_some()
            || unheard.is_some()
            || needs.is_some();
        let body = match empty {
            // Later the answer itself says what comes next.
            true if waits.is_none() && need.is_none() && hears == 0. && unheard.is_none() => {
                let begins = self.begins_with(cx);
                self.beginning(begins, cx)
            }
            true => div().into_any_element(),
            false => self
                .dialogue
                .clone()
                .cached(gpui::StyleRefinement::default().size_full())
                .into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .pt(space::s2())
                    .pl(pad)
                    .w(self.field_wide() + pad)
                    .children(field)
                    .children(picks),
            )
            .when(under, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .flex_col()
                        .gap(space::s12())
                        .pt(space::s12())
                        .px(pad)
                        .children(says)
                        .children(unheard.map(|it| div().px(pad).child(it)))
                        .children(needs)
                        .children(marked)
                        .children(waits),
                )
            })
            .children(need.map(|need| div().flex_none().px(pad).child(need)))
            .children(heard.map(|heard| div().flex_none().px(pad).child(heard)))
            .child(div().flex_1().min_h_0().pt(space::s24()).child(body))
            .into_any_element()
    }
}
