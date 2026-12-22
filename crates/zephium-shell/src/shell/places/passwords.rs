//! The passwords a person keeps: where they see and remove them, and how one
//! gets into a page. What is secret stays in the host until it is needed, and
//! is shown only after the system has said who is here.
use super::everyday::Run;
use super::settings_owned::Row;
use super::*;
use crate::model::CardId;
use crate::shell::ask::{Answer, Question};
use gpui::{ClipboardItem, SharedString};
use std::{rc::Rc, time::Duration};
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
/// More than these are found by their names.
const ROWS: usize = 60;
/// As many as the question has room for.
const CHOICES: usize = 3;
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
    /// The one in sight, until its time is over.
    shown: Option<(u64, Secret, gpui::Task<()>)>,
    /// The system is asking who is here.
    proving: bool,
    /// The page a password is chosen for, and which ones it was offered.
    choosing: Option<(CardId, u64, Vec<u64>)>,
}
impl State {
    /// Nothing secret stays behind when the place is left.
    pub(super) fn leave(&mut self) {
        self.shown = None;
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
        if FORMS && self.passwords().is_some_and(|p| p.lock == Lock::Unread) {
            self.password(PasswordAsk::Open, cx);
        }
    }

    // Settings ------------------------------------------------------------------

    /// The settings about passwords, then the ones kept here.
    pub(super) fn password_rows(&mut self, cx: &mut Context<Self>) -> [Vec<Row>; 2] {
        if !FORMS {
            let row = SettingRow::new("passwords-windows", "Passwords")
                .about("Windows offers to save passwords and fills them in for you.");
            let row = ("passwords saved sign in".into(), row.into_any_element());
            return [vec![row], Vec::new()];
        }
        let offers = self.is_on(P::KeepPasswords, true);
        let mut rows = vec![(
            "passwords save offer ask sign in".to_owned(),
            self.switch(
                P::KeepPasswords,
                "Offer to save passwords",
                offers,
                if offers {
                    "Zephium asks once, after a sign-in that worked. It fills one in only when \
                     you ask."
                } else {
                    "Nothing new is saved. What is here can still be filled in."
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
        let count = view.logins.len();
        if count == 0 {
            let (name, about) = if view.lock == Lock::Unread {
                ("Opening them…", "")
            } else {
                (
                    "None yet",
                    "Sign in to a site, and Zephium offers to save the password.",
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
        for login in view.logins.iter().take(ROWS) {
            let words = format!("password {} {}", login.site.name(), login.name);
            kept.push((words.to_lowercase(), self.login_row(login, cx)));
        }
        if count > ROWS {
            let more = SettingRow::new("passwords-more", format!("{} more", count - ROWS))
                .about("Fill them in on their own sites. The ones used last are listed first.");
            kept.push(("more passwords".into(), more.into_any_element()));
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
            let never = SettingRow::new("passwords-never", "Never asked about")
                .about("Take a site away, and Zephium offers to save its password again.")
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
                "The key to them is not on this computer, which happens when only Zephium’s \
                 files were copied here. Nothing was changed.",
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
                MenuItem::new(("password-name", n), "Copy name")
                    .sign(Sign::Copy)
                    .on_press(act(cx, move |this, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        this.say(Sign::Copy, "Name copied", None, cx);
                    })),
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
        SettingRow::new(("password", n), login.site.name().to_owned())
            .lead(
                self.site_lead(&url, login.site.name())
                    .draw(look.ink.secondary, &look),
            )
            .about(named(&login.name))
            .control(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s4())
                    .children(secret)
                    .child(show)
                    .child(more),
            )
            .into_any_element()
    }

    fn remove_password(&mut self, id: u64, cx: &mut Context<Self>) {
        self.everyday.passwords.leave();
        self.password_then(
            PasswordAsk::Remove(id),
            |this, done, cx| {
                if let Err(words) = done {
                    return this.notice(words, cx);
                }
                let removed = this.passwords().and_then(|p| p.removed.clone());
                let Some(removed) = removed else { return };
                let words = format!("Removed the password for {}", removed.site.name());
                let back: Run = Rc::new(|this, _, cx| this.password(PasswordAsk::Restore, cx));
                this.say(Sign::Delete, words, Some(("Undo", back)), cx);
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
        let proof = self.store.link.prove(why);
        cx.spawn(async move |this, cx| {
            let proof = proof.await;
            let _ = this.update(cx, |this, cx| {
                this.everyday.passwords.proving = false;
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
                let (to, secret) = tokio::sync::oneshot::channel();
                this.password(PasswordAsk::Show(id, proven, to), cx);
                cx.spawn(async move |this, cx| {
                    let Ok(secret) = secret.await else { return };
                    let _ = this.update(cx, |this, cx| match want {
                        Want::Show => this.show_secret(id, secret, cx),
                        Want::Copy => this.copy_secret(secret, cx),
                    });
                })
                .detach();
            },
            cx,
        );
    }
    fn show_secret(&mut self, id: u64, secret: Secret, cx: &mut Context<Self>) {
        // The place may have been left while the system asked.
        if self.places.open != Some(Panel::Settings) {
            return;
        }
        let hides = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOWN).await;
            let _ = this.update(cx, |this, cx| {
                this.everyday.passwords.leave();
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
                if this.store.link.sign_in_site(card).as_ref() != Some(&site) {
                    return;
                }
                let kept = this.passwords().into_iter().flat_map(|p| p.on(&site));
                let mine: Vec<_> = kept.take(CHOICES).cloned().collect();
                if mine.is_empty() {
                    return this.ask_system_passwords(card, window, cx);
                }
                let accounts = mine.iter().map(|login| named(&login.name)).collect();
                this.question_serial += 1;
                // Never the number of a question that a page asked itself.
                let ticket = OURS + this.question_serial;
                let ids = mine.iter().map(|login| login.id).collect();
                this.everyday.passwords.choosing = Some((card, ticket, ids));
                let question = Question::SignIn { accounts };
                this.ask(card, ticket, site.name().to_owned(), question, window, cx);
            });
        })
        .detach();
    }

    /// The system's own passwords, in the panel the system draws.
    fn ask_system_passwords(&mut self, card: CardId, window: &mut Window, cx: &mut Context<Self>) {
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
        let ours = |c: &(CardId, u64, Vec<u64>)| c.0 == card && c.1 == ticket;
        let choosing = &mut self.everyday.passwords.choosing;
        let (_, _, ids) = choosing.take_if(|c| ours(c))?;
        match answer {
            Answer::Account(n) => {
                if let Some(id) = ids.get(*n) {
                    self.fill_password(card, *id, cx);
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

    fn fill_password(&mut self, card: CardId, id: u64, cx: &mut Context<Self>) {
        let (to, filling) = tokio::sync::oneshot::channel::<Filling>();
        self.password(PasswordAsk::Fill(id, to), cx);
        cx.spawn(async move |this, cx| {
            let Ok(filling) = filling.await else { return };
            let asked = this.update(cx, |this, _| {
                let pages = this.pages.borrow();
                pages.fill_password(&this.store.link, card, filling)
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

fn named(name: &str) -> String {
    if name.is_empty() {
        "No name".to_owned()
    } else {
        name.to_owned()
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
