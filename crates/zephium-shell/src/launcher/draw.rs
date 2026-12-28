//! The launcher as it is drawn: its line, the list and the foot. The list is
//! always at the top and pictures at the bottom, so there is one place to look
//! at for each.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_find::doing::Doing;
use zephium_find::{Found, What};
use zephium_host::clipboard::Kind;
use zephium_ui::parts::field::sites::initial;
use zephium_ui::parts::field::under::{pad, Hit, Hits};
use zephium_ui::parts::launcher::{
    act, foot, foot_high, sheet, Chip, Deed as Do, Figure, Glimpse, Line,
};
use zephium_ui::parts::{Handler, Lead, Switch, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::{Asked, At, Deed, Launcher};
use crate::shell::over::commands::{self, Stand};

fn sign_of(what: &What) -> Sign {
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

/// The room between the line and the foot.
pub(super) fn body_high() -> Pixels {
    size::launcher_high() - size::launcher_line() - foot_high()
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

    /// Its own picture where it has one, `side` large.
    pub(super) fn mark(
        &mut self,
        found: &Found,
        side: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match found.what {
            What::Copied(id) => return self.piece_mark(id, side, cx),
            What::Task(id) => return self.task_mark(id, &found.name, cx),
            What::Run(run) => {
                let look = cx.look();
                let work = self.works.iter().find(|work| work.run == run);
                let lead = work.map_or(Lead::Sign(Sign::Agent), |work| work.lead.clone());
                return lead.draw(look.ink.secondary, &look);
            }
            _ => {}
        }
        let copied = |with: &super::with::With| matches!(with.of.what, What::Copied(_));
        if found.what == What::Do(Doing::Open) && self.with.as_ref().is_some_and(copied) {
            return Glyph::new(Sign::Done)
                .size(size::icon_m())
                .color(cx.look().ink.secondary)
                .into_any_element();
        }
        let look = cx.look();
        let picture = match &found.what {
            What::App(_) | What::File(_) => self.icon(&found.what, cx),
            What::Files(name) => {
                let one = self.files.of(name, "").into_iter().next();
                one.and_then(|one| self.icon(&one.what, cx))
            }
            _ => None,
        };
        if let Some(picture) = picture {
            return img(picture).flex_none().size(side).into_any_element();
        }
        if let Some(url) = &found.url {
            // A site's icon has no room of its own around it, as an app's has.
            let side = side * 0.82;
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
        if matches!(found.what, What::App(_)) {
            // It is read within a frame or two: hold its place, show nothing.
            return div().flex_none().size(side).into_any_element();
        }
        if matches!(found.what, What::Do(Doing::Choose(_, false))) {
            return div().flex_none().size(size::icon_m()).into_any_element();
        }
        let large = side > size::launcher_mark();
        let sign = match found.what {
            // It has no address, so it is something else on a workspace.
            What::Card(..) => Sign::Canvas,
            _ => sign_of(&found.what),
        };
        let sign = Glyph::new(sign).color(look.ink.secondary);
        if large {
            return div()
                .flex()
                .items_center()
                .justify_center()
                .size(side * 0.9)
                .rounded(side * 0.22)
                .bg(look.fill.quiet)
                .child(sign.size(size::icon_l()))
                .into_any_element();
        }
        sign.size(size::icon_m()).into_any_element()
    }

    fn line(&mut self, cx: &mut Context<Self>) -> Line {
        let look = cx.look();
        let about = self.with.as_ref().map(|with| with.of.clone());
        let chosen = match self.at {
            At::Row(i) if about.is_none() && !self.is_turned() => self.row(i),
            _ => None,
        };
        let named = chosen.filter(|f| {
            use What::{Again, Answer, Do, Focus, NewTask, Search};
            !matches!(
                f.what,
                Answer(_)
                    | Again(_)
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
        let mark = Glyph::new(if last.is_some() {
            Sign::Tick
        } else {
            Sign::Search
        })
        .size(size::icon_l())
        .color(if last.is_some() {
            look.ink.primary
        } else {
            look.ink.secondary
        });
        let last_words = last.is_some();
        let hint = last.map_or_else(|| self.hint(), |(_, words)| words);
        let chip = about.map(|of| Chip {
            mark: self.mark(&of, size::icon_m(), cx),
            name: of.name.into(),
            press: self.press(cx, |this, window, cx| this.go_back(window, cx)),
        });
        let chip = chip.or_else(|| {
            let (sign, name, press) = if self.copied.level.is_some() {
                let back = self.press(cx, |this, window, cx| this.leave_copied(window, cx));
                (Sign::Copy, "Clipboard".into(), back)
            } else if self.notes.is_wide() {
                let back = self.press(cx, |this, window, cx| this.leave_note(window, cx));
                // Its name would move the line with every letter.
                (Sign::Note, "Note".into(), back)
            } else if self.notes.is_open() {
                let back = self.press(cx, |this, window, cx| this.leave_notes(window, cx));
                (Sign::Note, "Notes".into(), back)
            } else if self.tasks.is_open() {
                let back = self.press(cx, |this, window, cx| this.leave_tasks(window, cx));
                let name = if self.tasks.is_new() {
                    "New task"
                } else {
                    "Tasks"
                };
                (Sign::Task, name.into(), back)
            } else if self.talk.is_some() {
                let back = self.press(cx, |this, window, cx| this.leave_talk(window, cx));
                let name = if self.asks_first() { "Ask" } else { "Answer" };
                (Sign::Agent, name.into(), back)
            } else {
                return None;
            };
            Some(Chip {
                mark: Glyph::new(sign)
                    .size(size::icon_m())
                    .color(look.ink.secondary)
                    .into_any_element(),
                name,
                press,
            })
        });
        Line::new(self.input.clone(), mark)
            .words(self.typed.clone(), rest)
            .hint(hint)
            .says(last_words)
            .about(chip)
            .end(self.choices_of_kind(cx))
    }

    /// How a command stands, at the end of its row.
    fn stands(&self, i: usize, id: &'static str, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let words = |words: SharedString| {
            div()
                .step(text::small())
                .figures()
                .text_color(look.ink.secondary)
                .child(words)
                .into_any_element()
        };
        match commands::stand(id, &self.here) {
            Stand::None if self.cleared == Some(id) => Some(words("Cleared".into())),
            Stand::None => None,
            Stand::On(on) => {
                let name = self.row(i).map(|row| row.name.clone()).unwrap_or_default();
                let turn = self.press(cx, move |this, window, cx| {
                    this.at = At::Row(i);
                    this.turn(id, None, window, cx);
                });
                Some(
                    Switch::new(("launcher-switch", i), name, on)
                        .on_change(move |_, window, cx| turn(window, cx))
                        .into_any_element(),
                )
            }
            Stand::Is(value) => Some(words(value.into())),
            Stand::Left(minutes, rests) => Some(words(if rests {
                format!("Paused, {minutes} min left").into()
            } else {
                format!("{minutes} min left").into()
            })),
        }
    }

    fn end(&self, i: usize, found: &Found, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let chosen = self.at == At::Row(i);
        let quiet = |tag: SharedString| {
            div()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child(tag)
                .into_any_element()
        };
        let stands = match &found.what {
            What::Command(id) | What::Turn(id, _) => self.stands(i, id, cx),
            _ => None,
        };
        let key = found.key.as_deref();
        let key = key.and_then(|key| super::key_of(key, cx));
        let is_command = matches!(found.what, What::Command(_) | What::Turn(..));
        let mind = self.around.mind();
        let own = found
            .key
            .as_deref()
            .and_then(|key| mind.habits.word_of(key));
        let own = own.map(|word| quiet(word.to_owned().into()));
        let last = if chosen && self.is_so(&found.what) {
            // What it should become it is already: nothing to press.
            Some(quiet(self.verb(&found.what).into()))
        } else if chosen {
            Some(act(self.verb(&found.what).into(), cx).into_any_element())
        } else {
            match &found.what {
                // Its own icon says that it is an app.
                What::App(id) if self.running.contains(id) => Some(quiet("Open".into())),
                // Its icon and where it lies say that it is a file.
                What::App(_) | What::File(_) | What::Page(_) => None,
                _ if is_command => None,
                _ => found.tag.clone().map(|tag| quiet(tag.into())),
            }
        };
        if own.is_none() && last.is_none() && stands.is_none() && key.is_none() {
            return None;
        }
        // What stands there stays where it is when the row is chosen.
        let (left, right) = (last, stands);
        Some(
            div()
                .flex()
                .items_center()
                .gap(space::s12())
                .children(own)
                .children(left)
                .children(right)
                .children(key.map(|key| div().text_color(cx.look().ink.tertiary).child(key)))
                .into_any_element(),
        )
    }

    fn hit(&mut self, i: usize, found: &Found, typed: &str, cx: &mut Context<Self>) -> Hit {
        let own = if found.name.to_lowercase().starts_with(typed) {
            typed.len()
        } else {
            0
        };
        let (pick, more) = (found.clone(), found.clone());
        let press = self.press(cx, move |this, window, cx| {
            this.pick(pick.clone(), window, cx);
        });
        let more = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.about(more.clone(), window, cx);
        });
        Hit::new(("launcher-hit", i), found.name.clone())
            .typed(own)
            // A page without a title is called by its address.
            .detail(if found.detail == found.name {
                String::new()
            } else {
                found.detail.clone()
            })
            .lead(self.mark(found, size::control_s(), cx))
            .when_some(
                match found.what {
                    What::Copied(id) => self.piece_end(i, id, cx),
                    _ => self.end(i, found, cx),
                },
                Hit::end,
            )
            .on_press(move |w, cx| press(w, cx))
            .on_more(move |w, cx| more(w, cx))
    }

    fn figure(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.rows.first()?;
        let What::Answer(quick) = &found.what else {
            return None;
        };
        let pick = found.clone();
        let from = quick.from.clone();
        Some(
            Figure {
                from: from.map(|(label, value)| (label.into(), value.into())),
                label: quick.label.clone().into(),
                value: quick.value.clone().into(),
                chosen: self.at == At::Row(0),
                press: self.press(cx, move |this, window, cx| {
                    this.pick(pick.clone(), window, cx);
                }),
            }
            .into_any_element(),
        )
    }

    pub(super) fn list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.many() == 0 {
            return self.nothing(self.none_fits(cx).unwrap_or_default(), cx);
        }
        let typed = self.typed.trim().to_lowercase();
        let figure = self.figure(cx);
        let skip = usize::from(figure.is_some());
        let own = self.rows.clone();
        let mut hits = Vec::with_capacity(own.len());
        for (i, found) in own.iter().enumerate().skip(skip) {
            hits.push(self.hit(i, found, &typed, cx));
        }
        let (under, phrases) = (self.under.clone(), self.phrases.clone());
        let mut more = |rows: Vec<Found>, after: usize, cx: &mut Context<Self>| {
            let rows = rows.iter().enumerate();
            rows.map(|(i, found)| self.hit(after + i, found, &typed, cx))
                .collect::<Vec<_>>()
        };
        let after = own.len() + under.len();
        let under = more(under, own.len(), cx);
        let phrases = more(phrases, after, cx);
        let chosen = match self.at {
            At::Row(i) if i >= skip => i - skip,
            _ => usize::MAX,
        };
        let glimpse = if figure.is_none() {
            self.glimpse(Hits::height(&[hits.len(), under.len(), phrases.len()]), cx)
        } else {
            None
        };
        let over = cx.weak_entity();
        let hits = Hits::new(
            "launcher-hits",
            vec![hits, under, phrases],
            chosen,
            self.by_keys,
        )
        .on_over(move |i, _, cx| {
            let _ = over.update(cx, |this, cx| {
                this.at = At::Row(i + skip);
                this.by_keys = false;
                cx.notify();
            });
        });
        let over = cx.weak_entity();
        let figure = figure.map(|figure| {
            div()
                .id("launcher-figure")
                .flex_none()
                .pb(space::s4())
                .on_mouse_move(move |_, _, cx| {
                    let _ = over.update(cx, |this, cx| {
                        if this.at != At::Row(0) {
                            this.at = At::Row(0);
                            this.by_keys = false;
                            cx.notify();
                        }
                    });
                })
                .child(figure)
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(pad())
            .child(
                div()
                    .id("launcher-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .pb(pad())
                            .children(figure)
                            .child(hits),
                    ),
            )
            .children(glimpse)
            .into_any_element()
    }

    /// The chosen page as it was seen last, where the list leaves room for it.
    fn glimpse(&mut self, rows: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        let room = rows + pad() * 2. + Glimpse::height() <= body_high();
        if !room || self.with.is_none() && self.rests.is_some() {
            return None;
        }
        // A list about a page shows that page.
        let about = self.with.as_ref().map(|with| &with.of);
        let chosen = || self.under_of.as_ref().or_else(|| self.chosen());
        let found = about.or_else(chosen)?;
        let found = Some(found).filter(|found| found.url.is_some())?.clone();
        let picture = self.seen(&found, cx)?;
        let pick = found.clone();
        let about = [found.detail, found.tag.unwrap_or_default()];
        let about = about.into_iter().filter(|words| !words.is_empty());
        Some(
            Glimpse {
                picture,
                name: found.name.into(),
                about: about.map(Into::into).collect(),
                press: self.press(cx, move |this, window, cx| {
                    this.pick(pick.clone(), window, cx);
                }),
            }
            .into_any_element(),
        )
    }

    /// How many rows there is room for before anything is typed.
    pub(super) fn free_rows(&self) -> usize {
        // One gap below the list, one above the pictures and two within it.
        let mut free = body_high() - self.below_high() - space::s6() * 4.;
        for (there, high) in [
            (!self.waits.is_empty(), super::first::question_high()),
            (self.copied.just.is_some(), super::first::just_high()),
        ] {
            if there {
                free -= high + space::s6();
            }
        }
        (free / Hit::height()) as usize
    }

    /// Keeps what the keys chose in sight.
    pub(super) fn scroll_to_chosen(&self) {
        if self.copied.level.is_some() && self.with.is_none() {
            return self.scroll_in_copied();
        }
        if self.with.is_none() && self.notes.is_open() {
            return self.scroll_in_notes();
        }
        if self.with.is_none() && self.tasks.is_open() {
            return self.scroll_in_tasks();
        }
        let At::Row(at) = self.at else { return };
        let bounds = self.scroll.bounds();
        if bounds.size.height == Pixels::ZERO {
            return;
        }
        let whole = self.scroll.max_offset().y + bounds.size.height;
        let below = Hit::height() * (self.many() - at - 1) as f32;
        let under = self.rows.len() + self.under.len();
        let gaps = usize::from(at < self.rows.len() && !self.under.is_empty())
            + usize::from(at < under && !self.phrases.is_empty());
        let below = below + space::s6() * gaps as f32;
        let end = whole - below - pad();
        let start = if at == 0 {
            Pixels::ZERO
        } else {
            end - Hit::height()
        };
        let offset = self.scroll.offset();
        let y = (-offset.y).min(start).max(end - bounds.size.height);
        self.scroll
            .set_offset(gpui::point(offset.x, -y.max(Pixels::ZERO)));
    }

    /// What was done or couldn't be, at the end of the foot. The line is only
    /// for what is typed.
    pub(super) fn told(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let (done, words) = self.said.clone()?;
        let sign = if done { Sign::Tick } else { Sign::Warning };
        Some(
            div()
                .flex()
                .items_center()
                .gap(space::s6())
                .px(space::s8())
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

    pub(super) fn more_deed(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let more = self.chosen().is_some_and(|of| self.has_more(of));
        more.then(|| {
            Do {
                id: "do-more",
                name: "More".into(),
                sign: Sign::More,
                keys: keys("⇥", "Tab"),
                press: self.press(cx, |this, window, cx| this.more(window, cx)),
            }
            .into_any_element()
        })
    }

    /// What can be done with any words and with the chosen thing, always in
    /// the same place.
    fn deeds(&self, cx: &mut Context<Self>) -> gpui::Div {
        if self.gives.is_some() {
            return self.give_deeds(cx);
        }
        if self.with.is_some() {
            let back = Do {
                id: "do-back",
                name: "Back".into(),
                sign: Sign::Back,
                keys: "Esc".into(),
                press: self.press(cx, |this, window, cx| this.go_back(window, cx)),
            };
            let right = self.told(cx);
            let right = right.or_else(|| self.files_of().and_then(|_| self.more_deed(cx)));
            return foot(vec![back.into_any_element()], right, cx);
        }
        if self.copied.level.is_some() {
            return self.copied_deeds(cx);
        }
        if self.notes.is_open() {
            return self.note_deeds(cx);
        }
        if self.tasks.is_open() {
            return self.task_deeds(cx);
        }
        if self.talk.is_some() {
            return self.talk_deeds(cx);
        }
        if self.pastes.is_some() || self.is_done() {
            return foot(Vec::new(), None, cx);
        }
        if self.typed.trim().is_empty() {
            let copied = Do {
                id: "do-copied",
                name: "Clipboard".into(),
                sign: Sign::Copy,
                keys: keys("⇧⌘V", "Ctrl Shift V"),
                press: self.press(cx, |this, window, cx| {
                    this.turn_to_copied(window, cx);
                }),
            };
            let right = self.told(cx).or_else(|| self.more_deed(cx));
            let note = Do {
                id: "do-new",
                name: "New note".into(),
                sign: Sign::Note,
                keys: keys("⌘N", "Ctrl N"),
                press: self.press(cx, |this, window, cx| this.begin_note("", window, cx)),
            };
            // Those that don't stand above are counted where all of them are.
            let due = self.due_today();
            let tasks = Do {
                id: "do-tasks",
                name: if due > self.dues_shown() {
                    format!("Tasks · {due} today").into()
                } else {
                    "Tasks".into()
                },
                sign: Sign::Task,
                keys: keys("⌘T", "Ctrl T"),
                press: self.press(cx, |this, window, cx| this.open_tasks(window, cx)),
            };
            let left = [note, tasks, copied].map(IntoElement::into_any_element);
            return foot(left.into(), right, cx);
        }
        let does = |does: fn(&mut Self, String, &mut Window, &mut Context<Self>)| {
            self.press(cx, move |this, window, cx| {
                does(this, this.typed.trim().to_owned(), window, cx);
            })
        };
        // When Return searches, it needs no second way.
        let searches = matches!(self.chosen().map(|f| &f.what), Some(What::Search { .. }));
        let search = (!searches).then(|| Do {
            id: "do-search",
            name: "Search the web".into(),
            sign: Sign::Search,
            keys: keys("⇧↩", "Shift ↩"),
            press: self.press(cx, |this, window, cx| this.search(window, cx)),
        });
        let own = [
            Do {
                id: "do-ask",
                name: "Ask".into(),
                sign: Sign::Agent,
                keys: keys("⌘↩", "Ctrl ↩"),
                press: does(Self::ask_here),
            },
            Do {
                id: "do-note",
                name: "Note".into(),
                sign: Sign::Note,
                keys: keys("⌘N", "Ctrl N"),
                press: does(|this, words, window, cx| this.begin_note(&words, window, cx)),
            },
            Do {
                id: "do-task",
                name: "Task".into(),
                sign: Sign::Task,
                keys: keys("⌘T", "Ctrl T"),
                press: does(|this, words, window, cx| this.deed(Deed::Task(words), window, cx)),
            },
        ];
        // What is always there keeps its place; the search comes after it.
        let left = own.into_iter().chain(search);
        let left = left.map(IntoElement::into_any_element).collect();
        let right = self.told(cx).or_else(|| self.more_deed(cx));
        foot(left, right, cx)
    }

    /// The same for what was copied.
    fn copied_deeds(&self, cx: &mut Context<Self>) -> gpui::Div {
        let chosen = match self.chosen().map(|found| &found.what) {
            Some(What::Copied(id)) if self.keeps_copies(cx) => Some(*id),
            _ => None,
        };
        let Some(id) = chosen.filter(|_| self.pastes.is_none() && !self.is_done()) else {
            let back = Do {
                id: "do-back",
                name: "Back".into(),
                sign: Sign::Back,
                keys: "Esc".into(),
                press: self.press(cx, |this, window, cx| {
                    if this.pastes.take().is_none() {
                        this.leave_copied(window, cx);
                    }
                    cx.notify();
                }),
            };
            let back = (!self.is_done()).then(|| back.into_any_element());
            return foot(back.into_iter().collect(), self.told(cx), cx);
        };
        let taken = self.taken();
        let (many, is_taken) = (taken.len(), taken.contains(&id));
        let pinned = self.entry(id).is_some_and(|entry| entry.pinned);
        let what = if many > 1 {
            format!("Paste {many}")
        } else {
            "Paste".to_owned()
        };
        let paste = Do {
            id: "do-paste",
            // Where it goes is said before it goes there.
            name: match self.target() {
                Some(app) => format!("{what} to {app}"),
                None => what,
            }
            .into(),
            sign: Sign::Done,
            keys: "↩".into(),
            press: self.press(cx, move |this, window, cx| {
                this.paste(id, false, window, cx)
            }),
        };
        let take = Do {
            id: "do-take",
            name: if is_taken {
                "Leave out"
            } else {
                "Take several"
            }
            .into(),
            sign: if is_taken { Sign::Minus } else { Sign::Add },
            keys: keys("⌘↩", "Ctrl ↩"),
            press: self.press(cx, |this, _, cx| this.take(cx)),
        };
        let mut left = vec![paste, take];
        let plain = match self.entry(id) {
            Some(entry) if entry.kind != Kind::Picture => Some("Paste plain"),
            Some(entry) if super::copied::is_written(entry) => Some("Paste its words"),
            _ => None,
        };
        if let Some(name) = plain {
            left.push(Do {
                id: "do-plain",
                name: name.into(),
                sign: Sign::Answer,
                keys: keys("⇧↩", "Shift ↩"),
                press: self.press(cx, move |this, window, cx| this.paste(id, true, window, cx)),
            });
        }
        if !self.is_secret(id) {
            left.push(Do {
                id: "do-pin",
                name: if pinned { "Unpin" } else { "Pin" }.into(),
                sign: Sign::Pushpin,
                keys: keys("⌘P", "Ctrl P"),
                press: self.press(cx, |this, _, cx| this.pin(cx)),
            });
        }
        let right = self.told(cx).or_else(|| self.more_deed(cx));
        let left = left.into_iter().map(IntoElement::into_any_element);
        foot(left.collect(), right, cx)
    }
}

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
        let line = self.line(cx);
        let nothing_typed = self.typed.trim().is_empty() && !self.is_done();
        let body = if let Some(asks) = self.asks_paste(cx) {
            asks
        } else if self.gives.is_some() {
            self.give_page(cx)
        } else if self.copied.level.is_some() && self.with.is_none() {
            self.copied_page(cx)
        } else if self.notes.is_open() && self.with.is_none() {
            self.notes_page(cx)
        } else if self.tasks.is_open() && self.with.is_none() {
            self.tasks_page(cx)
        } else if self.talk.is_some() && self.with.is_none() {
            self.talk_page(cx)
        } else if let Some(with) = self.copied_with(cx).or_else(|| self.note_with(cx)) {
            with
        } else if nothing_typed && self.with.is_none() {
            self.empty(cx)
        } else {
            self.list(cx)
        };
        sheet(cx)
            .id("launcher")
            .on_modifiers_changed(cx.listener(
                |this, event: &gpui::ModifiersChangedEvent, _, cx| {
                    this.hold(&event.modifiers, cx);
                },
            ))
            .child(self.announcer.region())
            .child(line)
            .child(body)
            .child(self.deeds(cx).debug_selector(|| "launcher-foot".into()))
    }
}
