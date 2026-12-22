//! Optional diagnostics for the comparison host. Page data never becomes
//! a label, a program, a request or a filter.
use super::{seed, source_text, SourceId};
use serde_json::{json, Value};

const SCRIPT: &str = include_str!("../../../../scripts/blocker-lab/trace.js");

pub(super) fn script() -> Option<String> {
    (std::env::var("LAB_TRACE").as_deref() == Ok("1")).then(build)
}

// Rotating hosts are identified by their line in the pinned list. Only
// literal host names from its Admiral section enter the lookup table.
fn build() -> String {
    let (dir, catalog) = seed();
    let source = catalog["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "easyprivacy")
        .unwrap();
    let text = source_text(&dir, &SourceId::new("easyprivacy").unwrap(), source);
    let hosts: Vec<_> = text
        .lines()
        .enumerate()
        .skip_while(|(_, line)| !line.contains("easyprivacy_trackingservers_admiral.txt"))
        .skip(1)
        .take_while(|(_, line)| !line.starts_with("! ***"))
        .filter_map(|(i, line)| {
            let host = line.strip_prefix("||")?.strip_suffix('^')?;
            (host.len() <= 253
                && host.contains('.')
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.')))
            .then_some((host, i + 1))
        })
        .collect();
    assert!(!hosts.is_empty() && hosts.len() <= 4096);
    SCRIPT.replace("/*hosts*/", &serde_json::to_string(&hosts).unwrap())
}

pub(super) fn sanitize(input: &Value) -> Value {
    const EVENTS: &str = "start dom load timing loaded miss globals script failed listener timeout error location wall
        player media snackbar reload request config layout match label cut";
    let Some(rows) = input.as_array() else {
        return Value::Null;
    };
    let mut trace = Vec::new();
    for row in rows.iter().take(1024) {
        let Some([name, rest @ ..]) = row.as_array().map(Vec::as_slice) else {
            continue;
        };
        let Some(known) = EVENTS.split_whitespace().find(|s| name == *s) else {
            continue;
        };
        if (1..=5).contains(&rest.len())
            && rest.iter().all(|v| v.as_u64().is_some_and(|n| n <= 65535))
        {
            let mut fields = vec![json!(known)];
            fields.extend_from_slice(rest);
            trace.push(Value::Array(fields));
        }
    }
    Value::Array(trace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_keeps_only_bounded_numeric_observations() {
        let valid = json!(["media", 100, 2]);
        let raw = json!([
            valid,
            ["private", 1],
            ["script", "address"],
            ["error", {}],
            ["load", -1],
            ["media", 65536],
            ["media", 0, 1, 2, 3, 4, 5],
            null,
            []
        ]);
        assert_eq!(sanitize(&raw), json!([valid]));
        assert_eq!(
            sanitize(&Value::Array(vec![valid; 1025]))
                .as_array()
                .unwrap()
                .len(),
            1024
        );
        assert!(sanitize(&json!({"page": 1})).is_null());
        let source = build();
        assert!(!source.contains("/*hosts*/"));
    }
}
