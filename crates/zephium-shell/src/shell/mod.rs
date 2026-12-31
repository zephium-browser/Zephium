//! The shell: one view holding the sidebar, the canvas, the open card and the field.

pub mod answer;
mod aside;
pub mod ask;
#[cfg(any(test, feature = "measure"))]
mod bench;
#[path = "../host/binding.rs"]
mod binding;
mod blank;
mod board;
mod camera;
pub mod capsule;
mod captions;
mod capture;
#[path = "../host/canvas.rs"]
mod cards;
mod connect;
mod conversation;
pub mod creature;
mod day;
pub mod downloads;
mod extension_bar;
mod extension_pages;
mod field;
pub mod flow;
mod hands;
mod head;
mod heard;
mod hiding;
pub(crate) mod icons;
pub mod island;
mod layers;
mod links;
mod menu;
mod navigation;
mod note;
mod notices;
pub(crate) mod over;
mod page;
mod page_notices;
mod paint;
#[cfg(test)]
mod pictures;
pub mod places;
mod private;
mod rest;
pub mod search;
mod services;
pub mod sessions;
mod side;
mod sight;
mod standing;
mod status;
mod store_page;
mod switcher;
#[cfg(test)]
mod tests;
mod tools;
mod typing;
mod view;
mod watch;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    Subscription, Task, Window,
};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::{Canvas, Intent as CanvasIntent, Scene, Shape, Style};
use zephium_ui::look::{ActiveLook, Look};
use zephium_ui::tokens::{motion, size, text};

use crate::media;
use crate::model::{
    self as m, Bounds, CanvasBounds, CanvasGroups, CardId, CardKind, Intent, Open, Origin, Product,
    WorkspaceId,
};
use crate::motion::Spring;
use crate::pages::{Child, PageEvent, Surfaces};
use zephium_core::preferences::{Preference, PreferenceValue};
use zephium_host::settings::SettingChange;

use board::{Board, Face, Kind, Painter};
pub use field::civil;
use field::FieldState;
use note::NoteView;
use rest::Asked;
use side::SideState;

pub mod actions {
    gpui::actions!(
        shell,
        [
            Talk,
            FocusField,
            NewPage,
            NewWindow,
            PrivateWindow,
            ProfileWindow,
            CloseWindow,
            ShowPersonMenu,
            CloseCard,
            ToggleSidebar,
            Downloads,
            ReopenPage,
            NextPage,
            PreviousPage,
            HardReload,
            StopPage,
            Inspector,
            OpenNotes,
            BlankNote,
            OpenTasks,
            OpenTime,
            AskField,
            NextRecent,
            PreviousRecent,
            NextSlot,
            PreviousSlot,
            TurnField,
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
            OpenSettings,
            OpenHistory,
            OpenBookmarks,
            OpenDownloads,
            KeepPage,
            FindWords,
            FindNext,
            FindPrevious,
            TalkPage,
            ReadPage,
            CatchTask,
            ClipNote,
            ClipPicture,
            SideBySide,
            CopyLink,
            SavePage,
            PrintPage,
            PageSource,
            About,
            NewProfile,
            Profiles,
        ]
    );

    #[derive(Clone, Debug, PartialEq, gpui::Action)]
    #[action(namespace = shell, no_json)]
    pub struct Home(pub HomeKey);
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum HomeKey {
        Page,
        App(usize),
        LastApp,
        Space(usize),
        Step(isize),
    }

    /// The window of one profile.
    #[derive(Clone, Debug, PartialEq, gpui::Action)]
    #[action(namespace = shell, no_json)]
    pub struct OpenProfile(pub zephium_core::ids::ProfileId);

    /// Closes what one profile has open, so it can be removed. The window
    /// that asks hears how it went.
    #[derive(Clone, Debug, PartialEq, gpui::Action)]
    #[action(namespace = shell, no_json)]
    pub struct CloseProfile {
        pub profile: zephium_core::ids::ProfileId,
        pub asks: u64,
    }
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
#[cfg(feature = "measure")]
pub mod measure;
mod voice;
mod work;

/// The window's keys. Pages on macOS hand these to the shell first.
pub fn bind_keys(cx: &mut gpui::App) {
    use actions::*;
    #[cfg(not(windows))]
    cx.on_action(|_: &Quit, cx| cx.quit());
    places::keys::bind_defaults(cx);
    let at = Some("Shell");
    cx.bind_keys([
        KeyBinding::new(key!("alt-p"), TalkPage, at),
        KeyBinding::new(key!("z"), Undo, at),
        KeyBinding::new(key!("shift-z"), Redo, at),
        KeyBinding::new("escape", Escape, at),
        // An open menu closes itself.
        KeyBinding::new("escape", gpui::NoAction {}, Some("Flyout")),
        KeyBinding::new(key!("c"), gpui_component::input::Copy, at),
        KeyBinding::new(key!("a"), gpui_component::input::SelectAll, at),
        KeyBinding::new("tab", NextSlot, Some("Calendar")),
        KeyBinding::new("tab", TurnField, Some("Field")),
        KeyBinding::new("shift-tab", PreviousSlot, Some("Calendar")),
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
    refresh_menus(cx);
}

/// Built again when the person changes keys, which the menus show.
#[cfg(target_os = "macos")]
fn refresh_menus(cx: &mut gpui::App) {
    use actions::*;
    use gpui::{Menu, MenuItem, OsAction, SystemMenuType};
    use gpui_base::input;
    let people = cx.try_global::<places::people::People>();
    let mut profiles: Vec<_> = people
        .iter()
        .flat_map(|p| &p.0)
        .map(|(id, name)| MenuItem::action(name.clone(), OpenProfile(*id)))
        .collect();
    if !profiles.is_empty() {
        profiles.push(MenuItem::separator());
    }
    profiles.push(MenuItem::action("New Profile…", NewProfile));
    profiles.push(MenuItem::action("Edit Profiles…", Profiles));
    cx.set_menus([
        Menu::new("Zephium").items([
            MenuItem::action("About Zephium", About),
            MenuItem::separator(),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Zephium", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowOthers),
            MenuItem::separator(),
            MenuItem::action("Quit Zephium", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Window", NewWindow),
            MenuItem::action("New Private Window", PrivateWindow),
            MenuItem::separator(),
            MenuItem::action("New Card", NewPage),
            MenuItem::action("Open Address…", FocusField),
            MenuItem::separator(),
            MenuItem::action("Save Page…", SavePage),
            MenuItem::action("Print…", PrintPage),
            MenuItem::separator(),
            MenuItem::action("Close Card", CloseCard),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Undo", Undo),
            MenuItem::action("Redo", Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action("Copy Link", CopyLink),
            MenuItem::action("Find in Page…", FindWords),
            MenuItem::action("Find Next", FindNext),
            MenuItem::action("Find Previous", FindPrevious),
        ]),
        Menu::new("View").items([
            MenuItem::action("Sidebar", ToggleSidebar),
            MenuItem::action("Downloads", Downloads),
            MenuItem::separator(),
            MenuItem::action("Notes", OpenNotes),
            MenuItem::action("New Note", BlankNote),
            MenuItem::action("Tasks", OpenTasks),
            MenuItem::action("Time", OpenTime),
            MenuItem::action("Ask", AskField),
            MenuItem::action("Ask About This Page", TalkPage),
            MenuItem::action("Reader", ReadPage),
            MenuItem::action("Capture Task", CatchTask),
            MenuItem::action("Save Passage to Notes", ClipNote),
            MenuItem::action("Save Page Picture to Notes", ClipPicture),
            MenuItem::action("Side by Side", SideBySide),
            MenuItem::action("View Source", PageSource),
            MenuItem::separator(),
            MenuItem::action("Usual Size", ShowAll),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
        ]),
        Menu::new("Go").items([
            MenuItem::action("Back", GoBack),
            MenuItem::action("Forward", GoForward),
            MenuItem::action("Reload Page", Reload),
            MenuItem::action("Reload Without Cache", HardReload),
            MenuItem::action("Stop Loading", StopPage),
            MenuItem::action("Inspector", Inspector),
            MenuItem::separator(),
            MenuItem::action("Reopen Closed Page", ReopenPage),
            MenuItem::action("Next Page", NextPage),
            MenuItem::action("Previous Page", PreviousPage),
            MenuItem::action("History", OpenHistory),
            MenuItem::action("Bookmarks", OpenBookmarks),
            MenuItem::action("All Downloads", OpenDownloads),
            MenuItem::action("Bookmark This Page", KeepPage),
            MenuItem::separator(),
            MenuItem::action("Next Recent Card", NextRecent),
            MenuItem::action("Previous Recent Card", PreviousRecent),
        ]),
        Menu::new("Profiles").items(profiles),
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
    Downloads,
    Recent,
    Previous,
    Reload,
    StopLoading,
    Back,
    Forward,
    SideBySide,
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

pub struct Shell {
    connected: connect::Connected,
    waiting_edits: RefCell<Vec<binding::Waiting>>,
    models: binding::Models,
    reads: HashMap<CardId, Task<()>>,
    /// A click on a page's picture, waiting for the page.
    pressed: Option<sight::Pressed>,
    captures: HashMap<CardId, Task<()>>,
    decoding: HashMap<CardId, Task<()>>,
    visible: Vec<CardId>,
    /// Pages an agent read, which the canvas doesn't show.
    unlaid: std::collections::HashSet<CardId>,
    window_visible: bool,
    details_at_rest: Option<gpui::Subscription>,
    details: Vec<CardId>,
    focus_note: Option<CardId>,
    /// What an agent put on the canvas for them, until it is there.
    stands: Option<(WorkspaceId, CardId)>,
    /// A note that was just added and never held words.
    fresh_note: Option<CardId>,
    /// The workspace the person just came from.
    left: Option<WorkspaceId>,
    updates: Option<Task<()>>,
    /// Takes what agents ask of this window.
    orders: Option<Task<()>>,
    read_limit: std::sync::Arc<tokio::sync::Semaphore>,
    store: Product,
    hiding: Option<hiding::Picking>,
    services: services::Services,
    pages: Rc<RefCell<Surfaces>>,
    board: Rc<RefCell<Board>>,
    canvas: Entity<Canvas>,
    projection: zephium_canvas::Projection,
    chrome: Chrome,
    focus: FocusHandle,
    field: FieldState,
    blank: blank::Blank,
    island: island::IslandState,
    capsule: capsule::CapsuleState,
    companion: conversation::ask::Speech,
    dialogue: Entity<conversation::dialogue::Dialogue>,
    around: Entity<conversation::point::Around>,
    /// What lies over the middle, the last to open at the end.
    layers: Vec<layers::Layer>,
    voice: voice::VoiceState,
    side: SideState,
    window_layer: Entity<view::WindowLayer>,
    page_overlays: Vec<gpui::Bounds<gpui::Pixels>>,
    // The controls themselves, without the extra clearance for native pages.
    field_bounds: gpui::Bounds<gpui::Pixels>,
    island_bounds: Option<gpui::Bounds<gpui::Pixels>>,
    tools: tools::Tools,
    dock: Spring,
    menu: Option<menu::Pointed>,
    /// The window is too narrow for the sidebar beside the canvas.
    narrow: bool,
    /// The sidebar stepped aside for a narrow window, not by the person.
    side_aside: bool,
    /// What the view went along to last, and from how near at least.
    followed: Option<(Rect, f32)>,
    /// The view is where it was left, and whether anything lies there is not
    /// known yet.
    unsure: bool,
    /// Where the view went to make room for the agent, and from where.
    gave_way: Option<(Camera, Camera)>,
    /// Where the view came to rest at what was asked last.
    rests: Option<rest::Rests>,
    /// Looks again once nothing in it moves any more.
    looks_again: Option<Task<()>>,
    /// How far down the field reached when the view last kept clear of it.
    /// How large the canvas was drawn last.
    held: gpui::Size<gpui::Pixels>,
    top: Spring,
    place: Place,
    front: page::Front,
    screen: page::screen::Screen,
    remove_after: Option<CardId>,
    returning: Option<over::Returning>,

    notes: HashMap<CardId, (Entity<NoteView>, Subscription)>,
    /// The title the system has for this window.
    titled: String,
    navigation: navigation::Navigation,
    recent: Vec<CardId>,
    switcher: Option<usize>,
    look: Look,
    /// The window's size at the last frame, in logical pixels.
    size: (f32, f32),
    asking: Vec<ask::Asking>,
    /// How high the open question came out, for the part of a page it covers.
    sheet_height: Rc<std::cell::Cell<f32>>,
    outside: std::collections::VecDeque<(u64, zephium_host::cards::outside::Permission)>,
    /// Sheets shown for a live page: card, sheet, and the page's own ticket.
    question_serial: u64,
    search: Entity<search::SearchLayer>,
    flow: flow::FlowState,
    page_notices: Vec<page_notices::Row>,
    silenced: Vec<zephium_core::permissions::PageOrigin>,
    downloads: Vec<downloads::Downloading>,
    downloads_place: downloads::DownloadsPlace,
    notices: notices::Notices,
    heard: heard::Heard,
    typing: typing::Typing,
    flow_layer: Entity<flow::FlowLayer>,
    answer_layer: Entity<answer::AnswerLayer>,
    session_layer: Entity<sessions::SessionLayer>,
    working: sessions::Working,
    day_layer: Entity<day::DayLayer>,
    work: work::Work,
    sight: day::Sight,
    running: Option<answer::Running>,
    places: places::PlacesState,
    everyday: places::everyday::Everyday,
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
#[derive(Clone)]
pub struct SearchAsked {
    pub depth: zephium_search::Depth,
    pub query: String,
    pub mode: search::Mode,
}

fn canvas_id(id: CardId) -> u128 {
    u128::from_be_bytes(id.bytes())
}

fn join(a: Rect, b: Rect) -> Rect {
    let x = a.origin.x.min(b.origin.x);
    let y = a.origin.y.min(b.origin.y);
    let e = Point::new(a.end().x.max(b.end().x), a.end().y.max(b.end().y));
    Rect::new(x, y, e.x - x, e.y - y)
}

impl Shell {
    pub fn new(
        store: Product,
        pages: Rc<RefCell<Surfaces>>,
        chrome: Chrome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(all(debug_assertions, feature = "check-app"))]
        check::opened(window, cx);
        creature::signs();
        let settings = &store.state.settings.value;
        zephium_ui::theme::set_reduce_motion(settings.enabled(Preference::Motion), cx);
        let hidden = matches!(settings.value(Preference::Sidebar), PreferenceValue::Text(mode) if mode == "hidden");
        let look = cx.look();

        let mut board = Board::new(look, cx.weak_entity());
        board.reduce_motion = look.reduce_motion;
        let board = Rc::new(RefCell::new(board));
        let painter = Painter::new(board.clone(), pages.clone());
        let style = canvas_style(&look);
        let canvas =
            cx.new(|cx| Canvas::new(Scene::default(), painter, style, 96 << 20, window, cx));
        let mut subs = vec![cx.subscribe_in(&canvas, window, Self::canvas_intent)];
        subs.push(cx.subscribe_in(&canvas, window, Self::visible_cards));
        subs.push(cx.observe(&canvas, |this: &mut Self, _, cx| this.hear_canvas(cx)));
        let around = cx.new(|cx| conversation::point::Around::new(&canvas, cx));
        subs.push(
            cx.observe_window_visibility(window, |s: &mut Self, visibility, window, cx| {
                s.set_window_visible(visibility.is_visible(), cx);
                s.account_time(window);
            }),
        );
        // A covered or inactive window may lose its live pages for a while:
        // keep a fresh picture of each so they come back as themselves.
        subs.push(
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                let active = window.is_window_active();
                this.account_time(window);
                this.came_or_went(active);
                if active {
                    this.store.link.in_front();
                }
                zephium_ui::theme::set_caret_live(active, cx);
                #[cfg(windows)]
                if active {
                    zephium_ui::theme::set_platform(crate::system::read(), cx);
                    this.wear_theme(cx);
                }
                if !active {
                    this.voice_blur(cx);
                    this.field.suggestions = None;
                    this.picture_live(cx);
                }
                // Live marks hold still behind other windows and pick up
                // again in front.
                cx.notify();
            }),
        );
        subs.push(cx.on_focus_lost(window, Self::keep_keyboard));
        cx.on_release(|s, _| {
            if !s.store.link.private {
                s.keep_unsent_note();
                let _ = s.store.link.attend(false, None);
            }
        })
        .detach();
        zephium_ui::theme::set_caret_live(window.is_window_active(), cx);
        let search = {
            let (canvas, board) = (canvas.clone(), board.clone());
            cx.new(|cx| {
                let mut layer = search::SearchLayer::new(canvas, cx);
                layer.board = Some(board);
                layer
            })
        };
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, e: &search::Chosen, window, cx| {
                this.choose_result(e, window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, e: &search::Complete, window, cx| {
                this.new_field(window, cx);
                this.write_in_field(&e.0, window, cx);
            },
        ));
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, e: &search::Learn, cx| {
                this.learn_steps(e, cx);
            }),
        );
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, _: &search::Alone, window, cx| {
                this.follow_alone(window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, e: &search::Handed, window, cx| {
                this.ask_about(e.0, &e.1, window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, e: &search::Compare, window, cx| {
                this.compare_in_field(e.0, window, cx);
            },
        ));
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, e: &search::Paired, _| {
                this.connected.tied.push((e.0, e.1));
                this.tie_searches();
            }),
        );
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, _: &search::Unlike, cx| {
                this.notice("Too little is known of this to compare it", cx);
            }),
        );
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, e: &search::Together, window, cx| {
                this.open_together(&e.0, window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, e: &search::Noted, window, cx| {
                this.note_found(e, window, cx);
            },
        ));
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, e: &search::Marked, cx| {
                this.bookmark_found(&e.0, cx);
            }),
        );
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, _: &search::TooMany, cx| {
                this.notice("Four pages fit beside each other", cx);
            }),
        );
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, _: &search::LaidOut, window, cx| {
                this.seat_pages(window, cx);
                if this.search.read(cx).unseen()
                    && this.search.read(cx).subject().is_some()
                    && matches!(this.place, Place::Canvas | Place::Closing(_))
                    && !this.canvas.read(cx).touched()
                {
                    this.frame_map(cx);
                } else {
                    this.rest_again(false, cx);
                }
                this.keep_answer_clear(cx)
            },
        ));
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, e: &search::Reopened, cx| {
                this.map_reopened(e.0, cx);
                if e.0.is_some() {
                    this.show_search(cx);
                } else {
                    this.show_folded(cx);
                }
            }),
        );
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, e: &search::Again, cx| {
                let search = e.0.clone();
                this.begin_search(search.clone(), cx);
                cx.emit(SearchAsked {
                    query: search.query.to_string(),
                    mode: search.mode,
                    depth: e.1,
                });
            }),
        );
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, e: &search::Spread, cx| {
                this.read_spread(e, cx)
            }),
        );
        subs.push(
            cx.subscribe(&search, |this: &mut Self, _, e: &search::Reveal, cx| {
                let Some(part) = e.0 else {
                    return this.come_to(Asked::Search, None, cx);
                };
                let to = camera::reveal(this.canvas.read(cx).camera(), part, this.area());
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
            cx.new(|cx| answer::AnswerLayer::new(canvas, cx))
        };
        // Its last height is known once nothing in it moves any more.
        subs.push(cx.observe(&answer_layer, |this: &mut Self, _, cx| {
            this.rest_again(false, cx)
        }));
        subs.push(cx.subscribe(
            &answer_layer,
            |this: &mut Self, _, e: &answer::AnswerIntent, cx| {
                if let answer::AnswerIntent::OpenSource(card) = e
                    && let Some(rect) = this.card(*card).map(|c| c.bounds.rect())
                {
                    let to = camera::reveal(this.canvas.read(cx).camera(), rect, this.area());
                    this.canvas.update(cx, |c, cx| c.glide(to, cx));
                }
                match e {
                    answer::AnswerIntent::Look(rect) => {
                        this.canvas.update(cx, |canvas, _| canvas.touch());
                        this.look_at(*rect, cx)
                    }
                    answer::AnswerIntent::Run(i) => cx.emit(i.clone()),
                    _ => cx.emit(e.clone()),
                }
            },
        ));
        let dialogue = conversation::dialogue::Dialogue::new(answer_layer.clone(), board.clone());
        let dialogue = cx.new(|_| dialogue);
        subs.push(cx.subscribe_in(
            &dialogue,
            window,
            |this: &mut Self, _, e: &conversation::dialogue::TalkIntent, window, cx| {
                this.talk_intent(e, window, cx)
            },
        ));
        let session_layer = {
            let canvas = canvas.clone();
            cx.new(|cx| sessions::SessionLayer::new(canvas, cx))
        };
        sessions::SessionLayer::speaks(&session_layer, cx);
        subs.push(cx.subscribe_in(
            &session_layer,
            window,
            |this: &mut Self, _, e: &sessions::SessionIntent, window, cx| {
                this.session_intent(e, window, cx)
            },
        ));
        subs.push(cx.subscribe_in(
            &answer_layer,
            window,
            |this: &mut Self, _, _: &answer::Seats, window, cx| this.seat_pages(window, cx),
        ));
        let day_layer = {
            let (shell, canvas) = (cx.weak_entity(), canvas.clone());
            cx.new(|cx| day::DayLayer::new(shell, canvas, cx))
        };
        let field = FieldState::new(window, cx, &mut subs);
        let owner = cx.weak_entity();
        let window_layer = cx.new(|_| view::WindowLayer(owner));
        let side = SideState::new(cx, settings.value(Preference::SidebarRows));
        let mut resolution = None;
        let pins = settings.value(Preference::Tools);
        let wide = settings.value(Preference::Width);
        subs.push(cx.observe_in(
            &canvas,
            window,
            move |this: &mut Self, canvas, window, cx| {
                let view = canvas.read(cx);
                if !view.manipulating() && !view.travelling() {
                    let next = (
                        view.camera().zoom(),
                        window.scale_factor(),
                        this.place.card(),
                    );
                    if resolution.replace(next) != Some(next) {
                        for id in this.visible.clone() {
                            if this.card(id).is_some_and(|c| {
                                matches!(c.kind, CardKind::Image(_) | CardKind::Piece(_))
                            }) {
                                this.read_card(id, window, cx);
                            }
                        }
                    }
                }
                if this.side.follow_selection(&canvas.read(cx).selection) {
                    gpui::App::notify(cx, this.side.layer.entity_id());
                }
            },
        ));
        let empty = store.state.canvas.cards.is_empty();
        let typing = typing::Typing::new(canvas.read(cx).focus_handle(cx));
        let mut shell = Self {
            hiding: None,
            services: Default::default(),
            connected: Default::default(),
            waiting_edits: Default::default(),
            models: binding::Models::new(&store.state, cx),
            reads: Default::default(),
            captures: Default::default(),
            decoding: Default::default(),
            pressed: None,
            visible: Vec::new(),
            unlaid: Default::default(),
            window_visible: window.is_visible(),
            details_at_rest: None,
            details: Vec::new(),
            focus_note: None,
            stands: None,
            fresh_note: None,
            left: None,
            updates: None,
            orders: None,
            read_limit: std::sync::Arc::new(tokio::sync::Semaphore::new(2)),
            store,
            pages,
            board,
            projection: canvas.read(cx).projection.clone(),
            canvas,
            chrome,
            focus: cx.focus_handle(),
            field,
            blank: blank::Blank::default(),
            side,
            tools: tools::Tools::new(hidden, &pins, &wide, cx),
            dock: Spring::new(if empty { 0. } else { 1. }),
            menu: None,
            narrow: false,
            window_layer,
            page_overlays: Vec::new(),
            field_bounds: Default::default(),
            island_bounds: None,
            side_aside: false,
            followed: None,
            unsure: false,
            gave_way: None,
            rests: None,
            looks_again: None,
            held: Default::default(),
            island: Default::default(),
            capsule: Default::default(),
            companion: Default::default(),
            dialogue,
            around,
            layers: vec![],
            voice: Default::default(),
            top: Spring::new(0.),
            place: Place::Canvas,
            front: Default::default(),
            screen: Default::default(),
            remove_after: None,
            returning: None,

            notes: HashMap::new(),
            titled: String::new(),
            navigation: Default::default(),
            recent: Vec::new(),
            switcher: None,
            look,
            size: {
                let s = window.viewport_size();
                (f32::from(s.width), f32::from(s.height))
            },
            asking: Vec::new(),
            sheet_height: Default::default(),
            outside: Default::default(),
            question_serial: 0,
            search,
            flow: Default::default(),
            page_notices: Vec::new(),
            silenced: Vec::new(),
            downloads: Vec::new(),
            downloads_place: Default::default(),
            notices: Default::default(),
            heard: Default::default(),
            typing,
            flow_layer,
            answer_layer,
            session_layer,
            working: Default::default(),
            day_layer,
            work: Default::default(),
            sight: None,
            running: None,
            places: Default::default(),
            everyday: Default::default(),
            draw_searches: false,
            _subs: subs,
        };
        #[cfg(windows)]
        shell.observe_voice_window(window, cx);
        shell.sync(None, window, cx);
        shell.frame_cards(window, cx);
        // From here on somebody in the window always has the keyboard: the
        // canvas, until a page that comes back takes it.
        shell.focus_canvas(window, cx);
        shell.listen(window, cx);
        shell.connect(window, cx);
        if shell.store.link.private {
            shell.wait_in_field(window, cx);
        }
        if !shell.store.link.private && shell.pages.borrow().main.is_some() {
            shell.browse(
                zephium_host::contract::Ask::Extension(
                    zephium_host::extensions::ExtensionAsk::List,
                ),
                cx,
            );
        }
        for app in &shell.store.state.places.apps {
            if let Some(site) = media::site(&app.url)
                && let Some(mark) = media::bundled_mark(&site)
            {
                let mark = std::sync::Arc::new(mark);
                shell.board.borrow_mut().media.set_site_icon(site, mark, cx);
            }
            shell.pages.borrow_mut().fetch_icon(&app.url);
        }
        shell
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
        self.update_shapes(&[], &[], cx);
        self.search.update(cx, |_, cx| cx.notify());
        self.flow_layer.update(cx, |s, cx| s.set_look(look, cx));
        self.answer_layer.update(cx, |_, cx| cx.notify());
        self.session_layer.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub fn window_failed(&mut self, message: &'static str, cx: &mut Context<Self>) {
        self.notice(message, cx);
    }

    pub fn interrupted(&mut self, cx: &mut Context<Self>) {
        self.notice("Zephium didn’t finish closing.", cx);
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

    /// Starts drawing `search` on the canvas and moves the view to it once.
    /// It lies under the last one, which folds to its line. Results that are
    /// added later never move the view.
    pub fn begin_search(&mut self, s: search::Search, cx: &mut Context<Self>) {
        if self
            .pages
            .borrow()
            .search()
            .and_then(|source| source.shortcut(&s.query))
            .is_some()
        {
            return;
        }
        self.begin_map(s, None, cx);
    }

    fn begin_map(&mut self, s: search::Search, card: Option<CardId>, cx: &mut Context<Self>) {
        if let Some(here) = self.workspace() {
            self.connected.left_open.remove(&here);
        }
        let rate = self.field.rate.as_ref();
        let rate = rate.filter(|(words, _)| words.trim() == s.query.trim());
        let said = rate.map(|(words, answer)| zephium_search::Said::of(answer, words));
        let origin = self.column_origin(cx);
        let room = self.room();
        self.search
            .update(cx, |l, cx| l.resume(s, said, card, origin, room, cx));
        if self.search.read(cx).unseen() {
            self.lead_view(cx);
            self.frame_map(cx);
        }
    }

    /// Where the column of searches begins: where the first of them was put,
    /// or under everything that was there before it. New cards of the store
    /// go by the same rule, so it is the same place the next time.
    fn column_origin(&self, cx: &gpui::App) -> Point {
        if let Some(column) = self.search.read(cx).column() {
            return column;
        }
        let stored = &self.store.link.current().canvas.cards;
        let first = stored
            .iter()
            .filter(|c| matches!(c.kind, CardKind::Search(_)))
            .filter(|c| !self.run_cards().contains_key(&c.id))
            .min_by_key(|c| c.id.bytes());
        if let Some(first) = first {
            return first.bounds.rect().origin;
        }
        let below = stored
            .iter()
            .filter(|c| !self.navigation.closing.contains(&c.id))
            .map(|c| c.bounds.rect())
            .chain(self.answer_room(cx))
            .chain(self.connected.workflow.rect)
            .map(|r| r.end().y + 48.)
            .fold(0., f32::max);
        Point::new(0., below)
    }

    /// The view that shows `first` from its first line, in all its width.
    fn at_its_top(&self, first: Rect) -> Camera {
        let area = self.area();
        let free = area.free;
        let air = f32::from(zephium_ui::tokens::space::s24());
        let z = (free.size.x / first.size.x).clamp(0.5, 1.);
        let left = free.origin.x + (free.size.x - first.size.x * z) / 2.;
        let from = area.view.center() - Point::new(left, free.origin.y + air);
        Camera::new(first.origin + from.scaled(1. / z), z)
    }

    /// Where little more than folded searches is left, it is shown at a size
    /// that can be read. Among other things the view stays as it was.
    fn show_folded(&mut self, cx: &mut Context<Self>) {
        let is_alone = !self.has_answers()
            && self.answer_layer.read(cx).is_empty()
            && self.flow_layer.read(cx).is_empty();
        if self.place != Place::Canvas || !is_alone {
            return;
        }
        let free = self.area().free.size;
        let high = free.y - f32::from(zephium_ui::tokens::space::s24());
        let Some(folded) = self.search.read(cx).folded_view(high) else {
            return;
        };
        let cards = self.cards().iter();
        let others = cards.filter(|c| !matches!(c.kind, CardKind::Search(_)));
        let all = others.fold(folded, |all, c| join(all, c.bounds.rect()));
        let has_room = all.size.x <= free.x.max(folded.size.x) && all.size.y <= high;
        if all == folded || has_room {
            let to = self.at_its_top(all);
            self.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
        }
    }

    fn frame_map(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.place, Place::Canvas | Place::Closing(_)) {
            return cx.notify();
        }
        // The first engine results and their camera appear together.
        let subject = self.search.read(cx).subject();
        let is_there = subject.is_some_and(|s| s.engine().is_some() && !s.hits().is_empty());
        let within = match is_there {
            true => std::time::Duration::ZERO,
            false => motion::lead(),
        };
        self.come_to(Asked::Search, Some(within), cx);
    }

    /// Tells the searches which pages were opened from them, and what else
    /// lies on the canvas for their column to go around.
    fn link_search(&mut self, cx: &mut Context<Self>) {
        self.search_came();
        self.tie_searches();
        let view = &self.store.state.canvas;
        let mut opened: HashMap<CardId, Vec<search::Opened>> = HashMap::new();
        let mut taken: Vec<Rect> = self.connected.workflow.rect.into_iter().collect();
        let mut notes = HashMap::new();
        for c in self.cards() {
            if matches!(c.kind, CardKind::Search(_)) || self.navigation.closing.contains(&c.id) {
                continue;
            }
            let placed = c.placed_by == m::PlacedBy::Person
                || self.store.placing.contains_key(&(view.workspace.id, c.id));
            let from = self.found_by(c);
            let about = match (&c.kind, c.origin) {
                (CardKind::Note(_), Origin::Card(search)) => {
                    let row = self.card(search);
                    row.filter(|row| matches!(row.kind, CardKind::Search(_)))
                }
                _ => None,
            };
            if let Some(about) = about {
                notes.insert(about.id, search::Note { card: c.id, placed });
            }
            if from.is_none() && about.is_none() || placed {
                taken.push(c.bounds.rect());
            }
            if let Some((search, key)) = from {
                opened.entry(search).or_default().push(search::Opened {
                    card: c.id,
                    key,
                    title: c.title.clone().into(),
                    url: self.page_url(c.id).map(Into::into),
                    mark: {
                        let board = self.board.borrow();
                        let site = board.faces.get(&c.id).and_then(|f| f.site.as_deref());
                        board.icon(c.id, site)
                    },
                    placed,
                });
            }
        }
        for pages in opened.values_mut() {
            pages.sort_unstable_by_key(|p| std::cmp::Reverse(p.card.bytes()));
        }
        let there = |id: &CardId| self.keeps_search(*id);
        let is_search = |id: &CardId| {
            self.card(*id)
                .is_some_and(|c| matches!(c.kind, CardKind::Search(_)))
        };
        let pairs = view.connections.iter().map(|(from, to)| [*from, *to]);
        let pairs = pairs.filter(|pair| pair.iter().all(is_search)).collect();
        self.search.update(cx, |l, cx| {
            l.keep_only(there, cx);
            l.set_cards(opened, taken, pairs, notes, cx)
        });
        self.link_note(cx);
    }

    /// The search a page was opened from, straight or over other pages, and
    /// what stands there for the first of them.
    fn found_by(&self, card: &m::Card) -> Option<(CardId, u64)> {
        let mut origin = card.origin;
        for _ in 0..16 {
            match origin {
                Origin::Result(search, key) => return Some((search, key)),
                Origin::Card(parent) => origin = self.card(parent)?.origin,
                _ => return None,
            }
        }
        None
    }

    /// Lays the pages of the searches where the column has room for them.
    fn seat_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read: Vec<(CardId, Rect)> = self.answer_layer.read(cx).seats().to_vec();
        self.answer_layer.update(cx, |l, cx| l.have_seats(cx));
        let clear: Vec<Rect> = (self.search.read(cx).clearing().into_iter())
            .chain(self.answer_layer.read(cx).clearing())
            .collect();
        if self.board.borrow().clear != clear {
            self.board.borrow_mut().clear = clear;
            self.canvas.update(cx, |_, cx| cx.notify());
        }
        self.board.borrow_mut().seated = (self.search.read(cx).seated().into_iter())
            .chain((self.answer_layer.read(cx).seated_pages()).map(|card| (card, board::READ_WIDE)))
            .collect();
        if self.board.borrow().unread != *self.answer_layer.read(cx).unread() {
            (self.board.borrow_mut().unread).clone_from(self.answer_layer.read(cx).unread());
            self.canvas.update(cx, |_, cx| cx.notify());
        }
        let seats: HashMap<CardId, Bounds> = self
            .search
            .read(cx)
            .seats()
            .into_iter()
            .chain(read)
            .map(|(card, r)| (card, Bounds::from_rect(r)))
            .collect();
        let tucked = self.search.read(cx).tucked().collect();
        self.board.borrow_mut().tucked = tucked;
        // Once a page is closed all of it is seen again, as before it came.
        let is_back = self.search.update(cx, |l, _| l.take_back());
        if is_back && self.place == Place::Canvas && self.is_at_rest(cx) {
            self.come_to(Asked::Search, None, cx);
        }
        if seats == self.store.seats {
            return;
        }
        let old = self.store.state.canvas.clone();
        self.store.seats = seats;
        self.store.show_placing();
        self.sync(Some(&old), window, cx);
        // A page grows out of what was pressed for it.
        let grows = self.search.update(cx, |l, _| l.take_growing());
        if let Some((card, from)) = grows {
            let seen = board::face::Seen::of(card, &self.board.borrow());
            self.search.update(cx, |l, _| l.page_comes = seen);
            let id = canvas_id(card);
            self.canvas
                .update(cx, |canvas, cx| canvas.grow(id, from, cx));
        }
    }

    /// Shows the search that is open, with the page beside it.
    pub fn show_search(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, _| canvas.touch());
        if self.place != Place::Canvas {
            return;
        }
        self.come_to(Asked::Search, None, cx);
    }

    /// A free place on the canvas to the right of every card, for something
    /// new that should sit beside them: a search, pieces, a run's board.
    pub fn free_spot(&self) -> Point {
        let laid = self.cards().iter().filter(|c| self.laid(c));
        match laid.map(|c| c.bounds.rect()).reduce(join) {
            Some(all) => Point::new(all.end().x + 160., all.origin.y),
            None => Point::new(0., 0.),
        }
    }

    fn set_window_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.window_visible = visible;
        self.canvas
            .update(cx, |c, cx| c.set_window_visible(visible, cx));
        if !visible {
            self.top.jump(self.top.target());
            self.dock.jump(self.dock.target());
            for opening in [
                &mut self.tools.kept,
                &mut self.tools.out,
                &mut self.tools.aside,
            ] {
                opening.jump(opening.heads_open());
            }
            #[cfg(windows)]
            self.voice_blur(cx);
        }
    }

    fn reduce(&self) -> bool {
        !self.window_visible || self.look.reduce_motion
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
            c.selection.select(canvas_id(card), false);
            cx.notify();
        });
    }

    /// Types into the field, as from the keyboard.
    pub fn type_in_field(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.input.update(cx, |s, cx| {
            s.set_value(text.to_owned(), window, cx);
        });
        self.field.focus(window, cx);
        self.suggest(cx);
        cx.notify();
    }

    /// Opens the app at `index` in the sidebar, as a click on its tile would.
    pub fn open_app_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(app) = self.store.state.places.apps.get(index).map(|a| a.id) {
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

    fn submit(&mut self, intent: Intent, _window: &mut Window, cx: &mut Context<Self>) {
        self.enqueue(m::Ask::Edit(intent));
        cx.notify();
    }

    fn workspace(&self) -> Option<WorkspaceId> {
        self.store.state.canvas.scope.workspace
    }

    /// Everything that lies on the canvas, whether it is in sight or not.
    fn choose_all(&mut self, cx: &mut Context<Self>) -> bool {
        if self.place != Place::Canvas {
            return false;
        }
        let all = self.cards().iter().filter(|c| self.laid(c));
        let all: Vec<_> = all.map(|c| canvas_id(c.id)).collect();
        self.canvas.update(cx, |c, cx| c.choose(all, cx));
        true
    }
    fn canvas_selection(&self, cx: &gpui::App) -> Vec<CardId> {
        let selected = &self.canvas.read(cx).selection.ids;
        self.cards()
            .iter()
            .filter(|c| selected.contains(&canvas_id(c.id)))
            .map(|c| c.id)
            .collect()
    }
    fn cards(&self) -> &[std::sync::Arc<m::Card>] {
        &self.store.state.canvas.cards
    }
    fn card(&self, id: CardId) -> Option<&m::Card> {
        self.store.state.canvas.card(id)
    }

    /// Whether a run lays this card out, beside its answer.
    fn is_run_card(&self, card: &m::Card) -> bool {
        if matches!(card.kind, CardKind::Note(_)) && matches!(card.origin, m::Origin::Card(_)) {
            return false;
        }
        let runs = self.run_cards();
        let parent = card.origin.parent();
        runs.contains_key(&card.id) || parent.is_some_and(|p| runs.contains_key(&p))
    }

    /// Each group of more than one card: where it begins and what it is called.
    fn shapes(&self) -> Vec<Shape> {
        let board = self.board.borrow();
        let groups = self.store.state.canvas.canvas_groups().into_iter();
        groups
            .filter(|(_, cards)| cards.len() > 1 && !cards.iter().any(|c| self.is_run_card(c)))
            // What was opened from a search lies under its name.
            .filter(|(_, cards)| !cards.iter().any(|c| self.store.seats.contains_key(&c.id)))
            .filter_map(|(group, cards)| {
                Some(Shape {
                    key: (u128::from_be_bytes(group.id.bytes()), 0),
                    rect: first_row(&cards)?,
                    name: name_of_group(group, &cards, &board).into(),
                    count: cards.len(),
                })
            })
            .collect()
    }

    /// Which card came out of which: a page from the page its link was on, and
    /// what the store says belongs together.
    fn connections(&self) -> Vec<(u128, u128)> {
        let canvas = &self.store.state.canvas;
        let opened = canvas
            .cards
            .iter()
            .filter_map(|card| Some((card.origin.parent()?, card.id)));
        let kept = canvas.connections.iter().copied();
        // What a coding agent does is a thing like the others.
        let works = |id: &CardId| {
            let card = self.run_cards().get(id);
            card.is_some_and(|c| matches!(c.kind, CardKind::AgentSession(_)))
        };
        let runs = |id: CardId| {
            let card = canvas.card(id);
            !works(&id) && card.is_none_or(|card| self.is_run_card(card))
        };
        let given = self.given_lines();
        let mut pairs: Vec<_> = kept
            .chain(opened)
            .chain(given)
            .filter(|p| p.0 != p.1)
            .collect();
        pairs.sort_unstable();
        pairs.dedup();
        pairs.retain(|(from, to)| !runs(*from) && !runs(*to));
        // A search's map draws its own lines to what was kept from it.
        pairs.retain(|(from, _)| self.store.subject(*from).is_none());
        pairs
            .into_iter()
            .map(|(from, to)| (canvas_id(from), canvas_id(to)))
            .collect()
    }

    fn update_shapes(&self, changed: &[(u128, Rect)], removed: &[u128], cx: &mut Context<Self>) {
        let (shapes, connections) = (self.shapes(), self.connections());
        self.canvas.update(cx, |canvas, cx| {
            canvas.update_scene(changed, removed, shapes, connections, cx)
        });
    }

    // Workspaces --------------------------------------------------------------

    // A space changes as one frame. Keep the current surface until its
    // replacement has arrived, so the canvas underneath never flashes.
    fn leave_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_rename(cx);
        self.save_scroll();
        self.pages.borrow_mut().save_positions();
        if let Some(id) = self.place.card() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        self.save_camera(cx);
        self.left = None;
    }

    fn leave_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_space(window, cx);
        self.place = Place::Canvas;
        self.drop_sides();
        self.board.borrow_mut().open = None;
        self.top.set(0., true);
        self.left = self.workspace();
    }

    fn switch_workspace(&mut self, w: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        self.show_panel(None, cx);
        if Some(w) == self.workspace() && self.place == Place::Canvas {
            return;
        }
        if Some(w) != self.workspace() {
            self.leave_workspace(window, cx);
            self.then(m::Ask::Enter(w), Self::switched);
            return;
        } else {
            self.go_back(window, cx);
        }
        self.focus_canvas(window, cx);
    }

    /// A new workspace, unnamed until the person names it or the host names it.
    fn create_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ws = &self.store.state.canvas.workspace;
        if ws.day.is_none() && ws.name.is_empty() && ws.hint.is_none() {
            self.switch_workspace(ws.id, window, cx);
            return self.wait_in_field(window, cx);
        }
        let name = String::new();
        let old = self.workspace();
        self.leave_workspace(window, cx);
        self.field_for_new(window, cx);
        self.then(
            m::Ask::Edit(Intent::CreateWorkspace(name)),
            move |this, done, window, cx| {
                this.switched(done, window, cx);
                this.field_in_new(old, window, cx);
            },
        );
    }
    fn select_space(&mut self, space: m::SpaceId, window: &mut Window, cx: &mut Context<Self>) {
        if space == self.store.state.places.space {
            return;
        }
        self.leave_space(window, cx);
        self.then(m::Ask::Today(space), Self::switched);
    }
    fn create_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = format!("Space {}", self.store.state.places.spaces.len() + 1);
        self.leave_space(window, cx);
        self.then(m::Ask::NewSpace(name), |this, done, w, cx| {
            if done
                .as_ref()
                .is_some_and(|d| d.workspace == this.workspace())
            {
                this.switched(done, w, cx);
                this.rename_space(w, cx);
            }
        });
    }

    // Cards ---------------------------------------------------------------------

    fn open_document(&self, path: std::path::PathBuf, center: (i32, i32)) {
        self.then(m::Ask::Document(path, center, None), |s, done, w, cx| {
            if let Some(id) = done.and_then(|d| d.card) {
                s.open_card(id, w, cx)
            } else {
                s.notice("Couldn’t open this PDF.", cx)
            }
        });
    }

    fn open_page(&self, url: String, origin: Origin) {
        self.then_page(
            m::Ask::Edit(Intent::Open {
                content: Open::Page {
                    url,
                    title: String::new(),
                },
                origin,
            }),
            origin == Origin::Field || self.place != Place::Canvas,
            move |this, d, w, cx| this.page_saved(origin, None, d, w, cx),
        );
    }
    fn new_note(&self, text: String) {
        let fresh = note::is_blank(&text);
        self.then(
            m::Ask::Note {
                note: None,
                text: text.into(),
            },
            move |this, done, window, cx| {
                if let Some(id) = done.as_ref().and_then(|d| d.card).filter(|_| fresh) {
                    this.fresh_note = Some(id);
                }
                this.note_saved(done, window, cx)
            },
        );
    }

    /// Gives the note that waits for it the keyboard. A card out of sight is
    /// not drawn and could not hold it, so on the way there it waits on.
    pub(crate) fn take_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.focus_note else {
            return;
        };
        if self.canvas.read(cx).travelling() {
            return;
        }
        if let Some(note) = self.notes.get(&id).map(|v| v.0.clone()) {
            self.focus_note = None;
            note.update(cx, |n, cx| n.focus(window, cx));
        }
    }

    /// Leaves a note nothing was ever written in, which then goes again.
    pub(super) fn drop_fresh_note(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.fresh_note else {
            return false;
        };
        let note = self.notes.get(&id).map(|n| n.0.read(cx));
        let coming = self.focus_note == Some(id);
        let left = match note {
            Some(note) => (coming || note.is_written(window, cx)) && note.is_empty(cx),
            None => coming,
        };
        if !left || self.place != Place::Canvas {
            return false;
        }
        (self.fresh_note, self.focus_note) = (None, None);
        self.focus_canvas(window, cx);
        self.remove(vec![id], window, cx);
        true
    }

    /// Opens what a card holds: pages and pictures fill the view, notes take the keyboard.
    fn open_card(&mut self, id: CardId, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.sealed() {
            return;
        }
        self.show_panel(None, cx);
        let product = &self.store;
        if !product.state.canvas.documents.contains_key(&id)
            && product.state.canvas.bindings.anonymous.contains(&id)
            && let Some(changed) = product.state.canvas.bindings.cards.get(&id)
        {
            self.then(m::Ask::Visit(id, *changed), move |this, done, w, cx| {
                if done.is_some() && !this.store.state.canvas.bindings.anonymous.contains(&id) {
                    this.enter_card(id, w, cx);
                }
            });
            return;
        }
        self.enter_card(id, window, cx);
    }

    // The canvas keeps its camera. An app has no rectangle to travel to.
    pub fn show_page(&mut self, id: CardId, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.sealed() {
            return;
        }
        if !self
            .card(id)
            .is_some_and(|c| matches!(c.kind, CardKind::Page(_)))
        {
            return self.enter_card(id, window, cx);
        }
        if let Some(old) = self.place.card().filter(|old| *old != id) {
            self.pages.borrow_mut().blur(old, &self.focus, window, cx);
        }
        self.drop_sides();
        self.show_panel(None, cx);
        self.field.close(window, cx);
        self.focus_note = None;
        self.touch(id);
        self.save_camera(cx);
        self.canvas
            .update(cx, |c, cx| c.enter_now(canvas_id(id), cx));
        self.place = Place::Opening(id);
        self.top.set(1., true);
        {
            let mut pages = self.pages.borrow_mut();
            pages.claim(id);
            pages.focus_on_arrival(id, window, cx);
            if window.is_visible()
                && let Some((_, at)) = self.opening_page(window)
            {
                pages.open_early(&self.store.link, id, at, window, cx);
            }
        }
        self.arrived(Some(id), window, cx);
    }

    /// An app's page, or one an agent only read: the canvas has nothing to
    /// travel to or back from.
    fn has_no_place(&self, id: CardId) -> bool {
        self.store.state.canvas.app(id).is_some() || self.unlaid.contains(&id)
    }

    /// A page on its way may be left out of the canvas from now on. The way
    /// to it then leads nowhere, and it is there at once.
    fn open_without_way(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Place::Opening(id) = self.place
            && self.unlaid.contains(&id)
        {
            self.show_page(id, window, cx);
        }
    }

    fn enter_card(&mut self, id: CardId, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_no_place(id) {
            return self.show_page(id, window, cx);
        }

        let Some(card) = self.card(id).cloned() else {
            return;
        };
        let new_note = self.focus_note.take() == Some(id);
        self.save_camera(cx);
        self.touch(id);
        if matches!(
            card.kind,
            CardKind::Note(_) | CardKind::File(_) | CardKind::Search(_)
        ) {
            self.leave_card(true, window, cx);
        }
        if self.enter_side(id, window, cx) {
            return;
        }
        match card.kind {
            CardKind::Calendar => self.open_calendar(false, window, cx),
            CardKind::Task(task) => self.open_pin(task, window, cx),
            CardKind::Note(note) if !new_note && !self.store.link.private => {
                let view = self.area().view;
                let start = self
                    .canvas
                    .read(cx)
                    .camera()
                    .project(card.bounds.rect(), view);
                self.open_notebook(note, start, window, cx);
            }
            CardKind::Note(_) => {
                self.go_to(id, cx);
                self.focus_note = Some(id);
                if self.notes.contains_key(&id) {
                    self.take_note(window, cx);
                } else {
                    self.read_card(id, window, cx);
                }
            }
            CardKind::Search(_) | CardKind::File(_) => self.go_to(id, cx),
            CardKind::Answer(_)
            | CardKind::AgentSession(_)
            | CardKind::WorkflowBoard(_)
            | CardKind::Table(_)
            | CardKind::Objective(_)
            | CardKind::Artifact { .. } => return,
            CardKind::Page(_) | CardKind::Image(_) | CardKind::Piece(_) => {
                if let Some(open) = self.place.card()
                    && open != id
                {
                    self.pages.borrow_mut().blur(open, &self.focus, window, cx);
                }
                self.pages.borrow_mut().claim(id);
                self.field.close(window, cx);
                if matches!(card.kind, CardKind::Page(_)) {
                    self.pages.borrow_mut().focus_on_arrival(id, window, cx);
                    // Both sides are known at the end of the command. Queue the
                    // view before the canvas takes its first step.
                    cx.defer_in(window, move |s, w, cx| {
                        if !s.store.link.sealed()
                            && s.place == Place::Opening(id)
                            && w.is_visible()
                            && let Some((_, at)) = s.opening_page(w)
                        {
                            s.pages
                                .borrow_mut()
                                .open_early(&s.store.link, id, at, w, cx);
                        }
                    });
                }
                self.board.borrow_mut().open = None;
                self.carry(id, cx);
                self.canvas.update(cx, |c, cx| c.enter(canvas_id(id), cx));
                self.place = Place::Opening(id);
            }
        }
        cx.notify();
    }

    /// Says how high the page of a card gets on its way, so it is laid out
    /// once for the whole of it.
    fn carry(&mut self, id: CardId, cx: &mut Context<Self>) {
        let view = self.canvas.read(cx).viewport().size;
        let highest = self
            .card(id)
            .map(|card| (id, board::highest(card.bounds.rect().size, view)));
        self.board.borrow_mut().highest = highest;
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_card(false, window, cx);
    }

    fn leave_card(&mut self, immediately: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.place.card() else {
            return;
        };
        if !immediately && matches!(self.place, Place::Closing(_)) {
            return;
        }
        #[cfg(windows)]
        self.leave_voice_page(cx);
        self.field.close(window, cx);
        self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        if let Some(beside) = self.front.beside.take() {
            let mut pages = self.pages.borrow_mut();
            pages.blur(beside.card, &self.focus, window, cx);
        }
        let elsewhere = self.view_without(id, cx);
        if immediately || self.has_no_place(id) {
            self.canvas.update(cx, |c, cx| {
                c.set_camera(elsewhere.or(c.home()).unwrap_or(c.camera()), cx)
            });
            self.top.set(0., true);
            self.arrived(None, window, cx);
            return;
        }
        self.top.set(0., self.reduce());
        self.place = Place::Closing(id);
        self.board.borrow_mut().open = None;
        if self.remove_after != Some(id) {
            // For the card, where it ends up too small to be live.
            self.pages.borrow_mut().capture(id);
        }
        self.carry(id, cx);
        self.canvas.update(cx, |c, cx| match elsewhere {
            Some(to) => c.back_to(to, cx),
            None => c.back(cx),
        });
        cx.notify();
    }

    fn arrived(&mut self, entered: Option<CardId>, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.sealed() {
            return;
        }
        self.stays_here(window, cx);
        self.companion.stays = false;
        match entered {
            Some(id) => {
                let opening = self.place == Place::Opening(id);
                self.place = Place::Open(id);
                let mut board = self.board.borrow_mut();
                board.open = Some(id);
                // It is read whole now, no longer used where it lay.
                board.in_use = None;
                drop(board);
                self.top.set(1., self.reduce());
                if self.open_page_id() == Some(id)
                    && !self.writes_aside(window, cx)
                    && !self.field.open
                    && !self.asking.iter().any(|a| a.card == id)
                {
                    let mut pages = self.pages.borrow_mut();
                    if opening {
                        pages.give_keyboard(Some(id), window, cx);
                    } else {
                        pages.focus(id, window, cx);
                    }
                }
                if self.store.state.canvas.front() != Some(id) {
                    self.submit(Intent::SetOpen(id, true), window, cx);
                }
                self.picture_soon(id, motion::open(), cx);
            }
            None => {
                let left = self.place.card();
                let page = left.and_then(|id| self.page_state(id));
                let page = page.map(|page| page.url.clone());
                if let Some(id) = left {
                    self.submit(Intent::SetOpen(id, false), window, cx);
                }
                self.place = Place::Canvas;
                self.board.borrow_mut().open = None;
                let agent = &self.connected.agent;
                if agent.done || self.answer_layer.read(cx).says() {
                    self.face_waiting(cx);
                }
                if let Some(id) = self.remove_after.take() {
                    self.remove(vec![id], window, cx);
                }
                // The view also moves by itself, and the map moves it to what
                // its keys lead to: who has the keyboard then keeps it. So
                // does a field opened while the page was still on its way.
                let held = if left.is_some() {
                    window.focused(cx).is_some()
                        && !self.focus.is_focused(window)
                        && (self.field.open || !self.field.focused(window, cx))
                } else {
                    window.focused(cx).is_some()
                };
                if !held {
                    self.focus_canvas(window, cx);
                }
                if let Some((id, page)) = left.zip(page)
                    && let Some(asked) = self.answered_engine(&page)
                {
                    // It was only there to be answered.
                    self.remove(vec![id], window, cx);
                    self.ask_again(&asked, cx);
                }
            }
        }
        cx.notify();
    }

    fn remove(&mut self, ids: Vec<CardId>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.warn_pdf_close(&ids, window, cx) {
            self.remove_confirmed(ids, window, cx)
        }
    }
    fn remove_confirmed(&mut self, ids: Vec<CardId>, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        if self.front_card().is_some_and(|id| ids.contains(&id)) {
            self.leave_voice_page(cx);
        }
        if !ids.is_empty() {
            self.closing_pages(&ids, window, cx);
            let closing = ids.clone();
            self.then(m::Ask::Remove(ids), move |s, _, _, cx| {
                for id in closing {
                    s.navigation.closing.remove(&id);
                }
                cx.notify();
            });
            cx.notify();
        }
    }

    fn close_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.is_some() {
            self.close_highlight(window, cx);
            return;
        }
        #[cfg(windows)]
        if self.front_card().is_some() {
            self.leave_voice_page(cx);
        }
        if self.close_side(window, cx) {
            return;
        }
        match self.place {
            Place::Open(id) | Place::Opening(id) => {
                if self.is_pdf(id) || self.successor(&[id]).is_some() {
                    self.remove(vec![id], window, cx);
                    return;
                }
                self.remove_after = Some(id);
                self.go_back(window, cx);
            }
            Place::Closing(_) => {}
            Place::Canvas => {
                let mut ids = self.canvas_selection(cx);
                if ids.is_empty() {
                    ids.extend(self.canvas.read(cx).selection.focus.map(CardId::from));
                }
                if ids.is_empty() && self.close_beside(window, cx) {
                    return;
                }
                self.remove(ids, window, cx);
            }
        }
    }

    /// The page that lies open beside its search, while the canvas is in front.
    pub(super) fn page_beside(&self, cx: &gpui::App) -> Option<CardId> {
        let is_free = self.place == Place::Canvas && self.places.open.is_none();
        let (card, _) = self.search.read(cx).seated().filter(|_| is_free)?;
        // One that lies out of view is not what they mean.
        let there = self.canvas.read(cx).shown(canvas_id(card))?;
        let seen = self.canvas.read(cx).heading();
        let seen = seen.visible(self.area().view);
        let middle = Rect {
            origin: there.center(),
            size: Point::new(1., 1.),
        };
        seen.overlaps(middle).then_some(card)
    }

    /// All pictures or videos of what was found stand beside it.
    pub(super) fn has_wall(&self, cx: &gpui::App) -> bool {
        let is_free = self.place == Place::Canvas && self.places.open.is_none();
        is_free && self.search.read(cx).is_spread()
    }

    /// It goes back into what it was opened from.
    pub(super) fn close_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(card) = self.page_beside(cx) else {
            return self.has_wall(cx) && self.search.update(cx, |l, cx| l.step_out(cx));
        };
        if self.navigation.closing.contains(&card) {
            return true;
        }
        if self.board.borrow().in_use == Some(card) {
            self.use_here(None, window, cx);
        }
        self.remove(vec![card], window, cx);
        true
    }

    fn redo(&mut self) {
        self.pages.borrow_mut().undo(true);
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notices.undo_space.is_some_and(|id| {
            self.store
                .state
                .places
                .removed_space
                .as_ref()
                .is_some_and(|v| v.0 == id)
        }) {
            return self.restore_space(window, cx);
        }
        if self.undo_in_sidebar(window, cx) || self.undo_by_hand(window, cx) {
            return;
        }
        if self.pages.borrow_mut().undo(false) {
            return;
        }
        self.enqueue(m::Ask::Undo);
    }

    fn touch(&mut self, id: CardId) {
        if let Some(old) = self.front_card().filter(|old| *old != id) {
            self.pages.borrow().capture(old);
        }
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
                let moves: Vec<_> = edits
                    .iter()
                    .map(|(id, r)| (CardId::from(*id), Bounds::from_rect(*r)))
                    .collect();
                // A card put down on an agent's work goes along with what is
                // said to it, and stays where it lay.
                if let [(id, bounds)] = moves.as_slice()
                    && let Some(to) = self.session_layer.read(cx).under(bounds.rect().center())
                    && let Some(was) = self.card(*id).map(|c| c.bounds.rect())
                    && self.session_layer.read(cx).under(was.center()).is_none()
                {
                    self.update_shapes(&[(canvas_id(*id), was)], &[], cx);
                    let given = self.given_card(*id);
                    return self.give_session(to, given, window, cx);
                }
                let old = self.store.state.canvas.clone();
                let ticket = self.enqueue(m::Ask::Place(moves.clone()));
                for (id, bounds) in moves {
                    self.store
                        .placing
                        .insert((old.workspace.id, id), (ticket, bounds));
                }
                self.store.show_placing();
                self.sync(Some(&old), window, cx);
            }
            CanvasIntent::Connect { .. } => {}
            CanvasIntent::UsePage(id) => {
                let id = CardId::from(*id);
                self.board.borrow_mut().in_use = Some(id);
                self.pages.borrow_mut().focus(id, window, cx);
            }
            CanvasIntent::PressPage { id, at, high } => {
                self.press_page(CardId::from(*id), *at, *high, window, cx);
            }
            CanvasIntent::Open(id) => {
                self.board.borrow_mut().in_use = None;
                self.open_card((*id).into(), window, cx);
            }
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
            CanvasIntent::Arrived { entered } => {
                let id = entered.map(CardId::from);
                if matches!((self.place, id), (Place::Opening(a), Some(b)) if a == b)
                    || (id.is_none() && matches!(self.place, Place::Closing(_) | Place::Canvas))
                {
                    self.arrived(id, window, cx);
                }
                // Somebody who turned to something else on the way keeps that.
                let waits = self.focus_note.map(canvas_id);
                if waits.is_some_and(|id| self.canvas.read(cx).selection.ids.contains(&id)) {
                    self.take_note(window, cx);
                }
                // Looked at once it has been drawn at the nearness it came to.
                cx.on_next_frame(window, |this, _, cx| this.rest_arrived(cx));
            }
        }
    }

    // Pages ---------------------------------------------------------------------

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub fn capture_host(&self) -> std::rc::Weak<RefCell<Surfaces>> {
        Rc::downgrade(&self.pages)
    }
    pub(crate) fn prepare_pages(
        &self,
        mut wanted: Vec<CardId>,
        w: &mut Window,
        cx: &mut gpui::App,
    ) {
        if self.store.link.sealed() {
            return;
        }
        let mut pages = self.pages.borrow_mut();
        // An external launch is anonymous until Visit commits. A preview
        // in that partition would be torn down again on the very next bind.
        if self.canvas.read(cx).manipulating() {
            pages.cancel_requests(&wanted);
            return;
        }
        for waiting in self.waiting_edits.borrow().iter() {
            if let Some(id) = waiting.asked.visiting() {
                wanted.retain(|candidate| *candidate != id);
                pages.cancel_requests(&[id]);
            }
        }
        pages.prepare(&self.store.link, &wanted, w, cx);
    }
    pub(crate) fn give_keyboard(&self, w: &mut Window, cx: &mut gpui::App) {
        let front = self.open_page_id().filter(|id| {
            matches!(self.place, Place::Open(_))
                && self.screen.card().is_none_or(|shown| shown == *id)
                && !self.side.focus.is_focused(w)
                && !self.writes_aside(w, cx)
                && !self.page_state(*id).is_some_and(|p| p.gone || p.failed)
                && !self.asking.iter().any(|a| a.card == *id)
                && !self.field.open
        });
        let front = if self.place == Place::Canvas && self.places.open.is_none() && !self.field.open
        {
            self.board.borrow().in_use
        } else {
            front
        };
        self.pages.borrow_mut().give_keyboard(front, w, cx)
    }
    pub(crate) fn ack_pages(
        &self,
        main: &mut crate::pages::MainThread,
        drawn: &[(
            CardId,
            zephium_core::ports::engine::NavigationPresentationId,
        )],
    ) {
        self.store.link.shown(main, drawn)
    }
    /// Receives what pages report.
    pub fn page_event(&mut self, event: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.sealed() {
            return;
        }
        match event {
            PageEvent::Document(id, serial, result) => {
                let mut pages = self.pages.borrow_mut();
                if pages
                    .main
                    .as_ref()
                    .is_some_and(|main| main.borrow_mut().resolved(id, serial, result))
                {
                    pages.cancel_requests(&[id]);
                    cx.notify();
                }
            }
            PageEvent::Unopenable { id, navigation } => {
                let pages = self.pages.borrow();
                if pages
                    .main
                    .as_ref()
                    .is_some_and(|main| main.borrow_mut().unopenable(id, navigation))
                {
                    cx.notify();
                }
            }
            PageEvent::ExtensionAccess(r) => self.extension_access(*r, window, cx),
            PageEvent::ExtensionOpen {
                request,
                by,
                opener,
                address,
                active,
            } => self.extension_open(request, by, opener, address, active, cx),
            PageEvent::ExtensionShow(request, id) => {
                let here = self.card(id).is_some();
                if here && self.open_page_id() != Some(id) && !self.stays_behind(id) {
                    self.show_page(id, window, cx);
                }
                self.answer_extension_request(request, here);
            }
            PageEvent::ExtensionClose(request, id) => self.extension_close(request, id, window, cx),
            PageEvent::ExtensionMove(request, ids, before) => self
                .then(m::Ask::ReorderRows(ids, before), move |s, done, _, _| {
                    s.answer_extension_request(request, done.is_some())
                }),
            event @ PageEvent::Notification { .. } => self.take_notice(event, window, cx),
            PageEvent::StorePressed(card, id) => self.store_pressed(card, id, window, cx),
            PageEvent::ExtensionShortcut(install) => self.extension_shortcut(install, window, cx),
            PageEvent::ExtensionFailed => {
                self.notice("Couldn’t open that extension. Try again.", cx)
            }
            PageEvent::AskAbout { id } => {
                if self.open_page_id() == Some(id) {
                    self.open_talk(window, cx);
                }
            }
            PageEvent::Passwords { id } => self.choose_password(id, window, cx),
            PageEvent::MediaReturn { id } => self.media_returned(id, window, cx),
            PageEvent::Icon { id, icon, url } => {
                if !self.pages.borrow().matches_icon(id, &url) {
                    return;
                }
                let mut b = self.board.borrow_mut();
                let site = media::site(&url);
                b.media
                    .set_icon(id, site, std::sync::Arc::new(media::render(icon)), cx);
            }
            PageEvent::Picture {
                id,
                bytes,
                navigation,
                stage,
            } => {
                // Half loaded it is better than nothing, not than what was
                // there. Some pages never finish.
                let loading = self.page_state(id).is_some_and(|page| page.loading);
                if !self.pages.borrow().matches_picture(id, stage, navigation)
                    || loading && self.board.borrow().media.picture(id).is_some()
                {
                    return;
                }
                // Supersede the last capture instead of queuing another encoded image.
                self.decoding.remove(&id);
                let limit = self.read_limit.clone();
                let kept = bytes.clone();
                let decode = cx.background_executor().spawn(async move {
                    let _permit = limit.acquire().await.ok()?;
                    media::page_snapshot(bytes.as_ref())
                });
                let task = cx.spawn(async move |this, cx| {
                    let picture = decode.await;
                    let _ = this.update(cx, |this, cx| {
                        this.decoding.remove(&id);
                        if !this.pages.borrow().matches_picture(id, stage, navigation) {
                            return;
                        }
                        // A blank one replaces nothing and is not kept.
                        if let Some(picture) = picture {
                            this.board.borrow_mut().media.set_clear(id, false);
                            this.picture_kept(id, kept, cx);
                            this.page_pictured(id, &picture.sharpest(), cx);
                            this.board.borrow_mut().media.set_snapshot(
                                id,
                                picture,
                                &this.visible,
                                cx,
                            );
                        }
                        cx.notify();
                    });
                });
                self.decoding.insert(id, task);
                return;
            }
            PageEvent::Opened {
                opener,
                child,
                url,
                foreground,
            } => {
                self.adopt(opener, child, url, foreground);
            }
            PageEvent::Closed { id } => self.remove(vec![id], window, cx),
            PageEvent::SiteIcon { url, icon } => {
                if let Some(site) = media::site(&url) {
                    self.board.borrow_mut().media.set_site_icon(
                        site,
                        std::sync::Arc::new(media::render(icon)),
                        cx,
                    );
                    if self.connected.agent.key.is_some() {
                        self.restore_agent(window, cx);
                    }
                    self.dialogue.update(cx, |_, cx| cx.notify());
                }
            }
        }
        cx.notify();
    }

    /// Takes a picture of a live page once it has settled.
    fn picture_soon(&mut self, id: CardId, after: Duration, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |this, cx| {
                if this.canvas.read(cx).manipulating() {
                    this.picture_soon(id, motion::open(), cx);
                    return;
                }
                this.captures.remove(&id);
                if this.pages.borrow().presented(id) {
                    this.pages.borrow_mut().capture(id);
                }
            });
        });
        self.captures.insert(id, task);
    }

    /// Pictures of every page live now.
    fn picture_live(&mut self, cx: &mut Context<Self>) {
        if self.canvas.read(cx).manipulating() {
            return;
        }
        let mut ids: Vec<CardId> = self.board.borrow().reveals.keys().copied().collect();
        ids.extend(self.place.card());
        ids.extend(self.beside_cards());
        let pages = self.pages.borrow();
        for id in ids {
            if pages.presented(id) {
                pages.capture(id);
            }
        }
        cx.notify();
    }

    fn adopt(&mut self, opener: CardId, child: Child, url: String, foreground: bool) {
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
        self.then_page(
            m::Ask::Edit(Intent::Open {
                content: Open::Page {
                    url: page,
                    title: String::new(),
                },
                origin,
            }),
            foreground,
            move |this, d, w, cx| this.page_saved(origin, Some(child), d, w, cx),
        );
    }

    // Commands ------------------------------------------------------------------

    pub fn command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.link.sealed() {
            return;
        }
        match command {
            Command::Field => {
                self.edit_field(window, cx);
                // By key all of it is taken, also words left there before.
                self.field
                    .input
                    .update(cx, |s, cx| s.select_all(window, cx));
            }
            Command::New => self.new_field(window, cx),
            Command::Close => self.close_card(window, cx),
            Command::Sidebar => self.toggle_sidebar(window, cx),
            Command::Downloads => self.turn_tool(places::Panel::Downloads, window, cx),
            Command::Previous => self.cycle_recent(-1, window, cx),
            Command::Recent => self.cycle_recent(1, window, cx),
            Command::Reload => {
                if let Some(id) = self.open_page_id() {
                    self.reload_page(id, false, window, cx);
                }
            }
            Command::StopLoading => {
                if let Some(id) = self.open_page_id() {
                    self.pages.borrow_mut().stop(id);
                }
            }
            Command::SideBySide => self.side_by_side(window, cx),
            Command::Back => {
                if let Some(id) = self.open_page_id() {
                    self.travel(id, false);
                }
            }
            Command::Forward => {
                if let Some(id) = self.open_page_id() {
                    self.travel(id, true);
                }
            }
            Command::Escape => self.escape(window, cx),
        }
        cx.notify();
    }

    fn open_page_id(&self) -> Option<CardId> {
        let id = self.shown_card()?;
        matches!(self.card(id)?.kind, CardKind::Page(_)).then_some(id)
    }

    /// The card that fills the canvas, while nothing lies over it. One on its
    /// way back is already left.
    fn shown_card(&self) -> Option<CardId> {
        let left = matches!(self.place, Place::Closing(_)) || self.places.open.is_some();
        self.front_card().filter(|_| !left)
    }

    /// How much is still seen of what lies on the canvas beside its cards
    /// while one of them opens over it.
    fn beside_card(&self, cx: &Context<Self>) -> f32 {
        match self.place {
            Place::Canvas => return 1.,
            Place::Open(_) => return 0.,
            Place::Opening(_) | Place::Closing(_) => {}
        }
        (1. - self.canvas.read(cx).opening() / motion::beside_gone()).clamp(0., 1.)
    }

    /// How the page on a card stands, as the host says it.
    fn page_state(&self, id: CardId) -> Option<&zephium_host::contract::PageState> {
        self.store.state.pages.cards.get(&id).map(|state| &**state)
    }

    pub(super) fn return_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.place, Place::Open(_))
            && let Some(id) = self.open_page_id()
        {
            self.pages.borrow_mut().focus(id, window, cx)
        } else {
            self.focus_canvas(window, cx)
        }
    }

    /// The window's shortcuts are heard only from somewhere within it. Who had
    /// the keyboard and is not drawn any more, or never was, gives it back
    /// here: to the page in front or the canvas while it is there, else to
    /// the window itself.
    fn keep_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let front = matches!(self.place, Place::Open(_))
            .then(|| self.open_page_id())
            .flatten();
        let to = if self.place == Place::Canvas && self.places.open.is_none() {
            self.canvas.read(cx).focus_handle(cx)
        } else {
            self.focus.clone()
        };
        let mut pages = self.pages.borrow_mut();
        pages.keep_keyboard(front, &to, window, cx);
    }

    /// Opens the person's menu by key.
    pub(in crate::shell) fn ask_person(&mut self, cx: &mut Context<Self>) {
        self.tools.person_asked += 1;
        cx.notify();
    }

    fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_screen(cx);
        let keep = !self.keeps_card();
        if !keep && self.card_writes(window, cx) {
            self.return_focus(window, cx);
        }
        self.keep_card(keep, cx);
        // Where the window took it away for room, it only comes back.
        if std::mem::take(&mut self.side_aside) {
            return;
        }
        let mode = if keep { "default" } else { "hidden" };
        self.tools.presses += 1;
        let press = self.tools.presses;
        self.then(
            m::Ask::Set(SettingChange::Set(
                Preference::Sidebar,
                PreferenceValue::Text(mode.into()),
            )),
            move |s, _, _, cx| {
                s.tools.saved = press;
                s.follow_kept(cx);
            },
        );
    }

    /// Keeps or hides the sidebar as it is saved. What the person asked for
    /// since comes first: an earlier press is saved while the next is made.
    pub(crate) fn follow_kept(&mut self, cx: &mut Context<Self>) {
        let hidden = self.saved_hidden();
        if self.tools.saved == self.tools.presses && hidden == self.keeps_card() {
            self.side_aside = false;
            self.keep_card(!hidden, cx);
        }
    }

    fn saved_hidden(&self) -> bool {
        let saved = self.store.state.settings.value.value(Preference::Sidebar);
        matches!(saved, PreferenceValue::Text(mode) if mode == "hidden")
    }

    fn cycle_recent(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.recent_list();
        if list.is_empty() {
            return;
        }
        if let Some(id) = self.front_card() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        if self.switcher.is_none()
            && let Some(id) = self.front_card()
        {
            self.pages.borrow().capture(id);
        }
        self.focus.focus(window, cx);
        let n = list.len() as isize;
        let at = match self.switcher {
            Some(i) => i as isize + step,
            None => {
                if self.front_card() == Some(list[0]) {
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
    pub(super) fn recent_list(&self) -> Vec<CardId> {
        let mut list: Vec<CardId> = self
            .recent
            .iter()
            .copied()
            .filter(|id| self.card(*id).is_some())
            .collect();
        {
            let recent = list.len();
            let c = &self.store.state.canvas;
            for (_, cards) in c.canvas_groups() {
                for card in cards {
                    if !list[..recent].contains(&card.id) {
                        list.push(card.id);
                    }
                }
            }
        }
        list.retain(|id| !self.navigation.closing.contains(id));
        list
    }

    fn commit_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.switcher.take() else {
            return;
        };
        if let Some(id) = self.recent_list().get(i).copied() {
            if self.front_card() == Some(id) {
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
        let world = self.drop_world(at, cx);
        if self.place == Place::Canvas
            && let Some(to) = self.session_layer.read(cx).under(world)
        {
            let files = paths.into_iter().map(sessions::Given::File).collect();
            return self.give_session(to, files, window, cx);
        }
        self.drop_files_at(paths, world, window, cx);
    }

    fn drop_files_at(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        world: Point,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = self.store.scope().0;
        let read = cx.background_executor().spawn(async move {
            use std::io::Read;
            let mut remaining = 64_u64 << 20;
            paths
                .into_iter()
                .take(16)
                .filter_map(|path| {
                    if zephium_host::documents::pdf(&path) {
                        return Some(Ok(path));
                    }
                    let meta = std::fs::symlink_metadata(&path).ok()?;
                    if !meta.is_file() {
                        return None;
                    }
                    let name = path.file_name()?.to_string_lossy().into_owned();
                    if meta.len() > remaining.min(32 << 20) {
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
                    Some(Err((name, bytes)))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let files = read.await;
            let _ = this.update_in(cx, |this, _, _| {
                let mut at = world;
                for file in files {
                    if this.store.scope().0 == scope {
                        let center = (at.x.round() as i32, at.y.round() as i32);
                        match file {
                            Ok(path) => this.open_document(path, center),
                            Err((name, bytes)) => {
                                this.enqueue(m::Ask::Media(name, bytes, center));
                            }
                        }
                    }
                    at = Point::new(at.x + 28., at.y + 28.);
                }
            });
        })
        .detach();
    }

    fn drop_world(&self, at: gpui::Point<gpui::Pixels>, cx: &gpui::App) -> Point {
        let canvas = self.canvas.read(cx);
        canvas
            .camera()
            .world(Point::new(at.x.into(), at.y.into()), canvas.viewport())
    }

    fn drop_bounds(&self, at: gpui::Point<gpui::Pixels>, page: bool, cx: &gpui::App) -> Bounds {
        let world = self.drop_world(at, cx);
        let (width, height) = if page { (480., 394.) } else { (320., 220.) };
        Bounds::from_rect(Rect::new(
            world.x - width / 2.,
            world.y - height / 2.,
            width,
            height,
        ))
    }

    fn drop_row(
        &mut self,
        carry: &zephium_ui::parts::sidebar::Carry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use zephium_ui::parts::sidebar::Carry;
        if let Carry::Task(id) = *carry {
            return self.pin_task(id.into(), w, cx);
        }
        if let Carry::Row { id, .. } = *carry
            && let Some(card) = self.card(id.into())
            && self.place == Place::Canvas
            && self.places.open.is_none()
        {
            let at = self.drop_world(w.mouse_position(), cx);
            let on = self.session_layer.read(cx).under(at);
            if let Some(to) = on.filter(|to| *to != card.id) {
                let given = self.given_card(card.id);
                return self.give_session(to, given, w, cx);
            }
            let mut bounds = card.bounds;
            bounds.x = (at.x - f32::from(bounds.width) / 2.).round() as i32;
            bounds.y = (at.y - f32::from(bounds.height) / 2.).round() as i32;
            self.enqueue(m::Ask::Place(vec![(card.id, bounds)]));
            self.focus_canvas(w, cx);
            cx.notify();
        }
    }

    fn drop_text(
        &mut self,
        text: &str,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.place != Place::Canvas
            || self.places.open.is_some()
            || text.trim().is_empty()
            || text.len() > 65536
        {
            return;
        }
        let bounds = self.drop_bounds(at, zephium_core::product::valid_url(text.trim()), cx);
        self.enqueue(m::Ask::DropText(text.to_owned(), bounds));
        self.field.close(w, cx);
        self.focus_canvas(w, cx);
        cx.notify();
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
        text_size: f32::from(text::body().size),
        travel: look.duration(zephium_ui::motion::settle_time(zephium_ui::motion::PANE)),
        lift: look.duration(motion::lift()),
        drag: size::drag().into(),
        // Nothing comes of such a line yet.
        connects: false,
    }
}

/// The room the topmost cards of a group take together: its name stands over
/// them.
fn first_row(cards: &[&m::Card]) -> Option<Rect> {
    let rects = || cards.iter().map(|card| card.bounds.rect());
    let top = rects().min_by(|a, b| a.origin.y.total_cmp(&b.origin.y))?;
    let reach = top.origin.y + top.size.y / 2.;
    rects().filter(|rect| rect.origin.y < reach).reduce(join)
}

/// What a group is called: its own name, or what started it.
pub(super) fn name_of_group(group: &m::Group, cards: &[&m::Card], board: &Board) -> String {
    match group.name.trim() {
        "" | "Group" => group_name(cards, board),
        name => name.to_owned(),
    }
}

/// What to call a group nobody named: the card that opened the others, or the
/// site they share. Never an address.
fn group_name(cards: &[&m::Card], board: &Board) -> String {
    let title = |id: CardId| {
        board
            .faces
            .get(&id)
            .map(|f| f.title.trim().to_owned())
            .filter(|t| !t.is_empty() && !t.contains("://"))
    };
    let lead = cards.first().map(|c| c.id);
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
    if text.starts_with("![")
        && text
            .lines()
            .next()
            .is_some_and(|s| s.contains("](data:image/"))
    {
        return "Picture".into();
    }
    text.trim_start_matches("# ")
        .lines()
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
