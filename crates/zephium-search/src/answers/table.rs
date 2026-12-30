use super::{items, meet::badge, text, Url, Value};
use crate::words;

/// Who stands where, such as a league or a conference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// Which part of the standings it is. Empty where the page does not say.
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<TableRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub place: String,
    pub name: String,
    pub badge: Option<Url>,
    /// One for every column.
    pub values: Vec<String>,
    /// The page points it out, or it is what was searched for.
    pub own: bool,
}

const MOST_ROWS: usize = 20;
const MOST_COLUMNS: usize = 8;

/// What says the most where not all of it is shown.
const FIRST: [&[&str]; 2] = [
    &["MP", "W", "D", "L", "GD", "Pts"],
    &["W", "L", "Pct", "GB"],
];

pub(super) fn read(row: &Value, query: &str) -> Option<Table> {
    let heads: Vec<String> = row
        .get("columns")?
        .as_array()?
        .iter()
        .take(16)
        .map(|head| {
            let head = serde_json::json!({ "head": head });
            text(&head, "head", 16).unwrap_or_default()
        })
        .collect();
    let asked = words::tokens(query);
    let rows = items(row, "rows", MOST_ROWS, |one| {
        let name = text(one, "name", 96)?;
        let values: Vec<String> = one
            .get("values")?
            .as_array()?
            .iter()
            .take(heads.len())
            .map(|value| {
                let value = serde_json::json!({ "value": value });
                text(&value, "value", 12).unwrap_or_default()
            })
            .collect();
        let named = words::tokens(&name);
        let searched = !named.is_empty() && named.iter().all(|word| asked.contains(word));
        Some(TableRow {
            place: text(one, "place", 4).unwrap_or_default(),
            badge: badge(one),
            own: searched || one.get("own").and_then(Value::as_bool) == Some(true),
            name,
            values,
        })
    });
    // A column of pictures or marks says nothing in words.
    let said = |i: &usize| {
        !heads[*i].is_empty()
            && rows
                .iter()
                .any(|r| r.values.get(*i).is_some_and(|v| !v.is_empty()))
    };
    let all: Vec<usize> = (0..heads.len()).filter(said).collect();
    let preferred = FIRST.iter().find_map(|names| {
        let found = names
            .iter()
            .map(|name| all.iter().copied().find(|i| heads[*i] == *name));
        found.collect::<Option<Vec<_>>>()
    });
    let mut kept = preferred.unwrap_or(all);
    kept.truncate(MOST_COLUMNS);
    let counted = rows.iter().any(|r| {
        r.values
            .iter()
            .any(|v| v.contains(|c: char| c.is_ascii_digit()))
    });
    if kept.len() < 2 || rows.len() < 2 || !counted {
        return None;
    }
    let pick = |all: &[String]| -> Vec<String> {
        kept.iter()
            .map(|i| all.get(*i).cloned().unwrap_or_default())
            .collect()
    };
    Some(Table {
        name: text(row, "name", 96).unwrap_or_default(),
        columns: pick(&heads),
        rows: rows
            .into_iter()
            .map(|r| TableRow {
                values: pick(&r.values),
                ..r
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(name: &str, place: u8) -> Value {
        json!({
            "name": name, "place": place.to_string(),
            "values": ["18", "17", "0", "1", "71", "18", "53", "51", ""],
        })
    }

    fn page() -> Value {
        json!({
            "kind": "table", "name": "La Liga",
            "columns": ["MP", "W", "D", "L", "GF", "GA", "GD", "Pts", "Last 5"],
            "rows": [row("Barcelona", 1), row("Real Madrid", 2)],
        })
    }

    #[test]
    fn standings_keep_what_says_the_most() {
        let table = read(&page(), "real madrid").unwrap();
        assert_eq!(table.columns, ["MP", "W", "D", "L", "GD", "Pts"]);
        assert_eq!(table.rows[1].values, ["18", "17", "0", "1", "53", "51"]);
        assert_eq!(
            table.rows.iter().map(|r| r.own).collect::<Vec<_>>(),
            [false, true]
        );
        let mut other = page();
        other["columns"] = json!(["M", "Z", "R", "P", "B", "S", "G", "Pkt", "Last 5"]);
        other["rows"][0]["own"] = json!(true);
        let table = read(&other, "la liga").unwrap();
        assert_eq!(table.columns.len(), 8);
        assert!(table.rows[0].own && !table.rows[1].own);
    }

    #[test]
    fn what_is_no_table_is_refused() {
        for (key, value) in [
            ("columns", json!("MP")),
            ("columns", json!(["<a>", "<b>"])),
            ("rows", json!([row("Barcelona", 1)])),
            (
                "rows",
                json!([{"name": "A", "values": ["x", "y"]}, {"name": "B", "values": []}]),
            ),
        ] {
            let mut table = page();
            table[key] = value;
            assert_eq!(read(&table, ""), None, "{key}");
        }
        let mut bad = page();
        bad["rows"][0]["name"] = json!("<img>");
        assert_eq!(read(&bad, ""), None);
    }

    #[test]
    fn too_much_is_cut() {
        let mut table = page();
        table["columns"] = vec![json!("X"); 100].into();
        let wide =
            json!({"name": "A", "values": vec!["1"; 100], "badge": "https://evil.example/a.png"});
        table["rows"] = vec![wide; 100].into();
        let table = read(&table, "").unwrap();
        assert_eq!((table.rows.len(), table.columns.len()), (20, 8));
        assert_eq!(table.rows[0].values.len(), 8);
        assert_eq!(table.rows[0].badge, None);
    }
}
