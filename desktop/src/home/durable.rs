use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use zephium_core::work::desk::DeskSearchBody;

use super::{wire, Folded, MapChange, Targets, SLOTS};

const VERSION: u8 = 1;
const MAX_CHANGES: usize = 1 + SLOTS as usize + 1 + 1;
const MAX_TARGETS: usize = wire::MAX_ALSO
    + SLOTS as usize * (1 + wire::MAX_SOCIAL + wire::MAX_SECTIONS * (1 + wire::MAX_CHILDREN));

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    v: u8,
    changes: Vec<MapChange>,
    targets: Targets,
}

pub(super) fn encode(folded: &Folded, targets: &Targets) -> Option<DeskSearchBody> {
    let body = Body {
        v: VERSION,
        changes: folded.changes(),
        targets: targets.clone(),
    };
    DeskSearchBody::new(serde_json::to_string(&body).ok()?).ok()
}

pub(super) fn decode(body: &DeskSearchBody) -> Option<(Folded, Targets)> {
    let Body {
        v,
        changes,
        targets,
    } = serde_json::from_str(body.as_str()).ok()?;
    if v != VERSION
        || changes.is_empty()
        || changes.len() > MAX_CHANGES
        || targets.0.len() > MAX_TARGETS
    {
        return None;
    }
    let mut folded = Folded::default();
    for change in &changes {
        if folded.ended() || !valid_change(change) || !folded.fold(change) {
            return None;
        }
    }
    if folded.changes() != changes {
        return None;
    }
    let mut allowed = Targets::default();
    for change in &changes {
        allowed.resolve(change, |slot, target| targets.get(slot, target));
    }
    if allowed.0.len() != targets.0.len()
        || !targets.0.iter().all(|(slot, target, url)| {
            zephium_public_fetch::guard::public_https(url)
                && allowed
                    .0
                    .iter()
                    .any(|(at, expected, checked)| (at, expected, checked) == (slot, target, url))
        })
    {
        return None;
    }
    Some((folded, targets))
}

fn valid_text(text: &str) -> bool {
    text.len() <= wire::MAX_TEXT_BYTES && wire::text(text) == text
}

fn valid_site(site: &str) -> bool {
    !site.is_empty()
        && site.len() <= zephium_map::site::MAX_HOST_BYTES
        && site
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}

fn valid_change(change: &MapChange) -> bool {
    if change.seq() == 0 {
        return false;
    }
    match change {
        MapChange::FirstLayer {
            official,
            social,
            also,
            ..
        } => {
            social.len() <= wire::MAX_SOCIAL
                && also.len() <= wire::MAX_ALSO
                && official
                    .as_ref()
                    .is_none_or(|value| valid_text(&value.title) && valid_site(&value.site))
                && also
                    .iter()
                    .all(|row| valid_text(&row.title) && valid_site(&row.host))
        }
        MapChange::Place { slot, place, .. } => {
            let mut seen = HashSet::new();
            *slot < SLOTS
                && valid_text(&place.title)
                && valid_site(&place.site)
                && valid_site(&place.host)
                && place.social.len() <= wire::MAX_SOCIAL
                && place.sections.len() <= wire::MAX_SECTIONS
                && place
                    .sections
                    .iter()
                    .filter(|entry| entry.tier == wire::Tier::Action)
                    .count()
                    <= zephium_map::site::MAX_ACTIONS
                && place.sections.iter().all(|entry| {
                    valid_entry(entry, &mut seen)
                        && entry.children.len() <= wire::MAX_CHILDREN
                        && entry
                            .children
                            .iter()
                            .all(|child| child.children.is_empty() && valid_entry(child, &mut seen))
                })
                && place.focus.as_deref().is_none_or(|id| seen.contains(id))
        }
        MapChange::PlaceFailed { slot, .. } => *slot < SLOTS,
        MapChange::Compare { rows, .. } => {
            rows.len() <= wire::MAX_ROWS
                && rows.iter().all(|row| {
                    valid_text(&row.label)
                        && row.left.as_deref().is_none_or(valid_text)
                        && row.right.as_deref().is_none_or(valid_text)
                })
        }
        MapChange::End { .. } => true,
        MapChange::Opened { .. } => false,
    }
}

fn valid_entry<'a>(entry: &'a wire::MapEntry, seen: &mut HashSet<&'a str>) -> bool {
    super::entry_id(&entry.id)
        && seen.insert(&entry.id)
        && (valid_text(&entry.label) || entry.label == entry.path)
        && entry.group.as_deref().is_none_or(valid_text)
        && entry.host.as_deref().is_none_or(valid_site)
        && entry.path.chars().count() <= zephium_map::site::MAX_PATH_CHARS
        && (entry.path.is_empty() || entry.path.starts_with('/'))
        && !entry.path.contains(['?', '#'])
        && !entry.path.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_valid_envelope_with_a_bad_wire_body_is_refused() {
        for json in [
            r#"{"v":1,"pending":true}"#,
            r#"{"v":2,"changes":[],"targets":[]}"#,
            r#"{"v":1,"changes":[{"type":"place_failed","seq":1,"slot":2,"failure":"missing"}],"targets":[]}"#,
            r#"{"v":1,"changes":[{"type":"place_failed","seq":1,"slot":0,"failure":"missing"}],"targets":[[0,{"kind":"site"},"https://example.com/"]]}"#,
        ] {
            assert!(decode(&DeskSearchBody::new(json.into()).unwrap()).is_none());
        }
    }

    #[test]
    fn a_folded_body_that_exceeds_the_store_limit_has_no_encoding() {
        let mut folded = Folded::default();
        let mut targets = Targets::default();
        let first = MapChange::FirstLayer {
            seq: 1,
            official: None,
            social: vec![],
            organic: wire::MAX_ALSO as u8,
            also: (0..wire::MAX_ALSO)
                .map(|_| wire::MapAlso {
                    title: "Example".into(),
                    host: "example.com".into(),
                    kind: wire::MapAlsoKind::Page,
                })
                .collect(),
        };
        folded.fold(&first);
        let address = format!(
            "https://example.com/{}",
            "p".repeat(zephium_core::work::desk::MAX_DESK_SEARCH_BODY_BYTES / wire::MAX_ALSO)
        );
        targets.resolve(&first, |_, _| tauri::Url::parse(&address).ok());
        assert!(encode(&folded, &targets).is_none());
    }

    #[test]
    fn a_folded_map_and_its_targets_round_trip() {
        let mut folded = Folded::default();
        let mut targets = Targets::default();
        let first = MapChange::FirstLayer {
            seq: 1,
            official: None,
            social: vec![],
            organic: 1,
            also: vec![wire::MapAlso {
                title: "Example".into(),
                host: "example.com".into(),
                kind: wire::MapAlsoKind::Page,
            }],
        };
        folded.fold(&first);
        targets.resolve(&first, |_, _| {
            Some(tauri::Url::parse("https://example.com/path?q=fixture").unwrap())
        });
        folded.fold(&MapChange::End {
            seq: 2,
            outcome: wire::MapOutcome::Done,
            elapsed_ms: 1,
        });
        let (read, addresses) = decode(&encode(&folded, &targets).unwrap()).unwrap();
        assert_eq!(read, folded);
        assert_eq!(addresses.0, targets.0);
    }
}
