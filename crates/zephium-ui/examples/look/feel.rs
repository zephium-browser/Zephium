//! How long frames take while things move: the same events on every version,
//! off screen for the time a frame takes to build, and in the live window for
//! frames that came late.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    point, px, AnyWindowHandle, App, AppContext as _, AsyncWindowContext, Keystroke, Window,
};
use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};

use crate::studio::Studio;
use crate::window::pictures::Pictures;
use crate::window::{self, Workspace};

/// How often each movement is made.
const TIMES: usize = 20;
/// A frame of the fastest screens.
const FRAME: Duration = Duration::from_nanos(8_333_333);
/// Long enough for a movement to come to rest.
const REST: Duration = Duration::from_millis(400);

#[derive(Clone, Copy)]
enum Act {
    /// The pointer goes there; a negative `x` counts from the right.
    To(f32, f32),
    Press(MouseButton),
    Release(MouseButton),
    Key(&'static str),
}
use Act::{Key, Press, Release, To};

const LEFT: MouseButton = MouseButton::Left;
const RIGHT: MouseButton = MouseButton::Right;

/// A movement: its name, what starts it and what turns it back.
type Movement = (&'static str, &'static [Act], &'static [Act]);

const MOVEMENTS: &[Movement] = &[
    (
        "menu",
        &[To(-65., 28.), Press(LEFT), Release(LEFT)],
        &[Key("escape")],
    ),
    (
        "panel",
        &[To(-35., 28.), Press(LEFT), Release(LEFT)],
        &[Key("escape")],
    ),
    (
        "card menu",
        &[To(340., 92.), Press(RIGHT), Release(RIGHT)],
        &[Key("escape")],
    ),
    ("field", &[Key("cmd-l")], &[Key("escape")]),
    ("sidebar", &[Key("cmd-b")], &[Key("cmd-b")]),
    ("hover", &[To(340., 92.)], &[To(700., 600.)]),
];

fn act(act: Act, window: &mut Window, cx: &mut App) {
    let at = |x: f32, y: f32, window: &Window| {
        let x = if x < 0. {
            window.viewport_size().width + px(x)
        } else {
            px(x)
        };
        point(x, px(y))
    };
    let here = window.mouse_position();
    let modifiers = Modifiers::default();
    let event = match act {
        To(x, y) => PlatformInput::MouseMove(MouseMoveEvent {
            position: at(x, y, window),
            pressed_button: None,
            modifiers,
        }),
        Press(button) => PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: here,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        Release(button) => PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: here,
            modifiers,
            click_count: 1,
        }),
        Key(keys) => {
            if let Ok(stroke) = Keystroke::parse(keys) {
                window.dispatch_keystroke(stroke, cx);
            }
            return;
        }
    };
    window.dispatch_event(event, cx);
}

/// One line of results, in thousandths of a second.
fn tell(name: &str, mut times: Vec<Duration>, late: Option<usize>) {
    times.sort();
    let at = |part: f32| {
        let last = times.len().saturating_sub(1);
        let time = times.get((last as f32 * part).round() as usize);
        time.copied().unwrap_or_default().as_secs_f64() * 1e3
    };
    print!(
        "{name:<12}{:>6} frames  median {:>5.2}  p95 {:>5.2}  worst {:>5.2}",
        times.len(),
        at(0.5),
        at(0.95),
        at(1.),
    );
    match late {
        Some(late) => println!("  late {late}"),
        None => println!(),
    }
}

/// Lets one frame pass and says how long it took to build.
fn frame(studio: &mut Studio, window: AnyWindowHandle) -> anyhow::Result<Duration> {
    studio.cx.advance_clock(FRAME);
    studio.cx.run_until_parked();
    studio.cx.update_window(window, |_, window, cx| {
        window.simulate_next_frame(cx);
    })?;
    studio.cx.run_until_parked();
    studio.cx.update_window(window, |_, window, cx| {
        let start = Instant::now();
        window.draw(cx).clear(cx);
        start.elapsed()
    })
}

/// Times the building of each frame of every movement, at 120 a second.
pub fn build(studio: &mut Studio, pictures: &Pictures) -> anyhow::Result<()> {
    studio.cx.update(window::bind_keys);
    let pictures = pictures.clone();
    let window = studio.cx.open_window(window::SIZE, move |window, cx| {
        cx.new(|cx| Workspace::live(pictures, window, cx))
    })?;
    studio.refresh(window.into())?;
    let count = REST.as_nanos() / FRAME.as_nanos();
    let mut still = Vec::new();
    for _ in 0..count {
        still.push(frame(studio, window.into())?);
    }
    tell("at work", still, None);
    for (name, there, back) in MOVEMENTS {
        let mut times = Vec::new();
        for _ in 0..TIMES {
            for acts in [there, back] {
                for step in *acts {
                    studio
                        .cx
                        .update_window(window.into(), |_, window, cx| act(*step, window, cx))?;
                }
                for _ in 0..count {
                    times.push(frame(studio, window.into())?);
                }
            }
        }
        tell(name, times, None);
    }
    Ok(())
}

/// When each frame of the live window came.
type Beats = Rc<RefCell<Vec<Instant>>>;

fn listen(beats: Beats, window: &Window) {
    window.on_next_frame(move |window, _| {
        beats.borrow_mut().push(Instant::now());
        // Ends with the script, which holds the other end.
        if Rc::strong_count(&beats) > 1 {
            listen(beats, window);
        }
    });
}

/// Makes every movement in the live window, tells which frames came late and
/// closes it.
pub async fn live(cx: &mut AsyncWindowContext) -> anyhow::Result<()> {
    let beats = Beats::default();
    cx.background_executor().timer(Duration::from_secs(1)).await;
    cx.update(|window, _| listen(beats.clone(), window))?;
    cx.background_executor().timer(REST).await;
    let usual = {
        let mut gaps = gaps(&beats.take());
        gaps.sort();
        gaps.get(gaps.len() / 2).copied().unwrap_or(FRAME)
    };
    println!("a frame every {:.2} ms", usual.as_secs_f64() * 1e3);
    for (name, there, back) in MOVEMENTS {
        let mut all = Vec::new();
        for _ in 0..TIMES {
            for acts in [there, back] {
                beats.take();
                for step in *acts {
                    cx.update(|window, cx| act(*step, window, cx))?;
                }
                cx.background_executor().timer(REST).await;
                all.extend(gaps(&beats.take()));
            }
        }
        let late = all.iter().filter(|gap| **gap > usual.mul_f32(1.5)).count();
        tell(name, all, Some(late));
    }
    cx.update(|_, cx| cx.quit())?;
    Ok(())
}

fn gaps(beats: &[Instant]) -> Vec<Duration> {
    beats.windows(2).map(|pair| pair[1] - pair[0]).collect()
}
