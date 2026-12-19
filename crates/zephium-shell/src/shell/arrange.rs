use zephium_canvas::model::{Point, Rect};
/// A tray that follows a group's rows: one rounded band per row.
pub fn tray(cards: &[Rect], pad: f32) -> Vec<Rect> {
    let mut rows: Vec<Rect> = Vec::new();
    let mut sorted = cards.to_vec();
    sorted.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    for r in sorted {
        match rows
            .iter_mut()
            .find(|row| (row.origin.y - r.origin.y).abs() < r.size.y * 0.5)
        {
            Some(row) => *row = crate::model::union(*row, r),
            None => rows.push(r),
        }
    }
    rows.iter()
        .map(|r| r.expand(Point::new(pad, pad)))
        .collect()
}
