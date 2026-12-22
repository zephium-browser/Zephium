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
use super::model::{File, Stretch};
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
                let of = |seq: &u64| self.items.iter().rfind(|i| i.seq == *seq);
                let last = line.entries.last().and_then(of)?;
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
                let (words, count) = match line.text.split_once(" · ") {
                    Some((words, count)) => (words.to_owned(), count.to_owned()),
                    None => (line.text, String::new()),
                };
                let end = match (live, end.is_empty()) {
                    (true, _) | (_, false) => end,
                    _ => count.replace(" actions", " times").into(),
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
                let first = questions.first();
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

    /// Its own choices, in its own words.
    fn choices(&self) -> Vec<(SharedString, SharedString)> {
        let Some(request) = &self.request else {
            return vec![];
        };
        if let RequestKind::Question { questions } = &request.kind
            && let [one] = questions.as_slice()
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
            answers: self.answers(work, cx),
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
            maker: work.maker,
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
                if e.click_count() == 2 {
                    cx.emit(SessionIntent::Open(card));
                }
            }));
        self.holds(el, cx).into_any_element()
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
            about: work.about(),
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
        let zoom = s.0;
        let tall = high.get() > room;
        let question = self.asked(work, s, cx);
        let words = div()
            .relative()
            .w(s.at(SAID))
            .h(s.at(room))
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s12()))
                    .children(asked)
                    .children(said)
                    .children(question)
                    .child(noted(high, zoom)),
            )
            .when(tall, |el| el.child(fading(s.at(72.), &look, false)));
        let files = work.files();
        let steps = work.steps(self.turning);
        let did = div()
            .w(s.at(WIDE - SAID - GAP))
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
            });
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
            about: work.about(),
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
            .children(self.told(work, &page, true, cx));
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
        last: bool,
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
        let skip = if last {
            turns.len().saturating_sub(1)
        } else {
            0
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
                        let step = work.together(&items, self.turning);
                        Steps {
                            id: format!("did-{}", items[0].seq).into(),
                            steps: vec![step],
                            scale: s,
                        }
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
            (true, [.., last]) => last.summary(),
            (_, [one]) => one.summary(),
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
    let said = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(one.to_owned()),
        n => Some(many.replace("{}", &n.to_string())),
    };
    let parts: Vec<String> = [
        said(
            count(|a| matches!(a, A::Reading)),
            "read a file",
            "read {} files",
        ),
        said(
            count(|a| matches!(a, A::Searching)),
            "searched once",
            "searched {} times",
        ),
        said(changed.len(), "changed a file", "changed {} files"),
        said(
            count(|a| matches!(a, A::Running)),
            "ran a command",
            "ran {} commands",
        ),
        said(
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

/// Remembers how high something came out, in canvas units.
fn noted(high: std::rc::Rc<std::cell::Cell<f32>>, zoom: f32) -> impl IntoElement {
    gpui::canvas(
        move |bounds, window, _| {
            let now = f32::from(bounds.size.height) / zoom;
            if (high.replace(now) - now).abs() > 1. {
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
