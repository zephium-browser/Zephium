//! The one thing that stands large, as it is and with what can be done with
//! it. What is filled is what Return does.

use gpui::{AnyElement, Context, IntoElement as _, ParentElement as _, SharedString};
use zephium_core::product::ResourceId;
use zephium_core::tasks::Date;
use zephium_find::doing::Doing;
use zephium_find::{Found, What};
use zephium_search::Quick;
use zephium_ui::parts::launcher::{Days, Do, Face, Stage};
use zephium_ui::parts::{ButtonKind, StandMark};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, ActiveLook as _};

use super::draw::keys;
use super::{today, Launcher};
use crate::shell::creature::{self, State};
use crate::shell::over::commands::{self, Stand};
use crate::shell::places::planner::{self, stand};
use crate::shell::places::words;

/// The days one can put a task on with one press.
const WEEK: i32 = 7;

pub(super) type Does = (Vec<Do>, Vec<(Sign, Do)>);

/// A number and its unit apart, so the unit can be quieter.
fn parts(value: &str) -> (SharedString, SharedString) {
    let unit = |unit: &str| {
        unit.chars()
            .all(|c| c.is_alphabetic() || "°²³/%".contains(c))
    };
    match value.rsplit_once(' ') {
        Some((number, of)) if unit(of) && number.ends_with(|c: char| c.is_ascii_digit()) => {
            (number.to_owned().into(), of.to_owned().into())
        }
        _ => (value.to_owned().into(), SharedString::default()),
    }
}

/// Longer words stand smaller, so that they are there whole.
const LOUD: usize = 56;

impl Launcher {
    /// A sign where something has no picture of its own.
    pub(super) fn sign_lead(&self, sign: Sign, cx: &Context<Self>) -> AnyElement {
        Glyph::new(sign)
            .size(size::icon_l())
            .color(cx.look().ink.secondary)
            .into_any_element()
    }

    /// A page as it was seen last, or its site's letter in its colour.
    pub(super) fn page_face(&mut self, found: &Found, cx: &mut Context<Self>) -> Face {
        let url = found.url.clone().unwrap_or_default();
        let site = crate::media::site(&url).unwrap_or_else(|| found.name.clone());
        let letter = Face::Letter {
            name: site.into(),
            tint: self.site_tint(&url, cx),
        };
        match self.seen(found, cx) {
            Some(picture) => Face::Seen {
                picture,
                came: self.icons.came(&url),
                under: Box::new(letter),
            },
            None => letter,
        }
    }

    /// What it is, with nothing yet that can be done with it.
    pub(super) fn large(&mut self, found: &Found, cx: &mut Context<Self>) -> Stage {
        self.who = None;
        let line = |words: &str| SharedString::from(words.to_owned());
        let mut stage = Stage {
            title: line(&found.name),
            held: self.held,
            ..Stage::default()
        };
        match &found.what {
            What::App(id) => {
                let (icon, tint) = self.large_icon(&found.what, cx);
                stage.face = Some(Face::Icon { icon, tint });
                stage.going = self.running.contains(id);
                if stage.going {
                    stage.lines = vec!["Running".into()];
                }
            }
            What::File(_) | What::Files(_) => {
                let one = match &found.what {
                    What::Files(name) => self.files.of(name, "").into_iter().next(),
                    _ => None,
                };
                let what = one.map_or_else(|| found.what.clone(), |one| one.what);
                let (icon, _) = self.large_icon(&what, cx);
                stage.face = Some(Face::Icon { icon, tint: None });
                stage.lines = vec![line(&found.detail)];
            }
            What::Copied(id) => return self.large_piece(*id, cx),
            What::Task(id) => return self.large_task(*id, &found.name, cx),
            What::NewTask(words) => return self.large_new_task(words, cx),
            What::Answer(quick) => return self.large_figure(quick),
            What::Search { words, .. } => {
                stage.title = line(words);
                let engine = self.around.reader();
                let engine = engine.map(|reader| reader.engine().name());
                stage.lines = vec![match engine {
                    Some(name) => format!("Search the web with {name}").into(),
                    None => "Search the web".into(),
                }];
            }
            What::Ask(words) => {
                stage.title = line(words);
                stage.lead = Some(self.who(State::Rests));
                stage.lines = vec![creature::ask()];
            }
            What::Command(id) | What::Turn(id, _) => self.large_command(id, found, &mut stage, cx),
            What::Note(id) => {
                stage.lead = Some(self.sign_lead(Sign::Note, cx));
                let begins = self.notes.begins(*id);
                stage.lines = vec![begins.unwrap_or_else(|| found.detail.clone()).into()];
            }
            What::NewNote(_) => {
                stage.lead = Some(self.sign_lead(Sign::Note, cx));
                stage.lines = vec!["A new note".into()];
            }
            _ if found.url.is_some() => {
                stage.face = Some(self.page_face(found, cx));
                let site = found.url.as_deref().and_then(crate::media::site);
                let site = site.filter(|site| *site != found.name);
                stage.lines.extend(site.map(SharedString::from));
                if matches!(found.what, What::Card(..)) {
                    stage
                        .lines
                        .extend(found.tag.clone().map(SharedString::from));
                }
            }
            what => {
                stage.lead = Some(match what {
                    What::Run(_) => self.mark(found, cx),
                    _ => self.sign_lead(super::draw::sign_of(what), cx),
                });
                let going = |id: &ResourceId| self.works.iter().any(|w| w.run == *id && w.going);
                stage.going = matches!(what, What::Run(id) if going(id));
                stage.lines = vec![match what {
                    What::Workspace(_) if found.detail.is_empty() => "Workspace".into(),
                    _ => line(&found.detail),
                }];
            }
        }
        let written = matches!(found.what, What::Note(_) | What::NewNote(_));
        stage.loud = stage.face.is_none() && !written && stage.title.chars().count() <= LOUD;
        stage
    }

    fn large_command(
        &self,
        id: &'static str,
        found: &Found,
        stage: &mut Stage,
        cx: &Context<Self>,
    ) {
        let said = match commands::stand(id, &self.here) {
            Stand::None if self.cleared == Some(id) => Some("Cleared".to_owned()),
            Stand::None => None,
            Stand::On(on) => {
                let what = found.what.clone();
                let press = self.press(cx, move |this, window, cx| {
                    // The switch turns it to the other side, whatever was said.
                    if let What::Command(id) | What::Turn(id, _) = what {
                        this.turn(id, None, window, cx);
                    }
                });
                stage.face = Some(Face::Switch { on, press });
                Some(if on { "On" } else { "Off" }.to_owned())
            }
            Stand::Is(value) => Some(value),
            Stand::Left(minutes, true) => Some(format!("Paused, {minutes} min left")),
            Stand::Left(minutes, false) => Some(format!("{minutes} min left")),
        };
        if stage.face.is_none() {
            stage.lead = Some(self.sign_lead(commands::sign(id), cx));
        }
        stage.lines.extend(said.map(SharedString::from));
        stage.lines.push(found.detail.clone().into());
    }

    fn large_figure(&self, quick: &Quick) -> Stage {
        let typed = SharedString::from(self.typed.trim().to_owned());
        if let Some(meaning) = &self.meaning {
            return Stage {
                face: Some(Face::Figure {
                    value: meaning.word.clone(),
                    unit: SharedString::default(),
                    about: meaning.sounds.clone(),
                }),
                title: meaning.says.clone(),
                lines: vec![meaning.kind.clone()],
                held: self.held,
                ..Stage::default()
            };
        }
        let (value, unit) = parts(&quick.value);
        let label = Some(quick.label.clone()).filter(|label| label != "To");
        Stage {
            face: Some(Face::Figure {
                value,
                unit,
                about: SharedString::default(),
            }),
            title: match &quick.from {
                Some((name, value)) if name == "From" => value.clone().into(),
                _ => typed,
            },
            lines: label.into_iter().map(SharedString::from).collect(),
            held: self.held,
            ..Stage::default()
        }
    }

    fn week(
        &self,
        on: Option<Date>,
        time: Option<String>,
        cx: &Context<Self>,
        moves: impl Fn(&mut Self, Date, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let first = today();
        let week: Vec<_> = (0..WEEK).filter_map(|n| first.add_days(n)).collect();
        let days = week.iter().map(|day| {
            let whole = words::say_whole_day(*day);
            let name = whole.chars().take(3).collect::<String>();
            [
                name.into(),
                day.day().to_string().into(),
                SharedString::from(whole),
            ]
        });
        let this = cx.weak_entity();
        Days {
            days: days.collect(),
            chosen: week.iter().position(|day| Some(*day) == on),
            time: time.map(SharedString::from),
            press: std::rc::Rc::new(move |i, _, cx| {
                if let Some(day) = first.add_days(i as i32) {
                    let _ = this.update(cx, |this, cx| moves(this, day, cx));
                }
            }),
        }
        .into_any_element()
    }

    /// A day that isn't among those of the strip is said.
    fn far_day(&self, day: Option<Date>) -> Vec<SharedString> {
        let first = today();
        let near = |day: Date| (0..WEEK).any(|n| first.add_days(n) == Some(day));
        match day {
            Some(day) if near(day) => Vec::new(),
            Some(day) if day < first => {
                vec![format!("Was due {}", super::in_words(&words::say_day(day, first))).into()]
            }
            Some(day) => vec![words::say_whole_day(day).into()],
            None => vec!["No day".into()],
        }
    }

    fn large_task(&mut self, id: ResourceId, name: &str, cx: &mut Context<Self>) -> Stage {
        let task = self.task_known(id);
        let day = task
            .as_ref()
            .and_then(crate::shell::places::planner::day)
            .filter(|_| !self.is_ticked(id));
        let facts = task.as_ref().map(|task| planner::facts(task, today()));
        let facts = facts.unwrap_or_default().join(", ");
        let time = task.and_then(|task| task.time);
        Stage {
            lead: Some(self.task_mark(id, name, cx)),
            title: name.to_owned().into(),
            lines: if self.is_ticked(id) {
                vec!["Done".into()]
            } else {
                let mut lines = self.far_day(day);
                lines.push(facts.into());
                lines
            },
            inside: (!self.is_ticked(id)).then(|| {
                self.week(day, time, cx, move |this, day, cx| {
                    this.move_task(id, day, cx)
                })
            }),
            held: self.held,
            ..Stage::default()
        }
    }

    fn large_new_task(&mut self, typed: &str, cx: &mut Context<Self>) -> Stage {
        let task = self.new_task(typed);
        let day = task.as_ref().and_then(|task| task.due);
        let time = task.as_ref().and_then(|task| task.due_time.clone());
        let title = task.map_or_else(|| typed.to_owned(), |task| task.title);
        Stage {
            lead: Some(
                StandMark::new(stand(zephium_core::product::TaskState::Ready, false))
                    .into_any_element(),
            ),
            title: title.into(),
            lines: self.far_day(day),
            inside: Some(self.week(day, time, cx, |this, day, cx| {
                this.tasks.day = Some(day);
                cx.notify();
            })),
            held: self.held,
            ..Stage::default()
        }
    }

    /// The one who does it, as large as a sign.
    pub(super) fn who(&self, state: State) -> AnyElement {
        gpui::div()
            .child(creature::small(state, size::launcher_lead()))
            .into_any_element()
    }

    /// One thing to do with what is chosen.
    pub(super) fn deed_for(
        &self,
        id: &'static str,
        name: impl Into<SharedString>,
        keys: impl Into<SharedString>,
        cx: &Context<Self>,
        does: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> Do {
        Do {
            id,
            name: name.into(),
            keys: keys.into(),
            kind: ButtonKind::Soft,
            press: self.press(cx, does),
        }
    }

    /// The one who does it, as large as it gets. It is held while it is seen.
    pub(super) fn who_large(&mut self, state: State) -> Option<Face> {
        if self.who.as_ref().is_none_or(|(of, _)| *of != state) {
            self.who = Some((state, creature::large(state)?));
        }
        let (_, picture) = self.who.as_ref()?;
        Some(Face::Who(picture.clone()))
    }

    /// What Return does with it.
    fn first_deed(&self, name: impl Into<SharedString>, found: &Found, cx: &Context<Self>) -> Do {
        let of = found.clone();
        Do {
            kind: ButtonKind::Main,
            ..self.deed_for("do-main", name, "↩", cx, move |this, window, cx| {
                this.pick(of.clone(), window, cx);
            })
        }
    }

    pub(super) fn more_deed(&self, found: &Found, cx: &Context<Self>) -> Option<(Sign, Do)> {
        let of = found.clone();
        self.has_more(found).then(|| {
            let more = self.deed_for(
                "do-more",
                "More",
                keys("⇥", "Tab"),
                cx,
                move |this, window, cx| this.about(of.clone(), window, cx),
            );
            (Sign::More, more)
        })
    }

    /// What can be done with it, the likeliest first.
    pub(super) fn does_for(&self, found: &Found, cx: &Context<Self>) -> Does {
        let more = self.more_deed(found, cx).into_iter().collect::<Vec<_>>();
        let verb = self.verb(&found.what);
        match &found.what {
            What::Search { .. } => return (self.search_deeds(found, cx), Vec::new()),
            What::Copied(id) => return self.piece_deeds(*id, found, cx),
            What::Answer(quick) if quick.copy.is_empty() => return Default::default(),
            What::Answer(_) if self.meaning.is_some() => {
                let look = self.deed_for(
                    "do-search",
                    "Look it up",
                    keys("⇧↩", "Shift ↩"),
                    cx,
                    |this, window, cx| this.search(window, cx),
                );
                return (vec![self.first_deed(verb, found, cx), look], Vec::new());
            }
            What::NewTask(words) => {
                let words = words.clone();
                let note = self.deed_for(
                    "do-note",
                    "Keep as a note",
                    keys("⌘N", "Ctrl N"),
                    cx,
                    move |this, window, cx| this.begin_note(&words, window, cx),
                );
                return (vec![self.first_deed("Add task", found, cx), note], more);
            }
            What::Task(id) => {
                let id = *id;
                let open = self.deed_for(
                    "do-open",
                    "Open",
                    keys("⌘O", "Ctrl O"),
                    cx,
                    |this, window, cx| this.open_there(window, cx),
                );
                let tick = Do {
                    kind: ButtonKind::Main,
                    ..self.deed_for("do-main", verb, "↩", cx, move |this, _, cx| {
                        this.tick_task(id, !this.is_ticked(id), cx);
                    })
                };
                return (vec![tick, open], more);
            }
            What::Note(_) => {
                let open = self.deed_for(
                    "do-open",
                    "Open whole",
                    keys("⌘O", "Ctrl O"),
                    cx,
                    |this, window, cx| this.open_there(window, cx),
                );
                return (vec![self.first_deed(verb, found, cx), open], more);
            }
            _ => {}
        }
        let verb = match &found.what {
            What::App(_) if verb == "Switch" => "Switch to it",
            _ => verb,
        };
        let mut does = Vec::with_capacity(3);
        if !self.is_so(&found.what) {
            does.push(self.first_deed(verb, found, cx));
        }
        let is_command = matches!(found.what, What::Command(_) | What::Turn(..));
        if self.has_more(found) && !is_command && !matches!(found.what, What::Files(_)) {
            let most = if matches!(found.what, What::App(_)) {
                2
            } else {
                1
            };
            let all = self.all(found, "", cx).into_iter().skip(1);
            let all = all.filter_map(|row| match row.what {
                What::Do(Doing::AskWord | Doing::Keys(_) | Doing::NoKeys | Doing::Word(_)) => None,
                What::Do(doing) => Some((row.name, doing)),
                _ => None,
            });
            for (i, (name, doing)) in all.take(most).enumerate() {
                let of = found.clone();
                let second = i == 0;
                does.push(self.deed_for(
                    if second { "do-second" } else { "do-third" },
                    name,
                    if second {
                        keys("⌥↩", "Alt ↩")
                    } else {
                        SharedString::default()
                    },
                    cx,
                    move |this, window, cx| {
                        this.about(of.clone(), window, cx);
                        this.does(doing.clone(), window, cx);
                    },
                ));
            }
        }
        (does, more)
    }

    /// Words that lead to nothing of theirs can still go four ways.
    fn search_deeds(&self, found: &Found, cx: &Context<Self>) -> Vec<Do> {
        let mut does = vec![self.first_deed("Search", found, cx)];
        if self.around.private() {
            return does;
        }
        let words = found.name.clone();
        let ask = words.clone();
        does.push(self.deed_for(
            "do-ask",
            "Ask",
            keys("⌘↩", "Ctrl ↩"),
            cx,
            move |this, window, cx| this.ask_here(ask.clone(), window, cx),
        ));
        let note = words.clone();
        does.push(self.deed_for(
            "do-note",
            "Note",
            keys("⌘N", "Ctrl N"),
            cx,
            move |this, window, cx| this.begin_note(&note, window, cx),
        ));
        does.push(self.deed_for(
            "do-task",
            "Task",
            keys("⌘T", "Ctrl T"),
            cx,
            move |this, window, cx| this.keep_task(&words, window, cx),
        ));
        does
    }
}
