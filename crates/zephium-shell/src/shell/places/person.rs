//! The menu behind the person's name: their spaces, the places of the
//! browser, a private window, and what is about Zephium itself.

use gpui::{AnyElement, AppContext as _, Bounds, Context, Entity, Pixels, Window};
use zephium_host::contract::BrowserAsk;
use zephium_host::profiles::ProfileAsk;
use zephium_ui::parts::{menu_at, Flyout, Menu, MenuItem};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::{act, settings::Group, Panel};
use crate::shell::Shell;

#[derive(Default)]
pub(in crate::shell) struct Menus {
    person: Option<(Entity<Flyout>, Bounds<Pixels>)>,
}

impl Shell {
    pub fn person_menu(&mut self, at: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let flyout = match &self.everyday.menus.person {
            Some((flyout, _)) => flyout.clone(),
            None => {
                let flyout = cx.new(|cx| Flyout::new(cx));
                cx.observe(&flyout, |_, _, cx| cx.notify()).detach();
                flyout
            }
        };
        // It stands on the name it belongs to.
        let tall = self.person_items(cx).tall();
        let top = (at.origin.y - tall - space::s4()).max(space::s8());
        let from = gpui::point(at.origin.x, top);
        flyout.update(cx, |flyout, cx| flyout.open_at(from, window, cx));
        self.everyday.menus.person = Some((
            flyout,
            Bounds::new(from, gpui::size(size::sidebar() * 2., tall)),
        ));
        cx.notify();
    }

    /// The menu while it is open, and the room it and what it opens may take.
    pub(in crate::shell) fn render_person(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let (flyout, room) = self.everyday.menus.person.clone()?;
        let menu = self.person_items(cx);
        Some((menu_at(&flyout, menu, window, cx)?, room))
    }

    fn person_items(&self, cx: &Context<Self>) -> Menu {
        let state = &self.store.state;
        let private = self.store.link.browser.private;
        let item = |id: &'static str, name: &'static str, sign: Sign, command: &str| {
            let item = MenuItem::new(id, name).sign(sign);
            match self.keys_of(command) {
                Some(keys) => item.keys(keys),
                None => item,
            }
        };
        let place = |panel: Panel| act(cx, move |this, _, cx| this.show_panel(Some(panel), cx));

        let current = state.places.space;
        let here = state.places.spaces.iter().find(|s| s.id == current);
        let here = here.map(|s| s.name.clone()).unwrap_or_default();
        let spaces = state.places.spaces.iter().enumerate().map(|(n, space)| {
            let id = space.id;
            let item = MenuItem::new(("person-space", n), space.name.clone()).on_press(act(
                cx,
                move |this, window, cx| {
                    if id != this.store.state.places.space {
                        this.show_panel(None, cx);
                        this.select_space(id, window, cx);
                    }
                },
            ));
            if id == current {
                item.ticked()
            } else {
                item
            }
        });
        let spaces = Menu::new("person-spaces", size::kept() * 1.8)
            .group(spaces.collect())
            .group(vec![
                MenuItem::new("person-new-space", "New space")
                    .sign(Sign::Add)
                    .on_press(act(cx, |this, window, cx| {
                        this.show_panel(None, cx);
                        this.create_space(window, cx)
                    })),
                MenuItem::new("person-name-space", "Rename this space")
                    .sign(Sign::Rename)
                    .on_press(act(cx, |this, window, cx| this.rename_space(window, cx))),
            ]);
        let mut first = vec![MenuItem::new("person-space", "Space")
            .sign(Sign::Canvas)
            .opens(spaces)];
        if let Some(profiles) = self.profiles_menu(cx) {
            first.push(
                MenuItem::new("person-profile", "Profile")
                    .sign(Sign::Person)
                    .opens(profiles),
            );
        }

        let name = if private {
            "Private window".to_owned()
        } else {
            crate::shell::side::person_name()
        };
        let about = if private {
            "Forgotten when it closes".to_owned()
        } else {
            here
        };
        let mut about_zephium = vec![item(
            "person-settings",
            "Settings",
            Sign::Settings,
            "browser.settings",
        )
        .on_press(place(Panel::Settings))];
        // Only what can be done about updates is worth a line here.
        if let (_, Some(action)) = self.update_words(cx) {
            let name = match action {
                "Check again" => "Check for updates",
                "Try again" => "Check for updates again",
                other => other,
            };
            about_zephium.push(
                MenuItem::new("person-update", name)
                    .sign(Sign::Download)
                    .on_press(act(cx, |this, _, cx| {
                        this.update_pressed(cx);
                        this.show_settings(Group::About, cx);
                    })),
            );
        }
        about_zephium.push(
            MenuItem::new("person-about", "About Zephium")
                .sign(Sign::Info)
                .on_press(act(cx, |this, _, cx| this.show_about(cx))),
        );
        let mut windows = vec![item(
            "person-private",
            "New private window",
            Sign::Private,
            "window.newPrivate",
        )
        .on_press(act(cx, |this, _, cx| this.private_window(cx)))];
        if !private {
            windows.push(
                MenuItem::new("person-bring", "Bring from another browser")
                    .sign(Sign::Inbox)
                    .on_press(act(cx, |this, _, cx| this.show_bringing(cx))),
            );
        }
        // Wide enough for its longest line with three keys beside it.
        Menu::new("person", size::sidebar() + space::s16() * 2.)
            .head(name, about)
            .group(first)
            .group(vec![
                item("person-history", "History", Sign::Clock, "tool.history")
                    .on_press(place(Panel::History)),
                item(
                    "person-bookmarks",
                    "Bookmarks",
                    Sign::Bookmark,
                    "tool.bookmarks",
                )
                .on_press(place(Panel::Bookmarks)),
                item(
                    "person-downloads",
                    "Downloads",
                    Sign::Download,
                    "tool.downloads",
                )
                .on_press(place(Panel::Downloads)),
            ])
            .group(windows)
            .group(about_zephium)
    }

    /// Profiles are whole other people to the sites: shown once there are two.
    fn profiles_menu(&self, cx: &Context<Self>) -> Option<Menu> {
        let profiles = &self.everyday.view.as_ref()?.profiles.value;
        if profiles.profiles.len() < 2 {
            return None;
        }
        let rows = profiles.profiles.iter().enumerate().map(|(n, p)| {
            let (id, name) = (p.id, p.name.clone());
            let item = MenuItem::new(("person-profile", n), p.name.clone()).on_press(act(
                cx,
                move |this, _, cx| {
                    let name = name.clone();
                    this.browse_then(
                        BrowserAsk::Profiles(ProfileAsk::Select(id)),
                        move |this, done, cx| match done {
                            Ok(()) => this.say(
                                Sign::Person,
                                format!("Zephium opens as “{name}” next time"),
                                None,
                                cx,
                            ),
                            Err(words) => this.notice(words, cx),
                        },
                        cx,
                    );
                },
            ));
            if id == profiles.selected {
                item.ticked()
            } else {
                item
            }
        });
        Some(Menu::new("person-profiles", size::kept() * 1.8).group(rows.collect()))
    }

    /// A window of its own that remembers nothing: another copy of Zephium on
    /// a profile that is deleted when it closes, so nothing of it can reach
    /// this one.
    pub(super) fn private_window(&mut self, cx: &mut Context<Self>) {
        let opened = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .arg(crate::PRIVATE)
                .stdin(std::process::Stdio::null())
                .spawn()
        });
        match opened {
            Ok(mut window) => {
                // Waits for it to end, so the system keeps no trace of it.
                std::thread::spawn(move || drop(window.wait()));
            }
            Err(_) => self.notice("Couldn’t open a private window. Try again.", cx),
        }
    }
}
