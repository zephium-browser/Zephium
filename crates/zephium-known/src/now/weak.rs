//! The known holes of one version of a package, from OSV.

use serde::Deserialize;
use serde_json::json;
use zephium_core::thing::{Credit, Fact};

use super::MAX_ROWS;
use crate::{
    net::{self, Failed, Net},
    say::Tongue,
    wiki::{clip, plain},
};

const API: &str = "https://api.osv.dev/v1/query";
const SITE: &str = "https://osv.dev";
const STORES: [&str; 3] = ["npm", "PyPI", "crates.io"];
const MAX_LINE: usize = 160;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Found {
    vulns: Vec<Hole>,
}

#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct Hole {
    id: String,
    summary: String,
    aliases: Vec<String>,
    affected: Vec<Affected>,
    database_specific: Rated,
    withdrawn: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Rated {
    severity: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Affected {
    package: Package,
    ranges: Vec<Range>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Package {
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Range {
    #[serde(rename = "type")]
    kind: String,
    events: Vec<Event>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Event {
    introduced: Option<String>,
    fixed: Option<String>,
}

/// A version by its numbers, as far as they go.
fn numbers(version: &str) -> Vec<u64> {
    version
        .split(['.', '-', '+'])
        .map_while(|part| part.parse().ok())
        .collect()
}

/// The release that closes this hole for one who has `version`.
fn fixed<'a>(hole: &'a Hole, package: &str, version: &str) -> Option<&'a str> {
    let has = numbers(version);
    let ranges = hole
        .affected
        .iter()
        .filter(|a| a.package.name.eq_ignore_ascii_case(package))
        .flat_map(|a| &a.ranges)
        .filter(|range| range.kind != "GIT");
    for range in ranges {
        let mut within = false;
        for event in &range.events {
            if let Some(from) = &event.introduced {
                within = numbers(from) <= has;
            } else if let Some(to) = &event.fixed {
                if within && has < numbers(to) {
                    return Some(to);
                }
                within = false;
            }
        }
    }
    None
}

/// The lowest release found that none of these holes is in. Another release
/// line may still be open where one is closed, so each step is checked again.
fn safe(holes: &[(&str, Hole)], package: &str, version: &str) -> Option<String> {
    let mut to = holes
        .iter()
        .map(|(_, hole)| fixed(hole, package, version))
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .max_by_key(|to| numbers(to))?;
    for _ in 0..8 {
        let open = holes
            .iter()
            .filter_map(|(_, hole)| fixed(hole, package, to))
            .max_by_key(|to| numbers(to));
        match open {
            Some(higher) => to = higher,
            None => return Some(clip(to, 40)),
        }
    }
    None
}

fn rank(severity: &str) -> u8 {
    match severity {
        "CRITICAL" => 0,
        "HIGH" => 1,
        "MODERATE" | "MEDIUM" => 2,
        "LOW" => 3,
        _ => 4,
    }
}

fn count(holes: usize, tongue: Tongue) -> String {
    let few = (2..=4).contains(&(holes % 10)) && !(12..=14).contains(&(holes % 100));
    let words = match tongue {
        Tongue::En if holes == 1 => "known vulnerability",
        Tongue::En => "known vulnerabilities",
        Tongue::Pl if holes == 1 => "znana podatność",
        Tongue::Pl if few => "znane podatności",
        Tongue::Pl => "znanych podatności",
        Tongue::De if holes == 1 => "bekannte Sicherheitslücke",
        Tongue::De => "bekannte Sicherheitslücken",
    };
    format!("{holes} {words}")
}

async fn asked(net: &Net, store: &str, package: &str, version: &str) -> Result<Vec<Hole>, Failed> {
    let url = net::url(API, &[])?;
    let body = json!({
        "package": { "name": package, "ecosystem": store },
        "version": version,
    });
    let found: Found = net.post(&url, &body).await?.ok_or(Failed)?;
    Ok(found
        .vulns
        .into_iter()
        .filter(|hole| hole.withdrawn.is_none())
        .collect())
}

pub(super) async fn holes(
    net: &Net,
    package: &str,
    version: &str,
    ecosystem: &str,
    tongue: Tongue,
) -> Result<Option<Fact>, Failed> {
    let stores: Vec<&str> = STORES
        .into_iter()
        .filter(|store| ecosystem.is_empty() || *store == ecosystem)
        .collect();
    let answers = futures_util::future::join_all(
        stores
            .iter()
            .map(|store| asked(net, store, package, version)),
    )
    .await;
    let mut holes: Vec<(&str, Hole)> = Vec::new();
    for (store, answer) in stores.iter().zip(answers) {
        for hole in answer? {
            // One hole is often listed by two keepers under one CVE.
            let twice = holes.iter().any(|(at, kept)| {
                at == store
                    && (kept.aliases.iter().any(|a| hole.aliases.contains(a))
                        || kept.aliases.contains(&hole.id))
            });
            if !twice {
                holes.push((store, hole));
            }
        }
    }
    // Nothing found says nothing: the name may be no package at all.
    let Some(&(first, _)) = holes.first() else {
        return Ok(None);
    };
    holes.sort_by_key(|(_, hole)| rank(&hole.database_specific.severity));
    let several = holes.iter().any(|(store, _)| *store != first);
    let closes = tongue.pick("fixed in", "naprawione w", "behoben in");
    let also = safe(&holes, package, version)
        .filter(|_| !several)
        .map_or_else(String::new, |to| {
            let all = tongue.pick("all of them", "wszystkie", "alle");
            format!("{all} {closes} {to}")
        });
    let rows = holes
        .iter()
        .take(MAX_ROWS)
        .map(|(store, hole)| {
            let cve = hole.aliases.iter().find(|a| a.starts_with("CVE-"));
            let mut name = clip(cve.unwrap_or(&hole.id), 40);
            if several {
                name = format!("{store} {name}");
            }
            let mut line = clip(&plain(&hole.summary.replace('`', "")), MAX_LINE);
            if let Some(to) = fixed(hole, package, version) {
                line = format!("{line} ({closes} {})", clip(to, 40));
            }
            (name, line.trim().to_owned())
        })
        .collect();
    let page = net::url(
        &format!("{SITE}/list"),
        &[
            ("q", package),
            ("ecosystem", if several { "" } else { first }),
        ],
    )?;
    let mut from = vec![Credit::new("OSV", page.as_str())];
    if holes.iter().any(|(_, hole)| hole.id.starts_with("GHSA-")) {
        from.push(Credit::new(
            "GitHub Advisory Database, CC BY 4.0",
            "https://github.com/advisories",
        ));
    }
    Ok(Some(Fact {
        name: format!("{package} {version}"),
        is: count(holes.len(), tongue),
        also,
        rows,
        url: page.into(),
        from,
        ..Fact::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_called_safe_only_when_no_listed_hole_is_in_it() {
        let hole = |ranges: &str| -> (&'static str, Hole) {
            let json =
                format!(r#"{{"affected":[{{"package":{{"name":"p"}},"ranges":{ranges}}}]}}"#);
            ("npm", serde_json::from_str(&json).unwrap())
        };
        let lines = r#"[{"events":[{"introduced":"4.0"},{"fixed":"4.2"}]},
            {"events":[{"introduced":"5.0"},{"fixed":"5.4"}]}]"#;
        let later = r#"[{"events":[{"introduced":"0"},{"fixed":"5.1"}]}]"#;
        let open = r#"[{"events":[{"introduced":"0"}]}]"#;
        let both = [hole(lines), hole(later)];
        assert_eq!(safe(&both, "p", "4.0.0").as_deref(), Some("5.4"));
        assert_eq!(safe(&[hole(lines), hole(open)], "p", "4.0.0"), None);
    }
}
