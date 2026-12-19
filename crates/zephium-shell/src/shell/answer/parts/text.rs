//! A paragraph with a name.

use zephium_ui::tokens::{radius, space, text as step};

use super::*;

impl AnswerLayer {
    pub(super) fn text(
        &self,
        id: u16,
        title: &SharedString,
        text: &SharedString,
        sources: &[Cite],
        sight: &Sight,
    ) -> Drawn {
        let (s, ink) = (sight.scale, sight.look.ink.secondary);
        let new = sight.look.marked;
        let new = new.opacity(new.a * self.fresh(id, 0));
        let words = look::words(text.clone(), step::reading(), 24, ink, s)
            .rounded(s.of(radius::mark()))
            .mx(-s.of(space::s4()))
            .px(s.of(space::s4()))
            .bg(new);
        Drawn::new(title.clone(), words).from(sources.to_vec())
    }
}
