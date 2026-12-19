//! The menu behind the person's name: their spaces, the places of the
//! browser, a private window, and what is about Zephium itself.

use gpui::Context;
use zephium_ui::parts::{Avatar, Menu, MenuItem};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::{act, settings::Group, Panel};
use crate::shell::{actions::PrivateWindow, Shell};

impl Shell {
    /// What comes out of the person's row.
    pub(in crate::shell) fn person_menu(&self, cx: &Context<Self>) -> Menu {
        let state = &self.store.state;
        let item = |id: &'static str, name: &'static str, sign: Sign, command: &str| {
            let item = MenuItem::new(id, name).sign(sign);
            match self.keys_of(command) {
                Some(keys) => item.keys(keys),
                None => item,
            }
        };
        let place = |panel: Panel| act(cx, move |this, _, cx| this.show_panel(Some(panel), cx));

        let (name, face) = self.whose();
        let head = Avatar::new(name.clone()).face(face);
        // Wide enough for its longest line with three keys beside it.
        let menu = Menu::new("person", size::sidebar() + space::s16() * 2.);
        let private = item(
            "person-private",
            "New private window",
            Sign::Private,
            "window.newPrivate",
        )
        .on_press(|window, cx| window.dispatch_action(Box::new(PrivateWindow), cx));
        let downloads = item(
            "person-downloads",
            "Downloads",
            Sign::Download,
            "tool.downloads",
        )
        .on_press(place(Panel::Downloads));
        // What would be kept is not offered where nothing is.
        if self.store.link.private {
            return menu
                .head(head, name, "Forgotten when it closes")
                .group(vec![downloads, private]);
        }

        let current = state.places.space;
        let here = state.places.spaces.iter().find(|s| s.id == current);
        let here = here.map(|s| s.name.clone()).unwrap_or_default();
        let about = if *here == *name {
            crate::shell::side::person_name()
        } else {
            here
        };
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
        match self.profiles_menu(cx) {
            Some(profiles) => first.push(
                MenuItem::new("person-profile", "Profile")
                    .sign(Sign::Person)
                    .opens(profiles),
            ),
            None => first.push(self.new_profile_line(cx)),
        }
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
        let bring = MenuItem::new("person-bring", "Bring from another browser")
            .sign(Sign::Inbox)
            .on_press(act(cx, |this, _, cx| this.show_bringing(cx)));
        menu.head(head, name, about)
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
                downloads,
            ])
            .group(vec![private, bring])
            .group(about_zephium)
    }
}
