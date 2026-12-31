//! Who answers, chosen in the field: the makers by their marks, their
//! models, and how hard the chosen one thinks.

use std::rc::Rc;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, IntoElement, KeyDownEvent,
    ScrollHandle, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_core::work::model::WorkModelProvider;
use zephium_host::settings::account::{self, Model, Reply, Request};
use zephium_host::settings::provider::{Edit, OWN};
use zephium_ui::maker::{Maker, MakerMark};
use zephium_ui::parts::field::models as kit;
use zephium_ui::parts::field::models::Shelf;
use zephium_ui::parts::field::piece::Choice as Side;
use zephium_ui::parts::{Button, ButtonKind};
use zephium_ui::tokens::size;

use crate::shell::places::settings::Group;
use crate::shell::Shell;

/// What is known of the models.
enum List {
    Unread,
    Reading(#[allow(dead_code)] gpui::Task<()>),
    Read(Vec<Model>),
    /// Nobody is signed in.
    Out,
    Failed(&'static str),
}

/// A line of the list.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    /// Zephium picks one for each question.
    Automatic,
    /// The person's own connection.
    Own,
    Model(usize),
}

pub(in crate::shell) struct Choice {
    pub open: bool,
    /// Opened from the agent's place, and shown there alone.
    pub beside: bool,
    list: List,
    /// What the person's own connection is called, when there is one.
    own: Option<String>,
    shelf: Shelf,
    at: usize,
    by_keys: bool,
    find: Entity<InputState>,
    scroll: ScrollHandle,
}

impl Choice {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Shell>,
        subs: &mut Vec<gpui::Subscription>,
    ) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(""));
        subs.push(cx.subscribe_in(&find, window, Shell::models_event));
        Self {
            open: false,
            beside: false,
            list: List::Unread,
            own: None,
            shelf: Shelf::Zephium,
            at: 0,
            by_keys: true,
            find,
            scroll: ScrollHandle::new(),
        }
    }

    #[cfg(test)]
    pub fn know(&mut self, list: Option<Vec<Model>>) {
        self.list = list.map_or(List::Out, List::Read);
    }

    #[cfg(test)]
    pub fn fail(&mut self, why: &'static str) {
        self.list = List::Failed(why);
    }

    fn models(&self) -> &[Model] {
        match &self.list {
            List::Read(models) => models,
            _ => &[],
        }
    }
}

pub(in crate::shell) fn maker(of: WorkModelProvider) -> Maker {
    use WorkModelProvider as W;
    match of {
        W::OpenAi => Maker::OpenAi,
        W::Anthropic => Maker::Anthropic,
        W::Google => Maker::Google,
        W::DeepSeek => Maker::DeepSeek,
        W::OpenRouter => Maker::OpenRouter,
        W::XAi => Maker::XAi,
        W::Mistral => Maker::Mistral,
        W::Groq => Maker::Groq,
        W::Cerebras => Maker::Cerebras,
        W::Compatible => Maker::Own,
        W::Cloud => Maker::Zephium,
    }
}

/// A level of thinking in words: its name, and what it means.
pub(in crate::shell) fn level(id: &str) -> (&'static str, &'static str) {
    match id {
        "low" => ("Low", "Answers fastest"),
        "medium" => ("Medium", "Quick and considered"),
        "high" => ("High", "Thinks it through"),
        "xhigh" => ("Extra high", "Thinks longer"),
        "max" => ("Max", "Thinks as long as it takes"),
        _ => ("Automatic", "As long as the question needs"),
    }
}

/// A model as a person says its name: the maker's mark stands beside it.
fn short(name: &str) -> &str {
    name.strip_prefix("Claude ").unwrap_or(name)
}

/// A plan as it is written on a badge.
fn plan(id: &str) -> String {
    let mut letters = id.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

impl Shell {
    fn preference(&self, what: P) -> String {
        match self.store.state.settings.value.value(what) {
            V::Text(word) => word,
            _ => String::new(),
        }
    }

    fn favourites(&self) -> Vec<String> {
        let kept = self.preference(P::Models);
        kept.lines().map(str::to_owned).collect()
    }

    /// The lines under the shelf, or those with the typed words.
    fn model_lines(&self, cx: &gpui::App) -> Vec<Line> {
        let choice = &self.field.models;
        let words = choice.find.read(cx).value().trim().to_lowercase();
        let kept = self.favourites();
        let all = choice.models().iter().enumerate();
        if !words.is_empty() {
            return all
                .filter(|(_, m)| {
                    let name = format!("{} {}", maker(m.maker).name(), m.name).to_lowercase();
                    words.split_whitespace().all(|word| name.contains(word))
                })
                .map(|(i, _)| Line::Model(i))
                .collect();
        }
        match choice.shelf {
            Shelf::Zephium => std::iter::once(Line::Automatic)
                .chain(
                    all.filter(|(_, m)| m.recommended)
                        .map(|(i, _)| Line::Model(i)),
                )
                .collect(),
            Shelf::Kept => all
                .filter(|(_, m)| kept.contains(&m.id))
                .map(|(i, _)| Line::Model(i))
                .collect(),
            Shelf::Of(Maker::Own) => vec![Line::Own],
            Shelf::Of(of) => all
                .filter(|(_, m)| maker(m.maker) == of)
                .map(|(i, _)| Line::Model(i))
                .collect(),
        }
    }

    fn shelves(&self) -> Vec<Shelf> {
        let mut shelves = vec![Shelf::Zephium];
        if !self.favourites().is_empty() || self.field.models.shelf == Shelf::Kept {
            shelves.push(Shelf::Kept);
        }
        for model in self.field.models.models() {
            let of = Shelf::Of(maker(model.maker));
            if !shelves.contains(&of) {
                shelves.push(of);
            }
        }
        if self.field.models.own.is_some() || self.preference(P::AnswerModel) == OWN {
            shelves.push(Shelf::Of(Maker::Own));
        }
        shelves
    }

    /// The chosen model, when it is one of Zephium's and is known.
    fn chosen_model(&self) -> Option<&Model> {
        let id = self.preference(P::AnswerModel);
        self.field.models.models().iter().find(|m| m.id == id)
    }

    /// What the field says about who answers.
    pub(in crate::shell) fn model_choice(
        &self,
        beside: bool,
        small: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = self.preference(P::AnswerModel);
        let (mark, name, thinking) = if id == OWN {
            (Maker::Own, "Your own".to_owned(), None)
        } else if let Some(model) = self.chosen_model() {
            let thinks = !model.levels.is_empty();
            let depth = self.preference(P::Thinking);
            let depth = (thinks && depth != "auto").then(|| level(&depth).0.into());
            (maker(model.maker), short(&model.name).to_owned(), depth)
        } else if id.is_empty() {
            (Maker::Zephium, "Automatic".to_owned(), None)
        } else {
            // Known by its id until the list has been read.
            let name = id.rsplit('/').next().unwrap_or(&id);
            (Maker::Zephium, plan(name), None)
        };
        let open = self.field.models.open && self.field.models.beside == beside;
        Side::new("choose-model", "Who answers", name)
            .lead(MakerMark::new(mark).size(size::icon_s()))
            .detail(thinking)
            .short(small)
            .open(open)
            .on_open(self.on_shell(cx, move |this, window, cx| {
                if this.field.models.open && this.field.models.beside == beside {
                    this.close_models(window, cx)
                } else {
                    this.open_models(beside, window, cx)
                }
            }))
            .into_any_element()
    }

    pub(in crate::shell) fn open_models(
        &mut self,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One menu, at the button pressed: the field over the canvas goes.
        if beside {
            self.field.close(window, cx);
        }
        self.read_models(cx);
        let shelf = match self.chosen_model() {
            Some(model) if model.recommended => Shelf::Zephium,
            Some(model) => Shelf::Of(maker(model.maker)),
            None if self.preference(P::AnswerModel) == OWN => Shelf::Of(Maker::Own),
            None => Shelf::Zephium,
        };
        let choice = &mut self.field.models;
        choice.open = true;
        choice.beside = beside;
        choice.shelf = shelf;
        choice.by_keys = false;
        choice.find.update(cx, |find, cx| {
            find.set_value("", window, cx);
            find.focus(window, cx);
        });
        self.field.models.at = self.chosen_line(cx);
        cx.notify();
    }

    /// With no models there is nothing to find, so the keys go back to the
    /// words the menu was opened from.
    pub(super) fn keep_keys(&self, window: &mut Window, cx: &mut Context<Self>) {
        let choice = &self.field.models;
        if choice.open
            && choice.find.read(cx).focus_handle(cx).is_focused(window)
            && self.without_models(cx).is_some()
        {
            if choice.beside {
                self.speak_here(window, cx);
            } else {
                self.field
                    .input
                    .update(cx, |input, cx| input.focus(window, cx));
            }
        }
    }

    fn chosen_line(&self, cx: &gpui::App) -> usize {
        let lines = self.model_lines(cx);
        lines
            .iter()
            .position(|line| self.is_chosen(*line))
            .unwrap_or(0)
    }

    fn is_chosen(&self, line: Line) -> bool {
        let id = self.preference(P::AnswerModel);
        match line {
            Line::Automatic => id.is_empty(),
            Line::Own => id == OWN,
            Line::Model(i) => self
                .field
                .models
                .models()
                .get(i)
                .is_some_and(|m| m.id == id),
        }
    }

    pub(in crate::shell) fn close_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.models.open = false;
        if !self.field.models.beside {
            self.field.focus(window, cx);
        } else if self.aside_out() && self.places.open.is_none() {
            self.speak_here(window, cx);
        }
        cx.notify();
    }

    /// Learns which models there are, once.
    pub(in crate::shell) fn read_models(&mut self, cx: &mut Context<Self>) {
        if self.store.link.private
            || !matches!(
                self.field.models.list,
                List::Unread | List::Failed(_) | List::Out
            )
        {
            return;
        }
        let (read, own) = (
            self.store.link.account(Request::Models),
            self.store.link.provider(Edit::Read),
        );
        let task = cx.spawn(async move |this, cx| {
            let own = tokio::spawn(own).await.ok().and_then(Result::ok).flatten();
            let reply = tokio::spawn(read)
                .await
                .unwrap_or(Err("Couldn’t read the models."));
            let _ = this.update(cx, |this, cx| {
                this.field.models.own = own;
                this.field.models.list = match reply {
                    Ok(Reply::Models(models)) => List::Read(models),
                    Ok(Reply::Out) => List::Out,
                    Ok(_) => List::Failed("The models didn’t come. Try again."),
                    Err(why) => List::Failed(why),
                };
                if this.field.models.open {
                    this.field.models.at = this.chosen_line(cx);
                }
                gpui::App::notify(cx, this.window_layer.entity_id());
            });
        });
        // The answer may have come at once.
        self.field.models.list = List::Reading(task);
    }

    fn models_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.field.models.at = 0;
                self.field.models.by_keys = true;
                self.field.models.scroll.scroll_to_item(0);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.pick_model(self.field.models.at, window, cx),
            InputEvent::Blur => self.left_field(window, cx),
            InputEvent::Focus => (),
        }
    }

    fn pick_model(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.model_lines(cx).get(at).copied() else {
            return;
        };
        let id = match line {
            Line::Automatic => String::new(),
            Line::Own => OWN.to_owned(),
            Line::Model(i) => {
                let Some(model) = self.field.models.models().get(i) else {
                    return;
                };
                if model.plan.is_some() {
                    self.field.models.open = false;
                    self.field.close(window, cx);
                    return self.show_settings(Group::Account, cx);
                }
                model.id.clone()
            }
        };
        self.set(P::AnswerModel, V::Text(id), cx);
        self.close_models(window, cx);
    }

    fn keep_model(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(Line::Model(i)) = self.model_lines(cx).get(at).copied() else {
            return;
        };
        let Some(id) = self.field.models.models().get(i).map(|m| m.id.clone()) else {
            return;
        };
        let mut kept = self.favourites();
        match kept.iter().position(|k| *k == id) {
            Some(there) => {
                kept.remove(there);
            }
            None => kept.push(id),
        }
        self.set(P::Models, V::Text(kept.join("\n")), cx);
        cx.notify();
    }

    fn turn_shelf(&mut self, shelf: Shelf, window: &mut Window, cx: &mut Context<Self>) {
        let choice = &mut self.field.models;
        choice.shelf = shelf;
        choice.scroll.scroll_to_item(0);
        choice.by_keys = false;
        choice.find.update(cx, |find, cx| {
            find.set_value("", window, cx);
            find.focus(window, cx);
        });
        self.field.models.at = self.chosen_line(cx);
        cx.notify();
    }

    /// The steps of thinking the chosen model has: first its own pace.
    fn thinking_steps(&self) -> Vec<&'static str> {
        let levels = self.chosen_model().map_or(&[][..], |m| &m.levels);
        let mut steps = Vec::new();
        if !levels.is_empty() {
            steps.push("auto");
            steps.extend(levels.iter().map(|l| account::level(*l)));
        }
        steps
    }

    fn think(&mut self, step: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.thinking_steps().get(step) {
            self.set(P::Thinking, V::Text((*id).into()), cx);
            cx.notify();
        }
    }

    pub(in crate::shell) fn models_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let many = self.model_lines(cx).len();
        let empty = self.field.models.find.read(cx).value().is_empty();
        match e.keystroke.key.as_str() {
            "escape" => self.close_models(window, cx),
            "down" | "up" if many > 0 => {
                let step = if e.keystroke.key == "down" {
                    1
                } else {
                    many - 1
                };
                let choice = &mut self.field.models;
                choice.at = (choice.at + step) % many;
                choice.by_keys = true;
                choice.scroll.scroll_to_item(choice.at);
                cx.notify();
            }
            "tab" => {
                let shelves = self.shelves();
                let now = shelves
                    .iter()
                    .position(|s| *s == self.field.models.shelf)
                    .unwrap_or(0);
                let step = if e.keystroke.modifiers.shift {
                    shelves.len() - 1
                } else {
                    1
                };
                self.turn_shelf(shelves[(now + step) % shelves.len()], window, cx);
                self.field.models.by_keys = true;
            }
            "left" | "right" if empty => {
                let steps = self.thinking_steps();
                let id = self.preference(P::Thinking);
                let now = steps.iter().position(|s| *s == id).unwrap_or(0);
                if e.keystroke.key == "right" {
                    self.think((now + 1).min(steps.len().max(1) - 1), cx);
                } else {
                    self.think(now.saturating_sub(1), cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }

    /// The choice itself, in place of what the words lead to.
    pub(in crate::shell) fn models_card(&self, cx: &Context<Self>) -> AnyElement {
        let choice = &self.field.models;
        let kept = self.favourites();
        let models = self
            .model_lines(cx)
            .into_iter()
            .map(|line| {
                let chosen = self.is_chosen(line);
                match line {
                    Line::Automatic => kit::Model {
                        maker: Maker::Zephium,
                        name: "Automatic".into(),
                        about: Some("The right one for each question".into()),
                        plan: None,
                        kept: false,
                        chosen,
                    },
                    Line::Own => kit::Model {
                        maker: Maker::Own,
                        name: "Your own".into(),
                        about: choice.own.clone().map(Into::into),
                        plan: None,
                        kept: false,
                        chosen,
                    },
                    Line::Model(i) => {
                        let model = &choice.models()[i];
                        kit::Model {
                            maker: maker(model.maker),
                            name: short(&model.name).to_owned().into(),
                            about: model.about.clone().map(Into::into),
                            plan: model.plan.as_deref().map(|p| plan(p).into()),
                            kept: kept.contains(&model.id),
                            chosen,
                        }
                    }
                }
            })
            .collect();
        let id = self.preference(P::Thinking);
        let steps = self.thinking_steps();
        let at = steps.iter().position(|s| *s == id).unwrap_or(0);
        let (name, about) = level(steps.get(at).unwrap_or(&"auto"));
        let shell = cx.weak_entity();
        let changed =
            |act: fn(&mut Self, usize, &mut Window, &mut Context<Self>)| -> kit::Pressed<usize> {
                let shell = shell.clone();
                Rc::new(move |at, window, cx| {
                    let _ = shell.update(cx, |this, cx| act(this, at, window, cx));
                })
            };
        let on_shelf = shell.clone();
        kit::Models {
            shelves: self.shelves(),
            shelf: choice.shelf,
            find: choice.find.clone(),
            finding: !choice.find.read(cx).value().is_empty(),
            models,
            at: choice.at,
            by_keys: choice.by_keys,
            scroll: choice.scroll.clone(),
            thinking: Some(kit::Thinking {
                steps: steps.len(),
                at,
                name: name.into(),
                about: about.into(),
            }),
            without: self.without_models(cx),
            presses: kit::Presses {
                shelf: Rc::new(move |shelf, window, cx| {
                    let _ = on_shelf.update(cx, |this, cx| this.turn_shelf(shelf, window, cx));
                }),
                pick: changed(Self::pick_model),
                keep: changed(|this, at, _, cx| this.keep_model(at, cx)),
                over: changed(|this, at, _, cx| {
                    this.field.models.at = at;
                    this.field.models.by_keys = false;
                    cx.notify();
                }),
                think: changed(|this, at, _, cx| this.think(at, cx)),
                settings: Rc::new(self.on_shell(cx, |this, window, cx| {
                    this.field.models.open = false;
                    this.field.close(window, cx);
                    this.show_settings(Group::Agent, cx);
                })),
            },
        }
        .into_any_element()
    }

    /// Why there are no models yet, and what to do about it.
    pub(in crate::shell) fn without_models(&self, cx: &Context<Self>) -> Option<kit::Without> {
        let own = self.field.models.own.is_some();
        let connect = Button::new("own-models", "Use your own key").on_press(self.on_shell(
            cx,
            |this, window, cx| {
                this.field.models.open = false;
                this.field.close(window, cx);
                this.show_settings(Group::Connections, cx);
            },
        ));
        match &self.field.models.list {
            List::Out if !own => Some(kit::Without {
                title: "Sign in to choose who answers".into(),
                about: "Every model is part of your Zephium account. Or use a key of your own."
                    .into(),
                actions: vec![
                    connect,
                    Button::new("models-sign-in", "Sign in")
                        .kind(ButtonKind::Main)
                        .on_press(self.on_shell(cx, |this, window, cx| {
                            this.field.models.open = false;
                            let beside = this.field.models.beside;
                            this.sign_in(window, cx, move |this, window, cx| {
                                this.field.models.list = List::Unread;
                                if !beside {
                                    this.field.agent = Some(true);
                                    this.new_field(window, cx);
                                }
                                this.open_models(beside, window, cx);
                            });
                        })),
                ],
            }),
            List::Failed(why) if !own => Some(kit::Without {
                title: "The models couldn’t be read".into(),
                about: (*why).into(),
                actions: vec![
                    connect,
                    Button::new("models-again", "Try again").on_press(self.on_shell(
                        cx,
                        |this, _, cx| {
                            this.read_models(cx);
                            cx.notify();
                        },
                    )),
                ],
            }),
            List::Unread | List::Reading(_) => Some(kit::Without {
                title: "Reading the models".into(),
                about: "This takes a moment the first time.".into(),
                actions: Vec::new(),
            }),
            _ => None,
        }
    }

    /// The keyboard left a part of the field. It closes unless another part
    /// of it has the keyboard now, which is known once that has been drawn.
    pub(in crate::shell) fn left_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        cx.on_next_frame(window, |_, window, cx| {
            cx.on_next_frame(window, |this, window, cx| {
                if this.field.open && !this.field.within.contains_focused(window, cx) {
                    this.field.close(window, cx);
                    cx.notify();
                }
            });
        });
    }

    /// The choice has the keyboard.
    pub(in crate::shell) fn choosing(&self, window: &Window, cx: &gpui::App) -> bool {
        self.field.models.open
            && self
                .field
                .models
                .find
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
    }
}
