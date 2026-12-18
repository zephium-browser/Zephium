//! The sidebar: apps, the space, its workspaces and what is in this one.

use std::collections::HashSet;

use gpui::prelude::FluentBuilder as _;
use gpui::Anchor;
use gpui::{
    canvas, div, point, px, quad, size, AnyElement, AppContext as _, Context, Div, Entity,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Render,
    SharedString, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    WindowControlArea,
};
use gpui_component::hover_card::HoverCard;
use gpui_component::input::{Input, InputEvent, InputState};
use zephium_ui::button::{Button, ButtonSize};
use zephium_ui::look::{radius, space, text, Elevation, Look};
use zephium_ui::overlay::Tooltip;
use zephium_ui::sidebar::{Mark, SideRow};
use zephium_ui::style::TextStyled;
use zephium_ui::{Glyph, Icon, IconName};

use zephium_ui::activity::{AgentState, StateMark};

use super::field::card_icon;
use super::{Chrome, Place, Shell, SIDEBAR};
use crate::model::{CardId, GroupId, Intent, Scope, WorkspaceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renaming {
    Workspace(WorkspaceId),
    Space,
}

pub struct SideState {
    pub renaming: Option<(Renaming, Entity<InputState>, gpui::Subscription)>,
    pub folded: HashSet<GroupId>,
    pub pinned: Option<WorkspaceId>,
    space_spot: super::menu::Spot,
    profile_spot: super::menu::Spot,
}

impl SideState {
    pub fn new() -> Self {
        Self {
            renaming: None,
            folded: HashSet::new(),
            pinned: None,
            space_spot: Default::default(),
            profile_spot: Default::default(),
        }
    }
}

#[derive(Clone)]
struct DragWorkspace {
    id: WorkspaceId,
    name: SharedString,
}

struct Ghost(SharedString, Look);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.1.palette;
        div()
            .px(space::S8)
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(radius::CONTROL)
            .bg(p.surface.overlay)
            .shadow(self.1.depth(Elevation::Popover))
            .text_step(text::CALLOUT)
            .medium()
            .text_color(p.text.primary)
            .child(self.0.clone())
    }
}

impl Shell {
    pub(super) fn rename_workspace(
        &mut self,
        w: WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ws) = self.snap.active.iter().find(|x| x.id == w) else {
            return;
        };
        if ws.day.is_some() {
            return;
        }
        let name = ws.name.clone();
        self.start_rename(Renaming::Workspace(w), name, window, cx);
    }

    pub(super) fn rename_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self
            .snap
            .spaces
            .iter()
            .find(|s| s.id == self.scope.space)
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
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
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
        let Some((what, input, _)) = self.side.renaming.take() else {
            return;
        };
        let name = input.read(cx).value().trim().to_string();
        if name.is_empty() {
            cx.notify();
            return;
        }
        match what {
            Renaming::Workspace(w) => {
                if Some(w) != self.workspace() {
                    self.switch_workspace(w, window, cx);
                }
                let _ = self.submit(Intent::RenameWorkspace(name), window, cx);
            }
            Renaming::Space => {
                if let Some(mut space) = self
                    .snap
                    .spaces
                    .iter()
                    .find(|s| s.id == self.scope.space)
                    .cloned()
                {
                    space.name = name;
                    let _ = self.submit(Intent::SaveSpace(space), window, cx);
                }
            }
        }
        cx.notify();
    }

    fn rename_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key == "escape" {
            self.side.renaming = None;
            cx.stop_propagation();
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
                        .h(px(20.))
                        .text_size(text::CALLOUT.size),
                )
                .into_any_element()
        })
    }

    pub(super) fn render_sidebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let shell = cx.entity().downgrade();
        let open_card = match self.place {
            Place::Open(id) | Place::Opening(id) => Some(id),
            _ => None,
        };
        let selected_card = open_card.or_else(|| {
            let sel = &self.canvas.read(cx).selection;
            (sel.ids.len() == 1)
                .then(|| sel.ids.iter().next().copied())
                .flatten()
        });

        // Top band: the window's own buttons sit at its left, hiding at its right.
        let hide = Button::icon("hide-sidebar", IconName::Sidebar, "Hide sidebar")
            .size(ButtonSize::Regular)
            .on_click({
                let shell = shell.clone();
                move |_, cx| {
                    let _ = shell.update(cx, |this, cx| this.toggle_sidebar(cx));
                }
            });
        let top = div()
            .id("sidebar-top")
            .h(px(38.))
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .px(space::S8)
            .map(|el| drag_area(el, self.chrome))
            .child(
                div()
                    .id("hide-tip")
                    .tooltip(Tooltip::view("Hide sidebar", Some(keys("\\"))))
                    .child(hide),
            );

        // 1. Apps: the site's own icon on a tile, four to a row.
        let tile_w = ((SIDEBAR - EDGE * 2. - APP_GAP * 3.) / 4.).floor();
        let apps = div()
            .flex_none()
            .flex()
            .flex_wrap()
            .gap(px(APP_GAP))
            .px(px(EDGE))
            .pt(space::S2)
            .pb(space::S16)
            .children(self.snap.apps.iter().map(|a| {
                let site = crate::media::site(&a.url);
                let icon = self.board.borrow().site_icon(site.as_deref().unwrap_or(""));
                let glyph = icon
                    .map(Glyph::Image)
                    .unwrap_or_else(|| Glyph::letter(&a.title));
                let id = a.id;
                app_tile(id, a.title.clone().into(), glyph, tile_w, &look)
                    .on_click(cx.listener(move |this, _, window, cx| this.open_app(id, window, cx)))
            }));

        // 2. The space and its workspaces, Today first.
        let space_row = self.space_row(cx);
        let current = self.workspace();
        let mut list: Vec<AnyElement> = Vec::new();
        let active = self.snap.active.clone();
        for (i, w) in active.iter().enumerate() {
            let here = Some(w.id) == current;
            let mark = match (here, selected_card.is_some()) {
                (true, false) => Mark::Selected,
                (true, true) => Mark::Here,
                _ => Mark::None,
            };
            let glyph = if w.day.is_some() {
                IconName::Today
            } else {
                IconName::Canvas
            };
            let title: SharedString = w.title().to_owned().into();
            let id = w.id;
            let date = w.day.as_deref().and_then(short_day);
            let row = SideRow::new(("ws", id), title.clone())
                .glyph(glyph)
                .mark(mark)
                .editor(self.editor(Renaming::Workspace(id), cx))
                .build(&look)
                .children(date.map(|d| {
                    div()
                        .flex_none()
                        .text_step(text::CALLOUT)
                        .text_color(p.text.tertiary)
                        .child(d)
                }))
                .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                    if e.click_count() >= 2 {
                        this.rename_workspace(id, window, cx);
                    } else {
                        this.switch_workspace(id, window, cx);
                    }
                }))
                .when(w.day.is_none(), |row| {
                    let drag = DragWorkspace {
                        id,
                        name: title.clone(),
                    };
                    row.on_drag(drag, move |d, _, _, cx| {
                        cx.new(|_| Ghost(d.name.clone(), look))
                    })
                })
                .drag_over::<DragWorkspace>(move |s, _, _, _| s.border_t_2().border_color(p.accent))
                .on_drop(cx.listener(move |this, d: &DragWorkspace, window, cx| {
                    if d.id != id {
                        let _ = this.submit(
                            Intent::Reorder {
                                workspace: d.id,
                                to: i,
                            },
                            window,
                            cx,
                        );
                    }
                }));
            let day = w.day.is_some();
            let row = row.on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    use super::menu::{Entry, Place as At};
                    let mut entries = vec![Entry::action("Open", move |this, window, cx| {
                        this.switch_workspace(id, window, cx)
                    })
                    .icon(IconName::Canvas)];
                    if !day {
                        entries.push(
                            Entry::action("Rename", move |this, window, cx| {
                                this.rename_workspace(id, window, cx)
                            })
                            .icon(IconName::Rename),
                        );
                    }
                    this.open_menu("Workspace", At::At(e.position), entries, window, cx);
                }),
            );
            let row = if self.side.pinned == Some(id) {
                let peek = self.peek(id);
                row.child(gpui::deferred(
                    gpui::anchored().snap_to_window().child(
                        div()
                            .ml(px(SIDEBAR - 12.))
                            .mt(px(-70.))
                            .child(quick_look(&peek, &look)),
                    ),
                ))
                .into_any_element()
            } else if here {
                row.into_any_element()
            } else {
                let peek = self.peek(id);
                HoverCard::new(("peek", id))
                    .anchor(Anchor::LeftCenter)
                    .open_delay(std::time::Duration::from_millis(500))
                    .appearance(false)
                    .trigger(row)
                    .trigger_style(StyleRefinement::default().w_full())
                    .content(move |_, _, _| quick_look(&peek, &look))
                    .into_any_element()
            };
            list.push(row);
        }
        list.push(
            SideRow::new("new-workspace", "New workspace")
                .glyph(IconName::Plus)
                .build(&look)
                .text_color(p.text.tertiary)
                .on_click(cx.listener(|this, _, window, cx| this.create_workspace(window, cx)))
                .into_any_element(),
        );
        let (_, vh) = self.size;
        let workspaces = div()
            .id("workspaces")
            .flex_none()
            .max_h(px((vh * 0.36).max(120.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(1.))
            .px(px(EDGE - 8.))
            .pb(space::S12)
            .children(list);

        // 3. The outline of the open workspace, in the canvas's order.
        let rows = self.outline(selected_card, cx);
        let count = self.snap.canvas.as_ref().map_or(0, |c| c.cards.len());
        let outline = div()
            .id("outline")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(1.))
            .px(px(EDGE - 8.))
            .pt(space::S12)
            .pb(space::S12)
            .border_t_1()
            .border_color(p.separator)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl(space::S8)
                    .pr(space::S6)
                    .pb(space::S4)
                    .child(section_label("On this canvas", &look))
                    .when(count > 0, |el| {
                        el.child(zephium_ui::sidebar::row_count(count, &p))
                    }),
            )
            .map(|el| {
                if rows.is_empty() {
                    el.child(
                        div()
                            .px(space::S8)
                            .pt(space::S2)
                            .text_step(text::CALLOUT)
                            .line_height(px(17.))
                            .text_color(p.text.tertiary)
                            .child("Empty. What you open lands here, in the order of the canvas."),
                    )
                } else {
                    el.children(rows)
                }
            });

        // 4. What needs you, tasks, the system and your profile.
        let waiting = self.waiting();
        let open = self.places.open;
        let panel_mark = |panel| {
            if open == Some(panel) {
                Mark::Selected
            } else {
                Mark::None
            }
        };
        let tasks_count = self.task_count();
        let bottom = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(1.))
            .px(px(EDGE - 8.))
            .pt(space::S6)
            .pb(space::S8)
            .border_t_1()
            .border_color(p.separator)
            .when(waiting > 0, |el| {
                el.child(
                    SideRow::new("needs-you", "Needs you")
                        .glyph(IconName::Bell)
                        .mark(Mark::Here)
                        .build(&look)
                        .child(badge(waiting, &look))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_panel(Some(super::places::Panel::Tasks), cx);
                        })),
                )
            })
            .child(
                SideRow::new("tasks", "Tasks")
                    .glyph(IconName::Task)
                    .mark(panel_mark(super::places::Panel::Tasks))
                    .build(&look)
                    .when(tasks_count > 0, |el| {
                        el.child(zephium_ui::sidebar::row_count(tasks_count, &p))
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_panel(Some(super::places::Panel::Tasks), cx);
                    })),
            )
            .child(
                div()
                    .id("system-tip")
                    .tooltip(Tooltip::view("What Zephium and your agents know", None))
                    .child(
                        SideRow::new("known", "System")
                            .glyph(IconName::Folder)
                            .mark(panel_mark(super::places::Panel::Knows))
                            .build(&look)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_panel(Some(super::places::Panel::Knows), cx);
                            })),
                    ),
            )
            .child(self.profile_row(cx));

        let inner = div()
            .w(px(SIDEBAR))
            .h_full()
            .flex()
            .flex_col()
            .child(top)
            .when(!self.snap.apps.is_empty(), |el| el.child(apps))
            .child(space_row)
            .child(workspaces)
            .child(outline)
            .child(bottom);
        let _ = window;
        div()
            .id("sidebar")
            .flex_none()
            .h_full()
            .w(px(SIDEBAR * self.sidebar.value()))
            .overflow_hidden()
            .bg(self.look.sidebar())
            .child(inner)
            .into_any_element()
    }

    /// The current space by name, and every space as a mark that switches to
    /// it in one click.
    fn space_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let space_name: SharedString = self
            .snap
            .spaces
            .iter()
            .find(|s| s.id == self.scope.space)
            .map(|s| s.name.clone())
            .unwrap_or_default()
            .into();
        let spaces: Vec<_> = self
            .snap
            .spaces
            .iter()
            .map(|s| (s.id, s.name.clone()))
            .collect();
        let current = self.scope.space;
        let title = match self.editor(Renaming::Space, cx) {
            Some(editor) => div()
                .flex_1()
                .h(px(26.))
                .px(space::S8)
                .flex()
                .items_center()
                .child(editor)
                .into_any_element(),
            None => {
                let spot = self.side.space_spot.clone();
                div()
                    .id("space")
                    .relative()
                    .min_w_0()
                    .h(px(26.))
                    .px(space::S8)
                    .flex()
                    .items_center()
                    .gap(space::S4)
                    .rounded(radius::CONTROL)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.control.fill))
                    .child(
                        div()
                            .text_step(text::CALLOUT)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.text.secondary)
                            .one_line()
                            .child(space_name),
                    )
                    .child(
                        Icon::new(IconName::Unfold)
                            .size(px(11.))
                            .color(p.text.tertiary),
                    )
                    .child(super::menu::spot(&spot))
                    .on_click(cx.listener(|this, _, window, cx| this.space_menu(window, cx)))
                    .into_any_element()
            }
        };
        let marks = (spaces.len() > 1).then(|| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(3.))
                .children(spaces.iter().take(6).map(|(id, name)| {
                    let id = *id;
                    let here = id == current;
                    let letter: SharedString = name
                        .chars()
                        .find(|c| c.is_alphanumeric())
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_else(|| "·".into())
                        .into();
                    div()
                        .id(("space-mark", id))
                        .role(gpui::Role::RadioButton)
                        .aria_label(SharedString::from(name.clone()))
                        .aria_selected(here)
                        .tooltip(Tooltip::view(SharedString::from(name.clone()), None))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(radius::CAPSULE)
                        .text_step(text::SUBHEAD)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .map(|el| {
                            if here {
                                el.bg(p.accent).text_color(p.text.on_accent)
                            } else {
                                el.bg(p.control.fill)
                                    .text_color(p.text.secondary)
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(p.control.pressed).text_color(p.text.primary)
                                    })
                            }
                        })
                        .child(letter)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if id != this.scope.space {
                                this.select_space(id, window, cx);
                            }
                        }))
                }))
        });
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(space::S6)
            .pl(px(EDGE - 8.))
            .pr(px(EDGE - 2.))
            .pb(space::S4)
            .child(title)
            .children(marks)
            .into_any_element()
    }

    /// Every space, to switch to in one click, and making or naming one.
    pub(super) fn space_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use super::menu::{Entry, Place as At};
        let current = self.scope.space;
        let mut entries = vec![Entry::Header("Spaces".into())];
        for space in &self.snap.spaces {
            let id = space.id;
            entries.push(
                Entry::action(space.name.clone(), move |this, window, cx| {
                    if id != this.scope.space {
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
        let at = match self.side.space_spot.get() {
            Some(b) => At::Below(b),
            None => At::At(window.mouse_position()),
        };
        self.open_menu("Spaces", at, entries, window, cx);
    }

    /// The person at the foot of the sidebar, with what belongs to them.
    fn profile_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let name: SharedString = person_name().into();
        let initials: SharedString = name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .flat_map(char::to_uppercase)
            .collect::<String>()
            .into();
        let spaces = self.snap.spaces.len();
        let workspaces = self.snap.active.iter().filter(|w| w.day.is_none()).count();
        let summary: SharedString = if workspaces == 0 {
            plural(spaces, "space", "spaces")
        } else {
            format!(
                "{} · {}",
                plural(spaces, "space", "spaces"),
                plural(workspaces, "workspace", "workspaces")
            )
        }
        .into();
        let spot = self.side.profile_spot.clone();
        div()
            .id("profile")
            .relative()
            .role(gpui::Role::Button)
            .aria_label(SharedString::from(format!("{name}. Profile")))
            .mt(space::S6)
            .h(px(44.))
            .pl(space::S6)
            .pr(space::S6)
            .flex()
            .items_center()
            .gap(space::S8)
            .rounded(radius::BUTTON + px(2.))
            .cursor_pointer()
            .hover(move |s| s.bg(p.control.fill))
            .child(
                div()
                    .flex_none()
                    .size(px(28.))
                    .rounded(radius::CAPSULE)
                    .bg(p.control.pressed)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_step(text::CALLOUT)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text.secondary)
                    .child(initials),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .one_line()
                            .text_step(text::BODY)
                            .medium()
                            .text_color(p.text.primary)
                            .child(name),
                    )
                    .child(
                        div()
                            .one_line()
                            .text_step(text::SUBHEAD)
                            .text_color(p.text.tertiary)
                            .child(summary),
                    ),
            )
            .child(
                Icon::new(IconName::More)
                    .size(px(15.))
                    .color(p.text.tertiary),
            )
            .child(super::menu::spot(&spot))
            .on_click(cx.listener(move |this, _, window, cx| {
                use super::menu::{Entry, Place as At};
                let reduce = this.look.reduce_motion;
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
                let at = match spot.get() {
                    Some(b) => At::Above(b),
                    None => At::At(window.mouse_position()),
                };
                this.open_menu("Profile", at, entries, window, cx);
            }))
            .into_any_element()
    }

    /// What is in the workspace you are in: the agent working here, the
    /// search, then single cards and groups in the canvas's order. A group
    /// is the card that started it with what it opened folded under it.
    fn outline(&self, selected: Option<CardId>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let look = self.look;
        let p = look.palette;
        if let Some(run) = &self.running {
            use super::answer::Now;
            let state = match &run.view.now {
                Now::Starting => AgentState::Starting,
                Now::Working(_) => AgentState::Working,
                Now::Stopping => AgentState::Stopping,
                Now::Stopped(_) => AgentState::Stopped,
                Now::Failed { .. } => AgentState::Failed,
                Now::NotSetUp => AgentState::Waiting,
                Now::Done(_) => AgentState::Done,
            };
            out.push(
                SideRow::new("run-row", run.view.asked.clone())
                    .glyph(IconName::Task)
                    .mark(Mark::Here)
                    .build(&look)
                    .child(StateMark::new(state))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.place != Place::Canvas {
                            this.go_back(window, cx);
                        }
                    }))
                    .into_any_element(),
            );
        }
        let Some(canvas) = &self.snap.canvas else {
            return out;
        };
        // A search is part of the workspace: it has its own row, first.
        if let Some((query, mode, n)) = self.search.read(cx).summary() {
            let label: SharedString = if mode == super::search::Mode::Everything {
                query
            } else {
                format!("{query} · {}", mode.name().to_lowercase()).into()
            };
            out.push(
                SideRow::new("search-row", label)
                    .glyph(IconName::Search)
                    .build(&look)
                    .child(zephium_ui::sidebar::row_count(n, &p))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.place != Place::Canvas {
                            this.go_back(window, cx);
                        }
                        this.show_search(cx);
                    }))
                    .into_any_element(),
            );
        }
        let board = self.board.borrow();
        let row_for = |id: CardId, cx: &mut Context<Self>| {
            let face = board.faces.get(&id);
            // A card without a face yet, like a search, goes by its own title.
            let title = face
                .map(|f| f.title.clone())
                .filter(|t| !t.is_empty())
                .or_else(|| canvas.card(id).map(|c| c.title.clone().into()))
                .unwrap_or_default();
            let kind = canvas.card(id).map(|c| c.kind);
            let glyph = match (face, kind) {
                (Some(f), Some(k)) => board
                    .icon(id, f.site.as_deref())
                    .map(Glyph::Image)
                    .unwrap_or_else(|| card_icon(k).into()),
                _ => IconName::Globe.into(),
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
            SideRow::new(
                ("card", id),
                if title.is_empty() {
                    "Untitled".into()
                } else {
                    title
                },
            )
            .glyph(glyph)
            .mark(if selected == Some(id) {
                Mark::Selected
            } else {
                Mark::None
            })
            .build(&look)
            .children(run.map(StateMark::new))
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                if e.click_count() >= 2 || this.place != Place::Canvas {
                    this.open_card(id, window, cx);
                } else {
                    this.go_to(id, cx);
                    this.focus_canvas(window, cx);
                }
            }))
        };
        for (g, cards) in canvas.outline() {
            let lead = cards
                .iter()
                .find(|c| c.id == g.id)
                .or(cards.first())
                .map(|c| c.id);
            let Some(lead) = lead else {
                continue;
            };
            if cards.len() == 1 {
                out.push(row_for(lead, cx).into_any_element());
                continue;
            }
            let open = !self.side.folded.contains(&g.id);
            let gid = g.id;
            let rest = cards.len() - 1;
            let fold = div()
                .id(("fold", gid))
                .role(gpui::Role::Button)
                .aria_label(if open { "Fold" } else { "Unfold" })
                .aria_expanded(open)
                .flex_none()
                .h(px(20.))
                .min_w(px(20.))
                .px(px(4.))
                .gap(px(3.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::SMALL + px(1.))
                .text_step(text::CALLOUT)
                .text_color(p.text.tertiary)
                .hover(move |s| s.bg(p.control.pressed).text_color(p.text.secondary))
                .when(!open, |el| el.child(format!("+{rest}")))
                .child(
                    Icon::new(if open {
                        IconName::ArrowDown
                    } else {
                        IconName::ArrowRight
                    })
                    .size(px(12.))
                    .color(p.text.tertiary),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if !this.side.folded.remove(&gid) {
                        this.side.folded.insert(gid);
                    }
                    cx.notify();
                }));
            out.push(row_for(lead, cx).child(fold).into_any_element());
            if open {
                // What the group opened hangs from a guide under its lead.
                out.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .ml(px(15.))
                        .pl(px(5.))
                        .border_l_1()
                        .border_color(p.control.border)
                        .children(
                            cards
                                .iter()
                                .filter(|c| c.id != lead)
                                .map(|c| row_for(c.id, cx)),
                        )
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// What a quick look at another workspace shows.
    pub(super) fn peek(&self, w: WorkspaceId) -> Peek {
        let snap = self.store.snapshot(Scope {
            space: self.scope.space,
            workspace: Some(w),
        });
        let board = self.board.borrow();
        let (name, cards) = match snap.ok().and_then(|s| s.canvas) {
            Some(c) => (
                c.workspace.title().to_owned(),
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

/// Distance from the sidebar's edge to the first mark in a row, in line
/// with the window's own buttons.
const EDGE: f32 = 14.;
const APP_GAP: f32 = 6.;

/// A quiet heading over a part of the sidebar.
pub(super) fn section_label(label: &'static str, look: &Look) -> gpui::Div {
    div()
        .text_step(text::SUBHEAD)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(look.palette.text.tertiary)
        .child(label)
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

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// A warm count of things waiting for the person.
pub(super) fn badge(n: usize, look: &Look) -> gpui::Div {
    let p = look.palette;
    div()
        .flex_none()
        .h(px(18.))
        .min_w(px(18.))
        .px(px(5.))
        .rounded(px(9.))
        .bg(p
            .status
            .warning
            .opacity(if look.is_dark() { 0.24 } else { 0.14 }))
        .flex()
        .items_center()
        .justify_center()
        .text_step(text::SUBHEAD)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(p.status.warning)
        .child(n.to_string())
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

fn app_tile(id: u64, name: SharedString, glyph: Glyph, w: f32, look: &Look) -> Stateful<Div> {
    let p = look.palette;
    let dark = look.is_dark();
    let (rest, hover) = if dark {
        (gpui::white().opacity(0.07), gpui::white().opacity(0.12))
    } else {
        (gpui::white().opacity(0.72), gpui::white())
    };
    div()
        .id(("app", id))
        .role(gpui::Role::Button)
        .aria_label(name.clone())
        .tooltip(Tooltip::view(name, None))
        .w(px(w))
        .h(px(36.))
        .flex_none()
        .rounded(px(10.))
        .bg(rest)
        .when(!dark, |el| {
            el.shadow(vec![
                gpui::BoxShadow {
                    color: p.shadow.opacity(0.06),
                    offset: point(px(0.), px(0.5)),
                    blur_radius: px(1.),
                    spread_radius: px(0.),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: p.shadow.opacity(0.04),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(3.),
                    spread_radius: px(0.),
                    inset: false,
                },
            ])
        })
        .when(dark, |el| el.border_1().border_color(p.separator))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(p.control.pressed))
        .child(glyph.render(px(18.), p.text.primary))
}

pub(super) fn keys(key: &str) -> SharedString {
    if cfg!(target_os = "macos") {
        format!("⌘{key}").into()
    } else {
        format!("Ctrl {key}").into()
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
