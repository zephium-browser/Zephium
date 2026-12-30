use super::*;

impl Shell {
    pub(super) fn privacy_parts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Part> {
        let mut shield = self.blocking_rows(cx);
        shield.extend(self.protection_lists(cx));
        shield.push((
            "each site by site permissions rules exceptions".into(),
            SettingRow::new("each-site", "Site settings")
                .about("Camera, location, ads, cookies and the agent, for each site.")
                .control(
                    Button::new("see-sites", "Sites…").on_press(act(cx, |this, window, cx| {
                        this.turn_group(Group::Sites, window, cx)
                    })),
                )
                .into_any_element(),
        ));
        let history = SettingRow::new("history-kept", "History")
            .about("Stays on this computer.")
            .control(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .child(
                        Button::new("see-history", "Open")
                            .kind(ButtonKind::Bare)
                            .on_press(act(cx, |this, _, cx| this.bring(Panel::History, cx))),
                    )
                    .child(self.clear_menu(ButtonSize::Medium, cx)),
            );
        let mut kept = vec![(
            "history pages you were on clear delete".into(),
            history.into_any_element(),
        )];
        kept.push((
            "history words search find pages text index".into(),
            self.switch(
                P::PageWords,
                "Find pages by their words",
                self.is_on(P::PageWords, true),
                "History remembers what pages said, so a word is enough.",
                cx,
            ),
        ));
        kept.push((
            "record time spent on sites tracking".into(),
            self.switch(
                P::Track,
                "Record time on sites",
                self.is_on(P::Track, false),
                "See where the day went, in Time.",
                cx,
            ),
        ));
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
            ("system", "System settings"),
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
            (0, _) => None,
            (_, Some(_)) => Some("Enter the address below.".to_owned()),
            _ => Some(format!("Every page goes through {address}.")),
        };
        let row = SettingRow::new("proxy", "Proxy");
        let row = match about {
            Some(about) => row.about(about),
            None => row,
        };
        let mut rows = vec![(
            "connection proxy network vpn".into(),
            row.control(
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
                    this.notice("Enter a host and a port, like 127.0.0.1:8080.", cx);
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
                .about("Like 127.0.0.1:8080.")
                .control(TextField::new(&input, "Proxy address", size::kept() * 1.7))
                .into_any_element(),
        ));
        rows
    }
}
