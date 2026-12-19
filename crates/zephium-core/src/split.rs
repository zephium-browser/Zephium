//! Split tree: the content region subdivides into panes, each bound to a tab.
//! Pure geometry; the engine shows one content webview per resulting rect.

use crate::geometry::Rect;
use crate::ids::{ItemId, SpaceId};

/// The most tabs one split group may hold at once.
pub const MAX_SPLIT_PANES: usize = 3;
/// Smallest readable logical pane width in a two-pane split.
pub const MIN_PANE_WIDTH_2: f64 = 240.0;
/// Smallest readable logical pane width in a three-pane split.
pub const MIN_PANE_WIDTH_3: f64 = 180.0;

pub fn min_pane_width(count: usize) -> f64 {
    if count >= 3 {
        MIN_PANE_WIDTH_3
    } else {
        MIN_PANE_WIDTH_2
    }
}

/// One pane of a linear split group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SplitPane {
    pub tab_id: ItemId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitPosition {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitError {
    TooManyPanes,
    DuplicateTab,
    UnknownTab,
    InvalidRatios,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveOutcome {
    Removed,
    /// The last pane left: the caller dissolves the group and keeps this tab.
    Dissolved(ItemId),
    Missing,
}

/// A linear horizontal split group of two or three panes in one Space.
/// Ratios are strictly positive, sum to one, and clamp to minimum widths.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SplitGroup {
    pub id: u64,
    pub space_id: SpaceId,
    pub panes: Vec<SplitPane>,
    pub ratios: Vec<f32>,
    pub focused_pane: usize,
}

impl SplitGroup {
    pub fn new(id: u64, space_id: SpaceId, first: ItemId, second: ItemId) -> Self {
        Self {
            id,
            space_id,
            panes: vec![SplitPane { tab_id: first }, SplitPane { tab_id: second }],
            ratios: vec![0.5, 0.5],
            focused_pane: 0,
        }
    }

    /// Builds the linear model from a horizontal split tree, or `None` when
    /// the tree is not a horizontal group of two or three panes.
    pub fn from_pane(
        tree: &Pane,
        id: u64,
        space_id: SpaceId,
        focused_tab: Option<ItemId>,
    ) -> Option<Self> {
        let weights = row_weights(tree)?;
        if !(2..=MAX_SPLIT_PANES).contains(&weights.len()) {
            return None;
        }
        let total: f64 = weights.iter().map(|(_, weight)| *weight).sum();
        if total <= 0.0 || !total.is_finite() {
            return None;
        }
        let panes: Vec<SplitPane> = weights
            .iter()
            .map(|(tab, _)| SplitPane { tab_id: *tab })
            .collect();
        let ratios: Vec<f32> = weights
            .iter()
            .map(|(_, weight)| (*weight / total) as f32)
            .collect();
        let focused_pane = focused_tab
            .and_then(|tab| panes.iter().position(|pane| pane.tab_id == tab))
            .unwrap_or(0);
        let group = Self {
            id,
            space_id,
            panes,
            ratios,
            focused_pane,
        };
        group.validate().then_some(group)
    }

    pub fn to_pane(&self) -> Pane {
        let panes: Vec<(ItemId, f64)> = self
            .panes
            .iter()
            .zip(&self.ratios)
            .map(|(pane, ratio)| (pane.tab_id, f64::from(*ratio)))
            .collect();
        rebuild_row(&panes)
    }

    pub fn validate(&self) -> bool {
        let count = self.panes.len();
        if !(2..=MAX_SPLIT_PANES).contains(&count) || self.ratios.len() != count {
            return false;
        }
        if self.focused_pane >= count {
            return false;
        }
        let mut unique = std::collections::HashSet::with_capacity(count);
        if !self.panes.iter().all(|pane| unique.insert(pane.tab_id)) {
            return false;
        }
        if !self
            .ratios
            .iter()
            .all(|ratio| ratio.is_finite() && *ratio > 0.0)
        {
            return false;
        }
        let sum: f32 = self.ratios.iter().sum();
        (sum - 1.0).abs() <= 1e-3
    }

    pub fn tabs(&self) -> Vec<ItemId> {
        self.panes.iter().map(|pane| pane.tab_id).collect()
    }

    pub fn contains(&self, tab: ItemId) -> bool {
        self.panes.iter().any(|pane| pane.tab_id == tab)
    }

    pub fn pane_index(&self, tab: ItemId) -> Option<usize> {
        self.panes.iter().position(|pane| pane.tab_id == tab)
    }

    /// Adds `dragged_tab` at the absolute Left, Center or Right slot of the
    /// resulting group, balancing the ratios. A full group rejects the tab.
    pub fn split_tab_with(
        &mut self,
        target_tab: ItemId,
        dragged_tab: ItemId,
        position: SplitPosition,
    ) -> Result<(), SplitError> {
        if self.panes.len() >= MAX_SPLIT_PANES {
            return Err(SplitError::TooManyPanes);
        }
        if self.contains(dragged_tab) {
            return Err(SplitError::DuplicateTab);
        }
        let target = self.pane_index(target_tab).ok_or(SplitError::UnknownTab)?;
        let index = match position {
            SplitPosition::Left => 0,
            SplitPosition::Center => 1.min(target + 1),
            SplitPosition::Right => self.panes.len(),
        };
        self.panes.insert(
            index,
            SplitPane {
                tab_id: dragged_tab,
            },
        );
        let weight = 1.0 / self.panes.len() as f32;
        self.ratios = vec![weight; self.panes.len()];
        if index <= self.focused_pane {
            self.focused_pane += 1;
        }
        self.focused_pane = self.focused_pane.min(self.panes.len() - 1);
        Ok(())
    }

    /// Reorders two panes in place without changing slot ratios or which tab
    /// holds focus.
    pub fn swap_panes(&mut self, tab_a: ItemId, tab_b: ItemId) -> bool {
        if tab_a == tab_b {
            return false;
        }
        let (Some(a), Some(b)) = (self.pane_index(tab_a), self.pane_index(tab_b)) else {
            return false;
        };
        let focused_tab = self.panes[self.focused_pane].tab_id;
        self.panes.swap(a, b);
        if let Some(index) = self.pane_index(focused_tab) {
            self.focused_pane = index;
        }
        true
    }

    /// Sets normalized ratios, refusing wrong lengths and non-positive or
    /// non-finite values.
    pub fn set_split_ratios(&mut self, ratios: &[f32]) -> bool {
        if ratios.len() != self.panes.len()
            || !ratios.iter().all(|ratio| ratio.is_finite() && *ratio > 0.0)
        {
            return false;
        }
        let sum: f32 = ratios.iter().sum();
        if !sum.is_finite() || sum <= 0.0 {
            return false;
        }
        self.ratios = ratios.iter().map(|ratio| ratio / sum).collect();
        true
    }

    pub fn equalize_split(&mut self) {
        let weight = 1.0 / self.panes.len() as f32;
        self.ratios = vec![weight; self.panes.len()];
    }

    pub fn remove_from_split(&mut self, tab_id: ItemId) -> RemoveOutcome {
        let Some(index) = self.pane_index(tab_id) else {
            return RemoveOutcome::Missing;
        };
        self.panes.remove(index);
        self.ratios.remove(index);
        if index < self.focused_pane {
            self.focused_pane -= 1;
        }
        self.focused_pane = self.focused_pane.min(self.panes.len().saturating_sub(1));
        if self.panes.len() == 1 {
            self.ratios = vec![1.0];
            return RemoveOutcome::Dissolved(self.panes[0].tab_id);
        }
        let sum: f32 = self.ratios.iter().sum();
        if sum > 0.0 {
            for ratio in &mut self.ratios {
                *ratio /= sum;
            }
        } else {
            self.equalize_split();
        }
        RemoveOutcome::Removed
    }

    pub fn unsplit_group(self) -> Vec<ItemId> {
        self.tabs()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Axis {
    Row,
    Col,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    Leaf(ItemId),
    Branch {
        axis: Axis,
        ratio: f64,
        a: Box<Pane>,
        b: Box<Pane>,
    },
}

impl Pane {
    pub fn leaf(id: ItemId) -> Self {
        Pane::Leaf(id)
    }

    pub fn tabs(&self) -> Vec<ItemId> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    pub fn contains(&self, tab: ItemId) -> bool {
        match self {
            Pane::Leaf(id) => *id == tab,
            Pane::Branch { a, b, .. } => a.contains(tab) || b.contains(tab),
        }
    }

    /// Exact branch/leaf identity while deliberately ignoring mutable ratios.
    /// A divider path remains authoritative across resize and ratio changes,
    /// but not after a close/split/drop collapses or replaces its branch.
    pub fn same_topology(&self, other: &Self) -> bool {
        match (self, other) {
            (Pane::Leaf(left), Pane::Leaf(right)) => left == right,
            (
                Pane::Branch {
                    axis: left_axis,
                    a: left_a,
                    b: left_b,
                    ..
                },
                Pane::Branch {
                    axis: right_axis,
                    a: right_a,
                    b: right_b,
                    ..
                },
            ) => {
                left_axis == right_axis
                    && left_a.same_topology(right_a)
                    && left_b.same_topology(right_b)
            }
            _ => false,
        }
    }

    pub fn split(&mut self, target: ItemId, new: ItemId, axis: Axis, before: bool) -> bool {
        match self {
            Pane::Leaf(id) if *id == target => {
                let kept = Pane::Leaf(*id);
                let added = Pane::Leaf(new);
                let (a, b) = if before { (added, kept) } else { (kept, added) };
                *self = Pane::Branch {
                    axis,
                    ratio: 0.5,
                    a: Box::new(a),
                    b: Box::new(b),
                };
                true
            }
            Pane::Leaf(_) => false,
            Pane::Branch { a, b, .. } => {
                a.split(target, new, axis, before) || b.split(target, new, axis, before)
            }
        }
    }

    pub fn set_ratio(&mut self, path: &[usize], ratio: f64) {
        if !ratio.is_finite() {
            return;
        }
        let mut node = self;
        for &step in path {
            match node {
                Pane::Branch { a, b, .. } => {
                    node = match step {
                        0 => a,
                        1 => b,
                        // Paths are an exact binary-tree address. Treating an
                        // arbitrary value as `1` aliases malformed input onto
                        // a different live branch.
                        _ => return,
                    };
                }
                Pane::Leaf(_) => return,
            }
        }
        if let Pane::Branch { ratio: r, .. } = node {
            *r = ratio.clamp(0.05, 0.95);
        }
    }

    pub fn remove(self, tab: ItemId) -> Option<Pane> {
        if let Some(weights) = row_weights(&self) {
            let before = weights.len();
            let remaining: Vec<(ItemId, f64)> =
                weights.into_iter().filter(|(id, _)| *id != tab).collect();
            if remaining.len() == before {
                return Some(self);
            }
            return match remaining.len() {
                0 => None,
                1 => Some(Pane::Leaf(remaining[0].0)),
                _ => Some(rebuild_row(&remaining)),
            };
        }
        match self {
            Pane::Leaf(id) if id == tab => None,
            leaf @ Pane::Leaf(_) => Some(leaf),
            Pane::Branch { axis, ratio, a, b } => match (a.remove(tab), b.remove(tab)) {
                (Some(a), Some(b)) => Some(Pane::Branch {
                    axis,
                    ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            },
        }
    }

    fn collect(&self, out: &mut Vec<ItemId>) {
        match self {
            Pane::Leaf(id) => out.push(*id),
            Pane::Branch { a, b, .. } => {
                a.collect(out);
                b.collect(out);
            }
        }
    }
}

pub fn layout(root: &Pane, region: Rect, gap: f64) -> Vec<(ItemId, Rect)> {
    if let Some(weights) = row_weights(root) {
        return layout_row(&weights, region, gap);
    }
    let mut out = Vec::new();
    place(root, region, gap, &mut out);
    out
}

/// The split tree's horizontal linear form: a right-nested Row chain whose
/// weights sum to one. Returns `None` for legacy vertical or mixed trees.
pub fn row_weights(tree: &Pane) -> Option<Vec<(ItemId, f64)>> {
    match tree {
        Pane::Leaf(id) => Some(vec![(*id, 1.0)]),
        Pane::Branch {
            axis: Axis::Row,
            ratio,
            a,
            b,
        } => {
            if !ratio.is_finite() {
                return None;
            }
            let Pane::Leaf(first) = a.as_ref() else {
                return None;
            };
            let ratio = ratio.clamp(0.0, 1.0);
            let rest = row_weights(b)?;
            let mut out = Vec::with_capacity(rest.len() + 1);
            out.push((*first, ratio));
            for (id, weight) in rest {
                out.push((id, (1.0 - ratio) * weight));
            }
            Some(out)
        }
        _ => None,
    }
}

/// Builds the canonical right-nested horizontal tree from weighted panes.
/// Ratios are normalized so their sum is one.
pub fn rebuild_row(panes: &[(ItemId, f64)]) -> Pane {
    if panes.is_empty() {
        return Pane::Leaf(ItemId::from(0));
    }
    let total: f64 = panes
        .iter()
        .map(|(_, weight)| {
            if weight.is_finite() {
                weight.max(0.0)
            } else {
                0.0
            }
        })
        .sum();
    let weights: Vec<f64> = if total > 0.0 {
        panes
            .iter()
            .map(|(_, weight)| {
                if weight.is_finite() {
                    weight.max(0.0) / total
                } else {
                    0.0
                }
            })
            .collect()
    } else {
        vec![1.0 / panes.len() as f64; panes.len()]
    };
    fn build(panes: &[(ItemId, f64)], weights: &[f64]) -> Pane {
        if panes.len() == 1 {
            return Pane::Leaf(panes[0].0);
        }
        let rest: f64 = weights[1..].iter().sum();
        let ratio = if rest > 0.0 && weights[0] + rest > 0.0 {
            weights[0] / (weights[0] + rest)
        } else {
            0.5
        };
        Pane::Branch {
            axis: Axis::Row,
            ratio,
            a: Box::new(Pane::Leaf(panes[0].0)),
            b: Box::new(build(&panes[1..], &weights[1..])),
        }
    }
    build(panes, &weights)
}

/// Inserts `tab` at `index` into a horizontal group, balancing ratios.
pub fn insert_tab(tree: &Pane, tab: ItemId, index: usize) -> Option<Pane> {
    let mut tabs = tree.tabs();
    if tabs.len() >= MAX_SPLIT_PANES || tabs.contains(&tab) {
        return None;
    }
    let index = index.min(tabs.len());
    tabs.insert(index, tab);
    let weight = 1.0 / tabs.len() as f64;
    let panes: Vec<(ItemId, f64)> = tabs.into_iter().map(|id| (id, weight)).collect();
    Some(rebuild_row(&panes))
}

/// Swaps two panes inside a horizontal group, keeping the slot ratios.
pub fn swap_panes(tree: &Pane, first: ItemId, second: ItemId) -> Option<Pane> {
    if first == second || !tree.contains(first) || !tree.contains(second) {
        return None;
    }
    let weights = row_weights(tree)?;
    let mut panes: Vec<(ItemId, f64)> = weights;
    let a = panes.iter().position(|(id, _)| *id == first)?;
    let b = panes.iter().position(|(id, _)| *id == second)?;
    let tab = panes[a].0;
    panes[a].0 = panes[b].0;
    panes[b].0 = tab;
    Some(rebuild_row(&panes))
}

/// Resets a horizontal group to equal widths.
pub fn equalize_tree(tree: &Pane) -> Option<Pane> {
    let tabs = tree.tabs();
    if tabs.len() < 2 || tabs.len() > MAX_SPLIT_PANES {
        return None;
    }
    let weight = 1.0 / tabs.len() as f64;
    let panes: Vec<(ItemId, f64)> = tabs.into_iter().map(|id| (id, weight)).collect();
    Some(rebuild_row(&panes))
}

fn layout_row(weights: &[(ItemId, f64)], region: Rect, gap: f64) -> Vec<(ItemId, Rect)> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    let gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
    let region_w = if region.width.is_finite() {
        region.width.max(0.0)
    } else {
        0.0
    };
    let region_h = if region.height.is_finite() {
        region.height.max(0.0)
    } else {
        0.0
    };
    let total_gap = gap * (n.saturating_sub(1)) as f64;
    let available = (region_w - total_gap).max(0.0);
    let mut shares: Vec<f64> = weights
        .iter()
        .map(|(_, weight)| {
            if weight.is_finite() {
                weight.max(0.0)
            } else {
                0.0
            }
        })
        .collect();
    let sum: f64 = shares.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        shares.fill(1.0 / n as f64);
    } else {
        for share in shares.iter_mut() {
            *share /= sum;
        }
    }
    let mut widths: Vec<f64> = shares.iter().map(|share| share * available).collect();
    let min = min_pane_width(n);
    if n > 1 && available >= min * n as f64 && min > 0.0 {
        let mut fixed = vec![false; n];
        for _ in 0..n {
            let mut changed = false;
            for index in 0..n {
                if !fixed[index] && widths[index] < min - 1e-9 {
                    widths[index] = min;
                    fixed[index] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
            let fixed_sum: f64 = widths
                .iter()
                .zip(&fixed)
                .filter(|(_, fixed)| **fixed)
                .map(|(width, _)| *width)
                .sum();
            let free: Vec<usize> = (0..n).filter(|index| !fixed[*index]).collect();
            if free.is_empty() {
                break;
            }
            let remaining = (available - fixed_sum).max(0.0);
            let free_weight: f64 = free.iter().map(|index| shares[*index]).sum();
            for index in free {
                widths[index] = if free_weight > 0.0 {
                    remaining * shares[index] / free_weight
                } else {
                    remaining / n as f64
                };
            }
        }
    } else if n > 1 {
        let total: f64 = widths.iter().sum();
        if total > 0.0 {
            for width in widths.iter_mut() {
                *width = *width / total * available;
            }
        }
    }
    let mut out = Vec::with_capacity(n);
    let mut x = region.x;
    for (index, (id, _)) in weights.iter().enumerate() {
        let right_edge = region.x + region_w;
        let width = if index + 1 == n {
            (right_edge - x).max(0.0)
        } else {
            widths[index].max(0.0).min((right_edge - x).max(0.0))
        };
        out.push((*id, Rect::new(x, region.y, width, region_h)));
        x += width + gap;
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    pub path: Vec<usize>,
    pub axis: Axis,
    /// Rect of the branch the divider belongs to; ratio math runs against it.
    pub rect: Rect,
    /// The gap strip between the two children; the grabbable area.
    pub strip: Rect,
}

pub fn dividers(tree: &Pane, region: Rect, gap: f64) -> Vec<Divider> {
    if let Some(weights) = row_weights(tree) {
        let n = weights.len();
        if n < 2 {
            return Vec::new();
        }
        let rects = layout_row(&weights, region, gap);
        let mut out = Vec::new();
        for index in 0..n - 1 {
            let left = rects[index].1;
            let right = rects[index + 1].1;
            let strip = Rect::new(
                left.x + left.width,
                region.y,
                (right.x - (left.x + left.width)).max(0.0),
                region.height,
            );
            let remaining = (n - index) as f64;
            let span_width = (region.x + region.width - left.x) - gap * (remaining - 2.0).max(0.0);
            let path = if index == 0 {
                Vec::new()
            } else {
                vec![1; index]
            };
            out.push(Divider {
                path,
                axis: Axis::Row,
                rect: Rect::new(left.x, region.y, span_width.max(0.0), region.height),
                strip,
            });
        }
        return out;
    }
    fn walk(pane: &Pane, rect: Rect, gap: f64, path: &mut Vec<usize>, out: &mut Vec<Divider>) {
        let Pane::Branch { axis, ratio, a, b } = pane else {
            return;
        };
        let (ra, rb) = divide(rect, *axis, *ratio, gap);
        let strip = match axis {
            Axis::Row => Rect::new(ra.x + ra.width, rect.y, rb.x - ra.x - ra.width, rect.height),
            Axis::Col => Rect::new(
                rect.x,
                ra.y + ra.height,
                rect.width,
                rb.y - ra.y - ra.height,
            ),
        };
        out.push(Divider {
            path: path.clone(),
            axis: *axis,
            rect,
            strip,
        });
        path.push(0);
        walk(a, ra, gap, path, out);
        path.pop();
        path.push(1);
        walk(b, rb, gap, path, out);
        path.pop();
    }
    let mut out = Vec::new();
    walk(tree, region, gap, &mut Vec::new(), &mut out);
    out
}

pub fn divider_at(tree: &Pane, region: Rect, gap: f64, px: f64, py: f64) -> Option<Divider> {
    dividers(tree, region, gap).into_iter().find(|d| {
        px >= d.strip.x
            && px <= d.strip.x + d.strip.width
            && py >= d.strip.y
            && py <= d.strip.y + d.strip.height
    })
}

/// Resolves a previously grabbed divider against the current tree geometry.
/// Window resize and ancestor-ratio changes can invalidate the rectangle that
/// was captured on pointer-down; the binary path remains the stable identity.
pub fn divider_at_path(tree: &Pane, region: Rect, gap: f64, path: &[usize]) -> Option<Divider> {
    dividers(tree, region, gap)
        .into_iter()
        .find(|divider| divider.path == path)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Center,
    Top,
    Bottom,
}

impl Edge {
    pub fn axis(self) -> Axis {
        match self {
            Edge::Left | Edge::Right | Edge::Center => Axis::Row,
            Edge::Top | Edge::Bottom => Axis::Col,
        }
    }

    pub fn before(self) -> bool {
        matches!(self, Edge::Left | Edge::Top)
    }
}

/// What dropping a tab on the viewport would do, before it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropKind {
    /// Insert at this slot of the horizontal group (0..=panes.len()).
    Insert { index: usize },
    /// Reorder an existing split member over this sibling pane.
    Swap { with: ItemId },
    /// The group already holds the maximum of three panes.
    Reject,
}

/// What dropping a tab on a pane's edge would do, before it does. Every rect
/// is in the same space as the region the tree was laid into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    pub tab: ItemId,
    pub edge: Edge,
    /// Where the new pane will stand.
    pub zone: Rect,
    /// How far the pane's page slides to make room: toward its own side of the
    /// seam, by the space the new pane takes.
    pub shift: (f64, f64),
    pub kind: DropKind,
}

pub fn drop_target(tree: &Pane, region: Rect, gap: f64, x: f64, y: f64) -> Option<Drop> {
    drop_target_for(tree, region, gap, None, x, y)
}

pub fn drop_target_for(
    tree: &Pane,
    region: Rect,
    gap: f64,
    dragged: Option<ItemId>,
    x: f64,
    y: f64,
) -> Option<Drop> {
    let panes = layout(tree, region, gap);
    if region.width <= 0.0 || region.height <= 0.0 {
        return None;
    }
    if y < region.y || y > region.y + region.height {
        return None;
    }
    let (target_tab, target_rect) = match panes.iter().find(|(_, rect)| {
        x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
    }) {
        Some(found) => *found,
        None => {
            // The pointer sits in a divider gap between panes: resolve to the
            // nearest pane horizontally so crossing the seam stays continuous.
            panes
                .iter()
                .min_by(|(_, a), (_, b)| {
                    let da = (x - (a.x + a.width / 2.0)).abs();
                    let db = (x - (b.x + b.width / 2.0)).abs();
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
                .copied()?
        }
    };
    let edge = if x < region.x + region.width / 2.0 {
        Edge::Left
    } else {
        Edge::Right
    };
    if let Some(id) = dragged {
        if tree.contains(id) {
            if id == target_tab {
                return None;
            }
            return Some(Drop {
                tab: target_tab,
                edge: if x < target_rect.x + target_rect.width / 2.0 {
                    Edge::Left
                } else {
                    Edge::Right
                },
                zone: target_rect,
                shift: (0.0, 0.0),
                kind: DropKind::Swap { with: target_tab },
            });
        }
    }
    let count = panes.len();
    if count >= MAX_SPLIT_PANES {
        return Some(Drop {
            tab: target_tab,
            edge,
            zone: region,
            shift: (0.0, 0.0),
            kind: DropKind::Reject,
        });
    }
    if count <= 1 {
        let left = x < region.x + region.width / 2.0;
        let (first, second) = divide(region, Axis::Row, 0.5, gap);
        let (zone, shift, edge, index) = if left {
            (first, (first.width + gap, 0.0), Edge::Left, 0)
        } else {
            (second, (-(second.width + gap), 0.0), Edge::Right, 1)
        };
        return Some(Drop {
            tab: target_tab,
            edge,
            zone,
            shift,
            kind: DropKind::Insert { index },
        });
    }
    // Two panes: three insertion slots across the outer region.
    let offset = x - region.x;
    let third = region.width / 3.0;
    let (index, edge) = if offset < third {
        (0, Edge::Left)
    } else if offset < third * 2.0 {
        (1, Edge::Center)
    } else {
        (2, Edge::Right)
    };
    let pane_width = ((region.width - 2.0 * gap).max(0.0)) / 3.0;
    let zone = Rect::new(
        region.x + index as f64 * (pane_width + gap),
        region.y,
        pane_width,
        region.height,
    );
    Some(Drop {
        tab: target_tab,
        edge,
        zone,
        shift: (0.0, 0.0),
        kind: DropKind::Insert { index },
    })
}

pub fn ratio_for(axis: Axis, rect: Rect, gap: f64, px: f64, py: f64) -> f64 {
    let (offset, available) = match axis {
        Axis::Row => (px - rect.x, rect.width - gap),
        Axis::Col => (py - rect.y, rect.height - gap),
    };
    if !offset.is_finite() || !available.is_finite() || available <= 0.0 {
        return 0.5;
    }
    let raw = offset / available;
    if raw.is_finite() {
        raw.clamp(0.05, 0.95)
    } else {
        0.5
    }
}

/// Clamps a divider ratio so every pane on both sides keeps `min_width`
/// logical pixels of the available pane width. Narrow windows fall back to
/// the raw ratio rather than producing invalid bounds.
pub fn clamp_ratio_for_width(
    tree: &Pane,
    path: &[usize],
    ratio: f64,
    region_width: f64,
    gap: f64,
) -> f64 {
    if !ratio.is_finite() {
        return 0.5;
    }
    let Some(weights) = row_weights(tree) else {
        return ratio.clamp(0.05, 0.95);
    };
    let n = weights.len();
    if n < 2 {
        return ratio.clamp(0.05, 0.95);
    }
    let available = (region_width - gap * (n - 1) as f64).max(0.0);
    let min = min_pane_width(n);
    if available < min * n as f64 || available <= 0.0 {
        return ratio.clamp(0.05, 0.95);
    }
    let min_ratio = min / available;
    if path.is_empty() {
        // Outer divider: first pane against the remaining panes.
        let low = min_ratio;
        let high = 1.0 - min_ratio * (n - 1) as f64;
        if low <= high {
            ratio.clamp(low, high)
        } else {
            ratio.clamp(0.05, 0.95)
        }
    } else if path == [1] && n == 3 {
        // Inner divider: second against third within the tail.
        let outer = weights[0].1.clamp(0.05, 0.95);
        let tail = available * (1.0 - outer);
        if tail >= min * 2.0 {
            let low = min / tail;
            let high = 1.0 - low;
            ratio.clamp(low, high)
        } else {
            ratio.clamp(0.05, 0.95)
        }
    } else {
        ratio.clamp(0.05, 0.95)
    }
}

fn place(pane: &Pane, rect: Rect, gap: f64, out: &mut Vec<(ItemId, Rect)>) {
    match pane {
        Pane::Leaf(id) => out.push((*id, rect)),
        Pane::Branch { axis, ratio, a, b } => {
            let (ra, rb) = divide(rect, *axis, *ratio, gap);
            place(a, ra, gap, out);
            place(b, rb, gap, out);
        }
    }
}

fn divide(r: Rect, axis: Axis, ratio: f64, gap: f64) -> (Rect, Rect) {
    let ratio = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.5
    };
    match axis {
        Axis::Row => {
            let avail = (r.width - gap).max(0.0);
            let aw = avail * ratio;
            (
                Rect::new(r.x, r.y, aw, r.height),
                Rect::new(r.x + aw + gap, r.y, avail - aw, r.height),
            )
        }
        Axis::Col => {
            let avail = (r.height - gap).max(0.0);
            let ah = avail * ratio;
            (
                Rect::new(r.x, r.y, r.width, ah),
                Rect::new(r.x, r.y + ah + gap, r.width, avail - ah),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> ItemId {
        ItemId::from(n)
    }

    const REGION: Rect = Rect {
        x: 100.0,
        y: 0.0,
        width: 1000.0,
        height: 800.0,
    };

    #[test]
    fn single_leaf_fills_region() {
        let panes = layout(&Pane::leaf(id(7)), REGION, 8.0);
        assert_eq!(panes, vec![(id(7), REGION)]);
    }

    #[test]
    fn row_split_halves_width_with_gap() {
        let tree = Pane::Branch {
            axis: Axis::Row,
            ratio: 0.5,
            a: Box::new(Pane::leaf(id(1))),
            b: Box::new(Pane::leaf(id(2))),
        };
        let panes = layout(&tree, REGION, 8.0);
        // (1000 - 8) / 2 = 496 each, second starts at 100 + 496 + 8.
        assert_eq!(panes[0], (id(1), Rect::new(100.0, 0.0, 496.0, 800.0)));
        assert_eq!(panes[1], (id(2), Rect::new(604.0, 0.0, 496.0, 800.0)));
        // no overlap: a.right + gap == b.left
        assert_eq!(panes[0].1.x + panes[0].1.width + 8.0, panes[1].1.x);
    }

    #[test]
    fn col_split_divides_height() {
        let tree = Pane::Branch {
            axis: Axis::Col,
            ratio: 0.25,
            a: Box::new(Pane::leaf(id(1))),
            b: Box::new(Pane::leaf(id(2))),
        };
        let panes = layout(&tree, REGION, 8.0);
        // (800 - 8) * 0.25 = 198
        assert_eq!(panes[0].1.height, 198.0);
        assert_eq!(panes[1].1.y, 206.0);
        assert_eq!(panes[1].1.height, 594.0);
    }

    #[test]
    fn nested_split_collects_all_tabs_without_overlap() {
        let tree = Pane::Branch {
            axis: Axis::Row,
            ratio: 0.5,
            a: Box::new(Pane::leaf(id(1))),
            b: Box::new(Pane::Branch {
                axis: Axis::Col,
                ratio: 0.5,
                a: Box::new(Pane::leaf(id(2))),
                b: Box::new(Pane::leaf(id(3))),
            }),
        };
        assert_eq!(tree.tabs(), vec![id(1), id(2), id(3)]);
        let panes = layout(&tree, REGION, 8.0);
        assert_eq!(panes.len(), 3);
        let right = &panes[1].1;
        let bottom = &panes[2].1;
        // right column's two panes share x/width, stacked with the gap.
        assert_eq!(right.x, bottom.x);
        assert_eq!(right.width, bottom.width);
        assert_eq!(right.y + right.height + 8.0, bottom.y);
    }

    #[test]
    fn split_replaces_target_leaf_with_branch() {
        let mut tree = Pane::leaf(id(1));
        assert!(tree.split(id(1), id(2), Axis::Row, false));
        assert_eq!(tree.tabs(), vec![id(1), id(2)]);

        // split pane 2 vertically, new tab above it
        assert!(tree.split(id(2), id(3), Axis::Col, true));
        assert_eq!(tree.tabs(), vec![id(1), id(3), id(2)]);

        // unknown target leaves the tree untouched
        let before = tree.clone();
        assert!(!tree.split(id(99), id(4), Axis::Row, false));
        assert_eq!(tree, before);
    }

    #[test]
    fn topology_identity_ignores_ratios_but_not_axes_or_leaf_ownership() {
        let original = nested();
        let mut ratio_changed = original.clone();
        ratio_changed.set_ratio(&[], 0.7);
        ratio_changed.set_ratio(&[1], 0.25);
        assert!(original.same_topology(&ratio_changed));

        let mut axis_changed = ratio_changed.clone();
        let Pane::Branch { axis, .. } = &mut axis_changed else {
            unreachable!()
        };
        *axis = match *axis {
            Axis::Row => Axis::Col,
            Axis::Col => Axis::Row,
        };
        assert!(!original.same_topology(&axis_changed));

        let replaced = Pane::Branch {
            axis: Axis::Row,
            ratio: 0.5,
            a: Box::new(Pane::leaf(id(99))),
            b: Box::new(Pane::leaf(id(2))),
        };
        assert!(!original.same_topology(&replaced));
    }

    #[test]
    fn remove_collapses_branch_into_sibling() {
        let mut tree = Pane::leaf(id(1));
        tree.split(id(1), id(2), Axis::Row, false);
        tree.split(id(2), id(3), Axis::Col, false);
        assert_eq!(tree.tabs(), vec![id(1), id(2), id(3)]);

        let tree = tree.remove(id(2)).unwrap();
        assert_eq!(tree.tabs(), vec![id(1), id(3)]);
        let tree = tree.remove(id(1)).unwrap();
        assert_eq!(tree, Pane::leaf(id(3)));
        assert!(tree.remove(id(3)).is_none());
    }

    fn nested() -> Pane {
        Pane::Branch {
            axis: Axis::Row,
            ratio: 0.5,
            a: Box::new(Pane::leaf(id(1))),
            b: Box::new(Pane::Branch {
                axis: Axis::Col,
                ratio: 0.5,
                a: Box::new(Pane::leaf(id(2))),
                b: Box::new(Pane::leaf(id(3))),
            }),
        }
    }

    #[test]
    fn dividers_enumerate_strips() {
        let region = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let divs = dividers(&nested(), region, 8.0);
        assert_eq!(divs.len(), 2);
        // outer row divider: left pane is (1000-8)/2 = 496 wide
        assert_eq!(divs[0].strip, Rect::new(496.0, 0.0, 8.0, 800.0));
        assert_eq!(divs[0].axis, Axis::Row);
        // inner col divider spans the right pane, at half its (800-8) height
        assert_eq!(divs[1].strip, Rect::new(504.0, 396.0, 496.0, 8.0));
        assert_eq!(divs[1].path, vec![1]);
    }

    #[test]
    fn divider_at_finds_row_split_and_descends() {
        let region = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let outer = divider_at(&nested(), region, 8.0, 500.0, 400.0).unwrap();
        assert_eq!(outer.path, Vec::<usize>::new());
        assert_eq!(outer.axis, Axis::Row);

        let inner = divider_at(&nested(), region, 8.0, 700.0, 400.0).unwrap();
        assert_eq!(inner.path, vec![1]);
        assert_eq!(inner.axis, Axis::Col);

        assert!(divider_at(&nested(), region, 8.0, 100.0, 400.0).is_none());
    }

    #[test]
    fn divider_path_recomputes_geometry_after_resize() {
        let tree = nested();
        let before = divider_at_path(&tree, Rect::new(0.0, 0.0, 1000.0, 800.0), 8.0, &[1]).unwrap();
        let after = divider_at_path(&tree, Rect::new(0.0, 0.0, 1400.0, 900.0), 8.0, &[1]).unwrap();
        assert_eq!(before.path, after.path);
        assert_ne!(before.rect, after.rect);
        assert_ne!(before.strip, after.strip);
        assert!(divider_at_path(&tree, before.rect, 8.0, &[2]).is_none());
    }

    #[test]
    fn drop_target_picks_left_or_right_half_for_single_pane() {
        let region = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let leaf = Pane::leaf(id(5));
        let left = drop_target(&leaf, region, 8.0, 50.0, 400.0).unwrap();
        assert_eq!(left.tab, id(5));
        assert_eq!(left.edge, Edge::Left);
        assert_eq!(left.kind, DropKind::Insert { index: 0 });
        // (1000 - 8) / 2 each, the new pane first.
        assert_eq!(left.zone, Rect::new(0.0, 0.0, 496.0, 800.0));
        let right = drop_target(&leaf, region, 8.0, 950.0, 400.0).unwrap();
        assert_eq!(right.edge, Edge::Right);
        assert_eq!(right.kind, DropKind::Insert { index: 1 });
        assert_eq!(right.zone, Rect::new(504.0, 0.0, 496.0, 800.0));
        // Vertical position never changes the horizontal split.
        assert_eq!(
            drop_target(&leaf, region, 8.0, 40.0, 20.0).unwrap().edge,
            Edge::Left
        );
        assert_eq!(
            drop_target(&leaf, region, 8.0, 960.0, 780.0).unwrap().edge,
            Edge::Right
        );
    }

    #[test]
    fn a_drop_slides_the_page_away_by_the_room_the_new_pane_takes() {
        let region = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let leaf = Pane::leaf(id(5));
        let left = drop_target(&leaf, region, 8.0, 50.0, 400.0).unwrap();
        assert_eq!(left.shift, (504.0, 0.0));
        let right = drop_target(&leaf, region, 8.0, 950.0, 400.0).unwrap();
        assert_eq!(right.zone, Rect::new(504.0, 0.0, 496.0, 800.0));
        assert_eq!(right.shift, (-504.0, 0.0));
    }

    #[test]
    fn drop_target_offers_three_slots_for_two_panes() {
        let region = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let tree = rebuild_row(&[(id(1), 0.5), (id(2), 0.5)]);
        let left = drop_target(&tree, region, 8.0, 50.0, 400.0).unwrap();
        assert_eq!(left.edge, Edge::Left);
        assert_eq!(left.kind, DropKind::Insert { index: 0 });
        assert_eq!(left.zone, Rect::new(0.0, 0.0, 328.0, 800.0));
        let center = drop_target(&tree, region, 8.0, 500.0, 400.0).unwrap();
        assert_eq!(center.edge, Edge::Center);
        assert_eq!(center.kind, DropKind::Insert { index: 1 });
        assert_eq!(center.zone, Rect::new(336.0, 0.0, 328.0, 800.0));
        let right = drop_target(&tree, region, 8.0, 950.0, 400.0).unwrap();
        assert_eq!(right.edge, Edge::Right);
        assert_eq!(right.kind, DropKind::Insert { index: 2 });
        assert_eq!(right.zone, Rect::new(672.0, 0.0, 328.0, 800.0));
        for drop in [left, center, right] {
            assert_eq!(drop.shift, (0.0, 0.0));
        }
    }

    #[test]
    fn drop_target_swaps_siblings_inside_a_split_group() {
        let region = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let tree = rebuild_row(&[(id(1), 0.5), (id(2), 0.5)]);
        let swap = drop_target_for(&tree, region, 8.0, Some(id(1)), 980.0, 400.0).unwrap();
        assert_eq!(swap.kind, DropKind::Swap { with: id(2) });
        assert_eq!(swap.tab, id(2));
        // Dropping a pane over itself is not a drop.
        assert!(drop_target_for(&tree, region, 8.0, Some(id(1)), 100.0, 400.0).is_none());
    }

    #[test]
    fn drop_target_rejects_a_fourth_tab_and_keeps_swaps_working() {
        let region = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let tree = rebuild_row(&[(id(1), 1.0 / 3.0), (id(2), 1.0 / 3.0), (id(3), 1.0 / 3.0)]);
        let rejected = drop_target_for(&tree, region, 8.0, Some(id(4)), 500.0, 400.0).unwrap();
        assert_eq!(rejected.kind, DropKind::Reject);
        assert_eq!(rejected.zone, region);
        assert_eq!(rejected.shift, (0.0, 0.0));
        let swap = drop_target_for(&tree, region, 8.0, Some(id(1)), 900.0, 400.0).unwrap();
        assert_eq!(swap.kind, DropKind::Swap { with: id(3) });
    }

    #[test]
    fn split_group_creates_expands_and_rejects_a_fourth_tab() {
        let mut group = SplitGroup::new(1, SpaceId::from(9), id(1), id(2));
        assert!(group.validate());
        assert_eq!(group.ratios, vec![0.5, 0.5]);
        assert!(group
            .split_tab_with(id(1), id(3), SplitPosition::Right)
            .is_ok());
        assert_eq!(group.tabs(), vec![id(1), id(2), id(3)]);
        assert!(group.validate());
        assert_eq!(group.ratios, vec![1.0 / 3.0; 3]);

        let before = group.clone();
        assert_eq!(
            group.split_tab_with(id(1), id(4), SplitPosition::Center),
            Err(SplitError::TooManyPanes)
        );
        assert_eq!(
            group, before,
            "a rejected fourth tab leaves the group untouched"
        );
        assert_eq!(group.panes.len(), 3);
        assert_eq!(group.focused_pane, before.focused_pane);
    }

    #[test]
    fn split_group_inserts_at_left_center_and_right() {
        let mut left = SplitGroup::new(1, SpaceId::from(9), id(1), id(2));
        left.split_tab_with(id(2), id(3), SplitPosition::Left)
            .unwrap();
        assert_eq!(left.tabs(), vec![id(3), id(1), id(2)]);
        assert_eq!(left.focused_pane, 1, "focus follows the original first tab");

        let mut center = SplitGroup::new(1, SpaceId::from(9), id(1), id(2));
        center
            .split_tab_with(id(1), id(3), SplitPosition::Center)
            .unwrap();
        assert_eq!(center.tabs(), vec![id(1), id(3), id(2)]);

        let mut right = SplitGroup::new(1, SpaceId::from(9), id(1), id(2));
        right
            .split_tab_with(id(2), id(3), SplitPosition::Right)
            .unwrap();
        assert_eq!(right.tabs(), vec![id(1), id(2), id(3)]);
    }

    #[test]
    fn split_group_rejects_duplicates_and_unknown_targets() {
        let mut group = SplitGroup::new(1, SpaceId::from(9), id(1), id(2));
        assert_eq!(
            group.split_tab_with(id(1), id(2), SplitPosition::Right),
            Err(SplitError::DuplicateTab)
        );
        assert_eq!(
            group.split_tab_with(id(99), id(3), SplitPosition::Right),
            Err(SplitError::UnknownTab)
        );
    }

    #[test]
    fn split_group_swaps_inside_a_three_split_and_keeps_focus() {
        let mut group = SplitGroup::new(1, SpaceId::from(9), id(1), id(2));
        group
            .split_tab_with(id(2), id(3), SplitPosition::Right)
            .unwrap();
        group.focused_pane = 2;
        assert!(group.swap_panes(id(1), id(3)));
        assert_eq!(group.tabs(), vec![id(3), id(2), id(1)]);
        assert_eq!(group.focused_pane, 0);
        assert_eq!(group.panes[group.focused_pane].tab_id, id(3));
        assert_eq!(group.ratios, vec![1.0 / 3.0; 3]);
        assert!(!group.swap_panes(id(1), id(1)));
        assert!(!group.swap_panes(id(1), id(99)));
    }

    #[test]
    fn split_group_normalizes_clamps_and_equalizes_ratios() {
        let mut group = SplitGroup::new(1, SpaceId::from(9), id(1), id(2));
        assert!(group.set_split_ratios(&[2.0, 1.0]));
        assert!((group.ratios[0] - 2.0 / 3.0).abs() < 1e-6);
        assert!((group.ratios[1] - 1.0 / 3.0).abs() < 1e-6);
        assert!(group.validate());
        assert!(!group.set_split_ratios(&[1.0]));
        assert!(!group.set_split_ratios(&[1.0, 0.0]));
        assert!(!group.set_split_ratios(&[1.0, f32::NAN]));
        group.equalize_split();
        assert_eq!(group.ratios, vec![0.5, 0.5]);

        let tree = group.to_pane();
        // Divider clamped so both panes keep the two-pane minimum width.
        let clamped = clamp_ratio_for_width(&tree, &[], 0.01, 1000.0, 8.0);
        assert!(clamped >= MIN_PANE_WIDTH_2 / 992.0 - 1e-9);
        let clamped = clamp_ratio_for_width(&tree, &[], 0.99, 1000.0, 8.0);
        assert!(clamped <= 1.0 - MIN_PANE_WIDTH_2 / 992.0 + 1e-9);
    }

    #[test]
    fn split_group_removes_panes_and_dissolves_the_last_two() {
        let mut group = SplitGroup::new(1, SpaceId::from(9), id(1), id(2));
        group
            .split_tab_with(id(2), id(3), SplitPosition::Right)
            .unwrap();
        group.focused_pane = 2;
        assert_eq!(group.remove_from_split(id(1)), RemoveOutcome::Removed);
        assert_eq!(group.tabs(), vec![id(2), id(3)]);
        assert_eq!(group.focused_pane, 1);
        assert!((group.ratios.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert!(group.validate());

        assert_eq!(
            group.remove_from_split(id(3)),
            RemoveOutcome::Dissolved(id(2))
        );
        assert_eq!(group.tabs(), vec![id(2)]);
        assert_eq!(group.remove_from_split(id(9)), RemoveOutcome::Missing);
    }

    #[test]
    fn split_group_round_trips_through_a_horizontal_pane_tree() {
        let mut group = SplitGroup::new(7, SpaceId::from(9), id(1), id(2));
        group
            .split_tab_with(id(2), id(3), SplitPosition::Right)
            .unwrap();
        group.set_split_ratios(&[0.2, 0.3, 0.5]);
        group.focused_pane = 1;
        let tree = group.to_pane();
        let back = SplitGroup::from_pane(&tree, 7, SpaceId::from(9), Some(id(2))).unwrap();
        assert_eq!(back.tabs(), vec![id(1), id(2), id(3)]);
        assert_eq!(back.focused_pane, 1);
        for (a, b) in back.ratios.iter().zip(&group.ratios) {
            assert!((a - b).abs() < 1e-4);
        }
    }

    #[test]
    fn layout_row_keeps_minimum_widths_and_clamps_ratios() {
        let tree = rebuild_row(&[(id(1), 0.95), (id(2), 0.05)]);
        let region = Rect::new(0.0, 0.0, 1000.0, 600.0);
        let panes = layout(&tree, region, 8.0);
        assert!((panes[0].1.width - 752.0).abs() < 1e-6);
        assert!((panes[1].1.width - 240.0).abs() < 1e-6);
        assert_eq!(panes[0].1.x + panes[0].1.width + 8.0, panes[1].1.x);
        assert_eq!(panes[1].1.x + panes[1].1.width, 1000.0);

        let three = rebuild_row(&[(id(1), 0.9), (id(2), 0.05), (id(3), 0.05)]);
        let panes = layout(&three, region, 8.0);
        assert_eq!(panes.len(), 3);
        for (_, rect) in &panes {
            assert!(rect.width >= MIN_PANE_WIDTH_3 - 1e-6);
        }
        assert_eq!(panes[2].1.x + panes[2].1.width, 1000.0);
    }

    #[test]
    fn layout_row_covers_region_exactly_and_never_overlaps_when_narrow() {
        let region = Rect::new(0.0, 0.0, 720.0, 500.0);
        let gap = 8.0;
        let two = rebuild_row(&[(id(1), 0.5), (id(2), 0.5)]);
        let three = rebuild_row(&[(id(1), 0.5), (id(2), 0.3), (id(3), 0.2)]);
        for (tree, count) in [(two.clone(), 2usize), (three.clone(), 3usize)] {
            let panes = layout(&tree, region, gap);
            let divs = dividers(&tree, region, gap);
            assert_eq!(panes.len(), count);
            assert_eq!(divs.len(), count - 1);
            let mut total = 0.0;
            for index in 0..count {
                let rect = panes[index].1;
                assert!(rect.width >= 0.0 && rect.height == 500.0);
                assert!(rect.x >= region.x);
                total += rect.width;
                if index + 1 < count {
                    let next = panes[index + 1].1;
                    assert!((rect.x + rect.width + gap - next.x).abs() < 1e-6);
                }
            }
            for div in &divs {
                assert!((div.strip.width - gap).abs() < 1e-6);
                total += div.strip.width;
            }
            assert!((total - region.width).abs() < 1e-6);
        }
    }

    #[test]
    fn drop_target_resolves_pane_in_split() {
        let tree = Pane::Branch {
            axis: Axis::Row,
            ratio: 0.5,
            a: Box::new(Pane::leaf(id(1))),
            b: Box::new(Pane::leaf(id(2))),
        };
        let region = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let d = drop_target(&tree, region, 8.0, 980.0, 400.0).unwrap();
        assert_eq!(d.tab, id(2));
        assert_eq!(d.edge, Edge::Right);
        assert!(!d.edge.before());
    }

    #[test]
    fn ratio_for_maps_position_and_clamps() {
        let rect = Rect::new(0.0, 0.0, 1000.0, 800.0);
        assert!((ratio_for(Axis::Row, rect, 8.0, 300.0, 0.0) - 300.0 / 992.0).abs() < 1e-9);
        assert_eq!(ratio_for(Axis::Row, rect, 8.0, -50.0, 0.0), 0.05);
        assert_eq!(ratio_for(Axis::Row, rect, 8.0, 9999.0, 0.0), 0.95);
    }

    #[test]
    fn set_ratio_updates_branch_at_path() {
        let mut tree = nested();
        tree.set_ratio(&[1], 0.3);
        let Pane::Branch { b, .. } = &tree else {
            panic!()
        };
        let Pane::Branch { ratio, .. } = b.as_ref() else {
            panic!()
        };
        assert!((*ratio - 0.3).abs() < 1e-9);
    }

    #[test]
    fn malformed_ratio_updates_do_not_alias_or_store_nan() {
        let mut tree = nested();
        let original = tree.clone();
        tree.set_ratio(&[2], 0.3);
        assert_eq!(tree, original);
        tree.set_ratio(&[], f64::NAN);
        assert_eq!(tree, original);

        let degenerate = Rect::new(0.0, 0.0, 8.0, 8.0);
        assert_eq!(ratio_for(Axis::Row, degenerate, 8.0, 4.0, 0.0), 0.5);
        assert_eq!(ratio_for(Axis::Row, REGION, 8.0, f64::INFINITY, 0.0), 0.5);
    }

    #[test]
    fn layout_contains_nonfinite_stored_ratios() {
        let tree = Pane::Branch {
            axis: Axis::Row,
            ratio: f64::NAN,
            a: Box::new(Pane::leaf(id(1))),
            b: Box::new(Pane::leaf(id(2))),
        };
        for (_, rect) in layout(&tree, REGION, 8.0) {
            assert!(rect.x.is_finite());
            assert!(rect.y.is_finite());
            assert!(rect.width.is_finite());
            assert!(rect.height.is_finite());
        }
    }

    #[test]
    fn degenerate_region_stays_nonnegative() {
        let tree = Pane::Branch {
            axis: Axis::Row,
            ratio: 0.5,
            a: Box::new(Pane::leaf(id(1))),
            b: Box::new(Pane::leaf(id(2))),
        };
        let tiny = Rect::new(0.0, 0.0, 4.0, 4.0);
        for (_, r) in layout(&tree, tiny, 8.0) {
            assert!(r.width >= 0.0 && r.height >= 0.0);
        }
    }
}
