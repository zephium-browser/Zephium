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
    let computer = Computer::new(apps, Vec::new, Arc::new(|_| Default::default()));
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
        Arc::new(|_| Default::default()),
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
        let computer = Rc::new(Computer::new(
            apps,
            Vec::new,
            Arc::new(|_| Default::default()),
        ));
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
    for key in ["escape", "secondary-shift-v", "escape"] {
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

/// Up to it, past what goes on.
fn to_the_question(shots: &mut Shots) -> anyhow::Result<()> {
    for _ in 0..4 {
        shots.press("up")?;
    }
    let launcher = shots.launcher.clone();
    let at = shots.cx.update(|cx| launcher.read(cx).at);
    assert_eq!(at, At::Answer(0));
    Ok(())
}

/// Return right after opening opens the first thing, and never says yes.
#[test]
fn an_answer_is_never_chosen_by_itself() -> anyhow::Result<()> {
    let (mut shots, acts) = asked()?;
    shots.cx.advance_clock(Duration::from_secs(2));
    crate::outside::done();
    for _ in 0..3 {
        shots.press("enter")?;
    }
    assert_eq!(answers(&acts), 0);
    let opened = crate::outside::done();
    #[cfg(windows)]
    let expected = "open Paper Boat";
    #[cfg(not(windows))]
    let expected = "open Mail";
    assert!(opened.iter().all(|one| one == expected), "{opened:?}");
    assert!(!opened.is_empty());
    Ok(())
}

/// Going to it and pressing Return says yes, but not in its first moment.
#[test]
fn a_new_question_takes_no_answer() -> anyhow::Result<()> {
    let (mut shots, acts) = asked()?;
    to_the_question(&mut shots)?;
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
    to_the_question(&mut shots)?;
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
    for key in ["a", "b", "secondary-n", "secondary-t", "enter"] {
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
        let computer = Rc::new(Computer::new(
            apps,
            Vec::new,
            Arc::new(|_| Default::default()),
        ));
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
    for key in ["down", "escape", "enter", "secondary-enter", "tab"] {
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

fn plain() -> anyhow::Result<Shots> {
    let none = PathBuf::new();
    let made = Made::new(&none, false, false);
    let mut shots = stage(Appearance::Dark, &none, made, none.clone(), String::new())?;
    shots.frame()?;
    Ok(shots)
}

#[cfg(windows)]
#[test]
fn enter_opens_the_program_or_file_found_by_name() -> anyhow::Result<()> {
    let mut shots = plain()?;
    for (words, expected) in [
        ("paper boat", "open Paper Boat"),
        (
            "tickets",
            r"open C:\Users\maya\Documents\Coast\Coast tickets.pdf",
        ),
    ] {
        shots.words(words)?;
        shots.cx.run_until_parked();
        let launcher = shots.launcher.clone();
        let index = shots.cx.update(|cx| {
            launcher
                .read(cx)
                .rows
                .iter()
                .position(|row| matches!(row.what, What::App(_) | What::File(_)))
                .expect("a matching program or file")
        });
        for _ in 0..index {
            shots.press("down")?;
        }
        crate::outside::done();
        shots.press("enter")?;
        assert_eq!(crate::outside::done(), [expected]);
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn modified_letters_do_not_start_a_note_or_task() -> anyhow::Result<()> {
    let mut shots = plain()?;
    for key in ["win-n", "ctrl-shift-n", "ctrl-alt-t", "ctrl-alt-n->ń"] {
        shots.press(key)?;
    }
    let launcher = shots.launcher.clone();
    shots.cx.update(|cx| {
        let this = launcher.read(cx);
        assert!(!this.notes.is_open() && !this.tasks.is_open());
        assert_eq!(this.typed, "ń");
    });
    assert!(shots.made.acts.borrow().is_empty());
    Ok(())
}

#[cfg(windows)]
#[test]
fn deleting_words_stays_in_tasks_and_asking_stays_in_the_launcher() -> anyhow::Result<()> {
    let mut shots = plain()?;
    let launcher = shots.launcher.clone();
    shots.press("ctrl-t")?;
    shots.types("wicks")?;
    shots.press("ctrl-backspace")?;
    shots.press("ctrl-backspace")?;
    shots.cx.update(|cx| {
        let this = launcher.read(cx);
        assert!(this.typed.is_empty() && this.tasks.is_open());
    });
    shots.press("escape")?;
    shots.types("lamp oil")?;
    shots.press("ctrl-enter")?;
    shots
        .cx
        .update(|cx| assert!(launcher.read(cx).talk.is_some()));
    Ok(())
}

/// Keep writing across the panel's own close paths, then quit before
/// the last word has had a chance to autosave.
#[cfg(windows)]
#[gpui::test]
async fn the_panel_keeps_the_last_letter_on_blur_close_and_quit(cx: &mut gpui::TestAppContext) {
    let made = Rc::new(Made::new(&PathBuf::new(), false, true));
    let panel = Panel::new(made.clone(), made.computer());
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(Appearance::Dark, cx);
    });
    let open = |cx: &mut gpui::TestAppContext| {
        assert!(!panel.is_open());
        cx.update(|cx| panel.toggle(cx));
        cx.run_until_parked();
        gpui::VisualTestContext::from_window(panel.window().unwrap(), cx)
    };
    let mut view = open(cx);
    view.simulate_keystrokes("ctrl-n");
    view.simulate_input("wi");
    view.deactivate_window();
    assert_eq!(made.notes(), ["wi"]);
    let mut view = open(cx);
    view.simulate_input("ck");
    assert!(view.simulate_close());
    cx.run_until_parked();
    assert_eq!(made.notes(), ["wick"]);
    let mut view = open(cx);
    view.simulate_input("s");
    let owed = cx.update(|cx| panel.finish(cx));
    let left = futures_util::future::join_all(owed).await;
    assert!(left.into_iter().all(|body| body.is_none()));
    assert_eq!(made.notes(), ["wicks"]);
}

impl Shots {
    fn has_note(&self, words: &str) -> usize {
        let notes = self.made.notes();
        notes.iter().filter(|note| note.contains(words)).count()
    }

    /// The launcher goes, as when somebody presses elsewhere.
    fn goes(&mut self) {
        let launcher = self.launcher.clone();
        self.cx
            .update(|cx| launcher.update(cx, |launcher, cx| launcher.leave(cx)));
    }
}

/// However one leaves a note, the last letter is kept, once.
#[test]
fn a_note_is_kept_however_one_leaves() -> anyhow::Result<()> {
    type Leave = fn(&mut Shots) -> anyhow::Result<()>;
    let ways: [Leave; 4] = [
        |shots| shots.press("escape"),
        |shots| {
            shots.goes();
            Ok(())
        },
        |shots| shots.press("secondary-o"),
        |shots| shots.press("secondary-n"),
    ];
    for leave in ways {
        let mut shots = plain()?;
        shots.press("secondary-n")?;
        shots.types("Lamp oil")?;
        // The first words may be on their way to their file already.
        shots.cx.advance_clock(Duration::from_millis(700));
        shots.cx.run_until_parked();
        shots.types(" and wicks")?;
        leave(&mut shots)?;
        shots.cx.run_until_parked();
        assert_eq!(shots.has_note("Lamp oil and wicks"), 1);
        assert_eq!(shots.has_note("Lamp oil"), 1);
    }
    Ok(())
}

/// Coming back soon, one goes on in the same note.
#[test]
fn one_goes_on_in_the_same_note() -> anyhow::Result<()> {
    let mut shots = plain()?;
    shots.press("secondary-n")?;
    shots.types("Lamp oil")?;
    shots.goes();
    let launcher = shots.launcher.clone();
    shots.cx.update_window(shots.window(), |_, window, cx| {
        launcher.update(cx, |launcher, cx| launcher.come(window, cx));
    })?;
    shots.frame()?;
    shots.types(" and wicks")?;
    shots.press("escape")?;
    shots.cx.run_until_parked();
    assert_eq!(shots.has_note("Lamp oil and wicks"), 1);
    assert_eq!(shots.has_note("Lamp oil"), 1);
    Ok(())
}

/// What a window wrote meanwhile is there, and so is what was written here.
#[test]
fn nobody_writes_over_the_other() -> anyhow::Result<()> {
    let mut shots = plain()?;
    shots.press("secondary-n")?;
    shots.press("secondary-f")?;
    shots.press("enter")?;
    shots.cx.run_until_parked();
    shots.frame()?;
    shots
        .made
        .write_elsewhere(0, "# The coast\n\nFrom the window");
    shots.types("From the launcher")?;
    shots.press("escape")?;
    shots.cx.advance_clock(Duration::from_secs(3));
    shots.cx.run_until_parked();
    shots.goes();
    shots.cx.run_until_parked();
    assert_eq!(shots.has_note("From the window"), 1);
    assert_eq!(shots.has_note("From the launcher"), 1);
    Ok(())
}

/// With a full disk whoever quits gets the words back.
#[test]
fn words_that_cannot_be_kept_come_back() -> anyhow::Result<()> {
    let mut shots = plain()?;
    shots.made.fill(true);
    shots.press("secondary-n")?;
    shots.types("Lamp oil")?;
    shots.goes();
    shots.cx.run_until_parked();
    let launcher = shots.launcher.clone();
    let owed = shots.cx.update(|cx| launcher.read(cx).computer.owed());
    let left = shots
        .cx
        .foreground_executor()
        .block_test(futures_util::future::join_all(owed));
    let left: Vec<_> = left.into_iter().flatten().collect();
    assert_eq!(left.len(), 1);
    assert!(left[0].to_string().contains("Lamp oil"));
    Ok(())
}

/// Return pressed once too often neither adds it again nor ticks anything.
#[test]
fn a_task_is_added_once_and_stays_open() -> anyhow::Result<()> {
    let mut shots = plain()?;
    shots.press("secondary-t")?;
    let open = |shots: &Shots| shots.made.mind().now.tasks.len();
    let before = open(&shots);
    shots.types("Trim the wicks tomorrow")?;
    for _ in 0..3 {
        shots.press("enter")?;
    }
    shots.cx.run_until_parked();
    shots.cx.update(|cx| shots.made.refresh(cx));
    assert_eq!(open(&shots), before + 1);
    // The line is free for the next one, with no words of ours in it.
    let this = shots.launcher.clone();
    shots.cx.update(|cx| {
        let this = this.read(cx);
        assert!(this.typed.is_empty() && this.said.is_none());
    });
    Ok(())
}

/// What couldn't be kept isn't shown as done.
#[test]
fn a_tick_that_failed_is_taken_back() -> anyhow::Result<()> {
    let mut shots = plain()?;
    shots.press("secondary-t")?;
    let ticked = |shots: &mut Shots| {
        let launcher = shots.launcher.clone();
        shots.cx.update(|cx| {
            let launcher = launcher.read(cx);
            match launcher.chosen().map(|row| &row.what) {
                Some(What::Task(id)) => launcher.is_ticked(*id),
                other => panic!("{other:?}"),
            }
        })
    };
    shots.press("enter")?;
    shots.cx.run_until_parked();
    assert!(ticked(&mut shots));
    shots.news();
    assert!(ticked(&mut shots), "it stays where it was");
    shots.press("enter")?;
    shots.cx.run_until_parked();
    assert!(!ticked(&mut shots));
    shots.made.fill(true);
    shots.press("enter")?;
    shots.cx.run_until_parked();
    assert!(!ticked(&mut shots));
    Ok(())
}
