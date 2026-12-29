//! The bell: one list of what waits for the person, and of what happened
//! while they were elsewhere. Every line leaves when it is dealt with.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    div, Animation, AnimationExt as _, AnyElement, Bounds, Context, InteractiveElement,
    IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};
use zephium_core::ids::ProfileId;
use zephium_core::product::{Due, TaskChange as Change};
use zephium_host::watching::WatchAsk;
use zephium_ui::parts::place::{self, Empty, GroupHead};
use zephium_ui::parts::{
    Body, Button, ButtonKind, ButtonSize, Flyout, Fold, Menu, MenuItem, Opens, RunState, TellRow,
    Tone, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{motion, size, space, text, ActiveLook as _};

use super::needs::{Act, Need};
use super::{act, words, Panel, TaskState};
use crate::model::{CardId, ResourceId};
use crate::shell::creature;
use crate::shell::downloads::{DownloadIntent, Got};
use crate::shell::tools::Tool;
use crate::shell::{work, Place, Shell};

/// Downloads that ended and were not looked at since, for every window of a
/// profile.
#[derive(Default)]
pub(in crate::shell) struct Arrived(Vec<(ProfileId, SharedString, i64)>);

impl gpui::Global for Arrived {}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The small panel that comes out of the bell.
pub(in crate::shell) struct Bell {
    pub(in crate::shell) flyout: gpui::Entity<Flyout>,
    scroll: gpui::ScrollHandle,
    out: bool,
    /// Where the person was when it came out.
    stood: Option<Stood>,
    list: Rc<Cell<Bounds<Pixels>>>,
    /// The name of each group under the first, with the first line of it.
    starts: [Rc<Cell<Bounds<Pixels>>>; 2],
    /// It was called from elsewhere and opens with the next frame.
    asked: bool,
    _turns: gpui::Subscription,
}

impl Bell {
    pub(in crate::shell) fn new(cx: &mut Context<Shell>) -> Self {
        use gpui::AppContext as _;
        let flyout = cx.new(|cx| Flyout::new(cx));
        Self {
            _turns: cx.observe(&flyout, |s, _, cx| s.bell_turned(cx)),
            flyout,
            scroll: Default::default(),
            out: false,
            stood: None,
            list: Default::default(),
            starts: Default::default(),
            asked: false,
        }
    }

    /// How high it stands. Where the list is longer, no group ends it with
    /// its bare name.
    fn high(&self, room: Pixels) -> Pixels {
        let most = room.min(size::notices_high());
        let top = self.list.get().top();
        for start in &self.starts {
            let start = start.get();
            let (from, to) = (start.top() - top, start.bottom() - top + space::s8());
            if start.size.height > Pixels::ZERO && from < most && most < to {
                return if to <= room { to } else { from };
            }
        }
        most
    }
}

/// Where the person is. The bell lies over that, and leaves with it.
#[derive(PartialEq)]
struct Stood {
    scope: zephium_core::product::Scope,
    card: Option<CardId>,
    panel: Option<Panel>,
    tool: Tool,
    task: Option<ResourceId>,
    field: bool,
}

/// The lines as they stood last. What was dealt with leaves a gap that closes,
/// so the next line is not suddenly under the pointer.
#[derive(Default)]
pub(super) struct Lines {
    stood: Vec<(SharedString, Rc<Cell<Pixels>>)>,
    gaps: Vec<Gap>,
    turns: usize,
}

struct Gap {
    /// The line it stood under.
    after: Option<SharedString>,
    high: Pixels,
    turn: usize,
    since: Instant,
}

impl Lines {
    fn follow(&mut self, now: &[&Need]) {
        let there = |key: &SharedString| now.iter().any(|n| n.key == *key);
        self.gaps.retain(|gap| gap.since.elapsed() < motion::open());
        let mut after = None;
        for (key, high) in &self.stood {
            if there(key) {
                after = Some(key.clone());
            } else if high.get() > Pixels::ZERO {
                self.turns += 1;
                self.gaps.push(Gap {
                    after: after.clone(),
                    high: high.get(),
                    turn: self.turns,
                    since: Instant::now(),
                });
            }
        }
        let before = std::mem::take(&mut self.stood);
        self.stood = now
            .iter()
            .map(|need| {
                let known = before.iter().find(|(key, _)| *key == need.key);
                (
                    need.key.clone(),
                    known.map(|k| k.1.clone()).unwrap_or_default(),
                )
            })
            .collect();
    }

    fn high(&self, key: &SharedString) -> Rc<Cell<Pixels>> {
        let mut stood = self.stood.iter();
        stood
            .find(|(known, _)| known == key)
            .map(|(_, high)| high.clone())
            .unwrap_or_default()
    }

    fn gaps_after(&self, key: Option<&SharedString>) -> Vec<AnyElement> {
        let here = self.gaps.iter().filter(|gap| gap.after.as_ref() == key);
        here.map(|gap| {
            let high = gap.high;
            div()
                .flex_none()
                .with_animation(
                    ("bell-gap", gap.turn),
                    Animation::new(motion::open()),
                    move |el, t| el.h(high * (1. - t).powi(3)),
                )
                .into_any_element()
        })
        .collect()
    }
}

/// "14:20", or the day before it where that was not today.
fn when(date: zephium_core::tasks::Date, time: &str, today: zephium_core::tasks::Date) -> String {
    if date == today {
        time.to_owned()
    } else {
        format!("{}, {time}", words::say_day(date, today))
    }
}

pub(in crate::shell) fn moment(ms: i64, today: zephium_core::tasks::Date) -> Option<String> {
    let t = jiff::Timestamp::from_millisecond(ms).ok()?;
    let t = t.to_zoned(jiff::tz::TimeZone::system());
    let time = words::clock(t.hour() as u16 * 60 + t.minute() as u16);
    Some(when(words::local_date(&t)?, &time, today))
}

fn located(at: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    gpui::canvas(move |b, _, _| at.set(b), |_, _, _, _| ())
        .absolute()
        .inset_0()
}

fn measured(high: Rc<Cell<Pixels>>) -> impl IntoElement {
    gpui::canvas(move |b, _, _| high.set(b.size.height), |_, _, _, _| ())
        .absolute()
        .inset_0()
}

fn joined(parts: impl IntoIterator<Item = Option<SharedString>>) -> SharedString {
    let parts: Vec<_> = parts
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect();
    parts.join(" · ").into()
}

impl Shell {
    /// How much waits for the person, and how much only happened.
    pub fn bell(&self, cx: &gpui::App) -> (usize, usize) {
        (self.waits().len(), self.news(cx).len())
    }

    /// Everything that waits: what was asked, then the tasks whose hour came.
    pub(in crate::shell) fn waits(&self) -> Vec<Need> {
        #[cfg(test)]
        if let Some(pretend) = &self.work.pretend {
            return pretend.waits();
        }
        let mut all = self.needs();
        // What it would like to remember can wait longest.
        let last = all.iter().position(|n| n.key.starts_with("remember-"));
        let at = last.unwrap_or(all.len());
        let due = self.places.due.iter().map(|d| self.hour_came(d));
        all.splice(at..at, due.collect::<Vec<_>>());
        all
    }

    /// What waits in one workspace.
    pub(in crate::shell) fn waits_in(&self, place: crate::model::WorkspaceId) -> Vec<Need> {
        let all = self.waits().into_iter();
        all.filter(|need| need.place == Some(place)).collect()
    }

    fn hour_came(&self, due: &Due) -> Need {
        let away = due.space.and_then(|s| Some((s, self.other_space(s)?)));
        let elsewhere = away.as_ref().map(|(_, name)| name.clone());
        let (answers, opens) = if let Some((space, _)) = away {
            (vec![], Act::Space(space))
        } else {
            let mut answers = vec![];
            if due.moves {
                let words = if super::planner::hour_from_now().is_some() {
                    "In an hour"
                } else {
                    "Tomorrow"
                };
                answers.push((words.into(), ButtonKind::Bare, Act::Later(due.clone())));
            }
            answers.push(("Done".into(), ButtonKind::Usual, Act::Tick(due.task)));
            (answers, Act::Task(due.task))
        };
        Need {
            about: joined([
                Some(when(due.date, &due.time, self.today()).into()),
                elsewhere,
            ]),
            answers,
            opens: Some(opens),
            leaves: Some(Act::Heard(due.task)),
            ..Need::new(format!("due-{}", due.task), Sign::Clock, due.title.clone())
        }
    }

    /// What happened, the newest first.
    fn news(&self, cx: &gpui::App) -> Vec<Need> {
        let mut news: Vec<(i64, Need)> = Vec::new();
        for row in &self.page_notices {
            use crate::shell::page_notices::Response;
            let act = |response| Act::Notification(row.serial, response);
            let name = if row.text.title.is_empty() {
                row.site()
            } else {
                &row.text.title
            };
            let need = Need {
                means: row.text.body.clone().into(),
                about: joined([Some(row.site().to_owned().into()), self.moment(row.at)]),
                opens: Some(act(Response::Open)),
                leaves: Some(act(Response::Close)),
                more: vec![(Sign::Bell, "Silence this site", act(Response::Silence))],
                ..Need::new(
                    format!("notice-{}", row.serial),
                    Sign::Bell,
                    name.to_owned(),
                )
            };
            news.push((row.at, need));
        }
        let outcomes = &self.store.state.attention.outcomes;
        for task in self.finished() {
            let outcome = task.outcome.as_ref();
            let line = outcome.map(|o| o.line.clone()).unwrap_or_default();
            let at = outcomes.get(&task.id).and_then(|o| o.finished_ms);
            let need = Need {
                by: Some(RunState::Done),
                run: Some(task.id),
                means: if line == task.title { "".into() } else { line },
                about: joined([
                    outcome.and_then(|o| o.when.clone()),
                    task.space.clone(),
                    task.workspace.as_ref().map(|(_, name)| name.clone()),
                ]),
                opens: Some(Act::Open(task.id)),
                leaves: Some(Act::Looked(task.id)),
                ..Need::new(format!("done-{}", task.id), Sign::Agent, task.title.clone())
            };
            news.push((at.unwrap_or(0), need));
        }
        for (row, f) in self.findings() {
            let (title, change, detail) = self.finding_words(row, f);
            let (key, id) = (row.key, f.id.clone());
            let mut more = Vec::new();
            if f.task.is_none() {
                let ask = WatchAsk::MakeTask(key, id.clone());
                more.push((Sign::Task, "Make a task", Act::Watch(ask)));
            }
            let less = WatchAsk::Seen(key, id.clone(), true);
            more.push((Sign::Minus, "Less like this", Act::Watch(less)));
            let need = Need {
                about: detail.into(),
                opens: Some(Act::Finding(key, id.clone(), true)),
                leaves: Some(Act::Finding(key, id.clone(), false)),
                more,
                ..Need::new(
                    format!("watch-{}-{id}", key.task),
                    Sign::Show,
                    format!("{title} {change}"),
                )
            };
            news.push((f.at, need));
        }
        let profile = self.store.scope().0.profile;
        let arrived = cx.try_global::<Arrived>();
        for (_, id, at) in arrived.iter().flat_map(|a| &a.0).filter(|a| a.0 == profile) {
            let Some(d) = self.downloads.iter().find(|d| d.id == *id) else {
                continue;
            };
            let key = format!("got-{id}");
            let about = joined([self.moment(*at), Some(d.site.clone())]);
            let leaves = Some(Act::Got(id.clone()));
            let need = match &d.got {
                Got::Done => Need {
                    about,
                    opens: Some(Act::Download(DownloadIntent::Open(id.clone()))),
                    more: vec![(
                        Sign::Folder,
                        "Show in folder",
                        Act::Download(DownloadIntent::Show(id.clone())),
                    )],
                    leaves,
                    ..Need::new(key, Sign::Download, d.name.clone())
                },
                Got::Failed(why) => Need {
                    tone: Tone::Bad,
                    means: why.clone(),
                    about,
                    // It is over: nothing waits for this answer.
                    answers: vec![(
                        "Try again".into(),
                        ButtonKind::Bare,
                        Act::Download(DownloadIntent::Restart(id.clone())),
                    )],
                    leaves,
                    ..Need::new(key, Sign::Wrong, d.name.clone())
                },
                _ => continue,
            };
            news.push((*at, need));
        }
        news.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        news.into_iter().map(|(_, need)| need).collect()
    }

    fn moment(&self, ms: i64) -> Option<SharedString> {
        moment(ms, self.today()).map(Into::into)
    }

    /// A download came to its end.
    pub(in crate::shell) fn came_in(&self, id: SharedString, cx: &mut Context<Self>) {
        let profile = self.store.scope().0.profile;
        if self.store.link.private {
            return;
        }
        let list = &mut cx.default_global::<Arrived>().0;
        if !list.iter().any(|(_, known, _)| *known == id) {
            list.push((profile, id, now_ms()));
        }
    }

    pub(in crate::shell) fn got_seen(&self, id: &SharedString, cx: &mut Context<Self>) {
        let list = &mut cx.default_global::<Arrived>().0;
        let before = list.len();
        list.retain(|(_, known, _)| known != id);
        if list.len() != before {
            cx.refresh_windows();
        }
    }

    /// What the clock says: the words once, and the list until it is dealt
    /// with.
    pub(in crate::shell) fn rung(
        &mut self,
        said: zephium_core::product::Reminders,
        cx: &mut Context<Self>,
    ) {
        // The open list shows it already.
        if let Some(words) = said.say.filter(|_| !self.tools.bell.out) {
            self.say_once(words.into(), Sign::Clock, cx);
        }
        if self.places.due != said.due {
            self.places.due = said.due;
            cx.notify();
        }
    }

    /// Reads the clock again, after the one that was dealt with.
    pub(in crate::shell) fn ring(&mut self, heard: Option<ResourceId>, cx: &mut Context<Self>) {
        if let Some(id) = heard {
            self.places.due.retain(|d| d.task != id);
            cx.notify();
        }
        let minute = super::planner::now();
        let read = self.store.link.take_reminders(self.today(), minute, heard);
        cx.spawn(async move |this, cx| {
            let Ok(said) = read.await else { return };
            let _ = this.update(cx, |s, cx| s.rung(said, cx));
        })
        .detach();
    }

    /// A task in the list was changed somewhere.
    pub(in crate::shell) fn ring_again(&mut self, cx: &mut Context<Self>) {
        let revision = self.store.state.attention.revision;
        if !self.places.due.is_empty() && self.places.rung != revision {
            self.places.rung = revision;
            self.ring(None, cx);
        }
    }

    /// Puts a task off: an hour from now, or to tomorrow when the day is over.
    pub(super) fn put_off(&mut self, due: &Due, cx: &mut Context<Self>) {
        let today = self.today();
        let change = match super::planner::hour_from_now() {
            Some(m) => Change::Schedule(Some(today), Some(words::clock(m))),
            None => Change::Day(today.add_days(1)),
        };
        self.commit_plan(
            zephium_core::product::PlannerEdit::Change(vec![due.task], change),
            cx,
        );
        self.ring(Some(due.task), cx);
    }

    fn put_all_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for need in self.news(cx) {
            match need.leaves {
                // Said once for each it would be a row of messages.
                Some(Act::Finding(key, id, _)) => self.change_watch(WatchAsk::Seen(key, id, false)),
                Some(leaves) => self.need_act(&leaves, window, cx),
                None => {}
            }
        }
    }

    /// The question of a step the agent stopped before, for the place where
    /// one speaks with it.
    pub(in crate::shell) fn stop_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let mut need = self.stop_need()?;
        // What it was asked stands right above.
        need.about = "".into();
        Some(self.told(need, true, cx))
    }

    fn told(&self, need: Need, shown: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let key = need.key.clone();
        let id = |part: &str| SharedString::from(format!("{key}-{part}"));
        let press = |what: Act| {
            act(cx, move |this, window, cx| {
                if what.goes() {
                    this.leave_bell(window, cx);
                }
                this.need_act(&what, window, cx)
            })
        };
        let icon = if let Some(Act::Notification(serial, _)) = &need.opens {
            self.page_notices
                .iter()
                .find(|row| row.serial == *serial)
                .and_then(|row| self.board.borrow().icon(row.card, Some(row.site())))
        } else {
            None
        };
        let asks = need.asked.and_then(|run| {
            let mut given = self.work.given.iter();
            given.find(|item| item.run == Some(run))
        });
        let asks = asks.map(|item| {
            let doer = self.doer_face(&self.doer(&item.assignment.doer, item.task));
            work::mark(&doer, work::At::Asks, size::icon_m(), &look)
        });
        let lead = match need.by {
            _ if asks.is_some() => gpui::div().children(asks).into_any_element(),
            None if icon.is_some() => gpui::div()
                .size(size::icon_m())
                .children(icon.map(|image| gpui::img(image).size(size::icon_m())))
                .into_any_element(),
            Some(state) => match need.run {
                Some(run) => self.run_mark(run, state, size::icon_l(), &look),
                None => creature::at_work(state),
            },
            None => {
                let ink = match need.tone {
                    Tone::Plain | Tone::Good => look.ink.secondary,
                    Tone::Wait => look.status.wait.text,
                    Tone::Bad => look.status.bad.text,
                };
                Glyph::new(need.sign)
                    .size(size::icon_m())
                    .color(ink)
                    .into_any_element()
            }
        };
        let mut row = TellRow::new(need.key.clone(), need.asks)
            .lead(lead)
            .means(if need.plan.is_some() {
                "".into()
            } else {
                need.means
            })
            .over(need.over)
            .about(need.about)
            .shown(shown);
        for (name, value) in need.facts {
            row = row.fact(name, value);
        }
        if let Some(site) = &need.always {
            row = row.holds(self.always_tick(site, cx));
        }
        if let Some(steps) = need.plan.and_then(|id| self.render_plan(id, cx)) {
            row = row.holds(steps);
        }
        if let Some(asks) = need.asked.and_then(|run| self.program_asks(run, cx)) {
            row = asks.answers.into_iter().fold(row, TellRow::answer);
            if let Some(own) = asks.own {
                row = row.own(own);
            }
        }
        if let Some(opens) = need.opens {
            row = row.on_press(press(opens));
        }
        if !need.more.is_empty() {
            let items = need
                .more
                .into_iter()
                .enumerate()
                .map(|(n, (sign, name, what))| {
                    MenuItem::new(id(&format!("more-{n}")), name)
                        .sign(sign)
                        .on_press(press(what))
                });
            let menu = Menu::new(id("menu"), size::menu_choices()).group(items.collect());
            let name = id("more");
            row = row.tool(
                Opens::new(
                    id("opens"),
                    move |open, press| {
                        Button::icon(name, Sign::More, "More")
                            .size(ButtonSize::Small)
                            .kind(ButtonKind::Bare)
                            .on(open)
                            .on_press(move |w, cx| press(w, cx))
                    },
                    Body::Menu(menu),
                )
                .anchor(gpui::Anchor::TopRight),
            );
        }
        if let Some(leaves) = need.leaves {
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let found = matches!(leaves, Act::Finding(..));
            let button = Button::icon(id("leaves"), Sign::Close, "Put away")
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
                .on_press(press(leaves));
            #[cfg(all(debug_assertions, feature = "check-app"))]
            if found {
                let seen = self.connected.watch.seen.clone();
                return row
                    .tool(crate::shell::check::locate(button, seen))
                    .into_any_element();
            }
            row = row.tool(button);
        }
        // The plain next step stands first, under the words.
        for (n, (name, kind, what)) in need.answers.into_iter().rev().enumerate() {
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let found = matches!((&what, self.places.due.first()), (Act::Tick(id), Some(d)) if d.task == *id);
            let button = Button::new(id(&n.to_string()), name)
                .kind(kind)
                .size(ButtonSize::Small)
                .disabled(need.waits)
                .on_press(press(what));
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let button = {
                let target = if found {
                    self.places.answer.clone()
                } else {
                    Default::default()
                };
                crate::shell::check::locate(button, target)
            };
            row = row.answer(button);
        }
        row.into_any_element()
    }

    /// Opens the bell from elsewhere: a key, the day, the launcher.
    pub fn show_bell(&mut self, cx: &mut Context<Self>) {
        self.tools.bell.asked = !self.store.link.private;
        gpui::App::notify(cx, self.side.layer.entity_id());
    }

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn bell_out(&self) -> bool {
        self.tools.bell.out
    }

    /// Goes from the bell to what one of its lines is about.
    fn leave_bell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tools.bell.flyout.update(cx, |flyout, cx| {
            flyout.close(window, cx);
            cx.notify();
        });
    }

    fn stood(&self) -> Stood {
        Stood {
            scope: self.store.scope().0,
            card: match self.place {
                Place::Closing(_) => None,
                place => place.card(),
            },
            panel: self.places.open,
            tool: self.tools.tool,
            task: self.places.planner.task_opened(),
            field: self.field.open,
        }
    }

    /// Whatever took the person elsewhere, the bell doesn't stay behind.
    pub(in crate::shell) fn follow_bell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.stood();
        let Some(stood) = &mut self.tools.bell.stood else {
            return;
        };
        // The field gives way to the bell as it comes.
        stood.field &= now.field;
        if *stood != now {
            self.tools.bell.stood = None;
            cx.defer_in(window, |s, window, cx| s.leave_bell(window, cx));
        }
    }

    /// The bell was opened or closed.
    fn bell_turned(&mut self, cx: &mut Context<Self>) {
        let out = self.tools.bell.flyout.read(cx).is_open();
        if std::mem::replace(&mut self.tools.bell.out, out) != out {
            // What left while nobody looked leaves no gap.
            self.places.lines = Lines::default();
            self.tools.bell.stood = out.then(|| self.stood());
            self.tools.bell.list.take();
            if out {
                self.quiet_bell(cx);
            }
        }
        gpui::App::notify(cx, self.side.layer.entity_id());
    }

    /// What comes out of the bell, and how large it may be.
    pub(in crate::shell) fn bell_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (gpui::Size<Pixels>, AnyElement) {
        self.follow_bell(window, cx);
        if std::mem::take(&mut self.tools.bell.asked) {
            self.tools.bell.flyout.update(cx, |flyout, cx| {
                flyout.open(window, cx);
                cx.notify();
            });
            // Nobody is told of what turns while the window is drawn.
            cx.defer_in(window, |s, _, cx| s.bell_turned(cx));
        }
        let room = window.viewport_size().height - space::s8() * 2.;
        let out = self.tools.bell.flyout.read(cx).is_out();
        if out && self.tools.bell.list.get().size.height == Pixels::ZERO {
            // It is measured as it comes.
            window.request_animation_frame();
        }
        let most = gpui::size(size::notices(), self.tools.bell.high(room));
        let content = if out {
            self.render_bell(most.width, window, cx)
        } else {
            div().into_any_element()
        };
        (most, content)
    }

    fn render_bell(
        &mut self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wide = width - space::s8() * 2.;
        let shown = window.last_input_was_keyboard() || window.last_input_was_touch();
        let (waits, news) = (self.waits(), self.news(cx));
        if self.reduce() {
            self.places.lines = Lines::default();
        } else {
            let all: Vec<_> = waits.iter().chain(&news).collect();
            self.places.lines.follow(&all);
        }
        let lines = &self.places.lines;
        let bell = &self.tools.bell;
        bell.starts
            .iter()
            .for_each(|start| start.set(Default::default()));
        let mut list = div()
            .relative()
            .flex()
            .flex_col()
            .p(space::s8())
            .child(located(bell.list.clone()));
        if waits.is_empty() && news.is_empty() {
            list = list.child(div().pb(space::s16()).child(self.all_quiet(cx)));
        }
        list = list.children(lines.gaps_after(None));
        for (key, name, rows) in [
            ("bell-waits", "Needs you", waits),
            ("bell-news", "While you were away", news),
        ] {
            if rows.is_empty() {
                continue;
            }
            // How many wait is worth knowing, how much happened is not.
            let count = if key == "bell-waits" { rows.len() } else { 0 };
            let clear = (key == "bell-news").then(|| {
                Button::new("clear-news", "Clear")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, w, cx| s.put_all_away(w, cx)))
            });
            let head = div()
                .flex()
                .flex_none()
                .items_end()
                .child(div().flex_1().child(GroupHead::new(key, name, count)))
                .children(clear.map(|clear| div().pb(space::s2()).child(clear)));
            let mut rows = rows.into_iter().flat_map(|need| {
                let high = lines.high(&need.key);
                let gaps = lines.gaps_after(Some(&need.key));
                let row = div()
                    .relative()
                    .flex_none()
                    .child(self.told(need, shown, cx))
                    .child(measured(high))
                    .into_any_element();
                std::iter::once(row).chain(gaps)
            });
            let start = div()
                .relative()
                .flex_none()
                .child(head)
                .children(rows.next());
            let start = if key == "bell-news" {
                start.child(located(bell.starts[0].clone()))
            } else {
                start
            };
            list = list.child(start).children(rows);
        }
        let watched = self.connected.watch.rows.len();
        if watched > 0 {
            let open = self.places.watching;
            let body = self.watching(wide, shown, cx);
            let high = self.places.watching_high.clone();
            let guess = high.get().max(place::row());
            let body = div().relative().child(body).child(measured(high));
            list = list
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(GroupHead::new("bell-watching", "Watching", watched).folds(
                            open,
                            act(cx, |s, _, cx| {
                                s.places.watching = !s.places.watching;
                                cx.notify();
                            }),
                        ))
                        .child(located(bell.starts[1].clone())),
                )
                .child(Fold::new(
                    "bell-watches",
                    open,
                    guess,
                    vec![body.into_any_element()],
                ));
        }
        div()
            .id("bell-list")
            .role(gpui::Role::List)
            .aria_label("Notifications")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.tools.bell.scroll)
            .step(text::body())
            .text_color(cx.look().ink.primary)
            .child(list)
            .into_any_element()
    }

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn first_due(&self) -> Option<ResourceId> {
        self.places.due.first().map(|d| d.task)
    }

    #[cfg(test)]
    pub(in crate::shell) fn fold_watches(&mut self, open: bool, cx: &mut Context<Self>) {
        self.places.watching = open;
        self.tools.bell.scroll.scroll_to_bottom();
        cx.notify();
    }

    fn all_quiet(&self, cx: &Context<Self>) -> Empty {
        let tasks = self.places.tasks.tasks.iter();
        let running = tasks.filter(|t| t.state == TaskState::Running).count();
        let about = match running {
            0 => "Questions from pages and agents, finished work and downloads come here.".into(),
            1 => "One agent is at work. What it asks and finds comes here.".into(),
            n => format!("{n} agents are at work. What they ask and find comes here."),
        };
        let empty = Empty::new("Nothing new", about);
        if running == 0 {
            return empty;
        }
        empty.action(
            Button::new("see-tasks", "Show them")
                .size(ButtonSize::Small)
                .on_press(act(cx, |this, window, cx| {
                    this.leave_bell(window, cx);
                    this.bring(Panel::Tasks, cx)
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::bench;

    /// Whether it is out once everything has been drawn and has come to rest.
    fn out(b: &mut bench::Bench) -> anyhow::Result<bool> {
        for _ in 0..3 {
            b.everything()?;
            b.settle(|_| true, |_| true)?;
        }
        Ok(b.read(|s| s.tools.bell.out))
    }

    #[test]
    fn the_bell_leaves_with_the_place_it_lay_over() -> anyhow::Result<()> {
        bench::run(|b| {
            let went: [fn(&mut Shell, &mut Window, &mut Context<Shell>); 4] = [
                |s, _, cx| s.show_panel(Some(Panel::Tasks), cx),
                |s, w, cx| s.show_tool(Tool::Notes, w, cx),
                |s, _, cx| s.show_panel(None, cx),
                |s, w, cx| s.show_tool(Tool::Home, w, cx),
            ];
            for goes in went {
                b.update(|s, _, cx| s.show_bell(cx))?;
                assert!(out(b)?, "it came and stayed");
                // What only changes in the same place leaves it alone.
                b.update(|_, _, cx| cx.notify())?;
                assert!(out(b)?);
                b.update(goes)?;
                assert!(!out(b)?, "it left with the place");
            }
            b.update(|s, _, cx| s.show_bell(cx))?;
            assert!(out(b)?);
            b.update(|s, w, cx| s.new_field(w, cx))?;
            assert!(!out(b)?);
            assert!(
                b.update(|s, w, cx| s.field.focused(w, cx))?,
                "the field keeps the keyboard"
            );
            Ok(())
        })
    }

    #[test]
    fn no_group_ends_a_long_list_with_its_bare_name() -> anyhow::Result<()> {
        bench::run(|b| {
            b.update(|s, _, _| {
                let bell = &s.tools.bell;
                let at = |top: Pixels, high: Pixels| {
                    Bounds::new(gpui::point(Pixels::ZERO, top), gpui::size(high, high))
                };
                let most = size::notices_high();
                bell.list.set(at(space::s32(), most * 2.));
                assert_eq!(bell.high(most * 2.), most);
                let from = most - space::s16();
                bell.starts[0].set(at(space::s32() + from, space::s32() * 2.));
                let whole = from + space::s32() * 2. + space::s8();
                assert_eq!(bell.high(most * 2.), whole, "with its first line");
                assert_eq!(bell.high(most), from, "or not at all");
            })
        })
    }
}
