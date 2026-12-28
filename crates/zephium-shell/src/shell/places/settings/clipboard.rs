//! What of the clipboard is kept: whether, how long, how much, from which apps
//! never.

use zephium_host::clipboard::{is_for_passwords, Stand, ALWAYS, DAYS, ROOMS};
use zephium_system::clipboard::May;
use zephium_system::Allows;

use super::*;
use crate::clips::Clips;
use crate::launcher::{said_days, said_size};

impl Shell {
    /// Draws it again when what was asked for was done.
    fn after_clips(&mut self, done: gpui::Task<bool>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                if !done {
                    this.notice("That didn’t work. Try again in a moment.", cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn clipboard_rows(&mut self, cx: &mut Context<Self>) -> Vec<Row> {
        let Some(clips) = Clips::of(cx).filter(|_| !self.store.link.private) else {
            return Vec::new();
        };
        let (stand, rules) = (clips.stand(), clips.rules());
        let on = stand != Stand::Off;
        let about: SharedString = match (stand, clips.may()) {
            (Stand::Shut(why), _) => why.into(),
            (Stand::On, May::AskAlways | May::Never) => {
                "macOS doesn’t let Zephium read what you copy, so nothing is kept.".into()
            }
            _ if clips.is_passing() => {
                "Kept encrypted on this computer until you quit Zephium, and pictures are found by their words. Never what an app marks as secret, what comes from the system’s password apps or what you copy in a private window.".into()
            }
            _ => {
                "Kept encrypted on this computer only, and pictures are found by their words. Never what an app marks as secret, what comes from the system’s password apps or what you copy in a private window.".into()
            }
        };
        let switch = Switch::new("clipboard-switch", "Keep what you copy", on).on_change({
            let shell = cx.weak_entity();
            move |on, window, cx| {
                let _ = shell.update(cx, |this, cx| {
                    let Some(clips) = Clips::of(cx) else { return };
                    if on {
                        let done = clips.turn_on(clips.rules().days, cx);
                        this.after_clips(done, cx);
                        return;
                    }
                    let ask = "Stop keeping what you copy? What was kept until now is removed.";
                    this.confirm_change(
                        window,
                        ask.into(),
                        "Turn off",
                        |this, cx| {
                            if let Some(clips) = Clips::of(cx) {
                                let done = clips.turn_off(cx);
                                this.after_clips(done, cx);
                            }
                        },
                        cx,
                    );
                });
            }
        });
        let blocked = stand == Stand::On && matches!(clips.may(), May::AskAlways | May::Never);
        let control = div()
            .flex()
            .items_center()
            .gap(space::s8())
            .when(matches!(stand, Stand::Shut(_)), |el| {
                el.child(Button::new("clipboard-again", "Try again").on_press(act(
                    cx,
                    |this, _, cx| {
                        if let Some(clips) = Clips::of(cx) {
                            let done = clips.try_again(cx);
                            this.after_clips(done, cx);
                        }
                    },
                )))
            })
            .when(blocked, |el| {
                el.child(
                    Button::new("clipboard-allow", "Allow it there")
                        .on_press(|_, _| zephium_system::open_allows(Allows::Clipboard)),
                )
            })
            .child(switch);
        let mut rows: Vec<Row> = vec![(
            "clipboard history copy copied paste keep launcher".into(),
            SettingRow::new("clipboard-kept", "Keep what you copy")
                .about(about)
                .control(control)
                .into_any_element(),
        )];
        if !on {
            return rows;
        }
        if !clips.is_passing() {
            let items = DAYS.into_iter().map(|days| {
                let item = MenuItem::new(("clipboard-for", days as usize), said_days(days));
                let item = item.on_press(act(cx, move |this, _, cx| {
                    if let Some(clips) = Clips::of(cx) {
                        let done = clips.change(cx, move |kept| kept.keep_for(days));
                        this.after_clips(done, cx);
                    }
                }));
                if days == rules.days {
                    item.ticked()
                } else {
                    item
                }
            });
            let menu = Menu::new("clipboard-days-menu", size::kept()).group(items.collect());
            let name = said_days(rules.days);
            let button = move |open, press: zephium_ui::parts::Handler| {
                MenuButton::new("clipboard-days-value", name.clone())
                    .open(open)
                    .on_press(move |window, cx| press(window, cx))
            };
            rows.push((
                "clipboard history how long days keep".into(),
                SettingRow::new("clipboard-days", "Keep it for")
                    .about(if rules.days == ALWAYS {
                        "When its room is full, the oldest goes first. What you pin stays."
                    } else {
                        "What you pin stays longer."
                    })
                    .control(
                        Opens::new("clipboard-days-open", button, Body::Menu(menu))
                            .anchor(gpui::Anchor::TopRight),
                    )
                    .into_any_element(),
            ));
        }
        if let Some(count) = clips.count(cx) {
            self.after_clips(count, cx);
        }
        let items = ROOMS.into_iter().map(|room| {
            let item = MenuItem::new(("clipboard-room-of", room as usize), said_room(room));
            let item = item.on_press(act(cx, move |this, _, cx| {
                if let Some(clips) = Clips::of(cx) {
                    let done = clips.change(cx, move |kept| kept.room_for(room));
                    this.after_clips(done, cx);
                }
            }));
            if room == rules.room {
                item.ticked()
            } else {
                item
            }
        });
        let menu = Menu::new("clipboard-room-menu", size::kept()).group(items.collect());
        let name = said_room(rules.room);
        let button = move |open, press: zephium_ui::parts::Handler| {
            MenuButton::new("clipboard-room-value", name.clone())
                .open(open)
                .on_press(move |window, cx| press(window, cx))
        };
        let used = match clips.counted() {
            Some((0, _)) => "Nothing is kept yet.".to_owned(),
            Some((1, bytes)) => format!("One thing is kept now, {}.", said_size(bytes)),
            Some((many, bytes)) => format!("{many} things are kept now, {}.", said_size(bytes)),
            // It is counted in a moment.
            None => String::new(),
        };
        rows.push((
            "clipboard history room size storage disk space gigabytes".into(),
            SettingRow::new("clipboard-room", "Room for it")
                .about(used)
                .control(
                    Opens::new("clipboard-room-open", button, Body::Menu(menu))
                        .anchor(gpui::Anchor::TopRight),
                )
                .into_any_element(),
        ));
        if cfg!(target_os = "macos") {
            let may = clips.may_paste();
            let row = SettingRow::new("clipboard-pastes", "Paste into the app you came from").about(
                if may {
                    "Zephium presses ⌘V for you, only when you choose something in the launcher."
                } else {
                    "macOS has to allow it under Accessibility. Until then what you choose is copied, and you press ⌘V."
                },
            );
            let row = if may {
                row.control(
                    Glyph::new(Sign::Tick)
                        .size(size::icon_m())
                        .color(cx.look().ink.secondary),
                )
            } else {
                row.control(
                    Button::new("clipboard-keys", "Allow it there")
                        .on_press(|_, _| zephium_system::open_allows(Allows::Keys)),
                )
            };
            rows.push((
                "clipboard paste accessibility keys".into(),
                row.into_any_element(),
            ));
        }
        // Those for passwords can’t be allowed, so there is nothing to choose.
        let never = rules.never.iter().filter(|(id, _)| !is_for_passwords(id));
        for (n, (app, name)) in never.enumerate() {
            let (id, called) = (app.clone(), name.clone());
            let row = SettingRow::new(("clipboard-never", n), format!("Never from {name}"))
                .control(
                    Button::new(("clipboard-let", n), "Allow")
                        .kind(ButtonKind::Bare)
                        .on_press(act(cx, move |this, _, cx| {
                            if let Some(clips) = Clips::of(cx) {
                                let app = (id.clone(), called.clone());
                                let done =
                                    clips.change(cx, move |kept| kept.never_from(app, false));
                                this.after_clips(done, cx);
                            }
                        })),
                );
            rows.push((
                format!("clipboard never app {name}"),
                row.into_any_element(),
            ));
        }
        rows.push((
            "clipboard history clear delete remove everything".into(),
            SettingRow::new("clipboard-clear", "What was copied until now")
                .about("This removes everything you copied, and its key, from this computer.")
                .control(Button::new("clipboard-clear-now", "Clear…").on_press(act(
                    cx,
                    |this, window, cx| {
                        let ask = "Clear everything you copied, what you pinned too?";
                        this.confirm_change(
                            window,
                            ask.into(),
                            "Clear",
                            |this, cx| {
                                if let Some(clips) = Clips::of(cx) {
                                    let done = clips.clear(cx);
                                    this.after_clips(done, cx);
                                }
                            },
                            cx,
                        );
                    },
                )))
                .into_any_element(),
        ));
        rows
    }
}

fn said_room(megabytes: u32) -> String {
    match megabytes {
        room if room < 1000 => format!("{room} MB"),
        room => format!("{} GB", room / 1000),
    }
}
