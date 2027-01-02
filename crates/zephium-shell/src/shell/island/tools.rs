//! What the island holds at rest: choosing or moving the canvas, adding to
//! it, asking an agent, and how near the canvas is.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, Anchor, AppContext as _, Context, IntoElement, ParentElement, Styled};
use zephium_canvas::model::Camera;
use zephium_ui::maker::MakerMark;
use zephium_ui::parts::{Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Opens};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use crate::shell::field::Pick;
use crate::shell::Shell;

impl Shell {
    /// Choosing things on the canvas, or moving it by hand: one button that
    /// shows which of the two is on, and a press changes to the other.
    pub(super) fn pointer_tool(&self, cx: &mut Context<Self>) -> Button {
        let hand = self.island.hand;
        let (sign, name, help) = if hand {
            (
                Sign::Hand,
                "Move the canvas",
                "Move the canvas · click to select",
            )
        } else {
            (Sign::Pointer, "Select", "Select · click to move the canvas")
        };
        // No letter switches them: a letter typed on the canvas begins a
        // search with it. Holding Space moves the canvas for as long.
        Button::icon("tool-pointer", sign, name)
            .softly()
            .help(help)
            .help_above()
            .when(!hand, |b| b.help_keys("Space"))
            .on_press(self.on_shell(cx, move |this, _, cx| {
                this.island.hand = !hand;
                this.canvas
                    .update(cx, |canvas, cx| canvas.set_hand(!hand, cx));
                cx.notify();
            }))
    }

    /// Talking to the browser. It is named where the bar has room.
    pub(super) fn talk_tool(&self, named: bool, cx: &mut Context<Self>) -> Button {
        let live = self.live_available();
        let help = if live {
            "Live voice · Send audio to Zephium"
        } else {
            "Talk or dictate"
        };
        let button = if named {
            Button::new("island-voice", "Voice")
                .sign(Sign::Speak)
                .kind(ButtonKind::Bare)
        } else {
            Button::icon("island-voice", Sign::Speak, "Voice")
        };
        button
            .spoken(format!("Voice. {help}"))
            .help(help)
            .help_above()
            .when(!live, |b| {
                b.when_some(self.keys_of("work.dictate"), |b, k| b.help_keys(k))
            })
            .on_press(self.on_shell(cx, |s, w, cx| s.start_live(w, cx)))
    }

    pub(super) fn adds(&self, cx: &mut Context<Self>) -> impl IntoElement {
        type Add = fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>);
        let item = |id: &'static str, name: &'static str, sign, add: Add| {
            let item = MenuItem::new(id, name).sign(sign);
            item.on_press(self.on_shell(cx, add))
        };
        let written = vec![
            item("island-note", "Note", Sign::Note, |s, _, _| {
                s.new_note(String::new())
            }),
            item("island-document", "Document", Sign::File, |s, _, _| {
                s.new_document()
            }),
            item("island-table", "Table", Sign::Table, |s, _, _| {
                s.new_table()
            }),
            item("island-task", "Task", Sign::Task, Shell::add_task_here),
        ];
        let brought = vec![
            item(
                "island-page",
                "Page or link",
                Sign::Page,
                |s, window, cx| s.new_field(window, cx),
            ),
            item(
                "island-file",
                "Picture or PDF",
                Sign::Picture,
                |s, window, cx| s.choose_file(window, cx),
            ),
        ];
        let mut menu = Menu::new("island-add-menu", size::menu_choices())
            .group(written)
            .group(brought);
        if !self.store.link.private {
            let record = item("island-workflow", "Workflow", Sign::Record, |s, w, cx| {
                s.pick(Pick::Record, w, cx)
            });
            menu = menu.group(vec![record]);
        }
        Opens::new(
            "island-adds",
            |open, key| {
                Button::icon("island-add", Sign::Add, "Add")
                    .on(open)
                    .when(!open, |b| b.help("Add to the canvas").help_above())
                    .on_press(move |window, cx| key(window, cx))
            },
            Body::Menu(menu),
        )
        .anchor(Anchor::BottomLeft)
    }

    /// The coding agents of this computer, joined to one. It opens the choice
    /// of who is told what to do.
    pub(super) fn starts(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        use crate::shell::sessions::known;
        let all = &self.working.installed;
        if all.is_empty() {
            return None;
        }
        let begun = self.working.new.as_ref().map(|n| &n.provider);
        let makers: Vec<_> = all.iter().map(|p| known(p).0).take(4).collect();
        let items = all.iter().enumerate().map(|(i, provider)| {
            let (maker, who) = known(provider);
            let item = MenuItem::new(("island-start", i), who)
                .lead(MakerMark::new(maker).size(size::icon_s()));
            let chosen = begun == Some(provider);
            let provider = provider.clone();
            let item = item.on_press(self.on_shell(cx, move |s, w, cx| {
                s.begin_session(provider.clone(), w, cx);
            }));
            if chosen {
                item.ticked()
            } else {
                item
            }
        });
        let items = items.collect();
        let on = begun.is_some();
        let mut menu = Menu::new("island-start-menu", size::menu_choices()).group(items);
        let earlier = self.earlier_sessions(cx);
        if !earlier.is_empty() {
            menu = menu.titled("Put away", earlier);
        }
        Some(
            Opens::new(
                "island-starts",
                move |open, key| {
                    Button::icon("island-start", Sign::Agent, "Coding agents")
                        .makers(makers.clone())
                        .on(open || on)
                        .when(!open, |b| b.help("Coding agents").help_above())
                        .on_press(move |window, cx| key(window, cx))
                },
                Body::Menu(menu),
            )
            .anchor(Anchor::BottomLeft),
        )
    }

    /// How near the canvas is, and the ways to see more or less of it.
    pub(super) fn nearness(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (percent, whole) = (
            self.projection.percent.clone(),
            self.whole.read(cx).open.clone(),
        );
        let shell = cx.weak_entity();
        let item =
            |id: &'static str, name: &'static str, act: fn(&mut Shell, &mut Context<Shell>)| {
                let shell = shell.clone();
                MenuItem::new(id, name).on_press(move |_, cx| {
                    let _ = shell.update(cx, act);
                })
            };
        let menu = Menu::new("zoom-menu", size::menu_wide()).group(vec![
            item("nearer", "Nearer", |this, cx| this.zoom_by(1.25, cx))
                .keys(self.shortcut("zoom.in")),
            item("farther", "Farther", |this, cx| this.zoom_by(0.8, cx))
                .keys(self.shortcut("zoom.out")),
            item("natural", "100%", |this, cx| {
                if this.whole.read(cx).is_open() {
                    return this.leave_covers(this.whole.read(cx).seen(), cx);
                }
                this.canvas.update(cx, |canvas, cx| {
                    canvas.glide(Camera::new(canvas.camera().center, 1.), cx)
                })
            }),
            item("whole", "Everything", |this, cx| this.show_all(cx))
                .keys(self.shortcut("zoom.reset")),
        ]);
        let menu = match self.store.link.private {
            true => menu,
            false => menu.group(vec![item("earlier", "As it was before", |this, _| {
                this.look_back(None)
            })]),
        };
        Opens::new(
            "zoom-opens",
            move |open, key| {
                ZoomTrigger(Zoom {
                    percent,
                    whole,
                    open,
                    key,
                })
            },
            Body::Menu(menu),
        )
        .anchor(Anchor::BottomRight)
    }
}

/// It is drawn again by itself as the canvas grows and shrinks, so nothing
/// around it is.
#[derive(IntoElement)]
struct ZoomTrigger(Zoom);

impl gpui::RenderOnce for ZoomTrigger {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        // One view for as long as the bar stands: a new one each time would
        // forget that the pointer rests on it, and no help would come.
        let ZoomTrigger(now) = self;
        let kept = window.use_keyed_state("zoom-kept", cx, |_, cx| {
            cx.new(|_| Zoom {
                percent: now.percent.clone(),
                whole: now.whole.clone(),
                open: now.open,
                key: now.key.clone(),
            })
        });
        let view = kept.read(cx).clone();
        view.update(cx, |view, cx| {
            view.key = now.key;
            if view.open != now.open || view.percent != now.percent {
                view.open = now.open;
                view.percent = now.percent;
                cx.notify();
            }
        });
        gpui::AnyView::from(view).cached(
            gpui::StyleRefinement::default()
                .w(size::control_s() * 3.)
                .h(size::control_m()),
        )
    }
}

struct Zoom {
    percent: gpui::Entity<u16>,
    whole: gpui::Entity<bool>,
    open: bool,
    key: zephium_ui::parts::Handler,
}

impl gpui::Render for Zoom {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let key = self.key.clone();
        let near = match *self.whole.read(cx) {
            true => "All".to_owned(),
            false => format!("{}%", self.percent.read(cx)),
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_end()
            .pr(space::s2())
            .child(
                MenuButton::new("zoom", near)
                    .size(ButtonSize::Small)
                    .kind(ButtonKind::Bare)
                    .help("Zoom")
                    .help_above()
                    .open(self.open)
                    .on_press(move |window, cx| key(window, cx)),
            )
    }
}

#[cfg(test)]
mod tests;
