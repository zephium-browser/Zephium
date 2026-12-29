//! What the table of keys must never do. No key is asked of the system.

use std::cell::Cell;
use std::sync::{Arc, Mutex};

use super::*;
use crate::launcher::Launcher;

const HELD: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

fn own(of: &str, keys: &str) -> OwnKey {
    let keys = keys.replace("Mod", HELD);
    OwnKey {
        keys: Accelerator::parse(&keys, Platform::CURRENT)
            .map_or(keys, |keys| keys.format(Platform::CURRENT)),
        of: of.to_owned(),
        name: of.to_owned(),
        url: None,
        whose: None,
        gone: false,
    }
}

type Saved = Arc<Mutex<Vec<OwnKey>>>;
type Opened = Rc<RefCell<Vec<String>>>;

/// Another program keeps Alt with K. Each key that is held counts.
fn table(cx: &mut gpui::TestAppContext) -> (Saved, Opened, Rc<Cell<i32>>, impl Fn(&str) + use<>) {
    table_with(cx, Rc::new(|_| true))
}

fn table_with(
    cx: &mut gpui::TestAppContext,
    holds: Holds,
) -> (Saved, Opened, Rc<Cell<i32>>, impl Fn(&str) + use<>) {
    struct Counts(Rc<Cell<i32>>);
    impl Drop for Counts {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }
    let (saved, opened, many) = (
        Saved::default(),
        Opened::default(),
        Rc::<Cell<i32>>::default(),
    );
    let (save, open, count) = (saved.clone(), opened.clone(), many.clone());
    let take: Take = Box::new(move |keys| {
        if keys.alt && keys.key.token() == "K" {
            return None;
        }
        count.set(count.get() + 1);
        Some(Taken {
            id: number(keys),
            _key: Box::new(Counts(count.clone())),
        })
    });
    let pressed = cx.update(|cx| {
        let save = move |all: &[OwnKey]| {
            *save.lock().unwrap() = all.to_vec();
            true
        };
        let there: There = Rc::new(|_, _| Task::ready(None));
        listen(take, holds, Vec::new(), save, there, cx, move |own, _| {
            open.borrow_mut().push(own.of.clone());
        })
    });
    let press = move |keys: &str| {
        let keys = keys.replace("Mod", HELD);
        let keys = Accelerator::parse(&keys, Platform::CURRENT).unwrap();
        pressed.try_send(number(&keys)).unwrap();
    };
    (saved, opened, many, press)
}

#[gpui::test]
fn a_key_opens_one_thing_and_moves_only_when_asked(cx: &mut gpui::TestAppContext) {
    let (saved, opened, many, press) = table(cx);
    let (one, two) = (own("app:one", "Mod+Alt+S"), own("app:two", "Mod+Alt+S"));
    cx.update(|cx| {
        assert_eq!(try_give(one.clone(), &[], cx), Ok(()));
        let has = No::Has(Has::Own(one.name.clone()));
        assert_eq!(try_give(two.clone(), &[], cx), Err(has));
        assert_eq!(all(cx).len(), 1);
    });
    press("Mod+Alt+S");
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), ["app:one"]);
    cx.update(|cx| {
        assert_eq!(stands("app:one", cx), Stands::Proven);
        assert!(give(two.clone(), cx));
        assert_eq!(stands("app:one", cx), Stands::Without);
        // Another key for the same thing gives the first one back.
        assert_eq!(try_give(own("app:two", "Mod+Alt+D"), &[], cx), Ok(()));
        assert_eq!(all(cx).len(), 1);
    });
    assert_eq!(many.get(), 1);
    press("Mod+Alt+S");
    cx.run_until_parked();
    press("Mod+Alt+D");
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), ["app:one", "app:two"]);
    assert_eq!(*saved.lock().unwrap(), [own("app:two", "Mod+Alt+D")]);
    cx.update(|cx| take_away("app:two", cx));
    cx.run_until_parked();
    assert_eq!(many.get(), 0);
    assert!(saved.lock().unwrap().is_empty());
}

#[cfg(windows)]
#[gpui::test]
fn disabling_waits_for_the_latest_table_to_reach_the_writer(cx: &mut gpui::TestAppContext) {
    use zephium_host::own_keys::LAUNCHER;
    let (saved, _, _, _press) = table(cx);
    let stopped = Rc::new(Cell::new(false));
    let done = stopped.clone();
    cx.update(|cx| {
        when_disabled(cx, move |_| done.set(true));
        assert!(give(own("other", "Mod+Alt+J"), cx));
        assert!(!saving(cx));
        take_away("other", cx);
    });
    cx.run_until_parked();
    assert!(!stopped.get());
    cx.update(|cx| {
        assert!(give(own(LAUNCHER, "Mod+Alt+L"), cx));
        take_away(LAUNCHER, cx);
        assert!(!enabled(cx) && saving(cx));
        assert!(give(own(LAUNCHER, "Mod+Alt+J"), cx));
    });
    cx.run_until_parked();
    assert!(!stopped.get());
    assert_eq!(saved.lock().unwrap().len(), 1);
    cx.update(|cx| take_away(LAUNCHER, cx));
    cx.run_until_parked();
    assert!(stopped.get() && saved.lock().unwrap().is_empty());
}

#[gpui::test]
fn what_is_needed_everywhere_is_never_given(cx: &mut gpui::TestAppContext) {
    let (_, _, many, _) = table(cx);
    cx.update(|cx| {
        for keys in ["S", "Shift+S", "Enter", "Tab", "Space", "Escape", "Mod+C"] {
            let no = try_give(own("app:one", keys), &[], cx);
            assert!(matches!(no, Err(No::Never(_))), "{keys} {no:?}");
        }
        // A refusal leaves the key it has.
        assert_eq!(try_give(own("app:one", "Mod+Alt+S"), &[], cx), Ok(()));
        let no = try_give(own("app:one", "Alt+K"), &[], cx);
        assert_eq!(no, Err(No::Refused));
        assert!(!give(own("app:one", "Alt+K"), cx));
        assert_eq!(all(cx)[0].0, own("app:one", "Mod+Alt+S"));
    });
    assert_eq!(many.get(), 1);
}

#[gpui::test]
fn a_key_of_the_windows_is_said_before_it_moves(cx: &mut gpui::TestAppContext) {
    let (..) = table(cx);
    let keymap = [KeymapEntry {
        id: "nav.hardReload".into(),
        title: String::new(),
        group: zephium_host::keymap::KeymapGroup::View,
        accelerator: Some(own("", "Mod+Shift+R").keys),
        default_accelerator: None,
        customizable: true,
        customized: false,
    }];
    cx.update(|cx| {
        let no = try_give(own("do:copied", "Mod+Shift+R"), &keymap, cx);
        assert!(matches!(no, Err(No::Has(Has::Window("nav.hardReload", _)))));
        assert_eq!(try_give(own("do:copied", "Mod+Shift+R"), &[], cx), Ok(()));
        let said = shown(&keymap[0].accelerator.clone().unwrap());
        assert_eq!(shown_with(&said, cx).unwrap().of, "do:copied");
    });
}

#[gpui::test]
fn the_key_of_what_is_gone_is_free(cx: &mut gpui::TestAppContext) {
    let (saved, opened, many, press) = table(cx);
    cx.update(|cx| {
        assert!(give(own("note:one", "Mod+Alt+S"), cx));
        found("note:one", false, cx);
        assert_eq!(stands("note:one", cx), Stands::Gone);
        assert!(key_of("note:one", cx).is_none());
    });
    assert_eq!(many.get(), 0);
    cx.update(|cx| {
        // It comes back, unless its key has something else to open by then.
        found("note:one", true, cx);
        assert_eq!(stands("note:one", cx), Stands::Taken);
        found("note:one", false, cx);
        assert_eq!(try_give(own("app:two", "Mod+Alt+S"), &[], cx), Ok(()));
        found("note:one", true, cx);
        assert_eq!(stands("note:one", cx), Stands::Gone);
    });
    press("Mod+Alt+S");
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), ["app:two"]);
    assert!(saved.lock().unwrap().iter().any(|own| own.gone));
}

#[gpui::test]
fn while_a_key_is_given_none_opens_anything(cx: &mut gpui::TestAppContext) {
    let (_, opened, many, press) = table(cx);
    let heard = Opened::default();
    let told = heard.clone();
    let hearing = cx.update(|cx| {
        assert!(give(own("app:one", "Mod+Alt+S"), cx));
        let told = move |keys, _: &mut App| told.borrow_mut().push(keys);
        let hearing = hear(told, cx).unwrap();
        hearing.hold([cfg!(target_os = "macos"), false, true, false], cx);
        hearing
    });
    press("Mod+Alt+S");
    cx.run_until_parked();
    assert!(opened.borrow().is_empty());
    assert_eq!(*heard.borrow(), [own("", "Mod+Alt+S").keys]);
    if cfg!(target_os = "macos") {
        // Those of other programs come here for this moment only.
        assert!(many.get() > 40);
        press("Mod+Alt+D");
        cx.run_until_parked();
        assert_eq!(heard.borrow().last(), Some(&own("", "Mod+Alt+D").keys));
    }
    drop(hearing);
    assert_eq!(many.get(), 1);
    press("Mod+Alt+S");
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), ["app:one"]);
}

/// A combination that stayed with us would do nothing in any other app.
#[cfg(target_os = "macos")]
#[gpui::test]
fn what_was_borrowed_goes_back_in_every_case(cx: &mut gpui::TestAppContext) {
    const HOLD: Together = [true, false, true, false];
    let really = Rc::new(Cell::new(true));
    let holds = really.clone();
    let (_, _, many, _) = table_with(cx, Rc::new(move |held| held == HOLD && holds.get()));
    let second = |cx: &mut gpui::TestAppContext, many: u64| {
        cx.executor().advance_clock(Duration::from_secs(many));
        cx.run_until_parked();
    };
    let hearing = cx.update(|cx| hear(|_, _| {}, cx).unwrap());
    let hold = |cx: &mut gpui::TestAppContext, held| cx.update(|cx| hearing.hold(held, cx));
    hold(cx, HOLD);
    assert!(many.get() > 40);
    second(cx, 1);
    assert!(many.get() > 40, "they are still held");
    // Let go where we aren't told: another app, a dark or a locked screen.
    really.set(false);
    second(cx, 1);
    assert_eq!(many.get(), 0);
    // The system goes on saying that they are held.
    really.set(true);
    hold(cx, HOLD);
    assert!(many.get() > 40, "held again, they are borrowed again");
    second(cx, 11);
    assert_eq!(many.get(), 0);
    hold(cx, HOLD);
    hold(cx, [false; 4]);
    assert_eq!(many.get(), 0);
    hold(cx, HOLD);
    cx.update(|cx| assert!(give(own("app:one", "Mod+Alt+S"), cx)));
    assert_eq!(many.get(), 1, "only the one that was given");
    hold(cx, HOLD);
    drop(hearing);
    assert_eq!(many.get(), 1);
}

#[gpui::test]
fn that_it_works_is_said_for_a_moment_once_it_is_seen(cx: &mut gpui::TestAppContext) {
    let (_, _, _, press) = table(cx);
    cx.update(|cx| assert!(give(own("app:one", "Mod+Alt+S"), cx)));
    press("Mod+Alt+S");
    let later = |cx: &mut gpui::TestAppContext| {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(4));
        cx.run_until_parked();
        cx.update(|cx| stands("app:one", cx))
    };
    assert_eq!(later(cx), Stands::Proven, "nobody saw it yet");
    cx.update(seen_to_work);
    assert_eq!(later(cx), Stands::Taken);
}

type Does<'a> = &'a dyn Fn(&mut Launcher, &mut gpui::Window, &mut gpui::Context<Launcher>);

/// However giving ends in the launcher, with the others still held down.
#[gpui::test]
fn a_launcher_that_is_left_gives_everything_back(cx: &mut gpui::TestAppContext) {
    let keys = cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(zephium_ui::Appearance::Dark, cx);
        pretend(cx, Vec::new(), |_, _| {})
    });
    let other = cx.add_window(|_, _| gpui::Empty);
    for end in ["another app", "closed", "escape", "given", "another place"] {
        let panel = crate::launcher::made_panel();
        cx.update(|cx| panel.toggle(cx));
        cx.run_until_parked();
        let (window, launcher) = (panel.window().unwrap(), panel.launcher().unwrap());
        let on = |cx: &mut gpui::TestAppContext, does: Does| {
            let done = window.update(cx, |_, window, cx| {
                launcher.update(cx, |launcher, cx| does(launcher, window, cx))
            });
            done.unwrap();
        };
        window
            .update(cx, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        let held = gpui::Modifiers {
            platform: true,
            alt: true,
            ..Default::default()
        };
        on(cx, &|launcher, window, cx| {
            launcher.begin_giving(own(end, ""), window, cx);
            launcher.hold(&held, cx);
        });
        let many = cx.update(|cx| lent(cx));
        assert_eq!(many > 40, cfg!(target_os = "macos"), "{end}");
        match end {
            "another app" => other
                .update(cx, |_, window, _| window.activate_window())
                .unwrap(),
            "closed" => cx.update(|cx| panel.put_away(cx)),
            "escape" => on(cx, &|launcher, window, cx| {
                let escape = gpui::Keystroke::parse("escape").unwrap();
                assert!(launcher.key_give(&escape, window, cx));
            }),
            // On a PC the ear hears it, and that one is the system's.
            "given" if cfg!(target_os = "macos") => keys(&own("", "Mod+Alt+S").keys),
            _ => on(cx, &|launcher, window, cx| {
                assert!(launcher.go_to(&crate::launcher::To::Copied, window, cx));
            }),
        }
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(lent(cx), 0, "{end}");
            assert!(keys_are_free(cx), "{end}");
            panel.put_away(cx);
        });
        cx.run_until_parked();
    }
}

/// Nobody hears them any more, so each opens what it is for.
fn keys_are_free(cx: &App) -> bool {
    keys(cx).unwrap().hears.upgrade().is_none()
}
