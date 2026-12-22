//! The menu behind the person's picture: who they are here, their profiles,
//! a private window and the settings.

use gpui::Context;
use zephium_ui::parts::{Avatar, Menu, MenuItem};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::{act, settings::Group, Panel};
use crate::shell::{actions::PrivateWindow, Shell};

impl Shell {
    /// What comes out of the person's picture.
    pub(in crate::shell) fn person_menu(&self, cx: &Context<Self>) -> Menu {
        let (name, face) = self.whose();
        let head = Avatar::new(name.clone()).face(face);
        // Wide enough for its longest line with three keys beside it.
        let menu = Menu::new("person", size::menu_wide() + space::s16() * 2.);
        let private = self
            .menu_command(
                "person-private",
                "New private window",
                Sign::Private,
                "window.newPrivate",
            )
            .on_press(|window, cx| window.dispatch_action(Box::new(PrivateWindow), cx));
        // What would be kept is not offered where nothing is.
        if self.store.link.private {
            return menu
                .head(head, name, "Forgotten when it closes")
                .group(vec![private]);
        }
        // A profile with a name of its own says whose it is.
        let person = crate::shell::side::person_name();
        let about = if *name == *person {
            String::new()
        } else {
            person
        };
        let mut settings = vec![
            MenuItem::new("person-account", "Account")
                .sign(Sign::Person)
                .on_press(act(cx, |s, _, cx| s.show_settings(Group::Account, cx))),
            self.menu_command(
                "person-settings",
                "Settings",
                Sign::Settings,
                "browser.settings",
            )
            .on_press(act(cx, |s, _, cx| s.show_panel(Some(Panel::Settings), cx))),
        ];
        // Only a version that waits is worth a line here.
        if let (_, Some(name @ "Quit and update")) = self.update_words() {
            settings.push(
                MenuItem::new("person-update", name)
                    .sign(Sign::Download)
                    .on_press(act(cx, |s, _, cx| s.update_pressed(cx))),
            );
        }
        menu.head(head, name, about)
            .group(self.profile_lines(cx))
            .group(vec![private])
            .group(settings)
    }
}
