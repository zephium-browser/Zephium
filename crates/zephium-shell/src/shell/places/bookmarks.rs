//! Pages a person keeps, in folders, each with its picture. Everything is done where they stand: renaming, moving,
//! removing and taking that back.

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
use zephium_ui::parts::place::{self, Empty};
use zephium_ui::parts::tile::{self, Shown, Tile};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Menu, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Depth};

use super::everyday::{row_editor, Run};
use super::hands::At;
use super::history::{more_button, page_name, with_menu};
use super::{act, Panel};
use crate::shell::menu::Subject;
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
        let rows = view.map(|v| v.bookmarks.value.rows.clone());
        let rows = rows.unwrap_or_default();
        let site = self.everyday.library.site.as_ref();
        match site.filter(|_| self.places.open == Some(Panel::Bookmarks)) {
            Some(site) => {
                let of = |node: &&BookmarkNode| {
                    let host = node.url.as_deref().and_then(crate::media::site);
                    host.is_some_and(|host| zephium_core::time::site_covers(site, &host))
                };
                rows.iter().filter(of).cloned().collect()
            }
            None => rows,
        }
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
        self.everyday.library.site = None;
        self.everyday.asked = Some(String::new());
        self.places
            .hands
            .middle
            .list
            .scroll_to_item(0, gpui::ScrollStrategy::Top);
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
                    let gone = this.everyday.view.as_ref();
                    let gone = gone.map(|v| v.bookmarks.value.gone.to_vec());
                    let forget = this.store.link.forget_pictures(gone.unwrap_or_default());
                    cx.background_executor().spawn(forget).detach();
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
        let (parent, index) = if over.is_folder() {
            (Some(over.id), u32::MAX)
        } else {
            // It takes the place of the one it was let go on.
            (over.parent, row as u32)
        };
        self.put_bookmark(carried.id, parent, index, cx);
    }

    fn put_bookmark(&mut self, id: i64, parent: Option<i64>, index: u32, cx: &mut Context<Self>) {
        self.keep(BookmarkAsk::Move { id, parent, index }, cx);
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
        let card = self.front_card();
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Add {
                parent: None,
                title,
                url,
            }),
            move |this, done, cx| match done {
                Ok(()) => {
                    if let Some(card) = card {
                        this.pages.borrow().capture(card);
                    }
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
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (line, words) = self.find_line(self.kept_pages().len(), window, cx);
        let looked = self.looked_for(&words);
        // A site is looked for by its name, and only what is of it is shown.
        let site = looked.site.clone().unwrap_or_default();
        let find = format!("{words} {site}").trim().to_owned();
        if self.everyday.asked.as_deref() != Some(&find) {
            let first = self.everyday.asked.is_none();
            self.everyday.asked = Some(find.clone());
            self.everyday.at = None;
            let view = self.everyday.view.as_ref();
            let parent = view.and_then(|v| v.bookmarks.value.parent);
            self.find_bookmarks(find.clone(), parent.filter(|_| !first), cx);
        }
        let mut rows = self.kept_pages();
        let view = self.everyday.view.as_ref().map(|v| v.bookmarks.clone());
        let path = view.as_ref().map(|v| v.value.path.clone());
        let path = path.unwrap_or_default();
        let mut read = view
            .as_ref()
            .is_some_and(|v| v.revision > 0 && v.value.query == find);
        // A lone folder is no choice to make: the place opens in it.
        if let ([only], true, true) = (&*rows, path.is_empty(), find.is_empty())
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
        let failed = self.everyday.library.failed;
        let none = if !rows.is_empty() || !(read || failed) {
            None
        } else if failed {
            Some(
                Empty::new("Couldn’t read your bookmarks", "Nothing is lost.").action(
                    Button::new("read-again", "Try again").on_press(act(cx, |s, _, cx| {
                        s.everyday.asked = None;
                        s.everyday.library.failed = false;
                        cx.notify();
                    })),
                ),
            )
        } else if !looked.is_empty() {
            let how = "Try fewer letters, or a word from its address.";
            Some(Empty::new("No bookmark like that", how).action(self.elsewhere(cx)))
        } else if !path.is_empty() {
            Some(Empty::new(
                "An empty folder",
                "Drag bookmarks onto it, or make a folder inside.",
            ))
        } else {
            let how = match self.keys_of("bookmark.add") {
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
        let icon = |id: &'static str, sign, name: &'static str| {
            Button::icon(id, sign, name).kind(ButtonKind::Bare)
        };
        let add = icon("add-address", Sign::Link, "Add an address")
            .on_press(act(cx, |s, w, cx| s.prompt_address(false, w, cx)));
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let add = crate::shell::check::locate(add, self.places.control.clone());
        let folder = icon("new-folder", Sign::Add, "New folder")
            .on_press(act(cx, |this, window, cx| this.new_folder(window, cx)));
        let tools = vec![add.into_any_element(), folder.into_any_element()];
        let mut chips = self.library_chips(&words, &looked, cx);
        let found = rows.iter().take(40).filter_map(|n| n.url.as_deref());
        chips.extend(self.site_offer(&looked, found, cx));
        // Words are looked for in all of them, so no folder is named then.
        let inside = looked.is_empty() && !path.is_empty();
        let title = inside.then(|| self.render_crumbs(&path, cx));
        let head = self.library_head(title, tools, line, chips, cx);
        let below = !looked.is_empty() && !rows.is_empty();
        let count = rows.len();
        // As wide as the other two, so that nothing moves between them.
        let wide = place::column(width);
        let (across, tile) = tile::across(wide);
        self.everyday.library.across = across;
        let lines = count.div_ceil(across);
        self.list_place(
            super::everyday::ListPlace {
                name: "bookmarks",
                wide,
                head,
                rows: lines + usize::from(below),
                none,
            },
            move |this, n, window, cx| {
                let line = tile::line(tile);
                if n == lines {
                    return line.child(this.elsewhere(cx)).into_any_element();
                }
                let from = n * across;
                let shown = (from..count.min(from + across))
                    .map(|n| this.bookmark_tile(n, &rows[n], tile, window, cx));
                line.children(shown.collect::<Vec<_>>()).into_any_element()
            },
            cx,
        )
    }

    fn find_bookmarks(&mut self, find: String, parent: Option<i64>, cx: &mut Context<Self>) {
        self.everyday.library.failed = false;
        let ask = if find.is_empty() {
            BookmarkAsk::Folder(parent)
        } else {
            BookmarkAsk::Search(find)
        };
        self.browse_then(
            Ask::Bookmarks(ask),
            |s, done, _| s.everyday.library.failed = done.is_err(),
            cx,
        );
    }

    /// The folders down to the open one. What is let go on one goes there.
    fn render_crumbs(&self, path: &[&BookmarkNode], cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let sole = self.everyday.sole;
        let ink = look.focus;
        let above = &path[..path.len() - 1];
        let mut steps = vec![(sole, SharedString::from("Bookmarks"))];
        steps.extend(above.iter().map(|n| (Some(n.id), n.title.clone().into())));
        let title: SharedString = path[path.len() - 1].title.clone().into();
        // The words of the first stand where every other name of a place does.
        let mut crumbs = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(space::s2())
            .ml(-size::pad_s().1);
        for (n, (id, name)) in steps.into_iter().enumerate() {
            let step = Button::new(("crumb", n), name)
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
                .on_press(act(cx, move |s, w, cx| s.open_folder(id, w, cx)));
            crumbs = crumbs.child(
                div()
                    .id(("crumb-place", n))
                    .flex_none()
                    .rounded(radius::row())
                    .drag_over::<Carried>(move |el, _, _, _| el.bg(ink.opacity(0.14)))
                    .on_drop(cx.listener(move |s, carried: &Carried, _, cx| {
                        s.put_bookmark(carried.id, id, u32::MAX, cx)
                    }))
                    .child(step),
            );
            crumbs = crumbs.child(
                Glyph::new(Sign::Next)
                    .size(size::icon_s())
                    .color(look.ink.faint),
            );
        }
        crumbs
            .child(
                div()
                    .id("place-name")
                    .role(gpui::Role::Heading)
                    .aria_label(title.clone())
                    .min_w_0()
                    .pl(space::s4())
                    .one_line()
                    .step(text::heading())
                    .text_color(look.ink.primary)
                    .child(title),
            )
            .into_any_element()
    }

    /// The tools of one bookmark, wherever it stands.
    fn bookmark_tools(&self, n: usize, node: &BookmarkNode, cx: &Context<Self>) -> [Button; 2] {
        let id = node.id as usize;
        [
            more_button(("mark-more", id), Subject::Kept(node.id), cx),
            Button::icon(("remove-mark", id), Sign::Close, "Remove")
                .size(ButtonSize::Small)
                .on_press(act(cx, move |this, _, cx| this.remove_bookmark(n, cx))),
        ]
    }

    pub(in crate::shell) fn render_kept_menu(&self, id: i64, cx: &Context<Self>) -> Option<Menu> {
        let rows = self.kept_pages();
        let row = rows.iter().position(|n| n.id == id)?;
        let node = rows.get(row)?.clone();
        let mut first = Vec::new();
        if let Some(url) = &node.url {
            first.push(
                self.item("mark-new", "Open as new page", cx, move |s, w, cx| {
                    s.open_bookmark(row, true, w, cx)
                })
                .sign(Sign::Open),
            );
            first.push(self.copy_item(url.clone(), cx));
        }
        first.push(
            self.item("mark-rename", "Rename", cx, move |s, w, cx| {
                s.rename_bookmark(&node, w, cx)
            })
            .sign(Sign::Rename),
        );
        let remove = self
            .item("mark-remove", "Remove", cx, move |s, _, cx| {
                s.remove_bookmark(row, cx)
            })
            .sign(Sign::Delete);
        Some(
            Menu::new("mark-menu", size::menu_choices())
                .group(first)
                .group(vec![remove]),
        )
    }

    /// Lets it be carried, and others be let go on it.
    fn carries(
        &self,
        n: usize,
        node: &BookmarkNode,
        el: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (folder, ink) = (node.is_folder(), cx.look().focus);
        let url = node.url.as_deref().unwrap_or_default();
        let name = page_name(&node.title, url).into();
        let carried = Carried { id: node.id, name };
        let el = div()
            .id(("bookmark-place", node.id as usize))
            .rounded(radius::card())
            .when(self.in_a_folder(), |el| {
                el.on_drag(carried, |carried, _, _, cx| cx.new(|_| carried.clone()))
                    .drag_over::<Carried>(move |el, _, _, _| {
                        if folder {
                            el.bg(ink.opacity(0.14))
                        } else {
                            el.border_l_2().border_color(ink)
                        }
                    })
                    .on_drop(cx.listener(move |this, carried: &Carried, _, cx| {
                        this.drop_bookmark(carried, n, cx)
                    }))
            })
            .child(el);
        with_menu(el, Subject::Kept(node.id), cx)
    }

    fn bookmark_name(node: &BookmarkNode) -> SharedString {
        match node.url.as_deref() {
            None if node.title.trim().is_empty() => "Untitled".into(),
            url => page_name(&node.title, url.unwrap_or_default()).into(),
        }
    }

    fn bookmark_editor(&self, node: &BookmarkNode) -> Option<gpui_component::input::Input> {
        let editing = self.everyday.editing.as_ref()?;
        (editing.0 == node.id).then(|| row_editor(&editing.1, "Name"))
    }

    fn bookmark_tile(
        &mut self,
        n: usize,
        node: &BookmarkNode,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = Self::bookmark_name(node);
        let here = self.everyday.at == Some(n);
        let about = self.menu_subject(cx) == Some(Subject::Kept(node.id));
        let (shown, under) = match &node.url {
            Some(url) => {
                let site = crate::media::site(url).unwrap_or_default();
                let picture = self.kept_picture(url, false, cx);
                let icon = match self.site_lead(url, &name) {
                    zephium_ui::parts::Lead::Picture(icon) => Some(icon),
                    _ => None,
                };
                let name = site.clone().into();
                let page = Shown::Page {
                    picture,
                    icon,
                    name,
                };
                (page, SharedString::from(site))
            }
            None => {
                let view = self.everyday.view.as_ref();
                let inside = view.map(|v| v.bookmarks.value.inside.clone());
                let inside = inside.and_then(|all| all.get(&node.id).cloned());
                let pictures = inside.unwrap_or_default();
                let pictures = pictures
                    .iter()
                    .map(|url| self.kept_picture(url, true, cx))
                    .collect();
                let under = match node.children {
                    0 => "Empty".to_owned(),
                    1 => "1 inside".to_owned(),
                    n => format!("{n} inside"),
                };
                (Shown::Folder(pictures), under.into())
            }
        };
        let mut tile = Tile::new(("tile", node.id as usize), wide, shown, name, under)
            .cursor(here || about, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |this, window, cx| {
                this.open_bookmark(n, false, window, cx)
            }));
        if let Some(editor) = self.bookmark_editor(node) {
            return tile.editor(editor).into_any_element();
        }
        for tool in self.bookmark_tools(n, node, cx) {
            tile = tile.action(tool);
        }
        self.carries(n, node, tile.into_any_element(), cx)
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
