//! The numbers an answer stands on.

use super::*;

impl AnswerLayer {
    pub(in crate::shell::answer) fn figures(
        &self,
        id: u16,
        items: &[(SharedString, SharedString, Option<Cite>)],
        room: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        look::Figures {
            room,
            id,
            items: items
                .iter()
                .enumerate()
                .map(|(i, (name, value, source))| look::Figure {
                    value: value.clone(),
                    name: name.clone(),
                    source: *source,
                    new: self.fresh(id, i),
                })
                .collect(),
            trace: self.trace(cx),
            scale: sight.scale,
        }
        .into_any_element()
    }
}
