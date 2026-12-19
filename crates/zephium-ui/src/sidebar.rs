//! The sidebar: where am I, and what is here.
//!
//! [`Sidebar`] draws a [`SidebarModel`] of plain values: the apps, the
//! current space and its workspaces, the outline of the open workspace, and
//! what needs the person. The owner keeps the selection springs and the
//! scroll positions and hands both in, so the same part draws the app and
//! every state in the gallery.
//!
//! One treatment per meaning: the grey pill is the workspace you are in
//! (Today included), the accent wash is the card selected on the canvas or
//! open in the window, and a ring is where the keyboard is in the sidebar.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, AnyElement, App, AppContext as _, Bounds, Context, Div, ElementId,
    FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, Render, RenderOnce, Role, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, WindowControlArea,
};
use gpui_component::hover_card::HoverCard;

use crate::activity::{AgentState, Spinner};
use crate::button::{Button, ButtonSize, Handler, ValueHandler};
use crate::icon::{Glyph, Icon, IconName};
use crate::look::{line, radius, size, space, text, ActiveLook, Elevation, Look, Palette};
use crate::motion::{Spring, SELECT};
use crate::overlay::Tooltip;
use crate::style::TextStyled;

/// Pitch of one row. Rows touch: the pitch is the row.
pub const ROW: Pixels = size::SIDEBAR_ROW;
const PITCH: f32 = 28.;
/// Above this many workspaces the list scrolls on its own, a half row
/// showing that there is more.
const WORKSPACES_SHOWN: usize = 7;
/// How far from a scrolled edge rows fade in.
const FADE: f32 = PITCH * 2.;
/// The tallest an app tile is drawn.
const TILE_H: Pixels = size::TOOLBAR_HIT;
const TILE_GAP: Pixels = space::S6;
/// Room for a short date, so Today's day lines up from day to day.
const DATE_W: Pixels = px(44.);

/// Which row: a workspace, or something in the open workspace's outline.
/// The owner chooses the numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Workspace(u128),
    Item(OutlineKey),
}

/// Fixed rows and records occupy disjoint namespaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutlineKey {
    Record(u128),
    Slot(u8),
}
impl OutlineKey {
    fn element(self, role: &[u8; 4]) -> ElementId {
        match self {
            Self::Record(id) => crate::element_id(role, id),
            Self::Slot(slot) => ElementId::NamedInteger(
                if role == b"fold" {
                    "fold-slot"
                } else {
                    "item-slot"
                }
                .into(),
                slot.into(),
            ),
        }
    }
}

/// What leads a row: its own mark, or the state of the agent it is.
#[derive(Clone)]
pub enum Lead {
    Glyph(Glyph),
    Run(AgentState),
}

#[derive(Clone)]
pub struct SidebarApp {
    pub name: SharedString,
    pub icon: Glyph,
}

#[derive(Clone)]
pub struct WorkspaceRow {
    pub key: u128,
    /// Its name, or what its first card is called. Empty while it has neither.
    pub name: SharedString,
    /// The day, for Today.
    pub today: Option<SharedString>,
    /// The most pressing state of an agent working in it.
    pub run: Option<AgentState>,
}

#[derive(Clone)]
pub struct OutlineRow {
    pub key: OutlineKey,
    pub title: SharedString,
    /// The title describes the card instead of naming it, like "Empty note".
    pub described: bool,
    /// What kind of card it is, in words, to tell two of the same name apart.
    pub kind: &'static str,
    pub lead: Lead,
    /// 0 for a card or a group's lead, 1 for a card inside a group.
    pub depth: u8,
    /// For a group's lead: whether it is open, and how many it holds besides.
    pub fold: Option<(bool, usize)>,
    /// The state of an agent on this row, said in words on hover.
    pub run: Option<AgentState>,
    pub selected: bool,
}

/// What is at the foot of the sidebar.
#[derive(Clone, Default)]
pub struct Foot {
    pub needs_you: usize,
    pub tasks: usize,
    pub tasks_open: bool,
    pub system_open: bool,
    pub person: SharedString,
}

/// Everything the sidebar shows. Plain values; the owner fills them.
#[derive(Clone)]
pub struct SidebarModel {
    pub apps: Vec<SidebarApp>,
    pub space: SharedString,
    pub workspaces: Vec<WorkspaceRow>,
    /// The workspace you are in.
    pub current: Option<u128>,
    pub outline: Vec<OutlineRow>,
    /// Every card in the open workspace, folded or not.
    pub cards: usize,
    pub foot: Foot,
    /// Where the keyboard is, while the sidebar has it.
    pub cursor: Option<RowKey>,
    /// The row whose menu is open.
    pub menu: Option<RowKey>,
    /// The row being renamed; its editor comes with [`Sidebar::editor`].
    pub renaming: Option<RowKey>,
}

impl SidebarModel {
    /// Where a row's top sits in its list, in points from the list's top.
    pub fn row_y(&self, key: RowKey) -> Option<f32> {
        let at = match key {
            RowKey::Workspace(k) => self.workspaces.iter().position(|w| w.key == k),
            RowKey::Item(k) => self.outline.iter().position(|r| r.key == k),
        }?;
        Some(at as f32 * PITCH)
    }

    /// Every row in reading order, for walking with the arrow keys.
    pub fn keys(&self) -> Vec<RowKey> {
        self.workspaces
            .iter()
            .map(|w| RowKey::Workspace(w.key))
            .chain(self.outline.iter().map(|r| RowKey::Item(r.key)))
            .collect()
    }

    /// The selected card's row, when exactly one is selected.
    pub fn selected(&self) -> Option<OutlineKey> {
        let mut it = self.outline.iter().filter(|r| r.selected);
        let first = it.next()?;
        it.next().is_none().then_some(first.key)
    }
}

/// The two selection pills, drawn where their springs are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pills {
    pub workspace: Option<f32>,
    pub card: Option<f32>,
}

/// A pill that follows its row: it travels on the `select` spring when the
/// pointer chose the row and is there at once for the keyboard, key repeat,
/// or a row that moved because rows above it changed.
#[derive(Clone, Copy, Debug)]
pub struct Pill {
    key: Option<RowKey>,
    spring: Spring,
}

impl Default for Pill {
    fn default() -> Self {
        Self {
            key: None,
            spring: Spring::with(0., SELECT),
        }
    }
}

impl Pill {
    /// Aims at `key`'s row at `y`. `pointer` says the person chose it with
    /// the pointer, so it travels from where it is drawn.
    pub fn aim(&mut self, key: Option<RowKey>, y: Option<f32>, pointer: bool, reduce: bool) {
        let Some(y) = y else {
            self.key = None;
            return;
        };
        let travel = pointer && self.key.is_some() && self.key != key;
        if travel {
            self.spring.set(y, reduce);
        } else if self.key != key || !self.spring.moving() {
            self.spring.jump(y);
        } else {
            // Its row moved while it travels there: keep going, to the new place.
            self.spring.set(y, reduce);
        }
        self.key = key;
    }

    /// Advances to `now`; whether it still moves.
    pub fn step(&mut self, now: std::time::Instant) -> bool {
        self.key.is_some() && self.spring.step(now)
    }

    pub fn y(&self) -> Option<f32> {
        self.key.map(|_| self.spring.value())
    }

    pub fn moving(&self) -> bool {
        self.spring.moving()
    }
}

/// A key pressed while the sidebar has the keyboard.
pub type KeyHandler = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;
/// What a quick look at another workspace shows, made when it opens.
pub type PeekView = Rc<dyn Fn(u128, &mut Window, &mut App) -> AnyElement>;

#[derive(Default, Clone)]
pub struct SidebarActions {
    pub on_app: Option<ValueHandler<usize>>,
    /// The space's name was clicked; with where it is, for its menu.
    pub on_space: Option<ValueHandler<Bounds<Pixels>>>,
    pub on_new_workspace: Option<Handler>,
    /// A row was clicked, with the click count.
    pub on_row: Option<ValueHandler<(RowKey, usize)>>,
    pub on_fold: Option<ValueHandler<OutlineKey>>,
    /// A row's menu was asked for, at this point in the window.
    pub on_menu: Option<ValueHandler<(RowKey, Point<Pixels>)>>,
    /// A workspace was dragged to this place in the list.
    pub on_reorder: Option<ValueHandler<(u128, usize)>>,
    pub on_hide: Option<Handler>,
    pub on_needs_you: Option<Handler>,
    pub on_tasks: Option<Handler>,
    pub on_system: Option<Handler>,
    /// The person's row was clicked; with where it is, for its menu.
    pub on_person: Option<ValueHandler<Bounds<Pixels>>>,
    pub on_key: Option<KeyHandler>,
    /// A quick look at another workspace, shown while the pointer rests on it.
    pub peek: Option<PeekView>,
}

/// Which window controls share the top band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    /// The system's buttons sit in it; a drag moves the window.
    Mac,
    /// The window's caption is elsewhere; the band is a drag area.
    Windows,
    /// Drawn on its own, as in the gallery.
    Still,
}

#[derive(IntoElement)]
pub struct Sidebar {
    model: SidebarModel,
    actions: SidebarActions,
    pills: Pills,
    editor: Option<AnyElement>,
    space_editor: Option<AnyElement>,
    space_spot: Option<Rc<Cell<Option<Bounds<Pixels>>>>>,
    lists: (ScrollHandle, ScrollHandle),
    focus: Option<FocusHandle>,
    width: Pixels,
    height: Pixels,
    top: Pixels,
    band: Band,
}

impl Sidebar {
    pub fn new(model: SidebarModel, actions: SidebarActions) -> Self {
        Self {
            model,
            actions,
            pills: Pills::default(),
            editor: None,
            space_editor: None,
            space_spot: None,
            lists: Default::default(),
            focus: None,
            width: size::SIDEBAR,
            height: size::SIDEBAR * 4.,
            top: size::HEADER,
            band: Band::Still,
        }
    }
    pub fn pills(mut self, pills: Pills) -> Self {
        self.pills = pills;
        self
    }
    /// The editor drawn in place of the renamed row's title.
    pub fn editor(mut self, editor: Option<AnyElement>) -> Self {
        self.editor = editor;
        self
    }
    /// The editor drawn in place of the space's name while it is renamed.
    pub fn space_editor(mut self, editor: Option<AnyElement>) -> Self {
        self.space_editor = editor;
        self
    }
    /// Where the space's name is drawn, kept for a menu opened from elsewhere.
    pub fn space_spot(mut self, spot: Rc<Cell<Option<Bounds<Pixels>>>>) -> Self {
        self.space_spot = Some(spot);
        self
    }
    /// The workspaces' and the outline's scroll positions, kept by the owner.
    pub fn lists(mut self, workspaces: ScrollHandle, outline: ScrollHandle) -> Self {
        self.lists = (workspaces, outline);
        self
    }
    pub fn focus(mut self, focus: FocusHandle) -> Self {
        self.focus = Some(focus);
        self
    }
    /// The sidebar's width and the window's height.
    pub fn size(mut self, width: Pixels, height: Pixels) -> Self {
        self.width = width;
        self.height = height;
        self
    }
    /// The top band, which holds the window's own buttons on macOS.
    pub fn band(mut self, band: Band, height: Pixels) -> Self {
        self.band = band;
        self.top = height;
        self
    }

    /// How tall the workspace list is drawn in a window `height` tall.
    pub fn workspaces_height(n: usize, height: Pixels) -> Pixels {
        let all = n as f32 * PITCH;
        if n <= WORKSPACES_SHOWN {
            return px(all);
        }
        // A half row says there is more; never more than a third of the window.
        let shown = (WORKSPACES_SHOWN as f32 - 0.5) * PITCH;
        let third = ((f32::from(height) / 3.) / PITCH).floor().max(3.) * PITCH - PITCH / 2.;
        px(shown.min(third).min(all))
    }

    /// Scrolls `list` so a row at `y` is in view, when it is not.
    /// A row away from either end is kept a row clear of the edge, outside
    /// the fade.
    pub fn reveal(list: &ScrollHandle, y: f32, height: f32) {
        let offset = -f32::from(list.offset().y);
        let margin = if height >= PITCH * 3. { PITCH } else { 0. };
        let to = if y - margin < offset {
            y - margin
        } else if y + PITCH + margin > offset + height {
            y + PITCH + margin - height
        } else {
            return;
        };
        list.set_offset(point(px(0.), px(-to.max(0.))));
    }
}

/// How visible a row is near a scrolled edge of its list: 1 inside, falling
/// toward the edge text would be cut at.
fn fade(y: f32, list: &ScrollHandle, height: f32, total: f32) -> f32 {
    if total <= height + 0.5 {
        return 1.;
    }
    let offset = -f32::from(list.offset().y);
    let top = y - offset;
    let bottom = height - (top + PITCH);
    let mut alpha: f32 = 1.;
    // A row half past the edge stays faintly readable, the one before it
    // nearly whole: the list reads as going on, not as cut.
    if offset > 0.5 {
        alpha = alpha.min((top + PITCH) / FADE);
    }
    if offset < total - height - 0.5 {
        alpha = alpha.min((bottom + PITCH) / FADE);
    }
    alpha.clamp(0., 1.)
}

/// A run's state as a quiet mark: the spinner while it moves, and three
/// colours only: neutral, attention when it waits for you, and failed.
#[derive(IntoElement)]
pub struct RunMark {
    state: AgentState,
}

impl RunMark {
    pub fn new(state: AgentState) -> Self {
        Self { state }
    }
}

impl RenderOnce for RunMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let mark = match self.state {
            AgentState::Starting | AgentState::Working | AgentState::Stopping => {
                Spinner::new().size(size::ICON_SMALL).into_any_element()
            }
            AgentState::Waiting => div()
                .size(space::S8)
                .rounded(radius::CAPSULE)
                .bg(p.status.warning)
                .into_any_element(),
            AgentState::Failed => Icon::new(IconName::AlertCircle)
                .size(size::ICON_SMALL)
                .color(p.status.danger)
                .into_any_element(),
            AgentState::Stopped => Icon::new(IconName::Stop)
                .size(size::ICON_SMALL - space::S4)
                .color(p.text.tertiary)
                .into_any_element(),
            AgentState::Done => Icon::new(IconName::Tick)
                .size(size::ICON_SMALL)
                .color(p.text.secondary)
                .into_any_element(),
        };
        div()
            .flex_none()
            .size(size::ICON)
            .flex()
            .items_center()
            .justify_center()
            .child(mark)
    }
}

/// One row as the sidebar draws it.
struct Row<'a> {
    id: ElementId,
    key: RowKey,
    title: SharedString,
    name: SharedString,
    described: bool,
    lead: Option<Lead>,
    indent: Pixels,
    guide: bool,
    level: usize,
    strong: bool,
    selected: bool,
    run: Option<AgentState>,
    trailing: Option<AnyElement>,
    model: &'a SidebarModel,
}

impl Row<'_> {
    fn build(
        self,
        look: &Look,
        editor: &mut Option<AnyElement>,
        alpha: f32,
        hover: &gpui::Entity<Option<RowKey>>,
        cx: &App,
    ) -> Stateful<Div> {
        let p = look.palette;
        // Which row the pointer is on is kept as state, so the word shown on
        // hover is laid out in the same frame it is painted.
        let hovered = *hover.read(cx) == Some(self.key);
        let key = self.key;
        let hover = hover.clone();
        let cursor = self.model.cursor == Some(self.key);
        let menu = self.model.menu == Some(self.key);
        let renaming = self.model.renaming == Some(self.key);
        let lead = self.lead.map(|lead| match lead {
            Lead::Glyph(g) => {
                let c = if self.strong {
                    p.text.primary
                } else {
                    p.text.secondary
                };
                div()
                    .flex_none()
                    .size(size::ICON)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(g.render(size::ICON, c))
                    .into_any_element()
            }
            Lead::Run(state) => RunMark::new(state).into_any_element(),
        });
        let title = match if renaming { editor.take() } else { None } {
            Some(editor) => div()
                .flex_1()
                .min_w_0()
                .h(size::CONTROL_SMALL)
                .px(space::S4)
                .flex()
                .items_center()
                .rounded(radius::SMALL)
                .bg(p.surface.content)
                .border_1()
                .border_color(p.focus)
                .child(editor),
            None => div()
                .flex_1()
                .min_w_0()
                .one_line()
                .when(self.strong, |el| el.medium())
                .text_color(if self.described {
                    p.text.tertiary
                } else {
                    p.text.primary
                })
                .child(self.title),
        };
        div()
            .id(self.id)
            .role(Role::TreeItem)
            .aria_label(self.name)
            .aria_level(self.level)
            .aria_selected(self.selected)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S8)
            .h(ROW)
            .pl(space::S8 + self.indent)
            .pr(space::S8)
            .rounded(radius::CONTROL)
            .text_step(text::BODY)
            .when(alpha < 1., |el| el.opacity(alpha))
            .when(menu, |el| el.bg(p.control.fill))
            .when(!self.selected && !menu, |el| {
                el.hover(move |s| s.bg(p.control.fill))
            })
            .when(self.guide, |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        // At the centre of the group lead's mark.
                        .left(space::S8 + size::ICON / 2.)
                        .w(line::HAIRLINE)
                        .bg(p.control.border),
                )
            })
            .children(lead)
            .child(title)
            .on_hover(move |on, _, cx| {
                hover.update(cx, |h, cx| {
                    let next = if *on {
                        Some(key)
                    } else {
                        h.filter(|k| *k != key)
                    };
                    if *h != next {
                        *h = next;
                        cx.notify();
                    }
                })
            })
            .when_some(self.run.filter(|_| hovered), |el, state| {
                // The state in words takes the trailing place on hover; it
                // never moves anything while the run changes.
                el.child(
                    div()
                        .flex_none()
                        .text_step(text::CALLOUT)
                        .text_color(state_color(state, &p))
                        .child(state.word()),
                )
            })
            .children(self.trailing)
            .when(cursor, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(radius::CONTROL)
                        .border_2()
                        .border_color(p.focus),
                )
            })
    }
}

fn state_color(state: AgentState, p: &Palette) -> gpui::Hsla {
    match state {
        AgentState::Waiting => p.status.warning,
        AgentState::Failed => p.status.danger,
        _ => p.text.secondary,
    }
}

/// Names that tell siblings apart: the title, then its kind, then its place.
fn names<'a>(rows: impl Iterator<Item = (&'a str, &'static str)>) -> Vec<SharedString> {
    let rows: Vec<_> = rows.collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (t, _) in &rows {
        *seen.entry(t).or_default() += 1;
    }
    let mut kinds: HashMap<(&str, &str), usize> = HashMap::new();
    for (t, k) in &rows {
        *kinds.entry((t, k)).or_default() += 1;
    }
    let mut nth: HashMap<(&str, &str), usize> = HashMap::new();
    rows.iter()
        .map(|&(t, k)| {
            if seen[t] == 1 {
                return t.to_owned().into();
            }
            let same = kinds[&(t, k)];
            let kinded = if k.is_empty() {
                t.to_owned()
            } else {
                format!("{t}, {k}")
            };
            if same == 1 {
                return kinded.into();
            }
            let n = nth.entry((t, k)).or_default();
            *n += 1;
            format!("{kinded}, {n} of {same}").into()
        })
        .collect()
}

/// A square tile for an app: the site's own icon on a small raised plate.
pub fn app_tile(
    id: impl Into<ElementId>,
    name: SharedString,
    glyph: Glyph,
    width: Pixels,
    look: &Look,
) -> Stateful<Div> {
    let p = look.palette;
    let dark = look.is_dark();
    let (rest, hover) = if dark {
        (p.control.fill, p.control.hover)
    } else {
        (p.surface.content.opacity(0.72), p.surface.content)
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name.clone())
        .tooltip(Tooltip::view(name, None))
        .w(width)
        .h(TILE_H)
        .flex_none()
        .rounded(radius::PANEL)
        .bg(rest)
        .when(!dark, |el| el.shadow(look.depth(Elevation::Control)))
        .when(dark, |el| el.border_1().border_color(p.separator))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(p.control.pressed))
        .child(glyph.render(size::ICON_LARGE - space::S2, p.text.primary))
}

/// A section heading: 11 Semibold, secondary.
pub fn section_title(title: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .text_step(text::SUBHEAD)
        .semibold()
        .text_color(p.text.secondary)
        .child(title.into())
}

/// A quiet count at the end of a row.
pub fn row_count(n: usize, p: &Palette) -> Div {
    div()
        .flex_none()
        .text_step(text::CALLOUT)
        .text_color(p.text.tertiary)
        .child(n.to_string())
}

/// A count of things waiting for the person, in the attention colour.
pub fn badge(n: usize, look: &Look) -> Div {
    let p = look.palette;
    div()
        .flex_none()
        .h(size::ICON + space::S2)
        .min_w(size::ICON + space::S2)
        .px(space::S4)
        .rounded(radius::CAPSULE)
        .bg(p.status.warning_tint)
        .flex()
        .items_center()
        .justify_center()
        .text_step(text::SUBHEAD)
        .semibold()
        .text_color(p.status.warning)
        .child(n.to_string())
}

/// Records where an element was drawn, for a menu to hang from.
fn spot(
    outer: Option<Rc<Cell<Option<Bounds<Pixels>>>>>,
) -> (Rc<Cell<Bounds<Pixels>>>, impl IntoElement) {
    let slot: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let write = slot.clone();
    let el = canvas(
        |_, _, _| (),
        move |b, _, _, _| {
            write.set(b);
            if let Some(outer) = &outer {
                outer.set(Some(b));
            }
        },
    )
    .absolute()
    .inset_0();
    (slot, el)
}

#[derive(Clone)]
struct DragWorkspace {
    key: u128,
    name: SharedString,
}

struct Ghost(SharedString, Look);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.1.palette;
        div()
            .px(space::S8)
            .h(ROW)
            .flex()
            .items_center()
            .rounded(radius::CONTROL)
            .bg(p.surface.overlay)
            .shadow(self.1.depth(Elevation::Popover))
            .text_step(text::BODY)
            .medium()
            .text_color(p.text.primary)
            .child(self.0.clone())
    }
}

impl RenderOnce for Sidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let hover = window.use_keyed_state("sidebar-hovered-row", cx, |_, _| None::<RowKey>);
        let Sidebar {
            model: m,
            actions: a,
            pills,
            mut editor,
            space_editor,
            space_spot: outer_spot,
            lists,
            focus,
            width,
            height,
            top,
            band,
        } = self;
        // From the sidebar's edge to a row's first mark: the selection's
        // inset and the row's own.
        let edge = size::SELECTION_INSET + space::S8;
        let inner_w = width - edge * 2.;

        // The top band: the window's own buttons at its left, hiding at its right.
        let mut hide = Button::icon("sidebar-hide", IconName::Sidebar, "Hide sidebar")
            .size(ButtonSize::Regular);
        if let Some(h) = a.on_hide.clone() {
            hide = hide.on_click(move |w, cx| h(w, cx));
        }
        let band_el = div()
            .id("sidebar-band")
            .h(top)
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .px(space::S8)
            .map(|el| match band {
                Band::Windows => el.window_control_area(WindowControlArea::Drag),
                Band::Mac => el.on_mouse_down(MouseButton::Left, |e, window, _| {
                    if e.click_count >= 2 {
                        window.titlebar_double_click();
                    } else {
                        window.start_window_move();
                    }
                }),
                Band::Still => el,
            })
            .child(
                div()
                    .id("sidebar-hide-tip")
                    .tooltip(Tooltip::view("Hide sidebar", Some(keys("\\"))))
                    .child(hide),
            );

        // 1. Apps: the site's own icon on a tile, four to a row.
        let tile_w = ((inner_w - TILE_GAP * 3.) / 4.).floor();
        let apps = (!m.apps.is_empty()).then(|| {
            div()
                .id("sidebar-apps")
                .role(Role::Toolbar)
                .aria_label("Apps")
                .flex_none()
                .flex()
                .flex_wrap()
                .gap(TILE_GAP)
                .px(edge)
                .pt(space::S2)
                .pb(space::S16)
                .children(m.apps.iter().enumerate().map(|(i, app)| {
                    let h = a.on_app.clone();
                    app_tile(
                        ("app", i),
                        app.name.clone(),
                        app.icon.clone(),
                        tile_w,
                        &look,
                    )
                    .when_some(h, |el, h| el.on_click(move |_, w, cx| h(i, w, cx)))
                }))
        });

        // 2. The space, once, and its workspaces with Today first.
        let (space_spot, space_mark) = spot(outer_spot);
        let space_title = match space_editor {
            Some(editor) => div()
                .id("space")
                .flex_1()
                .h(size::CONTROL)
                .px(space::S8)
                .flex()
                .items_center()
                .rounded(radius::CONTROL)
                .bg(p.control.fill)
                .child(editor),
            None => div()
                .id("space")
                .role(Role::Button)
                .aria_label(SharedString::from(format!(
                    "Space: {}. Switch space",
                    m.space
                )))
                .relative()
                .min_w_0()
                .h(size::CONTROL)
                .px(space::S8)
                .flex()
                .items_center()
                .gap(space::S4)
                .rounded(radius::CONTROL)
                .cursor_pointer()
                .hover(move |s| s.bg(p.control.fill))
                .child(section_title(m.space.clone(), &p).one_line())
                .child(
                    Icon::new(IconName::Unfold)
                        .size(text::SUBHEAD.size)
                        .color(p.text.tertiary),
                )
                .child(space_mark)
                .when_some(a.on_space.clone(), |el, h| {
                    el.on_click(move |_, w, cx| h(space_spot.get(), w, cx))
                }),
        };
        let mut add =
            Button::icon("workspace-new", IconName::Plus, "New workspace").size(ButtonSize::Small);
        if let Some(h) = a.on_new_workspace.clone() {
            add = add.on_click(move |w, cx| h(w, cx));
        }
        let space_row = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .pl(size::SELECTION_INSET)
            .pr(size::SELECTION_INSET)
            .pb(space::S2)
            .child(space_title)
            .child(
                div()
                    .id("workspace-new-tip")
                    .tooltip(Tooltip::view("New workspace", None))
                    .child(add),
            );

        let ws_h = Sidebar::workspaces_height(m.workspaces.len(), height);
        let ws_total = m.workspaces.len() as f32 * PITCH;
        let ws_names = names(m.workspaces.iter().map(|w| (ws_title(w), "")));
        let mut ws_rows: Vec<AnyElement> = Vec::new();
        for (i, (w, name)) in m.workspaces.iter().zip(ws_names).enumerate() {
            let key = w.key;
            let here = m.current == Some(key);
            let alpha = fade(i as f32 * PITCH, &lists.0, f32::from(ws_h), ws_total);
            let trailing = match (&w.run, &w.today) {
                (Some(s), _) => Some(RunMark::new(*s).into_any_element()),
                (None, Some(day)) => Some(
                    div()
                        .flex_none()
                        .min_w(DATE_W)
                        .flex()
                        .justify_end()
                        .text_step(text::CALLOUT)
                        .text_color(p.text.tertiary)
                        .child(day.clone())
                        .into_any_element(),
                ),
                _ => None,
            };
            let row = Row {
                id: crate::element_id(b"work", key),
                key: RowKey::Workspace(key),
                title: if w.name.is_empty() {
                    "Empty workspace".into()
                } else {
                    w.name.clone()
                },
                name,
                described: w.name.is_empty() && w.today.is_none(),
                lead: Some(Lead::Glyph(
                    if w.today.is_some() {
                        IconName::Today
                    } else {
                        IconName::Canvas
                    }
                    .into(),
                )),
                indent: px(0.),
                guide: false,
                level: 1,
                strong: here,
                selected: here,
                run: w.run,
                trailing,
                model: &m,
            }
            .build(&look, &mut editor, alpha, &hover, cx)
            .when_some(a.on_row.clone(), |el, h| {
                el.on_click(move |e, w, cx| h((RowKey::Workspace(key), e.click_count()), w, cx))
            })
            .when_some(a.on_menu.clone(), |el, h| {
                el.on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, w, cx| {
                    h((RowKey::Workspace(key), e.position), w, cx)
                })
            })
            .when(w.today.is_none() && a.on_reorder.is_some(), |el| {
                let drag = DragWorkspace {
                    key,
                    name: ws_title(w).to_owned().into(),
                };
                el.on_drag(drag, move |d, _, _, cx| {
                    cx.new(|_| Ghost(d.name.clone(), look))
                })
            })
            .when_some(a.on_reorder.clone(), |el, h| {
                el.drag_over::<DragWorkspace>(move |s, _, _, _| s.bg(p.control.pressed))
                    .on_drop(move |d: &DragWorkspace, w, cx| {
                        if d.key != key {
                            h((d.key, i), w, cx)
                        }
                    })
            });
            let row = match (&a.peek, here || m.renaming.is_some()) {
                (Some(peek), false) => {
                    let peek = peek.clone();
                    HoverCard::new(crate::element_id(b"peek", key))
                        .anchor(gpui::Anchor::LeftCenter)
                        .open_delay(crate::motion::PEEK_DELAY)
                        .appearance(false)
                        .trigger(row)
                        .trigger_style(StyleRefinement::default().w_full())
                        .content(move |_, window, cx| peek(key, window, cx))
                        .into_any_element()
                }
                _ => row.into_any_element(),
            };
            ws_rows.push(row);
        }
        let workspaces = div()
            .id("workspaces")
            .role(Role::Tree)
            .aria_label("Workspaces")
            .flex_none()
            .h(ws_h)
            .mx(size::SELECTION_INSET)
            .overflow_y_scroll()
            .track_scroll(&lists.0)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .when_some(pills.workspace, |el, y| {
                        el.child(pill(y, p.selection.inactive, ws_total, &lists.0, ws_h))
                    })
                    .children(ws_rows),
            );

        // 3. The outline of the open workspace, in the canvas's order.
        let outline_h = lists.1.bounds().size.height;
        let outline_total = m.outline.len() as f32 * PITCH;
        let row_names = names(m.outline.iter().map(|r| (r.title.as_ref(), r.kind)));
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, (r, name)) in m.outline.iter().zip(row_names).enumerate() {
            let key = r.key;
            let alpha = fade(
                i as f32 * PITCH,
                &lists.1,
                f32::from(outline_h),
                outline_total,
            );
            let fold = r.fold.map(|(open, rest)| {
                let h = a.on_fold.clone();
                div()
                    .id(key.element(b"fold"))
                    .role(Role::Button)
                    .aria_label(if open { "Fold" } else { "Unfold" })
                    .aria_expanded(open)
                    .flex_none()
                    .h(ROW)
                    .min_w(ROW - space::S8)
                    .mr(-space::S8)
                    .px(space::S6)
                    .gap(space::S2)
                    .flex()
                    .items_center()
                    .justify_end()
                    .text_step(text::CALLOUT)
                    .text_color(p.text.tertiary)
                    .hover(move |s| s.text_color(p.text.secondary))
                    .when(!open, |el| el.child(format!("+{rest}")))
                    .child(
                        Icon::new(if open {
                            IconName::ArrowDown
                        } else {
                            IconName::ArrowRight
                        })
                        .size(text::SUBHEAD.size)
                        .color(p.text.tertiary),
                    )
                    .when_some(h, |el, h| {
                        el.on_click(move |_, w, cx| {
                            cx.stop_propagation();
                            h(key, w, cx)
                        })
                    })
                    .into_any_element()
            });
            let row = Row {
                id: key.element(b"item"),
                key: RowKey::Item(key),
                title: r.title.clone(),
                name,
                described: r.described,
                lead: Some(r.lead.clone()),
                indent: if r.depth > 0 {
                    size::SIDEBAR_INDENT
                } else {
                    px(0.)
                },
                guide: r.depth > 0,
                level: 1 + r.depth as usize,
                strong: r.selected,
                selected: r.selected,
                run: r.run,
                trailing: fold,
                model: &m,
            }
            .build(&look, &mut editor, alpha, &hover, cx)
            .when_some(r.fold, |el, (open, _)| el.aria_expanded(open))
            .when_some(a.on_row.clone(), |el, h| {
                el.on_click(move |e, w, cx| h((RowKey::Item(key), e.click_count()), w, cx))
            })
            .when_some(a.on_menu.clone(), |el, h| {
                el.on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, w, cx| {
                    h((RowKey::Item(key), e.position), w, cx)
                })
            });
            rows.push(row.into_any_element());
        }
        let outline = div()
            .id("outline")
            .role(Role::Tree)
            .aria_label("Cards")
            .flex_1()
            .min_h_0()
            .mx(size::SELECTION_INSET)
            .overflow_y_scroll()
            .track_scroll(&lists.1)
            .map(|el| {
                if m.outline.is_empty() {
                    el.child(
                        div()
                            .px(space::S8)
                            .pt(space::S2)
                            .text_step(text::CALLOUT)
                            .text_color(p.text.tertiary)
                            .child("What you open here is listed here, in the canvas's order."),
                    )
                } else {
                    el.child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .pb(space::S8)
                            .when_some(pills.card, |el, y| {
                                el.child(pill(y, p.accent_tint, outline_total, &lists.1, outline_h))
                            })
                            .children(rows),
                    )
                }
            });

        // 4. What needs you, tasks, the system and the person.
        let f = &m.foot;
        let foot_row = |id: &'static str,
                        title: &'static str,
                        glyph: IconName,
                        on: bool,
                        h: Option<Handler>| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(title)
                .aria_selected(on)
                .flex()
                .flex_none()
                .items_center()
                .gap(space::S8)
                .h(ROW)
                .pl(space::S8)
                .pr(space::S8)
                .rounded(radius::CONTROL)
                .text_step(text::BODY)
                .text_color(p.text.primary)
                .map(|el| {
                    if on {
                        el.bg(p.selection.inactive).medium()
                    } else {
                        el.hover(move |s| s.bg(p.control.fill))
                    }
                })
                .child(Icon::new(glyph).size(size::ICON).color(if on {
                    p.text.primary
                } else {
                    p.text.secondary
                }))
                .child(div().flex_1().min_w_0().one_line().child(title))
                .when_some(h, |el, h| el.on_click(move |_, w, cx| h(w, cx)))
        };
        let (person_spot, person_mark) = spot(None);
        let initials: SharedString = f
            .person
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .flat_map(char::to_uppercase)
            .collect::<String>()
            .into();
        let person = div()
            .id("person")
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{}. Profile", f.person)))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S8)
            .h(ROW)
            .pl(space::S6)
            .pr(space::S8)
            .rounded(radius::CONTROL)
            .cursor_pointer()
            .hover(move |s| s.bg(p.control.fill))
            .child(
                div()
                    .flex_none()
                    .size(size::ICON_LARGE)
                    .rounded(radius::CAPSULE)
                    .bg(p.control.pressed)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(text::FOOTNOTE.size)
                    .semibold()
                    .text_color(p.text.secondary)
                    .child(initials),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .text_step(text::BODY)
                    .text_color(p.text.primary)
                    .child(f.person.clone()),
            )
            .child(
                Icon::new(IconName::More)
                    .size(size::ICON_SMALL)
                    .color(p.text.tertiary),
            )
            .child(person_mark)
            .when_some(a.on_person.clone(), |el, h| {
                el.on_click(move |_, w, cx| h(person_spot.get(), w, cx))
            });
        let foot = div()
            .id("sidebar-foot")
            .role(Role::Group)
            .aria_label("You")
            .flex_none()
            .flex()
            .flex_col()
            .px(size::SELECTION_INSET)
            .pt(space::S6)
            .pb(space::S8)
            .border_t_1()
            .border_color(p.separator)
            .when(f.needs_you > 0, |el| {
                el.child(
                    foot_row(
                        "needs-you",
                        "Needs you",
                        IconName::Bell,
                        false,
                        a.on_needs_you.clone(),
                    )
                    .child(badge(f.needs_you, &look)),
                )
            })
            .child(
                foot_row(
                    "tasks",
                    "Tasks",
                    IconName::Task,
                    f.tasks_open,
                    a.on_tasks.clone(),
                )
                .when(f.tasks > 0, |el| el.child(row_count(f.tasks, &p))),
            )
            .child(foot_row(
                "system",
                "System",
                IconName::Folder,
                f.system_open,
                a.on_system.clone(),
            ))
            .child(person);

        let body = div()
            .w(width)
            .h_full()
            .flex()
            .flex_col()
            .child(band_el)
            .children(apps)
            .child(space_row)
            .child(workspaces)
            .child(
                div()
                    .flex_none()
                    .mt(space::S12)
                    .mx(edge)
                    .h(line::HAIRLINE)
                    .bg(p.separator),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(ROW)
                    .px(edge)
                    .child(section_title("Cards", &p))
                    .when(m.cards > 0, |el| el.child(row_count(m.cards, &p))),
            )
            .child(outline)
            .child(foot);

        div()
            .id("sidebar")
            .role(Role::Navigation)
            .aria_label("Sidebar")
            .key_context("Sidebar")
            .when_some(focus, |el, f| el.track_focus(&f))
            .when_some(a.on_key.clone(), |el, h| {
                el.on_key_down(move |e, w, cx| h(e, w, cx))
            })
            .h_full()
            .ui_font()
            .text_color(p.text.primary)
            .child(body)
    }
}

/// A shortcut in the platform's words: "⌘\\" or "Ctrl \\".
pub fn keys(key: &str) -> SharedString {
    if cfg!(target_os = "macos") {
        format!("⌘{key}").into()
    } else {
        format!("Ctrl {key}").into()
    }
}

fn ws_title(w: &WorkspaceRow) -> &str {
    if w.name.is_empty() {
        "Empty workspace"
    } else {
        &w.name
    }
}

/// A selection pill at `y` in its list, faded like the rows near a scrolled edge.
fn pill(y: f32, color: gpui::Hsla, total: f32, list: &ScrollHandle, h: Pixels) -> Div {
    let alpha = fade(y, list, f32::from(h), total);
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(y))
        .h(ROW)
        .rounded(radius::CONTROL)
        .bg(color.opacity(color.a * alpha))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sibling_names_are_told_apart_only_where_they_collide() {
        let got = names(
            [
                ("Lisbon", "page"),
                ("Notes", "note"),
                ("Notes", "page"),
                ("Draft", "note"),
                ("Draft", "note"),
            ]
            .into_iter(),
        );
        assert_eq!(
            got,
            [
                "Lisbon",
                "Notes, note",
                "Notes, page",
                "Draft, note, 1 of 2",
                "Draft, note, 2 of 2"
            ]
        );
    }

    #[test]
    fn a_long_workspace_list_is_bounded_with_a_half_row() {
        let height = |n, window: f32| f32::from(Sidebar::workspaces_height(n, px(window)));
        assert_eq!(height(3, 900.), 84.);
        assert_eq!(height(7, 900.), 196.);
        assert_eq!(height(20, 900.), 182.);
        // A short window keeps the outline's room.
        assert_eq!(height(20, 420.), 126.);
    }
}
