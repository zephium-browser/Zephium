//! Giving a key and using it. No key is asked of the system.

use zephium_host::own_keys::{OwnKey, CLIPBOARD};

use super::*;
use crate::launcher::{all_keys, key_of, opens_with, pretend, To};

fn held(command: bool, shift: bool, alt: bool) -> gpui::Modifiers {
    gpui::Modifiers {
        platform: command && cfg!(target_os = "macos"),
        control: command && !cfg!(target_os = "macos"),
        shift,
        alt,
        ..Default::default()
    }
}

impl Shots {
    /// Others are held down, or let go.
    fn hold(&mut self, held: gpui::Modifiers) -> anyhow::Result<()> {
        let event = gpui::PlatformInput::ModifiersChanged(gpui::ModifiersChangedEvent {
            modifiers: held,
            capslock: Default::default(),
        });
        self.cx.update_window(self.window, |_, w, cx| {
            w.dispatch_event(event, cx);
        })?;
        Ok(())
    }

    fn strike(&mut self, held: gpui::Modifiers, key: &str) -> anyhow::Result<()> {
        self.hold(held)?;
        self.frame()?;
        let stroke = Keystroke {
            key: key.into(),
            modifiers: held,
            ..Default::default()
        };
        self.cx.update_window(self.window, |_, w, cx| {
            w.dispatch_keystroke(stroke, cx);
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    /// Finds it, and goes to giving it a key.
    fn begin_giving(&mut self, words: &str) -> anyhow::Result<()> {
        self.words(words)?;
        self.press("tab")?;
        self.types("shortcut")?;
        self.press("enter")?;
        self.frame()?;
        Ok(())
    }

    fn table(&mut self) -> Vec<OwnKey> {
        let all = self.cx.update(|cx| all_keys(cx));
        all.into_iter().map(|(own, _)| own).collect()
    }
}

fn copied_has(keys: &str) -> OwnKey {
    OwnKey {
        keys: opens_with(keys),
        of: CLIPBOARD.into(),
        name: "Clipboard".into(),
        url: None,
        whose: None,
        gone: false,
    }
}

const TAKEN: &str = if cfg!(target_os = "macos") {
    "Cmd+Shift+R"
} else {
    "Ctrl+Shift+R"
};

/// The next press is the key, a taken one is said and only moves when it is
/// asked, and the launcher stays where it is.
#[test]
fn the_next_press_is_the_key() -> anyhow::Result<()> {
    let none = PathBuf::new();
    let made = Made::new(&none, false, false);
    let mut shots = stage(Appearance::Dark, &none, made, none.clone(), String::new())?;
    shots.cx.update(|cx| {
        let _ = pretend(cx, vec![copied_has(TAKEN)], |_, _| {});
    });
    shots.begin_giving("trip")?;
    let (launcher, cx) = (shots.launcher.clone(), held(true, false, true));
    assert!(shots.cx.update(|cx| launcher.read(cx).gives.is_some()));
    // Escape leaves everything as it is.
    shots.press("escape")?;
    assert!(shots.cx.update(|cx| launcher.read(cx).gives.is_none()));
    assert_eq!(shots.table().len(), 1);
    shots.begin_giving("trip")?;
    shots.strike(held(false, false, false), "s")?;
    shots.strike(held(true, false, false), "c")?;
    shots.strike(held(true, true, false), "r")?;
    assert!(shots.cx.update(|cx| launcher.read(cx).gives.is_some()));
    assert_eq!(shots.table(), [copied_has(TAKEN)]);
    shots.strike(cx, "s")?;
    let given = shots.table();
    assert_eq!(given.len(), 2);
    assert!(given[1].of.starts_with("room:"), "{given:?}");
    // It is back at the row that has it now.
    let chosen = shots.cx.update(|cx| {
        let launcher = launcher.read(cx);
        assert!(launcher.gives.is_none() && launcher.with.is_none());
        assert_eq!(launcher.typed, "trip");
        launcher.chosen().and_then(|found| found.key.clone())
    });
    assert_eq!(chosen.as_deref(), Some(given[1].of.as_str()));
    assert!(shots.cx.update(|cx| key_of(&given[1].of, cx).is_some()));
    // And another thing takes the first one's, once that is said yes to.
    shots.hold(held(false, false, false))?;
    shots.begin_giving("soup")?;
    shots.strike(held(true, true, false), "r")?;
    shots.hold(held(false, false, false))?;
    shots.press("enter")?;
    let moved = shots.table();
    assert_eq!(moved.len(), 2);
    assert!(!moved.iter().any(|own| own.of == CLIPBOARD), "{moved:?}");
    Ok(())
}

/// A key leads right to its place, and from there away again.
#[test]
fn a_key_leads_right_to_its_place() -> anyhow::Result<()> {
    let none = PathBuf::new();
    let made = Made::new(&none, false, false);
    let mut shots = stage(Appearance::Dark, &none, made, none.clone(), String::new())?;
    let (launcher, window) = (shots.launcher.clone(), shots.window);
    let mut go = |to: To| {
        let went = shots.cx.update_window(window, |_, w, cx| {
            launcher.update(cx, |launcher, cx| launcher.go_to(&to, w, cx))
        });
        shots.cx.run_until_parked();
        went.unwrap()
    };
    let all = [
        To::Notes,
        To::NewNote,
        To::Tasks,
        To::NewTask,
        To::Ask,
        To::Command("zoom"),
        To::Command("spelling"),
        To::Notes,
    ];
    for to in all {
        assert!(go(to.clone()), "{to:?}");
        assert!(!go(to.clone()), "{to:?} is there");
    }
    // Return on a new task that has no words ticks nothing.
    assert!(go(To::NewTask));
    let many = shots.made.mind().now.tasks.len();
    shots.press("enter")?;
    shots.cx.run_until_parked();
    assert_eq!(shots.made.mind().now.tasks.len(), many);
    Ok(())
}

#[test]
#[ignore = "draws pictures to look at"]
fn giving() -> anyhow::Result<()> {
    let asked = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_default());
    let (dir, desk) = (asked("ZEPHIUM_PICTURES"), asked("ZEPHIUM_DESK"));
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    let only = std::env::var("ZEPHIUM_LOOK").unwrap_or_default();
    for (word, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        if !word.contains(only.as_str()) {
            continue;
        }
        let made = Made::new(&desk, false, false);
        let mut shots = stage(look, &desk, made, dir.clone(), format!("{word}-keys"))?;
        shots.cx.update(|cx| {
            let _ = pretend(cx, vec![copied_has(TAKEN)], |_, _| {});
        });
        shots.words("trip")?;
        shots.press("tab")?;
        shots.take("a-more")?;
        shots.types("shortcut")?;
        shots.press("enter")?;
        shots.take("b-give")?;
        shots.hold(held(true, false, true))?;
        shots.take("b-held")?;
        shots.strike(held(true, true, false), "r")?;
        shots.hold(held(false, false, false))?;
        shots.take("c-taken")?;
        shots.strike(held(true, false, false), "c")?;
        shots.hold(held(false, false, false))?;
        shots.take("c-never")?;
        shots.strike(held(true, false, true), "s")?;
        shots.hold(held(false, false, false))?;
        shots.take("d-given")?;
        shots.words("")?;
        shots.begin_giving("music")?;
        shots.strike(held(true, false, true), "m")?;
        shots.hold(held(false, false, false))?;
        shots.words("")?;
        shots.take("e-start")?;
        shots.words("clip")?;
        shots.take("e-clip")?;
        for (name, to) in [
            ("f-ask", To::Ask),
            ("f-task", To::NewTask),
            ("f-gone", To::Gone("Music".into())),
        ] {
            shots.words("")?;
            let (launcher, window) = (shots.launcher.clone(), shots.window);
            shots.cx.update_window(window, |_, w, cx| {
                launcher.update(cx, |launcher, cx| launcher.go_to(&to, w, cx))
            })?;
            shots.take(name)?;
        }
    }
    Ok(())
}

/// Two keys are given, and used from another app.
#[test]
#[ignore = "draws pictures to look at"]
fn film() -> anyhow::Result<()> {
    const TICK: std::time::Duration = std::time::Duration::from_nanos(16_666_667);
    let asked = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_default());
    let (dir, desk) = (asked("ZEPHIUM_PICTURES"), asked("ZEPHIUM_DESK"));
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    let only = std::env::var("ZEPHIUM_LOOK").unwrap_or_default();
    for (word, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        if !word.contains(only.as_str()) {
            continue;
        }
        let own = dir.join(format!("{word}-keys"));
        std::fs::create_dir(&own)?;
        let clips = desk.clone();
        let made = Made::new(&desk, false, false);
        let mut shots = staged(look, &desk, made, own, "f".into(), move |cx| {
            made::clips(&clips, true, cx);
            zephium_ui::theme::set_caret_live(false, cx);
            let _ = pretend(cx, vec![], |_, _| {});
        })?;
        let mut n = 0;
        let mut run = |shots: &mut Shots, many: usize| -> anyhow::Result<()> {
            // Half the frames are kept, and what rests is only copied.
            for i in 0..many / 2 {
                if i > 12 {
                    let of = |n| shots.dir.join(format!("{}-{n:04}.png", shots.name));
                    std::fs::copy(of(n - 1), of(n))?;
                    n += 1;
                    continue;
                }
                shots.cx.advance_clock(TICK * 2);
                shots.cx.run_until_parked();
                std::thread::sleep(std::time::Duration::from_millis(2));
                shots
                    .cx
                    .update_window(shots.window, |_, w, _| w.refresh())?;
                shots.frame()?;
                shots.save(&format!("{n:04}"))?;
                n += 1;
            }
            Ok(())
        };
        let none = held(false, false, false);
        let typed =
            |shots: &mut Shots,
             words: &str,
             run: &mut dyn FnMut(&mut Shots, usize) -> anyhow::Result<()>| {
                for c in words.chars() {
                    shots.press(&c.to_string())?;
                    run(shots, 6)?;
                }
                anyhow::Ok(())
            };
        run(&mut shots, 40)?;
        for (words, with, key) in [
            ("clipb", held(true, true, false), "r"),
            ("new task", held(true, false, true), "t"),
        ] {
            typed(&mut shots, words, &mut run)?;
            run(&mut shots, 25)?;
            shots.press("tab")?;
            run(&mut shots, 30)?;
            typed(&mut shots, "shortcut", &mut run)?;
            run(&mut shots, 15)?;
            shots.press("enter")?;
            run(&mut shots, 45)?;
            shots.hold(with)?;
            run(&mut shots, 25)?;
            shots.strike(with, key)?;
            run(&mut shots, 12)?;
            shots.hold(none)?;
            run(&mut shots, 70)?;
            for _ in 0..3 {
                shots.press("escape")?;
            }
            run(&mut shots, 20)?;
        }
        for (to, with, key) in [
            (To::Copied, held(true, true, false), "r"),
            (To::NewTask, held(true, false, true), "t"),
        ] {
            shots.part.set(Some(px(0.)));
            run(&mut shots, 45)?;
            let keys = crate::shell::places::keyboard::caps(&with, "");
            shots.pressed.replace(keys);
            run(&mut shots, 14)?;
            let all = shots.table();
            let given = all.iter().find(|own| To::of(own).as_ref() == Some(&to));
            let given = given.map(|own| own.keys.clone()).unwrap_or_default();
            assert!(given.to_lowercase().ends_with(key));
            let keys = crate::shell::places::keyboard::shown_everywhere(&given);
            shots.pressed.replace(keys);
            let (launcher, window) = (shots.launcher.clone(), shots.window);
            shots.cx.update_window(window, |_, w, cx| {
                launcher.update(cx, |launcher, cx| launcher.go_to(&to, w, cx))
            })?;
            shots.part.set(None);
            run(&mut shots, 22)?;
            shots.pressed.take();
            run(&mut shots, 60)?;
            if to == To::NewTask {
                typed(&mut shots, "Call the harbour tomorrow", &mut run)?;
                run(&mut shots, 20)?;
                shots.press("enter")?;
                run(&mut shots, 60)?;
            }
        }
    }
    Ok(())
}
