//! The right edge belongs to one tool at a time. Pin bits are profile preferences.
use super::{
    places::{Panel, SettingsGroup},
    Chrome, Place, Shell,
};
use gpui::{
    div, px, Anchor, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels,
    Role, StatefulInteractiveElement, Styled, Window,
};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_host::contract::SettingChange;
use zephium_ui::{
    parts::{Body, Button, ButtonKind, ButtonSize, Menu, MenuItem, Typed as _},
    sign::Sign,
    tokens::{line, size, space, text, ActiveLook as _},
};

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Place(Panel),
    Closed,
    Extensions,
}

use Tool::Place as Show;
// Append only. The index is the stored bit number.
const TOOLS: [(Tool, Sign, &str); 8] = [
    (Show(Panel::Tasks), Sign::Task, "Tasks"),
    (Show(Panel::Time), Sign::Clock, "Time and focus"),
    (Show(Panel::Notes), Sign::Note, "Notes"),
    (Show(Panel::Bookmarks), Sign::Bookmark, "Bookmarks"),
    (Show(Panel::History), Sign::Clock, "History"),
    (Tool::Closed, Sign::Reload, "Recently closed"),
    (Show(Panel::Downloads), Sign::Download, "Downloads"),
    (Tool::Extensions, Sign::Canvas, "Extensions"),
];

impl Shell {
    fn pins(&self) -> u16 {
        if self.store.link.private {
            return 1 << 6;
        }
        match self.store.state.settings.value.values.get(&P::Toolbar) {
            Some(V::Number(n)) => *n,
            _ => 7,
        }
    }

    fn open_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        match tool {
            Show(panel) => self.show_panel(Some(panel), cx),
            Tool::Extensions => self.show_settings(SettingsGroup::Extensions, cx),
            Tool::Closed => {}
        }
    }

    fn recently_closed(&self, cx: &Context<Self>) -> Menu {
        let mut rows: Vec<_> = self
            .store
            .state
            .canvas
            .closed
            .iter()
            .enumerate()
            .map(|(i, (id, rev, name))| {
                let key = (*id, *rev);
                MenuItem::new(("closed-page", i), name.clone())
                    .sign(Sign::Page)
                    .on_press(self.on_shell(cx, move |s, w, cx| s.reopen(Some(key), w, cx)))
            })
            .collect();
        if rows.is_empty() {
            rows.push(MenuItem::new("no-closed", "No recently closed pages").disabled(true));
        }
        Menu::new("closed-pages", size::find()).group(rows)
    }

    pub(super) fn right_width(&self) -> Pixels {
        if self.panel_beside() || (self.places.open.is_none() && self.front.talk.is_some()) {
            Self::task_width().min((px(self.size.0) - size::find()).max(size::menu_wide()))
        } else {
            size::control_l() + space::s8() * 2.
        }
    }

    pub(super) fn render_right(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let width = self.right_width();
        let cap = if self.chrome == Chrome::Windows {
            super::head::bar()
        } else {
            size::rim()
        };
        let base = div()
            .absolute()
            .top(cap)
            .right_0()
            .bottom(size::rim())
            .w(width)
            .occlude();
        let talk = self.places.open.is_none() && self.front.talk.is_some();
        if self.panel_beside() || talk {
            let bar = size::field_bar();
            let high = (px(self.size.1) - cap - size::rim() - bar).max(px(0.));
            let (title, content) = if talk {
                ("Ask", self.render_talk(gpui::size(width, high), cx))
            } else {
                let title = match self.places.open {
                    Some(Panel::Needs) => "Notifications",
                    Some(Panel::Agent) => "Workspace agent",
                    Some(Panel::Brief) => "Coding task",
                    _ => "Workspace",
                };
                (title, self.render_panel(width.into(), high.into(), w, cx))
            };
            return base
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(bar)
                        .flex_none()
                        .px(space::s12())
                        .gap(space::s8())
                        .child(
                            Button::icon("close-tool", Sign::Close, "Close panel").on_press(
                                self.on_shell(cx, move |s, w, cx| {
                                    if talk {
                                        s.toggle_talk(w, cx)
                                    } else {
                                        s.show_panel(None, cx);
                                        if s.places.open.is_none() {
                                            s.return_focus(w, cx)
                                        }
                                    }
                                }),
                            ),
                        )
                        .child(
                            div()
                                .step(text::navigation())
                                .text_color(look.ink.primary)
                                .child(title),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .children(content.map(|v| v.0)),
                )
                .into_any_element();
        }
        let workspace = self.place == Place::Canvas && self.places.open.is_none();
        let mut rail = base
            .id("toolbar")
            .role(Role::Navigation)
            .aria_label("Workspace tools")
            .flex()
            .flex_col()
            .items_center()
            .py(space::s4())
            .gap(space::s8())
            .child(
                Button::icon("workspace", Sign::Canvas, "Workspace")
                    .size(ButtonSize::Large)
                    .kind(if workspace {
                        ButtonKind::Main
                    } else {
                        ButtonKind::Bare
                    })
                    .on(workspace)
                    .on_press(self.on_shell(cx, |s, w, cx| {
                        s.show_panel(None, cx);
                        if s.places.open.is_none() {
                            s.field.close(w, cx);
                            s.go_back(w, cx);
                            s.focus_canvas(w, cx);
                        }
                    })),
            )
            .child(div().w(size::control_s()).h(line::edge()).bg(look.guide));
        let pins = self.pins();
        let mut tools = div()
            .id("pinned-tools")
            .w_full()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(space::s6())
            .overflow_y_scroll();
        let mut rows = Vec::new();
        let mut choices = Vec::new();
        for (i, (tool, sign, name)) in TOOLS.into_iter().enumerate() {
            let pinned = pins & (1 << i) != 0;
            if self.store.link.private && !pinned {
                continue;
            }
            let item = MenuItem::new(("tool", i), name).sign(sign);
            let button = Button::icon(("pinned", i), sign, name).size(ButtonSize::Large);
            let item = if tool == Tool::Closed {
                if pinned {
                    tools = tools.child(
                        self.opens(
                            "closed-open",
                            move |open, press| button.on(open).on_press(move |w, cx| press(w, cx)),
                            Body::Menu(self.recently_closed(cx)),
                        )
                        .anchor(Anchor::TopRight),
                    );
                }
                item.opens(self.recently_closed(cx))
            } else {
                let open = self.on_shell(cx, move |s, _, cx| s.open_tool(tool, cx));
                if pinned {
                    tools = tools.child(
                        button
                            .on(tool == Tool::Extensions
                                && self.places.open == Some(Panel::Settings)
                                || self.places.open.is_some_and(|p| tool == Show(p)))
                            .on_press(open),
                    );
                }
                item.on_press(self.on_shell(cx, move |s, _, cx| s.open_tool(tool, cx)))
            };
            if !pinned {
                rows.push(item);
            }
            let label = if pinned { "Unpin" } else { "Pin" };
            choices.push(
                MenuItem::new(("pin", i), format!("{label} {name}"))
                    .sign(sign)
                    .on_press(self.on_shell(cx, move |s, _, _| {
                        s.enqueue(crate::model::Ask::Set(SettingChange::Set(
                            P::Toolbar,
                            V::Number(s.pins() ^ (1 << i)),
                        )));
                    })),
            );
        }
        if !self.store.link.private {
            let menu = Menu::new("more-tools", size::menu_wide() + space::s32())
                .group(rows)
                .group(vec![
                    MenuItem::new("tool-settings", "Settings")
                        .sign(Sign::Settings)
                        .on_press(
                            self.on_shell(cx, |s, _, cx| s.show_panel(Some(Panel::Settings), cx)),
                        ),
                    MenuItem::new("manage-tools", "Customize toolbar")
                        .sign(Sign::Pushpin)
                        .opens(
                            Menu::new("tool-pins", size::menu_wide() + space::s32()).group(choices),
                        ),
                ]);
            tools = tools.child(
                self.opens(
                    "more-open",
                    |open, press| {
                        Button::icon("more-tools-button", Sign::More, "More tools")
                            .size(ButtonSize::Large)
                            .on(open)
                            .on_press(move |w, cx| press(w, cx))
                    },
                    Body::Menu(menu),
                )
                .anchor(Anchor::TopRight),
            );
        }
        rail = rail.child(tools);
        if !self.store.link.private {
            rail = rail.child(
                Button::icon("lead-agent", Sign::Agent, "Ask Zephium")
                    .size(ButtonSize::Large)
                    .kind(ButtonKind::Usual)
                    .on_press(self.on_shell(cx, |s, _, cx| s.show_panel(Some(Panel::Agent), cx))),
            );
        }
        rail.into_any_element()
    }
}
