//! What an agent answers, read here. The run is the one a window shows; it
//! goes on when the launcher is gone, and is found here again.

use gpui::{
    div, AnyElement, Context, IntoElement as _, Keystroke, ParentElement as _, SharedString,
    Styled as _, Window,
};
use zephium_core::product::ResourceId;
use zephium_find::{Found, What};
use zephium_ui::parts::launcher::{foot, Deed as Do};
use zephium_ui::parts::Typed as _;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::draw::keys;
use super::{Deed, Launcher, Told, Was};
use crate::shell::places::books::{note_width, Draws as _};

/// Pages it read that are named below it.
const PAGES: usize = 4;

pub(super) struct Talk {
    was: Option<Was>,
    asked: SharedString,
    /// None until it has begun.
    run: Option<ResourceId>,
    told: Told,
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
        self.phrases.clear();
        self.at = super::At::Nowhere;
        self.talk = Some(Talk {
            was: Some(was),
            asked,
            run,
            told: Told {
                going: true,
                ..Told::default()
            },
        });
        self.notes.note.read("");
    }

    pub(super) fn leave_talk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.notes.note = Default::default();
        if let Some(was) = self.talk.take().and_then(|talk| talk.was) {
            self.be_again(was, window, cx);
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
        // Before anything is typed each says how far it is. Nothing comes or
        // goes under the eye.
        if !self.is_turned() && self.typed.is_empty() && !self.works.is_empty() {
            let now = self.around.works(cx);
            for i in 0..self.works.len() {
                let run = self.works[i].run;
                let Some(new) = now.iter().find(|new| new.run == run) else {
                    continue;
                };
                if *new == self.works[i] {
                    continue;
                }
                let row = |row: &&mut Found| row.what == What::Run(run);
                if let Some(row) = self.ongoing.iter_mut().find(row) {
                    row.detail = new.line.to_string();
                }
                self.works[i] = new.clone();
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

    pub(super) fn talk_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        self.know_pages(cx);
        let Some(talk) = &self.talk else {
            return div().into_any_element();
        };
        if talk.asked.is_empty() {
            return self.nothing("The answer comes here. It goes on when you leave.", cx);
        }
        let quiet = |words: SharedString| {
            div()
                .step(text::body())
                .text_color(look.ink.secondary)
                .child(words)
        };
        let told = &talk.told;
        let line = match (&told.line, told.going) {
            (line, true) if line.is_empty() => "Reading your question".into(),
            (line, _) => line.clone(),
        };
        let line = (told.going || told.words.is_empty()).then(|| quiet(line));
        let pages = told.pages.iter().take(PAGES).cloned().collect::<Vec<_>>();
        let words = !told.words.is_empty();
        let asked = talk.asked.clone();
        let mut below = Vec::with_capacity(pages.len());
        for page in pages {
            let mark = self.mark(&page, size::favicon(), cx);
            let site = page.url.as_deref().and_then(crate::media::site);
            below.push(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(space::s6())
                    .child(mark)
                    .child(div().min_w_0().one_line().child(site.unwrap_or(page.name))),
            );
        }
        let answer = words.then(|| self.note_lines(gpui::px(0.), cx)).flatten();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .px(space::s24())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .w_full()
                    .max_w(note_width())
                    .gap(space::s4())
                    .pb(space::s8())
                    .child(
                        div()
                            .step(text::title())
                            .text_color(look.ink.primary)
                            .lines(2)
                            .child(asked),
                    )
                    .children(line),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .children(answer),
            )
            .children((!below.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w_full()
                    .max_w(note_width())
                    .gap(space::s16())
                    .py(space::s8())
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .children(below)
            }))
            .into_any_element()
    }

    pub(super) fn talk_deeds(&self, cx: &mut Context<Self>) -> gpui::Div {
        let Some(talk) = &self.talk else {
            return foot(Vec::new(), None, cx);
        };
        let deed = |id, name: &'static str, sign, keys: SharedString, press| Do {
            id,
            name: name.into(),
            sign,
            keys,
            press,
        };
        let mut left = Vec::with_capacity(3);
        if talk.asked.is_empty() {
            let back = self.press(cx, |this, window, cx| this.leave_talk(window, cx));
            left.push(deed("do-back", "Back", Sign::Back, "Esc".into(), back));
        }
        if !talk.told.going && !talk.told.words.is_empty() {
            let copy = self.press(cx, |this, _, cx| this.copy_answer(cx));
            left.push(deed("do-copy", "Copy", Sign::Copy, "↩".into(), copy));
            let keep = self.press(cx, |this, window, cx| this.keep_answer(window, cx));
            let name = "Keep as a note";
            left.push(deed(
                "do-keep",
                name,
                Sign::Note,
                keys("⌘N", "Ctrl N"),
                keep,
            ));
        }
        if talk.run.is_some() {
            let open = self.press(cx, |this, window, cx| this.talk_there(window, cx));
            left.push(deed(
                "do-open",
                "Open",
                Sign::Open,
                keys("⌘O", "Ctrl O"),
                open,
            ));
        }
        let left = left.into_iter().map(|deed| deed.into_any_element());
        let quiet = talk.told.going.then(|| {
            div()
                .px(space::s8())
                .child("It goes on when you leave")
                .into_any_element()
        });
        foot(left.collect(), self.told(cx).or(quiet), cx)
    }
}
