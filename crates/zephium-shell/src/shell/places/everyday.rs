//! What settings, history, bookmarks and downloads share: the window's line
//! to their owners, the list's cursor, and the line that says what was done
//! and takes it back.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    div, uniform_list, AnyElement, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};
use gpui_component::input::{Input, InputState};
use zephium_host::contract::{Ask, Frame, Outcome, Refusal};
use zephium_host::owner;
use zephium_host::{bookmarks::BookmarkAsk, history::HistoryAsk, settings::SettingChange};
use zephium_ui::parts::place::{Compose, Empty};
use zephium_ui::parts::{Button, ButtonSize, KeyHint, Lead, Notice, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::hands::At;
use super::{act, Panel};
use crate::model::{Intent, Open, Origin};
use crate::shell::typing::From;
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
    _leaves: gpui::Task<()>,
}

#[derive(Default)]
pub(in crate::shell) struct Everyday {
    pub view: Option<std::sync::Arc<Frame>>,
    /// What the last frame brought. `view` runs ahead of it once a change is
    /// answered, and still has to be told as news.
    told: Option<std::sync::Arc<Frame>>,
    /// What the open list was last asked for.
    pub(super) asked: Option<String>,
    /// The next part of a long list is on its way.
    pub(super) more: bool,
    pub(super) address: bool,
    pub(super) at: Option<usize>,
    /// The one folder all bookmarks are in: the place opens inside it.
    pub(super) sole: Option<i64>,
    pub(super) editing: Option<(i64, Entity<InputState>, gpui::Subscription)>,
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
    pub(super) passwords: super::passwords::State,
}

/// What a place with a list is made of.
pub(super) struct ListPlace {
    pub name: &'static str,
    pub wide: Pixels,
    pub head: AnyElement,
    pub rows: usize,
    /// Said in place of the rows.
    pub none: Option<Empty>,
}

/// What a screen reader calls a place.
pub(super) fn called(panel: Panel) -> &'static str {
    match panel {
        Panel::Needs => "Needs you",
        Panel::Tasks => "Tasks",
        Panel::Notes => "Notes",
        Panel::Time => "Time",
        Panel::Knows => "What Zephium knows",
        Panel::Settings => "Settings",
        Panel::History => "History",
        Panel::Bookmarks => "Bookmarks",
        Panel::Downloads => "Downloads",
        Panel::Extensions => "Extensions",
    }
}

/// What became of something asked, in the words of who was asked.
fn told(outcome: Option<Outcome>) -> Result<(), &'static str> {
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
        let leaves = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, cx| this.unsay(cx));
        });
        self.everyday.said = Some(Said {
            removed_password: None,
            sign,
            words: words.into(),
            action,
            _leaves: leaves,
        });
        cx.notify();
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

    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) fn check_undo(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(("Undo", run)) = self.current_notice().and_then(|s| s.action.clone()) else {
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
        day.asked = None;
        day.more = false;
        day.address = false;
        day.at = None;
        day.sole = None;
        day.editing = None;
        day.sure = false;
        day.people.leave();
        day.passwords.leave();
        day.settings.turn();
        *day.lines.get_mut() = Default::default();
        self.leave_library(cx);
        self.unsay(cx);
        // It keeps nothing, and its settings are its owner's.
        if self.store.link.private {
            return;
        }
        if panel == Some(Panel::Settings) {
            self.read_settings(cx);
        }
        if panel == Some(Panel::Extensions) {
            self.arrive_extensions(cx);
        }
        if panel != Some(Panel::History) && self.holds_history() {
            // The visits read so far need not stay in memory.
            self.browse(Ask::History(HistoryAsk::Close), cx);
        }
    }

    fn holds_history(&self) -> bool {
        self.everyday
            .view
            .as_ref()
            .is_some_and(|v| v.history.value.loaded)
    }

    /// True when Escape had something to leave inside the place.
    pub(super) fn everyday_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.everyday.address {
            self.dismiss_address(window, cx);
            return true;
        }
        if self.leave_setting(window, cx) {
            self.focus_place(window, cx);
            return true;
        }
        if self.library_escape(cx) {
            cx.notify();
            return true;
        }
        let extension = self.places.open == Some(Panel::Extensions)
            && self.everyday.added.open.take().is_some();
        if extension
            || self.everyday.people.leave()
            || std::mem::take(&mut self.everyday.sure)
            || self.everyday.editing.take().is_some()
        {
            self.focus_place(window, cx);
            return true;
        }
        false
    }

    pub(in crate::shell) fn prompt_address(
        &mut self,
        download: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.places.open
            != Some(if download {
                Panel::Downloads
            } else {
                Panel::Bookmarks
            })
        {
            return;
        }
        self.everyday.address = true;
        self.places.hands.middle.line = None;
        self.everyday.at = None;
        self.line(At::Middle, "Address", Self::save_address, w, cx);
        self.focus_line(At::Middle, w, cx);
        cx.notify()
    }
    fn dismiss_address(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.everyday.address = false;
        self.places.hands.middle.line = None;
        self.focus_place(w, cx);
        cx.notify()
    }
    fn save_address(&mut self, _: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.everyday.address {
            return;
        }
        let Some(address) = self
            .places
            .hands
            .middle
            .line
            .as_ref()
            .and_then(|(input, _)| {
                zephium_core::navigation::web_address(input.read(cx).value().trim())
            })
        else {
            return self.notice("Enter a web address", cx);
        };
        let title = address.host_str().unwrap_or_default().to_owned();
        let url = address.to_string();
        self.dismiss_address(w, cx);
        match self.places.open {
            Some(Panel::Downloads) => self.open_from_place(url, title, w, cx),
            Some(Panel::Bookmarks) => {
                let parent = self
                    .everyday
                    .view
                    .as_ref()
                    .and_then(|v| v.bookmarks.value.parent);
                self.browse(Ask::Bookmarks(BookmarkAsk::Add { parent, title, url }), cx);
            }
            _ => {}
        }
    }
    /// The line a place is searched on.
    pub(super) fn find_line(
        &mut self,
        rows: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, String) {
        if self.everyday.address {
            let download = self.places.open == Some(Panel::Downloads);
            let line = self.line(At::Middle, "Address", Self::save_address, window, cx);
            let help = if download {
                "Paste a fresh download link"
            } else {
                "Bookmark address"
            };
            let editor = div()
                .flex()
                .items_center()
                .gap(space::s6())
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(Compose::new(&line, help).sign(Sign::Link)),
                )
                .child(
                    Button::new("save-address", if download { "Try again" } else { "Save" })
                        .size(ButtonSize::Small)
                        .on_press(act(cx, |s, w, cx| s.save_address(false, w, cx))),
                )
                .child(
                    Button::icon("close-address", Sign::Close, "Cancel")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, |s, w, cx| s.dismiss_address(w, cx))),
                );
            return (editor.into_any_element(), String::new());
        }
        let placeholder = self.places.open.map_or("", super::library::placeholder);
        let line = self.line(At::Middle, placeholder, Self::open_at_cursor, window, cx);
        let words = line.read(cx).value().trim().to_owned();
        let mut compose = Compose::new(&line, placeholder).sign(Sign::Search);
        let empty = line.read(cx).value().is_empty();
        if !words.is_empty() && rows > 0 {
            compose = compose.end(KeyHint("↩".into()));
        }
        let el = div()
            .capture_key_down(cx.listener(move |this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "down" && !e.keystroke.modifiers.modified() && rows > 0 {
                    this.focus_place(window, cx);
                    this.step(1, cx);
                    cx.stop_propagation();
                }
                // What narrows the list stands before the words.
                if e.keystroke.key == "backspace" && empty && this.library_escape(cx) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(compose)
            .into_any_element();
        (el, words)
    }

    /// Moves the list's cursor over its rows. Heads are stepped over.
    pub(super) fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.rows_to_choose(cx);
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let now = self
            .everyday
            .at
            .and_then(|at| rows.iter().position(|r| *r == at));
        let next = match now {
            Some(now) => now.saturating_add_signed(by).min(last),
            None => 0,
        };
        self.everyday.at = Some(rows[next]);
        let across = self.everyday.library.across.max(1);
        self.places
            .hands
            .middle
            .list
            .scroll_to_item(rows[next] / across, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn rows_to_choose(&self, cx: &Context<Self>) -> Vec<usize> {
        match self.places.open {
            Some(Panel::History) => self.history_rows(),
            Some(Panel::Bookmarks) => self.bookmark_rows(),
            Some(Panel::Downloads) => self.download_rows(cx),
            _ => Vec::new(),
        }
    }

    /// Return on the search line opens the first thing found.
    pub(super) fn open_at_cursor(
        &mut self,
        new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.everyday.at.is_none() {
            self.everyday.at = self.rows_to_choose(cx).first().copied();
        }
        self.open_row_here(new, window, cx);
    }

    fn open_row_here(&mut self, new: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.everyday.at else { return };
        match self.places.open {
            Some(Panel::History) => self.open_visit(at, new, window, cx),
            Some(Panel::Bookmarks) => self.open_bookmark(at, new, window, cx),
            Some(Panel::Downloads) => self.open_download(at, cx),
            _ => {}
        }
    }

    /// The start screen's trial or a list of pages, whichever stands, takes
    /// what is typed while no line of its own has the keyboard.
    pub(in crate::shell) fn place_takes_typing(&self) -> Option<(gpui::FocusHandle, From)> {
        let focus = self.places.hands.middle.focus.clone()?;
        if self.starting() {
            return self.at_the_field().then_some((focus, From::Trial));
        }
        let list = matches!(
            self.places.open,
            Some(Panel::History | Panel::Bookmarks | Panel::Downloads)
        );
        (list && !self.everyday.sure).then_some((focus, From::List))
    }

    /// The search line, as the first letter typed at a list reaches it.
    pub(in crate::shell) fn list_writing(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<InputState>> {
        let line = self.places.hands.middle.line.as_ref()?.0.clone();
        self.focus_line(At::Middle, window, cx);
        self.everyday.at = None;
        Some(line)
    }

    /// The list's keys, when nothing is being written.
    pub(super) fn list_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typing = !self
            .places
            .hands
            .middle
            .focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window));
        if typing || self.everyday.sure {
            return;
        }
        let k = &e.keystroke;
        let across = self.everyday.library.across.max(1);
        match k.key.as_str() {
            "up" | "down" | "left" | "right" if k.modifiers.alt => {
                let back = matches!(k.key.as_str(), "up" | "left");
                self.shift_bookmark(if back { -1 } else { 1 }, cx);
            }
            "left" if across > 1 => self.step(-1, cx),
            "right" if across > 1 => self.step(1, cx),
            "down" => self.step(across as isize, cx),
            "up" => {
                let rows = self.rows_to_choose(cx);
                if self
                    .everyday
                    .at
                    .is_none_or(|at| rows.iter().take(across).any(|r| *r == at))
                {
                    self.focus_line(At::Middle, window, cx);
                    self.everyday.at = None;
                } else {
                    self.step(-(across as isize), cx);
                }
            }
            "enter" => self.open_row_here(k.modifiers.secondary(cx), window, cx),
            "backspace" | "delete" => {
                let Some(at) = self.everyday.at else { return };
                match self.places.open {
                    Some(Panel::History) => self.remove_visit(at, cx),
                    Some(Panel::Bookmarks) => self.remove_bookmark(at, cx),
                    Some(Panel::Downloads) => self.clear_download(at, cx),
                    _ => return,
                }
            }
            // Letters belong to the search line, wherever the cursor is: the
            // system's text input brings them there.
            _ if !(k.modifiers.platform || k.modifiers.control) => {
                self.typing.taken = false;
                return;
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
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

    /// A place with a list: its head, the rows or why there are none, and
    /// what was just done.
    pub(super) fn list_place(
        &mut self,
        place: ListPlace,
        row: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ListPlace {
            name,
            wide,
            head,
            rows,
            none,
        } = place;
        let body =
            match none {
                Some(none) => div().w(wide).mx_auto().child(none).into_any_element(),
                None => uniform_list(
                    name,
                    rows,
                    cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                        range
                            .map(|n| {
                                div().w_full().flex().justify_center().child(
                                    div().w(wide).flex_none().child(row(this, n, window, cx)),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.places.hands.middle.list)
                .size_full()
                .pb(space::s32())
                .into_any_element(),
            };
        let said = self.render_said(gpui::px(0.), cx);
        self.place_frame(At::Middle, name, cx)
            .on_key_down(cx.listener(Self::list_key))
            .gap(space::s4())
            .child(div().flex_none().w(wide).mx_auto().child(head))
            .child(
                div()
                    .id((name, 1usize))
                    .role(gpui::Role::List)
                    .aria_label(name)
                    .flex_1()
                    .min_h_0()
                    .child(body),
            )
            .children(said)
            .into_any_element()
    }

    /// The whole room of a place, holding the keyboard.
    pub(in crate::shell) fn place_frame(
        &mut self,
        at: At,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let focus = self.places.hands.at_mut(at).focus(cx);
        let name = match at {
            At::Tasks => "Tasks",
            At::Bell => "Needs you",
            _ => self.places.open.map_or("Places", called),
        };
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
        .aria_label(name)
}
