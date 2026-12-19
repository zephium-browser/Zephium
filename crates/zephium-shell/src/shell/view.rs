//! Drawing the shell: sidebar, content, top bar, field and switcher.

use gpui::prelude::FluentBuilder as _;
use gpui::StyledImage as _;
use gpui::{
    canvas, div, point, px, size, AnyElement, Context, ExternalPaths, FontWeight,
    InteractiveElement, IntoElement, ModifiersChangedEvent, MouseButton, ParentElement, Render,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, WindowControlArea,
};
use zephium_ui::button::{Button, ButtonSize};
use zephium_ui::look::{radius, space, text, Elevation};
use zephium_ui::overlay::Tooltip;
use zephium_ui::style::TextStyled;
use zephium_ui::{Glyph, IconName};

use super::actions::*;
use super::board::TOP;
use super::field::card_icon;
use super::side::{drag_area, keys};
use super::{Chrome, Command, Place, Shell, SIDEBAR};
use crate::model::CardKind;

/// Below this width the sidebar steps aside for the canvas.
const NARROW: f32 = 880.;

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut moving = false;
        let now = cx.background_executor().now();
        for spring in [&mut self.sidebar, &mut self.dock, &mut self.top] {
            moving |= spring.step(now);
        }
        if moving {
            window.request_animation_frame();
        }
        let look = self.look;
        let p = look.palette;
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        self.size = (vw, vh);
        // A narrow window gives the canvas the room; the sidebar comes back
        // when the window widens, unless the person moved it themselves.
        let narrow = vw < NARROW;
        if narrow != self.narrow {
            self.narrow = narrow;
            if narrow && self.sidebar.target() > 0.5 {
                self.sidebar.set(0., self.reduce());
                self.side_aside = true;
            } else if !narrow && self.side_aside {
                self.sidebar.set(1., self.reduce());
                self.side_aside = false;
            }
            window.request_animation_frame();
        }
        let side_w = SIDEBAR * self.sidebar.value();
        let (cw, ch) = (vw - side_w, vh);
        if let Some(material) = &mut self.material {
            material.frame(side_w, p.surface.canvas);
        }
        {
            let mut b = self.board.borrow_mut();
            b.doc_width = (vw - SIDEBAR * self.sidebar.target()).max(320.);
            b.center = point(px(side_w + cw / 2.), px(ch / 2.));
        }
        let sidebar = self.render_sidebar(window, cx);
        let mut overlays = Vec::new();
        let field = self.render_field(cw, ch, window, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        let placed = self.places.open.is_some();
        let top = (!placed).then(|| self.render_top(cw, window, cx)).flatten();
        let corner = self.render_corner(cx);
        let caption = (self.chrome == Chrome::Windows).then(|| caption_buttons(window, &look));
        let switcher = self.render_switcher(cw, ch, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        let question = (self.top.value() > 0.99 && !placed)
            .then(|| self.render_question(cw, TOP, cx))
            .flatten()
            .map(|(el, b)| {
                overlays.push(b);
                el
            });
        let grab = self.render_grab(cw, ch, TOP, cx).map(|(el, cuts)| {
            overlays.extend(cuts);
            el
        });
        let recorder = self
            .render_recorder(cw, if self.place == Place::Canvas { 0. } else { TOP }, cx)
            .map(|(el, b)| {
                overlays.push(b);
                el
            });
        let stop = self.render_stop(cw, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        let review = self.render_review(cw, ch, window, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        let panel = self.render_panel(cw, ch, window, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        let downloads = self.render_downloads(cw, ch, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        let permission = self.render_outside(cw, ch, cx).map(|(el, b)| {
            overlays.push(b);
            el
        });
        // The menu is placed in the window; the page holes are counted from
        // the content's edge.
        let menu = self.render_menu(cx).map(|(el, mut b)| {
            b.origin.x -= px(side_w);
            overlays.push(b);
            el
        });
        if self.connected.message.is_some() {
            overlays.push(gpui::Bounds::new(
                point(px(24.), px(50.)),
                gpui::size(px(390.), px(38.)),
            ));
        }
        let overlays: Vec<_> = overlays
            .into_iter()
            .map(|mut b| {
                b.origin.x += px(side_w);
                b
            })
            .collect();
        let pages = self.pages.clone();
        let frame_end = canvas(
            move |_, window, cx| {
                let mut pages = pages.borrow_mut();
                pages.overlays(&overlays);
                pages.end_frame(window, cx);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let content = div()
            .id("content")
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .bg(p.surface.canvas)
            .when(side_w > 0.5, |el| el.border_l_1().border_color(p.separator))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                let at = window.mouse_position();
                this.drop_files(paths.paths().to_vec(), at, window, cx);
            }))
            .child(
                div()
                    .id("canvas-layer")
                    .when(
                        placed
                            || self
                                .place
                                .card()
                                .is_some_and(|id| self.pages.borrow().presented(id)),
                        |layer| {
                            layer
                                .role(gpui::Role::Group)
                                .a11y_synthetic_children(|tree| {
                                    tree.parent_node().set_hidden();
                                })
                        },
                    )
                    .key_context("Canvas")
                    .size_full()
                    .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                        if matches!(e.keystroke.key.as_str(), "backspace" | "delete")
                            && this.place == Place::Canvas
                        {
                            this.close_card(window, cx);
                        }
                    }))
                    .child({
                        // The first card waits until the field has left the middle.
                        let d = self.dock.value().clamp(0., 1.);
                        let arriving =
                            self.place == Place::Canvas && self.dock.target() > 0.5 && d < 1.;
                        div()
                            .size_full()
                            .when(arriving, |el| el.opacity(((d - 0.7) / 0.3).clamp(0., 1.)))
                            .child(self.canvas.clone())
                    })
                    .when(
                        self.place == Place::Canvas && self.search.read(cx).is_shown(),
                        |el| el.child(self.search.clone()),
                    )
                    .when(
                        self.place == Place::Canvas && !self.flow_layer.read(cx).is_empty(),
                        |el| el.child(self.flow_layer.clone()),
                    )
                    .when(
                        self.place == Place::Canvas && !self.answer_layer.read(cx).is_empty(),
                        |el| el.child(self.answer_layer.clone()),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, e: &gpui::MouseDownEvent, window, cx| {
                            this.canvas_menu(e.position, window, cx);
                        }),
                    ),
            )
            .children(panel)
            .children(top)
            .children(corner)
            .children(stop)
            .children(field)
            .children(caption)
            .children(switcher)
            .children(question)
            .children(grab)
            .children(recorder)
            .children(review)
            .children(downloads)
            .when(
                self.place
                    .card()
                    .is_some_and(|id| self.board.borrow().crashed.contains(&id)),
                |el| {
                    let weak = cx.weak_entity();
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(space::S12)
                                    .bg(p.surface.overlay)
                                    .rounded(radius::BUTTON)
                                    .p(space::S12)
                                    .occlude()
                                    .child("This page stopped working.")
                                    .child(Button::new("reload-stopped", "Reload").on_click(
                                        move |w, cx| {
                                            let _ = weak.update(cx, |s, cx| {
                                                s.command(Command::Reload, w, cx)
                                            });
                                        },
                                    )),
                            ),
                    )
                },
            )
            .when_some(self.store.saves().warning(), |el, message| {
                el.child(
                    div()
                        .absolute()
                        .bottom(space::S16)
                        .left(space::S16)
                        .bg(p.surface.overlay)
                        .rounded(radius::BUTTON)
                        .p(space::S12)
                        .child(message),
                )
            })
            .when_some(self.connected.message, |el, message| {
                el.child(
                    div()
                        .absolute()
                        .top(px(50.))
                        .left(px(24.))
                        .bg(p.surface.overlay)
                        .rounded(radius::BUTTON)
                        .occlude()
                        .child(Button::new("notice", message).on_click({
                            let weak = cx.weak_entity();
                            move |_, cx| {
                                let _ = weak.update(cx, |s, cx| {
                                    s.connected.message = None;
                                    cx.notify()
                                });
                            }
                        })),
                )
            })
            .children(permission)
            .children(menu)
            .child(frame_end);

        div()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .when(!look.material, |el| el.bg(p.surface.chrome))
            .font_family(zephium_ui::look::text::family())
            .text_color(p.text.primary)
            .on_action(
                cx.listener(|this, _: &FocusField, w, cx| this.command(Command::Field, w, cx)),
            )
            .on_action(cx.listener(|this, _: &NewPage, w, cx| this.command(Command::New, w, cx)))
            .on_action(
                cx.listener(|this, _: &CloseCard, w, cx| this.command(Command::Close, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ToggleSidebar, w, cx| this.command(Command::Sidebar, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Downloads, w, cx| this.command(Command::Downloads, w, cx)),
            )
            .on_action(cx.listener(|this, _: &NextRecent, w, cx| this.cycle_recent(1, w, cx)))
            .on_action(cx.listener(|this, _: &PreviousRecent, w, cx| this.cycle_recent(-1, w, cx)))
            .on_action(cx.listener(|this, _: &Reload, w, cx| this.command(Command::Reload, w, cx)))
            .on_action(cx.listener(|this, _: &GoBack, w, cx| this.command(Command::Back, w, cx)))
            .on_action(
                cx.listener(|this, _: &GoForward, w, cx| this.command(Command::Forward, w, cx)),
            )
            .on_action(cx.listener(|this, _: &Escape, w, cx| this.command(Command::Escape, w, cx)))
            .on_action(cx.listener(|this, _: &GroupSelected, _, cx| {
                let selection = &this.canvas.read(cx).selection.ids;
                if this.place == Place::Canvas && selection.len() > 1 {
                    this.enqueue(
                        this.store.state.scope,
                        crate::model::Job::Group(this.canvas_selection(cx)),
                        crate::model::After::Sync,
                    );
                }
            }))
            .on_action(cx.listener(|this, _: &Undo, w, cx| this.undo(w, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, _| this.redo()))
            .on_action(|_: &Minimize, w, _| w.minimize_window())
            .on_action(|_: &FullScreen, w, _| w.toggle_fullscreen())
            .on_action(cx.listener(|this, _: &ShowAll, _, cx| this.show_all(cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom_by(1.25, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom_by(0.8, cx)))
            .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                if this.menu.is_some() && this.menu_key(e.keystroke.key.as_str(), window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                let key = e.keystroke.key.as_str();
                if !this.outside.is_empty()
                    || this.places.open.is_none()
                        && (!this.field.focused(window, cx)
                            && (this.flow_key(key, cx)
                                || key == "enter" && this.accept_question(cx))
                            || this.type_on_canvas(&e.keystroke, window, cx))
                {
                    cx.stop_propagation();
                }
            }))
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, window, cx| {
                if this.switcher.is_some() && !e.modifiers.control {
                    this.commit_switcher(window, cx);
                }
            }))
            .child(sidebar)
            .child(content)
    }
}

impl Shell {
    /// The open card's bar: back to the canvas, history, the address.
    fn render_top(
        &mut self,
        cw: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let t = self.top.value();
        let id = self.place.card()?;
        if t <= 0.001 {
            return None;
        }
        let look = self.look;
        let p = look.palette;
        let card = self.card(id)?.clone();
        let page = matches!(card.kind, CardKind::Page(_));
        let info = self.info.get(&id).cloned().unwrap_or_default();
        let hidden = self.sidebar.target() < 0.5;
        let lead = if hidden && self.chrome == Chrome::Mac {
            78.
        } else {
            8.
        };
        let tail = if self.chrome == Chrome::Windows {
            46. * 3.
        } else {
            8.
        };
        let shell = cx.entity().downgrade();
        let tool = |id: &'static str,
                    icon: IconName,
                    name: &'static str,
                    k: Option<SharedString>,
                    enabled: bool,
                    command: Command| {
            let shell = shell.clone();
            div()
                .id(SharedString::from(format!("{id}-tip")))
                .tooltip(Tooltip::view(name, k))
                .child(
                    Button::icon(id, icon, name)
                        .size(ButtonSize::Regular)
                        .disabled(!enabled)
                        .on_click(move |window, cx| {
                            let _ = shell.update(cx, |this, cx| this.command(command, window, cx));
                        }),
                )
        };
        let buttons = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .occlude()
            .when(hidden, |el| {
                el.child(tool(
                    "show-sidebar",
                    IconName::Sidebar,
                    "Show sidebar",
                    Some(keys("\\")),
                    true,
                    Command::Sidebar,
                ))
            })
            .child(tool(
                "to-canvas",
                IconName::Canvas,
                "Back to canvas",
                Some("Esc".into()),
                true,
                Command::Escape,
            ))
            .when(page, |el| {
                el.child(div().w(px(6.)))
                    .child(tool(
                        "back",
                        IconName::Back,
                        "Back",
                        Some(keys("[")),
                        info.back,
                        Command::Back,
                    ))
                    .child(tool(
                        "forward",
                        IconName::Forward,
                        "Forward",
                        Some(keys("]")),
                        info.forward,
                        Command::Forward,
                    ))
                    .child(tool(
                        "reload",
                        IconName::Refresh,
                        "Reload",
                        Some(keys("R")),
                        true,
                        Command::Reload,
                    ))
            });
        let loading = info.loading && page;
        let mut bar = div()
            .id("top")
            .absolute()
            .top_0()
            .left_0()
            .w(px(cw))
            .h(px(TOP))
            .opacity(t)
            .map(|el| drag_area(el, self.chrome))
            .child(
                div()
                    .absolute()
                    .left(px(lead))
                    .top_0()
                    .h(px(TOP))
                    .flex()
                    .items_center()
                    .child(buttons),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .w(px(cw))
                    .h(px(1.))
                    .bg(p.separator),
            );
        if page && self.flow.grab.is_none() && !self.connected.workflow.pointing {
            bar = bar.child(
                div()
                    .absolute()
                    .right(px(tail + 4.))
                    .top(px((TOP - 28.) / 2.))
                    .flex()
                    .gap(px(4.))
                    .occlude()
                    .when(self.flow.recorder.is_none(), |el| {
                        el.child(
                            Button::new("record-page", "Record")
                                .size(ButtonSize::Regular)
                                .on_click({
                                    let weak = cx.weak_entity();
                                    move |_, cx| {
                                        let _ = weak.update(cx, |s, cx| {
                                            s.flow_intent(super::flow::FlowIntent::Record, cx)
                                        });
                                    }
                                }),
                        )
                    })
                    .child(
                        Button::new("grab-page", "Grab")
                            .size(ButtonSize::Regular)
                            .on_click({
                                let weak = cx.weak_entity();
                                move |_, cx| {
                                    let _ = weak.update(cx, |s, cx| {
                                        s.flow_intent(super::flow::FlowIntent::Grab, cx)
                                    });
                                }
                            }),
                    ),
            );
        }
        if loading {
            // Loaders share one 30 fps clock and hold still when motion is
            // reduced or the window is behind.
            let phase = zephium_ui::motion::lease(window, cx).map_or(0.4, |t| (t * 0.9).fract());
            let seg = cw * 0.22;
            let x = -seg + (cw + seg) * phase;
            bar = bar.child(
                div()
                    .absolute()
                    .left(px(x))
                    .bottom_0()
                    .w(px(seg))
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(p.accent),
            );
        }
        Some(bar.into_any_element())
    }

    /// Right-click on the canvas: what can be done there, or with what is chosen.
    pub(super) fn canvas_menu(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use super::menu::{Entry, Place as At};
        if self.place != Place::Canvas {
            return;
        }
        let selected = &self.canvas.read(cx).selection.ids;
        let mut entries = Vec::new();
        if selected.len() == 1
            && let Some(&id) = selected.first()
        {
            entries.push(
                Entry::action("Open", move |this, window, cx| {
                    this.open_card(id.into(), window, cx)
                })
                .icon(IconName::Maximize),
            );
        }
        if selected.len() > 1 {
            entries.push(
                Entry::action("Group", |this, _, cx| {
                    let selection: Vec<_> = this.canvas_selection(cx);
                    this.enqueue(
                        this.store.state.scope,
                        crate::model::Job::Group(selection),
                        crate::model::After::Sync,
                    );
                })
                .icon(IconName::Cards)
                .keys(keys("G")),
            );
        }
        entries.push(
            Entry::action("New note", |this, _, _| this.new_note(String::new()))
                .icon(IconName::Note),
        );
        entries.push(
            Entry::action("Show everything", |this, _, cx| this.show_all(cx))
                .icon(IconName::Fit)
                .keys(keys("0")),
        );
        if !selected.is_empty() {
            entries.push(Entry::Separator);
            entries.push(
                Entry::action("Remove", |this, window, cx| this.close_card(window, cx))
                    .icon(IconName::Delete)
                    .keys("⌫")
                    .danger(),
            );
        }
        self.open_menu("Canvas", At::At(at), entries, window, cx);
    }

    /// When the sidebar is hidden on the canvas: a way back to it, and where you are.
    fn render_corner(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.sidebar.value() > 0.02 || self.place != Place::Canvas {
            return None;
        }
        let look = self.look;
        let p = look.palette;
        let lead = if self.chrome == Chrome::Mac { 80. } else { 10. };
        let title: SharedString = self
            .store
            .state
            .snapshot
            .canvas
            .as_ref()
            .map(|c| c.workspace.title().to_owned())
            .unwrap_or_default()
            .into();
        // It ends before the field begins, however long the name.
        let field = self.field_width(self.size.0);
        let room = ((self.size.0 - field) / 2. - 16. - lead - 12.).max(96.);
        Some(
            div()
                .absolute()
                .left(px(lead))
                .top(px(4.))
                .max_w(px(room))
                .h(px(30.))
                .pl(px(2.))
                .pr(space::S8)
                .flex()
                .items_center()
                .gap(space::S4)
                .rounded(radius::BUTTON)
                .bg(if look.is_dark() {
                    p.surface.content
                } else {
                    p.surface.overlay
                })
                .border_1()
                .border_color(p.separator)
                .shadow(look.depth(Elevation::Flat))
                .occlude()
                .child(
                    div()
                        .id("show-sidebar-tip")
                        .tooltip(Tooltip::view("Show sidebar", Some(keys("\\"))))
                        .child(
                            Button::icon("show-sidebar", IconName::Sidebar, "Show sidebar")
                                .size(ButtonSize::Regular)
                                .on_click({
                                    let shell = cx.entity().downgrade();
                                    move |_, cx| {
                                        let _ =
                                            shell.update(cx, |this, cx| this.toggle_sidebar(cx));
                                    }
                                }),
                        ),
                )
                .child(
                    div()
                        .min_w_0()
                        .one_line()
                        .text_step(text::CALLOUT)
                        .medium()
                        .text_color(p.text.primary)
                        .child(title),
                )
                .into_any_element(),
        )
    }

    /// Ctrl+Tab: recent cards, released to open.
    fn render_switcher(
        &mut self,
        cw: f32,
        ch: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        let at = self.switcher?;
        let list = self.recent_list();
        let look = self.look;
        let p = look.palette;
        let tile = (148., 112.);
        let gap = 10.;
        let n = list
            .len()
            .min(((cw - 64.) / (tile.0 + gap)).floor().max(1.) as usize);
        let w = n as f32 * tile.0 + (n as f32 - 1.) * gap + 24.;
        let h = tile.1 + 24. + 28.;
        let x = (cw - w) / 2.;
        let y = (ch - h) / 2.;
        let board = self.board.borrow();
        let tiles = list.iter().take(n).enumerate().map(|(i, id)| {
            let face = board.faces.get(id);
            let title = face.map(|f| f.title.clone()).unwrap_or_default();
            let picture = board.media.picture(*id);
            let kind = self.card(*id).map(|c| c.kind);
            let icon = face
                .and_then(|f| board.icon(*id, f.site.as_deref()))
                .map(Glyph::Image)
                .unwrap_or_else(|| kind.map_or(IconName::Globe, card_icon).into());
            let lit = i == at;
            let id = *id;
            div()
                .id(zephium_ui::element_id(
                    b"swit",
                    u128::from_be_bytes(id.bytes()),
                ))
                .w(px(tile.0))
                .flex()
                .flex_col()
                .gap(px(6.))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.switcher = None;
                        this.open_card(id, window, cx);
                    }),
                )
                .child(
                    div()
                        .w(px(tile.0))
                        .h(px(tile.1 - 22.))
                        .rounded(radius::BUTTON)
                        .overflow_hidden()
                        .bg(p.control.fill)
                        .border_1()
                        .border_color(p.separator)
                        .when(lit, |el| el.shadow(look.focus_ring()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|el| match picture {
                            Some(pic) => el.child(
                                gpui::img(pic)
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Cover),
                            ),
                            None => el.child(icon.clone().render(px(24.), p.text.tertiary)),
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S4)
                        .child(icon.render(px(12.), p.text.secondary))
                        .child(
                            div()
                                .min_w_0()
                                .one_line()
                                .text_step(text::CALLOUT)
                                .when(lit, |el| el.font_weight(FontWeight::MEDIUM))
                                .text_color(if lit {
                                    p.text.primary
                                } else {
                                    p.text.secondary
                                })
                                .child(title),
                        ),
                )
        });
        let el = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .p(px(12.))
            .flex()
            .gap(px(gap))
            .rounded(radius::PANEL + px(2.))
            .bg(p.surface.overlay)
            .border_1()
            .border_color(if look.is_dark() {
                p.control.border
            } else {
                p.separator
            })
            .shadow(look.depth(Elevation::Sheet))
            .occlude()
            .children(tiles)
            .into_any_element();
        Some((
            el,
            gpui::Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
        ))
    }
}

fn caption_buttons(window: &Window, look: &zephium_ui::Look) -> AnyElement {
    let p = look.palette;
    let maximized = window.is_maximized();
    let button = |id: &'static str,
                  icon: IconName,
                  area: WindowControlArea,
                  close: bool|
     -> Stateful<gpui::Div> {
        let danger = zephium_ui::look::platform::CLOSE_HOVER;
        div()
            .id(id)
            .w(px(46.))
            .h(px(TOP))
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(area)
            .group(id)
            .map(|el| {
                if close {
                    el.hover(move |s| s.bg(danger))
                } else {
                    el.hover(move |s| s.bg(p.control.fill))
                        .active(move |s| s.bg(p.control.pressed))
                }
            })
            .child(
                gpui::svg()
                    .path(icon.path())
                    .size(px(12.))
                    .text_color(p.text.primary)
                    .when(close, |el| {
                        el.group_hover(id, |s| s.text_color(gpui::white()))
                    }),
            )
    };
    div()
        .absolute()
        .top_0()
        .right_0()
        .flex()
        .occlude()
        .child(button(
            "min",
            IconName::Minus,
            WindowControlArea::Min,
            false,
        ))
        .child(button(
            "max",
            if maximized {
                IconName::Restore
            } else {
                IconName::Square
            },
            WindowControlArea::Max,
            false,
        ))
        .child(button(
            "close",
            IconName::Cancel,
            WindowControlArea::Close,
            true,
        ))
        .into_any_element()
}

pub(super) fn pretty_url(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path = u.path().trim_end_matches('/');
    Some(format!("{host}{path}"))
}
