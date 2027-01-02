//! Where sun and moon stand at an hour of a day.

use std::f32::consts::{PI, TAU};

use jiff::Zoned;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::shell) struct Hour {
    /// How much of the day is over: 0 as the sun rises, 1 as it sets.
    pub day: f32,
    /// The same of the night. It means nothing by day.
    pub night: f32,
    /// How old the moon is: 0 new, a half full.
    pub moon: f32,
}

/// The middle of the zone a clock is in, in degrees. Near enough to know how
/// long its days are, and nothing has to ask where anybody is.
fn latitude(zone: &str) -> f32 {
    const SOUTH: [&str; 8] = [
        "Australia/",
        "Pacific/Auckland",
        "America/Argentina",
        "America/Buenos_Aires",
        "America/Santiago",
        "America/Montevideo",
        "America/Sao_Paulo",
        "Africa/Johannesburg",
    ];
    const MIDDLE: [&str; 9] = [
        "Africa/",
        "America/Bogota",
        "America/Lima",
        "America/Caracas",
        "Asia/Singapore",
        "Asia/Jakarta",
        "Asia/Manila",
        "Asia/Bangkok",
        "Asia/Kolkata",
    ];
    let among = |names: &[&str]| names.iter().any(|name| zone.starts_with(name));
    if among(&SOUTH) {
        -33.
    } else if among(&MIDDLE) {
        10.
    } else {
        44.
    }
}

impl Hour {
    pub fn of(now: &Zoned) -> Self {
        let zone = now.time_zone();
        let clock = f32::from(now.hour()) + f32::from(now.minute()) / 60.;
        let summer = zone.to_offset_info(now.timestamp()).dst().is_dst();
        let latitude = latitude(zone.iana_name().unwrap_or_default());
        let days = now.timestamp().as_second() as f64 / 86_400.;
        Self::at(
            clock - if summer { 1. } else { 0. },
            f32::from(now.day_of_year()),
            latitude,
            ((days - NEW_MOON) / MONTH).rem_euclid(1.) as f32,
        )
    }

    fn at(clock: f32, day: f32, latitude: f32, moon: f32) -> Self {
        let tilt = (-23.44 * (TAU * (day + 10.) / 365.).cos()).to_radians();
        let half = (-latitude.to_radians().tan() * tilt.tan()).clamp(-1., 1.);
        let long = half.acos() / PI * 24.;
        let rises = 12. - long / 2.;
        let after = (clock - rises).rem_euclid(24.);
        let dark = 24. - long;
        // The hour before it rises is still before the day, not after it.
        let since = if after > long + dark / 2. {
            after - 24.
        } else {
            after
        };
        Self {
            day: since / long,
            night: ((after - long) / dark).clamp(0., 1.),
            moon,
        }
    }

    /// How high the sun stands, in degrees.
    pub fn height(&self) -> f32 {
        if (-0.25..=1.25).contains(&self.day) {
            (62. * (PI * self.day).sin()).max(-30.)
        } else {
            -30.
        }
    }
}

/// A new moon, in days since 1970, and how long it takes to the next.
const NEW_MOON: f64 = 10_962.76;
const MONTH: f64 = 29.530_588;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_follows_clock_season_and_side_of_the_earth() {
        let winter = Hour::at(17.5, 5., 44., 0.);
        let summer = Hour::at(17.5, 180., 44., 0.);
        let south = Hour::at(17.5, 5., -33., 0.);
        assert!(winter.height() < 0. && summer.height() > 20. && south.height() > 15.);
        assert!((Hour::at(12., 80., 44., 0.).day - 0.5).abs() < 0.01);
        let before = Hour::at(5.5, 80., 44., 0.);
        assert!(before.day < 0. && before.height() > -12. && before.night > 0.9);
        assert!((Hour::at(0., 80., 44., 0.).night - 0.5).abs() < 0.02);
    }

    #[test]
    fn the_moon_has_the_phase_of_its_night() {
        // A full moon on 24 December 2026, a thin one before the new of 7 January.
        let age = |at: &str| Hour::of(&at.parse().expect("a time")).moon;
        assert!((age("2026-12-24T02:00[UTC]") - 0.5).abs() < 0.03);
        assert!((0.78..0.88).contains(&age("2027-01-02T12:00[UTC]")));
    }
}
