//! What a wrong key or an early press must never do.

use std::path::PathBuf;
use std::time::Duration;

use zephium_find::What;
use zephium_ui::Appearance;

use super::pictures::made::Made;
use super::pictures::{stage, Shots};
use super::{Deed, *};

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
