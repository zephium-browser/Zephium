use super::super::settings_owned::Row;
use super::*;
use zephium_core::permissions::{
    PageOrigin, RememberedPagePermission as Decision, SitePermissionKind as Kind,
};
use zephium_host::sites::SiteAsk;

impl Shell {
    pub(super) fn permission_rows(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        let input = self.typed(
            "permission-site",
            "example.com",
            String::new(),
            |_, _, _| false,
            w,
            cx,
        );
        let entry = input.clone();
        let controls = div()
            .flex()
            .flex_wrap()
            .gap(space::s8())
            .child(TextField::new(&input, "Site to manage", size::kept() * 1.7))
            .child(
                Button::new("inspect-site", "Show permissions").on_press(act(
                    cx,
                    move |this, _, cx| {
                        let raw = entry.read(cx).value();
                        let host = raw.trim().trim_end_matches('/');
                        let text = if host.contains("://") {
                            host.to_owned()
                        } else {
                            format!("https://{host}")
                        };
                        let Ok(origin) = PageOrigin::parse_exact(&text) else {
                            this.notice("Enter a site like example.com, without a page path.", cx);
                            return;
                        };
                        this.everyday.settings.inspected = Some(origin.clone());
                        this.browse(Ask::Site(SiteAsk::Inspect(origin)), cx);
                    },
                )),
            );
        let words="site permissions camera microphone location downloads popups clipboard notifications sensors midi local fonts";
        let row = SettingRow::new("site-permissions", "Permissions for a site")
            .about("Enter a site to see or change what it can do.")
            .under(controls);
        let mut rows = vec![(words.into(), row.into_any_element())];
        let Some(origin) = &self.everyday.settings.inspected else {
            return rows;
        };
        let Some(view) = self
            .everyday
            .view
            .as_ref()
            .map(|v| &v.sites.value)
            .filter(|v| v.origin.as_ref() == Some(origin))
        else {
            return rows;
        };
        for (i, (kind, name)) in [
            (Kind::Camera, "Camera"),
            (Kind::Microphone, "Microphone"),
            (Kind::Geolocation, "Location"),
            (Kind::Popups, "Pop-up windows"),
            (Kind::Downloads, "Downloads"),
            #[cfg(windows)]
            (Kind::Notifications, "Notifications"),
            #[cfg(windows)]
            (Kind::ClipboardRead, "Read the clipboard"),
            #[cfg(windows)]
            (Kind::Midi, "Music devices"),
            #[cfg(windows)]
            (Kind::Sensors, "Motion sensors"),
            #[cfg(windows)]
            (Kind::LocalFonts, "Local fonts"),
            #[cfg(windows)]
            (Kind::AutomaticDownloads, "Multiple downloads"),
        ]
        .into_iter()
        .enumerate()
        {
            let current = view
                .permissions
                .iter()
                .find(|p| p.kind == kind)
                .map(|p| p.decision);
            let mut selected = "Ask";
            let mut items = Vec::new();
            for (j, (word, decision)) in [
                (if kind == Kind::Popups { "Block" } else { "Ask" }, None),
                ("Allow", Some(Decision::Allow)),
                ("Block", Some(Decision::Deny)),
            ]
            .into_iter()
            .enumerate()
            {
                if kind == Kind::Popups && decision == Some(Decision::Deny) {
                    continue;
                }
                let site = origin.clone();
                let item = MenuItem::new(("permission-choice", i * 3 + j), word);
                if decision == current {
                    selected = word;
                    items.push(item.ticked());
                } else {
                    items.push(item.on_press(act(cx, move |this, _, cx| {
                        this.browse(
                            Ask::Site(SiteAsk::Permission {
                                origin: site.clone(),
                                kind,
                                decision,
                            }),
                            cx,
                        );
                    })));
                }
            }
            let menu = Menu::new(("permission-menu", i), size::kept()).group(items);
            let picker = Opens::new(
                ("edit-permission", i),
                move |open, press| {
                    MenuButton::new(("permission-value", i), selected)
                        .open(open)
                        .on_press(move |w, cx| press(w, cx))
                },
                Body::Menu(menu),
            )
            .anchor(gpui::Anchor::TopRight);
            rows.push((
                format!("permissions {name} {}", origin.as_str()),
                SettingRow::new(("site-permission", i), name)
                    .about(origin.as_str().to_owned())
                    .control(picker)
                    .into_any_element(),
            ));
        }
        rows
    }
}
