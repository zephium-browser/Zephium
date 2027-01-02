//! Email codes use the same sheet whether opened here or by a hosted answer.
use super::*;
use gpui::Focusable as _;
use zephium_host::settings::account::{Challenge, Reply, Request};
use zephium_ui::parts::Ask as Sheet;

type Resume = Box<dyn FnOnce(&mut Shell, &mut Window, &mut Context<Shell>)>;
pub(super) struct Form {
    email: String,
    deletion: Option<String>,
    limited: bool,
    challenge: Option<Challenge>,
    field: Entity<InputState>,
    _events: gpui::Subscription,
    busy: Option<gpui::Task<()>>,
    wait: Option<gpui::Task<()>>,
    message: Option<&'static str>,
    resume: Option<Resume>,
}

fn digits(value: &str) -> Option<String> {
    if value.len() > 32 {
        return None;
    }
    let code: String = value
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    (code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit())).then_some(code)
}

impl Shell {
    pub(in crate::shell) fn sign_in(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        resume: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    ) {
        self.account_form(None, Some(Box::new(resume)), w, cx);
    }

    /// Open the email step. Only a persistent window may send an account request.
    pub fn show_sign_in(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.account_form(None, None, w, cx)
    }

    pub(super) fn account_form(
        &mut self,
        delete: Option<(String, String)>,
        resume: Option<Resume>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.store.link.private || self.everyday.settings.auth.is_some() {
            return;
        }
        let deleting = delete.is_some();
        let (field, events) = Self::account_input(deleting, w, cx);
        self.everyday.settings.auth = Some(Form {
            email: delete.as_ref().map(|d| d.1.clone()).unwrap_or_default(),
            deletion: delete.map(|d| d.0),
            limited: false,
            challenge: None,
            field,
            _events: events,
            busy: None,
            wait: None,
            message: None,
            resume,
        });
        self.focus_account(w, cx);
        cx.notify();
    }

    fn account_input(
        code: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, gpui::Subscription) {
        let field = cx.new(|cx| {
            InputState::new(w, cx)
                .validate(move |value, _| {
                    if code {
                        value.len() <= 32
                            && value
                                .chars()
                                .all(|c| c.is_ascii_digit() || c.is_whitespace() || c == '-')
                    } else {
                        value.len() <= 254
                    }
                })
                .masked(code)
                .placeholder(if code {
                    "Six-digit code"
                } else {
                    "Email address"
                })
        });
        let events = cx.subscribe_in(&field, w, |this, field, event: &InputEvent, w, cx| {
            let Some(form) = this.everyday.settings.auth.as_ref() else {
                return;
            };
            if &form.field != field || form.busy.is_some() {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } if form.deletion.is_none() => {
                    this.submit_account(w, cx)
                }
                InputEvent::Change
                    if form.challenge.is_some()
                        && form.deletion.is_none()
                        && digits(&field.read(cx).value()).is_some() =>
                {
                    this.submit_account(w, cx)
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            }
        });
        (field, events)
    }

    pub(in crate::shell) fn account_open(&self) -> bool {
        self.everyday.settings.auth.is_some()
    }

    fn focus_account(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &self.everyday.settings.auth {
            let focus = form.field.focus_handle(cx);
            if let Some(page) = self.front_card() {
                self.pages.borrow_mut().blur(page, &focus, w, cx)
            }
            focus.focus(w, cx);
        }
    }

    pub(in crate::shell) fn signs_in(&self) -> bool {
        self.everyday.settings.auth.is_some()
    }

    pub(in crate::shell) fn cancel_account(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(form) = &self.everyday.settings.auth else {
            return false;
        };
        if form.busy.is_some() {
            return true;
        }
        self.everyday.settings.auth = None;
        if self.places.open.is_some() {
            self.focus_place(w, cx)
        } else {
            self.return_focus(w, cx)
        }
        cx.notify();
        true
    }

    fn send_account_code(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.everyday.settings.auth else {
            return;
        };
        if form.wait.is_some() || form.busy.is_some() {
            return;
        }
        if form.challenge.is_none() && form.deletion.is_none() {
            let input = form.field.read(cx).value();
            let email = input.trim();
            if email.len() > 254 || email.is_empty() {
                form.message = Some("Enter your email address.");
                cx.notify();
                return;
            }
            form.email = email.into();
        }
        let request = if let Some(id) = &form.deletion {
            Request::DeleteCode(id.clone())
        } else {
            Request::Send(form.email.clone())
        };
        self.account_step(request, w, cx)
    }

    fn submit_account(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.everyday.settings.auth else {
            return;
        };
        if form.busy.is_some() || form.limited {
            return;
        }
        let Some(challenge) = form.challenge.clone() else {
            return self.send_account_code(w, cx);
        };
        let Some(code) = digits(&form.field.read(cx).value()) else {
            form.message = Some("Enter all six digits from the email.");
            cx.notify();
            return;
        };
        self.account_step(Request::Submit(challenge, code.into()), w, cx)
    }

    fn account_step(&mut self, request: Request, w: &mut Window, cx: &mut Context<Self>) {
        let no = self.no_secrets("Temporary windows don’t keep a sign-in.");
        let Some(form) = &mut self.everyday.settings.auth else {
            return;
        };
        if !self.store.link.keeps_secrets() {
            form.message = Some(no);
            cx.notify();
            return;
        }
        let read = self.store.link.account(request);
        let id = form.field.entity_id();
        form.message = None;
        form.busy = Some(cx.spawn_in(w, async move |weak, cx| {
            let result = tokio::spawn(read)
                .await
                .unwrap_or(Err("Couldn’t reach your account. Try again."));
            let _ = weak.update_in(cx, |this, w, cx| {
                let Some(form) = &mut this.everyday.settings.auth else {
                    return;
                };
                if form.field.entity_id() != id {
                    return;
                }
                if !this.store.link.keeps_secrets() {
                    this.everyday.settings.auth = None;
                    cx.notify();
                    return;
                }
                form.busy = None;
                cx.notify();
                let wait = match result {
                    Ok(Reply::Verified) => {
                        let resume = form.resume.take();
                        this.cancel_account(w, cx);
                        if let Some(resume) = resume {
                            resume(this, w, cx)
                        } else {
                            this.read_account(Request::Read, cx)
                        }
                        return;
                    }
                    Ok(Reply::Deleted | Reply::Out) => {
                        let deleted = matches!(result, Ok(Reply::Deleted));
                        this.cancel_account(w, cx);
                        this.everyday.settings.account.leave();
                        this.read_account(Request::Read, cx);
                        this.notice(
                            if deleted {
                                "Account deletion requested."
                            } else {
                                "Your session ended. Sign in again."
                            },
                            cx,
                        );
                        return;
                    }
                    Ok(Reply::Code(challenge, seconds)) => {
                        form.challenge = Some(challenge);
                        (form.field, form._events) = Self::account_input(true, w, cx);
                        Some(seconds)
                    }
                    Ok(Reply::Wait(seconds)) => {
                        form.limited = true;
                        form.message = Some("Please wait before trying again.");
                        Some(seconds)
                    }
                    Err(message) => {
                        form.message = Some(message);
                        if form.challenge.is_some() {
                            (form.field, form._events) = Self::account_input(true, w, cx);
                        }
                        None
                    }
                    _ => return,
                };
                if let Some(seconds) = wait {
                    form.wait = Some(cx.spawn(async move |weak, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(seconds.into()))
                            .await;
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(form) = &mut this.everyday.settings.auth {
                                form.wait = None;
                                if form.limited {
                                    form.limited = false;
                                    form.message = None
                                }
                                cx.notify()
                            }
                        });
                    }));
                }
                this.focus_account(w, cx)
            });
        }));
        cx.notify()
    }

    pub(in crate::shell) fn account_sheet(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let form = self.everyday.settings.auth.as_ref()?;
        let sent = form.challenge.is_some();
        let busy = form.busy.is_some();
        let waiting = form.wait.is_some();
        let email = &form.email;
        let (title, about, action) = match (form.deletion.is_some(), sent) {
            (true, true) => (
                "Delete account?",
                format!("Enter the code sent to {email}. Deletion is permanent and signs you out on all devices."),
                "Delete account",
            ),
            (true, false) => (
                "Delete account?",
                format!("We’ll email a confirmation code to {email}. Your account stays active until you confirm deletion."),
                "Send code",
            ),
            (false, true) => (
                "Check your email",
                format!("Enter the six-digit code sent to {email}."),
                "Sign in",
            ),
            (false, false) => (
                "Sign in to Zephium",
                "We’ll send a six-digit code to your email address.".into(),
                "Send code",
            ),
        };
        let mut ask = Sheet::new("sign-in", Sign::Person, title)
            .means(about)
            .width(size::ask());
        if sent || form.deletion.is_none() {
            ask = ask.inside(
                TextField::new(
                    &form.field,
                    if sent { "Email code" } else { "Email address" },
                    size::ask() - space::s32() * 3.,
                )
                .disabled(busy),
            )
        }
        if let Some(message) = form.message {
            ask = ask.means(message)
        }
        if sent {
            let mut options = div().flex().flex_wrap().gap(space::s8()).child(
                Button::new("resend", "Resend code")
                    .kind(ButtonKind::Bare)
                    .disabled(waiting || busy)
                    .on_press(act(cx, Self::send_account_code)),
            );
            if form.deletion.is_none() {
                options = options.child(
                    Button::new("different", "Change email")
                        .kind(ButtonKind::Bare)
                        .disabled(busy)
                        .on_press(act(cx, |this, w, cx| {
                            if let Some(form) = &mut this.everyday.settings.auth {
                                form.challenge = None;
                                form.message = None;
                                form.wait = None;
                                form.limited = false;
                                (form.field, form._events) = Self::account_input(false, w, cx);
                                form.field.update(cx, |field, cx| {
                                    field.set_value(form.email.clone(), w, cx)
                                });
                                this.focus_account(w, cx);
                                cx.notify()
                            }
                        })),
                );
            }
            ask = ask.inside(options);
        }
        let value = form.field.read(cx).value();
        let incomplete = if sent {
            digits(&value).is_none()
        } else {
            form.deletion.is_none() && value.trim().is_empty()
        };
        let ask = ask
            .answer(
                Button::new("cancel-account", "Cancel")
                    .disabled(busy)
                    .on_press(act(cx, |this, w, cx| {
                        this.cancel_account(w, cx);
                    })),
            )
            .answer(
                Button::new("continue-account", action)
                    .kind(if sent && form.deletion.is_some() {
                        ButtonKind::Danger
                    } else {
                        ButtonKind::Main
                    })
                    .busy(busy.then_some(Turning::Going))
                    .disabled(busy || form.limited || incomplete || (!sent && waiting))
                    .on_press(act(cx, Self::submit_account)),
            );
        Some(
            div()
                .id("account-sheet")
                .tab_group()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(cx.look().tone.well.opacity(0.75))
                .child(ask)
                .into_any_element(),
        )
    }
}
