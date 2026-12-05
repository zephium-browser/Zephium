//! The trackpad's own account of a sideways swipe over the sidebar column.
//! A local scroll monitor reads the phases the DOM never sees and forwards
//! only what a swipe needs: when the fingers land, where they travel and when
//! they lift. Momentum belongs to the gesture that made it and is not sent, so
//! fingers landing mid-momentum begin a new gesture at once.
//!
//! Fingers count as over the column only where the pointer reaches the chrome
//! itself, so a hidden sidebar's card that has slid away leaves its place to
//! the page.
//!
//! The same monitor reads whole swipes, the back and forward a mouse's side
//! buttons send. Over the column they step to the neighbouring space instead
//! of reaching the chrome, which has no history of its own to walk; over a
//! page they are left alone and go back or forward there.
use std::cell::RefCell;
use std::ptr::NonNull;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventPhase, NSEventType, NSWindow};
use objc2_foundation::{MainThreadMarker, NSPoint, NSString};
use objc2_web_kit::WKWebView;

use crate::swipe::{SwipeNudge, SwipePhase, SwipeScroll};

/// Travel before the gesture's axis is judged, and how much more sideways
/// than vertical it must then be; the same judgment the frame makes.
const PROBE: f64 = 6.0;
const DOMINANCE: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Region {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Region {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stance {
    Idle,
    Probing { sx: f64, sy: f64 },
    Forwarding,
    Declined,
}

/// What the fingers just did, as the monitor reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Touch {
    began: bool,
    ended: bool,
    dx: f64,
    dy: f64,
    inside: bool,
}

/// Advances the stance by one scroll event and says what to forward.
fn step(stance: Stance, touch: Touch) -> (Stance, Option<SwipePhase>) {
    let heard = following(stance);
    let mut stance = stance;
    let mut forward = None;
    if touch.began {
        let landed = matches!(stance, Stance::Probing { sx, sy } if sx == 0.0 && sy == 0.0);
        if !landed {
            stance = if touch.inside {
                Stance::Probing { sx: 0.0, sy: 0.0 }
            } else {
                Stance::Declined
            };
            if touch.inside {
                forward = Some(SwipePhase::Began);
            }
        }
    }
    match stance {
        Stance::Probing { sx, sy } if touch.dx != 0.0 || touch.dy != 0.0 => {
            let (sx, sy) = (sx + touch.dx, sy + touch.dy);
            stance = if sx.abs() + sy.abs() < PROBE {
                Stance::Probing { sx, sy }
            } else if sx.abs() >= DOMINANCE * sy.abs() {
                Stance::Forwarding
            } else {
                Stance::Declined
            };
            if stance != Stance::Declined {
                forward = Some(if touch.began && forward.is_some() {
                    SwipePhase::Began
                } else {
                    SwipePhase::Changed
                });
            }
        }
        Stance::Forwarding if touch.dx != 0.0 || touch.dy != 0.0 => {
            forward = Some(SwipePhase::Changed)
        }
        _ => {}
    }
    if touch.ended {
        if following(stance) {
            forward = Some(SwipePhase::Lifted);
        }
        stance = Stance::Idle;
    }
    if stance == Stance::Declined && forward == Some(SwipePhase::Began) {
        // Judged vertical as they landed: the frame never needs to hear them.
        forward = None;
    } else if heard && !following(stance) && forward.is_none() {
        // Fingers the frame heard land are no longer a swipe, as a vertical
        // scroll is not: every landing it hears is followed by a lift.
        forward = Some(SwipePhase::Lifted);
    }
    (stance, forward)
}

/// Whether the frame has heard these fingers land and not yet lift.
fn following(stance: Stance) -> bool {
    matches!(stance, Stance::Probing { .. } | Stance::Forwarding)
}

/// The step a whole swipe asks for: back (-1) or forward (1). AppKit gives a
/// back swipe a positive `deltaX`; one that is mostly vertical asks for none.
fn nudge_step(dx: f64, dy: f64) -> Option<i8> {
    if !dx.is_finite() || !dy.is_finite() || dx == 0.0 || dx.abs() <= dy.abs() {
        return None;
    }
    Some(if dx > 0.0 { -1 } else { 1 })
}

/// A height in the chrome's own points, measured down from its top edge.
fn from_top(y: f64, flipped: bool, height: f64) -> f64 {
    if flipped {
        y
    } else {
        height - y
    }
}

/// Whether a whole swipe is meant for the chrome's window: one it names, or
/// none while that window is key, as a swipe a mouse posts may name none.
fn aimed(names_chrome: Option<bool>, key: bool) -> bool {
    match names_chrome {
        Some(same) => same,
        None => key,
    }
}

/// Whether a swipe is the column's, a whole one or fingers landing: the
/// pointer within its region and the view it reaches part of the chrome. The
/// region can outlast a column that slid away, as a hidden sidebar's card
/// does, and the page then under the pointer keeps its swipes and its back
/// and forward.
fn claims(inside: bool, hits_chrome: Option<bool>) -> bool {
    inside && hits_chrome == Some(true)
}

struct Live {
    monitor: Retained<AnyObject>,
    chrome: Weak<WKWebView>,
    generation: u64,
    region: Region,
    stance: Stance,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
}

fn observe(event: &NSEvent) {
    if !event.hasPreciseScrollingDeltas() || !event.momentumPhase().is_empty() {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let phase = event.phase();
    let script = LIVE.with(|live| {
        let mut live = live.try_borrow_mut().ok()?;
        let live = live.as_mut()?;
        let chrome = live.chrome.load()?;
        let window = chrome.window()?;
        if !event
            .window(mtm)
            .is_some_and(|w| std::ptr::eq(&*w, &*window))
        {
            return None;
        }
        let at = chrome.convertPoint_fromView(event.locationInWindow(), None);
        let y = from_top(at.y, chrome.isFlipped(), chrome.bounds().size.height);
        let fingers = if event.isDirectionInvertedFromDevice() {
            1.0
        } else {
            -1.0
        };
        let began = phase.intersects(NSEventPhase::Began | NSEventPhase::MayBegin);
        // Where the fingers land decides the gesture, so only a landing pays
        // for the hit test.
        let inside = began && {
            let within = live.region.contains(at.x, y);
            claims(
                within,
                within
                    .then(|| reaches_chrome(&window, &chrome, event.locationInWindow()))
                    .flatten(),
            )
        };
        let touch = Touch {
            began,
            ended: phase.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled),
            dx: event.scrollingDeltaX() * fingers,
            dy: event.scrollingDeltaY(),
            inside,
        };
        let (stance, forward) = step(live.stance, touch);
        live.stance = stance;
        let forward = forward?;
        let detail = SwipeScroll {
            phase: forward,
            dx: touch.dx,
            dy: touch.dy,
            time: event.timestamp() * 1000.0,
        };
        let detail = serde_json::to_string(&detail).ok()?;
        Some((
            chrome,
            format!("window.dispatchEvent(new CustomEvent('zephium:swipe',{{detail:{detail}}}))"),
        ))
    });
    if let Some((chrome, script)) = script {
        // SAFETY: main-thread evaluation in the chrome view that owns the region.
        unsafe { chrome.evaluateJavaScript_completionHandler(&NSString::from_str(&script), None) };
    }
}

/// Whether the view at `pointer`, in window points, is part of the chrome
/// rather than a page now over the place the column was; `None` when nothing
/// is there to ask.
fn reaches_chrome(window: &NSWindow, chrome: &WKWebView, pointer: NSPoint) -> Option<bool> {
    let content = window.contentView()?;
    // SAFETY: main-thread read of the window's own frame view.
    let point = match unsafe { content.superview() } {
        Some(frame) => frame.convertPoint_fromView(pointer, None),
        None => pointer,
    };
    Some(content.hitTest(point)?.isDescendantOf(chrome))
}

/// Steps a space for a whole swipe over the column, and says whether it did,
/// so the monitor keeps that swipe from the chrome.
fn nudge(event: &NSEvent) -> bool {
    let Some(step) = nudge_step(event.deltaX(), event.deltaY()) else {
        return false;
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let script = LIVE.with(|live| {
        let live = live.try_borrow().ok()?;
        let live = live.as_ref()?;
        let chrome = live.chrome.load()?;
        let window = chrome.window()?;
        let names_chrome = event
            .window(mtm)
            .map(|target| std::ptr::eq(&*target, &*window));
        if !aimed(names_chrome, window.isKeyWindow()) {
            return None;
        }
        // Where the pointer stands now, which a posted swipe need not record.
        let pointer = window.mouseLocationOutsideOfEventStream();
        let at = chrome.convertPoint_fromView(pointer, None);
        let y = from_top(at.y, chrome.isFlipped(), chrome.bounds().size.height);
        let inside = live.region.contains(at.x, y);
        let hits_chrome = inside
            .then(|| reaches_chrome(&window, &chrome, pointer))
            .flatten();
        if !claims(inside, hits_chrome) {
            return None;
        }
        let detail = serde_json::to_string(&SwipeNudge { step }).ok()?;
        Some((
            chrome,
            format!(
                "window.dispatchEvent(new CustomEvent('zephium:swipe-nudge',{{detail:{detail}}}))"
            ),
        ))
    });
    let Some((chrome, script)) = script else {
        return false;
    };
    // SAFETY: main-thread evaluation in the chrome view that owns the region.
    unsafe { chrome.evaluateJavaScript_completionHandler(&NSString::from_str(&script), None) };
    true
}

/// Starts reading swipes over `region` of this chrome, or stops when it is
/// `None`. Returns whether the native stream is live.
pub(super) fn configure(
    chrome: &Retained<WKWebView>,
    generation: u64,
    region: Option<Region>,
) -> bool {
    let region = region.filter(|region| {
        [region.x, region.y, region.width, region.height]
            .iter()
            .all(|value| value.is_finite())
            && region.width > 0.0
            && region.height > 0.0
    });
    let Some(region) = region else {
        dispose(None);
        return false;
    };
    let updated = LIVE.with(|live| {
        let mut live = live.try_borrow_mut().ok()?;
        let live = live.as_mut().filter(|live| live.generation == generation)?;
        live.region = region;
        Some(())
    });
    if updated.is_some() {
        return true;
    }
    dispose(None);
    let handler = block2::RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: the local monitor lends its event throughout this callback.
        let taken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let event = unsafe { event.as_ref() };
            if event.r#type() == NSEventType::Swipe {
                nudge(event)
            } else {
                observe(event);
                false
            }
        }))
        .unwrap_or(false);
        if taken {
            std::ptr::null_mut()
        } else {
            event.as_ptr()
        }
    });
    // SAFETY: an app-local main-thread monitor; it consumes only a whole swipe
    // it has turned into a space step, and never a scroll.
    let Some(monitor) = (unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(
            NSEventMask::ScrollWheel | NSEventMask::Swipe,
            &handler,
        )
    }) else {
        return false;
    };
    LIVE.with(|live| {
        *live.borrow_mut() = Some(Live {
            monitor,
            chrome: Weak::from_retained(chrome),
            generation,
            region,
            stance: Stance::Idle,
        });
    });
    true
}

/// Stops the monitor, for this chrome generation only when one is named.
pub(super) fn dispose(generation: Option<u64>) {
    let old = LIVE.with(|live| {
        let mut live = live.try_borrow_mut().ok()?;
        if generation.is_some_and(|generation| {
            live.as_ref()
                .is_some_and(|live| live.generation != generation)
        }) {
            return None;
        }
        live.take()
    });
    if let Some(old) = old {
        // SAFETY: this exact main-thread registration is removed once.
        unsafe { NSEvent::removeMonitor(&old.monitor) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: Touch = Touch {
        began: true,
        ended: false,
        dx: 0.0,
        dy: 0.0,
        inside: true,
    };
    const UP: Touch = Touch {
        began: false,
        ended: true,
        dx: 0.0,
        dy: 0.0,
        inside: true,
    };
    fn drag(dx: f64, dy: f64) -> Touch {
        Touch {
            began: false,
            ended: false,
            dx,
            dy,
            inside: true,
        }
    }

    #[test]
    fn a_sideways_swipe_is_forwarded_from_landing_to_lifting() {
        let (stance, sent) = step(Stance::Idle, DOWN);
        assert_eq!(sent, Some(SwipePhase::Began));
        let (stance, sent) = step(stance, drag(4.0, 0.0));
        assert_eq!(sent, Some(SwipePhase::Changed));
        let (stance, sent) = step(stance, drag(4.0, 1.0));
        assert_eq!(
            (stance, sent),
            (Stance::Forwarding, Some(SwipePhase::Changed))
        );
        let (stance, sent) = step(stance, drag(9.0, 0.0));
        assert_eq!(sent, Some(SwipePhase::Changed));
        assert_eq!(step(stance, UP), (Stance::Idle, Some(SwipePhase::Lifted)));
    }

    #[test]
    fn a_vertical_scroll_is_let_go_once_and_then_stays_quiet() {
        let (stance, _) = step(Stance::Idle, DOWN);
        let (stance, sent) = step(stance, drag(1.0, 8.0));
        assert_eq!((stance, sent), (Stance::Declined, Some(SwipePhase::Lifted)));
        assert_eq!(step(stance, drag(0.0, 12.0)), (Stance::Declined, None));
        assert_eq!(step(stance, UP), (Stance::Idle, None));
    }

    #[test]
    fn a_scroll_judged_vertical_as_it_lands_is_never_heard() {
        let vertical = Touch { dy: 9.0, ..DOWN };
        assert_eq!(step(Stance::Idle, vertical), (Stance::Declined, None));
    }

    #[test]
    fn every_landing_the_frame_hears_is_followed_by_a_lift() {
        let gestures: [&[Touch]; 4] = [
            &[DOWN, drag(4.0, 0.0), drag(9.0, 0.0), UP],
            &[DOWN, drag(1.0, 8.0), drag(0.0, 12.0), UP],
            &[DOWN, UP],
            &[
                DOWN,
                drag(2.0, 0.0),
                Touch {
                    inside: false,
                    ..DOWN
                },
                UP,
            ],
        ];
        for gesture in gestures {
            let mut stance = Stance::Idle;
            let mut down = 0;
            for touch in gesture {
                let (next, sent) = step(stance, *touch);
                stance = next;
                match sent {
                    Some(SwipePhase::Began) => down += 1,
                    Some(SwipePhase::Lifted) => down -= 1,
                    _ => {}
                }
                assert!((0..=1).contains(&down), "{gesture:?}");
            }
            assert_eq!(down, 0, "{gesture:?}");
        }
    }

    #[test]
    fn heights_are_measured_from_the_chrome_top_either_way_up() {
        assert_eq!(from_top(30.0, true, 800.0), 30.0);
        assert_eq!(from_top(30.0, false, 800.0), 770.0);
        let column = Region {
            x: 0.0,
            y: 0.0,
            width: 240.0,
            height: 100.0,
        };
        // Near the top of an unflipped chrome is near the column's top.
        assert!(column.contains(10.0, from_top(780.0, false, 800.0)));
        assert!(!column.contains(10.0, from_top(30.0, false, 800.0)));
        assert!(!column.contains(300.0, from_top(780.0, false, 800.0)));
    }

    #[test]
    fn a_whole_swipe_goes_only_to_the_chrome_window_or_the_key_one() {
        assert!(aimed(Some(true), false));
        assert!(!aimed(Some(false), true));
        assert!(aimed(None, true));
        assert!(!aimed(None, false));
    }

    #[test]
    fn only_chrome_the_pointer_reaches_inside_the_column_takes_a_whole_swipe() {
        assert!(claims(true, Some(true)));
        // A page now where a hidden card used to be keeps its history.
        assert!(!claims(true, Some(false)));
        assert!(!claims(true, None));
        assert!(!claims(false, Some(true)));
        assert!(!claims(false, None));
    }

    #[test]
    fn fingers_landing_mid_gesture_begin_a_new_one() {
        let (stance, _) = step(Stance::Idle, DOWN);
        let (stance, _) = step(stance, drag(20.0, 0.0));
        assert_eq!(stance, Stance::Forwarding);
        let (stance, sent) = step(stance, DOWN);
        assert_eq!(
            (stance, sent),
            (
                Stance::Probing { sx: 0.0, sy: 0.0 },
                Some(SwipePhase::Began)
            )
        );
    }

    #[test]
    fn a_touch_before_the_scroll_begins_is_not_a_second_landing() {
        let (stance, sent) = step(Stance::Idle, DOWN);
        assert_eq!(sent, Some(SwipePhase::Began));
        assert_eq!(step(stance, DOWN), (stance, None));
    }

    #[test]
    fn a_gesture_that_lands_outside_the_region_is_never_forwarded() {
        let outside = Touch {
            inside: false,
            ..DOWN
        };
        let (stance, sent) = step(Stance::Idle, outside);
        assert_eq!((stance, sent), (Stance::Declined, None));
        assert_eq!(step(stance, drag(30.0, 0.0)), (Stance::Declined, None));
    }

    #[test]
    fn a_whole_swipe_steps_back_for_a_positive_delta_and_forward_for_a_negative_one() {
        assert_eq!(nudge_step(1.0, 0.0), Some(-1));
        assert_eq!(nudge_step(-1.0, 0.0), Some(1));
        assert_eq!(nudge_step(0.5, -0.25), Some(-1));
    }

    #[test]
    fn a_whole_swipe_that_is_not_sideways_steps_nowhere() {
        assert_eq!(nudge_step(0.0, 0.0), None);
        assert_eq!(nudge_step(0.0, 1.0), None);
        assert_eq!(nudge_step(1.0, 1.0), None);
        assert_eq!(nudge_step(0.2, -1.0), None);
        assert_eq!(nudge_step(f64::NAN, 0.0), None);
        assert_eq!(nudge_step(f64::INFINITY, 0.0), None);
        assert_eq!(nudge_step(1.0, f64::NAN), None);
    }

    #[test]
    fn a_swipe_cancelled_before_it_is_judged_still_lifts() {
        let (stance, _) = step(Stance::Idle, DOWN);
        assert_eq!(step(stance, UP), (Stance::Idle, Some(SwipePhase::Lifted)));
    }
}
