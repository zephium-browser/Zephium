//! What a wrong key or an early press must never do.

use std::cell::Cell;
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

/// The window gets its height only after a frame was drawn. In none of them
/// the row at the bottom is cut, whatever is typed first, and it is there with
/// the next one.
#[gpui::test]
fn the_row_at_the_bottom_is_never_cut(cx: &mut gpui::TestAppContext) {
    use zephium_ui::tokens::size;
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(Appearance::Dark, cx);
    });
    let firsts = ('a'..='z').chain('0'..='9').map(String::from);
    for typed in firsts.chain(["zzqq".to_owned()]) {
        let wants = Rc::new(Cell::new(None));
        let asks = wants.clone();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let made = Rc::new(Made::new(&PathBuf::new(), false, true));
            // Nothing to begin with, so it is as low as it gets.
            let apps = zephium_system::Apps::within(Vec::new());
            let computer = Computer::new(apps, Vec::new, Arc::new(|_| Vec::new()));
            let computer = Rc::new(computer);
            let launcher = cx.new(|cx| {
                let mut launcher = Launcher::new(made, computer, window, cx);
                launcher.come(window, cx);
                launcher
            });
            cx.subscribe(&launcher, move |_, _, asked: &Asked, _| {
                if let Asked::High(high, _) = asked {
                    asks.set(Some(*high));
                }
            })
            .detach();
            gpui_component::Root::new(launcher, window, cx)
        });
        let wide = size::launcher();
        let mut high = size::launcher_line();
        cx.simulate_resize(gpui::size(wide, high));
        let mut settle = |frames: usize, cx: &mut gpui::VisualTestContext| {
            let mut seen = None;
            for frame in 0..frames {
                cx.update(|window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                });
                if let Some(foot) = cx.debug_bounds("launcher-foot") {
                    assert!(foot.bottom() <= high, "{typed}: {foot:?} in {high:?}");
                    seen.get_or_insert(frame);
                }
                if let Some(wanted) = wants.take() {
                    high = wanted;
                    cx.simulate_resize(gpui::size(wide, high));
                }
            }
            seen
        };
        settle(4, cx);
        assert!(
            cx.update(|window, _| window.viewport_size().height) < size::launcher_line() * 2.,
            "there is something to begin with"
        );
        for c in typed.chars() {
            cx.simulate_input(&c.to_string());
        }
        let seen = settle(4, cx);
        assert!(seen.is_some_and(|frame| frame <= 1), "{typed}: {seen:?}");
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
