use super::super::settings_owned::Row;
use super::*;
use zephium_core::search::{valid_shortcut_template, SearchShortcut, ShortcutRegistry};

fn custom(name: &str, keywords: &str, template: &str) -> Option<SearchShortcut> {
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
            self.notice("Choose a unique shortcut. You can keep up to 64.", cx);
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

    pub(super) fn destination_rows(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Vec<Row> {
        let mut rows = Vec::new();
        let address = self.typed(
            "custom-engine",
            "https://example.com/?q={searchTerms}",
            self.word(P::CustomSearch, ""),
            |this, words, cx| {
                if words == this.word(P::CustomSearch, "") {
                    return false;
                }
                if words.is_empty() && this.word(P::Engine, "") == "custom" {
                    this.notice("Choose another search engine first.", cx);
                } else if let Some(value) = P::CustomSearch.decode(&words) {
                    this.set(P::CustomSearch, value, cx);
                } else {
                    this.notice("Use an HTTPS address with {searchTerms} in the query.", cx);
                }
                false
            },
            w,
            cx,
        );
        rows.push((
            "custom search engine template url address".into(),
            SettingRow::new("engine-url", "Custom search engine")
                .about("Put {searchTerms} in the query, then choose Custom search above.")
                .under(TextField::new(
                    &address,
                    "Search address",
                    size::kept() * 2.6,
                ))
                .into_any_element(),
        ));
        let registry = self.destinations();
        let edit = self.everyday.settings.editing.as_ref();
        let original = edit.and_then(|id| registry.entries().iter().find(|e| e.id == *id));
        let editing = original.is_some();
        let name = self.typed(
            "shortcut-name",
            "Name",
            original.map(|e| e.name.clone()).unwrap_or_default(),
            |_, _, _| false,
            w,
            cx,
        );
        let keyword = self.typed(
            "keyword",
            "Shortcuts",
            original.map(|e| e.keywords.join(" ")).unwrap_or_default(),
            |_, _, _| false,
            w,
            cx,
        );
        let template = self.typed(
            "destination",
            "https://example.com/?q={query}",
            original.map(|e| e.search_url.clone()).unwrap_or_default(),
            |_, _, _| false,
            w,
            cx,
        );
        let title = name.clone();
        let kw = keyword.clone();
        let url = template.clone();
        let inputs = div()
            .flex()
            .flex_wrap()
            .gap(space::s8())
            .child(TextField::new(
                &name,
                "Search shortcut name",
                size::kept() * 1.25,
            ))
            .child(TextField::new(
                &keyword,
                "Shortcut words",
                size::kept() * 1.25,
            ))
            .child(TextField::new(&template, "Search URL", size::kept() * 2.4));
        let actions = div()
            .flex()
            .gap(space::s8())
            .child(
                Button::new(
                    "keep-destination",
                    if editing {
                        "Save changes"
                    } else {
                        "Add shortcut"
                    },
                )
                .on_press(act(cx, move |this, _, cx| {
                    let Some(mut entry) = custom(
                        title.read(cx).value().trim(),
                        kw.read(cx).value().trim(),
                        url.read(cx).value().trim(),
                    ) else {
                        this.notice(
                            "Use letters or numbers and an HTTPS address with {query}.",
                            cx,
                        );
                        return;
                    };
                    let registry = this.destinations();
                    let mut entries = registry.entries().to_vec();
                    if let Some(id) = &this.everyday.settings.editing {
                        let Some(slot) = entries.iter_mut().find(|e| e.id == *id) else {
                            this.notice("This shortcut changed. Try again.", cx);
                            return;
                        };
                        entry.enabled = slot.enabled;
                        *slot = entry;
                    } else {
                        entries.insert(0, entry);
                    }
                    if this.keep_destinations(&entries, cx) {
                        this.end_edit();
                        cx.notify();
                    }
                })),
            )
            .child(
                Button::new("test-destination", "Test search")
                    .kind(ButtonKind::Bare)
                    .on_press(act(cx, move |this, w, cx| {
                        let entry = custom(
                            name.read(cx).value().trim(),
                            keyword.read(cx).value().trim(),
                            template.read(cx).value().trim(),
                        );
                        if let Some(url) = entry.and_then(|e| e.resolve("test")) {
                            this.open_from_place(url.into(), String::new(), w, cx);
                        } else {
                            this.notice("Enter the shortcut and its search address first.", cx);
                        }
                    })),
            )
            .when(editing, |el| {
                el.child(
                    Button::new("cancel-destination", "Cancel")
                        .kind(ButtonKind::Bare)
                        .on_press(act(cx, |this, _, cx| {
                            this.end_edit();
                            cx.notify();
                        })),
                )
            });
        let editor=SettingRow::new("custom-shortcut", if editing { "Edit shortcut" } else { "Add a search shortcut" })
            .about("Separate shortcuts with spaces. Type ! and a shortcut before your search. Test search sends “test” to the site.")
            .under(div().flex().flex_col().gap(space::s8()).child(inputs).child(actions));
        rows.push((
            "own add test edit search shortcut keyword bang".into(),
            editor.into_any_element(),
        ));
        for (i, e) in registry.entries().iter().enumerate() {
            let id = e.id.clone();
            let remove = id.clone();
            let own = id.starts_with("custom:");
            let keys = e
                .keywords
                .iter()
                .map(|k| format!("!{k}"))
                .collect::<Vec<_>>()
                .join("  ");
            let controls = div().flex().items_center().gap(space::s8());
            let controls = if own {
                let label = keys.clone();
                let id = id.clone();
                controls
                    .child(Button::new(("edit-destination", i), "Edit").on_press(act(
                        cx,
                        move |this, w, cx| {
                            this.end_edit();
                            this.turn_group(Group::Search, w, cx);
                            this.everyday.settings.expanded = true;
                            this.everyday.settings.editing = Some(id.clone());
                            this.places.scroll = Default::default();
                            cx.notify();
                        },
                    )))
                    .child(
                        Button::icon(("drop-destination", i), Sign::Delete, "Remove shortcut")
                            .on_press(act(cx, move |this, w, cx| {
                                let id = remove.clone();
                                this.confirm_setting(
                                    w,
                                    format!("Remove {label} from your shortcuts?"),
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
                    )
            } else {
                controls
            };
            let shell = cx.weak_entity();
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
            rows.push((
                format!("shortcut {} {keys}", e.name),
                SettingRow::new(("destination", i), e.name.clone())
                    .about(keys)
                    .control(controls)
                    .into_any_element(),
            ));
        }
        if !self.word(P::Shortcuts, "").is_empty() {
            let reset = Button::new("reset-destinations", "Restore defaults…").on_press(act(
                cx,
                |this, w, cx| {
                    this.confirm_setting(
                        w,
                        "Remove your custom search shortcuts and restore the original list?".into(),
                        |this, cx| {
                            this.end_edit();
                            this.set(P::Shortcuts, P::Shortcuts.spec().default_value(), cx);
                        },
                        cx,
                    );
                },
            ));
            rows.push((
                "reset search shortcuts restore defaults".into(),
                SettingRow::new("restore-destinations", "Search shortcuts")
                    .control(reset)
                    .into_any_element(),
            ));
        }
        rows
    }
}
