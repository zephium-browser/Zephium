//! The sidebar: apps, the space, its workspaces and what is in the open one.
//! What it shows is built here from the window's projection and drawn by
//! `zephium_ui::parts::sidebar`.

mod menus;
mod names;
mod peek;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, point, px, AnyElement, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Pixels, RenderImage, ScrollHandle, SharedString,
    Stateful, Styled, Window, WindowControlArea,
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
use crate::model::{self as m, CardId, CardKind, GroupId, Outline as _, ResourceId, WorkspaceId};
use zephium_host::contract::WorkspaceRow;

pub(super) use names::{chosen, NO_TITLE};
use peek::quick_look;
pub(super) use peek::Peek;
pub(super) use zephium_ui::parts::sidebar::keys;

/// The outline's rows that are not cards: the agent at work, the search, and
/// the searches before it.
const RUN_ROW: OutlineKey = OutlineKey::Slot(0);
const SEARCH_ROW: OutlineKey = OutlineKey::Slot(1);
const EARLIER_ROW: OutlineKey = OutlineKey::Slot(2);
/// A workspace with no more cards than this shows its groups open.
const ALL_OPEN: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renaming {
    Workspace(WorkspaceId),
    Space,
}

pub struct SideState {
    pub renaming: Option<(Renaming, Entity<InputState>, gpui::Subscription)>,
    /// Rows the person folded or opened, over the default.
    folds: HashMap<RowKey, bool>,
    pub pinned: Option<WorkspaceId>,
    /// The keyboard's place while the sidebar has it.
    pub focus: FocusHandle,
    cursor: Option<RowKey>,
    list: ScrollHandle,
    /// What was last scrolled into view, so the person can scroll away.
    revealed: Rc<std::cell::Cell<Option<RowKey>>>,
    /// A workspace to rename once the window has moved into it.
    rename_on_arrival: Option<WorkspaceId>,
    /// How often the person's menu was asked for by key.
    pub person_asked: usize,
    /// A workspace whose name has been submitted to the store.
    named: Option<WorkspaceId>,
    /// The apps' icons, each made once from its picture.
    icons: RefCell<crate::media::Cache<ResourceId, (Arc<RenderImage>, AppIcon), { 1 << 20 }>>,
}

impl SideState {
    pub fn new(focus: FocusHandle) -> Self {
        Self {
            renaming: None,
            folds: HashMap::new(),
            pinned: None,
            focus,
            cursor: None,
            list: ScrollHandle::default(),
            person_asked: 0,
            revealed: Default::default(),
            rename_on_arrival: None,
            named: None,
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

fn group_key(id: GroupId) -> RowKey {
    RowKey::Item(OutlineKey::Record(u128::from_be_bytes(id.bytes())))
}

impl Shell {
    /// The canvas keeps its selection when a page closes. Only the
    /// foreground page or the map in view owns the sidebar highlight.
    fn map_in_view(&self, cx: &gpui::App) -> bool {
        self.projection.watch(self.search.read(cx).bounds(), cx)
    }

    fn side_apps(&self) -> Vec<SidebarApp> {
        let board = self.board.borrow();
        let here = self.front_card().and_then(|id| self.card(id));
        let apps = self.store.state.places.apps.iter().map(|app| {
            let site = crate::media::site(&app.url);
            SidebarApp {
                name: app.title.clone().into(),
                icon: board.site_icon(site.as_deref().unwrap_or("")).map_or_else(
                    || AppIcon::Letter(app.title.clone().into()),
                    |picture| self.app_icon(app.id, picture),
                ),
                open: here.is_some_and(|card| card.origin == m::Origin::App(app.id)),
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
        outline: Option<&gpui::App>,
    ) -> SidebarRow {
        let here = Some(workspace.id) == self.workspace();
        let day = workspace.day;
        let sign = if day.is_some() {
            Sign::Today
        } else {
            Sign::Canvas
        };
        let mut row = SidebarRow::new(workspace_key(workspace.id), name, Lead::Sign(sign));
        row.moves = day.is_none();
        row.strong = here;
        row.run = run;
        row.end = day.and_then(|day| short_day(&day.to_string()));
        if here {
            if let Some(cx) = outline {
                row.inside = self.outline_rows(cx);
            }
            let cards = self.cards().len();
            if row.end.is_none() && cards > 0 {
                row.end = Some(cards.to_string().into());
            }
        }
        row
    }

    /// A row that holds others, open as the person left it.
    fn holds(&self, mut head: SidebarRow, count: usize, open: bool) -> SidebarRow {
        let shows = head.inside.iter().any(|row| row.chosen);
        let kept = self.side.folds.get(&head.key).copied();
        head.arrow = Some(shows || kept.unwrap_or(open));
        head.end = Some(count.to_string().into());
        head
    }

    /// Each question asked of the agent, with the pages it read inside. Its
    /// searches are steps of its work, which the canvas shows.
    fn run_rows(&self, selected: Option<RowKey>) -> Vec<SidebarRow> {
        let mut rows = Vec::new();
        let sessions = self.run_cards().values().filter_map(|c| match c.kind {
            CardKind::AgentSession(run) => Some((c.id, run, c.title.clone())),
            _ => None,
        });
        let sessions: Vec<_> = sessions.collect();
        let now = self.connected.agent.key.map(|key| key.run);
        let mut row = |key, name: String, state, parent: Option<CardId>| {
            let pages = self.cards().iter().filter(|card| {
                parent.is_some_and(|p| card.origin.parent() == Some(p))
                    && !matches!(card.kind, CardKind::Search(_))
            });
            let mut row = SidebarRow::new(key, name, Lead::Run(state));
            row.kind = "agent";
            row.inside = pages
                .map(|card| {
                    let mut row = self.card_row(card);
                    row.chosen = selected == Some(row.key);
                    row
                })
                .collect();
            let count = row.inside.len();
            rows.push(match count {
                0 => row,
                _ => self.holds(row, count, false),
            });
        };
        if let Some(run) = &self.running {
            let session = sessions.iter().find(|s| Some(s.1) == now).map(|s| s.0);
            let (asked, state) = (run.view.asked.to_string(), run_state(&run.view.now));
            row(RowKey::Item(RUN_ROW), asked, state, session);
        }
        for (card, run, asked) in sessions {
            if self.running.is_none() || Some(run) != now {
                row(card_key(card), asked, RunState::Done, Some(card));
            }
        }
        rows
    }

    /// What is in the open workspace: what the agent was asked, the search,
    /// then groups and cards as they lie on the canvas.
    fn outline_rows(&self, cx: &gpui::App) -> Vec<SidebarRow> {
        let canvas = &self.store.state.canvas;
        let layer = self.search.read(cx);
        // Prefer identity even when two searches asked the same question.
        // Before the first result only the unfinished card has the query.
        let current = layer.asked().map(|asked| {
            let card = if let Some(id) = layer.card() {
                canvas.card(id).filter(|c| !self.is_run_card(c))
            } else {
                let name = zephium_search::search_name(&asked.query, "");
                canvas.cards.iter().rev().map(AsRef::as_ref).find(|card| {
                    matches!(card.kind, CardKind::Search(_))
                        && !self.is_run_card(card)
                        && self.store.subject(card.id).is_none()
                        && card.title == name
                })
            };
            card.map_or(RowKey::Item(SEARCH_ROW), |c| card_key(c.id))
        });
        let selected = match self.place {
            Place::Open(_) | Place::Opening(_) => self.front_card().map(card_key),
            _ if self.map_in_view(cx) => current,
            _ => None,
        };
        let mut rows = self.run_rows(selected);
        if let Some(asked) = layer
            .asked()
            .filter(|_| current == Some(RowKey::Item(SEARCH_ROW)))
        {
            let key = RowKey::Item(SEARCH_ROW);
            let mut row = SidebarRow::new(key, asked.name(), Lead::Sign(Sign::Search));
            row.kind = "search";
            row.chosen = selected == Some(key);
            rows.push(row);
        }
        let mut earlier = Vec::new();
        for (group, mut cards) in canvas.outline() {
            cards.retain(|card| !self.is_run_card(card));
            // What was opened from a search stands under it.
            cards.sort_by_key(|card| self.store.subject(card.id).is_none());
            let mut cards = cards.into_iter().map(|card| {
                let mut row = self.card_row(card);
                row.chosen = selected == Some(row.key);
                row
            });
            let count = cards.len();
            let own = !matches!(group.name.trim(), "" | "Group");
            // A group without a name of its own goes by its first card.
            let mut head = match cards.next() {
                Some(only) if cards.len() == 0 => {
                    match only.key {
                        RowKey::Item(OutlineKey::Record(id)) if layer.folded(id.into()) => {
                            earlier.push(only)
                        }
                        _ => rows.push(only),
                    }
                    continue;
                }
                Some(first) if !own => first,
                Some(first) => {
                    let lead = Lead::Sign(Sign::Folder);
                    let mut head =
                        SidebarRow::new(group_key(group.id), group.name.trim().to_owned(), lead);
                    head.inside.push(first);
                    head
                }
                None => continue,
            };
            head.inside.extend(cards);
            rows.push(self.holds(head, count, canvas.cards.len() <= ALL_OPEN));
        }
        // Searches that nothing was opened from stand together.
        if earlier.len() > 1 {
            let count = earlier.len();
            let mut head = SidebarRow::new(
                RowKey::Item(EARLIER_ROW),
                "Earlier searches",
                Lead::Sign(Sign::Clock),
            );
            head.inside = earlier;
            rows.push(self.holds(head, count, false));
        } else {
            rows.append(&mut earlier);
        }
        rows
    }

    fn card_row(&self, card: &m::Card) -> SidebarRow {
        let board = self.board.borrow();
        let id = card.id;
        let face = board.faces.get(&id);
        let site = face.and_then(|face| face.site.clone());
        let title = if let Some(subject) = self.store.subject(id) {
            Some(super::connect::maps::asked(subject).label(card.title.clone()))
        } else {
            face.map(|face| face.title.to_string())
                .filter(|title| !title.trim().is_empty())
                .or_else(|| (!card.title.trim().is_empty()).then(|| card.title.clone()))
        };
        let (title, described) = match (title, &card.kind) {
            (Some(title), CardKind::Note(_)) if title == "Note" => ("Empty note".into(), true),
            (Some(title), _) => (title, false),
            (None, CardKind::Note(_)) => ("Empty note".into(), true),
            (None, CardKind::Page(_)) => (
                site.as_ref()
                    .map_or_else(|| "Page".into(), ToString::to_string),
                true,
            ),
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
        row.kind = match card.kind {
            CardKind::Page(_) => "page",
            CardKind::Note(_) => "note",
            CardKind::Image(_) | CardKind::Piece(_) => "picture",
            CardKind::File(_) => "file",
            CardKind::Search(_) => "search",
            _ => "card",
        };
        row
    }

    /// Everything the sidebar shows, as plain values.
    pub(super) fn sidebar_model(&self, window: &Window, cx: &gpui::App) -> SidebarModel {
        self.sidebar_values(window, true, cx)
    }

    fn sidebar_values(&self, window: &Window, outline: bool, cx: &gpui::App) -> SidebarModel {
        let places = &self.store.state.places;
        let runs = self.workspace_runs();
        let rows = self.workspace_names().map(|(workspace, name)| {
            let run = runs.get(&workspace.id).copied();
            self.workspace_row(workspace, name, run, outline.then_some(cx))
        });
        let rows: Vec<_> = rows.collect();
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
                    Panel::Knows => Some(FootPlace::System),
                    // From the person's menu, and nowhere else in the sidebar.
                    Panel::Settings | Panel::History | Panel::Bookmarks | Panel::Downloads => None,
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
                    Renaming::Space => None,
                }),
            private: self.store.link.private,
            hide_keys: self.shortcut("sidebar.toggleCompact"),
            new_keys: None,
        };
        // One thing is chosen: what the window shows, or else where you are.
        if self.places.open.is_some() {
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
        #[cfg(feature = "measure")]
        crate::shell::measure::SIDE.with(|n| n.set(n.get() + 1));
        self.name_from_content();
        if let Some(w) = self.side.rename_on_arrival
            && Some(w) == self.workspace()
        {
            self.rename_workspace(w, window, cx);
        }
        let slot = div()
            .id("sidebar-slot")
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .w(well.left())
            .overflow_hidden();
        if self.sidebar.value() <= 0. {
            return slot.into_any_element();
        }
        let dynamic = self.place == Place::Canvas
            && self.places.open.is_none()
            && self.side.renaming.is_none()
            && self.search.read(cx).is_shown();
        let model = self.sidebar_values(window, !dynamic, cx);
        let list = self.side.list.clone();
        let revealed = self.side.revealed.clone();
        let reveal = move |model: &SidebarModel| {
            let seen = model.cursor.or_else(|| model.chosen());
            if seen != revealed.get() && list.bounds().size.height > px(0.) {
                revealed.set(seen);
                if let Some(key) = seen {
                    model.reveal(key, &list);
                }
            }
        };
        if !dynamic {
            reveal(&model);
        }
        let editor = model.renaming.and_then(|key| match key {
            RowKey::Workspace(w) => self.editor(Renaming::Workspace(w.into()), cx),
            RowKey::Item(_) => None,
        });
        let space_editor = self.editor(Renaming::Space, cx);
        let download = self
            .downloads_line(cx)
            .map(|line| line.set_in().into_any_element());
        let sidebar = Sidebar::new(model, self.sidebar_actions(cx))
            .over_foot(download)
            .editor(editor)
            .space_editor(space_editor)
            .space_menu((!self.store.link.private).then(|| self.space_menu(cx)))
            .person_menu(self.person_menu(cx))
            .person_asked(self.side.person_asked)
            .list(&self.side.list)
            .focus(&self.side.focus)
            .band(match self.chrome {
                Chrome::Mac => Band::Mac,
                Chrome::Windows => Band::Windows,
            });
        let sidebar = if dynamic {
            let shell = cx.weak_entity();
            sidebar.outline(move |model, cx| {
                let Some(shell) = shell.upgrade() else { return };
                let Some(key) = model.current.map(RowKey::Workspace) else {
                    return;
                };
                if let Some(i) = model.rows.iter().position(|row| row.key == key) {
                    model.rows[i].inside = shell.read(cx).outline_rows(cx);
                    model.rows[i].chosen = false;
                    model.rows[i].chosen = model.chosen().is_none();
                }
                reveal(model);
            })
        } else {
            sidebar
        };
        let pinned = self.side.pinned.map(|w| {
            let peek = self.peek(w);
            gpui::deferred(
                gpui::anchored()
                    .snap_to_window()
                    .position(point(well.left(), well.top() + well.size.height / 3.))
                    .child(quick_look(&peek, cx)),
            )
        });
        // It slides out with its edge rather than being cut by it.
        slot.child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(well.left() - size::sidebar())
                .child(sidebar),
        )
        .children(pinned)
        .into_any_element()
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
            on_fold: hears(cx, |this, key, window, cx| this.press_fold(key, window, cx)),
            on_menu: hears(cx, |this, (key, at), window, cx| {
                if !matches!(key, RowKey::Item(OutlineKey::Slot(_))) {
                    this.open_menu(Subject::Row(key), at, window, cx);
                }
            }),
            on_reorder: hears(cx, |this, (workspace, to), _, cx| {
                let workspace = workspace.into();
                this.enqueue(m::Ask::Reorder { workspace, to });
                cx.notify();
            }),
            on_hide: does(|this, _, cx| this.toggle_sidebar(cx)),
            on_foot: hears(cx, |this, place, _, cx| {
                let panel = match place {
                    FootPlace::NeedsYou => Panel::Needs,
                    FootPlace::Tasks => Panel::Tasks,
                    FootPlace::System => Panel::Knows,
                };
                this.show_panel(Some(panel), cx);
            }),
            on_key: Some(Rc::new(move |event, window, cx| {
                let _ = keyed.update(cx, |this, cx| this.sidebar_key(event, window, cx));
            })),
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
            RowKey::Item(RUN_ROW) => {
                if self.place != Place::Canvas {
                    self.go_back(window, cx);
                }
                self.face_answer(cx);
            }
            RowKey::Item(SEARCH_ROW) => {
                if self.place != Place::Canvas {
                    self.go_back(window, cx);
                }
                self.show_search(cx);
            }
            RowKey::Item(OutlineKey::Slot(_)) => self.press_fold(key, window, cx),
            RowKey::Item(OutlineKey::Record(id)) => {
                let id = CardId::from(id);
                if self.card(id).is_none() {
                    self.press_fold(key, window, cx);
                } else if self.store.subject(id).is_some() {
                    // Its map lies on the canvas, behind an open page.
                    if self.place != Place::Canvas {
                        self.go_back(window, cx);
                    }
                    self.go_to(id, cx);
                    self.side.focus.focus(window, cx);
                } else if clicks >= 2 || self.place != Place::Canvas {
                    self.open_card(id, window, cx);
                } else {
                    self.go_to(id, cx);
                    self.side.focus.focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Opens or closes what a row holds, from how it stands now.
    fn toggle_fold(&mut self, key: RowKey, open: bool, cx: &mut Context<Self>) {
        self.side.folds.insert(key, !open);
        cx.notify();
    }

    /// The same by a press on its arrow or on a row that is only a head.
    fn press_fold(&mut self, key: RowKey, window: &Window, cx: &mut Context<Self>) {
        let model = self.sidebar_model(window, cx);
        if let Some(open) = model.row(key).and_then(|row| row.arrow) {
            self.toggle_fold(key, open, cx);
        }
    }

    /// The arrow keys walk the rows and fold groups; Return opens; ⌘⌫ removes.
    fn sidebar_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.side.renaming.is_some() {
            return;
        }
        let model = self.sidebar_model(window, cx);
        let keys = model.keys();
        let at = self
            .side
            .cursor
            .and_then(|cursor| keys.iter().position(|key| *key == cursor));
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
            "left" | "right" => {
                let Some(cursor) = self.side.cursor else {
                    return;
                };
                let right = k.key == "right";
                match model.row(cursor).and_then(|row| row.arrow) {
                    Some(open) if open != right => self.toggle_fold(cursor, open, cx),
                    // Back up to what holds it.
                    _ if !right => {
                        let holds = |key: &&RowKey| {
                            let row = model.row(**key);
                            row.is_some_and(|row| row.inside.iter().any(|row| row.key == cursor))
                        };
                        let holder = keys.iter().find(holds).copied();
                        self.side.cursor = holder.or(self.side.cursor);
                    }
                    _ => {}
                }
            }
            "enter" => match self.side.cursor {
                Some(RowKey::Workspace(w)) => self.switch_workspace(w.into(), window, cx),
                Some(key) => self.row_clicked(key, 2, window, cx),
                None => return,
            },
            "backspace" | "delete" if command => {
                if let Some(cursor) = self.side.cursor {
                    self.remove_row(cursor, window, cx);
                }
            }
            "escape" => {
                self.side.cursor = None;
                self.return_focus(window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Takes a row away: a workspace until undone, a card as the canvas does.
    fn remove_row(&mut self, key: RowKey, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            RowKey::Workspace(w) => self.remove_workspace(w.into(), window, cx),
            RowKey::Item(OutlineKey::Slot(_)) => {}
            RowKey::Item(OutlineKey::Record(id)) if self.card(id.into()).is_none() => {}
            RowKey::Item(OutlineKey::Record(id)) => {
                let id = CardId::from(id);
                self.remove(vec![id], window, cx);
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
    row.inside.iter_mut().for_each(unchoose);
}

pub(super) fn run_state(now: &super::answer::Now) -> RunState {
    use super::answer::Now;
    match now {
        Now::Starting => RunState::Starting,
        Now::Working(_) | Now::Stopping => RunState::Working(Turning::Going),
        Now::Stopped(_) => RunState::Stopped,
        Now::Failed { .. } => RunState::Failed,
        Now::NotSetUp | Now::NeedsPage(_) => RunState::Waiting,
        Now::Done(_) => RunState::Done,
    }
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
