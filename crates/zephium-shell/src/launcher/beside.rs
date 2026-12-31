//! What is seen beside the rows: the chosen thing itself, where there is
//! something of it to see. What stands there stays while somebody types, and
//! what comes too late waits until the thing is chosen again.

use std::time::Duration;

use gpui::{Context, IntoElement as _, ScrollHandle, SharedString, Task};
use zephium_core::product::ResourceId;
use zephium_core::tasks::Date;
use zephium_find::{Found, What};
use zephium_ui::parts::launcher::{Beside, Days, Face, PieceLook};

use super::{today, Launcher};
use crate::shell::places::{planner, words};

/// So long its look may take for a thing that was just chosen. Its row was read
/// by then, and nothing moves for it any more.
const COMES: Duration = Duration::from_millis(320);
/// The days one can put a task on with one press.
const WEEK: i32 = 7;

#[derive(Default)]
pub(super) struct Seen {
    /// What stands there.
    shown: Option<Found>,
    /// What is chosen.
    of: Option<What>,
    /// Runs while its look may still come.
    waits: Option<Task<()>>,
    late: bool,
    note: ScrollHandle,
}

impl Seen {
    pub fn what(&self) -> Option<&What> {
        self.shown.as_ref().map(|found| &found.what)
    }
}

enum Look {
    There,
    Coming,
    Nothing,
}

impl Launcher {
    /// What is seen beside the rows while this one is chosen.
    pub(super) fn beside(
        &mut self,
        chosen: Option<Found>,
        cx: &mut Context<Self>,
    ) -> Option<Beside> {
        if self.rests.is_none() {
            let what = chosen.as_ref().map(|found| &found.what);
            if self.seen.of.as_ref() != what {
                self.seen.of = what.cloned();
                self.seen.waits = None;
                self.seen.late = false;
            }
            let look = match &chosen {
                Some(found) if !self.seen.late => self.look_of(found, cx),
                _ => Look::Nothing,
            };
            match look {
                Look::There => {
                    self.seen.waits = None;
                    self.seen.shown = chosen;
                }
                Look::Coming if self.seen.waits.is_none() => {
                    self.seen.waits = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(COMES).await;
                        let _ = this.update(cx, |this, cx| {
                            this.seen.waits = None;
                            this.seen.late = true;
                            cx.notify();
                        });
                    }));
                }
                Look::Coming => {}
                Look::Nothing => self.seen.shown = None,
            }
        }
        let shown = self.seen.shown.clone()?;
        self.look(&shown, cx)
    }

    /// Whether there is something of it to see.
    fn look_of(&mut self, found: &Found, cx: &mut Context<Self>) -> Look {
        let is_there = |there: bool| if there { Look::There } else { Look::Nothing };
        match &found.what {
            What::Copied(id) => self.piece_is_there(*id, cx),
            What::Note(id) => is_there(self.begins(*id, found).is_some()),
            What::Task(_) => Look::There,
            What::NewTask(_) => is_there(self.tasks.is_open()),
            What::File(path) => match self.document(path, cx) {
                Some(Some(_)) => Look::There,
                Some(None) => Look::Nothing,
                None => Look::Coming,
            },
            What::Run(run) => is_there(self.run_look(*run, cx).is_some()),
            _ => match &found.url {
                None => Look::Nothing,
                Some(_) if self.seen(found, cx).is_some() => Look::There,
                Some(url) if self.icons.is_looked_for(url) => Look::Coming,
                Some(_) => Look::Nothing,
            },
        }
    }

    fn piece_is_there(&mut self, id: u64, cx: &mut Context<Self>) -> Look {
        let Some(entry) = self.entry(id).cloned() else {
            return Look::Nothing;
        };
        match self.piece_look(&entry, cx) {
            PieceLook::Picture(None, _) => Look::Coming,
            _ => Look::There,
        }
    }

    /// How a note goes on after its name.
    fn begins(&self, id: ResourceId, found: &Found) -> Option<SharedString> {
        let begins = self.notes.begins(id);
        let begins = begins.unwrap_or_else(|| {
            crate::shell::places::books::said(&found.name, &found.detail)
                .1
                .to_owned()
        });
        Some(begins.into()).filter(|begins: &SharedString| !begins.is_empty())
    }

    fn look(&mut self, found: &Found, cx: &mut Context<Self>) -> Option<Beside> {
        match &found.what {
            What::Copied(id) => {
                let entry = self.entry(*id).cloned()?;
                let look = self.piece_look(&entry, cx);
                Some(Beside {
                    face: Face::Piece(look, self.copied.reading.clone()),
                    about: self.origin(&entry),
                })
            }
            What::Note(id) => {
                let written = self.notes.when(*id).map(|at| {
                    let when = super::copied::when(at);
                    format!("Written {}", super::in_words(&when)).into()
                });
                Some(Beside {
                    face: Face::Piece(
                        PieceLook::Note(self.begins(*id, found)?),
                        self.seen.note.clone(),
                    ),
                    about: written.unwrap_or_else(|| "Note".into()),
                })
            }
            What::Task(id) => Some(self.task_look(*id, cx)),
            What::NewTask(words) => Some(self.new_task_look(words, cx)),
            What::Run(run) => self.run_look(*run, cx),
            What::File(path) => Some(Beside {
                face: Face::Seen(self.document(path, cx)??),
                // Its row says where it is.
                about: SharedString::default(),
            }),
            _ => {
                let picture = self.seen(found, cx)?;
                let site = found.url.as_deref().and_then(crate::media::site);
                let site = site.filter(|site| *site != found.name);
                let is_open = matches!(found.what, What::Card(..));
                let open = found.tag.as_ref().filter(|_| is_open);
                let open = open.map(|open| open.replacen("Open", "open", 1));
                let about = [site, open].into_iter().flatten().collect::<Vec<_>>();
                Some(Beside {
                    face: Face::Seen(picture),
                    about: about.join(", ").into(),
                })
            }
        }
    }

    /// The page an agent is on while it works, and what it found once it is
    /// done.
    fn run_look(&mut self, run: ResourceId, cx: &mut Context<Self>) -> Option<Beside> {
        let told = self.around.told(run, cx)?;
        let words = told.words.trim().split("\n\n").next().unwrap_or_default();
        if !told.going && !words.is_empty() {
            return Some(Beside {
                face: Face::Piece(
                    PieceLook::Note(crate::shell::answer::read::plain(words).into()),
                    self.seen.note.clone(),
                ),
                about: match told.pages.len() {
                    0 => SharedString::default(),
                    1 => "From one page".into(),
                    many => format!("From {many} pages").into(),
                },
            });
        }
        let seen = told.pages.iter().rev().find_map(|page| self.seen(page, cx));
        Some(Beside {
            face: Face::Seen(seen?),
            about: told.line,
        })
    }

    /// The coming days with this one chosen, and the time.
    fn week(
        &self,
        on: Option<Date>,
        time: Option<String>,
        says: Option<String>,
        cx: &Context<Self>,
        moves: impl Fn(&mut Self, Date, &mut Context<Self>) + 'static,
    ) -> Face {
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
        let loud = time.is_some();
        let days = Days {
            days: days.collect(),
            chosen: week.iter().position(|day| Some(*day) == on),
            says: time.or(says).unwrap_or_default().into(),
            loud,
            press: std::rc::Rc::new(move |i, _, cx| {
                if let Some(day) = first.add_days(i as i32) {
                    let _ = this.update(cx, |this, cx| moves(this, day, cx));
                }
            }),
        };
        Face::On(days.into_any_element())
    }

    fn task_look(&self, id: ResourceId, cx: &Context<Self>) -> Beside {
        let ticked = self.is_ticked(id);
        let task = self.task_known(id);
        let day = task.as_ref().and_then(planner::day).filter(|_| !ticked);
        let facts = task.as_ref().map(|task| planner::facts(task, today()));
        let facts = facts.unwrap_or_default().join(", ");
        let time = task.and_then(|task| task.time).filter(|_| !ticked);
        let far = if ticked {
            Some("Done".to_owned())
        } else {
            far_day(day)
        };
        Beside {
            face: self.week(day, time, far.clone(), cx, move |this, day, cx| {
                this.move_task(id, day, cx)
            }),
            about: if facts.is_empty() {
                "Press a day to move it there".into()
            } else {
                facts.into()
            },
        }
    }

    fn new_task_look(&self, typed: &str, cx: &Context<Self>) -> Beside {
        let task = self.new_task(typed);
        let day = task.as_ref().and_then(|task| task.due);
        let time = task.and_then(|task| task.due_time);
        Beside {
            face: self.week(day, time, far_day(day), cx, |this, day, cx| {
                this.tasks.day = Some(day);
                cx.notify();
            }),
            about: "Type a day and a time, or press a day".into(),
        }
    }
}

/// A day that isn't among those of the week is said.
fn far_day(day: Option<Date>) -> Option<String> {
    let first = today();
    let near = |day: Date| (0..WEEK).any(|n| first.add_days(n) == Some(day));
    match day {
        Some(day) if near(day) => None,
        Some(day) if day < first => Some(format!(
            "Was due {}",
            super::in_words(&words::say_day(day, first))
        )),
        Some(day) => Some(words::say_whole_day(day)),
        None => Some("No day".into()),
    }
}
