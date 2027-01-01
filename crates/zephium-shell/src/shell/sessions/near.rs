//! A piece of work as it lies on the canvas: what it says at the left and
//! what it did at the right, so that neither pushes the other about.

use gpui::prelude::FluentBuilder as _;
use zephium_host::cards::outside::protocol::{self as agent, ItemStatus};
use zephium_ui::parts::answer::{self as look, Scale};
use zephium_ui::parts::session::{
    Answered, Asked, ChangedFile, Changes, DiffLines, Plate, Section, Step, Steps,
};
use zephium_ui::parts::Turning;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text};

use super::asks::Reading;
use super::layer::{SessionIntent, SessionLayer};
use super::model::{Checked, Copy, File, Row};
use super::page::yours;
use super::*;

/// So many lines of a change stand on the canvas.
const LINES: usize = 7;
/// So many of the files it changed are named at once.
const FILES: usize = 5;
/// So much of what a command writes is seen while it does.
const TAIL: usize = 4;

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

impl Work {
    /// That it goes on, where nothing of what it tells says so.
    pub(super) fn goes_on(&self) -> Option<SharedString> {
        let last = self.items.last();
        let tells = last.is_some_and(|i| {
            i.status == ItemStatus::Running && !matches!(i.body, agent::ItemBody::Reasoning { .. })
        });
        if !self.works() || tells {
            return None;
        }
        Some(match (&self.state, &self.copy) {
            _ if self.reads == 1 => "Reading the page".into(),
            _ if self.reads > 1 => format!("Reading {} pages", self.reads).into(),
            (_, Copy::Making) => format!("Making its own copy of {}", self.folder).into(),
            (agent::State::Starting(_), _) => "Starting".into(),
            (agent::State::Stopping, _) => "Stopping".into(),
            _ => "Thinking".into(),
        })
    }

    /// It asks something, or something went wrong.
    pub(super) fn stops_for_them(&self) -> bool {
        self.request().is_some()
            || self.outlasted && !self.works()
            || self.failure().is_some()
            || self.works() && !self.unread.is_empty()
    }

    /// Something can be done with it, or waits for it.
    pub(super) fn leaves(&self) -> bool {
        let over = !self.works() && self.request().is_none();
        !self.next.is_empty() || over && self.said().is_some()
    }

    pub(super) fn changed_any(&self) -> bool {
        !self.files().is_empty()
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
        most: gpui::Pixels,
        scale: Scale,
        cx: &mut Context<Self>,
    ) -> Option<Asked> {
        let reading = Reading::Whole;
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
            tall: zephium_ui::tokens::size::peek(),
            most,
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
        room: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = work.files();
        let look = cx.look();
        let waits = work.request().is_some();
        let over = !work.works() && !waits && !files.is_empty();
        // A page it could not read is told of while it can still help.
        let blind = work.unread.iter().find(|u| !u.reads);
        let blind = blind.filter(|_| work.works() && !waits);
        let answers: Vec<_> = match !Plate::tight(room.width) {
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
        // What it says is not told twice.
        let said = work.last_words().filter(|_| !waits);
        let plate = Plate {
            maker: work.maker,
            state: work.mark(self.turning),
            title: work.title.clone(),
            free: work.free(),
            now: match exact.is_empty() {
                true => match blind {
                    Some(one) => only_named(&one.title).into(),
                    None => work.now(),
                },
                false => "Wants to run this".into(),
            },
            exact,
            facts,
            said: said.unwrap_or_default(),
            files: files.iter().rev().map(|f| (f.name(), f.counts)).collect(),
            checked: over.then(|| self.checks(work, &look)),
            room,
            answers,
        };
        plate.into_any_element()
    }

    /// A press on it chooses it, two open it.
    pub(super) fn opens(
        &self,
        card: CardId,
        name: &'static str,
        inside: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let el = div()
            .id(SharedString::from(format!("{name}-{card}")))
            .child(inside)
            .on_click(cx.listener(move |_, e: &gpui::ClickEvent, _, cx| {
                cx.emit(match e.click_count() {
                    2 => SessionIntent::Open(card),
                    _ => SessionIntent::Choose(card),
                });
            }));
        self.holds(card, el, cx)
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
        // Something has to be put right first, and then it is tried again.
        let again = matches!(
            failure,
            agent::Failure::BelowFloor
                | agent::Failure::NotInstalled
                | agent::Failure::SignedOut
                | agent::Failure::FolderMissing
                | agent::Failure::BringsSetup
        );
        let n = card_number(card);
        let way = |id: &'static str, name: SharedString, does: SessionIntent, cx: &mut _| {
            let does = self.tells(move || does.clone(), cx);
            Button::new((id, n), name)
                .size(ButtonSize::Small)
                .on_press(move |w, cx| does(w, cx))
        };
        let signs = (*failure == agent::Failure::SignedOut).then_some(work.signs);
        let waits = matches!(signs, Some(SignsIn::Now | SignsIn::Long(_)));
        let mut ways = vec![];
        if let Some(SignsIn::Long(Some(command)) | SignsIn::Failed(Some(command))) = signs {
            let copy = SessionIntent::Copy(command.into());
            ways.push(way("session-command", "Copy the command".into(), copy, cx));
        }
        if again && signs != Some(SignsIn::Now) {
            let on = SessionIntent::Again(card);
            ways.push(way("session-on", "Try again".into(), on, cx));
        }
        match signs {
            Some(_) if waits => {
                let stop = SessionIntent::SignIn(card, false);
                ways.push(way("session-signs", "Stop waiting".into(), stop, cx));
            }
            Some(signs) => {
                let begin = SessionIntent::SignIn(card, true);
                let begin = way("session-signs", "Sign in".into(), begin, cx);
                // Where it came to no end, it is the last thing to try.
                let at = match signs {
                    SignsIn::No => 0,
                    _ => ways.len(),
                };
                ways.insert(at, begin);
            }
            None if !again => {
                let on = SessionIntent::GoOn(card);
                ways.push(way("session-on", "Go on".into(), on, cx));
            }
            None => {}
        }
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
        if blocked && !waits {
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
        // The first of them is the one to take. To wait is none.
        let takes = signs != Some(SignsIn::Now);
        let ways = ways.into_iter().enumerate().map(|(i, way)| match i {
            0 if takes => way.kind(ButtonKind::Main),
            _ => way,
        });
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
                .child(div().flex().flex_wrap().gap(space::s6()).children(ways))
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

    /// One row of the talk, laid out only while it is in sight.
    /// The pictures that came of these, as soon as they are read.
    fn pictures(
        &self,
        work: &Work,
        items: &[&agent::Item],
        s: Scale,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let mut with = items.iter().rev();
        let with = with.find(|item| work.facts.pictures.contains_key(&item.id))?;
        let ready = self.shown.borrow().get(&with.id).cloned();
        let Some(ready) = ready else {
            self.read_pictures(
                work.card,
                with.id.clone(),
                &work.facts.pictures[&with.id],
                cx,
            );
            return None;
        };
        if ready.is_empty() {
            return None;
        }
        let each = ready.into_iter().map(|picture| {
            gpui::StyledImage::object_fit(gpui::img(picture), gpui::ObjectFit::Contain)
                .h(s.at(PICTURE))
                .max_w(s.at(PICTURE * 2.))
                .rounded(s.of(zephium_ui::tokens::radius::groove()))
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap(s.of(space::s8()))
                .pt(s.of(space::s8()))
                .pl(s.at(24.))
                .children(each)
                .into_any_element(),
        )
    }

    /// Reads them once, small enough for a talk.
    fn read_pictures(
        &self,
        card: CardId,
        id: agent::ItemId,
        all: &[agent::Picture],
        cx: &mut Context<Self>,
    ) {
        use std::io::Read as _;
        let all = all.iter().take(EACH).cloned().collect::<Vec<_>>();
        self.shown.borrow_mut().insert(id.clone(), vec![]);
        cx.spawn(async move |this, cx| {
            let read = cx.background_executor().spawn(async move {
                let bytes = |picture: agent::Picture| match picture {
                    agent::Picture::Bytes { bytes, .. } => Some(bytes),
                    agent::Picture::File(path) => {
                        let mut bytes = vec![];
                        let file = std::fs::File::open(path).ok()?;
                        file.take(LARGEST).read_to_end(&mut bytes).ok()?;
                        Some(bytes)
                    }
                };
                let small = |bytes: Vec<u8>| crate::media::decode(&bytes, 2 * PICTURE as u32 * 2);
                let read = all.into_iter().filter_map(bytes).filter_map(small);
                read.map(std::sync::Arc::new).collect::<Vec<_>>()
            });
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if read.is_empty() {
                    return;
                }
                let mut shown = this.shown.borrow_mut();
                // What scrolls back into sight is read again.
                if shown.len() > KEPT {
                    for old in shown.drain().flat_map(|(_, old)| old) {
                        cx.drop_image(old, None);
                    }
                }
                shown.insert(id, read);
                drop(shown);
                if let Some(talk) = this.talks.get(&card) {
                    talk.rows.again(|row| matches!(row, Row::Did(..)));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The way to say it differently, beside the words themselves.
    fn says_anew(
        &self,
        work: &Work,
        item: &agent::Item,
        s: Scale,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use zephium_ui::parts::{Button, ButtonKind, ButtonSize};
        let known = work.facts.points.iter().any(|(turn, _)| *turn == item.turn);
        if self.chosen != Some(work.card) || work.works() || !known {
            return None;
        }
        let (card, turn) = (work.card, item.turn.clone());
        let on = self.tells(move || SessionIntent::Anew(card, turn.clone()), cx);
        let button = Button::icon(
            ("session-anew", item.seq),
            Sign::Rename,
            "Say it another way",
        )
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
        .on_press(move |w, cx| on(w, cx));
        Some(
            div()
                .flex_none()
                .pt(s.of(space::s4()))
                .opacity(0.)
                .group_hover("session-asked", |el| el.opacity(1.))
                .child(button)
                .into_any_element(),
        )
    }

    pub(super) fn row(
        &self,
        card: CardId,
        n: usize,
        s: Scale,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let talk = self.talks.get(&card)?;
        let work = self.work(card)?;
        let (row, before) = (talk.rows.get(n)?, talk.rows.before(n));
        let last = talk.rows.get(n + 1).is_none();
        // Elsewhere a press takes hold of the whole of it.
        let marks = match self.chosen == Some(card) {
            true => self.marks.row(n),
            false => Default::default(),
        };
        let page = &self.page(s, marks, cx);
        let item = |n: usize| work.items.get(n);
        let asked = |words: &str, anew: Option<AnyElement>| {
            let words = words.trim().to_owned();
            let words = look::words(
                words,
                text::reading(),
                12,
                page.look.ink.primary,
                page.scale,
            );
            div()
                .group("session-asked")
                .flex()
                .items_start()
                .justify_end()
                .gap(s.of(space::s4()))
                .pl(s.of(size::control_l()))
                .children(anew)
                .child(yours(words, None, &page.look, s).flex_shrink_1().min_w_0())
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
                agent::ItemBody::User { text, .. } => {
                    let anew = self.says_anew(work, item(n)?, s, cx);
                    asked(text, anew).into_any_element()
                }
                _ => return None,
            },
            Row::Sending => asked(work.sending.as_ref()?, None).into_any_element(),
            Row::Said(n, part) => {
                let item = item(n)?;
                page.part(item.seq, part, &work.seen(&item.id)?, Clone::clone)?
            }
            Row::Did(first, last) => {
                let items = work.stretch(first, last);
                let first = items.first()?.seq;
                let mut step = work.together(&items, self.turning);
                step.press = Some(self.unfolds(card, first, cx));
                let opened = talk.opened.contains(&first);
                let runs = items
                    .last()
                    .filter(|i| !opened && work.works() && i.status == ItemStatus::Running);
                div()
                    .flex()
                    .flex_col()
                    .child(steps(first, vec![step], s))
                    .children(runs.and_then(|item| wrote(item, TAIL, s)))
                    .children(self.pictures(work, &items, s, cx))
                    .when(opened, |el| el.child(self.each(work, &items, page)))
                    .into_any_element()
            }
            Row::Helper(n) => {
                let item = item(n)?;
                let agent::ItemBody::Subagent { label, .. } = &item.body else {
                    return None;
                };
                let (did, said) = work.helped(n);
                let runs = work.works() && item.status == ItemStatus::Running;
                let step = Step {
                    sign: Sign::Person,
                    words: match label.trim() {
                        "" => "A helper".into(),
                        label => label.to_owned().into(),
                    },
                    end: match did.len() {
                        0 => SharedString::default(),
                        1 => "1 step".into(),
                        n => format!("{n} steps").into(),
                    },
                    now: runs.then_some(self.turning),
                    failed: item.status == ItemStatus::Failed,
                    press: (!did.is_empty() || said.is_some())
                        .then(|| self.unfolds(card, item.seq, cx)),
                };
                let opened = talk.opened.contains(&item.seq);
                let now = did.last().filter(|_| runs && !opened);
                let now = now.map(|item| {
                    let words =
                        look::words(work.did(item), text::small(), 1, page.look.ink.tertiary, s);
                    div().pl(s.at(24.)).child(words)
                });
                let said = said.filter(|_| opened).and_then(|i| match &i.body {
                    agent::ItemBody::Agent { markdown } => agent::first_words(markdown),
                    _ => None,
                });
                let said = said.map(|said| {
                    let words = look::words(said, text::label(), 6, page.look.ink.secondary, s);
                    div().pl(s.at(24.)).pt(s.of(space::s6())).child(words)
                });
                div()
                    .flex()
                    .flex_col()
                    .child(steps(item.seq, vec![step], s))
                    .children(now)
                    .when(opened, |el| el.child(self.each(work, &did, page)))
                    .children(said)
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
            Row::Works => {
                let step = Step {
                    sign: Sign::Comment,
                    words: work.goes_on()?,
                    end: SharedString::default(),
                    now: Some(self.turning),
                    failed: false,
                    press: None,
                };
                steps(u64::MAX, vec![step], s).into_any_element()
            }
            Row::Changed => {
                let files = work.files();
                let some = !files.is_empty();
                div()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s12()))
                    .children(some.then(|| self.changed(work, &files, FILES, s, cx)))
                    .children(self.serves(work, s, cx))
                    .into_any_element()
            }
            Row::Asks => div()
                .flex()
                .flex_col()
                .gap(s.of(space::s16()))
                // Once it is done, nothing hangs on what it did not read.
                .children(work.works().then(|| self.unread(work, s, cx)).flatten())
                .children(self.asked(work, talk.room(s), s, cx))
                .children(self.trouble(work, s, cx))
                .into_any_element(),
            Row::After => {
                let calm = self.trouble(work, page.scale, cx).is_none();
                div()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s16()))
                    .children(self.after(work, cx).filter(|_| calm))
                    .children(self.next(work, s, cx))
                    .into_any_element()
            }
        };
        // What was asked begins something. The parts of one message know
        // their own room.
        let gap = match (before, row) {
            (_, Row::Asks) => space::s12(),
            (None, _) => space::s16(),
            (Some(Row::Said(a, _)), Row::Said(b, _)) if a == b => px(0.),
            (_, Row::Asked(_) | Row::Sending) => space::s32(),
            (Some(Row::Did(..) | Row::Helper(_)), Row::Works | Row::Helper(_)) => px(0.),
            _ => space::s16(),
        };
        // Where it asks, all the room is for that.
        let foot = match row {
            Row::Asks => space::s12(),
            _ => space::s24(),
        };
        let side = Section::PAD - 5.;
        // What comes after it is said again is not a part of the talk then.
        let leaves = self
            .anew
            .is_some_and(|(of, from)| of == card && row.item().is_some_and(|item| item >= from));
        Some(
            div()
                .when(leaves, |el| el.opacity(LEAVES))
                .px(s.at(side))
                .pt(s.of(gap))
                .when(last, |el| el.pb(s.of(foot)))
                .child(drawn)
                .into_any_element(),
        )
    }
}

/// How high a picture stands in the talk, how many of one step, and of how
/// many steps they are kept.
const PICTURE: f32 = 132.;
const EACH: usize = 4;
const KEPT: usize = 24;
/// Nothing larger is read.
const LARGEST: u64 = 8 << 20;

/// What a talk leaves behind is seen only so much.
const LEAVES: f32 = 0.4;

/// It stands where it happened, after what was said about it.
const BACK: &str = "You took back what it changed here. The files are as they were before.";

/// A card as a number, for what lies on it.
pub(super) fn card_number(card: CardId) -> u64 {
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

/// A command as it is given, and the last lines of what it wrote.
fn wrote(item: &agent::Item, most: usize, s: Scale) -> Option<look::Snippet> {
    let agent::ItemBody::Command {
        command,
        output_tail,
        ..
    } = &item.body
    else {
        return None;
    };
    let lines: Vec<&str> = output_tail.trim_end().lines().collect();
    let from = lines.len().saturating_sub(most);
    let inner = zephium_host::cards::outside::asks::inner(command);
    let command = inner.as_ref().unwrap_or(command);
    let mut shown = vec![format!("$ {command}")];
    shown.extend(lines[from..].iter().map(|l| (*l).to_owned()));
    Some(look::Snippet {
        id: item.seq as u16,
        language: SharedString::default(),
        words: shown.join("\n").into(),
        wraps: true,
        scale: s,
    })
}

impl SessionLayer {
    fn unfolds(
        &self,
        card: CardId,
        first: u64,
        cx: &mut Context<Self>,
    ) -> zephium_ui::parts::Handler {
        let layer = cx.weak_entity();
        std::rc::Rc::new(move |_, cx| {
            let _ = layer.update(cx, |this, cx| this.unfold(card, first, cx));
        })
    }

    /// Everything of one stretch, each with what came of it.
    fn each(&self, work: &Work, items: &[&agent::Item], page: &super::page::Page) -> gpui::Div {
        let (look, s) = (&page.look, page.scale);
        let rows = items.iter().map(|item| {
            let step = work.together(&[*item], self.turning);
            div()
                .flex()
                .flex_col()
                .child(steps(item.seq, vec![step], s))
                .children(wrote(item, WROTE, s))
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
        use zephium_ui::maker::MakerMark;
        use zephium_ui::parts::{
            Body, Button, ButtonKind, ButtonSize, Menu, MenuButton, MenuItem, Opens,
        };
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
        row = row.child(
            Button::icon("session-copy", Sign::Copy, "Copy")
                .size(ButtonSize::Small)
                .on_press(move |w, cx| copy(w, cx)),
        );
        let others = self.others.iter().filter(|_| !work.files().is_empty());
        let others = others.map(|other| (super::model::known(other), other.clone()));
        let others: Vec<_> = others
            .filter(|((maker, _), _)| *maker != work.maker)
            .collect();
        if !others.is_empty() {
            let items = others
                .into_iter()
                .enumerate()
                .map(|(i, ((maker, who), other))| {
                    let over = self.tells(move || SessionIntent::Over(card, other.clone()), cx);
                    MenuItem::new(("session-second", i), who)
                        .lead(MakerMark::new(maker).size(size::icon_s()))
                        .on_press(move |w, cx| over(w, cx))
                });
            let menu = Menu::new("session-second-menu", size::menu_wide());
            let menu = menu.titled("Who looks over it", items.collect());
            row = row.child(
                Opens::new(
                    ("session-second-look", card_number(card)),
                    |open, key| {
                        MenuButton::new("session-second-button", "A second look")
                            .size(ButtonSize::Small)
                            .kind(ButtonKind::Bare)
                            .open(open)
                            .on_press(move |w, cx| key(w, cx))
                    },
                    Body::Menu(menu),
                )
                .anchor(gpui::Anchor::BottomLeft),
            );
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
