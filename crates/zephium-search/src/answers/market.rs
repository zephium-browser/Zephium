use super::{items, text, Value};

/// What something that is traded costs, what it did today and how the day went.
#[derive(Clone, Debug, PartialEq)]
pub struct Market {
    pub price: String,
    pub unit: String,
    /// As the page writes it, with its sign.
    pub change: String,
    pub percent: String,
    pub up: bool,
    /// When the price was that, and whether trading is closed.
    pub when: Option<String>,
    /// "Open", "Mkt cap" and the like, in the page's words and order.
    pub facts: Vec<(String, String)>,
    /// The day's line as heights from 0, the lowest, to 1. Empty without one.
    pub line: Vec<f32>,
}

// Every height is finite, so a market always equals itself.
impl Eq for Market {}

const MOST_FACTS: usize = 9;
const MOST_HEIGHTS: usize = 64;
const MOST_SHAPE: usize = 16 * 1024;

pub(super) fn read(row: &Value) -> Option<Market> {
    let number =
        |key, max| text(row, key, max).filter(|v| v.contains(|c: char| c.is_ascii_digit()));
    let change = number("change", 32)?;
    let percent = number("percent", 24)?.trim_matches(['(', ')']).to_owned();
    if !percent.contains('%') {
        return None;
    }
    let fact = |one: &Value| Some((text(one, "label", 48)?, text(one, "value", 32)?));
    let mut facts = items(row, "facts", 12, fact);
    facts.truncate(MOST_FACTS);
    Some(Market {
        price: number("price", 32)?,
        unit: text(row, "unit", 12).unwrap_or_default(),
        // A minus, a hyphen or a dash stands before what fell.
        up: !change.starts_with(['-', '−', '–']),
        change,
        percent,
        when: text(row, "when", 64)
            .map(|when| when.trim_end_matches([' ', '·', '•']).to_owned())
            .filter(|when| !when.is_empty()),
        facts,
        line: line(row).unwrap_or_default(),
    })
}

fn line(row: &Value) -> Option<Vec<f32>> {
    let shape = row.get("line")?.as_str()?;
    let frame = row.get("frame")?.as_str()?;
    if shape.len() > MOST_SHAPE || frame.len() > 64 {
        return None;
    }
    let width: f32 = frame.split_ascii_whitespace().nth(2)?.parse().ok()?;
    let mut words = shape
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|word| !word.is_empty());
    let mut heights = Vec::new();
    while let Some(word) = words.next() {
        let x = match word {
            "M" | "L" => words.next()?,
            _ => return None,
        };
        let x: f32 = x.parse().ok()?;
        let y: f32 = words.next()?.parse().ok()?;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        // The shape is closed far outside its frame, to be filled.
        if !(0.0..=width + 1.0).contains(&x) {
            break;
        }
        // Down is more on a page.
        heights.push(-y);
    }
    if heights.len() < 2 {
        return None;
    }
    let low = heights.iter().copied().fold(f32::INFINITY, f32::min);
    let span = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max) - low;
    let many = heights.len().min(MOST_HEIGHTS);
    let sampled = (0..many).map(|i| {
        let at = heights[i * (heights.len() - 1) / (many - 1)];
        if span > 0.0 {
            ((at - low) / span).clamp(0.0, 1.0)
        } else {
            0.5
        }
    });
    Some(sampled.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page() -> Value {
        json!({
            "kind": "market", "price": "140,11", "unit": "USD",
            "change": "−1,74", "percent": "(1,23%)", "when": "Closed: 29 Dec •",
            "facts": [{"label": "Open", "value": "141,86"}, {"label": "Low"}],
            "line": "M  0 20 L 5 10 L 10 30 L 2000 0 L 2000 1000 L -1000 1000",
            "frame": "0 0 10.0 40.0",
        })
    }

    #[test]
    fn a_price_is_read_with_its_day() {
        let market = read(&page()).unwrap();
        assert_eq!((&*market.price, &*market.unit), ("140,11", "USD"));
        assert_eq!((&*market.percent, market.up), ("1,23%", false));
        assert_eq!(market.when.as_deref(), Some("Closed: 29 Dec"));
        assert_eq!(market.facts, [("Open".to_owned(), "141,86".to_owned())]);
        assert_eq!(market.line, [0.5, 1.0, 0.0]);
    }

    #[test]
    fn what_does_not_parse_is_refused() {
        for (key, value) in [
            ("price", json!("soon")),
            ("price", json!("<b>1</b>")),
            ("change", Value::Null),
            ("percent", json!("1,23")),
        ] {
            let mut row = page();
            row[key] = value;
            assert_eq!(read(&row), None, "{key}");
        }
        for shape in ["M 0 1 C 2 3 4 5", "M 0 NaN L 1 1", "M 0", "M 0 1"] {
            let mut row = page();
            row["line"] = json!(shape);
            assert!(read(&row).unwrap().line.is_empty(), "{shape}");
        }
    }

    #[test]
    fn too_much_is_cut() {
        let mut row = page();
        row["facts"] = vec![json!({"label": "Open", "value": "1"}); 30].into();
        let long: String = (0..500).map(|i| format!("L {i} {} ", i % 7)).collect();
        row["line"] = json!(long);
        row["frame"] = json!("0 0 500 40");
        let market = read(&row).unwrap();
        assert_eq!((market.facts.len(), market.line.len()), (9, 64));
        assert!(market.line.iter().all(|h| (0.0..=1.0).contains(h)));
        row["line"] = json!("L 1 1 ".repeat(4000));
        assert!(read(&row).unwrap().line.is_empty());
    }
}
