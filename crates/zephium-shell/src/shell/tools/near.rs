//! When the hidden card comes and when it goes, told by how the pointer moves.
//! It comes for a pointer that stays with the line of tools, not for one that
//! only crosses it on its way to the page's own left side or out of the
//! window.

use std::time::{Duration, Instant};

use gpui::{px, Pixels, Point};
use zephium_ui::tokens::size;

/// How long the pointer rests on the line before the card comes.
const REST: Duration = Duration::from_millis(70);
/// The same near the page, where a pointer that went too far turns back.
const BORDER: Duration = Duration::from_millis(260);
/// At the edge of the window nothing else can be meant.
const EDGE: Duration = Duration::from_millis(45);
/// Who moves along the line for so long is looking for something on it.
const ALONG: Duration = Duration::from_millis(300);
/// How long the card stays once the pointer has left it.
const STAYS: Duration = Duration::from_millis(480);
/// Moving less than this is resting.
const STILL: f64 = 4.;
/// How wide the side of the line is that borders on the page.
const NEXT_TO_PAGE: f32 = 12.;
/// A card that came by key stays until the pointer has gone this far.
const TOUCHED: f64 = 24.;

/// Where the pointer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Zone {
    /// On the line of tools.
    Line,
    /// On the card while it is out, or on something that came out of it.
    Card,
    Away,
}

/// What to do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    Come,
    Go,
    /// Nothing yet; ask again after this long.
    Later(Duration),
    Nothing,
}

#[derive(Default)]
pub(super) struct Near {
    /// Since when the pointer is on the line, and where it last came to rest.
    came: Option<Instant>,
    rest: Option<(Instant, Point<Pixels>)>,
    left: Option<Instant>,
    /// The card was sent away while the pointer was there, so it waits until
    /// the pointer has been elsewhere.
    sent: bool,
    called: Called,
}

/// Whether the card came by key, and where the pointer lay then.
#[derive(Clone, Copy, Default)]
enum Called {
    #[default]
    No,
    Now,
    At(Point<Pixels>),
}

impl Near {
    /// It came by key, with the pointer somewhere else.
    pub fn called(&mut self) {
        *self = Self {
            called: Called::Now,
            ..Self::default()
        };
    }

    pub fn send_away(&mut self) {
        *self = Self {
            sent: true,
            ..Self::default()
        };
    }

    /// Follows the pointer. `held` keeps the card out whatever it does.
    pub fn moved(
        &mut self,
        zone: Zone,
        at: Point<Pixels>,
        out: bool,
        held: bool,
        now: Instant,
    ) -> Turn {
        if let Called::Now = self.called {
            self.called = Called::At(at);
        }
        if let Called::At(from) = self.called {
            if zone == Zone::Away && (at - from).magnitude() < TOUCHED {
                return Turn::Nothing;
            }
            self.called = Called::No;
        }
        if zone == Zone::Away {
            self.came = None;
            self.rest = None;
            self.sent = false;
            if out && self.left.is_none() {
                self.left = Some(now);
            }
        } else {
            self.left = None;
            if !out && zone == Zone::Line {
                self.came.get_or_insert(now);
                let moved = self
                    .rest
                    .is_none_or(|(_, was)| (at - was).magnitude() > STILL);
                if moved {
                    self.rest = Some((now, at));
                }
            }
        }
        self.turn(out, held, now)
    }

    /// What is due by now.
    pub fn turn(&mut self, out: bool, held: bool, now: Instant) -> Turn {
        if out {
            let Some(left) = self.left else {
                return Turn::Nothing;
            };
            if held {
                self.left = Some(now);
                return Turn::Later(STAYS);
            }
            return match (left + STAYS).checked_duration_since(now) {
                Some(rest) if !rest.is_zero() => Turn::Later(rest),
                _ => {
                    self.left = None;
                    Turn::Go
                }
            };
        }
        self.left = None;
        let (Some(came), Some((since, at)), false) = (self.came, self.rest, self.sent) else {
            return Turn::Nothing;
        };
        let due = if at.x <= px(1.) {
            since + EDGE
        } else if at.x > size::tools() - px(NEXT_TO_PAGE) {
            since + BORDER
        } else {
            (since + REST).min(came + ALONG)
        };
        match due.checked_duration_since(now) {
            Some(rest) if !rest.is_zero() => Turn::Later(rest),
            _ => {
                self.came = None;
                self.rest = None;
                Turn::Come
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    /// Plays a pointer's way, a place every 8 ms as a mouse reports it, and
    /// says when the card came.
    fn plays(way: &[(f32, f32)], then: u64) -> Option<u64> {
        let start = Instant::now();
        let mut near = Near::default();
        let line = f32::from(size::tools());
        let mut at = start;
        for &(x, y) in way {
            let zone = if (0. ..line).contains(&x) {
                Zone::Line
            } else {
                Zone::Away
            };
            if near.moved(zone, point(px(x), px(y)), false, false, at) == Turn::Come {
                return Some((at - start).as_millis() as u64);
            }
            at += Duration::from_millis(8);
        }
        let end = at + Duration::from_millis(then);
        while at < end {
            if near.turn(false, false, at) == Turn::Come {
                return Some((at - start).as_millis() as u64);
            }
            at += Duration::from_millis(8);
        }
        None
    }

    fn line(from: (f32, f32), to: (f32, f32), steps: usize) -> Vec<(f32, f32)> {
        (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
            })
            .collect()
    }

    #[test]
    fn a_pointer_that_rests_on_the_line_brings_the_card() {
        let way = line((400., 300.), (28., 180.), 20);
        let came = plays(&way, 400).expect("came");
        assert!(came >= 160 && came < 300, "{came}");
        // Flung against the edge of the screen it is there sooner.
        let mut way = line((400., 300.), (0., 300.), 8);
        way.extend([(0., 301.); 4]);
        assert!(plays(&way, 400).expect("came") < 130);
    }

    #[test]
    fn a_pointer_on_its_way_past_the_line_does_not() {
        // Out of the window at the left.
        let mut way = line((500., 300.), (-40., 300.), 14);
        assert_eq!(plays(&way, 600), None);
        // To the page's own left side, a little too far, and back.
        way = line((500., 300.), (48., 310.), 18);
        way.extend([(48., 310.); 6]);
        way.extend(line((48., 310.), (66., 312.), 6));
        assert_eq!(plays(&way, 600), None);
        // Down along the page's left side, just outside the line.
        way = line((58., 100.), (56., 800.), 60);
        assert_eq!(plays(&way, 600), None);
    }

    #[test]
    fn it_goes_a_while_after_the_pointer_left_and_not_while_it_is_used() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let away = point(px(600.), px(300.));
        let mut near = Near::default();
        assert!(matches!(
            near.moved(Zone::Away, away, true, false, at(0)),
            Turn::Later(_)
        ));
        assert!(matches!(near.turn(true, false, at(400)), Turn::Later(_)));
        // Back in time, it stays.
        near.moved(Zone::Card, point(px(200.), px(300.)), true, false, at(410));
        assert_eq!(near.turn(true, false, at(900)), Turn::Nothing);
        near.moved(Zone::Away, away, true, false, at(1000));
        assert_eq!(near.turn(true, false, at(1500)), Turn::Go);
        // A menu, words being written or something in the hand hold it, and
        // it counts from when they let go.
        near.moved(Zone::Away, away, true, true, at(2000));
        assert!(matches!(near.turn(true, true, at(4000)), Turn::Later(_)));
        assert!(matches!(near.turn(true, false, at(4100)), Turn::Later(_)));
        assert_eq!(near.turn(true, false, at(4500)), Turn::Go);
    }

    #[test]
    fn called_by_key_it_waits_for_the_pointer_to_be_used() {
        let start = Instant::now();
        let mut near = Near::default();
        near.called();
        let mut at = |x: f32, ms: u64| {
            let now = start + Duration::from_millis(ms);
            near.moved(Zone::Away, point(px(x), px(300.)), true, false, now);
            near.turn(true, false, now + STAYS)
        };
        assert_eq!(at(600., 0), Turn::Nothing);
        assert_eq!(at(606., 5000), Turn::Nothing);
        assert_eq!(at(700., 9000), Turn::Go);
    }

    #[test]
    fn sent_away_under_the_pointer_it_waits_until_the_pointer_was_elsewhere() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let here = point(px(28.), px(180.));
        let mut near = Near::default();
        near.send_away();
        near.moved(Zone::Line, here, false, false, at(0));
        assert_eq!(near.turn(false, false, at(900)), Turn::Nothing);
        near.moved(
            Zone::Away,
            point(px(300.), px(180.)),
            false,
            false,
            at(1000),
        );
        near.moved(Zone::Line, here, false, false, at(1100));
        assert_eq!(near.turn(false, false, at(1200)), Turn::Come);
    }
}
