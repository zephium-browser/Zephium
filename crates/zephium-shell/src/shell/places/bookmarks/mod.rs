//! Pages a person keeps. They are found by what they were about: the words
//! in them, why they were kept, and how they look. Collections hold those
//! that belong together, and a whole one opens as a workspace.

mod draw;
mod keep;

use std::rc::Rc;

use gpui::{AppContext as _, Context, Entity, SharedString, Window};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::bookmarks::BookmarkNode;
use zephium_host::bookmarks::{BookmarkAsk, BookmarkList, Showing};
use zephium_host::contract::Ask;
use zephium_ui::parts::Menu;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use super::everyday::Run;
use super::hands::At;
use super::history::page_name;
use super::listed::{key, Of};
use crate::model::{self as m, Intent, Open, Origin};
use crate::shell::Shell;

const HERE: At = At::List(Of::Bookmarks);
/// So many to read are shown before the collections.
const LATER: usize = 3;

/// What of the bookmarks is looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Stand {
    /// What there is to read, the collections, and what was kept last.
    #[default]
    Front,
    In(i64),
    Later,
    Offline,
    All,
}

/// A head over some of the rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    Later,
    Collections,
    Recent,
    Found,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Line {
    /// The page in front, and whether it is kept.
    Here,
    /// The name of the open collection and what can be done with all of it.
    Head,
    Part(Part, usize),
    /// So many of the pages and collections, from this one on: one in a
    /// list, as many as there is room for on the wall.
    Row(usize, usize),
    /// The same for collections, and whether the place for another is the last.
    Folders(usize, usize, bool),
    Empty(&'static str),
    Elsewhere,
}

type Editing = (i64, Entity<InputState>, gpui::Subscription);

#[derive(Default)]
pub(in crate::shell) struct Kept {
    stand: Stand,
    nodes: Vec<BookmarkNode>,
    lines: Vec<Line>,
    /// The line each of `nodes` is in.
    line_of: Vec<usize>,
    made: Option<u64>,
    /// Which part the lines are of, and how deep it lies.
    laid: (u64, usize),
    naming: Option<Editing>,
    why: Option<Editing>,
    /// Kept a moment ago, so it is asked why.
    just: Option<i64>,
    /// The page in front that was asked about.
    here: Option<String>,
    across: usize,
    /// The same for collections.
    stands: usize,
    checking: Option<gpui::Task<()>>,
    /// The one to be brought into sight once it is there.
    reveal: Option<i64>,
    /// How far the front was scrolled when something in it was opened.
    front: Option<gpui::ListOffset>,
}

fn name_of(node: &BookmarkNode) -> SharedString {
    match node.url.as_deref() {
        None if node.title.trim().is_empty() => "Untitled".into(),
        url => page_name(&node.title, url.unwrap_or_default()).into(),
    }
}

fn pages(n: u32) -> String {
    match n {
        0 => "Empty".into(),
        1 => "1 page".into(),
        n => format!("{n} pages"),
    }
}

impl Shell {
    fn kept_list(&self) -> Option<&BookmarkList> {
        Some(&self.everyday.view.as_ref()?.bookmarks.value)
    }

    /// Which part of them is shown, and how deep it lies.
    pub(super) fn bookmarks_at(&self) -> (u64, usize) {
        self.everyday.kept.laid
    }

    /// What the list shows now, for a check.
    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub(in crate::shell) fn kept_pages(&self) -> &[BookmarkNode] {
        &self.everyday.kept.nodes
    }

    fn kept_node(&self, id: i64) -> Option<BookmarkNode> {
        let here = self.everyday.kept.nodes.iter().find(|n| n.id == id);
        let list = self.kept_list()?;
        here.or_else(|| list.collections.iter().find(|n| n.id == id))
            .or_else(|| list.path.iter().find(|n| n.id == id))
            .cloned()
    }

    pub(super) fn bookmark_rows(&self) -> Vec<usize> {
        (0..self.everyday.kept.nodes.len()).collect()
    }

    /// The line of the list that shows this one.
    pub(super) fn bookmark_line(&self, at: usize) -> usize {
        self.everyday.kept.line_of.get(at).copied().unwrap_or(0)
    }

    /// How many stand beside each other.
    pub(super) fn kept_across(&self) -> usize {
        let kept = &self.everyday.kept;
        let at = self
            .listed(Of::Bookmarks)
            .at
            .and_then(|at| kept.nodes.get(at));
        match at.is_some_and(BookmarkNode::is_folder) {
            true => kept.stands.max(1),
            false => kept.across.max(1),
        }
    }

    fn keep(&mut self, ask: BookmarkAsk, cx: &mut Context<Self>) {
        self.browse(Ask::Bookmarks(ask), cx);
    }

    /// Goes to another part of them, with nothing looked for.
    pub(super) fn stand_at(&mut self, stand: Stand, w: &mut Window, cx: &mut Context<Self>) {
        self.clear_line(HERE, w, cx);
        if self.everyday.kept.stand == Stand::Front {
            let list = &self.listed(Of::Bookmarks).list;
            self.everyday.kept.front = Some(list.logical_scroll_top());
        }
        self.everyday.kept.stand = stand;
        let list = self.listed_mut(Of::Bookmarks);
        (list.at, list.site) = (None, None);
        list.to_top();
        cx.notify();
    }

    /// What is typed is looked for in all of them.
    pub(super) fn look_everywhere(&mut self) {
        self.everyday.kept.stand = Stand::Front;
    }

    /// What was read need not stay in memory while nobody sees it.
    pub(super) fn forget_bookmarks(&mut self) {
        let kept = &mut self.everyday.kept;
        *kept = Kept {
            stand: kept.stand,
            just: kept.just,
            checking: kept.checking.take(),
            front: kept.front,
            ..Kept::default()
        };
    }

    pub(in crate::shell) fn open_collection(
        &mut self,
        id: i64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stand_at(Stand::In(id), w, cx);
        self.bring(super::Panel::Bookmarks, cx);
    }

    /// Back to what the open one was come to from.
    fn above(&self) -> (Stand, SharedString) {
        let path = self.kept_list().map(|v| v.path.clone()).unwrap_or_default();
        match (self.everyday.kept.stand, &path[..]) {
            (Stand::In(_), [.., above, _]) => (Stand::In(above.id), name_of(above)),
            _ => (Stand::Front, "Bookmarks".into()),
        }
    }

    pub(in crate::shell) fn leave_collection(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.everyday.kept.stand == Stand::Front {
            return false;
        }
        let was = self.everyday.kept.stand;
        let (to, _) = self.above();
        self.stand_at(to, w, cx);
        self.focus_at(HERE, w, cx);
        // The keyboard goes back to the one that was open.
        if let Stand::In(id) = was {
            self.everyday.kept.made = None;
            self.everyday.kept.here = None;
            self.everyday.kept.reveal = Some(id);
        }
        true
    }

    pub(super) fn open_bookmark(
        &mut self,
        row: usize,
        new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(node) = self.everyday.kept.nodes.get(row).cloned() else {
            return;
        };
        match node.url {
            Some(url) => self.visit_address(url, node.title, new, window, cx),
            None => {
                self.stand_at(Stand::In(node.id), window, cx);
                self.focus_at(HERE, window, cx);
            }
        }
    }

    /// The one of that page, where it is kept, goes as it does by a press.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn kept_page(&self, url: &str) -> Option<BookmarkNode> {
        let mut all = self.kept_list()?.rows.iter();
        all.find(|node| node.url.as_deref() == Some(url)).cloned()
    }

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn let_kept_go(&mut self, node: BookmarkNode, cx: &mut Context<Self>) {
        self.remove_kept(node, cx);
    }

    pub(super) fn remove_bookmark(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(node) = self.everyday.kept.nodes.get(row).cloned() {
            self.remove_kept(node, cx);
        }
    }

    fn remove_kept(&mut self, node: BookmarkNode, cx: &mut Context<Self>) {
        let name = name_of(&node);
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Remove(node.id)),
            move |this, done, cx| match done {
                Ok(()) => {
                    if this.everyday.kept.stand == Stand::In(node.id) {
                        this.everyday.kept.stand = Stand::Front;
                    }
                    let gone = this.kept_list().map(|v| v.gone.to_vec());
                    let forget = this.store.link.forget_pictures(gone.unwrap_or_default());
                    cx.spawn(async move |_, _| forget.await).detach();
                    let undo: Run = Rc::new(|this: &mut Shell, _, cx| {
                        this.unsay(cx);
                        this.keep(BookmarkAsk::Restore, cx);
                    });
                    let words = match node.pages {
                        0 => format!("Removed “{name}”"),
                        1 => format!("Removed “{name}” and the page in it"),
                        n => format!("Removed “{name}” and the {n} pages in it"),
                    };
                    this.say(Sign::Delete, words, Some(("Undo", undo)), cx);
                }
                Err(words) => this.notice(words, cx),
            },
            cx,
        );
    }

    /// Moves the chosen one by a place, kept within its own kind: collections
    /// come first.
    pub(super) fn shift_bookmark(&mut self, by: isize, cx: &mut Context<Self>) {
        if !self.in_a_folder() {
            return;
        }
        let rows = &self.everyday.kept.nodes;
        let at = self.listed(Of::Bookmarks).at;
        let Some((at, node)) = at.and_then(|at| Some((at, rows.get(at)?.clone()))) else {
            return;
        };
        let to = at.saturating_add_signed(by);
        let over = rows.get(to);
        if to == at || over.is_none_or(|n| n.is_folder() != node.is_folder()) {
            return;
        }
        self.keep(
            BookmarkAsk::Move {
                id: node.id,
                parent: node.parent,
                index: to as u32,
            },
            cx,
        );
    }

    /// The list shows a collection as it is, in the order it was given.
    fn in_a_folder(&self) -> bool {
        matches!(self.everyday.kept.stand, Stand::In(_))
            && self.kept_list().is_some_and(|v| v.query.is_empty())
    }

    fn drop_bookmark(&mut self, id: i64, row: usize, cx: &mut Context<Self>) {
        let rows = &self.everyday.kept.nodes;
        let Some(over) = rows.get(row).filter(|over| over.id != id) else {
            return;
        };
        let (parent, index) = if over.is_folder() {
            (Some(over.id), u32::MAX)
        } else if self.in_a_folder() {
            // It takes the place of the one it was let go on.
            (over.parent, row as u32)
        } else {
            return;
        };
        self.put_bookmark(id, parent, index, cx);
    }

    fn put_bookmark(&mut self, id: i64, parent: Option<i64>, index: u32, cx: &mut Context<Self>) {
        let of = parent.and_then(|id| self.kept_node(id));
        let from = self.kept_node(id).and_then(|n| n.parent);
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Move { id, parent, index }),
            move |this, done, cx| match (done, of) {
                (Err(words), _) => this.notice(words, cx),
                (Ok(()), Some(of)) if Some(of.id) != from => {
                    let undo: Run = Rc::new(move |this: &mut Shell, _, cx| {
                        this.unsay(cx);
                        let back = BookmarkAsk::Move {
                            id,
                            parent: from,
                            index: u32::MAX,
                        };
                        this.keep(back, cx);
                    });
                    let words = format!("Moved to {}", name_of(&of));
                    this.say(Sign::Folder, words, Some(("Undo", undo)), cx)
                }
                _ => {}
            },
            cx,
        );
    }

    // What is written about them ----------------------------------------------

    /// Out of what is written over a row. Whether there was something.
    pub(super) fn fold_kept(&mut self, cx: &mut Context<Self>) -> bool {
        let kept = &mut self.everyday.kept;
        let some = kept.naming.take().is_some() | kept.why.take().is_some();
        if some {
            kept.just = None;
            cx.notify();
        }
        some
    }

    fn write_over(
        &mut self,
        id: i64,
        words: String,
        placeholder: &'static str,
        done: fn(&mut Self, i64, String, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Editing {
        let input = cx.new(|cx| {
            let input = InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(words);
            input.focus(window, cx);
            input
        });
        let sub = cx.subscribe_in(&input, window, move |this, input, e: &InputEvent, w, cx| {
            if !matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                return;
            }
            let kept = &mut this.everyday.kept;
            let open = [&kept.naming, &kept.why].into_iter().flatten();
            if !open.into_iter().any(|(_, open, _)| open == input) {
                return;
            }
            kept.naming.take_if(|open| open.1 == *input);
            kept.why.take_if(|open| open.1 == *input);
            kept.just = None;
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.focus_at(HERE, w, cx);
            }
            done(this, id, input.read(cx).value().trim().to_owned(), cx);
            cx.notify();
        });
        (id, input, sub)
    }

    fn rename_bookmark(
        &mut self,
        node: &BookmarkNode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fold_kept(cx);
        let editing = self.write_over(
            node.id,
            node.title.clone(),
            "Name",
            |this, id, title, cx| {
                let same = this.kept_node(id).is_none_or(|n| n.title == title);
                if !title.is_empty() && !same {
                    let url = None;
                    this.keep(BookmarkAsk::Edit { id, title, url }, cx);
                }
            },
            window,
            cx,
        );
        self.everyday.kept.naming = Some(editing);
        cx.notify();
    }

    /// Asks why it is kept, where it stands.
    fn write_why(&mut self, id: i64, why: String, window: &mut Window, cx: &mut Context<Self>) {
        self.fold_kept(cx);
        let editing = self.write_over(
            id,
            why,
            "Why did you keep it?",
            |this, id, why, cx| {
                let known = this.kept_node(id).map(|n| n.kept.why);
                if known.as_ref() != Some(&why) && !(known.is_none() && why.is_empty()) {
                    this.keep(BookmarkAsk::Why { id, why }, cx);
                }
            },
            window,
            cx,
        );
        self.everyday.kept.why = Some(editing);
        cx.notify();
    }

    pub(super) fn new_collection(
        &mut self,
        with: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = match self.everyday.kept.stand {
            Stand::In(id) if with.is_none() => Some(id),
            _ => None,
        };
        let window = window.window_handle();
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::NewFolder {
                parent,
                title: "New collection".into(),
            }),
            move |this, done, cx| {
                if let Err(words) = done {
                    return this.notice(words, cx);
                }
                let Some(made) = this.kept_list().and_then(|v| v.added) else {
                    return;
                };
                if let Some(id) = with {
                    let parent = Some(made);
                    this.keep(
                        BookmarkAsk::Move {
                            id,
                            parent,
                            index: u32::MAX,
                        },
                        cx,
                    );
                }
                let shell = cx.weak_entity();
                // It asks for its name at once.
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            if let Some(node) = this.kept_node(made) {
                                this.everyday.kept.reveal = Some(made);
                                this.rename_bookmark(&node, window, cx);
                            }
                        });
                    });
                });
            },
            cx,
        );
    }

    /// All pages of a collection as a workspace of their own, by its name.
    /// None of them is loaded before it is looked at.
    pub(super) fn collection_to_workspace(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(node) = self.kept_node(id) else {
            return;
        };
        let pages = self.store.link.collection_pages(id);
        let name = name_of(&node).to_string();
        cx.spawn_in(window, async move |this, cx| {
            let pages = pages.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let pages: Vec<_> = pages
                    .into_iter()
                    .filter(|(_, url)| zephium_core::product::valid_url(url))
                    .map(|(title, url)| (Open::Page { url, title }, None))
                    .collect();
                if pages.is_empty() {
                    return this.notice("There are no pages in it yet", cx);
                }
                this.show_panel(None, cx);
                this.leave_workspace(window, cx);
                this.then(
                    m::Ask::Edit(Intent::CreateWorkspace(name)),
                    move |this, done, window, cx| {
                        let made = done.is_some();
                        this.switched(done, window, cx);
                        if !made {
                            return;
                        }
                        let open = Intent::Open {
                            content: Open::Batch(pages),
                            origin: Origin::Field,
                        };
                        this.then(m::Ask::Edit(open), |this, done, _, cx| {
                            if done.is_none() {
                                return this.notice("Couldn’t open these pages. Try again.", cx);
                            }
                            this.show_all(cx);
                        });
                    },
                );
            });
        })
        .detach();
    }

    pub(in crate::shell) fn render_kept_menu(&self, id: i64, cx: &Context<Self>) -> Option<Menu> {
        let node = self.kept_node(id)?;
        let row = self.everyday.kept.nodes.iter().position(|n| n.id == id);
        let menu = Menu::new("mark-menu", size::menu_wide());
        let rename = {
            let node = node.clone();
            let run = move |s: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                s.rename_bookmark(&node, w, cx)
            };
            self.item("mark-rename", "Rename", cx, run)
                .sign(Sign::Rename)
        };
        let remove = {
            let node = node.clone();
            let run = move |s: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                s.remove_kept(node.clone(), cx)
            };
            self.item("mark-remove", "Remove", cx, run)
                .sign(Sign::Delete)
        };
        let Some(url) = node.url.clone() else {
            let open = self
                .item(
                    "mark-workspace",
                    "Open as a workspace",
                    cx,
                    move |s, w, cx| s.collection_to_workspace(id, w, cx),
                )
                .sign(Sign::Canvas);
            let inside = self
                .item(
                    "mark-inside",
                    "New collection inside",
                    cx,
                    move |s, w, cx| {
                        s.stand_at(Stand::In(id), w, cx);
                        s.new_collection(None, w, cx)
                    },
                )
                .sign(Sign::Add);
            return Some(
                menu.group(vec![open])
                    .group(vec![rename, inside])
                    .group(vec![remove]),
            );
        };
        let mut first = Vec::new();
        if let Some(row) = row {
            first.push(
                self.item("mark-new", "Open as new page", cx, move |s, w, cx| {
                    s.open_bookmark(row, true, w, cx)
                })
                .sign(Sign::Open),
            );
        }
        first.push(self.copy_item(url, cx));
        let why = node.kept.why.clone();
        let says = if why.is_empty() {
            "Say why you kept it"
        } else {
            "Change why you kept it"
        };
        let later = node.kept.later.is_some();
        let read = if later {
            "Take off “Read later”"
        } else {
            "Read later"
        };
        let about = vec![
            rename,
            self.item("mark-why", says, cx, move |s, w, cx| {
                s.write_why(id, why.clone(), w, cx)
            })
            .sign(Sign::Note),
            self.item("mark-later", read, cx, move |s, _, cx| {
                s.keep(BookmarkAsk::Later { id, later: !later }, cx)
            })
            .sign(Sign::Clock),
            self.item("mark-move", "Move to", cx, |_, _, _| {})
                .sign(Sign::Folder)
                .opens(self.collections_menu(id, node.parent, cx)),
        ];
        Some(menu.group(first).group(about).group(vec![remove]))
    }

    /// Every collection, to put one page into.
    fn collections_menu(&self, id: i64, now: Option<i64>, cx: &Context<Self>) -> Menu {
        const MOST: usize = 24;
        let all = self.kept_list().map(|v| v.collections.clone());
        let all = all.unwrap_or_default();
        let rows = all.iter().take(MOST).map(|node| {
            let to = node.id;
            let item = self.item(
                ("move-to", to as usize),
                name_of(node),
                cx,
                move |s, _, cx| s.put_bookmark(id, Some(to), u32::MAX, cx),
            );
            if now == Some(to) {
                item.ticked()
            } else {
                item
            }
        });
        let menu = Menu::new("move-menu", size::menu_choices());
        let menu = match all.is_empty() {
            true => menu,
            false => menu.group(rows.collect()),
        };
        let mut last = vec![self
            .item("move-new", "New collection", cx, move |s, w, cx| {
                s.new_collection(Some(id), w, cx)
            })
            .sign(Sign::Add)];
        if now.is_some() {
            last.push(
                self.item("move-out", "None", cx, move |s, _, cx| {
                    s.put_bookmark(id, None, u32::MAX, cx)
                })
                .sign(Sign::Close),
            );
        }
        menu.group(last)
    }

    // What the rows are ---------------------------------------------------------

    /// Asks the owner for what is looked at, once for each new thing.
    fn read_bookmarks(&mut self, find: &str, cx: &mut Context<Self>) {
        let stand = self.everyday.kept.stand;
        let what = format!("{stand:?} {find}");
        if !self.listed_mut(Of::Bookmarks).asks(&what) {
            return;
        }
        let ask = match stand {
            _ if !find.is_empty() => BookmarkAsk::Search(find.to_owned()),
            Stand::Front => BookmarkAsk::Folder(None),
            Stand::In(id) => BookmarkAsk::Folder(Some(id)),
            Stand::Later => BookmarkAsk::Show(Showing::Later),
            Stand::Offline => BookmarkAsk::Show(Showing::Offline),
            Stand::All => BookmarkAsk::Show(Showing::All),
        };
        self.browse_then(
            Ask::Bookmarks(ask),
            |s, done, _| s.listed_mut(Of::Bookmarks).failed = done.is_err(),
            cx,
        );
    }

    /// Whether what was read is what is looked for now.
    fn bookmarks_read(&self, find: &str) -> bool {
        let Some(view) = self.everyday.view.as_ref() else {
            return false;
        };
        let list = &view.bookmarks.value;
        let there = match self.everyday.kept.stand {
            _ if !find.is_empty() => true,
            Stand::Front => list.showing == Showing::Folder && list.parent.is_none(),
            Stand::In(id) => list.showing == Showing::Folder && list.parent == Some(id),
            Stand::Later => list.showing == Showing::Later,
            Stand::Offline => list.showing == Showing::Offline,
            Stand::All => list.showing == Showing::All,
        };
        view.bookmarks.revision > 0 && list.query == find && there
    }

    /// Puts what was read into lines, `across` beside each other.
    fn lay_bookmarks(&mut self, find: &str, (across, stands): (usize, usize), side: bool) {
        let Some(view) = self.everyday.view.clone() else {
            return;
        };
        let read = self.bookmarks_read(find);
        let site = self.listed(Of::Bookmarks).site.clone();
        let stand = self.everyday.kept.stand;
        let here = side && find.is_empty() && stand == Stand::Front && self.page_here().is_some();
        let made = key((
            std::sync::Arc::as_ptr(&view.bookmarks) as usize,
            (stand, find, &site),
            (across, stands, side, here),
        ));
        // What was there stands until the answer is here.
        if self.everyday.kept.made == Some(made) || !read {
            return;
        }
        let list = &view.bookmarks.value;
        self.everyday.kept.laid = match stand {
            Stand::Front => (0, 0),
            Stand::Later => (1, 1),
            Stand::Offline => (2, 1),
            Stand::All => (3, 1),
            Stand::In(id) => (4 + id.unsigned_abs(), 1 + list.path.len()),
        };
        let (mut nodes, mut lines) = (Vec::new(), Vec::new());
        let add = |lines: &mut Vec<Line>, nodes: &mut Vec<BookmarkNode>, some: &[BookmarkNode]| {
            let mut from = nodes.len();
            nodes.extend_from_slice(some);
            while from < nodes.len() {
                let count = across.min(nodes.len() - from);
                lines.push(Line::Row(from, count));
                from += count;
            }
        };
        // Without room for two they are rows like the rest.
        let shelves = |lines: &mut Vec<Line>,
                       nodes: &mut Vec<BookmarkNode>,
                       some: &[BookmarkNode],
                       more: bool| {
            if stands == 1 && !side {
                return add(lines, nodes, some);
            }
            // The way to one more fills up a line and never begins one.
            let more = more && (some.is_empty() || !some.len().is_multiple_of(stands));
            let from = nodes.len();
            nodes.extend_from_slice(some);
            let all = some.len() + usize::from(more);
            for at in (0..all).step_by(stands) {
                let count = stands.min(some.len() - at.min(some.len()));
                let last = more && at + stands >= all;
                lines.push(Line::Folders(from + at.min(some.len()), count, last));
            }
        };
        if !find.is_empty() {
            let words = find.to_lowercase();
            let named: Vec<_> = list
                .collections
                .iter()
                .filter(|n| site.is_none() && zephium_core::words::holds(&n.title, &words))
                .cloned()
                .collect();
            if !named.is_empty() {
                lines.push(Line::Part(Part::Collections, 0));
                shelves(&mut lines, &mut nodes, &named, false);
            }
            let found: Vec<_> = list
                .rows
                .iter()
                .filter(|node| {
                    let host = node.url.as_deref().and_then(crate::media::site);
                    site.as_ref().is_none_or(|site| {
                        host.is_some_and(|host| zephium_core::time::site_covers(site, &host))
                    })
                })
                .cloned()
                .collect();
            if !found.is_empty() {
                lines.push(Line::Part(Part::Found, found.len()));
                add(&mut lines, &mut nodes, &found);
            }
            if !nodes.is_empty() {
                lines.push(Line::Elsewhere);
            }
        } else if stand == Stand::Front {
            if here {
                lines.push(Line::Here);
            }
            if side && !list.later.is_empty() {
                lines.push(Line::Part(Part::Later, list.later.len()));
                let shown = list.later.len().min(LATER);
                add(&mut lines, &mut nodes, &list.later[..shown]);
            }
            if !list.recent.is_empty() || !list.collections.is_empty() {
                lines.push(Line::Part(Part::Collections, list.collections.len()));
                shelves(&mut lines, &mut nodes, &list.collections, true);
            }
            if !list.recent.is_empty() {
                lines.push(Line::Part(Part::Recent, 0));
                // What waits to be read stands above already.
                let recent = list.recent.iter();
                let recent = recent.filter(|n| !side || n.kept.later.is_none());
                add(&mut lines, &mut nodes, &recent.cloned().collect::<Vec<_>>());
            }
        } else {
            if side || matches!(stand, Stand::In(_)) {
                lines.push(Line::Head);
            }
            let (folders, pages): (Vec<_>, Vec<_>) =
                list.rows.iter().cloned().partition(|n| n.is_folder());
            // Collections and pages don't share a line of the wall.
            shelves(&mut lines, &mut nodes, &folders, false);
            add(&mut lines, &mut nodes, &pages);
            if nodes.is_empty() {
                lines.push(Line::Empty(match stand {
                    Stand::Later => "Nothing left to read.",
                    Stand::Offline => "All your pages are still online.",
                    _ => "Nothing in here yet. Drag a page onto it, or choose “Move to” in a page’s menu.",
                }));
            }
        }
        let mut line_of = vec![0; nodes.len()];
        for (n, line) in lines.iter().enumerate() {
            if let Line::Row(from, count) | Line::Folders(from, count, _) = line {
                line_of[*from..from + count].fill(n);
            }
        }
        let keys = lines.iter().map(|line| match line {
            Line::Row(from, count) | Line::Folders(from, count, _) => {
                let ids: Vec<_> = nodes[*from..from + count].iter().map(|n| n.id).collect();
                key((ids, matches!(line, Line::Folders(.., true))))
            }
            line => key(line),
        });
        let keys: Vec<_> = keys.collect();
        let was = self.listed(Of::Bookmarks).at;
        let was = was.and_then(|at| Some(self.everyday.kept.nodes.get(at)?.id));
        let kept = &mut self.everyday.kept;
        let brought = kept.reveal.take();
        let next = brought.or(was);
        let at = next.and_then(|id| nodes.iter().position(|n| n.id == id));
        (kept.across, kept.stands) = (across, stands);
        kept.made = Some(made);
        (kept.nodes, kept.lines, kept.line_of) = (nodes, lines, line_of);
        let line = at.map(|at| kept.line_of[at]);
        let line = line.filter(|_| brought.is_some());
        let front = kept
            .front
            .filter(|_| stand == Stand::Front && brought.is_some());
        let list = self.listed_mut(Of::Bookmarks);
        list.lay(keys);
        list.at = at;
        match (front, line) {
            (Some(front), _) => list.list.scroll_to(front),
            (_, Some(line)) => list.list.scroll_to_reveal_item(line),
            _ => {}
        }
    }
}

#[cfg(debug_assertions)]
impl Shell {
    pub fn rename_bookmark_at(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(node) = self.everyday.kept.nodes.get(row).cloned() {
            self.rename_bookmark(&node, window, cx);
        }
    }
}
