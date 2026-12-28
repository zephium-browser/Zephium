use super::*;
use std::path::Path;
use zephium_ui::recipe::*;

fn load(settings: &zephium_host::settings::Settings) -> Library {
    if let Some(V::Text(raw)) = settings.values.get(&P::Styles)
        && let Some(book) = Library::parse(raw)
        && book
            .spaces
            .keys()
            .all(|id| zephium_core::ids::SpaceId::parse(id).is_some())
    {
        return book;
    }
    let text = |p| match settings.value(p) {
        V::Text(t) => t,
        _ => String::new(),
    };
    let default = Recipe {
        appearance: match text(P::Appearance).as_str() {
            "dark" => Light::Dark,
            "light" => Light::Light,
            _ => Light::System,
        },
        density: if text(P::Density) == "compact" {
            Density::Compact
        } else {
            Density::Regular
        },
        material: if text(P::Material) == "none" {
            Material::Solid
        } else {
            Material::Blurred
        },
        contrast: if settings.enabled(P::Contrast) {
            Contrast::High
        } else {
            Contrast::Normal
        },
        text: match settings.value(P::FontSize) {
            V::Number(13) => Type::Small,
            V::Number(15) => Type::Large,
            _ => Type::Regular,
        },
        ..ORIGINAL
    };
    Library::new(default)
}
/// Light, dark or like the system, as this space looks.
pub(in crate::shell) fn appearance(
    settings: &zephium_host::settings::Settings,
    space: Option<zephium_core::ids::SpaceId>,
) -> Light {
    let id = space.map(|id| id.to_string()).unwrap_or_default();
    load(settings).current(&id).recipe.appearance
}

/// The same themes with another appearance, as they are stored.
pub(in crate::shell) fn with_appearance(
    settings: &zephium_host::settings::Settings,
    space: Option<zephium_core::ids::SpaceId>,
    light: Light,
) -> Option<String> {
    let mut book = load(settings);
    let id = space.map(|id| id.to_string()).unwrap_or_default();
    book.adjust(&id, |recipe| recipe.appearance = light);
    book.encode()
}

/// Puts it on without a window that does.
pub(in crate::shell) fn wear(
    settings: &zephium_host::settings::Settings,
    space: Option<zephium_core::ids::SpaceId>,
    cx: &mut gpui::App,
) {
    let id = space.map(|id| id.to_string()).unwrap_or_default();
    let large = zephium_ui::theme::platform(cx).large_text;
    put_on(load(settings).worn(&id, large), cx);
}

/// Whether anything is drawn otherwise now.
fn put_on(recipe: Recipe, cx: &mut gpui::App) -> bool {
    use gpui::WindowAppearance as W;
    let want = match recipe.appearance {
        Light::Light => Some(W::Light),
        Light::Dark => Some(W::Dark),
        Light::System => None,
    };
    let previous = zephium_ui::tokens::ActiveLook::look(cx).tone.well;
    crate::system::choose_appearance(want, cx);
    zephium_ui::theme::use_recipe(recipe, previous, cx)
}

impl Shell {
    fn library(&self) -> (Library, String) {
        let frame = self.everyday.view.as_deref().unwrap_or(&self.store.state);
        (
            self.everyday
                .settings
                .preview
                .clone()
                .unwrap_or_else(|| load(&frame.settings.value)),
            frame.places.space.to_string(),
        )
    }

    pub(in crate::shell) fn wear_theme(&mut self, cx: &mut Context<Self>) {
        let (book, id) = self.library();
        let large = zephium_ui::theme::platform(cx).large_text;
        if put_on(book.worn(&id, large), cx) {
            self.set_look(zephium_ui::look::ActiveLook::look(&**cx), cx);
        }
    }

    fn change_library(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Library, &str)) {
        let (mut book, id) = self.library();
        edit(&mut book, &id);
        if book.spaces.len() > 128 || book.saved.len() > 32 {
            self.notice("Remove a theme before adding another.", cx);
            return;
        }
        if let Some(raw) = book.encode() {
            let place = &mut self.everyday.settings;
            place.edit_generation = place.edit_generation.wrapping_add(1);
            let generation = place.edit_generation;
            place.preview = Some(book);
            // It is asked again what is worn now.
            place.typed.remove("accent-code");
            self.wear_theme(cx);
            let here = cx.active_window();
            self.browse_then(
                Ask::Set(SettingChange::Set(P::Styles, V::Text(raw))),
                move |this, result, cx| {
                    if this.everyday.settings.edit_generation == generation {
                        this.everyday.settings.preview = None;
                        if cx.active_window() == here {
                            this.wear_theme(cx);
                        }
                        if let Err(message) = result {
                            this.notice(message, cx);
                        }
                    }
                },
                cx,
            );
            cx.notify();
        } else {
            self.notice("Remove a theme before adding another.", cx);
        }
    }

    pub(super) fn adjust(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Recipe)) {
        self.change_library(cx, |book, id| book.adjust(id, edit));
    }

    pub(super) fn size_row(&self, cx: &Context<Self>) -> Row {
        let (book, id) = self.library();
        let worn = book
            .worn(&id, zephium_ui::theme::platform(cx).large_text)
            .text;
        let about = if worn == book.current(&id).recipe.text {
            ""
        } else {
            "Large, because Windows text is set bigger."
        };
        self.one_of(
            ["Text size", about, "font type larger smaller"],
            Type::ALL.iter().map(|v| v.label()),
            worn as usize,
            cx,
            |this, i, cx| {
                this.change_library(cx, |book, id| book.choose_size(id, Type::ALL[i]));
            },
        )
    }

    fn save_copy(&mut self, file: ThemeFile, cx: &mut Context<Self>) {
        if !valid_name(&file.name) {
            self.notice(
                "Use up to 32 letters, numbers, spaces, dashes or underscores.",
                cx,
            );
            return;
        }
        let (book, _) = self.library();
        if THEMES
            .iter()
            .map(|(n, _)| *n)
            .chain(book.saved.keys().map(String::as_str))
            .any(|n| n.eq_ignore_ascii_case(&file.name))
        {
            self.notice("Choose a different name. You already have this theme.", cx);
            return;
        }
        self.everyday.settings.naming = false;
        self.everyday.settings.typed.remove("theme-name");
        self.change_library(cx, |book, id| {
            book.select(id, file.theme, Some(file.name.clone()));
            book.saved.insert(file.name, file.theme);
        });
    }

    fn import_theme(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import theme".into()),
        });
        let space = self.store.state.places.space;
        self.everyday.settings.transfer = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let file = cx
                .background_spawn(async move {
                    use std::io::Read;
                    let meta = std::fs::symlink_metadata(&path).ok()?;
                    if !meta.is_file() || meta.len() > FILE_LIMIT {
                        return None;
                    }
                    let mut bytes = Vec::new();
                    std::fs::File::open(path)
                        .ok()?
                        .take(FILE_LIMIT + 1)
                        .read_to_end(&mut bytes)
                        .ok()?;
                    ThemeFile::parse(&bytes)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.store.state.places.space != space {
                    return;
                }
                if let Some(mut file) = file {
                    let (book, _) = this.library();
                    let occupied = |name: &str| {
                        THEMES
                            .iter()
                            .map(|(n, _)| *n)
                            .chain(book.saved.keys().map(String::as_str))
                            .any(|n| n.eq_ignore_ascii_case(name))
                    };
                    if occupied(&file.name) {
                        let stem = file.name.chars().take(29).collect::<String>();
                        if let Some(free) = (2..=40)
                            .map(|i| format!("{stem} {i}"))
                            .find(|n| !occupied(n))
                        {
                            file.name = free;
                        }
                    }
                    this.save_copy(file, cx)
                } else {
                    this.notice("Choose a valid Zephium theme under 2 KB.", cx);
                }
            });
        }));
    }

    fn share_theme(&mut self, file: ThemeFile, cx: &mut Context<Self>) {
        let Some(text) = file.encode() else { return };
        let path = cx.prompt_for_new_path(Path::new(""), Some(&format!("{}.toml", file.name)));
        self.everyday.settings.transfer = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let saved = cx
                .background_spawn(async move {
                    use std::io::Write;
                    let mut file = std::fs::File::create_new(path).ok()?;
                    file.write_all(text.as_bytes()).ok()?;
                    file.sync_all().ok()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if saved.is_none() {
                    this.notice("Couldn’t save the theme. Choose a new file name.", cx);
                } else {
                    this.say(Sign::Tick, "Theme saved", None, cx);
                }
            });
        }));
    }

    fn choose_theme(&mut self, name: &str, theme: Recipe, cx: &mut Context<Self>) {
        self.everyday.settings.naming = false;
        self.everyday.settings.own_accent = false;
        self.everyday.settings.typed.remove("theme-name");
        self.change_library(cx, |book, id| book.select(id, theme, Some(name.into())));
    }

    /// Asks how the look worn now is to be called.
    pub fn name_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_group(Group::Look, window, cx);
        self.everyday.settings.naming = true;
        self.everyday.settings.typed.remove("theme-name");
        cx.notify();
    }

    fn tile(
        &self,
        i: usize,
        name: &str,
        recipe: Recipe,
        chosen: bool,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let label = name.to_owned();
        let card = SceneCard::new(("theme", i), Scene::Theme(recipe), label.clone(), chosen)
            .on_press(act(cx, move |this, _, cx| {
                this.choose_theme(&label, recipe, cx)
            }));
        let label = name.to_owned();
        let export = name.to_owned();
        let mut actions = vec![
            MenuItem::new(("copy-theme", i), "Make a copy…").on_press(act(
                cx,
                move |this, w, cx| {
                    this.choose_theme(&label, recipe, cx);
                    this.name_theme(w, cx);
                },
            )),
            MenuItem::new(("export-theme", i), "Export…").on_press(act(cx, move |this, _, cx| {
                this.share_theme(
                    ThemeFile {
                        name: export.clone(),
                        theme: recipe,
                    },
                    cx,
                )
            })),
        ];
        if i >= THEMES.len() {
            let name = name.to_owned();
            actions.push(
                MenuItem::new(("remove-theme", i), "Remove…")
                    .danger()
                    .on_press(act(cx, move |this, w, cx| {
                        let name = name.clone();
                        this.confirm_setting(
                            w,
                            format!("Remove “{name}” from your themes?"),
                            move |this, cx| {
                                this.change_library(cx, |book, _| {
                                    book.saved.remove(&name);
                                    for s in book.spaces.values_mut().chain([&mut book.default]) {
                                        if s.name.as_deref() == Some(&name) {
                                            s.name = None;
                                        }
                                    }
                                })
                            },
                            cx,
                        )
                    })),
            );
        }
        let menu = Menu::new(("theme-actions", i), size::kept() * 1.5).group(actions);
        let title = format!("Options for {name}");
        let more = Opens::new(
            ("theme-menu", i),
            move |open, press| {
                Button::icon(("theme-more", i), Sign::More, title.clone())
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on(open)
                    .on_press(move |w, cx| press(w, cx))
            },
            Body::Menu(menu),
        )
        .anchor(gpui::Anchor::TopRight);
        div()
            .relative()
            .flex()
            .child(card)
            .child(div().absolute().bottom_0().right_0().child(more))
    }

    fn save_named_theme(&mut self, field: &Entity<InputState>, cx: &mut Context<Self>) {
        let (book, id) = self.library();
        self.save_copy(
            ThemeFile {
                name: field.read(cx).value().trim().to_owned(),
                theme: book.current(&id).recipe,
            },
            cx,
        )
    }

    fn keep_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let (input, _) = self
            .everyday
            .settings
            .typed
            .entry("theme-name")
            .or_insert_with(|| {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder("Theme name"));
                let sub = cx.subscribe(&input, |this, field, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.save_named_theme(&field, cx);
                    }
                });
                (input, sub)
            });
        let input = input.clone();
        div()
            .flex()
            .flex_wrap()
            .gap(space::s8())
            .child(TextField::new(&input, "Theme name", size::kept() * 1.35))
            .child(
                Button::new("save-theme", "Save")
                    .kind(ButtonKind::Main)
                    .on_press(act(cx, move |this, _, cx| {
                        this.save_named_theme(&input, cx)
                    })),
            )
    }

    pub(super) fn look_parts(
        &mut self,
        columns: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Part> {
        let (book, id) = self.library();
        let current = book.current(&id).recipe;
        let (name, base) = book.source(&id);
        let changed = current != base;
        let local = book.spaces.contains_key(&id);
        let mut words = String::from(
            "theme choose preset save name copy import export share file remove random surprise ",
        );
        let mut picks = div().grid().grid_cols(columns).gap(space::s12());
        for (i, (n, r)) in THEMES
            .into_iter()
            .chain(book.saved.iter().map(|(n, r)| (n.as_str(), *r)))
            .enumerate()
        {
            words.push_str(n);
            words.push(' ');
            // The one that is worn shows what has been made of it.
            let chosen = name == n;
            let r = if chosen { current } else { r };
            picks = picks.child(self.tile(i, n, r, chosen, cx).min_w_0());
        }
        let mut heading = SettingRow::new(
            "themes",
            if changed {
                format!("{name}, changed")
            } else {
                "Theme".into()
            },
        );
        {
            let mut controls = div().flex().items_center().gap(space::s6());
            if changed {
                let back = name.to_owned();
                controls = controls
                    .child(
                        Button::new("revert", "Put back")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, _, cx| {
                                this.choose_theme(&back, base, cx)
                            })),
                    )
                    .child(
                        Button::new("keep", "Save as…")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, |this, w, cx| this.name_theme(w, cx))),
                    );
            }
            let new = Menu::new("new-theme-menu", size::kept() * 1.5).group(vec![
                MenuItem::new("surprise", "Surprise me")
                    .on_press(act(cx, |this, _, cx| this.surprise(cx))),
                MenuItem::new("new-theme", "Save this one…")
                    .on_press(act(cx, |this, w, cx| this.name_theme(w, cx))),
                MenuItem::new("import-theme", "From a file…")
                    .on_press(act(cx, |this, _, cx| this.import_theme(cx))),
            ]);
            let new = Opens::new(
                "new-theme-open",
                |open, press| {
                    Button::new("new-theme-button", "New")
                        .sign(Sign::Add)
                        .size(ButtonSize::Small)
                        .on(open)
                        .on_press(move |w, cx| press(w, cx))
                },
                Body::Menu(new),
            )
            .anchor(gpui::Anchor::TopRight);
            heading = heading.control(controls.child(new));
        }
        let picks = div()
            .flex()
            .flex_col()
            .gap(space::s12())
            .children(
                self.everyday
                    .settings
                    .naming
                    .then(|| self.keep_theme(window, cx)),
            )
            .child(picks);
        let themes = vec![(words, heading.under(picks).into_any_element())];
        let mut rows = Vec::new();
        let places = &self.store.state.places;
        let space_name = places
            .spaces
            .iter()
            .find(|s| s.id == places.space)
            .map_or("this space", |s| s.name.as_str());
        let shell = cx.weak_entity();
        rows.push((
            "space private work theme".into(),
            SettingRow::new("space-style", "Use a separate theme for this space")
                .about(if local {
                    format!("Only {space_name} looks like this.")
                } else {
                    format!("Only {space_name} will look like this.")
                })
                .control(Switch::new("use-local", "Separate theme", local).on_change(
                    move |on, _, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            this.change_library(cx, |book, id| {
                                if on {
                                    book.spaces.insert(id.into(), book.default.clone());
                                } else {
                                    book.spaces.remove(id);
                                }
                            })
                        });
                    },
                ))
                .into_any_element(),
        ));
        rows.insert(
            0,
            self.among(
                ["Appearance", "", "dark light system mode"],
                Light::ALL.iter().map(|v| v.label()),
                current.appearance as usize,
                cx,
                |recipe, i| recipe.appearance = Light::ALL[i],
            ),
        );
        rows.push((
            "less movement animation reduce motion accessibility".into(),
            self.switch(
                P::Motion,
                "Less movement",
                self.is_on(P::Motion, false),
                if crate::system::read().reduce_motion {
                    "Your computer already limits movement."
                } else {
                    "Switch views without sliding or growing."
                },
                cx,
            ),
        ));
        let light = rows;
        let mut window_rows = self.canvas_rows(current, cx);
        let mode = self.word(P::Sidebar, "default");
        window_rows.push((
            "sidebar show hide collapse expanded".into(),
            self.choice(
                P::Sidebar,
                "Sidebar",
                "Hidden, it comes out while the pointer is at the left edge.".into(),
                vec![
                    ("Show".into(), V::Text("default".into())),
                    ("Hide".into(), V::Text("hidden".into())),
                ],
                usize::from(mode == "hidden"),
                cx,
            ),
        ));
        vec![
            Part::new("", themes).bare(),
            Part::new("", light),
            Part::new("Colour", self.colour_rows(current, window, cx)),
            Part::new("Shape and letters", self.shape_rows(current, cx)),
            Part::new("Window", window_rows),
        ]
    }
}
