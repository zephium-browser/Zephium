use zephium_core::{
    capture::{self, CaptureCatalog, CaptureContext, SpanKind},
    resources::ResourceError,
    tasks::Date,
};
use zephium_ipc::system::{ExtractItemsV1, ExtractedItemV1};

const MAX_ITEMS: usize = 20;
const MAX_TITLE: usize = 200;

fn strip_marker(line: &str) -> &str {
    let numbered = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let content = if numbered.len() < line.len() {
        numbered.strip_prefix(['.', ')'])
    } else {
        line.strip_prefix(['-', '*', '+', '•'])
    };
    let line = match content {
        Some("") => return "",
        Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
        _ => line,
    };
    for marker in ["[ ]", "[x]", "[X]"] {
        if line == marker {
            return "";
        }
        if let Some(rest) = line
            .strip_prefix(marker)
            .and_then(|s| s.strip_prefix(char::is_whitespace))
        {
            return rest.trim_start();
        }
    }
    line
}

fn item(text: &str, today: Date) -> Option<ExtractedItemV1> {
    let text = text.trim().trim_end_matches(['.', '!', '?']).trim_end();
    if text.is_empty() {
        return None;
    }
    // Only the trailing schedule is interpreted. Page text can contain capture sigils.
    let mut literal = text.to_owned();
    for (at, _) in text.match_indices(['!', '@']) {
        if text[at + 1..].starts_with(|c: char| !c.is_whitespace()) {
            literal.replace_range(at..at + 1, "_");
        }
    }
    let reading = capture::parse(
        &literal,
        today,
        0,
        &CaptureContext::default(),
        &CaptureCatalog::default(),
    )
    .ok();
    let mut title = text;
    let mut date = None;
    if let Some(reading) = reading {
        if let Some(span) = reading
            .spans
            .iter()
            .find(|s| matches!(s.kind, SpanKind::Date | SpanKind::Time | SpanKind::Repeat))
        {
            let mut units = 0;
            if let Some((end, _)) = text.char_indices().find(|(_, c)| {
                let found = units == usize::from(span.start_utf16);
                units += c.len_utf16();
                found
            }) {
                title = text[..end].trim_end();
                date = reading.date;
            }
        }
    }
    let title: String = title.chars().take(MAX_TITLE).collect();
    (!title.is_empty()).then_some(ExtractedItemV1 { title, date })
}

pub fn extract_items(input: &ExtractItemsV1) -> Result<Vec<ExtractedItemV1>, ResourceError> {
    if !input.validate() {
        return Err(ResourceError::Invalid);
    }
    let mut result = Vec::new();
    let mut fence = None;
    for line in input.text.split(['\n', '\r']).map(str::trim) {
        if let Some(marker @ (b'`' | b'~')) = line.bytes().next() {
            let width = line.bytes().take_while(|&b| b == marker).count();
            if width >= 3 {
                if fence.is_none() {
                    fence = Some((marker, width));
                } else if fence.is_some_and(|(m, n)| m == marker && width >= n)
                    && line[width..].trim().is_empty()
                {
                    fence = None;
                }
                continue;
            }
        }
        if fence.is_some() {
            continue;
        }
        let mut rest = strip_marker(line);
        while !rest.is_empty() {
            let end = rest
                .match_indices(['.', '!', '?'])
                .find_map(|(i, _)| {
                    rest[i + 1..]
                        .starts_with(char::is_whitespace)
                        .then_some(i + 1)
                })
                .unwrap_or(rest.len());
            if let Some(candidate) = item(&rest[..end], input.today) {
                if !result.contains(&candidate) {
                    result.push(candidate);
                    if result.len() == MAX_ITEMS {
                        return Ok(result);
                    }
                }
            }
            rest = rest[end..].trim_start();
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn extract(text: &str) -> Result<Vec<ExtractedItemV1>, ResourceError> {
        extract_items(&ExtractItemsV1 {
            text: text.into(),
            today: "2026-11-30".parse().unwrap(),
        })
    }

    #[test]
    fn lines_bullets_and_sentences_only_produce_literal_titles_and_dates() {
        let items = extract("- [ ] Review 📦 #home @agent !urgent tomorrow.\n1) Ship v1.2. Send notes on Friday!\n• Review 📦 #home @agent !urgent tomorrow\n~~~js\n- ignored\n~~~\nFix 2026-02-30\rCall tomorrow @ 9").unwrap();
        let rows: Vec<_> = items
            .iter()
            .map(|i| (i.title.as_str(), i.date.map(String::from)))
            .collect();
        assert_eq!(
            rows,
            [
                ("Review 📦 #home @agent !urgent", Some("2026-12-01".into())),
                ("Ship v1.2", None),
                ("Send notes", Some("2026-12-04".into())),
                ("Fix 2026-02-30", None),
                ("Call", Some("2026-12-01".into()))
            ]
        );
    }

    #[test]
    fn extraction_bounds_bytes_titles_and_distinct_results() {
        assert!(extract("\n- [ ]\r\n  ").unwrap().is_empty());
        for bad in ["x\0y", "x\u{1b}y", &"x".repeat(16 * 1024 + 1)] {
            assert_eq!(extract(bad), Err(ResourceError::Invalid));
        }
        let many = (0..30)
            .map(|n| format!("- {n} {}", "é".repeat(220)))
            .collect::<Vec<_>>()
            .join("\n");
        let items = extract(&many).unwrap();
        assert_eq!(items.len(), MAX_ITEMS);
        assert!(items.iter().all(|i| i.title.chars().count() == MAX_TITLE));
    }
}
