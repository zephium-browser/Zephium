use super::*;

impl Shell {
    pub(super) fn privacy_parts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Part> {
        let mut shield = self.blocking_rows(cx);
        shield.extend(self.protection_lists(cx));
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
        shield.push((
            "each site by site permissions rules exceptions".into(),
            SettingRow::new("each-site", "Settings for one site")
                .about("Camera, location, ads, cookies and the agent, for each site.")
                .control(
                    Button::new("see-sites", "Sites…").on_press(act(cx, |this, window, cx| {
                        this.turn_group(Group::Sites, window, cx)
                    })),
                )
                .into_any_element(),
        ));
        let history = SettingRow::new("history-kept", "History")
            .about("The pages you were on. Kept on this computer only.")
            .control(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .child(
                        Button::new("see-history", "Open")
                            .kind(ButtonKind::Bare)
                            .on_press(act(cx, |this, _, cx| {
                                this.show_panel(Some(Panel::History), cx)
                            })),
                    )
                    .child(self.clear_menu(ButtonSize::Medium, cx)),
            );
        let mut kept = vec![(
            "history pages you were on clear delete".into(),
            history.into_any_element(),
        )];
        kept.extend(self.erase_rows(cx));
        vec![
            Part::new("Protection", shield),
            Part::new("Browsing data", kept),
            Part::new("Clipboard", self.clipboard_rows(cx)),
            Part::new("Network", self.proxy_rows(window, cx)),
        ]
    }

    /// The way pages take to the web. A proxy is used once it has an
    /// address, so choosing one asks for that first.
    fn proxy_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        const KINDS: [(&str, &str); 3] = [
            ("system", "Same as this computer"),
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
            (0, _) => "Pages go to the web the way your other apps do.".to_owned(),
            (_, Some(_)) => "It is used once you write its address below.".to_owned(),
            _ => format!("Every page goes through {address}."),
        };
        let mut rows = vec![(
            "connection proxy network vpn".into(),
            SettingRow::new("proxy", "Proxy")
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
                    this.notice("Turn the proxy off first.", cx);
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
            SettingRow::new("proxy-address", "Proxy address")
                .about("The host and the port, like 127.0.0.1:8080.")
                .control(TextField::new(&input, "Proxy address", size::kept() * 1.7))
                .into_any_element(),
        ));
        rows
    }
}
