use super::objects::{newest, CanvasObject};
use zephium_core::work::{
    artifact::WorkArtifactDataV1 as Data,
    context::WorkContextItemKind,
    runtime::{
        WorkExecutionFact, WorkExecutionSpec, WorkExecutionStatus, WorkStepKindV1, WorkStepStatus,
    },
    WorkArtifactId,
};

pub(super) fn additive(request: &str) -> bool {
    let request = request.trim().to_lowercase();
    let request = request.strip_prefix("please ").unwrap_or(&request);
    [
        "what about ",
        "how about ",
        "add ",
        "also include ",
        "include ",
        "extend ",
    ]
    .iter()
    .any(|start| request.starts_with(start))
}

pub(super) fn target<'a>(
    canvas: &'a [CanvasObject],
    spec: &WorkExecutionSpec,
    previous: Option<&WorkExecutionFact>,
) -> Option<&'a CanvasObject> {
    let mut selected = spec
        .context
        .iter()
        .flat_map(|ctx| &ctx.items)
        .filter(|item| {
            matches!(
                item.kind,
                WorkContextItemKind::Artifact | WorkContextItemKind::Subject
            )
        });
    if let Some(item) = selected.next() {
        let target = newest(canvas, WorkArtifactId::parse(&item.revision)?)?;
        return (selected.next().is_none() && structured(&target.artifact.data)).then_some(target);
    }
    if spec
        .context
        .as_ref()
        .is_some_and(|ctx| ctx.blocks || ctx.items.iter().any(|item| !item.implicit))
    {
        return None;
    }
    let previous = previous?;
    if previous.spec.request == spec.request
        || !matches!(
            previous.status,
            WorkExecutionStatus::Completed | WorkExecutionStatus::NeedsReview
        )
    {
        return None;
    }
    let candidates = || {
        canvas.iter().filter(|o| {
            o.current && o.artifact.execution == previous.id && structured(&o.artifact.data)
        })
    };
    let mut primary = candidates().filter(|o| o.artifact.part.is_none());
    let Some(first) = primary.next() else {
        let mut all = candidates();
        let first = all.next()?;
        return all.next().is_none().then_some(first);
    };
    if primary.next().is_none() {
        return Some(first);
    }
    // A comparison can have a companion plot. Its sheet holds the fields and citations.
    let top = || candidates().filter(|o| o.artifact.part.is_none());
    if !top().all(|o| {
        matches!(
            o.artifact.data,
            Data::Sheet { .. } | Data::Picks { .. } | Data::Plot { .. }
        )
    }) {
        return None;
    }
    let mut sheets =
        top().filter(|o| matches!(o.artifact.data, Data::Sheet { .. } | Data::Picks { .. }));
    let sheet = sheets.next()?;
    sheets.next().is_none().then_some(sheet)
}

pub(super) fn members(data: &Data) -> Option<&'static str> {
    match data {
        Data::Sheet { .. } => Some("rows"),
        Data::Picks { .. } | Data::List { .. } => Some("items"),
        Data::Plan { .. } => Some("steps"),
        Data::Diagram { .. } => Some("nodes"),
        Data::Plot { .. } => Some("series"),
        _ => None,
    }
}

fn structured(data: &Data) -> bool {
    members(data).is_some()
}

fn sourced(data: &Data) -> bool {
    match data {
        Data::Sheet { rows, .. } => rows.iter().all(|row| row.source.is_some()),
        Data::Picks { items, .. } => items.iter().all(|item| item.source.is_some()),
        Data::List { items, .. } => items.iter().all(|item| item.source.is_some()),
        _ => structured(data),
    }
}

/// A failed catalog read can be answered by a later product page. Match the
/// original collection and host, and require its evidence on the published result.
pub(super) fn recovered_collection(
    run: &WorkExecutionFact,
    part: zephium_core::work::WorkPartId,
    result: &[&CanvasObject],
) -> bool {
    let reads = run.steps.iter().filter_map(|step| match &step.kind {
        WorkStepKindV1::Read {
            url,
            collection: Some(collection),
            ..
        } => Some((step, crate::work_sites::host_of(url)?, collection)),
        _ => None,
    });
    let requests = reads.clone().filter(|(step, _, _)| step.part == Some(part));
    for (request, host, schema) in requests {
        for (read, _, _) in reads.clone().filter(|(read, page_host, collection)| {
            read.part != Some(part)
                && read.turn > request.turn
                && read.status == WorkStepStatus::Succeeded
                && *page_host == host
                && *collection == schema
        }) {
            let mut evidence = run
                .artifacts
                .iter()
                .filter(|a| {
                    read.artifacts.contains(&a.id)
                        && matches!(a.data, Data::ComparisonMatrix { .. })
                })
                .flat_map(|a| &a.evidence);
            if evidence.any(|link| {
                result
                    .iter()
                    .any(|o| structured(&o.artifact.data) && o.artifact.evidence.contains(link))
            }) {
                return true;
            }
        }
    }
    false
}

pub(crate) fn depth_fault(run: &WorkExecutionFact) -> Option<String> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut reads = BTreeMap::<_, BTreeSet<WorkArtifactId>>::new();
    for step in run
        .steps
        .iter()
        .filter(|s| s.status == WorkStepStatus::Succeeded)
    {
        match &step.kind {
            WorkStepKindV1::Read { url, .. } if !step.artifacts.is_empty() => {
                let sources = reads
                    .entry(("page", url.split('#').next().unwrap_or(url)))
                    .or_default();
                for id in &step.artifacts {
                    if let Some(page) = run.artifacts.iter().find(|a| a.id == *id) {
                        sources.extend(page.evidence.iter().map(|link| link.extraction_id));
                    }
                }
            }
            WorkStepKindV1::ReadFile { path, .. } => {
                if let Some(id) = step.evidence {
                    reads.entry(("file", path.as_str())).or_default().insert(id);
                }
            }
            _ => {}
        }
    }
    if reads.len() < 2 {
        return None;
    }
    let mut superseded: BTreeSet<_> = run.artifacts.iter().filter_map(|a| a.revises).collect();
    superseded.extend(
        run.user_artifacts
            .iter()
            .filter(|edit| {
                edit.decision == Some(zephium_core::work::runtime::WorkArtifactDecision::Rejected)
            })
            .map(|edit| edit.artifact),
    );
    let published = run
        .steps
        .iter()
        .filter(|s| {
            matches!(s.kind, WorkStepKindV1::Publish) && s.status == WorkStepStatus::Succeeded
        })
        .flat_map(|s| &s.artifacts)
        .filter(|id| !superseded.contains(id))
        .filter_map(|id| run.artifacts.iter().find(|a| a.id == *id));
    let reply = published
        .clone()
        .find(|a| matches!(a.data, Data::Reply { .. }) && !a.evidence.is_empty());
    let mut cited = BTreeSet::new();
    let mut existing = None;
    for result in published.filter(|a| structured(&a.data)) {
        existing.get_or_insert(result.id);
        if let Some(reply) = reply {
            // A comparison can stand on one primary page, even after reading alternatives.
            // One isolated row still needs to support the scope of the verdict.
            let has_comparison = match &result.data {
                Data::Sheet { rows, .. } => rows.len() >= 2,
                Data::Picks { items, .. } => items.len() >= 2,
                Data::List { items, .. } => items.len() >= 2,
                Data::Plan { steps, .. } => steps.len() >= 2,
                Data::Diagram { nodes, .. } => nodes.len() >= 2,
                Data::Plot { series, .. } => series.iter().any(|series| series.points.len() >= 2),
                _ => false,
            };
            if has_comparison
                || reply
                    .evidence
                    .iter()
                    .all(|link| result.evidence.contains(link))
            {
                return None;
            }
        }
        if sourced(&result.data) {
            cited.extend(result.evidence.iter().map(|link| link.extraction_id));
        }
    }
    // Pages read and passed over stay in Sources: the result must stand on
    // at least two of them, not on every page the run happened to open.
    let readable = reads.values().filter(|ids| !ids.is_empty()).count();
    let covered = reads
        .values()
        .filter(|ids| !ids.is_empty() && !ids.is_disjoint(&cited))
        .count();
    (cited.is_empty() || covered < readable.min(2)).then(|| match existing {
        Some(id) => format!("Call revise on {id} to add the source keys supporting its entries."),
        None => "Create one structured result with citations to the pages supporting its entries."
            .into(),
    })
}

fn extends_labels<'a>(
    old: impl Iterator<Item = &'a str>,
    new: impl Iterator<Item = &'a str>,
) -> bool {
    let old: std::collections::BTreeSet<_> = old.collect();
    let new: std::collections::BTreeSet<_> = new.collect();
    old.len() < new.len() && old.is_subset(&new)
}

pub(super) fn extends(before: &Data, after: &Data) -> bool {
    match (before, after) {
        (
            Data::Sheet { columns, rows, .. },
            Data::Sheet {
                columns: next,
                rows: added,
                ..
            },
        ) => {
            let Some(indices) = columns
                .iter()
                .map(|column| next.iter().position(|c| c == column))
                .collect::<Option<Vec<_>>>()
            else {
                return false;
            };
            fn names(row: &zephium_core::work::objects::WorkSheetRowV1) -> Option<&str> {
                row.cells.first().map(String::as_str)
            }
            (extends_labels(
                columns.iter().map(|c| c.label.as_str()),
                next.iter().map(|c| c.label.as_str()),
            ) || extends_labels(
                rows.iter().filter_map(names),
                added.iter().filter_map(names),
            )) && rows.iter().all(|row| {
                added.iter().any(|n| {
                    row.cells.first() == n.cells.first()
                        && row
                            .cells
                            .iter()
                            .zip(&indices)
                            .all(|(value, index)| n.cells.get(*index) == Some(value))
                })
            })
        }
        (Data::Picks { items, .. }, Data::Picks { items: next, .. }) => extends_labels(
            items.iter().map(|i| i.name.as_str()),
            next.iter().map(|i| i.name.as_str()),
        ),
        (Data::List { items, .. }, Data::List { items: next, .. }) => extends_labels(
            items.iter().map(|i| i.title.as_str()),
            next.iter().map(|i| i.title.as_str()),
        ),
        (Data::Plan { steps, .. }, Data::Plan { steps: next, .. }) => extends_labels(
            steps.iter().map(|i| i.title.as_str()),
            next.iter().map(|i| i.title.as_str()),
        ),
        (Data::Diagram { nodes, .. }, Data::Diagram { nodes: next, .. }) => extends_labels(
            nodes.iter().map(|i| i.id.as_str()),
            next.iter().map(|i| i.id.as_str()),
        ),
        (Data::Plot { series, .. }, Data::Plot { series: next, .. }) => {
            let more = next.len() > series.len()
                || next.iter().map(|s| s.points.len()).sum::<usize>()
                    > series.iter().map(|s| s.points.len()).sum();
            more && series.iter().all(|old| {
                next.iter().any(|s| {
                    s.name == old.name && old.points.iter().all(|point| s.points.contains(point))
                })
            })
        }
        _ => false,
    }
}

/// Keep the prefix that the person saw, including the previous evidence indices.
/// A sheet row can correct a filled value only with a newly grounded citation.
pub(super) fn keeps_published(
    before: &zephium_core::work::artifact::WorkArtifactV1,
    after: &super::objects::Proposed,
) -> bool {
    if !after.evidence.starts_with(&before.evidence) {
        return false;
    }
    match (&before.data, &after.data) {
        (
            Data::Sheet {
                columns,
                rows,
                note,
            },
            Data::Sheet {
                columns: next,
                rows: added,
                note: new_note,
            },
        ) => {
            note.as_ref()
                .is_none_or(|n| new_note.as_ref().is_some_and(|s| s.starts_with(n)))
                && next.starts_with(columns)
                && added.len() >= rows.len()
                && rows.iter().zip(added).all(|(old, new)| {
                    let corrected = new.source.is_some_and(|s| {
                        after.evidence.get(usize::from(s)).is_some_and(|source| {
                            old.source.and_then(|s| before.evidence.get(usize::from(s)))
                                != Some(source)
                        })
                    });
                    new.cells.len() >= old.cells.len()
                        && old.cells.first() == new.cells.first()
                        && (old.entity.is_none() || old.entity == new.entity)
                        && (old.source.is_none() || old.source == new.source || corrected)
                        && old
                            .cells
                            .iter()
                            .zip(&new.cells)
                            .all(|(a, b)| a.is_empty() || a == b || (corrected && !b.is_empty()))
                })
        }
        (
            Data::Reply {
                headline,
                text,
                figures,
                points,
            },
            Data::Reply {
                headline: h,
                text: t,
                figures: f,
                points: p,
            },
        ) => {
            h.starts_with(headline)
                && t.starts_with(text)
                && f.starts_with(figures)
                && p.starts_with(points)
        }
        (
            Data::Picks { items, facet },
            Data::Picks {
                items: next,
                facet: f,
            },
        ) => f == facet && next.starts_with(items),
        (
            Data::List { items, style },
            Data::List {
                items: next,
                style: s,
            },
        ) => s == style && next.starts_with(items),
        (
            Data::Plan {
                steps,
                calendar,
                checkable,
                total,
            },
            Data::Plan {
                steps: next,
                calendar: c,
                checkable: k,
                total: t,
            },
        ) => {
            calendar == c
                && checkable == k
                && (total.is_none() || total == t)
                && next.starts_with(steps)
        }
        (
            Data::Diagram {
                nodes,
                edges,
                layers,
            },
            Data::Diagram {
                nodes: n,
                edges: e,
                layers: l,
            },
        ) => n.starts_with(nodes) && e.starts_with(edges) && l.starts_with(layers),
        (
            Data::Plot {
                style,
                x,
                y,
                series,
                headline,
                basis,
                knowledge,
            },
            Data::Plot {
                style: s,
                x: nx,
                y: ny,
                series: next,
                headline: h,
                basis: b,
                knowledge: k,
            },
        ) => {
            s == style
                && x == nx
                && y == ny
                && basis == b
                && k == knowledge
                && (headline.is_none() || headline == h)
                && next.len() >= series.len()
                && series
                    .iter()
                    .zip(next)
                    .all(|(a, b)| b.name == a.name && b.points.starts_with(&a.points))
        }
        _ => before.data == after.data,
    }
}

pub(super) fn comparison_subjects(data: &Data) -> std::collections::BTreeSet<String> {
    let names: Vec<_> = match data {
        Data::Sheet { rows, .. } => rows.iter().filter_map(|row| row.cells.first()).collect(),
        Data::Picks { items, .. } => items.iter().map(|item| &item.name).collect(),
        _ => return Default::default(),
    };
    names
        .into_iter()
        .map(|name| name.trim().to_lowercase())
        .filter(|name| !name.is_empty())
        .collect()
}

/// What stood keeps its citations; a new row brings its own, unless a retry
/// already left out a citation its page does not hold.
pub(super) fn keeps_sources(
    before: &zephium_core::work::artifact::WorkArtifactV1,
    after: &super::objects::Proposed,
    lenient: bool,
) -> bool {
    if !before
        .evidence
        .iter()
        .all(|link| after.evidence.contains(link))
    {
        return false;
    }
    if let (Data::Sheet { rows, .. }, Data::Sheet { rows: next, .. }) = (&before.data, &after.data)
    {
        return next.iter().all(|row| {
            let source = row.source.and_then(|i| after.evidence.get(usize::from(i)));
            match rows
                .iter()
                .find(|old| old.cells.first() == row.cells.first())
            {
                Some(old) => old
                    .source
                    .is_none_or(|i| source == before.evidence.get(usize::from(i))),
                None => lenient || source.is_some(),
            }
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zephium_core::work::{
        artifact::{WorkArtifactV1, WorkEvidenceLink},
        WorkAttemptId, WorkExecutionId, WorkPlanNodeId,
    };

    fn phones(rows: serde_json::Value) -> Data {
        serde_json::from_value(json!({
            "kind": "sheet",
            "columns": [{"label": "Phone", "kind": "entity"}, {"label": "Price", "kind": "money"}],
            "rows": rows,
        }))
        .unwrap()
    }

    #[test]
    fn a_follow_up_row_a_retry_left_uncited_still_extends_the_result() {
        let link = WorkEvidenceLink {
            extraction_id: WorkArtifactId::generate(),
            source_id: 1,
        };
        let before: WorkArtifactV1 = serde_json::from_value(json!({
            "version": 1, "id": WorkArtifactId::generate(), "execution": WorkExecutionId::generate(),
            "node": WorkPlanNodeId::generate(), "attempt": WorkAttemptId::generate(),
            "output": "result", "title": "Phones", "review": "source_mapped_needs_review",
            "presentation": "automatic", "general_knowledge": false,
            "evidence": [link.clone()],
            "data": phones(json!([{"cells": ["iPhone 17 Pro", "$1,099"], "source": 0}])),
        }))
        .unwrap();
        let after = super::super::objects::Proposed {
            title: "Phones".into(),
            data: phones(json!([
                {"cells": ["iPhone 17 Pro", "$1,099"], "source": 0},
                {"cells": ["Galaxy S26 Ultra", "$1,299"]},
            ])),
            evidence: vec![link],
            left_out: vec![],
        };
        assert!(extends(&before.data, &after.data));
        assert!(!keeps_sources(&before, &after, false));
        assert!(keeps_sources(&before, &after, true));
        let mut correction = after;
        correction.data = phones(json!([{"cells":["iPhone 17 Pro","999"],"source":0}]));
        assert!(!keeps_published(&before, &correction));
        correction.evidence.push(WorkEvidenceLink {
            extraction_id: WorkArtifactId::generate(),
            source_id: 1,
        });
        correction.data = phones(json!([{"cells":["iPhone 17 Pro","999"],"source":1}]));
        assert!(keeps_published(&before, &correction));
        correction.data = phones(json!([{"cells":["iPhone 17 Pro",""],"source":1}]));
        assert!(!keeps_published(&before, &correction));
    }
}
