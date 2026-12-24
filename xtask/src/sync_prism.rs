//! `cargo xtask sync-prism <tag>`: prepares a rebase of the vendored Prism
//! fork onto an upstream release. It fetches the tag into a temporary
//! directory, compares it with `vendor/prism`, and reports which upstream
//! files changed and which of them carry Zephium patch sets (from
//! `FORK.toml`) that must be re-applied by hand. It never writes to
//! `vendor/`: the rebase itself follows `vendor/prism/SYNC.md` and needs
//! human review.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const UPSTREAM: &str = "https://github.com/FortoGraphy/prism-download-manager";
/// Files of the fork that upstream does not have.
const ZEPHIUM_ONLY: &[&str] = &[
    "FORK.toml",
    "UPSTREAM.md",
    "ZEPHIUM_PATCHES.md",
    "SYNC.md",
    "THIRD_PARTY.upstream.md",
];

/// A release tag: `v1.4.2`, `1.4.2`, `v1.5.0-rc.1`.
pub(crate) fn valid_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && !tag.starts_with('-')
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// The paths every `[[patch_sets]]` of the manifest names.
pub(crate) fn patched_paths(fork_toml: &str) -> Result<BTreeSet<String>, String> {
    let doc: toml::Table = fork_toml.parse().map_err(|e| format!("FORK.toml: {e}"))?;
    let mut out = BTreeSet::new();
    for set in doc
        .get("patch_sets")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
    {
        for path in set
            .get("paths")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
        {
            out.insert(path.replace('\\', "/"));
        }
    }
    Ok(out)
}

fn files(root: &Path) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || name == "target" {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(rel) = path.strip_prefix(root) {
                out.insert(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    Ok(out)
}

/// How the fork's files stand against an upstream release.
pub(crate) struct Drift {
    /// In both, with different bytes.
    pub(crate) changed: Vec<String>,
    /// Only upstream.
    pub(crate) added: Vec<String>,
    /// Only in the fork, and not one of Zephium's own files.
    pub(crate) removed: Vec<String>,
}

/// Upstream files of `theirs` that differ from, are missing from, or are no
/// longer in `ours`.
pub(crate) fn compare(ours: &Path, theirs: &Path) -> Result<Drift, String> {
    let (mine, upstream) = (files(ours)?, files(theirs)?);
    let mut changed = Vec::new();
    let mut added = Vec::new();
    for path in &upstream {
        if mine.contains(path) {
            if fs::read(ours.join(path)).ok() != fs::read(theirs.join(path)).ok() {
                changed.push(path.clone());
            }
        } else {
            added.push(path.clone());
        }
    }
    let removed = mine
        .iter()
        .filter(|p| !upstream.contains(*p) && !ZEPHIUM_ONLY.contains(&p.as_str()))
        .cloned()
        .collect();
    Ok(Drift {
        changed,
        added,
        removed,
    })
}

pub(crate) fn run(arguments: &[String]) -> Result<(), String> {
    let [tag] = arguments else {
        return Err("usage: cargo xtask sync-prism <tag>".into());
    };
    if !valid_tag(tag) {
        return Err(format!("not a release tag: {tag}"));
    }
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let fork = repository.join("vendor/prism");
    let manifest = fs::read_to_string(fork.join("FORK.toml")).map_err(|e| e.to_string())?;
    let patched = patched_paths(&manifest)?;
    let work = tempfile::tempdir().map_err(|e| e.to_string())?;
    let checkout: PathBuf = work.path().join("upstream");
    let status = Command::new("git")
        .args([
            "clone", "--quiet", "--depth", "1", "--branch", tag, "--", UPSTREAM,
        ])
        .arg(&checkout)
        .status()
        .map_err(|e| format!("git: {e}"))?;
    if !status.success() {
        return Err(format!("git could not fetch {tag} from upstream"));
    }
    let commit = Command::new("git")
        .arg("-C")
        .arg(&checkout)
        .args(["rev-parse", "HEAD"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let Drift {
        changed,
        added,
        removed,
    } = compare(&fork, &checkout)?;
    println!("upstream {tag} at {commit}");
    println!(
        "{} changed, {} added, {} removed upstream files",
        changed.len(),
        added.len(),
        removed.len()
    );
    let print = |label: &str, list: &[String]| {
        for path in list {
            let mark = if patched.contains(path) {
                "  [Zephium patch: re-apply]"
            } else {
                ""
            };
            println!("  {label} {path}{mark}");
        }
    };
    print("M", &changed);
    print("A", &added);
    print("D", &removed);
    println!("next: follow vendor/prism/SYNC.md (vendor/ was not changed)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_release_tags_reach_git() {
        for ok in ["v1.4.2", "1.4.2", "v1.5.0-rc.1"] {
            assert!(valid_tag(ok), "{ok}");
        }
        for bad in [
            "",
            "--upload-pack=x",
            "v1;rm",
            "a/b",
            "v 1",
            &"1".repeat(65),
        ] {
            assert!(!valid_tag(bad), "{bad}");
        }
    }

    #[test]
    fn the_fork_manifest_names_its_patched_files() {
        let manifest = include_str!("../../vendor/prism/FORK.toml");
        let patched = patched_paths(manifest).unwrap();
        assert!(patched.contains("prism-video/src/probe.rs"));
        assert!(patched.contains("prism-video/src/model.rs"));
    }

    #[test]
    fn a_comparison_names_changed_added_and_removed_files() {
        let (ours, theirs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(ours.path().join("same.rs"), "a").unwrap();
        fs::write(theirs.path().join("same.rs"), "a").unwrap();
        fs::write(ours.path().join("edit.rs"), "a").unwrap();
        fs::write(theirs.path().join("edit.rs"), "b").unwrap();
        fs::write(theirs.path().join("new.rs"), "n").unwrap();
        fs::write(ours.path().join("gone.rs"), "g").unwrap();
        fs::write(ours.path().join("FORK.toml"), "").unwrap();
        let Drift {
            changed,
            added,
            removed,
        } = compare(ours.path(), theirs.path()).unwrap();
        assert_eq!(changed, ["edit.rs"]);
        assert_eq!(added, ["new.rs"]);
        assert_eq!(removed, ["gone.rs"]);
    }
}
