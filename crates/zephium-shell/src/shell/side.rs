//! The sidebar: apps, the space, its workspaces and what is in this one.
//! What it shows is built here from the window's projection and drawn by
//! `zephium_ui::sidebar`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    canvas, div, point, px, quad, size, AnyElement, AppContext as _, Context, Div, Entity,
    FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels,
    ScrollHandle, SharedString, Stateful, Styled, Window, WindowControlArea,
};
use gpui_component::input::{Input, InputEvent, InputState};
use zephium_ui::activity::AgentState;
use zephium_ui::look::{radius, space, text, Elevation, Look};
use zephium_ui::sidebar::{
    Band, Foot, Lead, OutlineKey, OutlineRow, Pill, Pills, RowKey, Sidebar, SidebarActions,
    SidebarApp, SidebarModel, WorkspaceRow,
};
use zephium_ui::style::TextStyled;
use zephium_ui::tokens::size;
use zephium_ui::{Glyph, IconName};

use super::field::card_icon;
use super::{Chrome, Place, Shell};
use crate::model::{
    self as m, CanvasBounds, CardId, CardKind, GroupId, Intent, MoveTo, Scope, WorkspaceId,
};

/// The outline's rows that are not cards: the agent at work, the search.
const RUN_ROW: OutlineKey = OutlineKey::Slot(0);
const SEARCH_ROW: OutlineKey = OutlineKey::Slot(1);
/// A workspace with no more cards than this shows its groups open.
const ALL_OPEN: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renaming {
    Workspace(WorkspaceId),
    Space,
}

pub struct SideState {
    pub renaming: Option<(Renaming, Entity<InputState>, gpui::Subscription)>,
    /// Groups the person folded or opened, over the default.
    folds: HashMap<GroupId, bool>,
    pub pinned: Option<WorkspaceId>,
    /// The keyboard's place while the sidebar has it.
    pub focus: FocusHandle,
    cursor: Option<RowKey>,
    /// The last selection came from a click in the sidebar.
    pointer: bool,
    workspace_pill: Pill,
    card_pill: Pill,
    lists: (ScrollHandle, ScrollHandle),
    /// What was last scrolled into view, so the person can scroll away.
    revealed: (Option<RowKey>, Option<RowKey>),
    menu: Option<RowKey>,
    /// Where the space's name was last drawn, for its menu.
    space_at: Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>,
    /// A workspace to rename once the window has moved into it.
    rename_on_arrival: Option<WorkspaceId>,
    /// A name from content already asked of the store.
    named: Option<(WorkspaceId, String)>,
}

impl SideState {
    pub fn new(focus: FocusHandle) -> Self {
        Self {
            renaming: None,
            folds: HashMap::new(),
            pinned: None,
            focus,
            cursor: None,
            pointer: false,
            workspace_pill: Pill::default(),
            card_pill: Pill::default(),
            lists: Default::default(),
            revealed: (None, None),
            menu: None,
            space_at: Rc::default(),
            rename_on_arrival: None,
            named: None,
        }
    }

    /// Whether a pill still travels, so the window draws another frame.
    pub fn step(&mut self, now: std::time::Instant) -> bool {
        let a = self.workspace_pill.step(now);
        let b = self.card_pill.step(now);
        a || b
    }
}

/// A name a person gave, as opposed to an empty one or one made up for them
/// by an earlier version ("New workspace 3").
pub(super) fn chosen(name: &str) -> Option<&str> {
    let name = name.trim();
    let made = name
        .strip_prefix("New workspace")
        .is_some_and(|rest| rest.is_empty() || rest.trim().parse::<u32>().is_ok());
    (!name.is_empty() && !made).then_some(name)
}

/// A card's title as a name, when it is one: not empty, not an address.
fn as_name(title: &str) -> Option<String> {
    let t = title.trim();
    (!t.is_empty() && !t.contains("://") && t != "Note").then(|| t.chars().take(120).collect())
}

impl Shell {
    pub(super) fn rename_workspace(
        &mut self,
        w: WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ws) = self.store.state.snapshot.active.iter().find(|x| x.id == w) else {
            return;
        };
        if ws.day.is_some() {
            return;
        }
        // A workspace is renamed from inside it: the store names the one
        // you are in. Elsewhere, go there first and rename on arrival.
        if Some(w) != self.workspace() {
            self.side.rename_on_arrival = Some(w);
            self.switch_workspace(w, window, cx);
            return;
        }
        self.side.rename_on_arrival = None;
        let name = chosen(&ws.name)
            .map(str::to_owned)
            .or_else(|| {
                (Some(w) == self.workspace())
                    .then(|| self.content_name())
                    .flatten()
            })
            .unwrap_or_default();
        self.start_rename(Renaming::Workspace(w), name, window, cx);
    }

    pub(super) fn rename_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self
            .store
            .state
            .snapshot
            .spaces
            .iter()
            .find(|s| s.id == self.store.state.scope.space)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        self.start_rename(Renaming::Space, name, window, cx);
    }

    fn start_rename(
        &mut self,
        what: Renaming,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = match what {
            Renaming::Workspace(_) => "Name this workspace",
            Renaming::Space => "Name this space",
        };
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(name)
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            move |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.commit_rename(window, cx);
                }
            },
        );
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.side.renaming = Some((what, input, sub));
        cx.notify();
    }

    fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(intent) = self.take_rename(cx) {
            self.submit(intent, window, cx);
        }
        cx.notify();
    }

    fn take_rename(&mut self, cx: &gpui::App) -> Option<Intent> {
        let (what, input, _) = self.side.renaming.take()?;
        let name = input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return None;
        }
        match what {
            Renaming::Workspace(w) => {
                (Some(w) == self.workspace()).then_some(Intent::RenameWorkspace(name))
            }
            Renaming::Space => {
                let mut space = self
                    .store
                    .state
                    .snapshot
                    .spaces
                    .iter()
                    .find(|s| s.id == self.store.state.scope.space)?
                    .clone();
                space.name = name;
                Some(Intent::SaveSpace(space))
            }
        }
    }

    /// What a workspace is called everywhere: Today, the name it was given, or
    /// the name of what is in it.
    pub(super) fn name_of(&self, w: &m::Workspace) -> SharedString {
        if w.day.is_some() {
            return "Today".into();
        }
        chosen(&w.name)
            .map(str::to_owned)
            .or_else(|| {
                (Some(w.id) == self.workspace())
                    .then(|| self.content_name())
                    .flatten()
            })
            .map_or("New workspace".into(), SharedString::from)
    }

    pub fn save_before_quit(&mut self, cx: &gpui::App) {
        if let Some(intent) = self.take_rename(cx) {
            self.enqueue(self.store.state.scope, m::Job::Edit(intent), m::After::Sync);
        }
        self.save_camera(cx);
    }

    fn rename_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key == "escape" {
            self.side.renaming = None;
            cx.stop_propagation();
            self.side.focus.focus(window, cx);
            cx.notify();
        }
    }

    fn editor(&self, what: Renaming, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (w, input, _) = self.side.renaming.as_ref()?;
        (*w == what).then(|| {
            div()
                .capture_key_down(cx.listener(Self::rename_key))
                .child(
                    Input::new(input)
                        .appearance(false)
                        .px_0()
                        .py_0()
                        .h(text::BODY.line)
                        .text_size(text::BODY.size)
                        .aria_label(match what {
                            Renaming::Workspace(_) => "Workspace name",
                            Renaming::Space => "Space name",
                        }),
                )
                .into_any_element()
        })
    }

    /// The name the open workspace takes from its first card: the question
    /// asked, the first page's title, a note's first line.
    fn content_name(&self) -> Option<String> {
        let canvas = self.store.state.snapshot.canvas.as_ref()?;
        if canvas.workspace.day.is_some() {
            return None;
        }
        let board = self.board.borrow();
        canvas.outline().into_iter().find_map(|(_, cards)| {
            let lead = cards.first()?;
            let face = board.faces.get(&lead.id).map(|f| f.title.to_string());
            face.as_deref()
                .and_then(as_name)
                .or_else(|| as_name(&lead.title))
        })
    }

    /// Gives an unnamed workspace the name of its first card, once.
    fn name_from_content(&mut self) {
        let Some(c) = self.store.state.snapshot.canvas.as_ref() else {
            return;
        };
        let w = c.workspace.id;
        if c.workspace.day.is_some()
            || chosen(&c.workspace.name).is_some()
            || self.side.renaming.is_some()
        {
            return;
        }
        let Some(name) = self.content_name() else {
            return;
        };
        if self.side.named.as_ref() == Some(&(w, name.clone())) {
            return;
        }
        self.side.named = Some((w, name.clone()));
        self.enqueue(
            self.store.state.scope,
            m::Job::Edit(Intent::RenameWorkspace(name)),
            m::After::Sync,
        );
    }

    /// The card selected on the canvas or open in the window.
    fn selected_cards(&self, cx: &Context<Self>) -> HashSet<CardId> {
        match self.place {
            Place::Open(id) | Place::Opening(id) => HashSet::from([id]),
            _ => self
                .canvas
                .read(cx)
                .selection
                .ids
                .iter()
                .copied()
                .map(CardId::from)
                .collect(),
        }
    }

    /// Everything the sidebar shows, as plain values.
    fn sidebar_model(&self, window: &Window, cx: &mut Context<Self>) -> SidebarModel {
        let board = self.board.borrow();
        let apps = self
            .store
            .state
            .snapshot
            .apps
            .iter()
            .map(|a| {
                let site = crate::media::site(&a.url);
                let icon = board
                    .site_icon(site.as_deref().unwrap_or(""))
                    .map(Glyph::Image)
                    .unwrap_or_else(|| Glyph::letter(&a.title));
                SidebarApp {
                    name: a.title.clone().into(),
                    icon,
                }
            })
            .collect();
        let space: SharedString = self
            .store
            .state
            .snapshot
            .spaces
            .iter()
            .find(|s| s.id == self.store.state.scope.space)
            .map(|s| s.name.clone())
            .unwrap_or_default()
            .into();
        let current = self.workspace();
        let runs = self.workspace_runs();
        let derived = self.content_name();
        let workspaces = self
            .store
            .state
            .snapshot
            .active
            .iter()
            .map(|w| WorkspaceRow {
                key: u128::from_be_bytes(w.id.bytes()),
                name: if w.day.is_some() {
                    "Today".into()
                } else {
                    chosen(&w.name)
                        .map(str::to_owned)
                        .or_else(|| derived.clone().filter(|_| Some(w.id) == current))
                        .unwrap_or_default()
                        .into()
                },
                today: w.day.as_deref().and_then(short_day),
                run: runs.get(&w.id).copied(),
            })
            .collect();

        let selected = self.selected_cards(cx);
        let mut outline = Vec::new();
        if let Some(run) = &self.running {
            let state = run_state(&run.view.now);
            outline.push(OutlineRow {
                key: RUN_ROW,
                title: run.view.asked.clone(),
                described: false,
                kind: "agent",
                lead: Lead::Run(state),
                depth: 0,
                fold: None,
                run: Some(state),
                selected: false,
            });
        }
        let mut count = 0;
        if let Some(canvas) = &self.store.state.snapshot.canvas {
            count = canvas.cards.len();
            if let Some((query, mode, _)) = self.search.read(cx).summary() {
                outline.push(OutlineRow {
                    key: SEARCH_ROW,
                    title: if mode == super::search::Mode::Everything {
                        query
                    } else {
                        format!("{query} · {}", mode.name().to_lowercase()).into()
                    },
                    described: false,
                    kind: "search",
                    lead: Lead::Glyph(IconName::Search.into()),
                    depth: 0,
                    fold: None,
                    run: None,
                    selected: false,
                });
            }
            let row = |card: &m::Card, depth: u8, fold: Option<(bool, usize)>| {
                let id = card.id;
                let face = board.faces.get(&id);
                let title = face
                    .map(|f| f.title.to_string())
                    .filter(|t| !t.trim().is_empty())
                    .or_else(|| Some(card.title.clone()).filter(|t| !t.trim().is_empty()));
                let (title, described) = match (title, card.kind) {
                    (Some(t), CardKind::Note(_)) if t == "Note" => ("Empty note".into(), true),
                    (Some(t), _) => (t, false),
                    (None, CardKind::Note(_)) => ("Empty note".into(), true),
                    (None, CardKind::Page(_)) => (
                        face.and_then(|f| f.site.clone())
                            .map_or_else(|| "Page".into(), |s| s.to_string()),
                        true,
                    ),
                    (None, _) => ("File".into(), true),
                };
                let glyph: Glyph = match card.kind {
                    CardKind::Search(_) => IconName::Search.into(),
                    CardKind::Note(_) => IconName::Note.into(),
                    kind => board
                        .icon(id, face.and_then(|f| f.site.as_deref()))
                        .map(Glyph::Image)
                        .unwrap_or_else(|| card_icon(kind).into()),
                };
                let run = board.runs.get(&id).map(|(state, _)| {
                    use super::flow::RunState;
                    match state {
                        RunState::Waiting => AgentState::Starting,
                        RunState::NeedsYou => AgentState::Waiting,
                        RunState::Working => AgentState::Working,
                        RunState::Done => AgentState::Done,
                        RunState::Failed => AgentState::Failed,
                    }
                });
                OutlineRow {
                    key: OutlineKey::Record(super::canvas_id(id)),
                    title: if self.store.unsaved(card) {
                        format!("Unsaved · {title}").into()
                    } else {
                        title.into()
                    },
                    described,
                    kind: match card.kind {
                        CardKind::Page(_) => "page",
                        CardKind::Note(_) => "note",
                        CardKind::Image(_) | CardKind::Piece(_) => "picture",
                        CardKind::File(_) => "file",
                        CardKind::Search(_) => "search",
                    },
                    // An agent at work leads with its state; once done, the
                    // card is itself again.
                    lead: match run {
                        Some(s) if s != AgentState::Done => Lead::Run(s),
                        _ => Lead::Glyph(glyph),
                    },
                    depth,
                    fold,
                    run: run.filter(|s| *s != AgentState::Done),
                    selected: selected.contains(&id),
                }
            };
            for (g, cards) in canvas.outline() {
                let Some(lead) = cards.first() else {
                    continue;
                };
                if cards.len() == 1 {
                    outline.push(row(lead, 0, None));
                    continue;
                }
                let holds = cards
                    .iter()
                    .any(|c| selected.contains(&c.id) && c.id != lead.id);
                let open = self
                    .side
                    .folds
                    .get(&g.id)
                    .copied()
                    .unwrap_or(holds || count <= ALL_OPEN);
                outline.push(row(lead, 0, Some((open, cards.len() - 1))));
                if open {
                    for c in cards.iter().filter(|c| c.id != lead.id) {
                        outline.push(row(c, 1, None));
                    }
                }
            }
        }
        drop(board);

        let keyboard = self.side.focus.is_focused(window) && window.last_input_was_keyboard();
        let renaming = self.side.renaming.as_ref().and_then(|(r, _, _)| match r {
            Renaming::Workspace(w) => Some(RowKey::Workspace(u128::from_be_bytes(w.bytes()))),
            Renaming::Space => None,
        });
        let open = self.places.open;
        SidebarModel {
            apps,
            space,
            workspaces,
            current: current.map(|w| u128::from_be_bytes(w.bytes())),
            outline,
            cards: count,
            foot: Foot {
                needs_you: self.waiting(),
                tasks: self.task_count(),
                tasks_open: open == Some(super::places::Panel::Tasks),
                system_open: open == Some(super::places::Panel::Knows),
                person: person_name().into(),
            },
            cursor: self.side.cursor.filter(|_| keyboard),
            menu: self.side.menu.filter(|_| self.menu.is_some()),
            renaming,
        }
    }

    pub(super) fn render_sidebar(
        &mut self,
        well: gpui::Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.name_from_content();
        if let Some(w) = self.side.rename_on_arrival
            && Some(w) == self.workspace()
        {
            self.rename_workspace(w, window, cx);
        }
        let model = self.sidebar_model(window, cx);
        let (_, vh) = self.size;
        let reduce = self.reduce();
        let pointer = std::mem::take(&mut self.side.pointer);

        // The pills follow the workspace you are in and the card selected.
        let ws_key = model.current.map(RowKey::Workspace);
        let card_key = model.selected().map(RowKey::Item);
        self.side
            .workspace_pill
            .aim(ws_key, ws_key.and_then(|k| model.row_y(k)), pointer, reduce);
        self.side.card_pill.aim(
            card_key,
            card_key.and_then(|k| model.row_y(k)),
            pointer,
            reduce,
        );
        if self.side.step(cx.background_executor().now()) {
            window.request_animation_frame();
        }
        // What is selected, or where the keyboard is, is always in view.
        let ws_h = f32::from(Sidebar::workspaces_height(model.workspaces.len(), px(vh)));
        let outline_h = f32::from(self.side.lists.1.bounds().size.height);
        let cursor = model.cursor;
        let ws_target = match cursor {
            Some(k @ RowKey::Workspace(_)) => Some(k),
            _ => ws_key,
        };
        let card_target = match cursor {
            Some(k @ RowKey::Item(_)) => Some(k),
            _ => card_key,
        };
        if ws_target != self.side.revealed.0 {
            self.side.revealed.0 = ws_target;
            if let Some(y) = ws_target.and_then(|k| model.row_y(k)) {
                Sidebar::reveal(&self.side.lists.0, y, ws_h);
            }
        }
        if card_target != self.side.revealed.1 && outline_h > 0. {
            self.side.revealed.1 = card_target;
            if let Some(y) = card_target.and_then(|k| model.row_y(k)) {
                Sidebar::reveal(&self.side.lists.1, y, outline_h);
            }
        }

        let editor = model.renaming.and_then(|k| match k {
            RowKey::Workspace(w) => self.editor(Renaming::Workspace(w.into()), cx),
            RowKey::Item(_) => None,
        });
        let space_editor = self.editor(Renaming::Space, cx);
        let actions = self.sidebar_actions(cx);
        let band = match self.chrome {
            Chrome::Mac => Band::Mac,
            Chrome::Windows => Band::Windows,
        };
        let pills = Pills {
            workspace: self.side.workspace_pill.y(),
            card: self.side.card_pill.y(),
        };
        let sidebar = Sidebar::new(model, actions)
            .pills(pills)
            .editor(editor)
            .space_editor(space_editor)
            .space_spot(self.side.space_at.clone())
            .lists(self.side.lists.0.clone(), self.side.lists.1.clone())
            .focus(self.side.focus.clone())
            .size(size::sidebar(), px(vh))
            .band(band, space::S32 + space::S6);
        let pinned = self.side.pinned.map(|w| {
            let look = self.look;
            let peek = self.peek(w);
            gpui::deferred(
                gpui::anchored()
                    .snap_to_window()
                    .position(point(well.left(), px(vh / 3.)))
                    .child(quick_look(&peek, &look)),
            )
        });
        div()
            .id("sidebar-slot")
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .w(well.left())
            .overflow_hidden()
            // It slides out with its edge rather than being cut by it.
            .child(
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
        let weak = cx.entity().downgrade();
        let on = |f: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let weak = weak.clone();
            Some(Rc::new(move |w: &mut Window, cx: &mut gpui::App| {
                let _ = weak.update(cx, |this, cx| f(this, w, cx));
            }) as zephium_ui::Handler)
        };
        let weak2 = weak.clone();
        let weak3 = weak.clone();
        let weak4 = weak.clone();
        let weak5 = weak.clone();
        let weak6 = weak.clone();
        let weak7 = weak.clone();
        let weak8 = weak.clone();
        let weak9 = weak.clone();
        SidebarActions {
            on_app: Some(Rc::new(move |i, w, cx| {
                let _ = weak2.update(cx, |this, cx| this.open_app_at(i, w, cx));
            })),
            on_space: Some(Rc::new(move |_, w, cx| {
                let _ = weak3.update(cx, |this, cx| this.space_menu(w, cx));
            })),
            on_new_workspace: on(|this, w, cx| this.create_workspace(w, cx)),
            on_row: Some(Rc::new(move |(key, clicks), w, cx| {
                let _ = weak4.update(cx, |this, cx| this.row_clicked(key, clicks, w, cx));
            })),
            on_fold: Some(Rc::new(move |key, _, cx| {
                let _ = weak5.update(cx, |this, cx| this.toggle_fold(key, None, cx));
            })),
            on_menu: Some(Rc::new(move |(key, at), w, cx| {
                let _ = weak6.update(cx, |this, cx| this.row_menu(key, at, w, cx));
            })),
            on_reorder: Some(Rc::new(move |(ws, to), w, cx| {
                let _ = weak7.update(cx, |this, cx| {
                    this.submit(
                        Intent::Reorder {
                            workspace: ws.into(),
                            to,
                        },
                        w,
                        cx,
                    );
                });
            })),
            on_hide: on(|this, _, cx| this.toggle_sidebar(cx)),
            on_needs_you: on(|this, _, cx| this.show_panel(Some(super::places::Panel::Tasks), cx)),
            on_tasks: on(|this, _, cx| this.show_panel(Some(super::places::Panel::Tasks), cx)),
            on_system: on(|this, _, cx| this.show_panel(Some(super::places::Panel::Knows), cx)),
            on_person: Some(Rc::new(move |b, w, cx| {
                let _ = weak8.update(cx, |this, cx| this.person_menu(b, w, cx));
            })),
            on_key: Some(Rc::new(move |e, w, cx| {
                let _ = weak9.update(cx, |this, cx| this.sidebar_key(e, w, cx));
            })),
            peek: Some(Rc::new({
                let weak = weak.clone();
                move |id, _, cx| {
                    let Some(shell) = weak.upgrade() else {
                        return div().into_any_element();
                    };
                    let this = shell.read(cx);
                    quick_look(&this.peek(id.into()), &this.look)
                }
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
        self.side.pointer = true;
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
            }
            RowKey::Item(SEARCH_ROW) => {
                if self.place != Place::Canvas {
                    self.go_back(window, cx);
                }
                self.show_search(cx);
            }
            RowKey::Item(OutlineKey::Slot(_)) => return,
            RowKey::Item(OutlineKey::Record(id)) => {
                let id = CardId::from(id);
                if clicks >= 2 || self.place != Place::Canvas {
                    self.open_card(id, window, cx);
                } else {
                    self.go_to(id, cx);
                    self.side.focus.focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Opens or closes a group; `open` forces one way.
    fn toggle_fold(&mut self, lead: OutlineKey, open: Option<bool>, cx: &mut Context<Self>) {
        let Some(canvas) = &self.store.state.snapshot.canvas else {
            return;
        };
        let OutlineKey::Record(lead) = lead else {
            return;
        };
        let Some(g) = canvas.card(lead.into()).map(|c| c.group) else {
            return;
        };
        let now = self.model_open(g);
        let next = open.unwrap_or(!now);
        self.side.folds.insert(g, next);
        cx.notify();
    }

    fn model_open(&self, g: GroupId) -> bool {
        let count = self
            .store
            .state
            .snapshot
            .canvas
            .as_ref()
            .map_or(0, |c| c.cards.len());
        self.side
            .folds
            .get(&g)
            .copied()
            .unwrap_or(count <= ALL_OPEN)
    }

    /// The arrow keys walk the rows and fold groups; Return opens; ⌘⌫ removes.
    fn sidebar_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.side.renaming.is_some() || self.menu.is_some() {
            return;
        }
        let model = self.sidebar_model(window, cx);
        let keys = model.keys();
        let at = self
            .side
            .cursor
            .and_then(|c| keys.iter().position(|k| *k == c));
        let k = &e.keystroke;
        let command = if cfg!(target_os = "macos") {
            k.modifiers.platform
        } else {
            k.modifiers.control
        };
        let row = |key: RowKey| model.outline.iter().find(|r| RowKey::Item(r.key) == key);
        match k.key.as_str() {
            "down" | "up" if !command => {
                let n = keys.len();
                if n == 0 {
                    return;
                }
                let next = match (at, k.key == "down") {
                    (None, true) => 0,
                    (None, false) => n - 1,
                    (Some(i), true) => (i + 1).min(n - 1),
                    (Some(i), false) => i.saturating_sub(1),
                };
                self.side.cursor = Some(keys[next]);
            }
            "left" | "right" => {
                let Some(cur) = self.side.cursor else { return };
                let Some(r) = row(cur) else { return };
                let right = k.key == "right";
                match (r.fold, r.depth, right) {
                    (Some((open, _)), _, _) if open != right => {
                        let key = r.key;
                        self.toggle_fold(key, Some(right), cx);
                    }
                    (_, 1, false) => {
                        // Back up to the group's lead.
                        if let Some(i) = at {
                            let lead = model.outline[..i - model.workspaces.len()]
                                .iter()
                                .rev()
                                .find(|r| r.depth == 0)
                                .map(|r| RowKey::Item(r.key));
                            self.side.cursor = lead.or(self.side.cursor);
                        }
                    }
                    _ => {}
                }
            }
            "enter" => {
                let Some(cur) = self.side.cursor else { return };
                self.side.pointer = false;
                match cur {
                    RowKey::Workspace(w) => self.switch_workspace(w.into(), window, cx),
                    RowKey::Item(id) => {
                        self.row_clicked(RowKey::Item(id), 2, window, cx);
                        self.side.pointer = false;
                    }
                }
            }
            "backspace" | "delete" if command => {
                if let Some(cur) = self.side.cursor {
                    self.remove_row(cur, window, cx);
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
            RowKey::Item(OutlineKey::Record(id)) => {
                let id = CardId::from(id);
                self.remove(vec![id], window, cx);
                self.side.cursor = None;
            }
        }
    }

    fn remove_workspace(&mut self, w: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ws) = self.store.state.snapshot.active.iter().find(|x| x.id == w) else {
            return;
        };
        if ws.day.is_some() {
            return;
        }
        if Some(w) == self.workspace()
            && let Some(today) = self
                .store
                .state
                .snapshot
                .active
                .iter()
                .find(|x| x.day.is_some())
                .map(|x| x.id)
        {
            self.switch_workspace(today, window, cx);
        }
        self.side.cursor = None;
        self.enqueue(
            self.store.state.scope,
            m::Job::Edit(Intent::RemoveWorkspace(w)),
            m::After::Sync,
        );
        self.side.focus.focus(window, cx);
        cx.notify();
    }

    /// Brings back the workspace removed last from the sidebar, when the
    /// sidebar has the keyboard. Whether it did.
    pub(super) fn undo_in_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.side.focus.is_focused(window) {
            return false;
        }
        let Some(w) = self.store.state.snapshot.removed_workspace else {
            return false;
        };
        self.enqueue(
            self.store.state.scope,
            m::Job::Edit(Intent::UndoRemoveWorkspace(w)),
            m::After::Sync,
        );
        self.side.cursor = Some(RowKey::Workspace(u128::from_be_bytes(w.bytes())));
        cx.notify();
        true
    }

    /// A row's menu, at the pointer.
    fn row_menu(
        &mut self,
        key: RowKey,
        at: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use super::menu::{Entry, Place as At};
        let mut entries = Vec::new();
        let remove_keys = keys("⌫");
        match key {
            RowKey::Workspace(id) => {
                let id = WorkspaceId::from(id);
                let day = self
                    .store
                    .state
                    .snapshot
                    .active
                    .iter()
                    .find(|w| w.id == id)
                    .is_some_and(|w| w.day.is_some());
                entries.push(
                    Entry::action("Open", move |this, window, cx| {
                        this.switch_workspace(id, window, cx)
                    })
                    .icon(IconName::Canvas),
                );
                if !day {
                    entries.push(
                        Entry::action("Rename", move |this, window, cx| {
                            this.rename_workspace(id, window, cx)
                        })
                        .icon(IconName::Rename),
                    );
                    entries.push(Entry::Separator);
                    entries.push(
                        Entry::action("Remove", move |this, window, cx| {
                            this.remove_workspace(id, window, cx)
                        })
                        .icon(IconName::Delete)
                        .keys(remove_keys),
                    );
                }
            }
            RowKey::Item(OutlineKey::Slot(_)) => return,
            RowKey::Item(OutlineKey::Record(id)) => {
                let id = CardId::from(id);
                let Some(card) = self.card(id).cloned() else {
                    return;
                };
                entries.push(
                    Entry::action("Open", move |this, window, cx| {
                        this.open_card(id, window, cx)
                    })
                    .icon(IconName::Maximize),
                );
                entries.push(
                    Entry::action("Show on canvas", move |this, window, cx| {
                        if this.place != Place::Canvas {
                            this.go_back(window, cx);
                        }
                        this.go_to(id, cx);
                    })
                    .icon(IconName::Canvas),
                );
                let url = match self.store.content(card.kind) {
                    Some(m::Content::Page { url }) => Some(url),
                    _ => self.info.get(&id).map(|i| i.url.clone()),
                }
                .filter(|u| !u.is_empty());
                if let Some(url) = url {
                    entries.push(
                        Entry::action("Copy link", move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
                        })
                        .icon(IconName::Link),
                    );
                }
                entries.push(Entry::Header("Move to".into()));
                let here = self.workspace();
                for w in self
                    .store
                    .state
                    .snapshot
                    .active
                    .iter()
                    .filter(|w| Some(w.id) != here)
                    .take(8)
                {
                    let to = w.id;
                    let name = if w.day.is_some() {
                        "Today".to_owned()
                    } else {
                        chosen(&w.name).unwrap_or("Empty workspace").to_owned()
                    };
                    entries.push(Entry::action(name, move |this, _, cx| {
                        this.move_cards(vec![id], MoveTo::Workspace(to), cx)
                    }));
                }
                if let Some(name) = self
                    .board
                    .borrow()
                    .faces
                    .get(&id)
                    .and_then(|f| as_name(&f.title))
                    .or_else(|| as_name(&card.title))
                {
                    entries.push(
                        Entry::action("New workspace", move |this, _, cx| {
                            this.move_cards(vec![id], MoveTo::New(name.clone()), cx)
                        })
                        .icon(IconName::Plus),
                    );
                }
                entries.push(Entry::Separator);
                entries.push(
                    Entry::action("Remove", move |this, window, cx| {
                        this.remove(vec![id], window, cx)
                    })
                    .icon(IconName::Delete)
                    .keys(remove_keys),
                );
            }
        }
        self.side.menu = Some(key);
        self.open_menu("Sidebar row", At::At(at), entries, window, cx);
    }

    fn move_cards(&mut self, cards: Vec<CardId>, to: MoveTo, cx: &mut Context<Self>) {
        self.enqueue(
            self.store.state.scope,
            m::Job::Edit(Intent::Move { cards, to }),
            m::After::Sync,
        );
        cx.notify();
    }

    /// Every space, to switch to in one choice, and making or naming one.
    pub(super) fn space_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use super::menu::{Entry, Place as At};
        let current = self.store.state.scope.space;
        let mut entries = vec![Entry::Header("Spaces".into())];
        for space in &self.store.state.snapshot.spaces {
            let id = space.id;
            entries.push(
                Entry::action(space.name.clone(), move |this, window, cx| {
                    if id != this.store.state.scope.space {
                        this.select_space(id, window, cx);
                    }
                })
                .checked(id == current),
            );
        }
        entries.push(Entry::Separator);
        entries.push(
            Entry::action("New space", |this, window, cx| {
                this.create_space(window, cx)
            })
            .icon(IconName::Plus),
        );
        entries.push(
            Entry::action("Rename space", |this, window, cx| {
                this.rename_space(window, cx)
            })
            .icon(IconName::Rename),
        );
        let at = match self.side.space_at.get().filter(|b| b.size.width > px(0.)) {
            Some(b) => At::Below(b),
            None => At::At(window.mouse_position()),
        };
        self.open_menu("Spaces", at, entries, window, cx);
    }

    fn person_menu(
        &mut self,
        at: gpui::Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use super::menu::{Entry, Place as At};
        let reduce = self.look.reduce_motion;
        let entries = vec![
            Entry::action("Reduce motion", |this, _, cx| {
                let reduce = this.look.reduce_motion;
                zephium_ui::theme::set_reduce_motion(!reduce, cx);
                let look = zephium_ui::look::ActiveLook::look(&**cx);
                this.set_look(look, cx);
            })
            .checked(reduce),
            Entry::Separator,
            Entry::action("Hide sidebar", |this, _, cx| this.toggle_sidebar(cx))
                .icon(IconName::Sidebar)
                .keys(keys("\\")),
        ];
        self.open_menu("Profile", At::Above(at), entries, window, cx);
    }

    /// What a quick look at another workspace shows.
    pub(super) fn peek(&self, w: WorkspaceId) -> Peek {
        let snap = self.store.snapshot(Scope {
            space: self.store.state.scope.space,
            workspace: Some(w),
        });
        let board = self.board.borrow();
        let (name, cards) = match snap.ok().and_then(|s| s.canvas.as_ref()) {
            Some(c) => (
                chosen(&c.workspace.name)
                    .unwrap_or(c.workspace.title())
                    .to_owned(),
                c.cards
                    .iter()
                    .map(|card| {
                        let site = match self.store.content(card.kind) {
                            Some(crate::model::Content::Page { url }) => crate::media::site(&url),
                            _ => None,
                        };
                        PeekCard {
                            rect: card.bounds.rect(),
                            picture: board.media.picture(card.id),
                            icon: board.icon(card.id, site.as_deref()),
                            title: board
                                .faces
                                .get(&card.id)
                                .map(|f| f.title.clone())
                                .filter(|t| !t.is_empty())
                                .unwrap_or_else(|| card.title.clone().into()),
                            note: matches!(card.kind, crate::model::CardKind::Note(_)),
                        }
                    })
                    .collect(),
            ),
            None => (String::new(), vec![]),
        };
        Peek { name, cards }
    }
}

fn run_state(now: &super::answer::Now) -> AgentState {
    use super::answer::Now;
    match now {
        Now::Starting => AgentState::Starting,
        Now::Working(_) => AgentState::Working,
        Now::Stopping => AgentState::Stopping,
        Now::Stopped(_) => AgentState::Stopped,
        Now::Failed { .. } => AgentState::Failed,
        Now::NotSetUp => AgentState::Waiting,
        Now::Done(_) => AgentState::Done,
    }
}

#[derive(Clone)]
pub(super) struct PeekCard {
    rect: zephium_canvas::model::Rect,
    picture: Option<std::sync::Arc<gpui::RenderImage>>,
    icon: Option<std::sync::Arc<gpui::RenderImage>>,
    title: SharedString,
    note: bool,
}

#[derive(Clone)]
pub(super) struct Peek {
    pub name: String,
    pub cards: Vec<PeekCard>,
}

fn quick_look(peek: &Peek, look: &Look) -> gpui::AnyElement {
    let p = look.palette;
    let cards = peek.cards.clone();
    let count = match cards.len() {
        0 => "Empty".to_string(),
        1 => "1 card".to_string(),
        n => format!("{n} cards"),
    };
    let look = *look;
    div()
        .ml(px(10.))
        .w(px(288.))
        .p(space::S6)
        .rounded(radius::PANEL)
        .bg(p.surface.overlay)
        .border_1()
        .border_color(if look.is_dark() {
            p.control.border
        } else {
            p.separator
        })
        .shadow(look.depth(Elevation::Popover))
        .flex()
        .flex_col()
        .gap(space::S6)
        .child(
            div()
                .h(px(164.))
                .rounded(radius::BUTTON)
                .bg(p.surface.canvas)
                .overflow_hidden()
                .child(
                    canvas(
                        |_, _, _| {},
                        move |area, _, window, cx| paint_peek(area, &cards, &look, window, cx),
                    )
                    .size_full(),
                ),
        )
        .child(
            div()
                .px(space::S4)
                .pb(space::S2)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_step(text::BODY)
                        .medium()
                        .text_color(p.text.primary)
                        .one_line()
                        .child(peek.name.clone()),
                )
                .child(
                    div()
                        .text_step(text::CALLOUT)
                        .text_color(p.text.tertiary)
                        .child(count),
                ),
        )
        .into_any_element()
}

pub(super) fn paint_peek(
    area: gpui::Bounds<Pixels>,
    cards: &[PeekCard],
    look: &Look,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let p = look.palette;
    let Some(all) = cards.iter().map(|c| c.rect).reduce(crate::model::union) else {
        return;
    };
    let pad = 14.;
    let aw = f32::from(area.size.width) - pad * 2.;
    let ah = f32::from(area.size.height) - pad * 2.;
    let k = (aw / all.size.x).min(ah / all.size.y).min(0.4);
    let ox = f32::from(area.origin.x) + pad + (aw - all.size.x * k) / 2.;
    let oy = f32::from(area.origin.y) + pad + (ah - all.size.y * k) / 2.;
    for c in cards {
        let b = gpui::Bounds::new(
            point(
                px(ox + (c.rect.origin.x - all.origin.x) * k),
                px(oy + (c.rect.origin.y - all.origin.y) * k),
            ),
            size(px(c.rect.size.x * k), px(c.rect.size.y * k)),
        );
        let r = px((super::board::RADIUS * k).max(2.));
        window.paint_quad(quad(
            b,
            r,
            p.surface.content,
            px(0.5),
            p.control.border,
            Default::default(),
        ));
        if let Some(picture) = &c.picture {
            let strip = crate::model::sizes::STRIP * k;
            let slot = gpui::Bounds::new(
                point(b.origin.x, b.origin.y + px(strip)),
                size(b.size.width, b.size.height - px(strip)),
            );
            let radii = gpui::Corners {
                top_left: px(0.),
                top_right: px(0.),
                bottom_left: r,
                bottom_right: r,
            };
            super::paint::cover(window, slot, radii, picture.clone());
        } else {
            // No picture yet: the card's own mark, and its name where it fits.
            let w = f32::from(b.size.width);
            let h = f32::from(b.size.height);
            let named = w > 90. && h > 40.;
            let g = (h * 0.34).clamp(8., 18.);
            let mid = b.center();
            let gy = if named {
                mid.y - px(g * 0.9)
            } else {
                mid.y - px(g / 2.)
            };
            if let Some(icon) = c.icon.clone().filter(|_| !c.note) {
                let gb = gpui::Bounds::new(point(mid.x - px(g / 2.), gy), size(px(g), px(g)));
                let _ =
                    window.paint_image(gb, gb, gpui::Corners::all(px(g * 0.22)), icon, 0, false);
            }
            if named || c.note {
                let t = 9.5;
                let room = w - 16.;
                let tw = (c.title.chars().count() as f32 * t * 0.55).min(room);
                let y = if c.icon.is_some() && !c.note {
                    gy + px(g + 5.)
                } else {
                    mid.y - px(t * 0.65)
                };
                super::paint::line(
                    window,
                    cx,
                    &c.title,
                    point(mid.x - px(tw / 2.), y),
                    super::paint::Text {
                        size: t,
                        weight: gpui::FontWeight::MEDIUM,
                        color: p.text.secondary,
                        max: room,
                    },
                );
            }
        }
    }
}

/// A workspace as one composed picture: its largest page large, the next two
/// beside it. Without pictures, its pages as a short titled list.
pub(super) fn paint_cover(
    area: gpui::Bounds<Pixels>,
    cards: &[PeekCard],
    look: &Look,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let p = look.palette;
    let mut shown: Vec<&PeekCard> = cards.iter().filter(|c| c.picture.is_some()).collect();
    shown.sort_by(|a, b| {
        (b.rect.size.x * b.rect.size.y).total_cmp(&(a.rect.size.x * a.rect.size.y))
    });
    let (x0, y0) = (f32::from(area.origin.x), f32::from(area.origin.y));
    let (w, h) = (f32::from(area.size.width), f32::from(area.size.height));
    let bounds = |x: f32, y: f32, bw: f32, bh: f32| {
        gpui::Bounds::new(point(px(x0 + x), px(y0 + y)), size(px(bw), px(bh)))
    };
    if let Some(lead) = shown.first() {
        let pad = 10.;
        let gap = 6.;
        let side = (shown.len() > 1).then_some(((w - pad * 2.) * 0.36).floor());
        let lw = w - pad * 2. - side.map_or(0., |s| s + gap);
        let tile = |b: gpui::Bounds<Pixels>, c: &PeekCard, window: &mut Window| {
            window.paint_quad(quad(
                b,
                px(7.),
                p.surface.content,
                px(0.5),
                p.control.border,
                Default::default(),
            ));
            if let Some(pic) = &c.picture {
                super::paint::cover(window, b, gpui::Corners::all(px(7.)), pic.clone());
            }
        };
        tile(bounds(pad, pad, lw, h - pad * 2.), lead, window);
        if let Some(sw) = side {
            let rest = &shown[1..shown.len().min(3)];
            let each = (h - pad * 2. - gap * (rest.len() as f32 - 1.)) / rest.len() as f32;
            for (i, c) in rest.iter().enumerate() {
                tile(
                    bounds(pad + lw + gap, pad + i as f32 * (each + gap), sw, each),
                    c,
                    window,
                );
            }
        }
        return;
    }
    // No page has a picture yet: name what is there.
    let row = 26.;
    let n = (((h - 24.) / row).floor() as usize).clamp(1, 4);
    let top = (h - row * n.min(cards.len()) as f32) / 2.;
    for (i, c) in cards.iter().take(n).enumerate() {
        let y = top + i as f32 * row;
        let g = 16.;
        match c.icon.clone().filter(|_| !c.note) {
            Some(icon) => {
                let gb = bounds(18., y + (row - g) / 2., g, g);
                let _ = window.paint_image(gb, gb, gpui::Corners::all(px(4.)), icon, 0, false);
            }
            None => window.paint_quad(quad(
                bounds(20., y + (row - 12.) / 2., 12., 12.),
                px(3.),
                p.separator,
                px(0.),
                p.separator,
                Default::default(),
            )),
        }
        super::paint::line(
            window,
            cx,
            &c.title,
            point(px(x0 + 44.), px(y0 + y + (row - 17.) / 2.)),
            super::paint::Text {
                size: 13.,
                weight: gpui::FontWeight::MEDIUM,
                color: if i == 0 {
                    p.text.primary
                } else {
                    p.text.secondary
                },
                max: w - 62.,
            },
        );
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
fn person_name() -> String {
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
pub(super) fn keys(key: &str) -> SharedString {
    zephium_ui::sidebar::keys(key)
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
