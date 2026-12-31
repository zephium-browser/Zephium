//! What the browser does by itself, page by page.

use super::*;

impl Shell {
    pub(super) fn general_parts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Part> {
        vec![
            Part::new("", self.start_rows(window, cx)),
            Part::new("Toolbar and launcher", self.use_rows(cx)),
            Part::new("Pages", self.page_rows(window, cx)),
            Part::new("Downloads", self.saving_rows(cx)),
            Part::new("Launcher", self.launcher_rows(cx)),
            Part::new("Memory and battery", self.rest_rows(window, cx)),
            Part::new("Language", self.language_rows(cx)),
            Part::new("Import and export", self.data_rows(cx)),
        ]
    }

    fn start_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        let mut rows = Vec::new();
        let system = &self.everyday.settings.system;
        let default = system.default;
        let mine = default.is_some_and(|d| d.is_default);
        let can = default.is_some_and(|d| d.can_request);
        let row = SettingRow::new("default-browser", "Default browser").about(if mine {
            "Links from other apps open here."
        } else if can {
            "Links from other apps open in another browser."
        } else {
            "Install Zephium first."
        });
        let row = if mine {
            row.control(Badge::new("Yes", Tone::Good).dot())
        } else if can {
            let asking = system.asking.then_some(Turning::Going);
            row.control(
                Button::new("make-default", "Make default")
                    .busy(asking)
                    .on_press(act(cx, |this, _, cx| this.make_default(cx))),
            )
        } else {
            row
        };
        rows.push(("default browser links open".into(), row.into_any_element()));

        let login = system.login;
        if login.supported {
            let shell = cx.weak_entity();
            let mut row = SettingRow::new("at-login", "Open when you log in");
            row = if login.needs_approval {
                row.about("First allow Zephium in your login items.")
                    .control(
                        Button::new("login-allow", "Open system settings").on_press(|_, _| {
                            zephium_host::login_item::login_item_open_settings(|| true);
                        }),
                    )
            } else {
                row.control(
                    Switch::new("login-switch", "Open when you log in", login.enabled).on_change(
                        move |on, _, cx| {
                            let _ = shell.update(cx, |this, cx| this.open_at_login(on, cx));
                        },
                    ),
                )
            };
            rows.push((
                "open when you log in startup start".into(),
                row.into_any_element(),
            ));
        }

        rows.extend(self.startup_rows(window, cx));
        rows
    }

    /// What stands in the toolbar, in Home and in the launcher. What is put
    /// away keeps everything that is in it.
    fn use_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        [
            (
                P::Tasks,
                "Tasks",
                "Turning it off deletes nothing. Reminders still ring.",
            ),
            (P::Notes, "Notes", "Notes on a canvas stay where they are."),
            (
                P::Time,
                "Time",
                "The calendar, focus and where the day went.",
            ),
        ]
        .into_iter()
        .map(|(what, name, about)| {
            let row = self.switch(what, name, self.is_on(what, true), about, cx);
            let words = format!("{name} use show hide turn off put away parts toolbar launcher");
            (words, row)
        })
        .collect()
    }

    fn page_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        let mut rows = Vec::new();
        let zoom = match self.value(P::Zoom) {
            Some(V::Number(n)) => n,
            _ => 100,
        };
        let mut zooms = ZOOMS.to_vec();
        if !zooms.contains(&zoom) {
            zooms.push(zoom);
            zooms.sort_unstable();
        }
        let chosen = zooms.iter().position(|z| *z == zoom).unwrap_or(0);
        rows.push((
            "page size zoom larger smaller".into(),
            self.choice(
                P::Zoom,
                "Page size",
                "Zoom for sites you haven’t changed.".into(),
                zooms
                    .iter()
                    .map(|z| (format!("{z}%").into(), V::Number(*z)))
                    .collect(),
                chosen,
                cx,
            ),
        ));

        rows.extend(self.level_row(cx));
        rows.push((
            "tabs switch to open existing duplicate pages reuse".into(),
            self.switch(
                P::SwitchOpen,
                "Switch to an open page",
                self.is_on(P::SwitchOpen, false),
                "Go to the open page instead of opening it twice.",
                cx,
            ),
        ));
        let pip = self.is_on(P::Pip, false);
        rows.push((
            "keep videos in view picture in picture video small window".into(),
            self.switch(
                P::Pip,
                "Picture in picture",
                pip,
                "Keep videos playing in a small window when you leave.",
                cx,
            ),
        ));

        rows.push(self.home_row(window, cx));
        rows
    }

    fn rest_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        let mut rows = Vec::new();
        let sleep = self.is_on(P::Sleep, true);
        let memory = self.word(P::Memory, "balanced");
        let after = match self.value(P::After) {
            Some(V::Number(n)) => n,
            _ => match memory.as_str() {
                "save-memory" => 5,
                "keep-ready" => 60,
                _ => 15,
            },
        };
        rows.push((
            "put inactive tabs pages to sleep memory battery".into(),
            self.switch(
                P::Sleep,
                "Let unused pages sleep",
                sleep,
                "Saves memory and battery. A sleeping page reloads when you return.",
                cx,
            ),
        ));
        if sleep {
            let times = [5, 15, 30, 60];
            rows.push((
                "sleep after minutes time performance".into(),
                self.choice(
                    P::After,
                    "Sleep after",
                    "Calls and playing videos stay awake.".into(),
                    times
                        .into_iter()
                        .map(|m| (format!("{m} minutes").into(), V::Number(m)))
                        .collect(),
                    times.iter().position(|v| *v == after).unwrap_or(1),
                    cx,
                ),
            ));
            rows.push((
                "sites pages never sleep awake exceptions".into(),
                self.awake(window, cx),
            ));
        }
        rows
    }

    /// The site somebody wrote, or a word about what a site looks like.
    pub(in crate::shell::places) fn written_site(
        &mut self,
        words: &str,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let site = crate::media::site(words)
            .or_else(|| crate::media::site(&format!("https://{words}")))
            .filter(|s| s.contains('.'));
        if site.is_none() {
            self.notice("Enter a site like example.com.", cx);
        }
        site
    }

    fn awake(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sites = self.word(P::Exceptions, "");
        let sites: Vec<String> = sites.lines().map(str::to_owned).collect();
        let input = self.typed(
            "exceptions",
            "example.com",
            String::new(),
            |this, words, cx| {
                if words.is_empty() {
                    return false;
                }
                let Some(site) = this.written_site(&words, cx) else {
                    return false;
                };
                let now = this.word(P::Exceptions, "");
                if !now.lines().any(|s| s == site) {
                    let all = now.lines().chain([site.as_str()]);
                    let all = all.collect::<Vec<_>>().join("\n");
                    this.set(P::Exceptions, V::Text(all), cx);
                }
                true
            },
            window,
            cx,
        );
        let chips = sites.iter().enumerate().map(|(n, site)| {
            let (gone, all) = (site.clone(), sites.clone());
            Chip::new(("awake", n), site.clone())
                .removable()
                .on_press(act(cx, move |this, _, cx| {
                    let left: Vec<_> = all.iter().filter(|s| **s != gone).cloned().collect();
                    this.set(P::Exceptions, V::Text(left.join("\n")), cx);
                }))
        });
        let row = SettingRow::new("awake", "Sites that never sleep")
            .about("For calls, music and other sites that run in the background.")
            .control(TextField::new(&input, "Add a site", size::kept() * 1.7));
        if sites.is_empty() {
            return row.into_any_element();
        }
        row.under(div().flex().flex_wrap().gap(space::s6()).children(chips))
            .into_any_element()
    }
}
