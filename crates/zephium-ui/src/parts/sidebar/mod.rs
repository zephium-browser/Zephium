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
    div, Anchor, AnyElement, App, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, WindowControlArea,
};
use gpui_component::hover_card::HoverCard;

use super::{
    AppTile, Badge, Body, Button, ButtonSize, Fold, Ground, Held, Menu, Opens, Place, Pointer,
    Slip, TabRow, Tone,
};
use crate::parts::{Lead, Private};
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
    width: gpui::Pixels,
    narrow: bool,
    offset: gpui::Pixels,
    next: Option<SidebarModel>,
    fade: bool,
    actions: SidebarActions,
    editor: Option<AnyElement>,
    space_editor: Option<AnyElement>,
    space_menu: Option<Menu>,
    space_mark: Option<(Sign, u8)>,
    person_menu: Option<Menu>,
    person_asked: usize,
    agents: Option<AnyElement>,
    over_foot: Option<AnyElement>,
    list: ScrollHandle,
    focus: Option<FocusHandle>,
    band: Band,
}

impl Sidebar {
    pub fn new(model: SidebarModel, actions: SidebarActions) -> Self {
        Self {
            model,
            width: size::sidebar(),
            narrow: false,
            offset: gpui::px(0.),
            next: None,
            fade: false,
            actions,
            editor: None,
            space_editor: None,
            space_menu: None,
            space_mark: None,
            person_menu: None,
            person_asked: 0,
            agents: None,
            over_foot: None,
            list: ScrollHandle::default(),
            focus: None,
            band: Band::default(),
        }
    }
    pub fn width(mut self, width: gpui::Pixels, narrow: bool) -> Self {
        self.width = width;
        self.narrow = narrow;
        self
    }
    pub fn slide(mut self, offset: gpui::Pixels, next: Option<SidebarModel>, fade: bool) -> Self {
        self.offset = offset;
        self.next = next;
        self.fade = fade;
        self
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
    pub fn space_mark(mut self, mark: Option<(Sign, u8)>) -> Self {
        self.space_mark = mark;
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
    pub fn agents(mut self, agents: Option<AnyElement>) -> Self {
        self.agents = agents;
        self
    }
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
            .when(self.narrow, |el| {
                el.flex_col()
                    .pb(space::s4())
                    .h(size::sidebar_top() + size::control_m())
            })
            .when(!self.narrow, |el| el.pl(space::s8()))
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
        if self.model.apps.is_empty()
            && !self.model.private
            && (cx.has_active_drag()
                || matches!(self.actions.moving, Some(Carry::Row { page: true, .. })))
        {
            let drop = self.actions.on_drop.clone()?;
            return Some(
                div()
                    .id("new-app")
                    .relative()
                    .child(self.actions.targets.area(Target::Apps))
                    .h(size::sidebar_row())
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
        let side = space::s8();
        let room = self.width - side * 2.;
        let limit = if self.narrow {
            1
        } else {
            ((room / size::control_l()) as usize).clamp(3, 5)
        };
        let n = self.model.apps.len();
        let lines = n.div_ceil(limit);
        let tile = |(i, app): (usize, &SidebarApp), wide| {
            let tile = AppTile::new(("app", i), app.icon.clone())
                .name(
                    app.shortcut
                        .as_ref()
                        .map_or_else(|| app.name.clone(), |k| format!("{}  {k}", app.name).into()),
                )
                .width(wide)
                .open(app.selected)
                .running(app.open && !app.sound && !app.selected)
                .news(app.news);
            let tile = match self.actions.on_app.clone() {
                Some(press) => tile.on_press(move |window, cx| press(i, window, cx)),
                None => tile,
            };
            let id = app.key;
            let moving = self.actions.moving == Some(Carry::App(id));
            div()
                .id(("app-target", i))
                .relative()
                .rounded(radius::groove())
                .when_some(self.actions.on_remove_app.clone(), |el, remove| {
                    el.on_key_down(move |e, w, cx| {
                        if !e.keystroke.modifiers.modified()
                            && (e.keystroke.key == "delete"
                                || cfg!(target_os = "macos") && e.keystroke.key == "backspace")
                        {
                            cx.stop_propagation();
                            if !e.is_held {
                                remove(id, w, cx);
                            }
                        }
                    })
                })
                .when_some(self.actions.on_app_menu.clone(), |el, menu| {
                    el.on_mouse_down(MouseButton::Right, move |e, w, cx| {
                        cx.stop_propagation();
                        menu((id, e.position), w, cx)
                    })
                })
                .when_some(self.actions.on_drop.clone(), |el, drop| {
                    el.when_some(self.actions.pickup.clone(), |el, pick| {
                        el.on_mouse_down(MouseButton::Left, move |e, w, cx| {
                            pick((Carry::App(id), e.position), w, cx)
                        })
                    })
                    .child(self.actions.targets.area(Target::Tile(i)))
                    .when(moving, |el| el.opacity(crate::tokens::opacity::disabled()))
                    .drag_over::<Carry>(move |style, d, _, _| {
                        if Target::Tile(i).accepts(*d) {
                            style.bg(over)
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
                .when(self.actions.over == Some(Target::Tile(i)), |el| {
                    el.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left(space::s4())
                            .right(space::s4())
                            .h(space::s2())
                            .bg(ink),
                    )
                })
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
        // Divide spare tiles across the first rows so the last is never stranded.
        let lines = (0..lines).map(|row| {
            let base = n / lines;
            let spare = n % lines;
            let from = base * row + row.min(spare);
            let count = base + usize::from(row < spare);
            let columns = if self.narrow { 1 } else { count.max(3) };
            let wide = (room - gap * (columns - 1) as f32) / columns as f32;
            let tiles = (from..from + count).map(|i| tile((i, &self.model.apps[i]), wide));
            div().flex().flex_none().gap(gap).children(tiles)
        });
        Some(
            div()
                .id("sidebar-apps")
                .role(Role::Toolbar)
                .aria_label("Apps")
                // Keep the shadows inside the scroll mask on all four sides.
                .mx(-side)
                .mt(-side)
                .mb(space::s12() - side)
                .p(side)
                .min_h(size::control_l() + side * 2.)
                .max_h(size::sidebar_top() * 3. + side * 2.)
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .flex()
                .flex_col()
                .flex_initial()
                .gap(gap)
                .children(lines)
                .into_any_element(),
        )
    }

    fn space(&mut self) -> AnyElement {
        let name = SpaceName {
            mark: self.space_mark,
            name: self.model.space.clone(),
            narrow: self.narrow,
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
            .anchor(Anchor::BottomLeft)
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
            .h(size::sidebar_row())
            .when(!self.narrow, |el| {
                el.pl(space::s8())
                    .pr((size::control_m() - size::control_s()) / 2.)
            })
            .when(self.narrow, |el| el.flex_col().h(size::sidebar_row() * 2.))
            .child(name)
            .child(div().flex_1())
            .child(add)
            .into_any_element()
    }

    /// Keep a single spacer for consecutive off-screen leaves. Branches
    /// retain their fold, including while its children are sliding away.
    fn rows(
        &mut self,
        siblings: &[SidebarRow],
        depth: usize,
        walk: &mut Walk,
        cx: &App,
    ) -> Vec<AnyElement> {
        let names = names(siblings.iter().map(|r| (r.name.as_ref(), r.kind)));
        let mut out = Vec::new();
        let mut skipped = 0;
        let spacer = |n: usize| {
            div()
                .flex_none()
                .h(size::sidebar_row() * n as f32)
                .into_any_element()
        };
        for (i, (row, spoken)) in siblings.iter().zip(names).enumerate() {
            if depth == 0 {
                walk.workspace = i;
            }
            let key = row.key;
            let at = walk.at;
            walk.at += 1;
            let visible = walk.shows(at);
            if !visible {
                skipped += 1;
                if row.inside.is_empty() {
                    continue;
                }
            }
            if skipped != 0 {
                out.push(spacer(skipped));
                skipped = 0;
            }
            let mate = row.inside.first().filter(|r| r.joined);
            if visible {
                if let Some(other) = mate {
                    let half = || div().flex_1().min_w_0().overflow_hidden();
                    out.push(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(size::sidebar_row())
                            .bg(cx.look().fill.quiet_hover)
                            .rounded(radius::row())
                            .child(half().child(self.line(row, spoken, 0, at, walk, cx)))
                            .child(
                                div()
                                    .w(crate::tokens::line::edge())
                                    .h(size::icon_m())
                                    .bg(cx.look().guide),
                            )
                            .child(half().child(self.line(
                                other,
                                other.name.clone(),
                                0,
                                at,
                                walk,
                                cx,
                            )))
                            .into_any_element(),
                    );
                } else {
                    out.push(self.line(row, spoken, depth, at, walk, cx));
                }
            }
            let inside = &row.inside[usize::from(mate.is_some())..];
            if inside.is_empty() {
                continue;
            }
            let open = row.is_open(self.model.current);
            let from = walk.at;
            let rows = self.rows(inside, depth + 1, walk, cx);
            let count = walk.at - from;
            if !open {
                walk.at = from;
            }
            let current = self.model.current;
            let height = size::sidebar_row() * count as f32;
            let fold = Fold::new(key.element(b"fold"), open, height, rows);
            if let RowKey::Workspace(id) = key
                && current != Some(id)
                && self.actions.moving.is_some()
            {
                // Dropping on any part of a preview means the workspace itself.
                out.push(
                    div()
                        .relative()
                        .flex_none()
                        .child(
                            self.actions
                                .targets
                                .area(Target::Workspace(id, walk.workspace)),
                        )
                        .child(fold)
                        .into_any_element(),
                );
            } else {
                out.push(fold.into_any_element());
            }
        }
        if skipped != 0 {
            out.push(spacer(skipped));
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
        let spoken = match (&row.lead, row.run, row.end.as_ref()) {
            (Lead::Sign(Sign::Sound), _, _) => format!("{spoken}, playing sound").into(),
            (Lead::Run(run), _, _) => format!("{spoken}, {}", run.word()).into(),
            (_, Some(run), _) => format!("{spoken}, {}", run.word()).into(),
            (_, _, Some(end)) => format!("{spoken}, {end}").into(),
            _ => spoken,
        };
        let mut el = TabRow::new(key.element(b"row_"), row.name.clone())
            .spoken(spoken)
            .lead(row.lead.clone())
            .chosen(row.selected || (row.chosen && !walk.selection))
            .when(!row.selected, |el| el.place(&walk.place, key.number()))
            .icons_only(self.narrow)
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
        if !self.narrow
            && !renaming
            && self.actions.moving.is_none()
            && !matches!(key, RowKey::Item(OutlineKey::Slot(_)))
        {
            if let Some(menu) = self.actions.on_menu.clone() {
                el = el.action(
                    Button::icon(key.element(b"menu"), Sign::More, "Row menu")
                        .size(ButtonSize::Small)
                        .on_press(move |w, cx| menu((key, w.mouse_position()), w, cx)),
                );
            }
            if row.moves
                && let Some(close) = self.actions.on_close.clone()
            {
                el = el.action(
                    Button::icon(key.element(b"clos"), Sign::Close, "Close")
                        .size(ButtonSize::Small)
                        .on_press(move |w, cx| close(key, w, cx)),
                );
            }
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
            RowKey::Workspace(id) => {
                Some((Carry::Workspace(id), Target::Workspace(id, walk.workspace)))
            }
            RowKey::Item(OutlineKey::Record(id)) => Some((
                Carry::Row {
                    id,
                    page: row.kind == "page",
                },
                Target::After(id),
            )),
            _ => None,
        };
        let mut insert = false;
        let wrapped = if let (Some((drag, target)), Some(drop)) =
            (pair, self.actions.on_drop.clone())
            && !renaming
        {
            let moving = self.actions.moving == Some(drag);
            let over = look.fill.quiet_on;
            insert = self.actions.over == Some(target)
                && (matches!(target, Target::After(_))
                    || matches!(self.actions.moving, Some(Carry::Workspace(_))));
            wrapped
                .relative()
                .child(self.actions.targets.area(target))
                .when(moving, |el| el.opacity(crate::tokens::opacity::disabled()))
                .when(!insert && self.actions.over == Some(target), |el| {
                    el.bg(over)
                })
                .when_some(
                    self.actions.pickup.clone().filter(|_| row.moves),
                    |el, pick| {
                        el.on_mouse_down(MouseButton::Left, move |e, w, cx| {
                            pick((drag, e.position), w, cx)
                        })
                    },
                )
                .drag_over::<Carry>(move |style, d, _, _| {
                    if target.accepts(*d) {
                        style.bg(over)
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
        let wrapped = wrapped.child(el).when(insert, |row| {
            // Keep the gap inside the drop area as the following rows move down.
            let left = if self.narrow {
                space::s8()
            } else {
                TabRow::inset(depth) + size::icon_m() + space::s8()
            };
            let gap = div().relative().flex_none().h(size::sidebar_row()).child(
                div()
                    .absolute()
                    .left(left)
                    .right(space::s8())
                    .top(space::s4())
                    .h(space::s2())
                    .bg(look.ink.primary),
            );
            if look.reduce_motion {
                row.child(gap)
            } else {
                use gpui::AnimationExt as _;
                row.child(gap.with_animation(
                    key.element(b"drop"),
                    gpui::Animation::new(crate::motion::FADE),
                    |el, t| {
                        el.h(space::s8()
                            + (size::sidebar_row() - space::s8()) * (1. - (1. - t).powi(3)))
                    },
                ))
            }
        });
        let other = self
            .model
            .current
            .is_none_or(|id| RowKey::Workspace(id) != key);
        if self.actions.moving.is_some() {
            return wrapped.into_any_element();
        }
        if row.kind == "page"
            && let RowKey::Item(OutlineKey::Record(id)) = key
            && self.model.renaming.is_none()
            && let Some(peek) = self.actions.page_peek.clone()
        {
            let change = self.actions.preview_change.clone();
            return HoverCard::new(key.element(b"peek"))
                .on_open_change(move |open, w, cx| {
                    if let Some(change) = &change {
                        change((id, *open), w, cx)
                    }
                })
                .anchor(Anchor::LeftCenter)
                .open_delay(if self.actions.warm {
                    std::time::Duration::ZERO
                } else {
                    crate::motion::PEEK_DELAY
                })
                .close_delay(std::time::Duration::ZERO)
                .appearance(false)
                .trigger(wrapped)
                .trigger_style(StyleRefinement::default().w_full().flex_none())
                .content(move |_, w, cx| peek(id, w, cx))
                .into_any_element();
        }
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
        let mut rows = Vec::new();
        if foot.needs_you > 0 && !foot.alone {
            let at = FootPlace::NeedsYou;
            let name = "Notifications";
            let mut row = TabRow::new(name, name)
                .icons_only(self.narrow)
                .sign(Sign::Bell)
                .chosen(foot.open == Some(at))
                .place(place, u128::MAX - at as u128)
                .spoken(format!("{name}, {} waiting", foot.needs_you));
            if let Some(press) = self.actions.on_foot.clone() {
                row = row.on_press(move |w, cx| press(at, w, cx));
            }
            rows.push(
                div()
                    .relative()
                    .flex_none()
                    .child(row)
                    .child(
                        div()
                            .absolute()
                            .right(space::s8())
                            .top((size::sidebar_row() - size::badge()) / 2.)
                            .child(Badge::new(foot.needs_you.to_string(), Tone::Wait)),
                    )
                    .into_any_element(),
            );
        }
        let narrow = self.narrow;
        let (name, face) = (foot.person, foot.face);
        let person = match self.person_menu.take() {
            Some(menu) => Opens::new(
                "person-opens",
                move |open, press| PersonRow {
                    narrow,
                    name,
                    face,
                    open,
                    press: Some(press),
                },
                Body::Menu(menu),
            )
            .anchor(Anchor::TopLeft)
            .asked(self.person_asked)
            .into_any_element(),
            None => PersonRow {
                narrow,
                name,
                face,
                open: false,
                press: None,
            }
            .into_any_element(),
        };
        std::iter::once(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .mt(space::s8())
                .child(person)
                .into_any_element(),
        )
        .chain(rows)
        .collect()
    }
}

/// Where the drawing of the list has come to, and what of it is in sight.
struct Walk {
    workspace: usize,
    selection: bool,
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
            workspace: 0,
            selection: rows
                .iter()
                .filter(|r| r.is_open(current))
                .flat_map(|r| &r.inside)
                .any(|r| r.selected),
            place: place.clone(),
            at: 0,
            count: rows.iter().map(|row| row.count(current)).sum(),
            offset: -self.list.offset().y / size::sidebar_row(),
            high: self.list.bounds().size.height / size::sidebar_row(),
        };
        let list = self.rows(&rows, 0, &mut walk, cx);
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
        // Let the app grid scroll before it crowds out the workspace list.
        let header = if self.narrow {
            size::sidebar_row() * 2.
        } else {
            size::sidebar_row()
        };
        let minimum = header
            + if margin {
                size::sidebar_row() * 2. + space::s8()
            } else {
                size::sidebar_row()
            };
        // While sliding, the sheet cannot accept a press, drop or hover.
        let actions = (self.offset != gpui::px(0.)).then(|| std::mem::take(&mut self.actions));
        let list = self.tree(&place, margin, cx);
        if let Some(actions) = actions {
            self.actions = actions;
        }
        let foot = self.foot(&place);
        let width = self.width;
        let offset = self.offset;
        let fade = self.fade;
        let part = (offset.abs() / width).min(1.);
        let sheet = |x, opacity| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(x)
                .w(width)
                .px(crate::tokens::space::s8())
                .flex()
                .flex_col()
                .opacity(opacity)
        };
        let current = sheet(
            if fade { gpui::px(0.) } else { offset },
            if fade { 1. - part } else { 1. },
        )
        .child(list)
        .child(space);
        let next = self.next.take().map(|model| {
            let mut other =
                Sidebar::new(model, SidebarActions::default()).width(width, self.narrow);
            let name = other.space();
            let list = other.tree(&Place::default(), margin, cx);
            let x = if fade {
                gpui::px(0.)
            } else if offset < gpui::px(0.) {
                offset + width
            } else {
                offset - width
            };
            sheet(x, if fade { part } else { 1. })
                .id("adjacent-space")
                .child(list)
                .child(name)
        });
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
            .w(self.width)
            .h_full()
            .px(side)
            .pb(side)
            .relative()
            .child(Slip::new("places", &place, radius::groove()).ground(Ground::Sidebar))
            .child(top)
            .children(foot)
            .children(self.agents)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(minimum)
                    .mx(-side)
                    .overflow_hidden()
                    .child(current)
                    .children(next),
            )
            .children(
                self.over_foot
                    .map(|line| div().flex_none().py(space::s8()).child(line)),
            )
            .children(tiles)
    }
}
