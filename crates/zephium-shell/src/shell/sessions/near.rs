//! A piece of work as it lies on the canvas: what it says at the left and
//! what it did at the right, so that neither pushes the other about.

use gpui::prelude::FluentBuilder as _;
use zephium_host::cards::outside::protocol::{self as agent, grouped, ItemStatus, RequestKind};
use zephium_ui::parts::answer::{self as look, Scale};
use zephium_ui::parts::session::{Answered, Asked, ChangedFile, Changes, Head, Plate, Step, Steps};
use zephium_ui::parts::Turning;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{space, text};

use super::layer::{SessionIntent, SessionLayer, HIGH, WIDE};
use super::model::{said, File, Stretch};
use super::words::fading;
use super::*;

/// The words, and the room between them and what was done.
const SAID: f32 = 448.;
const GAP: f32 = 48.;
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
                    .collect();
                let last = *all.last()?;
                if matches!(last.body, agent::ItemBody::Agent { .. }) {
                    return None;
                }
                let live = last.status == ItemStatus::Running && self.works();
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
                    [_] => said(last),
                    _ if live => said(last),
                    many => tally(many),
                };
                Some(Step {
                    sign: sign_of(last),
                    words: words.into(),
                    end,
                    now: live.then_some(turning),
                    failed: last.status == ItemStatus::Failed,
                    press: None,
                })
            })
            .collect()
    }

    pub(super) fn asks(&self) -> Option<(SharedString, SharedString, SharedString, SharedString)> {
        let request = self.request.as_ref()?;
        let plain = |s: &Option<String>| SharedString::from(s.clone().unwrap_or_default());
        Some(match &request.kind {
            RequestKind::Command {
                command,
                cwd,
                reason,
            } => (
                "May I run this?".into(),
                plain(reason),
                command.clone().into(),
                format!("in {}", cwd.rsplit('/').next().unwrap_or(cwd)).into(),
            ),
            RequestKind::Edit { files, reason, .. } => (
                "May I change this?".into(),
                plain(reason),
                files.join("\n").into(),
                SharedString::default(),
            ),
            RequestKind::Question { questions } => {
                let first = questions.get(self.picks.len());
                (
                    first.map(|q| q.text.clone()).unwrap_or_default().into(),
                    SharedString::default(),
                    SharedString::default(),
                    SharedString::default(),
                )
            }
            RequestKind::Permission { summary } => (
                "May I do this?".into(),
                SharedString::default(),
                summary.clone().into(),
                SharedString::default(),
            ),
            RequestKind::Tool { title, input, .. } => (
                title.clone().into(),
                SharedString::default(),
                input.clone().into(),
                SharedString::default(),
            ),
            RequestKind::Plan { .. } => (
                "Shall I do it like this?".into(),
                SharedString::default(),
                SharedString::default(),
                SharedString::default(),
            ),
            RequestKind::Elicitation { message } => (
                message.clone().into(),
                SharedString::default(),
                SharedString::default(),
                SharedString::default(),
            ),
        })
    }

    /// How many choices it offers right now.
    pub fn offers(&self) -> usize {
        match self.answered {
            true => 0,
            false => self.choices().len(),
        }
    }

    /// Its own choices, in its own words.
    fn choices(&self) -> Vec<(SharedString, SharedString)> {
        let Some(request) = &self.request else {
            return vec![];
        };
        if let RequestKind::Question { questions } = &request.kind
            && let Some(one) = questions.get(self.picks.len())
        {
            let each = one.options.iter();
            return each
                .map(|o| {
                    let note = o.description.clone().unwrap_or_default();
                    (o.label.clone().into(), note.into())
                })
                .collect();
        }
        let each = request.options.iter();
        each.map(|o| (o.label.clone().into(), SharedString::default()))
            .collect()
    }
}

impl SessionLayer {
    pub(super) fn answers(&self, work: &Work, cx: &mut Context<Self>) -> Vec<Answered> {
        let card = work.card;
        let each = work.choices().into_iter().enumerate();
        each.map(|(i, (name, note))| Answered {
            name,
            note,
            main: i == 0,
            press: Some(self.tells(move || SessionIntent::Answer(card, i), cx)),
        })
        .collect()
    }

    pub(super) fn asked(&self, work: &Work, scale: Scale, cx: &mut Context<Self>) -> Option<Asked> {
        let (title, why, exact, place) = work.asks()?;
        Some(Asked {
            title,
            why,
            exact,
            place,
            answers: match work.answered {
                true => vec![],
                false => self.answers(work, cx),
            },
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
        let waits = work.request.is_some();
        let answers = match waits && width > px(240.) {
            true => {
                let few = self.answers(work, cx).into_iter().take(3).enumerate();
                few.map(|(i, a)| a.draw(i + 1, &look, Scale(0.86)).into_any_element())
                    .collect()
            }
            false => vec![],
        };
        let plate = Plate {
            maker: work.maker,
            state: work.mark(self.turning),
            title: work.title.clone(),
            now: work.now(),
            changes: changes.filter(|_| !waits),
            width: width.max(px(200.)),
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
        let failure = work.failure()?;
        let look = cx.look();
        let card = work.card;
        let on = self.tells(move || SessionIntent::GoOn(card), cx);
        let mut ways = vec![Button::new(("session-on", card_number(card)), "Go on")
            .size(ButtonSize::Small)
            .kind(ButtonKind::Main)
            .on_press(move |w, cx| on(w, cx))];
        // Where this one cannot, another one may.
        let blocked = matches!(
            failure,
            agent::Failure::UsageLimit { .. }
                | agent::Failure::SignedOut
                | agent::Failure::Overloaded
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
                    format!(":{port}"),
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
        #[cfg(test)]
        if self.column {
            return self.near_column(work, s, cx);
        }
        let look = cx.look();
        let page = self.page(work.card, s, cx);
        let head = Head {
            maker: work.maker,
            state: work.mark(self.turning),
            title: work.title.clone(),
            about: work.about(self.chosen == Some(work.card)),
            end: None,
            scale: s,
        };
        let room = HIGH - HEAD;
        let asked = work.asked().map(|(words, _)| page.asked(words, 2));
        let said = work.said().map(|i| (i.id.clone(), i.seq));
        let said = said.map(|(id, seq)| {
            let sections = work.sections(&id);
            page.message(seq, &sections, text::lead())
        });
        let high = self.high.entry(work.card).or_default().clone();
        let (long, has) = high.get();
        // What it asks and what went wrong are always there in full. Its
        // words give way to them.
        let below = self
            .asked(work, s, cx)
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
            .children(serves);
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

    /// The other answer: everything in its order, the newest at the foot.
    #[cfg(test)]
    fn near_column(&mut self, work: &mut Work, s: Scale, cx: &mut Context<Self>) -> AnyElement {
        const COLUMN: f32 = 520.;
        let look = cx.look();
        let page = self.page(work.card, s, cx);
        let head = Head {
            maker: work.maker,
            state: work.mark(self.turning),
            title: work.title.clone(),
            about: work.about(self.chosen == Some(work.card)),
            end: None,
            scale: s,
        };
        let column = div()
            .absolute()
            .bottom_0()
            .left(s.at(18.))
            .w(s.at(COLUMN - 18.))
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .children(self.told(work, &page, None, cx));
        let body = div()
            .w(s.at(COLUMN))
            .child(div().h(s.at(HEAD)).child(head))
            .child(
                div()
                    .relative()
                    .h(s.at(HIGH + 120. - HEAD))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left(s.at(1.))
                            .top_0()
                            .bottom_0()
                            .w(s.at(1.25))
                            .bg(look.link),
                    )
                    .child(column)
                    .child(fading(s.at(56.), &look, true)),
            );
        self.opens(work.card, "work", body, cx)
    }

    /// Everything it was asked, said and did, in its order.
    pub(super) fn told(
        &self,
        work: &mut Work,
        page: &super::words::Page,
        // What is unfolded where everything is told. The last turn alone
        // without it.
        opened: Option<&HashSet<u64>>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let s = page.scale;
        let ids: Vec<_> = work
            .items
            .iter()
            .filter(|i| matches!(i.body, agent::ItemBody::Agent { .. }))
            .map(|i| i.id.clone())
            .collect();
        let read: HashMap<_, _> = ids
            .into_iter()
            .map(|id| (id.clone(), work.sections(&id)))
            .collect();
        let mut out: Vec<AnyElement> = Vec::new();
        let turns = work.turns();
        let skip = match opened {
            Some(_) => 0,
            None => turns.len().saturating_sub(1),
        };
        for turn in turns.into_iter().skip(skip) {
            if let Some((words, _)) = turn.asked {
                let words = words.trim().to_owned();
                out.push(
                    look::words(words, text::title(), 12, page.look.ink.primary, s)
                        .into_any_element(),
                );
            }
            for part in turn.parts {
                out.push(match part {
                    Stretch::Words(item) => match &item.body {
                        agent::ItemBody::User { text: words, .. } => look::words(
                            words.trim().to_owned(),
                            text::title(),
                            12,
                            page.look.ink.primary,
                            s,
                        )
                        .into_any_element(),
                        _ => match read.get(&item.id) {
                            Some(read) => page
                                .message(item.seq, read, text::reading())
                                .into_any_element(),
                            None => continue,
                        },
                    },
                    Stretch::Did(items) => {
                        let first = items[0].seq;
                        let mut step = work.together(&items, self.turning);
                        let Some(opened) = opened else {
                            out.push(steps(first, vec![step], s).into_any_element());
                            continue;
                        };
                        step.press = Some(self.unfolds(first, cx));
                        let open = opened.contains(&first);
                        div()
                            .flex()
                            .flex_col()
                            .child(steps(first, vec![step], s))
                            .when(open, |el| el.child(self.each(work, &items, page)))
                            .into_any_element()
                    }
                    Stretch::Plan(entries) => plan(entries, page).into_any_element(),
                    Stretch::Notice(words) => page.asked(words, 3).into_any_element(),
                });
            }
        }
        if let Some(asked) = self.asked(work, s, cx) {
            out.push(asked.into_any_element());
        }
        out
    }
}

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
    fn each(&self, work: &Work, items: &[&agent::Item], page: &super::words::Page) -> gpui::Div {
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
        if work.works() || work.request.is_some() {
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

fn plan(entries: &[agent::PlanEntry], page: &super::words::Page) -> gpui::Div {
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
    /// What was done between two things it said, in one line.
    pub(super) fn together(&self, items: &[&agent::Item], turning: Turning) -> Step {
        let live = self.works()
            && items
                .last()
                .is_some_and(|i| i.status == ItemStatus::Running);
        let failed = items.iter().any(|i| i.status == ItemStatus::Failed);
        let words = match (live, items) {
            (true, [.., last]) => said(last),
            (_, [one]) => said(one),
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
        count_of(changed.len(), "changed a file", "changed {} files"),
        count_of(
            count(|a| matches!(a, A::Running)),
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
