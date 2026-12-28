//! What a wrong key or an early press must never do.

use std::path::PathBuf;
use std::time::Duration;

use zephium_find::What;
use zephium_ui::Appearance;

use super::pictures::made::Made;
use super::pictures::{stage, Shots};
use super::{Deed, *};

/// One over a made-up person's things.
pub(crate) fn made_panel() -> Panel {
    let made = Made::new(&PathBuf::new(), false, false);
    let apps = zephium_system::Apps::within(Vec::new());
    let computer = Computer::new(apps, Vec::new, Arc::new(|_| Vec::new()));
    Panel::new(Rc::new(made), computer)
}

#[cfg(windows)]
#[gpui::test]
async fn opening_during_the_first_read_gets_the_same_apps(cx: &mut gpui::TestAppContext) {
    let cold = Computer::default();
    assert!(cold.apps.borrow().is_none() && cold.reading.borrow().is_none());
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("Paper Boat.exe"), "").unwrap();
    let computer = Rc::new(Computer::new(
        Apps::within(vec![folder.path().to_owned()]),
        Vec::new,
        Arc::new(|_| Vec::new()),
    ));
    let (warm, opened) = cx.update(|cx| (computer.read_again(cx), computer.read_again(cx)));
    assert!(opened.await);
    assert!(warm.await);
    assert_eq!(computer.installed.borrow()[0].name, "Paper Boat");
    assert!(!cx.update(|cx| computer.read_again(cx)).await);
}

/// Nothing that is always there moves, whatever is typed and found.
#[gpui::test]
fn the_line_and_the_foot_never_move(cx: &mut gpui::TestAppContext) {
    use zephium_ui::tokens::size;
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(Appearance::Dark, cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let made = Rc::new(Made::new(&PathBuf::new(), true, false));
        let apps = zephium_system::Apps::within(Vec::new());
        let computer = Rc::new(Computer::new(apps, Vec::new, Arc::new(|_| Vec::new())));
        let launcher = cx.new(|cx| {
            let mut launcher = Launcher::new(made, computer, window, cx);
            launcher.come(window, cx);
            launcher
        });
        gpui_component::Root::new(launcher, window, cx)
    });
    let whole = gpui::size(size::launcher(), size::launcher_high());
    cx.simulate_resize(whole);
    let stands = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let foot = cx.debug_bounds("launcher-foot").expect("a foot");
        assert_eq!(foot.bottom(), whole.height);
        foot
    };
    let foot = stands(cx);
    for c in "coast".chars().chain("zzqq".chars()) {
        cx.simulate_input(&c.to_string());
        assert_eq!(stands(cx), foot);
    }
    for key in ["escape", "cmd-shift-v", "escape"] {
        cx.simulate_keystrokes(key);
        assert_eq!(stands(cx), foot);
    }
}

fn asked() -> anyhow::Result<(Shots, Rc<RefCell<Vec<Deed>>>)> {
    let made = Made::new(&PathBuf::new(), true, false);
    let acts = made.acts.clone();
    let none = PathBuf::new();
    let mut shots = stage(Appearance::Dark, &none, made, none.clone(), String::new())?;
    shots.frame()?;
    Ok((shots, acts))
}

fn answers(acts: &RefCell<Vec<Deed>>) -> usize {
    let acts = acts.borrow();
    acts.iter()
        .filter(|a| matches!(a, Deed::Answer(..)))
        .count()
}

/// Return right after opening opens the first thing, and never says yes.
#[test]
fn an_answer_is_never_chosen_by_itself() -> anyhow::Result<()> {
    let (mut shots, acts) = asked()?;
    shots.cx.advance_clock(Duration::from_secs(2));
    for _ in 0..3 {
        shots.press("enter")?;
    }
    assert_eq!(answers(&acts), 0);
    Ok(())
}

/// Going to it and pressing Return says yes, but not in its first moment.
#[test]
fn a_new_question_takes_no_answer() -> anyhow::Result<()> {
    let (mut shots, acts) = asked()?;
    shots.press("up")?;
    shots.press("right")?;
    shots.press("right")?;
    shots.cx.advance_clock(Duration::from_millis(400));
    shots.press("enter")?;
    assert_eq!(answers(&acts), 0);
    shots.cx.advance_clock(Duration::from_millis(200));
    shots.press("enter")?;
    let last = acts.borrow().last().cloned();
    assert_eq!(last, Some(Deed::Answer("stop-1".into(), "Send it".into())));
    Ok(())
}

/// It comes back on screen when the words are gone, and is new again.
#[test]
fn a_question_that_came_back_is_new() -> anyhow::Result<()> {
    let (mut shots, acts) = asked()?;
    shots.cx.advance_clock(Duration::from_secs(2));
    shots.press("m")?;
    shots.press("escape")?;
    shots.press("up")?;
    shots.press("enter")?;
    assert_eq!(answers(&acts), 0);
    Ok(())
}

/// Words about one thing go to that thing, never to the web or the agent.
#[test]
fn words_about_a_note_go_into_it() -> anyhow::Result<()> {
    let (mut shots, acts) = asked()?;
    shots.words("what to pack")?;
    shots.press("tab")?;
    for key in ["a", "b", "cmd-n", "cmd-t", "enter"] {
        shots.press(key)?;
    }
    let acts = acts.borrow();
    let [Deed::With(of, Doing::Write(words))] = acts.as_slice() else {
        panic!("{acts:?}");
    };
    assert!(matches!(of.what, What::Note(_)));
    assert_eq!(words, "ab");
    Ok(())
}

/// What is still being composed keeps its own keys, and who listens to the
/// screen hears what is in front.
#[gpui::test]
fn a_composition_keeps_its_keys(cx: &mut gpui::TestAppContext) {
    use gpui::EntityInputHandler as _;
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(Appearance::Dark, cx);
    });
    let made = Rc::new(Made::new(&PathBuf::new(), false, false));
    let acts = made.acts.clone();
    let mut launcher = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let apps = zephium_system::Apps::within(Vec::new());
        let computer = Rc::new(Computer::new(apps, Vec::new, Arc::new(|_| Vec::new())));
        let view = cx.new(|cx| {
            let mut launcher = Launcher::new(made, computer, window, cx);
            launcher.come(window, cx);
            launcher
        });
        launcher = Some(view.clone());
        gpui_component::Root::new(view, window, cx)
    });
    let launcher = launcher.unwrap();
    cx.simulate_input("coast");
    let at = cx.update(|_, cx| launcher.read(cx).at);
    let done = acts.borrow().len();
    for key in ["down", "escape", "enter", "cmd-enter", "tab"] {
        // The system's own method takes these keys first; here they arrive.
        cx.update(|window, cx| {
            let input = launcher.read(cx).input.clone();
            input.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(None, "e", Some(1..1), window, cx);
                assert!(input.is_composing());
            });
        });
        cx.simulate_keystrokes(key);
        cx.update(|_, cx| {
            let launcher = launcher.read(cx);
            assert_eq!(launcher.at, at, "{key}");
            assert!(launcher.with.is_none() && launcher.typed.starts_with("coast"));
        });
        assert_eq!(acts.borrow().len(), done, "{key}");
    }
    for (words, front) in [("coast", None), ("zzqq", Some("Nothing fits these words."))] {
        cx.update(|window, cx| {
            launcher.update(cx, |this, cx| {
                this.write(words, window, cx);
                this.answer(cx);
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        cx.update(|_, cx| {
            let this = launcher.read(cx);
            let name = this.chosen().map(|found| found.name.clone());
            match front {
                Some(front) => assert!(name.is_some() || this.announcer.said() == front),
                None => assert!(this.announcer.said().starts_with(&name.unwrap())),
            }
        });
    }
}
