//! A list that narrows as somebody types. The eye is on a row already when
//! the next letter comes: what still fits stays in its place.

use crate::{Found, What};

/// So much better something has to be to take the first place from what is
/// there. Less than this is a matter of taste.
pub(crate) const BETTER: f32 = 10.;

fn same(a: &Found, b: &Found) -> bool {
    match (&a.what, &b.what) {
        // The same search goes on with every letter.
        (What::Search { .. }, What::Search { .. }) => true,
        // A page may be open by now, or a command turned the other way.
        _ if a.key.is_some() => a.key == b.key,
        _ => a.what == b.what,
    }
}

/// `new` is what fits now, best first. What was in `old` keeps its order,
/// what wasn't comes below it, and only what is clearly meant goes first.
pub fn steady(old: &[Found], new: Vec<Found>) -> Vec<Found> {
    let Some(best) = new.first().cloned() else {
        return new;
    };
    let mut new: Vec<_> = new.into_iter().map(Some).collect();
    let mut rows = Vec::with_capacity(new.len());
    for there in old {
        let now = new
            .iter_mut()
            .find(|row| row.as_ref().is_some_and(|row| same(row, there)));
        rows.extend(now.and_then(Option::take));
    }
    rows.extend(new.into_iter().flatten());
    let clearly = |first: &Found| best.score > first.score + BETTER;
    if rows.first().is_some_and(clearly)
        && let Some(at) = rows.iter().position(|row| same(row, &best))
    {
        let best = rows.remove(at);
        rows.insert(0, best);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Thing;

    fn row(name: &str, score: f32) -> Found {
        Found {
            score,
            ..Found::from(&Thing::new(What::App(name.into()), name, 0.))
        }
    }

    fn names(rows: &[Found]) -> Vec<&str> {
        rows.iter().map(|row| row.name.as_str()).collect()
    }

    #[test]
    fn what_still_fits_keeps_its_place() {
        let old = [
            row("Calendar", 90.),
            row("Calculator", 88.),
            row("Cat", 80.),
        ];
        // A little better is not enough to move it, and "Cat" is gone.
        let new = vec![
            row("Calculator", 95.),
            row("Calendar", 90.),
            row("Calls", 89.),
        ];
        let rows = steady(&old, new);
        assert_eq!(names(&rows), ["Calendar", "Calculator", "Calls"]);
        // The word is typed whole now.
        let new = vec![row("Calls", 130.), row("Calendar", 90.)];
        assert_eq!(names(&steady(&rows, new)), ["Calls", "Calendar"]);
        assert!(steady(&rows, Vec::new()).is_empty());
    }

    #[test]
    fn a_search_that_has_to_be_first_goes_first() {
        let search = |words: &str| Found {
            score: f32::MAX,
            ..Found::from(&Thing::new(
                What::Search {
                    url: words.into(),
                    words: words.into(),
                },
                words,
                0.,
            ))
        };
        let old = [row("Harbour", 90.)];
        let rows = steady(&old, vec![search("harb"), row("Harbour", 50.)]);
        assert_eq!(names(&rows), ["harb", "Harbour"]);
        let rows = steady(&rows, vec![search("harbo"), row("Harbour", 50.)]);
        assert_eq!(names(&rows), ["harbo", "Harbour"]);
    }
}
