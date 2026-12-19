//! Words a page says itself.

use super::*;

impl AnswerLayer {
    pub(super) fn excerpt(&self, quote: &SharedString, source: Cite, sight: &Sight) -> Drawn {
        let quote = look::Quote {
            words: quote.clone(),
            scale: sight.scale,
        };
        Drawn::new("In their words", quote).from(vec![source])
    }
}
