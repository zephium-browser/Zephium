use gpui::Focusable as _;
use zephium_ui::parts::inline::TextareaState;

use super::dialogue::{Came, Listed};
use crate::model::ResourceId;
use crate::shell::bench::{run, Bench};
use crate::shell::Shell;

fn draw(b: &mut Bench) -> anyhow::Result<()> {
    b.cx.run_until_parked();
    b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
    b.cx.run_until_parked();
    Ok(())
}

fn line(s: &Shell) -> gpui::Entity<TextareaState> {
    let line = s.companion.line();
    line.unwrap_or_else(|| panic!("there is no field"))
}

fn open(b: &mut Bench) -> anyhow::Result<()> {
    b.update(|s, w, cx| s.toggle_talk(w, cx))?;
    draw(b)?;
    draw(b)?;
    b.update(|s, w, cx| {
        assert!(s.aside_out());
        s.speak_here(w, cx);
        assert!(s.speaks_here(w, cx));
    })
}

/// What was asked is never lost, also where nobody can answer yet.
#[test]
fn what_is_said_stands_in_the_conversation() -> anyhow::Result<()> {
    run(|b| {
        open(b)?;
        b.update(|s, w, cx| {
            line(s).update(cx, |l, cx| l.set_value("Which one is quieter?", w, cx));
            s.converse(None, w, cx);
            assert!(line(s).read(cx).value().is_empty());
        })?;
        draw(b)?;
        let said = |s: &mut Shell, cx: &mut gpui::Context<Shell>| !s.dialogue.read(cx).is_empty();
        b.update(|s, _, cx| assert!(said(s, cx), "it is not there while it is on its way"))?;
        b.settle(|_| true, |s| s.connected.agent.start.is_none())?;
        draw(b)?;
        b.update(|s, w, cx| {
            assert!(said(s, cx), "it went when nobody could answer");
            assert!(s.speaks_here(w, cx), "the keyboard was taken away");
        })
    })
}

/// The list of models lives in the field at the top, which must stay closed
/// and must not keep the keyboard when it is opened from here.
#[test]
fn choosing_who_answers_leaves_the_keyboard_here() -> anyhow::Result<()> {
    run(|b| {
        open(b)?;
        for known in [false, true] {
            b.update(|s, w, cx| {
                s.field.models.know(known.then(Vec::new));
                s.open_models(w, cx);
            })?;
            draw(b)?;
            draw(b)?;
            b.update(|s, w, cx| {
                assert!(s.field.models.open && !s.field.open, "known {known}");
                let mine = line(s).focus_handle(cx).is_focused(w);
                assert_eq!(mine, !known, "known {known}");
                s.close_models(w, cx);
            })?;
            draw(b)?;
            draw(b)?;
            b.update(|s, w, cx| {
                assert!(!s.field.open && !s.field.models.open, "known {known}");
                assert!(s.speaks_here(w, cx), "known {known}");
            })?;
        }
        Ok(())
    })
}

/// Each conversation keeps its own turns, what comes from elsewhere takes
/// nobody out of the one they read, and what is said in an earlier one goes
/// on there, before the canvas says that it does.
#[test]
fn a_conversation_is_what_was_asked_on_from() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, cx| {
            s.dialogue.update(cx, |d, cx| {
                let one = |run: u128, after: Option<u128>| Listed {
                    run: run.into(),
                    asked: format!("Question {run}").into(),
                    page: None,
                    after: after.map(Into::into),
                };
                let runs = |d: &super::dialogue::Dialogue| d.runs().collect::<Vec<_>>();
                let ids = |of: &[u128]| of.iter().map(|n| ResourceId::from(*n)).collect::<Vec<_>>();
                // As they lie on the canvas, which is not when they were asked.
                d.list(vec![one(3, None), one(1, None), one(2, Some(1))]);
                d.stands(None, None, None, cx);
                assert_eq!(runs(d), ids(&[3]), "the latest is there after a restart");
                let firsts: Vec<_> = d.conversations().iter().map(|c| c.first).collect();
                assert_eq!(firsts, ids(&[3, 1]));

                d.bring(Some(1.into()), cx);
                assert_eq!(runs(d), ids(&[2, 1]));
                d.go_on();
                d.stands(None, Some("Question 4".into()), None, cx);
                assert_eq!(runs(d), ids(&[2, 1]), "it is said here");
                d.stands(Some(4.into()), None, None, cx);
                let four = |after| vec![one(1, None), one(2, Some(1)), one(3, None), one(4, after)];
                d.list(four(None));
                assert_eq!(runs(d), ids(&[4, 2, 1]));
                d.list(four(Some(2)));
                assert_eq!(runs(d), ids(&[4, 2, 1]));

                d.bring(None, cx);
                assert!(d.is_empty());
            })
        })
    })
}

/// What is told to one that works is seen at once, and once only when the
/// run has taken it in.
#[test]
fn what_was_said_is_there_once() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, cx| {
            s.dialogue.update(cx, |d, _| {
                let run = ResourceId::from(1_u128);
                let tell = |d: &mut super::dialogue::Dialogue, said: &[&str]| {
                    let came = Came {
                        live: true,
                        said: said.iter().map(|s| s.to_string().into()).collect(),
                        ..Came::default()
                    };
                    d.pretend(run, "Which one?".into(), (None, None), came);
                };
                tell(d, &[]);
                d.say_more(run, "The quiet one".into());
                d.say_more(run, "Under €300".into());
                assert_eq!(d.said(run), ["The quiet one", "Under €300"]);
                tell(d, &["The quiet one"]);
                assert_eq!(d.said(run), ["The quiet one", "Under €300"]);
                d.unsay(run, "Under €300");
                assert_eq!(d.said(run), ["The quiet one"]);
            })
        })
    })
}
