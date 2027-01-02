//! Who answers, and how thorough: Zephium's own choice, its models, a key of
//! the person's own, and the programs on this computer that work by
//! themselves.

use std::rc::Rc;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, IntoElement, KeyDownEvent,
    Pixels, ScrollHandle, SharedString, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_core::work::model::{WorkModelProvider, WorkModelReasoning};
use zephium_host::cards::outside::protocol::Provider;
use zephium_host::settings::account::{self, Model, Reply, Request};
use zephium_host::settings::provider::{Edit, OWN};
use zephium_host::settings::services::{self, Offer};
use zephium_ui::maker::{Maker, MakerMark};
use zephium_ui::parts::adding::Field;
use zephium_ui::parts::field::piece::Choice as Side;
use zephium_ui::parts::minds::{self as kit, Minds};
use zephium_ui::parts::{Button, ButtonKind, Changed, Depth};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use crate::shell::places::settings::services::Asked;
use crate::shell::places::settings::Group;
use crate::shell::sessions::{known, spoken, Handed};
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

/// Somebody in the list.
#[derive(Clone, PartialEq)]
enum Line {
    /// Zephium picks one for each question.
    Automatic,
    /// The person's own connection.
    Own,
    /// There is none yet, and this leads to where it is made.
    Connect,
    Model(usize),
    /// The rest of them, so many.
    More(usize),
    /// One that answers with a key of theirs, by how it is kept.
    Theirs(Offer),
    /// The other models of that service.
    Others(WorkModelProvider),
    /// A program of theirs that works in a section of its own.
    Coder(Provider),
}

pub(in crate::shell) struct Choice {
    pub open: bool,
    /// Opened from the agent's place, and shown there alone.
    pub beside: bool,
    list: List,
    /// What the person's own connection is called, when there is one.
    own: Option<String>,
    /// All of Zephium's models are listed, and not only those that matter.
    all: bool,
    /// The services all of whose models are listed.
    others: Vec<WorkModelProvider>,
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
            all: false,
            others: vec![],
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

/// How thorough, in words: its name, and what it means.
pub(in crate::shell) fn level(id: &str) -> (&'static str, &'static str) {
    match id {
        "none" | "minimal" => ("At once", "Hardly thinks before it answers"),
        "low" => ("Quick", "Answers right away"),
        "medium" => ("Medium", "Quick and considered"),
        "high" => ("Thorough", "Thinks it through first"),
        "xhigh" => ("Very thorough", "Takes its time"),
        "max" => ("As thorough as it can", "However long that takes"),
        _ => ("Balanced", "As long as the question needs"),
    }
}

/// How thorough one with these levels can be told to be, the quickest first.
/// Without any it is chosen for each question.
pub(in crate::shell) fn steps(levels: Option<&[WorkModelReasoning]>) -> Vec<&'static str> {
    let Some(levels) = levels else {
        return vec!["low", "auto", "high"];
    };
    let levels = levels.iter().map(|l| match account::level(*l) {
        OWN_PACE => "auto",
        level => level,
    });
    levels.collect()
}

/// So many models are listed before one asks for all of them, of Zephium's
/// and of each service.
const FIRST: usize = 4;
const THEIRS: usize = 3;

/// Where one that sets its own pace stands among the levels.
const OWN_PACE: &str = "medium";

/// A model as a person says its name: the maker's mark stands beside it.
fn short(name: &str) -> &str {
    name.strip_prefix("Claude ").unwrap_or(name)
}

/// The same for one with a key of one's own, whose service may say only what
/// programs call it.
fn said(name: &str) -> String {
    match name.contains(' ') || name.chars().any(char::is_uppercase) {
        true => short(name).to_owned(),
        false => spoken(name),
    }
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
            V::Text(word) if what == P::AnswerModel => services::answering(word),
            V::Text(word) => word,
            _ => String::new(),
        }
    }

    fn favourites(&self) -> Vec<String> {
        let kept = self.preference(P::Models);
        kept.lines().map(str::to_owned).collect()
    }

    /// Everybody who could answer, by where they come from, or those with the
    /// typed words.
    fn model_groups(&self, cx: &gpui::App) -> Vec<(SharedString, Vec<Line>)> {
        let choice = &self.field.models;
        let words = choice.find.read(cx).value().trim().to_lowercase();
        self.groups_with(&words, choice.all, &choice.others)
    }

    /// What a model is good for is the same whoever is paid for it.
    fn good_for(&self, name: &str) -> Option<String> {
        let name = said(name);
        let ours = self.field.models.models().iter();
        let same = ours.filter(|model| short(&model.name) == name);
        same.flat_map(|model| model.about.clone()).next()
    }

    fn groups_with(
        &self,
        words: &str,
        whole: bool,
        others: &[WorkModelProvider],
    ) -> Vec<(SharedString, Vec<Line>)> {
        let choice = &self.field.models;
        let has = |name: String| {
            let name = name.to_lowercase();
            words.split_whitespace().all(|word| name.contains(word))
        };
        let models = choice.models();
        let named = |i: &usize| {
            let model = &models[*i];
            has(format!("{} {}", maker(model.maker).name(), model.name))
        };
        let mut all: Vec<_> = (0..models.len()).filter(named).collect();
        // Those they keep, then those that are recommended.
        let kept = self.favourites();
        all.sort_by_key(|i| {
            let model = &models[*i];
            (!kept.contains(&model.id), !model.recommended)
        });
        let mut ours = vec![];
        if has("Automatic".into()) {
            ours.push(Line::Automatic);
        }
        let shown = match whole || !words.is_empty() || all.len() <= FIRST + 1 {
            true => all.len(),
            false => {
                // The one that answers is seen, wherever it stands.
                let chosen = all.iter().position(|i| self.is_chosen(&Line::Model(*i)));
                if let Some(at) = chosen.filter(|at| *at >= FIRST) {
                    let one = all.remove(at);
                    all.insert(FIRST - 1, one);
                }
                FIRST
            }
        };
        let rest = all.len() - shown;
        ours.extend(all.into_iter().take(shown).map(Line::Model));
        if rest > 0 {
            ours.push(Line::More(rest));
        }
        let theirs: Vec<_> = self
            .own_keys()
            .map(|held| {
                let maker = maker(held.of).name();
                let told = held.asked == Asked::Done;
                let mut all = held.offers.into_owned();
                all.retain(|offer| has(format!("{maker} {}", offer.name)));
                let line = |offer: &Offer| Line::Theirs(offer.clone());
                all.sort_by_key(|offer| {
                    let chosen = self.is_chosen(&line(offer));
                    (!chosen, !kept.contains(&offer.id), !offer.recommended)
                });
                let open = others.contains(&held.of) || !words.is_empty();
                let shown = match open || told && all.len() <= THEIRS + 1 {
                    true => all.len(),
                    false => THEIRS,
                };
                let more = shown < all.len() || !told && words.is_empty();
                let mut lines: Vec<_> = all.iter().take(shown).map(line).collect();
                lines.extend(more.then_some(Line::Others(held.of)));
                (format!("Your {maker} key").into(), lines)
            })
            .collect();
        let mine = choice.own.is_some() || self.preference(P::AnswerModel) == OWN;
        let mine = match mine {
            true if has(self.own_model()) => vec![Line::Own],
            false if words.is_empty() && theirs.is_empty() => vec![Line::Connect],
            _ => vec![],
        };
        let coders = self.working.installed.iter();
        let coders = coders.filter(|who| has(known(who).1.to_string()));
        let coders = coders.cloned().map(Line::Coder).collect();
        let here = match cfg!(target_os = "macos") {
            true => "On this Mac",
            false => "On this PC",
        };
        let mut groups = vec![("Zephium".into(), ours)];
        groups.extend(theirs);
        groups.extend([("Your keys".into(), mine), (here.into(), coders)]);
        groups.retain(|(_, lines)| !lines.is_empty());
        groups
    }

    fn model_lines(&self, cx: &gpui::App) -> Vec<Line> {
        let groups = self.model_groups(cx).into_iter();
        groups.flat_map(|(_, lines)| lines).collect()
    }

    /// What the person's own connection is called: the model, and not where
    /// it is.
    fn own_model(&self) -> String {
        let own = self.field.models.own.as_deref();
        let own = own.map(|own| own.split(" · ").next().unwrap_or(own));
        own.unwrap_or("Your own").to_owned()
    }

    /// The chosen model, when it is one of Zephium's and is known.
    fn chosen_model(&self) -> Option<&Model> {
        let id = self.preference(P::AnswerModel);
        self.field.models.models().iter().find(|m| m.id == id)
    }

    /// Who answers now: their mark, and what they are called.
    fn who_answers(&self) -> (Maker, String) {
        let id = self.preference(P::AnswerModel);
        if id == OWN {
            (Maker::Own, self.own_model())
        } else if let Some((of, name)) = services::named(&id) {
            (maker(of), said(&name))
        } else if let Some(model) = self.chosen_model() {
            (maker(model.maker), short(&model.name).to_owned())
        } else if id.is_empty() {
            (Maker::Zephium, "Automatic".to_owned())
        } else {
            // Known by its id until the list has been read.
            let name = id.rsplit('/').next().unwrap_or(&id);
            (Maker::Zephium, plan(name))
        }
    }

    fn turn_models(&mut self, beside: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.models.open && self.field.models.beside == beside {
            self.close_models(window, cx)
        } else {
            self.open_models(beside, window, cx)
        }
    }

    /// What the field says about who answers.
    pub(in crate::shell) fn model_choice(&self, small: bool, cx: &Context<Self>) -> AnyElement {
        let (mark, name) = self.who_answers();
        let open = self.field.models.open && !self.field.models.beside;
        Side::new("choose-model", "Who answers", name)
            .lead(MakerMark::new(mark).size(size::icon_s()))
            .short(small)
            .open(open)
            .on_open(self.on_shell(cx, |s, w, cx| s.turn_models(false, w, cx)))
            .into_any_element()
    }

    /// The same under the words in the agent's place: who, and how thorough,
    /// which turns with one press.
    pub(in crate::shell) fn who_beside(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let (mark, name) = self.who_answers();
        let who = Field::new("talk-who", Sign::Agent, "Who answers", name)
            .lead(Some(
                MakerMark::new(mark).size(size::icon_s()).into_any_element(),
            ))
            .gives()
            .on(self.field.models.open && self.field.models.beside)
            .on_press(self.on_shell(cx, |s, w, cx| s.turn_models(true, w, cx)));
        let steps = self.thinking_steps();
        let deep = (steps.len() > 1).then(|| {
            let part = self.thinks_at(&steps) as f32 / (steps.len() - 1) as f32;
            let (name, _) = level(&self.preference(P::Thinking));
            Field::new("talk-deep", Sign::Tune, "How thorough", name)
                .lead(Some(Depth(part).into_any_element()))
                // As thorough as the question needs goes without saying.
                .short(name == level("auto").0)
                .on_press(self.on_shell(cx, |s, _, cx| s.turn_thinking(cx)))
        });
        let deep = deep.map(IntoElement::into_any_element);
        std::iter::once(who.into_any_element())
            .chain(deep)
            .collect()
    }

    /// Quick or thorough, whichever it is not.
    fn turn_thinking(&mut self, cx: &mut Context<Self>) {
        let steps = self.thinking_steps();
        let thorough = steps.iter().position(|s| *s == "high");
        let thorough = thorough.unwrap_or(steps.len().saturating_sub(1));
        let to = match self.thinks_at(&steps) >= thorough {
            true => 0,
            false => thorough,
        };
        self.think(to, cx);
    }

    /// Where it stands among these.
    fn thinks_at(&self, steps: &[&str]) -> usize {
        let id = self.preference(P::Thinking);
        let at = |id: &str| steps.iter().position(|s| *s == id);
        at(&id).or_else(|| at("auto")).unwrap_or(0)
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
        self.read_services(cx);
        let choice = &mut self.field.models;
        choice.open = true;
        choice.others.clear();
        choice.beside = beside;
        choice.by_keys = false;
        choice.all = false;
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
            .position(|line| self.is_chosen(line))
            .unwrap_or(0)
    }

    fn is_chosen(&self, line: &Line) -> bool {
        let id = self.preference(P::AnswerModel);
        match line {
            Line::Automatic => id.is_empty(),
            Line::Own => id == OWN,
            Line::Connect | Line::More(_) | Line::Others(_) | Line::Coder(_) => false,
            Line::Theirs(offer) => offer.id == id,
            Line::Model(i) => self
                .field
                .models
                .models()
                .get(*i)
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
        let Some(line) = self.model_lines(cx).get(at).cloned() else {
            return;
        };
        let id = match line {
            Line::Automatic => String::new(),
            Line::Own => OWN.to_owned(),
            Line::Connect => {
                self.field.models.open = false;
                self.field.close(window, cx);
                return self.show_settings(Group::Connections, cx);
            }
            Line::More(_) => {
                self.field.models.all = true;
                return cx.notify();
            }
            Line::Others(of) => {
                let asked = self.own_keys().find(|held| held.of == of);
                if asked.is_some_and(|held| !matches!(held.asked, Asked::Now | Asked::Done)) {
                    self.test_service(of, cx);
                }
                self.field.models.others.push(of);
                return cx.notify();
            }
            Line::Theirs(offer) => offer.id,
            Line::Coder(to) => return self.hand_to(to, window, cx),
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
        let id = match self.model_lines(cx).get(at) {
            Some(Line::Model(i)) => self.field.models.models().get(*i).map(|m| m.id.clone()),
            Some(Line::Theirs(offer)) => Some(offer.id.clone()),
            _ => None,
        };
        let Some(id) = id else {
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

    /// What stands in the field goes to a section of its own on the canvas,
    /// with what lies before them.
    fn hand_to(&mut self, to: Provider, window: &mut Window, cx: &mut Context<Self>) {
        let beside = self.field.models.beside;
        let words = match beside {
            true => self.typed_here(cx),
            false => self.field.input.read(cx).value().trim().to_owned(),
        };
        self.close_models(window, cx);
        match beside {
            true => self.sent_here(window, cx),
            false => self.field.close(window, cx),
        }
        let this = self.open_page_id().is_some();
        self.give_over(Handed { to, words, this }, window, cx);
    }

    fn thinking_steps(&self) -> Vec<&'static str> {
        let id = self.preference(P::AnswerModel);
        if services::named(&id).is_some() {
            return steps(Some(&services::levels(&id)));
        }
        let automatic = self.preference(P::AnswerModel).is_empty();
        let levels = self.chosen_model().map_or(&[][..], |m| &m.levels);
        steps((!automatic).then_some(levels))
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
            "left" | "right" if empty => {
                let steps = self.thinking_steps();
                let now = self.thinks_at(&steps);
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

    fn mind(&self, line: &Line, kept: &[String]) -> kit::Mind {
        let plain = |maker, name: String, about: Option<String>| kit::Mind {
            maker,
            name: name.into(),
            about: about.map(Into::into),
            plan: None,
            kept: None,
            chosen: self.is_chosen(line),
            leads: false,
            more: false,
        };
        match line {
            Line::Automatic => {
                let about = "The right one for each question";
                plain(Maker::Zephium, "Automatic".into(), Some(about.into()))
            }
            Line::Own => {
                let place = self.field.models.own.as_deref();
                let place = place.and_then(|own| Some(own.split_once(" · ")?.1.to_owned()));
                plain(Maker::Own, self.own_model(), place)
            }
            Line::Connect => {
                let about = "Or a model that runs on this computer";
                kit::Mind {
                    leads: true,
                    ..plain(
                        Maker::Own,
                        "Use a key of your own".into(),
                        Some(about.into()),
                    )
                }
            }
            Line::Model(i) => {
                let model = &self.field.models.models()[*i];
                let name = short(&model.name).to_owned();
                kit::Mind {
                    plan: model.plan.as_deref().map(|p| plan(p).into()),
                    kept: Some(kept.contains(&model.id)),
                    ..plain(maker(model.maker), name, model.about.clone())
                }
            }
            Line::Theirs(offer) => kit::Mind {
                kept: Some(kept.contains(&offer.id)),
                ..plain(
                    services::named(&offer.id).map_or(Maker::Own, |(of, _)| maker(of)),
                    said(&offer.name),
                    self.good_for(&offer.name),
                )
            },
            Line::Others(of) => {
                let held = self.own_keys().find(|held| held.of == *of);
                let words = match held.map(|held| held.asked) {
                    Some(Asked::Now) => "Looking for its other models",
                    Some(Asked::No(why)) => why,
                    _ => "Its other models",
                };
                kit::Mind {
                    more: true,
                    ..plain(maker(*of), words.into(), None)
                }
            }
            Line::More(rest) => kit::Mind {
                more: true,
                ..plain(Maker::Zephium, format!("{rest} more models"), None)
            },
            Line::Coder(who) => {
                let (mark, name) = known(who);
                let about = "Works in a section on your canvas";
                kit::Mind {
                    leads: true,
                    ..plain(mark, name.to_string(), Some(about.into()))
                }
            }
        }
    }

    /// How high the choice is.
    pub(in crate::shell) fn models_high(&self, cx: &Context<Self>) -> Pixels {
        if self.without_models(cx).is_some() {
            return Minds::height_without();
        }
        // Whatever is typed, it keeps the height of all of them.
        let groups = self.groups_with("", false, &[]);
        let lines = groups.iter().map(|(_, lines)| lines.len()).sum();
        Minds::height(Some(self.thinking_steps().len()), groups.len(), lines)
    }

    /// The choice itself, in place of what the words lead to.
    pub(in crate::shell) fn models_card(&self, cx: &Context<Self>) -> AnyElement {
        let choice = &self.field.models;
        let kept = self.favourites();
        let groups = self.model_groups(cx).into_iter();
        let groups = groups.map(|(name, lines)| kit::Group {
            name,
            minds: lines.iter().map(|line| self.mind(line, &kept)).collect(),
        });
        let steps = self.thinking_steps();
        let (name, about) = match steps.len() {
            0 | 1 => ("At its own pace", "It decides itself how long to think"),
            _ => level(&self.preference(P::Thinking)),
        };
        let shell = cx.weak_entity();
        let changed =
            |act: fn(&mut Self, usize, &mut Window, &mut Context<Self>)| -> Changed<usize> {
                let shell = shell.clone();
                Rc::new(move |at, window, cx| {
                    let _ = shell.update(cx, |this, cx| act(this, at, window, cx));
                })
            };
        Minds {
            deep: Some(kit::Deep {
                name: name.into(),
                about: about.into(),
                at: self.thinks_at(&steps),
                stops: steps.len(),
            }),
            groups: groups.collect(),
            find: Some(choice.find.clone()),
            finding: !choice.find.read(cx).value().is_empty(),
            at: choice.at,
            by_keys: choice.by_keys,
            scroll: choice.scroll.clone(),
            without: self.without_models(cx),
            presses: kit::Presses {
                pick: changed(Self::pick_model),
                keep: changed(|this, at, _, cx| this.keep_model(at, cx)),
                over: changed(|this, at, _, cx| {
                    this.field.models.at = at;
                    this.field.models.by_keys = false;
                    cx.notify();
                }),
                deep: changed(|this, at, _, cx| this.think(at, cx)),
                settings: Some(Rc::new(self.on_shell(cx, |this, window, cx| {
                    this.field.models.open = false;
                    this.field.close(window, cx);
                    this.show_settings(Group::Agent, cx);
                }))),
            },
        }
        .into_any_element()
    }

    /// Why there are no models yet, and what to do about it.
    pub(in crate::shell) fn without_models(&self, cx: &Context<Self>) -> Option<kit::Without> {
        let own = self.field.models.own.is_some() || self.own_keys().next().is_some();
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
