//! Geometry and display helpers for the host's immutable values.
use std::{cell::Cell, sync::Arc};
use zephium_canvas_model::Rect;
pub use zephium_core::product::{
    Bounds, Camera, Card, CardId, CardKind, Destination, Error, Group, GroupId, Intent, Open,
    Origin, PlacedBy, ResourceId, Revision, SpaceId, Workspace, WorkspaceId,
};
use zephium_host::contract::{self, CanvasView, Frame, Target, Ticket, WorkspaceRow};
pub use zephium_host::contract::{Ask, Writer};
/// Sizes of new cards on the canvas, in world pixels.
pub mod sizes {
    /// The title strip above a page's picture.
    pub const STRIP: f32 = 34.;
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

pub(crate) trait Title {
    fn title(&self) -> &str;
}
fn title<'a>(name: &'a str, today: bool, hint: Option<&'a str>) -> &'a str {
    if !name.is_empty() {
        name
    } else if today {
        "Today"
    } else {
        hint.unwrap_or_default()
    }
}
impl Title for Workspace {
    fn title(&self) -> &str {
        title(&self.name, self.day.is_some(), self.hint.as_deref())
    }
}
impl Title for WorkspaceRow {
    fn title(&self) -> &str {
        title(&self.name, self.day.is_some(), self.hint.as_deref())
    }
}

pub(crate) trait CanvasGroups {
    fn canvas_groups(&self) -> Vec<(&Group, Vec<&Card>)>;
}
impl CanvasGroups for CanvasView {
    fn canvas_groups(&self) -> Vec<(&Group, Vec<&Card>)> {
        let mut rows = std::collections::HashMap::<_, Vec<&Card>>::new();
        for card in self.cards.iter() {
            rows.entry(card.group).or_default().push(card);
        }
        let mut groups: Vec<_> = self
            .groups
            .iter()
            .filter_map(|g| {
                let mut cards = rows.remove(&g.id)?;
                cards.sort_by(|a, b| reading(a.bounds, b.bounds));
                Some((g, cards))
            })
            .collect();
        groups.sort_by(|a, b| reading(a.1[0].bounds, b.1[0].bounds));
        groups
    }
}

pub struct Product {
    pub launching: bool,
    pub restore: Option<Option<CardId>>,
    pub link: contract::Window,
    pub(crate) state: Arc<Frame>,
    pub(crate) placing: std::collections::HashMap<(WorkspaceId, CardId), (Ticket, Bounds)>,
    /// Those of them that only became higher, where they stand.
    pub(crate) grows: std::collections::HashMap<CardId, Ticket>,
    /// Where pages lie because of the search they were opened from. The store
    /// keeps the place they have without it.
    pub(crate) seats: std::collections::HashMap<CardId, Bounds>,
    pub(crate) camera: Cell<Option<(WorkspaceId, Ticket, Camera)>>,
    pub(crate) requested: Cell<Option<WorkspaceId>>,
    pub(crate) previews:
        indexmap::IndexMap<WorkspaceId, Option<Box<zephium_core::product::Canvas>>>,
}
impl Product {
    pub async fn connect(profile: &zephium_host::cards::Profile) -> Result<(Self, Writer), Error> {
        Self::restore(profile, None, None, None).await
    }
    pub async fn restore(
        profile: &zephium_host::cards::Profile,
        slot: Option<u8>,
        scope: Option<zephium_core::product::Scope>,
        camera: Option<Camera>,
    ) -> Result<(Self, Writer), Error> {
        let (link, writer) = contract::Window::restore(profile, slot, scope, camera).await?;
        Ok((
            Self {
                launching: false,
                restore: None,
                state: link.current().clone(),
                link,
                placing: Default::default(),
                grows: Default::default(),
                seats: Default::default(),
                camera: Cell::new(None),
                requested: Cell::new(None),
                previews: Default::default(),
            },
            writer,
        ))
    }
    pub fn scope(&self) -> (zephium_core::product::Scope, Revision) {
        (self.state.canvas.scope, self.state.revision)
    }
    pub fn address(&self, id: CardId) -> Option<&str> {
        self.state.canvas.addresses.get(&id).map(String::as_str)
    }
    pub fn unsaved(&self, c: &Card) -> bool {
        self.pending_for(c, true)
    }

    /// Saving a reading position in the background doesn't change the card's label.
    pub(crate) fn unsaved_edits(&self, c: &Card) -> bool {
        self.pending_for(c, false)
    }

    fn pending_for(&self, c: &Card, include_position: bool) -> bool {
        self.state.pending.entries.iter().any(|e| match &e.target {
            Target::Cards(ids) => ids.contains(&c.id),
            Target::Note(id) => c.kind == CardKind::Note(*id),
            Target::Page(id) => include_position && c.kind == CardKind::Page(*id),
            Target::Draft(place) => place.page == Some(c.id),
            _ => false,
        }) || self
            .placing
            .contains_key(&(self.state.canvas.workspace.id, c.id))
    }
    pub(crate) fn show_placing(&mut self) {
        let view = &self.state.canvas;
        let stored = &self.link.current().canvas;
        let same = stored.scope == view.scope;
        let place = |c: &Card| {
            let moved = self.placing.get(&(view.workspace.id, c.id));
            let moved = moved.filter(|(ticket, _)| Some(ticket) != self.grows.get(&c.id));
            let seat = || self.seats.get(&c.id).copied();
            let kept = || stored.card(c.id).filter(|_| same).map(|c| c.bounds);
            moved.map(|(_, b)| *b).or_else(seat).or_else(kept)
        };
        let moves: Vec<(usize, Bounds)> = view
            .cards
            .iter()
            .enumerate()
            .filter_map(|(i, c)| Some((i, place(c).filter(|to| *to != c.bounds)?)))
            .collect();
        if moves.is_empty() {
            return;
        }
        let view = Arc::make_mut(&mut Arc::make_mut(&mut self.state).canvas);
        let cards = Arc::make_mut(&mut view.cards);
        for (i, bounds) in moves {
            Arc::make_mut(&mut cards[i]).bounds = bounds;
        }
    }
    pub fn piece(&self, card: CardId) -> Option<&zephium_core::product::Piece> {
        self.state.canvas.pieces.get(&card)
    }
    pub fn subject(&self, id: CardId) -> Option<&zephium_search::Subject> {
        if self.state.canvas.run_cards.contains_key(&id) {
            return None;
        }
        self.search_results(id)
    }
    pub(crate) fn search_results(&self, id: CardId) -> Option<&zephium_search::Subject> {
        self.state.canvas.searches.get(&id).map(Arc::as_ref)
    }
}
