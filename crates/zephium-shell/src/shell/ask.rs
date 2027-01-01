//! Questions a page or an agent asks: one family of sheets at the page they
//! belong to. The first line says who asks and for what; the safe answer
//! stands in the corner, and Escape always gives it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, point, px, size as area, AnyElement, AppContext as _, Bounds, Context, Entity,
    InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_ui::parts::{Ask, Avatar, Button, ButtonKind, ListRow, TextField, Tone, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _};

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
    /// The system has already refused location access.
    LocationOff,
    /// The site offers to sign you in with a saved account.
    SignIn { accounts: Vec<String> },
    /// A sign-in worked, and its password could be saved.
    Keep { name: String, change: bool },
    /// The connection is not private.
    Certificate { problem: String, can_continue: bool },
    /// The page sends a file nobody is known to have asked for.
    Download {
        name: String,
        size: Option<u64>,
        why: Why,
    },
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

/// Why a file is asked about instead of saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Nobody pressed anything.
    ByItself,
    /// It follows another one of the same site at once.
    Another,
    /// Someone may have pressed.
    Unsure,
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
    Always,
    Never,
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
    pub(super) pdf: Option<tokio::sync::oneshot::Sender<bool>>,
    pub card: CardId,
    pub id: u64,
    pub site: String,
    pub question: Question,
    /// The lines the person types into, for questions that take words.
    pub inputs: Vec<Entity<InputState>>,
    account_start: usize,
    pub(super) remember: bool,
    canvas_access: bool,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) buttons: [super::check::Target; 3],
    _subs: Vec<gpui::Subscription>,
}

impl Shell {
    #[cfg(windows)]
    pub fn leave_question_open(&self) -> bool {
        self.asking
            .iter()
            .any(|ask| matches!(ask.question, Question::Dialog { leaving: true, .. }))
    }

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
        #[cfg(all(debug_assertions, feature = "check-app"))]
        if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("voice") {
            println!("FAIL voice unexpected question");
            let answer = refusal(&question);
            if self.settle(card, id, &question, &answer, cx).is_none() {
                cx.emit(Answered { card, id, answer });
            }
            return;
        }
        if self.asking.len() < 16 {
            let mut subs = Vec::new();
            let mut line =
                |value: &str, hint: &'static str, masked: bool, cx: &mut Context<Self>| {
                    let value = value.to_owned();
                    let input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(zephium_ui::parts::inline::hint(hint))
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
                && self.front_card() == Some(card)
                && !self.asking.iter().any(|a| a.card == card);
            let focus = inputs.first().filter(|_| first_words).cloned();
            // The answer keys come to the sheet, not the page under it.
            let canvas_access = self.front_card().is_none()
                && matches!(question, Question::Access(_))
                && self.pages.borrow().has_keyboard(card, window, cx);
            let quiet = matches!(question, Question::Keep { .. });
            if (self.front_card() == Some(card) || canvas_access) && !quiet {
                self.pages.borrow_mut().blur(card, &self.focus, window, cx);
            }
            self.stop_live(cx);
            self.asking.push(Asking {
                pdf: None,
                canvas_access,
                remember: false,
                card,
                id,
                site,
                question,
                inputs,
                account_start: 0,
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
        let Some(card) = self.asked_page() else {
            return;
        };
        if let Some(i) = self.asking.iter().position(|a| a.card == card) {
            self.reply(i, answer, cx);
        }
    }

    /// The open page whose question is shown: the one the person is in, or the
    /// other of two when only that one asks.
    pub(super) fn asked_page(&self) -> Option<CardId> {
        if let Some(ask) = self.asking.iter().find(|a| a.pdf.is_some()) {
            return Some(ask.card);
        }
        let Some(front) = self.front_card() else {
            return self.asking.iter().find(|a| a.canvas_access).map(|a| a.card);
        };
        let asks = |id: &CardId| self.asking.iter().any(|a| a.card == *id);
        let mut open = [Some(front), self.place.card()]
            .into_iter()
            .flatten()
            .chain(self.beside_cards());
        open.find(asks).or(Some(front))
    }

    /// Answers the question `id` where it stands, if its page still asks it.
    pub(super) fn answer_at(
        &mut self,
        card: CardId,
        id: u64,
        answer: Answer,
        cx: &mut Context<Self>,
    ) {
        let first = self.asking.iter().position(|a| a.card == card);
        if let Some(i) = first.filter(|i| self.asking[*i].id == id) {
            self.reply(i, answer, cx);
        }
    }

    /// Refuses a question from somewhere else than its page. Anything but a
    /// refusal is answered at the page itself, where it can be seen.
    pub(super) fn refuse(&mut self, card: CardId, id: u64, cx: &mut Context<Self>) {
        if let Some(i) = self
            .asking
            .iter()
            .position(|a| a.card == card && a.id == id)
        {
            let answer = refusal(&self.asking[i].question);
            self.reply(i, answer, cx);
        }
    }

    fn reply(&mut self, i: usize, answer: Answer, cx: &mut Context<Self>) {
        if let Some(reply) = self.asking[i].pdf.take() {
            self.asking.remove(i);
            let _ = reply.send(matches!(answer, Answer::Proceed));
            cx.notify();
            return;
        }
        let card = self.asking[i].card;
        let id = self.asking[i].id;
        let question = self.asking[i].question.clone();
        match self.settle(card, id, &question, &answer, cx) {
            Some(true) => {}
            Some(false) => self.notice("This page is no longer waiting for an answer", cx),
            None => cx.emit(Answered { card, id, answer }),
        }
        self.asking.remove(i);
        cx.notify();
    }

    fn asks_for_words(&self) -> bool {
        let card = self.asked_page();
        self.asking
            .iter()
            .find(|a| Some(a.card) == card)
            .is_some_and(|a| !a.inputs.is_empty())
    }

    /// Sends what was typed into the open page's question.
    pub(super) fn send_words(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.asked_page() else {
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
        let Some(card) = self.asked_page() else {
            return false;
        };
        let Some(q) = self.asking.iter().find(|a| a.card == card) else {
            return false;
        };
        let answer = refusal(&q.question);
        self.answer(answer, cx);
        true
    }

    /// The answer Return gives, where it can do no harm.
    pub(super) fn accept_question(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(card) = self.asked_page() else {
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
                | Question::Keep { .. }
                | Question::Credentials { .. }
                | Question::Prompt { .. }
        ) {
            return false;
        }
        let answer = match q.question {
            // What was written there would be lost.
            Question::Dialog { leaving: true, .. } => Answer::Cancel,
            _ => primary(&q.question).1,
        };
        self.answer(answer, cx);
        true
    }

    /// The sheet for the open page's question, under its page bar.
    pub(super) fn render_question(
        &mut self,
        cw: f32,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let card = self.asked_page()?;
        let a = self.asking.iter().find(|a| a.card == card)?;
        // Drawn as the page that could not be shown, see places/halt.rs.
        if matches!(a.question, Question::Certificate { .. }) {
            return None;
        }
        let waiting = self.asking.iter().filter(|a| a.card == card).count() - 1;
        let look = cx.look();
        // Over the one of two pages that asks.
        let sides = self.sides(cw, top);
        let side = sides
            .iter()
            .find(|s| s.0 == card)
            .map(|s| s.1)
            .or_else(|| {
                (a.canvas_access || a.pdf.is_some())
                    .then(|| Bounds::new(point(px(0.), px(top)), area(px(cw), px(0.))))
            })?;
        let width = size::ask().min(
            if self.tiled() {
                px(cw)
            } else {
                side.size.width
            } - space::s24(),
        );
        let (sign, tone, asks, means) = words(a);
        let saved_profile = !self.store.link.temporary
            && self
                .store
                .state
                .prompts
                .entries
                .iter()
                .any(|p| p.ticket.id() == a.id && p.card == card);
        #[cfg(test)]
        let saved_profile = saved_profile || self.services.sample.iter().any(|e| e.card == card);
        let can_remember = saved_profile
            && !self.store.link.private
            && matches!(a.question, Question::Access(access) if access != Access::Clipboard);
        let remember = can_remember && a.remember;
        let means = if remember {
            "Zephium won’t ask again on this site.".into()
        } else {
            means
        };
        let shell = cx.entity().downgrade();
        let ticket = a.id;
        // Only the question that is shown can be answered, and only at its page.
        let act = |answer: Answer| {
            let shell = shell.clone();
            move |window: &mut gpui::Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |this, cx| {
                    if this.asked_page() != Some(card)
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
                        let answer = match (&answer, remember) {
                            (Answer::Allow, true) => Answer::Always,
                            (Answer::Deny, true) => Answer::Never,
                            _ => answer.clone(),
                        };
                        // Return the keyboard lent to the sheet. A call may
                        // request its second device as soon as we answer.
                        let resume = matches!(answer, Answer::Allow | Answer::Always)
                            && this.asking.iter().any(|q| {
                                q.card == card
                                    && q.id == ticket
                                    && matches!(
                                        q.question,
                                        Question::Access(
                                            Access::Camera
                                                | Access::Microphone
                                                | Access::CameraAndMicrophone
                                        )
                                    )
                            });
                        this.answer(answer, cx);
                        if resume && !this.asking.iter().any(|q| q.card == card) {
                            this.pages.borrow_mut().focus(card, window, cx);
                        }
                    }
                });
            }
        };
        let button = |id: &'static str, label: &'static str, kind: ButtonKind, answer: Answer| {
            let button = Button::new(id, label).kind(kind).on_press(act(answer));
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let button =
                super::check::locate(button, a.buttons[usize::from(id == "ask-second")].clone());
            button.into_any_element()
        };
        let mut sheet = Ask::new(("question", ticket as usize), sign, asks)
            .tone(tone)
            .width(width);
        sheet = match &a.question {
            // What a page wrote is kept apart from what Zephium says.
            Question::Dialog {
                text,
                leaving: false,
                ..
            }
            | Question::Prompt { text, .. }
                if !text.trim().is_empty() =>
            {
                sheet.inside(
                    div()
                        .id("page-words")
                        .max_h(text::body().line * 8.)
                        .overflow_y_scroll()
                        .text_color(look.ink.primary)
                        .child(text.clone()),
                )
            }
            _ => sheet.means(means),
        };
        if let Question::SignIn { accounts } = &a.question
            && !accounts.is_empty()
        {
            const PAGE: usize = 3;
            let start = a.account_start;
            let rows = accounts
                .iter()
                .enumerate()
                .skip(start)
                .take(PAGE)
                .map(|(i, name)| {
                    let row = ListRow::new(("account", i), name.clone())
                        .lead(Avatar::new(name.clone()))
                        .on_press(act(Answer::Account(i)));
                    #[cfg(all(debug_assertions, feature = "check-app"))]
                    if i == 0 {
                        return super::check::locate(row, a.buttons[2].clone()).into_any_element();
                    }
                    row.into_any_element()
                });
            let mut list = div().flex().flex_col().mx(-space::s8()).children(rows);
            if accounts.len() > PAGE {
                let mut controls = div().flex().gap(space::s8());
                for (label, offset) in [
                    ("Previous", start.checked_sub(PAGE)),
                    (
                        "Next",
                        (start + PAGE < accounts.len()).then_some(start + PAGE),
                    ),
                ] {
                    let Some(offset) = offset else { continue };
                    let shell = shell.clone();
                    controls =
                        controls.child(Button::new(label, label).kind(ButtonKind::Bare).on_press(
                            move |_, cx| {
                                let _ = shell.update(cx, |this, cx| {
                                    if let Some(q) = this
                                        .asking
                                        .iter_mut()
                                        .find(|q| q.card == card && q.id == ticket)
                                    {
                                        q.account_start = offset;
                                        cx.notify();
                                    }
                                });
                            },
                        ));
                }
                list = list.child(controls);
            }
            sheet = sheet.inside(list);
        }
        let labels: &[&'static str] = match a.question {
            Question::Credentials { .. } => &["Name", "Password"],
            _ => &["Answer"],
        };
        let inner = width - space::s16() * 2. - size::control_l() - space::s12();
        for (input, label) in a.inputs.iter().zip(labels) {
            sheet = sheet.inside(TextField::new(input, *label, inner));
        }
        let never = match a.question {
            Question::Keep { .. } => Some(("Never for this site", Answer::Deny)),
            Question::Download { .. } => Some(("Never from this site", Answer::Never)),
            _ => None,
        };
        if let Some((label, answer)) = never {
            let never = Button::new("ask-never", label)
                .kind(ButtonKind::Bare)
                .on_press(act(answer));
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let never = super::check::locate(never, a.buttons[2].clone());
            sheet = sheet.aside(never);
        }
        if waiting > 0 {
            sheet = sheet.aside(
                div()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(if waiting == 1 {
                        "1 more question".to_owned()
                    } else {
                        format!("{waiting} more questions")
                    }),
            );
        }
        let (first_label, first) = primary(&a.question);
        let (second_label, second) = secondary(&a.question);
        // The answer that gives something away stands beside the corner; what
        // changes nothing stands in it.
        let gives = matches!(
            a.question,
            Question::Access(_)
                | Question::Download { .. }
                | Question::Dialog { leaving: true, .. }
        );
        let accounts = matches!(&a.question, Question::SignIn { accounts } if !accounts.is_empty());
        let only = matches!(
            a.question,
            Question::LocationOff
                | Question::Certificate {
                    can_continue: false,
                    ..
                }
        );
        if can_remember {
            let shell = shell.clone();
            use zephium_ui::parts::{Check, Checked};
            let checked = if remember { Checked::Yes } else { Checked::No };
            sheet = sheet.inside(
                Check::new(
                    ("remember", ticket as usize),
                    format!("Remember for {}", a.site),
                    checked,
                )
                .on_change(move |on, _, cx| {
                    let _ = shell.update(cx, |s, cx| {
                        if let Some(q) = s
                            .asking
                            .iter_mut()
                            .find(|q| q.card == card && q.id == ticket)
                        {
                            q.remember = on;
                            cx.notify()
                        }
                    });
                }),
            );
        }
        sheet = if gives {
            sheet
                .answer(button("ask-first", first_label, ButtonKind::Usual, first))
                .answer(button("ask-second", second_label, ButtonKind::Main, second))
        } else {
            let (quiet, strong) = if accounts {
                (ButtonKind::Bare, ButtonKind::Usual)
            } else if matches!(a.question, Question::Certificate { .. } | Question::Stuck) {
                (ButtonKind::Bare, ButtonKind::Main)
            } else {
                (ButtonKind::Usual, ButtonKind::Main)
            };
            if !only {
                sheet = sheet.answer(button("ask-second", second_label, quiet, second));
            }
            sheet.answer(button("ask-first", first_label, strong, first))
        };
        Some(self.hang(
            sheet,
            width,
            side.center().x.clamp(width / 2., px(cw) - width / 2.),
            top,
        ))
    }

    /// Hangs a sheet under the bar of what it belongs to, around `middle`, and
    /// says which part of the page it covers.
    pub(super) fn hang(
        &self,
        sheet: Ask,
        width: Pixels,
        middle: Pixels,
        top: f32,
    ) -> (AnyElement, Bounds<Pixels>) {
        let at = point((middle - width / 2.).round(), px(top) + space::s8());
        let tall = self.sheet_height.clone();
        // Its words say how high it is; until they have, it keeps more than
        // it needs.
        let height = match tall.get() {
            h if h > 0. => px(h),
            _ => size::ask(),
        };
        let el = div()
            .absolute()
            .left(at.x)
            .top(at.y)
            .child(sheet)
            .child(measured(tall));
        (el.into_any_element(), Bounds::new(at, area(width, height)))
    }
}

/// Notes how high the thing around it came out.
pub(super) fn measured(height: Rc<Cell<f32>>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let now = f32::from(bounds.size.height);
            if (height.replace(now) - now).abs() > 0.5 {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A question in words: its sign, how grave it is, who asks for what, and
/// what that means.
pub(super) fn words(a: &Asking) -> (Sign, Tone, SharedString, SharedString) {
    let who = if a.site.is_empty() {
        "This page"
    } else {
        a.site.as_str()
    };
    let plain =
        |sign, asks: String, means: &str| (sign, Tone::Plain, asks.into(), means.to_owned().into());
    match &a.question {
        Question::LocationOff => plain(
            Sign::Pin,
            format!("{who} can’t get your location"),
            "Location access is off for Zephium. Check Location Services in System Settings.",
        ),
        Question::Access(what) => {
            let (sign, wants) = match what {
                Access::Camera => (Sign::Video, "use your camera"),
                Access::Microphone => (Sign::Speak, "use your microphone"),
                Access::CameraAndMicrophone => (Sign::Video, "use your camera and microphone"),
                Access::Location => (Sign::Pin, "know where you are"),
                Access::Notifications => (Sign::Bell, "send you notifications"),
                Access::Clipboard => (Sign::Copy, "read what you copied"),
            };
            plain(
                sign,
                format!("{who} wants to {wants}"),
                "Only while this page is open.",
            )
        }
        Question::SignIn { accounts } => plain(
            Sign::Person,
            format!("Sign in to {who} with a saved account"),
            if accounts.is_empty() {
                "No account is saved for this site yet."
            } else {
                ""
            },
        ),
        Question::Keep { name, change } => plain(
            Sign::Key,
            if *change {
                format!("Change the saved password for {who}?")
            } else {
                format!("Save the password for {who}?")
            },
            &match (name.is_empty(), change) {
                (false, false) => {
                    format!("{name}. It stays on this computer and is filled in when you ask.")
                }
                (false, true) => format!("{name} signed in with another one than was saved."),
                (true, _) => "It stays on this computer and is filled in when you ask.".to_owned(),
            },
        ),
        Question::Certificate { problem, .. } => (
            Sign::Lock,
            Tone::Bad,
            format!("The connection to {who} is not private").into(),
            format!(
                "{} Someone could be reading or changing what you send. Go back unless you know \
                 why this happens.",
                sentence(problem)
            )
            .into(),
        ),
        Question::Download { name, size, why } => plain(
            Sign::Download,
            match why {
                Why::ByItself => format!("{who} began a download by itself"),
                Why::Another => format!("{who} wants to save another file"),
                Why::Unsure => format!("{who} wants to save “{name}”"),
            },
            &match (why, size) {
                (Why::Unsure, Some(s)) => format!("{}, to Downloads.", super::human_size(*s)),
                (Why::Unsure, None) => "It goes to Downloads.".into(),
                (_, Some(s)) => {
                    format!(
                        "“{name}”, {}, would go to Downloads.",
                        super::human_size(*s)
                    )
                }
                (_, None) => format!("“{name}” would go to Downloads."),
            },
        ),
        Question::Files { multiple, kinds } => plain(
            Sign::Folder,
            if *multiple {
                format!("{who} asks for files")
            } else {
                format!("{who} asks for a file")
            },
            &if kinds.is_empty() {
                "It gets only what you choose.".to_owned()
            } else {
                let kinds = match kinds.split_last() {
                    Some((last, rest)) if !rest.is_empty() => {
                        format!("{} or {last}", rest.join(", "))
                    }
                    _ => kinds.join(", "),
                };
                format!("It takes {kinds}. It gets only what you choose.")
            },
        ),
        Question::Credentials {
            proxy,
            insecure,
            retry,
        } => (
            Sign::Lock,
            if *insecure || *retry {
                Tone::Wait
            } else {
                Tone::Plain
            },
            if *proxy {
                "Your network’s proxy asks for a name and password".into()
            } else {
                format!("{who} asks for a name and password").into()
            },
            if *retry {
                "That name or password was not accepted. Try again."
            } else if *insecure {
                "This connection is not private: others on the network could see what you type."
            } else if *proxy {
                "Pages can load once it has them."
            } else {
                "They go only to this site."
            }
            .into(),
        ),
        Question::Prompt { .. } => plain(Sign::Comment, format!("{who} asks you to write"), ""),
        Question::Dialog { leaving: true, .. } => plain(
            Sign::Comment,
            format!(
                "Leave {}?",
                if a.site.is_empty() { "this page" } else { who }
            ),
            "What you entered may not be saved.",
        ),
        Question::Dialog { confirm, .. } => plain(
            Sign::Comment,
            if *confirm {
                format!("{who} asks")
            } else {
                format!("{who} says")
            },
            "",
        ),
        Question::Stuck => plain(
            Sign::Warning,
            format!("{who} is not responding"),
            "You can wait for it, or stop it and load it again.",
        ),
    }
}

/// Ends in a full stop, whatever wrote it.
pub(super) fn sentence(words: &str) -> String {
    let words = words.trim();
    if words.is_empty() || words.ends_with(['.', '!', '?']) {
        words.to_owned()
    } else {
        format!("{words}.")
    }
}

/// The answer that changes nothing.
fn refusal(q: &Question) -> Answer {
    match q {
        Question::LocationOff | Question::Access(_) => Answer::Deny,
        Question::Certificate { .. } => Answer::Back,
        _ => Answer::Cancel,
    }
}

/// What that answer is called where its page is not in sight.
pub(super) fn refusal_name(q: &Question) -> &'static str {
    match q {
        Question::Certificate { .. } => "Go back",
        Question::Dialog { leaving: true, .. } => "Stay",
        Question::Stuck => "Wait",
        Question::LocationOff => "Dismiss",
        Question::Access(_) => "Don’t allow",
        _ => "Refuse",
    }
}

fn primary(q: &Question) -> (&'static str, Answer) {
    match q {
        Question::LocationOff => ("OK", Answer::Deny),
        Question::Access(_) => ("Allow", Answer::Allow),
        Question::SignIn { .. } => ("Not now", Answer::Cancel),
        Question::Keep { change: true, .. } => ("Change", Answer::Save),
        Question::Keep { .. } => ("Save", Answer::Save),
        Question::Certificate { .. } => ("Go back", Answer::Back),
        Question::Download { .. } => ("Save", Answer::Save),
        Question::Files { .. } => ("Choose…", Answer::Choose),
        Question::Dialog { leaving: true, .. } => ("Leave", Answer::Proceed),
        Question::Dialog {
            text,
            confirm: true,
            ..
        } if text == zephium_host::cards::PRINT_QUESTION => ("Print…", Answer::Proceed),
        Question::Dialog { .. } => ("OK", Answer::Proceed),
        Question::Credentials { .. } => ("Sign in", Answer::Proceed),
        Question::Prompt { .. } => ("OK", Answer::Proceed),
        Question::Stuck => ("Wait", Answer::Cancel),
    }
}

fn secondary(q: &Question) -> (&'static str, Answer) {
    match q {
        Question::LocationOff | Question::Access(_) => ("Don’t allow", Answer::Deny),
        Question::SignIn { .. } => ("Other passwords…", Answer::Open),
        Question::Keep { .. } => ("Not now", Answer::Cancel),
        Question::Certificate { .. } => ("Continue anyway", Answer::Proceed),
        Question::Download { .. } => ("Don’t save", Answer::Cancel),
        Question::Dialog {
            confirm: false,
            leaving: false,
            ..
        } => ("Dismiss", Answer::Cancel),
        Question::Dialog { leaving: true, .. } => ("Stay", Answer::Cancel),
        Question::Files { .. }
        | Question::Credentials { .. }
        | Question::Prompt { .. }
        | Question::Dialog { .. } => ("Cancel", Answer::Cancel),
        Question::Stuck => ("Stop the page", Answer::Proceed),
    }
}

impl Shell {
    pub fn ask_outside(
        &mut self,
        request: zephium_host::cards::outside::Permission,
        cx: &mut Context<Self>,
    ) {
        // What an agent of this workspace asks is answered where it works.
        let Some(request) = self.keep_request(request, cx) else {
            return;
        };
        if self.store.scope().0 == request.scope && self.outside.len() < 16 {
            self.question_serial += 1;
            self.stop_live(cx);
            self.outside.push_back((self.question_serial, request));
            self.expire_outside(cx);
            cx.notify();
        }
    }

    fn prune_outside(&mut self) {
        let scope = self.store.scope().0;
        self.outside
            .retain(|(_, req)| req.pending() && req.scope == scope);
    }

    pub fn expire_outside(&mut self, cx: &mut Context<Self>) {
        let before = self.outside.len();
        self.prune_outside();
        if self.outside.len() != before {
            cx.notify();
        }
        // The one who asked can give up at any time.
        if !self.outside.is_empty() {
            zephium_host::moments::look_again(std::time::Duration::from_secs(5));
        }
    }

    pub(super) fn answer_outside(&mut self, id: u64, allow: bool, cx: &mut Context<Self>) {
        self.choose_access(id, allow, false, cx)
    }
    pub(super) fn choose_access(
        &mut self,
        id: u64,
        allow: bool,
        change: bool,
        cx: &mut Context<Self>,
    ) {
        self.prune_outside();
        if let Some((key, req)) = self.outside.front_mut()
            && *key == id
            && let Some(receipt) = req.choose(allow, change)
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
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        self.prune_outside();
        let &(id, ref req) = self.outside.front()?;
        let look = cx.look();
        let width = (size::ask() + space::s32() * 2.).min(px(cw) - space::s24());
        let button = |key: &'static str, label: &'static str, allow: bool, change: bool| {
            let weak = cx.entity().downgrade();
            Button::new(key, label)
                .disabled(self.connected.permission_reply.is_some())
                .kind(if allow {
                    ButtonKind::Usual
                } else {
                    ButtonKind::Main
                })
                .on_press(move |_, cx| {
                    let _ = weak.update(cx, |s, cx| s.choose_access(id, allow, change, cx));
                })
        };
        let title = match &req.who {
            Some(who) => format!("“{who}” wants to join you in Zephium"),
            None => {
                let task = self.places_task(req.run);
                let name = task.map_or("An agent from outside".into(), |task| {
                    format!("{}, an agent from outside,", task.title)
                });
                format!("{name} asks for permission")
            }
        };
        let mut sheet = Ask::new(("outside-permission", id as usize), Sign::Agent, title)
            .tone(Tone::Wait)
            .width(width)
            .means(if req.who.is_some() {
                "Allow it only if you started it. What it sees goes to the service behind it."
            } else if req.can_allow {
                "This once. Allow it only if you asked for exactly this."
            } else {
                "It can’t be allowed from here."
            });
        let whole = req.who.is_none() || self.connected.spelled == Some(id);
        if req.who.is_some() {
            let choice = |key: &'static str, name: &'static str, means: &'static str, change| {
                let weak = cx.entity().downgrade();
                ListRow::new(key, name)
                    .stacked()
                    .detail(means)
                    .end(Glyph::new(Sign::Forward).size(size::icon_s()))
                    .on_press(move |_, cx| {
                        let _ = weak.update(cx, |s, cx| s.choose_access(id, true, change, cx));
                    })
            };
            let look = "Your notes, tasks and answers, and which pages are open";
            let work = "Also searches, opens its own pages and writes things down";
            sheet = sheet
                .inside(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::s2())
                        .child(choice("allow-read", "Let it look", look, false))
                        .child(choice("allow-change", "Let it work", work, true)),
                )
                .aside(
                    Button::new("outside-whole", "What it can see")
                        .kind(ButtonKind::Bare)
                        .on(whole)
                        .on_press(self.on_shell(cx, move |s, _, cx| {
                            let now = &mut s.connected.spelled;
                            *now = (*now != Some(id)).then_some(id);
                            cx.notify();
                        })),
                );
        }
        if whole {
            sheet = sheet.inside(
                div()
                    .id(("outside-details", id))
                    .max_h(px(ch) / 3.)
                    .overflow_y_scroll()
                    .overflow_x_scroll()
                    .px(space::s12())
                    .py(space::s8())
                    .rounded(radius::groove())
                    .bg(look.fill.quiet)
                    .step(text::small())
                    .text_color(look.ink.primary)
                    .child(req.detail.clone()),
            );
        }
        if req.who.is_none() && req.can_allow {
            sheet = sheet.answer(button("allow-once", "Allow once", true, false));
        }
        sheet = sheet.answer(button("refuse-agent", "Don’t allow", false, false));
        Some(self.hang(sheet, width, px(cw) / 2., f32::from(super::head::bar())))
    }
}

#[cfg(test)]
mod tests;
