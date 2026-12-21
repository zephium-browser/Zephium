//! The sidebar: apps, the space, its workspaces and what is in the open one.
//! What it shows is built here from the window's projection and drawn by
//! `zephium_ui::parts::sidebar`.

mod carry;
mod drag;
mod layout;
mod menus;
mod names;
mod outline;
mod peek;
mod swipe;
use layout::SideLayer;
use outline::Outline;
use swipe::Swipe;
use zephium_canvas::model::Selection;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, point, px, AnyElement, AppContext as _, Context, Div, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, RenderImage,
    ScrollHandle, SharedString, Stateful, Styled, Window, WindowControlArea,
};
use gpui_component::input::InputState;
use zephium_ui::parts::sidebar::{
    Band, Foot, FootPlace, OutlineKey, RowKey, Sidebar, SidebarActions, SidebarApp, SidebarModel,
    SidebarRow,
};
use zephium_ui::parts::{AppIcon, Lead, RunState, Turning};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use super::board::run_state as card_run;
use super::field::card_sign;
use super::menu::Subject;
use super::places::Panel;
use super::{Chrome, Place, Shell};
use crate::model::{self as m, CardId, CardKind, ResourceId, WorkspaceId};
use crate::pages::runs;
use zephium_host::contract::WorkspaceRow;

pub(super) fn agent_state(row: &runs::RunView) -> RunState {
    use zephium_core::product::TaskState;
    if row.error.is_some() {
        RunState::Failed
    } else if row.live
        && (row.state == TaskState::NeedsYou
            || row.permission.is_some()
            || row.needs_page.is_some())
    {
        RunState::Waiting
    } else if row.live {
        RunState::Working(Turning::Going)
    } else if row.state == TaskState::Done {
        RunState::Done
    } else {
        RunState::Stopped
    }
}

pub(super) use names::{chosen, NO_TITLE};
use peek::quick_look;
pub(super) use peek::Peek;
pub(super) use zephium_ui::parts::sidebar::keys;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renaming {
    Item(CardId),
    Workspace(WorkspaceId),
    Space(m::SpaceId),
}

pub struct SideState {
    pub renaming: Option<(Renaming, Entity<InputState>, gpui::Subscription)>,
    sound: Arc<std::collections::BTreeMap<ResourceId, bool>>,
    pub(super) layer: Entity<SideLayer>,
    pub(super) was_narrow: bool,
    selection: Selection,
    laid_out: bool,
    pub(super) resize: Option<Pixels>,
    pub(super) pending_width: Option<Pixels>,
    pub(super) floating: bool,
    drag: Option<drag::Drag>,
    targets: zephium_ui::parts::sidebar::DropAreas,
    outline: Outline,
    expanded_run: Option<RowKey>,
    swipe: Swipe,
    swipe_frame: bool,

    dropped: bool,
    pub pinned: Option<WorkspaceId>,
    previewing: Option<u128>,
    warm: Option<std::time::Instant>,
    /// The keyboard's place while the sidebar has it.
    pub focus: FocusHandle,
    cursor: Option<RowKey>,
    pub(super) list: ScrollHandle,
    /// What was last scrolled into view, so the person can scroll away.
    revealed: Rc<std::cell::Cell<Option<RowKey>>>,
    /// A workspace to rename once the window has moved into it.
    rename_on_arrival: Option<WorkspaceId>,
    /// How often the person's menu was asked for by key.
    pub person_asked: usize,
    /// The apps' icons, each made once from its picture.
    icons: RefCell<crate::media::Cache<ResourceId, (Arc<RenderImage>, AppIcon), { 1 << 20 }>>,
}

impl SideState {
    // A camera move also notifies the canvas. Only a new selection changes the rows.
    pub(super) fn follow_selection(&mut self, selection: &Selection) -> bool {
        if selection.focus == self.selection.focus && selection.ids == self.selection.ids {
            return false;
        }
        self.selection.clone_from(selection);
        true
    }

    pub(super) fn new(
        cx: &mut Context<Shell>,
        choices: zephium_core::preferences::PreferenceValue,
    ) -> Self {
        let focus = cx.focus_handle();
        let owner = cx.weak_entity();
        let layer = cx.new(|_| SideLayer(owner));
        Self {
            renaming: None,
            sound: Default::default(),
            layer,
            selection: Selection::default(),
            laid_out: false,
            was_narrow: false,
            resize: None,
            pending_width: None,
            floating: false,
            drag: None,
            targets: Default::default(),
            outline: Outline::load(choices),
            expanded_run: None,
            swipe: Swipe::default(),
            swipe_frame: false,

            dropped: false,
            pinned: None,
            warm: None,
            previewing: None,
            focus,
            cursor: None,
            list: ScrollHandle::default(),
            person_asked: 0,
            revealed: Default::default(),
            rename_on_arrival: None,

            icons: RefCell::default(),
        }
    }
}

pub(super) fn workspace_key(id: WorkspaceId) -> RowKey {
    RowKey::Workspace(u128::from_be_bytes(id.bytes()))
}

pub(super) fn card_key(id: CardId) -> RowKey {
    RowKey::Item(OutlineKey::Record(super::canvas_id(id)))
}

impl Shell {
    pub(super) fn save_scroll(&self) {
        let offset = f32::from(-self.side.list.offset().y).round() as u32;
        if offset != self.store.state.places.sidebar_scroll {
            self.enqueue(m::Ask::SidebarScroll(offset));
        }
    }
    pub(super) fn restore_scroll(&mut self) {
        self.side.cursor = None;
        self.side.expanded_run = None;
        self.side.revealed.set(None);
        self.side.previewing = None;
        self.side.list.set_offset(point(
            px(0.),
            -px(self.store.state.places.sidebar_scroll as f32),
        ));
    }
    pub(super) fn sound_changed(&mut self) -> bool {
        let now = self.store.link.feeds().app_sound.borrow().clone();
        if Arc::ptr_eq(&self.side.sound, &now) {
            return false;
        }
        self.side.sound = now;
        true
    }
    fn side_apps(&self) -> Vec<SidebarApp> {
        let board = self.board.borrow();
        let sound = self.store.link.feeds().app_sound.borrow();
        let apps = self
            .store
            .state
            .places
            .apps
            .iter()
            .enumerate()
            .map(|(i, app)| {
                let site = crate::media::site(&app.url);
                SidebarApp {
                    shortcut: if i < 8 {
                        self.keys_of(&format!("tab.select.{}", i + 1))
                    } else if i + 1 == self.store.state.places.apps.len() {
                        self.keys_of("tab.select.last")
                    } else {
                        None
                    },
                    name: app.title.clone().into(),
                    icon: board.site_icon(site.as_deref().unwrap_or("")).map_or_else(
                        || {
                            self.side
                                .icons
                                .borrow_mut()
                                .get(&app.id)
                                .map(|(_, icon)| icon.clone())
                                .unwrap_or(AppIcon::Sign(Sign::Page))
                        },
                        |picture| self.app_icon(app.id, picture),
                    ),
                    selected: self
                        .open_page_id()
                        .and_then(|id| self.store.state.canvas.app(id))
                        .is_some_and(|p| p.app == app.id),
                    open: self
                        .store
                        .state
                        .canvas
                        .app_pages
                        .iter()
                        .any(|p| p.app == app.id && p.open),
                    sound: sound.get(&app.id) == Some(&true),
                    key: u128::from_be_bytes(app.id.bytes()),
                    news: false,
                }
            });
        apps.collect()
    }

    fn app_icon(&self, app: ResourceId, picture: Arc<RenderImage>) -> AppIcon {
        let mut icons = self.side.icons.borrow_mut();
        match icons.get(&app) {
            Some((of, icon)) if Arc::ptr_eq(of, &picture) => icon.clone(),
            _ => {
                let icon = AppIcon::drawn(picture.clone());
                let size = crate::media::bytes(&picture);
                icons.insert(app, (picture, icon.clone()), size, drop);
                icon
            }
        }
    }

    fn workspace_row(
        &self,
        workspace: &WorkspaceRow,
        name: SharedString,
        run: Option<RunState>,
    ) -> SidebarRow {
        let here = Some(workspace.id) == self.workspace();
        let day = workspace.day;
        let lead = if day.is_some() {
            Lead::Sign(Sign::Today)
        } else {
            self.workspace_lead(workspace)
        };
        let mut row = SidebarRow::new(workspace_key(workspace.id), name, lead);
        row.moves = day.is_none();
        row.described = day.is_none() && workspace.name.is_empty();
        row.strong = here;
        row.run = run;
        row.end = day.and_then(|day| short_day(&day.to_string()));
        row
    }

    fn outline_rows(&self, ids: &[CardId]) -> Vec<SidebarRow> {
        let canvas = &self.store.state.canvas;
        let cards = (ids.len() > outline::SHORT).then(|| {
            canvas
                .cards
                .iter()
                .map(|c| (c.id, c.as_ref()))
                .collect::<HashMap<_, _>>()
        });
        ids.iter()
            .filter_map(|&id| {
                let card = canvas.run_cards.get(&id).or_else(|| match &cards {
                    Some(index) => index.get(&id).copied(),
                    None => canvas.card(id),
                })?;
                let mut row = self.card_row(card);
                row.moves = true;
                if let CardKind::AgentSession(run) = card.kind {
                    row.kind = "agent";
                    if let Some(view) = self.store.state.runs.entries.get(&run)
                        && view.key.scope() == canvas.scope
                    {
                        row.lead = Lead::Run(agent_state(view));
                    }
                }
                Some(row)
            })
            .collect()
    }

    fn tab_tree(&self, workspace: &mut SidebarRow, cx: &gpui::App) {
        let spine = &self.search.read(cx).spine;
        let rows = &mut workspace.inside;
        // Reviewing an answer clears its attention flag. Keep the current
        // run and its pages reachable until the person leaves it.
        if let Some(active) = spine.active
            && let Some(chapter) = spine.rows.iter().find(|r| {
                r.is_agent() && (r.run.requests.contains(&active) || r.run.pages.contains(&active))
            })
        {
            let target = chapter.target(None);
            if !rows.iter().any(|r| r.key == card_key(target))
                && let Some(mut head) = self.outline_rows(&[target]).pop()
            {
                head.moves = false;
                rows.insert(0, head);
                workspace
                    .arrow
                    .get_or_insert(!self.folded(self.store.state.canvas.workspace.id));
            }
        }
        if rows.is_empty() {
            return;
        }
        let first = self.place.card().map(card_key);
        let second = self
            .front
            .beside
            .as_ref()
            .filter(|_| !self.tiled())
            .map(|b| card_key(b.card));
        if let (Some(a), Some(b)) = (first, second)
            && a != b
            && rows.iter().any(|r| r.key == a)
            && let Some(i) = rows.iter().position(|r| r.key == b)
        {
            let mut mate = rows.remove(i);
            mate.joined = true;
            if let Some(row) = rows.iter_mut().find(|r| r.key == a) {
                row.inside.push(mate);
            }
        }
        // A search or a reviewed run needn't itself be a kept tab. Give
        // its visible children the very same heading as the canvas shelf.
        let pool: HashMap<_, _> = rows.iter().enumerate().map(|(i, r)| (r.key, i)).collect();
        let mut parents = HashMap::new();
        let mut headings = HashMap::new();
        let mut sessions = HashMap::new();
        for chapter in &spine.rows {
            let run = &chapter.run;
            let key = card_key(chapter.target(None));
            if Some(key) == second && !pool.contains_key(&key) {
                continue;
            }
            let mut shown = false;
            for child in run.pages.iter().chain(&run.requests).copied().map(card_key) {
                if pool.contains_key(&child) {
                    shown = true;
                    if child != key {
                        parents.insert(child, key);
                    }
                }
            }
            if !shown {
                continue;
            }
            if chapter.is_agent() {
                sessions.insert(key, run);
            }
            if let Some(&i) = pool.get(&key) {
                rows[i].name = chapter.name.clone();
            } else {
                let mut head = SidebarRow::new(key, chapter.name.clone(), Lead::Sign(chapter.sign));
                if chapter.is_agent() {
                    head.kind = "agent";
                    if let Some(row) = self.outline_rows(&[chapter.target(None)]).pop() {
                        head.lead = row.lead;
                    }
                }
                headings.insert(key, head);
            }
        }
        let mut groups = indexmap::IndexMap::new();
        for row in rows.drain(..) {
            let key = parents.get(&row.key).copied().unwrap_or(row.key);
            let group = groups
                .entry(key)
                .or_insert_with(|| (headings.remove(&key), Vec::new()));
            if key == row.key {
                group.0 = Some(row);
            } else {
                group.1.push(row);
            }
        }
        for (head, mut children) in groups.into_values() {
            if let Some(mut head) = head {
                if let Some(run) = sessions.get(&head.key) {
                    // Follow-ups share one destination. Only materialize the
                    // run's other pages while its disclosure is open.
                    children.retain(|row| row.kind != "agent");
                    let pages = || {
                        run.pages
                            .iter()
                            .copied()
                            .filter(|id| Some(card_key(*id)) != second)
                    };
                    let count = pages().count();
                    if count > 0 {
                        let open = self.side.expanded_run == Some(head.key);
                        head.arrow = Some(open);
                        head.end = Some(if count == 1 {
                            "1 page".into()
                        } else {
                            format!("{count} pages").into()
                        });
                        if open {
                            let missing: Vec<_> = pages()
                                .filter(|id| !pool.contains_key(&card_key(*id)))
                                .collect();
                            for mut page in self.outline_rows(&missing) {
                                // Visiting a page still goes through open_card,
                                // including the host hand-off for anonymous pages.
                                page.moves = false;
                                if let RowKey::Item(OutlineKey::Record(id)) = page.key {
                                    page.selected = self.place == Place::Canvas
                                        && self.side.selection.ids.contains(&id);
                                    page.chosen = self.front_card() == Some(id.into());
                                }
                                children.push(page);
                            }
                        } else {
                            head.chosen |= children.iter().any(|r| r.chosen);
                            head.selected |= children.iter().any(|r| r.selected);
                            children.clear();
                        }
                    }
                }
                head.inside.extend(children);
                rows.push(head);
            } else {
                rows.extend(children);
            }
        }
    }

    pub(super) fn card_row(&self, card: &m::Card) -> SidebarRow {
        let board = self.board.borrow();
        let id = card.id;
        let face = board.faces.get(&id);
        let site = face
            .and_then(|face| face.site.clone())
            .or_else(|| self.store.address(id).and_then(crate::media::site));
        let title = face
            .map(|face| face.title.to_string())
            .filter(|title| !title.trim().is_empty())
            .or_else(|| (!card.title.trim().is_empty()).then(|| card.title.clone()));
        let (title, described) = match (title, &card.kind) {
            (Some(title), CardKind::Note(_)) if title == "Note" => ("Empty note".into(), true),
            (Some(title), _) => (title, false),
            (None, CardKind::Note(_)) => ("Empty note".into(), true),
            (None, CardKind::Page(_)) => (
                site.as_ref()
                    .map_or_else(|| "Page".into(), ToString::to_string),
                true,
            ),
            (None, CardKind::Answer(_)) => ("Answer".into(), true),
            (None, CardKind::AgentSession(_)) => ("Agent".into(), true),
            (None, _) => ("File".into(), true),
        };
        let run = board.runs.get(&id).map(|(state, _)| card_run(*state));
        // An agent at work leads with its state; once done, the card is
        // itself again.
        let lead = match run.filter(|run| *run != RunState::Done) {
            Some(run) => Lead::Run(run),
            None => board
                .icon(id, site.as_deref())
                .map_or(Lead::Sign(card_sign(&card.kind)), Lead::Picture),
        };
        let name = if self.store.unsaved(card) {
            format!("Unsaved · {title}")
        } else {
            title
        };
        let mut row = SidebarRow::new(card_key(id), name, lead);
        row.described = described;
        if self.page_state(id).is_some_and(|p| p.audible) {
            row.lead = Lead::Sign(Sign::Sound);
        }
        row.kind = match card.kind {
            CardKind::Page(_) => "page",
            CardKind::Note(_) => "note",
            CardKind::Task(_) => "task",
            CardKind::Image(_) | CardKind::Piece(_) => "picture",
            CardKind::File(_) => "file",
            CardKind::Answer(_) => "answer",
            _ => "card",
        };
        row
    }

    /// Everything the sidebar shows, as plain values.
    pub(super) fn sidebar_model(&self, window: &Window, cx: &gpui::App) -> SidebarModel {
        let places = &self.store.state.places;
        let runs = self.workspace_runs();
        let selection = &self.side.selection;
        let active = self.front_card().or_else(|| {
            selection
                .focus
                .filter(|id| selection.ids.contains(id))
                .map(CardId::from)
        });
        let rows = self.workspace_names().map(|(workspace, name)| {
            let run = runs.get(&workspace.id).copied();
            let mut row = self.workspace_row(workspace, name, run);
            if Some(workspace.id) == self.workspace() {
                self.fill_outline(&mut row, workspace.id, active);
                for child in &mut row.inside {
                    if let RowKey::Item(OutlineKey::Record(id)) = child.key {
                        child.selected = self.place == Place::Canvas && selection.ids.contains(&id);
                        child.chosen = self.front_card() == Some(id.into());
                    }
                }
                self.tab_tree(&mut row, cx);
            }
            row
        });
        let mut rows: Vec<_> = rows.collect();
        self.distinguish(&mut rows, &places.active);
        let space = places
            .spaces
            .iter()
            .find(|space| space.id == self.store.state.places.space);
        let current = self.workspace();
        let keyboard = self.side.focus.is_focused(window) && window.last_input_was_keyboard();
        let (person, face) = self.whose();
        let mut model = SidebarModel {
            // The person's apps stay with the person.
            apps: if self.store.link.private {
                Vec::new()
            } else {
                self.side_apps()
            },
            space: match space {
                _ if self.store.link.private => "Private".into(),
                Some(space) => space.name.clone().into(),
                None => "".into(),
            },
            rows,
            current: current.map(|w| u128::from_be_bytes(w.bytes())),
            foot: Foot {
                needs_you: self.waiting(),
                tasks: self.task_count(),
                open: self.places.open.and_then(|panel| match panel {
                    Panel::Needs => Some(FootPlace::NeedsYou),
                    Panel::Tasks => Some(FootPlace::Tasks),
                    Panel::Notes => Some(FootPlace::Notes),
                    Panel::Time => Some(FootPlace::Time),
                    Panel::Knows => Some(FootPlace::System),
                    // From the person's menu, and nowhere else in the sidebar.
                    Panel::Agent
                    | Panel::Brief
                    | Panel::Settings
                    | Panel::History
                    | Panel::Bookmarks
                    | Panel::Downloads => None,
                }),
                person,
                face,
                alone: self.store.link.private,
            },
            cursor: self.side.cursor.filter(|_| keyboard),
            menu: match self.menu_subject(cx) {
                Some(Subject::Row(key)) => Some(key),
                _ => None,
            },
            renaming: self
                .side
                .renaming
                .as_ref()
                .and_then(|(what, _, _)| match what {
                    Renaming::Workspace(w) => Some(workspace_key(*w)),
                    Renaming::Space(_) => None,
                    Renaming::Item(id) => Some(card_key(*id)),
                }),
            private: self.store.link.private,
            hide_keys: self.shortcut("sidebar.toggleCompact"),
            new_keys: None,
        };
        // One thing is chosen: what the window shows, or else where you are.
        if self.places.open.is_some() || model.apps.iter().any(|app| app.selected) {
            model.rows.iter_mut().for_each(unchoose);
        } else if model.chosen().is_none()
            && let Some(key) = current.map(workspace_key)
            && let Some(row) = model.rows.iter_mut().find(|row| row.key == key)
        {
            row.chosen = true;
        }
        model
    }

    pub(super) fn render_sidebar(
        &mut self,
        well: gpui::Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        #[cfg(any(test, feature = "measure"))]
        crate::shell::bench::SIDE.with(|n| n.set(n.get() + 1));

        if let Some(w) = self.side.rename_on_arrival
            && Some(w) == self.workspace()
        {
            self.rename_workspace(w, window, cx);
        }
        let width = self.side_width();
        let floating = self.side.floating && self.sidebar.target() == 0.;
        let edge = if floating { width } else { well.left() };
        let slot = div()
            .id("sidebar-slot")
            .on_scroll(cx.listener(Self::swipe_space))
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .w(edge)
            .overflow_hidden();
        if !floating && self.sidebar.value() <= 0. {
            self.side.swipe.hide();
            self.side.laid_out = false;
            return self.edge_sensor(window, cx);
        }
        let slot = if floating {
            slot.child(zephium_ui::parts::covers("floating-sidebar", window, cx))
        } else {
            slot
        };
        let slot = self
            .side_surface(slot, floating, cx)
            .child(self.track_pointer(cx));
        self.prepare_neighbours(cx);
        let mut model = self.sidebar_model(window, cx);
        let lifted = self.carrying(&mut model, window, cx);
        let list = self.side.list.clone();
        let revealed = self.side.revealed.clone();
        if !self.side.laid_out {
            self.side.laid_out = true;
            window.on_next_frame({
                let layer = self.side.layer.downgrade();
                move |_, cx| {
                    if let Some(layer) = layer.upgrade() {
                        cx.notify(layer.entity_id());
                    }
                }
            });
        }
        let focused = self
            .side
            .selection
            .focus
            .map(|id| RowKey::Item(OutlineKey::Record(id)));
        let reveal = move |model: &SidebarModel| {
            let selected = focused.filter(|&key| {
                model
                    .rows
                    .iter()
                    .filter(|row| row.arrow == Some(true))
                    .any(|row| row.inside.iter().any(|r| r.key == key && r.selected))
            });
            let seen = model.cursor.or(selected).or_else(|| model.chosen());
            if seen != revealed.get() && list.bounds().size.height > px(0.) {
                revealed.set(seen);
                if let Some(key) = seen {
                    model.reveal(key, &list);
                }
            }
        };
        reveal(&model);
        let editor = model.renaming.and_then(|key| match key {
            RowKey::Workspace(w) => self.editor(Renaming::Workspace(w.into()), cx),
            RowKey::Item(OutlineKey::Record(id)) => self.editor(Renaming::Item(id.into()), cx),
            RowKey::Item(_) => None,
        });
        let space_editor = self.editor(Renaming::Space(self.store.state.places.space), cx);
        let download = self
            .downloads_line(cx)
            .map(|line| line.set_in().into_any_element());
        let marks = self.space_marks(cx);
        let download = (download.is_some() || marks.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .children(download)
                .children(marks)
                .into_any_element()
        });
        let agents = self.working_agents(&model, cx);
        let sidebar = Sidebar::new(model, self.sidebar_actions(cx))
            .width(width, self.side_icons_only())
            .slide(self.swipe_offset(), self.neighbour(), self.reduce())
            .agents(agents)
            .over_foot(download)
            .editor(editor)
            .space_editor(space_editor)
            .space_mark(self.space_mark())
            .space_menu((!self.store.link.private).then(|| self.space_menu(cx)))
            .person_menu(self.person_menu(cx))
            .person_asked(self.side.person_asked)
            .list(&self.side.list)
            .focus(&self.side.focus)
            .band(match self.chrome {
                Chrome::Mac => Band::Mac,
                Chrome::Windows => Band::Windows,
            });
        let pinned = self.side.pinned.map(|w| {
            let peek = self.peek(w);
            gpui::deferred(
                gpui::anchored()
                    .snap_to_window()
                    .position(point(edge, well.top() + well.size.height / 3.))
                    .child(quick_look(&peek, cx)),
            )
        });
        // It slides out with its edge rather than being cut by it.
        slot.child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(edge - width)
                .child(sidebar),
        )
        .children((!floating && !self.narrow_side()).then(|| self.grip(cx)))
        .children(pinned)
        .children(lifted)
        .into_any_element()
    }

    /// The host cache is ordered by last update, including replays of old turns.
    /// Card IDs keep the visible threads still while their status changes.
    pub(super) fn workspace_agents(&self) -> Vec<(CardId, Arc<runs::RunView>)> {
        let state = &self.store.state;
        let mut rows = Vec::new();
        if !self.store.link.private && !state.runs.entries.is_empty() {
            for card in state.canvas.run_cards.values() {
                if let CardKind::AgentSession(run) = card.kind
                    && let Some(view) = state.runs.entries.get(&run)
                    && view.key.scope() == state.canvas.scope
                {
                    rows.push((card.id, view.clone()));
                }
            }
            rows.sort_unstable_by_key(|(id, _)| std::cmp::Reverse(*id));
        }
        rows
    }

    fn working_agents(&self, model: &SidebarModel, cx: &Context<Self>) -> Option<AnyElement> {
        use gpui::StatefulInteractiveElement as _;
        use zephium_ui::parts::{ListRow, RunMark, TabRow, Typed as _};
        use zephium_ui::tokens::{space, text, ActiveLook as _};
        let mut agents = self.workspace_agents();
        if agents.is_empty() {
            return None;
        }
        agents.sort_by_key(|(_, r)| match agent_state(r) {
            RunState::Waiting => 0,
            RunState::Working(_) => 1,
            _ => 2,
        });
        let mut threads = std::collections::HashSet::new();
        let visible: std::collections::HashSet<_> = model.keys().into_iter().collect();
        for (id, row) in &agents {
            if visible.contains(&card_key(*id)) {
                threads.insert(row.thread);
            }
        }
        agents.retain(|(_, row)| threads.insert(row.thread) && (row.live || row.error.is_some()));
        if agents.is_empty() {
            return None;
        }
        let compact = self.side_icons_only();
        let title = (!compact).then(|| {
            div()
                .px(space::s12())
                .py(space::s4())
                .step(text::caption())
                .text_color(cx.look().ink.secondary)
                .child(format!("Agents · {}", agents.len()))
        });
        let active = self
            .search
            .read(cx)
            .spine
            .active
            .filter(|_| self.place == Place::Canvas && self.places.open.is_none());
        let rows = agents.into_iter().map(|(card, row)| {
            let state = agent_state(&row);
            let name = row
                .words
                .split_whitespace()
                .take(8)
                .collect::<Vec<_>>()
                .join(" ");
            let status = super::connect::agent::doing(&row);
            let id = SharedString::from(format!("agent-{card}"));
            let press = self.on_shell(cx, move |s, w, cx| s.visit_run(card, w, cx));
            if compact {
                TabRow::new(id, format!("{name} · {status}"))
                    .lead(Lead::Run(state))
                    .chosen(active == Some(card))
                    .icons_only(true)
                    .on_press(press)
                    .into_any_element()
            } else {
                ListRow::new(id, name)
                    .stacked()
                    .lead(RunMark::new(state))
                    .chosen(active == Some(card))
                    .detail(status)
                    .on_press(press)
                    .into_any_element()
            }
        });
        let high = if compact {
            size::sidebar_row()
        } else {
            ListRow::stacked_height()
        };
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .children(title)
                .child(
                    div()
                        .id("live-agents")
                        .flex()
                        .flex_col()
                        .max_h(high * 3.)
                        .overflow_y_scroll()
                        .children(rows),
                )
                .into_any_element(),
        )
    }

    fn sidebar_actions(&self, cx: &mut Context<Self>) -> SidebarActions {
        type Act<T> = fn(&mut Shell, T, &mut Window, &mut Context<Shell>);
        fn hears<T: 'static>(
            cx: &Context<Shell>,
            act: Act<T>,
        ) -> Option<zephium_ui::parts::Changed<T>> {
            let shell = cx.weak_entity();
            Some(Rc::new(move |value, window, cx| {
                let _ = shell.update(cx, |this, cx| act(this, value, window, cx));
            }))
        }
        let does = |act: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let shell = cx.weak_entity();
            Some(Rc::new(move |window: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |this, cx| act(this, window, cx));
            }) as zephium_ui::parts::Handler)
        };
        let (keyed, peeked) = (cx.weak_entity(), cx.weak_entity());
        SidebarActions {
            on_app: hears(cx, |this, app, window, cx| {
                this.open_app_at(app, window, cx)
            }),
            on_new_workspace: does(Shell::create_workspace),
            on_row: hears(cx, |this, (key, clicks), window, cx| {
                this.row_clicked(key, clicks, window, cx)
            }),
            on_fold: hears(cx, |this, key, _, cx| this.fold_row(key, cx)),
            on_close: hears(cx, |this, key, w, cx| this.remove_row(key, w, cx)),
            on_menu: hears(cx, |this, (key, at), window, cx| {
                if !matches!(key, RowKey::Item(OutlineKey::Slot(_))) {
                    this.open_menu(Subject::Row(key), at, window, cx);
                }
            }),
            pickup: hears(cx, |s, (from, at), _, _| s.pickup(from, at)),
            targets: self.side.targets.clone(),
            moving: self.side.drag.as_ref().filter(|d| d.lifted).map(|d| d.from),
            over: self.side.drag.as_ref().and_then(|d| d.over),
            on_drop: hears(cx, |this, (from, to), w, cx| {
                this.drop_side(from, to, w, cx)
            }),
            on_app_menu: hears(cx, |this, (id, at), w, cx| {
                this.open_menu(Subject::App(id.into()), at, w, cx)
            }),
            on_remove_app: hears(cx, |s, id, w, cx| s.remove_app(id.into(), w, cx)),
            on_hide: does(|this, _, cx| this.toggle_sidebar(cx)),
            on_foot: hears(cx, |this, place, _, cx| {
                let panel = match place {
                    FootPlace::NeedsYou => Panel::Needs,
                    FootPlace::Tasks => Panel::Tasks,
                    FootPlace::Notes => Panel::Notes,
                    FootPlace::Time => Panel::Time,
                    FootPlace::System => Panel::Knows,
                };
                this.show_panel(Some(panel), cx);
            }),
            on_key: Some(Rc::new(move |event, window, cx| {
                let _ = keyed.update(cx, |this, cx| this.sidebar_key(event, window, cx));
            })),
            preview_change: hears(cx, |s, (id, open), _, cx| {
                if open {
                    s.side.previewing = Some(id);
                } else if s.side.previewing == Some(id) {
                    s.side.previewing = None;
                    s.side.warm = Some(cx.background_executor().now());
                }
                gpui::App::notify(cx, s.side.layer.entity_id());
            }),
            warm: self.side.previewing.is_some()
                || self.side.warm.is_some_and(|then| {
                    cx.background_executor()
                        .now()
                        .saturating_duration_since(then)
                        < zephium_ui::motion::MENU_IN
                }),
            page_peek: Some({
                let owner = cx.weak_entity();
                Rc::new(move |id, _, cx| {
                    let Some(shell) = owner.upgrade() else {
                        return div().into_any_element();
                    };
                    let s = shell.read(cx);
                    s.page_peek(id.into(), cx)
                })
            }),
            peek: Some(Rc::new(move |id, _, cx| {
                let Some(shell) = peeked.upgrade() else {
                    return div().into_any_element();
                };
                let peek = shell.read(cx).peek(id.into());
                quick_look(&peek, cx)
            })),
        }
    }

    fn row_clicked(
        &mut self,
        key: RowKey,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.side.cursor = Some(key);
        self.side.rename_on_arrival = None;
        match key {
            RowKey::Workspace(id) if clicks >= 2 => self.rename_workspace(id.into(), window, cx),
            RowKey::Workspace(id) => {
                self.switch_workspace(id.into(), window, cx);
                self.side.focus.focus(window, cx);
            }
            RowKey::Item(OutlineKey::Slot(_)) => self.fold_row(key, cx),
            RowKey::Item(OutlineKey::Record(id)) => {
                let id = CardId::from(id);
                let keys = window.modifiers();
                if self.place == Place::Canvas
                    && clicks == 1
                    && (keys.shift || keys.secondary(cx))
                    && self.card(id).is_some()
                {
                    self.canvas.update(cx, |canvas, cx| {
                        canvas.selection.select(super::canvas_id(id), true);
                        cx.notify();
                    });
                    self.side.focus.focus(window, cx);
                } else if self.store.state.canvas.row(id).is_some_and(|c| {
                    matches!(c.kind, CardKind::AgentSession(_) | CardKind::Search(_))
                }) {
                    self.visit_run(id, window, cx);
                } else if clicks >= 2 || self.place != Place::Canvas {
                    self.open_card(id, window, cx);
                } else {
                    if self.search.read(cx).spine.hidden.contains(&id) {
                        self.visit_run(id, window, cx);
                    } else {
                        self.go_to(id, cx);
                    }
                    self.side.focus.focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Arrow keys walk the outline. Return opens the focused item.
    fn sidebar_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.cancel_key(e, cx)
            || self.side.renaming.is_some()
            || !self.side.focus.is_focused(window)
        {
            return;
        }
        let model = self.sidebar_model(window, cx);
        let keys = model.keys();
        let at = self
            .side
            .cursor
            .or_else(|| model.chosen())
            .and_then(|cursor| keys.iter().position(|key| *key == cursor));
        if self.side.cursor.is_none() {
            self.side.cursor = model.chosen();
        }
        let k = &e.keystroke;
        let command = if cfg!(target_os = "macos") {
            k.modifiers.platform
        } else {
            k.modifiers.control
        };
        match k.key.as_str() {
            "down" | "up" if !command => {
                let Some(last) = keys.len().checked_sub(1) else {
                    return;
                };
                let next = match (at, k.key == "down") {
                    (None, true) => 0,
                    (None, false) => last,
                    (Some(i), true) => (i + 1).min(last),
                    (Some(i), false) => i.saturating_sub(1),
                };
                self.side.cursor = Some(keys[next]);
            }
            "f2" => match self.side.cursor.or_else(|| model.chosen()) {
                Some(RowKey::Workspace(w)) => self.rename_workspace(w.into(), window, cx),
                Some(RowKey::Item(OutlineKey::Record(id))) => {
                    self.rename_item(id.into(), window, cx)
                }
                _ => return,
            },
            "f10" if k.modifiers.shift => {
                if let Some(key) = self.side.cursor.or_else(|| model.chosen()) {
                    let bounds = self.side.list.bounds();
                    let at = at.unwrap_or_default();
                    self.open_menu(
                        Subject::Row(key),
                        point(
                            bounds.center().x,
                            bounds.top()
                                + self.side.list.offset().y
                                + size::sidebar_row() * (at + 1) as f32,
                        ),
                        window,
                        cx,
                    );
                }
            }
            "left" => {
                if let Some(key) = self.side.cursor
                    && model.row(key).is_some_and(|r| r.arrow == Some(true))
                {
                    self.fold_row(key, cx);
                } else if let Some(key @ RowKey::Item(_)) = self.side.cursor {
                    self.side.cursor = model
                        .rows
                        .iter()
                        .flat_map(|row| &row.inside)
                        .find(|row| row.inside.iter().any(|child| child.key == key))
                        .map(|row| row.key)
                        .or_else(|| self.workspace().map(workspace_key));
                }
            }
            "right" => {
                if let Some(key) = self.side.cursor {
                    if model.row(key).is_some_and(|r| r.arrow == Some(false)) {
                        self.fold_row(key, cx);
                    } else if let Some(first) = model.row(key).and_then(|r| r.inside.first()) {
                        self.side.cursor = Some(first.key);
                    } else if let RowKey::Workspace(id) = key {
                        self.switch_workspace(id.into(), window, cx);
                    }
                }
            }
            "enter" => match self.side.cursor.or_else(|| model.chosen()) {
                Some(RowKey::Workspace(w)) => self.switch_workspace(w.into(), window, cx),
                Some(key) => self.row_clicked(key, 2, window, cx),
                None => return,
            },
            "backspace" | "delete" if command => {
                if let Some(cursor) = self.side.cursor.or_else(|| model.chosen()) {
                    self.remove_row(cursor, window, cx);
                }
            }
            "escape" => {
                self.side.cursor = None;
                self.return_focus(window, cx);
            }
            letter
                if !command
                    && !k.modifiers.alt
                    && letter.chars().count() == 1
                    && letter.chars().all(char::is_alphanumeric) =>
            {
                let start = at.map_or(0, |i| i + 1);
                let letter = letter.to_lowercase();
                if let Some(&next) =
                    keys.iter()
                        .cycle()
                        .skip(start)
                        .take(keys.len())
                        .find(|&&key| {
                            model
                                .row(key)
                                .is_some_and(|row| row.name.to_lowercase().starts_with(&letter))
                        })
                {
                    self.side.cursor = Some(next);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn remove_app(&mut self, id: ResourceId, window: &mut Window, cx: &mut Context<Self>) {
        self.side.dropped = true;
        self.side.focus.focus(window, cx);
        self.enqueue(m::Ask::App(zephium_core::product::AppAction::Remove(id)));
    }

    /// Takes a row away: a workspace until undone, a card as the canvas does.
    fn remove_row(&mut self, key: RowKey, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            RowKey::Workspace(w) => self.remove_workspace(w.into(), window, cx),
            RowKey::Item(OutlineKey::Slot(_)) => {}
            RowKey::Item(OutlineKey::Record(id))
                if self.card(id.into()).is_none()
                    || !self.store.state.canvas.outline.contains(&id.into()) => {}
            RowKey::Item(OutlineKey::Record(id)) => {
                let id = CardId::from(id);
                self.side.dropped = true;
                self.remove(vec![id], window, cx);
                self.side.focus.focus(window, cx);
                self.side.cursor = None;
            }
        }
    }

    fn remove_workspace(&mut self, w: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ws) = self.store.state.places.active.iter().find(|x| x.id == w) else {
            return;
        };
        if ws.day.is_some() {
            return;
        }
        if Some(w) == self.workspace()
            && let Some(today) = self
                .store
                .state
                .places
                .active
                .iter()
                .find(|x| x.day.is_some())
                .map(|x| x.id)
        {
            self.switch_workspace(today, window, cx);
        }
        self.side.cursor = None;
        self.side.dropped = false;
        self.enqueue(m::Ask::RemoveWorkspace(w));
        self.side.focus.focus(window, cx);
        cx.notify();
    }

    /// Brings back the workspace removed last from the sidebar, when the
    /// sidebar has the keyboard. Whether it did.
    pub(super) fn undo_in_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.side.focus.is_focused(window) {
            return false;
        }
        if self.side.dropped || self.store.state.places.removed_workspace.is_none() {
            self.enqueue(m::Ask::Undo);
            return true;
        }
        let Some(w) = self.store.state.places.removed_workspace else {
            return false;
        };
        self.enqueue(m::Ask::RestoreWorkspace(w));
        self.side.cursor = Some(workspace_key(w));
        cx.notify();
        true
    }
}

/// What a workspace is called until it has a name or something in it.
const UNNAMED: &str = "New workspace";

fn unchoose(row: &mut SidebarRow) {
    row.chosen = false;
    row.selected = false;
    row.inside.iter_mut().for_each(unchoose);
}

/// "17 Dec" from a day written `YYYY-MM-DD`.
fn short_day(day: &str) -> Option<SharedString> {
    let mut parts = day.split('-');
    let _ = parts.next()?;
    let m: usize = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .get(m.checked_sub(1)?)?;
    Some(format!("{d} {month}").into())
}

/// The name of the person signed in to this computer, shown only here.
pub(super) fn person_name() -> String {
    #[cfg(target_os = "macos")]
    let name = objc2_foundation::NSFullUserName().to_string();
    #[cfg(not(target_os = "macos"))]
    let name = std::env::var("USERNAME").unwrap_or_default();
    let name = name.trim();
    if name.is_empty() {
        "You".into()
    } else {
        name.chars().take(48).collect()
    }
}

/// Marks a band as the window's title bar.
pub(super) fn drag_area(el: Stateful<Div>, chrome: Chrome) -> Stateful<Div> {
    match chrome {
        Chrome::Windows => el.window_control_area(WindowControlArea::Drag),
        Chrome::Mac => el.on_mouse_down(MouseButton::Left, |e, window, _| {
            if e.click_count >= 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        }),
    }
}
