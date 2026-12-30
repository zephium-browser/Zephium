//! Finds room in a day for what has no hour yet.

use super::*;

/// How long a thing is planned for that nobody gave a length.
const SHORT: u16 = 30;
/// The hours a day is filled in, unless it is later than that already.
const MORNING: u16 = 9 * HOUR;
const EVENING: u16 = 18 * HOUR;
const NIGHT: u16 = 22 * HOUR;

/// Lays these lengths one after the other into what is free, each into the
/// first room that is long enough for it.
fn fit(taken: &[(u16, u16)], wants: &[u16], from: u16, until: u16) -> Vec<Option<u16>> {
    let mut taken = taken.to_vec();
    taken.sort_unstable();
    let mut found = Vec::with_capacity(wants.len());
    for &long in wants {
        let mut at = from.next_multiple_of(STEP);
        for &(begins, ends) in &taken {
            if begins >= at.saturating_add(long) {
                break;
            }
            at = at.max(ends.next_multiple_of(STEP));
        }
        let spot = (at.saturating_add(long) <= until).then_some(at);
        if let Some(at) = spot {
            taken.push((at, at + long));
            taken.sort_unstable();
        }
        found.push(spot);
    }
    found
}

impl Calendar {
    /// What this day still holds without an hour, and what was left over from
    /// the days before today.
    pub(super) fn any_time(&self, today: Date) -> Vec<&p::Planned> {
        let tasks = self.agenda.iter().flat_map(|a| &a.tasks);
        let here = |t: &&p::Planned| match t.date {
            _ if t.done => false,
            Some(day) if day == self.day => t.time.is_none(),
            Some(day) => self.day == today && day < today,
            None => false,
        };
        tasks.filter(here).collect()
    }
}

impl Shell {
    /// Puts these into the free hours of the day that is shown.
    pub(super) fn find_time(&mut self, ids: Vec<ResourceId>, cx: &mut Context<Self>) {
        let (today, now) = (self.today(), self.minute_now());
        let cal = self.calendar();
        let day = cal.day;
        let tasks: Vec<_> = ids.iter().filter_map(|id| cal.task(*id)).collect();
        let long = |t: &&p::Planned| {
            let long = t.minutes.unwrap_or(SHORT.into());
            long.clamp(STEP.into(), DAY.into()) as u16
        };
        let wants: Vec<_> = tasks.iter().map(long).collect();
        let ids: Vec<_> = tasks.iter().map(|t| t.id).collect();
        let slots = cal.agenda.iter().flat_map(|a| &a.tasks);
        let slots = slots.filter(|t| !ids.contains(&t.id));
        let slots = slots.filter_map(Slot::of).filter(|slot| slot.day == day);
        let taken: Vec<_> = slots.map(|slot| (slot.from, slot.to)).collect();
        let from = if day == today {
            now.max(MORNING)
        } else {
            MORNING
        };
        let mut found = fit(&taken, &wants, from, EVENING);
        // The evening is only asked where the day has no room.
        if found.iter().any(Option::is_none) {
            found = fit(&taken, &wants, from, NIGHT);
        }
        let mut times = Vec::new();
        let mut placed = Vec::new();
        for ((id, at), long) in ids.into_iter().zip(found).zip(wants) {
            if let Some(at) = at {
                self.calendar().put(id, Slot::new(day, at, at + long));
                times.push((clock(at), u32::from(long)));
                placed.push((id, at));
            }
        }
        let Some(first) = placed.iter().map(|(_, at)| *at).min() else {
            return self.notice("There is no free time left on this day", cx);
        };
        self.calendar().reveal(first);
        let ids = placed.into_iter().map(|(id, _)| id).collect();
        self.commit_plan(Edit::Change(ids, Change::Plan(day, times)), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_goes_into_the_first_room_that_is_long_enough() {
        let taken = [(600, 660), (540, 570)];
        // Half an hour before ten, an hour only after eleven.
        assert_eq!(
            fit(&taken, &[30, 60, 30], 540, 1080),
            [Some(570), Some(660), Some(720)]
        );
        // From the next quarter on, and never past the end.
        assert_eq!(fit(&[], &[30], 547, 1080), [Some(555)]);
        assert_eq!(fit(&[], &[60, 15], 1035, 1080), [None, Some(1035)]);
        // One lies inside another.
        assert_eq!(
            fit(&[(540, 720), (555, 570)], &[15], 540, 1080),
            [Some(720)]
        );
    }
}
