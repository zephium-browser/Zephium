//! What an answer has to know from the person, asked where they asked it, and
//! which of the things it looks for a page belongs to.

use gpui::Focusable as _;
use gpui_component::input::{Input, InputEvent};
use zephium_host::cards::runs::Asks;
use zephium_ui::parts::answer::Act;
use zephium_ui::tokens::{radius, size};

use super::*;
use crate::shell::creature;

/// How wide the line is in which they answer.
const REPLY: f32 = 420.;
const OWN_WORDS: &str = "Or say it in your own words";

/// What a run looks for, by the thing it is about: searches that set out from
/// the same name belong together. Says each thing once, and which of them
/// each search is for. `named` tells whether a word is a name at all: many
/// headings begin with "What".
pub(in crate::shell) fn subjects(
    asked: &[SharedString],
    named: impl Fn(&str) -> bool,
) -> (Vec<SharedString>, Vec<usize>) {
    let first = |s: &str| {
        let word = s.split_whitespace().next().unwrap_or_default();
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        word.chars()
            .next()
            .is_some_and(|c| c.is_uppercase() || c.is_ascii_digit())
            .then_some(word)
            .filter(|w| named(w))
            .map(str::to_lowercase)
    };
    let firsts: Vec<_> = asked.iter().map(|s| first(s)).collect();
    let all = |w: &Option<String>| w.is_some() && firsts.iter().all(|f| f == w);
    let mut names: Vec<SharedString> = Vec::new();
    let mut known: Vec<Option<&String>> = Vec::new();
    let mut of = Vec::new();
    for (i, (name, word)) in asked.iter().zip(&firsts).enumerate() {
        let same = |w: &&String| firsts.iter().filter(|f| f.as_ref() == Some(w)).count() > 1;
        let shared = word.as_ref().filter(same).filter(|_| !all(word));
        if let Some(at) = shared.and_then(|w| known.iter().position(|k| *k == Some(w))) {
            of.push(at);
            continue;
        }
        // As much of it as they all begin with.
        let mut words: Vec<&str> = name.split_whitespace().collect();
        if shared.is_some() {
            for (other, _) in asked
                .iter()
                .zip(&firsts)
                .skip(i + 1)
                .filter(|o| o.1 == word)
            {
                let same = (words.iter().zip(other.split_whitespace()))
                    .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
                    .count();
                words.truncate(same.max(1));
            }
        }
        let mut letters = words.join(" ");
        if let Some(c) = letters.chars().next() {
            letters.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
        }
        of.push(names.len());
        names.push(letters.into());
        known.push(shared);
    }
    (names, of)
}

/// Which of them a page belongs to that no search led to, by its address and
/// its name. One that names none stands where it finds room.
pub(in crate::shell) fn belongs(names: &[SharedString], url: &str, title: &str) -> Option<usize> {
    let plain = |s: &str| {
        let letters = s.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect::<String>()
    };
    let (url, title) = (plain(url), plain(title));
    let named = |s: &str| {
        let word = s.split_whitespace().next().map(plain).unwrap_or_default();
        word.chars().count() > 2 && (url.contains(&word) || title.contains(&word))
    };
    names.iter().position(|n| named(n))
}

impl AnswerLayer {
    /// What only they know. Until they press an answer or say it in their own
    /// words, nothing goes on.
    pub(super) fn asks_first(&mut self, asks: &Asks, sight: &Sight, cx: &mut Context<Self>) -> Div {
        let (s, look) = (sight.scale, sight.look);
        let mark = creature::small(creature::State::Asks, s.of(size::control_s()));
        let ink = match asks.waits() {
            true => look.ink.primary,
            false => look.ink.secondary,
        };
        let says = look::words(asks.question.clone(), text::lead(), 3, ink, s);
        let answers = asks.answers.iter().filter(|_| asks.waits());
        let answers = answers.enumerate().map(|(n, answer)| {
            let words = answer.clone();
            let press = self.act(cx, move |_, cx| cx.emit(AnswerIntent::Said(words.clone())));
            Act::new(answer.clone(), press).draw(("their-answer", n), &look, s)
        });
        let answers: Vec<_> = answers.collect();
        let field = (asks.waits()).then(|| self.line_for(OWN_WORDS, sight, cx));
        let said = asks.said.clone();
        let said = said.map(|said| look::words(said, text::lead(), 3, look.ink.primary, s));
        let answers = asks.waits().then(|| {
            let line = div().flex().flex_wrap().gap(s.of(space::s8()));
            line.children(answers)
        });
        let both = div()
            .flex()
            .items_start()
            .gap(s.of(space::s8()))
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s12()))
                    .child(says)
                    .children(said)
                    .children(answers)
                    .children(field),
            );
        self.opening(("asks", &asks.question), both)
    }

    /// The line they say something to it in.
    pub(super) fn line_for(
        &mut self,
        says: &'static str,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let (s, look) = (sight.scale, sight.look);
        let step = text::reading();
        let line = match &self.reply {
            Some((state, _)) => gpui::Styled::h(Input::new(state), s.of(step.line))
                .appearance(false)
                .px_0()
                .py_0()
                .text_size(s.step(step).size)
                .line_height(s.step(step).line)
                .aria_label(says)
                .into_any_element(),
            None => look::words(says, step, 1, look.ink.tertiary, s).into_any_element(),
        };
        div()
            .id("reply")
            .w(s.at(REPLY))
            .max_w_full()
            .px(s.of(space::s12()))
            .py(s.of(space::s6()))
            .rounded(s.of(radius::row()))
            .bg(look.fill.quiet)
            .text_color(look.ink.primary)
            .cursor_text()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.focus_reply(None, window, cx);
            }))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" && this.doc.is_some() {
                    cx.stop_propagation();
                    this.reply = None;
                    cx.notify();
                }
            }))
            .child(line)
    }

    /// Lets them put something else in place of what it took for granted.
    pub(super) fn go_by_another(
        &mut self,
        from: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reply = None;
        self.changed = Some(from.clone());
        self.focus_reply(Some(from), window, cx);
    }

    /// Puts the keyboard into it. `from` is what stands there to be changed,
    /// where it is not empty.
    pub(super) fn focus_reply(
        &mut self,
        from: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was = from.clone();
        let (state, _) = self.reply.get_or_insert_with(|| {
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(zephium_ui::parts::inline::hint(OWN_WORDS))
                    .default_value(from.unwrap_or_default())
            });
            let sub = cx.subscribe_in(&state, window, move |this, state, e, _, cx| {
                if !matches!(e, InputEvent::PressEnter { .. }) {
                    return cx.notify();
                }
                let words = state.read(cx).value().trim().to_owned();
                if words.is_empty() || words.len() > zephium_host::cards::runs::MOST_WORDS {
                    return;
                }
                this.reply = None;
                match &was {
                    Some(was) if *was == words => cx.notify(),
                    Some(was) => {
                        let words = format!("Not “{was}”, but “{words}”.");
                        cx.emit(AnswerIntent::Said(words));
                    }
                    None => cx.emit(AnswerIntent::Said(words)),
                }
            });
            (state, sub)
        });
        state.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// They answered, and it is not asked again.
    pub(in crate::shell) fn answered_with(&mut self, words: SharedString, cx: &mut Context<Self>) {
        self.reply = None;
        let asks = self.question.as_mut().and_then(|q| q.asks.as_mut());
        if let Some(asks) = asks.filter(|asks| asks.waits()) {
            asks.said = Some(words.into());
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_for_one_thing_stand_together_and_pages_find_theirs() {
        let asked = [
            "Plausible Analytics pricing",
            "Umami analytics pricing",
            "Plausible cookies consent",
            "best folding bike",
            "best small bike",
            "Umami self hosting",
        ];
        let (names, of) = subjects(&asked.map(SharedString::from), |_| true);
        let first = "Best folding bike";
        assert_eq!(names, ["Plausible", "Umami", first, "Best small bike"]);
        assert_eq!(of, [0, 1, 0, 2, 3, 1]);
        let page = belongs(&names, "https://umami.is/pricing", "Pricing");
        assert_eq!(page, Some(1));
        assert_eq!(belongs(&names, "https://a.example/", "Bikes"), None);
        // All about one thing: what sets them apart is the rest.
        let (names, _) = subjects(&["GPUI layout".into(), "GPUI text".into()], |_| true);
        assert_eq!(names, ["GPUI layout", "GPUI text"]);
        // "What" is no name, however often a heading begins with it.
        let asked = ["What it is", "What it costs", "How it feels"].map(SharedString::from);
        let (names, _) = subjects(&asked, |w| w == "GPUI");
        assert_eq!(names, asked);
    }
}
