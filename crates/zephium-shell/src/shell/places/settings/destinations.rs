use super::*;
use zephium_core::search::{valid_shortcut_template, SearchShortcut, ShortcutRegistry};

pub(in crate::shell::places) fn custom(
    name: &str,
    keywords: &str,
    template: &str,
) -> Option<SearchShortcut> {
    let keywords: Vec<String> = keywords
        .split_whitespace()
        .take(9)
        .map(str::to_owned)
        .collect();
    let keyword = keywords.first()?;
    if name.len() > 80
        || name.chars().any(char::is_control)
        || keywords.len() > 8
        || !valid_shortcut_template(template)
        || !keywords
            .iter()
            .all(|word| zephium_core::search::valid_keyword(word))
    {
        return None;
    }
    let url = url::Url::parse(template).ok()?;
    let domain = url.host_str()?.to_owned();
    Some(SearchShortcut {
        id: format!("custom:{}", keyword.replace('_', ":")),
        name: if name.is_empty() {
            domain.clone()
        } else {
            name.to_owned()
        },
        keywords,
        search_url: template.to_owned(),
        home_url: format!("{}/", url.origin().ascii_serialization()),
        domain,
        suggestions: None,
        enabled: true,
    })
}

impl Shell {
    fn destinations(&self) -> ShortcutRegistry {
        ShortcutRegistry::from_setting(&self.word(P::Shortcuts, "")).unwrap_or_default()
    }

    fn keep_destinations(&mut self, entries: &[SearchShortcut], cx: &mut Context<Self>) -> bool {
        let Some(value) = zephium_host::settings::search_shortcuts(entries) else {
            self.notice("That shortcut is taken, or the list is full.", cx);
            return false;
        };
        self.set(P::Shortcuts, value, cx);
        true
    }

    fn end_edit(&mut self) {
        let place = &mut self.everyday.settings;
        place.editing = None;
        place.typed.remove("shortcut-name");
        place.typed.remove("keyword");
        place.typed.remove("destination");
    }

    /// The address of a search engine of one's own, once that is chosen.
    fn own_engine(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Row {
        let address = self.typed(
            "custom-engine",
            "https://example.com/?q={searchTerms}",
            self.word(P::CustomSearch, ""),
            |this, words, cx| {
                if words == this.word(P::CustomSearch, "") {
                    return false;
                }
                if words.is_empty() && this.word(P::Engine, "") == "custom" {
                    this.notice("Switch to another search engine first.", cx);
                } else if let Some(value) = P::CustomSearch.decode(&words) {
                    this.set(P::CustomSearch, value, cx);
                    if std::mem::take(&mut this.everyday.settings.own_engine) {
                        this.set(P::Engine, V::Text("custom".into()), cx);
                    }
                } else {
                    this.notice("Use an HTTPS address with {searchTerms} in the query.", cx);
                }
                false
            },
            w,
            cx,
        );
        (
            "custom search engine template url address".into(),
            SettingRow::new("engine-url", "Search address")
                .about("Use {searchTerms} where the query goes.")
                .under(TextField::new(
                    &address,
                    "Search address",
                    size::kept() * 3.4,
                ))
                .into_any_element(),
        )
    }

    /// The words a site is searched with straight from the field.
    fn destination_rows(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        let registry = self.destinations();
        let editing = self.everyday.settings.editing.clone();
        let new = editing.as_deref() == Some("");
        let add = SettingRow::new("custom-shortcut", "Site shortcuts")
            .about("Type !w Lisbon to search Wikipedia.")
            .control(
                Button::new("new-destination", "Add a site…")
                    .disabled(new)
                    .on_press(act(cx, |this, w, cx| {
                        this.edit_destination(String::new(), w, cx)
                    })),
            );
        let add = if new {
            add.under(self.destination_editor(None, w, cx))
        } else {
            add
        };
        let mut rows = vec![(
            "own add test edit search shortcut keyword bang".into(),
            add.into_any_element(),
        )];
        for (i, e) in registry.entries().iter().enumerate() {
            rows.push(if editing.as_ref() == Some(&e.id) {
                (
                    format!("shortcut {}", e.name),
                    SettingRow::new(("destination", i), e.name.clone())
                        .under(self.destination_editor(Some(e), w, cx))
                        .into_any_element(),
                )
            } else {
                self.destination_row(i, e, cx)
            });
        }
        if !self.word(P::Shortcuts, "").is_empty() {
            let reset =
                Button::new("reset-destinations", "Restore…").on_press(act(cx, |this, w, cx| {
                    this.confirm_change(
                        w,
                        "Restore the default sites? Sites you added are removed.".into(),
                        "Restore",
                        |this, cx| {
                            this.end_edit();
                            this.set(P::Shortcuts, P::Shortcuts.spec().default_value(), cx);
                        },
                        cx,
                    );
                }));
            rows.push((
                "reset search shortcuts restore defaults".into(),
                SettingRow::new("restore-destinations", "Default sites")
                    .control(reset)
                    .into_any_element(),
            ));
        }
        rows
    }

    fn edit_destination(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        self.end_edit();
        if self.everyday.settings.group != Group::Search {
            self.turn_group(Group::Search, w, cx);
        }
        self.everyday.settings.editing = Some(id);
        cx.notify();
    }

    fn destination_row(&self, i: usize, e: &SearchShortcut, cx: &Context<Self>) -> Row {
        let look = cx.look();
        let words: Vec<_> = e.keywords.iter().map(|k| format!("!{k}")).collect();
        let words = words.join("  ");
        let mut controls = div().flex().items_center().gap(space::s12()).child(
            div()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child(words.clone()),
        );
        if e.id.starts_with("custom:") {
            let (change, remove, name) = (e.id.clone(), e.id.clone(), e.name.clone());
            let items = vec![
                MenuItem::new(("edit-destination", i), "Change…")
                    .sign(Sign::Rename)
                    .on_press(act(cx, move |this, w, cx| {
                        this.edit_destination(change.clone(), w, cx)
                    })),
                MenuItem::new(("drop-destination", i), "Remove…")
                    .sign(Sign::Delete)
                    .danger()
                    .on_press(act(cx, move |this, w, cx| {
                        let id = remove.clone();
                        this.confirm_setting(
                            w,
                            format!("Remove {name}?"),
                            move |this, cx| {
                                let mut entries = this.destinations().entries().to_vec();
                                entries.retain(|e| e.id != id);
                                if this.keep_destinations(&entries, cx) {
                                    this.end_edit();
                                }
                            },
                            cx,
                        )
                    })),
            ];
            let menu = Menu::new(("destination-menu", i), size::menu_choices()).group(items);
            let label = format!("Options for {}", e.name);
            controls = controls.child(
                Opens::new(
                    ("destination-more", i),
                    move |open, press| {
                        Button::icon(("destination-more-button", i), Sign::More, label.clone())
                            .size(ButtonSize::Small)
                            .on(open)
                            .on_press(move |w, cx| press(w, cx))
                    },
                    Body::Menu(menu),
                )
                .anchor(gpui::Anchor::TopRight),
            );
        }
        let shell = cx.weak_entity();
        let id = e.id.clone();
        let controls = controls.child(
            Switch::new(("enable-destination", i), e.name.clone(), e.enabled).on_change(
                move |enabled, _, cx| {
                    let _ = shell.update(cx, |this, cx| {
                        let mut entries = this.destinations().entries().to_vec();
                        if let Some(entry) = entries.iter_mut().find(|e| e.id == id) {
                            entry.enabled = enabled;
                            this.keep_destinations(&entries, cx);
                        }
                    });
                },
            ),
        );
        let lead = self.site_lead(&e.home_url, &e.domain);
        (
            format!("shortcut {} {words}", e.name),
            SettingRow::new(("destination", i), e.name.clone())
                .lead(lead.draw(look.ink.secondary, &look))
                .control(controls)
                .into_any_element(),
        )
    }

    /// The name, the words and the address of one, being written.
    fn destination_editor(
        &mut self,
        of: Option<&SearchShortcut>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let template = self.typed(
            "destination",
            "https://example.com/?q={query}",
            of.map(|e| e.search_url.clone()).unwrap_or_default(),
            |_, _, _| false,
            w,
            cx,
        );
        let keyword = self.typed(
            "keyword",
            "Shortcut",
            of.map(|e| e.keywords.join(" ")).unwrap_or_default(),
            |_, _, _| false,
            w,
            cx,
        );
        let name = self.typed(
            "shortcut-name",
            "Name",
            of.map(|e| e.name.clone()).unwrap_or_default(),
            |_, _, _| false,
            w,
            cx,
        );
        let written = {
            let (name, keyword, template) = (name.clone(), keyword.clone(), template.clone());
            move |cx: &App| {
                custom(
                    name.read(cx).value().trim(),
                    keyword.read(cx).value().trim(),
                    template.read(cx).value().trim(),
                )
            }
        };
        const WRONG: &str =
            "Use letters or numbers for the shortcut, and an https address with {query}.";
        let tried = written.clone();
        let fields = div()
            .flex()
            .flex_wrap()
            .gap(space::s8())
            .child(TextField::new(&name, "Name", size::kept()))
            .child(TextField::new(&keyword, "Shortcut", size::kept() * 0.8))
            .child(TextField::new(
                &template,
                "Search address",
                size::kept() * 2.6,
            ));
        let actions = div()
            .flex()
            .gap(space::s8())
            .child(
                Button::new(
                    "keep-destination",
                    if of.is_some() { "Save" } else { "Add" },
                )
                .kind(ButtonKind::Main)
                .on_press(act(cx, move |this, _, cx| {
                    let Some(mut entry) = written(cx) else {
                        this.notice(WRONG, cx);
                        return;
                    };
                    let mut entries = this.destinations().entries().to_vec();
                    match this.everyday.settings.editing.as_deref() {
                        None | Some("") => entries.insert(0, entry),
                        Some(id) => {
                            let Some(slot) = entries.iter_mut().find(|e| e.id == id) else {
                                this.notice("Changed in another window. Try again.", cx);
                                return;
                            };
                            entry.enabled = slot.enabled;
                            *slot = entry;
                        }
                    }
                    if this.keep_destinations(&entries, cx) {
                        this.end_edit();
                        cx.notify();
                    }
                })),
            )
            .child(Button::new("test-destination", "Try it").on_press(act(
                cx,
                move |this, w, cx| match tried(cx).and_then(|e| e.resolve("test")) {
                    Some(url) => this.open_from_place(url.into(), String::new(), w, cx),
                    None => this.notice(WRONG, cx),
                },
            )))
            .child(
                Button::new("cancel-destination", "Cancel")
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, |this, _, cx| {
                        this.end_edit();
                        cx.notify();
                    })),
            );
        div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .pb(space::s4())
            .child(fields)
            .child(actions)
    }

    pub(super) fn search_parts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Part> {
        let choosing = self.everyday.settings.own_engine;
        let now = SearchEngine::from_id(&self.word(P::Engine, "")).unwrap_or_default();
        let own = choosing || now == SearchEngine::Custom;
        let engines = [
            SearchEngine::DuckDuckGo,
            SearchEngine::Google,
            SearchEngine::Bing,
            SearchEngine::Brave,
        ];
        let mut items: Vec<_> = engines
            .iter()
            .enumerate()
            .map(|(n, e)| {
                let e = *e;
                let item =
                    MenuItem::new(("engine", n), e.name()).on_press(act(cx, move |this, _, cx| {
                        this.everyday.settings.own_engine = false;
                        this.set(P::Engine, V::Text(e.id().into()), cx);
                        cx.notify();
                    }));
                if e == now && !own {
                    item.ticked()
                } else {
                    item
                }
            })
            .collect();
        let other = MenuItem::new("engine-own", "Other…").on_press(act(cx, |this, _, cx| {
            if this.word(P::CustomSearch, "").is_empty() {
                this.everyday.settings.own_engine = true;
            } else {
                this.set(P::Engine, V::Text("custom".into()), cx);
            }
            cx.notify();
        }));
        items.push(if own { other.ticked() } else { other });
        let menu = Menu::new("engine-menu", size::kept() * 1.7).group(items);
        let name = if own { "Other" } else { now.name() };
        let mut rows = vec![(
            "search with engine google duckduckgo bing brave".into(),
            SettingRow::new("engine", "Search engine")
                .control(
                    Opens::new(
                        "engine-open",
                        move |open, press| {
                            MenuButton::new("engine-value", name)
                                .open(open)
                                .on_press(move |w, cx| press(w, cx))
                        },
                        Body::Menu(menu),
                    )
                    .anchor(gpui::Anchor::TopRight),
                )
                .into_any_element(),
        )];
        if own {
            rows.push(self.own_engine(window, cx));
        } else {
            rows.push((
                "web results search map canvas direct page".into(),
                self.choice(
                    P::Map,
                    "Show results",
                    String::new(),
                    vec![
                        ("On the canvas".into(), V::Text("on".into())),
                        ("As a web page".into(), V::Text("off".into())),
                    ],
                    usize::from(self.word(P::Map, "on") == "off"),
                    cx,
                ),
            ));
        }
        let mut typing = Vec::new();
        if now != SearchEngine::Custom {
            typing.push((
                "suggest while you type suggestions autocomplete".into(),
                self.switch(
                    P::Suggestions,
                    "Suggest searches",
                    self.is_on(P::Suggestions, true),
                    &format!("Sends what you type to {}, letter by letter.", now.name()),
                    cx,
                ),
            ));
        }
        typing.push((
            "offer pages you were on history visited".into(),
            self.switch(
                P::History,
                "Suggest from your history",
                self.is_on(P::History, true),
                "Stays on this computer.",
                cx,
            ),
        ));
        if self.is_on(P::Agents, true) && self.is_on(P::Work, true) {
            typing.push((
                "short answer question ai summary sentences overview".into(),
                self.switch(
                    P::ShortAnswers,
                    "Answer questions in two sentences",
                    self.is_on(P::ShortAnswers, false),
                    "From the pages a search found. Otherwise only when you ask for it.",
                    cx,
                ),
            ));
        }
        typing.push((
            "currency exchange rates conversions money".into(),
            self.switch(
                P::CurrencyRates,
                "Update exchange rates",
                self.is_on(P::CurrencyRates, true),
                "Daily, for conversions like 40 euros in pounds.",
                cx,
            ),
        ));
        let mut sites = self.destination_rows(window, cx);
        let add = sites.remove(0);
        vec![
            Part::new("", rows),
            Part::new("While you type", typing),
            Part::new("Sites you search", vec![add]),
            Part::new("", sites).close(),
        ]
    }
}
