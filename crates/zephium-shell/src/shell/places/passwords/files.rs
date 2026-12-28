use super::*;
use zephium_host::passwords::{Counts, Review, Source};

#[derive(Default)]
pub(in crate::shell::places) struct Files {
    review: Option<Review>,
    counts: Option<Counts>,
    source: Option<Source>,
    finished: bool,
    skipped: usize,
    working: Option<&'static str>,
    task: Option<gpui::Task<()>>,
    #[cfg(windows)]
    confirm: bool,
}
impl Files {
    pub(in crate::shell::places) fn cancel(&mut self) -> bool {
        if self.working.is_some() {
            return false;
        }
        let open = self.counts.is_some() || self.finished;
        #[cfg(windows)]
        let open = open || self.confirm;
        *self = Self::default();
        open
    }
}
fn buttons() -> gpui::Div {
    div().flex().flex_wrap().gap(space::s8())
}
fn button(id: &'static str, name: &'static str) -> Button {
    Button::new(id, name).size(ButtonSize::Small)
}
impl Shell {
    pub(in crate::shell::places) fn file_rows(
        &self,
        rows: &mut Vec<Row>,
        any: bool,
        cx: &Context<Self>,
    ) {
        let files = &self.everyday.passwords.files;
        let mut add = |row: SettingRow| {
            rows.push((
                "passwords csv import export file bring save".into(),
                row.into_any_element(),
            ))
        };
        let cancel = |name| {
            button("password-file-cancel", name)
                .kind(ButtonKind::Bare)
                .on_press(act(cx, |this, _, cx| {
                    this.everyday.passwords.files.cancel();
                    cx.notify();
                }))
        };
        if let Some(words) = files.working {
            add(SettingRow::new("password-file-work", words));
        } else if let Some(c) = files.counts {
            let mut about = format!(
                "{} new · {} already here · {} different · {} unreadable",
                c.new, c.same, c.different, c.unreadable
            );
            let mut actions = buttons();
            if c.different > 0 {
                let unknown = c.different - c.older - c.newer;
                if c.newer + c.older > 0 {
                    about.push_str(&format!(
                        "\nIf you take the newer passwords, Zephium will replace {} and skip {}.",
                        c.newer, c.older
                    ));
                    actions = actions.child(
                        button("password-newer", "Take the newer")
                            .on_press(act(cx, |this, _, cx| this.accept_file(true, cx))),
                    );
                }
                if unknown > 0 {
                    about.push_str("\nWhere dates are missing or unclear, both passwords stay.")
                }
            }
            if c.new + c.different > 0 {
                actions = actions.child(
                    button(
                        "password-import",
                        if c.different > 0 {
                            "Keep both"
                        } else {
                            "Bring passwords"
                        },
                    )
                    .on_press(act(cx, |this, _, cx| this.accept_file(false, cx))),
                );
            }
            add(SettingRow::new("password-review", "Review passwords")
                .about(about)
                .under(actions.child(cancel("Cancel"))));
        } else if files.finished {
            let mut about =
                "Anyone who opens the original file can still read every password in it."
                    .to_owned();
            if files.skipped > 0 {
                about.push_str(&format!(
                    "\n{} entries were left out. Keep the file if you still need them.",
                    files.skipped
                ));
            }
            add(SettingRow::new("password-done", "Passwords brought in")
                .about(about)
                .under(
                    buttons()
                        .child(
                            button("password-bin", "Move file to bin")
                                .on_press(act(cx, |this, _, cx| this.bin_file(cx))),
                        )
                        .child(cancel("Keep file")),
                ));
        } else {
            add(
                SettingRow::new("password-bring", "Bring passwords from a file")
                    .about("Choose a CSV file and review it before saving anything.")
                    .control(
                        button("password-pick", "Choose file…")
                            .on_press(act(cx, |this, _, cx| this.pick_passwords(cx))),
                    ),
            );
            if any {
                add(SettingRow::new("password-save", "Save passwords to a file")
                    .about("Anyone who opens this CSV file can read every password in it.")
                    .control(
                        button("password-save-as", "Save as…")
                            .on_press(act(cx, |this, _, cx| this.save_passwords(cx))),
                    ));
            }
            #[cfg(windows)]
            if self
                .everyday
                .view
                .as_ref()
                .is_some_and(|v| v.profiles.value.shared.contains(&v.profiles.value.current))
            {
                let row = if files.confirm {
                    let delete = button("password-old-delete", "Delete passwords")
                        .kind(ButtonKind::Danger)
                        .on_press(act(cx, |this, _, cx| this.delete_previous(cx)));
                    SettingRow::new("password-old", "Delete all passwords saved before 2.0?")
                        .about("This also removes them from the earlier version of this profile. Passwords in this list stay. You can’t undo this.")
                        .under(buttons().child(cancel("Cancel")).child(delete))
                } else {
                    let ask =
                        button("password-old-ask", "Delete…").on_press(act(cx, |this, _, cx| {
                            this.everyday.passwords.files.confirm = true;
                            cx.notify();
                        }));
                    SettingRow::new("password-old", "Passwords from before 2.0")
                        .about("Any passwords saved in this profile before 2.0 can still fill in. They appear here only after you save them again.")
                        .control(ask)
                };
                rows.push((
                    "previous passwords before 2.0 delete".into(),
                    row.into_any_element(),
                ));
            }
        }
    }

    fn pick_passwords(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Review".into()),
        });
        self.everyday.passwords.files.task = Some(cx.spawn(async move |this, cx| {
            let paths = match paths.await {
                Ok(Ok(Some(picked))) => picked,
                Ok(Ok(None)) => return,
                _ => {
                    let _ = this.update(cx, |this, cx| {
                        this.notice("Couldn’t open the file picker. Try again.", cx)
                    });
                    return;
                }
            };
            let [path] = paths.as_slice() else { return };
            let _ = this.update(cx, |this, cx| {
                let (to, mut review) = tokio::sync::oneshot::channel();
                this.file_request(
                    "Reading passwords…",
                    PasswordAsk::Review(path.clone(), to),
                    move |state| {
                        let review = review.try_recv().map_err(|_| CLOSED)?;
                        state.counts = Some(review.counts);
                        state.review = Some(review);
                        Ok(None)
                    },
                    cx,
                );
            });
        }));
    }

    fn accept_file(&mut self, newer: bool, cx: &mut Context<Self>) {
        let Some(review) = self.everyday.passwords.files.review.take() else {
            return;
        };
        let skipped = review.counts.unreadable + if newer { review.counts.older } else { 0 };
        let (to, mut source) = tokio::sync::oneshot::channel();
        self.file_request(
            "Saving passwords…",
            PasswordAsk::Import(review, newer, to),
            move |state| {
                state.source = Some(source.try_recv().map_err(|_| CLOSED)?);
                state.skipped = skipped;
                state.finished = true;
                Ok(None)
            },
            cx,
        )
    }
    fn bin_file(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.everyday.passwords.files.source.take() else {
            return;
        };
        self.file_request(
            "Moving the file…",
            PasswordAsk::Bin(source),
            |_| Ok(Some("File moved to the bin")),
            cx,
        )
    }
    fn save_passwords(&mut self, cx: &mut Context<Self>) {
        let path = cx.prompt_for_new_path(std::path::Path::new(""), None);
        self.everyday.passwords.files.task = Some(cx.spawn(async move |this, cx| {
            let path = match path.await {
                Ok(Ok(Some(picked))) => picked,
                Ok(Ok(None)) => return,
                _ => {
                    let _ = this.update(cx, |this,cx| this.notice("Couldn’t open the file picker. Try again.",cx));
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.prove(
                    "save your passwords to a readable file",
                    move |this, proof, cx| {
                        let (to, mut escaped) = tokio::sync::oneshot::channel();
                        this.file_request(
                            "Saving the file…",
                            PasswordAsk::Export(path, proof, to),
                            move |_| Ok(Some(if escaped.try_recv().map_err(|_| CLOSED)? {
                                "File saved. Other apps may keep an extra apostrophe before names or passwords that look like formulas."
                            } else {
                                "Passwords saved to the file"
                            })),
                            cx,
                        );
                    },
                    cx,
                );
            });
        }));
    }

    fn file_request(
        &mut self,
        word: &'static str,
        ask: PasswordAsk,
        finish: impl FnOnce(&mut Files) -> Result<Option<&'static str>, &'static str> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.everyday.passwords.shown = None;
        let request = self.store.link.password(ask);
        self.everyday.passwords.files = Files {
            working: Some(word),
            task: Some(cx.spawn(async move |this, cx| {
                let result = match request {
                    Ok(reply) => reply.await.unwrap_or(Err(CLOSED)),
                    Err(words) => Err(words),
                };
                let _ = this.update(cx, |this, cx| {
                    this.everyday.view = Some(this.store.link.latest());
                    let state = &mut this.everyday.passwords.files;
                    state.working = None;
                    match result.and_then(|_| finish(state)) {
                        Ok(Some(words)) => this.say(Sign::Tick, words, None, cx),
                        Ok(None) => {}
                        Err(words) => this.notice(words, cx),
                    }
                    cx.notify();
                });
            })),
            ..Default::default()
        };
        cx.notify();
    }

    #[cfg(windows)]
    fn delete_previous(&mut self, cx: &mut Context<Self>) {
        let reply = self
            .pages
            .borrow()
            .clear_previous_passwords(&self.store.link);
        self.everyday.passwords.files = Files {
            working: Some("Deleting earlier passwords…"),
            task: Some(cx.spawn(async move |this, cx| {
                let ok = if let Some(reply) = reply {
                    matches!(
                        tokio::time::timeout(Duration::from_secs(30), reply).await,
                        Ok(Ok(true))
                    )
                } else {
                    false
                };
                let _ = this.update(cx, |this, cx| {
                    this.everyday.passwords.files.working = None;
                    if ok {
                        this.say(Sign::Tick, "Earlier passwords deleted", None, cx)
                    } else {
                        this.notice("Couldn’t confirm the earlier passwords were deleted.", cx)
                    }
                    cx.notify();
                });
            })),
            ..Default::default()
        };
        cx.notify();
    }

    #[cfg(test)]
    pub(in crate::shell) fn picture_password_file(&mut self, counts: Option<Counts>) {
        self.everyday.passwords.files = Files {
            counts,
            finished: counts.is_none(),
            skipped: 2,
            ..Default::default()
        };
    }
}
