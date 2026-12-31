//! The one place to speak to an agent of the workspace: in the island for the
//! one that is chosen, whether it is far, near or open in full.

use gpui::{Anchor, AppContext as _, ClipboardItem, Focusable as _, Pixels};
use gpui_component::input::{InputEvent, TextareaState};
use zephium_host::cards::outside::protocol as agent;
use zephium_ui::parts::composer::{Along, Composer};
use zephium_ui::parts::{
    inline::composer, Body, Button, ButtonKind, ButtonSize, Lead, Menu, MenuItem, Opens, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text};

use super::mind::Settings;
use super::model::known;
use super::*;

pub(in crate::shell) struct Field {
    pub input: Entity<TextareaState>,
    pub given: Vec<Given>,
    _typed: gpui::Subscription,
}

/// More things than this go along with nothing.
const MOST: usize = 12;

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

    pub(super) fn typed_words(&self, cx: &gpui::App) -> String {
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
                let end = words.len();
                s.set_placeholder(zephium_ui::parts::inline::hint(says), window, cx);
                s.set_value(words, window, cx);
                s.set_selected_range(end..end, cx);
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
        work.map(Work::hint).unwrap_or_default()
    }

    /// Chooses the one that is spoken to, or none.
    pub(in crate::shell) fn choose_session(
        &mut self,
        card: Option<CardId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One that is over in its own window hears nothing more.
        let hears = card.filter(|c| !self.visit_over(*c));
        let same = self.session_layer.read(cx).chosen == card;
        if self.working.chosen == hears && same && self.working.new.is_none() {
            return;
        }
        self.stop_pointing(window, cx);
        self.keep_draft(cx);
        self.working.new = None;
        self.working.chosen = hears;
        self.session_layer.update(cx, |l, cx| {
            l.choose(card, cx);
            l.anew = l.anew.filter(|(of, _)| Some(*of) == card);
            if let Some(card) = card {
                l.change(card, |w| w.seen = true, cx);
            }
        });
        if hears.is_some() {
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
        if self.stop_pointing(window, cx) {
            return true;
        }
        if self.session_layer.read(cx).anew.is_some() {
            self.leave_anew(window, cx);
            return true;
        }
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
        if self.session_layer.read(cx).chosen.is_some() {
            self.choose_session(None, window, cx);
            return true;
        }
        false
    }

    /// Whether there is something of one for Escape to leave.
    pub(in crate::shell) fn session_open(&self, window: &Window, cx: &gpui::App) -> bool {
        self.working.new.is_some()
            || self.session_layer.read(cx).chosen.is_some()
            || self.session_layer.read(cx).whole.is_some()
            || self.session_typing(window, cx)
    }

    pub(in crate::shell) fn session_typing(&self, window: &Window, cx: &gpui::App) -> bool {
        let field = self.working.field.as_ref();
        field.is_some_and(|f| f.input.focus_handle(cx).contains_focused(window, cx))
    }

    /// A number pressed on the canvas answers what the chosen one asks.
    pub(in crate::shell) fn session_answers(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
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
        self.answer_session(card, at, window, cx);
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
            self.answer_session(card, at, window, cx);
        }
    }

    pub(in crate::shell) fn set_field(
        &mut self,
        words: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let end = words.len();
        self.set_field_at(words, end, window, cx);
    }

    /// The same with the cursor behind the first `at` bytes.
    pub(super) fn set_field_at(
        &mut self,
        words: String,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = &self.working.field {
            field.input.update(cx, |s, cx| {
                s.set_value(words, window, cx);
                s.set_selected_range(at..at, cx);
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
            // More of a name follows right behind it.
            let after = if at == "@" { "" } else { " " };
            let words = format!("{apart}{at}{after}");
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
        let spot = |g: &Given| matches!(g, Given::Spot { .. });
        if words.is_empty() && given.iter().all(spot) {
            return;
        }
        self.stop_pointing(window, cx);
        let words = super::point::about(&words, &given);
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
        if std::mem::take(&mut self.working.sent) {
            self.set_words(window, cx);
        }
        let hint = self.session_hint(cx);
        let look = cx.look();
        let field = self.working.field.as_ref()?;
        let input = field.input.clone();
        input.update(cx, |s, cx| {
            s.set_placeholder(zephium_ui::parts::inline::hint(hint), window, cx)
        });
        let typed = !input.read(cx).value().trim().is_empty() || !field.given.is_empty();
        let layer = self.session_layer.read(cx);
        let work = self.working.chosen.and_then(|card| layer.work(card));
        let new = self.working.new.as_ref();
        // The same words for every one: a name that is read aloud is fixed.
        let spoken = match new {
            Some(_) => "What the new agent should do",
            None => "Say something to this agent",
        };
        if new.is_none() && work.is_none() {
            return None;
        }
        let settings = work.map(|w| Settings {
            card: Some(w.card),
            provider: self.working.live.get(&w.card).map(|l| l.provider.clone()),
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
        let whole = layer.whole.is_some();
        let stops = works || work.is_some_and(|w| w.request().is_some());
        let steers = work.is_some_and(|w| w.can.steer);
        let queued: Vec<_> = work.map(|w| w.queued.clone()).unwrap_or_default();
        let given = field.given.clone();
        // What it began with it has already.
        let has = self.given_lines();
        let has = |g: &Given| match (g, self.working.chosen) {
            (Given::Card { card, .. }, Some(to)) => has.contains(&(*card, to)),
            _ => false,
        };
        let offers: Vec<_> = self
            .chosen_things(cx)
            .into_iter()
            .filter(|g| !given.contains(g) && !has(g))
            .collect();

        let chips = given.iter().enumerate().map(|(i, g)| {
            let sign = match g {
                Given::Card { sign, .. } => *sign,
                Given::File(_) => Sign::File,
                Given::Spot { .. } => Sign::Pointer,
            };
            Along::new(("given", i), Lead::Sign(sign), &g.title())
                .on_leave(self.on_shell(cx, move |s, _, cx| {
                    if let Some(field) = &mut s.working.field
                        && i < field.given.len()
                    {
                        field.given.remove(i);
                    }
                    cx.notify();
                }))
                .into_any_element()
        });
        let along: Vec<AnyElement> = chips.collect();
        // The page says how, while it is pointed at.
        let pointing = self.working.pointing.is_some();
        let points = self.points_at(cx).map(|page| {
            Button::icon(
                "session-point",
                Sign::Pointer,
                "Point at something on its page",
            )
            .on(pointing)
            .on_press(self.on_shell(cx, move |s, w, cx| {
                if !s.stop_pointing(w, cx) {
                    s.pick_spot(page, w, cx)
                }
            }))
            .into_any_element()
        });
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
        let names = self.names_part(cx);
        let stop = self.on_shell(cx, |s, _, cx| {
            if let Some(card) = s.working.chosen {
                s.halt_session(card, cx);
            }
        });
        let send = self.on_shell(cx, |s, w, cx| s.say_words(false, w, cx));
        let beside = self.on_shell(cx, |s, w, cx| s.say_words(true, w, cx));
        let meets = new
            .filter(|n| n.place == Some(agent::Place::Folder))
            .and_then(|new| self.meets_line(new, cx));
        let later = self.on_shell(cx, |s, w, cx| s.say_words(true, w, cx));
        let words = div()
            .capture_key_down(cx.listener(Self::words_key))
            .child(composer(&input, spoken));
        let give = self.gives(offers, cx);
        let small = |id: &'static str, name: &'static str| {
            Button::new(id, name)
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
        };
        let kind = match typed {
            true => ButtonKind::Main,
            false => ButtonKind::Usual,
        };
        let mut ends: Vec<AnyElement> = vec![];
        if works && typed && steers {
            let keys = match cfg!(target_os = "macos") {
                true => "⌘↩",
                false => "Ctrl ↩",
            };
            ends.push(
                small("session-later", "When it is done")
                    .keys(keys)
                    .on_press(later)
                    .into_any_element(),
            );
        }
        if meets.is_some() {
            ends.push(
                small("session-beside", "Start anyway")
                    .disabled(!typed)
                    .on_press(beside)
                    .into_any_element(),
            );
            ends.push(
                small("session-after", "Start after it")
                    .kind(kind)
                    .disabled(!typed)
                    .on_press(send)
                    .into_any_element(),
            );
        } else if stops && !typed {
            ends.push(
                Button::icon("session-stop", Sign::Stop, "Stop")
                    .kind(ButtonKind::Usual)
                    .on_press(stop)
                    .into_any_element(),
            );
        } else {
            let starts = self.working.starting;
            ends.push(
                Button::icon("session-send", Sign::Send, "Send")
                    .kind(kind)
                    .busy(starts.then_some(zephium_ui::parts::Turning::Going))
                    .on_press(send)
                    .into_any_element(),
            );
        }
        let mut before = vec![];
        if !waits.is_empty() {
            let back = small("session-take-back", "Take back")
                .on_press(self.on_shell(cx, |s, w, cx| s.take_back(w, cx)));
            before.push(
                div()
                    .flex()
                    .items_start()
                    .pl(space::s4())
                    .child(div().flex_1().min_w_0().children(waits))
                    .child(back)
                    .into_any_element(),
            );
        }
        let chosen = self.working.chosen.filter(|_| self.working.new.is_none());
        let anew = self.session_layer.read(cx).anew;
        if anew.is_some_and(|(of, _)| Some(of) == chosen) {
            let leave = small("session-anew-leave", "Leave it")
                .on_press(self.on_shell(cx, |s, w, cx| s.leave_anew(w, cx)));
            before.push(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .pl(space::s12())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .step(text::small())
                            .text_color(look.ink.secondary)
                            .child("Back to before these words. Files stay as they are."),
                    )
                    .child(leave)
                    .into_any_element(),
            );
        }
        let names = names.map(IntoElement::into_any_element).into_iter();
        let meets = meets.map(IntoElement::into_any_element);
        let whole_typing = whole && self.session_typing(window, cx);
        let settings = match new.cloned() {
            Some(new) => Some((self.before_it_begins(&new), self.place_choice(new, cx))),
            None => settings.map(|settings| (settings, None)),
        };
        let room = chosen.and_then(|card| self.session_room(card, cx));
        ends.splice(0..0, room);
        let mut tools = vec![give];
        tools.extend(points);
        if let Some((settings, place)) = settings {
            tools.extend(self.session_minds(&settings, cx));
            tools.extend(place);
        }
        let focus = input.clone();
        let field = Composer {
            id: "session-words".into(),
            waits: before,
            along,
            names: names.chain(meets).collect(),
            words: words.into_any_element(),
            tools,
            ends,
            writes: whole_typing,
            bare: !whole,
            focus: Some(std::rc::Rc::new(move |window, cx| {
                focus.update(cx, |input, cx| input.focus(window, cx))
            })),
        };
        Some(
            div()
                .id("session-field")
                .w(wide)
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
                .child(field)
                .into_any_element(),
        )
    }

    /// What can go along with the words: what is chosen on the canvas, and
    /// files of this computer.
    fn gives(&self, offers: Vec<Given>, cx: &mut Context<Self>) -> AnyElement {
        let mut menu = Menu::new("session-give-menu", size::menu_wide());
        if let [first, rest @ ..] = offers.as_slice() {
            let name = match rest.len() {
                0 => clip(&first.title()),
                n => format!("{} chosen things", n + 1),
            };
            let item = MenuItem::new("give-chosen", name)
                .on_press(self.on_shell(cx, move |s, _, cx| s.give(offers.clone(), cx)));
            menu = menu.titled("Chosen on the canvas", vec![item]);
        }
        let files = MenuItem::new("give-file", "Files…")
            .on_press(self.on_shell(cx, |s, _, cx| s.pick_files(cx)));
        let name = MenuItem::new("give-name", "A file of its folder")
            .end("@")
            .on_press(self.on_shell(cx, |s, w, cx| s.point_words("@", w, cx)));
        Opens::new(
            "session-give",
            |open, key| {
                Button::icon("session-give-button", Sign::Add, "Give it something")
                    .on(open)
                    .on_press(move |w, cx| key(w, cx))
            },
            Body::Menu(menu.group(vec![name, files])),
        )
        .anchor(Anchor::BottomLeft)
        .into_any_element()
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

    /// Whether what lies in its folder is kept apart from what it does.
    fn place_choice(&self, new: New, cx: &mut Context<Self>) -> Option<AnyElement> {
        new.folder.as_ref().filter(|_| !new.fresh)?;
        let ways = [
            ("In a copy of its own", None),
            ("In the folder itself", Some(agent::Place::Folder)),
        ];
        let label = ways.iter().find(|(_, place)| *place == new.place);
        let label = label.map_or("In its own copy", |(label, _)| label);
        let ways = ways.into_iter().map(|(label, place)| {
            let item = MenuItem::new(label, label)
                .on_press(self.on_shell(cx, move |s, _, cx| s.works_at(place, cx)));
            match place == new.place {
                true => item.ticked(),
                false => item,
            }
        });
        let mut menu = Menu::new("session-place-menu", size::menu_wide()).group(ways.collect());
        if !agent::reads_little(&new.provider) {
            menu = menu.says(
                &["This program can still reach files outside of its copy."],
                cx,
            );
        }
        let opens = Opens::new(
            "session-place",
            move |open, key| {
                zephium_ui::parts::adding::Field::new(
                    "session-place-button",
                    Sign::Folder,
                    "Where it works",
                    label,
                )
                .plain()
                .on(open)
                .on_press(move |w, cx| key(w, cx))
            },
            Body::Menu(menu),
        );
        Some(opens.anchor(Anchor::BottomLeft).into_any_element())
    }

    pub(super) fn copy_words(&self, words: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(words));
    }
}

impl Given {
    pub fn title(&self) -> SharedString {
        match self {
            Self::Card { title, .. } => title.clone(),
            Self::Spot { label, .. } => label.clone(),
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
