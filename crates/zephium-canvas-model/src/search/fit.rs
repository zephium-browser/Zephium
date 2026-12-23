//! What was asked last stands whole in the window, down to its last row. What
//! has no room there waits until it is asked for.

use super::{sheet, stills_high, watched, SheetPlace, SheetPlan};

/// Fewer pages are no choice, and fewer rows are no group.
const PAGES: usize = 3;
const ROWS: usize = 2;
/// The pictures of a thing are still looked at when they stand this high.
const STILLS: f32 = 168.;
/// And this low they are only there before what it is about would go.
const LEAST: f32 = 132.;

/// How much of a plan stands in a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    pub pages: usize,
    /// How many rows of each group, or none of it.
    pub side: Vec<usize>,
    /// How much lower than usual its pictures stand.
    pub low: f32,
}

impl Fit {
    fn whole(plan: &SheetPlan) -> Self {
        Self {
            pages: plan.pages.len(),
            side: plan.side.iter().map(|group| group.rows.len()).collect(),
            low: 0.,
        }
    }

    /// All of it, but for cards that stand across: those are one line until
    /// more is asked for, so that one is never left alone under the others.
    fn first(plan: &SheetPlan) -> Self {
        let mut fit = Self::whole(plan);
        let (line, _) = watched(plan.breadth.whole);
        for (group, rows) in plan.side.iter().zip(&mut fit.side) {
            if group.across {
                *rows = (*rows).min(line);
            }
        }
        fit
    }

    /// The plan with no more than this.
    fn of(&self, plan: &SheetPlan) -> SheetPlan {
        let mut plan = plan.clone();
        plan.pages.truncate(self.pages);
        plan.low = self.low;
        for (group, rows) in plan.side.iter_mut().zip(&self.side) {
            group.rows.truncate(*rows);
        }
        plan.side.retain(|group| !group.rows.is_empty());
        plan
    }

    /// Takes away one of what ends last. The pages are what it is about, so
    /// what stands beside or under them goes first.
    fn give_way(&mut self, plan: &SheetPlan, place: &SheetPlace, high: f32) -> bool {
        let left = (0..self.side.len()).filter(|i| self.side[*i] > 0);
        let ends = left.zip(&place.side).map(|(i, (_, rows))| {
            let end = rows.iter().map(|row| row.end().y).fold(0., f32::max);
            (i, end)
        });
        // What leads is what was asked for, and stays.
        let last = ends.filter(|(i, end)| *end > high && !plan.side[*i].leads);
        if let Some((i, _)) = last.max_by(|a, b| a.1.total_cmp(&b.1)) {
            let rows = &mut self.side[i];
            // Fewer cards in a line are no lower, so they go together.
            let least = if plan.side[i].cards { 1 } else { ROWS };
            let fewer = *rows > least && !plan.side[i].across;
            *rows = if fewer { *rows - 1 } else { 0 };
            return true;
        }
        let fewer = match plan.cards {
            Some(cards) => {
                let over = usize::from(cards.own > 0.) + usize::from(cards.tells);
                let (across, _) = plan.breadth.cards(cards.first);
                let rows = self.pages.saturating_sub(over).div_ceil(across);
                (over + across * rows.saturating_sub(1).max(1)).min(self.pages)
            }
            None => PAGES.max(self.pages.saturating_sub(1)),
        };
        let gives = fewer < self.pages;
        self.pages = self.pages.min(fewer);
        gives
    }

    /// The thing itself is what is looked at, so the last of its cards wait
    /// too.
    fn keep_the_thing(&mut self, plan: &SheetPlan) -> bool {
        let Some(cards) = plan.cards else {
            return false;
        };
        let over = usize::from(cards.own > 0.) + usize::from(cards.tells);
        let gives = over < self.pages && !plan.shots.is_empty();
        self.pages = self.pages.min(over);
        gives
    }
}

/// How much of `plan` has room in `high`. Where even the least of it does not,
/// all of it stands there, as then it is gone through anyway.
pub fn fit(plan: &SheetPlan, high: f32) -> Fit {
    let mut fit = Fit::first(plan);
    let stills = !plan.wall && (plan.awaited || !plan.shots.is_empty());
    let lower = |least: f32| match stills {
        true => (stills_high(plan.breadth.whole) - least).max(0.),
        false => 0.,
    };
    let (some, most) = (lower(STILLS), lower(LEAST));
    loop {
        let place = sheet(&fit.of(plan));
        let over = place.size.y - high;
        if over <= 0. {
            // What is free again is the pictures'.
            fit.low = (fit.low + over).max(0.);
            return fit;
        }
        if fit.low < some {
            fit.low = (fit.low + over).min(some);
        } else if fit.give_way(plan, &place, high) {
            // What is left may have room now.
        } else if fit.low < most {
            fit.low = (fit.low + over).min(most);
        } else if !fit.keep_the_thing(plan) {
            return Fit::first(plan);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Breadth, Cards, Group};
    use super::*;

    fn group(rows: Vec<f32>) -> Group {
        Group {
            rows,
            ..Group::default()
        }
    }

    #[test]
    fn films_that_lead_stay_and_those_that_follow_give_way_together() {
        let films = |leads| Group {
            rows: vec![250.; 3],
            across: true,
            leads,
            cards: true,
        };
        let mut plan = list();
        plan.side = vec![films(true)];
        let kept = fit(&plan, 700.);
        assert_eq!(kept.side, [3]);
        assert!(kept.pages < plan.pages.len());
        // Where only two stand in a line, the third waits to be asked for.
        plan.breadth = Breadth::of(600.);
        assert_eq!(fit(&plan, 700.).side, [2]);

        plan.side = vec![films(false)];
        plan.breadth = Breadth::of(600.);
        assert_eq!(fit(&plan, 700.).side, [0]);
    }

    #[test]
    fn one_card_stays_in_a_column_that_has_no_room_for_two() {
        let films = Group {
            rows: vec![250.; 3],
            cards: true,
            ..Group::default()
        };
        let mut plan = list();
        plan.side = vec![films];
        assert_eq!(fit(&plan, 450.).side, [1]);
    }

    fn list() -> SheetPlan {
        SheetPlan {
            name: 40.,
            pages: vec![84.; 6],
            foot: vec![90., 120.],
            side: vec![group(vec![74.; 3]), group(vec![32.; 4])],
            breadth: Breadth::of(1028.),
            ..SheetPlan::default()
        }
    }

    #[test]
    fn what_has_room_is_left_as_it_is() {
        let plan = list();
        assert_eq!(fit(&plan, 2000.), Fit::whole(&plan));
    }

    #[test]
    fn the_last_row_stands_in_the_window() {
        let narrow = SheetPlan {
            breadth: Breadth::of(600.),
            ..list()
        };
        for plan in [list(), narrow] {
            for high in [420., 520., 600., 700.] {
                let fit = fit(&plan, high);
                let place = sheet(&fit.of(&plan));
                assert!(place.size.y <= high, "{high}: {fit:?}");
                assert!(fit.pages >= PAGES);
                assert!(fit.side.iter().all(|rows| *rows != 1));
            }
        }
    }

    #[test]
    fn pages_stay_longer_than_what_stands_under_them() {
        let plan = SheetPlan {
            breadth: Breadth::of(600.),
            ..list()
        };
        let fit = fit(&plan, 660.);
        assert_eq!((fit.pages, &fit.side[..]), (6, &[0, 0][..]));
    }

    #[test]
    fn pictures_give_way_first_and_get_back_what_is_free() {
        let plan = SheetPlan {
            name: 60.,
            shots: vec![1.5; 6],
            large: 6,
            pages: vec![110.; 8],
            cards: Some(Cards {
                first: 8,
                ..Cards::default()
            }),
            foot: vec![90.],
            breadth: Breadth::of(1028.),
            ..SheetPlan::default()
        };
        let whole = sheet(&plan).size.y;
        let some = fit(&plan, whole - 40.);
        assert_eq!((some.pages, some.low), (8, 40.));
        let less = fit(&plan, whole - 180.);
        assert_eq!(less.pages, 4);
        assert!(less.low < 60.);
        // It is gone through anyway.
        assert_eq!(fit(&plan, 200.), Fit::whole(&plan));
    }
}
