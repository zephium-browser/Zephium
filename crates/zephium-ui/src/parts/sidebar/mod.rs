//! Home, as it stands in the card: a space, who is at work, its workspaces as
//! a tree with what the open one holds, and your apps.
//!
//! It draws plain values. Its owner keeps what is chosen, folded, renamed and
//! scrolled, and hears every press.

mod ends;
mod values;

use std::rc::Rc;

pub use values::*;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, Anchor, AnyElement, App, Div, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window,
};
use gpui_component::hover_card::HoverCard;

use super::row::{Mate, Twig};
use super::{
    AppTile, Body, Button, ButtonSize, Fold, Ground, Handler, Held, Menu, Opens, Place, Pointer,
    Slip, TabRow,
};
use crate::parts::Typed as _;
use crate::parts::{Lead, Private};
use crate::sign::Sign;
use crate::tokens::{motion, radius, size, space, text, ActiveLook};
pub use ends::Ghost;
use ends::SpaceName;

#[derive(IntoElement)]
pub struct Sidebar {
    model: SidebarModel,
    offset: gpui::Pixels,
    next: Option<SidebarModel>,
    fade: bool,
    actions: SidebarActions,
    editor: Option<AnyElement>,
    space_editor: Option<AnyElement>,
    space_menu: Option<Menu>,
    space_mark: Option<(Sign, u8)>,
    doing: Vec<AnyElement>,
    over_apps: Option<AnyElement>,
    offers: Vec<AnyElement>,
    offered: Vec<AnyElement>,
    list: ScrollHandle,
    focus: Option<FocusHandle>,
    inset: gpui::Pixels,
}

impl Sidebar {
    pub fn new(model: SidebarModel, actions: SidebarActions) -> Self {
        Self {
            model,
            offset: gpui::px(0.),
            next: None,
            fade: false,
            actions,
            editor: None,
            space_editor: None,
            space_menu: None,
            space_mark: None,
            doing: Vec::new(),
            over_apps: None,
            offers: Vec::new(),
            offered: Vec::new(),
            list: ScrollHandle::default(),
            focus: None,
            inset: gpui::px(0.),
        }
    }
    /// The room the window's buttons take from its first line.
    pub fn inset(mut self, inset: gpui::Pixels) -> Self {
        self.inset = inset;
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
    /// Who is at work and what waits, in any space.
    pub fn doing(mut self, doing: Vec<AnyElement>) -> Self {
        self.doing = doing;
        self
    }
    /// What stands between the tree and the apps, like a download under way.
    pub fn over_apps(mut self, line: Option<AnyElement>) -> Self {
        self.over_apps = line;
        self
    }
    /// What could stand in the list, after what does.
    pub fn offers(mut self, offers: Vec<AnyElement>) -> Self {
        self.offers = offers;
        self
    }
    /// Tiles for places that could be pinned, after those that are.
    pub fn offered(mut self, offered: Vec<AnyElement>) -> Self {
        self.offered = offered;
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

    fn tiles(&mut self, cx: &App) -> Option<AnyElement> {
        let offered = std::mem::take(&mut self.offered);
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
        if self.model.apps.is_empty() && offered.is_empty() {
            return None;
        }
        let gap = space::s6();
        let side = space::s8();
        let room = self.model.width.unwrap_or(size::card()) - side * 2.;
        // Buttons of one size, in columns, so a few don't grow into bars.
        let n = self.model.apps.len();
        let columns = match n + offered.len() {
            0..=4 => 4,
            5 => 5,
            6..=8 => 4,
            _ => 5,
        };
        let wide = (room - gap * (columns - 1) as f32) / columns as f32;
        let tile = |(i, app): (usize, &SidebarApp), wide| {
            let tile = AppTile::new(("app", i), app.icon.clone())
                .name(
                    app.shortcut
                        .as_ref()
                        .map_or_else(|| app.name.clone(), |k| format!("{}  {k}", app.name).into()),
                )
                .pinned()
                .width(wide)
                .open(app.selected)
                .running(app.open && !app.sound)
                .news(app.news);
            let tile = match self.actions.on_app.clone() {
                Some(press) => tile.on_press(move |window, cx| press(i, window, cx)),
                None => tile,
            };
            let id = app.key;
            let moving = self.actions.moving == Some(Carry::App(id));
            div()
                .id(("app-target", i))
                .when_some(self.actions.on_app_hover.clone(), |el, hover| {
                    el.on_hover(move |over, w, cx| hover((id, *over), w, cx))
                })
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
                .when_some(self.actions.on_app_close.clone(), |el, close| {
                    el.on_aux_click(move |e, w, cx| {
                        if e.is_middle_click() {
                            cx.stop_propagation();
                            close(id, w, cx)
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
        let apps = self.model.apps.iter().enumerate();
        let mut tiles: Vec<AnyElement> =
            apps.map(|app| tile(app, wide).into_any_element()).collect();
        let offered = offered.into_iter();
        tiles.extend(offered.map(|el| div().w(wide).child(el).into_any_element()));
        let mut lines: Vec<Div> = Vec::new();
        for (i, tile) in tiles.into_iter().enumerate() {
            if i % columns == 0 {
                lines.push(div().flex().flex_none().gap(gap));
            }
            if let Some(line) = lines.pop() {
                lines.push(line.child(tile));
            }
        }
        Some(
            div()
                .id("sidebar-apps")
                .role(Role::Toolbar)
                .aria_label("Apps")
                // Keep the shadows inside the scroll mask on all four sides.
                .m(-side)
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

    /// What came in the places over the list, one line for each.
    fn told(&self, cx: &App) -> Vec<AnyElement> {
        let look = cx.look();
        let told = self.model.told.iter().enumerate();
        told.map(|(n, told)| {
            let (app, press) = (told.app, self.actions.on_app.clone());
            div()
                .id(("told", n))
                .role(Role::Button)
                .aria_label(told.words.clone())
                .flex()
                .items_center()
                .gap(space::s8())
                .h(size::row() - space::s4())
                .px(space::s8())
                .rounded(radius::groove())
                .hover(|el| el.bg(look.fill.quiet))
                .child(told.lead.clone().draw(look.ink.secondary, &look))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .one_line()
                        .step(text::small())
                        .text_color(look.ink.secondary)
                        .child(told.words.clone()),
                )
                .children(told.when.clone().map(|when| {
                    div()
                        .flex_none()
                        .step(text::caption())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(when)
                }))
                .when_some(press, |el, press| {
                    el.on_click(move |_, window, cx| press(app, window, cx))
                })
                .into_any_element()
        })
        .collect()
    }

    fn space(&mut self) -> AnyElement {
        let name = SpaceName {
            mark: self.space_mark,
            name: self.model.space.clone(),
            open: false,
            press: None,
        };
        let menu = self.space_menu.take().filter(|_| !self.model.private);
        let name = match (self.space_editor.take(), menu) {
            _ if self.model.private => div()
                .pl(space::s8())
                .child(Private::new())
                .into_any_element(),
            (Some(editor), _) => div()
                .flex_1()
                .pl(space::s8())
                .child(editor)
                .into_any_element(),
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
        let mut add = Button::icon("new-workspace", Sign::Add, "New workspace");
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
            .h(size::field_bar())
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
        let told = siblings
            .iter()
            .map(|r| (r.name.as_ref(), r.kind, r.address.as_ref()));
        let names = names(told);
        let mut out = Vec::new();
        let mut skipped = 0f32;
        let here = siblings.iter().position(SidebarRow::leads);
        let last = siblings.len().saturating_sub(1);
        let spacer = |rows: f32| div().flex_none().h(size::row() * rows).into_any_element();
        for (i, (row, spoken)) in siblings.iter().zip(names).enumerate() {
            if let RowKey::Workspace(_) = row.key {
                walk.workspace = walk.workspaces;
                walk.workspaces += 1;
            }
            // The stem goes on below for the next of them, lit as far as the
            // way to where you are.
            let goes_on = (i < last).then(|| here.is_some_and(|here| here > i));
            let twig = (depth > 0).then(|| Twig {
                passes: walk.stems.clone(),
                above: here.is_some_and(|here| here >= i),
                branch: here == Some(i),
                below: goes_on,
            });
            let key = row.key;
            let at = walk.at;
            walk.at += row.high();
            let visible = walk.shows(at);
            if !visible {
                skipped += row.high();
                if row.inside.is_empty() {
                    continue;
                }
            }
            if skipped > 0. {
                out.push(spacer(skipped));
                skipped = 0.;
            }
            if visible {
                out.push(self.line(row, spoken, twig, at, walk, cx));
            }
            if row.inside.is_empty() {
                continue;
            }
            let open = row.is_open(self.model.current);
            let from = walk.at;
            if depth > 0 {
                walk.stems.push(goes_on);
            }
            let mut rows = self.rows(&row.inside, depth + 1, walk, cx);
            if depth > 0 {
                walk.stems.pop();
            }
            let count = walk.at - from;
            if !open {
                walk.at = from;
            }
            let current = self.model.current;
            let mut height = size::row() * count;
            if depth == 0 {
                // More air to the next workspace than between its own things.
                let air = space::s8();
                height += air;
                rows.push(div().flex_none().h(air).into_any_element());
            }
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
        if skipped > 0. {
            out.push(spacer(skipped));
        }
        out
    }

    /// Over a part of the list, as high as a row of it.
    fn head(&self, row: &SidebarRow, cx: &App) -> AnyElement {
        div()
            .id(row.key.element(b"head"))
            .role(Role::Heading)
            .aria_label(row.name.clone())
            .flex()
            .flex_none()
            .items_end()
            .h(size::row())
            .px(space::s8())
            .pb(space::s4())
            .step(text::small())
            .text_color(cx.look().ink.tertiary)
            .child(row.name.clone())
            .into_any_element()
    }

    fn line(
        &mut self,
        row: &SidebarRow,
        spoken: SharedString,
        twig: Option<Twig>,
        at: f32,
        walk: &Walk,
        cx: &App,
    ) -> AnyElement {
        let key = row.key;
        if let RowKey::Head(_) = key {
            return self.head(row, cx);
        }
        let depth = twig.as_ref().map_or(0, Twig::depth);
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
            (Lead::Run(run) | Lead::By(run, _), _, _) => format!("{spoken}, {}", run.word()).into(),
            (_, Some(run), _) => format!("{spoken}, {}", run.word()).into(),
            (_, _, Some(end)) => format!("{spoken}, {end}").into(),
            _ => spoken,
        };
        let spoken = row
            .indicators
            .0
            .iter()
            .fold(spoken, |s, (_, _, name)| format!("{s}, {name}").into());
        let mut el = TabRow::new(key.element(b"row_"), row.name.clone())
            .spoken(spoken)
            .lead(row.lead.clone())
            .chosen(row.selected || (row.chosen && !walk.selection))
            .when(!row.selected, |el| el.place(&walk.place, key.number()))
            .hangs(twig)
            .in_list()
            .held(held);
        el.indicators = row.indicators.clone();
        el = el.about(row.about.clone()).cover(row.cover.clone());
        if row.arrow != Some(true) {
            el = el.marks(row.marks.clone());
        }
        if let Some(end) = row.end.clone() {
            el = el.end(end);
        }
        if !renaming && !row.beside.is_empty() {
            let mate = |row: &SidebarRow| {
                let (key, press) = (row.key, self.actions.on_row.clone());
                Mate {
                    id: key.element(b"mate"),
                    lead: row.lead.clone(),
                    indicators: row.indicators.clone(),
                    name: row.name.clone(),
                    front: row.chosen,
                    press: press.map(|press| -> Handler {
                        Rc::new(move |window, cx| press((key, 1), window, cx))
                    }),
                }
            };
            el = el.mates(row.beside.iter().map(mate).collect());
        }
        if let Some(run) = row.run {
            el = el.run(match &row.asks {
                Some(who) => Lead::By(run, who.clone()),
                None => Lead::Run(run),
            });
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
        if !renaming
            && self.actions.moving.is_none()
            && matches!(
                key,
                RowKey::Workspace(_)
                    | RowKey::Day(_)
                    | RowKey::Subject(_)
                    | RowKey::Item(OutlineKey::Record(_))
            )
        {
            if let Some(menu) = self.actions.on_menu.clone() {
                el = el.action(
                    Button::icon(key.element(b"menu"), Sign::More, "Row menu")
                        .size(ButtonSize::Small)
                        .on_open(move |at, w, cx| menu((key, at), w, cx)),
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
            // The middle button closes a page where it lies, as on a tab.
            .when_some(
                self.actions
                    .on_close
                    .clone()
                    .filter(|_| row.moves && row.kind == "page"),
                |el, close| {
                    el.on_aux_click(move |event, window, cx| {
                        if event.is_middle_click() {
                            cx.stop_propagation();
                            close(key, window, cx)
                        }
                    })
                },
            )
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
            RowKey::Subject(id) => Some((Carry::Subject(id), Target::Behind(id))),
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
                && (matches!(target, Target::After(_) | Target::Behind(_))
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
            let left = TabRow::inset(depth) + size::icon_m() + space::s8();
            let gap = div().relative().flex_none().h(size::row()).child(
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
                        el.h(space::s8() + (size::row() - space::s8()) * (1. - (1. - t).powi(3)))
                    },
                ))
            }
        });
        let other = self
            .model
            .current
            .is_none_or(|id| RowKey::Workspace(id) != key && RowKey::Day(id) != key);
        if self.actions.moving.is_some() {
            return wrapped.into_any_element();
        }
        let near = match key {
            RowKey::Item(OutlineKey::Record(id)) if row.kind == "page" => {
                Some(id).zip(self.actions.page_peek.clone())
            }
            RowKey::Subject(id) => Some(id).zip(self.actions.subject_peek.clone()),
            _ => None,
        };
        if self.model.renaming.is_none()
            && let Some((id, peek)) = near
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
            (RowKey::Workspace(id) | RowKey::Day(id), Some(peek))
                if other && self.model.renaming.is_none() =>
            {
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
}

/// Where the drawing of the list has come to, and what of it is in sight.
struct Walk {
    workspace: usize,
    workspaces: usize,
    selection: bool,
    place: Place,
    /// The stems of the rows it is in, and whether each goes on below.
    stems: Vec<Option<bool>>,
    /// The row it is at.
    at: f32,
    count: f32,
    /// How far the list is scrolled, and how much of it shows.
    offset: f32,
    high: f32,
}

impl Walk {
    /// Rows drawn past each end, so a fast scroll never shows a gap.
    const SPARE: f32 = 8.;

    /// In rows from the top of what shows.
    fn top(&self, at: f32) -> f32 {
        at - self.offset
    }

    fn shows(&self, at: f32) -> bool {
        // Before the first frame nobody knows how tall it is.
        if self.high <= 0. {
            return at < FIRST_ROWS;
        }
        let top = self.top(at);
        top > -1. - Self::SPARE && top < self.high + Self::SPARE
    }

    /// How much of a row is seen near an edge the list goes on past, so it
    /// reads as going on and not as cut.
    fn fade(&self, at: f32) -> f32 {
        const OVER: f32 = 1.5;
        let count = self.count;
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
const FIRST_ROWS: f32 = 80.;

impl Sidebar {
    fn tree(&mut self, place: &Place, margin: bool, cx: &App) -> AnyElement {
        let offers = std::mem::take(&mut self.offers);
        let side = space::s8();
        let rows = std::mem::take(&mut self.model.rows);
        let current = self.model.current;
        let mut selected = false;
        for row in &rows {
            row.walk(current, &mut |row| selected |= row.selected);
        }
        let mut walk = Walk {
            workspace: 0,
            workspaces: 0,
            selection: selected,
            place: place.clone(),
            stems: Vec::new(),
            at: 0.,
            count: rows.iter().map(|row| row.whole(current)).sum(),
            offset: -self.list.offset().y / size::row(),
            high: self.list.bounds().size.height / size::row(),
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
            .when(!offers.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_grow(1.)
                        .flex_shrink_0()
                        .gap(space::s6())
                        .pt(space::s8())
                        .children(offers),
                )
            })
            .into_any_element()
    }
}

impl RenderOnce for Sidebar {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let place = Place::default();
        let tiles = self.tiles(cx);
        let space = self.space();
        let margin = self.over_apps.is_none();
        // While sliding, the sheet cannot accept a press, drop or hover.
        let actions = (self.offset != gpui::px(0.)).then(|| std::mem::take(&mut self.actions));
        let list = self.tree(&place, margin, cx);
        if let Some(actions) = actions {
            self.actions = actions;
        }
        let width = self.model.width.unwrap_or(size::card());
        let (offset, fade) = (self.offset, self.fade);
        let part = (offset.abs() / width).min(1.);
        // The ring around a row and its slip reach past the list's sides.
        let side = space::s8();
        let sheet = |x, wide, opacity: f32| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(x)
                .w(wide)
                .px(side)
                .flex()
                .flex_col()
                .opacity(opacity)
        };
        let still = gpui::px(0.);
        let first = width - self.inset;
        let here = |wide| {
            sheet(
                if fade { still } else { offset },
                wide,
                if fade { 1. - part } else { 1. },
            )
        };
        let next = self.next.take().map(|model| {
            let mut other = Sidebar::new(model, SidebarActions::default());
            let name = other.space();
            let list = other.tree(&Place::default(), margin, cx);
            let x = if fade {
                still
            } else if offset < still {
                offset + width
            } else {
                offset - width
            };
            let there = |wide| sheet(x, wide, if fade { part } else { 1. });
            (there(first).child(name), there(width).child(list))
        });
        let (next_name, next_list) = match next {
            Some((name, list)) => (Some(name), Some(list.id("adjacent-space"))),
            None => (None, None),
        };
        // Who is at work is the same in every space, so it stays while they
        // slide.
        let doing = std::mem::take(&mut self.doing);
        let busy = !doing.is_empty();
        let last = self.model.apps_last;
        let mut told = self.told(cx);
        if last && !told.is_empty() {
            told.push(div().h(space::s4()).into_any_element());
        }
        // What they tell stands between them and the list, so at the foot it
        // takes room from the list and moves nothing in it.
        let (over, under) = match (last, tiles) {
            (true, tiles) => (None, tiles.map(|tiles| told.into_iter().chain([tiles]))),
            (false, tiles) => (tiles.map(|tiles| std::iter::once(tiles).chain(told)), None),
        };
        let part = || div().flex().flex_col().flex_none();
        let over = over.map(|over| part().pb(space::s8()).children(over));
        let under = under.map(|under| part().pt(space::s4()).children(under));
        div()
            .id("sidebar")
            .role(Role::Navigation)
            .aria_label("Home")
            .key_context("Sidebar")
            .when_some(self.focus, |el, focus| el.track_focus(&focus))
            .when_some(self.actions.on_key, |el, hear| {
                el.on_key_down(move |event, window, cx| hear(event, window, cx))
            })
            .flex()
            .flex_col()
            .size_full()
            .px(side)
            .pb(side)
            .relative()
            .child(Slip::new("places", &place, radius::groove()).ground(Ground::Sidebar))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h(size::field_bar())
                    .mb(side)
                    .ml(self.inset - side)
                    .mr(-side)
                    .overflow_hidden()
                    .child(here(first).child(space))
                    .children(next_name),
            )
            .children(over)
            .children(doing)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(size::row() * 2.)
                    .when(busy, |el| el.mt(space::s12()))
                    .mx(-side)
                    .overflow_hidden()
                    .child(here(width).child(list))
                    .children(next_list),
            )
            .children(
                self.over_apps
                    .map(|line| div().flex_none().py(space::s8()).child(line)),
            )
            .children(under)
    }
}
