//! The keys of every command: seen, searched, and changed by pressing them.

use zephium_core::commands;

use crate::launcher::Stands as Key;

use super::*;

/// Its keys as people write them when they look for a key: "cmd shift t".
fn spelled(entry: &zephium_host::keymap::KeymapEntry) -> String {
    let keys = entry.accelerator.as_deref().unwrap_or_default();
    let mac = cfg!(target_os = "macos");
    let named = keys.replace(
        "CmdOrCtrl",
        if mac { "cmd command" } else { "ctrl control" },
    );
    named.replace('+', " ").to_lowercase()
}

impl Shell {
    fn listen_for_keys(
        &mut self,
        command: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_escape(cx);
        self.focus_place(window, cx);
        let shell = cx.weak_entity();
        let sub = cx.intercept_keystrokes(move |e, _, cx| {
            let k = e.keystroke.clone();
            let took = shell.update(cx, |this, cx| this.take_keys(command, &k, cx));
            if took.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        self.everyday.settings.listens = Some((command, sub));
        cx.notify();
    }

    fn take_keys(
        &mut self,
        command: &'static str,
        k: &gpui::Keystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.places.open != Some(Panel::Settings) {
            self.everyday.settings.listens = None;
            return false;
        }
        let bare = !k.modifiers.modified();
        match k.key.as_str() {
            "escape" if bare => {
                self.everyday.settings.listens = None;
            }
            "backspace" | "delete" if bare => {
                self.everyday.settings.listens = None;
                self.bind(command, None, None, cx);
            }
            _ => {
                // A key held on the way to another one says nothing yet.
                if matches!(
                    k.key.as_str(),
                    "" | "shift" | "control" | "alt" | "platform" | "function" | "capslock"
                ) {
                    return true;
                }
                self.everyday.settings.listens = None;
                let Some(keys) = pressed(k, cx) else {
                    self.everyday.settings.refused = Some((
                        command,
                        "This key can’t be used on your keyboard. Choose another.",
                    ));
                    cx.notify();
                    return true;
                };
                self.use_keys(command, keys, cx);
            }
        }
        cx.notify();
        true
    }

    fn use_keys(&mut self, command: &'static str, keys: String, cx: &mut Context<Self>) {
        use zephium_core::accelerator::{Accelerator, Platform};
        if Accelerator::parse(&keys, Platform::CURRENT)
            .is_none_or(|a| commands::takes(command, &a, Platform::CURRENT).is_err())
        {
            self.everyday.settings.refused = Some((
                command,
                if cfg!(target_os = "macos") {
                    "These keys belong to the system or to writing. Add ⌘ or ⌃ to them."
                } else {
                    "These keys belong to the system or to writing. Add Ctrl to them."
                },
            ));
            return;
        }
        self.bind(command, Some(keys), None, cx);
    }

    fn key_clash(&self, command: &'static str, keys: &str) -> Option<Clash> {
        let map = &self.everyday.view.as_ref()?.settings.value.keymap;
        let other = map.iter().find(|e| {
            e.customizable && e.id != command && e.accelerator.as_deref() == Some(keys)
        })?;
        let owner = commands::get(&other.id)?;
        let action = commands::runs_as(owner.id);
        let with = KNOWN
            .iter()
            .find(|k| k.id == action)
            .map_or(owner.title, |k| k.name);
        Some(Clash {
            command,
            keys: keys.into(),
            owner: owner.id,
            with,
        })
    }

    fn bind(
        &mut self,
        command: &'static str,
        keys: Option<String>,
        mut replace: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        self.settings_escape(cx);
        if replace.is_none()
            && let Some(clash) = keys.as_deref().and_then(|k| self.key_clash(command, k))
        {
            let runs = commands::runs_as(clash.owner);
            if KNOWN.iter().any(|k| k.id == runs) {
                self.everyday.settings.clash = Some(clash);
                cx.notify();
                return;
            }
            // A command that does nothing here gives its keys up unasked.
            replace = Some(clash.owner);
        }
        let ticket = zephium_core::ids::ResourceId::generate();
        self.everyday.settings.key_save = Some(ticket);
        let profile = self.store.scope().0.profile;
        self.browse_then(
            Ask::Set(SettingChange::Bind {
                command: command.into(),
                accelerator: keys.clone(),
                replace,
            }),
            move |this, done, _| {
                if this.everyday.settings.key_save != Some(ticket)
                    || this.store.scope().0.profile != profile
                {
                    return;
                }
                this.everyday.settings.key_save = None;
                if let Err(words) = done {
                    if let Some(clash) = keys.as_deref().and_then(|k| this.key_clash(command, k))
                        && Some(clash.owner) != replace
                    {
                        this.everyday.settings.clash = Some(clash);
                    } else {
                        this.everyday.settings.refused = Some((command, words));
                    }
                }
            },
            cx,
        );
    }

    pub(super) fn key_parts(&mut self, cx: &mut Context<Self>) -> Vec<Part> {
        let keymap = self
            .everyday
            .view
            .as_ref()
            .map(|v| v.settings.value.keymap.clone())
            .unwrap_or_default();
        let place = &self.everyday.settings;
        let mut parts: Vec<Part> = Vec::new();
        for (n, known) in KNOWN.iter().enumerate() {
            if parts.last().is_none_or(|part| part.title != known.group) {
                parts.push(Part::new(known.group, Vec::new()).close());
            }
            let id = known.id;
            let entry = keymap.iter().find(|e| e.id == id);
            let keys = entry.and_then(|e| e.accelerator.as_deref().map(shown));
            let listening = place.listens.as_ref().is_some_and(|(l, _)| *l == id);
            let clash = place.clash.as_ref().filter(|c| c.command == id);
            let plate = match clash {
                Some(clash) => KeyPlate::new(("keys", n), known.name, Some(shown(&clash.keys))),
                None => KeyPlate::new(("keys", n), known.name, keys.clone()),
            }
            .listening(listening)
            .on_press(act(cx, move |this, window, cx| {
                if this.everyday.settings.listens.is_some() {
                    this.settings_escape(cx);
                } else {
                    this.listen_for_keys(id, window, cx)
                }
            }));
            let customized = entry.is_some_and(|e| e.customized);
            let launcher = id == commands::LAUNCHER;
            let everywhere = launcher || id == commands::CLIPBOARD;
            let stands = everywhere.then(|| crate::launcher::stands(id, cx));
            let deaf = stands == Some(Key::Deaf);
            let refused = stands == Some(Key::Refused);
            let still = clash.is_none() && !listening;
            let waits = still && stands == Some(Key::Waiting);
            let offers = launcher && !deaf && keys.is_none() && !listening;
            let control = div()
                .flex()
                .items_center()
                .gap(space::s4())
                // Offered, and only taken by this press.
                .when(offers, |el| {
                    let words = format!("Use {}", shown(commands::LAUNCHER_KEYS));
                    el.child(
                        Button::new("launcher-keys", words)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, _, cx| {
                                this.bind(id, Some(commands::LAUNCHER_KEYS.into()), None, cx);
                            })),
                    )
                })
                .when_some(
                    entry
                        .and_then(|e| e.accelerator.clone())
                        .filter(|_| refused),
                    |el, keys| {
                        el.child(
                            Button::new("launcher-again", "Try again")
                                .size(ButtonSize::Small)
                                .on_press(act(cx, move |_, _, cx| {
                                    crate::launcher::again(id, &keys, cx);
                                    cx.notify();
                                })),
                        )
                    },
                )
                .when(waits, |el| {
                    el.child(
                        Button::new(("other-keys", n), "Choose another")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, window, cx| {
                                this.listen_for_keys(id, window, cx)
                            })),
                    )
                })
                .when(still && stands == Some(Key::Proven), |el| {
                    let colour = cx.look().ink.secondary;
                    el.child(Glyph::new(Sign::Tick).size(size::icon_m()).color(colour))
                })
                .when(customized && still && !everywhere, |el| {
                    let default = entry.and_then(|e| e.default_accelerator.clone());
                    el.child(
                        Button::icon(("reset-keys", n), Sign::Reload, "Use the usual keys")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, _, cx| {
                                this.bind(id, default.clone(), None, cx)
                            })),
                    )
                })
                .when_some(clash, |el, clash| {
                    let keys = clash.keys.clone();
                    let owner = clash.owner;
                    el.child(
                        Button::new(("keep-keys", n), "Leave it")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on_press(act(cx, |this, _, cx| {
                                this.settings_escape(cx);
                            })),
                    )
                    .child(
                        Button::new(("take-keys", n), "Use it here")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, _, cx| {
                                this.bind(id, Some(keys.clone()), Some(owner), cx);
                            })),
                    )
                })
                // The keys end where the line under them does.
                .child(
                    div()
                        .when(!listening, |el| el.mr(-space::s8()))
                        .child(plate),
                );
            let mut row = SettingRow::new(("command", n), known.name).control(control);
            if let Some(clash) = clash {
                row = row.about(format!(
                    "{} is assigned to “{}”.",
                    shown(&clash.keys),
                    clash.with
                ));
            } else if listening {
                row = row.about("Escape leaves it as it is. Delete takes the keys away.");
            } else if let (true, Some(keys)) = (waits, &keys) {
                // Whether they get here can only be known from a press.
                row = row.about(format!("Press {keys} to try it."));
            } else if deaf {
                row = row.about("This copy of Zephium doesn’t listen for keys in other apps.");
            } else if everywhere {
                row = row.about(match keys.is_some() {
                    false => "It has no key until you choose one.",
                    true => "While Zephium runs, also with every window closed.",
                });
            }
            row = row.error(
                place
                    .refused
                    .filter(|(refused, _)| *refused == id)
                    .map(|(_, why)| why)
                    .or_else(|| {
                        refused.then_some(
                            "Another program keeps these keys. Turn them off there and try again, or choose others.",
                        )
                    }),
            );
            let part = parts.len() - 1;
            parts[part].rows.push((
                format!(
                    "{} shortcut keyboard {} {} {}",
                    known.name,
                    known.group,
                    keys.unwrap_or_default(),
                    entry.map_or_else(String::new, spelled)
                ),
                row.into_any_element(),
            ));
        }
        if keymap.iter().any(|entry| entry.customized) {
            let reset = Button::new("reset-all-keys", "Restore defaults…").on_press(act(
                cx,
                |this, w, cx| {
                    this.confirm_setting(
                        w,
                        "Remove all your custom keyboard shortcuts?".into(),
                        |this, cx| {
                            this.settings_escape(cx);
                            this.browse(Ask::Set(SettingChange::ResetKeys), cx);
                        },
                        cx,
                    );
                },
            ));
            let row = (
                "restore reset all keyboard shortcuts defaults".into(),
                SettingRow::new("all-keys", "Custom shortcuts")
                    .control(reset)
                    .into_any_element(),
            );
            parts.push(Part::new("", vec![row]));
        }
        parts
    }
}

impl Shell {
    /// Opens the keys of a command and waits for new ones.
    pub(in crate::shell) fn show_keys_of(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_settings(Group::Keys, cx);
        if let Some(known) = KNOWN.iter().find(|k| k.id == id) {
            self.listen_for_keys(known.id, window, cx);
        }
    }
}

#[cfg(debug_assertions)]
impl Shell {
    /// Starts changing the keys of a command, as a press on them does.
    pub fn change_keys(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(known) = KNOWN.iter().find(|k| k.id == command) {
            self.listen_for_keys(known.id, window, cx);
        }
    }
}

#[test]
fn replacing_an_alternate_rechecks_who_has_the_keys() -> anyhow::Result<()> {
    crate::shell::bench::run(|b| {
        let (alternate, action) = if cfg!(target_os = "macos") {
            ("tab.next.alt", "Next page")
        } else {
            ("nav.reload.alt", "Reload")
        };
        b.update(|s, _, cx| s.show_settings(Group::Keys, cx))?;
        b.settle(|_| true, |s| s.everyday.view.is_some())?;
        let keys = b.update(|s, _, cx| {
            let map = s.store.link.latest();
            let keys = map
                .settings
                .value
                .keymap
                .iter()
                .find(|e| e.id == alternate)
                .unwrap()
                .accelerator
                .clone()
                .unwrap();
            s.use_keys("tab.new", keys.clone(), cx);
            let clash = s.everyday.settings.clash.as_ref().unwrap();
            assert_eq!(clash.owner, alternate);
            assert_eq!(clash.with, action);
            s.browse(
                Ask::Set(SettingChange::Bind {
                    command: "find.show".into(),
                    accelerator: Some(keys.clone()),
                    replace: Some(alternate),
                }),
                cx,
            );
            keys
        })?;
        b.settle(
            |_| true,
            |s| {
                s.key_clash("tab.new", &keys)
                    .is_some_and(|c| c.owner == "find.show")
            },
        )?;
        b.update(|s, _, cx| {
            s.bind("tab.new", Some(keys.clone()), Some(alternate), cx);
        })?;
        b.settle(|_| true, |s| s.everyday.settings.key_save.is_none())?;
        b.read(|s| {
            let draft = s.everyday.settings.clash.as_ref().unwrap();
            assert_eq!(draft.owner, "find.show");
            assert_eq!(draft.command, "tab.new");
            assert_eq!(draft.keys, keys);
            assert_eq!(s.key_clash("tab.new", &keys).unwrap().owner, "find.show");
        });
        Ok(())
    })
}

#[test]
fn a_command_that_does_nothing_here_gives_up_its_keys_unasked() -> anyhow::Result<()> {
    crate::shell::bench::run(|b| {
        b.update(|s, _, cx| s.show_settings(Group::Keys, cx))?;
        b.settle(|_| true, |s| s.everyday.view.is_some())?;
        let (idle, keys) = b.update(|s, _, cx| {
            let map = s.store.link.latest();
            let (idle, keys) = map
                .settings
                .value
                .keymap
                .iter()
                .find_map(|e| {
                    let runs = commands::runs_as(&e.id);
                    let here = KNOWN.iter().any(|k| k.id == runs);
                    let keys = e.accelerator.clone()?;
                    (e.customizable && !here).then(|| (e.id.clone(), keys))
                })
                .unwrap();
            s.bind("tab.new", Some(keys.clone()), None, cx);
            assert!(s.everyday.settings.clash.is_none());
            (idle, keys)
        })?;
        b.settle(
            |_| true,
            |s| {
                let map = s.store.link.latest();
                let of = |id: &str| {
                    let entry = map.settings.value.keymap.iter().find(|e| e.id == id);
                    entry.and_then(|e| e.accelerator.clone())
                };
                of("tab.new").as_ref() == Some(&keys) && of(&idle).is_none()
            },
        )?;
        Ok(())
    })
}

/// From the button in Settings to the launcher over another app. No key is
/// asked of the system.
#[test]
fn a_key_chosen_in_settings_opens_the_launcher() -> anyhow::Result<()> {
    use crate::launcher::{made_panel, pretend, stands};
    use gpui::{point, px, MouseDownEvent, MouseUpEvent, PlatformInput};
    crate::shell::bench::run(|b| {
        let draw = |b: &mut crate::shell::bench::Bench| {
            b.cx.run_until_parked();
            b.cx.update_window(b.window, |_, w, cx| {
                w.simulate_next_frame(cx);
                w.refresh();
                w.draw(cx).clear(cx);
            })
        };
        // The first thing that can be pressed in the row is what it offers.
        let press = |b: &mut crate::shell::bench::Bench| -> anyhow::Result<bool> {
            for (y, x) in (9..30).flat_map(|y| (75..128).map(move |x| (y, x))) {
                let position = point(px(x as f32 * 10.), px(y as f32 * 10.));
                b.cx.update_window(b.window, |_, w, cx| {
                    let (down, up) = (
                        MouseDownEvent {
                            position,
                            click_count: 1,
                            ..Default::default()
                        },
                        MouseUpEvent {
                            position,
                            click_count: 1,
                            ..Default::default()
                        },
                    );
                    w.dispatch_event(PlatformInput::MouseDown(down), cx);
                    w.dispatch_event(PlatformInput::MouseUp(up), cx);
                })?;
                let settings = |s: &Shell| {
                    let settings = &s.everyday.settings;
                    (settings.key_save.is_some(), settings.listens.is_some())
                };
                match b.read(settings) {
                    (false, false) => {}
                    (took, _) => return Ok(took),
                }
            }
            Ok(false)
        };
        b.update(|s, _, cx| s.show_settings(Group::Keys, cx))?;
        b.settle(|_| true, |s| s.everyday.view.is_some())?;
        draw(b)?;
        b.update(|s, w, cx| s.find_setting("open the launcher over", w, cx))?;
        draw(b)?;
        // Nothing listens: it offers no key, and one that is there isn't said
        // to work.
        assert!(!press(b)?);
        b.update(|s, _, cx| {
            s.settings_escape(cx);
            assert!(!crate::launcher::bind(
                commands::LAUNCHER,
                Some("Alt+Space"),
                cx
            ));
            assert_eq!(stands(commands::LAUNCHER, cx), Key::Deaf);
        })?;
        let panel = made_panel();
        let keys = b.cx.update(|cx| {
            let panel = panel.clone();
            pretend(cx, move |command, cx| {
                assert_eq!(command, commands::LAUNCHER);
                panel.toggle(cx);
            })
        });
        draw(b)?;
        assert!(press(b)?);
        b.settle(|_| true, |s| s.everyday.settings.key_save.is_none())?;
        let now = |b: &mut crate::shell::bench::Bench| {
            b.update(|_, _, cx| stands(commands::LAUNCHER, cx))
        };
        assert_eq!(now(b)?, Key::Waiting);
        assert!(panel.window().is_none());
        keys(commands::LAUNCHER_KEYS);
        b.cx.run_until_parked();
        assert!(panel.window().is_some());
        assert_eq!(now(b)?, Key::Proven);
        Ok(())
    })
}
