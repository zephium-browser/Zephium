//! Inspect GPUI Fast's flat tree. Only roles and frame-local IDs leave memory.
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Deserialize)]
struct Tree {
    root: String,
    nodes: HashMap<String, Node>,
}

#[derive(Deserialize)]
struct Node {
    aria: Aria,
    #[serde(default)]
    children: Vec<String>,
}

#[derive(Deserialize)]
struct Aria {
    role: String,
    label: Option<String>,
    value: Option<String>,
    selected: Option<bool>,
}

#[derive(Default)]
struct Audit<'a> {
    seen: HashSet<&'a str>,
    problems: Vec<String>,
}

struct Info {
    name: String,
    selected_tab: bool,
    // AccessKit buttons can inherit text through generic containers.
    descendant_label: String,
}

impl Tree {
    fn visit<'a>(&'a self, id: &'a str, depth: usize, audit: &mut Audit<'a>) -> Option<Info> {
        if depth > 128
            || !(1..=8).contains(&id.len())
            || !audit.seen.insert(id)
            || !id.bytes().all(|b| b.is_ascii_lowercase())
        {
            return None;
        }
        let node = self.nodes.get(id)?;
        let aria = &node.aria;
        let role = aria.role.as_str();
        let mut selected_tab = role == "Tab" && aria.selected == Some(true);
        let mut names = HashMap::new();
        let mut labels = Vec::new();
        for child in &node.children {
            let info = self.visit(child, depth + 1, audit)?;
            selected_tab |= info.selected_tab;
            if !info.name.is_empty()
                && let Some(previous) = names.insert(info.name, child)
            {
                let role_of = |n: &str| self.nodes.get(n).map_or("?", |n| n.aria.role.as_str());
                audit.problems.push(format!(
                    "Duplicate name on {} {previous} and {} {child} under {role} {id}",
                    role_of(previous),
                    role_of(child)
                ));
            }
            if !info.descendant_label.is_empty() {
                labels.push(info.descendant_label);
            }
        }
        if role == "TabList" {
            if !selected_tab {
                audit
                    .problems
                    .push(format!("No selected tab in {role} {id}"));
            }
            selected_tab = false;
        }
        let name = match (aria.label.as_deref(), role) {
            (Some(label), _) => label.trim().to_owned(),
            (None, "Label") => aria.value.as_deref().unwrap_or_default().trim().to_owned(),
            (
                None,
                "Button" | "DefaultButton" | "CheckBox" | "RadioButton" | "Link" | "MenuItem"
                | "MenuItemCheckBox" | "MenuItemRadio",
            ) => labels.join(" "),
            _ => String::new(),
        };
        if name.is_empty()
            && (matches!(
                role,
                "Button"
                    | "DefaultButton"
                    | "RadioButton"
                    | "CheckBox"
                    | "Switch"
                    | "Toggle"
                    | "ToggleButton"
                    | "Tab"
                    | "TextField"
                    | "EditableComboBox"
                    | "SpinButton"
            ) || role.ends_with("Input") && role.bytes().all(|b| b.is_ascii_alphabetic()))
        {
            audit.problems.push(format!("Unnamed {role} {id}"));
        }
        let descendant_label = match role {
            "Label" | "Image" => name.clone(),
            "GenericContainer" => labels.join(" "),
            _ => String::new(),
        };
        Some(Info {
            name,
            selected_tab,
            descendant_label,
        })
    }
}

fn read_tree(json: &str) -> Option<Tree> {
    if json.len() > 8 * 1024 * 1024 {
        return None;
    }
    serde_json::from_str(json).ok()
}

#[cfg(windows)]
pub(super) fn list_ends_with(json: &str, list: &str, words: &str) -> bool {
    let Some(tree) = read_tree(json) else {
        return false;
    };
    tree.nodes.values().any(|node| {
        node.aria.role == "List"
            && node.aria.label.as_deref() == Some(list)
            && node
                .children
                .last()
                .and_then(|id| tree.nodes.get(id))
                .is_some_and(|last| {
                    last.aria.role == "ListItem" && last.aria.label.as_deref() == Some(words)
                })
    })
}

fn problems(json: &str) -> Option<Vec<String>> {
    let tree = read_tree(json)?;
    let mut audit = Audit::default();
    tree.visit(&tree.root, 0, &mut audit)?;
    Some(audit.problems)
}

pub(super) fn record(picture: &Path, json: Option<&str>) {
    if std::env::var_os("ZEPHIUM_A11Y_DUMP").is_some() {
        let _ = std::fs::write(picture.with_extension("tree.json"), json.unwrap_or("none"));
    }
    if let Some(issues) = json.and_then(problems) {
        let _ = std::fs::write(picture.with_extension("a11y"), issues.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_names_among_siblings_and_selection_within_each_list() {
        let json = r#"{"root":"a","nodes":{
            "a":{"aria":{"role":"Window"},"children":["b","c","d","e","f","g","h"]},
            "b":{"aria":{"role":"Button"},"children":["i"]},
            "i":{"aria":{"role":"Label","value":"Private"}},
            "c":{"aria":{"role":"Switch","label":" Private "}},
            "d":{"aria":{"role":"Button","label":"  "}},
            "e":{"aria":{"role":"TextInput","value":"Private"}},
            "f":{"aria":{"role":"CheckBox"}},
            "g":{"aria":{"role":"TabList"},"children":["j"]},
            "j":{"aria":{"role":"Tab","selected":false}},
            "h":{"aria":{"role":"TabList"},"children":["k"]},
            "k":{"aria":{"role":"Tab","label":"Private","selected":true}}
        }}"#;
        assert_eq!(
            problems(json).unwrap(),
            [
                "Duplicate name on Button b and Switch c under Window a",
                "Unnamed Button d",
                "Unnamed TextInput e",
                "Unnamed CheckBox f",
                "Unnamed Tab j",
                "No selected tab in TabList g",
            ]
        );
    }

    #[test]
    fn broken_tree_is_not_a_clean_audit() {
        assert!(problems(
            r#"{"root":"a","nodes":{"a":{"aria":{"role":"Window"},"children":["a"]}}}"#
        )
        .is_none());
        assert!(problems("{}").is_none());
    }
}
