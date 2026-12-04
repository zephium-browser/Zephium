use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use zephium_core::work::desk::DeskSearchBody;

use super::{wire, Folded, MapChange, Targets, SLOTS};

const ICON_VERSION: u8 = 3;
const MAX_BODY: usize = 56 * 1024;
const MAX_CHANGES: usize = 1 + SLOTS as usize + 1 + 1 + 21;
const MAX_TARGETS: usize = 20 * 5
    + wire::MAX_ALSO
    + SLOTS as usize * (1 + wire::MAX_SOCIAL + wire::MAX_SECTIONS * (1 + wire::MAX_CHILDREN));

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DestinationIcon {
    pub(super) origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) linked: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    v: u8,
    changes: Vec<MapChange>,
    targets: Targets,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    icons: BTreeMap<String, DestinationIcon>,
}

pub(super) fn normalize_glance(change: &mut MapChange) {
    let MapChange::Glance { glance, .. } = change else {
        return;
    };
    if glance
        .text
        .as_deref()
        .is_some_and(zephium_map::glance::is_glance_boilerplate)
    {
        glance.text = None;
    }
    glance.facts.retain_mut(|fact| {
        if let wire::MapFact::Date {
            which: wire::MapDateFact::Published | wire::MapDateFact::Updated,
            date,
        } = fact
        {
            if glance.published.as_ref().is_none_or(|shown| shown < date) {
                glance.published = Some(std::mem::take(date));
            }
            false
        } else {
            true
        }
    });
}

pub(super) fn encode(folded: &Folded, targets: &Targets) -> Option<DeskSearchBody> {
    let mut body = Body {
        v: if folded.icons.is_empty() {
            2
        } else {
            ICON_VERSION
        },
        changes: folded.changes(),
        targets: targets.clone(),
        icons: folded.icons.clone(),
    };
    for pass in 0..=5 {
        let json = serde_json::to_string(&body).ok()?;
        if json.len() <= MAX_BODY {
            return DeskSearchBody::new(json).ok();
        }
        match pass {
            // In v3 the destination target also names its default icon origin.
            0 => body.icons.clear(),
            1 => {
                for change in &mut body.changes {
                    if let MapChange::Glance { glance, .. } = change {
                        glance.text = None;
                    }
                }
            }
            2 => {
                for change in &mut body.changes {
                    if let MapChange::Destinations { destinations, .. } = change {
                        for d in destinations {
                            d.snippet = None;
                        }
                    }
                }
            }
            3 => {
                for change in &mut body.changes {
                    if let MapChange::Destinations { destinations, .. } = change {
                        for d in destinations {
                            for dropped in d.subpages.drain(2.min(d.subpages.len())..) {
                                body.targets.0.retain(|(_,target,_)|!matches!(target,super::MapTarget::Sub{id,sub} if id==&d.id && sub==&dropped.id));
                            }
                        }
                    }
                }
            }
            4 => {
                for change in &mut body.changes {
                    if let MapChange::Glance { glance, .. } = change {
                        glance.facts.truncate(3);
                    }
                }
            }
            _ => return None,
        }
    }
    None
}

/// The body a map is saved with as it is asked, before it has read anything.
pub(super) fn asked(body: &DeskSearchBody) -> bool {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Asked {
        v: u8,
        pending: bool,
    }
    serde_json::from_str::<Asked>(body.as_str()).is_ok_and(|asked| asked.v == 1 && asked.pending)
}

pub(super) fn decode(body: &DeskSearchBody) -> Option<(Folded, Targets)> {
    let Body {
        v,
        mut changes,
        targets,
        mut icons,
    } = serde_json::from_str(body.as_str()).ok()?;
    if !(v == 1 || ((2..=ICON_VERSION).contains(&v) && body.as_str().len() <= MAX_BODY))
        || (v < ICON_VERSION && !icons.is_empty())
        || changes.is_empty()
        || changes.len() > MAX_CHANGES
        || targets.0.len() > MAX_TARGETS
    {
        return None;
    }
    let mut folded = Folded::default();
    // The latest destination listing may have followed a glance that survived a top-up.
    if let Some(MapChange::Destinations { destinations, .. }) = changes
        .iter()
        .find(|c| matches!(c, MapChange::Destinations { .. }))
    {
        if !changes.iter().all(|c| match c {
            MapChange::Glance { id, .. } | MapChange::GlanceFailed { id, .. } => {
                destinations.iter().any(|d| &d.id == id)
            }
            _ => true,
        }) {
            return None;
        }
        folded.destinations = changes
            .iter()
            .find(|c| matches!(c, MapChange::Destinations { .. }))
            .cloned();
    }
    for change in &mut changes {
        if (v == 1
            && matches!(
                change,
                MapChange::Destinations { .. }
                    | MapChange::Glance { .. }
                    | MapChange::GlanceFailed { .. }
            ))
            || folded.ended()
            || !valid_change(change)
        {
            return None;
        }
        normalize_glance(change);
        if !folded.fold(change) {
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
                && match target {
                    super::MapTarget::Destination { id } => {
                        destination_id(url).as_ref() == Some(id)
                    }
                    super::MapTarget::Sub { sub, .. } => destination_id(url).as_ref() == Some(sub),
                    _ => true,
                }
                && allowed
                    .0
                    .iter()
                    .any(|(at, expected, checked)| (at, expected, checked) == (slot, target, url))
        })
    {
        return None;
    }
    let origin_for = |id: &str| {
        let target = super::MapTarget::Destination { id: id.to_owned() };
        targets
            .get(0, &target)
            .and_then(|page| zephium_map_driver::media::icon_origin(&page))
    };
    if icons.len() > folded.destination_list().len()
        || !icons.iter().all(|(id, icon)| {
            super::entry_id(id)
                && origin_for(id).as_deref() == Some(icon.origin.as_str())
                && icon.linked.as_deref().is_none_or(|raw| {
                    raw.len() <= zephium_map::key::MAX_URL_BYTES
                        && tauri::Url::parse(raw).is_ok_and(|url| {
                            url.as_str() == raw && zephium_map_driver::media::admitted(&url)
                        })
                })
        })
    {
        return None;
    }
    if v == ICON_VERSION && icons.is_empty() {
        for destination in folded.destination_list() {
            if let Some(origin) = origin_for(&destination.id) {
                icons.insert(
                    destination.id.clone(),
                    DestinationIcon {
                        origin,
                        linked: None,
                    },
                );
            }
        }
    }
    folded.icons = icons;
    if v == 1 {
        return upgrade(changes, targets);
    }
    Some((folded, targets))
}

fn upgrade(changes: Vec<MapChange>, mut targets: Targets) -> Option<(Folded, Targets)> {
    use super::MapTarget;
    let mut upgraded = Folded::default();
    let mut destinations = Vec::new();
    let mut seen = HashSet::new();
    let add = |destinations: &mut Vec<wire::MapDestination>,
               seen: &mut HashSet<String>,
               targets: &mut Targets,
               slot: u8,
               target: MapTarget,
               title: &str,
               host: &str,
               kind: wire::MapKind,
               subpages: Vec<(String, tauri::Url)>| {
        let Some(url) = targets.get(slot, &target) else {
            return;
        };
        let Some(id) = destination_id(&url) else {
            return;
        };
        if !seen.insert(id.clone()) {
            return;
        }
        targets
            .0
            .push((0, MapTarget::Destination { id: id.clone() }, url));
        let mut subs = Vec::new();
        for (label, url) in subpages {
            let Some(sub) = destination_id(&url) else {
                continue;
            };
            if subs.iter().any(|s: &wire::MapSub| s.id == sub) {
                continue;
            }
            targets.0.push((
                0,
                MapTarget::Sub {
                    id: id.clone(),
                    sub: sub.clone(),
                },
                url,
            ));
            subs.push(wire::MapSub { id: sub, label });
            if subs.len() == 4 {
                break;
            }
        }
        destinations.push(wire::MapDestination {
            id,
            rank: destinations.len() as u8,
            kind,
            title: title.to_owned(),
            host: host.to_owned(),
            site: host.to_owned(),
            official: kind == wire::MapKind::Official,
            snippet: None,
            subpages: subs,
        });
    };
    for change in &changes {
        if let MapChange::Place { slot, place, .. } = change {
            let links = place
                .sections
                .iter()
                .filter_map(|e| {
                    Some((
                        e.label.clone(),
                        targets.get(*slot, &MapTarget::Entry { id: e.id.clone() })?,
                    ))
                })
                .collect();
            add(
                &mut destinations,
                &mut seen,
                &mut targets,
                *slot,
                MapTarget::Site,
                &place.title,
                &place.host,
                wire::MapKind::Official,
                links,
            );
        }
    }
    for change in &changes {
        if let MapChange::FirstLayer { also, .. } = change {
            for (index, row) in also.iter().enumerate() {
                let kind = match row.kind {
                    zephium_map_driver::wire::MapAlsoKind::Discussion => wire::MapKind::Discussion,
                    zephium_map_driver::wire::MapAlsoKind::Video => wire::MapKind::Video,
                    _ => wire::MapKind::Page,
                };
                add(
                    &mut destinations,
                    &mut seen,
                    &mut targets,
                    0,
                    MapTarget::Also { index: index as u8 },
                    &row.title,
                    &row.host,
                    kind,
                    vec![],
                );
            }
        }
    }
    let mut end = None;
    for c in changes {
        if matches!(c, MapChange::End { .. }) {
            end = Some(c);
        } else {
            upgraded.fold(&c);
        }
    }
    let seq = upgraded.seq().unwrap_or(0).checked_add(1)?;
    if !destinations.is_empty() {
        upgraded.fold(&MapChange::Destinations {
            seq,
            destinations,
            more: false,
        });
    }
    if let Some(MapChange::End {
        seq,
        outcome,
        elapsed_ms,
    }) = end
    {
        let seq = seq.max(upgraded.seq().unwrap_or(0).checked_add(1)?);
        upgraded.fold(&MapChange::End {
            seq,
            outcome,
            elapsed_ms,
        });
    }
    Some((upgraded, targets))
}

fn destination_id(url: &tauri::Url) -> Option<String> {
    let key = zephium_map::PageKey::from_url(url).ok()?;
    let hash = key
        .page_match()
        .as_str()
        .bytes()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
    Some(format!("{hash:016x}"))
}

fn display_text(raw: &str, max: usize) -> bool {
    raw.len() <= max
        && !raw.is_empty()
        && !raw.contains("://")
        && !raw.split_whitespace().any(|word| {
            let word = word.to_ascii_lowercase();
            ["www.", "http:", "https:"]
                .iter()
                .any(|prefix| word.starts_with(prefix))
        })
        && zephium_map::clean_text(raw) == raw
        && !raw.chars().any(char::is_control)
        && raw.trim() == raw
}

fn valid_fact(f: &wire::MapFact) -> bool {
    use wire::MapFact::*;
    let currency_ok = |s: &str| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase());
    let price = |s: &str| {
        let (integer, fraction) = s.split_once('.').unwrap_or((s, ""));
        !integer.is_empty()
            && integer.len() <= 9
            && fraction.len() <= 4
            && !s.ends_with('.')
            && integer
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
            && s.bytes().any(|b| matches!(b, b'1'..=b'9'))
    };
    match f {
        Price { amount, currency } => price(amount) && currency_ok(currency),
        PriceRange {
            low,
            high,
            currency,
        } => {
            price(low)
                && price(high)
                && currency_ok(currency)
                && low.parse::<f64>().ok() <= high.parse::<f64>().ok()
        }
        Rating { tenths, .. } => *tenths <= 50,
        Duration { seconds } => *seconds > 0 && *seconds <= 48 * 3600,
        Date { date, .. } => valid_date(date),
        Author { value } | Location { value } | Version { value } => display_text(value, 80),
        InStock { .. } => true,
    }
}
fn valid_date(s: &str) -> bool {
    if s.len() != 10 || !s.is_ascii() || &s[4..5] != "-" || &s[7..8] != "-" {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        s[..4].parse::<u16>(),
        s[5..7].parse::<u8>(),
        s[8..].parse::<u8>(),
    ) else {
        return false;
    };
    let days = match month {
        4 | 6 | 9 | 11 => 30,
        2 => {
            28 + u8::from(
                year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)),
            )
        }
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year >= 1990
        && day > 0
        && day <= days
        && s.bytes()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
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

pub(super) fn valid_change(change: &MapChange) -> bool {
    match change {
        MapChange::Destinations { destinations, .. } => {
            let mut seen = HashSet::new();
            destinations.len() <= 20
                && destinations.iter().enumerate().all(|(index, d)| {
                    let mut subs = HashSet::new();
                    index == usize::from(d.rank)
                        && super::entry_id(&d.id)
                        && seen.insert(&d.id)
                        && display_text(&d.title, 300)
                        && valid_site(&d.host)
                        && display_text(&d.site, 300)
                        && d.snippet.as_deref().is_none_or(|s| display_text(s, 300))
                        && d.subpages.len() <= 4
                        && d.subpages.iter().all(|sub| {
                            super::entry_id(&sub.id)
                                && subs.insert(&sub.id)
                                && display_text(&sub.label, 300)
                        })
                })
        }
        MapChange::Glance { id, glance, .. } => {
            super::entry_id(id)
                && [&glance.title, &glance.site, &glance.text]
                    .into_iter()
                    .all(|s| s.as_deref().is_none_or(|s| display_text(s, 300)))
                && glance.author.as_deref().is_none_or(|s| display_text(s, 80))
                && glance.published.as_deref().is_none_or(valid_date)
                && glance.facts.len() <= 6
                && glance.facts.iter().all(valid_fact)
        }
        MapChange::GlanceFailed { id, .. } => super::entry_id(id),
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
    fn v1_results_upgrade_to_stable_destinations_without_inventing_a_glance() {
        let legacy = serde_json::json!({"v":1,"changes":[
            {"type":"first_layer","seq":1,"official":null,"social":[],"organic":1,"also":[{"title":"Guide","host":"example.com","kind":"page"}]},
            {"type":"end","seq":2,"outcome":{"kind":"done"},"elapsed_ms":40}],
            "targets":[[0,{"kind":"also","index":0},"https://example.com/guide"]]});
        let body = DeskSearchBody::new(legacy.to_string()).unwrap();
        let (folded, targets) = decode(&body).unwrap();
        let [dest] = folded.destination_list() else {
            panic!("one destination")
        };
        assert_eq!(dest.rank, 0);
        assert!(folded.glances.is_empty());
        assert_eq!(
            targets
                .get(
                    0,
                    &super::super::MapTarget::Destination {
                        id: dest.id.clone()
                    }
                )
                .unwrap()
                .path(),
            "/guide"
        );
        assert!(folded.ended());
        assert_eq!(
            decode(&encode(&folded, &targets).unwrap()).unwrap().0,
            folded
        );
    }

    #[test]
    fn latest_listing_can_follow_a_glance_and_still_restore() {
        let uri = tauri::Url::parse("https://example.com/guide").unwrap();
        let id = destination_id(&uri).unwrap();
        let list = |seq| MapChange::Destinations {
            seq,
            more: false,
            destinations: vec![wire::MapDestination {
                id: id.clone(),
                rank: 0,
                title: "Guide".into(),
                host: "example.com".into(),
                site: "Example".into(),
                kind: wire::MapKind::Article,
                official: false,
                snippet: None,
                subpages: vec![],
            }],
        };
        let mut folded = Folded::default();
        assert!(folded.fold(&list(1)));
        assert!(folded.fold(&MapChange::GlanceFailed {
            seq: 2,
            id: id.clone(),
            failure: wire::MapFailure::Offline
        }));
        assert!(folded.fold(&list(3)));
        let mut targets = Targets::default();
        targets.resolve(&list(3), |_, _| Some(uri.clone()));
        assert_eq!(
            decode(&encode(&folded, &targets).unwrap()).unwrap().0,
            folded
        );
        targets.0[0].2 = tauri::Url::parse("https://other.org/wrong").unwrap();
        assert!(decode(&encode(&folded, &targets).unwrap()).is_none());
    }
    #[test]
    fn legacy_glances_drop_disclosures_and_keep_the_newest_article_date() {
        let page = tauri::Url::parse("https://example.com/review").unwrap();
        let id = destination_id(&page).unwrap();
        let legacy = serde_json::json!({
            "v": 2,
            "changes": [
                {"type":"glance","seq":1,"id":id,"glance":{
                    "title":"Coffee","text":"The Coffee Folk is reader-supported. When you purchase through links on our site, we may earn an affiliate commission.",
                    "text_source":"lead","published":"2024-12-05","picture":true,"readable":true,
                    "facts":[{"kind":"date","which":"updated","date":"2024-12-11"},
                             {"kind":"date","which":"starts","date":"2025-01-02"},
                             {"kind":"date","which":"published","date":"2024-12-01"}]
                }},
                {"type":"destinations","seq":2,"more":false,"destinations":[{
                    "id":id,"rank":0,"kind":"article","title":"Coffee","host":"example.com",
                    "site":"Example","official":false,"snippet":"Our test results.","subpages":[]
                }]}
            ],
            "targets": [[0, {"kind":"destination", "id":id}, page]]
        });
        let decode_json =
            |body: &serde_json::Value| decode(&DeskSearchBody::new(body.to_string()).unwrap());
        for version in [2, ICON_VERSION] {
            let mut body = legacy.clone();
            body["v"] = version.into();
            let (folded, targets) = decode_json(&body).unwrap();
            let MapChange::Glance { glance, .. } = &folded.glances[&id] else {
                panic!("missing glance")
            };
            assert!(glance.text.is_none() && glance.picture && glance.readable);
            assert_eq!(glance.published.as_deref(), Some("2024-12-11"));
            assert!(
                matches!(glance.facts.as_slice(), [wire::MapFact::Date { which: wire::MapDateFact::Starts, date }] if date == "2025-01-02")
            );
            assert_eq!(
                folded.destination_list()[0].snippet.as_deref(),
                Some("Our test results.")
            );
            assert_eq!(
                decode(&encode(&folded, &targets).unwrap()).unwrap().0,
                folded
            );

            let saved = &mut body["changes"][0]["glance"];
            saved["text"] = "We tested the brewers.".into();
            saved["published"] = "2024-12-30".into();
            let (folded, _) = decode_json(&body).unwrap();
            let MapChange::Glance { glance, .. } = &folded.glances[&id] else {
                panic!("missing glance")
            };
            assert_eq!(glance.text.as_deref(), Some("We tested the brewers."));
            assert_eq!(glance.published.as_deref(), Some("2024-12-30"));

            body["changes"][0]["glance"]["facts"][0]["date"] = "2024-02-31".into();
            assert!(decode_json(&body).is_none());
        }
    }

    #[test]
    fn invalid_destination_icon_refs_are_refused() {
        let page = tauri::Url::parse("https://example.com/desk").unwrap();
        let id = destination_id(&page).unwrap();
        let original = serde_json::json!({
            "v": ICON_VERSION,
            "changes": [{"type":"destinations", "seq":0, "more":false, "destinations":[{
                "id":id, "rank":0, "kind":"page", "title":"Desk", "host":"example.com",
                "site":"Example", "official":false, "snippet":null, "subpages":[]
            }]}],
            "targets": [[0, {"kind":"destination", "id":id}, page]],
            "icons": { &id: {"origin":"https://example.com","linked":"https://cdn.example.com/icon.png"} }
        });
        let accepted = |value: &serde_json::Value| {
            decode(&DeskSearchBody::new(value.to_string()).unwrap()).is_some()
        };
        assert!(accepted(&original));
        for (field, bad) in [
            ("origin", "https://other.com".into()),
            ("origin", "https://example.com/".into()),
            ("linked", "data:image/png,raw".into()),
            ("linked", "https://127.0.0.1/icon".into()),
            ("linked", "https://user@cdn.example.com/".into()),
            (
                "linked",
                format!(
                    "https://example.com/{}",
                    "a".repeat(zephium_map::key::MAX_URL_BYTES)
                ),
            ),
        ] {
            let mut body = original.clone();
            body["icons"][&id][field] = bad.into();
            assert!(!accepted(&body));
        }
        let mut body = original;
        let icon = body["icons"].as_object_mut().unwrap().remove(&id).unwrap();
        body["icons"]["ffffffffffffffff"] = icon;
        assert!(!accepted(&body));
    }

    #[test]
    fn a_map_whose_first_change_is_seq_zero_restores() {
        let uri = tauri::Url::parse("https://example.com/desk").unwrap();
        let change = MapChange::Destinations {
            seq: 0,
            more: false,
            destinations: vec![wire::MapDestination {
                id: destination_id(&uri).unwrap(),
                rank: 0,
                title: "Desk".into(),
                host: "example.com".into(),
                site: "Example".into(),
                kind: wire::MapKind::Product,
                official: false,
                snippet: None,
                subpages: vec![],
            }],
        };
        let mut folded = Folded::default();
        assert!(folded.fold(&change));
        let mut targets = Targets::default();
        targets.resolve(&change, |_, _| Some(uri.clone()));
        assert_eq!(
            decode(&encode(&folded, &targets).unwrap()).unwrap().0,
            folded
        );
    }
    #[test]
    fn the_body_budget_removes_lead_text_before_snippets() {
        let mut destinations = Vec::new();
        let mut targets = Targets::default();
        for rank in 0..20 {
            let url =
                tauri::Url::parse(&format!("https://example.com/{rank}/{}", "x".repeat(1970)))
                    .unwrap();
            let id = destination_id(&url).unwrap();
            targets.0.push((
                0,
                super::super::MapTarget::Destination { id: id.clone() },
                url,
            ));
            destinations.push(wire::MapDestination {
                id,
                rank,
                kind: wire::MapKind::Page,
                title: "Guide".repeat(20),
                host: "example.com".into(),
                site: "Example".into(),
                official: false,
                snippet: Some("s".repeat(280)),
                subpages: vec![],
            });
        }
        let mut folded = Folded::default();
        folded.fold(&MapChange::Destinations {
            seq: 1,
            destinations: destinations.clone(),
            more: false,
        });
        for d in &destinations {
            folded.fold(&MapChange::Glance {
                seq: u32::from(d.rank) + 2,
                id: d.id.clone(),
                glance: wire::MapGlance {
                    title: None,
                    site: None,
                    text: Some("x".repeat(299)),
                    text_source: wire::MapTextSource::Lead,
                    published: None,
                    author: None,
                    kind: None,
                    facts: vec![],
                    picture: false,
                    readable: true,
                    social: Vec::new(),
                },
            });
        }
        for dest in &destinations {
            folded.icons.insert(
                dest.id.clone(),
                DestinationIcon {
                    origin: "https://example.com".into(),
                    linked: Some("https://example.com/icon.png".into()),
                },
            );
        }
        let untrimmed = serde_json::to_vec(&Body {
            v: 2,
            changes: folded.changes(),
            targets: targets.clone(),
            icons: folded.icons.clone(),
        })
        .unwrap();
        assert!(untrimmed.len() > MAX_BODY);
        let body = encode(&folded, &targets).unwrap();
        assert!(body.as_str().len() <= MAX_BODY);
        let restored = decode(&body).unwrap().0;
        assert_eq!(restored.icons.len(), destinations.len());
        assert!(restored
            .icons
            .values()
            .all(|icon| icon.origin == "https://example.com" && icon.linked.is_none()));
        assert!(restored
            .glances
            .values()
            .all(|c| matches!(c,MapChange::Glance{glance,..} if glance.text.is_none())));
        assert!(restored
            .destination_list()
            .iter()
            .all(|d| d.snippet.is_some()));
    }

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
