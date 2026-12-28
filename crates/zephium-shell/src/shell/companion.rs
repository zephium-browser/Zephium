//! The agent beside the canvas. The canvas says what came of the work; here
//! stands only what is not on it: the question that waits for the person,
//! what is worked on now, and what is ready elsewhere.

use gpui::{
    div, AnyElement, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
};
use zephium_ui::parts::companion::{over, Piece, Speaking};
use zephium_ui::parts::inline::{self, InputEvent, TextareaState};
use zephium_ui::parts::{Button, ButtonSize, RunState, Turning, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::places::{PlaceIntent, TaskRow, TaskState};
use super::status::{RunLine, NOT_SET_UP_LONG};
use super::{creature, Shell};

#[derive(Default)]
pub(super) struct Companion {
    line: Option<(Entity<TextareaState>, Subscription)>,
    /// What was done here before is shown too.
    earlier: bool,
}

/// How many of each are shown at once.
const MOST: usize = 5;

impl Shell {
    /// The line is there as long as the agent's place is.
    pub(super) fn keep_speaking(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.companion.line.is_some() {
            return;
        }
        let line = cx.new_line(w);
        let sub = cx.subscribe_in(&line, w, |s, _, event: &InputEvent, w, cx| match event {
            InputEvent::PressEnter { .. } => s.say_it(w, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        self.companion.line = Some((line, sub));
    }

    /// Puts the keyboard into the line.
    pub(super) fn speak_here(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((line, _)) = &self.companion.line {
            line.update(cx, |line, cx| line.focus(w, cx));
        }
    }

    pub(super) fn speaks_here(&self, w: &Window, cx: &gpui::App) -> bool {
        let line = self.companion.line.as_ref();
        line.is_some_and(|(line, _)| line.focus_handle(cx).is_focused(w))
    }

    fn say_it(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((line, _)) = &self.companion.line else {
            return;
        };
        let words = line.read(cx).value().trim().to_owned();
        if words.is_empty() {
            return;
        }
        line.update(cx, |line, cx| line.set_value("", w, cx));
        // What is chosen on the canvas goes along, as with the field.
        let about = self.attached();
        self.begin_agent(words, None, (about, true), w, cx);
        cx.notify();
    }

    fn speaking(&self, cx: &Context<Self>) -> Option<Speaking> {
        let (line, _) = self.companion.line.as_ref()?;
        let end = match line.read(cx).value().trim().is_empty() {
            true => Button::icon("say-aloud", Sign::Speak, "Speak")
                .size(ButtonSize::Small)
                .on_press(self.on_shell(cx, |s, w, cx| s.toggle_voice(w, cx))),
            false => Button::icon("say-it", Sign::Send, "Send")
                .size(ButtonSize::Small)
                .on_press(self.on_shell(cx, |s, w, cx| s.say_it(w, cx))),
        };
        Some(Speaking {
            words: inline::composer(line, "Say something").into_any_element(),
            end: end.into_any_element(),
        })
    }

    /// What waits for the person here, with its answers. While the agent's
    /// place is open the island leaves this to it.
    pub(super) fn waits_here(&self, wide: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(sheet) = self.stop_sheet(cx) {
            return Some(sheet.width(wide).bare().into_any_element());
        }
        let line = self.run_line()?;
        let says = match &line {
            RunLine::Asking { .. } | RunLine::Failed { .. } | RunLine::Stopped { .. } => {
                line.step()
            }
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

    fn work_piece(&self, role: &'static [u8; 4], task: &TaskRow, cx: &Context<Self>) -> Piece {
        let id = task.id;
        let mark = match task.state {
            TaskState::Waiting => RunState::Waiting,
            TaskState::Running => RunState::Working(Turning::Going),
            TaskState::Failed => RunState::Failed,
            _ => RunState::Done,
        };
        let came = task.outcome.as_ref();
        let line = came.map(|o| o.line.clone()).filter(|l| !l.is_empty());
        let line = line.unwrap_or_else(|| task.detail.clone());
        let picture = came.and_then(|o| o.picture.clone()).or_else(|| {
            // What it looks at right now.
            let row = self.store.state.runs.entries.get(&id)?;
            let page = row.show.or(row.needs_page)?;
            self.board.borrow().media.picture(page)
        });
        let id_of = zephium_ui::element_id(role, u128::from_be_bytes(id.bytes()));
        Piece::new(id_of, creature::at_work(mark), task.title.clone(), line)
            .when(self.twin_when(task))
            .picture(picture)
            .on_press(self.on_shell(cx, move |s, w, cx| {
                s.place_intent(PlaceIntent::OpenTask(id), w, cx)
            }))
    }

    /// All of it, in a place this large. Its first line leaves the face's
    /// place free.
    pub(super) fn beside_canvas(
        &mut self,
        room: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let here = self.workspace();
        let shown = self.connected.agent.key.map(|key| key.run);
        let pad = space::s8();
        let runs = || self.places.tasks.tasks.iter().filter(|t| t.run);
        let mine = |t: &&TaskRow| t.workspace.as_ref().map(|w| w.0) == here;
        let works: Vec<_> = runs()
            .filter(|t| matches!(t.state, TaskState::Running | TaskState::Waiting))
            // Its question stands above, with the answers.
            .filter(|t| Some(t.id) != shown || t.state == TaskState::Running)
            .take(MOST)
            .map(|t| self.work_piece(b"work", t, cx).into_any_element())
            .collect();
        let over_with = |t: &&TaskRow| !matches!(t.state, TaskState::Running | TaskState::Waiting);
        let ready: Vec<_> = runs()
            .filter(over_with)
            .filter(|t| t.fresh && Some(t.id) != shown)
            .take(MOST)
            .map(|t| self.work_piece(b"redy", t, cx).into_any_element())
            .collect();
        let before: Vec<_> = runs()
            .filter(over_with)
            .filter(|t| !t.fresh && Some(t.id) != shown)
            .filter(mine)
            .collect();
        let waits = self.waits_here(room.width - pad * 2., cx);
        let nothing = waits.is_none() && works.is_empty() && ready.is_empty();
        let quiet = nothing.then(|| {
            div()
                .px(space::s8())
                .step(text::body())
                .text_color(look.ink.tertiary)
                .child(self.tr(
                    "Say what you want done, or choose something on the canvas and ask about it.",
                ))
        });
        let group = |name: &'static str, rows: Vec<AnyElement>, cx: &Context<Self>| {
            (!rows.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .child(over(self.tr(name), cx))
                    .children(rows)
            })
        };
        let works = group("Working now", works, cx);
        let ready = group("Ready", ready, cx);
        let count = before.len();
        let earlier = self.companion.earlier.then(|| {
            let rows = before.iter().take(12);
            let rows = rows.map(|t| self.work_row(b"here", t, cx).into_any_element());
            div()
                .id("work-before")
                .max_h(room.height * 0.4)
                .overflow_y_scroll()
                .children(rows)
        });
        let foot = (count > 0).then(|| {
            let sign = match self.companion.earlier {
                true => Sign::Down,
                false => Sign::Next,
            };
            div()
                .id("earlier-here")
                .role(gpui::Role::Button)
                .aria_label("Earlier here")
                .tab_index(0)
                .flex()
                .items_center()
                .justify_between()
                .h(size::control_m())
                .px(space::s8())
                .rounded(zephium_ui::tokens::radius::row())
                .cursor_pointer()
                .hover(|el| el.bg(look.fill.quiet_hover))
                .step(text::body())
                .text_color(look.ink.secondary)
                .child(format!("{} · {count}", self.tr("Earlier here")))
                .child(
                    zephium_ui::sign::Glyph::new(sign)
                        .size(size::icon_s())
                        .color(look.ink.tertiary),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.companion.earlier = !s.companion.earlier;
                    cx.notify();
                }))
        });
        div()
            .size_full()
            .px(pad)
            .pb(space::s8())
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_start()
                    .min_h(size::field_bar())
                    .pt((size::field_bar() - size::control_l()) / 2.)
                    // The face stands at its end.
                    .pr(size::control_m() + space::s12())
                    .children(self.speaking(cx)),
            )
            .child(
                div()
                    .id("work-here")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pt(space::s16())
                    .flex()
                    .flex_col()
                    .gap(space::s24())
                    .children(waits)
                    .children(works)
                    .children(ready)
                    .children(quiet),
            )
            .children(earlier)
            .children(foot)
            .into_any_element()
    }

    /// How the face looks while the place is closed or open: what the agent is
    /// at, for anybody who only glances at it.
    pub(super) fn face_state(&self) -> creature::State {
        use creature::State;
        if self.flow.stop.is_some() {
            return State::Asks;
        }
        let seen = |id| self.island.had == Some(id);
        match self.run_line() {
            Some(RunLine::Asking { .. } | RunLine::NotSetUp { .. }) => State::Asks,
            Some(RunLine::Starting { .. } | RunLine::Working { .. } | RunLine::Stopping) => {
                State::Reads
            }
            Some(RunLine::Done { id, .. }) if !seen(id) => State::Found,
            _ if !self.store.state.runs.active.is_empty() => State::Reads,
            _ => State::Rests,
        }
    }
}

trait NewLine {
    fn new_line(&mut self, w: &mut Window) -> Entity<TextareaState>;
}

impl NewLine for Context<'_, Shell> {
    fn new_line(&mut self, w: &mut Window) -> Entity<TextareaState> {
        gpui::AppContext::new(self, |cx| {
            TextareaState::new(w, cx)
                .auto_grow(1, 6)
                .submit_on_enter(true)
                .placeholder("Say something")
        })
    }
}
