use super::*;
use gpui::{AppContext as _, Window};
use zephium_host::documents::{Opened, Problem};
use zephium_ui::parts::{ButtonKind, Halt};

impl Shell {
    pub fn edited_pdfs(&self) -> Vec<(CardId, u64)> {
        self.pages
            .borrow()
            .main
            .as_ref()
            .map(|main| main.borrow().edited_pdfs())
            .unwrap_or_default()
    }

    pub fn ask_pdf(
        &mut self,
        id: CardId,
        revision: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<tokio::sync::oneshot::Receiver<bool>> {
        use crate::shell::ask::Question;
        if self.asking.iter().any(|a| a.pdf.is_some()) || self.asking.len() >= 16 {
            return None;
        }
        if self.front_card() != Some(id) && self.card(id).is_some() {
            self.show_page(id, w, cx);
        }
        let (send, reply) = tokio::sync::oneshot::channel();
        let token = u64::MAX - revision;
        self.ask(
            id,
            token,
            if self.card(id).is_some() {
                String::new()
            } else {
                "this PDF".to_owned()
            },
            Question::Dialog {
                text: String::new(),
                confirm: true,
                leaving: true,
            },
            w,
            cx,
        );
        self.asking
            .last_mut()
            .filter(|a| a.id == token && a.card == id)?
            .pdf = Some(send);
        Some(reply)
    }

    pub(in crate::shell) fn reload_page(
        &mut self,
        id: CardId,
        hard: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edition) = self.edited_pdfs().into_iter().find(|p| p.0 == id) else {
            return self.reload_confirmed(id, hard, w, cx);
        };
        let Some(choice) = self.ask_pdf(id, edition.1, w, cx) else {
            return;
        };
        self.front.close_task = Some(cx.spawn_in(w, async move |this, cx| {
            if choice.await == Ok(true) {
                let _ = this.update_in(cx, |s, w, cx| {
                    if s.open_page_id() == Some(id) && s.edited_pdfs().contains(&edition) {
                        s.reload_confirmed(id, hard, w, cx);
                    }
                });
            }
        }));
    }

    fn reload_confirmed(&mut self, id: CardId, hard: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.board.borrow_mut().crashed.remove(&id);
        if self.local_pdf(id) {
            self.reads.remove(&id);
            self.board.borrow_mut().media.forget(id, cx);
            self.read_card(id, w, cx);
        }
        if hard {
            self.pages.borrow_mut().hard_reload(id)
        } else {
            self.pages.borrow_mut().reload(id)
        }
        self.canvas.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub(in crate::shell) fn local_pdf(&self, id: CardId) -> bool {
        self.store.state.canvas.documents.contains_key(&id)
    }

    fn opened_pdf(&self, id: CardId) -> Option<Opened> {
        self.pages
            .borrow()
            .main
            .as_ref()?
            .borrow()
            .document(id)
            .cloned()
    }

    pub(in crate::shell) fn is_pdf(&self, id: CardId) -> bool {
        self.local_pdf(id)
            || self
                .page_state(id)
                .is_some_and(|p| zephium_host::documents::web_pdf(&p.url))
    }

    pub(super) fn reveal_pdf(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = self.open_page_id().and_then(|id| self.opened_pdf(id)) {
            cx.reveal_path(&file.path)
        } else {
            self.notice("This PDF isn’t available.", cx)
        }
    }

    pub(super) fn save_pdf(&mut self, id: CardId, cx: &mut Context<Self>) -> bool {
        let Some(file) = self.opened_pdf(id) else {
            self.notice("This PDF isn’t available.", cx);
            return false;
        };
        let edited = self.edited_pdfs().iter().any(|p| p.0 == id);
        let name = file.path.file_name().and_then(|n| n.to_str());
        let target = cx.prompt_for_new_path(std::path::Path::new(""), name);
        self.front.file_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = target.await else {
                return;
            };
            let saved = cx
                .background_spawn(async move { file.copy_to(&path) })
                .await;
            let _ = this.update(cx, |s, cx| match saved {
                Ok(()) => s.notice(
                    if edited {
                        "The original file was copied. What you entered isn’t in the copy."
                    } else {
                        "Saved a copy of the original file."
                    },
                    cx,
                ),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    s.notice("That file already exists. Choose a new name.", cx)
                }
                Err(_) => s.notice(
                    "Couldn’t save the copy. Choose a new PDF name and try again.",
                    cx,
                ),
            });
        }));
        true
    }

    fn locate_pdf(&mut self, id: CardId, cx: &mut Context<Self>) {
        let Some(source) = self.store.state.canvas.documents.get(&id).cloned() else {
            return;
        };
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open PDF".into()),
        });
        self.front.file_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                if s.store.state.canvas.documents.get(&id) != Some(&source) {
                    return;
                }
                s.then(
                    crate::model::Ask::Document(path, (0, 0), Some(id)),
                    move |s, done, w, cx| {
                        if done.is_some() {
                            s.pages.borrow_mut().reload(id);
                            s.reads.remove(&id);
                            s.board.borrow_mut().media.forget(id, cx);
                            s.read_card(id, w, cx);
                            cx.notify();
                        } else {
                            s.notice("Choose a readable PDF file.", cx)
                        }
                    },
                );
                cx.notify();
            });
        }));
    }

    pub(in crate::shell) fn document_halt(
        &self,
        id: CardId,
        problem: Problem,
        cx: &Context<Self>,
    ) -> Halt {
        let (title, words) = match problem {
            Problem::Offline => (
                "This drive isn’t connected",
                "Connect the drive and try again.",
            ),
            Problem::Missing => (
                "This file isn’t there any more",
                "Find the PDF or remove this page from the workspace.",
            ),
            Problem::Invalid => (
                "This PDF couldn’t be opened",
                "The file may be empty, damaged or in a different format.",
            ),
            Problem::Unreadable => (
                "This PDF couldn’t be read",
                "Check that you have access to the file, then try again.",
            ),
        };
        let reveal = if cfg!(windows) {
            "Show in Explorer"
        } else {
            "Show in Finder"
        };
        let again = matches!(problem, Problem::Offline | Problem::Unreadable);
        Halt::new("document-halt", Sign::Pdf, title, words)
            .action(
                Button::new(
                    "document-find",
                    if again {
                        "Try again"
                    } else if problem == Problem::Invalid {
                        reveal
                    } else {
                        "Find it"
                    },
                )
                .kind(ButtonKind::Main)
                .on_press(self.on_shell(cx, move |s, _, cx| {
                    if again {
                        s.pages.borrow_mut().reload(id);
                        cx.notify()
                    } else if problem == Problem::Invalid {
                        if let Some(source) = s.store.state.canvas.documents.get(&id) {
                            cx.reveal_path(&source.path);
                        }
                    } else {
                        s.locate_pdf(id, cx)
                    }
                })),
            )
            .aside(
                Button::new("document-remove", if again { "Find it" } else { "Remove" })
                    .kind(ButtonKind::Bare)
                    .on_press(self.on_shell(cx, move |s, w, cx| {
                        if again {
                            s.locate_pdf(id, cx)
                        } else {
                            s.remove(vec![id], w, cx)
                        }
                    })),
            )
    }

    pub(in crate::shell) fn warn_pdf_close(
        &mut self,
        ids: &[CardId],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editions = self
            .edited_pdfs()
            .into_iter()
            .filter(|(id, _)| ids.contains(id))
            .collect::<Vec<_>>();
        let Some(&(first, revision)) = editions.first() else {
            return false;
        };
        let Some(mut choice) = self.ask_pdf(first, revision, w, cx) else {
            return true;
        };
        let scope = self.store.scope();
        let ids = ids.to_owned();
        self.front.close_task = Some(cx.spawn_in(w, async move |this, cx| {
            for &(id, revision) in editions.iter().skip(1) {
                if choice.await != Ok(true) {
                    return;
                }
                let Ok(Some(next)) = this.update_in(cx, |s, w, cx| s.ask_pdf(id, revision, w, cx))
                else {
                    return;
                };
                choice = next;
            }
            if choice.await == Ok(true) {
                let _ = this.update_in(cx, |s, w, cx| {
                    let now = s.edited_pdfs();
                    if s.store.scope() == scope
                        && editions.iter().all(|e| now.contains(e))
                        && now
                            .iter()
                            .filter(|(id, _)| ids.contains(id))
                            .all(|e| editions.contains(e))
                    {
                        s.remove_confirmed(ids, w, cx);
                    } else {
                        s.notice("The page changed. Try closing it again.", cx)
                    }
                });
            }
        }));
        true
    }
}
