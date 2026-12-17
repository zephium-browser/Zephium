//! The sidebar: apps, the space, its workspaces and what is in this one.

use std::collections::HashSet;

use gpui::prelude::FluentBuilder as _;
use gpui::Anchor;
use gpui::{
    canvas, div, point, px, quad, size, AnyElement, App, AppContext as _, Context, Div, Entity,
    InteractiveElement, Interactivity, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    Pixels, Render, RenderOnce, SharedString, Stateful, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, WindowControlArea,
};
use gpui_base::Selectable;
use gpui_component::hover_card::HoverCard;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use zephium_ui::button::{Button, ButtonSize};
use zephium_ui::look::{radius, space, text, Elevation, Look};
use zephium_ui::overlay::Tooltip;
use zephium_ui::sidebar::{Mark, SideRow, TILE};
use zephium_ui::style::TextStyled;
use zephium_ui::{Glyph, Icon, IconName};

use zephium_ui::activity::{AgentState, StateDot};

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
}

impl SideState {
    pub fn new() -> Self {
        Self {
            renaming: None,
            folded: HashSet::new(),
            pinned: None,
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
            .px(space::S4)
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(radius::SM)
            .bg(p.raised)
            .shadow(self.1.depth(Elevation::Float))
            .text_step(text::SMALL)
            .medium()
            .text_color(p.ink)
            .child(self.0.clone())
    }
}

/// A plain element that can carry a dropdown menu.
#[derive(IntoElement)]
struct Trigger {
    el: Stateful<Div>,
    selected: bool,
}

impl RenderOnce for Trigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.el
    }
}
impl Styled for Trigger {
    fn style(&mut self) -> &mut StyleRefinement {
        self.el.style()
    }
}
impl InteractiveElement for Trigger {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.el.interactivity()
    }
}
impl Selectable for Trigger {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    fn is_selected(&self) -> bool {
        self.selected
    }
}
impl DropdownMenu for Trigger {}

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
                        .text_size(text::SMALL.size),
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
            .size(ButtonSize::Small)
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
            .px(space::S4)
            .map(|el| drag_area(el, self.chrome))
            .child(
                div()
                    .id("hide-tip")
                    .tooltip(Tooltip::view("Hide sidebar", Some(keys("\\"))))
                    .child(hide),
            );

        // 1. Apps: the site's own icon on a small tile.
        let apps = div()
            .flex_none()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .px(px(EDGE))
            .pt(space::S2)
            .pb(space::S5)
            .children(self.snap.apps.iter().map(|a| {
                let site = crate::media::site(&a.url);
                let icon = self.board.borrow().site_icon(site.as_deref().unwrap_or(""));
                let glyph = icon
                    .map(Glyph::Image)
                    .unwrap_or_else(|| Glyph::letter(&a.title));
                let id = a.id;
                app_tile(id, a.title.clone().into(), glyph, &look)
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
            let row = SideRow::new(("ws", id), title.clone())
                .glyph(glyph)
                .mark(mark)
                .editor(self.editor(Renaming::Workspace(id), cx))
                .build(&look)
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
            let menu_shell = shell.clone();
            let day = w.day.is_some();
            let row = row.context_menu(move |menu, _, _| {
                let (a, b) = (menu_shell.clone(), menu_shell.clone());
                let menu = menu.item(PopupMenuItem::new("Open").on_click(move |_, window, cx| {
                    let _ = a.update(cx, |this, cx| this.switch_workspace(id, window, cx));
                }));
                if day {
                    menu
                } else {
                    menu.item(PopupMenuItem::new("Rename").on_click(move |_, window, cx| {
                        let _ = b.update(cx, |this, cx| this.rename_workspace(id, window, cx));
                    }))
                }
            });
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
                .text_color(p.ink_faint)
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
            .pb(space::S5)
            .children(list);

        // 3. The outline of the open workspace, in the canvas's order.
        let outline_title: SharedString = active
            .iter()
            .find(|w| Some(w.id) == current)
            .map(|w| w.title().to_owned())
            .unwrap_or_default()
            .into();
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
            .pt(space::S3)
            .pb(space::S5)
            .border_t_1()
            .border_color(p.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pr(space::S3)
                    .child(zephium_ui::sidebar::section_title(outline_title, &p).min_w_0())
                    .when(count > 0, |el| {
                        el.child(zephium_ui::sidebar::row_count(count, &p))
                    }),
            )
            .map(|el| {
                if rows.is_empty() {
                    el.child(
                        div()
                            .px(space::S4)
                            .pt(space::S1)
                            .text_step(text::SMALL)
                            .text_color(p.ink_faint)
                            .child("Nothing here yet. What you open lands on the canvas."),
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
            .pt(space::S3)
            .pb(space::S4)
            .border_t_1()
            .border_color(p.line)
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
                            .glyph(IconName::AiBrain)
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
        let shell = cx.entity().downgrade();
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
                .px(space::S4)
                .flex()
                .items_center()
                .child(editor)
                .into_any_element(),
            None => {
                let menu_spaces = spaces.clone();
                let shell = shell.clone();
                Trigger {
                    el: div()
                        .id("space")
                        .min_w_0()
                        .h(px(26.))
                        .px(space::S4)
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .rounded(radius::SM)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.hover))
                        .child(
                            div()
                                .text_step(text::UI)
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(p.ink)
                                .one_line()
                                .child(space_name),
                        )
                        .child(Icon::new(IconName::Unfold).size(px(12.)).color(p.ink_faint)),
                    selected: false,
                }
                .dropdown_menu(move |mut menu, _, _| {
                    for (id, name) in &menu_spaces {
                        let id = *id;
                        let shell = shell.clone();
                        menu = menu.item(
                            PopupMenuItem::new(name.clone())
                                .checked(id == current)
                                .on_click(move |_, window, cx| {
                                    let _ = shell
                                        .update(cx, |this, cx| this.select_space(id, window, cx));
                                }),
                        );
                    }
                    let (a, b) = (shell.clone(), shell.clone());
                    menu.separator()
                        .item(
                            PopupMenuItem::new("New space").on_click(move |_, window, cx| {
                                let _ = a.update(cx, |this, cx| this.create_space(window, cx));
                            }),
                        )
                        .item(
                            PopupMenuItem::new("Rename space").on_click(move |_, window, cx| {
                                let _ = b.update(cx, |this, cx| this.rename_space(window, cx));
                            }),
                        )
                })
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
                        .rounded(radius::FULL)
                        .text_step(text::MICRO)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .map(|el| {
                            if here {
                                el.bg(p.solid).text_color(p.on_solid)
                            } else {
                                el.bg(p.hover)
                                    .text_color(p.ink_soft)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.press).text_color(p.ink))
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
            .gap(space::S3)
            .pl(px(EDGE - 8.))
            .pr(px(EDGE - 2.))
            .pb(space::S2)
            .child(title)
            .children(marks)
            .into_any_element()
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
        let shell = cx.entity().downgrade();
        let reduce = look.reduce_motion;
        Trigger {
            el: div()
                .id("profile")
                .role(gpui::Role::Button)
                .aria_label(SharedString::from(format!("{name}. Profile")))
                .mt(space::S2)
                .h(px(36.))
                .pl(space::S3)
                .pr(space::S3)
                .flex()
                .items_center()
                .gap(space::S4)
                .rounded(radius::MD)
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover))
                .child(
                    div()
                        .flex_none()
                        .size(px(24.))
                        .rounded(radius::FULL)
                        .bg(p.accent.opacity(if look.is_dark() { 0.3 } else { 0.14 }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_step(text::MICRO)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(p.accent_ink)
                        .child(initials),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .one_line()
                        .text_step(text::UI)
                        .medium()
                        .text_color(p.ink)
                        .child(name),
                )
                .child(Icon::new(IconName::Unfold).size(px(12.)).color(p.ink_faint)),
            selected: false,
        }
        .dropdown_menu(move |menu, _, _| {
            let (a, b) = (shell.clone(), shell.clone());
            menu.item(
                PopupMenuItem::new("Reduce motion")
                    .checked(reduce)
                    .on_click(move |_, _, cx| {
                        zephium_ui::theme::set_reduce_motion(!reduce, cx);
                        let look = zephium_ui::look::ActiveLook::look(cx);
                        let _ = a.update(cx, |this, cx| this.set_look(look, cx));
                    }),
            )
            .separator()
            .item(
                PopupMenuItem::new("Hide sidebar").on_click(move |_, _, cx| {
                    let _ = b.update(cx, |this, cx| this.toggle_sidebar(cx));
                }),
            )
        })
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
                Now::Working(_) => AgentState::Working,
                Now::Stopped(_) => AgentState::Paused,
                Now::Failed { .. } => AgentState::Failed,
                Now::NotSetUp => AgentState::NeedsYou,
            };
            out.push(
                SideRow::new("run-row", run.view.asked.clone())
                    .glyph(IconName::Sparkles)
                    .mark(Mark::Here)
                    .build(&look)
                    .child(StateDot::new(state))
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
            let title = face.map(|f| f.title.clone()).unwrap_or_default();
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
                    RunState::Waiting | RunState::NeedsYou => AgentState::NeedsYou,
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
            .children(run.map(StateDot::new))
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
                .rounded(radius::XS + px(1.))
                .text_step(text::SMALL)
                .text_color(p.ink_faint)
                .hover(move |s| s.bg(p.press).text_color(p.ink_soft))
                .when(!open, |el| el.child(format!("+{rest}")))
                .child(
                    Icon::new(if open {
                        IconName::ArrowDown
                    } else {
                        IconName::ArrowRight
                    })
                    .size(px(12.))
                    .color(p.ink_faint),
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
                        .border_color(p.line_strong)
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
        .p(space::S3)
        .rounded(radius::LG)
        .bg(p.raised)
        .border_1()
        .border_color(if look.is_dark() {
            p.line_strong
        } else {
            p.line
        })
        .shadow(look.depth(Elevation::Float))
        .flex()
        .flex_col()
        .gap(space::S3)
        .child(
            div()
                .h(px(164.))
                .rounded(radius::MD)
                .bg(p.ground)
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
                .px(space::S2)
                .pb(space::S1)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_step(text::UI)
                        .medium()
                        .text_color(p.ink)
                        .one_line()
                        .child(peek.name.clone()),
                )
                .child(
                    div()
                        .text_step(text::SMALL)
                        .text_color(p.ink_faint)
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
            p.surface,
            px(0.5),
            p.line_strong,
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
                        color: p.ink_soft,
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
                p.surface,
                px(0.5),
                p.line_strong,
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
                p.line,
                px(0.),
                p.line,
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
                color: if i == 0 { p.ink } else { p.ink_soft },
                max: w - 62.,
            },
        );
    }
}

/// Distance from the sidebar's edge to the first mark in a row, in line
/// with the window's own buttons.
const EDGE: f32 = 14.;

/// A warm count of things waiting for the person.
fn badge(n: usize, look: &Look) -> gpui::Div {
    let p = look.palette;
    div()
        .flex_none()
        .h(px(18.))
        .min_w(px(18.))
        .px(px(5.))
        .rounded(px(9.))
        .bg(p.warning.opacity(if look.is_dark() { 0.24 } else { 0.14 }))
        .flex()
        .items_center()
        .justify_center()
        .text_step(text::MICRO)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(p.warning)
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

fn app_tile(id: u64, name: SharedString, glyph: Glyph, look: &Look) -> Stateful<Div> {
    let p = look.palette;
    let hover = if look.is_dark() {
        p.raised.blend(p.hover)
    } else {
        p.sunken
    };
    div()
        .id(("app", id))
        .role(gpui::Role::Button)
        .aria_label(name.clone())
        .tooltip(Tooltip::view(name, None))
        .size(TILE)
        .flex_none()
        .rounded(radius::MD)
        .bg(if look.is_dark() { p.raised } else { p.surface })
        .shadow(look.depth(Elevation::Rest))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(p.press))
        .child(glyph.render(px(16.), p.ink))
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
