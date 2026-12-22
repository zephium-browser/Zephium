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
        (
            self.everyday
                .settings
                .preview
                .clone()
                .unwrap_or_else(|| load(&frame.settings.value)),
            frame.places.space.to_string(),
        )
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
            let place = &mut self.everyday.settings;
            place.edit_generation = place.edit_generation.wrapping_add(1);
            let generation = place.edit_generation;
            place.preview = Some(book);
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

    fn adjust(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Recipe)) {
        self.change_library(cx, |book, id| book.adjust(id, edit));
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
        self.everyday.settings.custom = false;
        self.everyday.settings.naming = false;
        self.everyday.settings.typed.remove("accent-code");
        self.everyday.settings.typed.remove("theme-name");
        self.change_library(cx, |book, id| book.select(id, theme, Some(name.into())));
    }

    pub fn edit_theme(&mut self, naming: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_group(Group::Look, window, cx);
        self.everyday.settings.adjusting = true;
        self.everyday.settings.naming = naming;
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
                    this.edit_theme(true, w, cx);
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
            "theme font size text size type warmth corners spacing contrast canvas pattern colour accent material choose preset colours adjust save name copy import export share file remove ",
        );
        let mut picks = div().grid().grid_cols(columns).gap(space::s12());
        for (i, (n, r)) in THEMES
            .into_iter()
            .chain(book.saved.iter().map(|(n, r)| (n.as_str(), *r)))
            .enumerate()
        {
            words.push_str(n);
            words.push(' ');
            picks = picks.child(self.tile(i, n, r, name == n, cx).min_w_0());
        }
        let adjust = Button::new("adjust-theme", "Adjust")
            .sign(Sign::Tune)
            .size(ButtonSize::Small)
            .on_press(act(cx, |this, w, cx| {
                this.turn_group(Group::Look, w, cx);
                this.edit_theme(false, w, cx)
            }));
        let mut heading = SettingRow::new(
            "themes",
            if changed && !self.everyday.settings.adjusting {
                format!("{name}, changed")
            } else {
                "Theme".into()
            },
        );
        if !self.everyday.settings.adjusting {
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
                            .on_press(act(cx, |this, w, cx| this.edit_theme(true, w, cx))),
                    );
            }
            let new = Menu::new("new-theme-menu", size::kept() * 1.5).group(vec![
                MenuItem::new("new-theme", "From this one…")
                    .on_press(act(cx, |this, w, cx| this.edit_theme(true, w, cx))),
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
            heading = heading.control(controls.child(new).child(adjust));
        }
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
        let appearance = SettingRow::new("appearance", self.tr("Appearance")).control(segments(
            "appearance-choice",
            Light::ALL.iter().map(|v| v.label()),
            current.appearance as usize,
            cx,
            |r, i| r.appearance = Light::ALL[i],
        ));
        rows.insert(
            0,
            (
                "appearance dark light system mode".into(),
                appearance.into_any_element(),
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
        let mut rows = Vec::new();
        let mode = self.word(P::Sidebar, "default");
        rows.push((
            "sidebar show hide collapse expanded narrow icons".into(),
            self.choice(
                P::Sidebar,
                "Sidebar",
                "Choose whether to keep the sidebar in view.".into(),
                vec![
                    ("Show".into(), V::Text("default".into())),
                    ("Narrow".into(), V::Text("compact".into())),
                    ("Hide".into(), V::Text("hidden".into())),
                ],
                match mode.as_str() {
                    "compact" => 1,
                    "hidden" => 2,
                    _ => 0,
                },
                cx,
            ),
        ));
        if self
            .everyday
            .settings
            .find
            .as_ref()
            .is_some_and(|find| !find.read(cx).value().trim().is_empty())
        {
            rows.extend(self.tuning(current, base, window, cx));
        }
        vec![
            Part::new("", themes).bare(),
            Part::new("", light),
            Part::new("Window", rows),
        ]
    }

    pub(super) fn adjustments(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let (book, id) = self.library();
        let (name, base) = book.source(&id);
        let current = book.current(&id).recipe;
        let changed = current != base;
        let mut head = SettingRow::new(
            "edit-theme",
            if changed {
                format!("{name}, changed")
            } else {
                name.into()
            },
        )
        .control(
            Button::new("finish-theme", "Done")
                .size(ButtonSize::Small)
                .on_press(act(cx, |this, _, cx| {
                    this.settings_escape(cx);
                    this.places.scroll = Default::default();
                })),
        );
        if self.everyday.settings.naming {
            head = head.under(self.keep_theme(window, cx));
        } else {
            let name = name.to_owned();
            head = head.under(
                div()
                    .flex()
                    .gap(space::s8())
                    .child(
                        Button::new("save-as", "Save as…").on_press(act(cx, |this, _, cx| {
                            this.everyday.settings.naming = true;
                            cx.notify();
                        })),
                    )
                    .when(changed, |el| {
                        el.child(
                            Button::new("undo-theme", "Put back")
                                .kind(ButtonKind::Bare)
                                .on_press(act(cx, move |this, _, cx| {
                                    this.choose_theme(&name, base, cx)
                                })),
                        )
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(space::s16())
            .pt(space::s4())
            .child(head)
            .children(
                self.tuning(current, base, window, cx)
                    .into_iter()
                    .map(|(_, el)| el),
            )
    }

    fn tuning(
        &mut self,
        current: Recipe,
        base: Recipe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(String, AnyElement)> {
        use zephium_ui::parts::{Slider, Swatch};
        let swatches = Accent::ALL.iter().map(|&a| {
            Swatch::new(
                a,
                current.accent == a && current.custom.is_none(),
                act(cx, move |this, _, cx| {
                    this.everyday.settings.custom = false;
                    this.everyday.settings.typed.remove("accent-code");
                    this.adjust(cx, |r| {
                        r.accent = a;
                        r.custom = None;
                    });
                }),
            )
        });
        let mut colors = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(space::s8())
            .children(swatches)
            .child(
                Button::new("free-accent", "Other…")
                    .when(current.custom.is_some(), |b| b.sign(Sign::Tick).on(true))
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |this, _, cx| {
                        this.everyday.settings.custom = true;
                        cx.notify();
                    })),
            );
        if self.everyday.settings.custom || current.custom.is_some() {
            let initial = current
                .custom
                .map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))
                .unwrap_or_default();
            let input = self.typed(
                "accent-code",
                "Hex colour",
                initial,
                |this, words, cx| {
                    if words.is_empty() {
                        return false;
                    }
                    let hex = words.strip_prefix('#').unwrap_or(&words);
                    if hex.len() == 6
                        && hex.bytes().all(|c| c.is_ascii_hexdigit())
                        && let Ok(value) = u32::from_str_radix(hex, 16)
                    {
                        let [_, r, g, b] = value.to_be_bytes();
                        this.adjust(cx, |theme| theme.custom = Some([r, g, b]));
                    } else {
                        this.notice("Use six digits, like #54806A.", cx);
                    }
                    false
                },
                window,
                cx,
            );
            colors = colors.child(
                div()
                    .flex()
                    .gap(space::s8())
                    .items_center()
                    .child(TextField::new(&input, "Hex colour", size::kept()))
                    .when(current.custom.is_some(), |el| {
                        el.child(
                            div()
                                .size(size::control_s())
                                .rounded_full()
                                .bg(cx.look().accent.solid),
                        )
                    }),
            );
        }
        let mut accent = SettingRow::new("accent", "Accent").under(colors);
        if (current.accent, current.custom) != (base.accent, base.custom) {
            accent = accent.control(
                Button::new("accent-reset", "Reset")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, _, cx| {
                        this.everyday.settings.custom = false;
                        this.everyday.settings.typed.remove("accent-code");
                        this.adjust(cx, |r| {
                            r.accent = base.accent;
                            r.custom = base.custom;
                        });
                    })),
            );
        }
        let mut rows = vec![(
            "accent color colour link hex blue moss rust ocean honey graphite".into(),
            accent.into_any_element(),
        )];
        macro_rules! option {
            ($field:ident,$ty:ident,$title:literal,$terms:literal,$control:expr) => {{
                let mut row = SettingRow::new(concat!("edit-", $title), $title).under($control);
                if current.$field != base.$field {
                    row = row.control(reset($title, cx, move |r| r.$field = base.$field));
                }
                let mut words = String::from(concat!($title, " ", $terms));
                for v in $ty::ALL {
                    words.push(' ');
                    words.push_str(v.label());
                }
                rows.push((words, row.into_any_element()));
            }};
        }
        macro_rules! slider {
            ($field:ident,$ty:ident,$title:literal,$terms:literal) => {{
                let shell = cx.weak_entity();
                let stops = $ty::ALL;
                let last = (stops.len() - 1) as f32;
                let selected = current.$field;
                let slider = Slider::new(
                    $title,
                    format!("{}, {}", $title, selected.label()),
                    selected as usize as f32 / last,
                )
                .stops(stops.len())
                .width(size::kept() * 1.5)
                .on_change(move |v, _, cx| {
                    let next = stops[(v * last).round() as usize];
                    if next != selected {
                        let _ = shell.update(cx, |this, cx| this.adjust(cx, |r| r.$field = next));
                    }
                });
                option!(
                    $field,
                    $ty,
                    $title,
                    $terms,
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(space::s8())
                        .items_center()
                        .justify_between()
                        .child(slider)
                        .child(
                            div()
                                .step(text::small())
                                .text_color(cx.look().ink.secondary)
                                .child(selected.label())
                        )
                );
            }};
        }
        slider!(warmth, Warmth, "Warmth", "tone neutrals");
        slider!(contrast, Contrast, "Contrast", "accessibility");
        slider!(corners, Corners, "Corners", "round radius");
        slider!(density, Density, "Spacing", "density");
        slider!(text, Type, "Text size", "type font larger");
        option!(
            pattern,
            Pattern,
            "Canvas pattern",
            "background none",
            div()
                .flex()
                .gap(space::s8())
                .children(Pattern::ALL.iter().map(|&v| {
                    SceneCard::new(
                        v.label(),
                        Scene::Pattern(v),
                        v.label(),
                        v == current.pattern,
                    )
                    .on_press(act(cx, move |this, _, cx| {
                        this.adjust(cx, |r| r.pattern = v)
                    }))
                }))
        );
        option!(
            material,
            Material,
            "Sidebar material",
            "transparency blur solid",
            segments(
                "material-choice",
                Material::ALL.iter().map(|v| v.label()),
                current.material as usize,
                cx,
                |r, i| r.material = Material::ALL[i]
            )
        );
        rows
    }
}

fn reset(id: &'static str, cx: &Context<Shell>, edit: impl Fn(&mut Recipe) + 'static) -> Button {
    Button::new(format!("reset-{id}"), "Reset")
        .kind(ButtonKind::Bare)
        .size(ButtonSize::Small)
        .on_press(act(cx, move |this, _, cx| this.adjust(cx, &edit)))
}

fn segments(
    id: &'static str,
    names: impl Iterator<Item = &'static str>,
    index: usize,
    cx: &Context<Shell>,
    edit: fn(&mut Recipe, usize),
) -> impl IntoElement {
    use zephium_ui::parts::{Segment, Segmented};
    let shell = cx.weak_entity();
    div().flex().child(
        Segmented::new(id, id, names.map(Segment::new).collect(), index).on_change(
            move |i, _, cx| {
                let _ = shell.update(cx, |this, cx| this.adjust(cx, |r| edit(r, i)));
            },
        ),
    )
}
