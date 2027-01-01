//! The days before today, as they were left. The last week stands by itself
//! and what is older by its month.

use zephium_core::tasks::Date;

use super::super::places::words;
use super::*;

/// How many days stand by themselves.
const NEAR: usize = 6;

pub(super) fn day_key(id: WorkspaceId) -> RowKey {
    RowKey::Day(u128::from_be_bytes(id.bytes()))
}

fn month_of(day: Date) -> u32 {
    u32::from(day.year()) * 100 + u32::from(day.month())
}

/// "Yesterday", or the day of the week. Which one it was stands on its leaf.
fn called(day: Date, today: Date) -> SharedString {
    if today.add_days(-1) == Some(day) {
        return "Yesterday".into();
    }
    let whole = words::say_whole_day(day);
    let weekday = whole.split_once(',').map(|(weekday, _)| weekday.to_owned());
    weekday.unwrap_or(whole).into()
}

impl Shell {
    pub(super) fn is_past(&self, id: WorkspaceId) -> bool {
        self.store
            .state
            .places
            .days
            .iter()
            .any(|day| day.workspace == id)
    }

    /// The days, under one heading.
    pub(super) fn day_rows(&self) -> Vec<SidebarRow> {
        let days = &self.store.state.places.days;
        if days.is_empty() || self.store.link.private {
            return Vec::new();
        }
        let today = self.today();
        let row = |past: &zephium_core::product::PastDay| {
            let lead = Lead::Leaf(past.day.day());
            let mut row = SidebarRow::new(day_key(past.workspace), called(past.day, today), lead);
            // What got finished is remembered best, then where one was.
            let told: Vec<&str> = past
                .done
                .iter()
                .take(1)
                .chain(past.about.iter().take(3).map(|took| &took.name))
                .map(|s| &**s)
                .collect();
            row.about = (!told.is_empty()).then(|| told.join(", ").into());
            row
        };
        let mut rows = vec![SidebarRow::new(
            RowKey::Head(1),
            self.tr("Earlier"),
            Lead::Sign(Sign::Calendar),
        )];
        rows.extend(days.iter().take(NEAR).map(row));
        let mut months: Vec<SidebarRow> = Vec::new();
        for past in days.iter().skip(NEAR) {
            let month = month_of(past.day);
            let key = RowKey::Month(month);
            if months.last().is_none_or(|row| row.key != key) {
                let name = words::say_month(past.day);
                let this_year = past.day.year() == today.year();
                let begun = days.iter().take(NEAR).any(|d| month_of(d.day) == month);
                let name = match name.rsplit_once(' ') {
                    Some((month, _)) if begun => format!("Earlier in {month}"),
                    Some((month, _)) if this_year => month.to_owned(),
                    _ => name,
                };
                let mut row = SidebarRow::new(key, name, Lead::Sign(Sign::Calendar));
                let here = self.workspace();
                let holds = days
                    .iter()
                    .skip(NEAR)
                    .any(|d| month_of(d.day) == month && Some(d.workspace) == here);
                row.arrow = Some(holds || self.side.months.contains(&month));
                months.push(row);
            }
            if let Some(of) = months.last_mut() {
                of.inside.push(row(past));
            }
        }
        rows.extend(months);
        rows
    }
}
