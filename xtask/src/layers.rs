//! Check direct declarations, including inactive features and other targets.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    // Cargo gives the actual package name here, even for renamed imports.
    name: String,
    kind: Option<String>,
}

fn workspace() -> Result<Vec<Package>, String> {
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let metadata: Metadata = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    Ok(metadata.packages)
}

type Layers = BTreeMap<String, (u8, String)>;

fn violation(layers: &Layers, from: &str, to: &str, kind: &str) -> Option<&'static str> {
    let (rank, allowed) = layers.get(from)?;
    let name = to.replace('_', "-");
    if ["gpui-kit", "gpui-base", "gpui-component"]
        .iter()
        .any(|kit| name == *kit || name.starts_with(&format!("{kit}-")))
    {
        return (from != "zephium-ui")
            .then_some("wrap the component in zephium-ui and use its public controls");
    }
    if name == "gpui" || name.starts_with("gpui-") {
        return (!matches!(
            from,
            "zephium-ui"
                | "zephium-canvas"
                | "zephium-page-surface"
                | "zephium-shell"
                | "zephium-native"
        ))
        .then_some("keep GPUI in the shell or its view crates and pass plain values here");
    }
    let (other, _) = layers.get(to)?;
    if other > rank {
        return Some(
            "this points up a layer. Move the shared types down or let the host call both crates",
        );
    }
    if other == rank {
        return Some(
            "these crates are peers. Connect them in their owner or move shared types down",
        );
    }
    let short = to.strip_prefix("zephium-").unwrap_or(to);
    if allowed
        .split_whitespace()
        .any(|edge| edge == short || (kind == "dev" && edge.strip_prefix("dev:") == Some(short)))
    {
        return None;
    }
    Some(match from {
        "zephium-shell" | "zephium-native" => {
            "put the operation in zephium-host and use its contract"
        }
        "zephium-ui" => "pass plain view data from the shell",
        "zephium-store" => "keep storage in the store and move caller policy to the host",
        _ => "this dependency is outside the crate's role. Connect the two through their owner",
    })
}

fn check_graph(
    packages: &[Package],
    layers: &Layers,
    exceptions: &str,
    previous: &str,
) -> Result<(), String> {
    let mut errors = Vec::new();
    let mut remaining = BTreeMap::new();
    for line in exceptions.lines() {
        let Some((edge, step)) = line.rsplit_once(' ') else {
            return Err(format!("missing removal move for {line}"));
        };
        if !previous.lines().any(|old| old == line) || remaining.insert(edge, step).is_some() {
            errors.push(format!(
                "remove new or duplicate exception {line}. Only deletions are allowed"
            ));
        }
    }
    let mut edges = BTreeSet::new();
    for package in packages {
        if !layers.contains_key(&package.name) {
            errors.push(format!(
                "add {} and its allowed dependencies to xtask/layers.toml",
                package.name
            ));
        }
        for dep in &package.dependencies {
            let kind = dep.kind.as_deref().unwrap_or("normal");
            edges.insert((kind, package.name.as_str(), dep.name.as_str()));
        }
    }
    for name in layers.keys() {
        if !packages.iter().any(|p| p.name == *name) {
            errors.push(format!(
                "remove {name} from xtask/layers.toml. It left the workspace"
            ));
        }
    }
    for (kind, from, to) in edges {
        let edge = format!("{kind} {from} {to}");
        if kind == "dev" && (layers.contains_key(to) || to.starts_with("gpui")) {
            println!("dev: {from} -> {to}");
        }
        if let Some(reason) = violation(layers, from, to, kind)
            && remaining.remove(edge.as_str()).is_none()
        {
            errors.push(format!("{kind} dependency {from} -> {to}: {reason}"));
        }
    }
    for (edge, step) in remaining {
        errors.push(format!(
            "remove the obsolete move {step} exception for {edge} from xtask/layer-exceptions.txt"
        ));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

pub fn check() -> Result<(), String> {
    let layers: Layers =
        toml::from_str(include_str!("../layers.toml")).map_err(|e| e.to_string())?;
    let exceptions = include_str!("../layer-exceptions.txt");
    let packages = workspace()?;
    // A pull request checkout is a merge commit. Its first parent is the
    // target branch. Locally compare uncommitted changes with HEAD.
    let base = if std::env::var_os("ZEPHIUM_LAYER_PARENT").is_some() {
        "HEAD^"
    } else {
        "HEAD"
    };
    let old = Command::new("git")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["show", &format!("{base}:xtask/layer-exceptions.txt")])
        .output()
        .map_err(|e| e.to_string())?;
    let previous = String::from_utf8_lossy(&old.stdout);
    // The first landing has no parent file. Only accept that exact initial list.
    let previous = if old.status.success() {
        &previous
    } else if format!("{:x}", Sha256::digest(exceptions))
        == "a5e224159967db849be231baf45a9db72d48acd68f0dd868a023422745a69caa"
    {
        exceptions
    } else {
        return Err(format!("cannot verify layer exceptions against {base}. Fetch the base revision and remove any new exceptions"));
    };
    check_graph(&packages, &layers, exceptions, previous)?;
    println!(
        "Checked {} crates. {} temporary edges remain.",
        packages.len(),
        exceptions.lines().count()
    );
    Ok(())
}

fn rust_lines(dir: &std::path::Path) -> std::io::Result<i64> {
    use std::io::BufRead;
    let mut total = 0;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() && entry.file_name() != "target" && !path.join("Cargo.toml").exists() {
            total += rust_lines(&path)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            let mut reader = std::io::BufReader::new(std::fs::File::open(path)?);
            while reader.skip_until(b'\n')? != 0 {
                total += 1;
            }
        }
    }
    Ok(total)
}

pub fn sizes() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let baseline: BTreeMap<String, i64> = toml::from_str(include_str!("../sizes.toml"))?;
    let mut packages = workspace()?;
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    writeln!(out, "{:<36} {:>10} {:>9}", "Crate", "Rust lines", "Change")?;
    for package in packages {
        let dir = package
            .manifest_path
            .parent()
            .ok_or("missing crate directory")?;
        let lines = rust_lines(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let base = baseline.get(&package.name).copied().unwrap_or(0);
        writeln!(
            out,
            "{:<36} {:>10} {:+9}",
            package.name,
            lines,
            lines - base
        )?;
    }
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(to: &str, kind: &str, exceptions: &str, previous: &str) -> Result<(), String> {
        let layers: Layers = BTreeMap::from([
            ("low".into(), (0, String::new())),
            ("source".into(), (1, "low peer high dev:fixture".into())),
            ("fixture".into(), (0, String::new())),
            ("peer".into(), (1, String::new())),
            ("high".into(), (2, String::new())),
            ("other".into(), (0, String::new())),
        ]);
        let mut packages: Vec<Package> = layers
            .keys()
            .map(|name| Package {
                name: name.clone(),
                manifest_path: "Cargo.toml".into(),
                dependencies: vec![],
            })
            .collect();
        if to == "unknown" {
            packages.push(Package {
                name: to.into(),
                manifest_path: "Cargo.toml".into(),
                dependencies: vec![],
            });
        }
        let source = packages.iter_mut().find(|p| p.name == "source").unwrap();
        source.dependencies.push(serde_json::from_value(serde_json::json!({
            "name": to, "rename": "alias", "kind": kind, "optional": true, "target": "cfg(windows)"
        })).unwrap());
        check_graph(&packages, &layers, exceptions, previous)
    }

    #[test]
    fn only_listed_downward_edges_pass() {
        assert!(graph("low", "normal", "", "").is_ok());
        assert!(graph("fixture", "dev", "", "").is_ok());
        assert!(graph("fixture", "normal", "", "").is_err());
        for (to, reason) in [
            ("peer", "peers"),
            ("high", "points up"),
            ("other", "outside"),
            ("unknown", "layers.toml"),
            ("gpui-fast-platform", "GPUI"),
            ("gpui-component", "zephium-ui"),
        ] {
            assert!(graph(to, "build", "", "").unwrap_err().contains(reason));
        }
    }

    #[test]
    fn only_ui_may_import_the_kit_even_in_view_tests() {
        let layers = Layers::from([
            ("zephium-ui".into(), (7, String::new())),
            ("zephium-shell".into(), (8, String::new())),
        ]);
        assert!(violation(&layers, "zephium-shell", "gpui-fast", "normal").is_none());
        for kit in ["gpui-component", "gpui-base", "gpui-kit-assets"] {
            assert!(violation(&layers, "zephium-shell", kit, "dev").is_some());
            assert!(violation(&layers, "zephium-ui", kit, "normal").is_none());
        }
    }

    #[test]
    fn exceptions_cannot_be_added_reused_or_kept_after_removal() {
        let old = "normal source peer 4";
        assert!(graph("peer", "normal", old, old).is_ok());
        assert!(graph("peer", "normal", old, "normal source high 4").is_err());
        assert!(graph("low", "normal", old, old)
            .unwrap_err()
            .contains("obsolete"));
        for kind in ["dev", "build"] {
            assert!(graph("peer", kind, old, old).unwrap_err().contains("peers"));
        }
    }
}
