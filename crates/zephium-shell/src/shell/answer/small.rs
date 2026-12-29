//! An answer as it lies on the canvas, drawn small where it is spoken of.

use std::sync::Arc;

use zephium_search::Pictures;
use zephium_ui::parts::answer::Scale;

use super::layer::Sight;
use super::*;

impl AnswerLayer {
    /// What reads the pages behind it, for one that draws the same small.
    pub(in crate::shell) fn reads_with(&self) -> Option<Arc<Pictures>> {
        self.looks.reads_with()
    }

    /// A new picture of the window begins, and what the last one did not
    /// show may go.
    pub(in crate::shell) fn begin_small(&mut self, cx: &mut Context<Self>) {
        self.looks.trim(cx);
        self.looks.frame();
    }

    /// `doc` as large as it stands on the canvas, seen from so far away that
    /// it is `across` wide.
    pub(in crate::shell) fn miniature(
        &mut self,
        doc: &AnswerView,
        across: f32,
        reads: Option<Arc<Pictures>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.looks.read_with(reads);
        // It draws one after another.
        self.plan = None;
        let width = super::sheet::wide(doc);
        let sight = Sight::still(width, Scale(across / width), cx.look());
        let trace = self.trace(cx);
        match &doc.stands {
            Some(layout) => self.column(doc, layout, (width, false), (&sight, &trace), cx),
            None if doc.written() => {
                self.paper_of(doc, width, (&sight, &trace), (false, false), cx)
            }
            None => self.answered(doc, width, None, &sight, None, cx),
        }
    }
}
