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
        // The values say their currency themselves.
        let says = match unit.as_ref() {
            "USD left" => "Left from your budget".into(),
            unit if unit.len() == 3 && unit.chars().all(|c| c.is_ascii_uppercase()) => {
                String::new()
            }
            unit => capital(unit),
        };
        let bars = look::Bars {
            id: block.id,
            bars: points
                .iter()
                .zip(longs)
                .enumerate()
                .map(|(i, ((name, source, value), long))| look::Bar {
                    name: name.clone(),
                    value: amount(*value, unit).into(),
                    long,
                    source: Some(*source),
                    picked: picked(*source),
                    new: self.fresh(block.id, i),
                })
                .collect(),
            unit: if says == title.as_ref() {
                "".into()
            } else {
                says.into()
            },
            trace: self.trace(cx),
            scale: sight.scale,
        };
        let name = if title.is_empty() {
            "Against each other".into()
        } else {
            title.clone()
        };
        Some(Drawn::new(name, bars).from(cited(&block.part)))
    }
}
