//! A piece of work as it lies on the canvas: what it says at the left and
//! what it did at the right, so that neither pushes the other about.

use gpui::prelude::FluentBuilder as _;
use zephium_host::cards::outside::protocol::{self as agent, grouped, ItemStatus};
use zephium_ui::parts::answer::{self as look, Scale};
use zephium_ui::parts::session::{Answered, Asked, ChangedFile, Changes, Head, Plate, Step, Steps};
use zephium_ui::parts::Turning;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text};

use super::asks::Reading;
use super::layer::{SessionIntent, SessionLayer, HIGH, WIDE};
use super::model::{File, Row};
use super::page::{fading, yours};
use super::*;

/// The words, and the room between them and what was done.
const SAID: f32 = 448.;
const GAP: f32 = 48.;
/// More letters than the words have room for.
const FITS: usize = 1600;
/// How high its head is, with the room under it.
const HEAD: f32 = 62.;

pub(super) fn sign_of(item: &agent::Item) -> Sign {
    use agent::Activity as A;
    match item.activity() {
        A::Searching => Sign::Search,
        A::Reading => Sign::Book,
        A::Editing(_) => Sign::Rename,
        A::Running => Sign::Play,
        A::Planning => Sign::Task,
        A::Delegating => Sign::Agent,
        A::Tool => Sign::Tune,
        A::Prompt | A::Thinking | A::Reply | A::Notice => Sign::Comment,
    }
}

/// How long something takes, once it is long enough to matter.
pub(super) fn lasted(ms: u64) -> SharedString {
    match ms / 1000 {
        0..=4 => SharedString::default(),
        s @ 5..=59 => format!("{s} s").into(),
        s => format!("{} min", s / 60).into(),
    }
}

impl Work {
    /// What it did in this turn, in at most five lines.
    pub(super) fn steps(&self, turning: Turning) -> Vec<Step> {
        let Some(turn) = self.turn() else {
            return vec![];
        };
        let lines = grouped(&self.items, turn);
        lines
            .into_iter()
            .filter_map(|line| {
                let all: Vec<_> = line
                    .entries
                    .iter()
                    .filter_map(|seq| self.items.iter().rfind(|i| i.seq == *seq))
                    .filter(|i| !self.is_asked(i))
                    .collect();
                let last = *all.last()?;
                if matches!(last.body, agent::ItemBody::Agent { .. }) {
                    return None;
                }
                let live = last.status == ItemStatus::Running && self.works();
                // What was changed is told by the files themselves.
                let edits = all
                    .iter()
                    .all(|i| matches!(i.activity(), agent::Activity::Editing(_)));
                if edits && !live && last.status != ItemStatus::Failed {
                    return None;
                }
                let end = match &last.body {
                    agent::ItemBody::Command {
                        duration_ms: Some(ms),
                        ..
                    } => lasted(*ms),
                    _ => self
                        .since
                        .get(&last.id)
                        .map_or_else(Default::default, |at| {
                            lasted(at.elapsed().as_millis() as u64)
                        }),
                };
                let words = match all.as_slice() {
                    [_] => self.did(last),
                    _ if live => self.did(last),
                    many => tally(many),
                };
                Some(Step {
                    sign: sign_of(last),
                    words: words.into(),
                    end,
                    now: live.then_some(turning),
                    failed: self.broke(last),
                    press: None,
                })
            })
            .collect()
    }
}

impl SessionLayer {
    /// How it is read now.
    fn reading(&self, card: CardId) -> Reading {
        match (&self.whole, self.distant) {
            (Some(whole), _) if whole.card == card => Reading::Whole,
            (_, Some(true)) => Reading::Far,
            _ => Reading::Near,
        }
    }

    /// What a digit answers: only what is in front, with all that it asks in
    /// sight.
    pub fn answered_by(&self, card: CardId, n: usize, cx: &gpui::App) -> Option<usize> {
        let whole = self.whole.as_ref().map(|w| w.card);
        let sight = match whole {
            Some(open) => open == card,
            None => {
                let (camera, view) = *self.frame.read(cx);
                let at = self.bounds(card).map(|b| camera.project(b, view));
                at.is_some_and(|at| at.overlaps(view))
            }
        };
        let choices = self.work(card)?.choices(self.reading(card));
        choices.get(n).filter(|_| sight).map(|c| c.at)
    }

    fn answers(&self, work: &Work, reading: Reading, cx: &mut Context<Self>) -> Vec<Answered> {
        let card = work.card;
        let keys = self.chosen == Some(card);
        let each = work.choices(reading).into_iter().enumerate();
        each.map(|(i, choice)| Answered {
            name: choice.name,
            note: choice.note,
            main: i == 0 && work.usual(),
            key: keys.then_some(i + 1),
            press: Some(self.tells(move || SessionIntent::Answer(card, choice.at), cx)),
        })
        .collect()
    }

    pub(super) fn asked(
        &self,
        work: &Work,
        whole: bool,
        scale: Scale,
        cx: &mut Context<Self>,
    ) -> Option<Asked> {
        let reading = match whole {
            true => Reading::Whole,
            false => Reading::Near,
        };
        let told = work.tells(reading)?;
        let card = work.card;
        let mut answers = self.answers(work, reading, cx);
        if told.more > 0 && !work.answered {
            answers = vec![Answered {
                name: "Look at all of it".into(),
                note: SharedString::default(),
                main: true,
                key: None,
                press: Some(self.tells(move || SessionIntent::Open(card), cx)),
            }];
        }
        Some(Asked {
            title: told.title,
            exact: told.exact,
            more: told.more,
            change: told.change,
            place: told.place,
            facts: told.facts,
            who: work.who.clone(),
            claims: told.claims,
            listed: told.listed,
            tall: whole.then(zephium_ui::tokens::size::peek),
            answers,
            own: None,
            scale,
        })
    }

    pub(super) fn changed(
        &self,
        work: &Work,
        files: &[File],
        most: usize,
        scale: Scale,
        cx: &mut Context<Self>,
    ) -> Changes {
        let card = work.card;
        let title = match files.len() {
            1 => "Changed one file".into(),
            n => format!("Changed {n} files").into(),
        };
        let rows = files.iter().enumerate().map(|(i, f)| ChangedFile {
            name: f.name(),
            folder: f.folder(),
            how: f.how,
            counts: f.counts,
            open: Some(self.tells(move || SessionIntent::File(card, i), cx)),
        });
        Changes {
            id: format!("changes-{card}").into(),
            title,
            files: rows.collect(),
            most,
            open: Some(self.tells(move || SessionIntent::Open(card), cx)),
            scale,
        }
    }

    pub(super) fn plate(
        &self,
        work: &Work,
        width: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = work.files();
        let counts = files.iter().map(|f| f.counts);
        let changes = counts.reduce(|a, b| a + b).filter(|c| !c.is_empty());
        let look = cx.look();
        let waits = work.request().is_some();
        let answers: Vec<_> = match width > zephium_ui::tokens::size::menu_wide() {
            true => {
                let each = self.answers(work, Reading::Far, cx).into_iter().enumerate();
                each.map(|(i, mut answer)| {
                    answer.note = SharedString::default();
                    answer.draw(i, &look, Scale(0.86)).into_any_element()
                })
                .collect()
            }
            false => vec![],
        };
        // It stands there in full, or not at all.
        let told = work.tells(Reading::Far);
        let told = told.filter(|t| t.more == 0 && !answers.is_empty());
        let (exact, facts) = told.map_or_else(Default::default, |t| (t.exact, t.facts));
        let plate = Plate {
            maker: work.maker,
            state: work.mark(self.turning),
            title: work.title.clone(),
            free: work.free(),
            files: match waits {
                true => SharedString::default(),
                false => several(&files),
            },
            now: match exact.is_empty() {
                true => work.now(),
                false => "Wants to run this".into(),
            },
            exact,
            facts,
            changes: changes.filter(|_| !waits),
            // What it wants has to be read. Any other keeps off its neighbour.
            width: match waits {
                true => width.max(zephium_ui::tokens::size::menu_choices()),
                false => width.max(zephium_ui::tokens::size::control_l() * 3.),
            },
            answers,
        };
        self.opens(work.card, "plate", plate, cx)
    }

    /// A press on it chooses it, two open it.
    fn opens(
        &self,
        card: CardId,
        name: &'static str,
        inside: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let el = div()
            .id(SharedString::from(format!("{name}-{card}")))
            .child(inside)
            .on_click(cx.listener(move |_, e: &gpui::ClickEvent, _, cx| {
                cx.emit(match e.click_count() {
                    2 => SessionIntent::Open(card),
                    _ => SessionIntent::Choose(card),
                });
            }));
        self.holds(card, el, cx).into_any_element()
    }

    /// What went wrong and the way on, in the place of a question.
    pub(super) fn trouble(
        &self,
        work: &Work,
        s: Scale,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use zephium_ui::parts::{Button, ButtonKind, ButtonSize};
        let look = cx.look();
        let card = work.card;
        if work.outlasted && !work.works() {
            let on = self.tells(move || SessionIntent::GoOn(card), cx);
            let words = format!(
                "{} waited a day for your answer and stopped. Nothing it asked for was done",
                work.who
            );
            let go = Button::new(("session-on", card_number(card)), "Go on")
                .size(ButtonSize::Small)
                .kind(ButtonKind::Main)
                .on_press(move |w, cx| on(w, cx));
            return Some(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(s.of(space::s8()))
                    .child(look::words(words, text::title(), 3, look.ink.primary, s))
                    .child(go)
                    .into_any_element(),
            );
        }
        let failure = work.failure()?;
        let on = self.tells(move || SessionIntent::GoOn(card), cx);
        // Something has to be put right first, and then it is tried again.
        let again = matches!(
            failure,
            agent::Failure::BelowFloor
                | agent::Failure::NotInstalled
                | agent::Failure::SignedOut
                | agent::Failure::FolderMissing
                | agent::Failure::BringsSetup
        );
        let name = if again { "Try again" } else { "Go on" };
        let mut ways = vec![Button::new(("session-on", card_number(card)), name)
            .size(ButtonSize::Small)
            .kind(ButtonKind::Main)
            .on_press(move |w, cx| on(w, cx))];
        // Where this one cannot, another one may.
        let blocked = matches!(
            failure,
            agent::Failure::UsageLimit { .. }
                | agent::Failure::SignedOut
                | agent::Failure::Overloaded
                | agent::Failure::BelowFloor
                | agent::Failure::NotInstalled
                | agent::Failure::BringsSetup
        );
        if blocked {
            for (i, other) in self.others.iter().enumerate() {
                let (maker, who) = super::model::known(other);
                if maker == work.maker {
                    continue;
                }
                let other = other.clone();
                let over = self.tells(move || SessionIntent::Over(card, other.clone()), cx);
                ways.push(
                    Button::new(("session-over", i), format!("Let {who} go on"))
                        .size(ButtonSize::Small)
                        .on_press(move |w, cx| over(w, cx)),
                );
            }
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(s.of(space::s8()))
                .child(look::words(
                    work.failed(failure),
                    text::title(),
                    3,
                    look.ink.primary,
                    s,
                ))
                .child(div().flex().gap(space::s6()).children(ways))
                .into_any_element(),
        )
    }

    /// The page it serves, until it lies beside it.
    fn serves(&self, work: &Work, s: Scale, cx: &mut Context<Self>) -> Option<AnyElement> {
        use zephium_ui::sign::Glyph;
        use zephium_ui::tokens::size;
        let port = work.serves.filter(|_| work.page.is_none())?;
        let look = cx.look();
        let card = work.card;
        let show = self.tells(move || SessionIntent::Serve(card), cx);
        Some(
            div()
                .id(("session-serves", card_number(card)))
                .role(gpui::Role::Button)
                .aria_label("Put its page on the canvas")
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(s.of(space::s8()))
                .h(s.of(size::control_l()))
                .px(s.of(space::s12()))
                .rounded_full()
                .bg(look.fill.quiet)
                .hover(|el| el.bg(look.fill.quiet_hover))
                .child(
                    Glyph::new(Sign::Page)
                        .size(s.of(size::icon_s()))
                        .color(look.ink.secondary),
                )
                .child(look::words(
                    "Show the page it made",
                    text::body(),
                    1,
                    look.ink.primary,
                    s,
                ))
                .child(look::words(
                    format!("localhost:{port}"),
                    text::small(),
                    1,
                    look.ink.tertiary,
                    s,
                ))
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    show(w, cx);
                })
                .into_any_element(),
        )
    }

    pub(super) fn near(
        &mut self,
        work: &mut Work,
        s: Scale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let page = self.page(s, Default::default(), cx);
        let head = Head {
            whole: false,
            maker: work.maker,
            state: work.mark(self.turning),
            title: work.title.clone(),
            free: work.free(),
            about: work.about(self.chosen == Some(work.card)),
            end: None,
            scale: s,
        };
        let room = HIGH - HEAD;
        // Its name is often what was asked, and once is enough.
        let asked = work
            .asked()
            .filter(|(words, _)| words.trim() != work.title.trim())
            .map(|(words, _)| page.asked(words, 2));
        let said = work.said().map(|i| (i.id.clone(), i.seq));
        let said = said.and_then(|(id, seq)| {
            let seen = work.seen(&id)?.first(FITS);
            Some(page.message(seq, &seen, text::lead()))
        });
        let high = self.high.entry(work.card).or_default().clone();
        let (long, has) = high.get();
        // What it asks and what went wrong are always there in full. Its
        // words give way to them.
        let below = self
            .asked(work, false, s, cx)
            .map(IntoElement::into_any_element)
            .or_else(|| self.trouble(work, s, cx));
        let words = div()
            .w(s.at(SAID))
            .h(s.at(room))
            .flex()
            .flex_col()
            .gap(s.of(space::s16()))
            .child(
                div()
                    .relative()
                    .flex_initial()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .gap(s.of(space::s12()))
                            .children(asked)
                            .children(said)
                            .children(work.taken_back().then(|| page.asked(BACK, 2)))
                            .child(noted(high.clone(), s.0, true)),
                    )
                    .child(noted(high, s.0, false))
                    .when(long > has + 1., |el| {
                        el.child(fading(s.at(56.), &look, false))
                    }),
            )
            .children(below.map(|el| div().flex_none().child(el)));
        let files = work.files();
        let steps = work.steps(self.turning);
        let serves = self.serves(work, s, cx);
        let did = div()
            .w(s.at(WIDE - SAID - GAP))
            // Its first line stands level with the first words.
            .mt(s.at(-3.))
            .flex()
            .flex_col()
            .gap(s.of(space::s16()))
            .when(!steps.is_empty(), |el| {
                el.child(Steps {
                    id: format!("steps-{}", work.card).into(),
                    steps,
                    scale: s,
                })
            })
            .when(!files.is_empty(), |el| {
                el.child(self.changed(work, &files, 5, s, cx))
            })
            .children(serves)
            .children(self.next(work, s, cx));
        let _ = window;
        let body = div()
            .w(s.at(WIDE))
            .flex()
            .flex_col()
            .child(div().h(s.at(HEAD)).child(head))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(s.at(GAP))
                    .child(words)
                    .child(did),
            );
        self.opens(work.card, "work", body, cx)
    }

    /// One row of the talk, laid out only while it is in sight.
    pub(super) fn row(&self, n: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let whole = self.whole.as_ref()?;
        let work = self.work(whole.card)?;
        let (row, before) = (whole.talk.get(n)?, whole.talk.before(n));
        let page = &self.page(Scale(1.), self.marks.row(n), cx);
        let item = |n: usize| work.items.get(n);
        let asked = |words: &str| {
            let words = words.trim().to_owned();
            let words = look::words(
                words,
                text::reading(),
                12,
                page.look.ink.primary,
                page.scale,
            );
            div()
                .flex()
                .justify_end()
                .pl(size::control_s())
                .child(yours(words, None, &page.look).flex_shrink_1().min_w_0())
        };
        let drawn = match row {
            Row::Brings => {
                let words = format!(
                    "This project brings a setup of its own for {}. Its servers and hooks stay off.",
                    work.who
                );
                page.asked(&words, 2).into_any_element()
            }
            Row::Asked(n) => match &item(n)?.body {
                agent::ItemBody::User { text, .. } => asked(text).into_any_element(),
                _ => return None,
            },
            Row::Sending => asked(work.sending.as_ref()?).into_any_element(),
            Row::Said(n, part) => {
                let item = item(n)?;
                page.part(item.seq, part, &work.seen(&item.id)?)?
            }
            Row::Did(first, last) => {
                let items = work.stretch(first, last);
                let first = items.first()?.seq;
                let mut step = work.together(&items, self.turning);
                step.press = Some(self.unfolds(first, cx));
                div()
                    .flex()
                    .flex_col()
                    .child(steps(first, vec![step], page.scale))
                    .when(whole.opened.contains(&first), |el| {
                        el.child(self.each(work, &items, page))
                    })
                    .into_any_element()
            }
            Row::Plan(n) => match &item(n)?.body {
                agent::ItemBody::Plan { entries } => plan(entries, page).into_any_element(),
                _ => return None,
            },
            Row::Notice(n) => match &item(n)?.body {
                agent::ItemBody::Notice { text, .. } => page.asked(text, 3).into_any_element(),
                _ => return None,
            },
            Row::Undone(_) => page.asked(BACK, 2).into_any_element(),
            Row::Asks => div()
                .flex()
                .flex_col()
                .gap(space::s16())
                .children(self.asked(work, true, page.scale, cx))
                .children(self.trouble(work, page.scale, cx))
                .into_any_element(),
            Row::After => {
                let calm = self.trouble(work, page.scale, cx).is_none();
                div()
                    .flex()
                    .flex_col()
                    .gap(space::s16())
                    .children(self.after(work, cx).filter(|_| calm))
                    .children(self.next(work, page.scale, cx))
                    .into_any_element()
            }
            Row::Foot => div().h(whole.foot).into_any_element(),
        };
        // What was asked begins something. The parts of one message know
        // their own room.
        let gap = match (before, row) {
            (None, _) => space::s8(),
            (Some(Row::Said(a, _)), Row::Said(b, _)) if a == b => px(0.),
            (_, Row::Asked(_) | Row::Sending) => space::s32(),
            (_, Row::Foot) => px(0.),
            _ => space::s16(),
        };
        Some(div().pt(gap).child(drawn).into_any_element())
    }
}

/// It stands where it happened, after what was said about it.
const BACK: &str = "You took back what it changed here. The files are as they were before.";

/// A card as a number, for what lies on it.
fn card_number(card: CardId) -> u64 {
    let bytes = card.bytes();
    bytes
        .iter()
        .fold(0, |n: u64, b| n.rotate_left(8) ^ u64::from(*b))
}

fn steps(id: u64, steps: Vec<Step>, scale: Scale) -> Steps {
    Steps {
        id: format!("did-{id}").into(),
        steps,
        scale,
    }
}

/// So much of what a command wrote is shown, from its end.
const WROTE: usize = 16;

impl SessionLayer {
    fn unfolds(&self, first: u64, cx: &mut Context<Self>) -> zephium_ui::parts::Handler {
        let layer = cx.weak_entity();
        std::rc::Rc::new(move |_, cx| {
            let _ = layer.update(cx, |this, cx| {
                if let Some(whole) = &mut this.whole {
                    whole.unfold(first);
                    cx.notify();
                }
            });
        })
    }

    /// Everything of one stretch, each with what came of it.
    fn each(&self, work: &Work, items: &[&agent::Item], page: &super::page::Page) -> gpui::Div {
        let (look, s) = (&page.look, page.scale);
        let rows = items.iter().map(|item| {
            let step = work.together(&[*item], self.turning);
            let wrote = match &item.body {
                agent::ItemBody::Command {
                    command,
                    output_tail,
                    ..
                } => {
                    let lines: Vec<&str> = output_tail.trim_end().lines().collect();
                    let from = lines.len().saturating_sub(WROTE);
                    let inner = zephium_host::cards::outside::asks::inner(command);
                    let command = inner.as_ref().unwrap_or(command);
                    let mut shown = vec![format!("$ {command}")];
                    shown.extend(lines[from..].iter().map(|l| (*l).to_owned()));
                    Some(shown.join("\n"))
                }
                _ => None,
            };
            div()
                .flex()
                .flex_col()
                .child(steps(item.seq, vec![step], s))
                .children(wrote.map(|wrote| zephium_ui::parts::answer::Snippet {
                    id: item.seq as u16,
                    language: SharedString::default(),
                    words: wrote.into(),
                    wraps: true,
                    scale: s,
                }))
        });
        div()
            .flex()
            .flex_col()
            .ml(s.at(7.))
            .pl(s.at(17.))
            .border_l_1()
            .border_color(look.link)
            .children(rows)
    }

    /// What can be done with a turn that is over.
    pub(super) fn after(&self, work: &Work, cx: &mut Context<Self>) -> Option<AnyElement> {
        use zephium_ui::parts::{Button, ButtonSize};
        if work.works() || work.request().is_some() {
            return None;
        }
        let said = match work.said().map(|i| &i.body) {
            Some(agent::ItemBody::Agent { markdown }) => markdown.clone(),
            _ => return None,
        };
        let card = work.card;
        let copy = self.tells(move || SessionIntent::Copy(said.clone()), cx);
        let back = self.tells(move || SessionIntent::Undo(card), cx);
        let mut row = div().flex().items_center().ml(-space::s6()).child(
            Button::icon("session-copy", Sign::Copy, "Copy")
                .size(ButtonSize::Small)
                .on_press(move |w, cx| copy(w, cx)),
        );
        if work.undoes {
            row = row.child(
                Button::icon(
                    "session-undo",
                    Sign::Reload,
                    "Take back what it changed just now",
                )
                .size(ButtonSize::Small)
                .on_press(move |w, cx| back(w, cx)),
            );
        }
        if !work.files().is_empty() {
            for (i, other) in self.others.iter().enumerate() {
                let (maker, who) = super::model::known(other);
                if maker == work.maker {
                    continue;
                }
                let other = other.clone();
                let over = self.tells(move || SessionIntent::Over(card, other.clone()), cx);
                row = row.child(
                    Button::icon(
                        ("session-second", i),
                        Sign::Agent,
                        format!("Let {who} look over it"),
                    )
                    .maker(maker)
                    .size(ButtonSize::Small)
                    .on_press(move |w, cx| over(w, cx)),
                );
            }
        }
        Some(row.into_any_element())
    }
}

fn plan(entries: &[agent::PlanEntry], page: &super::page::Page) -> gpui::Div {
    use zephium_ui::parts::{RunMark, RunState};
    use zephium_ui::sign::Glyph;
    use zephium_ui::tokens::size;
    let (look, s) = (&page.look, page.scale);
    div()
        .flex()
        .flex_col()
        .gap(s.of(space::s4()))
        .children(entries.iter().map(|entry| {
            let (mark, ink) = match entry.status {
                agent::PlanStatus::Completed => (
                    Glyph::new(Sign::Tick)
                        .size(s.of(size::mark()))
                        .color(look.ink.tertiary)
                        .into_any_element(),
                    look.ink.secondary,
                ),
                agent::PlanStatus::InProgress => (
                    RunMark::new(RunState::Working(Turning::Going))
                        .size(s.of(size::mark()))
                        .into_any_element(),
                    look.ink.primary,
                ),
                agent::PlanStatus::Pending => (
                    div()
                        .size(s.of(size::mark()))
                        .rounded_full()
                        .border(s.at(1.25))
                        .border_color(look.check_line())
                        .into_any_element(),
                    look.ink.primary,
                ),
            };
            div()
                .flex()
                .items_center()
                .gap(s.of(space::s8()))
                .child(mark)
                .child(div().flex_1().min_w_0().child(look::words(
                    entry.text.clone(),
                    text::body(),
                    2,
                    ink,
                    s,
                )))
        }))
}

impl Work {
    /// It did not work, and not because the person said no or nothing was found.
    fn broke(&self, item: &agent::Item) -> bool {
        item.status == ItemStatus::Failed && !self.refused.contains(&item.id) && !peeks(item)
    }

    /// What was done between two things it said, in one line.
    pub(super) fn together(&self, items: &[&agent::Item], turning: Turning) -> Step {
        let live = self.works()
            && items
                .last()
                .is_some_and(|i| i.status == ItemStatus::Running);
        // One that failed on the way, and it went on, is no news here.
        let failed = items.last().is_some_and(|i| self.broke(i));
        let words = match (live, items) {
            (true, [.., last]) => self.did(last),
            (_, [one]) => self.did(one),
            _ => tally(items),
        };
        Step {
            sign: items.last().map_or(Sign::Play, |i| sign_of(i)),
            words: words.into(),
            end: match items.len() {
                0 | 1 => SharedString::default(),
                n => format!("{n} steps").into(),
            },
            now: live.then_some(turning),
            failed: failed && !live,
            press: None,
        }
    }
}

/// A command that only looks.
fn peeks(item: &agent::Item) -> bool {
    item.status != ItemStatus::Declined
        && matches!(&item.body, agent::ItemBody::Command { command, .. }
            if super::model::looks(command))
}

/// "Read 6 files, changed 2 and ran 3 commands".
fn tally(items: &[&agent::Item]) -> String {
    use agent::Activity as A;
    let count = |of: fn(&A) -> bool| items.iter().filter(|i| of(&i.activity())).count();
    let changed: HashSet<&str> = items
        .iter()
        .filter_map(|i| match &i.body {
            agent::ItemBody::FileChange { files } => Some(files),
            _ => None,
        })
        .flatten()
        .map(|f| f.path.as_str())
        .collect();
    let count_of = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(one.to_owned()),
        n => Some(many.replace("{}", &n.to_string())),
    };
    let parts: Vec<String> = [
        count_of(
            count(|a| matches!(a, A::Reading)),
            "read a file",
            "read {} files",
        ),
        count_of(
            count(|a| matches!(a, A::Searching)),
            "searched once",
            "searched {} times",
        ),
        count_of(
            items.iter().any(|i| peeks(i)).into(),
            "looked through the files",
            "",
        ),
        count_of(changed.len(), "changed a file", "changed {} files"),
        count_of(
            items
                .iter()
                .filter(|i| matches!(i.activity(), A::Running) && !peeks(i))
                .count(),
            "ran a command",
            "ran {} commands",
        ),
        count_of(
            count(|a| matches!(a, A::Tool | A::Delegating | A::Planning)),
            "used a tool",
            "used {} tools",
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    let all = match parts.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => "worked on it".into(),
    };
    let mut letters = all.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// Remembers how high the words are, or the room they got, in canvas units.
fn noted(
    high: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    zoom: f32,
    words: bool,
) -> impl IntoElement {
    gpui::canvas(
        move |bounds, window, _| {
            let now = f32::from(bounds.size.height) / zoom;
            let (long, has) = high.get();
            let was = if words { long } else { has };
            high.set(if words { (now, has) } else { (long, now) });
            if (was - now).abs() > 1. {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| (),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The files it changed in a few words, the newest first.
fn several(files: &[File]) -> SharedString {
    let mut names = files.iter().rev().map(|f| f.name().to_string());
    let first: Vec<_> = names.by_ref().take(2).collect();
    match names.count() {
        0 => first.join(", ").into(),
        more => format!("{} and {more} more", first.join(", ")).into(),
    }
}
