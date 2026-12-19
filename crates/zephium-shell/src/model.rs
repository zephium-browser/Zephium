//! The window projection. Product owns durable changes. Memory is for previews.
#[path = "host/product.rs"]
mod product;
pub(crate) use product::{After, Job, Update};
pub use product::{Product, Saves, Writer};
pub use zephium_host::product::Error;

use std::collections::BTreeMap;

use zephium_canvas_model::{Layout, Point, Rect};

pub type CardId = u64;
pub type GroupId = u64;
pub type WorkspaceId = u64;
pub type SpaceId = u64;
pub type ResourceId = u64;
pub type PageId = u64;
pub type Revision = i64;

/// Sizes of new cards on the canvas, in world pixels.
pub mod sizes {
    /// The title strip above a page's picture.
    pub const STRIP: f32 = 34.;
    pub const PAGE: (u16, u16) = (480, 360 + STRIP as u16);
    pub const NOTE: (u16, u16) = (280, 220);
    pub const FILE: (u16, u16) = (260, 76);
    pub const IMAGE_WIDTH: u16 = 320;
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

/// The view of a workspace's canvas: centre in world pixels, zoom in thousandths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Camera {
    pub x: i32,
    pub y: i32,
    pub zoom_milli: u16,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            zoom_milli: 1000,
        }
    }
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

/// Where a card is, in world pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u16,
    pub height: u16,
}

impl Bounds {
    pub fn valid(self) -> bool {
        self.width > 0
            && self.height > 0
            && (-8_000_000..=8_000_000).contains(&self.x)
            && (-8_000_000..=8_000_000).contains(&self.y)
    }
    pub fn rect(self) -> Rect {
        Rect::new(
            self.x as f32,
            self.y as f32,
            self.width as f32,
            self.height as f32,
        )
    }
    pub fn from_rect(r: Rect) -> Self {
        Self {
            x: r.origin.x.round() as i32,
            y: r.origin.y.round() as i32,
            width: r.size.x.round().clamp(1., u16::MAX as f32) as u16,
            height: r.size.y.round().clamp(1., u16::MAX as f32) as u16,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacedBy {
    Person,
    System,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Page(PageId),
    Note(ResourceId),
    Image(ResourceId),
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
pub struct Group {
    pub id: GroupId,
    pub name: String,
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
pub struct App {
    pub id: ResourceId,
    pub title: String,
    pub url: String,
    pub order: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub revision: Revision,
    pub spaces: Vec<Space>,
    /// The workspaces to list, Today first, in their order.
    pub active: Vec<Workspace>,
    pub apps: Vec<App>,
    /// The canvas of the scope's workspace, if it names one.
    pub canvas: Option<Canvas>,
}

/// What to open as a new card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    Page {
        url: String,
        title: String,
    },
    /// A note, an image or a file made beforehand with [`Intent::CreateObject`]
    /// or [`Intent::ImportMedia`].
    Reference {
        kind: CardKind,
        title: String,
    },
}

/// Things made before a card shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Draft {
    Note { text: String },
    File { name: String, bytes: u64 },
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
    Place {
        card: CardId,
        bounds: Bounds,
        by: PlacedBy,
    },
    SetOpen(CardId, bool),
    PageChanged {
        card: CardId,
        url: String,
        title: String,
    },
    Remove(CardId),
    UndoRemove(CardId),
    SaveApp(App),
    ImportMedia {
        name: String,
        bytes: Vec<u8>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Space(SpaceId),
    Workspace(WorkspaceId),
    Card(WorkspaceId, CardId),
    Groups(WorkspaceId),
    Resource(ResourceId),
    App(ResourceId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    pub revision: Revision,
    /// The workspace the intent left the scope in, when it moved it.
    pub workspace: Option<WorkspaceId>,
    pub changes: Vec<Change>,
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

pub trait Store {
    fn product(&self) -> Option<&Product> {
        None
    }
    fn product_mut(&mut self) -> Option<&mut Product> {
        None
    }
    fn snapshot(&self, scope: Scope) -> Result<Snapshot, Error>;
    /// Applies `intent` if the store is still at `expected`.
    fn submit(
        &mut self,
        scope: Scope,
        expected: Revision,
        intent: Intent,
    ) -> Result<Operation, Error>;
    fn content(&self, kind: CardKind) -> Option<Content>;
}

const NAME_LIMIT: usize = 1024;
const TEXT_LIMIT: usize = 64 * 1024;
const MEDIA_LIMIT: usize = 48 * 1024 * 1024;

fn bounded(s: &str, max: usize) -> bool {
    s.len() <= max && !s.contains('\0') && !s.trim().is_empty()
}

struct Place {
    workspace: Workspace,
    cards: BTreeMap<CardId, Card>,
    groups: BTreeMap<GroupId, Group>,
    removed: BTreeMap<CardId, Card>,
    layout: Layout,
}

pub struct Memory {
    revision: Revision,
    next: u64,
    spaces: Vec<Space>,
    order: BTreeMap<SpaceId, Vec<WorkspaceId>>,
    places: BTreeMap<WorkspaceId, Place>,
    apps: Vec<App>,
    content: BTreeMap<u64, Content>,
    today: String,
}

const DEFAULT_APPS: [(&str, &str); 4] = [
    ("YouTube", "https://www.youtube.com/"),
    ("GitHub", "https://github.com/"),
    ("Wikipedia", "https://www.wikipedia.org/"),
    ("Gmail", "https://mail.google.com/"),
];

impl Memory {
    /// A first start: one space with its Today, and a few apps.
    pub fn new(today: impl Into<String>) -> Self {
        let mut m = Self {
            revision: 0,
            next: 100,
            spaces: vec![],
            order: BTreeMap::new(),
            places: BTreeMap::new(),
            apps: vec![],
            content: BTreeMap::new(),
            today: today.into(),
        };
        let space = m.id();
        m.spaces.push(Space {
            id: space,
            name: "Personal".into(),
            order: 0,
        });
        m.order.insert(space, vec![]);
        m.workspace(space, String::new(), Some(m.today.clone()));
        for (i, (title, url)) in DEFAULT_APPS.into_iter().enumerate() {
            let id = m.id();
            m.apps.push(App {
                id,
                title: title.into(),
                url: url.into(),
                order: i as i32,
            });
        }
        m
    }

    /// The space a first start opens in.
    pub fn first_space(&self) -> SpaceId {
        self.spaces.first().map_or(0, |s| s.id)
    }

    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn workspace(&mut self, space: SpaceId, name: String, day: Option<String>) -> WorkspaceId {
        let id = self.id();
        self.places.insert(
            id,
            Place {
                workspace: Workspace {
                    id,
                    space,
                    name,
                    day: day.clone(),
                    camera: Camera::default(),
                    changed: self.revision,
                },
                cards: BTreeMap::new(),
                groups: BTreeMap::new(),
                removed: BTreeMap::new(),
                layout: Layout::default(),
            },
        );
        let list = self.order.entry(space).or_default();
        if day.is_some() {
            list.insert(0, id);
        } else {
            list.push(id);
        }
        id
    }

    fn today_of(&self, space: SpaceId) -> Option<WorkspaceId> {
        self.order.get(&space)?.iter().copied().find(|id| {
            self.places
                .get(id)
                .is_some_and(|p| p.workspace.day.as_deref() == Some(self.today.as_str()))
        })
    }

    fn current(&mut self, scope: Scope) -> Result<&mut Place, Error> {
        let id = scope.workspace.ok_or(Error::Missing)?;
        self.places.get_mut(&id).ok_or(Error::Missing)
    }

    /// Rebuilds the automatic layout from the cards, keeping their places.
    fn relayout(place: &mut Place) {
        let groups = place
            .groups
            .keys()
            .filter_map(|g| {
                let cards: Vec<_> = place
                    .cards
                    .values()
                    .filter(|c| c.group == *g)
                    .map(|c| zephium_canvas_model::Card {
                        id: c.id,
                        opener: c.origin.parent().filter(|p| place.cards.contains_key(p)),
                        rect: c.bounds.rect(),
                        placed: c.placed_by == PlacedBy::Person,
                    })
                    .collect();
                (!cards.is_empty()).then_some(zephium_canvas_model::Group { id: *g, cards })
            })
            .collect();
        place.layout = Layout::restore(groups).unwrap_or_default();
    }

    fn open(&mut self, scope: Scope, content: Open, origin: Origin) -> Result<CardId, Error> {
        let (kind, title, size) = match content {
            Open::Page { url, title } => {
                if !bounded(&url, 8192) || url::Url::parse(&url).is_err() || title.len() > 4096 {
                    return Err(Error::Invalid);
                }
                let page = self.id();
                let title = if title.is_empty() {
                    crate::media::site(&url).unwrap_or_else(|| url.clone())
                } else {
                    title
                };
                self.content.insert(page, Content::Page { url });
                (CardKind::Page(page), title, sizes::PAGE)
            }
            Open::Reference { kind, title } => {
                let (CardKind::Note(r)
                | CardKind::Image(r)
                | CardKind::File(r)
                | CardKind::Search(r)
                | CardKind::Page(r)) = kind;
                let size = match self.content.get(&r).ok_or(Error::Missing)? {
                    Content::Note { .. } => sizes::NOTE,
                    Content::File { .. } => sizes::FILE,
                    Content::Media { bytes, .. } => {
                        let aspect = image_aspect(bytes).unwrap_or(4. / 3.);
                        let w = sizes::IMAGE_WIDTH;
                        (w, (w as f32 / aspect).clamp(120., 480.) as u16)
                    }
                    Content::Page { .. } => sizes::PAGE,
                };
                (kind, title, size)
            }
        };
        if title.len() > NAME_LIMIT {
            return Err(Error::Invalid);
        }
        let id = self.id();
        let revision = self.revision + 1;
        let place = self.current(scope)?;
        let parent = origin.parent().filter(|p| place.cards.contains_key(p));
        let group = match parent.and_then(|p| place.cards.get(&p)) {
            Some(p) => p.group,
            None => id,
        };
        Self::relayout(place);
        let rect = place
            .layout
            .open(id, parent, Point::new(size.0 as f32, size.1 as f32))
            .map_err(|_| Error::Invalid)?;
        // Opening beside a card may slide whole groups aside; keep their places.
        for g in place.layout.groups() {
            for c in &g.cards {
                if let Some(card) = place.cards.get_mut(&c.id) {
                    let b = Bounds::from_rect(c.rect);
                    if card.bounds != b {
                        card.bounds = b;
                        card.changed = revision;
                    }
                }
            }
        }
        place.groups.entry(group).or_insert_with(|| Group {
            id: group,
            name: title.clone(),
        });
        place.cards.insert(
            id,
            Card {
                id,
                kind,
                title,
                origin,
                group,
                bounds: Bounds::from_rect(rect),
                placed_by: PlacedBy::System,
                open: false,
                changed: revision,
            },
        );
        place.workspace.changed = revision;
        Ok(id)
    }
}

fn image_aspect(bytes: &[u8]) -> Option<f32> {
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    (h > 0).then(|| w as f32 / h as f32)
}

impl Store for Memory {
    fn snapshot(&self, scope: Scope) -> Result<Snapshot, Error> {
        let mut spaces = self.spaces.clone();
        spaces.sort_by_key(|s| s.order);
        let active = self
            .order
            .get(&scope.space)
            .ok_or(Error::Missing)?
            .iter()
            .filter_map(|id| self.places.get(id))
            .map(|p| p.workspace.clone())
            .collect();
        let canvas = match scope.workspace {
            Some(id) => {
                let p = self.places.get(&id).ok_or(Error::Missing)?;
                Some(Canvas {
                    workspace: p.workspace.clone(),
                    cards: p.cards.values().cloned().collect(),
                    groups: p.groups.values().cloned().collect(),
                    connections: vec![],
                })
            }
            None => None,
        };
        let mut apps = self.apps.clone();
        apps.sort_by_key(|a| a.order);
        Ok(Snapshot {
            revision: self.revision,
            spaces,
            active,
            apps,
            canvas,
        })
    }

    fn submit(
        &mut self,
        scope: Scope,
        expected: Revision,
        intent: Intent,
    ) -> Result<Operation, Error> {
        if expected != self.revision {
            return Err(Error::Conflict);
        }
        if !self.spaces.iter().any(|s| s.id == scope.space) {
            if let Intent::SaveSpace(s) = &intent {
                if s.id != scope.space {
                    return Err(Error::Invalid);
                }
            } else {
                return Err(Error::Missing);
            }
        }
        let revision = self.revision + 1;
        let mut workspace = scope.workspace;
        let mut changes = vec![];
        match intent {
            Intent::SaveSpace(s) => {
                if !bounded(&s.name, NAME_LIMIT) {
                    return Err(Error::Invalid);
                }
                changes.push(Change::Space(s.id));
                match self.spaces.iter_mut().find(|x| x.id == s.id) {
                    Some(x) => *x = s,
                    None => {
                        self.order.entry(s.id).or_default();
                        self.spaces.push(s);
                    }
                }
            }
            Intent::Today => {
                let id = match self.today_of(scope.space) {
                    Some(id) => id,
                    None => self.workspace(scope.space, String::new(), Some(self.today.clone())),
                };
                workspace = Some(id);
                changes.push(Change::Workspace(id));
            }
            Intent::CreateWorkspace(name) => {
                if !name.is_empty() && !bounded(&name, NAME_LIMIT) {
                    return Err(Error::Invalid);
                }
                let id = self.workspace(scope.space, name.trim().to_owned(), None);
                workspace = Some(id);
                changes.push(Change::Workspace(id));
            }
            Intent::Enter => {
                let p = self.current(scope)?;
                changes.push(Change::Workspace(p.workspace.id));
            }
            Intent::RenameWorkspace(name) => {
                if !bounded(&name, NAME_LIMIT) {
                    return Err(Error::Invalid);
                }
                let p = self.current(scope)?;
                if p.workspace.day.is_some() {
                    return Err(Error::Invalid);
                }
                p.workspace.name = name.trim().to_owned();
                changes.push(Change::Workspace(p.workspace.id));
            }
            Intent::Camera(camera) => {
                if camera.zoom_milli == 0 {
                    return Err(Error::Invalid);
                }
                let p = self.current(scope)?;
                p.workspace.camera = camera;
                changes.push(Change::Workspace(p.workspace.id));
            }
            Intent::Open { content, origin } => {
                let id = self.open(scope, content, origin)?;
                let w = scope.workspace.ok_or(Error::Missing)?;
                changes.push(Change::Card(w, id));
            }
            Intent::Place { card, bounds, by } => {
                if !bounds.valid() {
                    return Err(Error::Invalid);
                }
                let p = self.current(scope)?;
                let c = p.cards.get_mut(&card).ok_or(Error::Missing)?;
                if c.placed_by == PlacedBy::Person && by == PlacedBy::System {
                    return Err(Error::Missing);
                }
                c.bounds = bounds;
                c.placed_by = by;
                c.changed = revision;
                changes.push(Change::Card(p.workspace.id, card));
            }
            Intent::SetOpen(card, open) => {
                let p = self.current(scope)?;
                let c = p.cards.get_mut(&card).ok_or(Error::Missing)?;
                c.open = open;
                c.changed = revision;
                changes.push(Change::Card(p.workspace.id, card));
            }
            Intent::PageChanged { card, url, title } => {
                if !bounded(&url, 8192) || title.len() > 4096 {
                    return Err(Error::Invalid);
                }
                let p = self.current(scope)?;
                let w = p.workspace.id;
                let c = p.cards.get_mut(&card).ok_or(Error::Missing)?;
                let CardKind::Page(page) = c.kind else {
                    return Err(Error::Missing);
                };
                if !title.trim().is_empty() {
                    c.title = title;
                }
                c.changed = revision;
                self.content.insert(page, Content::Page { url });
                changes.push(Change::Card(w, card));
            }
            Intent::Remove(card) | Intent::UndoRemove(card) => {
                let remove = matches!(intent, Intent::Remove(_));
                let p = self.current(scope)?;
                let (from, to) = if remove {
                    (&mut p.cards, &mut p.removed)
                } else {
                    (&mut p.removed, &mut p.cards)
                };
                let mut c = from.remove(&card).ok_or(Error::Missing)?;
                c.changed = revision;
                to.insert(card, c);
                changes.push(Change::Card(p.workspace.id, card));
            }
            Intent::SaveApp(app) => {
                if !bounded(&app.title, NAME_LIMIT) || url::Url::parse(&app.url).is_err() {
                    return Err(Error::Invalid);
                }
                changes.push(Change::App(app.id));
                match self.apps.iter_mut().find(|a| a.id == app.id) {
                    Some(a) => *a = app,
                    None => self.apps.push(app),
                }
            }
            Intent::ImportMedia { name, bytes } => {
                if !bounded(&name, NAME_LIMIT) || bytes.len() > MEDIA_LIMIT {
                    return Err(Error::Invalid);
                }
                let id = self.id();
                self.content.insert(
                    id,
                    Content::Media {
                        name,
                        bytes: bytes.into(),
                    },
                );
                changes.push(Change::Resource(id));
            }
            Intent::CreateObject(draft) => {
                let content = match draft {
                    Draft::Note { text } if text.len() <= TEXT_LIMIT => Content::Note { text },
                    Draft::File { name, bytes } if bounded(&name, NAME_LIMIT) => {
                        Content::File { name, bytes }
                    }
                    _ => return Err(Error::Invalid),
                };
                let id = self.id();
                self.content.insert(id, content);
                changes.push(Change::Resource(id));
            }
            Intent::EditNote { note, text } => {
                if text.len() > TEXT_LIMIT {
                    return Err(Error::Invalid);
                }
                match self.content.get_mut(&note) {
                    Some(Content::Note { text: old }) => *old = text,
                    _ => return Err(Error::Missing),
                }
                changes.push(Change::Resource(note));
            }
            Intent::Reorder { workspace: id, to } => {
                let list = self.order.get_mut(&scope.space).ok_or(Error::Missing)?;
                let from = list.iter().position(|w| *w == id).ok_or(Error::Missing)?;
                let today = self.today_of(scope.space);
                let list = self.order.get_mut(&scope.space).ok_or(Error::Missing)?;
                if Some(id) == today {
                    return Err(Error::Invalid);
                }
                list.remove(from);
                let floor = usize::from(today.is_some());
                list.insert(to.clamp(floor, list.len()), id);
                changes.push(Change::Workspace(id));
            }
            // Previews keep every workspace and every card where it is.
            Intent::RemoveWorkspace(_) | Intent::UndoRemoveWorkspace(_) | Intent::Move { .. } => {
                return Err(Error::Invalid);
            }
        }
        self.revision = revision;
        Ok(Operation {
            revision,
            workspace,
            changes,
        })
    }

    fn content(&self, kind: CardKind) -> Option<Content> {
        let (CardKind::Page(id)
        | CardKind::Note(id)
        | CardKind::Image(id)
        | CardKind::Search(id)
        | CardKind::File(id)) = kind;
        self.content.get(&id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_child_page_joins_its_opener_and_a_removed_card_comes_back() {
        let mut m = Memory::new("2026-12-16");
        let space = m.spaces[0].id;
        let mut scope = Scope {
            space,
            workspace: None,
        };
        let op = m.submit(scope, 0, Intent::Today).unwrap();
        scope.workspace = op.workspace;
        let page = |m: &mut Memory, origin| {
            let r = m.revision;
            let op = m
                .submit(
                    scope,
                    r,
                    Intent::Open {
                        content: Open::Page {
                            url: "https://example.com/".into(),
                            title: String::new(),
                        },
                        origin,
                    },
                )
                .unwrap();
            match op.changes[..] {
                [Change::Card(_, id)] => id,
                _ => panic!("{op:?}"),
            }
        };
        let first = page(&mut m, Origin::Field);
        let child = page(&mut m, Origin::Card(first));
        let canvas = m.snapshot(scope).unwrap().canvas.unwrap();
        assert_eq!(canvas.groups.len(), 1);
        assert_eq!(canvas.card(child).unwrap().group, first);
        assert_ne!(
            canvas.card(child).unwrap().bounds,
            canvas.card(first).unwrap().bounds
        );
        assert_eq!(canvas.card(first).unwrap().title, "example.com");
        let r = m.revision;
        m.submit(scope, r, Intent::Remove(first)).unwrap();
        assert_eq!(m.snapshot(scope).unwrap().canvas.unwrap().cards.len(), 1);
        assert_eq!(
            m.submit(scope, r, Intent::UndoRemove(first)),
            Err(Error::Conflict)
        );
        m.submit(scope, r + 1, Intent::UndoRemove(first)).unwrap();
        assert_eq!(m.snapshot(scope).unwrap().canvas.unwrap().cards.len(), 2);
        let r = m.revision;
        assert_eq!(
            m.submit(scope, r, Intent::RenameWorkspace("Not today".into())),
            Err(Error::Invalid)
        );
        assert_eq!(
            m.submit(scope, r, Intent::CreateWorkspace(" \n ".into())),
            Err(Error::Invalid)
        );
    }
}
