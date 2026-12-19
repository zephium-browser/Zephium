//! The numbers an answer stands on.

use super::*;

impl AnswerLayer {
    pub(in crate::shell::answer) fn figures(
        &self,
        id: u16,
        items: &[(SharedString, SharedString, Option<Cite>)],
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        look::Figures {
            room: super::super::sheet::split(sight.wide()).0 - look::PAD * 2.,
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
