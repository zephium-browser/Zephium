//! Words a page says itself.

use super::*;

impl AnswerLayer {
    pub(super) fn excerpt(
        &self,
        quote: &SharedString,
        source: Cite,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Drawn {
        let quote = look::Quote {
            words: quote.clone(),
            trace: self.trace(cx),
            scale: sight.scale,
        };
        Drawn::new("In their words", quote).from(vec![source])
    }
}
