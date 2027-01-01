//! The ways the card comes, stays and goes, as a person takes them.

use std::time::Duration;

use gpui::PlatformInput;

use super::*;
use crate::shell::bench::{run, Bench};
use crate::shell::places::Panel;

fn frame() -> Duration {
    Duration::from_secs_f64(1. / 60.)
}

fn draw(b: &mut Bench) -> anyhow::Result<()> {
    b.cx.update_window(b.window, |_, w, cx| {
        w.simulate_next_frame(cx);
        w.draw(cx).clear(cx);
    })
}

/// Lets time pass, a frame at a time.
fn pass(b: &mut Bench, millis: u64) -> anyhow::Result<()> {
    for _ in 0..(millis * 60).div_ceil(1000) {
        b.cx.advance_clock(frame());
        b.cx.run_until_parked();
        draw(b)?;
    }
    Ok(())
}

fn point_at(b: &mut Bench, x: f32, y: f32) -> anyhow::Result<()> {
    b.cx.update_window(b.window, |_, w, cx| {
        let position = gpui::point(px(x), px(y));
        w.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
            cx,
        );
    })?;
    Ok(())
}

fn hidden(b: &mut Bench) -> anyhow::Result<()> {
    point_at(b, 700., 400.)?;
    b.update(|s, _, cx| s.keep_card(false, cx))?;
    pass(b, 800)?;
    assert!(!b.read(Shell::card_out));
    Ok(())
}

#[test]
fn a_hidden_card_follows_the_pointer_and_never_waits_for_a_hover_to_end() -> anyhow::Result<()> {
    run(|b| {
        hidden(b)?;
        // Across the line and back to the page brings nothing.
        point_at(b, 30., 300.)?;
        pass(b, 32)?;
        point_at(b, 400., 300.)?;
        pass(b, 600)?;
        assert!(!b.read(Shell::card_out));
        // Resting on it does.
        point_at(b, 30., 300.)?;
        pass(b, 160)?;
        assert!(b.read(Shell::card_over));
        point_at(b, 200., 300.)?;
        pass(b, 3000)?;
        assert!(
            b.read(Shell::card_over),
            "it stays while the pointer is there"
        );
        // One move, straight onto the page.
        point_at(b, 700., 400.)?;
        pass(b, 300)?;
        assert!(b.read(Shell::card_over), "it waits a little");
        point_at(b, 200., 300.)?;
        pass(b, 600)?;
        assert!(b.read(Shell::card_over), "who comes back finds it");
        point_at(b, 700., 400.)?;
        pass(b, 600)?;
        assert!(!b.read(Shell::card_out));
        // Out of the window it goes too.
        point_at(b, 0., 300.)?;
        pass(b, 160)?;
        assert!(b.read(Shell::card_over));
        b.cx.update_window(b.window, |_, w, cx| {
            w.dispatch_event(PlatformInput::MouseExited(Default::default()), cx);
        })?;
        pass(b, 600)?;
        assert!(!b.read(Shell::card_out));
        Ok(())
    })
}

#[test]
fn a_card_turned_round_on_its_way_goes_on_from_where_it_is() -> anyhow::Result<()> {
    run(|b| {
        hidden(b)?;
        let part = |b: &mut Bench| b.read(|s| s.tools.out.part());
        b.update(|s, _, cx| s.turn_card_to(Tool::Home, cx))?;
        pass(b, 64)?;
        let there = part(b);
        assert!(there > 0. && there < 1., "{there}");
        b.update(|s, _, cx| s.go_in(cx))?;
        draw(b)?;
        assert!((part(b) - there).abs() < 0.2, "{} {there}", part(b));
        pass(b, 800)?;
        assert_eq!(part(b), 0.);
        // At rest neither layer is drawn again.
        let drawn = crate::shell::bench::SIDE.with(std::cell::Cell::get);
        b.cx.advance_clock(Duration::from_secs(2));
        b.cx.run_until_parked();
        b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
        assert_eq!(drawn, crate::shell::bench::SIDE.with(std::cell::Cell::get));
        Ok(())
    })
}

#[test]
fn keys_bring_a_tool_write_in_it_and_leave_it() -> anyhow::Result<()> {
    run(|b| {
        hidden(b)?;
        b.update(|s, _, cx| s.bring(Panel::Tasks, cx))?;
        pass(b, 600)?;
        assert!(b.read(|s| s.card_over() && s.card_shows(Panel::Tasks)));
        assert!(b.read(|s| s.places.open.is_none()), "the page stays");
        b.update(|s, w, cx| s.write_in_place("Call Anna", w, cx))?;
        // Words half written hold it, wherever the pointer goes.
        point_at(b, 900., 500.)?;
        pass(b, 1500)?;
        assert!(b.read(Shell::card_over));
        b.update(|s, w, cx| s.escape(w, cx))?;
        pass(b, 600)?;
        assert!(!b.read(Shell::card_out));
        assert!(!b.update(|s, w, cx| s.card_writes(w, cx))?);
        // They are still there the next time, and whole in the middle.
        b.update(|s, _, cx| s.bring(Panel::Tasks, cx))?;
        pass(b, 600)?;
        let line = |b: &mut Bench| b.update(|s, _, cx| s.line_at_hand(cx));
        assert_eq!(line(b)?.as_deref(), Some("Call Anna"));
        b.update(|s, _, cx| s.split_panel(Panel::Tasks, cx))?;
        pass(b, 600)?;
        assert_eq!(b.read(|s| s.places.open), Some(Panel::Tasks));
        assert!(!b.read(Shell::card_out), "it isn’t shown twice");
        assert_eq!(line(b)?.as_deref(), Some("Call Anna"));
        Ok(())
    })
}

#[test]
fn a_tool_takes_focus_from_the_canvas_with_a_screen_reader() -> anyhow::Result<()> {
    use crate::shell::bench;

    fn focused(w: &Window, role: &str, name: &str) -> anyhow::Result<()> {
        let json = w.debug_a11y_tree_json().expect("accessibility tree");
        let tree: serde_json::Value = serde_json::from_str(&json)?;
        let id = tree["gpui_focus"].as_str().expect("focused node");
        let focus = &tree["nodes"][id]["aria"];
        assert_eq!(focus["role"], role, "{name}");
        assert_eq!(focus["label"], name);
        Ok(())
    }

    for chrome in [Chrome::Windows, Chrome::Mac] {
        bench::run_window(bench::Stage::default(), chrome, false, |b| {
            b.cx.simulate_accessibility_activation(b.window);
            let shell = b.shell.clone();
            for tool in Tool::FIRST.into_iter().chain(Tool::MORE) {
                let Some(panel) = tool.whole() else { continue };
                b.update(|s, w, cx| s.focus_canvas(w, cx))?;
                draw(b)?;
                // Read the first frame before the field takes the keyboard.
                b.cx.update_window(b.window, |_, w, cx| {
                    shell.update(cx, |s, cx| s.bring(panel, cx));
                    w.refresh();
                    w.draw(cx).clear(cx);
                    focused(w, "Region", tool.name())
                })??;
                assert!(b.read(|s| s.card_shows(panel) && s.places.open.is_none()));
                if panel == Panel::Extensions {
                    draw(b)?;
                    let name = "Find or add an extension";
                    b.update(|_, w, _| focused(w, "TextInput", name))??;
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_kept_card_holds_the_list_of_what_stands_whole() -> anyhow::Result<()> {
    run(|b| {
        for panel in [Panel::Tasks, Panel::Notes, Panel::Time] {
            b.update(|s, _, cx| s.bring(panel, cx))?;
            pass(b, 400)?;
            assert!(b.read(|s| s.card_shows(panel) && s.places.open.is_none()));
            b.update(|s, _, cx| s.split_panel(panel, cx))?;
            pass(b, 400)?;
            assert!(b.read(|s| s.lists_in_card(panel)));
            // Hidden, the list goes back to the middle.
            b.update(|s, _, cx| s.keep_card(false, cx))?;
            pass(b, 800)?;
            assert!(!b.read(|s| s.lists_in_card(panel)));
            b.update(|s, w, cx| s.show_tool(Tool::Home, w, cx))?;
            assert!(b.read(|s| s.places.open.is_none()), "Home leaves it");
            b.update(|s, _, cx| s.keep_card(true, cx))?;
            pass(b, 800)?;
        }
        // Another place in the middle leaves the card as it is.
        b.update(|s, _, cx| s.bring(Panel::Tasks, cx))?;
        b.update(|s, _, cx| s.show_panel(Some(Panel::Settings), cx))?;
        pass(b, 400)?;
        assert!(b.read(|s| s.card_shows(Panel::Tasks)));
        assert_eq!(b.read(Shell::chosen_tool), Tool::Tasks);
        b.update(|s, _, cx| s.show_panel(Some(Panel::History), cx))?;
        b.update(|s, _, cx| s.keep_card(false, cx))?;
        assert_eq!(b.read(Shell::chosen_tool), Tool::History);
        Ok(())
    })
}

fn click(b: &mut Bench, x: f32, y: f32) -> anyhow::Result<()> {
    let at = gpui::point(px(x), px(y));
    b.cx.update_window(b.window, |_, w, cx| {
        let down = PlatformInput::MouseDown(gpui::MouseDownEvent {
            position: at,
            click_count: 1,
            ..Default::default()
        });
        let up = PlatformInput::MouseUp(gpui::MouseUpEvent {
            position: at,
            click_count: 1,
            ..Default::default()
        });
        w.dispatch_event(down, cx);
        w.dispatch_event(up, cx);
    })
}

/// The buttons of the card pass under the one in the corner as it slides out.
#[test]
fn a_press_in_the_corner_reaches_nothing_that_slides_under_it() -> anyhow::Result<()> {
    run(|b| {
        for (frames, then) in (0..16).flat_map(|n| [(n, 0), (n, 5)]) {
            hidden(b)?;
            b.update(|s, _, cx| s.bring(Panel::Notes, cx))?;
            pass(b, 600)?;
            b.update(|s, w, cx| s.leave_tool(w, cx))?;
            pass(b, 600)?;
            let corner = b.update(|s, w, _| s.corner_middle(w))?;
            point_at(b, 28., 80.)?;
            while !b.read(Shell::card_over) {
                pass(b, 16)?;
            }
            // Over a band that moves the window, which this one cannot.
            point_at(b, corner.x.into(), corner.y.into())?;
            pass(b, frames * 16)?;
            click(b, corner.x.into(), corner.y.into())?;
            assert!(b.read(|s| s.keeps_card() && !s.card_over()));
            // The second quick press wins, also over what the first one saved.
            pass(b, then * 16)?;
            click(b, corner.x.into(), corner.y.into())?;
            point_at(b, 700., 400.)?;
            b.settle(|_| true, |s| s.tools.saved == s.tools.presses)?;
            pass(b, 2000)?;
            let how = b.update(|s, w, cx| s.how_card(w, cx))?;
            assert!(!b.read(Shell::card_out), "{frames} {then}: {how}");
            assert_eq!(b.read(|s| s.places.open), None, "{frames} {then}");
            assert!(!menus_open(), "{frames} {then}");
        }
        Ok(())
    })
}

/// The page keeps its buttons under a card that only came out.
#[test]
fn a_press_on_the_card_reaches_nothing_of_the_page_under_it() -> anyhow::Result<()> {
    use crate::shell::{Chrome, Place};
    run(|b| {
        b.update(|s, _, _| {
            // Its bare places move the window, which this one cannot.
            s.chrome = Chrome::Windows;
            s.open_page("https://a.example/".into(), m::Origin::Field)
        })?;
        b.settle(|_| true, |s| matches!(s.place, Place::Open(_)))?;
        hidden(b)?;
        let line = f32::from(size::rim() + size::field_bar() / 2.);
        // As far as its button for a new page, which leaves this one.
        let to = f32::from(size::tools() + size::card()) - 44.;
        let mut x = f32::from(size::tools()) + 4.;
        while x < to {
            b.update(|s, _, cx| s.turn_card_to(Tool::Home, cx))?;
            pass(b, 600)?;
            point_at(b, x, line)?;
            click(b, x, line)?;
            pass(b, 100)?;
            assert!(b.read(|s| matches!(s.place, Place::Open(_))), "at {x}");
            // Out of a menu it may have opened.
            click(b, 900., 500.)?;
            pass(b, 600)?;
            x += 12.;
        }
        Ok(())
    })
}

fn drag_edge(b: &mut Bench, by: f32) -> anyhow::Result<()> {
    let edge = b.read(|s| f32::from(size::tools() + s.tools.width()) + 2.);
    let tall = f32::from(size::card());
    let at = |x: f32| gpui::point(px(x), px(tall));
    let press = |click_count| gpui::MouseDownEvent {
        position: at(edge),
        click_count,
        ..Default::default()
    };
    b.cx.update_window(b.window, |_, w, cx| {
        w.dispatch_event(PlatformInput::MouseDown(press(1)), cx);
    })?;
    pass(b, 16)?;
    b.cx.update_window(b.window, |_, w, cx| {
        let position = at(edge + by);
        let moved = MouseMoveEvent {
            position,
            pressed_button: Some(gpui::MouseButton::Left),
            ..Default::default()
        };
        w.dispatch_event(PlatformInput::MouseMove(moved), cx);
        let up = gpui::MouseUpEvent {
            position,
            ..Default::default()
        };
        w.dispatch_event(PlatformInput::MouseUp(up), cx);
    })?;
    pass(b, 400)
}

#[test]
fn the_card_is_as_wide_as_it_was_pulled_for_every_tool_and_the_next_time() -> anyhow::Result<()> {
    run(|b| {
        let card = |b: &mut Bench| f32::from(b.read(|s| s.tools.width()));
        let well = |b: &mut Bench| f32::from(b.read(|s| s.settled_well().size.width));
        let (wide, room) = (card(b), well(b));
        drag_edge(b, 60.)?;
        assert_eq!(card(b), wide + 60.);
        assert_eq!(well(b), room - 60.);
        b.update(|s, _, cx| s.bring(Panel::Notes, cx))?;
        pass(b, 400)?;
        assert_eq!(card(b), wide + 60.);
        drag_edge(b, 900.)?;
        assert_eq!(card(b), f32::from(size::card_most()));
        drag_edge(b, -900.)?;
        assert_eq!(card(b), f32::from(size::card_least()));
        b.settle(|_| true, |s| s.tools.pull.settled())?;
        let kept = b.read(|s| {
            let view = s.everyday.view.clone();
            view.map(|v| v.settings.value.value(Preference::Width))
        });
        assert_eq!(
            kept.map(|kept| pull::saved(&kept)),
            Some(f32::from(size::card_least()))
        );
        Ok(())
    })
}

#[test]
fn what_hangs_from_the_field_comes_for_who_stays_at_it() -> anyhow::Result<()> {
    run(|b| {
        let line = size::field_bar();
        let hangs = |b: &mut Bench| b.read(|s| s.field_bounds.size.height > line);
        point_at(b, 700., 500.)?;
        pass(b, 600)?;
        assert!(hangs(b), "an empty workspace invites");
        crate::shell::tests::pages(b)?;
        b.update(|s, w, cx| s.leave_card(false, w, cx))?;
        b.settle(|_| true, |s| s.place == crate::shell::Place::Canvas)?;
        pass(b, 600)?;
        assert!(!hangs(b), "it covers nothing that stands here");
        let at = b.read(|s| s.field_bounds.center());
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        // On the way past it nothing comes.
        point_at(b, x, y)?;
        pass(b, 32)?;
        point_at(b, x, 500.)?;
        pass(b, 600)?;
        assert!(!hangs(b));
        point_at(b, x, y)?;
        pass(b, 600)?;
        assert!(hangs(b));
        // From the line down to what came out, it stays.
        point_at(b, x, y + f32::from(line))?;
        pass(b, 600)?;
        assert!(hangs(b));
        point_at(b, x, 500.)?;
        pass(b, 600)?;
        assert!(!hangs(b));
        Ok(())
    })
}
