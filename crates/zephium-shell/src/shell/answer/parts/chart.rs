//! Amounts against each other.

use super::*;

impl AnswerLayer {
    pub(super) fn chart(
        &self,
        block: &Block,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<Drawn> {
        let Part::Chart {
            title,
            unit,
            points,
        } = &block.part
        else {
            return None;
        };
        // One bar compares nothing; the table already holds it.
        if points.len() < 2 {
            return None;
        }
        let settled: Vec<f32> = points.iter().map(|p| p.2 as f32).collect();
        let longs = self.bars_now(block.id, &settled);
        let picked = |source: Cite| self.picks.values().any(|p| *p == Some(source));
        // The values say what they count themselves.
        let says = match unit.as_ref() {
            "USD left" => "Left from your budget",
            _ => "",
        };
        let bars = look::Bars {
            id: block.id,
            bars: points
                .iter()
                .zip(longs)
                .enumerate()
                .map(|(i, ((name, source, value), long))| look::Bar {
                    name: capital(name).into(),
                    value: zephium_host::cards::runs::regional(&quantity(*value, unit)).into(),
                    long,
                    source: Some(*source),
                    picked: picked(*source),
                    new: self.fresh(block.id, i),
                })
                .collect(),
            dense: false,
            unit: if says == title.as_ref() { "" } else { says }.into(),
            trace: self.trace(cx),
            scale: sight.scale,
        };
        let name = if title.is_empty() {
            "Against each other".into()
        } else {
            title.clone()
        };
        Some(
            Drawn::new(
                name,
                look::Living::chart(bars, points.iter().map(|p| p.2).collect()),
            )
            .from(cited(&block.part)),
        )
    }
}
