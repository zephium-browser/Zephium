//! Pages a person keeps, in folders. Everything is done in the list itself:
//! renaming, moving, removing and taking that back.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement,
    Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::bookmarks::BookmarkNode;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::contract::Ask;
use zephium_ui::material::Lit as _;
use zephium_ui::parts::place::{self, Empty, PlaceRow};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Tone, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth};

use super::everyday::{row_editor, Run};
use super::hands::At;
use super::{act, Panel};
use crate::shell::Shell;

/// What is being carried to another place in the list.
#[derive(Clone)]
struct Carried {
    id: i64,
    name: SharedString,
}

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        div()
            .max_w(size::kept() * 2.)
            .px(space::s12())
            .py(space::s6())
            .one_line()
            .step(text::body())
            .text_color(look.ink.primary)
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(
                radius::groove(),
                look.edge(
                    zephium_ui::material::Relief::Raised,
                    zephium_ui::material::Reach::Control,
                ),
            )
            .child(self.name.clone())
    }
}

impl Shell {
    pub(in crate::shell) fn kept_pages(&self) -> std::sync::Arc<[BookmarkNode]> {
        let view = self.everyday.view.as_ref();
        view.map(|v| v.bookmarks.value.rows.clone())
            .unwrap_or_default()
    }

    pub(super) fn bookmark_rows(&self) -> Vec<usize> {
        (0..self.kept_pages().len()).collect()
    }

    fn keep(&mut self, ask: BookmarkAsk, cx: &mut Context<Self>) {
        self.browse(Ask::Bookmarks(ask), cx);
    }

    fn open_folder(&mut self, id: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.everyday.at = None;
        self.clear_line(At::Middle, window, cx);
        self.everyday.asked = Some(String::new());
        self.keep(BookmarkAsk::Folder(id), cx);
    }

    pub(super) fn open_bookmark(
        &mut self,
        row: usize,
        new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(node) = self.kept_pages().get(row).cloned() else {
            return;
        };
        match node.url {
            Some(url) => self.visit_address(url, node.title, new, window, cx),
            None => {
                self.open_folder(Some(node.id), window, cx);
                self.focus_place(window, cx);
            }
        }
    }

    pub(super) fn remove_bookmark(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(node) = self.kept_pages().get(row).cloned() else {
            return;
        };
        let name = if node.title.trim().is_empty() {
            "Untitled".to_owned()
        } else {
            node.title.clone()
        };
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Remove(node.id)),
            move |this, done, cx| match done {
                Ok(()) => {
                    let undo: Run = Rc::new(|this: &mut Shell, _, cx| {
                        this.unsay(cx);
                        this.keep(BookmarkAsk::Restore, cx);
                    });
                    let words = match node.children {
                        0 => format!("Removed “{name}”"),
                        1 => format!("Removed “{name}” and the page in it"),
                        n => format!("Removed “{name}” and the {n} in it"),
                    };
                    this.say(Sign::Delete, words, Some(("Undo", undo)), cx);
                }
                Err(words) => this.notice(words, cx),
            },
            cx,
        );
    }

    /// Moves the chosen one by a place, kept within its own kind: folders
    /// come first.
    pub(super) fn shift_bookmark(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.places.open != Some(Panel::Bookmarks) || !self.in_a_folder() {
            return;
        }
        let rows = self.kept_pages();
        let Some((at, node)) = self.everyday.at.and_then(|at| Some((at, rows.get(at)?))) else {
            return;
        };
        let to = at.saturating_add_signed(by);
        if to == at
            || rows
                .get(to)
                .is_none_or(|n| n.is_folder() != node.is_folder())
        {
            return;
        }
        self.everyday.at = Some(to);
        self.keep(
            BookmarkAsk::Move {
                id: node.id,
                parent: node.parent,
                index: to as u32,
            },
            cx,
        );
    }

    /// The list shows a folder as it is, not what was searched for.
    fn in_a_folder(&self) -> bool {
        let view = self.everyday.view.as_ref();
        view.is_some_and(|v| v.bookmarks.value.query.is_empty())
    }

    fn drop_bookmark(&mut self, carried: &Carried, row: usize, cx: &mut Context<Self>) {
        let rows = self.kept_pages();
        let Some(over) = rows.get(row).filter(|over| over.id != carried.id) else {
            return;
        };
        let ask = if over.is_folder() {
            BookmarkAsk::Move {
                id: carried.id,
                parent: Some(over.id),
                index: u32::MAX,
            }
        } else {
            BookmarkAsk::Move {
                id: carried.id,
                parent: over.parent,
                index: row as u32,
            }
        };
        self.keep(ask, cx);
    }

    fn rename_bookmark(
        &mut self,
        node: &BookmarkNode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = node.id;
        let title = node.title.clone();
        let input = cx.new(|cx| {
            let input = InputState::new(window, cx).default_value(title);
            input.focus(window, cx);
            input
        });
        let sub = cx.subscribe_in(&input, window, move |this, input, e: &InputEvent, w, cx| {
            if !matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                return;
            }
            if this.everyday.editing.take().is_none() {
                return;
            }
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.focus_place(w, cx);
            }
            let title = input.read(cx).value().trim().to_owned();
            let rows = this.kept_pages();
            let same = rows.iter().any(|n| n.id == id && n.title == title);
            if !title.is_empty() && !same {
                this.keep(
                    BookmarkAsk::Edit {
                        id,
                        title,
                        url: None,
                    },
                    cx,
                );
            }
            cx.notify();
        });
        self.everyday.editing = Some((id, input, sub));
        cx.notify();
    }

    fn new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let parent = self
            .everyday
            .view
            .as_ref()
            .and_then(|v| v.bookmarks.value.parent);
        let window = window.window_handle();
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::NewFolder {
                parent,
                title: "New folder".into(),
            }),
            move |this, done, cx| {
                if let Err(words) = done {
                    return this.notice(words, cx);
                }
                let shell = cx.weak_entity();
                // It asks for its name at once.
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            let added = this
                                .everyday
                                .view
                                .as_ref()
                                .and_then(|v| v.bookmarks.value.added);
                            let rows = this.kept_pages();
                            let made = rows.iter().position(|n| Some(n.id) == added);
                            if let Some(at) = made {
                                this.everyday.at = Some(at);
                                this.rename_bookmark(&rows[at], window, cx);
                            }
                        });
                    });
                });
            },
            cx,
        );
    }

    /// Keeps the page in front, or says that it is kept already.
    pub(in crate::shell) fn keep_page(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private {
            return self.notice("A private window keeps no bookmarks.", cx);
        }
        if self.own_page().is_some() {
            return self.notice("An extension’s page can’t be a bookmark.", cx);
        }
        let open = self.front_card().and_then(|id| {
            let card = self.card(id)?;
            let url = self
                .store
                .state
                .pages
                .cards
                .get(&id)
                .map(|p| p.url.clone())
                .filter(|url| !url.is_empty())
                .or_else(|| self.store.address(id).map(str::to_owned))?;
            Some((url, card.title.clone()))
        });
        let Some((url, title)) = open else {
            return self.notice("Open a page first, then bookmark it.", cx);
        };
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Add {
                parent: None,
                title,
                url,
            }),
            |this, done, cx| match done {
                Ok(()) => {
                    let show: Run = Rc::new(|this: &mut Shell, _, cx| {
                        this.unsay(cx);
                        this.show_panel(Some(Panel::Bookmarks), cx);
                    });
                    this.say(
                        Sign::Bookmark,
                        "In your bookmarks",
                        Some(("Show", show)),
                        cx,
                    );
                }
                Err(words) => this.notice(words, cx),
            },
            cx,
        );
    }

    pub(super) fn render_bookmarks(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows = self.kept_pages();
        let (line, words) = self.find_line("Find a bookmark", rows.len(), window, cx);
        if self.everyday.asked.as_deref() != Some(&words) {
            let first = self.everyday.asked.is_none();
            self.everyday.asked = Some(words.clone());
            self.everyday.at = None;
            let parent = self
                .everyday
                .view
                .as_ref()
                .and_then(|v| v.bookmarks.value.parent)
                .filter(|_| !first);
            self.keep(
                if words.is_empty() {
                    BookmarkAsk::Folder(parent)
                } else {
                    BookmarkAsk::Search(words.clone())
                },
                cx,
            );
        }
        let view = self.everyday.view.as_ref().map(|v| v.bookmarks.clone());
        let path = view
            .as_ref()
            .map(|v| v.value.path.clone())
            .unwrap_or_default();
        let mut read = view.as_ref().is_some_and(|v| v.revision > 0);
        // A lone folder is no choice to make: the place opens in it.
        if let ([only], true, true) = (&*rows, path.is_empty(), words.is_empty())
            && only.is_folder()
        {
            let id = only.id;
            if self.everyday.sole != Some(id) {
                self.everyday.sole = Some(id);
                self.keep(BookmarkAsk::Folder(Some(id)), cx);
            }
            rows = Default::default();
            read = false;
        }
        let sole = self.everyday.sole;
        let path: Vec<_> = path.iter().filter(|n| Some(n.id) != sole).collect();
        let none = if !rows.is_empty() || !read {
            None
        } else if !words.is_empty() {
            Some(Empty::new(
                "No bookmark like that",
                "Try fewer letters, or a word from the address.",
            ))
        } else if !path.is_empty() {
            Some(Empty::new(
                "An empty folder",
                "Drag bookmarks onto it in the list, or make a folder inside.",
            ))
        } else {
            let keys = self.keys_of("bookmark.add");
            let how = match keys {
                Some(keys) => format!("Press {keys} on a page you want to come back to."),
                None => "Keep a page you want to come back to.".into(),
            };
            Some(
                Empty::new("No bookmarks yet", how).action(
                    Button::new("bring-bookmarks", "Bring them from another browser")
                        .on_press(act(cx, |this, _, cx| this.show_bringing(cx))),
                ),
            )
        };
        let end = div()
            .flex()
            .gap(space::s4())
            .child({
                let button = Button::new("add-address", "Add address")
                    .sign(Sign::Link)
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, w, cx| s.prompt_address(false, w, cx)));
                #[cfg(all(debug_assertions, feature = "check-app"))]
                let button = crate::shell::check::locate(button, self.places.control.clone());
                button
            })
            .child(
                Button::new("new-folder", "New folder")
                    .sign(Sign::Add)
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |this, window, cx| this.new_folder(window, cx))),
            );
        let here = path.last().map(|n| n.title.clone());
        let title: SharedString = here.unwrap_or_else(|| "Bookmarks".into()).into();
        let look = cx.look();
        let crumbs = (!path.is_empty()).then(|| {
            let mut crumbs = div().flex().items_center().gap(space::s2());
            let mut steps = vec![(sole, SharedString::from("Bookmarks"))];
            let above = &path[..path.len() - 1];
            steps.extend(above.iter().map(|n| (Some(n.id), n.title.clone().into())));
            for (n, (id, name)) in steps.into_iter().enumerate() {
                if n > 0 {
                    crumbs = crumbs.child(
                        Glyph::new(Sign::Next)
                            .size(size::icon_s())
                            .color(look.ink.faint),
                    );
                }
                crumbs = crumbs.child(
                    Button::new(("crumb", n), name)
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |this, window, cx| {
                            this.open_folder(id, window, cx)
                        })),
                );
            }
            crumbs
        });
        let head = div()
            .flex()
            .flex_col()
            .gap(space::s16())
            .child(
                div().flex().flex_col().children(crumbs).child(
                    place::toolbar()
                        .child(
                            place::title()
                                .flex_1()
                                .one_line()
                                .id("place-name")
                                .role(gpui::Role::Heading)
                                .aria_label(title.clone())
                                .child(title),
                        )
                        .child(end),
                ),
            )
            .child(line)
            .into_any_element();
        let count = rows.len();
        self.list_place(
            super::everyday::ListPlace {
                name: "bookmarks",
                wide,
                head,
                rows: count,
                none,
            },
            move |this, n, window, cx| match rows.get(n) {
                Some(node) => this.bookmark_row(n, node, window, cx),
                None => div().into_any_element(),
            },
            cx,
        )
    }

    fn bookmark_row(
        &mut self,
        n: usize,
        node: &BookmarkNode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let site = node.url.as_deref().and_then(crate::media::site);
        let name: SharedString = match (node.title.trim().is_empty(), &site) {
            (false, _) => node.title.clone().into(),
            (true, Some(site)) => site.clone().into(),
            (true, None) => "Untitled".into(),
        };
        let here = self.everyday.at == Some(n);
        let lead = match &node.url {
            Some(url) => self.site_lead(url, &name).draw(look.ink.secondary, &look),
            None => Glyph::new(Sign::Folder)
                .size(size::icon_m())
                .color(look.ink.secondary)
                .into_any_element(),
        };
        let edit = node.clone();
        let mut row = PlaceRow::new(("bookmark", node.id as usize), name.clone())
            .lead(lead)
            .cursor(here, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |this, window, cx| {
                this.open_bookmark(n, false, window, cx)
            }))
            .action(
                Button::icon(("rename-mark", node.id as usize), Sign::Rename, "Rename")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, window, cx| {
                        this.rename_bookmark(&edit, window, cx)
                    })),
            )
            .action(
                Button::icon(("remove-mark", node.id as usize), Sign::Delete, "Remove")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| this.remove_bookmark(n, cx))),
            );
        if let Some(site) = site {
            if !site.eq_ignore_ascii_case(name.trim()) {
                row = row.detail(site);
            }
            row = row.action(
                Button::icon(("new-mark", n), Sign::Open, "Open as new page")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| s.open_bookmark(n, true, w, cx))),
            );
        } else if node.is_folder() {
            row = row.end(node.children.to_string(), Tone::Plain);
        }
        if let Some((_, input, _)) = self.everyday.editing.as_ref().filter(|e| e.0 == node.id) {
            return row.editor(row_editor(input, "Name")).into_any_element();
        }
        let carried = Carried { id: node.id, name };
        let (folder, ink) = (node.is_folder(), look.focus);
        div()
            .id(("bookmark-place", node.id as usize))
            .rounded(radius::groove())
            .when(self.in_a_folder(), |el| {
                el.on_drag(carried, |carried, _, _, cx| cx.new(|_| carried.clone()))
                    .drag_over::<Carried>(move |el, _, _, _| {
                        if folder {
                            el.bg(ink.opacity(0.14))
                        } else {
                            el.border_t_2().border_color(ink)
                        }
                    })
                    .on_drop(cx.listener(move |this, carried: &Carried, _, cx| {
                        this.drop_bookmark(carried, n, cx)
                    }))
            })
            .child(row)
            .into_any_element()
    }
}

#[cfg(debug_assertions)]
impl Shell {
    pub fn rename_bookmark_at(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(node) = self.kept_pages().get(row).cloned() {
            self.rename_bookmark(&node, window, cx);
        }
    }
}
