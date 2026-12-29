//! The keys that are heard from every app, as they were given: the same table
//! the launcher shows, changed and taken away here.

use zephium_core::commands;
use zephium_host::own_keys::{self, OwnKey};

use crate::launcher::{self, Has, Hearing, No, Stands as Key};
use crate::shell::places::keyboard::{caps, pressed_everywhere, shown_everywhere};

use super::*;

/// What is there without being given, in the order people need it.
const OURS: [(&str, &str); 7] = [
    (own_keys::LAUNCHER, "Launcher"),
    (own_keys::CLIPBOARD, "Clipboard"),
    ("do:tool.notes", "Notes"),
    ("do:note.new", "New note"),
    ("do:tool.tasks", "Tasks"),
    ("do:task.new", "New task"),
    ("do:tool.ai", "Ask"),
];

/// Something waits for its key.
pub(super) struct Gives {
    own: OwnKey,
    held: gpui::Modifiers,
    no: Option<No>,
    /// It has been heard, and waits for an answer.
    asks: bool,
    hearing: Option<Hearing>,
    _subs: [gpui::Subscription; 2],
}

/// Where it is from, for a name alone that could be anything.
fn kind(own: &OwnKey) -> &'static str {
    match own.of.split_once(':').map_or("", |(kind, _)| kind) {
        "app" => "App",
        "file" => "File or folder",
        "page" => "Page",
        "room" => "Workspace",
        "note" => "Note",
        _ => "",
    }
}

impl Shell {
    fn listen_everywhere(&mut self, own: OwnKey, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_escape(cx);
        self.focus_place(window, cx);
        let shell = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |e, _, cx| {
            let k = e.keystroke.clone();
            let took = shell.update(cx, |this, cx| this.take_everywhere(&k, cx));
            if took.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        // Who goes somewhere else has all keys again.
        let left = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && this.everyday.settings.gives.take().is_some() {
                cx.notify();
            }
        });
        let shell = cx.weak_entity();
        let told = move |keys, cx: &mut App| {
            let _ = shell.update(cx, |this, cx| this.use_everywhere(keys, cx));
        };
        let Some(hearing) = launcher::hear(told, cx) else {
            return;
        };
        self.everyday.settings.gives = Some(Gives {
            own: OwnKey {
                keys: String::new(),
                gone: false,
                ..own
            },
            held: Default::default(),
            no: None,
            asks: false,
            hearing: Some(hearing),
            _subs: [keys, left],
        });
        cx.notify();
    }

    /// Others are held now.
    pub(in crate::shell) fn hold_everywhere(
        &mut self,
        held: &gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        let Some(gives) = &mut self.everyday.settings.gives else {
            return;
        };
        if let Some(hearing) = &gives.hearing {
            hearing.hold([held.platform, held.shift, held.alt, held.control], cx);
        }
        if gives.held == *held {
            return;
        }
        gives.held = *held;
        cx.notify();
    }

    fn take_everywhere(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(gives) = &self.everyday.settings.gives else {
            return false;
        };
        let bare = !k.modifiers.modified();
        match k.key.as_str() {
            "" | "shift" | "control" | "alt" | "platform" | "function" | "capslock" => {}
            "escape" if bare => self.everyday.settings.gives = None,
            // The buttons have the keys while there is a question.
            "tab" | "enter" | "space" if bare && gives.asks => return false,
            "backspace" | "delete" if bare => {
                let of = gives.own.of.clone();
                self.everyday.settings.gives = None;
                launcher::take_away(&of, cx);
            }
            _ => match pressed_everywhere(k) {
                Some(keys) => self.use_everywhere(keys, cx),
                None => {
                    if let Some(gives) = &mut self.everyday.settings.gives {
                        gives.no = Some(No::Never("This shortcut can’t be used. Choose another."));
                    }
                }
            },
        }
        cx.notify();
        true
    }

    fn use_everywhere(&mut self, keys: String, cx: &mut Context<Self>) {
        let keymap = self.everyday.view.as_ref();
        let keymap = keymap.map(|view| view.settings.value.keymap.clone());
        let Some(gives) = &mut self.everyday.settings.gives else {
            return;
        };
        gives.own.keys = keys;
        match launcher::try_give(gives.own.clone(), &keymap.unwrap_or_default(), cx) {
            Ok(()) => self.everyday.settings.gives = None,
            Err(no) => {
                gives.asks = matches!(no, No::Has(_));
                gives.no = Some(no);
            }
        }
        cx.notify();
    }

    /// Takes the keys from what has them.
    fn move_everywhere(&mut self, cx: &mut Context<Self>) {
        let Some(gives) = &mut self.everyday.settings.gives else {
            return;
        };
        if !launcher::give(gives.own.clone(), cx) {
            gives.no = Some(No::Refused);
            gives.asks = false;
            return cx.notify();
        }
        if let Some(No::Has(Has::Window(id, _))) = gives.no {
            self.browse(
                Ask::Set(SettingChange::Bind {
                    command: id.into(),
                    accelerator: None,
                    replace: None,
                }),
                cx,
            );
        }
        self.everyday.settings.gives = None;
        cx.notify();
    }

    /// What our own places and the person's things are opened with.
    pub(super) fn everywhere_part(&self, window: &Window, cx: &mut Context<Self>) -> Part {
        if window.is_window_active() {
            launcher::seen_to_work(cx);
        }
        let given = launcher::all_keys(cx);
        let ours = OURS.iter().map(|(of, name)| {
            let there = given.iter().find(|(own, _)| own.of == *of);
            let stands = launcher::stands(of, cx);
            let own = there.map(|(own, _)| own.clone()).unwrap_or_else(|| OwnKey {
                keys: String::new(),
                of: (*of).to_owned(),
                name: String::new(),
                url: None,
                whose: None,
                gone: false,
            });
            let name = (*name).to_owned();
            (OwnKey { name, ..own }, stands)
        });
        let ours: Vec<_> = ours.collect();
        let theirs = given
            .into_iter()
            .filter(|(own, _)| !OURS.iter().any(|(of, _)| own.of == *of));
        let rows = ours.into_iter().chain(theirs).enumerate();
        let rows = rows
            .map(|(n, (own, stands))| self.everywhere_row(n, own, stands, cx))
            .collect();
        Part::new("From any app", rows).close()
    }

    fn everywhere_row(&self, n: usize, own: OwnKey, stands: Key, cx: &mut Context<Self>) -> Row {
        let gives = self.everyday.settings.gives.as_ref();
        let gives = gives.filter(|gives| gives.own.of == own.of);
        let keys = (!own.keys.is_empty()).then(|| shown_everywhere(&own.keys));
        let asks = gives.is_some_and(|gives| gives.asks);
        let listening = gives.is_some() && !asks;
        let shown = match gives {
            Some(gives) => Some(caps(&gives.held, &gives.own.keys)),
            None => keys.clone().filter(|_| stands != Key::Gone),
        };
        let (name, of) = (SharedString::from(own.name.clone()), own.of.clone());
        let listen = own.clone();
        let (deaf, gone) = (stands == Key::Deaf, stands == Key::Gone);
        let has = shown.is_some();
        let plate = KeyPlate::new(("own-keys", n), name.clone(), shown).listening(listening);
        let plate = if deaf {
            plate
        } else {
            plate.on_press(act(cx, move |this, window, cx| {
                if this.everyday.settings.gives.is_some() {
                    this.settings_escape(cx);
                } else {
                    this.listen_everywhere(listen.clone(), window, cx);
                }
            }))
        };
        let small = |id: &'static str, name: &'static str| {
            Button::new((id, n), name).size(ButtonSize::Small)
        };
        let still = gives.is_none();
        let (again, away) = (of.clone(), of.clone());
        let take_away = act(cx, move |_, _, cx| {
            launcher::take_away(&away, cx);
            cx.notify();
        });
        let mut take_away = Some(take_away);
        let offers = of == own_keys::LAUNCHER && stands == Key::Without && still;
        let first = own.clone();
        let control = div()
            .flex()
            .items_center()
            .gap(space::s4())
            // Offered, and only taken by this press.
            .when(offers, |el| {
                let usual = commands::LAUNCHER_KEYS;
                let words = format!("Use {}", shown_everywhere(usual));
                el.child(
                    Button::new("launcher-keys", words)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |this, _, cx| {
                            let keys = usual.to_owned();
                            launcher::give(
                                OwnKey {
                                    keys,
                                    ..first.clone()
                                },
                                cx,
                            );
                            this.settings_escape(cx);
                            cx.notify();
                        })),
                )
            })
            .when(stands == Key::Refused && still, |el| {
                el.child(
                    small("own-again", "Try again").on_press(act(cx, move |_, _, cx| {
                        launcher::again(&again, cx);
                        cx.notify();
                    })),
                )
            })
            .when(asks, |el| {
                el.child(
                    small("own-leave", "Leave it")
                        .kind(ButtonKind::Bare)
                        .on_press(act(cx, |this, _, cx| {
                            this.settings_escape(cx);
                        })),
                )
                .child(
                    small("own-move", "Move it here")
                        .on_press(act(cx, |this, _, cx| this.move_everywhere(cx))),
                )
            })
            // Nothing opens what isn't there, so it only can go.
            .when(!gone, |el| {
                let bare = !listening && has;
                el.child(div().when(bare, |el| el.mr(-space::s8())).child(plate))
            })
            .when_some(take_away.take_if(|_| gone), |el, away| {
                el.child(small("own-gone", "Remove").on_press(away))
            });
        let mut row = SettingRow::new(("own-key", n), name.clone()).control(control);
        let removes = still && !deaf && keys.is_some();
        if let Some(take_away) = take_away.filter(|_| removes) {
            row = row.quiet(
                Button::icon(("own-away", n), Sign::Close, "Remove its shortcut")
                    .size(ButtonSize::Small)
                    .on_press(take_away),
            );
        }
        let said = match gives {
            Some(gives) => match &gives.no {
                Some(No::Has(has)) => {
                    let keys = shown_everywhere(&gives.own.keys);
                    Some(match has {
                        Has::Own(had) => format!("{keys} opens {had}."),
                        Has::Window(_, name) => format!("{keys} is “{name}” in Zephium."),
                    })
                }
                _ => {
                    Some("Other apps won’t get this shortcut while Zephium is running.".to_owned())
                }
            },
            None if deaf && n == 0 => {
                Some("This copy of Zephium doesn’t listen for shortcuts in other apps.".to_owned())
            }
            None => match (stands, &keys) {
                (Key::Gone, _) => Some("It isn’t there any more. Its shortcut is free.".to_owned()),
                // Whether they get here can only be known from a press.
                (Key::Waiting, Some(keys)) => Some(format!("Press {keys} to try it.")),
                (Key::Proven, _) => Some("Works".to_owned()),
                _ => Some(kind(&own).to_owned()).filter(|kind| !kind.is_empty()),
            },
        };
        if let Some(said) = said {
            row = row.about(said);
        }
        let error = match gives.and_then(|gives| gives.no.as_ref()) {
            Some(No::Never(why)) => Some(*why),
            Some(No::Refused) => Some(launcher::REFUSED),
            _ if stands == Key::Refused && still => Some(launcher::REFUSED),
            _ if n == 0 && launcher::unsaved(cx) => {
                Some("The shortcuts couldn’t be saved. They last until Zephium quits.")
            }
            _ => None,
        };
        (
            format!(
                "{name} shortcut keyboard key launcher over any app everywhere global hotkey {}",
                keys.unwrap_or_default()
            ),
            row.error(error).into_any_element(),
        )
    }
}

#[cfg(test)]
impl Shell {
    /// Waits for the key of something, as a press on its plate does.
    pub(in crate::shell) fn give_everywhere(
        &mut self,
        of: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = OwnKey {
            keys: String::new(),
            of: of.to_owned(),
            name: "Tasks".to_owned(),
            url: None,
            whose: None,
            gone: false,
        };
        self.listen_everywhere(own, window, cx);
    }

    pub(in crate::shell) fn hear_everywhere(&mut self, keys: &str, cx: &mut Context<Self>) {
        self.use_everywhere(keys.to_owned(), cx);
    }
}

/// However choosing ends, with the others still held down, every other app
/// has all of its keys again.
#[test]
fn settings_that_are_left_give_everything_back() -> anyhow::Result<()> {
    use crate::launcher::{lent, pretend};
    crate::shell::bench::run(|b| {
        b.cx.update(|cx| drop(pretend(cx, Vec::new(), |_, _| {})));
        b.update(|s, _, cx| s.show_settings(Group::Keys, cx))?;
        b.settle(|_| true, |s| s.everyday.view.is_some())?;
        const SMALL: f32 = 200.;
        let small = gpui::px(SMALL);
        let other =
            b.cx.open_window(gpui::size(small, small), |_, cx| cx.new(|_| gpui::Empty))?;
        let held = gpui::Modifiers {
            platform: true,
            alt: true,
            ..Default::default()
        };
        for end in ["another app", "escape", "given", "group", "place"] {
            let own = b.window;
            b.cx.update_window(own, |_, w, _| w.activate_window())?;
            b.cx.run_until_parked();
            b.update(|s, w, cx| {
                s.show_settings(Group::Keys, cx);
                s.give_everywhere("do:tool.tasks", w, cx);
                s.hold_everywhere(&held, cx);
                assert_eq!(lent(cx) > 40, cfg!(target_os = "macos"), "{end}");
            })?;
            match end {
                "another app" => {
                    b.cx.update_window(other.into(), |_, w, _| w.activate_window())?
                }
                "escape" => b.update(|s, _, cx| assert!(s.settings_escape(cx)))?,
                "given" => b.update(|s, _, cx| s.hear_everywhere("Ctrl+Alt+S", cx))?,
                "group" => b.update(|s, _, cx| s.show_settings(Group::Look, cx))?,
                _ => b.update(|s, _, cx| s.show_panel(None, cx))?,
            }
            b.cx.run_until_parked();
            b.update(|s, _, cx| {
                assert_eq!(lent(cx), 0, "{end}");
                assert!(s.everyday.settings.gives.is_none(), "{end}");
            })?;
        }
        Ok(())
    })
}

/// From the button in Settings to the launcher over another app. No key is
/// asked of the system.
#[test]
fn a_key_chosen_in_settings_opens_the_launcher() -> anyhow::Result<()> {
    use crate::launcher::{made_panel, pretend, stands, To};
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
        // What the row offers is somewhere at its right.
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
                // A plate only waits for keys, and is left again.
                b.update(|s, _, cx| s.settings_escape(cx))?;
                if b.update(|_, _, cx| stands(own_keys::LAUNCHER, cx) == Key::Waiting)? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        b.update(|s, _, cx| s.show_settings(Group::Keys, cx))?;
        b.settle(|_| true, |s| s.everyday.view.is_some())?;
        draw(b)?;
        b.update(|s, w, cx| s.find_setting("launcher over any app", w, cx))?;
        draw(b)?;
        // Nothing listens: it offers no key, and one that is there isn't said
        // to work.
        assert!(!press(b)?);
        b.update(|_, _, cx| assert_eq!(stands(own_keys::LAUNCHER, cx), Key::Deaf))?;
        let panel = made_panel();
        let keys = b.cx.update(|cx| {
            let panel = panel.clone();
            pretend(cx, Vec::new(), move |own, cx| {
                assert_eq!(To::of(own), Some(To::Start));
                panel.toggle(cx);
            })
        });
        draw(b)?;
        assert!(press(b)?);
        let now = |b: &mut crate::shell::bench::Bench| {
            b.update(|_, _, cx| stands(own_keys::LAUNCHER, cx))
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
