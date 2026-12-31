//! What a wrong key or an early press must never do.

use std::path::PathBuf;
use std::time::Duration;

use zephium_find::What;
use zephium_ui::Appearance;

use super::pictures::made::Made;
use super::pictures::{stage, staged, Shots};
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

/// The caret is as high as the words from the first frame on: not lower until
/// it blinks, nor another size once the rest of the window measures itself.
#[test]
fn the_caret_keeps_its_height() -> anyhow::Result<()> {
    let mut shots = plain()?;
    let caret = |shots: &mut Shots| {
        let input = shots.launcher.clone();
        shots.cx.update(|cx| {
            let input = input.read(cx).input.read(cx);
            let at = input.prepaint_caret_geometry().expect("it is typed in");
            let at = at.cursor_bounds();
            (at.top(), at.size.height)
        })
    };
    tick(&mut shots)?;
    let first = caret(&mut shots);
    let line = zephium_ui::tokens::text::typed();
    assert!(first.1 > line.size && first.1 < line.line);
    shots.cx.update(|cx| {
        zephium_ui::theme::set_caret_live(true, cx);
        gpui_component::Theme::update(cx, |theme| theme.font_size = gpui::px(16.));
    });
    shots.press("c")?;
    for _ in 0..150 {
        tick(&mut shots)?;
        assert_eq!(caret(&mut shots), first);
    }
    Ok(())
}

/// Nothing of it moves, whatever is typed and found.
#[test]
fn nothing_moves_while_somebody_types() -> anyhow::Result<()> {
    let mut shots = plain()?;
    let whole = settled(&mut shots)?;
    assert_eq!(whole, f32::from(zephium_ui::tokens::size::launcher_list()));
    for typed in [
        "helium",
        "coast",
        "harbour",
        "48*31.5",
        "12 usd in eur",
        "xqzj",
    ] {
        shots.words("")?;
        for c in typed.chars() {
            shots.press(&c.to_string())?;
            for _ in 0..6 {
                tick(&mut shots)?;
                assert_eq!(shots.high(), whole, "{typed}");
            }
        }
        assert_eq!(settled(&mut shots)?, whole, "{typed}");
    }
    Ok(())
}

/// Some people's system keeps the numbers for its desktops. Tab always works.
#[test]
fn tab_leads_through_the_places_and_back_out() -> anyhow::Result<()> {
    use super::dock::Place;
    let mut shots = plain()?;
    let launcher = shots.launcher.clone();
    let place = |shots: &mut Shots| shots.cx.update(|cx| launcher.read(cx).place());
    for to in Place::ALL {
        shots.press("tab")?;
        assert_eq!(place(&mut shots), Some(to));
    }
    shots.press("tab")?;
    assert_eq!(place(&mut shots), None);
    shots.press("shift-tab")?;
    assert_eq!(place(&mut shots), Place::ALL.last().copied());
    shots.press("escape")?;
    assert_eq!(place(&mut shots), None);
    Ok(())
}

/// What is put away in Settings has no place at the foot, and Tab passes it by.
#[test]
fn what_is_put_away_has_no_place() -> anyhow::Result<()> {
    use super::commands::Change;
    use super::dock::Place;
    use zephium_core::preferences::{Preference as P, PreferenceValue as V};
    let mut shots = plain()?;
    let (launcher, window) = (shots.launcher.clone(), shots.window());
    shots.cx.update_window(window, |_, window, cx| {
        launcher.update(cx, |this, cx| {
            let away = vec![(P::Tasks, V::Switch(false)), (P::Notes, V::Switch(false))];
            let _ = this.around.change(Change::Set(away), cx);
            this.come(window, cx);
            assert_eq!(this.numbered(1), Some(Place::Copied));
            let there = |this: &super::Launcher, id| {
                let mut all = this.commands.0.iter();
                all.any(|thing| thing.what == What::Command(id))
            };
            assert!(!there(this, "tool.tasks") && there(this, "tool.time"));
        });
    })?;
    shots.press("tab")?;
    let place = shots.cx.update(|cx| launcher.read(cx).place());
    assert_eq!(place, Some(Place::Copied));
    Ok(())
}

/// Over a window of Zephium the page in front is where they are already.
#[test]
fn the_page_they_are_on_is_offered_only_from_elsewhere() -> anyhow::Result<()> {
    let mut shots = plain()?;
    let (launcher, window) = (shots.launcher.clone(), shots.window());
    let mut has = |own: bool| {
        shots.cx.update_window(window, |_, window, cx| {
            launcher.update(cx, |this, cx| {
                this.over_own = own;
                this.come(window, cx);
                let here = this.around.here(cx).page.expect("a page is in front");
                let here = What::Page(here).key();
                (0..this.many()).any(|i| this.row(i).is_some_and(|row| row.key == here))
            })
        })
    };
    assert!(has(false)?);
    assert!(!has(true)?);
    Ok(())
}

/// Where nothing is yet there is something to press, and Return does it.
#[test]
fn an_empty_place_has_something_to_begin_with() -> anyhow::Result<()> {
    let mut shots = stage(
        Appearance::Dark,
        Made::new(&PathBuf::new(), false, true),
        PathBuf::new(),
        String::new(),
    )?;
    let launcher = shots.launcher.clone();
    shots.press("tab")?;
    shots.press("down")?;
    shots.press("down")?;
    shots.press("enter")?;
    let typed = shots.cx.update(|cx| launcher.read(cx).typed.clone());
    assert_eq!(typed, "Water the plants every Sunday");
    // Now it is a task like any other that somebody wrote.
    let first = shown(&mut shots).into_iter().next();
    assert!(matches!(first, Some(What::NewTask(_))), "{first:?}");
    shots.press("escape")?;
    for _ in 0..3 {
        shots.press("tab")?;
    }
    crate::outside::done();
    shots.press("enter")?;
    let done = crate::outside::done();
    assert!(
        done.iter().any(|done| done.contains("Downloads")),
        "{done:?}"
    );
    Ok(())
}

/// Every place is one press away and takes the words along. The same way it is
/// left, and before anything is chosen by name Return ticks and pastes nothing.
#[test]
fn every_place_is_one_press_away() -> anyhow::Result<()> {
    use super::dock::Place;
    let mut shots = plain()?;
    let launcher = shots.launcher.clone();
    let turned = |shots: &mut Shots| shots.cx.update(|cx| launcher.read(cx).is_turned());
    for n in 1..=Place::ALL.len() {
        shots.press(&format!("secondary-{n}"))?;
        assert!(turned(&mut shots), "{n}");
        shots.press("escape")?;
        assert!(!turned(&mut shots), "{n}");
    }
    shots.types("boots")?;
    let window = shots.window();
    let turn = |shots: &mut Shots, to| {
        shots.cx.update_window(window, |_, window, cx| {
            launcher.update(cx, |this, cx| this.turn_to(to, window, cx));
        })
    };
    turn(&mut shots, Place::Tasks)?;
    assert!(turned(&mut shots));
    assert_eq!(
        shots.cx.update(|cx| launcher.read(cx).typed.clone()),
        "boots"
    );
    turn(&mut shots, Place::Tasks)?;
    assert!(!turned(&mut shots));

    shots.words("")?;
    let at = |cx: &mut App| {
        let this = launcher.read(cx);
        (0..this.many())
            .position(|i| matches!(this.row(i).map(|row| &row.what), Some(What::Task(_))))
    };
    let at = shots.cx.update(at).expect("something is due");
    for _ in 0..at {
        shots.press("down")?;
    }
    shots.press("enter")?;
    let open = shots.cx.update(|cx| {
        let this = launcher.read(cx);
        let ticked = this.chosen().map(|row| match row.what {
            What::Task(id) => this.is_ticked(id),
            _ => true,
        });
        (this.tasks.is_open(), ticked)
    });
    assert_eq!(open, (true, Some(false)));
    Ok(())
}

/// A note takes more room. Left, the edge comes up softly, and with little
/// movement wanted at once.
#[test]
fn the_edge_comes_up_when_a_note_is_left() -> anyhow::Result<()> {
    for still in [false, true] {
        let mut shots = plain()?;
        let list = settled(&mut shots)?;
        shots.press("secondary-n")?;
        for _ in 0..12 {
            shots.types("One line")?;
            shots.press("enter")?;
        }
        let launcher = shots.launcher.clone();
        shots
            .cx
            .update(|cx| launcher.update(cx, |this, _| this.still = still));
        let tall = settled(&mut shots)?;
        assert!(tall > list);
        shots.press("escape")?;
        let mut seen = vec![tall];
        for _ in 0..90 {
            tick(&mut shots)?;
            let high = shots.high();
            if seen.last() != Some(&high) {
                seen.push(high);
            }
        }
        assert!(seen.is_sorted_by(|a, b| a > b), "{seen:?}");
        assert_eq!(seen.last(), Some(&list));
        assert_eq!(seen.len() == 2, still, "{seen:?}");
    }
    Ok(())
}

/// What is seen beside the rows stays while somebody types, and none comes in
/// once the row was read.
#[test]
fn what_is_beside_waits_for_the_hands() -> anyhow::Result<()> {
    let mut shots = plain()?;
    let beside = |shots: &mut Shots| {
        let launcher = shots.launcher.clone();
        shots.cx.update(|cx| launcher.read(cx).seen.what().cloned())
    };
    shots.words("questions for")?;
    assert_eq!(beside(&mut shots), None);
    settled(&mut shots)?;
    let note = beside(&mut shots);
    assert!(matches!(note, Some(What::Note(_))), "{note:?}");
    for c in " the zzz".chars() {
        shots.press(&c.to_string())?;
        shots.frame()?;
        assert_eq!(beside(&mut shots), note);
    }
    settled(&mut shots)?;
    assert_eq!(beside(&mut shots), None);
    Ok(())
}

/// One picture after the other: the first stays until the second is there, and
/// then both rest.
#[test]
fn a_picture_waits_for_the_next_one() -> anyhow::Result<()> {
    let desk = tempfile::tempdir()?;
    for (i, name) in ["boots-photo.png", "shot.png"].into_iter().enumerate() {
        let shade = image::Rgba([90 + 60 * i as u8, 120, 140, 255]);
        image::RgbaImage::from_pixel(640, 400, shade).save(desk.path().join(name))?;
    }
    let (none, own) = (PathBuf::new(), desk.path().to_owned());
    let made = Made::new(&none, false, false);
    let mut shots = staged(Appearance::Dark, made, none, String::new(), move |cx| {
        super::pictures::made::clips(&own, true, cx);
    })?;
    shots.words("clipboard")?;
    shots.press("enter")?;
    let mut seen = Vec::new();
    for _ in 0..8 {
        shots.press("down")?;
        settled(&mut shots)?;
        let launcher = shots.launcher.clone();
        let (chosen, beside) = shots.cx.update(|cx| {
            let this = launcher.read(cx);
            let chosen = this.chosen().map(|row| row.what.clone());
            (chosen, this.seen.what().cloned())
        });
        assert_eq!(chosen, beside);
        seen.push(beside);
    }
    seen.dedup();
    assert_eq!(seen.len(), 8);
    Ok(())
}

/// Whatever is typed, nobody looks into the folders a Mac asks for. What is in
/// those the person allowed is seen, and in the others there is only the icon.
#[cfg(target_os = "macos")]
#[test]
fn documents_are_seen_where_the_person_allowed_it() -> anyhow::Result<()> {
    use super::folders::{stand, turn_on, Stand};
    use std::os::unix::fs::PermissionsExt as _;
    use zephium_host::folders::{Answers, Folder};

    let home = tempfile::tempdir()?;
    for folder in Folder::ALL {
        std::fs::create_dir(home.path().join(folder.name()))?;
    }
    let shut = home.path().join("Downloads");
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000))?;
    let made = Made::new(&PathBuf::new(), false, false);
    let (none, at) = (PathBuf::new(), home.path().to_owned());
    let mut shots = staged(Appearance::Dark, made, none, String::new(), move |cx| {
        remember(cx, Some(at), Answers::default(), |_| true);
    })?;
    crate::outside::done();
    let seen = |shots: &mut Shots, words: &str| -> anyhow::Result<(bool, bool)> {
        shots.words(words)?;
        settled(shots)?;
        let launcher = shots.launcher.clone();
        Ok(shots.cx.update(|cx| {
            let this = launcher.read(cx);
            let chosen = this.chosen().map(|row| &row.what);
            let file = matches!(chosen, Some(What::File(_)));
            (file, file && this.seen.what() == chosen)
        }))
    };
    assert_eq!(seen(&mut shots, "coast tickets")?, (true, false));
    assert_eq!(seen(&mut shots, "annual report")?, (true, false));
    assert_eq!(seen(&mut shots, "lease for the boat")?, (true, true));
    assert!(crate::outside::done().is_empty());

    shots.cx.update(turn_on);
    assert_eq!(shots.cx.update(|cx| stand(cx)), Some(Stand::Asks));
    shots.cx.run_until_parked();
    assert_eq!(crate::outside::done().len(), 3);
    let not = Stand::On(vec![Folder::Downloads]);
    assert_eq!(shots.cx.update(|cx| stand(cx)), Some(not));
    assert_eq!(seen(&mut shots, "coast tickets")?, (true, true));
    assert_eq!(seen(&mut shots, "annual report")?, (true, false));

    shots.cx.update(super::folders::turn_off);
    assert_eq!(seen(&mut shots, "coast tickets")?, (true, false));
    assert!(crate::outside::done().is_empty());
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn tick(shots: &mut Shots) -> anyhow::Result<()> {
    shots.cx.advance_clock(Duration::from_micros(16_667));
    shots.cx.run_until_parked();
    shots.frame().map(drop)
}

/// Nothing is on its way any more and nothing moves.
fn settled(shots: &mut Shots) -> anyhow::Result<f32> {
    for _ in 0..90 {
        tick(shots)?;
    }
    Ok(shots.high())
}

fn asked() -> anyhow::Result<(Shots, Rc<RefCell<Vec<Deed>>>)> {
    let made = Made::new(&PathBuf::new(), true, false);
    let acts = made.acts.clone();
    let none = PathBuf::new();
    let mut shots = stage(Appearance::Dark, made, none.clone(), String::new())?;
    shots.frame()?;
    Ok((shots, acts))
}

fn answers(acts: &RefCell<Vec<Deed>>) -> usize {
    let acts = acts.borrow();
    acts.iter()
        .filter(|a| matches!(a, Deed::Answer(..)))
        .count()
}

/// Its answers stand at the right of it.
fn to_the_question(shots: &mut Shots) -> anyhow::Result<()> {
    shots.press("right")?;
    let launcher = shots.launcher.clone();
    let at = shots.cx.update(|cx| launcher.read(cx).at);
    assert_eq!(at, At::Answer(0));
    Ok(())
}

/// Return right after opening never says yes.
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
    // The plain next step is the first of them.
    to_the_question(&mut shots)?;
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
    let mut shots = stage(Appearance::Dark, made, none.clone(), String::new())?;
    shots.frame()?;
    Ok(shots)
}

/// Every row there is, from the first one down.
fn shown(shots: &mut Shots) -> Vec<What> {
    let launcher = shots.launcher.clone();
    shots.cx.update(|cx| {
        let launcher = launcher.read(cx);
        let rows = (0..launcher.many()).filter_map(|i| launcher.row(i));
        rows.map(|row| row.what.clone()).collect()
    })
}

fn rest(shots: &mut Shots) {
    shots.cx.run_until_parked();
    shots.cx.advance_clock(super::find::RESTS);
    shots.cx.run_until_parked();
}

/// Copies of libraries are full of names. One who searches gets phrases, and
/// the files only as one row below them.
#[test]
fn files_come_after_the_phrases_and_move_nothing() -> anyhow::Result<()> {
    let mut shots = plain()?;
    shots.words("hello wor")?;
    shots.cx.run_until_parked();
    let first = shown(&mut shots);
    assert_eq!(first.len(), 2, "{first:?}");
    assert!(matches!(first[0], What::Search { .. }));
    assert!(matches!(first[1], What::Ask(_)));
    rest(&mut shots);
    let rows = shown(&mut shots);
    assert_eq!(rows.len(), 7, "{rows:?}");
    assert_eq!(rows[..2], first);
    let phrase = |row: &What| matches!(row, What::Search { .. });
    assert!(rows[2..6].iter().all(phrase), "{rows:?}");
    assert_eq!(rows[6], What::Files);
    // With the next letter the phrases that still fit stay where they were.
    shots.press("l")?;
    let next = shown(&mut shots);
    assert!(matches!(next[1], What::Ask(_)));
    let more = &mut next[2..].iter();
    assert!(more.all(|row| phrase(row) || *row == What::Files));

    // All of them are one press further, and each says where it is.
    shots.words("hello wor")?;
    rest(&mut shots);
    for _ in 0..6 {
        shots.press("down")?;
    }
    shots.press("enter")?;
    let all = shown(&mut shots);
    assert_eq!(all.len(), 4, "{all:?}");
    assert!(all.iter().all(|row| matches!(row, What::File(_))));

    // One they opened comes by its name, below where the words can go.
    shots.words("coast")?;
    rest(&mut shots);
    let rows = shown(&mut shots);
    let files: Vec<_> = (0..rows.len())
        .filter(|i| matches!(rows[*i], What::File(_)))
        .collect();
    assert!(files.len() <= 2, "{rows:?}");
    let way = rows.iter().position(|row| matches!(row, What::Ask(_)));
    assert!(files.iter().all(|i| *i == 0 || Some(*i) > way), "{rows:?}");
    Ok(())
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
        rest(&mut shots);
        let index = shown(&mut shots)
            .iter()
            .position(|row| matches!(row, What::App(_) | What::File(_)))
            .expect("a matching program or file");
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

/// A note is as high as its lines, and grows with them until there is no more
/// room. None of them is out of sight before.
#[test]
fn a_note_is_as_high_as_its_lines() -> anyhow::Result<()> {
    let gone = |shots: &mut Shots| {
        let launcher = shots.launcher.clone();
        let list = shots
            .cx
            .update(|cx| launcher.read(cx).notes.note.list().unwrap());
        -list.scroll_px_offset_for_scrollbar().y
    };
    let most = f32::from(zephium_ui::tokens::size::launcher_piece());
    let mut shots = plain()?;
    shots.press("secondary-n")?;
    let least = settled(&mut shots)?;
    // It begins as high as any list.
    assert_eq!(least, f32::from(zephium_ui::tokens::size::launcher_list()));
    let mut was = least;
    for n in 0..24 {
        shots.types("Lamp oil")?;
        shots.press("enter")?;
        for _ in 0..3 {
            tick(&mut shots)?;
        }
        let now = shots.high();
        assert!(now >= was && now <= most, "line {n}: {was} to {now}");
        if now < most {
            assert_eq!(gone(&mut shots), gpui::px(0.), "line {n}");
        }
        was = now;
    }
    assert_eq!(was, most);
    // One that is there already is seen from its first line.
    let mut shots = plain()?;
    shots.words("notes")?;
    // A program of the same name may come first.
    let index = shown(&mut shots)
        .iter()
        .position(|row| matches!(row, What::Command("tool.notes")))
        .expect("the notes command");
    for _ in 0..index {
        shots.press("down")?;
    }
    shots.press("enter")?;
    shots.types("harbour")?;
    settled(&mut shots)?;
    assert!(matches!(shown(&mut shots).first(), Some(What::Note(_))));
    shots.press("enter")?;
    let now = settled(&mut shots)?;
    assert!(now > least && now < most, "{now}");
    assert_eq!(gone(&mut shots), gpui::px(0.));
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

/// An answer is read here with every window closed. What it needs a window
/// for opens one, once, and never when one is there already.
#[test]
fn an_answer_that_needs_a_window_opens_it_at_the_answer() -> anyhow::Result<()> {
    for alone in [false, true] {
        let (mut shots, acts) = asked()?;
        shots.made.alone.set(alone);
        shots.words("who was here")?;
        shots.press("secondary-enter")?;
        shots.cx.run_until_parked();
        assert!(acts.borrow().is_empty(), "it only began");
        shots.made.says(0.5);
        for _ in 0..2 {
            shots.news();
        }
        let window = shots.window();
        let launcher = shots.launcher.clone();
        shots.cx.update_window(window, |_, window, cx| {
            launcher.update(cx, |launcher, cx| {
                assert_eq!(launcher.needs_window(), alone);
                launcher.show_what_waits(window, cx);
            })
        })?;
        let went = acts.borrow();
        let went = went.iter().filter(|a| matches!(a, Deed::Go(What::Run(_))));
        assert_eq!(went.count(), usize::from(alone));
    }
    Ok(())
}
