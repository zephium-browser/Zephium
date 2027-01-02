//! The passwords a person keeps: where they see and remove them, and how one
//! gets into a page. What is secret stays in the host until it is needed, and
//! is shown only after the system has said who is here.
mod beside;
mod files;
mod list;
use super::everyday::Run;
use super::settings_owned::Row;
use super::*;
use crate::model::CardId;
use crate::shell::ask::{Answer, Question};
use gpui::{ClipboardItem, SharedString};
use std::{rc::Rc, time::Duration};
use zephium_core::ports::engine::NavigationPresentationId;
use zephium_core::preferences::Preference as P;
use zephium_host::passwords::{
    clipboard, Filling, Lock, Login, PasswordAsk, Passwords, Secret, FORMS, UNPROVEN,
};
use zephium_ui::parts::{Body, Menu, Turning, Typed as _};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Chip, MenuItem, Opens, SettingRow};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text};

/// How long one stays in sight, and on the clipboard.
const SHOWN: Duration = Duration::from_secs(30);
const COPIED: Duration = Duration::from_secs(60);
/// Small collections fit in the ordinary settings panel.
const INLINE: usize = 8;
const OURS: u64 = 1 << 63;
const CLOSED: &str = "Your passwords have closed. Try again.";

// Shared by every window. Replacing it cancels the previous timer.
struct Copied {
    _timer: gpui::Task<()>,
    receipt: Rc<clipboard::Copy>,
}
impl gpui::Global for Copied {}

#[derive(Default)]
pub(in crate::shell) struct State {
    pub(super) files: files::Files,
    list: Option<list::List>,
    beside: beside::Stands,
    generation: u64,
    /// The one in sight, until its time is over.
    shown: Option<(u64, Secret, gpui::Task<()>)>,
    /// The system is asking who is here.
    proving: bool,
    /// The page a password is chosen for, and which ones it was offered.
    choosing: Option<(CardId, u64, Vec<u64>, NavigationPresentationId)>,
}
impl State {
    /// Nothing secret stays behind when the place is left.
    pub(super) fn leave(&mut self) {
        self.shown = None;
        self.files = Default::default();
        self.list = None;
        self.beside = Default::default();
        self.generation += 1;
    }
    /// The system asks who is here. The card waits for the answer.
    pub(in crate::shell) fn asks(&self) -> bool {
        self.proving
    }
}

#[derive(Clone, Copy)]
enum Want {
    Show,
    Copy,
}

impl Shell {
    fn passwords(&self) -> Option<&Passwords> {
        let view = self.everyday.view.as_ref()?;
        Some(&*view.passwords.value)
    }

    /// This copy of the program never does.
    pub(in crate::shell) fn keeps_no_passwords(&self) -> bool {
        self.passwords().is_some_and(|p| p.lock == Lock::Off)
    }

    /// Asks something of them, and goes on once it is settled.
    fn password_then(
        &mut self,
        ask: PasswordAsk,
        then: impl FnOnce(&mut Self, Result<(), &'static str>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let asked = self.store.link.password(ask);
        cx.spawn(async move |this, cx| {
            let done = match asked {
                Ok(receipt) => receipt.await.unwrap_or(Err(CLOSED)).map(drop),
                Err(words) => Err(words),
            };
            let _ = this.update(cx, |this, cx| {
                this.everyday.view = Some(this.store.link.latest());
                then(this, done, cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn password(&mut self, ask: PasswordAsk, cx: &mut Context<Self>) {
        self.password_then(
            ask,
            |this, done, cx| {
                if let Err(words) = done {
                    this.notice(words, cx);
                }
            },
            cx,
        );
    }

    /// Reads the list once its place is looked at, and not before.
    pub(super) fn read_passwords(&mut self, cx: &mut Context<Self>) {
        if FORMS
            && !self.store.link.private
            && self.passwords().is_some_and(|p| p.lock == Lock::Unread)
        {
            self.password(PasswordAsk::Open, cx);
        }
    }

    // Settings ------------------------------------------------------------------

    /// The settings about passwords, then the ones kept here.
    pub(super) fn password_rows(&mut self, cx: &mut Context<Self>) -> [Vec<Row>; 2] {
        if self.store.link.private {
            let row = SettingRow::new("passwords-private", "Private window")
                .about("Open an ordinary window to see or save passwords.");
            return [
                vec![("passwords private".into(), row.into_any_element())],
                vec![],
            ];
        }
        if self.keeps_no_passwords() {
            let row = SettingRow::new("passwords-off", "Saving passwords is off")
                .about(zephium_host::launch::NO_SECRETS);
            return [
                vec![("passwords save off".into(), row.into_any_element())],
                vec![],
            ];
        }
        let offers = self.is_on(P::KeepPasswords, true);
        let mut rows = vec![(
            "passwords save offer ask sign in".to_owned(),
            self.switch(
                P::KeepPasswords,
                "Offer to save passwords",
                offers,
                if offers {
                    "Asks once after you sign in. Fills only when you choose."
                } else {
                    "Nothing new is saved. Saved passwords can still be filled."
                },
                cx,
            ),
        )];
        let Some(view) = self.passwords().cloned() else {
            return [rows, Vec::new()];
        };
        if view.lock == Lock::Lost {
            let lost = self.lost_row(cx);
            return [rows, vec![lost]];
        }
        let mut kept = Vec::new();
        if view.lock == Lock::Open {
            self.file_rows(&mut rows, !view.logins.is_empty(), cx);
        }
        let count = view.logins.len();
        if count == 0 {
            let (name, about) = if view.lock == Lock::Unread {
                ("Loading…", "")
            } else {
                (
                    "None yet",
                    if offers {
                        "Sign in to a site, and Zephium offers to save the password."
                    } else {
                        "Import a file or turn on saving."
                    },
                )
            };
            let row = SettingRow::new("passwords-none", name);
            let row = if about.is_empty() {
                row
            } else {
                row.about(about)
            };
            kept.push(("saved passwords list".into(), row.into_any_element()));
        }
        // A large collection has its own virtual list. Global Settings
        // search still shows matches, including ones far down that list.
        let query = self
            .everyday
            .settings
            .find
            .as_ref()
            .map(|f| {
                f.read(cx)
                    .value()
                    .trim()
                    .chars()
                    .take(128)
                    .collect::<String>()
                    .to_lowercase()
            })
            .unwrap_or_default();
        if count <= INLINE || !query.is_empty() {
            let terms: Vec<_> = query
                .split_whitespace()
                .take(12)
                .filter(|w| !"saved passwords".contains(w))
                .collect();
            let mut matches = view.logins.iter().filter(|l| list::matches(l, &terms));
            for login in matches.by_ref().take(INLINE) {
                let words = format!("password {} {}", login.site.name(), named(login));
                kept.push((words.to_lowercase(), self.login_row(login, cx)));
            }
            if matches.next().is_some() {
                let filter = terms.join(" ");
                let row = SettingRow::new("passwords-more", "More matching passwords").control(
                    Button::new("passwords-all", "Show all").on_press(act(
                        cx,
                        move |this, window, cx| {
                            this.turn_group(SettingsGroup::Passwords, window, cx);
                            let list = list::List::new(window, cx);
                            list.find(filter.clone(), window, cx);
                            this.everyday.passwords.list = Some(list);
                        },
                    )),
                );
                kept.push((query, row.into_any_element()));
            }
        }
        if !view.never.is_empty() {
            let chips = view.never.iter().enumerate().map(|(n, site)| {
                let back = site.clone();
                Chip::new(("never", n), site.name().to_owned())
                    .removable()
                    .on_press(act(cx, move |this, _, cx| {
                        this.password(PasswordAsk::Allow(back.clone()), cx)
                    }))
            });
            let never = SettingRow::new("passwords-never", "Never saved for")
                .about("Remove a site to be asked again.")
                .under(div().flex().flex_wrap().gap(space::s6()).children(chips));
            rows.push((
                "never asked passwords sites".into(),
                never.into_any_element(),
            ));
        }
        [rows, kept]
    }

    fn lost_row(&self, cx: &Context<Self>) -> Row {
        let row = SettingRow::new("passwords-lost", "Your passwords can’t be opened")
            .about(
                "Their key isn’t on this computer, as when only Zephium’s files were copied \
                 here. Nothing was changed.",
            )
            .control(
                Button::new("passwords-forget", "Remove them all")
                    .kind(ButtonKind::Danger)
                    .size(ButtonSize::Small)
                    .busy(self.everyday.passwords.proving.then_some(Turning::Going))
                    .on_press(act(cx, |this, _, cx| {
                        this.prove(
                            "remove all saved passwords",
                            |this, proven, cx| this.password(PasswordAsk::Forget(proven), cx),
                            cx,
                        )
                    })),
            );
        ("saved passwords lost key".into(), row.into_any_element())
    }

    fn login_row(&self, login: &Login, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let id = login.id;
        let n = id as usize;
        let state = &self.everyday.passwords;
        let shown = state.shown.as_ref().filter(|shown| shown.0 == id);
        let show = Button::new(
            ("password-show", n),
            if shown.is_some() { "Hide" } else { "Show" },
        )
        .kind(ButtonKind::Bare)
        .size(ButtonSize::Small)
        .on_press(act(cx, move |this, _, cx| {
            let state = &mut this.everyday.passwords;
            if state.shown.as_ref().is_some_and(|shown| shown.0 == id) {
                state.shown = None;
                cx.notify();
            } else {
                this.want(id, Want::Show, cx);
            }
        }));
        let url = format!("{}/", login.site.as_str());
        let mut copy = vec![MenuItem::new(("password-copy", n), "Copy password")
            .sign(Sign::Key)
            .on_press(act(cx, move |this, _, cx| this.want(id, Want::Copy, cx)))];
        if !login.name.is_empty() {
            let name = login.name.clone();
            copy.push(
                MenuItem::new(("password-name", n), "Copy username")
                    .sign(Sign::Copy)
                    .on_press(act(cx, move |this, _, cx| this.copy_name(name.clone(), cx))),
            );
        }
        let remove = MenuItem::new(("password-remove", n), "Remove")
            .sign(Sign::Delete)
            .danger()
            .on_press(act(cx, move |this, _, cx| this.remove_password(id, cx)));
        let menu = Menu::new(("password-menu", n), size::menu_choices())
            .group(copy)
            .group(vec![remove]);
        let more = Opens::new(
            ("password-more", n),
            move |open, press| {
                Button::icon(("password-more-button", n), Sign::More, "More")
                    .size(ButtonSize::Small)
                    .on(open)
                    .on_press(move |window, cx| press(window, cx))
            },
            Body::Menu(menu),
        )
        .anchor(gpui::Anchor::TopRight);
        let secret = shown.map(|(_, secret, _)| {
            div()
                .step(text::label())
                .text_color(look.ink.primary)
                .child(SharedString::from(secret.as_str().to_owned()))
        });
        let row = SettingRow::new(("password", n), login.site.name().to_owned())
            .lead(
                self.site_lead(&url, login.site.name())
                    .draw(look.ink.secondary, &look),
            )
            .about(named(login))
            .control(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s4())
                    .child(show)
                    .child(more),
            );
        match secret {
            Some(secret) => row.under(secret),
            None => row,
        }
        .into_any_element()
    }

    fn remove_password(&mut self, id: u64, cx: &mut Context<Self>) {
        self.everyday.passwords.shown = None;
        self.password_then(
            PasswordAsk::Remove(id),
            move |this, done, cx| {
                if let Err(words) = done {
                    return this.notice(words, cx);
                }
                let removed = this
                    .passwords()
                    .and_then(|p| p.removed.clone())
                    .filter(|l| l.id == id);
                let Some(removed) = removed else { return };
                let words = format!("Removed the password for {}", removed.site.name());
                let back: Run = Rc::new(move |this, _, cx| {
                    this.unsay(cx);
                    this.password(PasswordAsk::Restore(id), cx)
                });
                this.say_password_removed(id, words, back, cx);
            },
            cx,
        );
    }

    /// Has the system ask who is here, then goes on. Only from a press.
    fn prove(
        &mut self,
        why: &'static str,
        then: impl FnOnce(&mut Self, zephium_host::passwords::Proven, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.everyday.passwords.proving, true) {
            return;
        }
        let generation = self.everyday.passwords.generation;
        let proof = self.store.link.prove(why);
        cx.spawn(async move |this, cx| {
            let proof = proof.await;
            let _ = this.update(cx, |this, cx| {
                this.everyday.passwords.proving = false;
                if generation != this.everyday.passwords.generation {
                    return;
                }
                match proof {
                    Ok(proven) => then(this, proven, cx),
                    // They closed the system's question and know it.
                    Err(words) if words == UNPROVEN => {}
                    Err(words) => this.notice(words, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn want(&mut self, id: u64, want: Want, cx: &mut Context<Self>) {
        let why = match want {
            Want::Show => "show a saved password",
            Want::Copy => "copy a saved password",
        };
        self.prove(
            why,
            move |this, proven, cx| {
                let generation = this.everyday.passwords.generation;
                let (to, secret) = tokio::sync::oneshot::channel();
                this.password(PasswordAsk::Show(id, proven, to), cx);
                cx.spawn(async move |this, cx| {
                    let Ok(secret) = secret.await else { return };
                    let _ = this.update(cx, |this, cx| {
                        if generation != this.everyday.passwords.generation {
                            return;
                        }
                        match want {
                            Want::Show => this.show_secret(id, secret, cx),
                            Want::Copy => this.copy_secret(secret, cx),
                        }
                    });
                })
                .detach();
            },
            cx,
        );
    }
    fn show_secret(&mut self, id: u64, secret: Secret, cx: &mut Context<Self>) {
        // The place may have been left while the system asked.
        if self.places.open != Some(Panel::Settings) && !self.in_sight(Panel::Passwords) {
            return;
        }
        let hides = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOWN).await;
            let _ = this.update(cx, |this, cx| {
                this.everyday.passwords.shown = None;
                cx.notify();
            });
        });
        self.everyday.passwords.shown = Some((id, secret, hides));
        cx.notify();
    }
    pub fn clear_copied_password(cx: &mut gpui::App) {
        if let Some(copy) = cx.try_global::<Copied>() {
            copy.receipt.clear();
        }
    }

    fn copy_secret(&mut self, secret: Secret, cx: &mut Context<Self>) {
        let Some(receipt) = clipboard::write(&secret) else {
            return self.notice("Couldn’t copy the password. Try again.", cx);
        };
        let receipt = Rc::new(receipt);
        let pending = receipt.clone();
        let timer = cx.spawn(async move |_, cx| {
            cx.background_executor().timer(COPIED).await;
            // Another program can briefly hold the Windows clipboard open.
            for _ in 0..10 {
                if receipt.clear() {
                    return;
                }
                cx.background_executor().timer(clipboard::RETRY).await;
            }
        });
        cx.set_global(Copied {
            _timer: timer,
            receipt: pending,
        });
        self.say(Sign::Key, "Password copied for one minute", None, cx);
    }

    // On a page -----------------------------------------------------------------

    /// Offers what is kept for the site of this page. Where nothing is, the
    /// system's own passwords are asked.
    pub(in crate::shell) fn choose_password(
        &mut self,
        card: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.asking.iter().any(|a| a.card == card) {
            return;
        }
        let Some(site) = self.store.link.sign_in_site(card) else {
            return self.notice("Passwords are filled in on encrypted pages only.", cx);
        };
        let Some(document) = self.store.link.sign_in_document(card) else {
            return;
        };
        let asked = self.store.link.password(PasswordAsk::Open);
        cx.spawn_in(window, async move |this, cx| {
            let done = match asked {
                Ok(receipt) => receipt.await.unwrap_or(Err(CLOSED)),
                Err(words) => Err(words),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.everyday.view = Some(this.store.link.latest());
                if let Err(words) = done {
                    return this.notice(words, cx);
                }
                // The page may have gone on while they were opened.
                if this.store.link.sign_in_site(card).as_ref() != Some(&site)
                    || this.store.link.sign_in_document(card) != Some(document)
                {
                    return;
                }
                let kept = this.passwords().into_iter().flat_map(|p| p.on(&site));
                let mine: Vec<_> = kept.collect();
                if mine.is_empty() {
                    return this.ask_system_passwords(card, window, cx);
                }
                let accounts = mine.iter().map(|login| named(login)).collect();
                let ids = mine.iter().map(|login| login.id).collect();
                this.question_serial += 1;
                // Never the number of a question that a page asked itself.
                let ticket = OURS + this.question_serial;
                this.everyday.passwords.choosing = Some((card, ticket, ids, document));
                let question = Question::SignIn { accounts };
                this.ask(card, ticket, site.name().to_owned(), question, window, cx);
            });
        })
        .detach();
    }

    /// The system's own passwords, in the panel the system draws.
    fn ask_system_passwords(&mut self, card: CardId, window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(windows) {
            return self.notice("Select the password field for Windows suggestions.", cx);
        }
        self.pages.borrow_mut().focus(card, window, cx);
        let asked = self.pages.borrow().system_passwords(&self.store.link, card);
        if let Err(words) = asked {
            self.notice(words, cx);
        }
    }

    /// What was chosen for a page. None when the question was not ours.
    pub(in crate::shell) fn password_chosen(
        &mut self,
        card: CardId,
        ticket: u64,
        answer: &Answer,
        cx: &mut Context<Self>,
    ) -> Option<()> {
        let ours =
            |c: &(CardId, u64, Vec<u64>, NavigationPresentationId)| c.0 == card && c.1 == ticket;
        let choosing = &mut self.everyday.passwords.choosing;
        let (_, _, ids, document) = choosing.take_if(|c| ours(c))?;
        if self.store.link.sign_in_document(card) != Some(document) {
            return Some(());
        }
        match answer {
            Answer::Account(n) => {
                if let Some(id) = ids.get(*n) {
                    self.fill_password(card, *id, document, cx);
                }
            }
            Answer::Open => {
                let shell = cx.weak_entity();
                let handle = cx.active_window();
                cx.defer(move |cx| {
                    let Some(handle) = handle else { return };
                    let _ = handle.update(cx, |_, window, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            this.ask_system_passwords(card, window, cx);
                        });
                    });
                });
            }
            _ => {}
        }
        Some(())
    }

    fn fill_password(
        &mut self,
        card: CardId,
        id: u64,
        document: NavigationPresentationId,
        cx: &mut Context<Self>,
    ) {
        let (to, filling) = tokio::sync::oneshot::channel::<Filling>();
        self.password(PasswordAsk::Fill(id, to), cx);
        cx.spawn(async move |this, cx| {
            let Ok(filling) = filling.await else { return };
            let asked = this.update(cx, |this, _| {
                let pages = this.pages.borrow();
                pages.fill_password(&this.store.link, card, document, filling)
            });
            let words = match asked {
                // Not heard of again when the page went away meanwhile.
                Ok(Ok(filled)) => match filled.await {
                    Ok(false) => "This page has no field for a password right now.",
                    _ => return,
                },
                Ok(Err(words)) => words,
                Err(_) => return,
            };
            let _ = this.update(cx, |this, cx| this.notice(words, cx));
        })
        .detach();
    }
}

fn named(login: &Login) -> String {
    let name = if login.name.is_empty() {
        "No name"
    } else {
        &login.name
    };
    match login.variant {
        Some(n) => format!("{name} · {n}"),
        None => name.to_owned(),
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// Presses "Show" on the password at `n`.
    pub fn show_password(&mut self, n: usize, cx: &mut Context<Self>) {
        let id = self.passwords().and_then(|p| p.logins.get(n)).map(|l| l.id);
        if let Some(id) = id {
            self.want(id, Want::Show, cx);
        }
    }
    pub fn drop_password(&mut self, n: usize, cx: &mut Context<Self>) {
        let id = self.passwords().and_then(|p| p.logins.get(n)).map(|l| l.id);
        if let Some(id) = id {
            self.remove_password(id, cx);
        }
    }
}
