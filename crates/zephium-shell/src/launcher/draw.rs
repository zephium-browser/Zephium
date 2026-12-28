//! The launcher as it is drawn: its line, the list and the foot.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_find::doing::Doing;
use zephium_find::{Found, What};
use zephium_ui::parts::field::sites::initial;
use zephium_ui::parts::field::under::{Hit, Hits};
use zephium_ui::parts::launcher::{
    act, foot, foot_high, sheet, Chip, Deed as Do, Figure, First, Line,
};
use zephium_ui::parts::{Handler, Switch, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::high::Holds;
use super::{Asked, At, Deed, Launcher};
use crate::shell::over::commands::{self, Stand};

fn sign_of(what: &What) -> Sign {
    match what {
        What::App(_) => Sign::Monitor,
        What::File(_) => Sign::File,
        What::Page(_) | What::Card(..) | What::Own(_) | What::Site(_) => Sign::Page,
        What::Workspace(_) => Sign::Canvas,
        What::Note(_) => Sign::Note,
        What::Task(_) | What::NewTask(_) => Sign::Task,
        What::Workflow(_) => Sign::Play,
        What::Command(id) | What::Turn(id, _) => commands::sign(id),
        What::Copied(_) => Sign::Copy,
        What::Search { .. } => Sign::Search,
        What::Answer(_) => Sign::Copy,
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
            Doing::Keys => Sign::Keyboard,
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
        if let What::Copied(id) = found.what {
            return self.piece_mark(id, side, cx);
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
        let sign = Glyph::new(sign_of(&found.what)).color(look.ink.secondary);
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
            At::Row(i) if about.is_none() && self.copied.level.is_none() => self.row(i),
            _ => None,
        };
        let named = chosen.filter(|f| {
            use What::{Answer, Focus, NewTask, Search};
            !matches!(
                f.what,
                Answer(_) | NewTask(_) | Focus(_) | Search { .. } | What::Copied(_)
            )
        });
        let rest = match named {
            // An address is typed, not its title.
            Some(f) if f.goes => rest(&self.typed, &f.detail),
            Some(f) => rest(&self.typed, &f.name),
            None => String::new(),
        };
        // What was just kept is said where it was written.
        let said = self.said.clone().filter(|_| self.typed.is_empty());
        let sign = match &said {
            Some((true, _)) => Sign::Tick,
            Some((false, _)) => Sign::Warning,
            None => Sign::Search,
        };
        let mark = Glyph::new(sign)
            .size(size::icon_l())
            .color(if said.is_some() {
                look.ink.primary
            } else {
                look.ink.secondary
            });
        let said_so = said.is_some();
        let hint = said.map_or_else(|| self.hint(), |(_, words)| words);
        let chip = about.map(|of| Chip {
            mark: self.mark(&of, size::icon_m(), cx),
            name: of.name.into(),
            press: self.press(cx, |this, window, cx| this.go_back(window, cx)),
        });
        let chip = chip.or_else(|| {
            self.copied.level.as_ref()?;
            Some(Chip {
                mark: Glyph::new(Sign::Copy)
                    .size(size::icon_m())
                    .color(look.ink.secondary)
                    .into_any_element(),
                name: "Clipboard".into(),
                press: self.press(cx, |this, window, cx| this.leave_copied(window, cx)),
            })
        });
        Line::new(self.input.clone(), mark)
            .words(self.typed.clone(), rest)
            .hint(hint)
            .says(said_so)
            .about(chip)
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
        if own.is_none() && last.is_none() && stands.is_none() {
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

    /// A page as it was seen last, when that is what the words lead to.
    fn first(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.rows.first().filter(|f| f.leads)?.clone();
        if !matches!(found.what, What::Card(..)) {
            return None;
        }
        let picture = self.seen(&found, cx)?;
        let pick = found.clone();
        Some(
            First {
                picture,
                name: found.name.into(),
                about: found.tag.unwrap_or_default().into(),
                detail: found.detail.into(),
                act: self.verb(&pick.what).into(),
                chosen: self.at == At::Row(0),
                press: self.press(cx, move |this, window, cx| {
                    this.pick(pick.clone(), window, cx);
                }),
            }
            .into_any_element(),
        )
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

    fn list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.rows_below(Pixels::ZERO, cx)
    }

    /// The rows, with something this high above them that stays.
    pub(super) fn rows_below(&mut self, fixed: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let typed = self.typed.trim().to_lowercase();
        let top = self.figure(cx).or_else(|| self.first(cx));
        let skip = usize::from(top.is_some());
        let own = self.rows.clone();
        let mut hits = Vec::with_capacity(own.len());
        for (i, found) in own.iter().enumerate().skip(skip) {
            hits.push(self.hit(i, found, &typed, cx));
        }
        let more = self.phrases.clone();
        let mut phrases = Vec::with_capacity(more.len());
        for (i, found) in more.iter().enumerate() {
            phrases.push(self.hit(own.len() + i, found, &typed, cx));
        }
        let chosen = match self.at {
            At::Row(i) if i >= skip => i - skip,
            _ => usize::MAX,
        };
        let over = cx.weak_entity();
        let hits = Hits::new("launcher-hits", vec![hits, phrases], chosen, self.by_keys).on_over(
            move |i, _, cx| {
                let _ = over.update(cx, |this, cx| {
                    this.at = At::Row(i + skip);
                    this.by_keys = false;
                    cx.notify();
                });
            },
        );
        let over = cx.weak_entity();
        let top = top.map(|top| {
            div()
                .id("launcher-first")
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
                .child(top)
        });
        let (drawn, is_topped, foot) = (cx.weak_entity(), top.is_some(), self.foot_high());
        // A window that is still too low for one row shows none, not a part
        // of it: it has its height with the next picture.
        let least = Hit::height() * if is_topped { 2. } else { 1. } + space::s8();
        let is_low = self.high.window < size::launcher_line() + fixed + least + foot;
        div()
            .id("launcher-list")
            .when(is_low, |el| el.opacity(0.))
            .flex_1()
            .min_h_0()
            // Outside what is scrolled, so no part of a row shows there.
            .mb(space::s8())
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px(space::s8())
                    .on_children_prepainted(move |parts, _, cx| {
                        let part = |i: usize| parts.get(i).map_or(Pixels::ZERO, |p| p.size.height);
                        let above = if is_topped { part(0) } else { Pixels::ZERO };
                        let above = above + fixed;
                        let all = parts.iter().map(|p| p.size.height).sum::<Pixels>();
                        let all = all + fixed + space::s8();
                        let holds = Holds { above, all, foot };
                        let _ = drawn.update(cx, |this, cx| this.holds(holds, cx));
                    })
                    .children(top)
                    .child(hits),
            )
            .into_any_element()
    }

    /// Keeps what the keys chose in sight.
    pub(super) fn scroll_to_chosen(&self) {
        let At::Row(at) = self.at else { return };
        let bounds = self.scroll.bounds();
        if bounds.size.height == Pixels::ZERO {
            return;
        }
        let whole = self.scroll.max_offset().y + bounds.size.height;
        let below = Hit::height() * (self.many() - at - 1) as f32;
        let below = if at < self.rows.len() && !self.phrases.is_empty() {
            below + space::s6()
        } else {
            below
        };
        let end = whole - below;
        let start = if at == 0 {
            Pixels::ZERO
        } else {
            end - Hit::height()
        };
        let offset = self.scroll.offset();
        let y = if self.with.is_some() || self.copied.level.is_some() {
            // Nothing but rows: the first one that is seen is seen whole.
            let (row, pad) = (Hit::height(), space::s8());
            // A hair less than a row isn't one.
            let least = ((end - pad - bounds.size.height) / row - 0.3).ceil() * row;
            let start = (end - pad - row).max(Pixels::ZERO);
            (-offset.y)
                .min(start)
                .max(least)
                .min(self.scroll.max_offset().y)
        } else {
            (-offset.y).min(start).max(end - bounds.size.height)
        };
        self.scroll
            .set_offset(gpui::point(offset.x, -y.max(Pixels::ZERO)));
    }

    fn has_foot(&self) -> bool {
        self.pastes.is_none()
            && !self.is_done()
            && (!self.typed.trim().is_empty() || self.with.is_some() || self.copied.level.is_some())
    }

    pub(super) fn foot_high(&self) -> Pixels {
        if self.has_foot() {
            foot_high()
        } else {
            Pixels::ZERO
        }
    }

    pub(super) fn more_due(&self) -> usize {
        self.due.len() - self.dues_shown()
    }

    fn told(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let (done, words) = self.said.clone().filter(|_| !self.typed.is_empty())?;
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

    /// What can be done with any words and with the chosen thing, always in
    /// the same place.
    fn deeds(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_foot() {
            return None;
        }
        let key = |keys: &str, other: &str| -> SharedString {
            if cfg!(target_os = "macos") {
                keys.to_owned().into()
            } else {
                other.to_owned().into()
            }
        };
        if self.with.is_some() {
            let back = Do {
                id: "do-back",
                name: "Back".into(),
                sign: Sign::Back,
                keys: "Esc".into(),
                press: self.press(cx, |this, window, cx| this.go_back(window, cx)),
            };
            return Some(foot(vec![back.into_any_element()], self.told(cx), cx).into_any_element());
        }
        if self.copied.level.is_some() {
            return Some(self.copied_deeds(key, cx));
        }
        let does = |deed: fn(String) -> Deed| {
            self.press(cx, move |this, window, cx| {
                this.deed(deed(this.typed.trim().to_owned()), window, cx);
            })
        };
        let all = [
            Do {
                id: "do-search",
                name: "Search the web".into(),
                sign: Sign::Search,
                keys: key("⇧↩", "Shift ↩"),
                press: self.press(cx, |this, window, cx| this.search(window, cx)),
            },
            Do {
                id: "do-ask",
                name: "Ask".into(),
                sign: Sign::Agent,
                keys: key("⌘↩", "Ctrl ↩"),
                press: does(Deed::Ask),
            },
            Do {
                id: "do-note",
                name: "Note".into(),
                sign: Sign::Note,
                keys: key("⌘N", "Ctrl N"),
                press: does(Deed::Note),
            },
            Do {
                id: "do-task",
                name: "Task".into(),
                sign: Sign::Task,
                keys: key("⌘T", "Ctrl T"),
                press: does(Deed::Task),
            },
        ];
        // When Return searches, it needs no second way.
        let searches = matches!(self.chosen().map(|f| &f.what), Some(What::Search { .. }));
        let left = all
            .into_iter()
            .skip(usize::from(searches))
            .map(IntoElement::into_any_element)
            .collect();
        let more = self.chosen().is_some_and(|of| self.has_more(of)).then(|| {
            Do {
                id: "do-more",
                name: "More".into(),
                sign: Sign::More,
                keys: key("⇥", "Tab"),
                press: self.press(cx, |this, window, cx| this.more(window, cx)),
            }
            .into_any_element()
        });
        Some(foot(left, self.told(cx).or(more), cx).into_any_element())
    }
}

impl Launcher {
    /// The same for what was copied.
    fn copied_deeds(
        &self,
        key: impl Fn(&str, &str) -> SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chosen = match self.chosen().map(|found| &found.what) {
            Some(What::Copied(id)) if self.keeps_copies(cx) => Some(*id),
            _ => None,
        };
        let back = Do {
            id: "do-back",
            name: "Back".into(),
            sign: Sign::Back,
            keys: "Esc".into(),
            press: self.press(cx, |this, window, cx| this.leave_copied(window, cx)),
        };
        let Some(id) = chosen else {
            return foot(vec![back.into_any_element()], self.told(cx), cx).into_any_element();
        };
        let taken = self.taken().contains(&id);
        let left = [
            back,
            Do {
                id: "do-take",
                name: if taken { "Leave out" } else { "Take several" }.into(),
                sign: if taken { Sign::Minus } else { Sign::Add },
                keys: key("⌘↩", "Ctrl ↩"),
                press: self.press(cx, |this, _, cx| this.take(cx)),
            },
            Do {
                id: "do-plain",
                name: "Paste plain".into(),
                sign: Sign::Answer,
                keys: key("⇧↩", "Shift ↩"),
                press: self.press(cx, move |this, window, cx| this.paste(id, true, window, cx)),
            },
        ];
        let more = Do {
            id: "do-more",
            name: "More".into(),
            sign: Sign::More,
            keys: key("⇥", "Tab"),
            press: self.press(cx, |this, window, cx| this.more(window, cx)),
        };
        let left = left.map(IntoElement::into_any_element).into();
        let right = self.told(cx).unwrap_or_else(|| more.into_any_element());
        foot(left, Some(right), cx).into_any_element()
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.look().is_dark();
        if std::mem::replace(&mut self.dark, dark) != dark {
            cx.emit(Asked::Look(dark));
        }
        // The window gets its height after this is drawn, so the row at the
        // bottom is only there when all of it is.
        self.high.window = window.viewport_size().height;
        let has_room = self.high.window >= size::launcher_line() + foot_high();
        let line = self.line(cx);
        let body = if self.is_done() {
            div().into_any_element()
        } else if let Some(asks) = self.asks_paste(cx) {
            asks
        } else if self.copied.level.is_some() && self.with.is_none() {
            self.copied_list(cx)
        } else if self.typed.trim().is_empty() && self.with.is_none() {
            self.empty(cx)
        } else {
            self.list(cx)
        };
        sheet(cx).id("launcher").child(line).child(body).children(
            self.deeds(cx).filter(|_| has_room).map(|deeds| {
                div()
                    .debug_selector(|| "launcher-foot".into())
                    .flex_none()
                    .child(deeds)
            }),
        )
    }
}
