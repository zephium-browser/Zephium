//! The window's keys, from the keymap a person can change. Only commands that
//! do something here are listed, and a change works from the next key on.

use std::collections::HashMap;

use gpui::{
    Action, App, Context, Div, Global, InteractiveElement, KeyBinding, KeyBindingContextPredicate,
    NoAction, SharedString, Stateful,
};
use zephium_core::commands;
use zephium_core::ports::engine::PAGE_ESCAPE;

pub(super) use super::keyboard::shown;
use super::keyboard::{self, written};
use super::Panel;
use crate::launcher::Stands;
use crate::shell::{actions::*, page::PageAsk, Command, Shell};

pub(in crate::shell) struct Known {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub(in crate::shell) action: fn() -> Box<dyn Action>,
}

macro_rules! known {
    ($($group:literal { $($id:literal $action:ident $(($args:expr))? $name:literal)* })*) => {
        pub(in crate::shell) const KNOWN: &[Known] = &[$($(Known {
            id: $id,
            name: $name,
            group: $group,
            action: || Box::new($action $(($args))?),
        },)*)*];
    };
}

known! {
    "Voice" { "work.dictate" Talk "Talk or dictate" }
    "Pages" {
        "tab.new" NewPage "New card"
        "url.focus" FocusField "Open the field"
        "tab.close" CloseCard "Close the card"
        "nav.back" GoBack "Back"
        "nav.forward" GoForward "Forward"
        "nav.reload" Reload "Reload"
        "nav.home" Home(HomeKey::Page) "Go home"
        "find.show" FindWords "Find in page"
        "find.next" FindNext "Find the next one"
        "find.previous" FindPrevious "Find the one before"
        "page.reader" ReadPage "Reader"
        "page.captureTask" CatchTask "Capture a task"
        "page.clipNote" ClipNote "Save a passage to Notes"
        "note.picture" ClipPicture "Save page picture to Notes"
        "split.choose" SideBySide "Open side by side"
        "page.copyLink" CopyLink "Copy link"
        "page.save" SavePage "Save page"
        "page.print" PrintPage "Print"
        "page.viewSource" PageSource "View source"
        "bookmark.add" KeepPage "Bookmark this page"
    }
    "Places" {
        "tab.reopen" ReopenPage "Reopen closed page"
        "tab.next" NextPage "Next page"
        "tab.previous" PreviousPage "Previous page"
        "nav.hardReload" HardReload "Reload without cache"
        "nav.stop" StopPage "Stop loading"
        "page.devtools" Inspector "Inspector"
        "window.fullscreen" FullScreen "Full screen"
        "tool.notes" OpenNotes "Notes"
        "note.new" BlankNote "New note"
        "tool.tasks" OpenTasks "Tasks"
        "tool.time" OpenTime "Time"
        "tool.ai" AskField "Ask"
        "launcher.toggle" NewPage "Open the launcher over any app"
        "launcher.clipboard" NewPage "Open what you copied over any app"
        "tool.history" OpenHistory "History"
        "tool.bookmarks" OpenBookmarks "Bookmarks"
        "tool.downloads" Downloads "Downloads"
        "browser.settings" OpenSettings "Settings"
    }
    "Window" {
        "zoom.in" ZoomIn "Larger"
        "zoom.out" ZoomOut "Smaller"
        "zoom.reset" ShowAll "Usual size, or the whole canvas"
        "sidebar.toggleCompact" ToggleSidebar "Show or hide the sidebar"
        "tab.recent.next" NextRecent "Next recent card"
        "tab.recent.previous" PreviousRecent "Previous recent card"
        "window.newPrivate" PrivateWindow "New private window"
    }
    "Spaces and apps" {
        "space.previous" Home(HomeKey::Step(-1)) "Previous space"
        "space.next" Home(HomeKey::Step(1)) "Next space"
        "space.select.1" Home(HomeKey::Space(0)) "Switch to space 1"
        "space.select.2" Home(HomeKey::Space(1)) "Switch to space 2"
        "space.select.3" Home(HomeKey::Space(2)) "Switch to space 3"
        "space.select.4" Home(HomeKey::Space(3)) "Switch to space 4"
        "space.select.5" Home(HomeKey::Space(4)) "Switch to space 5"
        "space.select.6" Home(HomeKey::Space(5)) "Switch to space 6"
        "space.select.7" Home(HomeKey::Space(6)) "Switch to space 7"
        "space.select.8" Home(HomeKey::Space(7)) "Switch to space 8"
        "space.select.9" Home(HomeKey::Space(8)) "Switch to space 9"
        "tab.select.1" Home(HomeKey::App(0)) "Open app 1"
        "tab.select.2" Home(HomeKey::App(1)) "Open app 2"
        "tab.select.3" Home(HomeKey::App(2)) "Open app 3"
        "tab.select.4" Home(HomeKey::App(3)) "Open app 4"
        "tab.select.5" Home(HomeKey::App(4)) "Open app 5"
        "tab.select.6" Home(HomeKey::App(5)) "Open app 6"
        "tab.select.7" Home(HomeKey::App(6)) "Open app 7"
        "tab.select.8" Home(HomeKey::App(7)) "Open app 8"
        "tab.select.last" Home(HomeKey::LastApp) "Open last app"

    }
}

/// The keys bound now, by command: as the person chose them, and as the
/// keyboard in use writes them.
#[derive(Default)]
struct Bound(HashMap<&'static str, (String, String)>);
impl Global for Bound {}

/// What was pressed, as the keymap stores it. None for keys it can't name,
/// or that would not be heard again under that name.
pub(super) fn pressed(k: &gpui::Keystroke, cx: &App) -> Option<String> {
    keyboard::pressed(k, |keys| {
        binding(keys, Box::new(NoAction), cx)
            .is_some_and(|b| b.match_keystrokes(std::slice::from_ref(k)) == Some(false))
    })
}

/// Keys for the whole window. None when the window can't read them.
fn binding(keys: &str, action: Box<dyn Action>, cx: &App) -> Option<KeyBinding> {
    let window = KeyBindingContextPredicate::parse("Shell").ok()?;
    KeyBinding::load(keys, action, Some(window.into()), false, None, cx).ok()
}

/// What a command does here, or the one it is a second key for.
fn known(id: &str) -> Option<&'static Known> {
    let id = commands::runs_as(id);
    KNOWN.iter().find(|k| k.id == id)
}

/// Binds every command that differs from what is bound now.
fn rebind(want: impl Iterator<Item = (&'static str, Option<String>)>, cx: &mut App) -> bool {
    let mut bound = std::mem::take(&mut cx.default_global::<Bound>().0);
    let (mut off, mut on) = (Vec::new(), Vec::new());
    for (id, accelerator) in want {
        if [commands::LAUNCHER, commands::CLIPBOARD].contains(&id) {
            continue;
        }
        let Some(known) = known(id) else {
            continue;
        };
        let keys = accelerator.and_then(|a| Some((written(&a)?, a)));
        if bound.get(id).map(|(_, keys)| keys) == keys.as_ref().map(|(keys, _)| keys) {
            continue;
        }
        if let Some((_, old)) = bound.remove(id) {
            off.extend(binding(&old, Box::new(NoAction), cx));
        }
        if let Some((keys, chosen)) = keys
            && let Some(binding) = binding(&keys, (known.action)(), cx)
        {
            on.push(binding);
            bound.insert(id, (chosen, keys));
        }
    }
    let changed = !off.is_empty() || !on.is_empty();
    // The later of two wins, so a key that moved works for its new command.
    cx.bind_keys(off);
    cx.bind_keys(on);
    cx.set_global(Bound(bound));
    changed
}

/// The keys everyone starts with. They move along when another keyboard is
/// chosen in the system.
pub(in crate::shell) fn bind_defaults(cx: &mut App) {
    keyboard::take(cx);
    cx.on_keyboard_layout_change(|cx| {
        keyboard::take(cx);
        follow_layout(cx);
    })
    .detach();
    rebind(
        commands::REGISTRY
            .iter()
            .map(|c| (c.id, c.default_accelerator().map(str::to_owned))),
        cx,
    );
}

fn follow_layout(cx: &mut App) {
    let bound = cx.default_global::<Bound>().0.iter();
    let chosen: Vec<_> = bound
        .map(|(id, (chosen, _))| (*id, Some(chosen.clone())))
        .collect();
    let changed = rebind(chosen.into_iter(), cx);
    #[cfg(target_os = "macos")]
    if changed {
        crate::shell::refresh_menus(cx);
    }
    if changed {
        cx.refresh_windows();
    }
}

impl Shell {
    pub(super) fn follow_keys(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.everyday.view else {
            return;
        };
        let keymap = view.settings.value.keymap.clone();
        if keymap.is_empty() {
            return;
        }
        let everywhere = [commands::LAUNCHER, commands::CLIPBOARD];
        let private = self.store.link.private;
        for command in everywhere.into_iter().filter(|_| !private) {
            let Some(entry) = keymap.iter().find(|e| e.id == command) else {
                continue;
            };
            let was = crate::launcher::stands(command, cx);
            let heard = crate::launcher::bind(command, entry.accelerator.as_deref(), cx);
            // Where nothing listens at all, Settings says so.
            if !heard && was != Stands::Refused && was != Stands::Deaf {
                self.notice(
                    "The launcher’s key belongs to another program. Settings › Shortcuts says more.",
                    cx,
                );
            }
        }
        let changed = rebind(
            keymap.iter().filter_map(|e| {
                let command = commands::get(&e.id)?;
                Some((command.id, e.accelerator.clone()))
            }),
            cx,
        );
        #[cfg(target_os = "macos")]
        if changed {
            crate::shell::refresh_menus(cx);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = changed;
    }

    /// A page in front kept the keys and says which command they were for.
    pub fn page_keys(
        &mut self,
        item: zephium_core::ids::ItemId,
        id: &str,
        at: std::time::Instant,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if cfg!(windows) && id == "work.dictate" {
            if self
                .front_card()
                .is_some_and(|card| self.pages.borrow().owns_item(card, item))
                && matches!(self.place, crate::shell::Place::Open(_))
            {
                self.voice_press(at, window, cx);
            }
            return;
        }
        // The page's own Escape, which it had no use for.
        if id == PAGE_ESCAPE {
            let in_front = self.open_page_id().or(self.board.borrow().in_use);
            if in_front.is_some_and(|card| self.pages.borrow().owns_item(card, item)) {
                self.command(Command::Escape, window, cx);
            }
            return;
        }
        if let Some(known) = known(id) {
            let (focus, action) = (self.focus.clone(), (known.action)());
            window.defer(cx, move |window, cx| {
                focus.dispatch_action(action.as_ref(), window, cx);
            });
        }
    }

    pub(in crate::shell) fn menu_command(
        &self,
        id: &'static str,
        name: &'static str,
        sign: zephium_ui::sign::Sign,
        command: &str,
    ) -> zephium_ui::parts::MenuItem {
        let item = zephium_ui::parts::MenuItem::new(id, name).sign(sign);
        match self.keys_of(command) {
            Some(keys) => item.keys(keys),
            None => item,
        }
    }

    /// The keys of a command as they are now.
    pub(crate) fn keys_of(&self, id: &str) -> Option<SharedString> {
        let entry = self
            .store
            .state
            .settings
            .value
            .keymap
            .iter()
            .find(|e| e.id == id);
        match entry {
            Some(entry) => entry.accelerator.as_deref().map(shown),
            None => commands::get(id)?.default_accelerator().map(shown),
        }
    }
}

/// What these places do from a key or a menu.
pub(in crate::shell) fn wire(el: Stateful<Div>, cx: &mut Context<Shell>) -> Stateful<Div> {
    el.on_action(cx.listener(|this, key: &Home, window, cx| match key.0 {
        HomeKey::Page => {
            this.show_panel(None, cx);
            if let Some(url) = zephium_core::preferences::home_page(
                &this.word(zephium_core::preferences::Preference::Home, ""),
            ) {
                this.open_page(url, crate::model::Origin::Field);
            } else {
                this.go_back(window, cx);
            }
        }
        HomeKey::LastApp => this.open_app_at(
            this.store.state.places.apps.len().saturating_sub(1),
            window,
            cx,
        ),
        HomeKey::App(i) => this.open_app_at(i, window, cx),
        HomeKey::Space(i) => this.space_at(i, window, cx),
        HomeKey::Step(step) => this.step_space(step, window, cx),
    }))
    .on_action(cx.listener(|s, _: &ReopenPage, w, cx| s.reopen(None, w, cx)))
    .on_action(cx.listener(|s, _: &NextPage, w, cx| s.step_page(true, w, cx)))
    .on_action(cx.listener(|s, _: &PreviousPage, w, cx| s.step_page(false, w, cx)))
    .on_action(cx.listener(|s, _: &OpenNotes, w, cx| s.turn_tool(Panel::Notes, w, cx)))
    .on_action(cx.listener(|s, _: &OpenTasks, w, cx| s.turn_tool(Panel::Tasks, w, cx)))
    .on_action(cx.listener(|s, _: &OpenTime, w, cx| s.turn_tool(Panel::Time, w, cx)))
    .on_action(cx.listener(|s, _: &BlankNote, _, cx| {
        s.show_panel(None, cx);
        s.new_note(String::new());
    }))
    .on_action(cx.listener(|s, _: &AskField, w, cx| s.ask_in_field(w, cx)))
    .on_action(cx.listener(|s, _: &HardReload, _, _| {
        if let Some(id) = s.open_page_id() {
            s.pages.borrow_mut().hard_reload(id);
        }
    }))
    .on_action(cx.listener(|s, _: &Inspector, _, _| {
        if let Some(id) = s.open_page_id() {
            s.pages.borrow_mut().inspect(id);
        }
    }))
    .on_action(
        cx.listener(|s, _: &StopPage, w, cx| s.command(crate::shell::Command::StopLoading, w, cx)),
    )
    .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.turn_to(Panel::Settings, cx)))
    .on_action(cx.listener(|this, _: &OpenHistory, _, cx| this.turn_to(Panel::History, cx)))
    .on_action(cx.listener(|this, _: &OpenBookmarks, _, cx| this.turn_to(Panel::Bookmarks, cx)))
    .on_action(cx.listener(|this, _: &OpenDownloads, _, cx| this.turn_to(Panel::Downloads, cx)))
    .on_action(
        cx.listener(|this, _: &About, _, cx| this.show_settings(super::SettingsGroup::About, cx)),
    )
    .on_action(cx.listener(|this, _: &KeepPage, _, cx| this.keep_page(cx)))
    .on_action(cx.listener(|this, _: &ShowPersonMenu, _, cx| this.ask_person(cx)))
    .on_action(cx.listener(|this, _: &NewProfile, window, cx| this.new_profile(window, cx)))
    .on_action(cx.listener(|this, _: &Profiles, _, cx| {
        this.show_settings(super::SettingsGroup::Account, cx)
    }))
    .on_action(cx.listener(|this, _: &FindWords, window, cx| this.find_words(window, cx)))
    .on_action(cx.listener(|this, _: &FindNext, _, cx| this.find_next(true, cx)))
    .on_action(cx.listener(|this, _: &FindPrevious, _, cx| this.find_next(false, cx)))
    .on_action(cx.listener(|this, _: &CatchTask, _, cx| this.catch_task(cx)))
    .on_action(cx.listener(|this, _: &ClipNote, w, cx| this.clip_note(false, w, cx)))
    .on_action(cx.listener(|this, _: &ClipPicture, w, cx| this.clip_note(true, w, cx)))
    .on_action(cx.listener(|this, _: &ReadPage, _, cx| this.read_page(cx)))
    .on_action(cx.listener(|this, _: &PageSource, _, cx| this.read_source(cx)))
    .on_action(cx.listener(|this, _: &SideBySide, window, cx| this.side_by_side(window, cx)))
    .on_action(cx.listener(|this, _: &CopyLink, _, cx| this.copy_link(cx)))
    .on_action(cx.listener(|this, _: &SavePage, _, cx| {
        this.ask_page(PageAsk::Save, cx);
    }))
    .on_action(cx.listener(|this, _: &PrintPage, _, cx| {
        this.ask_page(PageAsk::Print, cx);
    }))
}

impl Shell {
    /// Opens the field for the agent.
    pub(in crate::shell) fn ask_in_field(&mut self, w: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.store.link.private {
            return;
        }
        self.show_panel(None, cx);
        self.new_field(w, cx);
        self.field.agent = Some(true);
        self.suggest(cx);
        cx.notify();
    }

    /// Brings a tool with the keyboard in it, or leaves it when it has it.
    fn turn_tool(&mut self, panel: Panel, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.places.open == Some(panel) {
            self.previous_panel(cx);
        } else if self.card_shows(panel) && self.card_writes(window, cx) {
            self.leave_tool(window, cx);
        } else {
            self.bring(panel, cx);
        }
    }

    /// Goes to a place, or back from it when it is there already.
    pub(super) fn turn_to(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if self.places.open == Some(panel) {
            self.previous_panel(cx);
        } else {
            self.show_panel(Some(panel), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::accelerator::{Accelerator, Platform};

    #[test]
    fn a_page_hands_over_the_keys_of_every_listed_command() {
        let ids: Vec<_> = KNOWN.iter().map(|k| k.id).collect();
        assert_eq!(ids, zephium_host::keymap::IN_USE);
    }

    fn stroke(keys: &str) -> gpui::Keystroke {
        gpui::Keystroke::parse(Box::leak(keys.to_owned().into_boxed_str())).expect("a keystroke")
    }

    #[test]
    fn every_listed_command_has_keys_the_window_understands() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|_, _, cx| {
                for k in KNOWN {
                    let spec = commands::get(k.id).expect(k.id);
                    if let Some(keys) = spec.default_accelerator() {
                        let written = written(keys).expect(keys);
                        let canonical = Accelerator::parse(keys, Platform::CURRENT)
                            .map(|a| a.format(Platform::CURRENT));
                        // What is pressed is stored as the same keys.
                        assert_eq!(pressed(&stroke(&written), cx), canonical, "{}", k.id);
                    }
                }
            })
        })
    }
}
