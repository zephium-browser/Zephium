//! What can be done with one thing. The same line and the same list, about
//! this thing only: typing narrows it, and words that name nothing in it go to
//! the thing itself. A setting with several values is chosen here too.

use std::time::Duration;

use gpui::{App, AppContext as _, Context, SharedString, Task, Window};
use zephium_core::product::Date;
use zephium_find::doing::{Doing, With as Things};
use zephium_find::{Found, Thing, What};

use super::copied::SORTS;
use super::{today, Asked, At, Deed, Launcher, Was};
use crate::shell::over::commands::{self, Change, Stand};
use crate::shell::places::words;

/// Stands for the task, which has its name already.
const DAY: &str = "x";
/// A round takes a moment to stand after it was asked for.
const SETTLES: Duration = Duration::from_millis(250);

/// "tomorrow", "Friday", "14 Mar".
fn whole_name(day: Date) -> String {
    let near = (2..7).any(|n| today().add_days(n) == Some(day));
    match words::say_whole_day(day).split_once(',') {
        Some((weekday, _)) if near => weekday.to_owned(),
        _ => super::in_words(&words::say_day(day, today())),
    }
}

pub(super) struct With {
    pub of: Found,
    /// What the line waits for, when that is all that is left to say.
    asks: Option<Asks>,
    /// What led here.
    was: Option<Was>,
    /// All files that fit the words, when it is about one of them.
    over: Option<Box<With>>,
}

impl With {
    pub fn led(self) -> Option<Was> {
        match self.over {
            Some(over) => over.led(),
            None => self.was,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asks {
    Write,
    Task,
    Word,
}

impl Launcher {
    /// Whether more can be done with it than what Return does.
    pub(super) fn has_more(&self, found: &Found) -> bool {
        match &found.what {
            What::Command(id) | What::Turn(id, _) => {
                let some = !commands::choices(id, &self.here).is_empty();
                some || found.key.is_some()
            }
            What::Answer(_)
            | What::Focus(_)
            | What::NewTask(_)
            | What::NewNote(_)
            | What::Run(_)
            | What::Ask(_)
            | What::Do(_)
            | What::Search { .. } => false,
            _ => true,
        }
    }

    /// The list is about the files that fit the words before.
    pub(super) fn is_among_files(&self) -> bool {
        let with = self.with.as_ref();
        with.is_some_and(|with| with.of.what == What::Files)
    }

    /// The words that led to what is chosen. Those that tell files apart are
    /// not for finding one.
    pub(super) fn led_by(&self) -> &str {
        let was = self.with.as_ref().and_then(|with| with.was.as_ref());
        let was = was.filter(|_| self.is_among_files());
        was.map_or(&self.typed, |was| &was.typed).trim()
    }

    /// The list is about the chosen thing now.
    pub(super) fn about(&mut self, of: Found, window: &mut Window, cx: &mut Context<Self>) {
        if self.with.is_some() && !self.is_among_files() || !self.has_more(&of) {
            return;
        }
        let was = Some(self.was());
        self.with = Some(With {
            of,
            asks: None,
            was,
            over: self.with.take().map(Box::new),
        });
        self.stop_looking();
        self.write("", window, cx);
        self.answer(cx);
    }

    /// Back to what led here, on the row it was.
    pub(super) fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(with) = &mut self.with else { return };
        if with.asks.take().is_some() {
            self.write("", window, cx);
        } else {
            let was = with.was.take();
            self.with = with.over.take().map(|over| *over);
            if let Some(was) = was {
                self.be_again(was, window, cx);
            }
            return;
        }
        self.answer(cx);
    }

    /// What the line says while nothing is typed.
    pub(super) fn hint(&self) -> SharedString {
        if self.gives.is_some() {
            return "Give it a shortcut".into();
        }
        let Some(with) = &self.with else {
            if self.asks_first() {
                return "Ask anything".into();
            } else if self.talk.is_some() {
                return "Ask something else".into();
            } else if self.notes.is_wide() {
                return "Find another note".into();
            } else if self.notes.is_open() {
                return "Find a note, or start one".into();
            } else if self.tasks.is_new() {
                return "What is to be done".into();
            } else if self.tasks.is_open() {
                return "Add a task, or find one".into();
            }
            let level = self.copied.level.as_ref();
            let only = level.and_then(|level| level.sort).map(|n| SORTS[n].0);
            let app = match self.at {
                At::Likely(i) if self.typed.is_empty() => self.likely.get(i),
                _ => None,
            };
            return match (level, self.taken().len()) {
                (None, _) if let Some(app) = app => self.leads_to(app),
                (None, _) => "Search, open or ask".into(),
                (_, 0) => match only {
                    Some("Pinned") => "Search what you pinned".into(),
                    Some(kind) => format!("Search {}", kind.to_lowercase()).into(),
                    None => "Search what you copied".into(),
                },
                (_, 1) => "1 taken, choose the next".into(),
                (_, many) => format!("{many} taken, in this order").into(),
            };
        };
        match (with.asks, &with.of.what) {
            (Some(Asks::Write), _) => "What to add",
            (Some(Asks::Task), _) => "What is to be done",
            (Some(Asks::Word), _) => "Your own short word for it",
            (_, What::Note(_)) => "Type to add, or choose",
            (_, What::Files) => "Type more of its name or a folder, or choose",
            (_, What::Workspace(_)) => "Type to find something in it, or choose",
            (_, What::Task(_)) => "Type a day, or choose",
            (_, What::Command(id) | What::Turn(id, _))
                if !commands::choices(id, &self.here).is_empty() =>
            {
                "Choose"
            }
            _ if self.on_site("a").is_some() => "Type to search it, or choose",
            _ => "What to do with it",
        }
        .into()
    }

    /// Its icon says what it is to who knows it, and this to everybody.
    fn leads_to(&self, app: &Found) -> SharedString {
        match self.is_open(&app.what) {
            true => format!("Switch to {}", app.name),
            false => format!("Open {}", app.name),
        }
        .into()
    }

    fn on_site(&self, words: &str) -> Option<String> {
        let url = self.with.as_ref()?.of.url.as_deref()?;
        self.around.reader()?.on_site(url, words)
    }

    /// The rows for the thing it is about.
    pub(super) fn choices(&mut self, cx: &App) {
        let Some(with) = &self.with else { return };
        let words = self.typed.trim();
        let (mut rows, mut under) = match with.asks {
            Some(asks) => (told(asks, words).into_iter().collect(), Vec::new()),
            None => (self.all(&with.of, words, cx), self.within(&with.of, words)),
        };
        // What is there already comes before what can be done or added.
        if !words.is_empty() {
            std::mem::swap(&mut rows, &mut under);
        }
        self.rows = rows;
        self.under = under;
        self.late.clear();
        self.meaning = None;
        self.web = None;
        let now = |row: &Found| matches!(row.what, What::Do(Doing::Choose(_, true)));
        self.at = At::Row(self.rows.iter().position(now).unwrap_or_default());
        self.by_keys = true;
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
    }

    pub(super) fn all(&self, of: &Found, words: &str, cx: &App) -> Vec<Found> {
        if of.what == What::Files {
            return self.files.of(self.led_by(), words);
        }
        if let What::Command(id) | What::Turn(id, _) = of.what {
            let choices = commands::choices(id, &self.here);
            if !choices.is_empty() {
                let words = words.to_lowercase();
                let fits = choices
                    .into_iter()
                    .filter(|(_, name, _)| name.to_lowercase().contains(&words));
                return fits
                    .map(|(value, name, is)| {
                        let choose = What::Do(Doing::Choose(value, is));
                        Found::from(&Thing::new(choose, name, 0.))
                    })
                    .collect();
            }
        }
        let copied = match of.what {
            What::Copied(id) => Some(id),
            _ => None,
        };
        let ways = copied.map(|id| self.ways(id)).unwrap_or_default();
        let piece = copied.and_then(|id| self.about_piece(id, &ways));
        let mind = self.around.mind();
        let own = of.key.as_deref().and_then(|key| mind.habits.word_of(key));
        let kept = of.url.as_deref().and_then(|url| mind.pages.at(url));
        // A day is only read behind a name.
        let day = words::read(&format!("{DAY} {words}"), today());
        let day = day.due.filter(|_| day.title == DAY);
        let things = Things {
            of,
            running: self.is_open(&of.what),
            bookmarked: kept.is_some_and(|page| page.kept),
            word: own,
            today: today(),
            day: day.map(|day| (day, whole_name(day))),
            search: if words.is_empty() {
                None
            } else {
                self.on_site(words)
            },
            piece,
            keys: self
                .owned(of)
                .map(|own| super::key_of(&own.of, cx).map(Into::into)),
        };
        let mut rows = things.list(words);
        if let What::Command(id) | What::Turn(id, _) = of.what {
            for row in &mut rows {
                if row.what == What::Do(Doing::Open) {
                    row.name = self.verb(&What::Command(id)).to_owned();
                }
            }
        }
        rows
    }

    /// It is asked to be what it is already.
    pub(super) fn is_so(&self, what: &What) -> bool {
        matches!(what, What::Turn(id, want)
            if commands::stand(id, &self.here) == Stand::On(*want))
    }

    /// What Return does with it, in a word.
    pub(super) fn verb(&self, what: &What) -> &'static str {
        match what {
            What::App(_) if self.is_open(what) => "Switch",
            What::Card(..) | What::Workspace(_) => "Go there",
            What::Search { .. } => "Search",
            What::Ask(_) => "Ask",
            What::Answer(_) => "Copy",
            What::Focus(_) | What::Workflow(_) => "Start",
            What::NewTask(_) => "Add",
            What::NewNote(_) => "Begin it",
            What::Run(run) if self.works.iter().any(|w| w.run == *run && w.going) => "See",
            What::Run(_) => "Read",
            What::Note(_) => "Write",
            What::Task(id) if self.is_ticked(*id) => "Not done",
            What::Task(_) => "Done",
            What::Turn(_, true) if self.is_so(what) => "On already",
            What::Turn(..) if self.is_so(what) => "Off already",
            What::Turn(_, true) => "Turn on",
            What::Turn(_, false) => "Turn off",
            What::Command(id) if self.cleared == Some(id) => "Bring it back",
            What::Command(id) => match commands::stand(id, &self.here) {
                Stand::On(true) => "Turn off",
                Stand::On(false) => "Turn on",
                Stand::Is(_) => "Change",
                Stand::Left(_, true) => "Go on",
                Stand::Left(_, false) => "Pause",
                Stand::None => commands::verb(id),
            },
            What::Do(_) => "",
            What::Copied(_) => "Paste",
            What::Files => "Show",
            _ => "Open",
        }
    }

    pub(super) fn does(&mut self, doing: Doing, window: &mut Window, cx: &mut Context<Self>) {
        let Some(with) = &mut self.with else { return };
        let of = with.of.clone();
        if let What::Copied(id) = of.what
            && !matches!(doing, Doing::Open | Doing::Copy(_))
        {
            return self.with_piece(id, doing, window, cx);
        }
        match doing {
            Doing::Open if matches!(of.what, What::Task(_)) => {
                self.deed(Deed::Go(of.what), window, cx);
            }
            Doing::Done | Doing::Day(_) if self.tasks.is_open() => {
                let What::Task(id) = of.what else { return };
                self.go_back(window, cx);
                match doing {
                    Doing::Day(day) => self.move_task(id, day, cx),
                    _ => self.tick_task(id, true, cx),
                }
            }
            Doing::Open => {
                self.go_back(window, cx);
                self.pick(of, window, cx);
            }
            Doing::Write(words) if words.is_empty() => self.ask(Asks::Write, window, cx),
            Doing::Task(words) if words.is_empty() => self.ask(Asks::Task, window, cx),
            Doing::AskWord => self.ask(Asks::Word, window, cx),
            Doing::Word(_) if self.around.private() => self.tell_failed(cx),
            Doing::Word(word) => {
                let Some(key) = of.key else { return };
                let said = if word.is_empty() {
                    "Forgotten".to_owned()
                } else {
                    format!("“{word}” leads to {}", of.name)
                };
                self.around.give(word, key, of.name);
                with.asks = None;
                self.go_back(window, cx);
                self.tell(said, cx);
            }
            Doing::Choose(value, _) => {
                if let What::Command(id) | What::Turn(id, _) = of.what {
                    let change = commands::choose(id, &value);
                    self.go_back(window, cx);
                    if let Some(change) = change {
                        self.change(id, change, window, cx);
                    }
                }
            }
            Doing::Copy(text) => {
                super::copy(text, cx);
                self.close(cx);
            }
            Doing::Search { url, words } => {
                let search = What::Search { url, words };
                self.pick(Found::from(&Thing::new(search, "", 0.)), window, cx);
            }
            Doing::Behind => {
                if let Some(url) = of.url {
                    self.deed(Deed::Behind(url), window, cx);
                }
            }
            Doing::Keys(_) => {
                if let Some(own) = self.owned(&of) {
                    self.begin_giving(own, window, cx);
                }
            }
            Doing::NoKeys => {
                let Some(own) = self.owned(&of) else { return };
                self.go_back(window, cx);
                super::take_away(&own.of, cx);
                self.tell(format!("{} has no shortcut now", own.name), cx);
            }
            Doing::Hide | Doing::Quit => {
                let What::App(id) = of.what else { return };
                if doing == Doing::Hide {
                    crate::outside::hide(&id);
                } else {
                    crate::outside::quit(&id);
                }
                // The one they came from isn't there to go back to.
                let front = self.running.first() == Some(&id);
                cx.emit(if front { Asked::Away } else { Asked::Back });
            }
            Doing::Reveal => {
                let path = match &of.what {
                    What::File(path) => Some(path.clone()),
                    What::App(id) => {
                        let installed = self.computer.installed.borrow();
                        let app = installed.iter().find(|app| app.id == *id);
                        app.map(|app| app.path.clone())
                    }
                    _ => None,
                };
                if let Some(path) = path {
                    crate::outside::reveal(&path);
                    cx.emit(Asked::Away);
                }
            }
            doing @ (Doing::Beside
            | Doing::NewWindow
            | Doing::Close
            | Doing::Bookmark(_)
            | Doing::Forget
            | Doing::Done
            | Doing::Day(_)
            | Doing::Write(_)
            | Doing::Task(_)
            | Doing::Place) => self.deed(Deed::With(Box::new(of), doing), window, cx),
            // Those are only for what was copied.
            Doing::Plain
            | Doing::Take
            | Doing::Follow
            | Doing::Page
            | Doing::MakeNote
            | Doing::MakeTask
            | Doing::ToNote
            | Doing::Ask
            | Doing::Show
            | Doing::Keep
            | Doing::Pin(_)
            | Doing::Remove
            | Doing::Never => {}
        }
    }

    fn ask(&mut self, asks: Asks, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(with) = &mut self.with {
            with.asks = Some(asks);
        }
        self.write("", window, cx);
        self.answer(cx);
    }

    /// Does the second thing that can be done with the chosen one.
    pub(super) fn second(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(of) = self.chosen().cloned().filter(|of| self.has_more(of)) else {
            return;
        };
        if matches!(of.what, What::Command(_) | What::Turn(..)) {
            return self.about(of, window, cx);
        }
        let next = self.all(&of, "", cx).into_iter().nth(1);
        self.about(of, window, cx);
        if let Some(What::Do(doing)) = next.map(|next| next.what) {
            self.does(doing, window, cx);
        }
    }

    /// Does what a command says, turned the way that was asked for.
    pub(super) fn turn(
        &mut self,
        id: &'static str,
        want: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !commands::choices(id, &self.here).is_empty() {
            if let Some(found) = self.chosen().cloned() {
                self.about(found, window, cx);
            }
            return;
        }
        if self.cleared == Some(id) {
            return self.change(id, Change::Restore, window, cx);
        }
        if let Some(want) = want
            && commands::stand(id, &self.here) == Stand::On(want)
        {
            return;
        }
        match commands::change(id, want, &self.here) {
            Some(Change::Window("tool.notes")) => self.open_notes(window, cx),
            Some(Change::Window("tool.tasks")) => self.open_tasks(window, cx),
            Some(Change::Window("note.new")) => self.begin_note("", window, cx),
            Some(Change::Window("task.new")) => self.begin_task(window, cx),
            Some(Change::Window("tool.ai")) if !self.around.private() => {
                self.begin_talk(window, cx);
            }
            Some(Change::Window(id)) => self.deed(Deed::Go(What::Command(id)), window, cx),
            Some(Change::Settings(group)) => self.deed(Deed::Settings(group), window, cx),
            Some(Change::Pane(id)) => {
                crate::outside::open_pane(id);
                cx.emit(Asked::Away);
            }
            // On Windows it only comes back when the computer wakes.
            Some(Change::Computer(does)) => {
                cx.emit(Asked::Back);
                cx.background_spawn(async move {
                    does();
                })
                .detach();
            }
            Some(Change::Copied) => self.open_copied(None, window, cx),
            Some(change) => self.change(id, change, window, cx),
            None => {}
        }
    }

    /// Changes it where it stands. The row says how it is once it is so.
    fn change(
        &mut self,
        id: &'static str,
        change: Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.doing.is_some() {
            return;
        }
        let clears = matches!(change, Change::Clear(_));
        let restores = matches!(change, Change::Restore);
        let round = matches!(change, Change::Focus(_));
        let copied = matches!(change, Change::ClearCopied);
        let done = if copied {
            crate::clips::Clips::of(cx).map(|clips| clips.clear(cx))
        } else {
            self.around.change(change, cx)
        };
        let Some(done) = done else {
            cx.emit(Asked::Away);
            return;
        };
        self.doing = Some(cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.doing = None;
                this.look_around(cx);
                if !done {
                    this.tell_failed(cx);
                } else if copied {
                    this.copied.just = None;
                    this.reread_copied(cx);
                    this.tell("Cleared for good".to_owned(), cx);
                } else if clears || restores {
                    this.cleared = clears.then_some(id);
                    this.around.refresh(cx);
                }
                cx.notify();
            });
        }));
        if round {
            self.settles = Some(self.settle(id, cx));
        }
    }

    /// Looks until the round stands as it was asked to, or a moment is over.
    fn settle(&self, id: &'static str, cx: &mut Context<Self>) -> Task<()> {
        let before = commands::stand(id, &self.here);
        cx.spawn(async move |this, cx| {
            for _ in 0..8 {
                cx.background_executor().timer(SETTLES).await;
                let done = this.update(cx, |this, cx| {
                    this.look_around(cx);
                    cx.notify();
                    commands::stand(id, &this.here) != before
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        })
    }

    /// Says for a moment what was done.
    pub(super) fn tell(&mut self, words: String, cx: &mut Context<Self>) {
        let words = SharedString::from(words);
        self.announcer.say(&words);
        self.said = Some((true, words));
        self.saying = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(super::TOLD).await;
            let _ = this.update(cx, |this, cx| {
                // What couldn't be done stays until they go on.
                if this.said.as_ref().is_some_and(|said| said.0) {
                    this.said = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn tell_failed(&mut self, cx: &mut Context<Self>) {
        self.said = Some((false, "That couldn’t be changed. Try again.".into()));
        cx.notify();
    }
}

/// What the words are, where only words are left to say.
fn told(asks: Asks, words: &str) -> Option<Found> {
    if words.is_empty() {
        return None;
    }
    let own = words.to_owned();
    let (does, name) = match asks {
        Asks::Write => (Doing::Write(own), format!("Add “{words}”")),
        Asks::Task => (Doing::Task(own), format!("Add the task “{words}”")),
        Asks::Word => (Doing::Word(own), format!("Call it “{words}”")),
    };
    Some(Found::from(&Thing::new(What::Do(does), name, 0.)))
}
