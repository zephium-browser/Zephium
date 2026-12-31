//! What an agent answers, read here. The run is the one a window shows; it
//! goes on when the launcher is gone, and is found here again.

use gpui::{
    div, px, Context, IntoElement as _, Keystroke, ParentElement as _, Pixels, SharedString,
    Styled as _, Window,
};
use zephium_core::product::ResourceId;
use zephium_find::{Found, What};
use zephium_ui::parts::launcher::{buttons, Row, Says};
use zephium_ui::parts::{ButtonKind, Typed as _};
use zephium_ui::tokens::{size, space, text};

use super::draw::{keys, Page};
use super::{Deed, Launcher, Told, Was};
use crate::shell::creature::State;
use crate::shell::places::books::Draws as _;

/// Pages it read that are named below it.
const PAGES: usize = 3;

pub(super) struct Talk {
    was: Option<Was>,
    asked: SharedString,
    /// None until it has begun.
    run: Option<ResourceId>,
    told: Told,
    /// How high its words are, as they were drawn last.
    tall: Pixels,
}

impl Launcher {
    /// Asks an agent and stays. Where that can't be, a window does it.
    pub(super) fn ask_here(&mut self, words: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.doing.is_some() {
            return;
        }
        let begins = if self.around.private() {
            None
        } else {
            self.around.ask(&words, cx)
        };
        let Some(begins) = begins else {
            return self.deed(Deed::Ask(words), window, cx);
        };
        self.turn_to_talk(words.clone().into(), None, window, cx);
        self.doing = Some(cx.spawn_in(window, async move |this, cx| {
            let run = begins.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.doing = None;
                let Some(run) = run else {
                    // A window says why, and helps with it.
                    return this.deed(Deed::Ask(words), window, cx);
                };
                if let Some(talk) = &mut this.talk {
                    talk.run = Some(run);
                }
                this.heard(cx);
                this.show_what_waits(window, cx);
            });
        }));
    }

    /// The line is for a question, and nothing else is there.
    pub(super) fn begin_talk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_to_talk("".into(), None, window, cx);
        if let Some(talk) = &mut self.talk {
            talk.told.going = false;
        }
    }

    pub(super) fn asks_first(&self) -> bool {
        self.talk.as_ref().is_some_and(|talk| talk.asked.is_empty())
    }

    /// Reads what came of a run.
    pub(super) fn open_talk(&mut self, run: &Found, window: &mut Window, cx: &mut Context<Self>) {
        let What::Run(id) = run.what else { return };
        if self.around.told(id, cx).is_none() {
            // It is in another workspace, where a window finds it.
            return self.deed(Deed::Go(What::Run(id)), window, cx);
        }
        self.turn_to_talk(run.name.clone().into(), Some(id), window, cx);
        self.heard(cx);
        self.show_what_waits(window, cx);
    }

    /// The answer waits for a page or a yes, and no window is there for it.
    pub(super) fn needs_window(&self) -> bool {
        let waits = self.talk.as_ref().is_some_and(|talk| talk.told.waits);
        waits && self.doing.is_none() && self.around.alone()
    }

    /// Opens the window at this answer, which says what it waits for. Nobody
    /// who is somewhere else is taken there: then it waits in the launcher.
    pub(super) fn show_what_waits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.needs_window() {
            self.talk_there(window, cx);
        }
    }

    fn turn_to_talk(
        &mut self,
        asked: SharedString,
        run: Option<ResourceId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was = self.up_from_here(cx);
        self.rests = None;
        self.write("", window, cx);
        self.rows.clear();
        self.under.clear();
        self.late.clear();
        self.meaning = None;
        self.at = super::At::Nowhere;
        self.talk = Some(Talk {
            was: Some(was),
            asked,
            run,
            told: Told {
                going: true,
                ..Told::default()
            },
            tall: px(0.),
        });
        self.notes.note.read("");
    }

    pub(super) fn leave_talk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.answer_was_read(cx);
        self.notes.note = Default::default();
        if let Some(was) = self.talk.take().and_then(|talk| talk.was) {
            self.be_again(was, window, cx);
        }
    }

    /// It was read here to its end, so nothing in a window has to say that it
    /// is there. What was kept says so itself.
    pub(super) fn answer_was_read(&self, cx: &mut Context<Self>) {
        let read = self.talk.as_ref().filter(|talk| {
            let told = &talk.told;
            !told.going && !told.waits && !told.words.is_empty()
        });
        if let Some(run) = read.and_then(|talk| talk.run) {
            self.around.read(run, cx);
        }
    }

    pub(super) fn end_talk(&mut self) -> Option<Was> {
        let talk = self.talk.take()?;
        self.notes.note = Default::default();
        talk.was
    }

    /// Something changed around: the answer goes on, or an agent is done.
    pub(super) fn heard(&mut self, cx: &mut Context<Self>) {
        let told = self.talk.as_ref().and_then(|talk| talk.run);
        let told = told.and_then(|run| self.around.told(run, cx));
        if let (Some(talk), Some(told)) = (&mut self.talk, told) {
            if talk.told == told {
                return;
            }
            self.notes.note.read(&told.words);
            talk.told = told;
            cx.notify();
        }
        if !self.is_turned() {
            let works = self.around.works(cx);
            if works != self.works {
                self.works = works;
                cx.notify();
            }
        }
    }

    /// Keys while an answer is read. All of them are for it.
    pub(super) fn key_talk(
        &mut self,
        key: &str,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ours = stroke.modifiers.secondary(cx);
        match key {
            "w" if ours => self.close(cx),
            "escape" | "backspace" if self.typed.is_empty() => self.leave_talk(window, cx),
            "enter" if ours && !self.typed.trim().is_empty() => return false,
            "enter" if self.typed.trim().is_empty() => self.copy_answer(cx),
            "o" if ours => self.talk_there(window, cx),
            "n" if ours => self.keep_answer(window, cx),
            "down" | "up" => {
                let line = text::reading().line * 3.;
                if let Some(list) = self.notes.note.list() {
                    list.scroll_by(if key == "down" { line } else { -line });
                }
            }
            _ => return false,
        }
        true
    }

    fn copy_answer(&mut self, cx: &mut Context<Self>) {
        let words = self.talk.as_ref().map(|talk| talk.told.words.clone());
        if let Some(words) = words.filter(|words| !words.is_empty()) {
            super::copy(words, cx);
            self.close(cx);
        }
    }

    fn talk_there(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(run) = self.talk.as_ref().and_then(|talk| talk.run) {
            self.deed(Deed::Go(What::Run(run)), window, cx);
        }
    }

    /// The answer as a note of their own, to go on with.
    fn keep_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(talk) = &self.talk else { return };
        if talk.told.going || talk.told.words.is_empty() {
            return;
        }
        let asked = talk.asked.replace('\n', " ");
        let mut body = format!("# {}\n\n{}\n", asked.trim(), talk.told.words.trim());
        for page in &talk.told.pages {
            if let Some(url) = &page.url {
                body.push_str(&format!("\n<{url}>"));
            }
        }
        self.begin_with(body, window, cx);
    }

    pub(super) fn talk_page(&mut self, window: &Window, cx: &mut Context<Self>) -> Page {
        self.know_pages(cx);
        let Some(talk) = &self.talk else {
            return self.nothing("", cx);
        };
        if talk.asked.is_empty() {
            let says = Says {
                lead: Some(self.who(State::Rests)),
                title: crate::shell::creature::ask(),
                lines: vec!["The answer comes here, and goes on when you leave.".into()],
                ..Says::default()
            };
            return self.says(says, Vec::new(), window);
        }
        let look = zephium_ui::parts::launcher::glass(cx);
        let (told, asked) = (talk.told.clone(), talk.asked.clone());
        let line = match (&told.line, told.going) {
            (line, true) if line.is_empty() => "Reading your question".into(),
            (line, _) => line.clone(),
        };
        let state = match (told.going, told.waits) {
            (_, true) => State::Asks,
            (true, _) => State::Reads,
            _ => State::Found,
        };
        let has_words = !told.words.is_empty();
        let head = Says {
            lead: Some(self.who(state)),
            title: asked,
            lines: if told.going || !has_words {
                vec![line]
            } else {
                Vec::new()
            },
            followed: true,
            ..Says::default()
        };
        let above = head.height(window);
        let pages = told.pages.into_iter().take(PAGES).enumerate();
        // The pages it is from. A press opens one.
        let pages: Vec<_> = pages
            .map(|(i, page)| {
                let site = page.url.as_deref().and_then(crate::media::site);
                let site = site.filter(|site| *site != page.name).unwrap_or_default();
                let mark = self.mark(&page, cx);
                let name = page.name.clone();
                let press = self.press(cx, move |this, window, cx| {
                    this.pick(page.clone(), window, cx);
                });
                Row::new(("answer-page", i), name)
                    .about(site)
                    .lead(mark)
                    .on_press(move |_, window, cx| press(window, cx))
            })
            .collect();
        let foot = self.talk_deeds(cx);
        let edge = size::launcher_edge();
        let mut below = edge;
        if !pages.is_empty() {
            below += Row::height() * pages.len() as f32 + space::s12();
        }
        if foot.is_some() {
            below += size::control_l() + space::s12();
        }
        // As high as its words are; what is longer than the piece is scrolled.
        let tall = self.tall_words().filter(|_| has_words).unwrap_or_default();
        let most = size::launcher_piece() - above - below;
        let tall = tall.min(most).max(px(0.));
        let answer = has_words.then(|| self.note_lines(px(0.), cx)).flatten();
        let words = div()
            .size_full()
            .step(text::body())
            .text_color(look.ink.primary)
            .children(answer);
        let page = div()
            .flex()
            .flex_col()
            .size_full()
            .pb(edge)
            .child(head)
            .child(self.sheet_of_words(words).flex_none().h(tall))
            // What it is from and what can be done lie at the foot.
            .child(div().flex_1())
            .children((!pages.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .pt(space::s12())
                    .px(size::launcher_in())
                    .children(pages)
            }))
            .children(foot.map(|foot| foot.mt(space::s12())));
        let high = (above + tall + below).max(size::launcher_list());
        (page.into_any_element(), high)
    }

    /// How high the words are that were drawn last. Before the new ones were
    /// measured it is as it was.
    fn tall_words(&mut self) -> Option<Pixels> {
        let list = self.notes.note.list()?;
        let talk = self.talk.as_mut()?;
        let all = list.max_offset_for_scrollbar().y + list.viewport_bounds().size.height;
        let last = list.item_count().checked_sub(1)?;
        if list.item_is_above_viewport(last).is_some() || all > talk.tall {
            talk.tall = all;
        }
        Some(talk.tall)
    }

    fn talk_deeds(&self, cx: &Context<Self>) -> Option<gpui::Div> {
        let talk = self.talk.as_ref()?;
        let mut does = Vec::with_capacity(3);
        if !talk.told.going && !talk.told.words.is_empty() {
            does.push(self.deed_for("do-copy", "Copy", "↩", cx, |this, _, cx| {
                this.copy_answer(cx);
            }));
            does.push(self.deed_for(
                "do-keep",
                "Keep as a note",
                keys("⌘N", "Ctrl N"),
                cx,
                |this, window, cx| this.keep_answer(window, cx),
            ));
        }
        if talk.run.is_some() {
            does.push(self.deed_for(
                "do-open",
                "Open",
                keys("⌘O", "Ctrl O"),
                cx,
                |this, window, cx| this.talk_there(window, cx),
            ));
        }
        if let Some(copy) = does.first_mut().filter(|does| does.id == "do-copy") {
            copy.kind = ButtonKind::Main;
        }
        (!does.is_empty()).then(|| {
            div()
                .flex()
                .flex_none()
                .h(size::control_l())
                .pl(size::launcher_words())
                .child(buttons(does, Vec::new(), self.held))
        })
    }
}
