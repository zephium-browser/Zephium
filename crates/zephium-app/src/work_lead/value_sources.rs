//! Fact tables cite observed values, not a model-selected heading from the page.
use serde_json::Value;
use zephium_core::work::artifact::WorkEvidenceSourceV1;

use super::run::LeadSource;

/// Each value cell cites the page its row names, else the one page of this
/// run that holds it; a value no single page holds is emptied and named in
/// `emptied` (row, cell). A row left with no cited value loses its source.
pub(super) fn ground_sheet(
    data: &mut Value,
    declared: &[String],
    sources: &[LeadSource],
    emptied: &mut Vec<(usize, usize)>,
) -> Vec<String> {
    let mut used = Vec::new();
    let Some(rows) = data.get_mut("rows").and_then(Value::as_array_mut) else {
        return used;
    };
    let page = |source: &LeadSource| {
        source.preview.as_ref().is_some_and(|p| {
            matches!(
                p.source,
                WorkEvidenceSourceV1::NativeExtraction | WorkEvidenceSourceV1::PublicPage { .. }
            )
        })
    };
    for (index, row) in rows.iter_mut().enumerate() {
        let key = row.get("source").and_then(|value| {
            value.as_str().or_else(|| {
                value
                    .as_u64()
                    .and_then(|i| declared.get(i as usize))
                    .map(String::as_str)
            })
        });
        let Some(anchor) = key.and_then(|key| sources.iter().find(|s| s.key == key.trim())) else {
            continue;
        };
        if !page(anchor) {
            continue;
        }
        let Some(cells) = row.get_mut("cells").and_then(Value::as_array_mut) else {
            continue;
        };
        // The first column identifies the fact or record; the remaining cells
        // contain its values. A one-column table contains the value itself.
        let skip = usize::from(cells.len() > 1);
        let mut primary = None;
        let mut supported = Vec::new();
        let mut lost = false;
        for (column, cell) in cells.iter_mut().enumerate().skip(skip) {
            let Some(value) = cell.as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let holds = |source: &&LeadSource| {
                page(source)
                    && source
                        .preview
                        .as_ref()
                        .is_some_and(|p| !p.truncated && contains_value(&p.text, value))
            };
            // The cited page, else the one page of this run that holds the
            // value; never a citation two pages could claim.
            let chosen = if holds(&anchor) {
                Some(anchor)
            } else {
                let mut pages = sources.iter().filter(holds);
                let first = pages.next();
                first.filter(|first| {
                    pages.all(|other| other.link.extraction_id == first.link.extraction_id)
                })
            };
            let Some(chosen) = chosen else {
                *cell = Value::String(String::new());
                emptied.push((index, column));
                lost = true;
                continue;
            };
            primary.get_or_insert_with(|| chosen.key.clone());
            if !supported.contains(&chosen.key) {
                supported.push(chosen.key.clone());
            }
        }
        for key in supported {
            if !used.contains(&key) {
                used.push(key);
            }
        }
        match primary {
            Some(primary) => row["source"] = Value::String(primary),
            None if lost => {
                if let Value::Object(row) = row {
                    row.remove("source");
                }
            }
            None => {}
        }
    }
    used
}

pub(super) fn contains_value(text: &str, value: &str) -> bool {
    // Typographic quotes and dashes read the same as typed ones, and
    // emphasis or code marks are not words.
    let plain = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .filter(|c| !matches!(c, '*' | '`'))
            .map(|c| match c {
                '\u{2018}' | '\u{2019}' | '\u{2032}' => '\'',
                '\u{201C}' | '\u{201D}' | '\u{2033}' => '"',
                '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
                c => c,
            })
            .collect::<String>()
    };
    let text = plain(text);
    let value = plain(value);
    if value.is_empty() {
        return false;
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    // A point or comma joins digits only: "5" is not in "5.5" or "1,200",
    // while words may end a sentence.
    let joins = |edge: Option<char>, mark: Option<char>, beyond: Option<char>| match mark {
        Some('.' | ',') => digit(edge) && digit(beyond),
        Some(c) => word(c) && edge.is_some_and(word),
        None => false,
    };
    let first = value.chars().next();
    let last = value.chars().next_back();
    text.match_indices(&value).any(|(at, _)| {
        let mut before = text[..at].chars().rev();
        let mut after = text[at + value.len()..].chars();
        let (b0, b1) = (before.next(), before.next());
        let (a0, a1) = (after.next(), after.next());
        !(joins(first, b0, b1) || joins(last, a0, a1))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zephium_core::work::{artifact::*, WorkArtifactId};

    fn sources() -> Vec<LeadSource> {
        let extraction = WorkArtifactId::generate();
        [
            "Launch date",
            "25 December 2021 , 12:20 UTC",
            "Ariane 5 ECA+",
            "6.5 m (21 ft)",
        ]
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let link = WorkEvidenceLink {
                extraction_id: extraction,
                source_id: (i + 1) as u16,
            };
            LeadSource {
                key: format!("s{}", i + 1),
                link: link.clone(),
                url: None,
                preview: Some(WorkEvidencePreviewV1 {
                    version: 1,
                    link,
                    origin: "https://example.test/".into(),
                    role: if i == 0 { "cell_header" } else { "cell" }.into(),
                    text: text.to_string(),
                    truncated: false,
                    source_bytes: text.len().to_string(),
                    link_destination: None,
                    source: WorkEvidenceSourceV1::NativeExtraction,
                }),
            }
        })
        .collect()
    }

    #[test]
    fn repeated_header_citations_resolve_to_each_exact_value() {
        let mut table = json!({"rows":[
            {"cells":["Launch date","25 December 2021"],"source":"s1"},
            {"cells":["Launch vehicle","Ariane 5 ECA+"],"source":0},
            {"cells":["Diameter","6.5 m"],"source":"s1"}]});
        let mut emptied = Vec::new();
        let used = ground_sheet(&mut table, &["s1".into()], &sources(), &mut emptied);
        assert!(emptied.is_empty());
        assert_eq!(used, ["s2", "s3", "s4"]);
        for (i, key) in used.iter().enumerate() {
            assert_eq!(table["rows"][i]["source"], *key);
        }
        assert_eq!(table["rows"][0]["cells"][1], "25 December 2021");
    }

    #[test]
    fn an_uncited_value_cites_the_one_page_holding_it_or_stands_empty() {
        // (case, cited source or None for an emptied cell)
        for (case, expected) in [
            (0, None),
            (1, Some("s2")),
            (2, None),
            (3, Some("s2")),
            (4, None),
        ] {
            let mut sources = sources();
            let value = if case == 0 {
                "2021-12-25"
            } else {
                "25 December 2021"
            };
            match case {
                // A second passage of the same page.
                1 => {
                    let mut duplicate = sources[1].clone();
                    duplicate.key = "s5".into();
                    duplicate.link.source_id = 5;
                    sources.push(duplicate);
                }
                2 => sources[1].preview.as_mut().unwrap().truncated = true,
                // Another page read in this run is the only one holding it.
                3 => sources[1].link.extraction_id = WorkArtifactId::generate(),
                // Two pages hold it: neither may claim it.
                4 => {
                    let mut other = sources[1].clone();
                    other.key = "s5".into();
                    other.link.extraction_id = WorkArtifactId::generate();
                    sources[1].link.extraction_id = WorkArtifactId::generate();
                    sources.push(other);
                }
                _ => {}
            }
            let mut table = json!({"rows":[{"cells":["Date",value],"source":"s1"}]});
            let mut emptied = Vec::new();
            let used = ground_sheet(&mut table, &[], &sources, &mut emptied);
            match expected {
                Some(key) => {
                    assert!(emptied.is_empty(), "case {case}");
                    assert_eq!(used, [key], "case {case}");
                    assert_eq!(table["rows"][0]["source"], key, "case {case}");
                    assert_eq!(table["rows"][0]["cells"][1], value, "case {case}");
                }
                None => {
                    assert_eq!(emptied, [(0, 1)], "case {case}");
                    assert!(used.is_empty(), "case {case}");
                    assert_eq!(table["rows"][0]["cells"][1], "", "case {case}");
                    assert!(table["rows"][0].get("source").is_none(), "case {case}");
                }
            }
        }
    }

    #[test]
    fn a_value_no_page_holds_is_emptied_and_the_rest_keeps_its_citations() {
        let mut table = json!({"rows":[
            {"cells":["Launch date","25 December 2021"],"source":"s1"},
            {"cells":["Launch vehicle","Heavy lift rocket"],"source":"s1"},
            {"cells":["Diameter","6.5 m"],"source":"s1"}]});
        let mut emptied = Vec::new();
        let used = ground_sheet(&mut table, &[], &sources(), &mut emptied);
        assert_eq!(emptied, [(1, 1)]);
        assert_eq!(used, ["s2", "s4"]);
        assert_eq!(table["rows"][0]["source"], "s2");
        assert!(table["rows"][1].get("source").is_none());
        assert_eq!(table["rows"][1]["cells"][0], "Launch vehicle");
        assert_eq!(table["rows"][1]["cells"][1], "");
        assert_eq!(table["rows"][2]["source"], "s4");
    }

    #[test]
    fn exact_boundaries_preserve_case_numbers_and_unicode() {
        assert!(contains_value("Price: 129,99 zł / sztuka", "129,99 zł"));
        assert!(contains_value("Żółć 東京", "Żółć 東京"));
        assert!(contains_value("It runs on Linux. Then", "runs on Linux"));
        assert!(contains_value("It costs 5, or less", "costs 5"));
        assert!(contains_value("an *HTML* page’s view", "HTML page's view"));
        for (text, value) in [
            ("118", "18"),
            ("1,200 EUR", "200 EUR"),
            ("6.5 m", "5 m"),
            ("January", "Jan"),
            ("RFC Title", "RFC title"),
        ] {
            assert!(!contains_value(text, value));
        }
    }
}
