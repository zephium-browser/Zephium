use super::super::settings_owned::Row;
use super::*;
use zephium_core::{downloads::DownloadCall, permissions::PageOrigin};
use zephium_host::{
    credentials::{CredentialAsk, Passkeys},
    sites::SiteAsk,
};

impl Shell {
    fn export_browser(
        &mut self,
        kind: zephium_host::data_export::ExportKindView,
        cx: &mut Context<Self>,
    ) {
        use zephium_host::data_export::{target, ExportOutcomeView};
        let Some(source) = self.store.link.export_source() else {
            return;
        };
        let path = cx.prompt_for_new_path(std::path::Path::new(""), Some(target(kind).name));
        self.everyday.settings.transfer = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let outcome = source.save(kind, path).await;
            let _ = this.update(cx, |this, cx| match outcome {
                ExportOutcomeView::Saved => this.say(Sign::Tick, "File saved", None, cx),
                ExportOutcomeView::Cancelled => {}
                _ => this.notice("Couldn’t export the file. Try again.", cx),
            });
        }));
    }

    pub(super) fn startup_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        let startup = self.word(P::Startup, "continue");
        let pages = self.word(P::StartupPages, "");
        let choosing = self.everyday.settings.choosing;
        let chosen = match startup.as_str() {
            _ if choosing => 2,
            "pages" if !pages.is_empty() => 2,
            "new-tab" => 1,
            _ => 0,
        };
        let names = ["Where you left off", "The canvas", "Pages you choose"];
        let items = names.iter().enumerate().map(|(n, name)| {
            let item = MenuItem::new(("startup-choice", n), *name).on_press(act(
                cx,
                move |this, _, cx| {
                    let kept = !this.word(P::StartupPages, "").is_empty();
                    // It can only start with pages once there is one.
                    this.everyday.settings.choosing = n == 2 && !kept;
                    if n < 2 || kept {
                        let what = ["continue", "new-tab", "pages"][n];
                        this.set(P::Startup, V::Text(what.into()), cx);
                    }
                    cx.notify();
                },
            ));
            if n == chosen {
                item.ticked()
            } else {
                item
            }
        });
        let menu = Menu::new("startup-menu", size::kept() * 1.7).group(items.collect());
        let name = names[chosen];
        let mut rows = vec![(
            "on startup start session reopen tabs resume continue".into(),
            SettingRow::new("startup", self.tr("When you start Zephium"))
                .about(match chosen {
                    0 => "The page you had open comes back.",
                    1 => "Your workspace, with no page open.",
                    _ => "The same pages open every time.",
                })
                .control(
                    Opens::new(
                        "startup-open",
                        move |open, press| {
                            MenuButton::new("startup-value", name)
                                .open(open)
                                .on_press(move |window, cx| press(window, cx))
                        },
                        Body::Menu(menu),
                    )
                    .anchor(gpui::Anchor::TopRight),
                )
                .into_any_element(),
        )];
        if chosen != 2 {
            return rows;
        }
        let handle = window.window_handle();
        let input = self.typed(
            "startup-list",
            "Add an address",
            String::new(),
            move |this, words, cx| {
                if words.is_empty() {
                    return false;
                }
                let Some(url) = zephium_core::preferences::new_tab_page(&words) else {
                    this.notice("Enter a web address.", cx);
                    return false;
                };
                let now = this.word(P::StartupPages, "");
                if zephium_core::preferences::startup_pages(&now).contains(&url) {
                    this.notice("That page is already in the list.", cx);
                    return false;
                }
                let list = now
                    .lines()
                    .chain([url.as_str()])
                    .collect::<Vec<_>>()
                    .join("\n");
                if !P::StartupPages.spec().accepts(&list) {
                    this.notice("Up to ten pages.", cx);
                    return false;
                }
                this.save_startup(now, list, Some((handle, words)), cx);
                false
            },
            window,
            cx,
        );
        let mut list = div().flex().flex_col().gap(space::s4());
        for (i, page) in pages.lines().enumerate() {
            let gone = page.to_owned();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .step(text::small())
                            .text_color(cx.look().ink.secondary)
                            .child(gone.clone()),
                    )
                    .child(
                        Button::icon(("drop-start", i), Sign::Delete, "Remove startup page")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, _, cx| {
                                let now = this.word(P::StartupPages, "");
                                let left = now
                                    .lines()
                                    .filter(|s| *s != gone)
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                this.save_startup(now, left, None, cx);
                            })),
                    ),
            );
        }
        let row = SettingRow::new("startup-pages", "Pages to start with")
            .about("Up to ten.")
            .control(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .child(
                        Button::new("save-open", "Add open pages")
                            .kind(ButtonKind::Bare)
                            .on_press(act(cx, |this, _, cx| this.add_workspace_pages(cx))),
                    )
                    .child(TextField::new(
                        &input,
                        "Add a page to start with",
                        size::kept() * 1.7,
                    )),
            );
        rows.push((
            "start pages addresses startup use current open workspace".into(),
            if pages.is_empty() {
                row
            } else {
                row.under(list)
            }
            .into_any_element(),
        ));
        rows
    }

    pub(super) fn home_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Row {
        let home = self.typed(
            "home",
            "The canvas",
            self.word(P::Home, ""),
            |this, words, cx| {
                if !words.is_empty() && zephium_core::preferences::new_tab_page(&words).is_none() {
                    this.notice("Enter a web address or leave it empty.", cx);
                    return false;
                }
                if this.word(P::Home, "") != words {
                    this.set(P::Home, V::Text(words), cx);
                }
                false
            },
            window,
            cx,
        );
        let about = match self.keys_of("nav.home") {
            Some(keys) => format!("Opens with {keys}. Leave empty for the canvas."),
            None => "Leave empty for the canvas.".to_owned(),
        };
        (
            "home page address go home".into(),
            SettingRow::new("go-home", "Home page")
                .about(about)
                .control(TextField::new(&home, "Home page", size::kept() * 1.7))
                .into_any_element(),
        )
    }

    fn save_startup(
        &mut self,
        before: String,
        after: String,
        field: Option<(gpui::AnyWindowHandle, String)>,
        cx: &mut Context<Self>,
    ) {
        let place = &mut self.everyday.settings;
        let draft = if let Some((handle, words)) = field {
            let Some((input, _)) = place.typed.get("startup-list") else {
                return;
            };
            let editor = input.entity_id();
            if place.saving_startup == Some(editor) {
                return;
            }
            place.saving_startup = Some(editor);
            Some((editor, handle, words))
        } else {
            None
        };
        let profile = self.store.scope().0.profile;
        self.browse_then(
            Ask::Set(SettingChange::StartupPages { before, after }),
            move |this, done, cx| {
                if this.store.scope().0.profile != profile {
                    return;
                }
                if let Some((editor, handle, words)) = draft {
                    let place = &mut this.everyday.settings;
                    if place.saving_startup != Some(editor) {
                        return;
                    }
                    place.saving_startup = None;
                    let Some((input, _)) = place.typed.get("startup-list") else {
                        return;
                    };
                    if input.entity_id() != editor {
                        return;
                    }
                    if done.is_ok() && input.read(cx).value().trim() == words {
                        let _ = handle.update(cx, |_, w, cx| {
                            input.update(cx, |input, cx| input.set_value("", w, cx))
                        });
                    }
                }
                if done.is_ok()
                    && std::mem::take(&mut this.everyday.settings.choosing)
                    && !this.word(P::StartupPages, "").is_empty()
                {
                    this.set(P::Startup, V::Text("pages".into()), cx);
                }
                this.startup_settled(done, cx);
            },
            cx,
        );
    }

    fn add_workspace_pages(&mut self, cx: &mut Context<Self>) {
        use zephium_core::preferences::{new_tab_page, startup_pages, MAX_STARTUP_PAGES};
        let now = self.word(P::StartupPages, "");
        let mut pages = startup_pages(&now);
        let before = pages.len();
        let canvas = &self.store.state.canvas;
        for card in canvas.cards.iter() {
            if pages.len() == MAX_STARTUP_PAGES {
                break;
            }
            if !canvas.bindings.anonymous.contains(&card.id)
                && let Some(url) = canvas.addresses.get(&card.id).and_then(|s| new_tab_page(s))
                && !pages.contains(&url)
            {
                pages.push(url);
            }
        }
        if before == pages.len() {
            self.notice(
                if before == MAX_STARTUP_PAGES {
                    "Up to ten pages."
                } else {
                    "No new pages in this workspace."
                },
                cx,
            );
        } else {
            self.save_startup(now, pages.join("\n"), None, cx);
        }
    }

    /// Sites that were zoomed by hand, each with a press to forget it.
    pub(super) fn level_row(&self, cx: &Context<Self>) -> Option<Row> {
        let levels = &self.everyday.view.as_ref()?.levels.value;
        if levels.is_empty() {
            return None;
        }
        let mut words = "zoom site page size reset".to_owned();
        let chips = levels.iter().enumerate().map(|(i, level)| {
            words.push(' ');
            words.push_str(&level.site);
            let back = level.clone();
            Chip::new(
                ("site-level", i),
                format!("{} {}%", level.site, level.percent),
            )
            .removable()
            .on_press(act(cx, move |this, _, cx| {
                this.browse(Ask::ResetSiteZoom(back.clone()), cx)
            }))
        });
        let chips: Vec<_> = chips.collect();
        Some((
            words,
            SettingRow::new("site-levels", "Zoomed sites")
                .under(div().flex().flex_wrap().gap(space::s6()).children(chips))
                .into_any_element(),
        ))
    }

    pub(super) fn data_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        use zephium_host::data_export::ExportKindView;
        let export = div()
            .flex()
            .gap(space::s8())
            .child(
                Button::new("export-bookmarks", "Bookmarks…").on_press(act(cx, |this, _, cx| {
                    this.export_browser(ExportKindView::Bookmarks, cx)
                })),
            )
            .child(
                Button::new("export-visits", "History…").on_press(act(cx, |this, _, cx| {
                    this.export_browser(ExportKindView::History, cx)
                })),
            );
        vec![
            (
                "import bring bookmarks history from another browser data zephium 1.0 profiles"
                    .into(),
                SettingRow::new(
                    "import-browser",
                    "Import from Zephium 1.0 or another browser",
                )
                .about("You choose what to import.")
                .control(
                    Button::new("bring-settings", "Import…")
                        .on_press(act(cx, |this, _, cx| this.show_bringing(cx))),
                )
                .into_any_element(),
            ),
            (
                "export bookmarks history html csv backup".into(),
                SettingRow::new("export-data", "Export")
                    .about("Saves a file other browsers can open. Anyone with it can read it.")
                    .control(export)
                    .into_any_element(),
            ),
        ]
    }

    /// Whether passkeys work here is looked up, never asked for: the
    /// system's own question comes from a press.
    pub(super) fn read_passkeys(&self) {
        if self.store.state.credentials.passkeys == Passkeys::Unchecked {
            let _ = self
                .pages
                .borrow()
                .credential(&self.store.link, CredentialAsk::Check);
        }
    }

    pub(super) fn passkeys(&self, cx: &Context<Self>) -> Row {
        let state = self.store.state.credentials.passkeys;
        let (words, action) = match state {
            Passkeys::Unchecked => ("Checking whether passkeys are available…", None),
            Passkeys::Authorized => ("You can sign in to sites with them.", None),
            Passkeys::Denied => (
                "Allow passkeys for Zephium in System Settings.",
                Some("Check again"),
            ),
            Passkeys::CanAsk => (
                "Your computer needs approval to use passkeys.",
                Some("Request approval…"),
            ),
            Passkeys::Pending => ("Waiting for your approval.", None),
            Passkeys::SystemManaged => (
                "Windows handles passkeys with Windows Hello or a security key.",
                None,
            ),
            Passkeys::MissingEntitlement | Passkeys::Unavailable => (
                "This copy of Zephium can’t use passkeys.",
                Some("Check again"),
            ),
        };
        let mut row = SettingRow::new("passkeys", "Passkeys").about(words);
        if let Some(action) = action {
            row = row.control(Button::new("ask-passkeys", action).on_press(act(
                cx,
                move |this, _, cx| {
                    let ask = if state == Passkeys::CanAsk {
                        CredentialAsk::AuthorizePasskeys
                    } else {
                        CredentialAsk::Check
                    };
                    let result = this.pages.borrow().credential(&this.store.link, ask);
                    if let Err(message) = result {
                        this.notice(message, cx);
                    }
                },
            )));
        }
        ("passkeys approval sign in".into(), row.into_any_element())
    }

    fn clear_done(&mut self, result: Result<(), &'static str>, cx: &mut Context<Self>) {
        if let Err(message) = result {
            self.notice(message, cx);
        } else if self
            .everyday
            .view
            .as_ref()
            .is_some_and(|v| v.sites.value.partially_cleared)
        {
            self.notice("Some data couldn’t be removed.", cx);
        } else {
            self.say(Sign::Delete, "Data cleared", None, cx);
        }
    }

    pub(super) fn remove_site(&mut self, words: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = zephium_core::time::normalize_site(words.trim()) else {
            self.notice("Enter a site like example.com.", cx);
            return;
        };
        let Ok(origin) = PageOrigin::parse_exact(&format!("https://{site}")) else {
            self.notice("Enter a site like example.com.", cx);
            return;
        };
        self.confirm_setting(
            w,
            format!("Remove all cookies and data for {site}? You may need to sign in again."),
            move |this, cx| {
                this.browse_then(
                    Ask::Site(SiteAsk::Inspect(origin.clone())),
                    move |this, result, cx| {
                        if let Err(msg) = result {
                            this.notice(msg, cx);
                            return;
                        }
                        this.browse_then(
                            Ask::Site(SiteAsk::ClearData(origin)),
                            move |this, done, cx| {
                                if done.is_ok() {
                                    this.forget_cookies_of(&site);
                                    this.forget_site_pictures(site, cx);
                                }
                                this.clear_done(done, cx);
                            },
                            cx,
                        );
                    },
                    cx,
                );
            },
            cx,
        );
    }

    pub(super) fn erase_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let mut rows = Vec::new();
        for (kind, title, detail, terms) in [
            (
                Erase::Cookies,
                "Cookies and site data",
                "You may need to sign in again.",
                "cookies site data storage",
            ),
            (
                Erase::Cache,
                "Cached files",
                "Pages may load slower once.",
                "cache images files",
            ),
            (
                Erase::Downloads,
                "Download history",
                "Your files stay on disk.",
                "download history files",
            ),
        ] {
            let row = SettingRow::new(("forget", kind as usize), title)
                .about(detail)
                .control(kind.menu(title, detail, cx));
            rows.push((format!("clear remove {terms}"), row.into_any_element()));
        }
        rows.push(self.quit_row(cx));
        rows
    }

    /// What goes by itself whenever the app quits.
    fn quit_row(&self, cx: &Context<Self>) -> Row {
        const KINDS: [(&str, &str, &str); 4] = [
            ("history", "History", "history"),
            ("cookies", "Cookies and site data", "cookies"),
            ("cache", "Cached files", "cached files"),
            ("downloads", "Download history", "downloads"),
        ];
        let kept = self.word(P::ClearOnQuit, "");
        let on = |kind: &str| kept.lines().any(|line| line == kind);
        let chosen: Vec<_> = KINDS.iter().filter(|(kind, ..)| on(kind)).collect();
        let now = match chosen.as_slice() {
            [] => "Nothing".to_owned(),
            [one] => one.1.to_owned(),
            all if all.len() == KINDS.len() => "Everything".to_owned(),
            all => format!("{} kinds", all.len()),
        };
        let items = KINDS.iter().enumerate().map(|(n, (kind, name, _))| {
            let next = KINDS
                .iter()
                .filter(|(one, ..)| on(one) != (one == kind))
                .map(|(one, ..)| *one)
                .collect::<Vec<_>>()
                .join("\n");
            let item = MenuItem::new(("quit-clears", n), *name)
                .on_press(act(cx, move |this, _, cx| {
                    this.set(P::ClearOnQuit, V::Text(next.clone()), cx)
                }));
            match on(kind) {
                true => item.ticked(),
                false => item,
            }
        });
        let menu = Menu::new("quit-menu", size::kept() * 1.9).group(items.collect());
        let about = match chosen.as_slice() {
            [] => "Your pages and files stay either way.".to_owned(),
            all => {
                let names: Vec<_> = all.iter().map(|(.., name)| name.to_string()).collect();
                let signs_out = match on("cookies") {
                    true => " You sign in again after each start.",
                    false => "",
                };
                format!(
                    "Clears {}.{signs_out}",
                    super::super::settings_owned::listed(&names)
                )
            }
        };
        let row = SettingRow::new("clear-on-quit", "Clear when Zephium quits")
            .about(about)
            .control(
                Opens::new(
                    "quit-open",
                    move |open, press| {
                        MenuButton::new("quit-button", now)
                            .open(open)
                            .on_press(move |w, cx| press(w, cx))
                    },
                    Body::Menu(menu),
                )
                .anchor(gpui::Anchor::TopRight),
            );
        let words = "clear when quit exit close history cookies cache downloads automatically";
        (words.into(), row.into_any_element())
    }
}

#[derive(Clone, Copy)]
enum Erase {
    Cookies,
    Cache,
    Downloads,
}
impl Erase {
    fn menu(
        self,
        title: &'static str,
        detail: &'static str,
        cx: &Context<Shell>,
    ) -> impl IntoElement + use<> {
        let options = [
            ("Last hour", Some(3600)),
            ("Last 24 hours", Some(86400)),
            ("Last 7 days", Some(604800)),
            ("Last 4 weeks", Some(28 * 86400)),
            ("All time", None),
        ];
        let id = self as usize;
        let items = options
            .into_iter()
            .enumerate()
            .map(|(i, (label, span))| {
                MenuItem::new(("forget-span", i), label).on_press(act(cx, move |this, w, cx| {
                    let what = title.to_lowercase();
                    let prompt = match span {
                        Some(_) => {
                            let range = label.to_lowercase();
                            format!("Clear {what} from the {range}? {detail}")
                        }
                        None => format!("Clear all {what}? {detail}"),
                    };
                    this.confirm_change(
                        w,
                        prompt,
                        "Clear",
                        move |this, cx| {
                            let since = span.map(|s| jiff::Timestamp::now().as_second() - s);
                            let ask = match self {
                                Erase::Downloads => {
                                    let call = since.map_or(DownloadCall::Clear, |since| {
                                        DownloadCall::ClearSince { since }
                                    });
                                    this.browse(Ask::Download(call), cx);
                                    return;
                                }
                                Erase::Cookies => SiteAsk::ClearCookies { since },
                                Erase::Cache => SiteAsk::ClearCache { since },
                            };
                            this.browse_then(Ask::Site(ask), Shell::clear_done, cx);
                        },
                        cx,
                    );
                }))
            })
            .collect();
        let menu = Menu::new(("forget-menu", id), size::kept() * 1.65).group(items);
        Opens::new(
            ("clear-kind", id),
            move |open, press| {
                MenuButton::new(("clear-range", id), "Clear")
                    .open(open)
                    .on_press(move |w, cx| press(w, cx))
            },
            Body::Menu(menu),
        )
        .anchor(gpui::Anchor::TopRight)
    }
}
