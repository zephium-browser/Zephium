//! What is the person's own may reach a second model only where both belong to
//! one house. That is settled in one place and looked at in one place.

use std::path::{Path, PathBuf};

/// Where both models are found.
const SETTLES: &str = "crates/zephium-host/src/cards/runs/model.rs";
/// Who of them goes on.
const ASKS: &str = "crates/zephium-product/src/workspace/run/flow.rs";

pub(crate) fn check(root: &Path) -> Result<(), String> {
    let read = |path: &Path| std::fs::read_to_string(path).map_err(|e| e.to_string());
    require(
        &read(&root.join(SETTLES))?,
        "lead.same_house=is_known&&house==its;",
    )?;
    require(
        &read(&root.join(ASKS))?,
        "letmay=!self.let_down&&(!self.private()||lead.same_house);",
    )?;
    for folder in ["crates/zephium-product/src", "crates/zephium-host/src"] {
        for path in sources(&root.join(folder))? {
            let inside = path.strip_prefix(root).unwrap_or(&path);
            let is_named = looks_at_it(&read(&path)?);
            let may = [SETTLES, ASKS].iter().any(|one| inside == Path::new(one));
            if is_named && !may {
                return Err(format!(
                    "{}: who sees what is the person's own is settled in {SETTLES} and looked at in {ASKS}",
                    inside.display()
                ));
            }
        }
    }
    Ok(())
}

/// Handing it on with a model, or saying that it isn't so, settles nothing.
fn looks_at_it(source: &str) -> bool {
    let source = compact(source);
    let named = source.matches("same_house").count();
    let harmless = ["same_house:false,", "pubsame_house:bool,"]
        .iter()
        .map(|part| source.matches(part).count());
    let handed: usize = ["m", "lead"]
        .iter()
        .map(|of| {
            let whole = format!("same_house:{of}.same_house,");
            2 * source.matches(&whole).count()
        })
        .sum();
    named > harmless.sum::<usize>() + handed
}

fn sources(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = vec![];
    let all = std::fs::read_dir(folder).map_err(|e| e.to_string())?;
    for entry in all {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if path.is_dir() {
            out.extend(sources(&path)?);
        } else if name.ends_with(".rs") && !name.contains("tests") {
            out.push(path);
        }
    }
    Ok(out)
}

fn require(source: &str, rule: &str) -> Result<(), String> {
    match compact(source).contains(rule) {
        true => Ok(()),
        false => Err(format!("missing: {rule}")),
    }
}

fn compact(source: &str) -> String {
    source.chars().filter(|c| !c.is_whitespace()).collect()
}

#[test]
fn only_one_place_may_look_at_it() {
    assert!(!looks_at_it("LeadModel { page: None, same_house: false, }"));
    assert!(!looks_at_it("same_house: m.same_house,"));
    assert!(looks_at_it("if lead.same_house { send(theirs) }"));
    assert!(looks_at_it("lead.same_house = true;"));
}

#[test]
fn it_holds_here() {
    check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap();
}
