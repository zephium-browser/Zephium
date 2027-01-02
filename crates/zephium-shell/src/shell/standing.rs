//! Where a workspace stands: what waits for the person, what is ready, who is
//! at it and what comes next. A few words of it stand beside the workspace's
//! name, and the rest comes out of them.

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, Context, Div, FontWeight, HighlightStyle, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledText,
};
use zephium_ui::parts::{Body, Button, ButtonSize, Name, Opens, Stand, StandMark, Typed as _};
use zephium_ui::tokens::{line, radius, size, space, text, ActiveLook as _, Look};

use super::came::Line;
use super::places::{Act, Need, TaskRow, TaskState};
use super::work::{self, At, Job};
use super::Shell;

/// How many lines of each it shows.
const LINES: usize = 4;
/// How much of its size a letter is wide, on the whole.
const LETTER: f32 = 0.52;

#[derive(Default)]
struct Standing {
    /// Which of the waiting are somebody's question.
    asks: Vec<SharedString>,
    moves: Vec<Job>,
    waits: Vec<Need>,
    ready: Vec<Job>,
    next: Vec<TaskRow>,
    /// What came of it until now.
    came: Vec<Line>,
    /// Of the person's own: how many are done, and how many there are.
    done: (usize, usize),
}

/// One sentence after the other, and where in them names stand.
#[derive(Default)]
struct Told {
    words: String,
    names: Vec<Range<usize>>,
}

impl Told {
    fn name(&mut self, name: &str) {
        let from = self.words.len();
        self.words.push_str(name.trim());
        self.names.push(from..self.words.len());
    }

    /// "Search, Voice and 2 more are at work."
    fn say<'a>(&mut self, names: impl ExactSizeIterator<Item = &'a str>, one: &str, many: &str) {
        let all = names.len();
        if all == 0 {
            return;
        }
        if !self.words.is_empty() {
            self.words.push(' ');
        }
        let shown = if all > 3 { 2 } else { all };
        for (i, name) in names.take(shown).enumerate() {
            if i > 0 {
                let last = i + 1 == all;
                self.words.push_str(if last { " and " } else { ", " });
            }
            self.name(name);
        }
        if all > shown {
            self.words.push_str(&format!(" and {} more", all - shown));
        }
        self.words.push(' ');
        self.words.push_str(if all == 1 { one } else { many });
        self.words.push('.');
    }
}

impl Standing {
    fn is_empty(&self) -> bool {
        self.moves.is_empty()
            && self.waits.is_empty()
            && self.ready.is_empty()
            && self.next.is_empty()
            && self.came.is_empty()
    }

    /// Who it is about, by name: what the person has to know first.
    fn say(&self) -> Told {
        let mut told = Told::default();
        let (needs, need) = ("needs an answer from you", "need an answer from you");
        told.say(self.asks.iter().map(AsRef::as_ref), needs, need);
        let failed = self.ready.iter().filter(|job| job.at == At::Failed);
        let failed: Vec<_> = failed.map(|job| job.title.as_ref()).collect();
        told.say(
            failed.into_iter(),
            "couldn’t be finished",
            "couldn’t be finished",
        );
        // What is there says itself what it came to.
        if !self.ready.is_empty() || !self.came.is_empty() {
            return told;
        }
        if told.words.is_empty() {
            let moves = self.moves.iter().map(|job| job.title.as_ref());
            told.say(moves, "is at work", "are at work");
        }
        if told.words.is_empty()
            && let Some(task) = self.next.first()
        {
            told.words.push_str("Next is ");
            told.name(&task.title);
            if let Some(time) = &task.time {
                told.words.push_str(&format!(" at {time}"));
            }
            told.words.push('.');
        }
        told
    }

    /// The one thing that is said beside the name, and in fewer words where
    /// those have no room.
    fn short(&self) -> (bool, [String; 2]) {
        let waits = self.waits.len().max(self.asks.len());
        if let ([name], 1) = (&*self.asks, waits) {
            let words = match brief(name) {
                true => format!("{name} asks you"),
                false => "A question for you".into(),
            };
            (true, [words, "Asks you".into()])
        } else if waits > 0 {
            let (waits, few) = match waits {
                1 => ("1 waits for you".into(), "1 waits".into()),
                n => (format!("{n} wait for you"), format!("{n} wait")),
            };
            (true, [waits, few])
        } else if let [job] = &*self.ready {
            let words = match brief(&job.title) {
                true => format!("{} is ready", job.title),
                false => "Ready to look at".into(),
            };
            (false, [words, "Ready".into()])
        } else if !self.ready.is_empty() {
            let ready = self.ready.len();
            (
                false,
                [format!("{ready} are ready"), format!("{ready} ready")],
            )
        } else {
            let words = if !self.moves.is_empty() {
                format!("{} at work", self.moves.len())
            } else if self.done.1 == 0 {
                match self.came.len() {
                    1 => "1 answer".into(),
                    n => format!("{n} answers"),
                }
            } else if self.done.0 == 0 {
                format!("{} to do", self.done.1)
            } else {
                format!("{} of {} done", self.done.0, self.done.1)
            };
            (false, [words.clone(), words])
        }
    }
}

/// Whether a name can be said beside the workspace's own.
fn brief(name: &str) -> bool {
    name.chars().count() <= 14
}

/// The words stand beside the name whole or not at all. The name gives way to
/// them, down to what can still be read of it. What the words may take.
fn share(room: Pixels, name: Pixels) -> Pixels {
    room - name.min(size::control_l() * 4.)
}

/// How wide it is, once it is open.
fn wide() -> Pixels {
    size::peek() * 1.5
}

fn lines(words: &str, size: Pixels, wide: Pixels) -> f32 {
    let a_line = (wide / (size * LETTER)).max(8.);
    (words.chars().count() as f32 / a_line).ceil().max(1.)
}

fn first_line(says: &str) -> &str {
    says.lines().next().unwrap_or_default()
}

impl Shell {
    fn standing(&self) -> Option<Standing> {
        let here = self.workspace()?;
        let mut standing = Standing {
            waits: self.waits_in(here),
            ..Default::default()
        };
        for job in self.jobs() {
            if job.place.as_ref().is_none_or(|(id, _)| *id != here) {
                continue;
            }
            match job.at {
                At::Asks => standing.asks.push(job.title),
                At::Working => standing.moves.push(job),
                At::Ready | At::Failed => standing.ready.push(job),
                _ => {}
            }
        }
        let tasks = self.places.tasks.tasks.iter();
        let own: Vec<_> = tasks
            .filter(|t| !t.agent && t.workspace.as_ref().is_some_and(|(id, _)| *id == here))
            .collect();
        let done = own.iter().filter(|t| t.state == TaskState::Done).count();
        standing.done = (done, own.len());
        standing.next = own.into_iter().filter(|t| !t.is_over()).cloned().collect();
        let next = &mut standing.next;
        next.sort_by_key(|t| (t.due.is_none(), t.due, t.time.is_none(), t.time.clone()));
        // What is new is told above.
        let told = |run| {
            let mut jobs = standing.ready.iter().chain(&standing.moves);
            jobs.any(|job| job.id == run)
        };
        let came = self.came.lines().iter().filter(|line| !told(line.run));
        standing.came = came.cloned().collect();
        (!standing.is_empty()).then_some(standing)
    }

    /// The few words beside the name of the workspace, and how wide they are.
    /// The longest form that has room is taken.
    pub(super) fn standing_short(
        &self,
        room: Pixels,
        name: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<(Pixels, AnyElement)> {
        if self.is_today() || self.store.link.private {
            return None;
        }
        let standing = self.standing()?;
        let (waits, forms) = standing.short();
        let mut around = space::s8() * 2.;
        if waits {
            around += size::dot() + space::s6();
        }
        let said = SharedString::from(forms[0].clone());
        let fits = forms.into_iter().find_map(|words| {
            let words = SharedString::from(words);
            let across = Name::seen(&words, text::small(), Pixels::MAX, cx).1 + around;
            (across <= share(room, name)).then_some((Some(words), across))
        });
        // Where even the shortest has no room, the dot says that somebody
        // waits, and how they do is read on it.
        let alone = || waits.then(|| (None, around - space::s6()));
        let (short, across) = fits.or_else(alone)?;
        let look = cx.look();
        let (high, body) = self.standing_body(&standing, &look, cx);
        let shell = cx.weak_entity();
        let pill = move |open: bool, press: zephium_ui::parts::Handler| {
            div()
                .id("standing")
                .role(gpui::Role::Button)
                .aria_label(said.clone())
                .aria_expanded(open)
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_shadow()))
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s6())
                .h(size::control_s())
                .w(across)
                .px(space::s8())
                .rounded_full()
                .cursor_pointer()
                .hover(|el| el.bg(look.fill.quiet_hover))
                .when(open, |el| el.bg(look.fill.quiet))
                .when(waits, |el| el.child(dot(&look)))
                .step(text::small())
                .text_color(look.ink.secondary)
                .map(|el| match short.clone() {
                    Some(short) => el.child(div().flex_none().whitespace_nowrap().child(short)),
                    None => el.justify_center().tooltip(move |_, cx| {
                        zephium_ui::parts::Tooltip::new(said.clone()).view(cx)
                    }),
                })
                .on_click(move |_, w, cx| {
                    // It leads to the question. Once that is seen, the rest
                    // of how things stand comes out of it.
                    let went = shell.update(cx, |s, cx| waits && s.go_to_asking(w, cx));
                    if !went.unwrap_or_default() {
                        press(w, cx)
                    }
                })
        };
        let opens = Opens::new(
            "standing-opens",
            pill,
            Body::Panel(gpui::size(wide(), high), body),
        );
        #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
        let opens = opens.asked(self.work.unfolds);
        Some((across, opens.into_any_element()))
    }

    fn standing_body(
        &self,
        standing: &Standing,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> (Pixels, AnyElement) {
        let inner = wide() - space::s16() * 2.;
        let told = standing.say();
        let mut high = space::s16() + space::s12();
        let mut parts: Vec<AnyElement> = Vec::new();
        if !told.words.is_empty() {
            let step = text::reading();
            high += step.line * lines(&told.words, step.size, inner);
            let name = HighlightStyle {
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            };
            let names = told.names.into_iter().map(|at| (at, name));
            let words = StyledText::new(told.words).with_highlights(names);
            let sentence = div().step(step).text_color(look.ink.primary);
            parts.push(sentence.child(words).into_any_element());
        }
        for (i, need) in standing.waits.iter().take(2).enumerate() {
            let asks = text::label();
            high += space::s12() * 3. + text::small().line + size::control_m() + space::s8();
            high += asks.line * lines(&need.asks, asks.size, inner).min(2.);
            parts.push(self.standing_need(i, need, look, cx).into_any_element());
        }
        let (failed, ready): (Vec<_>, Vec<_>) =
            (standing.ready.iter()).partition(|job| job.at == At::Failed);
        let ready: Vec<_> = ready.into_iter().map(Line::of).collect();
        let failed = failed.into_iter().take(LINES);
        let failed: Vec<_> = failed.map(|job| self.standing_job(job, look, cx)).collect();
        let moves = standing.moves.iter().take(LINES);
        let moves: Vec<_> = moves.map(|job| self.standing_job(job, look, cx)).collect();
        let next = standing.next.iter().take(LINES);
        let next: Vec<_> = next.map(|t| self.standing_task(t, look, cx)).collect();
        let row = size::control_m();
        let says = |line: &Line| {
            let says = first_line(&line.says);
            let said = lines(says, text::body().size, inner).min(2.);
            let asked = f32::from(u8::from(!line.asked.is_empty()));
            text::body().line * said + text::small().line * asked + space::s6() * 2.
        };
        let mut say = |lines: &[Line]| {
            let lines = lines.iter().take(LINES);
            let high = lines.clone().map(says);
            let high = high.fold(Pixels::ZERO, |all, high| all + high);
            let rows = lines.map(|line| self.standing_came(line, look, cx));
            (high, rows.collect::<Vec<_>>())
        };
        let (ready, came) = (say(&ready), say(&standing.came));
        let of = |rows: Vec<AnyElement>| (row * rows.len() as f32, rows);
        let lists = [
            ("Ready to look at", ready),
            ("Couldn’t be finished", of(failed)),
            ("At work", of(moves)),
            ("Next for you", of(next)),
            ("So far", came),
        ];
        for (name, (tall, rows)) in lists {
            if rows.is_empty() {
                continue;
            }
            // The first thing in it has the room of the panel's edge alone.
            let apart = match parts.is_empty() {
                true => Pixels::ZERO,
                false => space::s12(),
            };
            high += apart + text::small().line + space::s4() + tall;
            let head = div()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .pb(space::s4())
                .child(name);
            parts.push(
                div()
                    .flex()
                    .flex_col()
                    .pt(apart)
                    .child(head)
                    .children(rows)
                    .into_any_element(),
            );
        }
        let body = div()
            .flex()
            .flex_col()
            .size_full()
            .px(space::s16())
            .pt(space::s16())
            .pb(space::s12())
            .children(parts);
        (high, body.into_any_element())
    }

    fn standing_need(&self, i: usize, need: &Need, look: &Look, cx: &mut Context<Self>) -> Div {
        // What a program asks is answered where its task is.
        let there = need.opens.clone().filter(|_| need.asked.is_some());
        let mut answers = need.answers.clone();
        answers
            .extend(there.map(|act| ("Answer".into(), zephium_ui::parts::ButtonKind::Usual, act)));
        let answers = answers.iter().enumerate().rev();
        let answers: Vec<_> = answers
            .map(|(j, (name, kind, act))| {
                let (shell, act) = (cx.weak_entity(), act.clone());
                Button::new(("standing-answer", i * 8 + j), name.clone())
                    .kind(*kind)
                    .size(ButtonSize::Medium)
                    .on_press(move |w, cx| {
                        let _ = shell.update(cx, |s, cx| s.need_act(&act, w, cx));
                    })
            })
            .collect();
        let words = |words: SharedString, step, ink| {
            div().step(step).text_color(ink).line_clamp(2).child(words)
        };
        let about = [&need.about, &need.over];
        let about = about.into_iter().find(|about| !about.is_empty());
        let about = about.cloned().unwrap_or_else(|| "Waits for you".into());
        div()
            .flex()
            .flex_col()
            .mt(space::s12())
            .pt(space::s12())
            .pb(space::s4())
            .border_t(line::edge())
            .border_color(look.guide)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s6())
                    .child(dot(look))
                    .child(words(about, text::small(), look.ink.secondary)),
            )
            .child(words(need.asks.clone(), text::label(), look.ink.primary))
            .child(
                div()
                    .flex()
                    .pt(space::s8())
                    .gap(space::s8())
                    .children(answers),
            )
    }

    fn standing_job(&self, job: &Job, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let id = job.id;
        let mark = work::mark(&self.doer_face(&job.doer), job.at, size::icon_m(), look);
        self.standing_row(mark, job.title.clone(), job.line.clone(), look)
            .id(SharedString::from(format!("standing-job-{id}")))
            .role(gpui::Role::Button)
            .aria_label(format!("{}, {}", job.title, job.line))
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .on_click(cx.listener(move |s, _, w, cx| s.open_work(id, w, cx)))
            .into_any_element()
    }

    /// What one of its answers says. It leads there.
    fn standing_came(&self, line: &Line, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let run = line.run;
        let says = first_line(&line.says).to_owned();
        let said = format!("{}, {says}", line.asked);
        div()
            .mx(-space::s8())
            .px(space::s8())
            .py(space::s6())
            .rounded(radius::row())
            .cursor_pointer()
            .hover(|el| el.bg(look.fill.quiet))
            .child(
                div()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(says),
            )
            .children(
                Some(line.asked.clone())
                    .filter(|asked| !asked.is_empty())
                    .map(|asked| {
                        div()
                            .one_line()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(asked)
                    }),
            )
            .id(SharedString::from(format!("standing-came-{run}")))
            .role(gpui::Role::Button)
            .aria_label(said)
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .on_click(cx.listener(move |s, _, w, cx| match s.run_card(run) {
                Some(_) => s.lead_to(run, w, cx),
                None => s.open_work(run, w, cx),
            }))
            .into_any_element()
    }

    fn standing_task(&self, task: &TaskRow, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let id = task.id;
        let mark = StandMark::new(Stand::Todo).size(size::icon_s());
        let when = task.time.clone().or_else(|| {
            let day = super::places::words::say_day(task.due?, self.today());
            Some(day.into())
        });
        self.standing_row(mark.into_any_element(), task.title.clone(), "".into(), look)
            .children(when.map(|when: SharedString| {
                div()
                    .flex_none()
                    .step(text::small())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(when)
            }))
            .id(SharedString::from(format!("standing-task-{id}")))
            .role(gpui::Role::Button)
            .aria_label(task.title.clone())
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .on_click(cx.listener(move |s, _, w, cx| s.need_act(&Act::Task(id), w, cx)))
            .into_any_element()
    }

    fn standing_row(
        &self,
        mark: AnyElement,
        name: SharedString,
        about: SharedString,
        look: &Look,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .gap(space::s8())
            .h(size::control_m())
            .mx(-space::s8())
            .px(space::s8())
            .rounded(radius::row())
            .cursor_pointer()
            .hover(|el| el.bg(look.fill.quiet))
            .child(mark)
            .child(
                div()
                    .one_line()
                    .step(text::label())
                    .text_color(look.ink.primary)
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .when(!about.is_empty(), |el| el.min_w(gpui::relative(0.4)))
                    .one_line()
                    .step(text::body())
                    .text_color(look.ink.tertiary)
                    .child(about),
            )
    }
}

fn dot(look: &Look) -> Div {
    div()
        .flex_none()
        .size(size::dot())
        .rounded_full()
        .bg(look.status.wait.solid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_tells_names_and_not_numbers() {
        let mut told = Told::default();
        told.say(["Window"].into_iter(), "asks", "ask");
        told.say(["A", "B", "C", "D"].into_iter(), "is ready", "are ready");
        told.say([].into_iter(), "x", "x");
        assert_eq!(told.words, "Window asks. A, B and 2 more are ready.");
        let names: Vec<_> = told
            .names
            .iter()
            .map(|at| &told.words[at.clone()])
            .collect();
        assert_eq!(names, ["Window", "A", "B"]);
        let mut two = Told::default();
        two.say(["A", "B"].into_iter(), "is", "are");
        assert_eq!(two.words, "A and B are.");
    }
}
