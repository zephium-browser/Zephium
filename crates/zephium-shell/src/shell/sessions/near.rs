//! A piece of work as it lies on the canvas: what it says at the left and
//! what it did at the right, so that neither pushes the other about.

use gpui::prelude::FluentBuilder as _;
use zephium_host::cards::outside::protocol::{self as agent, grouped, ItemStatus};
use zephium_ui::parts::answer::{self as look, Scale};
use zephium_ui::parts::session::{
    Answered, Asked, ChangedFile, Changes, DiffLines, Head, Plate, Step, Steps,
};
use zephium_ui::parts::Turning;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text};

use super::asks::Reading;
use super::layer::{SessionIntent, SessionLayer, HIGH, WIDE};
use super::model::{Checked, Copy, File, Row};
use super::page::{fading, yours};
use super::*;

/// The words, and the room between them and what was done or the page it
/// makes.
pub(in crate::shell) const SAID: f32 = 376.;
pub(in crate::shell) const GAP: f32 = 32.;
/// So many lines of a change stand on the canvas.
const LINES: usize = 7;
/// More letters than the words have room for.
const FITS: usize = 1600;
/// How high its head is, with the room under it.
const HEAD: f32 = 62.;
/// So much of a name fits in one line over the words alone.
const NAME: usize = 28;

pub(super) fn sign_of(item: &agent::Item) -> Sign {
    use agent::Activity as A;
    match item.activity() {
        A::Searching => Sign::Search,
        A::Reading => Sign::Book,
        A::Editing(_) => Sign::Rename,
        A::Running => Sign::Play,
        A::Planning => Sign::Task,
        A::Delegating => Sign::Agent,
        A::Tool if at_ours(item) => Sign::Note,
        A::Tool => Sign::Tune,
        A::Prompt | A::Thinking | A::Reply | A::Notice => Sign::Comment,
    }
}

/// It did this with a thing here, and not in its own window.
fn at_ours(item: &agent::Item) -> bool {
    matches!(&item.body, agent::ItemBody::Tool { server: Some(server), .. }
        if server == super::visits::HERE)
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
        let turn = self.turn();
        let lines = turn.map(|turn| grouped(&self.items, turn));
        let lines = lines.unwrap_or_default();
        let lines = lines.into_iter().filter_map(|line| {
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
        });
        let mut all: Vec<_> = lines.collect();
        // Something always says that it goes on. Words that come do so too.
        let writes = self
            .items
            .last()
            .is_some_and(|i| i.status == ItemStatus::Running);
        if self.works() && !writes && !all.iter().any(|s| s.now.is_some()) {
            let words = match (&self.state, &self.copy) {
                _ if self.reads == 1 => "Reading the page".into(),
                _ if self.reads > 1 => format!("Reading {} pages", self.reads),
                (_, Copy::Making) => format!("Making its own copy of {}", self.folder),
                (agent::State::Starting(_), _) => "Starting".into(),
                (agent::State::Stopping, _) => "Stopping".into(),
                _ => "Thinking".into(),
            };
            all.push(Step {
                sign: Sign::Comment,
                words: words.into(),
                end: SharedString::default(),
                now: Some(turning),
                failed: false,
                press: None,
            });
        }
        all
    }
}

/// Where what it changed can go from here: into the folder, or out again.
pub(in crate::shell) fn way(work: &Work) -> Option<(&'static str, SessionIntent)> {
    let card = work.card;
    if work.works() || work.request().is_some() || work.files().is_empty() {
        return None;
    }
    match &work.copy {
        Copy::Apart => Some(("Bring it in", SessionIntent::Join(card))),
        Copy::Held(_) => Some(("Try again", SessionIntent::Join(card))),
        Copy::In => Some(("Take it back", SessionIntent::Part(card))),
        Copy::None if work.undoes => Some(("Take it back", SessionIntent::Undo(card))),
        Copy::Joining | Copy::Making | Copy::None => None,
    }
}

fn only_named(title: &str) -> String {
    format!("It knows only the name of “{title}”")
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
                press: Some(self.tells(move || SessionIntent::Look(card), cx)),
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
        let over = !work.works() && work.request().is_none();
        let lines = work.gist(files, LINES).filter(|_| over);
        let title = match files.len() {
            n if n <= most => SharedString::default(),
            n => format!("Changed {n} files").into(),
        };
        // The one whose lines are shown stands right over them.
        let of = lines.as_ref().map(|(at, _)| *at);
        let mut order: Vec<_> = files.iter().enumerate().take(most).collect();
        order.sort_by_key(|(i, _)| Some(*i) == of);
        let rows = order.into_iter().map(|(i, f)| ChangedFile {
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
            lines: lines.map(|(at, lines)| DiffLines {
                language: files[at].language(),
                lines,
                across: px(0.),
                few: true,
                scale,
            }),
            foot: self.stands(work, scale, cx).filter(|_| over),
            open: Some(self.tells(move || SessionIntent::Open(card), cx)),
            scale,
        }
    }

    /// What was checked, or how it stands with the folder.
    fn checks(
        &self,
        work: &Work,
        look: &zephium_ui::tokens::Look,
    ) -> (Sign, gpui::Hsla, SharedString) {
        match (&work.copy, work.checked()) {
            (Copy::Held(why), _) => (Sign::Wrong, look.status.wait.text, why.clone()),
            (Copy::In, _) => (
                Sign::Tick,
                look.status.good.text,
                format!("It is in {} now", work.folder).into(),
            ),
            (_, Checked::Failed(bad)) => (Sign::Wrong, look.status.bad.text, bad.into()),
            (_, Checked::Passed(good)) => (Sign::Tick, look.status.good.text, good.into()),
            (_, Checked::Ran(ran)) => (Sign::Play, look.ink.tertiary, ran.into()),
            // A page is looked at, not checked.
            (_, Checked::Not) if work.page.is_some() || work.files().iter().any(File::shows) => {
                (Sign::Page, look.ink.tertiary, SharedString::default())
            }
            (_, Checked::Not) => (
                Sign::Comment,
                look.ink.tertiary,
                "Nothing was checked after the last change".into(),
            ),
        }
    }

    /// The way of what it changed into the folder, or out of it again.
    fn way(&self, work: &Work, cx: &mut Context<Self>) -> Option<Answered> {
        let (name, does) = way(work)?;
        Some(Answered {
            name: name.into(),
            note: SharedString::default(),
            main: work.copy == Copy::Apart && !matches!(work.checked(), Checked::Failed(_)),
            key: None,
            press: Some(self.tells(move || does.clone(), cx)),
        })
    }

    /// What was checked, and the way into the folder and back.
    fn stands(&self, work: &Work, s: Scale, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let (sign, ink, says) = self.checks(work, &look);
        let way = self.way(work, cx);
        if says.is_empty() && way.is_none() {
            return None;
        }
        Some(
            div()
                .flex()
                .items_center()
                .gap(s.of(space::s8()))
                .min_h(s.of(size::control_m()))
                .pl(s.of(space::s8()))
                .pt(s.of(space::s4()))
                .when(!says.is_empty(), |el| {
                    el.child(
                        zephium_ui::sign::Glyph::new(sign)
                            .size(s.of(size::icon_s()))
                            .color(ink),
                    )
                })
                .child(div().flex_1().min_w_0().child(look::words(
                    says,
                    text::small(),
                    2,
                    look.ink.secondary,
                    s,
                )))
                .children(way.map(|way| way.draw(0, &look, Scale(s.0 * 0.875))))
                .into_any_element(),
        )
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
        let over = !work.works() && !waits && !files.is_empty();
        let narrow = work.beside;
        // A page it could not read is told of while it can still help.
        let blind = work.unread.iter().find(|u| !u.reads);
        let blind = blind.filter(|_| work.works() && !waits);
        let answers: Vec<_> = match narrow || width > zephium_ui::tokens::size::menu_wide() {
            true if blind.is_some() => {
                let lets = blind.map(|one| self.lets_read(work.card, one.page, cx));
                let lets = lets.map(|l| l.draw(0, &look, Scale(0.86)).into_any_element());
                lets.into_iter().collect()
            }
            true if over => {
                let way = self.way(work, cx).into_iter();
                way.map(|w| w.draw(0, &look, Scale(0.86)).into_any_element())
                    .collect()
            }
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
                true => match blind {
                    Some(one) => only_named(&one.title).into(),
                    None => work.came().unwrap_or_else(|| work.now()),
                },
                false => "Wants to run this".into(),
            },
            exact,
            facts,
            checked: over.then(|| self.checks(work, &look)),
            changes: changes.filter(|_| !waits),
            // What it wants has to be read. Any other keeps off its neighbour.
            width: match (waits, narrow) {
                (_, true) => width.max(zephium_ui::tokens::size::control_l() * 2.),
                (true, _) => width.max(zephium_ui::tokens::size::menu_choices()),
                _ => width.max(zephium_ui::tokens::size::control_l() * 3.),
            },
            narrow,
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
        // Only its own window can start it again.
        if work.visitor {
            let words = work.failed(failure);
            return Some(
                look::words(words, text::small(), 2, look.ink.secondary, s).into_any_element(),
            );
        }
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

    fn lets_read(&self, card: CardId, page: CardId, cx: &mut Context<Self>) -> Answered {
        Answered {
            name: "Let it read this page".into(),
            note: SharedString::default(),
            main: false,
            key: None,
            press: Some(self.tells(move || SessionIntent::LetRead(card, page), cx)),
        }
    }

    /// Pages it knows by name only, each with the press that lets it read.
    fn unread(&self, work: &Work, s: Scale, cx: &mut Context<Self>) -> Option<AnyElement> {
        /// More are too many to be asked about one by one.
        const FEW: usize = 3;
        let look = cx.look();
        let card = work.card;
        let rows = work.unread.iter().take(FEW).enumerate().map(|(i, one)| {
            let page = one.page;
            let words = match one.reads {
                true => format!("Reading “{}”", one.title),
                false => only_named(&one.title),
            };
            let lets = (!one.reads).then(|| {
                let answer = self.lets_read(card, page, cx);
                answer.draw(i, &look, Scale(s.0 * 0.875))
            });
            div()
                .flex()
                .items_center()
                .gap(s.of(space::s12()))
                .child(div().flex_1().min_w_0().child(look::words(
                    words,
                    text::small(),
                    2,
                    look.ink.secondary,
                    s,
                )))
                .children(lets)
        });
        let rows: Vec<_> = rows.collect();
        (!rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(s.of(space::s8()))
                .children(rows)
                .into_any_element()
        })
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
            // A long name has two lines where it has only half of the width.
            whole: work.beside && work.title.chars().count() > NAME,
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
            .filter(|(words, _)| !(work.first_turn() && super::given::only_points(words)))
            .map(|(words, _)| super::given::beyond(words, &work.title))
            .filter(|words| !words.is_empty())
            .map(|words| page.asked(words, 2));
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
        // In a column, what it asks takes the place of what it did so far.
        let asks = work.beside && below.is_some();
        let words = div()
            .flex_none()
            .w(s.at(SAID))
            .map(|el| match work.beside {
                true if asks => el,
                true => el.max_h(s.at(room - 120.)),
                false => el.h(s.at(room)),
            })
            .flex()
            .flex_col()
            .gap(s.of(space::s16()))
            .child(
                div()
                    .relative()
                    .flex_initial()
                    .min_h_0()
                    .when(asks, |el| el.max_h(s.at(88.)))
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
        let over = !work.works() && work.request().is_none();
        // What came of it takes the place of how it came about.
        let mut steps = match over && !files.is_empty() {
            true => vec![],
            false => work.steps(self.turning),
        };
        if work.beside {
            steps.retain(|s| s.now.is_some());
        }
        let serves = self.serves(work, s, cx);
        let beside = work.beside;
        let wide = if beside { SAID } else { WIDE };
        let did = div()
            .flex_none()
            .w(s.at(if beside { SAID } else { WIDE - SAID - GAP }))
            // Its first line stands level with the first words.
            .when(!beside, |el| el.mt(s.at(-3.)))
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
            // Once it is done, nothing hangs on what it did not read.
            .children((!over).then(|| self.unread(work, s, cx)).flatten())
            .when(!files.is_empty(), |el| {
                el.child(self.changed(work, &files, 5, s, cx))
            })
            .children(serves)
            .children(self.next(work, s, cx));
        let _ = window;
        let body = div()
            .w(s.at(wide))
            .flex()
            .flex_col()
            .child(div().h(s.at(HEAD)).child(head))
            .child(
                div()
                    .flex()
                    .map(|el| match beside {
                        true => el.flex_col().gap(s.of(space::s16())),
                        false => el.items_start().gap(s.at(GAP)),
                    })
                    .child(words)
                    .when(!asks, |el| el.child(did)),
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
                page.part(item.seq, part, &work.seen(&item.id)?, Clone::clone)?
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
        use zephium_ui::parts::{Button, ButtonKind, ButtonSize};
        if work.works() || work.request().is_some() {
            return None;
        }
        let said = match work.said().map(|i| &i.body) {
            Some(agent::ItemBody::Agent { markdown }) => markdown.clone(),
            _ => return None,
        };
        let card = work.card;
        let copy = self.tells(move || SessionIntent::Copy(said.clone()), cx);
        let mut row = div().flex().items_center().ml(-space::s6());
        if let Some((name, does)) = way(work) {
            let main = work.copy == Copy::Apart;
            let does = self.tells(move || does.clone(), cx);
            row = row.child(
                Button::new("session-way", name)
                    .size(ButtonSize::Small)
                    .kind(match main {
                        true => ButtonKind::Main,
                        false => ButtonKind::Usual,
                    })
                    .on_press(move |w, cx| does(w, cx)),
            );
        }
        row = row.child(
            Button::icon("session-copy", Sign::Copy, "Copy")
                .size(ButtonSize::Small)
                .on_press(move |w, cx| copy(w, cx)),
        );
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

/// What it read is a page, and no file.
fn reads_page(item: &agent::Item) -> bool {
    matches!(&item.body, agent::ItemBody::Tool { name, .. }
        if name.eq_ignore_ascii_case("webfetch"))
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
    let pages = items.iter().filter(|i| reads_page(i)).count();
    let parts: Vec<String> = [
        count_of(pages, "read a page", "read {} pages"),
        count_of(
            count(|a| matches!(a, A::Reading)) - pages,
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
