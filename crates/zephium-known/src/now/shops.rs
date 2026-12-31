//! Poland's trading Sundays and what a holiday closes, from a table of our
//! own after the law: ustawa z 10 stycznia 2018 r. o ograniczeniu handlu w
//! niedziele i święta, art. 7 ust. 1 as amended by Dz.U. 2024 poz. 1965, which
//! also made 24 December a holiday.

use jiff::{
    civil::{Date, Weekday},
    ToSpan,
};
use zephium_core::thing::{Credit, Fact};

use super::{written, MAX_DAYS};
use crate::say::Tongue;

const LAW: &str = "Dz.U. 2024 poz. 1965";
const LAW_PAGE: &str = "https://eli.gov.pl/eli/DU/2024/1965/ogl";

/// The first day of Easter, by the Gregorian rule.
pub(super) fn easter(year: i16) -> Option<Date> {
    let y = i32::from(year);
    let (a, b, c) = (y % 19, y / 100, y % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    Date::new(year, i8::try_from(month).ok()?, i8::try_from(day).ok()?).ok()
}

/// The last Sunday before this day.
fn sunday_before(day: Date) -> Option<Date> {
    day.yesterday().ok().and_then(|before| {
        let back = i64::from(before.weekday().to_sunday_zero_offset());
        before.checked_sub(back.days()).ok()
    })
}

/// The Sundays of a year on which shops may trade, in order.
pub(super) fn trading(year: i16) -> Vec<Date> {
    let mut sundays = Vec::new();
    // The last of January, April, June and August.
    for (month, after) in [(1, 2), (4, 5), (6, 7), (8, 9)] {
        let next = Date::new(year, after, 1).ok();
        sundays.extend(next.and_then(sunday_before).filter(|d| d.month() == month));
    }
    // The one before Easter.
    let easter = easter(year);
    sundays.extend(easter.and_then(sunday_before));
    // The three before Christmas Eve.
    let mut before = Date::new(year, 12, 24).ok();
    for _ in 0..3 {
        before = before.and_then(sunday_before);
        sundays.extend(before);
    }
    // A holiday stays one.
    sundays.retain(|d| d.weekday() == Weekday::Sunday && Some(*d) != easter);
    sundays.sort_unstable();
    sundays
}

/// What stays open where shops are closed by law (art. 6).
pub(super) fn closed_on_holidays(tongue: Tongue) -> [(String, String); 2] {
    let row = |label: &str, value: &str| (label.to_owned(), value.to_owned());
    [
        row(
            tongue.pick("Shops", "Sklepy", "Geschäfte"),
            tongue.pick(
                "closed; open: petrol stations, pharmacies, bakeries, shops where the owner serves",
                "zamknięte; działają m.in. stacje paliw, apteki, piekarnie, sklepy, gdzie sprzedaje właściciel",
                "geschlossen; offen u. a.: Tankstellen, Apotheken, Bäckereien, vom Inhaber geführte Läden",
            ),
        ),
        row(
            tongue.pick("Holy Saturday", "Wielka Sobota", "Karsamstag"),
            tongue.pick("shops close at 14:00", "sklepy do 14:00", "Geschäfte bis 14 Uhr"),
        ),
    ]
}

pub(super) fn sundays(country: &str, tongue: Tongue, today: Date) -> Option<Fact> {
    if country != "PL" {
        return None;
    }
    let name = tongue.pick(
        "Trading Sunday",
        "Niedziela handlowa",
        "Verkaufsoffener Sonntag",
    );
    let days = [today.year(), today.year() + 1]
        .into_iter()
        .flat_map(trading)
        .filter(|day| *day >= today)
        .take(MAX_DAYS)
        .map(|day| (written(day, day), name.to_owned()))
        .collect();
    let mut rows = closed_on_holidays(tongue).to_vec();
    let law = tongue.pick("Law", "Podstawa", "Gesetz");
    rows.push((law.to_owned(), LAW.to_owned()));
    Some(Fact {
        name: tongue
            .pick(
                "Next trading Sunday in Poland",
                "Najbliższa niedziela handlowa",
                "Nächster verkaufsoffener Sonntag in Polen",
            )
            .to_owned(),
        days,
        rows,
        url: LAW_PAGE.to_owned(),
        from: vec![Credit::new(LAW, LAW_PAGE)],
        ..Fact::default()
    })
}
