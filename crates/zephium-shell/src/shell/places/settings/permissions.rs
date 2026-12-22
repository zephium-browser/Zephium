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

    pub(super) fn privacy_parts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Part> {
        let mut shield = self.blocking_rows(window, cx);
        shield.push(self.protection_lists(cx));
        if P::Protection.spec().available {
            shield.push((
                "smartscreen risky dangerous pages downloads warning".into(),
                self.switch(
                    P::Protection,
                    "Warn about dangerous pages",
                    self.is_on(P::Protection, true),
                    "Windows checks pages and downloads before they open.",
                    cx,
                ),
            ));
        }
        let mut sites: Vec<_> = self.given_row(cx).into_iter().collect();
        sites.extend(self.permission_rows(window, cx));
        let history = SettingRow::new("history-kept", "Pages you were on")
            .about("Kept on this computer only, so you can find them again.")
            .control(
                div()
                    .flex()
                    .gap(space::s8())
                    .child(
                        Button::new("see-history", "Look through")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, |this, _, cx| {
                                this.show_panel(Some(Panel::History), cx)
                            })),
                    )
                    .child(self.clear_menu(cx)),
            );
        let mut kept = vec![(
            "pages you were on clear history delete".into(),
            history.into_any_element(),
        )];
        kept.extend(self.site_data_rows(window, cx));
        vec![
            Part::new("Protection", shield),
            Part::new("What sites may do", sites),
            Part::new("What is kept here", kept),
            Part::new("Connection", self.proxy_rows(window, cx)),
        ]
    }

    /// The way pages take to the web. A proxy is used once it has an
    /// address, so choosing one asks for that first.
    fn proxy_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        const KINDS: [(&str, &str); 3] = [
            ("system", "As the system does"),
            ("http", "HTTP proxy"),
            ("socks5", "SOCKS5 proxy"),
        ];
        let used = self.word(P::Proxy, "system");
        let address = self.word(P::ProxyAddress, "");
        let kind = self.everyday.settings.proxying;
        let chosen = KINDS
            .iter()
            .position(|k| k.0 == kind.unwrap_or(&used))
            .unwrap_or(0);
        let items = KINDS.iter().enumerate().map(|(n, (id, name))| {
            let item =
                MenuItem::new(("proxy-kind", n), *name).on_press(act(cx, move |this, _, cx| {
                    let waits = n > 0 && this.word(P::ProxyAddress, "").is_empty();
                    this.everyday.settings.proxying = waits.then_some(*id);
                    if !waits {
                        this.set(P::Proxy, V::Text((*id).into()), cx);
                    }
                    cx.notify();
                }));
            if n == chosen {
                item.ticked()
            } else {
                item
            }
        });
        let menu = Menu::new("proxy-menu", size::kept() * 1.7).group(items.collect());
        let name = KINDS[chosen].1;
        let about = match (chosen, kind) {
            (0, _) => "Pages use the network of this computer.".to_owned(),
            (_, Some(_)) => "Used as soon as its address is written below.".to_owned(),
            _ => format!("Every page goes through {address}."),
        };
        let mut rows = vec![(
            "connection proxy network vpn".into(),
            SettingRow::new("proxy", "Pages connect")
                .about(about)
                .control(
                    Opens::new(
                        "proxy-open",
                        move |open, press| {
                            MenuButton::new("proxy-value", name)
                                .open(open)
                                .on_press(move |w, cx| press(w, cx))
                        },
                        Body::Menu(menu),
                    )
                    .anchor(gpui::Anchor::TopRight),
                )
                .into_any_element(),
        )];
        if chosen == 0 {
            return rows;
        }
        let input = self.typed(
            "proxy",
            "127.0.0.1:8080",
            address,
            |this, words, cx| {
                if words.is_empty() && this.word(P::Proxy, "system") != "system" {
                    this.notice("Let pages connect as the system does first.", cx);
                    return false;
                }
                if P::ProxyAddress.decode(&words).is_none() {
                    this.notice("Write a host and a port, like 127.0.0.1:8080.", cx);
                    return false;
                }
                if this.word(P::ProxyAddress, "") != words {
                    this.set(P::ProxyAddress, V::Text(words.clone()), cx);
                }
                if !words.is_empty()
                    && let Some(kind) = this.everyday.settings.proxying.take()
                {
                    this.set(P::Proxy, V::Text(kind.into()), cx);
                }
                false
            },
            window,
            cx,
        );
        rows.push((
            "proxy address host port".into(),
            SettingRow::new("proxy-address", "Its address")
                .about("The host and the port.")
                .control(TextField::new(&input, "Proxy address", size::kept() * 1.7))
                .into_any_element(),
        ));
        rows
    }
}
