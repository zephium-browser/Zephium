//! Questions a page asks: one family of sheets that hang from the page bar
//! of the page that asked, in plain words, with the safe answer on the right
//! and Return and Escape doing the obvious thing.

use gpui::prelude::FluentBuilder as _;
use gpui::StatefulInteractiveElement as _;
use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, SharedString, Styled,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_ui::look::{radius, space, text, Elevation};
use zephium_ui::style::TextStyled;
use zephium_ui::{Button, ButtonKind, ButtonSize, Icon, IconName};

use super::Shell;
use crate::model::CardId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Camera,
    Microphone,
    CameraAndMicrophone,
    Location,
    Notifications,
    Clipboard,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// The page wants to use something of yours.
    Access(Access),
    /// The site offers to sign you in with a saved account.
    SignIn { accounts: Vec<String> },
    /// The connection is not private.
    Certificate { problem: String, can_continue: bool },
    /// The page sends a file.
    Download { name: String, size: Option<u64> },
    /// The page asks you to choose files.
    Files { multiple: bool, kinds: Vec<String> },
    /// alert, confirm, or a leave-page check.
    Dialog {
        text: String,
        confirm: bool,
        leaving: bool,
    },
    /// The site itself asks for a name and password (HTTP sign-in). Nothing
    /// the server wrote is shown: only where it came from and how.
    Credentials {
        proxy: bool,
        insecure: bool,
        retry: bool,
    },
    /// The page asks for one line of text.
    Prompt { text: String, default: String },
    /// The page stopped responding.
    Stuck,
}

/// A password typed into a sheet. It never prints.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

/// The answer to a question, sent back to the page that asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Deny,
    Account(usize),
    Proceed,
    Back,
    Save,
    Open,
    Choose,
    Cancel,
    Credentials { name: String, password: Secret },
    Text(String),
}

/// A page's question was answered.
pub struct Answered {
    pub card: CardId,
    pub id: u64,
    pub answer: Answer,
}

pub struct Asking {
    pub card: CardId,
    pub id: u64,
    pub site: String,
    pub question: Question,
    /// The lines the person types into, for questions that take words.
    pub inputs: Vec<Entity<InputState>>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) buttons: [super::check::Target; 3],
    _subs: Vec<gpui::Subscription>,
}

impl Shell {
    /// Shows `question` on the page `card`. The newest question waits behind
    /// one already showing on that page.
    pub fn ask(
        &mut self,
        card: CardId,
        id: u64,
        site: String,
        question: Question,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if self.asking.len() < 16 {
            let mut subs = Vec::new();
            let mut line =
                |value: &str, hint: &'static str, masked: bool, cx: &mut Context<Self>| {
                    let value = value.to_owned();
                    let input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(hint)
                            .default_value(value)
                            .masked(masked)
                    });
                    // Return in the last line sends the answer.
                    let sub = cx.subscribe(&input, |this: &mut Self, _, e: &InputEvent, cx| {
                        if matches!(e, InputEvent::PressEnter { .. }) {
                            this.send_words(cx);
                        }
                    });
                    subs.push(sub);
                    input
                };
            let inputs = match &question {
                Question::Credentials { .. } => {
                    vec![line("", "Name", false, cx), line("", "Password", true, cx)]
                }
                Question::Prompt { default, .. } => vec![line(default, "", false, cx)],
                _ => Vec::new(),
            };
            let first_words = !inputs.is_empty()
                && self.place.card() == Some(card)
                && !self.asking.iter().any(|a| a.card == card);
            let focus = inputs.first().filter(|_| first_words).cloned();
            // The answer keys come to the sheet, not the page under it.
            if self.place.card() == Some(card) {
                self.pages.borrow_mut().blur(card, &self.focus, window, cx);
            }
            self.asking.push(Asking {
                card,
                id,
                site,
                question,
                inputs,
                #[cfg(all(debug_assertions, feature = "check-app"))]
                buttons: Default::default(),
                _subs: subs,
            });
            if let Some(first) = focus {
                first.update(cx, |s, cx| s.focus(window, cx));
            }
            cx.notify();
        }
    }

    /// The page withdrew its question, or went away.
    pub fn withdraw(&mut self, card: CardId, id: u64, cx: &mut Context<Self>) {
        self.asking.retain(|a| !(a.card == card && a.id == id));
        cx.notify();
    }

    pub(super) fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let Some(card) = self.place.card() else {
            return;
        };
        let Some(i) = self.asking.iter().position(|a| a.card == card) else {
            return;
        };
        let id = self.asking[i].id;
        let question = self.asking[i].question.clone();
        match self.settle(id, &question, &answer) {
            Some(true) => {}
            Some(false) => self.notice("This page is no longer waiting for an answer", cx),
            None => cx.emit(Answered { card, id, answer }),
        }
        self.asking.remove(i);
        cx.notify();
    }

    fn asks_for_words(&self) -> bool {
        let card = self.place.card();
        self.asking
            .iter()
            .find(|a| Some(a.card) == card)
            .is_some_and(|a| !a.inputs.is_empty())
    }

    /// Sends what was typed into the open page's question.
    pub(super) fn send_words(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.place.card() else {
            return;
        };
        let Some(a) = self.asking.iter().find(|a| a.card == card) else {
            return;
        };
        let value = |i: usize| {
            a.inputs
                .get(i)
                .map(|s| s.read(cx).value().to_string())
                .unwrap_or_default()
        };
        let answer = match a.question {
            Question::Credentials { .. } => {
                let name = value(0);
                if name.trim().is_empty() {
                    return;
                }
                Answer::Credentials {
                    name,
                    password: Secret(value(1)),
                }
            }
            Question::Prompt { .. } => Answer::Text(value(0)),
            _ => return,
        };
        self.answer(answer, cx);
    }

    /// The answer Escape gives: always the one that changes nothing.
    pub(super) fn dismiss_question(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(card) = self.place.card() else {
            return false;
        };
        let Some(q) = self.asking.iter().find(|a| a.card == card) else {
            return false;
        };
        let answer = match q.question {
            Question::Access(_) => Answer::Deny,
            Question::Certificate { .. } => Answer::Back,
            _ => Answer::Cancel,
        };
        self.answer(answer, cx);
        true
    }

    /// The answer Return gives: the right-hand button.
    pub(super) fn accept_question(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(card) = self.place.card() else {
            return false;
        };
        let Some(q) = self.asking.iter().find(|a| a.card == card) else {
            return false;
        };
        // A page can ask while someone is typing. Return never grants it
        // anything, accepts a file or chooses an account.
        if matches!(
            q.question,
            Question::Access(_)
                | Question::Download { .. }
                | Question::Stuck
                | Question::SignIn { .. }
                | Question::Credentials { .. }
                | Question::Prompt { .. }
        ) {
            return false;
        }
        let answer = primary(&q.question).1;
        self.answer(answer, cx);
        true
    }

    /// The sheet for the open page's question, under its page bar.
    pub(super) fn render_question(
        &mut self,
        cw: f32,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        let card = self.place.card()?;
        let a = self.asking.iter().find(|a| a.card == card)?;
        let waiting = self.asking.iter().filter(|a| a.card == card).count() - 1;
        let look = self.look;
        let p = look.palette;
        let width = (cw - 48.).min(452.);
        let x = (cw - width) / 2.;
        let (glyph, tone, title, detail) = words(a, &p);
        let warn = matches!(a.question, Question::Certificate { .. });
        let shell = cx.entity().downgrade();
        let ticket = a.id;
        let button = |id: &'static str, label: SharedString, kind: ButtonKind, answer: Answer| {
            let shell = shell.clone();
            let button = Button::new(id, label)
                .kind(kind)
                .size(ButtonSize::Large)
                .on_click(move |_, cx| {
                    let _ = shell.update(cx, |this, cx| {
                        if this.place.card() != Some(card)
                            || this
                                .asking
                                .iter()
                                .find(|q| q.card == card)
                                .is_none_or(|q| q.id != ticket)
                        {
                            return;
                        }
                        if answer == Answer::Proceed && this.asks_for_words() {
                            this.send_words(cx);
                        } else {
                            this.answer(answer.clone(), cx);
                        }
                    });
                });
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let button =
                super::check::locate(button, a.buttons[usize::from(id == "ask-second")].clone());
            button
        };
        let (second_label, second) = secondary(&a.question);
        let (first_label, first) = primary(&a.question);
        // With accounts to choose, the accounts lead and the way out is quiet.
        let quiet = matches!(&a.question, Question::SignIn { accounts } if !accounts.is_empty());
        let accounts = match &a.question {
            Question::SignIn { accounts } => accounts.clone(),
            _ => Vec::new(),
        };
        let height_guess = 132. + accounts.len().min(3) as f32 * 44. + a.inputs.len() as f32 * 60.;
        let words_in = (!a.inputs.is_empty()).then(|| {
            let labels: &[&str] = match a.question {
                Question::Credentials { .. } => &["Name", "Password"],
                _ => &["Answer"],
            };
            div().pl(px(52.)).flex().flex_col().gap(space::S8).children(
                a.inputs.iter().zip(labels).map(|(input, label)| {
                    zephium_ui::field::TextInput::new(input, *label).focused(false)
                }),
            )
        });

        let body = div()
            .flex()
            .gap(space::S16)
            .child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .rounded(radius::PANEL)
                    .bg(tone.opacity(0.12))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(glyph).size(px(18.)).color(tone)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(space::S4)
                    .child(
                        div()
                            .text_step(text::CALLOUT)
                            .text_color(p.text.tertiary)
                            .font_weight(FontWeight::MEDIUM)
                            .child(a.site.clone()),
                    )
                    .child(
                        div()
                            .text_step(text::READING)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text.primary)
                            .child(title),
                    )
                    .children(detail.map(|d| {
                        div()
                            .text_step(text::BODY)
                            .text_color(p.text.secondary)
                            .line_clamp(4)
                            .child(d)
                    })),
            );

        let list = (!accounts.is_empty()).then(|| {
            div().flex().flex_col().gap(space::S2).pl(px(52.)).children(
                accounts.iter().take(3).enumerate().map(|(i, name)| {
                    let row = div()
                        .id(("account", i))
                        .role(gpui::Role::Button)
                        .aria_label(SharedString::from(format!("Sign in as {name}")))
                        .h(px(44.))
                        .px(space::S8)
                        .flex()
                        .items_center()
                        .gap(space::S8)
                        .rounded(radius::BUTTON)
                        .border_1()
                        .border_color(p.separator)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.control.fill).border_color(p.control.border))
                        .active(move |s| s.bg(p.control.pressed))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.answer(Answer::Account(i), cx)),
                        )
                        .child(
                            div()
                                .size(px(24.))
                                .rounded_full()
                                .bg(p.accent_tint)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_step(text::SUBHEAD)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.link)
                                .child(
                                    name.chars()
                                        .next()
                                        .map(|c| c.to_uppercase().to_string())
                                        .unwrap_or_default(),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_step(text::BODY)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text.primary)
                                .child(name.clone()),
                        )
                        .child(
                            Icon::new(IconName::ArrowRight)
                                .size(px(12.))
                                .color(p.text.tertiary),
                        );
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    let row = row.relative().when(i == 0, |el| {
                        let target = a.buttons[2].clone();
                        el.child(
                            gpui::canvas(
                                |_, _, _| (),
                                move |bounds, _, _, _| target.set(Some(bounds.center())),
                            )
                            .absolute()
                            .inset_0(),
                        )
                    });
                    row
                }),
            )
        });

        let actions = div()
            .flex()
            .items_center()
            .gap(space::S8)
            .child(
                div()
                    .flex_1()
                    .text_step(text::SUBHEAD)
                    .text_color(p.text.tertiary)
                    .when(waiting > 0, |el| {
                        el.child(if waiting == 1 {
                            "1 more question".to_string()
                        } else {
                            format!("{waiting} more questions")
                        })
                    }),
            )
            .when(
                !matches!(
                    a.question,
                    Question::Certificate {
                        can_continue: false,
                        ..
                    }
                ),
                |el| {
                    el.child(button(
                        "ask-second",
                        second_label,
                        if quiet {
                            ButtonKind::Ghost
                        } else {
                            ButtonKind::Secondary
                        },
                        second,
                    ))
                },
            )
            .child(button(
                "ask-first",
                first_label,
                if quiet {
                    ButtonKind::Ghost
                } else {
                    ButtonKind::Primary
                },
                first,
            ));

        let sheet = div()
            .id("question")
            .absolute()
            .left(px(x))
            .top(px(top))
            .w(px(width))
            .flex()
            .flex_col()
            .gap(space::S16)
            .p(space::S20)
            .rounded_b(radius::WINDOW)
            .bg(if look.is_dark() {
                p.surface.overlay
            } else {
                p.surface.content
            })
            .border_1()
            .border_t_0()
            .border_color(if look.is_dark() {
                p.separator
            } else {
                p.control.border.opacity(0.6)
            })
            .shadow(look.depth(Elevation::Popover))
            .occlude()
            .when(warn, |el| {
                el.border_t_2().border_color(p.status.danger.opacity(0.7))
            })
            .child(body)
            .children(list)
            .children(words_in)
            .child(actions);
        let bounds = gpui::Bounds::new(
            gpui::point(px(x), px(top)),
            gpui::size(px(width), px(height_guess)),
        );
        Some((sheet.into_any_element(), bounds))
    }
}

fn words(
    a: &Asking,
    p: &zephium_ui::look::Palette,
) -> (IconName, gpui::Hsla, SharedString, Option<SharedString>) {
    match &a.question {
        Question::Access(what) => {
            let (glyph, thing) = match what {
                Access::Camera => (IconName::Video, "your camera"),
                Access::Microphone => (IconName::Mic, "your microphone"),
                Access::CameraAndMicrophone => (IconName::Video, "your camera and microphone"),
                Access::Location => (IconName::Globe, "your location"),
                Access::Notifications => (IconName::Alert, "to send you notifications"),
                Access::Clipboard => (IconName::Note, "what you copied"),
            };
            let title = if matches!(what, Access::Notifications) {
                format!("Wants {thing}")
            } else {
                format!("Wants to use {thing}")
            };
            (glyph, p.accent, title.into(), Some("Only while this page is open. You can change it from the page bar.".into()))
        }
        Question::SignIn { accounts } => (
            IconName::User,
            p.accent,
            "Sign in with a saved account".into(),
            (accounts.is_empty()).then(|| "No saved account for this site yet.".into()),
        ),
        Question::Certificate { problem, .. } => (
            IconName::Lock,
            p.status.danger,
            "This connection is not private".into(),
            Some(format!("{problem} Someone could be reading or changing what you send. Go back unless you know why this happens.").into()),
        ),
        Question::Download { name, size } => (
            IconName::File,
            p.accent,
            name.clone().into(),
            Some(match size {
                Some(s) => format!("{} · Goes to Downloads", super::human_size(*s)).into(),
                None => "Goes to Downloads".into(),
            }),
        ),
        Question::Files { multiple, kinds } => (
            IconName::Folder,
            p.accent,
            if *multiple {
                "Choose files to upload".into()
            } else {
                "Choose a file to upload".into()
            },
            (!kinds.is_empty()).then(|| kinds.join(", ").into()),
        ),
        Question::Credentials {
            proxy,
            insecure,
            retry,
        } => (
            IconName::Lock,
            if *insecure || *retry { p.status.warning } else { p.accent },
            if *proxy {
                "Sign in to your network's proxy".into()
            } else {
                "Sign in to this site".into()
            },
            Some(
                if *retry {
                    "That name or password was not accepted. Try again."
                } else if *insecure {
                    "This connection is not private: others on the network could see what you type."
                } else if *proxy {
                    "The proxy asks for a name and password before pages can load."
                } else {
                    "The site asks for a name and password."
                }
                .into(),
            ),
        ),
        Question::Prompt { text, .. } => (
            IconName::Comment,
            p.text.secondary,
            if text.trim().is_empty() {
                "The page asks you to type something".into()
            } else {
                text.clone().into()
            },
            None,
        ),
        Question::Dialog {
            text,
            confirm: _,
            leaving,
        } => (
            IconName::Comment,
            p.text.secondary,
            if *leaving {
                "Leave this page?".into()
            } else {
                text.clone().into()
            },
            leaving.then(|| "What you entered may not be saved.".into()),
        ),
        Question::Stuck => (
            IconName::Alert,
            p.text.secondary,
            "This page is not responding".into(),
            Some("You can wait for it, or stop it and load it again.".into()),
        ),
    }
}

fn primary(q: &Question) -> (SharedString, Answer) {
    match q {
        Question::Access(_) => ("Allow".into(), Answer::Allow),
        Question::SignIn { .. } => ("Not now".into(), Answer::Cancel),
        Question::Certificate { .. } => ("Go back".into(), Answer::Back),
        Question::Download { .. } => ("Save".into(), Answer::Save),
        Question::Files { .. } => ("Choose…".into(), Answer::Choose),
        Question::Dialog { leaving: true, .. } => ("Leave".into(), Answer::Proceed),
        Question::Dialog { .. } => ("OK".into(), Answer::Proceed),
        Question::Credentials { .. } => ("Sign in".into(), Answer::Proceed),
        Question::Prompt { .. } => ("OK".into(), Answer::Proceed),
        Question::Stuck => ("Wait".into(), Answer::Cancel),
    }
}

fn secondary(q: &Question) -> (SharedString, Answer) {
    match q {
        Question::Access(_) => ("Don't allow".into(), Answer::Deny),
        Question::SignIn { .. } => ("Never for this site".into(), Answer::Deny),
        Question::Certificate { .. } => ("Continue anyway".into(), Answer::Proceed),
        Question::Download { .. } => ("Cancel".into(), Answer::Cancel),
        Question::Files { .. } => ("Cancel".into(), Answer::Cancel),
        Question::Dialog {
            confirm: false,
            leaving: false,
            ..
        } => ("Dismiss".into(), Answer::Cancel),
        Question::Credentials { .. } | Question::Prompt { .. } => ("Cancel".into(), Answer::Cancel),
        Question::Dialog { leaving: true, .. } => ("Stay".into(), Answer::Cancel),
        Question::Dialog { .. } => ("Cancel".into(), Answer::Cancel),
        Question::Stuck => ("Stop the page".into(), Answer::Proceed),
    }
}

impl Shell {
    pub fn ask_outside(
        &mut self,
        request: zephium_host::cards::outside::Permission,
        cx: &mut Context<Self>,
    ) {
        if self
            .store
            .product()
            .is_some_and(|p| p.scope().0 == request.scope)
            && self.outside.len() < 16
        {
            self.question_serial += 1;
            self.outside.push_back((self.question_serial, request));
            cx.notify();
        }
    }

    fn prune_outside(&mut self) {
        let scope = self.store.product().map(|p| p.scope().0);
        self.outside
            .retain(|(_, req)| req.pending() && Some(req.scope) == scope);
    }

    pub fn expire_outside(&mut self, cx: &mut Context<Self>) {
        let before = self.outside.len();
        self.prune_outside();
        if self.outside.len() != before {
            cx.notify();
        }
    }

    pub(super) fn answer_outside(&mut self, id: u64, allow: bool, cx: &mut Context<Self>) {
        self.prune_outside();
        if let Some((key, req)) = self.outside.front_mut()
            && *key == id
            && let Some(receipt) = req.answer(allow)
        {
            self.connected.permission_reply = Some(cx.spawn(async move |this, cx| {
                let accepted = receipt.await.unwrap_or(false);
                let _ = this.update(cx, |s, cx| {
                    s.connected.permission_reply = None;
                    s.outside.retain(|(key, _)| *key != id);
                    if !accepted {
                        s.notice("This request is no longer active", cx)
                    }
                    cx.notify()
                });
            }));
        }
        cx.notify();
    }

    pub(super) fn render_outside(
        &mut self,
        cw: f32,
        ch: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        self.prune_outside();
        let &(id, ref req) = self.outside.front()?;
        let p = self.look.palette;
        let width = (cw - 40.).min(480.);
        let top = super::board::TOP;
        let height = (ch - top - 32.).min(340.);
        let x = (cw - width) / 2.;
        let button = |key: &'static str, label: &'static str, allow: bool| {
            let weak = cx.entity().downgrade();
            Button::new(key, label)
                .disabled(self.connected.permission_reply.is_some())
                .size(ButtonSize::Large)
                .kind(if allow {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Primary
                })
                .on_click(move |_, cx| {
                    let _ = weak.update(cx, |s, cx| s.answer_outside(id, allow, cx));
                })
        };
        let sheet = div()
            .id("outside-permission")
            .absolute()
            .left(px(x))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .p(space::S20)
            .flex()
            .flex_col()
            .gap(space::S12)
            .rounded_b(radius::WINDOW)
            .border_1()
            .border_color(p.separator)
            .bg(p.surface.overlay)
            .shadow(self.look.depth(Elevation::Popover))
            .occlude()
            .child(
                div()
                    .text_step(text::READING)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("An outside agent needs permission"),
            )
            .child(
                div()
                    .text_step(text::SUBHEAD)
                    .text_color(p.text.secondary)
                    .child(format!("Run {}", req.run)),
            )
            .child(
                div()
                    .id(("outside-details", id))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .overflow_x_scroll()
                    .text_step(text::BODY)
                    .child(req.detail.clone()),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(space::S8)
                    .when(req.can_allow, |el| {
                        el.child(button("allow-once", "Allow once", true))
                    })
                    .child(button("refuse-agent", "Don’t allow", false)),
            );
        Some((
            sheet.into_any_element(),
            gpui::Bounds::new(
                gpui::point(px(x), px(top)),
                gpui::size(px(width), px(height)),
            ),
        ))
    }
}
