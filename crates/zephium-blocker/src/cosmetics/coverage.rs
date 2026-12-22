//! Changes in the bundled list language require an explicit coverage review.
use super::*;
use std::io::Read;

#[test]
fn seed_coverage() {
    use crate::scriptlets::{classify, Kind};
    let mut counts = BTreeMap::<String, usize>::new();
    let mut sites = BTreeMap::new();
    let mut hosts = BTreeMap::<String, Vec<&str>>::new();
    for row in include_str!("../../../../scripts/blocker-lab/sites.txt").lines() {
        let (name, url) = row.split_once(' ').unwrap();
        let host = url::Url::parse(url).unwrap();
        let host = host.host_str().unwrap();
        sites.insert(name, BTreeMap::<String, usize>::new());
        let mut key = host;
        loop {
            hosts.entry(key.to_string()).or_default().push(name);
            if let Some(suffix) = psl::suffix_str(key)
                && let Some(prefix) = key.strip_suffix(suffix).and_then(|s| s.strip_suffix('.'))
            {
                hosts.entry(format!("{prefix}.*")).or_default().push(name);
            }
            let Some((_, parent)) = key.split_once('.') else {
                break;
            };
            key = parent;
        }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/blocker-seed/v1");
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "gz") {
            continue;
        }
        let mut source = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap())
            .read_to_string(&mut source)
            .unwrap();
        for line in source
            .lines()
            .map(str::trim)
            .filter(|s| !s.starts_with(['!', '[']))
        {
            if !crate::compiler::looks_like_cosmetic_rule(line) {
                continue;
            }
            let Some((domains, tail)) = line.split_once('#') else {
                continue;
            };
            let Some((_, body)) = tail.split_once('#') else {
                continue;
            };
            let status = match classify(line) {
                Kind::None => {
                    if parse_rule(line).is_ok() {
                        continue;
                    }
                    let operator = if body.starts_with('^') {
                        "html"
                    } else {
                        [
                            "style",
                            "remove",
                            "remove-attr",
                            "remove-class",
                            "has-text",
                            "upward",
                            "others",
                            "matches-css",
                            "matches-css-before",
                            "matches-css-after",
                            "matches-attr",
                            "matches-path",
                            "xpath",
                            "watch-attr",
                            "shadow",
                            "-abp-properties",
                            "has",
                        ]
                        .into_iter()
                        .find(|op| body.contains(&format!(":{op}(")))
                        .unwrap_or("selector/scope")
                    };
                    *counts
                        .entry(format!("unsupported cosmetic {operator}"))
                        .or_default() += 1;
                    continue;
                }
                Kind::Unsupported => "unsupported",
                Kind::Rule { unknown: true, .. } => "unknown",
                Kind::Rule {
                    substituted: true, ..
                } => "substituted",
                Kind::Rule { .. } => "admitted",
            };
            let name = body
                .strip_prefix("+js(")
                .unwrap_or("")
                .split([',', ')'])
                .next()
                .unwrap()
                .trim();
            let key = format!("{status} {name}");
            *counts.entry(key.clone()).or_default() += 1;
            let mut matching = BTreeSet::new();
            for domain in domains.split(',') {
                if let Some(names) = hosts.get(domain) {
                    matching.extend(names.iter().copied());
                }
            }
            for domain in domains.split(',').filter_map(|s| s.strip_prefix('~')) {
                if let Some(names) = hosts.get(domain) {
                    for name in names {
                        matching.remove(name);
                    }
                }
            }
            for site in matching {
                *sites.get_mut(site).unwrap().entry(key.clone()).or_default() += 1;
            }
        }
    }
    let mut report = String::new();
    for (name, count) in counts {
        report += &format!("{count} {name}\n")
    }
    for (name, entries) in sites {
        report += &format!("{name} {}", serde_json::to_string(&entries).unwrap());
        report.push('\n');
    }
    assert_eq!(
        report,
        include_str!("coverage.txt"),
        "Review changes against the seed before updating coverage.txt.\n{report}"
    );
}
