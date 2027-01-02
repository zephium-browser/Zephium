//! Before anything is said: how things stand, in a sentence or two that lead
//! there, and what the agent can do right here. It is known from what the
//! person has, without asking anybody.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Context, IntoElement, ParentElement as _, SharedString, Styled as _,
    Window,
};
use zephium_ui::parts::companion::{Offer, Says};
use zephium_ui::parts::{Lead, TellRow, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::ask::{Begins, How};
use crate::model::{CardKind, ResourceId};
use crate::shell::answer;
use crate::shell::places::{Act, Panel, TaskState};
use crate::shell::work::At;
use crate::shell::{creature, Place, Shell};

/// The creature, before it has something to do.
const HOME: f32 = 72.;
/// A name in a sentence is no longer than this.
const NAMED: usize = 36;
/// More sentences than these are a list.
const SENTENCES: usize = 2;
const OFFERS: usize = 3;
/// So many of what waits stand here. The rest is one press away.
const ASKED: usize = 5;
const FEW: usize = 1;

/// Where a sentence leads.
#[derive(Clone)]
enum To {
    Act(Act),
    Work(ResourceId),
    Bell,
    Tasks,
}

struct Sentence {
    /// What it is about, and what is so about it.
    of: SharedString,
    is: &'static str,
    to: Option<To>,
}

/// So many, in words where one would say it.
fn many(n: usize) -> String {
    const SAID: [&str; 10] = [
        "nothing", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    SAID.get(n)
        .map_or_else(|| n.to_string(), |said| (*said).to_owned())
}

/// The first by its name, with how many more there are.
fn of(mut each: impl Iterator<Item = (SharedString, To)>, all: To) -> Option<(SharedString, To)> {
    let (name, to) = each.next()?;
    let name = answer::short(name.trim(), NAMED);
    match each.count() {
        0 => Some((name.into(), to)),
        n => Some((format!("{name} and {} more", many(n)).into(), all)),
    }
}

impl Shell {
    /// How things stand, what matters most first.
    fn how_things_stand(&self) -> Vec<Sentence> {
        let today = self.today();
        let mut said = vec![];
        let mut say = |one: Option<(SharedString, To)>, is, are| {
            if let Some((of, to)) = one.filter(|_| said.len() < SENTENCES) {
                let is = match to {
                    To::Bell | To::Tasks => are,
                    _ => is,
                };
                said.push(Sentence {
                    of,
                    is,
                    to: Some(to),
                });
            }
        };
        let jobs = self.jobs();
        let at = |which: At| {
            let jobs = jobs.iter().filter(move |job| job.at == which);
            jobs.map(|job| (job.title.clone(), To::Work(job.id)))
        };
        say(
            of(at(At::Ready), To::Bell),
            "is ready to look at.",
            "are ready to look at.",
        );
        let own = self.due_today();
        let open = || own.iter().filter(|t| !t.agent && !t.is_over());
        let name = |t: &crate::shell::places::TaskRow| (t.title.clone(), To::Act(Act::Task(t.id)));
        let late = open().filter(|t| t.due < Some(today)).map(name);
        say(of(late, To::Tasks), "is overdue.", "are overdue.");
        let due = open().filter(|t| t.due == Some(today)).map(name);
        say(of(due, To::Tasks), "is due today.", "are due today.");
        say(of(at(At::Working), To::Bell), "is at work.", "are at work.");
        if said.is_empty() {
            said.push(Sentence {
                of: "Nothing".into(),
                is: "waits for you.",
                to: None,
            });
        }
        said
    }

    fn go_where(&mut self, to: &To, w: &mut Window, cx: &mut Context<Self>) {
        match to {
            To::Act(act) => self.need_act(act, w, cx),
            To::Work(run) => self.open_work(*run, w, cx),
            To::Bell => self.show_bell(cx),
            To::Tasks => self.show_panel(Some(Panel::Tasks), cx),
        }
        cx.notify();
    }

    /// What it could do with what lies on this canvas.
    fn offers_here(&self) -> Vec<(Sign, SharedString)> {
        let (mut pages, mut notes) = (0, 0);
        for card in self.cards().iter().filter(|card| !self.is_of_chat(card)) {
            match card.kind {
                CardKind::Page(_) => pages += 1,
                CardKind::Note(_) => notes += 1,
                _ => {}
            }
        }
        let mut all: Vec<(Sign, SharedString)> = vec![];
        if pages > 1 {
            all.push((Sign::Canvas, "Bring the pages here together".into()));
        }
        if notes > 0 {
            all.push((Sign::Task, "What of my notes is still to do?".into()));
        }
        let own = self.due_today();
        let mut open = own.iter().filter(|t| !t.agent && !t.is_over());
        let doing = open.clone().find(|t| t.state == TaskState::Running);
        if let Some(task) = doing.or_else(|| open.next()) {
            let name = answer::short(&task.title, NAMED);
            all.push((Sign::Task, format!("Help me with “{name}”").into()));
            all.push((Sign::Today, "Plan the rest of my day".into()));
        }
        all.push((Sign::Clock, "Where was I yesterday?".into()));
        all.truncate(OFFERS);
        all
    }

    /// Before anything was said: what they have before them and what one can
    /// do with it, or how things stand.
    pub(super) fn beginning(&self, cx: &mut Context<Self>) -> AnyElement {
        if !matches!(self.companion.how, None | Some(How::Look)) {
            return self.waits_for_them(cx);
        }
        let content = match self.begins_with(cx) {
            Some(begins) => self.begins(begins, cx),
            None if self.page_along().is_some() || !self.typed_here(cx).is_empty() => None,
            None => Some(self.how_it_stands(cx)),
        };
        let Some(content) = content else {
            return self.waits_for_them(cx);
        };
        div()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .justify_end()
            .px(space::s16())
            .pb(space::s16())
            .child(content)
            .into_any_element()
    }

    /// It listens. It looks up from what it is told.
    fn waits_for_them(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .px(space::s16())
            .pb(space::s16())
            .children(self.creature_waits(cx))
            .into_any_element()
    }

    fn creature_waits(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let it = self.companion.home.clone()?;
        let still = cx.look().reduce_motion;
        let listens = !self.typed_here(cx).is_empty()
            || self.companion.how.is_some()
            || self.voice.held.is_some();
        let state = match listens {
            true => creature::State::Reads,
            false => creature::State::Rests,
        };
        // Told in the next frame: this one is being drawn.
        if it.read(cx).state() != state {
            let it = it.clone();
            cx.defer(move |cx| it.update(cx, |it, cx| it.to(state, still, cx)));
        }
        Some(self.dialogue.read(cx).home(HOME, it))
    }

    /// The creature as large as it stands there.
    pub(super) fn keep_home(&mut self, alone: bool, cx: &mut Context<Self>) {
        if self.companion.home.is_some() != alone {
            let kin = creature::chosen();
            let it = alone.then(|| creature::Creature::visiting(kin, px(HOME), cx));
            self.companion.home = it;
        }
    }

    /// What waits for them, the one they are at with its answers. Answering
    /// it brings the next.
    fn what_waits(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut needs = self.waits();
        let all = needs.len();
        let asked = self.companion.asked.as_ref();
        let at = needs.iter().position(|need| asked == Some(&need.key));
        // One more is said, not counted.
        let shown = if all > ASKED + 1 { ASKED } else { all };
        let at = at.filter(|at| *at < shown).unwrap_or(0);
        needs.truncate(shown);
        let mut said = many(all);
        said.get_mut(..1)?.make_ascii_uppercase();
        let (things, wait) = match all {
            0 => return None,
            1 => ("thing", "waits"),
            _ => ("things", "wait"),
        };
        let says = Says::new(
            "talk-stands",
            format!("{said} {things}"),
            format!("{wait} for you."),
        )
        .on_press(self.on_shell(cx, |s, _, cx| s.show_bell(cx)));
        let rows = needs.into_iter().enumerate().map(|(n, need)| {
            if n == at {
                return self.told(need, false, cx);
            }
            let key = need.key.clone();
            // A question says little without what it is asked for.
            let name = match need.over.is_empty() {
                true => need.asks.clone(),
                false => need.over.clone(),
            };
            TellRow::new(need.key.clone(), name)
                .lead(self.need_lead(&need, cx))
                .on_press(self.on_shell(cx, move |s, _, cx| {
                    s.companion.asked = Some(key.clone());
                    cx.notify();
                }))
                .into_any_element()
        });
        let more = (all > shown).then(|| {
            TellRow::new("talk-more", format!("{} more", all - shown))
                .lead(Glyph::new(Sign::More).size(size::icon_s()))
                .on_press(self.on_shell(cx, |s, _, cx| s.show_bell(cx)))
                .into_any_element()
        });
        let rows: Vec<_> = rows.chain(more).collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::s8())
                .child(says)
                // Their own edge stands where the words do.
                .child(div().flex().flex_col().mx(-space::s12()).children(rows))
                .into_any_element(),
        )
    }

    /// What could be begun here, below how things stand.
    fn offered(&self, cx: &mut Context<Self>) -> Vec<Offer> {
        if self.place != Place::Canvas || self.places.open.is_some() {
            return vec![];
        }
        let offers = self.offers_here().into_iter().enumerate();
        let offers = offers.map(|(n, (sign, words))| {
            let asks = words.clone();
            Offer::new(("talk-offer", n), Lead::Sign(sign), words)
                .on_press(self.on_shell(cx, move |s, w, cx| s.ask_so(&asks, w, cx)))
        });
        offers.collect()
    }

    fn how_it_stands(&self, cx: &mut Context<Self>) -> AnyElement {
        let waits = self.what_waits(cx);
        let said = match waits.is_some() {
            true => vec![],
            false => self.how_things_stand(),
        };
        let said = said.into_iter().enumerate().map(|(n, one)| {
            let says = Says::new(("talk-stands", n), one.of, one.is);
            match one.to {
                Some(to) => {
                    says.on_press(self.on_shell(cx, move |s, w, cx| s.go_where(&to, w, cx)))
                }
                None => says,
            }
        });
        let said: Vec<_> = said.collect();
        // Whoever has a few answers to give begins nothing new first.
        let offers = match self.waits().len() > FEW {
            true => vec![],
            false => self.offered(cx),
        };
        div()
            .flex()
            .flex_col()
            .gap(space::s16())
            .children(self.creature_waits(cx))
            .children(waits)
            .when(!said.is_empty(), |el| {
                el.child(div().flex().flex_col().gap(space::s4()).children(said))
            })
            .child(div().flex().flex_col().children(offers))
            .into_any_element()
    }

    /// Says these words, as if they had written them.
    fn ask_so(&mut self, words: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.write_here(words, w, cx);
        self.converse(None, w, cx);
    }

    /// What lies before them, and what one can do with it.
    fn begins(&self, begins: Begins, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let asks = begins.asks.into_iter().enumerate().map(|(n, asks)| {
            Offer::new(("talk-begin", n), Lead::Sign(Sign::Comment), asks)
                .on_press(self.on_shell(cx, move |s, w, cx| s.ask_so(asks, w, cx)))
                .into_any_element()
        });
        let mut offers: Vec<_> = asks.collect();
        if let Some(to) = begins.works {
            let (_, who) = crate::shell::sessions::known(&to);
            let words = format!("Give it to {who}");
            offers.push(
                Offer::new("talk-work", Lead::Sign(Sign::Code), words)
                    .on_press(self.on_shell(cx, move |s, w, cx| {
                        let handed = crate::shell::sessions::Handed {
                            to: to.clone(),
                            words: String::new(),
                            this: true,
                        };
                        s.give_over(handed, w, cx)
                    }))
                    .into_any_element(),
            );
        }
        let lead = begins.lead.draw(look.ink.secondary, &look);
        let page = self.page_along().is_some();
        let from = div()
            .flex()
            .items_center()
            .gap(space::s8())
            .child(lead)
            .child(
                div()
                    .one_line()
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .child(begins.line),
            );
        let name = div()
            .lines(3)
            .step(text::heading())
            .text_color(look.ink.primary)
            .child(begins.name);
        let looks = matches!(self.companion.how, Some(How::Look));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::s16())
                .children(page.then(|| self.creature_waits(cx)).flatten())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::s6())
                        .child(from)
                        .child(name),
                )
                .map(|el| match looks {
                    true => el.child(self.looks_of_it(cx)),
                    false => el
                        .children(
                            page.then(|| div().flex().flex_col().children(self.of_the_page(cx))),
                        )
                        .child(div().flex().flex_col().children(offers)),
                })
                .into_any_element(),
        )
    }

    /// What it can do with the page in front, whatever that is about.
    fn of_the_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let offer =
            |id: &'static str, sign, words: &'static str| Offer::new(id, Lead::Sign(sign), words);
        let points = match self.points_here() {
            true => "Press a piece of the page…",
            false => "Ask about a piece of it",
        };
        let piece = offer("talk-piece", Sign::Pointer, points)
            .on_press(self.on_shell(cx, |s, w, cx| s.point_here(w, cx)));
        let looks = offer("talk-look", Sign::Palette, "Change how it looks")
            .on_press(self.on_shell(cx, |s, w, cx| s.turn_how(Some(How::Look), w, cx)));
        let does = offer("talk-do", Sign::Hand, "Do something on it for me")
            .on_press(self.on_shell(cx, |s, w, cx| s.turn_how(Some(How::Do), w, cx)));
        [piece, looks, does]
            .map(IntoElement::into_any_element)
            .into()
    }
}
