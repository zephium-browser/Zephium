//! The field as it is tried in the first start: the same part, at its own
//! size, hanging from the top of the window. What is written in it is taken
//! along into the app.

use std::time::Instant;

use gpui::{
    div, point, px, AnyElement, AppContext as _, Bounds, Context, Entity, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement, StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::search::SearchEngine;
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::movement::Opening;
use zephium_ui::parts::field::{body, tall, Field, Found, Hang, Rest, Under, Writing};
use zephium_ui::parts::{KeyHint, Lead, ListRow, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{motion, radius, size, space, text, ActiveLook as _};

use super::act;
use super::start::Step;
use crate::shell::Shell;

const HINT: &str = "Search, ask or open";

const EXAMPLES: [(Sign, &str, &str); 3] = [
    (Sign::Page, "wikipedia.org", "An address opens its page"),
    (
        Sign::Search,
        "quiet hotels in Lisbon",
        "A few words are searched for, and you keep what you like",
    ),
    (
        Sign::Agent,
        "Find the cheapest train from Lisbon to Porto on Friday",
        "Work is done for you, step by step, where you can see it",
    ),
];

pub(in crate::shell) struct Trial {
    open: Opening,
    input: Option<(Entity<InputState>, gpui::Subscription)>,
    writes: Option<gpui::Task<()>>,
}

impl Default for Trial {
    fn default() -> Self {
        Self {
            open: Opening::field(),
            input: None,
            writes: None,
        }
    }
}

impl Trial {
    pub(super) fn turn(&mut self, open: bool, reduce: bool) {
        self.open.turn(open, reduce);
        if !open {
            self.writes = None;
        }
    }
    pub(super) fn step(&mut self, now: Instant) -> bool {
        self.open.step(now)
    }
}

impl Shell {
    fn trial_input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let kept = self.everyday.start.as_ref();
        if let Some((input, _)) = kept.and_then(|s| s.field.input.as_ref()) {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx));
        let sub = cx.subscribe_in(&input, window, |this, _, e: &InputEvent, window, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.leave_for_the_field(true, window, cx);
            } else {
                cx.notify();
            }
        });
        if let Some(start) = &mut self.everyday.start {
            start.field.input = Some((input.clone(), sub));
        }
        input
    }

    /// Leaves with what is written; Return goes there as well.
    pub(super) fn leave_for_the_field(
        &mut self,
        go: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let words = self.trial_input(window, cx).read(cx).value().to_string();
        let go = go && !words.trim().is_empty();
        self.end_start(Some(words), window, cx);
        if go {
            self.accept_field(window, cx);
        }
    }

    fn open_trial(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let reduce = self.reduce();
        let input = self.trial_input(window, cx);
        if let Some(start) = &mut self.everyday.start {
            start.field.turn(true, reduce);
        }
        input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
        input
    }

    /// Writes an example in the field, letter by letter.
    pub fn try_example(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, words, _)) = EXAMPLES.get(n) else {
            return;
        };
        let input = self.open_trial(window, cx);
        if self.reduce() {
            input.update(cx, |input, cx| input.set_value(*words, window, cx));
            return;
        }
        input.update(cx, |input, cx| input.set_value("", window, cx));
        let writes = cx.spawn_in(window, async move |_, cx| {
            let ends = words.char_indices().map(|(at, c)| at + c.len_utf8());
            let mut before = "";
            for end in ends {
                cx.background_executor().timer(motion::letter()).await;
                let goes_on = input.update_in(cx, |input, window, cx| {
                    // The person writes: it is theirs now.
                    if input.value().as_ref() != before {
                        return false;
                    }
                    input.set_value(&words[..end], window, cx);
                    true
                });
                if !goes_on.unwrap_or(false) {
                    return;
                }
                before = &words[..end];
            }
        });
        if let Some(start) = &mut self.everyday.start {
            start.field.writes = Some(writes);
        }
    }

    /// Letters go to the field wherever one is in the last step.
    pub(super) fn trial_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = self
            .places
            .hands
            .middle
            .focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window));
        if !here || !self.at_the_field() || e.keystroke.modifiers.modified() {
            return;
        }
        let Some(typed) = e.keystroke.key_char.clone() else {
            return;
        };
        if typed.trim().is_empty() || typed.chars().any(char::is_control) {
            return;
        }
        let input = self.open_trial(window, cx);
        input.update(cx, |input, cx| {
            let words = format!("{}{typed}", input.value());
            input.set_value(words, window, cx);
        });
        cx.stop_propagation();
    }

    pub(super) fn try_step(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let rows = EXAMPLES.iter().enumerate().map(|(n, (sign, words, what))| {
            div()
                .id(("try-row", n))
                .role(gpui::Role::Button)
                .aria_label(format!("{words}. {what}"))
                .tab_index(0)
                .flex()
                .items_center()
                .gap(space::s16())
                .min_h(size::table_row() + space::s24())
                .px(space::s24())
                .bg(look.tone.raised)
                .hover(|el| el.bg(look.tone.overlay))
                .lit(radius::card(), look.edge(Relief::Level, Reach::Panel))
                .on_click(cx.listener(move |this, _, window, cx| this.try_example(n, window, cx)))
                .child(
                    Glyph::new(*sign)
                        .size(size::icon_l())
                        .color(look.ink.secondary),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .one_line()
                                .step(text::title())
                                .text_color(look.ink.primary)
                                .child(*words),
                        )
                        .child(
                            div()
                                .step(text::body())
                                .text_color(look.ink.tertiary)
                                .child(*what),
                        ),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .children(rows)
            .into_any_element()
    }

    /// What Return does with these words.
    fn trial_row(&self, words: &str) -> ListRow {
        let example = EXAMPLES.iter().find(|(_, w, _)| *w == words);
        let sign = match example {
            Some((sign, _, _)) => *sign,
            None if !words.contains(' ') && words.contains('.') => Sign::Page,
            None => Sign::Search,
        };
        let engine =
            SearchEngine::from_id(&self.word(zephium_core::preferences::Preference::Engine, ""));
        let name = match sign {
            Sign::Page => format!("Open {words}"),
            Sign::Agent => "Do this for me".to_owned(),
            _ => format!("Search {}", engine.unwrap_or_default().name()),
        };
        ListRow::new("trial-row", name)
            .lead(Glyph::new(sign).size(size::icon_m()))
            .end(KeyHint("↩".into()))
    }

    /// `come` is how far the last step has come: the field arrives with it.
    pub(super) fn trial_field(
        &mut self,
        come: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if come <= 0. {
            return None;
        }
        let input = self.trial_input(window, cx);
        let words = input.read(cx).value().trim().to_owned();
        let open = self.everyday.start.as_ref()?.field.open.part();
        // It slides out of the window's top edge. The other edges of the
        // canvas it hangs in lie outside the window.
        let whole = window.viewport_size();
        let (rim, up) = (size::rim(), size::field_bar() * (1. - come.min(1.)));
        let well = Bounds::from_corners(
            point(-rim, -up - px(1.)),
            point(whole.width + rim, whole.height + rim),
        );
        let rows = if words.is_empty() { 0. } else { 1. };
        let hang = Hang {
            well,
            whole: well,
            open,
            beside: px(0.),
            corners: (None, None),
            over: None,
            tall: tall(size::control_l() * rows),
            below: px(0.),
        };
        let rest = Rest {
            lead: Lead::Sign(Sign::Search),
            words: HINT.into(),
            detail: None,
            aside: false,
            hint: true,
            keys: Some(crate::shell::side::keys("L")),
        };
        let writing = Writing {
            input,
            typed: !words.is_empty(),
            hint: HINT.into(),
        };
        let mut field = Field::new(hang, rest, writing).on_open(act(cx, |this, window, cx| {
            this.open_trial(window, cx);
        }));
        if !words.is_empty() {
            let row = self.trial_row(&words).on_press(act(cx, |this, window, cx| {
                this.leave_for_the_field(true, window, cx)
            }));
            field = field.part(Found::new("trial-found", vec![row], 0, false));
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .child(body(hang, Under::Own))
                .child(field)
                .into_any_element(),
        )
    }

    fn at_the_field(&self) -> bool {
        let start = self.everyday.start.as_ref();
        start.is_some_and(|s| s.step() == Step::Try)
    }
}
