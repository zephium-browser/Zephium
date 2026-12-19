//! Options in the order the answer gives them.

use super::super::layer::row_tops;
use super::*;

impl AnswerLayer {
    pub(super) fn comparison(
        &mut self,
        doc: &AnswerView,
        block: &Block,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<Drawn> {
        let Part::Comparison { fields, options } = &block.part else {
            return None;
        };
        let id = block.id;
        let order = ranked(options);
        let (tops, cut, height) = row_tops(&order);
        let first = order.first().filter(|o| o.1).map(|o| o.0);
        let mut rows = Vec::new();
        for ((i, settled), (_, fits)) in tops.into_iter().zip(order) {
            let Some(o) = options.get(i) else { continue };
            let best = match self.picks.get(&id) {
                Some(choice) => *choice == Some(o.source),
                None => first == Some(i),
            };
            let source = doc.source(o.source).cloned();
            let picture = self.page_look(source.as_ref(), cx);
            rows.push(look::Choice {
                name: o.name.clone(),
                about: source.map(|s| s.site).unwrap_or_default(),
                picture,
                values: o.values.clone(),
                fits,
                best,
                source: Some(o.source),
                top: self.row_now(id, i, settled),
            });
        }
        let list = look::Options {
            id,
            heads: fields.iter().map(|f| capital(f).into()).collect(),
            options: rows,
            cut,
            height,
            trace: self.trace(cx),
            scale: sight.scale,
        };
        Some(Drawn::new("How they compare", list))
    }
}
