use std::collections::BTreeSet;

use zephium_agentic::{
    compute_semantic_diff, SemanticActivation, SemanticCompleteness, SemanticDiffBudget,
    SemanticDiffOutcome, SemanticNode, SemanticObservation, SemanticObservationAcknowledgement,
    SemanticOperationClass, SemanticReferenceId, SemanticRole, SemanticSensitivity, SemanticState,
};
use zephium_control::{
    catalog::{
        browser::{
            BrowserCondition, BrowserLink, BrowserNode, BrowserReadResult, BrowserRefState,
            BrowserSnapshotResult, BrowserTable,
        },
        types::{ElementRef, Id, True},
    },
    wire::Error,
};

const SNAPSHOT_NODES: usize = 150;
const SNAPSHOT_BYTES: usize = 12 * 1024;
const TEXT_BYTES: usize = 16 * 1024;
const MAX_LINKS: usize = 24;
const MAX_TABLES: usize = 4;
const MAX_TABLE_ROWS: usize = 30;
const MAX_TABLE_COLUMNS: usize = 16;

pub(super) struct Observation {
    pub id: Id,
    pub tree: SemanticObservation,
    view: BrowserSnapshotResult,
}

impl Observation {
    pub fn new(
        id: Id,
        document: Id,
        tree: SemanticObservation,
        edits: bool,
    ) -> Result<Self, Error> {
        let view = project_snapshot(&tree, id.clone(), document, edits)?;
        Ok(Self { id, tree, view })
    }

    pub fn reference(&self, token: &ElementRef) -> Result<SemanticReferenceId, Error> {
        if self
            .view
            .nodes
            .iter()
            .any(|n| n.reference.as_str() == token.as_str())
        {
            reference(token).ok_or(Error::Conflict)
        } else {
            Err(Error::Conflict)
        }
    }

    pub fn snapshot(&self, basis: Option<&Self>) -> BrowserSnapshotResult {
        let mut view = self.view.clone();
        let Some(old) = basis.filter(|o| !o.view.truncated && !view.truncated) else {
            return view;
        };
        let Some(ack) = SemanticObservationAcknowledgement::exact_scope(&old.tree) else {
            return view;
        };
        let SemanticDiffOutcome::Diff(diff) =
            compute_semantic_diff(&old.tree, &ack, &self.tree, SemanticDiffBudget::ACTION)
        else {
            return view;
        };
        let changed: BTreeSet<_> = diff
            .entries()
            .iter()
            .filter_map(|entry| entry.current_reference().map(SemanticReferenceId::get))
            .collect();
        let removed = diff
            .entries()
            .iter()
            .filter(|entry| entry.current_reference().is_none())
            .filter_map(|entry| entry.previous_reference())
            .map(|r| r.model_token().replacen("@a", "@e", 1))
            .filter_map(|r| ElementRef::try_from(r).ok())
            .collect();
        view.nodes.retain(|node| {
            reference(&node.reference).is_some_and(|id| changed.contains(&id.get()))
        });
        view.removed = removed;
        view.basis = Some(old.id.clone());
        view
    }
}

fn reference(token: &ElementRef) -> Option<SemanticReferenceId> {
    SemanticReferenceId::new(token.as_str().strip_prefix("@e")?.parse().ok()?)
}

fn token(id: SemanticReferenceId) -> Result<ElementRef, Error> {
    ElementRef::try_from(format!("@e{}", id.get())).map_err(|_| Error::Unavailable)
}

fn project_snapshot(
    observation: &SemanticObservation,
    revision: Id,
    document: Id,
    edits: bool,
) -> Result<BrowserSnapshotResult, Error> {
    let source = observation.frames().first().ok_or(Error::Unavailable)?;
    let mut bytes = 0;
    let mut nodes = Vec::new();
    for item in source.nodes().iter().take(SNAPSHOT_NODES) {
        let states = [
            (SemanticState::Checked, "checked"),
            (SemanticState::Disabled, "disabled"),
            (SemanticState::Expanded, "expanded"),
            (SemanticState::Focused, "focused"),
            (SemanticState::Invalid, "invalid"),
            (SemanticState::Required, "required"),
            (SemanticState::Selected, "selected"),
        ];
        let row = BrowserNode {
            reference: token(item.reference())?,
            parent: item
                .parent()
                .and_then(|i| source.nodes().get(usize::from(i)))
                .map(|n| token(n.reference()))
                .transpose()?,
            role: item.role().label().to_owned(),
            name: public_name(item).map(str::to_owned),
            text: public_text(item).map(str::to_owned),
            states: states
                .into_iter()
                .filter(|(state, _)| item.states().contains(*state))
                .map(|(_, label)| label.to_owned())
                .collect(),
            actions: actions(item, edits),
        };
        bytes += serde_json::to_vec(&row)
            .map_err(|_| Error::Unavailable)?
            .len()
            + 1;
        if bytes > SNAPSHOT_BYTES {
            break;
        }
        nodes.push(row);
    }
    let omitted = source.nodes().len().saturating_sub(nodes.len()) as u32;
    Ok(BrowserSnapshotResult {
        document,
        revision,
        basis: None,
        nodes,
        removed: Vec::new(),
        omitted,
        truncated: omitted != 0 || source.completeness() != SemanticCompleteness::Complete,
        untrusted: True,
    })
}

fn actions(node: &SemanticNode, edits: bool) -> Vec<String> {
    if node.sensitivity() != SemanticSensitivity::Public
        || node.states().contains(SemanticState::Disabled)
    {
        return Vec::new();
    }
    let operations = node.operations();
    let candidates = [
        (
            node.activation() == Some(SemanticActivation::Disclosure),
            SemanticOperationClass::Click,
            "click",
        ),
        (edits, SemanticOperationClass::Fill, "fill"),
        (edits, SemanticOperationClass::Select, "select"),
        (
            edits && checkable(node),
            SemanticOperationClass::Click,
            "check",
        ),
        (true, SemanticOperationClass::Press, "press_escape"),
        (true, SemanticOperationClass::Scroll, "scroll"),
    ];
    candidates
        .into_iter()
        .filter(|(admitted, operation, _)| *admitted && operations.contains(*operation))
        .map(|(_, _, label)| label.to_owned())
        .collect()
}

pub(super) fn project_read(
    observation: &SemanticObservation,
    document: Id,
) -> Result<BrowserReadResult, Error> {
    let source = observation.frames().first().ok_or(Error::Unavailable)?;
    let nodes = source.nodes();
    let mut result = BrowserReadResult {
        document,
        text: String::new(),
        links: Vec::new(),
        tables: Vec::new(),
        truncated: source.completeness() != SemanticCompleteness::Complete,
        untrusted: True,
    };
    for (index, node) in nodes.iter().enumerate() {
        if let Some(text) = public_text(node).or_else(|| {
            matches!(
                node.role(),
                SemanticRole::Heading | SemanticRole::Link | SemanticRole::Status
            )
            .then(|| public_name(node))
            .flatten()
        }) {
            if result.text.len() + text.len() < TEXT_BYTES {
                result.text.push_str(text);
                result.text.push('\n');
            } else {
                result.truncated = true;
            }
        }
        if let Some(link) = node.link_destination().filter(|link| {
            node.sensitivity() == SemanticSensitivity::Public && link.is_public_disclosure_safe()
        }) {
            if result.links.len() < MAX_LINKS {
                result.links.push(BrowserLink {
                    text: public_name(node).unwrap_or_default().into(),
                    url: link.as_url().to_string(),
                });
            } else {
                result.truncated = true;
            }
        }
        if node.role() == SemanticRole::Table {
            if result.tables.len() == MAX_TABLES {
                result.truncated = true;
            } else {
                let (table, truncated) = project_table(nodes, index);
                result.truncated |= truncated;
                result.tables.push(table);
            }
        }
    }
    Ok(result)
}

fn project_table(nodes: &[SemanticNode], index: usize) -> (BrowserTable, bool) {
    let root = &nodes[index];
    let mut table = BrowserTable {
        headers: Vec::new(),
        rows: Vec::new(),
    };
    let mut truncated = false;
    let mut bytes = 0;
    for (index, row) in nodes
        .iter()
        .enumerate()
        .skip(index + 1)
        .take_while(|(_, row)| row.depth() > root.depth())
        .filter(|(_, row)| row.role() == SemanticRole::Row)
    {
        if table.rows.len() >= MAX_TABLE_ROWS {
            truncated = true;
            break;
        }
        let mut cells = Vec::new();
        let mut header_row = true;
        for cell in nodes
            .iter()
            .skip(index + 1)
            .take_while(|cell| cell.depth() > row.depth())
            .filter(|cell| matches!(cell.role(), SemanticRole::Cell | SemanticRole::CellHeader))
        {
            if cells.len() >= MAX_TABLE_COLUMNS {
                truncated = true;
                break;
            }
            header_row &= cell.role() == SemanticRole::CellHeader;
            let value = public_text(cell)
                .or_else(|| public_name(cell))
                .unwrap_or_default();
            if bytes + value.len() > TEXT_BYTES / MAX_TABLES {
                truncated = true;
                break;
            }
            bytes += value.len();
            cells.push(value.to_owned());
        }
        if header_row && table.headers.is_empty() {
            table.headers = cells;
        } else {
            table.rows.push(cells);
        }
    }
    (table, truncated)
}

pub(super) fn condition_matches(
    condition: &BrowserCondition,
    target_url: &str,
    tree: &SemanticObservation,
    previous_ref: Option<(&SemanticObservation, SemanticReferenceId)>,
) -> bool {
    let nodes = tree.frames().iter().flat_map(|frame| frame.nodes());
    match condition {
        BrowserCondition::Text { text } => nodes.into_iter().any(|node| {
            [public_name(node), public_text(node)]
                .into_iter()
                .flatten()
                .any(|value| value.contains(text.as_str()))
        }),
        BrowserCondition::Url { url } => {
            zephium_agentic::ContextNavigationTarget::parse(url.as_str())
                .is_ok_and(|url| url.as_url().as_str() == target_url)
        }
        BrowserCondition::RefState { state, .. } => {
            let Some((prior, reference)) = previous_ref else {
                return false;
            };
            tree.corresponding_node(prior, reference)
                .is_some_and(|node| match state {
                    BrowserRefState::Visible => node.geometry().is_some(),
                    BrowserRefState::Enabled => !node.states().contains(SemanticState::Disabled),
                    BrowserRefState::Checked => {
                        checkable(node) && node.states().contains(SemanticState::Checked)
                    }
                    BrowserRefState::Unchecked => {
                        checkable(node) && !node.states().contains(SemanticState::Checked)
                    }
                })
        }
    }
}

fn checkable(node: &SemanticNode) -> bool {
    matches!(node.role(), SemanticRole::Checkbox | SemanticRole::Radio)
}

fn public_name(node: &SemanticNode) -> Option<&str> {
    (node.sensitivity() == SemanticSensitivity::Public)
        .then(|| node.name().map(|name| name.as_str()))
        .flatten()
}

fn public_text(node: &SemanticNode) -> Option<&str> {
    (node.sensitivity() == SemanticSensitivity::Public)
        .then(|| node.text().map(|text| text.as_str()))
        .flatten()
}
