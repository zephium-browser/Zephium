//! The one place to speak to an agent of the workspace: in the island for the
//! one that is chosen, whether it is far, near or open in full.

use gpui::prelude::FluentBuilder as _;
use gpui::{Anchor, AppContext as _, ClipboardItem, Focusable as _, Pixels};
use gpui_component::input::{InputEvent, TextareaState};
use zephium_host::cards::outside::protocol as agent;
use zephium_ui::parts::session::Mark;
use zephium_ui::parts::{
    inline::composer, Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Opens,
    RunState, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text};

use super::model::known;
use super::*;

pub(in crate::shell) struct Field {
    pub input: Entity<TextareaState>,
    pub given: Vec<Given>,
    _typed: gpui::Subscription,
}

/// More things than this go along with nothing.
const MOST: usize = 12;

/// Said where it is chosen, so that nobody finds out later.
const FREELY: &str = "Edit freely can delete files in this folder without asking, also some that \
                      cannot be brought back.";
const FULL: &str = "Full access can read, change and delete anything on this computer and use the \
                    network, without asking. It holds only for this session.";
const READS: &str = "This agent can read files outside of this folder, also when it asks first.";

/// How one is set, and what else it could be set to.
struct Settings {
    card: CardId,
    can: agent::Capabilities,
    model: SharedString,
    effort: SharedString,
    mode: SharedString,
    /// It can only read what it works with until it asked.
    reads_little: bool,
}

impl Shell {
    fn session_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.working.field.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
        });
        let typed = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, w, cx| match event {
                InputEvent::PressEnter { secondary, .. } => this.say_words(*secondary, w, cx),
                InputEvent::Change => {
                    this.look_for_names(cx);
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            },
        );
        self.working.field = Some(Field {
            input,
            given: vec![],
            _typed: typed,
        });
    }

    fn typed_words(&self, cx: &gpui::App) -> String {
        let field = self.working.field.as_ref();
        field.map_or_else(String::new, |f| f.input.read(cx).value().to_string())
    }

    /// What was typed to the one that is left stays with it.
    pub(super) fn keep_draft(&mut self, cx: &mut Context<Self>) {
        let words = self.typed_words(cx);
        let Some(field) = &mut self.working.field else {
            return;
        };
        let given = std::mem::take(&mut field.given);
        if let Some(card) = self.working.chosen {
            if words.trim().is_empty() && given.is_empty() {
                self.working.drafts.remove(&card);
            } else {
                self.working.drafts.insert(card, (words, given));
            }
        }
    }

    /// Gives the keyboard to the field, with what was begun there before.
    pub(in crate::shell) fn open_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_words(window, cx);
        if let Some(field) = &self.working.field {
            field.input.update(cx, |s, cx| s.focus(window, cx));
        }
    }

    fn set_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.session_input(window, cx);
        let (words, given) = match (self.working.chosen, self.working.unsent.take()) {
            (None, Some(unsent)) => unsent,
            (Some(card), _) => self.working.drafts.remove(&card).unwrap_or_default(),
            _ => Default::default(),
        };
        let says = self.session_hint(cx);
        if let Some(field) = &mut self.working.field {
            field.given = given;
            field.input.update(cx, |s, cx| {
                s.set_placeholder(says, window, cx);
                s.set_value(words, window, cx);
            });
        }
    }

    fn session_hint(&self, cx: &gpui::App) -> SharedString {
        if let Some(new) = &self.working.new {
            return format!("What should {} do?", known(&new.provider).1).into();
        }
        let work = self
            .working
            .chosen
            .and_then(|card| self.session_layer.read(cx).work(card));
        let Some(work) = work else {
            return SharedString::default();
        };
        match (work.request(), work.works()) {
            (Some(r), _) if matches!(r.kind, agent::RequestKind::Question { .. }) => {
                "Or say it in your own words".into()
            }
            (Some(_), _) => "It waits for your answer first".into(),
            (None, true) => format!("Tell {} something while it works", work.who).into(),
            (None, false) => format!("What should {} do next?", work.who).into(),
        }
    }

    /// Chooses the one that is spoken to, or none.
    pub(in crate::shell) fn choose_session(
        &mut self,
        card: Option<CardId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.working.chosen == card && self.working.new.is_none() {
            return;
        }
        self.keep_draft(cx);
        self.working.new = None;
        self.working.chosen = card;
        self.session_layer.update(cx, |l, cx| {
            l.choose(card, cx);
            if let Some(card) = card {
                l.change(card, |w| w.seen = true, cx);
            }
        });
        if card.is_some() {
            self.set_words(window, cx);
        }
        cx.notify();
    }

    /// The field of a session is closed by what the person does elsewhere.
    pub(in crate::shell) fn session_escape(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let typing = self.session_typing(window, cx);
        if self.working.new.is_some() {
            self.end_begin(window, cx);
            return true;
        }
        let whole = self.session_layer.read(cx).whole.is_some();
        if typing && !(whole && self.typed_words(cx).is_empty()) {
            self.focus_canvas(window, cx);
            cx.notify();
            return true;
        }
        if whole {
            self.close_whole(window, cx);
            return true;
        }
        if self.working.chosen.is_some() {
            self.choose_session(None, window, cx);
            return true;
        }
        false
    }

    /// Whether there is something of one for Escape to leave.
    pub(in crate::shell) fn session_open(&self, window: &Window, cx: &gpui::App) -> bool {
        self.working.new.is_some()
            || self.working.chosen.is_some()
            || self.session_layer.read(cx).whole.is_some()
            || self.session_typing(window, cx)
    }

    pub(in crate::shell) fn session_typing(&self, window: &Window, cx: &gpui::App) -> bool {
        let field = self.working.field.as_ref();
        field.is_some_and(|f| f.input.focus_handle(cx).contains_focused(window, cx))
    }

    /// A number pressed on the canvas answers what the chosen one asks.
    pub(in crate::shell) fn session_answers(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(card) = self.working.chosen else {
            return false;
        };
        let digit = text.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        let layer = self.session_layer.read(cx);
        let Some(at) = digit
            .filter(|_| layer.work(card).is_some())
            .and_then(|n| layer.answered_by(card, n, cx))
        else {
            return false;
        };
        self.answer_session(card, at, cx);
        true
    }

    /// The line everything else written on the canvas is said to it in.
    pub(in crate::shell) fn session_writing(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Entity<gpui_component::input::TextareaState>> {
        let card = self.working.chosen?;
        self.session_layer.read(cx).work(card)?;
        self.session_input(window, cx);
        let input = self.working.field.as_ref()?.input.clone();
        input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
        Some(input)
    }

    /// Keys in the empty field that mean something else than a letter: the
    /// number of an answer, and up for what was said last.
    fn words_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if !key.modifiers.modified() && self.names_key(&key.key, window, cx) {
            cx.stop_propagation();
            return;
        }
        if !self.typed_words(cx).is_empty() || key.modifiers.modified() {
            return;
        }
        let Some(card) = self.working.chosen else {
            return;
        };
        let work = self.session_layer.read(cx).work(card);
        if key.key == "up" {
            let last = work
                .and_then(Work::asked)
                .map(|a| a.0)
                .filter(|w| !w.is_empty());
            if let Some(last) = last.map(str::to_owned) {
                cx.stop_propagation();
                self.set_field(last, window, cx);
            }
            return;
        }
        let Ok(n) = key.key.parse::<usize>() else {
            return;
        };
        let layer = self.session_layer.read(cx);
        if let Some(at) = n
            .checked_sub(1)
            .and_then(|n| layer.answered_by(card, n, cx))
        {
            cx.stop_propagation();
            self.answer_session(card, at, cx);
        }
    }

    pub(in crate::shell) fn set_field(
        &mut self,
        words: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = &self.working.field {
            field.input.update(cx, |s, cx| {
                s.set_value(words, window, cx);
                s.focus(window, cx);
            });
        }
    }

    /// Names a place in a file where the words are typed.
    pub(super) fn point_words(&mut self, at: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = &self.working.field {
            let typed = field.input.read(cx).value();
            let apart = match typed.is_empty() || typed.ends_with([' ', '\n']) {
                true => "",
                false => " ",
            };
            let words = format!("{apart}{at} ");
            field.input.update(cx, |s, cx| {
                s.focus(window, cx);
                s.insert(words, window, cx);
            });
        }
    }

    fn say_words(&mut self, later: bool, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.typed_words(cx).trim().to_owned();
        let given = match &self.working.field {
            Some(field) => field.given.clone(),
            None => return,
        };
        if words.is_empty() && given.is_empty() {
            return;
        }
        let chosen = self.working.chosen;
        if self.working.new.is_none()
            && let Some(card) = chosen
        {
            let asks = self
                .session_layer
                .read(cx)
                .work(card)
                .is_some_and(|w| w.request().is_some());
            if asks && !self.answer_in_words(card, words.clone(), cx) {
                self.notice("It waits for your answer first.", cx);
                return;
            }
            if !asks {
                self.tell_session(card, words, given, later, cx);
            }
        } else {
            self.start_said(words, given, later, cx);
        }
        if let Some(field) = &mut self.working.field
            && self.working.unsent.is_none()
        {
            field.given.clear();
            field.input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.session_layer.update(cx, |l, _| l.follow_talk());
        cx.notify();
    }

    /// The cards that are chosen on the canvas, to go along.
    pub(super) fn chosen_things(&self, cx: &gpui::App) -> Vec<Given> {
        let chosen = &self.canvas.read(cx).selection;
        let cards = chosen.ids.iter().map(|id| CardId::from(*id));
        cards
            .filter_map(|card| self.thing(card))
            .take(MOST)
            .collect()
    }

    fn thing(&self, card: CardId) -> Option<Given> {
        let sign = crate::shell::field::card_sign(&self.card(card)?.kind);
        let board = self.board.borrow();
        let title = board.faces.get(&card).map(|f| f.title.clone())?;
        let title = match title.trim().is_empty() {
            true => "A note".into(),
            false => title,
        };
        Some(Given::Card { card, title, sign })
    }

    /// Something was put on a piece of work, or on its field.
    pub(in crate::shell) fn give_session(
        &mut self,
        to: CardId,
        things: Vec<Given>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_session(Some(to), window, cx);
        self.give(things, cx);
        if let Some(field) = &self.working.field {
            field.input.update(cx, |s, cx| s.focus(window, cx));
        }
    }

    pub(in crate::shell) fn give(&mut self, things: Vec<Given>, cx: &mut Context<Self>) {
        if let Some(field) = &mut self.working.field {
            for thing in things {
                if field.given.len() < MOST && !field.given.contains(&thing) {
                    field.given.push(thing);
                }
            }
        }
        cx.notify();
    }

    pub(in crate::shell) fn given_card(&self, card: CardId) -> Vec<Given> {
        self.thing(card).into_iter().collect()
    }

    /// What the island holds for the one that is chosen or begun.
    pub(in crate::shell) fn session_part(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.session_input(window, cx);
        if let Some(card) = self.working.returned.take()
            && self.working.chosen == Some(card)
        {
            self.set_words(window, cx);
        }
        // A start that failed is begun again with the same words.
        if self.working.again && self.working.new.is_some() {
            self.working.again = false;
            self.set_words(window, cx);
        }
        let hint = self.session_hint(cx);
        let look = cx.look();
        let field = self.working.field.as_ref()?;
        let input = field.input.clone();
        input.update(cx, |s, cx| s.set_placeholder(hint, window, cx));
        let typed = !input.read(cx).value().trim().is_empty() || !field.given.is_empty();
        let layer = self.session_layer.read(cx);
        let work = self.working.chosen.and_then(|card| layer.work(card));
        let new = self.working.new.as_ref();
        // The same words for every one: a name that is read aloud is fixed.
        let spoken = match new {
            Some(_) => "What the new agent should do",
            None => "Say something to this agent",
        };
        let (maker, state) = match (new, work) {
            (Some(new), _) => {
                let (maker, _) = known(&new.provider);
                (maker, RunState::Done)
            }
            (None, Some(work)) => (work.maker, RunState::Done),
            _ => return None,
        };
        let settings = work.map(|w| Settings {
            card: w.card,
            can: w.can.clone(),
            model: w.model.clone(),
            effort: w.effort.clone(),
            mode: w.mode.clone(),
            reads_little: self
                .working
                .live
                .get(&w.card)
                .is_some_and(|l| agent::reads_little(&l.provider)),
        });
        let works = work.is_some_and(Work::works);
        let stops = works || work.is_some_and(|w| w.request().is_some());
        let steers = work.is_some_and(|w| w.can.steer);
        let queued: Vec<_> = work.map(|w| w.queued.clone()).unwrap_or_default();
        let given = field.given.clone();
        let offers: Vec<_> = self
            .chosen_things(cx)
            .into_iter()
            .filter(|g| !given.contains(g))
            .collect();

        let chips = given.iter().enumerate().map(|(i, g)| {
            chip(i, g, &look)
                .child(
                    Button::icon(("given-off", i), Sign::Close, "Leave it out")
                        .size(ButtonSize::Small)
                        .on_press(self.on_shell(cx, move |s, _, cx| {
                            if let Some(field) = &mut s.working.field
                                && i < field.given.len()
                            {
                                field.given.remove(i);
                            }
                            cx.notify();
                        })),
                )
                .into_any_element()
        });
        let mut along: Vec<AnyElement> = chips.collect();
        if let [first, rest @ ..] = offers.as_slice() {
            let name = match rest.len() {
                0 => format!("Add “{}”", clip(&first.title())),
                n => format!("Add {} chosen things", n + 1),
            };
            let offers = offers.clone();
            along.push(
                Button::new("give-chosen", name)
                    .sign(Sign::Add)
                    .size(ButtonSize::Small)
                    .kind(ButtonKind::Bare)
                    .on_press(self.on_shell(cx, move |s, _, cx| s.give(offers.clone(), cx)))
                    .into_any_element(),
            );
        }
        let waits = queued.iter().enumerate().map(|(i, words)| {
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .h(size::control_s())
                .child(
                    div()
                        .flex_none()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(if i == 0 { "Then" } else { "" })
                        .w(space::s32()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .step(text::label())
                        .text_color(look.ink.secondary)
                        .child(words.clone()),
                )
        });
        let waits: Vec<_> = waits.collect();
        let side = size::control_m();
        let names = self.names_part(cx);
        let quiet = match (new, settings) {
            (Some(new), _) => self.folder_choice(new.clone(), cx).into_any_element(),
            (None, Some(settings)) => self.session_choices(settings, cx).into_any_element(),
            _ => div().into_any_element(),
        };
        let stop = self.on_shell(cx, |s, _, cx| {
            if let Some(card) = s.working.chosen {
                s.halt_session(card, cx);
            }
        });
        let send = self.on_shell(cx, |s, w, cx| s.say_words(false, w, cx));
        let beside = self.on_shell(cx, |s, w, cx| s.say_words(true, w, cx));
        let meets = new
            .filter(|n| n.place == agent::Place::Folder)
            .and_then(|new| self.meets_line(new, cx));
        let later = self.on_shell(cx, |s, w, cx| s.say_words(true, w, cx));
        let files = self.on_shell(cx, |s, _, cx| s.pick_files(cx));
        let words = div()
            .flex()
            .items_start()
            .gap(space::s8())
            .capture_key_down(cx.listener(Self::words_key))
            .child(Mark { maker, state, side })
            .child(div().flex_1().min_w_0().child(composer(&input, spoken)));
        let foot = div()
            .flex()
            .items_center()
            .gap(space::s4())
            .pl(side + space::s2())
            .child(
                Button::icon("session-give", Sign::Add, "Give it a file")
                    .size(ButtonSize::Small)
                    .on_press(files),
            )
            .child(quiet)
            .child(div().flex_1())
            .when(works && typed && steers, |el| {
                el.child(
                    Button::new("session-later", "When it is done")
                        .size(ButtonSize::Small)
                        .kind(ButtonKind::Bare)
                        .keys(if cfg!(target_os = "macos") {
                            "⌘↩"
                        } else {
                            "Ctrl ↩"
                        })
                        .on_press(later),
                )
            })
            .when(meets.is_some(), |el| {
                el.child(
                    Button::new("session-beside", "Start anyway")
                        .size(ButtonSize::Small)
                        .kind(ButtonKind::Bare)
                        .disabled(!typed)
                        .on_press(beside),
                )
            })
            .child(if meets.is_some() {
                Button::new("session-after", "Start after it")
                    .kind(if typed {
                        ButtonKind::Main
                    } else {
                        ButtonKind::Usual
                    })
                    .size(ButtonSize::Small)
                    .disabled(!typed)
                    .on_press(send)
            } else if stops && !typed {
                Button::icon("session-stop", Sign::Stop, "Stop")
                    .kind(ButtonKind::Usual)
                    .size(ButtonSize::Medium)
                    .on_press(stop)
            } else {
                Button::icon("session-send", Sign::Send, "Send")
                    .kind(if typed {
                        ButtonKind::Main
                    } else {
                        ButtonKind::Usual
                    })
                    .size(ButtonSize::Medium)
                    .busy(
                        self.working
                            .starting
                            .then_some(zephium_ui::parts::Turning::Going),
                    )
                    .on_press(send)
            });
        Some(
            div()
                .id("session-field")
                .w(wide)
                .flex()
                .flex_col()
                .gap(space::s8())
                .p(space::s8())
                .on_drop(
                    cx.listener(|s, carry: &zephium_ui::parts::sidebar::Carry, _, cx| {
                        if let zephium_ui::parts::sidebar::Carry::Row { id, .. } = *carry {
                            let given = s.given_card(id.into());
                            s.give(given, cx);
                        }
                        cx.stop_propagation();
                    }),
                )
                .on_drop(cx.listener(|s, paths: &gpui::ExternalPaths, _, cx| {
                    s.give(paths.paths().iter().cloned().map(Given::File).collect(), cx);
                    cx.stop_propagation();
                }))
                .when(!waits.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .items_start()
                            .pl(space::s4())
                            .child(div().flex_1().min_w_0().children(waits))
                            .child(
                                Button::new("session-take-back", "Take back")
                                    .size(ButtonSize::Small)
                                    .kind(ButtonKind::Bare)
                                    .on_press(self.on_shell(cx, |s, w, cx| s.take_back(w, cx))),
                            ),
                    )
                })
                .when(!along.is_empty(), |el| {
                    el.child(div().flex().flex_wrap().gap(space::s4()).children(along))
                })
                .children(names)
                .children(meets)
                .child(words)
                .child(foot)
                .into_any_element(),
        )
    }

    fn pick_files(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Give".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = this.update(cx, |s, cx| {
                    s.give(paths.into_iter().map(Given::File).collect(), cx);
                });
            }
        })
        .detach();
    }

    /// The last thing that waits comes back into the field.
    fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(outside), Some(card)) = (self.connected.outside.clone(), self.working.chosen)
        else {
            return;
        };
        let Some(live) = self.working.live.get(&card) else {
            return;
        };
        let key = live.key;
        cx.spawn_in(window, async move |this, cx| {
            let back = outside.take_back(key).await;
            let _ = this.update_in(cx, |s, w, cx| match back {
                Ok(true) => {
                    let mut words = None;
                    s.session_layer
                        .update(cx, |l, cx| l.change(card, |w| words = w.queued.pop(), cx));
                    let words = words.unwrap_or_default().to_string();
                    let typed = s.typed_words(cx);
                    let words = match typed.trim().is_empty() {
                        true => words,
                        false => format!("{words}\n{typed}"),
                    };
                    if let Some(field) = &s.working.field {
                        field.input.update(cx, |i, cx| {
                            i.set_value(words, w, cx);
                            i.focus(w, cx);
                        });
                    }
                    cx.notify();
                }
                _ => s.notice("It has begun with that already.", cx),
            });
        })
        .detach();
    }

    fn folder_choice(&self, new: New, cx: &mut Context<Self>) -> impl IntoElement {
        let name = new
            .folder
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|f| f.to_string_lossy().into_owned());
        let press = self.on_shell(cx, |s, _, cx| s.pick_folder(cx));
        let labels = [
            ("This folder", agent::Place::Folder),
            ("Own copy", agent::Place::OwnCopy),
        ];
        let options = labels
            .into_iter()
            .map(|(label, place)| {
                let item =
                    MenuItem::new(label, label).on_press(self.on_shell(cx, move |s, _, cx| {
                        if let Some(new) = &mut s.working.new {
                            new.place = place;
                            cx.notify();
                        }
                    }));
                if place == new.place {
                    item.ticked()
                } else {
                    item
                }
            })
            .collect();
        let notice = if agent::reads_little(&new.provider) {
            "In its own copy the agent can edit freely unless the folder needs extra protection."
        } else {
            "It starts by asking. This program can still reach files outside its copy."
        };
        let menu = Menu::new("session-place-menu", size::menu_wide())
            .group(options)
            .says(&[notice], cx);
        let label = if new.place == agent::Place::OwnCopy {
            "Own copy"
        } else {
            "This folder"
        };
        let place = Opens::new(
            "session-place",
            move |open, key| {
                MenuButton::new("session-place-button", label)
                    .size(ButtonSize::Small)
                    .kind(ButtonKind::Bare)
                    .open(open)
                    .on_press(move |w, cx| key(w, cx))
            },
            Body::Menu(menu),
        )
        .anchor(Anchor::BottomLeft);
        div().flex().items_center().child(place).child(
            Button::new(
                "session-folder",
                name.unwrap_or_else(|| "Choose a folder".into()),
            )
            .sign(Sign::Folder)
            .size(ButtonSize::Small)
            .kind(ButtonKind::Bare)
            .on_press(press),
        )
    }

    /// Model, effort and how much it may do, as quiet as they can be.
    fn session_choices(&self, work: Settings, cx: &mut Context<Self>) -> impl IntoElement {
        let card = work.card;
        let change = |id: String,
                      name: String,
                      on: bool,
                      to: agent::ConfigChange,
                      cx: &mut Context<Self>| {
            let to = std::rc::Rc::new(std::cell::RefCell::new(Some(to)));
            let item = MenuItem::new(SharedString::from(id), name).on_press(self.on_shell(
                cx,
                move |s, _, cx| {
                    if let Some(to) = to.borrow_mut().take() {
                        s.configure_session(card, to, cx);
                    }
                },
            ));
            if on {
                item.ticked()
            } else {
                item
            }
        };
        let models: Vec<_> = work
            .can
            .models
            .iter()
            .map(|m| {
                let to = agent::ConfigChange::Model(m.id.clone());
                let on = m.label == *work.model;
                change(format!("model-{}", m.id), m.label.clone(), on, to, cx)
            })
            .collect();
        let efforts: Vec<_> = work
            .can
            .efforts
            .iter()
            .map(|e| {
                let to = agent::ConfigChange::Effort(e.clone());
                let name = super::model::capital(e);
                let on = name == work.effort;
                change(format!("effort-{e}"), name.to_string(), on, to, cx)
            })
            .collect();
        let modes: Vec<_> = work
            .can
            .modes
            .iter()
            .map(|m| {
                let to = agent::ConfigChange::Mode(m.id.clone());
                let name = super::model::mode_name(&work.can, &m.id.0);
                let on = name == work.mode;
                change(format!("mode-{}", m.id.0), name.to_string(), on, to, cx)
            })
            .collect();
        let mind: Vec<&str> = [&work.model, &work.effort]
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.as_ref())
            .collect();
        let mind = SharedString::from(match mind.is_empty() {
            true => "Model".into(),
            false => mind.join(" · "),
        });
        let mode = match work.mode.is_empty() {
            true => "How it works".into(),
            false => work.mode.clone(),
        };
        let pick = |id: &'static str, value: SharedString, menu: Menu| {
            Opens::new(
                id,
                move |open, key| {
                    MenuButton::new(SharedString::from(format!("{id}-button")), value)
                        .size(ButtonSize::Small)
                        .kind(ButtonKind::Bare)
                        .open(open)
                        .on_press(move |w, cx| key(w, cx))
                },
                Body::Menu(menu),
            )
            .anchor(Anchor::BottomLeft)
        };
        let two = !models.is_empty() || !efforts.is_empty();
        div()
            .flex()
            .items_center()
            .when(two, |el| {
                let mut menu = Menu::new("session-mind-menu", size::menu_choices());
                if !models.is_empty() {
                    menu = menu.titled("Model", models);
                }
                if !efforts.is_empty() {
                    menu = menu.titled("Effort", efforts);
                }
                el.child(pick("session-mind", mind, menu))
            })
            .when(!modes.is_empty(), |el| {
                let named = |name: &str| {
                    let mut all = work.can.modes.iter();
                    all.any(|m| super::model::mode_name(&work.can, &m.id.0) == name)
                };
                let says = [
                    (named("Edit freely"), FREELY),
                    (named("Full access"), FULL),
                    (!work.reads_little, READS),
                ];
                let says: Vec<_> = says.iter().filter(|s| s.0).map(|s| s.1).collect();
                let mut menu = Menu::new("session-mode-menu", size::menu_wide() * 1.5).group(modes);
                if !says.is_empty() {
                    menu = menu.says(&says, cx);
                }
                let ways = pick("session-mode", mode, menu);
                #[cfg(all(debug_assertions, feature = "check-app"))]
                let ways = ways.asked(self.working.check_modes);
                el.child(ways)
            })
    }

    pub(super) fn copy_words(&self, words: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(words));
    }
}

impl Given {
    pub fn title(&self) -> SharedString {
        match self {
            Self::Card { title, .. } => title.clone(),
            Self::File(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
                .into(),
        }
    }
}

pub(super) fn clip(title: &str) -> String {
    match title.char_indices().nth(24) {
        Some((at, _)) => format!("{}…", title[..at].trim_end()),
        None => title.to_owned(),
    }
}

fn chip(i: usize, given: &Given, look: &zephium_ui::tokens::Look) -> gpui::Stateful<gpui::Div> {
    let sign = match given {
        Given::Card { sign, .. } => *sign,
        Given::File(_) => Sign::File,
    };
    div()
        .id(("given", i))
        .flex()
        .items_center()
        .gap(space::s6())
        .h(size::control_m())
        .pl(space::s8())
        .rounded(radius::row())
        .bg(look.fill.quiet)
        .child(
            Glyph::new(sign)
                .size(size::key_sign())
                .color(look.ink.tertiary),
        )
        .child(
            div()
                .step(text::label())
                .text_color(look.ink.primary)
                .child(clip(&given.title())),
        )
}
