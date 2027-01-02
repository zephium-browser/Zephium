//! What settings, history, bookmarks and downloads share: the window's line
//! to their owners, the list's cursor, and the line that says what was done
//! and takes it back.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderImage, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{Input, InputState};
use zephium_host::bookmarks::Browser;
use zephium_host::contract::{Ask, Frame, Outcome, Refusal, Ticket};
use zephium_host::owner;
use zephium_host::settings::SettingChange;
use zephium_ui::parts::{Button, ButtonSize, Lead, Notice, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::hands::At;
use super::{act, Panel};
use crate::model::{Intent, Open, Origin};
use crate::shell::{Place, Shell};

/// Long enough to read and to reach.
const STAYS: Duration = Duration::from_secs(9);

pub(in crate::shell) type Run = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

/// What was just done, and what takes it back.
struct Said {
    removed_password: Option<u64>,
    sign: Sign,
    words: SharedString,
    action: Option<(&'static str, Run)>,
    /// The last change of the workspace before it.
    after: Option<Ticket>,
    _leaves: gpui::Task<()>,
}

#[derive(Default)]
pub(in crate::shell) struct Everyday {
    /// Since when it was asked what they come back to.
    pub(super) asked_back: Option<i64>,
    #[cfg(test)]
    pub(in crate::shell) pretends_back: Vec<zephium_host::history::CameBack>,
    /// Whether it was asked which other browsers are here, and their own
    /// icons, or nothing where the system has none.
    pub(in crate::shell) asked_browsers: bool,
    pub(in crate::shell) browsers: HashMap<Browser, Option<Arc<RenderImage>>>,
    pub view: Option<std::sync::Arc<Frame>>,
    /// What the last frame brought. `view` runs ahead of it once a change is
    /// answered, and still has to be told as news.
    told: Option<std::sync::Arc<Frame>>,
    pub(super) lists: [super::listed::Listed; 4],
    pub(super) kept: super::bookmarks::Kept,
    pub(super) got: Vec<super::downloads::Line>,
    /// Asking whether all of history should go.
    pub(super) sure: bool,
    said: Option<Said>,
    pub(super) settings: super::settings::Place,
    pub(in crate::shell) added: super::extensions::Added,
    pub(super) start: Option<super::start::Start>,
    pub(super) dismissed_start: bool,
    pub(super) halt: super::halt::Known,
    pub(super) lines: std::cell::RefCell<super::history::Lines>,
    pub(super) library: super::library::Library,
    /// Sites whose kept icon was looked for.
    icons: std::cell::RefCell<std::collections::HashSet<String>>,
    /// Taken off the list, and forgotten once it can't be taken back.
    pub(super) cleared: std::collections::BTreeSet<SharedString>,
    pub(super) people: super::people::State,
    pub(in crate::shell) passwords: super::passwords::State,
}

/// What a screen reader calls a place.
pub(super) fn called(panel: Panel) -> &'static str {
    match panel {
        Panel::Tasks => "Tasks",
        Panel::Notes => "Notes",
        Panel::Time => "Time",
        Panel::Knows => "What Zephium knows",
        Panel::Settings => "Settings",
        Panel::History => "History",
        Panel::Bookmarks => "Bookmarks",
        Panel::Downloads => "Downloads",
        Panel::Extensions => "Extensions",
        Panel::Passwords => "Passwords",
    }
}

/// What became of something asked, in the words of who was asked.
pub(super) fn told(outcome: Option<Outcome>) -> Result<(), &'static str> {
    match outcome {
        Some(Outcome::Done(_)) => Ok(()),
        Some(Outcome::Refused(Refusal::Said(words))) => Err(words),
        Some(Outcome::Refused(Refusal::Busy)) => Err(owner::BUSY),
        Some(Outcome::Refused(_)) => Err(owner::STALE),
        Some(Outcome::Failed(_)) | None => Err("Zephium is closing. Nothing was changed."),
    }
}

impl Shell {
    /// Takes the owners' news at a frame boundary.
    pub(in crate::shell) fn browser_changed(
        &mut self,
        view: &std::sync::Arc<Frame>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.everyday.view = Some(view.clone());
        let old = self.everyday.told.replace(view.clone());
        let title = self.window_title();
        if self.titled != title {
            window.set_window_title(&title);
            self.titled = title;
        }
        if old
            .as_ref()
            .is_none_or(|old| !std::sync::Arc::ptr_eq(&old.extensions, &view.extensions))
        {
            self.extensions_changed(&view.extensions.value.installed, window, cx);
        }
        let same = |f: fn(&Frame) -> *const ()| old.as_ref().is_some_and(|o| f(o) == f(view));
        if !std::sync::Arc::ptr_eq(&self.store.state.settings, &view.settings)
            || old.is_none()
            || self.store.state.places.space != view.places.space
        {
            // Another window in front may belong to another profile.
            let here = window.window_handle();
            if cx.active_window().is_none_or(|front| front == here) {
                self.settings_changed(cx);
            }
            cx.notify();
        }
        if !same(|v| std::sync::Arc::as_ptr(&v.passwords.value).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.history).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.bookmarks).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.profiles).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.bringing).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.credentials).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.levels).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.lists).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.sites).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.extensions).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.downloads).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.updates).cast())
            || !same(|v| std::sync::Arc::as_ptr(&v.looks).cast())
        {
            cx.notify();
        }
        if !same(|v| std::sync::Arc::as_ptr(&v.profiles).cast()) {
            self.people_changed(cx);
        }
        if old.is_none() {
            self.recall();
        } else if !same(|v| std::sync::Arc::as_ptr(&v.memory.value).cast()) {
            self.recalled(cx);
        }
        self.start_if_new(window, cx);
    }

    /// Asks an owner. What it refuses is said in its own words.
    pub(in crate::shell) fn browse(&mut self, ask: Ask, cx: &mut Context<Self>) {
        self.browse_then(
            ask,
            |this, done, cx| {
                if let Err(words) = done {
                    this.notice(words, cx);
                }
            },
            cx,
        );
    }

    pub(in crate::shell) fn browse_then(
        &mut self,
        ask: Ask,
        then: impl FnOnce(&mut Self, Result<(), &'static str>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let asked = self.store.link.ask(ask);
        cx.spawn(async move |this, cx| {
            let done = told(asked.settled.await.ok());
            let _ = this.update(cx, |this, cx| {
                // Its news may be a frame away; what is said next should
                // know it.
                this.everyday.view = Some(this.store.link.latest());
                then(this, done, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Says what was done, with a way back while there is one.
    pub(in crate::shell) fn say(
        &mut self,
        sign: Sign,
        words: impl Into<SharedString>,
        action: Option<(&'static str, Run)>,
        cx: &mut Context<Self>,
    ) {
        self.settle_cleared(cx);
        // Both stand in one place, and the newer takes it.
        self.quiet(cx);
        let leaves = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, cx| this.unsay(cx));
        });
        self.everyday.said = Some(Said {
            removed_password: None,
            sign,
            words: words.into(),
            action,
            after: self.connected.agent.latest.get(),
            _leaves: leaves,
        });
        cx.notify();
    }

    /// Presses what the notice offers.
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn press_said(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let action = self.current_notice().and_then(|said| said.action.clone());
        if let Some((_, act)) = action {
            act(self, window, cx);
        }
    }

    pub(super) fn say_password_removed(
        &mut self,
        id: u64,
        words: String,
        back: Run,
        cx: &mut Context<Self>,
    ) {
        self.say(Sign::Delete, words, Some(("Undo", back)), cx);
        if let Some(said) = &mut self.everyday.said {
            said.removed_password = Some(id)
        }
    }
    fn current_notice(&self) -> Option<&Said> {
        let said = self.everyday.said.as_ref()?;
        if let Some(id) = said.removed_password
            && self
                .everyday
                .view
                .as_ref()?
                .passwords
                .value
                .removed
                .as_ref()?
                .id
                != id
        {
            return None;
        }
        Some(said)
    }

    #[cfg(test)]
    pub(in crate::shell) fn says(&self, words: &str) -> bool {
        self.current_notice()
            .is_some_and(|said| said.words == words)
    }

    /// Takes back what the notice says, where nothing was done since.
    pub(in crate::shell) fn undo_said(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let latest = self.connected.agent.latest.get();
        let said = self.current_notice().filter(|said| said.after == latest);
        let Some(("Undo", run)) = said.and_then(|said| said.action.clone()) else {
            return false;
        };
        run(self, w, cx);
        true
    }

    pub(in crate::shell) fn unsay(&mut self, cx: &mut Context<Self>) {
        self.settle_cleared(cx);
        self.everyday.said = None;
        cx.notify();
    }

    /// A place of the everyday browser was opened or left.
    pub(super) fn everyday_turned(&mut self, panel: Option<Panel>, cx: &mut Context<Self>) {
        let day = &mut self.everyday;
        day.sure = false;
        day.people.leave();
        day.passwords.leave();
        day.settings.turn();
        self.unsay(cx);
        // It keeps nothing, and its settings are its owner's.
        if self.store.link.private {
            return;
        }
        if panel == Some(Panel::Settings) {
            self.read_settings(cx);
        }
    }

    /// True when Escape had something to leave inside the place.
    pub(super) fn everyday_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.leave_setting(window, cx) {
            self.focus_place(window, cx);
            return true;
        }
        if self.everyday.people.leave() || std::mem::take(&mut self.everyday.sure) {
            self.focus_place(window, cx);
            return true;
        }
        match self.places.open.map(At::of) {
            Some(At::List(of)) => self.list_escape(of, window, cx),
            Some(At::Extensions) => {
                let some = self.everyday.added.open.take().is_some();
                if some {
                    self.focus_place(window, cx);
                }
                some
            }
            _ => false,
        }
    }

    /// Opens an address from one of these places and leaves the place.
    pub(in crate::shell) fn open_from_place(
        &mut self,
        url: String,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(None, cx);
        self.return_focus(window, cx);
        self.then(
            Ask::Edit(Intent::Open {
                content: Open::Page { url, title },
                origin: Origin::Field,
            }),
            |this, done, window, cx| match done.and_then(|done| done.card) {
                Some(card) => {
                    this.touch(card);
                    this.open_card(card, window, cx);
                }
                None => this.notice("Couldn’t open this page. Try again.", cx),
            },
        );
    }

    /// The picture or first letter a site is known by.
    pub(in crate::shell) fn site_lead(&self, url: &str, name: &str) -> Lead {
        let site = crate::media::site(url);
        match site
            .as_deref()
            .and_then(|site| self.board.borrow().site_icon(site))
        {
            Some(icon) => Lead::Picture(icon),
            None => {
                if let Some(site) = &site
                    && self.everyday.icons.borrow_mut().insert(site.clone())
                {
                    self.pages.borrow().stored_icon(url);
                }
                Lead::Letter(site.unwrap_or_else(|| name.to_owned()).into())
            }
        }
    }

    /// The whole room of a place, holding the keyboard.
    pub(in crate::shell) fn place_frame(
        &mut self,
        at: At,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let focus = self.places.hands.at_mut(at).focus(cx);
        let panel = at.panel().or(self.places.open);
        let name = panel.map_or("Places", called);
        div()
            .id(id)
            // Where the keyboard is, when the place itself holds it.
            .role(gpui::Role::Region)
            .aria_label(name)
            .key_context("Place")
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .gap(space::s8())
            .step(text::body())
            .text_color(cx.look().ink.primary)
    }

    pub(super) fn render_said(&self, over: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        let said = self.current_notice()?;
        let mut line = Notice::new("said-here", said.sign, said.words.clone());
        if let Some((name, run)) = &said.action {
            let run = run.clone();
            line = line.action(
                Button::new("said-action", *name)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, window, cx| {
                        run(this, window, cx);
                    })),
            );
        }
        line = line.action(
            Button::icon("said-close", Sign::Close, "Close")
                .size(ButtonSize::Small)
                .on_press(act(cx, |this, _, cx| this.unsay(cx))),
        );
        let over = over + self.lasting_notices();
        Some(
            div()
                .absolute()
                .bottom(space::s16() + over)
                .left_0()
                .w_full()
                .flex()
                .justify_center()
                .child(line)
                .into_any_element(),
        )
    }

    /// The same line over the canvas or a page, when no place is open.
    pub(in crate::shell) fn render_said_over(
        &self,
        cw: f32,
        ch: f32,
        cx: &Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<Pixels>)> {
        if self.places.open.is_some() {
            return None;
        }
        // The tools of the canvas stay in reach under it.
        let island = self.island_bounds.filter(|_| self.place == Place::Canvas);
        let over = island.map_or_else(Pixels::default, |b| b.size.height + space::s8());
        let line = self.render_said(over, cx)?;
        let (wide, tall) = (size::ask(), size::table_row());
        let at = gpui::point(
            (gpui::px(cw) - wide) / 2.,
            gpui::px(ch) - space::s16() - over - tall,
        );
        Some((line, gpui::Bounds::new(at, gpui::size(wide, tall))))
    }

    pub(in crate::shell) fn set(
        &mut self,
        what: zephium_core::preferences::Preference,
        to: zephium_core::preferences::PreferenceValue,
        cx: &mut Context<Self>,
    ) {
        let ask = Ask::Set(SettingChange::Set(what, to));
        if what == zephium_core::preferences::Preference::Startup {
            let profile = self.store.scope().0.profile;
            self.browse_then(
                ask,
                move |this, done, cx| {
                    if this.store.scope().0.profile == profile {
                        this.startup_settled(done, cx);
                    }
                },
                cx,
            );
        } else {
            self.browse(ask, cx);
        }
    }

    pub(super) fn startup_settled(
        &mut self,
        done: Result<(), &'static str>,
        cx: &mut Context<Self>,
    ) {
        if let Err(why) = done {
            self.notice(why, cx);
            if why == owner::STALE {
                self.browse(Ask::Set(SettingChange::ReloadStartup), cx);
            }
        }
    }
}

/// The words a row is changed in.
pub(super) fn row_editor(input: &Entity<InputState>, name: &'static str) -> Input {
    Input::new(input)
        .appearance(false)
        .px_0()
        .py_0()
        .h(text::body().line)
        .text_size(text::body().size)
        .line_height(text::body().line)
        .aria_label(name)
}
