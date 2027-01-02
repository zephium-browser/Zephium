//! The place where one speaks with one's agent, beside the canvas or a page:
//! what was said, the newest at the foot, and under it the one field, with
//! what goes along with the words and what waits for a yes standing on it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    deferred, div, px, AnyElement, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Styled as _, Window,
};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::composer::Composer;
use zephium_ui::parts::{inline, Button, ButtonKind, ButtonSize, ListRow, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth};

use super::moves::folded;
use crate::shell::answer::{self, RunIntent};
use crate::shell::places::{Act, Need};
use crate::shell::status::{RunLine, NOT_SET_UP_LONG};
use crate::shell::{creature, Chrome, Shell};

/// How much of what would happen a person can see before saying yes.
const FACTS: usize = 5;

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

    /// What moves here goes on: what is heard, and what stands on the field.
    pub(in crate::shell) fn keep_hanging(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let alone = self.dialogue.read(cx).is_empty();
        self.keep_home(alone, cx);
        let reduce = self.reduce();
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
        if speech.hangs.heads_open() != hangs {
            speech.hangs.turn(hangs, reduce);
        }
        let now = cx.background_executor().now();
        if speech.hangs.step(now) || hearing {
            w.request_animation_frame();
        } else if !hangs {
            speech.need = None;
        }
    }

    /// Where words are written, with what goes along with them above, and who
    /// answers below.
    fn talk_field(&self, w: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.companion.field()?;
        let words = line.read(cx).value().trim().to_owned();
        let writes = !words.is_empty();
        let agent = &self.connected.agent;
        let begins = agent.aside && agent.start.is_some();
        // Of several, each is stopped where it stands.
        let works = {
            let mut here = self.works_here(cx);
            here.next().filter(|_| here.next().is_none())
        };
        // Without a word there one talks; with some, one says the rest.
        let name = if writes { "Dictate" } else { "Speak" };
        let speak = Button::icon("talk-speak", Sign::Speak, name).on_press(self.on_shell(
            cx,
            move |s, w, cx| match writes {
                true => s.toggle_voice(w, cx),
                false => s.start_live(w, cx),
            },
        ));
        let serial = agent.serial();
        let stop = Button::icon("talk-stop", Sign::StopFilled, "Stop")
            .kind(ButtonKind::Usual)
            .on_press(self.on_shell(cx, move |s, w, cx| match works {
                Some(key) if !begins => s.stop_here(key, w, cx),
                _ => s.run_intent(RunIntent::Stop(serial), w, cx),
            }));
        let send = Button::icon("talk-send", Sign::Send, "Send")
            .kind(ButtonKind::Main)
            .on_press(self.on_shell(cx, |s, w, cx| s.converse(None, w, cx)));
        let names = self.mention_choices(&words).into_iter().enumerate();
        let names = names.map(|(n, (id, name))| {
            ListRow::new(("talk-mention", n), name)
                .on_press(self.on_shell(cx, move |s, w, cx| s.add_mention(id, w, cx)))
                .into_any_element()
        });
        let names: Vec<_> = names.collect();
        let written = inline::composer(line, creature::ask());
        let (words, tools, ends) = match self.spoken_field(cx) {
            Some(spoken) => {
                // It keeps the keyboard, also while the voice is seen in its
                // place.
                let words = match writes {
                    true => div().child(written),
                    false => div()
                        .relative()
                        .child(div().absolute().inset_0().opacity(0.).child(written))
                        .child(div().h(text::reading().line).child(spoken.shown)),
                };
                (words, vec![], spoken.acts)
            }
            None => {
                let mut tools = vec![self.can_add(cx)];
                tools.extend(self.sees_the_page(cx));
                tools.extend(self.who_beside(cx));
                let end = match (writes, begins || works.is_some()) {
                    (true, _) => Some(send),
                    (_, true) => Some(stop),
                    _ => None,
                };
                let ends = std::iter::once(speak).chain(end);
                let ends = ends.map(IntoElement::into_any_element).collect();
                (div().child(written), tools, ends)
            }
        };
        let words = words.capture_key_down(cx.listener(Self::talk_key));
        Some(
            Composer {
                id: "talk-field".into(),
                waits: vec![],
                along: self.talk_along(cx),
                names,
                words: words.into_any_element(),
                tools,
                ends,
                writes: self.speaks_here(w, cx),
                bare: false,
                focus: Some(std::rc::Rc::new(
                    self.on_shell(cx, |s, w, cx| s.speak_here(w, cx)),
                )),
            }
            .into_any_element(),
        )
    }

    /// The list of who can answer, over the field it was opened from.
    fn picks_here(&self, room: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.picks_beside() {
            return None;
        }
        let look = cx.look();
        let panel = div()
            .id("talk-models")
            .h(self.models_high(cx).min(room))
            .overflow_hidden()
            .occlude()
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .capture_key_down(cx.listener(Self::models_key))
            .on_mouse_down_out(cx.listener(|s, _, w, cx| s.put_models_away(w, cx)))
            .child(self.models_card(cx));
        let above = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_full()
            .pb(space::s8())
            .child(panel);
        Some(deferred(above).into_any_element())
    }

    /// What it is about to do that cannot be taken back. It stands on the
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
            .pt(space::s16())
            .pb(space::s8())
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

    /// All of it, in a place this large. The face stands above it.
    pub(in crate::shell) fn speaking_place(
        &mut self,
        room: gpui::Size<Pixels>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.forget_left_out(cx);
        let look = cx.look();
        let pad = space::s8();
        let wide = room.width - pad * 2.;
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
        let need = need.map(|need| folded(hangs, wide, self.hanging(&need, cx)));
        let marked = self.marked_here(cx);
        let hears = self.companion.hears.part();
        let heard = self.heard_here(cx).filter(|_| hears > 0.);
        let heard = heard.map(|heard| {
            let inside = div().pt(space::s24()).px(pad).child(heard);
            folded(hears, wide, inside)
        });
        let unheard = self.unheard(cx);
        let needs = self.voice_needs(wide, cx);
        let can_ask = !self.store.link.private;
        let field = can_ask.then(|| self.talk_field(w, cx)).flatten();
        let top = self.above_the_talk();
        let picks = self.picks_here(room.height - top - size::field_bar() * 2., cx);
        let over = says.is_some()
            || marked.is_some()
            || waits.is_some()
            || unheard.is_some()
            || needs.is_some();
        let body = match empty {
            // Later the answer itself says what comes next.
            true if waits.is_none() && need.is_none() && hears == 0. && unheard.is_none() => {
                self.beginning(cx)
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
            .pt(top)
            .child(div().flex_1().min_h_0().child(body))
            .when(over, |el| {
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
            .children(heard.map(|heard| div().flex_none().px(pad).child(heard)))
            .children(need.map(|need| div().flex_none().px(pad).child(need)))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .pt(space::s12())
                    .children(field)
                    .children(picks),
            )
            .into_any_element()
    }

    /// The room its face has over the talk. On Windows that is beside the
    /// system's own buttons already.
    fn above_the_talk(&self) -> Pixels {
        match self.chrome {
            Chrome::Mac => size::field_bar(),
            Chrome::Windows => px(0.),
        }
    }
}
