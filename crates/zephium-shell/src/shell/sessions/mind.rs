//! Who does it, how thorough, and how much it may do. It stands under the
//! words of every coding agent in the same way, of the one that is spoken to
//! and of the others.

use std::rc::Rc;

use gpui::{Anchor, KeyDownEvent, Size};
use zephium_host::cards::outside::protocol as agent;
use zephium_ui::parts::adding::Field;
use zephium_ui::parts::minds::{self as kit, Minds};
use zephium_ui::parts::{Body, Changed, Depth, Flyout, Menu, MenuItem, Opens, Share};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::size;

use super::coders::Asked;
use super::model::{capital, fits, known, listed, mode_name, model_name};
use super::*;
use crate::shell::field::level;

/// Said where it is chosen, so that nobody finds out later.
const FREELY: &str = "Edit freely can delete files in this folder without asking, also some that \
                      cannot be brought back.";
const FULL: &str = "Full access can read, change and delete anything on this computer and use the \
                    network, without asking. It holds only for this session.";
const READS: &str = "This agent can read files outside of this folder, also when it asks first.";

/// How one is set, and what else it could be set to.
pub(super) struct Settings {
    /// None before it begins.
    pub card: Option<CardId>,
    pub provider: Option<agent::Provider>,
    pub can: agent::Capabilities,
    pub model: SharedString,
    pub effort: SharedString,
    pub mode: SharedString,
    /// It can only read what it works with until it asked.
    pub reads_little: bool,
}

/// The choice of who does it, while it is out.
#[derive(Default)]
pub(super) struct Choice {
    flyout: Option<Entity<Flyout>>,
    at: usize,
    by_keys: bool,
    /// The programs whose older models are listed too.
    older: Vec<agent::Provider>,
    scroll: gpui::ScrollHandle,
}

/// What stands in a row.
#[derive(Clone)]
enum Pick {
    /// Somebody who could do it: a program, and one of its models.
    One(agent::Provider, Option<String>),
    /// The rest of what this program has.
    Older(agent::Provider),
}

/// The models of one program, and in how many rows they stand at first.
type Listed = (kit::Group, Vec<Pick>, usize);
/// What a press on one of them does.
type At = Rc<dyn Fn(&mut Shell, usize, &mut Window, &mut Context<Shell>)>;

/// Where it stands among the ways it can think.
fn stands(can: &agent::Capabilities, effort: &str) -> Option<usize> {
    can.efforts.iter().position(|e| capital(e) == effort)
}

pub(super) fn who(card: u64, model: &SharedString) -> Field {
    let name = match model.is_empty() {
        true => "Model".into(),
        false => model.clone(),
    };
    Field::new(("session-who", card), Sign::Agent, "Who does it", name)
        .plain()
        .gives()
}

pub(super) fn deep(card: u64, can: &agent::Capabilities, effort: &str) -> Option<Field> {
    let last = can.efforts.len().checked_sub(1).filter(|last| *last > 0)?;
    let at = stands(can, effort);
    let part = at.map_or(0.5, |at| at as f32 / last as f32);
    let name = at.map_or("As it sees fit", |at| level(&can.efforts[at]).0);
    let field = Field::new(("session-deep", card), Sign::Tune, "How thorough", name);
    Some(
        field
            .lead(Some(Depth(part).into_any_element()))
            .short(at.is_none()),
    )
}

pub(super) fn may(card: u64, mode: &SharedString) -> Field {
    let name = match mode.is_empty() {
        true => "How it works".into(),
        false => mode.clone(),
    };
    Field::new(
        ("session-may", card),
        Sign::Hand,
        "How much it may do",
        name,
    )
    .plain()
}

/// What was said to one of them, for another one: that it asks holds for this
/// one too, and that it need not is said anew.
pub(super) fn said_to(other: &agent::Provider, said: agent::ModeId) -> Option<agent::ModeId> {
    match (other, said.0.as_str()) {
        // They ask first by themselves, and what else they know is their own.
        (agent::Provider::Acp { .. }, _) | (_, "edits") => None,
        // It has one way to change nothing.
        (agent::Provider::Claude, "read_only") => Some(agent::ModeId("plan".into())),
        _ => Some(said),
    }
}

impl Working {
    /// How one of these will be set, as far as that is known: what it can be
    /// told, its model and how thorough.
    fn known_of(&self, who: &agent::Provider) -> (agent::Capabilities, SharedString, SharedString) {
        let set = self.set_for(who);
        let Ways { mut can, model, .. } = self.ways(who);
        let model = set.model.or(model);
        fits(&mut can, model.as_ref());
        let model = model.map(|id| model_name(&can, &id)).unwrap_or_default();
        let effort = set.effort.map(|e| capital(&e)).unwrap_or_default();
        (can, model, effort)
    }

    /// The same for one that has not said it itself, or no longer does. It
    /// begins with this.
    pub(in crate::shell) fn will_be(&self, work: &mut Work, who: &agent::Provider) {
        let (can, model, effort) = self.known_of(who);
        (work.model, work.effort) = (model, effort);
        if self.signed.contains(who) {
            work.signs = SignsIn::Failed(agent::sign_in_command(who));
        }
        work.can = agent::Capabilities {
            models: can.models,
            efforts: can.efforts,
            modes: can.modes,
            ..Default::default()
        };
    }
}

impl Shell {
    /// How the next one will be set, as far as that is known.
    pub(super) fn before_it_begins(&self, new: &New) -> Settings {
        let (mut can, model, effort) = self.working.known_of(&new.provider);
        let modes = new.modes().into_iter();
        can.modes = modes
            .map(|id| agent::Mode {
                label: id.0.clone(),
                id,
            })
            .collect();
        let mode = self.begins_as(new);
        let mode = mode.map(|m| mode_name(&can, &m.0));
        Settings {
            card: None,
            provider: Some(new.provider.clone()),
            model,
            effort,
            mode: mode.unwrap_or_default(),
            can,
            reads_little: agent::reads_little(&new.provider),
        }
    }

    /// Who could do it, by the program they come with. One that runs stays
    /// with its own.
    fn minds(&self, work: &Settings) -> Vec<Listed> {
        let own = work.provider.iter();
        let all: Vec<_> = match work.card {
            Some(_) => own.collect(),
            None => self.working.installed.iter().collect(),
        };
        let groups = all.into_iter().map(|provider| {
            let mine = work.provider.as_ref() == Some(provider);
            let (maker, name) = known(provider);
            let ways = self.working.ways(provider);
            let can = match mine {
                true => &work.can,
                false => &ways.can,
            };
            let mind = |name: String, about: Option<SharedString>, chosen| kit::Mind {
                maker,
                name: name.into(),
                about,
                plan: None,
                kept: None,
                chosen,
                leads: false,
                more: false,
            };
            let mut picks = vec![];
            let mut minds = vec![];
            let listed = listed(&can.models);
            // One alone needs no row to unfold it.
            let many = listed.iter().filter(|m| m.older).count() > 1;
            let unfolds = self.working.choice.older.contains(provider);
            let (mut folded, mut more) = (0, false);
            for model in listed {
                let chosen = mine && model.name == work.model;
                let first = !many || !model.older || chosen;
                folded += usize::from(first);
                more |= !first;
                if first || unfolds {
                    picks.push(Pick::One(provider.clone(), Some(model.id)));
                    minds.push(mind(model.name.into(), model.about, chosen));
                }
            }
            if more && !unfolds {
                picks.push(Pick::Older(provider.clone()));
                minds.push(kit::Mind {
                    more: true,
                    ..mind("Older models".into(), None, false)
                });
            }
            if minds.is_empty() {
                picks.push(Pick::One(provider.clone(), None));
                let about = match self.working.asked(provider) {
                    Some(Asked::Now) => "Looking which models it has",
                    _ => "With its usual model",
                };
                minds.push(mind(name.to_string(), Some(about.into()), mine));
            }
            let rows = (folded + usize::from(more)).max(1);
            (kit::Group { name, minds }, picks, rows)
        });
        groups.collect()
    }

    /// The three, each to press and change.
    pub(super) fn session_minds(
        &mut self,
        work: &Settings,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut all = vec![];
        let groups = self.minds(work);
        let many: usize = groups.iter().map(|(_, picks, _)| picks.len()).sum();
        let last = work.can.efforts.len();
        if many > 1 || last > 1 {
            all.push(self.who_choice(work, groups, cx));
        } else if !work.model.is_empty() {
            all.push(who(0, &work.model).into_any_element());
        }
        let at = stands(&work.can, &work.effort);
        let deep = deep(0, &work.can, &work.effort).map(|field| {
            let steps = &work.can.efforts;
            let thorough = steps.iter().position(|e| e == "high").unwrap_or(last - 1);
            // Quick or thorough, whichever it is not.
            let to = match at.is_some_and(|at| at >= thorough) {
                true => 0,
                false => thorough,
            };
            let to = steps[to].clone();
            field.on_press(self.on_shell(cx, move |s, _, cx| {
                s.set_one(agent::ConfigChange::Effort(to.clone()), cx)
            }))
        });
        all.extend(deep.map(IntoElement::into_any_element));
        let fixed = || (!work.mode.is_empty()).then(|| may(0, &work.mode).into_any_element());
        all.extend(self.may_choice(work, cx).or_else(fixed));
        all
    }

    fn who_choice(
        &mut self,
        work: &Settings,
        groups: Vec<Listed>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let steps = Rc::new(work.can.efforts.clone());
        let at = stands(&work.can, &work.effort);
        let deep = match (steps.len(), at) {
            // Its program has not said so yet.
            (0, _) if work.can.models.is_empty() => None,
            (0 | 1, _) => Some(("At its own pace", "It decides itself how long to think")),
            (_, Some(at)) => Some(level(&steps[at])),
            (_, None) => Some(("As it sees fit", "As long as the work needs")),
        };
        let titles = groups.len();
        // It stays as high as it was, and the rest of them are scrolled to.
        let rows = groups.iter().map(|(_, _, rows)| rows).sum();
        let groups = groups.into_iter().map(|(group, picks, _)| (group, picks));
        let (groups, picks): (Vec<_>, Vec<_>) = groups.unzip();
        let picks: Rc<Vec<Pick>> = Rc::new(picks.into_iter().flatten().collect());
        let choice = &mut self.working.choice;
        let flyout = choice
            .flyout
            .get_or_insert_with(|| gpui::AppContext::new(cx, |cx| Flyout::new(cx)))
            .clone();
        if !flyout.read(cx).is_open() {
            let chosen = groups.iter().flat_map(|g| &g.minds).position(|m| m.chosen);
            (choice.at, choice.by_keys) = (chosen.unwrap_or(0), false);
            choice.older.clear();
        } else if self.working.new.is_some() {
            self.ask_all_able(cx);
        }
        let choice = &self.working.choice;
        let shell = cx.weak_entity();
        let changed = |act: At| {
            let shell = shell.clone();
            let changed: Changed<usize> = Rc::new(move |at, window, cx| {
                let _ = shell.update(cx, |this, cx| act(this, at, window, cx));
            });
            changed
        };
        let taken = picks.clone();
        let high = Minds::height(deep.map(|_| steps.len()), titles, rows);
        let card = Minds {
            deep: deep.map(|(name, about)| kit::Deep {
                name: name.into(),
                about: about.into(),
                at: at.unwrap_or(steps.len() / 2),
                stops: steps.len(),
            }),
            groups,
            find: None,
            finding: false,
            at: choice.at,
            by_keys: choice.by_keys,
            scroll: choice.scroll.clone(),
            without: None,
            presses: kit::Presses {
                pick: changed(Rc::new(move |s, at, w, cx| {
                    if let Some(pick) = taken.get(at) {
                        s.take_mind(pick.clone(), w, cx);
                    }
                })),
                keep: Rc::new(|_, _, _| ()),
                over: changed(Rc::new(|s, at, _, cx| {
                    (s.working.choice.at, s.working.choice.by_keys) = (at, false);
                    cx.notify();
                })),
                deep: changed(Rc::new(move |s, at, _, cx| {
                    if let Some(effort) = steps.get(at) {
                        s.set_one(agent::ConfigChange::Effort(effort.clone()), cx);
                    }
                })),
                settings: None,
            },
        };
        let field = who(0, &work.model);
        let opens = Opens::new(
            "session-minds",
            move |open, key| field.on(open).on_press(move |w, cx| key(w, cx)),
            Body::Panel(Size::new(size::menu_minds(), high), card.into_any_element()),
        )
        .kept(&flyout)
        .anchor(Anchor::BottomLeft);
        let many = picks.len();
        div()
            .min_w_0()
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                s.minds_key(&picks, many, e, w, cx);
            }))
            .child(opens)
            .into_any_element()
    }

    #[cfg(test)]
    pub(in crate::shell) fn show_older(&mut self, of: agent::Provider, cx: &mut Context<Self>) {
        self.working.choice.older.push(of);
        cx.notify();
    }

    #[cfg(test)]
    pub(in crate::shell) fn shut_minds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(flyout) = self.working.choice.flyout.clone() {
            flyout.update(cx, |flyout, cx| flyout.close(window, cx));
        }
    }

    #[cfg(test)]
    pub(in crate::shell) fn show_minds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(flyout) = self.working.choice.flyout.clone() {
            flyout.update(cx, |flyout, cx| flyout.open(window, cx));
        }
        cx.notify();
    }

    fn minds_key(
        &mut self,
        picks: &[Pick],
        many: usize,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choice = &mut self.working.choice;
        let open = choice.flyout.as_ref().is_some_and(|f| f.read(cx).is_open());
        if !open || many == 0 {
            return;
        }
        match e.keystroke.key.as_str() {
            "down" => choice.at = (choice.at + 1) % many,
            "up" => choice.at = (choice.at + many - 1) % many,
            "enter" => {
                if let Some(pick) = picks.get(choice.at) {
                    self.take_mind(pick.clone(), window, cx);
                }
            }
            _ => return,
        }
        self.working.choice.by_keys = true;
        cx.stop_propagation();
        cx.notify();
    }

    fn take_mind(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let (to, model) = match pick {
            Pick::One(to, model) => (to, model),
            Pick::Older(of) => {
                self.working.choice.older.push(of);
                return cx.notify();
            }
        };
        if let Some(flyout) = self.working.choice.flyout.clone() {
            flyout.update(cx, |f, cx| f.close(window, cx));
        }
        if let Some(new) = &mut self.working.new
            && new.provider != to
        {
            new.mode = new.mode.take().and_then(|said| said_to(&to, said));
            new.provider = to.clone();
            self.ask_able(&to, cx);
            self.look_begins(cx);
        }
        if let Some(model) = model {
            self.set_one(agent::ConfigChange::Model(model), cx);
        }
        cx.notify();
    }

    /// Sets the one that is spoken to, or the next one.
    fn set_one(&mut self, change: agent::ConfigChange, cx: &mut Context<Self>) {
        match self.working.chosen.filter(|_| self.working.new.is_none()) {
            Some(card) => self.configure_session(card, change, cx),
            None => self.configure_new(change, cx),
        }
    }

    fn may_choice(&self, work: &Settings, cx: &mut Context<Self>) -> Option<AnyElement> {
        if work.can.modes.is_empty() {
            return None;
        }
        let modes = work.can.modes.iter().map(|m| {
            let name = mode_name(&work.can, &m.id.0);
            let to = agent::ConfigChange::Mode(m.id.clone());
            let on = name == work.mode;
            let id = SharedString::from(format!("mode-{}", m.id.0));
            let item = MenuItem::new(id, name)
                .on_press(self.on_shell(cx, move |s, _, cx| s.set_one(to.clone(), cx)));
            match on {
                true => item.ticked(),
                false => item,
            }
        });
        let modes: Vec<_> = modes.collect();
        let named = |name: &str| {
            let mut all = work.can.modes.iter();
            all.any(|m| mode_name(&work.can, &m.id.0) == name)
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
        let field = may(0, &work.mode);
        let ways = Opens::new(
            "session-mode",
            move |open, key| field.on(open).on_press(move |w, cx| key(w, cx)),
            Body::Menu(menu),
        )
        .anchor(Anchor::BottomLeft);
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let ways = ways.asked(self.working.check_modes);
        Some(ways.into_any_element())
    }

    /// How much of what it can keep in mind is taken, and what is left of the
    /// person's plan with its maker.
    pub(super) fn session_room(&self, card: CardId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let work = self.session_layer.read(cx).work(card)?;
        let (used, window) = work.used.filter(|(_, window)| *window > 0)?;
        let part = (used as f32 / window as f32).min(1.);
        let sums = work.can.compact && !work.works() && work.request().is_none();
        let limits = work.limits();
        let title = format!(
            "{} % of what it keeps in mind is used",
            (part * 100.) as u32
        );
        let sum = MenuItem::new("session-sum-up", "Sum up the talk so far")
            .disabled(!sums)
            .on_press(self.on_shell(cx, move |s, _, cx| s.sum_up(card, cx)));
        let mut menu =
            Menu::new("session-room-menu", size::menu_choices()).titled(title, vec![sum]);
        if !limits.is_empty() {
            let left = limits
                .into_iter()
                .enumerate()
                .map(|(i, (name, says))| MenuItem::new(("session-limit", i), name).end(says));
            menu = menu.titled("Your plan", left.collect());
        }
        let opens = Opens::new(
            "session-room",
            move |open, key| {
                Field::new(
                    "session-room-button",
                    Sign::Tune,
                    "What it keeps in mind",
                    "",
                )
                .lead(Some(Share(part).into_any_element()))
                .short(true)
                .on(open)
                .on_press(move |w, cx| key(w, cx))
            },
            Body::Menu(menu),
        );
        Some(opens.anchor(Anchor::BottomRight).into_any_element())
    }

    fn sum_up(&mut self, card: CardId, cx: &mut Context<Self>) {
        let (Some(outside), Some(live)) =
            (self.connected.outside.clone(), self.working.live.get(&card))
        else {
            return;
        };
        let key = live.key;
        cx.spawn(async move |this, cx| {
            if outside.compact(key).await.is_err() {
                let _ = this.update(cx, |s, cx| {
                    s.notice("It could not sum up the talk just now.", cx)
                });
            }
        })
        .detach();
    }
}
