//! The start of a workspace: a canvas with nothing on it yet, and what there
//! is to put on it. It shows where the person was, and takes what they bring.
//! Today has its own sheet, see `shell::day`.

mod draw;
mod gather;

use gpui::{AppContext as _, ClipboardEntry, Context, Entity, SharedString, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::notes::{NoteCall, NoteQuery, NoteResponse, NoteSummary};
use zephium_host::product::Book;

use self::gather::{Thing, What};
use super::{side, Shell};
use crate::model::{Ask, Intent, Open, Origin, ResourceId, WorkspaceId};

/// What an empty workspace remembers while it is one.
#[derive(Default)]
pub(super) struct Blank {
    /// The notes written last, for the workspace they were asked for.
    notes: Option<(WorkspaceId, Vec<NoteSummary>)>,
    listing: Option<gpui::Task<()>>,
    /// Its name, while it is written here.
    name: Option<(Entity<InputState>, Subscription)>,
    /// Which of the pages the first place shows.
    page: usize,
    /// How it is laid out.
    pub idea: u8,
}

/// Something it can do without anything at hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Name,
    Note,
    Paste,
    File,
}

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
        self.blank.page = 0;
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
                if thing.asked && self.own_name().is_none() {
                    let name = thing.name.to_string();
                    self.enqueue(Ask::Edit(Intent::RenameWorkspace(name)));
                }
                let last = pages.len().saturating_sub(1);
                for (i, page) in pages.iter().enumerate() {
                    let picture = page.picture.clone();
                    let content = Open::Page {
                        url: page.url.clone(),
                        title: page.name.to_string(),
                    };
                    let origin = Origin::Field;
                    self.then(
                        Ask::Edit(Intent::Open { content, origin }),
                        move |this, done, _, cx| {
                            if let Some(id) = done.and_then(|done| done.card)
                                && let Some(picture) = picture
                            {
                                let mut board = this.board.borrow_mut();
                                board.media.set_picture(id, picture, cx);
                            }
                            if i == last {
                                this.show_all(cx);
                            }
                        },
                    );
                }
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
            Way::Name => self.write_name(window, cx),
            Way::Note => self.new_note(String::new()),
            Way::Paste => self.paste_in(window, cx),
            Way::File => self.choose_file(window, cx),
        }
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
        if self.blank.name.is_some() {
            return false;
        }
        let things = self.offered(cx);
        let ways = self.ways_here();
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
        cx.notify();
        true
    }

    /// What stands in for a name until there is one.
    fn name_here(&self) -> SharedString {
        self.own_name()
            .map_or("New workspace".into(), SharedString::from)
    }
}
