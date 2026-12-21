//! Account and window commands.

use gpui::Context;
use zephium_ui::parts::{Avatar, Menu, MenuItem};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{size, space};

use super::{act, settings::Group};
use crate::shell::{actions::PrivateWindow, Shell};

impl Shell {
    /// What comes out of the person's row.
    pub(in crate::shell) fn person_menu(&self, cx: &Context<Self>) -> Menu {
        let item = |id, name, sign, command: &str| self.menu_command(id, name, sign, command);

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
        if self.store.link.private {
            return menu
                .head(head, name, "Forgotten when it closes")
                .group(vec![private]);
        }
        let mut first = Vec::new();
        match self.profiles_menu(cx) {
            Some(profiles) => first.push(
                MenuItem::new("person-profile", "Profile")
                    .sign(Sign::Person)
                    .opens(profiles),
            ),
            None => first.push(self.new_profile_line(cx)),
        }
        first.push(private);
        menu.head(head, name, "Profile")
            .group(first)
            .group(vec![MenuItem::new("person-account", "Account and usage")
                .sign(Sign::Person)
                .on_press(act(cx, |s, _, cx| {
                    s.show_settings(Group::Account, cx)
                }))])
    }
}
