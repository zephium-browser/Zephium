use std::collections::BTreeMap;
use zephium_core::{
    capture::{self, CaptureCatalog, CaptureReading, HomeCandidate, SpanKind},
    ids::SpaceId,
    resources::ResourceError,
    tasks::TaskAgent,
};
use zephium_ipc::system::{CaptureParseV1, CaptureReadingV1};

pub(super) fn read(
    input: &CaptureParseV1,
    homes: Vec<HomeCandidate>,
    defaults: BTreeMap<SpaceId, TaskAgent>,
    acp: Vec<String>,
) -> Result<CaptureReadingV1, ResourceError> {
    let now = input.now.parse().map_err(|_| ResourceError::Invalid)?;
    let catalog = CaptureCatalog::new(homes.clone(), defaults, acp);
    let parse = |text: &str, context: &_, catalog: &_| {
        capture::parse(text, input.today, now, context, catalog).map_err(ResourceError::from)
    };
    let mut reading = parse(&input.text, &input.context, &catalog)?;
    let line = input.text.lines().next().unwrap_or("");
    if line.split_whitespace().any(|w| w.starts_with('+')) {
        let projects = homes
            .iter()
            .filter(|h| {
                matches!(h, HomeCandidate::Project { area, .. }
            if reading.area.is_none_or(|a| a == *area))
            })
            .cloned()
            .collect();
        let project_catalog = CaptureCatalog::new(projects, Default::default(), vec![]);
        // Read + tokens with the same quoted-name grammar and UTF-16 coordinates as # tokens.
        let mut word_start = true;
        let mut quoted = false;
        let marked: String = line
            .chars()
            .map(|c| {
                let marker = match (word_start, c) {
                    (true, '+') => '#',
                    (true, '#') => '_',
                    _ => c,
                };
                if c == '"' {
                    quoted = !quoted;
                }
                word_start = c.is_whitespace() && !quoted;
                marker
            })
            .collect();
        let project_reading = parse(&marked, &Default::default(), &project_catalog)?;
        let mut spans: Vec<_> = project_reading
            .spans
            .into_iter()
            .filter(|s| s.kind == SpanKind::Project)
            .collect();
        if !spans.is_empty() {
            let mut source: Vec<_> = input.text.encode_utf16().collect();
            // Keep each consumed word in the grammar so punctuation attaches and date spans
            // stop at its boundary. Restore the literal priority and substitute the project spans.
            for span in &spans {
                let end = usize::from(span.end_utf16);
                source[usize::from(span.start_utf16)..end].fill(u16::from(b' '));
                source[end - 2..end].copy_from_slice(&[u16::from(b'!'), u16::from(b'4')]);
            }
            let marked = String::from_utf16(&source).map_err(|_| ResourceError::Invalid)?;
            let mut context = input.context.clone();
            context.area = project_reading.area;
            context.project = project_reading.project;
            let priority = reading.priority;
            reading = parse(&marked, &context, &catalog)?;
            reading.priority = priority;
            reading.spans.retain(|s| {
                s.kind != SpanKind::Priority
                    || spans
                        .binary_search_by_key(&s.end_utf16, |project| project.end_utf16)
                        .is_err()
            });
            reading.area = project_reading.area;
            reading.project = project_reading.project;
            reading.spans.append(&mut spans);
            reading.spans.sort_by_key(|s| s.start_utf16);
        }
        for mut ambiguity in project_reading.ambiguities {
            ambiguity.span.kind = SpanKind::Project;
            reading.ambiguities.push(ambiguity);
        }
    }
    let CaptureReading { area, project, .. } = &reading;
    let area_name = homes.iter().find_map(|h| match h {
        HomeCandidate::Area { id, label } if Some(id) == area.as_ref() => Some(label.clone()),
        _ => None,
    });
    let project_name = homes.iter().find_map(|h| match h {
        HomeCandidate::Project { id, label, .. } if Some(id) == project.as_ref() => {
            Some(label.clone())
        }
        _ => None,
    });
    Ok(CaptureReadingV1 {
        reading,
        area_name,
        project_name,
    })
}
