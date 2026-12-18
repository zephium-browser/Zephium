//! The shell: one view holding the sidebar, the canvas, the open card and the field.

pub mod answer;
mod arrange;
pub mod ask;
#[path = "../host/binding.rs"]
mod binding;
mod board;
mod camera;
mod connect;
pub mod downloads;
mod field;
pub mod flow;
mod icons;
mod menu;
mod note;
mod paint;
pub mod places;
pub mod search;
mod side;
mod status;
mod view;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    Subscription, Task, Window,
};
use zephium_canvas::model::{Camera, Point, Rect, SpatialIndex};
use zephium_canvas::{Canvas, Intent as CanvasIntent, Scene, Shape, Style};
use zephium_ui::look::{ActiveLook, Look};

use crate::media;
use crate::model::{
    self as m, Bounds, CardId, CardKind, Change, Content, Draft, Intent, Open, Operation, Origin,
    PlacedBy, Scope, Snapshot, Store, WorkspaceId,
};
use crate::motion::Spring;
use crate::pages::{Child, PageEvent, Pages};
use board::{Board, Face, Kind, Painter};
pub use field::civil;
use field::FieldState;
use note::NoteView;
use side::SideState;

pub mod actions {
    gpui::actions!(
        shell,
        [
            FocusField,
            NewPage,
            CloseCard,
            ToggleSidebar,
            NextRecent,
            PreviousRecent,
            Reload,
            GoBack,
            GoForward,
            Undo,
            Redo,
            Escape,
            RemoveSelected,
            GroupSelected,
            ShowAll,
            ZoomIn,
            ZoomOut,
            Quit,
            Hide,
            HideOthers,
            ShowOthers,
            Minimize,
            FullScreen,
        ]
    );
}

#[cfg(target_os = "macos")]
macro_rules! key {
    ($k:literal) => {
        concat!("cmd-", $k)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! key {
    ($k:literal) => {
        concat!("ctrl-", $k)
    };
}

#[cfg(all(debug_assertions, feature = "check-app"))]
pub mod check;
#[cfg(feature = "gallery")]
pub mod gallery;
#[cfg(feature = "measure")]
pub mod measure;

/// The window's keys. Pages on macOS hand these to the shell first.
pub fn bind_keys(cx: &mut gpui::App) {
    use actions::*;
    let at = Some("Shell");
    cx.bind_keys([
        KeyBinding::new(key!("l"), FocusField, at),
        KeyBinding::new(key!("t"), NewPage, at),
        KeyBinding::new(key!("w"), CloseCard, at),
        KeyBinding::new(key!("\\"), ToggleSidebar, at),
        KeyBinding::new("ctrl-tab", NextRecent, at),
        KeyBinding::new("ctrl-shift-tab", PreviousRecent, at),
        KeyBinding::new(key!("r"), Reload, at),
        KeyBinding::new(key!("["), GoBack, at),
        KeyBinding::new(key!("]"), GoForward, at),
        KeyBinding::new(key!("z"), Undo, at),
        KeyBinding::new(key!("shift-z"), Redo, at),
        KeyBinding::new("escape", Escape, at),
        KeyBinding::new(key!("0"), ShowAll, at),
        KeyBinding::new(key!("="), ZoomIn, at),
        KeyBinding::new(key!("-"), ZoomOut, at),
    ]);
    cx.bind_keys([
        KeyBinding::new(key!("g"), GroupSelected, Some("Canvas")),
        KeyBinding::new("backspace", RemoveSelected, Some("Canvas")),
        KeyBinding::new("delete", RemoveSelected, Some("Canvas")),
    ]);
}

/// The Mac's menu bar. Copy and paste reach web pages through it.
#[cfg(target_os = "macos")]
pub fn install_menus(cx: &mut gpui::App) {
    use actions::*;
    use gpui::{Menu, MenuItem, OsAction, SystemMenuType};
    use gpui_base::input;
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowOthers, cx| cx.unhide_other_apps());
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, Some("Shell")),
        KeyBinding::new("ctrl-cmd-f", FullScreen, Some("Shell")),
    ]);
    cx.set_menus([
        Menu::new("Zephium").items([
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Zephium", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowOthers),
            MenuItem::separator(),
            MenuItem::action("Quit Zephium", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Card", NewPage),
            MenuItem::action("Open Address…", FocusField),
            MenuItem::separator(),
            MenuItem::action("Close Card", CloseCard),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Undo", Undo),
            MenuItem::action("Redo", Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("View").items([
            MenuItem::action("Sidebar", ToggleSidebar),
            MenuItem::separator(),
            MenuItem::action("Show Whole Canvas", ShowAll),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
        ]),
        Menu::new("Go").items([
            MenuItem::action("Back", GoBack),
            MenuItem::action("Forward", GoForward),
            MenuItem::action("Reload Page", Reload),
            MenuItem::separator(),
            MenuItem::action("Next Recent Card", NextRecent),
            MenuItem::action("Previous Recent Card", PreviousRecent),
        ]),
        Menu::new("Window").items([MenuItem::action("Minimize", Minimize)]),
    ]);
}

/// Which window controls the shell draws around.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chrome {
    /// The system's traffic lights sit over the sidebar.
    Mac,
    /// The shell draws minimise, maximise and close.
    Windows,
}

impl Chrome {
    pub fn native() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Mac
        }
    }
}

/// What a host asks of the shell, for keys pages keep on Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Field,
    New,
    Close,
    Sidebar,
    Recent,
    Reload,
    Back,
    Forward,
    Escape,
}

/// Where the content is: on the canvas, or inside one card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Canvas,
    Opening(CardId),
    Open(CardId),
    Closing(CardId),
}

impl Place {
    fn card(self) -> Option<CardId> {
        match self {
            Self::Canvas => None,
            Self::Opening(id) | Self::Open(id) | Self::Closing(id) => Some(id),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Enter,
    Back,
}

#[derive(Clone, Debug, Default)]
struct PageInfo {
    url: String,
    loading: bool,
    back: bool,
    forward: bool,
    failed: bool,
}

enum Undo {
    Opened(CardId),
    Removed(Vec<CardId>),
    Placed(Vec<(CardId, Bounds, PlacedBy)>),
}

pub struct Shell {
    connected: connect::Connected,
    updates: Option<Task<()>>,
    decoding: HashMap<CardId, Task<()>>,
    store: Box<dyn Store>,
    scope: Scope,
    snap: Snapshot,
    pages: Rc<RefCell<dyn Pages>>,
    board: Rc<RefCell<Board>>,
    canvas: Entity<Canvas>,
    chrome: Chrome,
    focus: FocusHandle,
    field: FieldState,
    side: SideState,
    sidebar: Spring,
    dock: Spring,
    menu: Option<menu::OpenMenu>,
    /// The window is too narrow for the sidebar beside the canvas.
    narrow: bool,
    /// The sidebar stepped aside for a narrow window, not by the person.
    side_aside: bool,
    material: Option<crate::material::Material>,
    top: Spring,
    place: Place,
    waiting: Option<(Move, CardId, Task<()>)>,
    remove_after: Option<CardId>,
    info: HashMap<CardId, PageInfo>,
    notes: HashMap<CardId, (Entity<NoteView>, Subscription)>,
    recent: Vec<CardId>,
    switcher: Option<usize>,
    undo: Vec<(WorkspaceId, Undo)>,
    cameras: HashMap<WorkspaceId, Camera>,
    look: Look,
    /// The window's size at the last frame, in logical pixels.
    size: (f32, f32),
    asking: Vec<ask::Asking>,
    outside: std::collections::VecDeque<(u64, zephium_host::cards::outside::Permission)>,
    /// Search results pulled out as cards: result to card.
    pulled: HashMap<u64, CardId>,
    /// Sheets shown for a live page: card, sheet, and the page's own ticket.
    tickets: Vec<(CardId, u64, crate::pages::Ticket)>,
    question_serial: u64,
    search: Entity<search::SearchLayer>,
    flow: flow::FlowState,
    downloads: Vec<downloads::Downloading>,
    flow_layer: Entity<flow::FlowLayer>,
    answer_layer: Entity<answer::AnswerLayer>,
    running: Option<answer::Running>,
    places: places::PlacesState,
    /// Searches from the field are drawn on the canvas instead of opening a page.
    draw_searches: bool,
    _subs: Vec<Subscription>,
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EventEmitter<()> for Shell {}
impl EventEmitter<ask::Answered> for Shell {}
impl EventEmitter<SearchAsked> for Shell {}

/// Someone searched from the field while searches are drawn on the canvas.
pub struct SearchAsked {
    pub query: String,
    pub mode: search::Mode,
}

fn join(a: Rect, b: Rect) -> Rect {
    let x = a.origin.x.min(b.origin.x);
    let y = a.origin.y.min(b.origin.y);
    let e = Point::new(a.end().x.max(b.end().x), a.end().y.max(b.end().y));
    Rect::new(x, y, e.x - x, e.y - y)
}

const SIDEBAR: f32 = 240.;
const UNDO_LIMIT: usize = 100;

impl Shell {
    pub fn new(
        mut store: Box<dyn Store>,
        space: m::SpaceId,
        pages: Rc<RefCell<dyn Pages>>,
        chrome: Chrome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let look = cx.look();
        let mut scope = Scope {
            space,
            workspace: None,
        };
        if let Some(product) = store.product() {
            scope = product.state.scope;
        } else {
            let revision = store.snapshot(scope).map(|s| s.revision).unwrap_or(0);
            if let Ok(op) = store.submit(scope, revision, Intent::Today) {
                scope.workspace = op.workspace;
            }
        }
        let snap = store.snapshot(scope).unwrap_or_else(|_| empty_snapshot());

        let mut board = Board::new(look);
        board.reduce_motion = look.reduce_motion;
        let board = Rc::new(RefCell::new(board));
        let painter = Painter::new(board.clone(), pages.clone());
        let style = canvas_style(&look);
        let canvas =
            cx.new(|cx| Canvas::new(Scene::default(), painter, style, 96 << 20, window, cx));
        let mut subs = vec![cx.subscribe_in(&canvas, window, Self::canvas_intent)];
        // A covered or inactive window may lose its live pages for a while:
        // keep a fresh picture of each so they come back as themselves.
        subs.push(
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                let active = window.is_window_active();
                zephium_ui::theme::set_caret_live(active, cx);
                if !active {
                    this.picture_live(cx);
                }
                // Live marks hold still behind other windows and pick up
                // again in front.
                cx.notify();
            }),
        );
        zephium_ui::theme::set_caret_live(window.is_window_active(), cx);
        let search = {
            let canvas = canvas.clone();
            cx.new(|cx| search::SearchLayer::new(canvas, look, cx))
        };
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, e: &search::Chosen, window, cx| {
                this.found_chosen(e, window, cx);
            },
        ));
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, e: &search::Reveal, cx| {
                let to = camera::reveal(this.canvas.read(cx).camera(), e.0, this.area());
                this.canvas.update(cx, |c, cx| c.glide(to, cx));
            }),
        );
        let flow_layer = {
            let canvas = canvas.clone();
            cx.new(|cx| flow::FlowLayer::new(canvas, look, cx))
        };
        subs.push(cx.subscribe(
            &flow_layer,
            |this: &mut Self, _, e: &flow::FlowIntent, cx| {
                this.flow_intent(e.clone(), cx);
            },
        ));
        let answer_layer = {
            let canvas = canvas.clone();
            cx.new(|cx| answer::AnswerLayer::new(canvas, look, cx))
        };
        subs.push(cx.subscribe(
            &answer_layer,
            |this: &mut Self, _, e: &answer::AnswerIntent, cx| {
                if let answer::AnswerIntent::OpenSource(card) = e
                    && let Some(rect) = this.card(*card).map(|c| c.bounds.rect())
                {
                    let to = camera::reveal(this.canvas.read(cx).camera(), rect, this.area());
                    this.canvas.update(cx, |c, cx| c.glide(to, cx));
                }
                cx.emit(e.clone());
            },
        ));
        let field = FieldState::new(window, cx, &mut subs);
        let side = SideState::new(cx.focus_handle());
        let empty = snap.canvas.as_ref().is_none_or(|c| c.cards.is_empty());
        let mut shell = Self {
            connected: Default::default(),
            updates: None,
            decoding: HashMap::new(),
            store,
            scope,
            snap,
            pages,
            board,
            canvas,
            chrome,
            focus: cx.focus_handle(),
            field,
            side,
            sidebar: Spring::new(1.),
            dock: Spring::new(if empty { 0. } else { 1. }),
            menu: None,
            narrow: false,
            side_aside: false,
            material: None,
            top: Spring::new(0.),
            place: Place::Canvas,
            waiting: None,
            remove_after: None,
            info: HashMap::new(),
            notes: HashMap::new(),
            recent: Vec::new(),
            switcher: None,
            undo: Vec::new(),
            cameras: HashMap::new(),
            look,
            size: {
                let s = window.viewport_size();
                (f32::from(s.width), f32::from(s.height))
            },
            asking: Vec::new(),
            outside: Default::default(),
            pulled: HashMap::new(),
            tickets: Vec::new(),
            question_serial: 0,
            search,
            flow: Default::default(),
            downloads: Vec::new(),
            flow_layer,
            answer_layer,
            running: None,
            places: Default::default(),
            draw_searches: false,
            _subs: subs,
        };
        shell.sync(window, cx);
        shell.frame_cards(window, cx);
        shell.listen(window, cx);
        shell.connect(window, cx);
        for app in &shell.snap.apps {
            if let Some(site) = media::site(&app.url)
                && let Some(mark) = media::bundled_mark(&site)
            {
                let mark = std::sync::Arc::new(mark);
                shell.board.borrow_mut().media.set_site_icon(site, mark, cx);
            }
            shell.pages.borrow_mut().fetch_icon(&app.url);
        }
        if empty {
            shell.field.focus(window, cx);
        }
        shell
    }

    /// Lays the window's material under the sidebar. The look must already
    /// say whether it is active.
    pub fn set_material(&mut self, material: crate::material::Material) {
        self.material = Some(material);
    }

    /// The look changed: light, dark or reduced motion.
    pub fn look(&self) -> Look {
        self.look
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        {
            let mut b = self.board.borrow_mut();
            b.look = look;
            b.reduce_motion = look.reduce_motion;
        }
        let style = canvas_style(&look);
        self.canvas.update(cx, |c, cx| {
            c.style = style;
            cx.notify();
        });
        self.sync_shapes(cx);
        self.search.update(cx, |s, cx| s.set_look(look, cx));
        self.flow_layer.update(cx, |s, cx| s.set_look(look, cx));
        self.answer_layer.update(cx, |s, cx| s.set_look(look, cx));
        cx.notify();
    }

    pub fn interrupted(&mut self, cx: &mut Context<Self>) {
        self.notice(
            "Zephium closed before it could confirm that all changes were saved",
            cx,
        );
    }

    /// The search drawn on the canvas, to be filled as results arrive.
    pub fn search(&self) -> Entity<search::SearchLayer> {
        self.search.clone()
    }

    /// Whether searches from the field are drawn on the canvas; each one is
    /// announced with [`SearchAsked`] for whoever fills it.
    pub fn draw_searches(&mut self, on: bool) {
        self.draw_searches = on;
    }

    /// Starts drawing `search` on the canvas, beside what is already there,
    /// and moves the view to it once. Results added later never move it.
    pub fn begin_search(&mut self, s: search::Search, cx: &mut Context<Self>) {
        let mode = s.mode;
        let cards = self
            .cards()
            .iter()
            .map(|c| c.bounds.rect())
            .chain(self.answer_bounds(cx))
            .chain(self.connected.workflow.rect);
        let origin = match cards.reduce(join) {
            Some(all) => Point::new(all.end().x + 160., all.origin.y),
            None => Point::new(0., 0.),
        };
        let area = self.area();
        let f = area.free;
        let frame = search::Frame {
            w: f.size.x,
            h: f.size.y,
        };
        self.search
            .update(cx, |l, cx| l.begin(s, origin, frame, cx));
        let to = if mode == search::Mode::Everything {
            // The map is composed for this view: shown at full size, its
            // first view filling the free area.
            let first = self
                .search
                .read(cx)
                .bounds()
                .unwrap_or(Rect::new(origin.x, origin.y, f.size.x, f.size.y));
            camera::fit(first, area, 0.7, 1.)
        } else {
            let (w, _) = search::SearchLayer::reach(mode);
            // The head at the top of the free area, the full width in view.
            let head = Rect::new(origin.x - 28., origin.y - 24., w + 56., 0.);
            let z = (f.size.x / head.size.x).clamp(0.45, 1.);
            let target = Point::new(
                f.origin.x + ((f.size.x - head.size.x * z) / 2.).max(0.),
                f.origin.y,
            );
            Camera::new(
                head.origin - (target - area.view.center()).scaled(1. / z),
                z,
            )
        };
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        cx.notify();
    }

    /// A result opened or kept: it becomes a card that stays tied to the
    /// result it came from, with a line between them.
    fn found_chosen(&mut self, e: &search::Chosen, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.product().is_some() {
            return self.choose_result(e, window, cx);
        }
        let existing = self
            .pulled
            .get(&e.id)
            .copied()
            .filter(|id| self.card(*id).is_some());
        let id = match existing {
            Some(id) => Some(id),
            None => {
                let op = self.submit(
                    Intent::Open {
                        content: Open::Page {
                            url: e.url.clone(),
                            title: e.title.clone(),
                        },
                        origin: Origin::Field,
                    },
                    window,
                    cx,
                );
                let id = op.and_then(|op| Self::opened_card(&op));
                if let Some(id) = id {
                    self.push_undo(Undo::Opened(id));
                    self.place_pulled(e.id, id, window, cx);
                    self.pulled.insert(e.id, id);
                    self.link_search(cx);
                }
                id
            }
        };
        if let Some(id) = id {
            self.touch(id);
            if !e.keep {
                self.open_card(id, window, cx);
            }
        }
    }

    /// A card kept from a result waits just above the search, over the
    /// result's own column, so the line between them stays short.
    fn place_pulled(
        &mut self,
        found: u64,
        card: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layer = self.search.read(cx);
        let (Some(slot), Some(area)) = (layer.slot_of(found), layer.bounds()) else {
            return;
        };
        let Some(c) = self.card(card) else {
            return;
        };
        let size = c.bounds.rect().size;
        let gap = 24.;
        let mut r = Rect::new(slot.origin.x, area.origin.y - 96. - size.y, size.x, size.y);
        // Above any card already kept there.
        while self
            .pulled
            .values()
            .filter_map(|id| self.card(*id))
            .any(|k| k.bounds.rect().overlaps(r))
        {
            r = r.translated(Point::new(0., -(size.y + gap)));
        }
        let _ = self.submit(
            Intent::Place {
                card,
                bounds: Bounds::from_rect(r),
                by: PlacedBy::Person,
            },
            window,
            cx,
        );
    }

    /// Tells the search where the cards pulled out of it are now.
    fn link_search(&mut self, cx: &mut Context<Self>) {
        let rects: HashMap<u64, Rect> = self
            .pulled
            .iter()
            .filter_map(|(found, card)| Some((*found, self.card(*card)?.bounds.rect())))
            .collect();
        self.search.update(cx, |l, cx| l.set_pulled(rects, cx));
    }

    /// Frames the search on the canvas with the cards pulled out of it, as
    /// its sidebar row does.
    pub fn show_search(&mut self, cx: &mut Context<Self>) {
        let Some(mut b) = self.search.read(cx).bounds() else {
            return;
        };
        for card in self.pulled.values() {
            if let Some(c) = self.card(*card) {
                b = join(b, c.bounds.rect());
            }
        }
        // The map stays readable: what does not fit is cut at the edges,
        // never shrunk to grey bars.
        self.look_near(b, 0.85, cx);
    }

    /// Glides the view to `world` without going below `min` zoom: what does
    /// not fit is cut at the edges rather than shrunk.
    pub fn look_near(&mut self, world: Rect, min: f32, cx: &mut Context<Self>) {
        let to = camera::fit(world.expand(Point::new(40., 40.)), self.area(), min, 1.);
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        cx.notify();
    }

    /// Glides the view to show `world`, a part of the canvas.
    pub fn look_at(&mut self, world: Rect, cx: &mut Context<Self>) {
        let to = camera::fit(world.expand(Point::new(40., 40.)), self.area(), 0.25, 1.);
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        cx.notify();
    }

    /// A free place on the canvas to the right of every card, for something
    /// new that should sit beside them: a search, pieces, a run's board.
    pub fn free_spot(&self) -> Point {
        match self.cards().iter().map(|c| c.bounds.rect()).reduce(join) {
            Some(all) => Point::new(all.end().x + 160., all.origin.y),
            None => Point::new(0., 0.),
        }
    }

    fn reduce(&self) -> bool {
        self.look.reduce_motion
    }

    /// How long the canvas takes to travel, for slowed-down previews.
    pub fn set_travel(&mut self, travel: Duration, cx: &mut Context<Self>) {
        self.canvas.update(cx, |c, _| c.style.travel = travel);
    }

    /// Opens a card as a double click would.
    pub fn open(&mut self, card: CardId, window: &mut Window, cx: &mut Context<Self>) {
        self.open_card(card, window, cx);
    }

    /// Selects one card on the canvas.
    pub fn select(&mut self, card: CardId, cx: &mut Context<Self>) {
        self.canvas.update(cx, |c, cx| {
            c.selection.select(card, false);
            cx.notify();
        });
    }

    /// Types into the field, as from the keyboard.
    pub fn type_in_field(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.input.update(cx, |s, cx| {
            s.set_value(text.to_owned(), window, cx);
            s.focus(window, cx);
        });
        self.suggest(cx);
        cx.notify();
    }

    /// Opens the app at `index` in the sidebar, as a click on its tile would.
    pub fn open_app_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(app) = self.snap.apps.get(index).map(|a| a.id) {
            self.open_app(app, window, cx);
        }
    }

    /// Shows the whole canvas, as Cmd+0 does.
    pub fn show_everything(&mut self, cx: &mut Context<Self>) {
        self.show_all(cx);
    }

    /// Goes to a workspace, as choosing it in the sidebar does.
    pub fn enter_workspace(&mut self, w: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_workspace(w, window, cx);
    }

    /// Keeps the quick look of a workspace open, as while hovering it.
    pub fn peek_at(&mut self, workspace: Option<WorkspaceId>, cx: &mut Context<Self>) {
        self.side.pinned = workspace;
        cx.notify();
    }

    // Data ------------------------------------------------------------------

    fn submit(
        &mut self,
        intent: Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Operation> {
        if self.store.product().is_some() {
            self.enqueue(self.scope, m::Job::Edit(intent), m::After::Sync);
            cx.notify();
            return None;
        }
        let op = self
            .store
            .submit(self.scope, self.snap.revision, intent)
            .ok()?;
        if let Some(w) = op.workspace {
            self.scope.workspace = Some(w);
        }
        self.sync(window, cx);
        Some(op)
    }

    fn workspace(&self) -> Option<WorkspaceId> {
        self.scope.workspace
    }

    fn cards(&self) -> &[m::Card] {
        self.snap.canvas.as_ref().map_or(&[], |c| &c.cards)
    }

    fn card(&self, id: CardId) -> Option<&m::Card> {
        self.cards().iter().find(|c| c.id == id)
    }

    /// Reads the store again and brings the board and canvas in step.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(snap) = self.store.snapshot(self.scope) else {
            return;
        };
        self.snap = snap;
        self.arrange_cards();
        self.link_search(cx);
        let mut faces = HashMap::new();
        let mut index = SpatialIndex::default();
        let cards = self.cards().to_vec();
        for c in &cards {
            index.set(c.id, c.bounds.rect());
            let content = self.store.content(c.kind);
            let (kind, url, body) = match (&c.kind, content) {
                (CardKind::Page(_), Some(Content::Page { url })) => (Kind::Page, Some(url), None),
                (CardKind::Page(_), _) => (Kind::Page, None, None),
                (CardKind::Note(_), Some(Content::Note { text })) => {
                    (Kind::Note, None, Some(gpui::SharedString::from(text)))
                }
                (CardKind::Note(_), _) => (Kind::Note, None, None),
                (CardKind::Image(_), Some(Content::Media { bytes, .. })) => {
                    self.load_picture(c.id, bytes, cx);
                    (Kind::Image, None, None)
                }
                (CardKind::Search(_), _) => continue,
                (CardKind::Image(_), _) => (Kind::Image, None, None),
                (CardKind::File(_), Some(Content::File { bytes, .. })) => (
                    Kind::File {
                        size: human_size(bytes).into(),
                    },
                    None,
                    None,
                ),
                (CardKind::File(_), _) => (Kind::File { size: "".into() }, None, None),
            };
            let site = url.as_deref().and_then(media::site);
            let title = match (&kind, &body) {
                (Kind::Note, Some(text)) => note_title(text.as_ref()),
                _ => c.title.clone(),
            };
            faces.insert(
                c.id,
                Face {
                    kind,
                    title: title.into(),
                    site,
                    url,
                    body,
                },
            );
        }
        for c in &cards {
            if let CardKind::Note(note) = c.kind
                && !self.notes.contains_key(&c.id)
            {
                let text = faces
                    .get(&c.id)
                    .and_then(|f| f.body.clone())
                    .unwrap_or_default();
                let view = cx.new(|cx| NoteView::new(&text, window, cx));
                let sub = cx.subscribe_in(
                    &view,
                    window,
                    move |this, _, e: &note::Edited, window, cx| {
                        let _ = this.submit(
                            Intent::EditNote {
                                note,
                                text: e.0.clone(),
                            },
                            window,
                            cx,
                        );
                    },
                );
                self.notes.insert(c.id, (view, sub));
            }
        }
        self.notes.retain(|id, _| faces.contains_key(id));
        {
            let mut b = self.board.borrow_mut();
            b.crashed.retain(|id| faces.contains_key(id));
            b.faces = faces;
            b.notes = self
                .notes
                .iter()
                .map(|(id, (v, _))| (*id, v.clone().into()))
                .collect();
        }
        let shapes = self.shapes();
        self.canvas.update(cx, |c, cx| {
            c.set_scene(
                Scene {
                    cards: index,
                    connections: vec![],
                    shapes,
                },
                cx,
            )
        });
        self.recent.retain(|id| cards.iter().any(|c| c.id == *id));
        if self
            .place
            .card()
            .is_some_and(|id| !cards.iter().any(|c| c.id == id))
        {
            self.place = Place::Canvas;
            self.board.borrow_mut().open = None;
            self.top.set(0., true);
        }
        self.dock.set(
            if cards.is_empty()
                && self.place == Place::Canvas
                && self.run_cards().is_none_or(|r| r.is_empty())
            {
                0.
            } else {
                1.
            },
            self.reduce(),
        );
        cx.notify();
    }

    /// A tray under each group of more than one card, following its rows.
    fn shapes(&self) -> Vec<Shape> {
        let Some(canvas) = &self.snap.canvas else {
            return vec![];
        };
        let p = self.look.palette;
        let tray = paint::mix(
            p.surface.canvas,
            p.text.primary,
            if self.look.is_dark() { 0.035 } else { 0.055 },
        );
        let runs = self.run_cards();
        let run = |c: &&m::Card| {
            runs.is_some_and(|r| {
                r.contains_key(&c.id) || c.origin.parent().is_some_and(|p| r.contains_key(&p))
            })
        };
        let mut shapes = Vec::new();
        for (g, cards) in canvas.outline() {
            // A run's cards are laid out by the run, beside its answer.
            if cards.len() < 2 || cards.iter().any(run) {
                continue;
            }
            // A group is named after what started it: the card that
            // opened the others, or the site they share. Never an address.
            let unnamed = g.name.trim().is_empty() || g.name == "Group";
            let name: gpui::SharedString = if unnamed {
                group_name(g.id, &cards, &self.board.borrow()).into()
            } else {
                g.name.clone().into()
            };
            let rects: Vec<Rect> = cards.iter().map(|c| c.bounds.rect()).collect();
            for (i, rect) in arrange::tray(&rects, 16.).into_iter().enumerate() {
                shapes.push(Shape {
                    key: g.id.wrapping_mul(64).wrapping_add(i as u64),
                    rect,
                    color: tray,
                    radius: 22.,
                    label: (i == 0 && !name.is_empty()).then(|| (name.clone(), p.text.secondary)),
                });
            }
        }
        shapes
    }

    /// Puts every card nobody placed by hand where the arrangement wants it.
    fn arrange_cards(&mut self) {
        let mut cards = self.cards().to_vec();
        cards.sort_by_key(|c| c.id);
        // A run lays out its own cards; the rest of the canvas keeps clear of them.
        let runs: Vec<(CardId, Rect)> = self
            .run_cards()
            .map(|r| {
                r.iter()
                    .map(|(id, c)| {
                        let b = c.bounds;
                        let rect = Rect::new(
                            b.x as f32,
                            b.y as f32,
                            f32::from(b.width),
                            f32::from(b.height),
                        );
                        (*id, rect)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let run = |c: &m::Card| {
            runs.iter()
                .any(|(id, _)| *id == c.id || c.origin.parent() == Some(*id))
        };
        let mut items: Vec<arrange::Item> = cards
            .iter()
            .map(|c| arrange::Item {
                id: c.id,
                group: c.group,
                rect: c.bounds.rect(),
                fixed: c.placed_by == PlacedBy::Person || run(c),
            })
            .collect();
        items.extend(
            runs.iter()
                .filter(|(id, _)| cards.iter().all(|c| c.id != *id))
                .map(|(id, rect)| arrange::Item {
                    id: *id,
                    group: u64::MAX - id,
                    rect: *rect,
                    fixed: true,
                }),
        );
        let mut moved = false;
        for (id, rect) in arrange::arrange(&items) {
            let bounds = Bounds::from_rect(rect);
            let Some(card) = cards.iter().find(|c| c.id == id) else {
                continue;
            };
            if card.placed_by != PlacedBy::System || card.bounds == bounds {
                continue;
            }
            let intent = Intent::Place {
                card: id,
                bounds,
                by: PlacedBy::System,
            };
            if let Ok(op) = self.store.submit(self.scope, self.snap.revision, intent) {
                self.snap.revision = op.revision;
                moved = true;
            }
        }
        if moved && let Ok(snap) = self.store.snapshot(self.scope) {
            self.snap = snap;
        }
    }

    fn sync_shapes(&mut self, cx: &mut Context<Self>) {
        let shapes = self.shapes();
        let mut index = SpatialIndex::default();
        for c in self.cards() {
            index.set(c.id, c.bounds.rect());
        }
        self.canvas.update(cx, |c, cx| {
            c.set_scene(
                Scene {
                    cards: index,
                    connections: vec![],
                    shapes,
                },
                cx,
            )
        });
    }

    /// The canvas and the part of it nothing covers, as the layout is heading.
    fn area(&self) -> camera::Area {
        let (vw, vh) = self.size;
        let x = SIDEBAR * self.sidebar.target();
        let view = Rect::new(x, 0., (vw - x).max(1.), vh.max(1.));
        // Clear of the field hanging from the top edge.
        let top = field::FIELD_H + 24.;
        let bottom = 28.;
        let free = Rect::new(
            x + 32.,
            top,
            (vw - x - 64.).max(160.),
            (vh - top - bottom).max(160.),
        );
        camera::Area { view, free }
    }

    /// A card and what sits around it: its group, and cards just beside it.
    fn surroundings(&self, id: CardId) -> Option<(Rect, Rect)> {
        let card = self.card(id)?;
        let rect = card.bounds.rect();
        let reach = rect.expand(Point::new(rect.size.x * 0.7, rect.size.y * 0.5));
        let near = self
            .cards()
            .iter()
            .filter(|c| c.group == card.group || c.bounds.rect().overlaps(reach))
            .map(|c| c.bounds.rect())
            .fold(rect, crate::model::union);
        Some((rect, near))
    }

    /// Shows every card, or the start of an empty canvas.
    fn frame_cards(&mut self, _: &Window, cx: &mut Context<Self>) {
        let w = self.workspace();
        let saved = w.and_then(|w| self.cameras.get(&w).copied()).or_else(|| {
            let c = self.snap.canvas.as_ref()?.workspace.camera;
            (c != m::Camera::default()).then(|| {
                Camera::new(
                    Point::new(c.x as f32, c.y as f32),
                    c.zoom_milli as f32 / 1000.,
                )
            })
        });
        let camera = saved.unwrap_or_else(|| self.overview(0.4));
        self.canvas.update(cx, |c, cx| c.set_camera(camera, cx));
    }

    /// Everything at once if it fits above `min`, else the latest group.
    fn overview(&self, min: f32) -> Camera {
        let area = self.area();
        let all = self
            .cards()
            .iter()
            .map(|c| c.bounds.rect())
            .reduce(crate::model::union);
        let Some(all) = all else {
            return camera::fit(Rect::new(-1., -1., 2., 2.), area, 1., 1.);
        };
        let whole = camera::fit(all, area, 0.05, 1.);
        if whole.zoom() >= min {
            return whole;
        }
        let latest = self.cards().iter().max_by_key(|c| (c.changed, c.id));
        match latest.and_then(|c| self.surroundings(c.id)) {
            Some((_, near)) => camera::fit(near, area, min, 1.),
            None => whole,
        }
    }

    /// Cmd+0: the whole canvas.
    fn show_all(&mut self, cx: &mut Context<Self>) {
        if self.place != Place::Canvas {
            return;
        }
        let extras = self
            .answer_bounds(cx)
            .into_iter()
            .chain(self.connected.workflow.rect)
            .chain(self.search.read(cx).bounds())
            .reduce(join);
        if let Some(rect) = extras {
            let all = self
                .cards()
                .iter()
                .fold(rect, |all, c| join(all, c.bounds.rect()));
            let to = camera::fit(all.expand(Point::new(32., 32.)), self.area(), 0.05, 1.);
            self.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
        } else {
            let c = self.overview(0.05);
            self.canvas.update(cx, |canvas, cx| canvas.glide(c, cx));
        }
    }

    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        if self.place != Place::Canvas {
            return;
        }
        self.canvas.update(cx, |c, cx| {
            let now = c.camera();
            let to = Camera::new(now.center, (now.zoom() * factor).clamp(0.1, 2.));
            c.glide(to, cx);
        });
    }

    /// Goes to one card: framed at a size you can read, centred in the free area.
    fn go_to(&mut self, id: CardId, cx: &mut Context<Self>) {
        let Some(card) = self.card(id).map(|c| c.bounds.rect()) else {
            return;
        };
        let to = camera::fit(card.expand(Point::new(24., 24.)), self.area(), 0.3, 1.);
        self.canvas.update(cx, |c, cx| {
            c.selection.select(id, false);
            c.glide(to, cx);
        });
    }

    /// A new card came: the view moves only as far as it must to show it.
    fn bring_into_view(&mut self, id: CardId, cx: &mut Context<Self>) {
        let Some((card, _)) = self.surroundings(id) else {
            return;
        };
        let area = self.area();
        let alone = self.cards().len() == 1;
        self.canvas.update(cx, |c, cx| {
            c.selection.select(id, false);
            let now = c.camera();
            if alone {
                c.glide(
                    camera::fit(card.expand(Point::new(40., 40.)), area, 0.4, 1.),
                    cx,
                );
            } else if !camera::shows(now, card, area) {
                let to = camera::reveal(now, card.expand(Point::new(24., 24.)), area);
                c.glide(to, cx);
            } else {
                cx.notify();
            }
        });
    }

    /// Leaves the open card for a view that shows it among its neighbours.
    fn land(&mut self, id: CardId, cx: &mut Context<Self>) {
        let area = self.area();
        let target = self.surroundings(id).and_then(|(card, near)| {
            let before = self.canvas.read(cx).home()?;
            Some(camera::landing(before, card, near, area))
        });
        self.canvas.update(cx, |c, cx| match target {
            Some(to) => c.back_to(to, cx),
            None => c.back(cx),
        });
    }

    // Workspaces --------------------------------------------------------------

    fn leave_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pages.borrow_mut().save_positions();
        if let Some(id) = self.place.card() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        self.waiting = None;
        self.place = Place::Canvas;
        self.board.borrow_mut().open = None;
        self.top.set(0., true);
        if let Some(w) = self.workspace() {
            let camera = self.canvas.read(cx).camera();
            let entered = self.canvas.read(cx).entered().is_some();
            if !entered {
                self.cameras.insert(w, camera);
                let _ = self.submit(
                    Intent::Camera(m::Camera {
                        x: camera.center.x.round() as i32,
                        y: camera.center.y.round() as i32,
                        zoom_milli: (camera.zoom() * 1000.).round().clamp(1., 65535.) as u16,
                    }),
                    window,
                    cx,
                );
            }
        }
        if self.store.product().is_some() {
            return;
        }
        let gone: Vec<CardId> = self.cards().iter().map(|c| c.id).collect();
        let mut pages = self.pages.borrow_mut();
        for id in gone {
            pages.close(id);
        }
    }

    fn switch_workspace(&mut self, w: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        if Some(w) == self.workspace() && self.place == Place::Canvas {
            return;
        }
        if Some(w) != self.workspace() {
            self.leave_workspace(window, cx);
            if self.store.product().is_some() {
                self.enqueue(
                    Scope {
                        workspace: Some(w),
                        ..self.scope
                    },
                    m::Job::Edit(Intent::Enter),
                    m::After::Switch,
                );
                return;
            }
            self.scope.workspace = Some(w);
            let _ = self.submit(Intent::Enter, window, cx);
            self.frame_cards(window, cx);
        } else {
            self.go_back(window, cx);
        }
        self.focus_canvas(window, cx);
    }

    /// A new workspace, unnamed until the person names it or its first card does.
    fn create_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = String::new();
        self.leave_workspace(window, cx);
        if self.store.product().is_some() {
            self.enqueue(
                self.scope,
                m::Job::Edit(Intent::CreateWorkspace(name)),
                m::After::Workspace,
            );
            return;
        }
        if let Some(op) = self.submit(Intent::CreateWorkspace(name), window, cx)
            && op.workspace.is_some()
        {
            self.frame_cards(window, cx);
        }
    }

    fn select_space(&mut self, space: m::SpaceId, window: &mut Window, cx: &mut Context<Self>) {
        if space == self.scope.space {
            return;
        }
        self.leave_workspace(window, cx);
        if self.store.product().is_some() {
            self.enqueue(
                Scope {
                    space,
                    workspace: None,
                },
                m::Job::Edit(Intent::Today),
                m::After::Switch,
            );
            return;
        }
        self.scope = Scope {
            space,
            workspace: None,
        };
        let _ = self.submit(Intent::Today, window, cx);
        self.frame_cards(window, cx);
    }

    fn create_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = next_space_id(&self.snap);
        let order = self.snap.spaces.len() as i32;
        let name = format!("Space {}", order + 1);
        if self.store.product().is_some() {
            self.leave_workspace(window, cx);
            self.enqueue(
                Scope {
                    space: id,
                    workspace: None,
                },
                m::Job::Edit(Intent::SaveSpace(m::Space { id, name, order })),
                m::After::Space,
            );
            return;
        }
        let saved = self.scope;
        self.scope = Scope {
            space: id,
            workspace: None,
        };
        let made = self.submit(Intent::SaveSpace(m::Space { id, name, order }), window, cx);
        if made.is_none() {
            self.scope = saved;
            return;
        }
        self.scope = saved;
        self.select_space(id, window, cx);
        self.rename_space(window, cx);
    }

    // Cards ---------------------------------------------------------------------

    fn opened_card(op: &Operation) -> Option<CardId> {
        op.changes.iter().find_map(|c| match c {
            Change::Card(_, id) => Some(*id),
            _ => None,
        })
    }

    fn made_resource(op: &Operation) -> Option<m::ResourceId> {
        op.changes.iter().find_map(|c| match c {
            Change::Resource(id) => Some(*id),
            _ => None,
        })
    }

    fn open_page(
        &mut self,
        url: String,
        origin: Origin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<CardId> {
        if self.store.product().is_some() {
            self.enqueue(
                self.scope,
                m::Job::Edit(Intent::Open {
                    content: Open::Page {
                        url,
                        title: String::new(),
                    },
                    origin,
                }),
                m::After::Page(origin, None),
            );
            return None;
        }
        let op = self.submit(
            Intent::Open {
                content: Open::Page {
                    url,
                    title: String::new(),
                },
                origin,
            },
            window,
            cx,
        )?;
        let id = Self::opened_card(&op)?;
        self.push_undo(Undo::Opened(id));
        Some(id)
    }

    fn new_note(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.product().is_some() {
            self.enqueue(
                self.scope,
                m::Job::Edit(Intent::CreateObject(Draft::Note { text })),
                m::After::Note,
            );
            return;
        }
        let Some(op) = self.submit(
            Intent::CreateObject(Draft::Note { text: text.clone() }),
            window,
            cx,
        ) else {
            return;
        };
        let Some(note) = Self::made_resource(&op) else {
            return;
        };
        let title = note_title(&text);
        let Some(op) = self.submit(
            Intent::Open {
                content: Open::Reference {
                    kind: CardKind::Note(note),
                    title: if title.is_empty() {
                        "Note".into()
                    } else {
                        title
                    },
                },
                origin: Origin::Field,
            },
            window,
            cx,
        ) else {
            return;
        };
        if let Some(id) = Self::opened_card(&op) {
            self.push_undo(Undo::Opened(id));
            self.bring_into_view(id, cx);
            if let Some(note) = self.notes.get(&id).map(|v| v.0.clone()) {
                note.update(cx, |n, cx| n.focus(window, cx));
            }
        }
    }

    /// Opens what a card holds: pages and pictures fill the view, notes take the keyboard.
    fn open_card(&mut self, id: CardId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(product) = self.store.product()
            && product.state.bindings.anonymous.contains(&id)
            && let Some((_, changed)) = product.state.bindings.cards.get(&id)
        {
            self.enqueue(self.scope, m::Job::Visit(id, *changed), m::After::Visit(id));
            return;
        }
        self.enter_card(id, window, cx);
    }

    fn enter_card(&mut self, id: CardId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.card(id).cloned() else {
            return;
        };
        self.save_camera(cx);
        self.touch(id);
        match card.kind {
            CardKind::Note(_) => {
                self.go_to(id, cx);
                if let Some(note) = self.notes.get(&id).map(|v| v.0.clone()) {
                    note.update(cx, |n, cx| n.focus(window, cx));
                }
            }
            CardKind::Search(_) | CardKind::File(_) => self.go_to(id, cx),
            CardKind::Page(_) | CardKind::Image(_) => {
                if let Some(open) = self.place.card()
                    && open != id
                {
                    self.pages.borrow_mut().blur(open, &self.focus, window, cx);
                }
                self.field.close(window, cx);
                self.board.borrow_mut().open = None;
                let live = matches!(card.kind, CardKind::Page(_))
                    && self.pages.borrow().presented(id)
                    && self.place == Place::Canvas;
                if live && self.pages.borrow_mut().capture(id) {
                    self.wait(Move::Enter, id, cx);
                } else {
                    self.enter(id, cx);
                }
                self.place = Place::Opening(id);
            }
        }
        cx.notify();
    }

    fn enter(&mut self, id: CardId, cx: &mut Context<Self>) {
        self.waiting = None;
        self.board.borrow_mut().hold.clear();
        self.canvas.update(cx, |c, cx| c.enter(id, cx));
    }

    /// Waits a moment for a fresh picture before a card moves.
    fn wait(&mut self, step: Move, id: CardId, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(160))
                .await;
            let _ = this.update(cx, |this, cx| this.finish_wait(id, cx));
        });
        self.waiting = Some((step, id, task));
    }

    fn finish_wait(&mut self, id: CardId, cx: &mut Context<Self>) {
        let Some((step, waited, _)) = self.waiting.take() else {
            return;
        };
        if waited != id {
            return;
        }
        match step {
            Move::Enter => self.enter(id, cx),
            Move::Back => {
                self.board.borrow_mut().hold.insert(id);
                self.land(id, cx);
            }
        }
        cx.notify();
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.place.card() else {
            return;
        };
        if matches!(self.place, Place::Closing(_)) {
            return;
        }
        self.field.close(window, cx);
        self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        self.top.set(0., self.reduce());
        self.place = Place::Closing(id);
        let fresh = self.remove_after != Some(id)
            && self.board.borrow().open == Some(id)
            && self.pages.borrow_mut().capture(id);
        self.board.borrow_mut().open = None;
        if fresh {
            self.wait(Move::Back, id, cx);
        } else {
            self.waiting = None;
            self.board.borrow_mut().hold.insert(id);
            self.land(id, cx);
        }
        cx.notify();
    }

    fn arrived(&mut self, entered: Option<CardId>, window: &mut Window, cx: &mut Context<Self>) {
        self.board.borrow_mut().hold.clear();
        match entered {
            Some(id) => {
                self.place = Place::Open(id);
                self.board.borrow_mut().open = Some(id);
                self.top.set(1., self.reduce());
                self.pages.borrow_mut().focus(id, window, cx);
                let _ = self.submit(Intent::SetOpen(id, true), window, cx);
                self.picture_soon(id, Duration::from_millis(1200), cx);
            }
            None => {
                if let Some(id) = self.place.card() {
                    let _ = self.submit(Intent::SetOpen(id, false), window, cx);
                }
                self.place = Place::Canvas;
                self.board.borrow_mut().open = None;
                if let Some(id) = self.remove_after.take() {
                    self.remove(vec![id], window, cx);
                }
                self.focus_canvas(window, cx);
            }
        }
        cx.notify();
    }

    fn remove(&mut self, ids: Vec<CardId>, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.product().is_some() {
            if !ids.is_empty() {
                self.enqueue(self.scope, m::Job::Remove(ids), m::After::Sync);
                cx.notify();
            }
            return;
        }
        let mut gone = vec![];
        for id in ids {
            if self.submit(Intent::Remove(id), window, cx).is_some() {
                self.pages.borrow_mut().close(id);
                self.info.remove(&id);
                gone.push(id);
            }
        }
        if !gone.is_empty() {
            self.push_undo(Undo::Removed(gone));
        }
    }

    fn close_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.place {
            Place::Open(id) | Place::Opening(id) => {
                self.remove_after = Some(id);
                self.go_back(window, cx);
            }
            Place::Closing(_) => {}
            Place::Canvas => {
                let c = self.canvas.read(cx);
                let mut ids: Vec<_> = c.selection.ids.iter().copied().collect();
                if ids.is_empty() {
                    ids.extend(c.selection.focus);
                }
                self.remove(ids, window, cx);
            }
        }
    }

    fn push_undo(&mut self, undo: Undo) {
        if let Some(w) = self.workspace() {
            self.undo.push((w, undo));
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
    }

    fn redo(&mut self) {
        self.pages.borrow_mut().undo(true);
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.undo_in_sidebar(window, cx) {
            return;
        }
        if self.pages.borrow_mut().undo(false) {
            return;
        }
        if self.store.product().is_some() {
            self.enqueue(self.scope, m::Job::Undo, m::After::Undo);
            return;
        }
        let Some((w, undo)) = self.undo.pop() else {
            return;
        };
        if Some(w) != self.workspace() {
            self.switch_workspace(w, window, cx);
        }
        match undo {
            Undo::Opened(id) => {
                if self.place.card() == Some(id) {
                    self.remove_after = Some(id);
                    self.go_back(window, cx);
                    // Removing again must not be undone into a loop.
                    return;
                }
                if self.submit(Intent::Remove(id), window, cx).is_some() {
                    self.pages.borrow_mut().close(id);
                }
            }
            Undo::Removed(ids) => {
                for id in ids {
                    let _ = self.submit(Intent::UndoRemove(id), window, cx);
                }
            }
            Undo::Placed(moves) => {
                for (card, bounds, by) in moves {
                    let _ = self.submit(Intent::Place { card, bounds, by }, window, cx);
                }
            }
        }
    }

    fn touch(&mut self, id: CardId) {
        self.recent.retain(|r| *r != id);
        self.recent.insert(0, id);
        self.recent.truncate(12);
    }

    fn focus_canvas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.canvas.read(cx).focus_handle(cx);
        handle.focus(window, cx);
    }

    // Canvas --------------------------------------------------------------------

    fn canvas_intent(
        &mut self,
        _: &Entity<Canvas>,
        intent: &CanvasIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match intent {
            CanvasIntent::Place(edits) => {
                if self.store.product().is_some() {
                    let moves = edits
                        .iter()
                        .map(|(id, rect)| (*id, Bounds::from_rect(*rect)))
                        .collect();
                    self.enqueue(self.scope, m::Job::Place(moves), m::After::Sync);
                    cx.notify();
                    return;
                }
                let before: Vec<_> = edits
                    .iter()
                    .filter_map(|(id, _)| {
                        let c = self.card(*id)?;
                        Some((*id, c.bounds, c.placed_by))
                    })
                    .collect();
                for (id, rect) in edits {
                    let _ = self.submit(
                        Intent::Place {
                            card: *id,
                            bounds: Bounds::from_rect(*rect),
                            by: PlacedBy::Person,
                        },
                        window,
                        cx,
                    );
                }
                if !before.is_empty() {
                    self.push_undo(Undo::Placed(before));
                }
            }
            CanvasIntent::Connect { .. } => {}
            CanvasIntent::Open(id) => self.open_card(*id, window, cx),
            CanvasIntent::Back => {
                if self.place != Place::Canvas {
                    self.go_back(window, cx);
                } else {
                    self.canvas.update(cx, |c, cx| {
                        c.selection = Default::default();
                        cx.notify();
                    });
                }
            }
            CanvasIntent::Arrived { entered } => self.arrived(*entered, window, cx),
        }
    }

    // Pages ---------------------------------------------------------------------

    /// Receives what pages report.
    pub fn page_event(&mut self, event: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PageEvent::Address { id, url } => {
                let info = self.info.entry(id).or_default();
                if info.url == url {
                    return;
                }
                info.url = url.clone();
                info.failed = false;
                let title = self.card(id).map(|c| c.title.clone()).unwrap_or_default();
                let _ = self.submit(
                    Intent::PageChanged {
                        card: id,
                        url,
                        title,
                    },
                    window,
                    cx,
                );
            }
            PageEvent::Title { id, title } => {
                let title: String = title
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect();
                let Some(card) = self.card(id) else {
                    return;
                };
                if title.trim().is_empty() || card.title == title {
                    return;
                }
                let url = self
                    .info
                    .get(&id)
                    .map(|p| p.url.clone())
                    .filter(|v| !v.is_empty())
                    .or_else(|| {
                        self.store.content(card.kind).and_then(|c| match c {
                            Content::Page { url } => Some(url),
                            _ => None,
                        })
                    })
                    .unwrap_or_default();
                let _ = self.submit(
                    Intent::PageChanged {
                        card: id,
                        url,
                        title,
                    },
                    window,
                    cx,
                );
            }
            PageEvent::Icon { id, icon } => {
                let mut b = self.board.borrow_mut();
                let site = b.faces.get(&id).and_then(|f| f.site.clone());
                b.media.set_icon(id, site, icon, cx);
            }
            PageEvent::Picture { id, bytes } => {
                let decode = cx
                    .background_executor()
                    .spawn(async move { media::decode(&bytes, 1600) });
                cx.spawn(async move |this, cx| {
                    let picture = decode.await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(picture) = picture {
                            this.board.borrow_mut().media.set_picture(
                                id,
                                std::sync::Arc::new(picture),
                                cx,
                            );
                        }
                        this.finish_wait(id, cx);
                        cx.notify();
                    });
                })
                .detach();
                return;
            }
            PageEvent::Loading { id, loading } => {
                self.info.entry(id).or_default().loading = loading;
                if !loading {
                    self.picture_soon(id, Duration::from_millis(600), cx);
                }
                let mut b = self.board.borrow_mut();
                if loading {
                    b.loading.insert(id);
                } else {
                    b.loading.remove(&id);
                }
            }
            PageEvent::History { id, back, forward } => {
                let info = self.info.entry(id).or_default();
                info.back = back;
                info.forward = forward;
            }
            PageEvent::Opened { opener, child, url } => {
                self.adopt(opener, child, url, window, cx);
            }
            PageEvent::Closed { id } => self.remove(vec![id], window, cx),
            PageEvent::Failed { id, .. } => {
                let info = self.info.entry(id).or_default();
                info.failed = true;
                info.loading = false;
                self.board.borrow_mut().loading.remove(&id);
            }
            PageEvent::SiteIcon { url, icon } => {
                if let Some(site) = media::site(&url) {
                    self.board.borrow_mut().media.set_site_icon(site, icon, cx);
                }
            }
            PageEvent::Crashed { id } => {
                let mut board = self.board.borrow_mut();
                board.crashed.insert(id);
                board.loading.remove(&id);
                board.reveals.remove(&id);
                self.info.entry(id).or_default().loading = false;
                drop(board);
                self.canvas.update(cx, |_, cx| cx.notify());
            }
            PageEvent::Gone { id } => {
                self.info.entry(id).or_default().loading = false;
                self.board.borrow_mut().loading.remove(&id);
            }
        }
        cx.notify();
    }

    /// Takes a picture of a live page once it has settled.
    fn picture_soon(&mut self, id: CardId, after: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |this, _| {
                if this.pages.borrow().presented(id) {
                    this.pages.borrow_mut().capture(id);
                }
            });
        })
        .detach();
    }

    /// Pictures of every page live now.
    fn picture_live(&mut self, cx: &mut Context<Self>) {
        let mut ids: Vec<CardId> = self.board.borrow().reveals.keys().copied().collect();
        ids.extend(self.place.card());
        let mut pages = self.pages.borrow_mut();
        for id in ids {
            if pages.presented(id) {
                pages.capture(id);
            }
        }
        cx.notify();
    }

    fn adopt(
        &mut self,
        opener: CardId,
        child: Child,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let origin = if self.card(opener).is_some() {
            Origin::Card(opener)
        } else {
            Origin::External
        };
        let page = if url.is_empty() {
            "about:blank".into()
        } else {
            url
        };
        if self.store.product().is_some() {
            self.enqueue(
                self.scope,
                m::Job::Edit(Intent::Open {
                    content: Open::Page {
                        url: page,
                        title: String::new(),
                    },
                    origin,
                }),
                m::After::Page(origin, Some(child)),
            );
            return;
        }
        if let Some(id) = self.open_page(page, origin, window, cx) {
            self.pages.borrow_mut().adopt(child, id);
            self.touch(id);
        }
    }

    // Commands ------------------------------------------------------------------

    pub fn command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::Field => self.edit_field(window, cx),
            Command::New => self.new_field(window, cx),
            Command::Close => self.close_card(window, cx),
            Command::Sidebar => self.toggle_sidebar(cx),
            Command::Recent => self.cycle_recent(1, window, cx),
            Command::Reload => {
                if let Some(id) = self.open_page_id() {
                    self.board.borrow_mut().crashed.remove(&id);
                    self.pages.borrow_mut().reload(id);
                    self.canvas.update(cx, |_, cx| cx.notify());
                    cx.notify();
                }
            }
            Command::Back => {
                if let Some(id) = self.open_page_id() {
                    self.pages.borrow_mut().back(id);
                }
            }
            Command::Forward => {
                if let Some(id) = self.open_page_id() {
                    self.pages.borrow_mut().forward(id);
                }
            }
            Command::Escape => self.escape(window, cx),
        }
        cx.notify();
    }

    fn open_page_id(&self) -> Option<CardId> {
        let id = self.place.card()?;
        matches!(self.card(id)?.kind, CardKind::Page(_)).then_some(id)
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.outside.front() {
            self.answer_outside(*id, false, cx);
            return;
        }
        if self.places.open.is_some() {
            self.show_panel(None, cx);
            return;
        }
        if self.flow_escape(cx) {
            return;
        }
        if self.switcher.take().is_some() {
            cx.notify();
            return;
        }
        if self.dismiss_question(cx) {
            return;
        }
        if self.field.focused(window, cx) {
            self.field_escape(window, cx);
            return;
        }
        if self.side.renaming.is_some() {
            self.side.renaming = None;
            return;
        }
        if self.side.focus.is_focused(window) {
            self.return_focus(window, cx);
            return;
        }
        if self.place != Place::Canvas {
            self.go_back(window, cx);
        } else {
            self.canvas.update(cx, |c, cx| {
                c.selection = Default::default();
                cx.notify();
            });
        }
    }

    fn return_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.place {
            Place::Open(id) => self.pages.borrow_mut().focus(id, window, cx),
            _ => self.focus_canvas(window, cx),
        }
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        let shown = self.sidebar.target() < 0.5;
        self.side_aside = false;
        self.sidebar.set(if shown { 1. } else { 0. }, self.reduce());
        cx.notify();
    }

    fn cycle_recent(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.recent_list();
        if list.is_empty() {
            return;
        }
        if let Some(id) = self.place.card() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        self.focus.focus(window, cx);
        let n = list.len() as isize;
        let at = match self.switcher {
            Some(i) => i as isize + step,
            None => {
                if self.place.card() == Some(list[0]) {
                    step
                } else if step > 0 {
                    0
                } else {
                    -1
                }
            }
        };
        self.switcher = Some(at.rem_euclid(n) as usize);
        cx.notify();
    }

    /// Recent cards first, then the rest in canvas order.
    fn recent_list(&self) -> Vec<CardId> {
        let mut list: Vec<CardId> = self
            .recent
            .iter()
            .copied()
            .filter(|id| self.card(*id).is_some())
            .collect();
        if let Some(c) = &self.snap.canvas {
            for (_, cards) in c.outline() {
                for card in cards {
                    if !list.contains(&card.id) {
                        list.push(card.id);
                    }
                }
            }
        }
        list.truncate(8);
        list
    }

    fn commit_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.switcher.take() else {
            return;
        };
        if let Some(id) = self.recent_list().get(i).copied() {
            if self.place.card() == Some(id) {
                self.return_focus(window, cx);
            } else {
                self.open_card(id, window, cx);
            }
        }
        cx.notify();
    }

    fn drop_files(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let world = {
            let c = self.canvas.read(cx);
            let origin = self.content_origin(window);
            let viewport = Rect::new(
                origin.0,
                origin.1,
                f32::from(window.viewport_size().width) - origin.0,
                f32::from(window.viewport_size().height) - origin.1,
            );
            c.camera()
                .world(Point::new(f32::from(at.x), f32::from(at.y)), viewport)
        };
        let durable = self.store.product().is_some();
        let scope = self.scope;
        let read = cx.background_executor().spawn(async move {
            use std::io::Read;
            let mut remaining = 64_u64 << 20;
            paths
                .into_iter()
                .take(16)
                .filter_map(|path| {
                    let meta = std::fs::symlink_metadata(&path).ok()?;
                    if !meta.is_file() {
                        return None;
                    }
                    let name = path.file_name()?.to_string_lossy().into_owned();
                    let picture = (durable || is_picture(&path)) && meta.len() <= 32 * 1024 * 1024;
                    let bytes = if picture {
                        if meta.len() > remaining {
                            return None;
                        }
                        let mut bytes = Vec::new();
                        std::fs::File::open(&path)
                            .ok()?
                            .take(meta.len() + 1)
                            .read_to_end(&mut bytes)
                            .ok()?;
                        if bytes.len() as u64 != meta.len() {
                            return None;
                        }
                        remaining -= meta.len();
                        Some(bytes)
                    } else {
                        None
                    };
                    Some((name, meta.len(), bytes))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let files = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let mut at = world;
                for (name, len, bytes) in files {
                    if durable {
                        if let Some(bytes) = bytes {
                            this.enqueue(
                                scope,
                                m::Job::Media(
                                    name,
                                    bytes,
                                    (at.x.round() as i32, at.y.round() as i32),
                                ),
                                m::After::Media,
                            );
                            at = Point::new(at.x + 28., at.y + 28.);
                        }
                        continue;
                    }
                    let id = this.add_file(name, len, bytes, window, cx);
                    if let Some(id) = id
                        && let Some(card) = this.card(id).cloned()
                    {
                        let b = Bounds {
                            x: at.x.round() as i32 - card.bounds.width as i32 / 2,
                            y: at.y.round() as i32 - card.bounds.height as i32 / 2,
                            ..card.bounds
                        };
                        let _ = this.submit(
                            Intent::Place {
                                card: id,
                                bounds: b,
                                by: PlacedBy::Person,
                            },
                            window,
                            cx,
                        );
                        at = Point::new(at.x + 28., at.y + 28.);
                    }
                }
            });
        })
        .detach();
    }

    fn add_file(
        &mut self,
        name: String,
        len: u64,
        bytes: Option<Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<CardId> {
        let picture = bytes.as_deref().and_then(|b| media::decode(b, 1600));
        let (intent, image) = match (bytes, picture) {
            (Some(bytes), Some(picture)) => (
                Intent::ImportMedia {
                    name: name.clone(),
                    bytes,
                },
                Some(picture),
            ),
            _ => (
                Intent::CreateObject(Draft::File {
                    name: name.clone(),
                    bytes: len,
                }),
                None,
            ),
        };
        let op = self.submit(intent, window, cx)?;
        let r = Self::made_resource(&op)?;
        let kind = if image.is_some() {
            CardKind::Image(r)
        } else {
            CardKind::File(r)
        };
        let op = self.submit(
            Intent::Open {
                content: Open::Reference { kind, title: name },
                origin: Origin::External,
            },
            window,
            cx,
        )?;
        let id = Self::opened_card(&op)?;
        if let Some(picture) = image {
            self.board
                .borrow_mut()
                .media
                .set_picture(id, std::sync::Arc::new(picture), cx);
        }
        self.push_undo(Undo::Opened(id));
        Some(id)
    }

    /// Left and top of the content area, in window pixels.
    fn content_origin(&self, _: &Window) -> (f32, f32) {
        (self.sidebar.value() * SIDEBAR, 0.)
    }
}

fn next_space_id(snap: &Snapshot) -> m::SpaceId {
    snap.spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1_000_000
}

fn empty_snapshot() -> Snapshot {
    Snapshot {
        revision: 0,
        spaces: vec![],
        active: vec![],
        apps: vec![],
        canvas: None,
    }
}

fn canvas_style(look: &Look) -> Style {
    let p = look.palette;
    Style {
        label: "Canvas".into(),
        ground: p.surface.canvas,
        grid: Some(p.text.quaternary),
        connection: p.control.border,
        selection: p.accent,
        radius: board::RADIUS,
        text_size: 14.,
        travel: look.duration(zephium_ui::motion::settle_time(zephium_ui::motion::PANE)),
    }
}

/// What to call a group nobody named.
fn group_name(lead: CardId, cards: &[&m::Card], board: &Board) -> String {
    let title = |id: CardId| {
        board
            .faces
            .get(&id)
            .map(|f| f.title.trim().to_owned())
            .filter(|t| !t.is_empty() && !t.contains("://"))
    };
    let lead = cards
        .iter()
        .find(|c| c.id == lead)
        .or(cards.first())
        .map(|c| c.id);
    if let Some(t) = lead.and_then(title) {
        return t;
    }
    let site = |id: CardId| board.faces.get(&id).and_then(|f| f.site.clone());
    if let Some(first) = cards.first().and_then(|c| site(c.id))
        && cards
            .iter()
            .all(|c| site(c.id).as_deref() == Some(first.as_str()))
        && first.chars().any(char::is_alphabetic)
        && first != "localhost"
    {
        return first;
    }
    format!("{} cards", cards.len())
}

fn note_title(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(120)
        .collect()
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["bytes", "KB", "MB", "GB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000. && u < UNITS.len() - 1 {
        v /= 1000.;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} bytes")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

fn is_picture(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"))
}
