//! The tools of the bar, pressed and rested on as a person would.

use std::rc::Rc;
use std::time::Duration;

use gpui::AppContext as _;
use gpui::{
    div, point, Context, Entity, IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
    ParentElement, Pixels, PlatformInput, Point, Render, Styled, TestAppContext, Window,
};
use zephium_ui::tokens::{size, space};

use super::{Zoom, ZoomTrigger};
use crate::shell::bench::{self, Bench, Stage};

fn draw(b: &mut Bench) -> anyhow::Result<()> {
    b.cx.run_until_parked();
    b.cx.update_window(b.window, |_, w, cx| {
        w.simulate_next_frame(cx);
        w.draw(cx).clear(cx);
    })
}

fn press(b: &mut Bench, position: Point<Pixels>) -> anyhow::Result<()> {
    b.cx.update_window(b.window, |_, w, cx| {
        let down = MouseDownEvent {
            position,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position,
            click_count: 1,
            ..Default::default()
        };
        w.dispatch_event(PlatformInput::MouseDown(down), cx);
        w.dispatch_event(PlatformInput::MouseUp(up), cx);
    })?;
    draw(b)
}

/// Where the first tool of the bar stands: the bar is centred under the canvas,
/// and is narrower where Voice goes without its name.
fn first_tool(b: &mut Bench) -> anyhow::Result<Point<Pixels>> {
    let (view, high) = b.update(|s, w, _| (s.area().view, w.viewport_size().height))?;
    let half = if view.size.x >= f32::from(size::named_room()) {
        space::s24() * 5. - space::s16()
    } else {
        space::s24() * 4. - space::s16()
    };
    Ok(point(
        Pixels::from(view.center().x) - half,
        high - space::s24() * 2.,
    ))
}

/// The pointer and the hand are one button: the same place changes to the
/// other and back, wide or narrow.
#[test]
fn one_button_holds_the_pointer_and_the_hand() -> anyhow::Result<()> {
    for (wide, high) in [(1280., 820.), (800., 600.)] {
        let stage = Stage {
            wide,
            high,
            ..Stage::default()
        };
        bench::run_on(stage, |b| {
            // What slides in or away comes to rest first.
            for _ in 0..4 {
                draw(b)?;
                b.cx.advance_clock(Duration::from_secs(1));
            }
            let at = first_tool(b)?;

            for hand in [true, false, true] {
                press(b, at)?;
                assert_eq!(b.read(|s| s.island.hand), hand, "{wide} wide");
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// The foot of a window, drawn again whenever anything in the bar changes.
struct Foot(Entity<u16>, Entity<bool>);

impl Render for Foot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let zoom = Zoom {
            percent: self.0.clone(),
            whole: self.1.clone(),
            open: false,
            key: Rc::new(|_, _| {}),
        };
        div()
            .size_full()
            .flex()
            .items_end()
            .justify_center()
            .child(ZoomTrigger(zoom))
    }
}

/// Resting on the zoom brings its help, though the bar is drawn again between.
#[gpui::test]
fn the_zoom_says_what_it_is(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(zephium_ui::Appearance::Light, cx);
    });
    let (foot, cx) = cx.add_window_view(|_, cx| Foot(cx.new(|_| 100), cx.new(|_| false)));
    cx.simulate_accessibility_activation();
    let window = cx.update(|w, _| w.viewport_size());
    // At the right end of its place, where the button stands.
    let at = point(
        window.width / 2. + size::control_s(),
        window.height - size::control_m() / 2.,
    );
    cx.simulate_mouse_move(at, None::<MouseButton>, Modifiers::default());
    cx.run_until_parked();
    foot.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    let tree = cx
        .update(|w, _| w.debug_a11y_tree_json())
        .unwrap_or_default();
    assert!(
        tree.contains(r#""role": "Tooltip""#),
        "no help came: {tree}"
    );
    assert!(tree.contains(r#""label": "Zoom""#));
}
