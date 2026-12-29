//! The launcher as it is drawn: its line, and apart from it the piece where one
//! thing stands large and the others are rows below it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, Context, InteractiveElement, IntoElement, Modifiers, ParentElement,
    Render, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_find::doing::Doing;
use zephium_find::{Found, What};
use zephium_ui::parts::field::sites::initial;
use zephium_ui::parts::launcher::{icon, sheet, Line, Row, Stage};
use zephium_ui::parts::{Handler, Lead, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::{Asked, At, Launcher};
use crate::shell::creature::State;
use crate::shell::over::commands::{self, Stand};

/// A key held for so long is held to see what it does.
const HELD: std::time::Duration = std::time::Duration::from_millis(350);

pub(super) fn sign_of(what: &What) -> Sign {
    match what {
        What::App(_) => Sign::Monitor,
        What::File(_) | What::Files(_) => Sign::File,
        What::Page(_) | What::Card(..) | What::Own(_) | What::Site(_) => Sign::Page,
        What::Workspace(_) => Sign::Canvas,
        What::Note(_) | What::NewNote(_) => Sign::Note,
        What::NewTask(_) => Sign::Add,
        What::Task(_) => Sign::Task,
        What::Workflow(_) => Sign::Play,
        What::Run(_) => Sign::Agent,
        What::Command(id) | What::Turn(id, _) => commands::sign(id),
        What::Copied(_) => Sign::Copy,
        What::Search { .. } => Sign::Search,
        What::Answer(_) => Sign::Copy,
        What::Ask(_) => Sign::Agent,
        What::Again(_) => Sign::Clock,
        What::Focus(_) => Sign::Clock,
        What::Do(doing) => match doing {
            Doing::Open => Sign::Open,
            Doing::Behind | Doing::Day(_) => Sign::Clock,
            Doing::Beside => Sign::Split,
            Doing::NewWindow => Sign::WindowFill,
            Doing::Close | Doing::Quit => Sign::Close,
            Doing::Copy(_) => Sign::Copy,
            Doing::Bookmark(_) => Sign::Bookmark,
            Doing::Forget => Sign::Delete,
            Doing::Done | Doing::Choose(..) => Sign::Tick,
            Doing::Write(_) => Sign::Note,
            Doing::Task(_) => Sign::Task,
            Doing::Hide => Sign::Minus,
            Doing::Reveal => Sign::Folder,
            Doing::Place => Sign::Canvas,
            Doing::Search { .. } => Sign::Search,
            Doing::Word(_) | Doing::AskWord => Sign::Star,
            Doing::Keys(_) | Doing::NoKeys => Sign::Keyboard,
            Doing::Plain => Sign::Answer,
            Doing::Take => Sign::Copy,
            Doing::Follow => Sign::Link,
            Doing::Page => Sign::Page,
            Doing::MakeNote | Doing::ToNote => Sign::Note,
            Doing::MakeTask => Sign::Task,
            Doing::Ask => Sign::Agent,
            Doing::Show => Sign::Show,
            Doing::Keep => Sign::Tick,
            Doing::Pin(_) => Sign::Pushpin,
            Doing::Remove => Sign::Delete,
            Doing::Never => Sign::Shield,
        },
    }
}

/// The keys as this system writes them.
pub(super) fn keys(mac: &'static str, other: &'static str) -> SharedString {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
    .into()
}

/// How the first thing goes on after the words: the rest of its name, or the
/// whole of it when it doesn't begin with them.
fn rest(typed: &str, name: &str) -> String {
    if typed.to_lowercase().starts_with(&name.to_lowercase()) {
        return String::new();
    }
    let mut own = typed.chars().flat_map(char::to_lowercase);
    let mut at = 0;
    for (i, c) in name.char_indices() {
        let Some(next) = own.next() else {
            return name[i..].to_owned();
        };
        if !c.to_lowercase().eq(std::iter::once(next)) {
            return format!(" – {name}");
        }
        at = i + c.len_utf8();
    }
    if own.next().is_some() {
        format!(" – {name}")
    } else {
        name[at..].to_owned()
    }
}

impl Launcher {
    pub(super) fn press(
        &self,
        cx: &Context<Self>,
        does: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Handler {
        let this = cx.weak_entity();
        Rc::new(move |window, cx| {
            let _ = this.update(cx, |this, cx| does(this, window, cx));
        })
    }

    /// Its own picture where it has one, as large as a row holds it.
    pub(super) fn mark(&mut self, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        match &found.what {
            What::Copied(id) => return self.piece_mark(*id, cx),
            What::Task(id) => return self.task_mark(*id, &found.name, cx),
            What::Ask(_) => return self.who(State::Rests),
            What::Run(run) => {
                let work = self.works.iter().find(|work| work.run == *run);
                let lead = work.map_or(Lead::Sign(Sign::Agent), |work| work.lead.clone());
                return lead.draw(look.ink.secondary, &look);
            }
            _ => {}
        }
        let copied = |with: &super::with::With| matches!(with.of.what, What::Copied(_));
        if found.what == What::Do(Doing::Open) && self.with.as_ref().is_some_and(copied) {
            return Glyph::new(Sign::Done)
                .size(size::icon_m())
                .color(look.ink.secondary)
                .into_any_element();
        }
        let picture = match &found.what {
            What::App(_) | What::File(_) => self.icon(&found.what, cx),
            What::Files(name) => {
                let one = self.files.of(name, "").into_iter().next();
                one.and_then(|one| self.icon(&one.what, cx))
            }
            _ => None,
        };
        if let Some(picture) = picture {
            return icon(picture, size::launcher_lead()).into_any_element();
        }
        if let Some(url) = &found.url {
            // A site's icon has no room of its own around it, as an app's has.
            let side = size::icon_m();
            return match self.site_mark(url, cx) {
                Some(icon) => img(icon)
                    .flex_none()
                    .size(side)
                    .rounded(side * 0.22)
                    .into_any_element(),
                None => {
                    let site = crate::media::site(url).unwrap_or_else(|| found.name.clone());
                    initial(&site, side, &look).into_any_element()
                }
            };
        }
        if matches!(found.what, What::App(_) | What::Do(Doing::Choose(_, false))) {
            // An app's is read within a frame or two: hold its place, show
            // nothing.
            return div().into_any_element();
        }
        let sign = match found.what {
            // It has no address, so it is something else on a workspace.
            What::Card(..) => Sign::Canvas,
            _ => sign_of(&found.what),
        };
        Glyph::new(sign)
            .size(size::icon_m())
            .color(look.ink.secondary)
            .into_any_element()
    }

    fn line(&mut self, cx: &mut Context<Self>) -> Line {
        let look = cx.look();
        let about = self.with.as_ref().map(|with| with.of.clone());
        let chosen = match self.at {
            At::Row(i) if about.is_none() && !self.is_turned() => self.row(i),
            _ => None,
        };
        let named = chosen.filter(|f| {
            use What::{Again, Answer, Ask, Do, Focus, NewTask, Search};
            !matches!(
                f.what,
                Answer(_)
                    | Again(_)
                    | Ask(_)
                    | Do(_)
                    | NewTask(_)
                    | Focus(_)
                    | Search { .. }
                    | What::Copied(_)
            )
        });
        let rest = match named {
            // An address is typed, not its title.
            Some(f) if f.goes => rest(&self.typed, &f.detail),
            Some(f) => rest(&self.typed, &f.name),
            None => String::new(),
        };
        // Before it closes there is nothing left to type.
        let last = self.said.clone().filter(|_| self.is_done());
        let last_words = last.is_some();
        let (lead, back) = if last_words {
            let tick = Glyph::new(Sign::Tick)
                .size(size::icon_l())
                .color(look.ink.primary);
            (tick.into_any_element(), None)
        } else if let Some(of) = about {
            let back = self.press(cx, |this, window, cx| this.go_back(window, cx));
            (self.mark(&of, cx), Some(back))
        } else if self.copied.level.is_some() {
            let back = self.press(cx, |this, window, cx| this.leave_copied(window, cx));
            (self.sign_lead(Sign::Copy, cx), Some(back))
        } else if self.notes.is_open() {
            let back = self.press(cx, |this, window, cx| {
                if this.notes.is_wide() {
                    this.leave_note(window, cx);
                } else {
                    this.leave_notes(window, cx);
                }
            });
            (self.sign_lead(Sign::Note, cx), Some(back))
        } else if self.tasks.is_open() {
            let back = self.press(cx, |this, window, cx| this.leave_tasks(window, cx));
            (self.sign_lead(Sign::Task, cx), Some(back))
        } else if self.talk.is_some() {
            let back = self.press(cx, |this, window, cx| this.leave_talk(window, cx));
            (self.who(State::Rests), Some(back))
        } else {
            (self.sign_lead(Sign::Search, cx), None)
        };
        let hint = last.map_or_else(|| self.hint(), |(_, words)| words);
        let end = if last_words { None } else { self.told(cx) };
        let end = end.or_else(|| self.choices_of_kind(cx));
        Line::new(self.input.clone(), lead)
            .back(back)
            .words(self.typed.clone(), rest)
            .hint(hint)
            .says(last_words)
            .end(end)
    }

    /// What a row says after the name, and nothing that only repeats it.
    fn about_row(&self, found: &Found) -> SharedString {
        let site = || found.url.as_deref().and_then(crate::media::site);
        let about = match &found.what {
            What::App(_) | What::Copied(_) => String::new(),
            What::Task(id) => {
                let task = self.task_known(*id);
                let day = task.as_ref().and_then(crate::shell::places::planner::day);
                let day = day.map(|day| crate::shell::places::words::say_day(day, super::today()));
                [day, task.and_then(|task| task.time)]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(", ")
            }
            What::Search { .. } if found.name != self.typed.trim() => String::new(),
            What::Workspace(_) if found.detail.is_empty() => "Workspace".into(),
            What::Command(id) | What::Turn(id, _) => match commands::stand(id, &self.here) {
                Stand::On(true) => "On".into(),
                Stand::On(false) => "Off".into(),
                Stand::Is(value) => value,
                _ => found.detail.clone(),
            },
            _ => site().unwrap_or_else(|| found.detail.clone()),
        };
        if about == found.name {
            SharedString::default()
        } else {
            about.into()
        }
    }

    /// What stands at the end of a row: a key of its own, or a word of theirs.
    fn end_row(&self, found: &Found, cx: &Context<Self>) -> Option<AnyElement> {
        let key = found.key.as_deref()?;
        let given = super::key_of(key, cx);
        let mind = self.around.mind();
        let own = mind.habits.word_of(key).map(str::to_owned);
        (given.is_some() || own.is_some()).then(|| {
            div()
                .flex()
                .gap(space::s12())
                .children(own)
                .children(given)
                .into_any_element()
        })
    }

    /// The key for a row, while the one that means a number is held.
    pub(super) fn nth(&self, n: usize) -> Option<SharedString> {
        (self.held && (1..=9).contains(&n))
            .then(|| format!("{}{n}", super::draw::keys("⌘", "Ctrl ")).into())
    }

    /// Something found, below what stands large.
    pub(super) fn drawn(&mut self, i: usize, found: &Found, cx: &mut Context<Self>) -> Row {
        let (pick, more) = (found.clone(), found.clone());
        let press = self.press(cx, move |this, window, cx| {
            this.pick(pick.clone(), window, cx);
        });
        let more = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.about(more.clone(), window, cx);
        });
        // Where nothing stands large, the first one has the first number.
        let n = if self.with.is_some() { i + 1 } else { i };
        Row::new(("launcher-row", i), found.name.clone())
            .about(self.about_row(found))
            .lead(self.mark(found, cx))
            .end(self.end_row(found, cx))
            .keys(self.nth(n))
            .over(matches!(found.what, What::Task(id) if self.is_ticked(id)))
            .chosen(self.at == At::Row(i))
            .on_press(move |_, w, cx| press(w, cx))
            .on_more(more)
    }

    /// Rows below what stands large, as many as there are.
    pub(super) fn below(&self, rows: Vec<Row>) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .pb(space::s8())
            .child(
                div()
                    .id("launcher-list")
                    .flex()
                    .flex_col()
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .into_any_element()
    }

    pub(super) fn page(&self, stage: Stage, below: AnyElement) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(stage)
            .child(below)
            .into_any_element()
    }

    /// A quiet word where nothing can stand.
    pub(super) fn nothing(&self, words: impl Into<SharedString>) -> AnyElement {
        let stage = Stage {
            title: words.into(),
            ..Stage::default()
        };
        self.page(stage, div().into_any_element())
    }

    /// What the words lead to, or what can be done with one thing.
    fn found_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let about = self.with.as_ref().map(|with| with.of.clone());
        let large = match &about {
            Some(of) => Some(of.clone()),
            None => self.chosen().cloned().or_else(|| self.row(0).cloned()),
        };
        let Some(large) = large else {
            return self.nothing(self.none_fits(cx).unwrap_or_default());
        };
        self.looks_at(&large.what);
        let mut stage = self.large(&large, cx);
        if about.is_none() {
            (stage.does, stage.more) = self.does_for(&large, cx);
            // A switch is pressed itself.
            let is_switch = matches!(
                stage.face,
                Some(zephium_ui::parts::launcher::Face::Switch { .. })
            );
            stage.press = (!is_switch).then(|| {
                self.press(cx, move |this, window, cx| {
                    this.pick(large.clone(), window, cx);
                })
            });
        }
        // The first one stands there already.
        let first = usize::from(about.is_none());
        let all: Vec<_> = (first..self.many())
            .filter_map(|i| Some((i, self.row(i)?.clone())))
            .collect();
        let mut rows = Vec::with_capacity(all.len());
        for (i, found) in &all {
            rows.push(self.drawn(*i, found, cx));
        }
        self.page(stage, self.below(rows))
    }

    /// Something else stands large now, so what comes for it comes in anew.
    pub(super) fn looks_at(&mut self, what: &What) {
        if self.looks.as_ref() != Some(what) {
            self.looks = Some(what.clone());
            self.icons.seen_anew();
        }
    }

    /// Keeps what the keys chose in sight.
    pub(super) fn scroll_to_chosen(&self) {
        let At::Row(at) = self.at else { return };
        if self.with.is_none() {
            if self.copied.level.is_some() {
                return self.copied.list.scroll_to_item(at, NEAREST);
            } else if self.notes.is_open() {
                return self.notes.list.scroll_to_item(at, NEAREST);
            } else if self.tasks.is_open() {
                return self.tasks.list.scroll_to_item(at, NEAREST);
            }
        }
        let first = usize::from(self.with.is_none());
        self.scroll.scroll_to_item(at.saturating_sub(first));
    }

    /// What was done or couldn't be, at the end of the line.
    fn told(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let (done, words) = self.said.clone()?;
        let sign = if done { Sign::Tick } else { Sign::Warning };
        Some(
            div()
                .flex()
                .items_center()
                .gap(space::s6())
                .step(text::body())
                .text_color(look.ink.primary)
                .child(
                    Glyph::new(sign)
                        .size(size::icon_s())
                        .color(look.ink.primary),
                )
                .child(words)
                .into_any_element(),
        )
    }

    /// The key for shortcuts is held: each thing shows its own then.
    pub(super) fn hold_keys(&mut self, held: &Modifiers, cx: &mut Context<Self>) {
        let ours = held.secondary(cx) && !held.shift && !held.alt;
        if !ours {
            self.holds = None;
            if std::mem::take(&mut self.held) {
                cx.notify();
            }
        } else if self.holds.is_none() {
            self.holds = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HELD).await;
                let _ = this.update(cx, |this, cx| {
                    this.held = true;
                    cx.notify();
                });
            }));
        }
    }
}

const NEAREST: gpui::ScrollStrategy = gpui::ScrollStrategy::Nearest;

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.look().is_dark();
        if std::mem::replace(&mut self.dark, dark) != dark {
            cx.emit(Asked::Look(dark));
        }
        for gone in std::mem::take(&mut self.copied.gone) {
            cx.drop_image(gone, Some(window));
        }
        self.front_came(cx);
        let nothing_typed = self.typed.trim().is_empty() && !self.is_done();
        let piece = if let Some(asks) = self.asks_paste(cx) {
            asks
        } else if self.gives.is_some() {
            self.give_page(cx)
        } else if self.with.is_some() {
            self.found_page(cx)
        } else if self.copied.level.is_some() {
            self.copied_page(cx)
        } else if self.notes.is_open() {
            self.notes_page(cx)
        } else if self.tasks.is_open() {
            self.tasks_page(cx)
        } else if self.talk.is_some() {
            self.talk_page(cx)
        } else if nothing_typed {
            self.rest_page(cx)
        } else {
            self.found_page(cx)
        };
        let line = self.line(cx);
        let leave = self.press(cx, |this, _, cx| this.close(cx));
        sheet(line, piece, leave, cx)
            .id("launcher")
            .on_modifiers_changed(cx.listener(
                |this, event: &gpui::ModifiersChangedEvent, _, cx| {
                    this.hold(&event.modifiers, cx);
                    this.hold_keys(&event.modifiers, cx);
                },
            ))
            .when(self.is_done(), |el| el.cursor_default())
            .child(self.announcer.region())
    }
}
