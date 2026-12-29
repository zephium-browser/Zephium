use gpui::Focusable as _;
use zephium_ui::parts::inline::TextareaState;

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
