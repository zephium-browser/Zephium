//! The start of a workspace: a canvas with nothing on it yet, and what there
//! is to put on it. It shows where the person was, and takes what they bring.
//! Today has its own sheet, see `shell::day`.

mod draw;
mod gather;

use gpui::{
    AppContext as _, Bounds, ClipboardEntry, Context, Entity, Pixels, SharedString, Subscription,
    Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_canvas::model::Rect;
use zephium_core::notes::{NoteCall, NoteQuery, NoteResponse, NoteSummary};
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::product::Book;
use zephium_ui::movement::Opening;
use zephium_ui::tokens::size;

pub(super) use self::draw::words_from;
use self::gather::{Thing, What};
use super::{side, Shell};
use crate::model::{Ask, CanvasBounds as _, Intent, ResourceId, WorkspaceId};

/// What an empty workspace remembers while it is one.
pub(super) struct Blank {
    /// The notes written last, for the workspace they were asked for.
    notes: Option<(WorkspaceId, Vec<NoteSummary>)>,
    listing: Option<gpui::Task<()>>,
    /// Its name, while it is written here.
    name: Option<(Entity<InputState>, Subscription)>,
    /// Whether anything of another browser was brought over, once known.
    brought: Option<bool>,
    /// Where the paper that is written on lies.
    sheet: Bounds<Pixels>,
    /// It is on its way from there to its place on the canvas.
    rise: Option<Rise>,
    /// How far the papers have made room for what stands at the bottom.
    sink: Opening,
}

impl Default for Blank {
    fn default() -> Self {
        Self {
            notes: None,
            listing: None,
            name: None,
            brought: None,
            sheet: Bounds::default(),
            rise: None,
            sink: Opening::rise(),
        }
    }
}

struct Rise {
    from: Bounds<Pixels>,
    /// Its place on the canvas.
    to: Rect,
    way: Opening,
    /// The note is there, under it.
    lies: bool,
}

/// Something it can do without anything at hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Note,
    Paste,
    File,
    Bring,
}

/// How far the way of a paper is when the others are out of sight.
pub(super) const GONE: f32 = 0.6;
/// How high the note is that a workspace begins with, as a part of its width.
const TALL: f32 = 0.34;

impl Shell {
    /// The name of the open workspace, when it has one of its own.
    fn own_name(&self) -> Option<String> {
        side::chosen(&self.store.state.canvas.workspace.name).map(str::to_owned)
    }

    /// The note written last, asked for once in every new workspace.
    fn list_last_notes(&mut self, cx: &mut Context<Self>) {
        let Some(here) = self.workspace() else { return };
        if self.blank.notes.as_ref().is_some_and(|(at, _)| *at == here) {
            return;
        }
        self.blank.notes = Some((here, Vec::new()));
        self.blank.rise = None;
        self.board.borrow_mut().waits = false;
        // Until then a paper is not offered that may have to go again.
        self.browse_then(
            Ask::Bookmarks(BookmarkAsk::Folder(None)),
            |this, done, cx| {
                let view = this.everyday.view.as_ref().filter(|_| done.is_ok());
                this.blank.brought = view.map(|v| !v.bookmarks.value.rows.is_empty());
                cx.notify();
            },
            cx,
        );
        let query = NoteQuery {
            search: String::new(),
            trashed: false,
            after: None,
            limit: 2,
        };
        let asked = self.store.link.book(Book::Call(NoteCall::List { query }));
        self.blank.listing = Some(cx.spawn(async move |this, cx| {
            let Ok(NoteResponse::Page { items, .. }) = asked.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.workspace() == Some(here) && !items.is_empty() {
                    this.blank.notes = Some((here, items));
                    cx.notify();
                }
            });
        }));
    }

    /// Puts it on the canvas. Pages that came from one question bring its
    /// name along.
    fn put_in(&mut self, thing: &Thing, window: &mut Window, cx: &mut Context<Self>) {
        self.field.tile = None;
        match &thing.what {
            What::Pages(pages) => {
                let cards = pages.iter().map(|page| (page.from, page.card)).collect();
                let name = if thing.asked {
                    thing.name.to_string()
                } else {
                    String::new()
                };
                self.then(Ask::TakeIn(cards, name), |this, done, _, cx| {
                    if done.is_some() {
                        this.show_all(cx);
                    }
                });
            }
            What::File(id, _) => {
                let path = self.store.link.file_of(id.to_string());
                cx.spawn_in(window, async move |this, cx| {
                    let path = path.await;
                    let _ = this.update_in(cx, |this, window, cx| match path {
                        Some(path) => {
                            let at = this.seen().center();
                            this.drop_files(vec![path], at, window, cx);
                        }
                        None => this.notice("The file is no longer there", cx),
                    });
                })
                .detach();
            }
            What::Note(id, _) => self.place_note(*id, cx),
        }
        self.focus_canvas(window, cx);
        cx.notify();
    }

    fn place_note(&mut self, id: ResourceId, cx: &mut Context<Self>) {
        let placed = self.store.link.book(Book::Place(id));
        cx.spawn(async move |this, cx| {
            let placed = placed.await.is_ok();
            let _ = this.update(cx, |this, cx| {
                if !placed {
                    this.notice("Couldn’t put the note here", cx);
                }
            });
        })
        .detach();
    }

    fn go_way(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        self.field.tile = None;
        match way {
            Way::Note => self.begin_note(cx),
            Way::Bring => self.show_bringing(cx),
            Way::Paste => self.paste_in(window, cx),
            Way::File => self.choose_file(window, cx),
        }
    }

    /// The papers that wait to be used, after what is at hand. Once they are
    /// all taken, the same stands in a line under the name.
    fn blanks(&self, taken: usize) -> Vec<Way> {
        let bring = self.blank.brought == Some(false) && !self.store.link.private;
        let ways = Way::ALL.into_iter().chain(bring.then_some(Way::Bring));
        ways.take(gather::MOST.saturating_sub(taken)).collect()
    }

    #[cfg(test)]
    pub(in crate::shell) fn brings(&self) -> bool {
        self.blank.brought.is_some()
    }

    fn ways_here(&self, taken: usize) -> Vec<Way> {
        let blanks = self.blanks(taken);
        if blanks.is_empty() {
            Way::ALL.to_vec()
        } else {
            blanks
        }
    }

    /// The paper comes up and is a note on the canvas, with the name of the
    /// workspace as its first line.
    fn begin_note(&mut self, cx: &mut Context<Self>) {
        let wide = f32::from(size::field_open());
        let rect = Rect::new(-wide / 2., -wide * TALL / 2., wide, wide * TALL);
        let to = self.over_card(rect);
        self.canvas
            .update(cx, |canvas, cx| canvas.set_camera(to, cx));
        self.board.borrow_mut().waits = true;
        self.blank.rise = Some(Rise {
            from: self.blank.sheet,
            to: rect,
            way: Opening::rise(),
            lies: false,
        });
        let words = format!("# {}", self.own_name().unwrap_or_default());
        let fresh = crate::shell::note::is_blank(&words);
        self.then(
            Ask::DropText(words, crate::model::Bounds::from_rect(rect)),
            move |this, done, window, cx| {
                let card = done.and_then(|done| done.card);
                this.fresh_note = card.filter(|_| fresh);
                let Some(id) = card.or_else(|| this.cards().first().map(|card| card.id)) else {
                    this.paper_lies(cx);
                    return cx.notify();
                };
                if let Some(rise) = &mut this.blank.rise {
                    rise.lies = true;
                }
                this.focus_note = Some(id);
                this.open_card(id, window, cx);
            },
        );
        cx.notify();
    }

    /// What was copied is read only when it is asked for.
    fn paste_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.seen().center();
        let copied = cx.read_from_clipboard();
        for entry in copied.into_iter().flat_map(|item| item.into_entries()) {
            match entry {
                ClipboardEntry::String(text) if !text.text().trim().is_empty() => {
                    return self.drop_text(text.text().trim(), at, window, cx);
                }
                ClipboardEntry::ExternalPaths(paths) if !paths.paths().is_empty() => {
                    return self.drop_files(paths.paths().to_vec(), at, window, cx);
                }
                _ => {}
            }
        }
        self.notice("There is nothing copied that can be put here", cx);
    }

    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Put in".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let at = this.seen().center();
                this.drop_files(paths, at, window, cx);
            });
        })
        .detach();
    }

    /// Writes its name where it stands.
    fn write_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.own_name().unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Name this workspace")
                .default_value(name)
        });
        let sub = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let entered = matches!(event, InputEvent::PressEnter { .. });
                this.keep_name(cx);
                if entered {
                    this.focus_canvas(window, cx);
                }
            }
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.blank.name = Some((input, sub));
        cx.notify();
    }

    fn keep_name(&mut self, cx: &mut Context<Self>) {
        let Some((input, _)) = self.blank.name.take() else {
            return;
        };
        let name = input.read(cx).value().trim().to_owned();
        if self.own_name().unwrap_or_default() != name && !name.is_empty() {
            self.enqueue(Ask::Edit(Intent::RenameWorkspace(name)));
        }
        cx.notify();
    }

    /// The arrow keys on an empty canvas walk what it has at hand and Return
    /// takes it. Says whether the key was for that.
    pub(in crate::shell) fn walk_offers(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Nobody takes what is out of sight.
        if self.blank.name.is_some() || self.blank.sink.heads_open() {
            return false;
        }
        let things = self.at_hand(cx);
        let ways = self.ways_here(things.len());
        let last = (things.len() + ways.len()).saturating_sub(1);
        let next = match (key, self.field.tile) {
            ("down" | "right", None) => Some(0),
            ("down" | "right", Some(i)) => Some((i + 1).min(last)),
            ("up" | "left" | "escape", Some(0)) | ("escape", Some(_)) => None,
            ("up" | "left", Some(i)) => Some(i - 1),
            ("enter", Some(i)) => {
                if let Some(thing) = things.get(i) {
                    self.put_in(thing, window, cx);
                } else if let Some(way) = ways.get(i - things.len()) {
                    self.go_way(*way, window, cx);
                }
                return true;
            }
            _ => return false,
        };
        self.field.tile = next;
        self.field.by_keys = true;
        if next.is_none() {
            self.wait_in_field(window, cx);
        }
        cx.notify();
        true
    }

    /// What stands in for a name until there is one.
    fn name_here(&self) -> SharedString {
        self.own_name()
            .map_or("New workspace".into(), SharedString::from)
    }
}
