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
impl Shell {
    fn library(&self) -> (Library, String) {
        let frame = self.everyday.view.as_deref().unwrap_or(&self.store.state);
        (load(&frame.settings.value), frame.places.space.to_string())
    }

    pub(super) fn wear_theme(&mut self, cx: &mut Context<Self>) {
        let (book, id) = self.library();
        let recipe = book.current(&id).recipe;
        use gpui::WindowAppearance as W;
        let want = match recipe.appearance {
            Light::Light => Some(W::Light),
            Light::Dark => Some(W::Dark),
            Light::System => None,
        };
        let previous = zephium_ui::tokens::ActiveLook::look(&**cx).tone.well;
        crate::system::choose_appearance(want, cx);
        if zephium_ui::theme::use_recipe(recipe, previous, cx) {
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
            self.set(P::Styles, V::Text(raw), cx);
        } else {
            self.notice("Remove a theme before adding another.", cx);
        }
    }

    fn adjust(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Recipe)) {
        self.change_library(cx, |book, id| {
            let mut r = book.current(id).recipe;
            edit(&mut r);
            book.select(id, r, None);
        });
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

    pub(super) fn look_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(String, AnyElement)> {
        let (book, id) = self.library();
        let current = book.current(&id).recipe;
        let local = book.spaces.contains_key(&id);
        let themes = THEMES
            .into_iter()
            .chain(book.saved.iter().map(|(n, r)| (n.as_str(), *r)));
        let matches = || {
            themes
                .clone()
                .filter(|(_, r)| *r == current)
                .map(|(n, _)| n)
        };
        let selected = book
            .current(&id)
            .name
            .as_deref()
            .filter(|name| matches().any(|n| n == *name))
            .or_else(|| matches().next());
        let name = selected.unwrap_or("Custom").to_owned();
        let mut words = String::from("theme choose preset colours ");
        let mut picks = div().flex().flex_wrap().gap(space::s8());
        for (i, (n, r)) in themes.enumerate() {
            words.push_str(n);
            words.push(' ');
            let label = n.to_owned();
            picks = picks.child(
                Button::new(("theme", i), n.to_owned())
                    .when(Some(n) == selected, |b| {
                        b.kind(ButtonKind::Main).sign(Sign::Tick).on(true)
                    })
                    .on_press(act(cx, move |this, _, cx| {
                        this.change_library(cx, |book, id| book.select(id, r, Some(label.clone())))
                    })),
            );
        }
        let mut rows = vec![(
            words,
            SettingRow::new("themes", "Theme")
                .under(picks)
                .into_any_element(),
        )];
        let shell = cx.weak_entity();
        rows.push((
            "space private work theme".into(),
            SettingRow::new("space-style", "Use a separate theme for this space")
                .about(if local {
                    "Changes here apply only to this space."
                } else {
                    "Changes apply to all spaces that share this theme."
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
        let mut cards = div().flex().gap(space::s12());
        for (scene, mode) in [
            (Scene::System, Light::System),
            (Scene::Light, Light::Light),
            (Scene::Dark, Light::Dark),
        ] {
            cards = cards.child(
                SceneCard::new(
                    mode.label(),
                    scene,
                    mode.label(),
                    mode == current.appearance,
                )
                .on_press(act(cx, move |this, _, cx| {
                    this.adjust(cx, |r| r.appearance = mode)
                })),
            );
        }
        rows.push((
            "appearance dark light system mode".into(),
            SettingRow::new("appearance", "Appearance")
                .under(cards)
                .into_any_element(),
        ));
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
        let input = self.typed(
            "theme-name",
            "Theme name",
            String::new(),
            |_, _, _| false,
            window,
            cx,
        );
        let copy = input.clone();
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(space::s8())
            .child(TextField::new(&input, "Theme name", size::kept() * 1.4))
            .child(Button::new("copy-theme", "Save a copy").on_press(act(
                cx,
                move |this, _, cx| {
                    let name = copy.read(cx).value().trim().to_owned();
                    this.save_copy(
                        ThemeFile {
                            name,
                            theme: current,
                        },
                        cx,
                    );
                },
            )))
            .child(
                Button::new("share-theme", "Export…").on_press(act(cx, move |this, _, cx| {
                    this.share_theme(
                        ThemeFile {
                            name: name.clone(),
                            theme: current,
                        },
                        cx,
                    )
                })),
            )
            .child(
                Button::new("import-theme", "Import…")
                    .on_press(act(cx, |this, _, cx| this.import_theme(cx))),
            );
        rows.push((
            "save name copy import export share file".into(),
            SettingRow::new("files", "Your themes")
                .under(actions)
                .into_any_element(),
        ));

        if !self.show_more(&mut rows, "Adjust colours, spacing and canvas", cx) {
            return rows;
        }
        macro_rules! option {
            ($field:ident,$ty:ident,$title:literal,$terms:literal) => {{
                let selected = current.$field;
                let mut choices = vec![];
                let mut words = String::from(concat!($title, " ", $terms));
                for (i, &v) in $ty::ALL.iter().enumerate() {
                    words.push(' ');
                    words.push_str(v.label());
                    let item = MenuItem::new((concat!("theme-", stringify!($field)), i), v.label())
                        .on_press(act(cx, move |this, _, cx| {
                            this.adjust(cx, |r| r.$field = v)
                        }));
                    choices.push(if v == selected { item.ticked() } else { item });
                }
                let menu = Menu::new(concat!("menu-", $title), size::kept() * 1.5).group(choices);
                let pick = Opens::new(
                    concat!("pick-", $title),
                    move |open, press| {
                        MenuButton::new(concat!("button-", $title), selected.label())
                            .open(open)
                            .on_press(move |w, cx| press(w, cx))
                    },
                    Body::Menu(menu),
                )
                .anchor(gpui::Anchor::TopRight);
                let controls = div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .when(selected != ORIGINAL.$field, |el| {
                        el.child(
                            Button::new(concat!("reset-", $title), "Reset")
                                .kind(ButtonKind::Bare)
                                .size(ButtonSize::Small)
                                .on_press(act(cx, |this, _, cx| {
                                    this.adjust(cx, |r| r.$field = ORIGINAL.$field)
                                })),
                        )
                    })
                    .child(pick);
                rows.push((
                    words,
                    SettingRow::new($title, $title)
                        .control(controls)
                        .into_any_element(),
                ));
            }};
        }
        option!(accent, Accent, "Accent", "color colour link");
        option!(warmth, Warmth, "Warmth", "tone neutrals");
        option!(contrast, Contrast, "Contrast", "accessibility");
        option!(
            material,
            Material,
            "Sidebar material",
            "transparency blur solid"
        );
        option!(corners, Corners, "Corners", "round radius");
        option!(density, Density, "Spacing", "density");
        option!(text, Type, "Text size", "type font larger");
        option!(pattern, Pattern, "Canvas pattern", "background none");
        let hidden = self.word(P::Sidebar, "default") == "hidden";
        rows.push((
            "sidebar show hide collapse expanded".into(),
            self.choice(
                P::Sidebar,
                "Sidebar",
                "Choose whether to keep the sidebar in view.".into(),
                vec![
                    ("Show".into(), V::Text("default".into())),
                    ("Hide".into(), V::Text("hidden".into())),
                ],
                usize::from(hidden),
                cx,
            ),
        ));
        for (i, n) in book.saved.keys().cloned().enumerate() {
            let label = n.clone();
            rows.push((
                format!("remove saved theme {n}"),
                SettingRow::new(("saved", i), label.clone())
                    .control(
                        div()
                            .flex()
                            .gap(space::s8())
                            .child(Button::new(("export-theme", i), "Export…").on_press(act(
                                cx,
                                move |this, _, cx| {
                                    if let Some(theme) = this.library().0.saved.get(&label) {
                                        this.share_theme(
                                            ThemeFile {
                                                name: label.clone(),
                                                theme: *theme,
                                            },
                                            cx,
                                        );
                                    }
                                },
                            )))
                            .child(
                                Button::new(("remove-theme", i), "Remove…")
                                    .kind(ButtonKind::Bare)
                                    .on_press(act(cx, move |this, w, cx| {
                                        let n = n.clone();
                                        this.confirm_setting(
                                            w,
                                            format!("Remove “{n}” from your saved themes?"),
                                            move |this, cx| {
                                                this.change_library(cx, |book, _| {
                                                    book.saved.remove(&n);
                                                });
                                            },
                                            cx,
                                        )
                                    })),
                            ),
                    )
                    .into_any_element(),
            ));
        }
        rows
    }
}
