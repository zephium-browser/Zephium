//! Replay invented event streams through the production parser and geometry.
use image::{Rgb, RgbImage};
use std::path::PathBuf;
use zephium_search::{layout, replay, Kind, Mode, Request, Section};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| "target/search-layouts".into());
    std::fs::create_dir_all(&out)?;
    for (name, mode) in [
        ("everything", Mode::Everything),
        ("shopping", Mode::Shopping),
        ("companies", Mode::Companies),
        ("people", Mode::People),
        ("finance", Mode::Finance),
        ("research", Mode::Research),
        ("pictures", Mode::Everything),
    ] {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("examples/recordings/{name}.sse"));
        let data = std::fs::read(path)?;
        let mut request = Request::new("Lume", mode);
        if name == "pictures" {
            request.parts.push(Kind::Image);
        }
        let result = replay(request, data.chunks(137), |_| {})?;
        let map = layout(&result).map_err(|_| "invalid layout")?;
        let mut bounds = map.layout.groups().iter().filter_map(|g| g.bounds());
        let first = bounds.next().ok_or("missing subject")?;
        let (mut x, mut y, mut right, mut bottom) =
            (first.origin.x, first.origin.y, first.end().x, first.end().y);
        for b in bounds {
            x = x.min(b.origin.x);
            y = y.min(b.origin.y);
            right = right.max(b.end().x);
            bottom = bottom.max(b.end().y);
        }
        let scale = (864. / (right - x)).min(600. / (bottom - y));
        let mut img = RgbImage::from_pixel(912, 648, Rgb([247, 246, 242]));
        for (s, g) in map.sections.iter().zip(map.layout.groups()) {
            let color = match s {
                Section::Subject => [29, 52, 61],
                Section::Pictures => [139, 194, 183],
                Section::Pages | Section::Companies | Section::Filings => [137, 161, 190],
                Section::Voices | Section::People => [211, 165, 124],
                Section::Related => [190, 185, 173],
                _ => [78, 136, 146],
            };
            for c in &g.cards {
                let p = |v: f32, min: f32, max: f32, center: f32| {
                    (center + (v - (min + max) * 0.5) * scale).round() as u32
                };
                let px = |v| p(v, x, right, 456.);
                let py = |v| p(v, y, bottom, 324.);
                for i in px(c.rect.origin.x)..px(c.rect.end().x) {
                    for j in py(c.rect.origin.y)..py(c.rect.end().y) {
                        img.put_pixel(i, j, Rgb(color));
                    }
                }
            }
        }
        img.save(out.join(format!("{name}.png")))?;
    }
    Ok(())
}
