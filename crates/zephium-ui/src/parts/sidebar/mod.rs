//! The sidebar: your apps, a space with its workspaces, what the open one
//! holds, and what is always there.
//!
//! It draws plain values. Its owner keeps what is chosen, folded, renamed and
//! scrolled, and hears every press.

mod ends;
mod values;

pub use values::*;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, Anchor, AnyElement, App, AppContext as _, FocusHandle, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, WindowControlArea,
};
use gpui_component::hover_card::HoverCard;

use super::{
    AppTile, Badge, Body, Button, ButtonSize, Fold, Ground, Held, Menu, Opens, Place, Pointer,
    Slip, TabRow, Tone,
};
use crate::parts::Private;
use crate::sign::Sign;
use crate::tokens::{motion, radius, size, space, ActiveLook, Look};
pub use ends::Ghost;
use ends::{PersonRow, SpaceName};

/// Which window controls share the top band.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Band {
    /// The system's buttons sit in it; a drag moves the window.
    Mac,
    /// The window's buttons are elsewhere; the band moves the window.
    Windows,
    /// A picture of a window, with its buttons drawn.
    #[default]
    Still,
}

#[derive(IntoElement)]
pub struct Sidebar {
    model: SidebarModel,
    actions: SidebarActions,
    editor: Option<AnyElement>,
    space_editor: Option<AnyElement>,
    space_menu: Option<Menu>,
    person_menu: Option<Menu>,
    person_asked: usize,
    over_foot: Option<AnyElement>,
    list: ScrollHandle,
    focus: Option<FocusHandle>,
    band: Band,
}

impl Sidebar {
    pub fn new(model: SidebarModel, actions: SidebarActions) -> Self {
        Self {
            model,
            actions,
            editor: None,
            space_editor: None,
            space_menu: None,
            person_menu: None,
            person_asked: 0,
            over_foot: None,
            list: ScrollHandle::default(),
            focus: None,
            band: Band::default(),
        }
    }
    /// The editor drawn in place of the renamed row's name.
    pub fn editor(mut self, editor: Option<AnyElement>) -> Self {
        self.editor = editor;
        self
    }
    /// The editor drawn in place of the space's name while it is renamed.
    pub fn space_editor(mut self, editor: Option<AnyElement>) -> Self {
        self.space_editor = editor;
        self
    }
    /// What comes out of the space's name.
    pub fn space_menu(mut self, menu: Option<Menu>) -> Self {
        self.space_menu = menu;
        self
    }
    /// What comes out of the person's row.
    pub fn person_menu(mut self, menu: Menu) -> Self {
        self.person_menu = Some(menu);
        self
    }
    /// How often that menu was asked for by key.
    pub fn person_asked(mut self, asked: usize) -> Self {
        self.person_asked = asked;
        self
    }
    /// Something under way that has to do with no workspace, like a download.
    pub fn over_foot(mut self, line: Option<AnyElement>) -> Self {
        self.over_foot = line;
        self
    }
    /// The list's scroll position, kept by the owner.
    pub fn list(mut self, list: &ScrollHandle) -> Self {
        self.list = list.clone();
        self
    }
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }
    pub fn band(mut self, band: Band) -> Self {
        self.band = band;
        self
    }

    fn top(&self, look: &Look) -> impl IntoElement {
        let lights = div().flex().items_center().gap(space::s8()).children(
            look.window_buttons
                .map(|color| div().size(size::window_button()).rounded_full().bg(color)),
        );
        let hold = div().id("sidebar-band").flex_1().h_full();
        let hold = match self.band {
            Band::Still => hold,
            Band::Windows => hold.window_control_area(WindowControlArea::Drag),
            Band::Mac => hold.on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count >= 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            }),
        };
        let hide = Button::icon("hide-sidebar", Sign::Sidebar, "Hide the sidebar")
            .help_keys(self.model.hide_keys.clone());
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::sidebar_top())
            .pl(space::s6() + space::s2())
            .when(self.band == Band::Still, |el| el.child(lights))
            .child(hold)
            .child(match self.actions.on_hide.clone() {
                Some(press) => hide.on_press(move |window, cx| press(window, cx)),
                None => hide,
            })
    }

    fn tiles(&self, cx: &App) -> Option<AnyElement> {
        let over = cx.look().fill.quiet_on;
        let ink = cx.look().ink.primary;
        if self.model.apps.is_empty() && !self.model.private && cx.has_active_drag() {
            let drop = self.actions.on_drop.clone()?;
            return Some(
                div()
                    .id("new-app")
                    .h(size::row())
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius::groove())
                    .child("Drop a page to add an app")
                    .drag_over::<Carry>(move |style, d, _, _| {
                        if Target::Apps.accepts(*d) {
                            style.bg(over)
                        } else {
                            style
                        }
                    })
                    .on_drop(move |d: &Carry, w, cx| {
                        if Target::Apps.accepts(*d) {
                            drop((*d, Target::Apps), w, cx)
                        }
                    })
                    .into_any_element(),
            );
        }
        if self.model.apps.is_empty() {
            return None;
        }
        let gap = space::s6();
        let room = size::sidebar() - space::s8() * 2.;
        let wide = (room - gap * (APPS_IN_A_LINE - 1) as f32) / APPS_IN_A_LINE as f32;
        let tile = |(i, app): (usize, &SidebarApp)| {
            let tile = AppTile::new(("app", i), app.icon.clone())
                .name(
                    app.shortcut
                        .as_ref()
                        .map_or_else(|| app.name.clone(), |k| format!("{}  {k}", app.name).into()),
                )
                .width(wide)
                .open(app.selected)
                .running(app.open)
                .news(app.news);
            let tile = match self.actions.on_app.clone() {
                Some(press) => tile.on_press(move |window, cx| press(i, window, cx)),
                None => tile,
            };
            let id = app.key;
            let name = app.name.clone();
            div()
                .id(("app-target", i))
                .relative()
                .rounded(radius::groove())
                .when_some(self.actions.on_app_menu.clone(), |el, menu| {
                    el.on_mouse_down(MouseButton::Right, move |e, w, cx| {
                        cx.stop_propagation();
                        menu((id, e.position), w, cx)
                    })
                })
                .when_some(self.actions.on_drop.clone(), |el, drop| {
                    el.on_drag(Carry::App(id), move |_, _, _, cx| {
                        cx.new(|_| Ghost(name.clone()))
                    })
                    .drag_over::<Carry>(move |style, d, _, _| {
                        if Target::Tile(i).accepts(*d) {
                            style.bg(over).border_b(space::s2()).border_color(ink)
                        } else {
                            style
                        }
                    })
                    .on_drop(move |d: &Carry, w, cx| {
                        if Target::Tile(i).accepts(*d) {
                            drop((*d, Target::Tile(i)), w, cx)
                        }
                    })
                })
                .child(tile)
                .when(app.sound, |el| {
                    el.child(
                        div()
                            .absolute()
                            .bottom(space::s2())
                            .left(space::s4())
                            .child(
                                crate::sign::Glyph::new(Sign::Sound)
                                    .size(size::icon_s())
                                    .color(ink),
                            ),
                    )
                })
        };
        let apps: Vec<_> = self.model.apps.iter().enumerate().collect();
        let lines = apps.chunks(APPS_IN_A_LINE).map(|line| {
            let tiles = line.iter().copied().map(tile);
            div().flex().flex_none().gap(gap).children(tiles)
        });
        Some(
            div()
                .id("sidebar-apps")
                .role(Role::Toolbar)
                .aria_label("Apps")
                .flex()
                .flex_col()
                .flex_none()
                .gap(gap)
                .mb(space::s12())
                .children(lines)
                .into_any_element(),
        )
    }

    fn space(&mut self) -> AnyElement {
        let name = SpaceName {
            name: self.model.space.clone(),
            open: false,
            press: None,
        };
        let menu = self.space_menu.take().filter(|_| !self.model.private);
        let name = match (self.space_editor.take(), menu) {
            _ if self.model.private => Private::new().into_any_element(),
            (Some(editor), _) => div().flex_1().child(editor).into_any_element(),
            (None, Some(menu)) => Opens::new(
                "space-opens",
                move |open, press| SpaceName {
                    open,
                    press: Some(press),
                    ..name
                },
                Body::Menu(menu),
            )
            .into_any_element(),
            (None, None) => name.into_any_element(),
        };
        let mut add =
            Button::icon("new-workspace", Sign::Add, "New workspace").size(ButtonSize::Small);
        if let Some(keys) = self.model.new_keys.clone() {
            add = add.help_keys(keys);
        }
        if let Some(press) = self.actions.on_new_workspace.clone() {
            add = add.on_press(move |window, cx| press(window, cx));
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::row())
            .pl(space::s8())
            .pr((size::control_m() - size::control_s()) / 2.)
            .child(name)
            .child(div().flex_1())
            .child(add)
            .into_any_element()
    }

    /// A row with everything in it that shows.
    fn row(
        &mut self,
        row: &SidebarRow,
        spoken: SharedString,
        depth: usize,
        walk: &mut Walk,
        cx: &App,
    ) -> Vec<AnyElement> {
        let key = row.key;
        let at = walk.at;
        walk.at += 1;
        let mut out = Vec::new();
        if walk.shows(at) {
            out.push(self.line(row, spoken, depth, at, walk, cx));
        } else {
            // Out of sight it is only as tall as it is.
            out.push(div().flex_none().h(size::row()).into_any_element());
        }
        if !row.inside.is_empty() {
            let open = row.is_open(self.model.current);
            // The rows of a folded group are needed only while it folds, and
            // take no place in the list.
            let from = walk.at;
            let names = names(row.inside.iter().map(|r| (r.name.as_ref(), r.kind)));
            let mut rows = Vec::new();
            for (row, spoken) in row.inside.iter().zip(names) {
                rows.extend(self.row(row, spoken, depth + 1, walk, cx));
            }
            if !open {
                walk.at = from;
            }
            let current = self.model.current;
            let count: usize = row.inside.iter().map(|row| row.count(current)).sum();
            let height = size::row() * count as f32;
            out.push(Fold::new(key.element(b"fold"), open, height, rows).into_any_element());
        }
        out
    }

    fn line(
        &mut self,
        row: &SidebarRow,
        spoken: SharedString,
        depth: usize,
        at: usize,
        walk: &Walk,
        cx: &App,
    ) -> AnyElement {
        let key = row.key;
        let renaming = self.model.renaming == Some(key);
        let mut held = Held {
            focused: self.model.cursor == Some(key),
            ..Held::default()
        };
        if self.model.menu == Some(key) {
            held.pointer = Some(Pointer::Over);
        }
        let mut el = TabRow::new(key.element(b"row_"), row.name.clone())
            .spoken(spoken)
            .lead(row.lead.clone())
            .chosen(row.chosen)
            .place(&walk.place, key.number())
            .inside(depth)
            .in_list()
            .held(held);
        if let Some(end) = row.end.clone() {
            el = el.end(end);
        }
        if let Some(run) = row.run {
            el = el.run(run);
        }
        if let Some(open) = row.arrow {
            el = el.group(open);
            if let Some(fold) = self.actions.on_fold.clone() {
                el = el.on_fold(move |window, cx| fold(key, window, cx));
            }
        }
        if row.strong {
            el = el.strong();
        }
        if row.described {
            el = el.described();
        }
        if let Some(editor) = self.editor.take_if(|_| renaming) {
            el = el.editor(editor);
        }
        let fade = walk.fade(at);
        let look = cx.look();
        let wrapped = div()
            .id(key.element(b"hold"))
            .flex_none()
            .w_full()
            .rounded(radius::groove())
            .when(fade < 1., |el| el.opacity(fade))
            .when_some(self.actions.on_row.clone(), |el, press| {
                el.on_click(move |event, window, cx| press((key, event.click_count()), window, cx))
            })
            .when_some(self.actions.on_menu.clone(), |el, menu| {
                el.on_mouse_down(
                    MouseButton::Right,
                    move |event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        menu((key, event.position), window, cx);
                    },
                )
            });
        let pair = match key {
            RowKey::Workspace(id) => self
                .model
                .rows
                .iter()
                .position(|row| row.key == key)
                .map(|i| (Carry::Workspace(id), Target::Workspace(id, i))),
            RowKey::Item(OutlineKey::Record(id)) => Some((
                Carry::Row {
                    id,
                    page: row.kind == "page",
                },
                Target::After(id),
            )),
            _ => None,
        };
        let wrapped = if let (Some((drag, target)), Some(drop)) =
            (pair, self.actions.on_drop.clone())
            && !renaming
        {
            let name = row.name.clone();
            let over = look.fill.quiet_on;
            let ink = look.ink.primary;
            wrapped
                .when(row.moves, |el| {
                    el.on_drag(drag, move |_, _, _, cx| cx.new(|_| Ghost(name.clone())))
                })
                .drag_over::<Carry>(move |style, d, _, _| {
                    if target.accepts(*d) {
                        let s = style;
                        if matches!(target, Target::After(_)) {
                            s.border_b(space::s2()).border_color(ink)
                        } else {
                            s.bg(over)
                        }
                    } else {
                        style
                    }
                })
                .on_drop(move |d: &Carry, w, cx| {
                    if target.accepts(*d) {
                        drop((*d, target), w, cx)
                    }
                })
        } else {
            wrapped
        };
        let wrapped = wrapped.child(el);
        let other = self
            .model
            .current
            .is_none_or(|id| RowKey::Workspace(id) != key);
        match (key, self.actions.peek.clone()) {
            (RowKey::Workspace(id), Some(peek)) if other && self.model.renaming.is_none() => {
                HoverCard::new(key.element(b"peek"))
                    .anchor(Anchor::LeftCenter)
                    .open_delay(motion::peek())
                    .appearance(false)
                    .trigger(wrapped)
                    .trigger_style(StyleRefinement::default().w_full().flex_none())
                    .content(move |_, window, cx| peek(id, window, cx))
                    .into_any_element()
            }
            _ => wrapped.into_any_element(),
        }
    }

    fn foot(&mut self, place: &Place) -> Vec<AnyElement> {
        let foot = self.model.foot.clone();
        let there = FootPlace::ALL.into_iter().filter(|_| !foot.alone);
        let rows: Vec<_> = there
            .map(|at| {
                let (name, sign) = at.about();
                let chosen = foot.open == Some(at);
                let mut row = TabRow::new(name, name)
                    .sign(sign)
                    .chosen(chosen)
                    .place(place, u128::MAX - at as u128);
                let mut badge = None;
                match at {
                    FootPlace::NeedsYou if foot.needs_you > 0 => {
                        row = row
                            .strong()
                            .spoken(format!("{name}, {} waiting", foot.needs_you));
                        badge = Some(Badge::new(foot.needs_you.to_string(), Tone::Wait));
                    }
                    FootPlace::Tasks if foot.tasks > 0 => {
                        row = row
                            .end(foot.tasks.to_string())
                            .spoken(format!("{name}, {} open", foot.tasks));
                    }
                    _ => {}
                }
                if let Some(press) = self.actions.on_foot.clone() {
                    row = row.on_press(move |window, cx| press(at, window, cx));
                }
                div()
                    .relative()
                    .flex_none()
                    .child(row)
                    .when_some(badge, |el, badge| {
                        el.child(
                            div()
                                .absolute()
                                .right(space::s8())
                                .top((size::row() - size::badge()) / 2.)
                                .child(badge),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        let (name, face) = (foot.person, foot.face);
        let person = match self.person_menu.take() {
            Some(menu) => Opens::new(
                "person-opens",
                move |open, press| PersonRow {
                    name,
                    face,
                    open,
                    press: Some(press),
                },
                Body::Menu(menu),
            )
            .anchor(Anchor::BottomLeft)
            .asked(self.person_asked)
            .into_any_element(),
            None => PersonRow {
                name,
                face,
                open: false,
                press: None,
            }
            .into_any_element(),
        };
        rows.into_iter()
            .chain([div()
                .flex()
                .flex_col()
                .flex_none()
                .mt(space::s8())
                .child(person)
                .into_any_element()])
            .collect()
    }
}

/// How many apps stand beside each other.
const APPS_IN_A_LINE: usize = 5;

/// Where the drawing of the list has come to, and what of it is in sight.
struct Walk {
    place: Place,
    /// The row it is at.
    at: usize,
    count: usize,
    /// How far the list is scrolled, and how much of it shows.
    offset: f32,
    high: f32,
}

impl Walk {
    /// Rows drawn past each end, so a fast scroll never shows a gap.
    const SPARE: f32 = 8.;

    /// In rows from the top of what shows.
    fn top(&self, at: usize) -> f32 {
        at as f32 - self.offset
    }

    fn shows(&self, at: usize) -> bool {
        // Before the first frame nobody knows how tall it is.
        if self.high <= 0. {
            return at < FIRST_ROWS;
        }
        let top = self.top(at);
        top > -1. - Self::SPARE && top < self.high + Self::SPARE
    }

    /// How much of a row is seen near an edge the list goes on past, so it
    /// reads as going on and not as cut.
    fn fade(&self, at: usize) -> f32 {
        const OVER: f32 = 1.5;
        let count = self.count as f32;
        let mut seen: f32 = 1.;
        if self.high <= 0. || count <= self.high + 0.01 {
            return seen;
        }
        let top = self.top(at);
        if self.offset > 0.01 {
            seen = seen.min((top + 1.) / OVER);
        }
        if self.offset < count - self.high - 0.01 {
            seen = seen.min((self.high - top) / OVER);
        }
        seen.clamp(0., 1.)
    }
}

/// As many rows as the tallest window shows.
const FIRST_ROWS: usize = 80;

impl Sidebar {
    fn tree(&mut self, place: &Place, margin: bool, cx: &App) -> AnyElement {
        let side = space::s8();
        let rows = std::mem::take(&mut self.model.rows);
        let current = self.model.current;
        let mut walk = Walk {
            place: place.clone(),
            at: 0,
            count: rows.iter().map(|row| row.count(current)).sum(),
            offset: -self.list.offset().y / size::row(),
            high: self.list.bounds().size.height / size::row(),
        };
        let names = names(rows.iter().map(|row| (row.name.as_ref(), row.kind)));
        // Each row asks where in the list it is, to say where it is dropped.
        self.model.rows = rows.iter().map(SidebarRow::bare).collect();
        let mut list = Vec::new();
        for (row, spoken) in rows.iter().zip(names) {
            list.extend(self.row(row, spoken, 0, &mut walk, cx));
        }
        div()
            .id("places-list")
            .role(Role::Tree)
            .aria_label("Workspaces")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .mx(-side)
            .px(side)
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.list)
            .when(margin, |el| el.mb(space::s8()))
            .children(list)
            .into_any_element()
    }
}

impl RenderOnce for Sidebar {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let place = Place::default();
        let top = self.top(&look).into_any_element();
        let tiles = self.tiles(cx);
        let space = self.space();
        let margin = self.over_foot.is_none();
        let list = self.tree(&place, margin, cx);
        let foot = self.foot(&place);
        // The ring around a row and its slip reach past the list's sides.
        let side = space::s8();
        div()
            .id("sidebar")
            .role(Role::Navigation)
            .aria_label("Sidebar")
            .key_context("Sidebar")
            .when_some(self.focus, |el, focus| el.track_focus(&focus))
            .when_some(self.actions.on_key, |el, hear| {
                el.on_key_down(move |event, window, cx| hear(event, window, cx))
            })
            .flex()
            .flex_col()
            .flex_none()
            .w(size::sidebar())
            .h_full()
            .px(side)
            .pb(side)
            .relative()
            .child(Slip::new("places", &place, radius::groove()).ground(Ground::Sidebar))
            .child(top)
            .children(tiles)
            .child(space)
            .child(list)
            .children(
                self.over_foot
                    .map(|line| div().flex_none().py(space::s8()).child(line)),
            )
            .children(foot)
    }
}

impl SidebarRow {
    /// The row alone, for finding its place.
    fn bare(&self) -> Self {
        Self {
            inside: Vec::new(),
            ..self.clone()
        }
    }
}
