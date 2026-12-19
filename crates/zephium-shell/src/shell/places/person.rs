//! The menu behind the person's name: their spaces, the places of the
//! browser, a private window, and what is about Zephium itself.

use gpui::Context;
use zephium_host::contract::Ask;
use zephium_host::profiles::ProfileAsk;
use zephium_ui::parts::{Menu, MenuItem};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::{act, settings::Group, Panel};
use crate::shell::{
    actions::{OpenProfile, PrivateWindow},
    Shell,
};

impl Shell {
    /// What comes out of the person's row.
    pub(in crate::shell) fn person_menu(&self, cx: &Context<Self>) -> Menu {
        let state = &self.store.state;
        let private = self.store.link.private;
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
        let mut first = Vec::new();
        if !private {
            first.push(
                MenuItem::new("person-space", "Space")
                    .sign(Sign::Canvas)
                    .opens(spaces),
            );
        }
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
        if let (_, Some(action)) = self.update_words() {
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
        .on_press(|window, cx| window.dispatch_action(Box::new(PrivateWindow), cx))];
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

    /// Profiles are whole other people to the sites, each in windows of its
    /// own.
    fn profiles_menu(&self, cx: &Context<Self>) -> Option<Menu> {
        if self.store.link.private {
            return None;
        }
        let profiles = &self.everyday.view.as_ref()?.profiles.value;
        let mine = self.store.scope().0.profile;
        let rows = profiles.profiles.iter().enumerate().map(|(n, p)| {
            let id = p.id;
            let item = MenuItem::new(("person-profile", n), p.name.clone());
            if id == mine {
                return item.ticked();
            }
            item.on_press(move |window, cx| window.dispatch_action(Box::new(OpenProfile(id)), cx))
        });
        let count = profiles.profiles.len();
        let menu = Menu::new("person-profiles", size::kept() * 1.8)
            .group(rows.collect())
            .group(vec![
                MenuItem::new("person-new-profile", "New profile")
                    .sign(Sign::Add)
                    .on_press(act(cx, move |this, _, cx| {
                        this.show_panel(None, cx);
                        this.create_profile(count + 1, cx);
                    })),
                MenuItem::new("person-name-profile", "Rename this profile")
                    .sign(Sign::Rename)
                    .on_press(act(cx, |this, window, cx| this.rename_profile(window, cx))),
            ]);
        Some(menu)
    }

    /// Makes a profile and opens its window, where it can be named.
    fn create_profile(&mut self, number: usize, cx: &mut Context<Self>) {
        let name = format!("Profile {number}");
        self.browse_then(
            Ask::Profiles(ProfileAsk::Create(name)),
            |this, done, cx| {
                if let Err(words) = done {
                    return this.notice(words, cx);
                }
                let profiles = this.everyday.view.as_ref().map(|v| v.profiles.clone());
                let new = profiles.and_then(|p| p.value.profiles.last().map(|p| p.id));
                if let Some(id) = new {
                    cx.defer(move |cx| cx.dispatch_action(&OpenProfile(id)));
                }
            },
            cx,
        );
    }
}
