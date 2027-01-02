//! How the kept pages stand in the card and in the middle.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement,
    Pixels, Render, RenderImage, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_core::bookmarks::BookmarkNode;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::parts::beside::{self, Row, Said, Top};
use zephium_ui::parts::folder::{self, Folder};
use zephium_ui::parts::place::{self, Empty};
use zephium_ui::parts::tile::{self, Shown, Tile};
use zephium_ui::parts::{
    Body, Button, ButtonKind, ButtonSize, Lead, Menu, Opens, Tone, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{line, radius, size, space, text, ActiveLook as _, Depth, Look};

use super::super::everyday::row_editor;
use super::super::history::{more_button, with_menu};
use super::super::listed::{Drawn, Of};
use super::super::words::say_past;
use super::super::{act, Panel};
use super::{name_of, pages, Line, Part, Stand};
use crate::pages::workflows::Clock;
use crate::shell::menu::Subject;
use crate::shell::Shell;

/// What is being carried to another place.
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
            .lit(radius::groove(), look.edge(Relief::Raised, Reach::Control))
            .child(self.name.clone())
    }
}

impl Shell {
    pub(in crate::shell::places) fn render_bookmarks(
        &mut self,
        width: Pixels,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if side && self.lists_in_card(Panel::Bookmarks) {
            return self.collections_beside(cx);
        }
        self.ask_about_page(cx);
        let words = self.words_of(Of::Bookmarks, cx);
        let looked = self.looked_for(Of::Bookmarks, &words);
        // A site is looked for by its name, and only what is of it is shown.
        let site = looked.site.clone().unwrap_or_default();
        let find = format!("{words} {site}").trim().to_owned();
        self.read_bookmarks(&find, cx);
        let wall = !side && !self.listed(Of::Bookmarks).plain;
        let wide = match wall {
            true => place::content_width(width),
            false => place::column(width),
        };
        let (across, tile) = if wall { tile::across(wide) } else { (1, wide) };
        // In the card two of them stand beside each other.
        let stands = match (wall, side) {
            (true, _) => folder::across(wide),
            (_, true) => folder::two(width - beside::pad() * 2.),
            _ => (1, wide),
        };
        self.lay_bookmarks(&find, (across, stands.0), side);

        let stand = self.everyday.kept.stand;
        let failed = self.listed(Of::Bookmarks).failed;
        let room = if side {
            width - beside::pad() * 2.
        } else {
            wide
        };
        let bare = self.bare_bookmarks(&find);
        let none = bare.map(|unread| self.no_bookmarks(room, unread, !find.is_empty(), cx));
        // An address is written on the line, also where nothing is kept yet.
        let writes = self.listed(Of::Bookmarks).address;
        let alone = none.is_some() && find.is_empty() && !failed && !writes;

        let mut above = vec![self.bookmarks_top(side, stand, &find, cx)];
        let inside = side && stand != Stand::Front && find.is_empty() && !writes;
        if !alone && !inside {
            let mut chips = self.narrowed_by(Of::Bookmarks, &words, &looked, cx);
            let nodes = self.everyday.kept.nodes.iter().take(40);
            let found: Vec<_> = nodes.filter_map(|n| n.url.clone()).collect();
            let found = found.iter().map(String::as_str);
            chips.extend(self.site_offer(Of::Bookmarks, &looked, found, cx));
            let (find, _) = self.find_line(Of::Bookmarks, Vec::new(), window, cx);
            above.push(div().pt(space::s4()).child(find).into_any_element());
            above.extend(Self::chips(chips));
        }
        if alone && side && self.page_here().is_some() {
            // The first one is a press away.
            above.push(self.front_row(cx));
        }
        let marks = words;
        self.draw_list(
            Drawn {
                of: Of::Bookmarks,
                side,
                width,
                broad: wall,
                above,
                none,
            },
            move |this, n, window, cx| {
                let Some(line) = this.everyday.kept.lines.get(n).cloned() else {
                    return div().into_any_element();
                };
                match line {
                    Line::Here => this.front_row(cx),
                    Line::Head => this.collection_head(side, cx),
                    Line::Part(part, count) => this.kept_part(part, count, side, cx),
                    Line::Empty(words) => div()
                        .px(space::s8())
                        .py(space::s6())
                        .step(text::small())
                        .text_color(cx.look().ink.tertiary)
                        .child(words)
                        .into_any_element(),
                    Line::Elsewhere => this.elsewhere(Of::Bookmarks, cx),
                    Line::Folders(from, count, more) => {
                        let mut out: Vec<_> = (from..from + count)
                            .map(|at| this.kept_folder(at, stands.1, window, cx))
                            .collect();
                        if more {
                            let new =
                                Folder::none_yet("new-shelf-here", stands.1, "New collection");
                            let new =
                                new.on_press(act(cx, |s, w, cx| s.new_collection(None, w, cx)));
                            out.push(new.into_any_element());
                        }
                        folder::line(out, side).into_any_element()
                    }
                    Line::Row(at, _) if !wall => this.kept_row(at, &marks, side, window, cx),
                    Line::Row(from, count) => {
                        let tiles: Vec<_> = (from..from + count)
                            .map(|at| this.kept_tile(at, tile, window, cx))
                            .collect();
                        tile::line(tile, 2).children(tiles).into_any_element()
                    }
                }
            },
            cx,
        )
    }

    /// Whether something is said in place of the list, and whether that is
    /// that it could not be read.
    fn bare_bookmarks(&self, find: &str) -> Option<bool> {
        let read = self.bookmarks_read(find);
        // A part that could not be read says so, whatever stood there before.
        if self.listed(Of::Bookmarks).failed && !read {
            return Some(true);
        }
        let kept = &self.everyday.kept;
        (read && kept.nodes.is_empty() && (!find.is_empty() || kept.stand == Stand::Front))
            .then_some(false)
    }

    fn no_bookmarks(
        &mut self,
        width: Pixels,
        failed: bool,
        looked: bool,
        cx: &mut Context<Self>,
    ) -> Empty {
        if failed {
            let again = Button::new("read-again", "Try again").on_press(act(cx, |s, _, cx| {
                let list = s.listed_mut(Of::Bookmarks);
                (list.asked, list.failed) = (None, false);
                cx.notify();
            }));
            return Empty::new("Couldn’t read your bookmarks", "Nothing is lost.").action(again);
        }
        if looked {
            let how = "Try fewer letters, or another word from the page.";
            return Empty::new("No bookmark like that", how).action(
                div()
                    .ml(-space::s8())
                    .child(self.elsewhere(Of::Bookmarks, cx)),
            );
        }
        self.first_bookmarks(width, cx)
    }

    fn bookmarks_menu(&self, cx: &Context<Self>) -> Menu {
        let checking = self.everyday.kept.checking.is_some();
        let check = self.item(
            "check-pages",
            if checking {
                "Checking your pages…"
            } else {
                "Check if pages are still online"
            },
            cx,
            |s, _, cx| s.check_pages(cx),
        );
        Menu::new("bookmarks-menu", size::menu_wide() + space::s24())
            .group(vec![
                self.item("new-collection", "New collection", cx, |s, w, cx| {
                    s.new_collection(None, w, cx)
                })
                .sign(Sign::Add),
                self.item("add-address", "Add an address", cx, |s, w, cx| {
                    s.stand_at(Stand::Front, w, cx);
                    s.prompt_address(Of::Bookmarks, w, cx)
                })
                .sign(Sign::Link),
            ])
            .group(vec![
                check.sign(Sign::Offline),
                self.item(
                    "bring-more",
                    "Import from another browser",
                    cx,
                    |s, _, cx| s.show_bringing(cx),
                )
                .sign(Sign::Download),
            ])
    }

    fn bookmarks_top(
        &self,
        side: bool,
        stand: Stand,
        find: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let menu = self.bookmarks_menu(cx);
        if side {
            let top = if stand == Stand::Front || !find.is_empty() {
                return self
                    .list_top(Of::Bookmarks, side, Some(menu), cx)
                    .into_any_element();
            } else {
                let (_, name) = self.above();
                Top::new(name, self.side_inset()).back(act(cx, |s, w, cx| {
                    s.leave_collection(w, cx);
                }))
            };
            return self
                .top_end(top, Panel::Bookmarks, side, None, cx)
                .into_any_element();
        }
        let look = cx.look();
        let views = self.views(Of::Bookmarks, cx);
        let name = match stand {
            Stand::Front => "Bookmarks",
            Stand::Later => "Read later",
            Stand::Offline => "No longer online",
            Stand::All => "Everything you kept",
            Stand::In(_) => "",
        };
        let name = match stand {
            Stand::In(id) => self.kept_node(id).map(|n| name_of(&n)).unwrap_or_default(),
            _ => name.into(),
        };
        let back = (stand != Stand::Front).then(|| {
            let (_, name) = self.above();
            Button::icon("kept-back", Sign::Previous, format!("Back to {name}"))
                .kind(ButtonKind::Bare)
                .on_press(act(cx, |s, w, cx| {
                    s.leave_collection(w, cx);
                }))
        });
        self.top_end(
            // Its name begins where those of the tiles do.
            Top::new("", -space::s4())
                .head(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(space::s6())
                        .children(back)
                        .child(
                            div()
                                .min_w_0()
                                .one_line()
                                .step(text::heading())
                                .text_color(look.ink.primary)
                                .child(name),
                        ),
                )
                .end(views),
            Panel::Bookmarks,
            side,
            Some(menu),
            cx,
        )
        .into_any_element()
    }

    fn kept_part(&self, part: Part, count: usize, side: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let link = |id: &'static str, name: &'static str, to: Stand| {
            Button::new(id, name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on_press(act(cx, move |s, w, cx| s.stand_at(to, w, cx)))
                .into_any_element()
        };
        let (name, count, end) = match part {
            Part::Later => (
                "Read later",
                count,
                (count > super::LATER).then(|| link("all-later", "Show all", Stand::Later)),
            ),
            Part::Collections => (
                "Collections",
                0,
                Some(
                    Button::icon("new-shelf", Sign::Add, "New collection")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, |s, w, cx| s.new_collection(None, w, cx)))
                        .into_any_element(),
                ),
            ),
            Part::Recent => ("Recent", 0, Some(link("all-kept", "Show all", Stand::All))),
            Part::Found => ("Pages", count, None),
        };
        if side || self.listed(Of::Bookmarks).plain {
            return beside::part(name, count, end, &look).into_any_element();
        }
        tile::head(name, &look).children(end).into_any_element()
    }

    // The page in front --------------------------------------------------------

    /// The page in front, the one press that keeps it, and where it is kept.
    fn front_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let Some((url, title)) = self.page_here() else {
            return div().into_any_element();
        };
        let list = self.kept_list();
        let known = list.and_then(|v| v.current.clone());
        let known = known.filter(|(of, _)| *of == url).and_then(|(_, id)| id);
        let kept_in = list.map(|v| v.current_in.clone()).unwrap_or_default();
        let name = super::super::history::page_name(&title, &url);
        let lead = self
            .site_lead(&url, &name)
            .draw(look.ink.secondary, &look)
            .into_any_element();
        let row = Row::new("page-in-front", name).lead(lead);
        let Some(id) = known else {
            let keep = Button::new("keep-page", "Keep")
                .kind(ButtonKind::Soft)
                .size(ButtonSize::Small)
                .on_press(act(cx, |s, _, cx| s.keep_page(cx)));
            let keep = keep.help_keys(self.shortcut("bookmark.add"));
            return div()
                .pt(space::s4())
                .child(row.answer(keep))
                .into_any_element();
        };
        let within = match kept_in.is_empty() {
            true => "Kept".to_owned(),
            false => format!("Kept in {kept_in}"),
        };
        let named = list
            .map(|v| v.collections.clone())
            .and_then(|all| all.iter().find(|n| *n.title == *kept_in).map(|n| n.id))
            .filter(|_| !kept_in.is_empty());
        let parent = self.kept_node(id).map_or(named, |node| node.parent);
        let menu = self.collections_menu(id, parent, cx);
        let moves = Opens::new(
            "page-moves",
            |open, press| {
                Button::icon("page-moves-button", Sign::Folder, "Put in a collection")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on(open)
                    .on_press(move |window, cx| press(window, cx))
            },
            Body::Menu(menu),
        )
        .anchor(gpui::Anchor::TopRight);
        let why = self.everyday.kept.why.as_ref();
        let why = why.filter(|w| w.0 == id).map(|w| w.1.clone());
        let mut row = row.under(within).answer(moves);
        if let Some(input) = why {
            row = row.below(self.why_editor(&input, &look));
        } else if self.everyday.kept.just == Some(id) {
            row = row.answer(
                Button::new("say-why", "Say why")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| {
                        s.write_why(id, String::new(), w, cx)
                    })),
            );
        }
        div().pt(space::s4()).child(row).into_any_element()
    }

    fn why_editor(
        &self,
        input: &gpui::Entity<gpui_component::input::InputState>,
        look: &Look,
    ) -> AnyElement {
        let edge = zephium_ui::material::Edge::closed(look.focus.opacity(0.7), line::edge());
        div()
            .flex()
            .items_center()
            .h(size::control_m())
            .px(space::s8())
            .bg(look.tone.raised)
            .lit(radius::row(), edge)
            .child(row_editor(input, "Why you kept it"))
            .into_any_element()
    }

    // A collection --------------------------------------------------------------

    fn collection_head(&self, side: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let stand = self.everyday.kept.stand;
        let rows = self.kept_list().map(|v| v.rows.clone()).unwrap_or_default();
        let count = rows.iter().map(|n| if n.is_folder() { n.pages } else { 1 });
        let count: u32 = count.sum();
        let last = rows.iter().map(|n| n.added_at).max();
        let last = last.filter(|_| count > 1).and_then(Clock::local_at);
        let today = self.today();
        let (name, about, id) = match stand {
            Stand::In(id) => {
                let name = self.kept_node(id).map(|n| name_of(&n)).unwrap_or_default();
                let mut about = pages(count);
                if let Some((date, _)) = last {
                    let day = say_past(date, date, today);
                    let day = match date == today || today.add_days(-1) == Some(date) {
                        true => day.to_lowercase(),
                        false => day,
                    };
                    about.push_str(&format!(", the last one kept {day}"));
                }
                (name, about, Some(id))
            }
            Stand::Later => ("Read later".into(), pages(count), None),
            Stand::Offline => (
                "No longer online".into(),
                "Their words and pictures are still here.".to_owned(),
                None,
            ),
            _ => ("Everything you kept".into(), pages(count), None),
        };
        let does = id.map(|id| {
            div()
                .flex()
                .items_center()
                .gap(space::s6())
                .when(count > 0, |el| {
                    el.child(
                        Button::new("as-workspace", "Open as a workspace")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |s, w, cx| {
                                s.collection_to_workspace(id, w, cx)
                            })),
                    )
                })
                .child(more_button("collection-more", Subject::Kept(id), cx))
        });
        let title = side.then(|| match self.kept_editor(id) {
            Some(editor) => div().child(editor),
            None => div()
                .step(text::title())
                .text_color(look.ink.primary)
                .lines(2)
                .child(name),
        });
        div()
            .flex()
            // In the middle its name stands above, and there is a line for
            // the rest.
            .map(|el| match side {
                true => el.flex_col().gap(space::s4()).px(space::s8()),
                false => el.items_center().gap(space::s12()).px(space::s4()),
            })
            .pt(space::s4())
            .pb(space::s12())
            .children(title)
            .child(
                div()
                    .step(text::small())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(about),
            )
            .when(!side, |el| el.child(div().flex_1()))
            .children(does.map(|el| el.when(side, |el| el.pt(space::s6()))))
            .into_any_element()
    }

    /// In the card, while one of them stands whole in the middle.
    fn collections_beside(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let stand = self.everyday.kept.stand;
        let list = self.kept_list().cloned().unwrap_or_default();
        let sign = |sign| {
            Glyph::new(sign)
                .size(size::icon_m())
                .color(look.ink.secondary)
        };
        let line = |id: &'static str, name: &'static str, mark, count: usize, to: Stand| {
            let row = Row::new(id, name)
                .lead(sign(mark))
                .cursor(stand == to, false)
                .on_press(act(cx, move |s, w, cx| s.stand_at(to, w, cx)));
            match count {
                0 => row,
                n => row.end(n.to_string(), Tone::Plain),
            }
            .into_any_element()
        };
        let mut rows = vec![line("kept-front", "All", Sign::Bookmark, 0, Stand::Front)];
        rows.push(line(
            "kept-later",
            "Read later",
            Sign::Clock,
            list.later.len(),
            Stand::Later,
        ));
        if !list.offline.is_empty() {
            rows.push(line(
                "kept-offline",
                "No longer online",
                Sign::Offline,
                list.offline.len(),
                Stand::Offline,
            ));
        }
        let add = Button::icon("beside-new-shelf", Sign::Add, "New collection")
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .on_press(act(cx, |s, w, cx| s.new_collection(None, w, cx)));
        rows.push(
            beside::part("Collections", 0, Some(add.into_any_element()), &look).into_any_element(),
        );
        for node in list.collections.iter() {
            let to = Stand::In(node.id);
            let row = self
                .collection_row(node, None, cx)
                .cursor(stand == to, false)
                .on_press({
                    let id = node.id;
                    act(cx, move |s, w, cx| s.stand_at(Stand::In(id), w, cx))
                });
            rows.push(self.carried(node, None, row.into_any_element(), cx));
        }
        let top = self.list_top(Of::Bookmarks, true, None, cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .px(beside::pad())
            .step(text::body())
            .child(top)
            .child(
                div()
                    .id("collections-beside")
                    .role(gpui::Role::List)
                    .aria_label("Collections")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pt(space::s2())
                    .pb(space::s16())
                    .children(rows),
            )
            .into_any_element()
    }

    // Rows and tiles --------------------------------------------------------------

    fn kept_editor(&self, id: Option<i64>) -> Option<gpui_component::input::Input> {
        let (of, input, _) = self.everyday.kept.naming.as_ref()?;
        (Some(*of) == id).then(|| row_editor(input, "Name"))
    }

    fn site_mark(&self, url: &str, name: &str, look: &Look) -> AnyElement {
        self.site_lead(url, name)
            .draw(look.ink.secondary, look)
            .into_any_element()
    }

    fn collection_row(
        &mut self,
        node: &BookmarkNode,
        at: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Row {
        let look = cx.look();
        let inside = self.kept_list().map(|v| v.inside.clone());
        let inside = inside.and_then(|all| all.get(&node.id).cloned());
        let top: Vec<(Option<Arc<RenderImage>>, AnyElement)> = inside
            .unwrap_or_default()
            .iter()
            .take(3)
            .map(|url| {
                let mark = self.site_mark(url, url, &look);
                (self.kept_picture(url, true, cx), mark)
            })
            .collect();
        let id = node.id;
        let _ = at;
        Row::new(("kept", id as usize), name_of(node))
            .face(beside::pile(top, &look))
            .under(pages(node.pages))
            .does(more_button(
                ("kept-more", id as usize),
                Subject::Kept(id),
                cx,
            ))
    }

    fn kept_row(
        &mut self,
        at: usize,
        marks: &str,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(node) = self.everyday.kept.nodes.get(at).cloned() else {
            return div().into_any_element();
        };
        let look = cx.look();
        let id = node.id;
        let here = self.listed(Of::Bookmarks).at == Some(at);
        let about = self.menu_subject(cx) == Some(Subject::Kept(id));
        let mut row = match &node.url {
            None => self.collection_row(&node, Some(at), cx),
            Some(url) => {
                let name = name_of(&node);
                let site = crate::media::site(url).unwrap_or_default();
                let mark = self.site_mark(url, &name, &look);
                // What a page was seen as is mush at this size; what it says
                // of itself is not.
                let picture = node.kept.pictured.then(|| self.kept_picture(url, true, cx));
                let offline = node.kept.offline.is_some();
                let face = beside::thumb(
                    picture.flatten(),
                    mark,
                    beside::thumb_size(),
                    radius::mark(),
                    &look,
                )
                .when(offline, |el| el.opacity(0.5));
                let said = match &node.found {
                    Some(found) => Said::new(found.clone())
                        .marks(zephium_core::words::marks(found, marks))
                        .lines(if side { 2 } else { 1 }),
                    None if offline => Said::new("No longer online"),
                    None if !node.kept.why.is_empty() => Said::new(node.kept.why.clone())
                        .marks(zephium_core::words::marks(&node.kept.why, marks))
                        .ink(look.ink.secondary),
                    None => Said::new(site.clone()),
                };
                let more = if node.kept.later.is_some() {
                    // One press says that it was read.
                    Button::icon(("kept-read", id as usize), Sign::Tick, "Done reading")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, _, cx| {
                            s.keep(BookmarkAsk::Later { id, later: false }, cx)
                        }))
                } else {
                    more_button(("kept-more", id as usize), Subject::Kept(id), cx)
                };
                let row = Row::new(("kept", id as usize), name.clone())
                    .marks(zephium_core::words::marks(&name, marks))
                    .spoken(format!("{name}, {site}"))
                    .face(face)
                    .under(said)
                    .does(more);
                if offline {
                    row.quiet()
                } else {
                    row
                }
            }
        };
        row = row
            .cursor(here || about, here && window.last_input_was_keyboard())
            .on_press(act(cx, move |s, w, cx| s.open_bookmark(at, false, w, cx)));
        if let Some(editor) = self.kept_editor(Some(id)) {
            row = row.editor(editor);
        }
        let why = self.everyday.kept.why.as_ref().filter(|w| w.0 == id);
        if let Some(input) = why.map(|w| w.1.clone()) {
            row = row.below(self.why_editor(&input, &look));
        }
        self.carried(&node, Some(at), row.into_any_element(), cx)
    }

    fn kept_tile(
        &mut self,
        at: usize,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(node) = self.everyday.kept.nodes.get(at).cloned() else {
            return div().into_any_element();
        };
        let look = cx.look();
        let id = node.id;
        let name = name_of(&node);
        let here = self.listed(Of::Bookmarks).at == Some(at);
        let about = self.menu_subject(cx) == Some(Subject::Kept(id));
        let ring = here && window.last_input_was_keyboard();
        let mut tile = match &node.url {
            Some(url) => {
                let site = crate::media::site(url).unwrap_or_default();
                let picture = self.kept_picture(url, false, cx);
                let icon = match self.site_lead(url, &name) {
                    Lead::Picture(icon) => Some(icon),
                    _ => None,
                };
                let shown = Shown {
                    picture,
                    icon,
                    name: site.clone().into(),
                };
                let (under, ink) = if node.kept.offline.is_some() {
                    ("No longer online".to_owned(), look.ink.tertiary)
                } else if node.kept.why.is_empty() {
                    (site, look.ink.tertiary)
                } else {
                    (node.kept.why.clone(), look.ink.secondary)
                };
                Tile::new(("tile", id as usize), wide, shown, name.clone(), under)
                    .mark(self.site_mark(url, &name, &look))
                    .ink(ink)
            }
            None => return self.kept_folder(at, wide, window, cx),
        };
        tile = tile
            .cursor(here || about, ring)
            .on_press(act(cx, move |s, w, cx| s.open_bookmark(at, false, w, cx)));
        let why = self.everyday.kept.why.as_ref().filter(|w| w.0 == id);
        if let Some(input) = why.map(|w| w.1.clone()) {
            tile = tile.editor(row_editor(&input, "Why you kept it"));
        } else if let Some(editor) = self.kept_editor(Some(id)) {
            tile = tile.editor(editor);
        } else {
            tile = tile.action(more_button(
                ("tile-more", id as usize),
                Subject::Kept(id),
                cx,
            ));
        }
        self.carried(&node, Some(at), tile.into_any_element(), cx)
    }

    /// A collection, with the pages that were put in it last looking out.
    fn kept_folder(
        &mut self,
        at: usize,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(node) = self.everyday.kept.nodes.get(at).cloned() else {
            return div().into_any_element();
        };
        let id = node.id;
        let here = self.listed(Of::Bookmarks).at == Some(at);
        let about = self.menu_subject(cx) == Some(Subject::Kept(id));
        let ring = here && window.last_input_was_keyboard();
        let inside = self.kept_list().and_then(|v| v.inside.get(&id).cloned());
        let papers = inside.unwrap_or_default();
        let papers = papers.iter().take(folder::OUT);
        let papers = papers.filter_map(|url| self.looks_out(url, cx)).collect();
        let mut el = Folder::new(
            ("tile", id as usize),
            wide,
            name_of(&node),
            pages(node.pages),
        )
        .pages(papers)
        .cursor(here || about, ring)
        .on_press(act(cx, move |s, w, cx| s.open_bookmark(at, false, w, cx)));
        if let Some(editor) = self.kept_editor(Some(id)) {
            el = el.editor(editor);
        } else {
            if node.pages > 0 {
                let open = Button::icon(
                    ("tile-workspace", id as usize),
                    Sign::Canvas,
                    "Open as a workspace",
                );
                el = el.action(
                    open.size(ButtonSize::Small)
                        .on_press(act(cx, move |s, w, cx| {
                            s.collection_to_workspace(id, w, cx)
                        })),
                );
            }
            el = el.action(more_button(
                ("tile-more", id as usize),
                Subject::Kept(id),
                cx,
            ));
        }
        self.carried(&node, Some(at), el.into_any_element(), cx)
    }

    /// A page as it looks out of a folder: as it was seen, or else its mark.
    pub(in crate::shell) fn looks_out(
        &mut self,
        url: &str,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        self.kept_picture(url, false, cx).or_else(|| {
            let site = crate::media::site(url)?;
            self.board.borrow().site_icon(&site)
        })
    }

    /// Lets it be carried, and others be let go on it.
    fn carried(
        &self,
        node: &BookmarkNode,
        at: Option<usize>,
        el: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (id, folder, ink) = (node.id, node.is_folder(), cx.look().focus);
        let carried = Carried {
            id,
            name: name_of(node),
        };
        let takes = folder || self.in_a_folder();
        let el = div()
            .id(("kept-place", id as usize))
            .rounded(radius::groove())
            .on_drag(carried, |carried, _, _, cx| cx.new(|_| carried.clone()))
            .when(takes, |el| {
                el.drag_over::<Carried>(move |el, _, _, _| match folder {
                    true => el.bg(ink.opacity(0.14)),
                    false => el.border_t_1().border_color(ink),
                })
                .on_drop(cx.listener(
                    move |s, carried: &Carried, _, cx| match at {
                        Some(at) => s.drop_bookmark(carried.id, at, cx),
                        None if carried.id != id => {
                            s.put_bookmark(carried.id, Some(id), u32::MAX, cx)
                        }
                        None => {}
                    },
                ))
            })
            .child(el);
        with_menu(el, Subject::Kept(id), cx)
    }

    /// Asks once whether the page in front is kept.
    fn ask_about_page(&mut self, cx: &mut Context<Self>) {
        let here = self.page_here().map(|(url, _)| url);
        let known = self.kept_list().and_then(|v| v.current.as_ref());
        let known = known.map(|(url, _)| url.clone());
        if known == here {
            self.everyday.kept.here = None;
            return;
        }
        let Some(url) = here.filter(|url| self.everyday.kept.here.as_ref() != Some(url)) else {
            return;
        };
        self.everyday.kept.here = Some(url.clone());
        self.keep(BookmarkAsk::Current(url), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::bench::Bench;

    #[test]
    fn a_folder_that_could_not_be_read_says_so() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            let draw = |b: &mut Bench| -> anyhow::Result<()> {
                for _ in 0..3 {
                    b.cx.run_until_parked();
                    b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
                }
                Ok(())
            };
            b.update(|s, _, cx| s.show_panel(Some(Panel::Bookmarks), cx))?;
            draw(b)?;
            // One that is not there is refused, as one that can't be opened is.
            b.update(|s, w, cx| s.stand_at(Stand::In(999_999), w, cx))?;
            draw(b)?;
            b.settle(|_| true, |s| s.listed(Of::Bookmarks).failed)?;
            draw(b)?;
            let said = b.read(|s| s.bare_bookmarks(""));
            assert_eq!(
                said,
                Some(true),
                "a folder that failed looks like an empty one"
            );
            Ok(())
        })
    }
}
