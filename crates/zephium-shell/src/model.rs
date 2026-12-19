//! The window projection. Product owns durable changes.
#[path = "host/product.rs"]
mod product;
pub(crate) use product::{After, Job, Update};
pub use product::{Product, Saves, Writer};
pub use zephium_host::product::Error;

use std::collections::BTreeMap;

use zephium_canvas_model::Rect;

pub use zephium_core::product::{
    App, Bounds, Camera, CardId, Group, GroupId, ItemId, PlacedBy, ResourceId, Revision, SpaceId,
    WorkspaceId,
};

/// Sizes of new cards on the canvas, in world pixels.
pub mod sizes {
    /// The title strip above a page's picture.
    pub const STRIP: f32 = 34.;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub space: SpaceId,
    pub workspace: Option<WorkspaceId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Space {
    pub id: SpaceId,
    pub name: String,
    pub order: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub space: SpaceId,
    /// Empty for a day's Today.
    pub name: String,
    /// Set for Today: the day it belongs to, as `YYYY-MM-DD`.
    pub day: Option<String>,
    pub camera: Camera,
    pub changed: Revision,
}

impl Workspace {
    pub fn title(&self) -> &str {
        if self.day.is_some() && self.name.is_empty() {
            "Today"
        } else {
            &self.name
        }
    }
}

pub(crate) trait CanvasBounds {
    fn rect(self) -> Rect;
    fn from_rect(rect: Rect) -> Self;
}

impl CanvasBounds for Bounds {
    fn rect(self) -> Rect {
        Rect::new(
            self.x as f32,
            self.y as f32,
            self.width as f32,
            self.height as f32,
        )
    }
    fn from_rect(r: Rect) -> Self {
        Self {
            x: r.origin.x.round() as i32,
            y: r.origin.y.round() as i32,
            width: r.size.x.round().clamp(1., u16::MAX as f32) as u16,
            height: r.size.y.round().clamp(1., u16::MAX as f32) as u16,
        }
    }
}

/// What a card came from. A card from another card joins its group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Field,
    External,
    App(ResourceId),
    Card(CardId),
}

impl Origin {
    pub fn parent(self) -> Option<CardId> {
        match self {
            Self::Card(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CardKind {
    Page(ItemId),
    Note(ResourceId),
    Image(ResourceId),
    Piece(CardId),
    File(ResourceId),
    Search(CardId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub id: CardId,
    pub kind: CardKind,
    pub title: String,
    pub origin: Origin,
    pub group: GroupId,
    pub bounds: Bounds,
    pub placed_by: PlacedBy,
    pub open: bool,
    pub changed: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas {
    pub workspace: Workspace,
    pub cards: Vec<Card>,
    pub groups: Vec<Group>,
    pub connections: Vec<(CardId, CardId)>,
}

impl Canvas {
    pub fn card(&self, id: CardId) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }
    /// Groups in canvas order, top to bottom, then left to right, with their cards
    /// in the same order.
    pub fn outline(&self) -> Vec<(&Group, Vec<&Card>)> {
        let mut groups: Vec<_> = self
            .groups
            .iter()
            .map(|g| {
                let mut cards: Vec<_> = self.cards.iter().filter(|c| c.group == g.id).collect();
                cards.sort_by(|a, b| reading(a.bounds, b.bounds));
                (g, cards)
            })
            .filter(|(_, cards)| !cards.is_empty())
            .collect();
        groups.sort_by(|a, b| reading(a.1[0].bounds, b.1[0].bounds));
        groups
    }
}

/// The smallest rectangle holding both.
pub fn union(a: Rect, b: Rect) -> Rect {
    let x = a.origin.x.min(b.origin.x);
    let y = a.origin.y.min(b.origin.y);
    let r = (a.origin.x + a.size.x).max(b.origin.x + b.size.x);
    let bottom = (a.origin.y + a.size.y).max(b.origin.y + b.size.y);
    Rect::new(x, y, r - x, bottom - y)
}

fn reading(a: Bounds, b: Bounds) -> std::cmp::Ordering {
    (a.y / 40).cmp(&(b.y / 40)).then(a.x.cmp(&b.x))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub revision: Revision,
    pub spaces: Vec<Space>,
    /// The workspaces to list, Today first, in their order.
    pub active: Vec<Workspace>,
    pub removed_workspace: Option<WorkspaceId>,
    pub apps: Vec<App>,
    /// The canvas of the scope's workspace, if it names one.
    pub canvas: Option<Canvas>,
}

impl Snapshot {
    pub fn cards(&self) -> &[Card] {
        self.canvas.as_ref().map_or(&[], |c| &c.cards)
    }
}

/// What to open as a new card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    Page { url: String, title: String },
}

/// Things made before a card shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Draft {
    Note { text: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    SaveSpace(Space),
    /// Makes the scope's workspace today's Today.
    Today,
    CreateWorkspace(String),
    /// The scope's workspace is now the one shown.
    Enter,
    RenameWorkspace(String),
    Camera(Camera),
    Open {
        content: Open,
        origin: Origin,
    },
    SetOpen(CardId, bool),
    PageChanged {
        card: CardId,
        url: String,
        title: String,
    },
    CreateObject(Draft),
    EditNote {
        note: ResourceId,
        text: String,
    },
    Reorder {
        workspace: WorkspaceId,
        to: usize,
    },
    RemoveWorkspace(WorkspaceId),
    UndoRemoveWorkspace(WorkspaceId),
    /// Takes cards out of this workspace into another, or into a new one.
    Move {
        cards: Vec<CardId>,
        to: MoveTo,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveTo {
    Workspace(WorkspaceId),
    /// A new workspace in this space, by this name.
    New(String),
}

/// A card's content, read on demand.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Page {
        url: String,
    },
    Note {
        text: String,
    },
    Media {
        name: String,
        bytes: std::sync::Arc<[u8]>,
    },
    File {
        name: String,
        bytes: u64,
    },
}
