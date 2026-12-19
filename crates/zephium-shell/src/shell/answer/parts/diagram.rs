//! How things hang together.

use super::*;

impl AnswerLayer {
    pub(super) fn diagram(
        &self,
        block: &Block,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<Drawn> {
        let Part::Diagram {
            title,
            nodes,
            edges,
        } = &block.part
        else {
            return None;
        };
        let drawing = look::Diagram {
            id: block.id,
            joints: nodes
                .iter()
                .map(|n| look::Joint {
                    name: n.label.clone(),
                    note: n.note.clone(),
                    source: n.source,
                })
                .collect(),
            links: edges.clone(),
            width,
            trace: self.trace(cx),
            scale: sight.scale,
        };
        let name = if title.is_empty() {
            "How it hangs together".into()
        } else {
            title.clone()
        };
        Some(Drawn::new(name, drawing).from(cited(&block.part)))
    }
}
