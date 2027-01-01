//! What an answer rests on besides its pages: what it asked them and they
//! said, and what it took for granted because nobody had said it. They change
//! each of that where it stands, and the answer is gone through again with it.

use zephium_ui::sign::Sign;

use super::*;

/// The same in words.
pub(in crate::shell::answer) fn based_on(parts: &[String]) -> String {
    format!("Based on: {}", parts.join("; "))
}

impl AnswerLayer {
    pub(super) fn based(
        &mut self,
        layout: &Layout,
        on: On,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (s, look) = (on.sight.scale, on.sight.look);
        if layout.told.is_none() && layout.by.is_empty() {
            return None;
        }
        let part = self.came("based");
        let told = layout.told.as_ref().map(|(question, said)| {
            let line = |words: &String, ink| {
                look::words(words.clone(), text::reading(), 3, ink, s).into_any_element()
            };
            let both = div().flex().flex_col().gap(s.of(space::s2()));
            both.child(line(question, look.ink.secondary))
                .child(line(said, look.ink.primary))
        });
        let parts = (!layout.by.is_empty()).then(|| self.went_by(&layout.by, on, cx));
        let both = div()
            .max_w(s.at(on.width.min(LINE)))
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .opacity(part)
            .children(told)
            .children(parts);
        Some(both.into_any_element())
    }

    fn went_by(&mut self, by: &[String], on: On, cx: &mut Context<Self>) -> Div {
        let (s, look) = (on.sight.scale, on.sight.look);
        let changes = on.free && on.doc.next.is_none();
        let changed = self.changed.clone().filter(|_| self.reply.is_some());
        let parts = by.iter().enumerate().map(|(n, said)| {
            if !changes {
                return look::words(said.clone(), text::reading(), 1, look.ink.primary, s)
                    .into_any_element();
            }
            if changed.as_ref() == Some(said) {
                return self
                    .line_for("Say it as it is", on.sight, cx)
                    .into_any_element();
            }
            let layer = cx.weak_entity();
            let from = said.clone();
            let change: zephium_ui::parts::Handler = std::rc::Rc::new(move |window, cx| {
                let from = from.clone();
                let _ = layer.update(cx, |layer, cx| layer.go_by_another(from, window, cx));
            });
            let change = look::Act::new(said.clone(), change).sign(Sign::Rename);
            let change = change.within(on.width, cx);
            change.draw(("based-on", n), &look, s).into_any_element()
        });
        let parts: Vec<_> = parts.collect();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(s.of(space::s8()))
            .child(look::words(
                "Based on",
                text::reading(),
                1,
                look.ink.secondary,
                s,
            ))
            .children(parts)
    }
}
