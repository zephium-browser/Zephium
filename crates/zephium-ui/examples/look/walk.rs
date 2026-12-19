//! The live window used without hands: real pointer and key events off screen,
//! with a picture where something should have happened.

use std::time::Duration;

use gpui::{
    point, px, AnyWindowHandle, AppContext as _, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent,
};

use crate::studio::Studio;
use crate::window::pictures::Pictures;
use crate::window::{self, Workspace};

#[derive(Clone, Copy)]
enum Step {
    To(f32, f32),
    Press(MouseButton),
    Release(MouseButton),
    Keys(&'static str),
    Type(&'static str),
    Scroll(f32, f32),
    Wait(u64),
    Shot(&'static str),
}
use Step::{Keys, Press, Release, Scroll, Shot, To, Type, Wait};

const LEFT: MouseButton = MouseButton::Left;
const RIGHT: MouseButton = MouseButton::Right;
/// Long enough for every movement to come to rest.
const REST: u64 = 900;

const WALK: &[Step] = &[
    Shot("start"),
    // Hover and press.
    To(1375., 28.),
    Shot("hover-share"),
    Press(LEFT),
    Wait(60),
    Shot("share-opening"),
    Wait(REST),
    Shot("share-open"),
    Release(LEFT),
    Keys("down"),
    Wait(REST),
    Shot("share-by-keys"),
    Keys("escape"),
    Wait(REST),
    // A card carried by hand.
    To(340., 92.),
    Wait(50),
    Shot("hover-card"),
    Press(LEFT),
    To(380., 130.),
    To(420., 180.),
    Wait(REST),
    Shot("card-in-hand"),
    Release(LEFT),
    Wait(REST),
    Shot("card-put-down"),
    // Its menu, and the menu in the menu.
    Press(RIGHT),
    Release(RIGHT),
    Wait(REST),
    To(500., 258.),
    Wait(REST),
    Shot("card-menu"),
    To(700., 290.),
    Wait(REST),
    Shot("card-submenu"),
    Keys("escape"),
    Keys("escape"),
    Wait(REST),
    // The field: opened, typed in, read by keys, closed.
    Keys("cmd-l"),
    Wait(REST),
    Shot("field-open"),
    Type("tokyo"),
    Wait(REST),
    Keys("down"),
    Wait(60),
    Shot("field-typed"),
    Wait(REST),
    Keys("escape"),
    Wait(90),
    Shot("field-closing"),
    Wait(REST),
    Shot("field-closed"),
    // Another workspace.
    To(80., 450.),
    Press(LEFT),
    Release(LEFT),
    Wait(80),
    Shot("workspace-going"),
    Wait(REST),
    Shot("workspace"),
    // The panel with the choice, the slider and the switches.
    To(1405., 28.),
    Press(LEFT),
    Release(LEFT),
    Wait(REST),
    Shot("panel"),
    Keys("tab"),
    Keys("tab"),
    Keys("right"),
    Keys("right"),
    Keys("tab"),
    Keys("space"),
    Wait(REST),
    Shot("panel-by-keys"),
    Keys("escape"),
    Wait(REST),
    Keys("cmd-d"),
    Wait(REST),
    Shot("day"),
    Keys("cmd-b"),
    Wait(90),
    Shot("sidebar-going"),
    Wait(REST),
    Shot("sidebar-gone"),
    Keys("cmd-n"),
    Wait(REST),
    Shot("new-workspace"),
    Keys("cmd-b"),
    Wait(REST),
    To(800., 700.),
    Scroll(0., -160.),
    Wait(REST),
    Keys("tab"),
    Wait(REST),
    Shot("focus"),
];

/// Walks through the window and writes what it sees.
pub fn write(studio: &mut Studio, pictures: &Pictures) -> anyhow::Result<()> {
    studio.cx.update(window::bind_keys);
    let pictures = pictures.clone();
    let window: AnyWindowHandle = studio
        .cx
        .open_window(window::SIZE, move |window, cx| {
            cx.new(|cx| Workspace::live(pictures, window, cx))
        })?
        .into();
    studio.refresh(window)?;
    let mut at = Point::default();
    let mut shots = 0;
    let mut held = None;
    for step in WALK {
        match *step {
            To(x, y) => {
                at = point(px(x), px(y));
                send(studio, window, moved(at, held))?;
            }
            Press(button) => {
                held = Some(button);
                let event = PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                });
                send(studio, window, event)?;
            }
            Release(button) => {
                held = None;
                let event = PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                });
                send(studio, window, event)?;
            }
            Keys(keys) => key(studio, window, Keystroke::parse(keys)?)?,
            Type(words) => {
                for letter in words.chars() {
                    let letter = letter.to_string();
                    let stroke = Keystroke {
                        key: letter.clone(),
                        key_char: Some(letter),
                        ..Keystroke::default()
                    };
                    key(studio, window, stroke)?;
                }
            }
            Scroll(x, y) => {
                let event = PlatformInput::Scroll(ScrollEvent {
                    position: at,
                    delta: ScrollDelta::Pixels(point(px(x), px(y))),
                    ..Default::default()
                });
                send(studio, window, event)?;
            }
            Wait(time) => wait(studio, window, time)?,
            Shot(name) => {
                shots += 1;
                studio.refresh(window)?;
                let image = studio.cx.capture_screenshot(window)?;
                studio.save(&format!("walk-{shots:02}-{name}"), &image)?;
            }
        }
    }
    studio
        .cx
        .update_window(window, |_, window, _| window.remove_window())
}

fn moved(at: Point<Pixels>, held: Option<MouseButton>) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position: at,
        pressed_button: held,
        modifiers: Modifiers::default(),
    })
}

fn send(studio: &mut Studio, window: AnyWindowHandle, event: PlatformInput) -> anyhow::Result<()> {
    studio.cx.update_window(window, |_, window, cx| {
        window.dispatch_event(event, cx);
    })?;
    studio.cx.run_until_parked();
    studio.refresh(window)
}

fn key(studio: &mut Studio, window: AnyWindowHandle, stroke: Keystroke) -> anyhow::Result<()> {
    studio.cx.update_window(window, |_, window, cx| {
        window.dispatch_keystroke(stroke, cx);
    })?;
    studio.cx.run_until_parked();
    studio.refresh(window)
}

/// Lets time pass the way a screen shows it, frame by frame.
fn wait(studio: &mut Studio, window: AnyWindowHandle, time: u64) -> anyhow::Result<()> {
    const FRAME: u64 = 16;
    let mut left = time;
    while left > 0 {
        let step = left.min(FRAME);
        studio.cx.advance_clock(Duration::from_millis(step));
        studio.cx.run_until_parked();
        studio.refresh(window)?;
        left -= step;
    }
    Ok(())
}
