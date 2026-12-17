//! Local timings with an invented, full field index.
use std::{hint::black_box, time::Instant};
use zephium_search::{Field, FieldEntry, FieldTarget, Result};

fn main() -> Result<()> {
    let profile = 1.into();
    let field = Field::new(
        profile,
        (0..11_264).map(|i| FieldEntry {
            target: FieldTarget::History,
            title: format!("Reading about light and photography {i}"),
            address: format!("https://example.org/books/topic/{i}"),
        }),
    );
    for (i, query) in ["gpui", "gpui.rs", "how do I record?", "light"]
        .iter()
        .enumerate()
    {
        let start = Instant::now();
        for _ in 0..1000 {
            black_box(field.understand(profile, black_box(query))?);
        }
        let time = start.elapsed() / 1000;
        let mut values = Vec::new();
        for _ in 0..60 {
            let start = Instant::now();
            black_box(field.suggest(profile, black_box(query), None)?);
            values.push(start.elapsed());
        }
        values.sort();
        println!(
            "case {i} classify mean {time:?} suggest median {:?} p95 {:?}",
            values[30], values[56]
        );
    }
    Ok(())
}
